# Plan: sound

> Archived on 2026-12-31: done, but for the phone, which is in the open Android items
> ([../todo/android-plan.md](../todo/android-plan.md)), and what has to be judged by ear (below).

Goal: **an app plays several sounds at once through a mixer, and can pass each of them through its
own effects before they are mixed**, such as GuitarPrompter's slowing down without changing the
pitch. On Windows and Android.

Paths starting with `gp/` stand for `guitarprompter/src/gp/`, those with `platform/` for
`guitarprompter/platform/`, beside this repository.

## Status

Steps 1–6 and 8 done on 2026-12-31, with the proposed answers to the questions. Of step 7 the APK
builds, with the sounds in it; it hasn't been run on a phone. How to use it is in the README's
[Sound](../../README.md#sound).

What came out differently:

- **`Effect::prepare`** gets only the sample rate. An effect is never asked for more than
  `MAX_BLOCK` (512) frames at once.
- **`Audio::silent`** never opens an output, for tests; demo 30's use it. `Audio::render` gives the
  samples.
- **A looped or paused voice stops when its handle is dropped**, not only a looped one: nothing
  could start a paused one again.
- **`TimeStretch` near the end**: frames may not reach past the end of the sound, or they would
  fade it into silence; the last piece fades out shortly instead.
- **Demo 30** has a button for every key, so it can be used on a phone, and a click on the
  waveform moves the phrase there. The mixer's numbers are in the demo, not in the app's HUD.

Checked:

- Tests: 33 for the crate (samples compared with what they should be), one that counts allocations
  in `render`: none, and nothing freed; one for the demo.
- On Windows, a release build of demo 30 for about 10 seconds: the output opened (WASAPI, 48 kHz),
  the phrase slowed down, the low pass and the pause switched, four sounds over each other; 0 underruns,
  0 clipped samples, the longest mix 0.28 ms, 3 % of its time.

**Not checked**: nobody has listened to it yet. By ear: the sounds themselves, clicks,
`TimeStretch`'s frame length on a guitar recording, whether the line agrees with the sound, and
changing the output device while playing. Nor was MP3's silence at the start compared with
minimp3's (see *Decoding*), to be done before GuitarPrompter's songs are moved.

**Speed**: the time 10 ms of sound takes to mix (`how_long_mixing_takes`, an ignored test;
release build, one run, on a Snapdragon X Elite):

| Voices | On average | The longest |
|---|---|---|
| 64, with their sample rate converted | 0.74 ms | 1.45 ms |
| 1 slowed down to half the speed | 0.04 ms | 0.28 ms |
| 8 slowed down to half the speed | 0.28 ms | 1.22 ms |

## What the C++ side does

The C++ feather engine has no sound. All of it is in GuitarPrompter, about 1000 lines:

| Part | Where | What it does |
|---|---|---|
| `PcmTrack` | `gp/doc/gp.doc-pcmtrack` | A whole song decoded in memory: interleaved 16-bit samples, channels, frequency, an offset (silence before it) |
| Loaders | `gp/fileformat/…Mp3FileLoader`, `…WavFileLoader` | MP3 (minimp3) and WAV, decoded whole |
| `PlayerBase`, `PcmPlayer` | `gp/playback/` | One source in the mixer: `fillBuffer(output, position, speed)`; mute, volume, balance |
| `PcmSpeedEffect` | `gp/playback/` | The slowing down, called by `PcmPlayer` when the speed isn't 100 % |
| `AudioMixer` | `gp/playback/` | The list of players, play / pause / stop / move, the end of playback; sums the players |
| `AudioMixerWin` | `platform/windows/gp/playback/` | `waveOut`, two buffers of 100 ms, filled by a task scheduled when one is done |
| `AudioMixerAndroid` | `platform/android/gp/playback/` | Oboe (C++), low latency and exclusive; mixes in the audio callback |
| `PlaybackPosController` | `gp/ctrl/` | The position the picture follows: runs on a timer, set right when it is over 50 ms off |

What is worth keeping:

- **Sources know nothing of the output**, and the mixer nothing of where samples come from. Only
  a thin layer differs between the platforms.
- **The speed effect asks its source for samples.** It takes fewer than it gives, so it can't be
  a function that changes a buffer in place. This decides what our effects look like.
- **The position runs smoothly by a clock** and is corrected by the sound, not read from buffers.
- **A position before the start** is silence (the run-up of 2 s before a song).

### How the slowing down works

Overlap-add: the output is made of 150 ms frames (`timeScale/frameTime`), each starting 75 ms
after the last, under a triangular window, so that two always overlap and their weights add up
to 1. Frames are taken from the input closer together, by `75 ms × speed`. The speed is 20 to
100 %. The pitch stays, because the samples within a frame are played at their own rate.

The weak spot is that two overlapping frames hold the same tone in different phases, so it partly
cancels out, in the rhythm of the frames. The usual cure is to shift each frame a little to where
it fits the previous one best (WSOLA).

### What not to carry over

Found by reading the code, not by running it.

- **Volume and balance do nothing.** `PcmPlayer` only checks for volume 0; balance is never read.
- **Mixing wraps around**: `m_data[i] += other` on 16-bit samples, so two loud sources give loud
  crackling instead of clipping. GuitarPrompter plays one track at a time, so it doesn't show.
- **The file's format is ignored in playback.** Everything is played as 44.1 kHz stereo: a 48 kHz
  file plays slower and lower, a mono file is written as if it were stereo.
- **Threads**: `m_players`, `m_state` and `m_nextBufferPos` are used by the UI and by the audio
  thread without a lock.
- **The audio callback allocates memory** (Android: a buffer for each player each time, a list of
  frames), takes mutexes, and calls the app's code at the end of playback. Any of them can hold
  it up long enough to be heard as a click.
- **A change of speed jumps**: the grid of output frames is computed anew from the position in
  each buffer, so with another speed the next buffer doesn't continue the last one.
- **The position on Windows, when slowed down**, is taken from the buffer's start plus its whole
  length, not its length times the speed; its fine correction divides bytes by samples.
- **Failure to open the output isn't handled**, on either platform. On Android a stream
  that ended with its device (headphones unplugged) isn't opened again.
- **The WAV loader** refuses files whose `fmt ` chunk isn't exactly 16 bytes (common for 24-bit
  and float files), and doesn't skip the padding after chunks of odd length.
