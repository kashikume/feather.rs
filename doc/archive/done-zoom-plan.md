# Zoom, one interface for the mouse wheel and the pinch: plan (done)

Implemented on 2026-11-23; see *Done* at the end for what changed from the plan and what is
still to check. The plan is kept as written.

Goal: **one `FeatherApp` call for zooming**, the same on both platforms: on Windows the mouse
wheel, on Android two fingers pinching. It says **where** to zoom (the pointer, or the point
between the fingers) and **how much**. First use: a new demo, 25, a map zoomed about the point
under the pointer or the fingers.

File references are relative to `crates/feather/src/`.

## What the C++ engine and GuitarPrompter do

- **C++ feather**: nothing; it has no input of its own (`contrib/feather` has no wheel or touch
  code).
- **GuitarPrompter, Windows**: easywin's `WM_MOUSEWHEEL` reaches the views as
  `onMouseWheel(short move, modifiers, x, y)`
  (`platform/windows/gp/ui/gp.ui-RenderingGLWindow.cpp`, `RenderingGLThread::onMouseWheelAsync`).
  The overview zooms on **Ctrl+wheel** (`Overview::onMouseWheel`): each notch is
  ±10 % (`TimeZoomController::increaseByPercent`, clamped between a minimum and a maximum), and
  the time under the pointer is kept under it by moving the offset
  (`dx1Ms - dx2Ms`). The plain wheel scrolls.
- **GuitarPrompter, Android** (`platform/android/gp/application/gp.AndroidApp.cpp`,
  `handleInput`): every finger is the mouse; `POINTER_DOWN`/`POINTER_UP` of a second finger are
  sent as left down/up too, and each pointer of a `MOVE` as a mouse move. **No pinch.** Not to
  port: a second finger presses the mouse again at another place, and moves of two fingers make
  the pointer jump between them (feather.rs's `touch.rs` already fixed this by following one
  finger).

So there is nothing to port but the idea of zooming about the pointer by a factor per notch.

## What feather.rs has today

- `FeatherApp::on_mouse_wheel(delta_x, delta_y, x, y)` (`featherapp.rs`): lines, touchpad pixels
  converted at `PIXELS_PER_WHEEL_LINE`; the pointer is the last `CursorMoved` (`app.rs`,
  `WindowEvent::MouseWheel`). Used by featherui (scrollbars, `Hud::mouse_wheel`) and demo 21.
- Android touches go through `TouchAsMouse` (`touch.rs`): the first finger is the mouse with
  its left button, until it lifts; other fingers are ignored. Windows touches are not mapped
  (Windows sends mouse messages for them).
- winit 0.30 has `WindowEvent::PinchGesture`, but only on macOS and iOS: on Android and Windows
  the pinch has to be recognised from the touches.

## Proposal

### The interface

```rust
/// Where a zoom gesture is (`Zoom::phase`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZoomPhase {
    /// The gesture starts (`factor` is 1): the second finger is down, or the wheel starts
    /// turning.
    Started,
    /// The gesture goes on: zoom by `factor`.
    Changed,
    /// The gesture is over (`factor` is 1): a finger lifted, or the wheel has been still for
    /// `ZOOM_WHEEL_END_DELAY`. E.g. for snapping to a zoom level.
    Ended,
}

/// A step of zooming (`FeatherApp::on_zoom`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zoom {
    pub phase: ZoomPhase,
    /// How much bigger things should get: 1.25 zooms in by 25 %, 0.8 out by as much.
    /// Multiply the app's scale by it.
    pub factor: f32,
    /// The point to zoom about, in window pixels from the top left: the mouse pointer, or the
    /// point midway between the fingers. What is under it should stay under it.
    pub x: f32,
    pub y: f32,
}

trait FeatherApp {
    /// Called when the user zooms: the mouse wheel (Windows), two fingers pinching (Android).
    /// Each gesture is `Started`, any number of `Changed`, then `Ended`.
    fn on_zoom(&mut self, _zoom: Zoom) -> Result<()> { Ok(()) }
}
```

- **A factor, not a delta**: a wheel notch and a pinch step mean the same thing, steps multiply
  (`scale *= zoom.factor`), and the app clamps its own range, as GuitarPrompter's controller
  does.
