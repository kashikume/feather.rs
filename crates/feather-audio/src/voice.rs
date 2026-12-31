use std::ops::Range;
use std::sync::atomic::{fence, AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use crate::effect::{Effect, Frame, Input, MAX_BLOCK};
use crate::reader::Reader;
use crate::sound::Sound;

/// How long pausing, stopping and moving fade, in seconds.
const FADE: f64 = 0.005;
/// `Voice::position` follows differences up to this gradually, larger ones at once, in seconds.
const SMOOTHED: f64 = 0.05;
/// How quickly it follows, in seconds.
const SMOOTHING: f64 = 0.1;
/// How long `Voice::position` goes on by the clock when the audio thread has gone silent.
const COAST: f64 = 0.1;

const NO_REGION: u64 = u64::MAX;

/// What the app's `Voice` and the audio thread share. Every change is one atomic store, so
/// neither waits for the other.
pub(crate) struct VoiceShared {
    volume: AtomicU32,
    pan: AtomicU32,
    paused: AtomicBool,
    stopped: AtomicBool,
    /// Where to move to in seconds, `f64` bits; NaN: nowhere.
    seek: AtomicU64,
    /// First frame and the one after the last, 32 bits each, or `NO_REGION`.
    region: AtomicU64,
    finished: AtomicBool,
    heard: Published,
}

impl VoiceShared {
    pub fn new(volume: f32, pan: f32, paused: bool, start: f64) -> Self {
        let shared = Self {
            volume: AtomicU32::new(volume.to_bits()),
            pan: AtomicU32::new(pan.to_bits()),
            paused: AtomicBool::new(paused),
            stopped: AtomicBool::new(false),
            seek: AtomicU64::new(f64::NAN.to_bits()),
            region: AtomicU64::new(NO_REGION),
            finished: AtomicBool::new(false),
            heard: Published::default(),
        };
        shared.heard.store(Heard {
            position: start,
            ..Heard::default()
        });
        shared
    }

    /// The part played over and over, in the sound's frames.
    pub fn region(&self) -> Option<(u32, u32)> {
        match self.region.load(Ordering::Relaxed) {
            NO_REGION => None,
            region => Some(((region >> 32) as u32, region as u32)),
        }
    }

    /// `region` in seconds; what is outside the sound is cut off, and nothing left is no region.
    pub fn set_region(&self, sound: &Sound, region: Option<Range<f64>>) {
        let frame = |t: f64| {
            let frames = (t * sound.sample_rate() as f64).round().max(0.0);
            frames.min(sound.frames().min(u32::MAX as usize - 1) as f64) as u64
        };
        let region = region
            .map(|r| (frame(r.start), frame(r.end)))
            .filter(|(start, end)| end > start)
            .map_or(NO_REGION, |(start, end)| start << 32 | end);
        self.region.store(region, Ordering::Relaxed);
    }

    fn seek_wanted(&self) -> bool {
        !f64::from_bits(self.seek.load(Ordering::Relaxed)).is_nan()
    }

    fn take_seek(&self) -> f64 {
        f64::from_bits(self.seek.swap(f64::NAN.to_bits(), Ordering::Relaxed))
    }

    /// The loudness of the left and the right side. Turning to one side makes the other
    /// quieter.
    fn gains(&self) -> Frame {
        let volume = f32::from_bits(self.volume.load(Ordering::Relaxed)).max(0.0);
        let pan = f32::from_bits(self.pan.load(Ordering::Relaxed)).clamp(-1.0, 1.0);
        [volume * (1.0 - pan).min(1.0), volume * (1.0 + pan).min(1.0)]
    }
}

/// Which place of the sound is heard when.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Heard {
    /// In the sound, in seconds.
    pub position: f64,
    /// Seconds of the sound per second; 0 when paused.
    pub rate: f64,
    /// When `position` is heard, in nanoseconds since `Audio` was made.
    pub at: u64,
    pub looped: bool,
}