- **Nothing fades**, so pausing, stopping and moving may click.

## Proposal

A new crate, **`crates/feather-audio`**, that doesn't depend on `feather`: it takes the bytes of a
file, wherever they come from (`AssetsProvider`, a file, the network). Apps without sound don't
get its dependencies, and it is tested without a window.

```text
Voice 1:  Sound → Reader → effect → effect → volume, pan ─┐
Voice 2:  Sound → Reader ─────────────────→ volume, pan ──┼→ sum → master volume → clamp → output
Voice 3:  Sound → Reader → effect ────────→ volume, pan ─┘
```

- **`Sound`**: decoded samples in memory, shared (`Arc`), 16-bit like `PcmTrack`: a stereo song of
  4 minutes at 44.1 kHz takes 42 MB; as `f32` it would take twice that. Any number of voices can
  play the same one.
- **Voice**: one playing of a sound, with its own position, volume, pan and effects.
- **Reader**: reads the sound from the voice's position, turns mono into stereo, converts the
  sample rate to the mixer's, loops, and gives silence before the start.
- **Mixer**: runs at one rate, 48 kHz by default, on stereo `f32` frames. The system converts to
  what the device wants (cpal asks WASAPI for that). Summed as `f32`, voices can't wrap around;
  the sum is clamped to ±1 only at the end, and the clamped samples are counted, to show in a HUD.

### The API

```rust
let audio = Audio::new(AudioSettings::default());

// Anywhere, also on another thread: decoding a song takes a while.
let click = Sound::decode(&assets.get_asset("click.wav")?)?;
let song = Sound::decode(&assets.get_asset("song.mp3")?)?;

// Several at once: every `play` is another voice.
audio.play(&click, PlayOptions::default())?;

let speed = Param::new(0.5);
let voice = audio.play(&song, PlayOptions {
    start: -2.0,                    // seconds; before 0 is silence
    region: Some(12.0..18.5),       // played over and over
    volume: 0.8,
    effects: vec![Box::new(TimeStretch::new(speed.clone()))],
    ..Default::default()
})?;

speed.set(0.7);                     // heard from the next block
voice.set_volume(0.5);
voice.set_pan(-0.3);
voice.pause();
voice.resume();
voice.seek(30.0);
voice.position();                   // seconds in the sound, what is heard now
voice.is_finished();
voice.stop();

audio.update();                     // from `on_update`
audio.suspend();                    // from `on_suspended`
audio.resume();
```

Dropping the voice's handle leaves it playing to its end, so a click needs no bookkeeping. A
looped voice stops when its handle is dropped, or nothing could ever stop it.

### Effects

