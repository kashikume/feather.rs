use std::f64::consts::PI;
use std::time::{Duration, Instant};

use super::*;

const RATE: u32 = 48000;

fn audio() -> Audio {
    Audio::silent(AudioSettings::default())
}

/// `frames` frames of a mono sound at the mixer's rate, every one `value`.
fn constant(value: i16, frames: usize) -> Sound {
    Sound::from_samples(RATE, 1, vec![value; frames]).unwrap()
}

/// A mono sine of half the full loudness.
fn sine(rate: u32, hz: f64, seconds: f64) -> Sound {
    let samples = (0..(seconds * rate as f64) as usize)
        .map(|i| ((i as f64 / rate as f64 * hz * 2.0 * PI).sin() * 16384.0) as i16)
        .collect();
    Sound::from_samples(rate, 1, samples).unwrap()
}

/// Every sample tells its place.
fn ramp(frames: usize) -> Sound {
    Sound::from_samples(RATE, 1, (0..frames).map(|i| i as i16).collect()).unwrap()
}

fn render(audio: &mut Audio, frames: usize) -> Vec<Frame> {
    let mut out = vec![[9.0; 2]; frames];
    // As irregular as outputs may ask.
    let mut rest = &mut out[..];
    for size in [100, 1, 700, 480, 33].into_iter().cycle() {
        if rest.is_empty() {
            break;
        }
        let size = size.min(rest.len());
        let (now, later) = std::mem::take(&mut rest).split_at_mut(size);
        audio.render(now);
        rest = later;
    }
    out
}

fn left(frames: &[Frame]) -> Vec<f32> {
    frames.iter().map(|f| f[0]).collect()
}

fn rms(samples: &[f32]) -> f32 {
    (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
}

/// Counts the crossings of zero going up.
fn pitch(samples: &[f32]) -> f64 {
    let ups: Vec<usize> = (1..samples.len())
        .filter(|&i| samples[i - 1] < 0.0 && samples[i] >= 0.0)
        .collect();
    (ups.len() - 1) as f64 * RATE as f64 / (ups[ups.len() - 1] - ups[0]) as f64
}

fn largest_step(samples: &[f32]) -> f32 {
    samples
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0, f32::max)
}

#[test]
fn sounds_add_up_and_end_on_their_last_sample() {
    let mut audio = audio();
    let long = audio
        .play(&constant(8192, 1000), Default::default())
        .unwrap();
    let short = audio
        .play(&constant(4096, 600), Default::default())
        .unwrap();
    let out = left(&render(&mut audio, 1200));
    assert!(out[..600].iter().all(|&s| s == 0.375));
    assert!(out[600..1000].iter().all(|&s| s == 0.25));
    assert!(out[1000..].iter().all(|&s| s == 0.0));
    assert!(long.is_finished() && short.is_finished());
    assert_eq!(audio.stats().voices, 0);
}

#[test]
fn one_sound_plays_over_itself() {
    let mut audio = audio();
    let sound = constant(4096, 1000);
    for _ in 0..3 {
        audio.play(&sound, Default::default()).unwrap();
    }
    assert_eq!(left(&render(&mut audio, 10)), [0.375; 10]);
    assert_eq!(audio.stats().voices, 3);
}

#[test]
fn too_loud_is_clamped_and_counted() {
    let mut audio = audio();
    for _ in 0..2 {
        audio
            .play(&constant(-30000, 100), Default::default())
            .unwrap();
    }
    let out = render(&mut audio, 200);
    assert!(out[..100].iter().all(|f| *f == [-1.0; 2]));
    assert_eq!(audio.stats().clipped, 200);
}

