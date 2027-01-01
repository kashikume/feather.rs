# Plan: drawing only when something changed

Status: **steps 1 to 5 are done (2027-01-01)**, checked on Windows and, with injected touches, on the Galaxy
S25. How to use it is in the [README](../../README.md#resting). Open: step 6 (what it gains in battery and
heat), what is listed as not checked, and guitarprompter.rs.

Goal: **while the picture stands still, the engine draws nothing and its loop sleeps**, so a phone that
shows a list or a paused song uses less battery and stays cooler. Called *resting* here. An app that does
nothing for it works as today.

guitarprompter.rs asks for it, for its library and while paused (`doc/todo/engine-requests.md` there, *Nice
to have*).

## What C++ does

It isn't in the C++ engine but in GuitarPrompter (commit `f3d5163b`, *Reduce CPU usage*, 2022), and it
**slows drawing down, it doesn't stop it**:

- A view has a flag, `m_fastFrameRequested` (`src/gp/view/gp.view.ViewGL.cpp`). After every frame the
  rendering thread takes it (`consumeFastFrame`); if it wasn't set, the thread sleeps 50 ms
  (`platform/windows/gp/ui/gp.ui-RenderingGLThread.cpp`). So a still picture is drawn in full, at most 20
  times a second.
- Who asks for a fast frame (`requestFastFrame`):
  - every mouse event, and a view being shown;
  - `ViewGL::drawGLFrame`, while the view's `Animator` has animations;
  - the prompters and the overview, while the song plays; the library, at a key.
- **Only on Windows.** The Android loop (`platform/android/gp/application/main.cpp`) polls without waiting
  and draws every time; nothing there reads the flag.

What not to port:

- **The sleep.** An event that comes during it waits up to 50 ms, and 20 full frames a second still cost
  something. In return a forgotten request is mended within 50 ms. We lose that, see *Risks*.
- **`PowerSaving`** (`gp.system.powersaving.cpp`): a different thing, it keeps the computer awake during
  playback. Since `fe892d17` its two functions are swapped: playing lets the screen go dark, stopping
  keeps it on.

## What feather.rs did before

- `Runner::about_to_wait` asks for a redraw after every round of events, so every refresh is drawn: 120
  times a second on the Galaxy S25, whatever is shown.
- It already sleeps while minimized or suspended, and can be woken from any thread (`wake_loop`). winit has
  what is needed on both systems: `ControlFlow::Wait`, `WaitUntil`, `request_redraw`.

## Proposal

The app says after each frame when it needs the next one; the engine adds what it knows itself.

```rust
/// When the next frame is needed (`FeatherApp::next_frame`).
pub enum NextFrame {
    /// At the next refresh: something moves. The default, as today.
    Now,
    /// At this moment, if nothing happens before: a clock, a blinking cursor.
    At(Instant),
    /// When something happens.
    WhenNeeded,
}

// FeatherApp, asked after every frame:
fn next_frame(&self) -> NextFrame { NextFrame::Now }

/// Asks for a frame. From any thread: a file was loaded, Android's back was pressed.
pub fn request_frame();
```

Whatever the app answered, the engine draws:

- after any input it passes on, a resize, a resume, and when the system asks for a redraw;
- while a scene it was given has running animations;
- while a finger or a mouse button is down;
- at `request_frame`.

After the last reason it draws two more frames: what a click changes may show only in the frame after
(events taken in the next `on_update`).

feather-ui gets `Hud::needs_frame()`: the layout is out of date, or an area is flinging. For the common case an
app's answer is then one line: `Now` if it plays or `hud.needs_frame()`, else `WhenNeeded`.

### Why not find changes automatically

The engine could compare each frame's draws and uniforms with the last one's and skip the GPU when they
are the same. But to know, it has to call `on_update` and collect the draws at every refresh: the processor
would still wake 120 times a second. It is useful as a **check** instead: see step 4.

## What breaks if frames just stop

Places that count on a frame every few milliseconds:

1. **Animations would skip ahead.** `Animator::advance_to` moves by the time since its last call. A click after
   10 s of rest that starts a 0.3 s animation: the next frame moves it by 10 s, so it is over at once. Fix: an
   animation added to an empty animator begins with a step of 0. The same for an app's own `Animator`.
2. **A long press would be a tap.** `TouchAsMouse` counts the time held up to the last frame
   (`still_down`). Covered by drawing while a finger is down.
3. **A fling could start too slowly.** `Hud` gives a press the time of the last `advance`, which is long ago
   after a rest. Fix: the press gets the time of the first `advance` after it.
4. **The wheel zoom's end and the mouse leaving** (Android) are noticed by `tick` in `about_to_wait`. Both
   have to give their moment, for `WaitUntil`.