/// `Heard`, written by the audio thread without waiting: a reader that meets a write tries again.
#[derive(Default)]
struct Published {
    /// Odd while being written.
    version: AtomicU32,
    position: AtomicU64,
    rate: AtomicU64,
    at: AtomicU64,
    looped: AtomicBool,
}

impl Published {
    /// Only ever called by one thread at a time.
    fn store(&self, heard: Heard) {
        let version = self.version.load(Ordering::Relaxed);
        self.version
            .store(version.wrapping_add(1), Ordering::Relaxed);
        fence(Ordering::Release);
        self.position
            .store(heard.position.to_bits(), Ordering::Relaxed);
        self.rate.store(heard.rate.to_bits(), Ordering::Relaxed);
        self.at.store(heard.at, Ordering::Relaxed);
        self.looped.store(heard.looped, Ordering::Relaxed);
        self.version
            .store(version.wrapping_add(2), Ordering::Release);
    }

    fn load(&self) -> Heard {
        loop {
            let version = self.version.load(Ordering::Acquire);
            let heard = Heard {
                position: f64::from_bits(self.position.load(Ordering::Relaxed)),
                rate: f64::from_bits(self.rate.load(Ordering::Relaxed)),
                at: self.at.load(Ordering::Relaxed),
                looped: self.looped.load(Ordering::Relaxed),
            };
            fence(Ordering::Acquire);
            if version % 2 == 0 && version == self.version.load(Ordering::Relaxed) {
                return heard;
            }
            std::hint::spin_loop();
        }
    }
}

/// A sound being played (`Audio::play`).
///
/// Dropping it leaves the sound playing to its end, unless it wouldn't have one: a voice that
/// is paused or plays a region over and over stops.
pub struct Voice {
    shared: Arc<VoiceShared>,
    sound: Sound,
    epoch: Instant,
    clock: Mutex<Option<Clock>>,
}

/// What `Voice::position` last said.
#[derive(Clone, Copy)]
struct Clock {
    at: f64,
    position: f64,
    rate: f64,
}

impl Voice {
    pub(crate) fn new(shared: Arc<VoiceShared>, sound: Sound, epoch: Instant) -> Self {
        Self {
            shared,
            sound,
            epoch,
            clock: Mutex::new(None),
        }
    }

    pub fn sound(&self) -> &Sound {
        &self.sound
    }

    /// 1 is as loud as the sound is, 0 silence.
    pub fn set_volume(&self, volume: f32) {
        self.shared
            .volume
            .store(volume.to_bits(), Ordering::Relaxed);
    }

    pub fn volume(&self) -> f32 {
        f32::from_bits(self.shared.volume.load(Ordering::Relaxed))
    }

    /// From -1 (only the left side is heard) to 1 (only the right one).
    pub fn set_pan(&self, pan: f32) {
        self.shared.pan.store(pan.to_bits(), Ordering::Relaxed);
    }

    pub fn pan(&self) -> f32 {
        f32::from_bits(self.shared.pan.load(Ordering::Relaxed))
    }

    pub fn pause(&self) {
        self.shared.paused.store(true, Ordering::Relaxed);
    }

    pub fn resume(&self) {
        self.shared.paused.store(false, Ordering::Relaxed);
    }

    pub fn is_paused(&self) -> bool {
        self.shared.paused.load(Ordering::Relaxed)
    }

    /// Ends the voice; it can't be played again.
    pub fn stop(&self) {
        self.shared.stopped.store(true, Ordering::Relaxed);
    }

    /// Goes to a time in the sound, in seconds; before 0 is silence. Too late for a voice that
    /// has finished.
    pub fn seek(&self, seconds: f64) {
        if seconds.is_finite() {
            self.shared.seek.store(seconds.to_bits(), Ordering::Relaxed);
        }
    }

    /// Plays the part between two times, in seconds, over and over once it gets there (see
    /// `PlayOptions::region`), or `None`: plays to the end.
    pub fn set_region(&self, region: Option<Range<f64>>) {
        self.shared.set_region(&self.sound, region);
    }