#[test]
fn volume_and_pan() {
    let mut audio = audio();
    let options = PlayOptions {
        volume: 0.5,
        pan: -0.5,
        ..Default::default()
    };
    let voice = audio.play(&constant(16384, 5000), options).unwrap();
    assert_eq!(render(&mut audio, 1)[0], [0.25, 0.125]);
    voice.set_volume(1.0);
    voice.set_pan(1.0);
    let out = render(&mut audio, 2000);
    let last = out[1999];
    assert!(last[0].abs() < 1e-5 && (last[1] - 0.5).abs() < 1e-5);
    assert!(largest_step(&left(&out)) < 0.01, "no jump");
    audio.set_volume(0.0);
    assert!(render(&mut audio, 1000)[999][1].abs() < 1e-5);
}

#[test]
fn stereo_keeps_its_sides() {
    let mut audio = audio();
    let sound = Sound::from_samples(RATE, 2, vec![16384, -8192, 0, 4096]).unwrap();
    audio.play(&sound, Default::default()).unwrap();
    let out = render(&mut audio, 3);
    assert_eq!(out, [[0.5, -0.25], [0.0, 0.125], [0.0, 0.0]]);
}

#[test]
fn another_sample_rate_keeps_pitch_length_and_loudness() {
    for (rate, hz) in [
        (44100, 1000.0),
        (44100, 9000.0),
        (22050, 440.0),
        (96000, 440.0),
    ] {
        let mut audio = audio();
        let voice = audio
            .play(&sine(rate, hz, 1.0), Default::default())
            .unwrap();
        let out = left(&render(&mut audio, 47990));
        assert!(!voice.is_finished());
        let out = &out[100..47800];
        assert!(
            (pitch(out) - hz).abs() < hz * 0.001,
            "{rate}: {}",
            pitch(out)
        );
        let loud = rms(out) / (0.5 / 2f32.sqrt());
        assert!((loud - 1.0).abs() < 0.03, "{rate} {hz}: {loud}");
        render(&mut audio, 20);
        assert!(voice.is_finished());
    }
}

/// What a lower rate can't hold doesn't come back as another tone.
#[test]
fn too_high_tones_are_filtered_out() {
    let mut audio = audio();
    audio
        .play(&sine(96000, 40000.0, 0.5), Default::default())
        .unwrap();
    assert!(rms(&left(&render(&mut audio, 20000))[100..]) < 0.01);
}

#[test]
fn a_region_loops_without_a_gap() {
    let mut audio = audio();
    let sound = ramp(1000);
    let at = |frame: usize| frame as f64 / RATE as f64;
    let options = PlayOptions {
        region: Some(at(200)..at(500)),
        ..Default::default()
    };
    let voice = audio.play(&sound, options).unwrap();
    let out = left(&render(&mut audio, 2000));
    for (i, s) in out.iter().enumerate() {
        let expected = if i < 500 { i } else { 200 + (i - 200) % 300 };
        assert_eq!((s * 32768.0).round() as usize, expected, "at {i}");
    }
    voice.set_region(None);
    render(&mut audio, 1000);
    assert!(voice.is_finished());
}

/// At another rate the loop doesn't fall on whole frames: a sine must go on through it.
#[test]
fn a_converted_loop_has_no_gap() {
    let mut audio = audio();
    let sound = sine(44100, 440.0, 0.5);
    let options = PlayOptions {
        region: Some(sound.whole()),
        ..Default::default()
    };
    let _voice = audio.play(&sound, options).unwrap();
    let out = left(&render(&mut audio, 100_000));
    let steepest = (0.5 * 2.0 * PI * 440.0 / RATE as f64) as f32;
    assert!(largest_step(&out[100..]) < steepest * 1.05);
}

#[test]
fn before_the_start_is_silence() {
    let mut audio = audio();
    let options = PlayOptions {
        start: -0.01,
        ..Default::default()
    };
    audio.play(&constant(16384, 100), options).unwrap();
    let out = left(&render(&mut audio, 600));
    assert!(out[..480].iter().all(|&s| s == 0.0));
    assert!(out[480..580].iter().all(|&s| s == 0.5));
    assert!(out[580..].iter().all(|&s| s == 0.0));
}

