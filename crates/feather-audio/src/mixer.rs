use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;

use rtrb::{Consumer, Producer, RingBuffer};

use crate::effect::{Frame, MAX_BLOCK};
use crate::voice::VoiceCore;

/// What the app and the audio thread share of the mixer.
pub(crate) struct MixerShared {
    pub volume: AtomicU32,
    pub voices: AtomicUsize,
    pub clipped: AtomicU64,
}

/// The audio thread's side: adds up the voices. Never allocates, frees or waits.
pub(crate) struct Mixer {
    sample_rate: u32,
    shared: Arc<MixerShared>,
    voices: Vec<VoiceCore>,
    incoming: Consumer<VoiceCore>,
    /// Finished voices, for the app's thread to free.
    finished: Producer<VoiceCore>,
    scratch: Vec<Frame>,
    volume: f32,
}

/// The app's end of the mixer's queues.
pub(crate) struct Queues {
    incoming: Producer<VoiceCore>,
    finished: Consumer<VoiceCore>,
    /// Voices given to the mixer and not taken back yet: with no more than the queues hold,
    /// neither is ever full.
    given: usize,
    max: usize,
}

impl Queues {
    pub fn has_room(&mut self) -> bool {
        self.take_finished();
        self.given < self.max
    }

    /// Only when it `has_room`.
    pub fn give(&mut self, voice: VoiceCore) {
        if self.incoming.push(voice).is_ok() {
            self.given += 1;
        }
    }

    /// Frees the finished voices.
    pub fn take_finished(&mut self) {
        while self.finished.pop().is_ok() {
            self.given -= 1;
        }
    }
}

impl Mixer {
    pub fn new(
        sample_rate: u32,
        max_voices: usize,
        volume: f32,
    ) -> (Self, Queues, Arc<MixerShared>) {
        let shared = Arc::new(MixerShared {
            volume: AtomicU32::new(volume.to_bits()),
            voices: AtomicUsize::new(0),
            clipped: AtomicU64::new(0),
        });
        let (give, incoming) = RingBuffer::new(max_voices);
        let (finished, take) = RingBuffer::new(max_voices);
        let mixer = Self {
            sample_rate,
            shared: shared.clone(),
            voices: Vec::with_capacity(max_voices),
            incoming,
            finished,
            scratch: vec![[0.0; 2]; MAX_BLOCK],
            volume,
        };
        let queues = Queues {
            incoming: give,
            finished: take,
            given: 0,
            max: max_voices,
        };
        (mixer, queues, shared)
    }

    /// Fills `out`, whose first frame is heard `at` (nanoseconds since the `Audio` was made).
    pub fn render(&mut self, out: &mut [Frame], mut at: u64) {
        for block in out.chunks_mut(MAX_BLOCK) {
            self.render_block(block, at);
            at += block.len() as u64 * 1_000_000_000 / self.sample_rate as u64;
        }
        self.shared
            .voices
            .store(self.voices.len(), Ordering::Relaxed);
    }

    #[allow(clippy::manual_clamp)] // `clamp` would let NaN through.
    fn render_block(&mut self, out: &mut [Frame], at: u64) {
        out.fill([0.0; 2]);
        while self.voices.len() < self.voices.capacity() {
            let Ok(voice) = self.incoming.pop() else {
                break;
            };
            self.voices.push(voice);
        }
        let mut i = 0;
        while i < self.voices.len() {
            if self.voices[i].mix(out, &mut self.scratch, at) {
                i += 1;
            } else if let Err(rtrb::PushError::Full(voice)) =
                self.finished.push(self.voices.swap_remove(i))
            {
                // Can't happen (`Queues::given`). Leaking is better than freeing here.
                std::mem::forget(voice);
            }
        }

        let target = f32::from_bits(self.shared.volume.load(Ordering::Relaxed)).max(0.0);
        let step = (target - self.volume) / out.len() as f32;
        let mut clipped = 0;
        for sample in out.iter_mut() {
            self.volume += step;
            for value in sample {
                *value *= self.volume;
                if value.abs() > 1.0 {
                    clipped += 1;
                }
                *value = value.max(-1.0).min(1.0);
            }
        }
        self.volume = target;
        if clipped > 0 {
            self.shared.clipped.fetch_add(clipped, Ordering::Relaxed);
        }
    }
}