5. **`FrameClock`** starts anew only after 0.25 s without a frame. It has to be told of every rest, or a
   short one counts as a slow frame.
6. **`FrameStats`**: a frame rate shown on the screen stands still while resting. An app that counts frames
   has to leave the rests out.

## Steps

1. The loop: `NextFrame`, `request_frame`, the engine's own reasons, `WaitUntil`. The decision is a
   module of its own without winit, so that it can be tested.
2. The fixes 1 and 3 to 5 above, each with a test.
3. `Hud::needs_frame`; the test app rests in demos that stand still: 2, 21, 29, 33, 34, 35. Its HUD shows
   that it rests.
4. In debug builds, a switch that goes on drawing instead of resting, compares the draws and uniforms and
   logs a warning when the picture changed though the app said `WhenNeeded`. It finds forgotten
   requests.
5. Checks: on Windows that nothing is drawn while resting, that hover, clicks, the wheel, a resize, another
   window in front and Alt+Enter wake it. On the phone: touch, long press, fling, rotating, the background
   and back.
6. Measuring, on the phone without the charger, demo 35 or 33 for 10 minutes each way: battery,
   temperature, processor time. Before that nobody knows what this gains.
7. README (*Frame pacing*), and then guitarprompter.rs, in its own repository.

## What was done, and checked

As proposed, with these additions:

- The check of step 4 is the environment variable `FEATHER_CHECK_REST`, so it isn't there on Android.
- A file dialog's answer is asked for every frame, too: an app must not rest while `Dialogs::is_open()`. An audio
  output that was lost is opened again only at the next frame. Both are in the README.
- Demo 20 answers `WhenNeeded` as well: it is drawn because its scene has animations.
- While resting, what the last frames replaced on the GPU stays in memory until the next frames.

Checked on Windows, debug builds, in windows driven by messages from a script:

- Demo 35 rests 3 frames after a mouse move, a click, the wheel (and once more at the end of its zoom), a
  resize, minimizing and restoring, and F9; each wakes it once.
- The processor: 0.0 % of a core at rest, 28 to 32 % when the same picture is drawn all the time (debug
  build, in which drawing costs more than in a release).
- `request_frame` from another thread once a second: three frames each time. `At` every 0.5 s: one frame
  each time.
- With `FEATHER_CHECK_REST`, demos 2, 20, 21, 29, 33, 34 and 35 change nothing unasked; a program that did was
  reported.

Checked on the Galaxy S25 (Android 17), the debug APK, touches injected through `adb shell input`:

- Demos 33 and 35 say *at rest*. The processor: 0 % of a core for 10 s at rest; about 31 % while a finger
  is held on demo 35, when every refresh is drawn. Demo 1, which always moves: 17 %.
- After seconds of rest: a tap clicks a button once, a finger held on it for 2 s doesn't click it, a
  fling in demo 33 goes on by itself and ends at rest.
- The background and back: the picture is there again, at rest, and the next tap works.

Not checked: Alt+Enter, another window in front, hover by the real pointer; on the phone rotating, how many
frames are drawn (the system's counter gave nothing), and how the first touch after a long rest feels.

## For guitarprompter.rs

- `Now` while playing, else what its HUDs say.
- `request_frame` from the threads that load songs and covers, and from `nativeBack`.
- Two other things keep a phone busy there, and aren't solved by this:
  - **The audio output stays open while paused**: `Audio` closes it only in `suspend`, so the mixer
    goes on making silence. See *Decided*.
  - **The screen never turns off** (`FLAG_KEEP_SCREEN_ON`, always, as in C++). It would be enough while
    playing.

## Risks

- **A forgotten request shows an old picture** until the next touch. That is why resting is off by default, and
  what step 4 is for.
- **The first frame after a rest** may come later than usual, if the phone has lowered its clocks or the
  display's rate. To be looked at in step 5.

## Open questions

1. Should a still picture be redrawn now and then anyway, say once a second, to mend a forgotten request as
   C++ does? Proposed: no, step 4 finds them during development.

## Decided

- **Off by default**, asked for by each app: built as proposed.
- **Closing the audio output while everything is paused gets a plan of its own** (2027-01-01); this one doesn't
  wait for it. It is another part of the code (`feather-audio`), checked by ear and by measuring how late the
  sound starts. The idea: close the output only after a longer silence, say 10 s, so that a short pause still
  ends at once and only a long one costs the time to open it again. That plan begins with measuring this time
  on the Galaxy S25, also with Bluetooth headphones: that it can be heard is an assumption so far.
  Written: [audio-resting-plan.md](audio-resting-plan.md). It proposes to stop the output, as C++ did, instead
  of closing it.