#[test]
fn pausing_fades_and_loses_nothing() {
    let mut audio = audio();
    let voice = audio
        .play(&constant(16384, 10_000), Default::default())
        .unwrap();
    render(&mut audio, 1000);
    voice.pause();
    let out = left(&render(&mut audio, 1000));
    assert!(largest_step(&out) < 0.01);
    assert_eq!(out[999], 0.0);
    render(&mut audio, 50_000);
    voice.resume();
    let out = left(&render(&mut audio, 1000));
    assert!(largest_step(&out) < 0.01);
    assert_eq!(out[999], 0.5);
    // 10,000 frames in all: 1000, the fade's 240, 1000, and the rest.
    render(&mut audio, 10_000 - 2241);
    assert!(!voice.is_finished());
    render(&mut audio, 2);
    assert!(voice.is_finished());
}

#[test]
fn moving_and_stopping_fade() {
    let mut audio = audio();
    let voice = audio
        .play(&constant(16384, 48000), Default::default())
        .unwrap();
    render(&mut audio, 1000);
    voice.seek(0.5);
    let out = left(&render(&mut audio, 1000));
    assert!(largest_step(&out) < 0.01);
    assert!(out.iter().any(|&s| s < 0.01));
    assert!((voice.position_since_epoch(audio_time(&voice)) - (0.5 + 760.0 / 48000.0)).abs() < 1e-3);
    voice.stop();
    let out = left(&render(&mut audio, 1000));
    assert!(largest_step(&out) < 0.01);
    assert!(voice.is_finished());
}

/// When the last frame rendered ends, in the voice's time.
fn audio_time(voice: &Voice) -> f64 {
    voice.heard().at as f64 / 1e9
}

#[test]
fn a_paused_voice_waits_for_its_first_sample() {
    let mut audio = audio();
    let options = PlayOptions {
        paused: true,
        ..Default::default()
    };
    let voice = audio.play(&constant(16384, 100), options).unwrap();
    assert!(render(&mut audio, 1000).iter().all(|f| *f == [0.0; 2]));
    voice.resume();
    assert_eq!(render(&mut audio, 1)[0], [0.5; 2]);
}

#[test]
fn dropping_a_voice_stops_only_what_would_never_end() {
    let mut audio = audio();
    let sound = constant(1, 10_000);
    let looped = PlayOptions {
        region: Some(sound.whole()),
        ..Default::default()
    };
    let looped = audio.play(&sound, looped).unwrap();
    let paused = audio.play(&sound, Default::default()).unwrap();
    paused.pause();
    drop(audio.play(&sound, Default::default()).unwrap());
    render(&mut audio, 1000);
    assert_eq!(audio.stats().voices, 3);
    drop(looped);
    drop(paused);
    render(&mut audio, 1000);
    assert_eq!(audio.stats().voices, 1);
}

#[test]
fn voices_are_limited_and_come_back() {
    let mut audio = Audio::silent(AudioSettings {
        max_voices: 2,
        ..Default::default()
    });
    let sound = constant(1, 100);
    for _ in 0..3 {
        audio.play(&sound, Default::default()).unwrap();
        audio.play(&sound, Default::default()).unwrap();
        assert!(matches!(
            audio.play(&sound, Default::default()),
            Err(AudioError::TooManyVoices(2))
        ));
        render(&mut audio, 200);
    }
}

#[test]
fn without_an_output_time_passes_anyway() {
    let mut audio = audio();
    let voice = audio.play(&constant(1, 480), Default::default()).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    audio.suspend();
    audio.update();
    assert!(!voice.is_finished());
    audio.resume();
    std::thread::sleep(std::time::Duration::from_millis(20));
    audio.update();
    assert!(voice.is_finished());
}

// --- Effects ---

/// Reads half as many frames as it writes: every one twice.
#[derive(Default)]
struct Twice(Option<Frame>);

impl Effect for Twice {
    fn process(&mut self, input: &mut dyn Input, out: &mut [Frame]) -> usize {
        for (i, frame) in out.iter_mut().enumerate() {
            *frame = match self.0.take() {
                Some(again) => again,
                None => {
                    let mut read = [[0.0; 2]];
                    if input.read(&mut read) == 0 {
                        return i;
                    }
                    self.0 = Some(read[0]);
                    read[0]
                }
            };
        }
        out.len()
    }

