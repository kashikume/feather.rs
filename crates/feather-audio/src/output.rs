use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, ErrorKind, OutputCallbackInfo, Stream, StreamConfig};

use crate::mixer::Mixer;

/// What the stream's threads tell the app.
#[derive(Default)]
pub(crate) struct OutputShared {
    /// The stream has ended by itself.
    pub lost: AtomicBool,
    /// The longest callback, in nanoseconds, and the largest part of the time its samples last
    /// that a callback took, in millionths.
    pub longest: AtomicU64,
    pub load: AtomicU64,
    pub underruns: AtomicU64,
}

/// Opens the system's default output and plays what `mixer` makes, until the stream is dropped.
///
/// `mixer` is locked by the audio thread with `try_lock` only. The app locks it only when
/// there is no stream.
pub(crate) fn open(
    mixer: Arc<Mutex<Mixer>>,
    shared: Arc<OutputShared>,
    sample_rate: u32,
    epoch: Instant,
) -> Result<Stream, cpal::Error> {
    let device = cpal::default_host()
        .default_output_device()
        .ok_or_else(|| cpal::Error::new(ErrorKind::DeviceNotAvailable))?;
    // The system converts to what the device plays.
    let config = StreamConfig {
        channels: 2,
        sample_rate,
        buffer_size: BufferSize::Default,
    };
    let errors = shared.clone();
    let stream = device.build_output_stream(
        config,
        move |samples: &mut [f32], info: &OutputCallbackInfo| {
            let begin = Instant::now();
            let times = info.timestamp();
            let delay = times.playback.duration_since(times.callback).as_nanos() as u64;
            let at = begin.duration_since(epoch).as_nanos() as u64 + delay;
            let (frames, _) = samples.as_chunks_mut::<2>();
            match mixer.try_lock() {
                Ok(mut mixer) => mixer.render(frames, at),
                Err(_) => frames.fill([0.0; 2]),
            }
            let took = begin.elapsed().as_nanos() as u64;
            let lasts = frames.len() as u64 * 1_000_000_000 / sample_rate as u64;
            shared.longest.fetch_max(took, Ordering::Relaxed);
            shared
                .load
                .fetch_max(took * 1_000_000 / lasts.max(1), Ordering::Relaxed);
        },
        move |error| match error.kind() {
            ErrorKind::Xrun => {
                errors.underruns.fetch_add(1, Ordering::Relaxed);
            }
            ErrorKind::DeviceChanged => log::info!("Sound goes on through another output."),
            ErrorKind::RealtimeDenied => {
                log::warn!("The system refused the audio thread a high priority: {error}")
            }
            _ => {
                log::warn!("The sound output has ended: {error}");
                errors.lost.store(true, Ordering::Release);
            }
        },
        None,
    )?;
    stream.play()?;
    if let Ok(name) = device.description() {
        log::info!("Sound output: {name}, {sample_rate} Hz.");
    }
    Ok(stream)
}
