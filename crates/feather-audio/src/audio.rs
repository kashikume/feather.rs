use std::cell::RefCell;
use std::ops::Range;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cpal::Stream;

use crate::effect::{Effect, Frame};
use crate::mixer::{Mixer, MixerShared, Queues};
use crate::output::{self, OutputShared};
use crate::reader::Reader;
use crate::sound::Sound;
use crate::voice::{Voice, VoiceCore, VoiceShared};
use crate::AudioError;

/// How long to wait before trying again to open an output.
const RETRY: Duration = Duration::from_secs(2);
/// Without an output, the most time the voices move by in one `update`.
const MAX_SILENT_STEP: f64 = 0.25;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AudioSettings {
    /// Sounds are mixed at this rate; those with another are converted.
    pub sample_rate: u32,
    /// How many sounds can play at once.
    pub max_voices: usize,
    /// The volume of everything (`Audio::set_volume`).
    pub volume: f32,
}

impl Default for AudioSettings {
    fn default() -> Self {
        Self {
            sample_rate: 48000,
            max_voices: 64,
            volume: 1.0,
        }
    }
}

/// How a sound is played (`Audio::play`). By default: once, from its beginning, as it is.
pub struct PlayOptions {
    /// Where to start, in seconds. Before 0 is silence: -2 begins the sound in 2 seconds.
    pub start: f64,
    /// A part of the sound, from and to in seconds, that is played over and over once the voice
    /// gets there. `Sound::whole` for all of it.
    pub region: Option<Range<f64>>,
    pub volume: f32,
    /// From -1 (left) to 1 (right).
    pub pan: f32,
    /// Wait for `Voice::resume`.
    pub paused: bool,
    /// What the sound goes through, in this order, before it is mixed.
    pub effects: Vec<Box<dyn Effect>>,
}

impl Default for PlayOptions {
    fn default() -> Self {
        Self {
            start: 0.0,
            region: None,
            volume: 1.0,
            pan: 0.0,
            paused: false,
            effects: Vec::new(),
        }
    }
}

/// How the mixer is doing (`Audio::stats`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AudioStats {
    /// Voices now in the mixer, also paused ones.
    pub voices: usize,
    /// Samples cut off since the start because the voices together were too loud.
    pub clipped: u64,
    /// The longest time the audio thread took to mix, in seconds.
    pub longest_mix: f32,
    /// The largest part of the time it has that it took. Above 1, the sound breaks.
    pub load: f32,
    /// How often the system ran out of samples to play, where it tells.
    pub underruns: u64,
    /// Whether there is an output. Without one voices move on, silently.
    pub output: bool,
}

/// Plays sounds: any number at once, mixed into the system's default output.
///
/// Mixing happens on a thread of the system's. Call `update` every frame, `suspend` when the app
/// goes to the background and `resume` when it comes back.
pub struct Audio {
    settings: AudioSettings,
    // Before the mixer: the stream uses it.
    stream: Option<Stream>,
    mixer: Arc<Mutex<Mixer>>,
    mixer_shared: Arc<MixerShared>,
    output_shared: Arc<OutputShared>,
    queues: RefCell<Queues>,
    /// Times are measured from here.
    epoch: Instant,
    /// Whether an output is wanted at all.
    audible: bool,
    suspended: bool,
    last_try: Instant,
    last_update: Instant,
}

impl Audio {
    /// Opens the default output. When there is none, this is logged and the voices move on
    /// silently, until `update` finds one.
    pub fn new(settings: AudioSettings) -> Self {
        let mut audio = Self::silent(settings);
        audio.audible = true;
        audio.open();
        audio
    }

    /// Never opens an output: the voices move on by the clock in `update`, or by what is taken
    /// with `render`. For tests, and for mixing into a file.
    pub fn silent(settings: AudioSettings) -> Self {
        let settings = AudioSettings {
            sample_rate: settings.sample_rate.max(1),
            ..settings
        };
        let (mixer, queues, mixer_shared) =
            Mixer::new(settings.sample_rate, settings.max_voices, settings.volume);
        let now = Instant::now();
        Self {
            settings,
            stream: None,
            mixer: Arc::new(Mutex::new(mixer)),
            mixer_shared,
            output_shared: Arc::default(),
            queues: RefCell::new(queues),
            epoch: now,
            audible: false,
            suspended: false,
            last_try: now,
            last_update: now,
        }
    }