- **Where**: the app keeps the content point under `(x, y)` fixed: for a 2D view,
  `offset = p - (p - offset) * factor` with `p` the point in content units. The demo shows it.
  Two fingers moving together don't pan (decided: no pan in `Zoom`); the zoom just follows
  their midpoint.
- **Phases**: every gesture is `Started`, `Changed`..., `Ended`, on both platforms, so an app
  can act when it ends without caring where it came from.

### Windows: the wheel

In `WindowEvent::MouseWheel`, after `on_mouse_wheel` (kept as it is, for scrolling), the
engine calls `on_zoom` with `factor = ZOOM_PER_WHEEL_LINE.powf(delta_y)` at the pointer, with
`ZOOM_PER_WHEEL_LINE = 1.1` (GuitarPrompter's 10 % a notch; touchpad pixels give fractions of
it, so a touchpad's two-finger scroll zooms smoothly). Wheel away from the user zooms in.
Every wheel turn zooms, Ctrl or not (decided).

The wheel has no end of its own, so the engine makes one:

- the first turn sends `Started` at the pointer, then `Changed`; later turns only `Changed`;
- `Ended` is sent once the wheel has been still for `ZOOM_WHEEL_END_DELAY` (0.25 s), checked
  each frame in the engine's update, at the position of the last turn;
- a mouse button press, the pointer leaving the window or the app suspending ends it at once
  (so `Ended` always comes before other input, and none is left open).

Both calls are made; an app uses the one it wants (the testapp passes `on_zoom` to the demo, and
demo 21 keeps scrolling with the wheel). Windows precision touchpads send their pinch as
Ctrl+wheel, so a pinch on a laptop touchpad zooms too, for free.

### Android: the pinch

A gesture recogniser in `touch.rs` (renamed from `TouchAsMouse` to `Touches`, or `TouchAsMouse`
grows): it keeps the position of every finger down, and returns calls of a new kind,
`MouseCall::Zoom(Zoom)`, besides the mouse ones:

| Fingers                                  | Calls                                                    |
|------------------------------------------|----------------------------------------------------------|
| first down, moves, up                    | as today: the mouse                                      |
| a second finger down while one is down   | the mouse press is **cancelled** (see below), then `on_zoom(Started, 1, midpoint)` |
| either of the two moves                  | `on_zoom(Changed, distance now / distance before, midpoint now)` |
| one of the two lifts                     | `on_zoom(Ended, 1, midpoint)`; nothing else until **all** fingers are up (the remaining finger doesn't become the mouse, or the view would jump) |
| a third finger                           | ignored                                                  |
| cancelled                                | as lifted                                                |
| the app suspends mid-pinch               | `Ended`, and the fingers are forgotten                   |

A step is only sent when something changed, and the distance is floored at a few pixels so two
fingers on the same spot don't divide by zero.

**Cancelling the mouse press.** The first finger already pressed the left button; when it turns
out to be a pinch, that press mustn't click a button or leave a scrollbar dragged. Releasing at
the finger would click a featherui button; releasing far away (`f32::INFINITY`, as
`Hud::mouse_left` does for hover) would make a dragged scrollbar jump, since
`Scrollbar::mouse_up` drags to the release point. So a new call:

```rust
/// The press of the left button is cancelled (a touch turned into a pinch): end what it
/// started without acting on it (no click). `on_mouse_left` follows.
fn on_mouse_cancelled(&mut self) -> Result<()> { Ok(()) }
```

with `Hud::mouse_cancel()` and a `Widget::mouse_cancel` (default: nothing; `Button` drops its
pressed state, `Scrollbar` ends its drag where it is). The testapp forwards it to its HUD and the
demo.

Windows touch screens stay as they are (mouse messages, no pinch; decided).

### The demo: 25, "Zoom"

Something simple (decided): **a flat map** on a plane, seen through an orthographic camera.
The map texture is drawn in code at start (`Atlas::from_rgba`, as demo 14 makes its textures):
land and water, a grid of streets, coloured blocks, so it is easy to see what stays under the
pointer. Mipmapped, so zoomed out it doesn't shimmer.

- Wheel / pinch: zooms about the pointer or the fingers (the map point under it stays under
  it), between the whole map in view and about 20× that.
- Left drag / one finger: pans. The view is clamped so the map doesn't leave the screen.
- **The phases shown**: a small ring marks the zoom centre from `Started` to `Ended`, following
  the pointer or the fingers' midpoint; on `Ended` the zoom eases to the nearest power of two
  (1×, 2×, 4×...) about the same point, which shows the end of a gesture, on the wheel too.
- The HUD caption shows the zoom, e.g. `Zoom 3.4×`.

## Steps

1. `featherapp.rs`: `Zoom`, `ZoomPhase`, `on_zoom`, `on_mouse_cancelled`,
   `ZOOM_PER_WHEEL_LINE`, `ZOOM_WHEEL_END_DELAY`; export them where `FeatherApp` is.
2. A small wheel-gesture state (in `touch.rs` or a new `zoom.rs`, testable without a window):
   turns and time in, `Zoom` calls out; unit tests for start, changes, the end after the delay,
   and the end forced by a button press. `app.rs`: the wheel calls `on_zoom` after
   `on_mouse_wheel`; the delay is checked each frame.
3. `touch.rs`: the finger table and pinch recognition, `MouseCall::Zoom` and
   `MouseCall::Cancelled`; unit tests: a pinch out and in gives factors > 1 and < 1 whose
   product is the distance ratio, the midpoint, `Started`/`Ended` around it, a cancelled press,
   the third finger ignored, nothing after the pinch until all fingers are up, a single finger
   unchanged. `app.rs` dispatches the new calls.
4. feather-ui: `Widget::mouse_cancel`, `Hud::mouse_cancel`, `Button` and `Scrollbar`; tests.
5. Testapp: `Demo::on_zoom` and `on_mouse_cancelled` forwarded; demo 25 (`demo_025_zoom.rs`).
6. Check on Windows (wheel, touchpad pinch) and on the Galaxy S25 (pinch, pinch starting on a
   HUD button, on demo 21's scrollbar).
7. Docs: README (the `FeatherApp` listing, the demo table), `doc/android.md` *Touch* (the pinch
   rows, "multi-finger gestures are not passed on yet" goes), the tutorial's list of
   `FeatherApp` methods; this plan to `doc/archive/done-zoom-plan.md`.

## Decisions (2026-11-23)

1. **The plain wheel zooms**, every turn; no Ctrl needed. An app that wants Ctrl+wheel can come
   later.
2. **No pan in `Zoom`**: factor, centre and phase only.
3. **Phases, yes**: `Started`, `Changed`, `Ended`, on the wheel too (ended after a still
   delay).
4. **No pinch on Windows touch screens.**
5. **The demo is a flat map**, drawn in code.

## Done

All steps (2026-11-23), as planned, with these details:

- `Zoom`, `ZoomPhase`, `ZOOM_PER_WHEEL_LINE` and `ZOOM_WHEEL_END_DELAY` are in a new module,
  `zoom.rs`, with `WheelZoom` (the wheel's gestures, tested without a window), and re-exported
  from `featherapp`. `Runner::about_to_wait` checks the wheel's end every loop; a mouse button,
  `CursorLeft` and `suspended` end it at once. A horizontal-only wheel turn doesn't zoom.
- `touch.rs`: `TouchAsMouse` keeps every finger down and a mode (idle, mouse, pinch, waiting
  for all fingers to lift); `MouseCall::Cancelled` and `MouseCall::Zoom`; `reset()` on
  `suspended` ends a pinch or cancels a press. Positions that didn't change send nothing.
  `app.rs` passes the calls on with `send_touch_call`.
- featherui: `Widget::mouse_cancel`, `Hud::mouse_cancel`; `Button` drops its press and hover,
  `Scrollbar` ends its drag where the knob is.
- Demo 25 (`demo_025_zoom.rs`, `demo_025_zoom_scene.json`, three shaders): the map is a
  2048x2048 texture drawn by `draw_map`; `MapView` holds the zoom (1x to 16x) and offset;
  `snapped_zoom` picks the power of two **in the gesture's direction** (next level up after
  zooming in, down after zooming out), not the nearest, so one wheel notch goes to the next
  level instead of easing back.
- Checked on Windows (debug build, no validation errors): wheel zoom about the pointer, the
  ring during the gesture, the ease to 2x after it, dragging. The Android APK builds.

Still to check: **the pinch on the Galaxy S25** (no phone was connected): a pinch on the map, a
pinch starting on a HUD button (no click) and on demo 21's scrollbar (the knob stays), and a
Windows touchpad pinch.