    fn reset(&mut self) {
        self.0 = None;
    }

    fn rate(&self) -> f64 {
        0.5
    }

    fn pending(&self) -> f64 {
        if self.0.is_some() {
            0.5
        } else {
            0.0
        }
    }
}

/// Goes on for 100 frames after its input.
struct Tail(usize);

impl Effect for Tail {
    fn process(&mut self, input: &mut dyn Input, out: &mut [Frame]) -> usize {
        let read = input.read(out);
        let tail = self.0.min(out.len() - read);
        out[read..read + tail].fill([0.25; 2]);
        self.0 -= tail;
        read + tail
    }
}

/// Holds back the input by 480 frames.
struct Delay {
    held: std::collections::VecDeque<Frame>,
}

impl Effect for Delay {
    fn prepare(&mut self, _: u32) {
        self.held.extend([[0.0; 2]; 480]);
    }

    fn process(&mut self, input: &mut dyn Input, out: &mut [Frame]) -> usize {
        let read = input.read(out);
        for frame in &mut out[..read] {
            self.held.push_back(*frame);
            *frame = self.held.pop_front().unwrap();
        }
        read
    }

    fn pending(&self) -> f64 {
        480.0
    }
}

fn through(effects: Vec<Box<dyn Effect>>) -> PlayOptions {
    PlayOptions {
        effects,
        ..Default::default()
    }
}

#[test]
fn effects_may_read_less_than_they_write() {
    let mut audio = audio();
    let voice = audio
        .play(&ramp(1000), through(vec![Box::new(Twice::default())]))
        .unwrap();
    let out = left(&render(&mut audio, 2000));
    for (i, s) in out.iter().enumerate() {
        assert_eq!((s * 32768.0).round() as usize, i / 2);
    }
    render(&mut audio, 1);
    assert!(voice.is_finished());
}

#[test]
fn effects_go_in_order_and_may_have_a_tail() {
    let mut audio = audio();
    audio
        .play(
            &constant(16384, 300),
            through(vec![Box::new(Tail(100)), Box::new(Twice::default())]),
        )
        .unwrap();
    let out = left(&render(&mut audio, 1000));
    assert!(out[..600].iter().all(|&s| s == 0.5));
    assert!(out[600..800].iter().all(|&s| s == 0.25), "twice the tail");
    assert!(out[800..].iter().all(|&s| s == 0.0));
}

#[test]
fn moving_resets_effects() {
    let mut audio = audio();
    let voice = audio
        .play(&ramp(30000), through(vec![Box::new(Twice::default())]))
        .unwrap();
    render(&mut audio, 1001);
    voice.seek(0.5);
    let out = left(&render(&mut audio, 2000));
    // 24000 + (2000 - the fade) / 2.
    assert_eq!((out[1999] * 32768.0).round(), 24000.0 + 879.0);
}

#[test]
fn position_goes_through_the_chain() {
    let mut audio = audio();
    let effects: Vec<Box<dyn Effect>> = vec![
        Box::new(Twice::default()),
        Box::new(Delay {
            held: Default::default(),
        }),
        Box::new(Twice::default()),
    ];
    let voice = audio.play(&constant(1, 48000), through(effects)).unwrap();
    render(&mut audio, 4001);
    // A quarter of the speed; 480 frames held back at half the speed.
    let heard = voice.heard();
    let expected = (4001.0 / 4.0 - 240.0) / 48000.0;
    assert!((heard.position - expected).abs() < 1e-9, "{heard:?}");
    assert_eq!(heard.rate, 0.25);
}