    pub fn settings(&self) -> &AudioSettings {
        &self.settings
    }

    /// Starts playing `sound`, over those already playing. The voice returned can be dropped
    /// when nothing more is wanted of it (see `Voice`).
    pub fn play(&self, sound: &Sound, options: PlayOptions) -> Result<Voice, AudioError> {
        let mut queues = self.queues.borrow_mut();
        if !queues.has_room() {
            return Err(AudioError::TooManyVoices(self.settings.max_voices));
        }
        let start = if options.start.is_finite() {
            options.start
        } else {
            0.0
        };
        let rate = self.settings.sample_rate;
        let shared = Arc::new(VoiceShared::new(
            options.volume,
            options.pan,
            options.paused,
            start,
        ));
        shared.set_region(sound, options.region);
        let reader = Reader::new(sound.clone(), shared.clone(), rate, start);
        let core = VoiceCore::new(shared.clone(), reader, options.effects, rate, start);
        queues.give(core);
        Ok(Voice::new(shared, sound.clone(), self.epoch))
    }

    /// The volume of everything: 1 leaves it as it is.
    pub fn set_volume(&mut self, volume: f32) {
        self.settings.volume = volume;
        self.mixer_shared
            .volume
            .store(volume.to_bits(), Ordering::Relaxed);
    }

    /// Call it every frame: frees finished voices, and opens an output again after one was
    /// lost (headphones unplugged).
    pub fn update(&mut self) {
        self.queues.get_mut().take_finished();
        let now = Instant::now();
        let passed = (now - self.last_update).as_secs_f64();
        self.last_update = now;
        if self.suspended {
            return;
        }
        if self.output_shared.lost.swap(false, Ordering::Acquire) {
            self.stream = None;
            self.open();
        } else if self.audible && self.stream.is_none() && now - self.last_try > RETRY {
            self.open();
        }
        if self.stream.is_none() {
            let mut frames =
                (passed.min(MAX_SILENT_STEP) * self.settings.sample_rate as f64).round() as usize;
            let mut nowhere = [[0.0; 2]; 256];
            while frames > 0 {
                let count = frames.min(nowhere.len());
                self.render(&mut nowhere[..count]);
                frames -= count;
            }
        }
    }

    /// The app goes to the background: silence, and the output is closed. The voices stay where
    /// they are.
    pub fn suspend(&mut self) {
        self.suspended = true;
        self.stream = None;
    }

    /// The app is back: the voices go on.
    pub fn resume(&mut self) {
        if std::mem::take(&mut self.suspended) {
            self.last_update = Instant::now();
            if self.audible {
                self.open();
            }
        }
    }

    /// Mixes the next frames into `out` instead of playing them, as if they were heard now.
    /// Silence when there is an output, which takes them itself.
    pub fn render(&mut self, out: &mut [Frame]) {
        if self.stream.is_some() {
            out.fill([0.0; 2]);
            return;
        }
        let at = self.epoch.elapsed().as_nanos() as u64;
        self.mixer.lock().unwrap().render(out, at);
    }

    pub fn stats(&self) -> AudioStats {
        let output = &self.output_shared;
        AudioStats {
            voices: self.mixer_shared.voices.load(Ordering::Relaxed),
            clipped: self.mixer_shared.clipped.load(Ordering::Relaxed),
            longest_mix: output.longest.load(Ordering::Relaxed) as f32 / 1e9,
            load: output.load.load(Ordering::Relaxed) as f32 / 1e6,
            underruns: output.underruns.load(Ordering::Relaxed),
            output: self.stream.is_some(),
        }
    }

    fn open(&mut self) {
        let first = self.last_try == self.epoch;
        self.last_try = Instant::now();
        self.output_shared.lost.store(false, Ordering::Relaxed);
        match output::open(
            self.mixer.clone(),
            self.output_shared.clone(),
            self.settings.sample_rate,
            self.epoch,
        ) {
            Ok(stream) => self.stream = Some(stream),
            // Tried again and again: said once.
            Err(e) if first => log::warn!("No sound output: {e}"),
            Err(e) => log::debug!("Still no sound output: {e}"),
        }
    }
}
