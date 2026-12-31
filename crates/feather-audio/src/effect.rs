use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

/// A stereo sample: left, right. 1.0 is the loudest the output can play.
pub type Frame = [f32; 2];

/// The most frames an effect is asked for at once.
pub const MAX_BLOCK: usize = 512;

/// Where an effect takes its input from: the sound, or the effect before it.
pub trait Input {
    /// Fills `out`, of any length. Returns how many frames were read; fewer than asked: the
    /// sound has ended.
    fn read(&mut self, out: &mut [Frame]) -> usize;
}

/// What a voice's sound goes through before it is mixed (`PlayOptions::effects`).
///
/// An effect takes its input itself, as much as it needs: one that changes the loudness reads
/// as many frames as it writes, one that slows down reads fewer, an echo writes on after its
/// input has ended.
///
/// `process` and `reset` are called on the audio thread, which must never wait: no allocating or
/// freeing memory, no locks, no files, no logging. Allocate in `prepare`, and take what the app
/// changes from `Param`s.
pub trait Effect: Send {
    /// Called once, on the app's thread, before anything else.
    fn prepare(&mut self, _sample_rate: u32) {}

    /// Fills `out` (at most `MAX_BLOCK` frames; what is in it has no meaning), and returns how
    /// many frames it wrote. Fewer than asked: the effect has ended, its tail included, and
    /// isn't called again until `reset`.
    fn process(&mut self, input: &mut dyn Input, out: &mut [Frame]) -> usize;

    /// The voice moved elsewhere in the sound: forget what was read.
    fn reset(&mut self) {}

    /// How many input frames are taken for an output frame now (0.5 at half the speed).
    fn rate(&self) -> f64 {
        1.0
    }

    /// How many input frames were read and not heard in the output yet. With `rate`, it tells
    /// which place in the sound is heard (`Voice::position`).
    fn pending(&self) -> f64 {
        0.0
    }
}

/// A number shared by the app and an effect: clones are the same number. Changing it never
/// waits, and one can drive the effects of several voices.
#[derive(Clone, Debug)]
pub struct Param(Arc<AtomicU32>);

impl Param {
    pub fn new(value: f32) -> Self {
        Self(Arc::new(AtomicU32::new(value.to_bits())))
    }

    pub fn get(&self) -> f32 {
        f32::from_bits(self.0.load(Ordering::Relaxed))
    }

    pub fn set(&self, value: f32) {
        self.0.store(value.to_bits(), Ordering::Relaxed);
    }
}