/// Plays 2 s in frames of a 60 Hz display, one of them begun 30 ms late, and gives the positions
/// for the moments `asked` makes of each frame's even one and the one it is begun at.
fn frame_positions(speed: f32, asked: impl Fn(f64, f64) -> f64) -> Vec<f64> {
    let mut audio = audio();
    let options = PlayOptions {
        effects: vec![Box::new(TimeStretch::new(Param::new(speed)))],
        ..Default::default()
    };
    let voice = audio.play(&constant(1, 48000 * 3), options).unwrap();
    let mut out = [[0.0; 2]; 480];
    audio.render(&mut out);
    let first = audio_time(&voice);
    // `render` takes the real time for the time of what it makes; here a block lasts 10 ms.
    let mut heard = voice.heard();
    let (start, step) = (heard.position, 0.01 * speed as f64);
    let mut blocks = 0;
    (0..120)
        .map(|frame| {
            let even = frame as f64 / 60.0;
            let begun = even + if frame == 60 { 0.03 } else { 0.0 };
            // The audio thread goes on by itself, about 30 ms ahead of what is heard.
            while (blocks as f64) * 0.01 < begun + 0.03 {
                blocks += 1;
                heard.position = start + blocks as f64 * step;
                heard.at = ((first + blocks as f64 * 0.01) * 1e9) as u64;
            }
            voice.set_heard(heard);
            voice.position_since_epoch(first + asked(even, begun))
        })
        .collect()
}

/// The steps from one position to the next, in frames of 60 Hz at full speed.
fn steps(positions: &[f64]) -> Vec<f64> {
    positions.windows(2).map(|p| (p[1] - p[0]) * 60.0).collect()
}

#[test]
fn a_frame_held_up_does_not_move_the_position_of_its_moment() {
    for speed in [1.0, 0.5] {
        let even = steps(&frame_positions(speed, |even, _| even));
        for step in &even {
            assert!((step / speed as f64 - 1.0).abs() < 0.01, "{even:?}");
        }
        // The moment it is begun at: a jump, and then nearly nothing.
        let uneven = steps(&frame_positions(speed, |_, begun| begun));
        assert!(uneven[59] / speed as f64 > 2.5, "{uneven:?}");
        assert!(uneven[60] / speed as f64 <= 0.0, "{uneven:?}");
    }
}

#[test]
fn earlier_and_equal_moments_do_not_move_the_position() {
    let mut audio = audio();
    let voice = audio.play(&constant(1, 48000), Default::default()).unwrap();
    render(&mut audio, 480);
    let at = audio_time(&voice);
    let first = voice.position_since_epoch(at);
    assert_eq!(voice.position_since_epoch(at), first);
    assert_eq!(voice.position_since_epoch(at - 0.004), first);
    // Not counted twice.
    let later = voice.position_since_epoch(at + 0.01);
    assert!((later - first - 0.01).abs() < 1e-9, "{first} {later}");
    // Moved elsewhere, it is there at once, also for an earlier moment.
    voice.seek(0.5);
    render(&mut audio, 4800);
    let moved = voice.position_since_epoch(at + 0.005);
    assert!(moved > 0.4, "{moved}");
}

#[test]
fn an_earlier_moment_does_not_go_back_round_a_region() {
    let mut audio = audio();
    let options = PlayOptions {
        region: Some(0.0..0.5),
        ..Default::default()
    };
    let voice = audio.play(&constant(1, 48000), options).unwrap();
    render(&mut audio, 480);
    let at = audio_time(&voice);
    let mut heard = voice.heard();
    // Heard at `at`: 1 ms after the start, gone round.
    heard.position = 0.001;
    heard.looped = true;
    voice.set_heard(heard);
    let first = voice.position_since_epoch(at);
    assert!((first - 0.001).abs() < 1e-6, "{first}");
    // 4 ms earlier it was 3 ms before the end.
    assert_eq!(voice.position_since_epoch(at - 0.004), first);
    let later = voice.position_since_epoch(at + 0.01);
    assert!((later - first - 0.01).abs() < 1e-9, "{first} {later}");
}