```rust
/// A stereo sample.
pub type Frame = [f32; 2];

/// Where an effect takes its input from: the sound, or the effect before it.
pub trait Input {
    /// Fills `out`. Fewer frames than asked: the sound has ended.
    fn read(&mut self, out: &mut [Frame]) -> usize;
}

pub trait Effect: Send {
    /// Before the first `process`, on the app's thread: allocate here.
    fn prepare(&mut self, _sample_rate: u32, _max_frames: usize) {}
    /// Fills `out`, taking from `input` as much as it needs. Returns how many frames it wrote;
    /// fewer than asked: it has ended, its tail included. On the audio thread: no allocating,
    /// no locks, no waiting.
    fn process(&mut self, input: &mut dyn Input, out: &mut [Frame]) -> usize;
    /// The voice moved elsewhere in the sound: forget what was read.
    fn reset(&mut self) {}
    /// Input frames taken per output frame now (0.5 at half the speed).
    fn rate(&self) -> f64 { 1.0 }
    /// Input frames taken and not heard yet.
    fn pending(&self) -> f64 { 0.0 }
}
```

- **Effects pull.** A plain one (volume, filter) reads as many frames as it writes. A time stretch
  reads fewer, an echo goes on after its input has ended. One interface does for all.
- **They chain**: each is the next one's `Input`, in the order of `effects`.
- **`rate` and `pending`** let the voice compute which place in the sound is being heard, through
  any chain. An effect that keeps the time leaves them alone.
- **`Param`** is an `f32` shared between the app and an effect (an atomic in an `Arc`): changed
  without locks, and one can drive several voices, like GuitarPrompter's one speed for all.
- **An effect stays for the voice's life.** To switch it off, it gets a `Param`; adding one to
  a voice that already plays is left for later.

The crate comes with two effects: `TimeStretch`, and `LowPass` as the simple example to copy.

### `TimeStretch`

GuitarPrompter's method, with frames fitted to each other (WSOLA):

- Output frames follow each other at a fixed distance, under windows that add up to 1. The place
  in the input goes on by `distance × speed`, kept as `f64`, so nothing drifts.
- Each frame is moved by up to about ±10 ms to where it matches the previous frame's continuation
  best (cross-correlation, first on every 4th sample, then exactly around the best). Both
  channels move together, so the stereo image stays.
- **A change of speed** only changes how far the next frame moves in the input: no jump.
- **At 100 %** the best match is the exact continuation, so the sound passes unchanged and the
  effect needs no special case that could click.
- Speed 0.2 to 2.0; GuitarPrompter has 0.2 to 1.0. The frame's length is a setting. It starts at
  80 ms rather than 150 (fitted frames can be shorter, which smears plucked notes less) and is
  to be tuned by ear, on a guitar recording.

Fitting works by the strongest tone, so chords and full mixes at 20–40 % will still have some
roughness. Better methods (a phase vocoder) are much more work; `signalsmith-stretch` has one,
but it wraps C++. As it would be just another `Effect`, it can be added later without changing
anything else.

### Threads

The output calls the mixer from its own thread, which must never wait:

- **Nothing is allocated, freed or locked in the callback.** `play` prepares the whole voice on the
  app's thread and sends it through a lock-free queue (`rtrb`). Finished voices come back through
  another, and `Audio::update` drops them.
- **Everything else is atomics** in a block the handle and the voice share: volume, pan, pause,
  stop, a place to move to, the region.
- **No app code is called from it**, except effects. The end of a sound is asked for
  (`is_finished`), not called back.
- **Every change of volume and pan is spread over a block; pausing, stopping and moving fade over
  about 5 ms**, so nothing clicks.
- **A fixed number of voices** (64 by default); past it `play` returns an error.

### The position

The picture follows the sound, so `voice.position()` must be what is *heard*, and move smoothly:

1. After each block the mixer publishes the position in the sound, how fast it moves, and when
   the block will be heard (cpal gives the time).
2. `position()` goes on from there by the clock.
3. Like `PlaybackPosController`, differences up to 50 ms are taken in gradually, larger ones at
   once.

### Output: cpal

