//! Sound for feather apps: several sounds played at once through a mixer, each through its own
//! effects before they are mixed.
//!
//! ```no_run
//! use feather_audio::{Audio, AudioSettings, Param, PlayOptions, Sound, TimeStretch};
//!
//! let mut audio = Audio::new(AudioSettings::default());
//! let click = Sound::decode(&std::fs::read("click.wav")?)?;
//! let song = Sound::decode(&std::fs::read("song.mp3")?)?;
//!
//! // Every `play` is another voice.
//! audio.play(&click, PlayOptions::default())?;
//! let speed = Param::new(0.5);
//! let voice = audio.play(
//!     &song,
//!     PlayOptions {
//!         effects: vec![Box::new(TimeStretch::new(speed.clone()))],
//!         ..Default::default()
//!     },
//! )?;
//! speed.set(0.7);
//! voice.set_volume(0.5);
//!
//! // Every frame:
//! audio.update();
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! The crate doesn't depend on `feather`: a sound is made of the bytes of a file, wherever they
//! come from. How it works, and why, is in `doc/archive/done-audio-plan.md`.

mod audio;
mod decode;
mod effect;
mod lowpass;
mod mixer;
mod output;
mod reader;
mod sound;
#[cfg(test)]
mod tests;
mod timestretch;
mod voice;

pub use audio::{Audio, AudioSettings, AudioStats, PlayOptions};
pub use effect::{Effect, Frame, Input, Param, MAX_BLOCK};
pub use lowpass::LowPass;
pub use sound::Sound;
pub use timestretch::TimeStretch;
pub use voice::Voice;

/// What can go wrong with sounds.
#[derive(Debug, thiserror::Error)]
pub enum AudioError {
    #[error("all {0} voices are taken")]
    TooManyVoices(usize),
    #[error("can't decode the sound: {0}")]
    Decode(#[from] symphonia::core::errors::Error),
    #[error("the file has no sound that can be decoded")]
    NoSound,
    #[error("sounds have 1 or 2 channels, not {0}")]
    Channels(usize),
    #[error("a sound can't have a sample rate of 0")]
    SampleRate,
}
