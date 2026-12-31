use std::f64::consts::PI;
use std::sync::Arc;

use crate::effect::{Frame, Input};
use crate::sound::Sound;
use crate::voice::VoiceShared;

/// Input frames under the filter that converts the sample rate.
const TAPS: usize = 16;
/// Places between two input frames the filter is computed for; it is interpolated in between.
const PHASES: usize = 256;

/// Reads a voice's sound at the mixer's sample rate: loops it, and gives silence before its
/// start.
pub(crate) struct Reader {
    sound: Sound,
    shared: Arc<VoiceShared>,
    /// The next frame to read, in the sound's frames. Whole when the rates are the same.
    pos: f64,
    /// The sound's frames per frame read.
    step: f64,
    /// `None` when the rates are the same.
    filter: Option<Filter>,
    /// Whether the region was played to its end since the last `seek`.
    looped: bool,
}

impl Reader {
    /// `start` in seconds.
    pub fn new(sound: Sound, shared: Arc<VoiceShared>, sample_rate: u32, start: f64) -> Self {
        let step = sound.sample_rate() as f64 / sample_rate as f64;
        let mut reader = Self {
            sound,
            shared,
            pos: 0.0,
            step,
            filter: (step != 1.0).then(|| Filter::new(step)),
            looped: false,
        };
        reader.seek(start);
        reader
    }

    pub fn seek(&mut self, seconds: f64) {
        self.pos = (seconds * self.sound.sample_rate() as f64).round();
        self.looped = false;
    }

    /// The time in the sound, in seconds, `frames` read frames before the next one.
    pub fn position_before(&self, frames: f64) -> f64 {
        let mut pos = self.pos - frames * self.step;
        if let Some((start, end)) = self.shared.region().filter(|_| self.looped) {
            let (start, end) = (start as f64, end as f64);
            if pos < start {
                pos = end - (start - pos) % (end - start);
            }
        }
        pos / self.sound.sample_rate() as f64
    }

    pub fn looped(&self) -> bool {
        self.looped
    }

    /// The frame `index`, past the ends of the region going on at its other end.
    #[inline]
    fn frame(&self, index: i64, region: Option<(u32, u32)>) -> Frame {
        let index = match region {
            Some((start, end)) => {
                let (start, end) = (start as i64, end as i64);
                if index >= end || (index < start && self.looped) {
                    start + (index - start).rem_euclid(end - start)
                } else {
                    index
                }
            }
            None => index,
        };
        self.sound.frame(index)
    }
}

impl Input for Reader {
    fn read(&mut self, out: &mut [Frame]) -> usize {
        let region = self.shared.region();
        let end = match region {
            Some((_, end)) => end as f64,
            None => self.sound.frames() as f64,
        };
        for (i, frame) in out.iter_mut().enumerate() {
            if self.pos >= end {
                let Some((start, _)) = region else {
                    return i;
                };
                let start = start as f64;
                self.pos = start + (self.pos - start) % (end - start);
                self.looped = true;
            }
            let whole = self.pos.floor();
            let index = whole as i64;
            *frame = match &self.filter {
                None => self.frame(index, region),
                Some(filter) => filter.apply(self.pos - whole, |tap| {
                    self.frame(index + tap as i64 - (TAPS as i64 / 2 - 1), region)
                }),
            };
            self.pos += self.step;
        }
        out.len()
    }
}

/// A windowed sinc: what lies between the frames of a sound.
struct Filter(Vec<[f32; TAPS]>);

impl Filter {
    fn new(step: f64) -> Self {
        // Going to a lower rate, what it can't hold is filtered out.
        let cutoff = 0.95 * (1.0 / step).min(1.0);
        let tap = |phase: usize, tap: usize| {
            let x = tap as f64 - (TAPS as f64 / 2.0 - 1.0) - phase as f64 / PHASES as f64;
            let sinc = if x == 0.0 {
                1.0
            } else {
                (PI * cutoff * x).sin() / (PI * cutoff * x)
            };
            // Blackman's window.
            let w = PI * x / (TAPS as f64 / 2.0);
            let window = 0.42 + 0.5 * w.cos() + 0.08 * (2.0 * w).cos();
            sinc * window
        };
        Self(
            (0..=PHASES)
                .map(|phase| {
                    let taps: [f64; TAPS] = std::array::from_fn(|i| tap(phase, i));
                    // Silence and constant values stay what they are.
                    let sum: f64 = taps.iter().sum();
                    taps.map(|t| (t / sum) as f32)
                })
                .collect(),
        )
    }

    /// The value `fraction` of a frame after the tap `TAPS / 2 - 1`.
    #[inline]
    fn apply(&self, fraction: f64, frame: impl Fn(usize) -> Frame) -> Frame {
        let place = fraction * PHASES as f64;
        let phase = place as usize;
        let between = (place - phase as f64) as f32;
        let (a, b) = (&self.0[phase], &self.0[phase + 1]);
        let mut sum = [0.0; 2];
        for tap in 0..TAPS {
            let weight = a[tap] + (b[tap] - a[tap]) * between;
            let frame = frame(tap);
            sum[0] += frame[0] * weight;
            sum[1] += frame[1] * weight;
        }
        sum
    }
}