#[test]
fn moments_are_those_of_the_system() {
    let mut audio = audio();
    let voice = audio.play(&constant(1, 48000), Default::default()).unwrap();
    render(&mut audio, 480);
    let now = Instant::now();
    let first = voice.position_at(now);
    let later = voice.position_at(now + Duration::from_millis(20));
    assert!((later - first - 0.02).abs() < 1e-3, "{first} {later}");
    // Before the sound was opened at all.
    assert_eq!(voice.position_at(now - Duration::from_secs(1)), later);
}

#[test]
fn position_moves_smoothly_and_wraps() {
    let mut audio = audio();
    let sound = constant(1, 48000);
    let options = PlayOptions {
        region: Some(0.0..0.5),
        ..Default::default()
    };
    let voice = audio.play(&sound, options).unwrap();
    let mut out = [[0.0; 2]; 480];
    let mut last = 0.0;
    let mut wraps = 0;
    for _ in 0..120 {
        audio.render(&mut out);
        let at = audio_time(&voice);
        // The block just rendered is being heard.
        for part in 0..4 {
            let position = voice.position_since_epoch(at - 0.01 + part as f64 * 0.0025);
            assert!((0.0..0.5).contains(&position), "{position}");
            wraps += usize::from(position < last - 0.25);
            last = position;
        }
    }
    assert!(wraps >= 2, "{wraps}");
}

#[test]
fn low_pass_takes_out_the_high() {
    let heard = |hz: f64, cutoff: f32| {
        let mut audio = audio();
        let effect = LowPass::new(Param::new(cutoff));
        audio
            .play(&sine(RATE, hz, 0.5), through(vec![Box::new(effect)]))
            .unwrap();
        rms(&left(&render(&mut audio, 20000))[2000..]) / (0.5 / 2f32.sqrt())
    };
    assert!((heard(100.0, 1000.0) - 1.0).abs() < 0.02);
    assert!((heard(1000.0, 1000.0) - 0.707).abs() < 0.02);
    // Two octaves up: a sixteenth.
    assert!((heard(4000.0, 1000.0) - 0.0625).abs() < 0.01);
    assert!((heard(4000.0, f32::INFINITY) - 1.0).abs() < 0.001);
}

// --- TimeStretch ---

/// All of `sound` at `speed`.
fn stretched(sound: &Sound, effect: TimeStretch) -> Vec<f32> {
    let mut audio = audio();
    let voice = audio.play(sound, through(vec![Box::new(effect)])).unwrap();
    let mut out = Vec::new();
    while !voice.is_finished() {
        out.extend(left(&render(&mut audio, 480)));
    }
    out
}

#[test]
fn stretching_keeps_the_pitch_and_the_loudness() {
    for hz in [82.4, 440.0, 1975.5] {
        let sound = sine(RATE, hz, 1.0);
        for speed in [0.2, 0.23, 0.37, 0.5, 0.8, 0.98, 1.3, 2.0] {
            let out = stretched(&sound, TimeStretch::new(Param::new(speed)));
            let length = 48000.0 / speed;
            assert!(
                (out.len() as f32 - length).abs() <= 481.0,
                "{speed}: {}",
                out.len()
            );
            // All but how it ends.
            let out = &out[2000..out.len() - 2400];
            let heard = pitch(out);
            assert!((heard - hz).abs() < hz * 0.01, "{hz} at {speed}: {heard}");
            for (i, part) in out.as_chunks::<2400>().0.iter().enumerate() {
                let loud = rms(part) / (0.5 / 2f32.sqrt());
                assert!((loud - 1.0).abs() < 0.06, "{hz} at {speed}: {loud} at {i}");
            }
        }
    }
}

/// Sounds shorter than a frame, or than what it is searched in.
#[test]
fn short_sounds_can_be_stretched() {
    for frames in [0, 1, 100, 1919, 1920, 1921, 2500, 5000] {
        for speed in [0.2, 0.9, 1.0, 1.1, 2.0] {
            let out = stretched(
                &constant(16384, frames),
                TimeStretch::new(Param::new(speed)),
            );
            let length = frames as f32 / speed;
            assert!(
                (out.len() as f32 - length).abs() <= 481.0,
                "{frames} at {speed}"
            );
        }
    }
}

