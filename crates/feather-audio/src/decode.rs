use std::io::Cursor;

use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::TrackType;
use symphonia::core::io::MediaSourceStream;

use crate::sound::{to_i16, Sound};
use crate::AudioError;

/// Decodes a whole file; what it is, is found out from its content.
pub(crate) fn decode(file: &[u8]) -> Result<Sound, AudioError> {
    // The stream wants its data to live as long as anything.
    let source = Box::new(Cursor::new(file.to_vec()));
    let stream = MediaSourceStream::new(source, Default::default());
    let mut format = symphonia::default::get_probe().probe(
        &Hint::new(),
        stream,
        Default::default(),
        Default::default(),
    )?;
    let track = format
        .default_track(TrackType::Audio)
        .ok_or(AudioError::NoSound)?;
    let id = track.id;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|params| params.audio())
        .ok_or(AudioError::NoSound)?;
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(params, &AudioDecoderOptions::default())?;

    let mut format_found = None;
    let mut data = Vec::new();
    let mut packet_samples: Vec<f32> = Vec::new();
    while let Some(packet) = format.next_packet()? {
        if packet.track_id != id {
            continue;
        }
        let audio = match decoder.decode(&packet) {
            Ok(audio) => audio,
            // A damaged piece of the file: go on after it.
            Err(Error::DecodeError(e)) => {
                log::warn!("A part of a sound can't be decoded: {e}");
                continue;
            }
            Err(e) => return Err(e.into()),
        };
        let spec = (audio.spec().rate(), audio.spec().channels().count());
        if *format_found.get_or_insert(spec) != spec {
            log::warn!("A sound changes its format halfway; the rest is left out.");
            break;
        }
        packet_samples.resize(audio.samples_interleaved(), 0.0);
        audio.copy_to_slice_interleaved(&mut packet_samples);
        data.extend(packet_samples.iter().map(|&s| to_i16(s)));
    }
    let (rate, channels) = format_found.ok_or(AudioError::NoSound)?;
    Sound::from_samples(rate, channels, data)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(id: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut out = id.to_vec();
        out.extend((data.len() as u32).to_le_bytes());
        out.extend(data);
        // Chunks begin at even places.
        out.extend(vec![0; data.len() % 2]);
        out
    }

    /// A WAV file of the given kind (1: whole numbers, 3: floats).
    fn wav(kind: u16, channels: u16, bits: u16, extensible: bool, data: &[u8]) -> Vec<u8> {
        let block = channels * bits / 8;
        let mut format = Vec::new();
        format.extend(if extensible { 0xfffe } else { kind }.to_le_bytes());
        format.extend(channels.to_le_bytes());
        format.extend(44100u32.to_le_bytes());
        format.extend((44100 * block as u32).to_le_bytes());
        format.extend(block.to_le_bytes());
        format.extend(bits.to_le_bytes());
        if extensible {
            format.extend(22u16.to_le_bytes());
            format.extend(bits.to_le_bytes());
            format.extend(if channels == 1 { 4u32 } else { 3 }.to_le_bytes());
            format.extend(kind.to_le_bytes());
            format.extend(*b"\x00\x00\x00\x00\x10\x00\x80\x00\x00\xaa\x00\x38\x9b\x71");
        }
        let mut body = b"WAVE".to_vec();
        body.extend(chunk(b"fmt ", &format));
        // Of an odd length: what comes after must still be found.
        body.extend(chunk(b"junk", b"abc"));
        body.extend(chunk(b"data", data));
        chunk(b"RIFF", &body)
    }

    #[test]
    fn wav_files() {
        let floats: Vec<u8> = [0.5f32, -0.25, 2.0]
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect();
        let cases: [(Vec<u8>, usize, Vec<i16>); 6] = [
            (
                wav(1, 1, 8, false, &[128, 192, 0]),
                1,
                vec![0, 16384, -32768],
            ),
            (wav(1, 1, 16, false, &[1, 0, 0xff, 0x7f]), 1, vec![1, 32767]),
            (wav(1, 2, 16, false, &[1, 0, 0, 0x80]), 2, vec![1, -32768]),
            (wav(1, 1, 24, false, &[0, 0, 0x40]), 1, vec![16384]),
            (
                wav(1, 2, 24, true, &[0, 1, 0, 0, 0, 0xc0]),
                2,
                vec![1, -16384],
            ),
            (wav(3, 1, 32, false, &floats), 1, vec![16384, -8192, 32767]),
        ];
        for (i, (file, channels, samples)) in cases.iter().enumerate() {
            let sound = decode(file).unwrap_or_else(|e| panic!("case {i}: {e}"));
            assert_eq!(sound.sample_rate(), 44100);
            assert_eq!(sound.channels(), *channels, "case {i}");
            assert_eq!(sound.samples(), samples, "case {i}");
        }
    }

    /// 0.25 s of silence, then 0.5 s of 440 Hz on the left and, half as loud, 880 Hz on the
    /// right. Made from a WAV by Windows' encoder.
    #[test]
    fn mp3_file() {
        let sound = decode(include_bytes!("../testdata/tone.mp3")).unwrap();
        assert_eq!((sound.sample_rate(), sound.channels()), (44100, 2));
        // The encoder rounds up to whole blocks and adds some of its own.
        assert!((0.75..0.85).contains(&sound.duration()), "{sound:?}");
        assert!(sound.peaks(0.0..0.2).1 < 0.01);
        let from = (0.4 * 44100.0) as usize;
        for (side, crossings, peak) in [(0, 88, 16000), (1, 176, 8000)] {
            let samples: Vec<i16> = sound.samples()[2 * from..2 * (from + 8820)]
                .iter()
                .skip(side)
                .step_by(2)
                .copied()
                .collect();
            let ups = samples.windows(2).filter(|w| w[0] < 0 && w[1] >= 0).count();
            assert!(ups.abs_diff(crossings) <= 1, "{ups}");
            let highest = *samples.iter().max().unwrap();
            assert!(highest.abs_diff(peak) < 400, "{highest}");
        }
    }

    #[test]
    fn what_is_no_sound_fails() {
        assert!(decode(b"").is_err());
        assert!(decode(b"This is not a sound at all, only some text.").is_err());
        assert!(decode(&wav(1, 1, 16, false, &[])).is_err());
        // Cut off in the middle of its header.
        assert!(decode(&wav(1, 1, 16, false, &[1, 0])[..30]).is_err());
    }
}
