use std::f32::consts::PI;

use crate::effect::{Effect, Frame, Input, Param};

/// Coarse search: every how many frames a place is tried, and how many are compared.
const COARSE: usize = 4;
/// A new place must fit this much better than going straight on.
const BETTER: f32 = 1e-3;

/// Plays slower or faster without changing the pitch.
///
/// The output is made of frames of the input that overlap by half, each fading in while the
/// last fades out. For half the speed they are taken from the input at half the distance. Each
/// is moved a little, to where it fits what the last one goes on with (WSOLA), or the two would
/// partly cancel out.
///
/// At a speed of 1 the sound passes unchanged. The slower, the rougher many tones at once
/// sound: the frames are fitted by the strongest.
pub struct TimeStretch {
    speed: Param,
    /// In seconds.
    frame: f32,
    search: f32,

    /// Half a frame: the distance between frames in the output, in samples.
    hop: usize,
    /// How far a frame may be moved either way.
    reach: usize,
    /// How loud a frame is while it fades in, `hop` long.
    window: Vec<f32>,
    /// The input from its frame `start` on, `filled` frames; and both sides of it added up, which
    /// is what is compared.
    buffer: Vec<Frame>,
    mono: Vec<f32>,
    start: usize,
    filled: usize,
    /// How long the input is, once it has ended.
    length: Option<usize>,

    /// Where the last frame's second half begins in the input: what it goes on with.
    next: usize,
    /// Where the frame now played should be in the input, and the one after it.
    place: f64,
    next_place: f64,
    /// The speed of the half frame now played.
    rate: f64,
    /// The half frame now played: how much of it there is, and how much was given out.
    out: Vec<Frame>,
    out_len: usize,
    out_pos: usize,
}

impl TimeStretch {
    pub const MIN_SPEED: f32 = 0.2;
    pub const MAX_SPEED: f32 = 2.0;

    /// `speed` from `MIN_SPEED` to `MAX_SPEED`; 0.5 takes twice as long.
    pub fn new(speed: Param) -> Self {
        Self {
            speed,
            frame: 0.08,
            search: 0.01,
            hop: 0,
            reach: 0,
            window: Vec::new(),
            buffer: Vec::new(),
            mono: Vec::new(),
            start: 0,
            filled: 0,
            length: None,
            next: 0,
            place: 0.0,
            next_place: 0.0,
            rate: 1.0,
            out: Vec::new(),
            out_len: 0,
            out_pos: 0,
        }
    }

    /// The length of a frame in seconds (0.08 unless set). Longer ones are smoother on held
    /// tones, shorter ones keep plucked and struck notes sharper.
    pub fn with_frame(mut self, seconds: f32) -> Self {
        self.frame = seconds.clamp(0.01, 0.5);
        self
    }

    /// How far a frame may be moved to fit, in seconds (0.01 unless set). 0 fits nothing: plain
    /// overlapping, for comparison.
    pub fn with_search(mut self, seconds: f32) -> Self {
        self.search = seconds.clamp(0.0, 0.05);
        self
    }

    /// Reads input until it is known up to `end` (not included); past its end is silence.
    fn fill(&mut self, input: &mut dyn Input, end: usize) {
        let wanted = end - self.start;
        if wanted <= self.filled {
            return;
        }
        let mut read = 0;
        if self.length.is_none() {
            read = input.read(&mut self.buffer[self.filled..wanted]);
            if self.filled + read < wanted {
                self.length = Some(self.start + self.filled + read);
            }
        }
        self.buffer[self.filled + read..wanted].fill([0.0; 2]);
        for i in self.filled..wanted {
            self.mono[i] = self.buffer[i][0] + self.buffer[i][1];
        }
        self.filled = wanted;
    }

    /// Forgets the input before `start`.
    fn forget(&mut self, start: usize) {
        let gone = start.saturating_sub(self.start).min(self.filled);
        self.buffer.copy_within(gone..self.filled, 0);
        self.mono.copy_within(gone..self.filled, 0);
        self.start += gone;
        self.filled -= gone;
    }

    /// How well the input from `at` fits what the last frame goes on with, up to 1.
    fn fit(&self, at: usize, step: usize) -> f32 {
        let a = &self.mono[self.next - self.start..][..self.hop];
        let b = &self.mono[at - self.start..][..self.hop];
        let (mut ab, mut aa, mut bb) = (0.0, 0.0, 0.0);
        for (a, b) in a.iter().step_by(step).zip(b.iter().step_by(step)) {
            ab += a * b;
            aa += a * a;
            bb += b * b;
        }
        let energy = (aa * bb).sqrt();
        if energy > 1e-9 {
            ab / energy
        } else {
            0.0
        }
    }

    /// Whether the input ends within the half frame now made.
    fn is_last(&self) -> bool {
        self.length
            .is_some_and(|length| self.place + self.hop as f64 * self.rate >= length as f64)
    }

