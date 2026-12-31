use std::ops::Range;
use std::sync::Arc;

use crate::effect::Frame;
use crate::{decode, AudioError};

/// A sound decoded into memory, 16 bits a sample. Clones share the samples, and any number of
/// voices can play it at once.
#[derive(Clone)]
pub struct Sound(Arc<Samples>);

struct Samples {
    /// Channels one after another in every frame.
    data: Vec<i16>,
    channels: usize,
    sample_rate: u32,
}

impl Sound {
    /// Decodes a whole WAV or MP3 file. A song takes a while: do it on another thread.
    pub fn decode(file: &[u8]) -> Result<Self, AudioError> {
        decode::decode(file)
    }

    /// A sound of the given samples: one channel (heard on both sides), or left and right one
    /// after another.
    pub fn from_samples(
        sample_rate: u32,
        channels: usize,
        data: Vec<i16>,
    ) -> Result<Self, AudioError> {
        if !(1..=2).contains(&channels) {
            return Err(AudioError::Channels(channels));
        }
        if sample_rate == 0 {
            return Err(AudioError::SampleRate);
        }
        Ok(Self(Arc::new(Samples {
            data,
            channels,
            sample_rate,
        })))
    }

    pub fn sample_rate(&self) -> u32 {
        self.0.sample_rate
    }

    pub fn channels(&self) -> usize {
        self.0.channels
    }

    /// The samples, channels one after another in every frame.
    pub fn samples(&self) -> &[i16] {
        &self.0.data
    }

    /// The length in frames (samples of one channel).
    pub fn frames(&self) -> usize {
        self.0.data.len() / self.0.channels
    }

    /// The length in seconds.
    pub fn duration(&self) -> f64 {
        self.frames() as f64 / self.0.sample_rate as f64
    }

    /// All of it, for `PlayOptions::region`: played over and over.
    pub fn whole(&self) -> Range<f64> {
        0.0..self.duration()
    }

    /// The lowest and the highest sample of any channel between two times in seconds, from -1
    /// to 1: for drawing the waveform. Zeros where there is no sound.
    pub fn peaks(&self, time: Range<f64>) -> (f32, f32) {
        let frame = |t: f64| ((t * self.0.sample_rate as f64).max(0.0) as usize).min(self.frames());
        let (start, end) = (frame(time.start), frame(time.end));
        let samples = &self.0.data[start * self.0.channels..end.max(start) * self.0.channels];
        let low = samples.iter().min().copied().unwrap_or(0);
        let high = samples.iter().max().copied().unwrap_or(0);
        (to_f32(low), to_f32(high))
    }

    /// The frame `index`, silence outside the sound.
    #[inline]
    pub(crate) fn frame(&self, index: i64) -> Frame {
        if index < 0 || index >= self.frames() as i64 {
            return [0.0; 2];
        }
        let index = index as usize;
        if self.0.channels == 1 {
            [to_f32(self.0.data[index]); 2]
        } else {
            [
                to_f32(self.0.data[2 * index]),
                to_f32(self.0.data[2 * index + 1]),
            ]
        }
    }
}

impl std::fmt::Debug for Sound {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sound")
            .field("duration", &self.duration())
            .field("sample_rate", &self.sample_rate())
            .field("channels", &self.channels())
            .finish()
    }
}

fn to_f32(sample: i16) -> f32 {
    sample as f32 / 32768.0
}

/// The nearest 16-bit sample; louder than the range is clamped.
pub(crate) fn to_i16(sample: f32) -> i16 {
    (sample * 32768.0).round() as i16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peaks_are_of_the_time_asked_for() {
        let sound = Sound::from_samples(4, 1, vec![0, 16384, -8192, 0, 32767, 0]).unwrap();
        assert_eq!(sound.duration(), 1.5);
        assert_eq!(sound.peaks(0.0..0.75), (-0.25, 0.5));
        assert_eq!(sound.peaks(0.75..1.0), (0.0, 0.0));
        assert_eq!(sound.peaks(-3.0..-1.0), (0.0, 0.0));
        assert_eq!(sound.peaks(9.0..10.0), (0.0, 0.0));
    }

    #[test]
    fn wrong_formats_are_refused() {
        assert!(Sound::from_samples(48000, 3, vec![]).is_err());
        assert!(Sound::from_samples(48000, 0, vec![]).is_err());
        assert!(Sound::from_samples(0, 1, vec![]).is_err());
    }
}