    /// Whether the voice was stopped or has played to its end. The last few milliseconds may
    /// still be on their way to the speakers.
    pub fn is_finished(&self) -> bool {
        self.shared.finished.load(Ordering::Acquire)
    }

    /// The place in the sound that is heard now, in seconds. It moves smoothly, by the clock, so
    /// that a picture can follow it. A picture drawn in frames should ask for the frame's moment
    /// instead (`position_at`): the moments its code runs at are less even.
    pub fn position(&self) -> f64 {
        self.position_at(Instant::now())
    }

    /// The place in the sound that is heard at `moment`, in seconds: like `position`, for a
    /// moment close to now (a few tens of milliseconds before or after). With feather, that of
    /// `FeatherApp::on_frame_moment`.
    ///
    /// Moments are meant to go on. One not after the last asked for, here or by `position`, gets
    /// the last answer again, unless the voice was moved since.
    pub fn position_at(&self, moment: Instant) -> f64 {
        self.position_since_epoch(moment.saturating_duration_since(self.epoch).as_secs_f64())
    }

    #[cfg(test)]
    pub(crate) fn heard(&self) -> Heard {
        self.shared.heard.load()
    }

    #[cfg(test)]
    pub(crate) fn set_heard(&self, heard: Heard) {
        self.shared.heard.store(heard);
    }

    /// `now` in seconds since the `Audio` was made.
    pub(crate) fn position_since_epoch(&self, now: f64) -> f64 {
        let heard = self.shared.heard.load();
        let ahead = (now - heard.at as f64 / 1e9).min(COAST);
        let mut target = heard.position + ahead * heard.rate;
        let mut region = None;
        if let Some((start, end)) = self.shared.region() {
            let rate = self.sound.sample_rate() as f64;
            let (start, end) = (start as f64 / rate, end as f64 / rate);
            region = Some(end - start);
            if target >= end || (heard.looped && target < start) {
                target = start + (target - start).rem_euclid(end - start);
            }
        } else {
            target = target.min(self.sound.duration());
        }

        let mut clock = self.clock.lock().unwrap();
        let position = match *clock {
            Some(last) => {
                let passed = (now - last.at).max(0.0);
                let expected = last.position + passed * last.rate;
                let off = target - expected;
                if now <= last.at {
                    // Round the end of the region it may be on the other side, and still near.
                    let round = region.map_or(f64::INFINITY, |length| (length - off.abs()).abs());
                    if off.abs().min(round) <= SMOOTHED {
                        // The clock stays where it is: set back, it would count this time twice.
                        return last.position;
                    }
                    target
                } else if off.abs() > SMOOTHED {
                    target
                } else {
                    expected + off * (1.0 - (-passed / SMOOTHING).exp())
                }
            }
            None => target,
        };
        *clock = Some(Clock {
            at: now,
            position,
            rate: heard.rate,
        });
        position
    }
}

impl Drop for Voice {
    fn drop(&mut self) {
        if self.is_paused() || self.shared.region().is_some() {
            self.stop();
        }
    }
}

/// The audio thread's side of a voice.
pub(crate) struct VoiceCore {
    shared: Arc<VoiceShared>,
    reader: Reader,
    effects: Vec<Box<dyn Effect>>,
    /// What the last frame was multiplied by; `None` before the first.
    gains: Option<Frame>,
    /// From 0 (faded out) to 1.
    fade: f32,
    fade_step: f32,
    sample_rate: u32,
}

impl VoiceCore {
    pub fn new(
        shared: Arc<VoiceShared>,
        reader: Reader,
        mut effects: Vec<Box<dyn Effect>>,
        sample_rate: u32,
        start: f64,
    ) -> Self {
        for effect in &mut effects {
            effect.prepare(sample_rate);
        }
        Self {
            shared,
            reader,
            effects,
            gains: None,
            fade: fade_at(start),
            fade_step: (1.0 / (FADE * sample_rate as f64)) as f32,
            sample_rate,
        }
    }