    /// Where near `place` the input fits best.
    fn best(&self, place: usize) -> usize {
        if self.next == place || self.reach == 0 {
            return place;
        }
        // Frames that reach past the end of the sound would break it with silence: slowed down,
        // several of them start near the end. Only the first half of the last one is heard.
        let heard = if self.is_last() { 1 } else { 2 } * self.hop;
        let last = match self.length {
            Some(length) if length >= heard => length - heard,
            _ => usize::MAX,
        };
        let place = place.min(last);
        let low = place.saturating_sub(self.reach).max(self.start);
        let high = (place + self.reach).min(last);
        // Going straight on changes nothing at all: only something better replaces it.
        let on = (low..=high).contains(&self.next);
        let first = if on { self.next } else { place };
        let mut best = (self.fit(first, COARSE) + BETTER, first);
        for at in (low..=high).step_by(COARSE) {
            let fit = self.fit(at, COARSE);
            if fit > best.0 {
                best = (fit, at);
            }
        }
        if best.1 == first && on {
            return first;
        }
        let around = best.1;
        let mut best = (self.fit(around, 1), around);
        for at in around.saturating_sub(COARSE - 1).max(low)..=(around + COARSE - 1).min(high) {
            let fit = self.fit(at, 1);
            if fit > best.0 {
                best = (fit, at);
            }
        }
        best.1
    }

    /// Makes the next half frame. Returns whether there is one.
    fn make(&mut self, input: &mut dyn Input) -> bool {
        self.place = self.next_place;
        let speed = self.speed.get();
        self.rate = if speed.is_nan() {
            1.0
        } else {
            speed.clamp(Self::MIN_SPEED, Self::MAX_SPEED) as f64
        };
        let place = self.place.round() as usize;
        // A frame more than the search needs: at the end of the sound it goes back that far.
        let oldest = place.saturating_sub(self.reach + 2 * self.hop);
        self.forget(self.next.min(oldest));
        // The whole of the furthest frame; the last one goes on within it. A half frame takes no
        // more than this at any speed, so it is known whether the input lasts.
        self.fill(input, place + self.reach + 2 * self.hop + 1);

        // As long as the input lasts at this speed.
        self.out_pos = 0;
        self.out_len = self.hop;
        if let Some(length) = self.length {
            let left = (length as f64 - self.place) / self.rate;
            self.out_len = (left.ceil().max(0.0) as usize).min(self.hop);
        }
        if self.out_len == 0 {
            return false;
        }

        let at = self.best(place);
        let (from, to) = (self.next - self.start, at - self.start);
        for i in 0..self.out_len {
            let (a, b, w) = (self.buffer[from + i], self.buffer[to + i], self.window[i]);
            self.out[i] = [a[0] + (b[0] - a[0]) * w, a[1] + (b[1] - a[1]) * w];
        }
        if self.out_len < self.hop && at != place {
            // The last one may be cut anywhere.
            let fade = self.out_len.min(self.hop / 8);
            for i in 0..fade {
                let volume = i as f32 / fade as f32;
                self.out[self.out_len - 1 - i] = self.out[self.out_len - 1 - i].map(|s| s * volume);
            }
        }
        self.next = at + self.hop;
        self.next_place = self.place + self.hop as f64 * self.rate;
        true
    }
}

impl Effect for TimeStretch {
    fn prepare(&mut self, sample_rate: u32) {
        let samples = |seconds: f32| (seconds * sample_rate as f32).round() as usize;
        self.hop = (samples(self.frame) / 2).max(1);
        self.reach = samples(self.search);
        self.window = (0..self.hop)
            .map(|i| 0.5 - 0.5 * (PI * i as f32 / self.hop as f32).cos())
            .collect();
        // What `make` keeps before the place of a frame, and what it reads after it.
        let size = 4 * self.hop + 4 * self.reach + 8;
        self.buffer = vec![[0.0; 2]; size];
        self.mono = vec![0.0; size];
        self.out = vec![[0.0; 2]; self.hop];
        self.reset();
    }

    fn process(&mut self, input: &mut dyn Input, out: &mut [Frame]) -> usize {
        let mut done = 0;
        while done < out.len() {
            if self.out_pos == self.out_len {
                // One cut short was the last.
                let last = self.out_len < self.hop && self.length.is_some();
                if last || !self.make(input) {
                    break;
                }
            }
            let count = (out.len() - done).min(self.out_len - self.out_pos);
            out[done..done + count].copy_from_slice(&self.out[self.out_pos..self.out_pos + count]);
            self.out_pos += count;
            done += count;
        }
        done
    }

    fn reset(&mut self) {
        self.start = 0;
        self.filled = 0;
        self.length = None;
        self.next = 0;
        self.place = 0.0;
        self.next_place = 0.0;
        self.out_len = 0;
        self.out_pos = 0;
    }

    fn rate(&self) -> f64 {
        self.rate
    }

    fn pending(&self) -> f64 {
        let read = self.length.unwrap_or(self.start + self.filled) as f64;
        let heard = self.place + self.out_pos as f64 * self.rate;
        (read - heard).max(0.0)
    }
}