/// What the fitting is for: without it, tones partly cancel out.
#[test]
fn plain_overlapping_loses_loudness() {
    let sound = sine(RATE, 440.0, 1.0);
    let effect = TimeStretch::new(Param::new(0.37)).with_search(0.0);
    let out = stretched(&sound, effect);
    let quietest = out[2000..out.len() - 4000]
        .as_chunks::<480>()
        .0
        .iter()
        .map(|part| rms(part))
        .fold(1.0, f32::min);
    assert!(quietest < 0.2, "{quietest}");
}

#[test]
fn full_speed_changes_nothing() {
    // Noise: nothing in it repeats.
    let mut seed = 1u32;
    let noise = (0..20000)
        .map(|_| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 17) as i16
        })
        .collect();
    let sound = Sound::from_samples(RATE, 1, noise).unwrap();
    let out = stretched(&sound, TimeStretch::new(Param::new(1.0)));
    for (i, s) in out.iter().enumerate() {
        assert_eq!(*s, sound.frame(i as i64)[0], "at {i}");
    }
}

#[test]
fn changing_the_speed_does_not_jump() {
    let mut audio = audio();
    let speed = Param::new(1.0);
    let voice = audio
        .play(
            &sine(RATE, 440.0, 3.0),
            through(vec![Box::new(TimeStretch::new(speed.clone()))]),
        )
        .unwrap();
    let mut out = Vec::new();
    for value in [1.0, 0.5, 0.7, 0.2, 2.0, 1.0, f32::NAN, 0.0, 0.33] {
        speed.set(value);
        out.extend(left(&render(&mut audio, 9000)));
    }
    assert!(!voice.is_finished());
    let steepest = (0.5 * 2.0 * PI * 440.0 / RATE as f64) as f32;
    assert!(largest_step(&out) < steepest * 1.1);
}

/// The place that is heard, whatever was read ahead.
#[test]
fn a_stretched_position_is_the_one_heard() {
    let mut audio = audio();
    let speed = Param::new(0.5);
    let voice = audio
        .play(
            &sine(44100, 440.0, 4.0),
            through(vec![Box::new(TimeStretch::new(speed.clone()))]),
        )
        .unwrap();
    render(&mut audio, 48000);
    let heard = voice.heard();
    assert!((heard.position - 0.5).abs() < 1e-3, "{heard:?}");
    assert_eq!(heard.rate, 0.5);
    voice.seek(2.0);
    render(&mut audio, 48240);
    let heard = voice.heard();
    assert!((heard.position - 2.5).abs() < 1e-3, "{heard:?}");
}

/// Prints how long mixing takes: `cargo test --release -p feather-audio -- --ignored --nocapture`.
#[test]
#[ignore]
fn how_long_mixing_takes() {
    for (what, voices, stretch) in [
        ("64 voices, another rate", 64, false),
        ("1 stretched to half the speed", 1, true),
        ("8 stretched to half the speed", 8, true),
    ] {
        let mut audio = audio();
        let sound = sine(44100, 440.0, 30.0);
        for _ in 0..voices {
            let effects: Vec<Box<dyn Effect>> = if stretch {
                vec![Box::new(TimeStretch::new(Param::new(0.5)))]
            } else {
                Vec::new()
            };
            let options = PlayOptions {
                volume: 0.01,
                ..through(effects)
            };
            audio.play(&sound, options).unwrap();
        }
        let mut block = [[0.0; 2]; 480];
        let mut times: Vec<f64> = (0..1000)
            .map(|_| {
                let begin = std::time::Instant::now();
                audio.render(&mut block);
                begin.elapsed().as_secs_f64() * 1e6
            })
            .collect();
        times.sort_by(f64::total_cmp);
        println!(
            "{what}: 10 ms of sound take {:.0} us, the longest {:.0} us",
            times.iter().sum::<f64>() / 1000.0,
            times[999]
        );
    }
}