    /// Adds the voice to `out`, whose first frame is heard `at` (nanoseconds since the `Audio`
    /// was made). `scratch` is at least as long. Returns whether the voice goes on.
    pub fn mix(&mut self, out: &mut [Frame], scratch: &mut [Frame], at: u64) -> bool {
        let mut done = 0;
        let mut playing = true;
        let mut moving = true;
        while done < out.len() {
            let stop = self.shared.stopped.load(Ordering::Relaxed);
            let seek = self.shared.seek_wanted();
            let paused = self.shared.paused.load(Ordering::Relaxed);
            let fade_out = stop || seek || paused;
            // One that wasn't heard yet needs no fading.
            if fade_out && (self.fade <= 0.0 || self.gains.is_none()) {
                if stop {
                    playing = false;
                } else if seek {
                    let to = self.shared.take_seek();
                    self.reader.seek(to);
                    for effect in &mut self.effects {
                        effect.reset();
                    }
                    self.fade = fade_at(to);
                    self.gains = None;
                    continue;
                }
                moving = false;
                break;
            }

            let mut wanted = out.len() - done;
            if fade_out {
                wanted = wanted.min((self.fade / self.fade_step).ceil() as usize);
            }
            let scratch = &mut scratch[..wanted];
            let read = Chain {
                reader: &mut self.reader,
                effects: &mut self.effects,
            }
            .read(scratch);
            self.add(&mut out[done..done + read], &scratch[..read], fade_out);
            done += read;
            if read < wanted {
                playing = false;
                moving = false;
                break;
            }
        }
        self.publish(
            moving,
            at + done as u64 * 1_000_000_000 / self.sample_rate as u64,
        );
        if !playing {
            self.shared.finished.store(true, Ordering::Release);
        }
        playing
    }

    fn add(&mut self, out: &mut [Frame], frames: &[Frame], fade_out: bool) {
        if frames.is_empty() {
            return;
        }
        let target = self.shared.gains();
        let mut gains = self.gains.unwrap_or(target);
        let step = [0, 1].map(|c| (target[c] - gains[c]) / frames.len() as f32);
        let fade_step = if fade_out {
            -self.fade_step
        } else {
            self.fade_step
        };
        for (out, frame) in out.iter_mut().zip(frames) {
            self.fade = (self.fade + fade_step).clamp(0.0, 1.0);
            for c in 0..2 {
                gains[c] += step[c];
                out[c] += frame[c] * gains[c] * self.fade;
            }
        }
        self.gains = Some(target);
    }

    /// Tells the app which place is heard at `at`: that of the next frame.
    fn publish(&self, moving: bool, at: u64) {
        let mut rate = 1.0;
        let mut pending = 0.0;
        for effect in &self.effects {
            pending += effect.pending() * rate;
            rate *= effect.rate();
        }
        self.shared.heard.store(Heard {
            position: self.reader.position_before(pending),
            rate: if moving { rate } else { 0.0 },
            at,
            looped: self.reader.looped(),
        });
    }
}

/// A sound's own beginning isn't faded in; a place inside it is.
fn fade_at(start: f64) -> f32 {
    if start <= 0.0 {
        1.0
    } else {
        0.0
    }
}

/// The sound through a voice's effects: the last one reads from the chain of those before it.
struct Chain<'a> {
    reader: &'a mut Reader,
    effects: &'a mut [Box<dyn Effect>],
}

impl Input for Chain<'_> {
    fn read(&mut self, out: &mut [Frame]) -> usize {
        let Some((last, before)) = self.effects.split_last_mut() else {
            return self.reader.read(out);
        };
        let mut input = Chain {
            reader: self.reader,
            effects: before,
        };
        let mut done = 0;
        for block in out.chunks_mut(MAX_BLOCK) {
            let written = last.process(&mut input, block);
            done += written;
            if written < block.len() {
                break;
            }
        }
        done
    }
}
