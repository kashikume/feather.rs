# Resting the audio output while nothing plays

Status: **a proposal (2027-01-01), nothing is implemented or measured.** Everything below was read from the code
of feather.rs, guitarprompter.rs, the C++ GuitarPrompter and cpal 0.18.2; what is only assumed says so.

It continues [resting-plan.md](resting-plan.md): a paused song no longer draws, but its sound output still runs.

## What happens today

- `Audio` opens the output in `new` and closes it only in `suspend` (the app goes to the background).
- With every voice paused, or none at all, the system's audio thread still wakes for every block, and the mixer
  fills it with silence. How much that costs isn't known.

## What C++ did

It **stopped** the output in a pause and didn't close it:

| | Pause | Going on | Closed |
|---|---|---|---|
| Android | the callback sees `paused` and returns `DataCallbackResult::Stop` | `requestStart` on the same stream | `onAppPaused` |
| Windows | no more buffers are given to `waveOut`, which stays open | two new buffers | `stop` |

(`platform/android/gp/playback/gp.playback-audiomixerAndroid.cpp`,
`platform/windows/gp/playback/gp.playback-audiomixerWin.cpp`)

## Three ways

| | Saves | Going on again |
|---|---|---|
| Leave it running (today) | nothing | at once |
| **Stop the stream, keep it open** | our callback and the mixing; the hardware too, if the system then lets it sleep (assumed) | `play` on an open stream: should be quick, to be measured |
| Close it | everything | opening again: slowest, and the system may choose another device |

The idea noted in resting-plan.md was to close it after about 10 s. That C++ only stops it, and that cpal can, was
found while writing this.

Proposed: **stop it, as C++ did.** cpal has it on both systems: `Stream::pause` and `play`, which are AAudio's
`requestPause` and `requestStart`, and `IAudioClient::Stop` and `Start`. Closing stays for `suspend`. Only if step 1
shows that a stopped stream still costs much is it closed after a longer pause.

## Proposal

```rust
pub struct AudioSettings {
    // ...
    /// After this long with nothing to play, the output is stopped until something plays again.
    /// `None`: it always runs.
    pub rest_after: Option<Duration>,
}

impl Audio {
    /// When `update` is needed next, if the app draws no frames until then. `None`: not before
    /// something else happens.
    pub fn next_update(&self) -> Option<Instant>;
}
```

The app does nothing else: `Voice::pause`, `resume` and `Audio::play` stay as they are.

- **Stopping.** The mixer tells how many voices moved in its last block. When none has for `rest_after`, `update`
  stops the stream. The wait has two reasons: a short pause goes on without any delay, and the fade-out (5 ms) and
  what the system has buffered are heard to their end. AAudio keeps that buffer when paused and plays it first
  afterwards; by then it is only silence.
- **Starting.** `update` starts it when a voice wants to play: a new one, or one resumed. That is at the next
  frame, so up to 8 ms later at 120 Hz. An app that can't wait calls `update` right after `resume`.
- **A lost output** (headphones unplugged) while resting isn't opened again at once, but when something plays. If
  starting fails, the stream is dropped and a new one opened. This also ends the README's warning that an app which
  rests doesn't get its output back: with nothing playing, it needs none.

## What counts on the callback, and has to be fixed first

1. **Seeking while paused.** `Voice::seek` only leaves a note, which the audio thread takes. With the stream stopped
   nobody would, and `position` would stay at the old place: in guitarprompter.rs the tab would jump back 200 ms
   after a seek (`MOVE_TIME`).
2. **Stopping or dropping a paused voice** is carried out by the audio thread too. Otherwise finished voices would
   pile up until `play` fails with `TooManyVoices`.
3. **New voices** wait in a queue that the audio thread empties.

One answer to all three: `Mixer::settle`, called by `update` while the stream is stopped. It takes new voices, seeks
and stops, reads no sound, and says whether any voice wants to play; that is also what starts the stream.

4. **The mixer's lock.** The audio thread only tries it, and plays silence when it is taken; so far the app takes it
   only without a stream. On Windows `pause` is only a message to cpal's thread, so a last callback may still come. It
   would be silent anyway, as nothing plays; but the lock must be free before `play`.
5. **`update` while the app rests.** With `NextFrame::WhenNeeded` there is no frame in which to notice that
   `rest_after` has passed. Hence `next_update`: the app answers `NextFrame::At` with it.
6. **Waiting on the app's thread.** On Android cpal's `pause` and `play` wait until the stream has changed its state,
   for up to 2 s. If step 1 shows more than a few milliseconds, they go to a thread of their own.
7. **The position after starting.** cpal takes the moment a block is heard from the system's timestamps. Right after a
   start these may be old (assumed), and the position could jump. If so, the first blocks use the callback's own time.

## Steps

1. **Measure**, with a small program that isn't kept, on Windows and the Galaxy S25, also with Bluetooth headphones:
   - the processor time of an output that plays silence, of a stopped one and of a closed one;
   - on the phone whether the system puts the output to sleep when it is stopped (`dumpsys media.audio_flinger`);
   - how long `pause`, `play` and opening take, and how long until the first callback and until its block is heard.

   **If running silence costs next to nothing, the plan ends here.**
2. `Mixer::settle` and the count of moving voices, with tests: seeking, stopping, dropping and adding voices while
   stopped, more of them than `max_voices`. They need no output.
3. `rest_after`, stopping and starting in `update`, `next_update`. The decision when to do what is a type of its own
   without cpal, like `Rest` in `feather`, so it can be tested.
4. A lost output while resting; a start that fails.
5. Demos 30 and 32: say *output at rest*, and let the picture rest as well while paused and no dialog is open.
6. Check by ear, on both systems: pausing and going on, quickly and after a minute, has no click and no missing
   beginning; seeking in a pause; headphones plugged in and out in a pause; the background and back in a pause; no
   new underruns in `AudioStats`.
7. README (*Resting* and the chapter on sound), `android-plan.md`.

guitarprompter.rs then needs `next_update` in its answer to `next_frame`, in its own repository. Its song without a
backing track plays silence as a sound, so while it plays the output runs, as it must: the position comes from it.

## Open questions

1. **How long is `rest_after`?** Proposed: 3 s. Practising means many short pauses, and those would stay without delay.
2. **On by default?** Proposed: yes, if going on again takes less than about 20 ms in step 1, as then nobody notices;
   otherwise `None`, and each app decides. Drawing is off by default because an app can forget to ask for a frame;
   here nothing can be forgotten but `next_update`, and then the output only runs on as today.
3. **If going on is slow** (Bluetooth may be): is a late start acceptable after a long pause? The picture would wait
   with the sound, as it follows the voice's position. Proposed: yes.