[`cpal`](https://github.com/RustAudio/cpal) 0.18 for both platforms: WASAPI on Windows, AAudio on
Android (from API 26; our `minSdk` is 30). Checked in its sources: on Android it takes the
activity from `ndk-context`, which `android-activity` already sets, and it uses `ndk` 0.9, as we do.
No C++ to build, no Gradle changes and no permission are expected.

- **When the output fails or goes away**, `Audio::update` opens it again; the mixer and its voices are kept
  apart from the stream, so they go on where they were. The callback gets them by `try_lock`,
  which fails only while the stream is being replaced.
- **With no output at all**, `Audio::new` logs it and works anyway: `update` moves the voices by
  the clock, silently. An app never fails to start for lack of a sound card.

Considered instead:

| Library | Why not |
|---|---|
| `kira` | A whole game mixer, also on cpal. Its `Effect` changes a buffer in place, `process(&mut self, input: &mut [Frame], …)`, so slowing down can't be one; it would have to be a sound source of its own, outside the chain of effects |
| `rodio` | Sources can be wrapped, but one sample at a time through iterators, and the position and the threads would be ours to add |
| `oboe` | What GuitarPrompter uses, but Android only, and it builds C++ |
| `waveOut`, AAudio by hand | Two backends to write and keep, for no gain |

### Decoding: symphonia

`symphonia` 0.6 with only `wav`, `pcm` and `mp3` turned on: pure Rust, and OGG or FLAC are one more
feature each. Its licence is MPL-2.0: used unchanged it puts no demands on the app's own code,
only on changes to symphonia itself. The alternative for WAV alone is `hound` (Apache-2.0).

MP3 encoders add silence at the start. Whether symphonia removes the same amount as minimp3 has to
be compared before GuitarPrompter's songs are moved, or tabs would be shifted against the sound.

### Changes in `feather`

One: **`FeatherApp::on_resumed`**, called after `on_suspended`'s counterpart, `App::resume`. Today an
app can only guess it from `on_resized`. Sound must stop in the background on Android, and the app
needs to know when to go on.

### Debug builds

Mixing and decoding are loops over samples, slow without optimization. `feather-audio` and
symphonia's crates get `opt-level = 3` in the dev profile, as the mesh converter has.

## Demo 30

- Four buttons (and keys 1–4) playing short sounds, over each other when pressed quickly.
- A looped guitar phrase with its speed on `-` / `+`, 20–100 %, and a switch for the low pass.
- A line moving over the phrase's waveform by `voice.position()`: it shows whether picture and sound
  agree.
- In the HUD: voices playing, clamped samples, the longest callback and how much of its block it
  took.

The sounds are made by a script, `tools/make_sounds.py` (a plucked string is a few lines:
Karplus–Strong), so there are no licences to mind.

## Steps

Each ends with passing tests and a commit of its own.

1. **The mixer without an output**: `Sound` from samples, the reader with rate conversion (a
   windowed sinc, 16 samples wide), voices, volume, pan, fades, loops, `Mixer::render`. Tests
   compare the rendered samples: two sounds add up, a sound ends on its last sample, a 44.1 kHz
   sine comes out at the same pitch, a loop has no gap, loud voices are clamped.
2. **The output**: cpal, the queues, `Audio`, reopening, working without a device. `on_resumed` in
   `feather`. A test with a counting allocator checks that `render` neither allocates nor frees.
   To be checked by ear on Windows, also changing the output device while playing.
3. **Decoding**: WAV (8, 16, 24-bit, float, mono) and MP3, with small files in `testdata`.
4. **Effects**: the traits, `Param`, `LowPass`, the position through a chain. Tests: an effect
   that reads half of what it writes, one with a tail, two in a chain, `reset` when moving.
5. **`TimeStretch`**. Tests: length for each speed, a sine keeps its pitch and its loudness (what
   plain overlap-add fails), 100 % gives the input back, no jump when the speed changes.
6. **Demo 30** on Windows.
7. **Android**: the APK, and on the phone: latency, the background and back, headphones plugged and
   unplugged. The longest callback with the stretch on.
8. **Docs**: README, the tutorial (a sound on a click), `android.md` if anything had to be set up.

Steps 1–4 and 6 give the mixer and custom effects; step 5 is independent of the output and can
be tuned on files.

## Later

- **Groups**: voices mixed together, then through common effects. Cheaper than a stretch for each
  track of a song, and it keeps them in step; also volumes for "music" and "effects".
  Until then, voices started one after another may begin a block (some ms) apart.
- A limiter on the master instead of the clamp.
- Streaming long files from the disk instead of decoding them whole.
- Sound placed in the scene: volume and pan from a node and the camera.
- Recording from a microphone.
- Android's audio focus (a call, another player), which needs Java; GuitarPrompter doesn't have it.
- Keeping the screen on during playback, which GuitarPrompter does on Windows.

## Questions

1. **A crate of its own, `feather-audio`?** Proposed: yes, as with `feather-ui`.
2. **cpal and symphonia as dependencies**, the latter under MPL-2.0? Proposed: yes, both.
3. **Formats**: are WAV and MP3 enough? Proposed: yes; they are what GuitarPrompter reads.
4. **The time stretch**: straight to fitted frames (WSOLA), or first GuitarPrompter's plain method,
   to compare? Proposed: straight to WSOLA; without the search it is the plain method, so a
   setting can switch it off for comparing.
5. **In the background on Android**: does the app decide (`on_suspended` → `audio.suspend()`), or does
   sound stop by itself? Proposed: the app, as `feather-audio` doesn't know of `feather`.
