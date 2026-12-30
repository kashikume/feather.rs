# Plan: a free camera in demo 26

> Archived on 2026-12-31: done. Its check on the phone is in the open Android items
> ([../todo/android-plan.md](../todo/android-plan.md)).

**Status: done** (see *Decisions* and *Status* at the end).

The user flies the camera through the city themself, besides the four cameras that move by
themselves (Street, Crossroads, Chase, Above): to look at what they want from where they want,
and to measure the frame rate there.

File references are relative to `apps/testapp/src/testapp/` unless they start with `crates/`,
`apps/` or `doc/`.

## What there is today

- **Cameras.** Demo 26 is demo 15's city (`demo_015_city.rs`): `View` has four cameras, named
  in the scene file; a tap (press and release without moving) switches to the next one
  (`next_view`), not during a benchmark run; a long press opens demo 26's menu. Each camera is
  placed every frame in `place` (`Crossroads` stays still); the sky and the shadows follow the
  active camera (`follow_active_camera`).
- **Input the demos get** (`testapp.rs`, `Demo`): the mouse (move, buttons, wheel, leaving),
  zooming (the wheel and two-finger pinch, `on_zoom`), and **key presses only**: the engine
  (`crates/feather/src/app.rs`) passes `on_key_pressed` without repeats and nothing when a key
  is let go. Holding a key to move needs to know when it is let go.
- **Keys taken.** The test app: the arrows (previous and next demo), `H` (hide the HUD). Demo
  26: `L` load, `S` shadows, `C` culling, `X` extras, `I` interiors, `W` rooms, `M` MSAA, `B`
  run. So `W` and `S` are not free for moving.
- **Touch (Android).** One finger arrives as the mouse (left button), two fingers as `on_zoom`
  (pinch, with the point between them). No keyboard.
- The C++ feather and GuitarPrompter have no free or fly camera, nor key releases, to port.

## Proposal

### Engine: key releases

- `FeatherApp::on_key_released(key)` (default: nothing), called for `ElementState::Released`;
  and, when the window loses focus (`WindowEvent::Focused(false)`), for every key still down,
  so a key let go in another window doesn't keep the camera moving.
- The test app passes it to the demo (`Demo::on_key_released`), as it does presses.
- README (*Writing an application*: input) says so.

### Demo 26: the `Free` camera

- **A fifth camera, `Free`**, after `Above` in the tap cycle, and `F` jumps to it (and back to
  the camera it came from). It starts where the active camera is, looking where it looks.
  Not used by the benchmark run (the run measures the four cameras; during a run `F` does
  nothing, as taps).
- **Keyboard** (while `Free` is active, these keys move the camera instead of their settings;
  the settings stay in the menu):
  - `W` / `S` forward / back, `A` / `D` left / right, `E` / `Q` up / down (or `Space` /
    `Ctrl`), held; `Shift` held: four times as fast.
  - Speed 8 m/s (32 with `Shift`), smoothed (it takes 0.2 s to get going and to stop).
- **Mouse**: holding the left button and dragging looks around (left-right turns, up-down
  tilts, up to ±85°); the wheel changes the speed (×1.25 a notch, 2 to 60 m/s). A tap still
  switches to the next camera (back to `Street`); a long press opens the menu.
- **Touch** (Android, no keyboard): one finger dragging looks around; pinching flies forward
  (fingers apart) and back (together), as far as the pinch.
- **Limits**: never below 1.6 m above the ground (eye height) nor above 300 m, and not farther
  than the city's edge plus 100 m. **No collisions** with buildings or cars: it flies through
  them (see the questions).
- The sky and shadows follow it, as the other cameras.
- The camera's place is not saved between runs (`settings`): it starts where the camera before
  it was.
- **Status and help**: the status line names the camera (`Free`) and, while it's active, a
  line `WASD move  QE down/up  Shift fast  drag: look  wheel: speed  F: back`.

### Checking

- Tests: `on_key_released` reaches the demo; with `Free` active, holding `W` for a second
  moves the camera about 8 m forward, letting it go stops it; dragging turns it; it stays
  within the limits; `W` doesn't switch the rooms while `Free` is active, and does again
  after; a run ignores `F`.
- Windows: fly around (keyboard, mouse, wheel), through buildings, up and down; frame rate on
  Medium and Heavy from a few places.
- Android: the library builds; on the phone (with the other demo 26 checks) drag and pinch.

## Steps

1. Engine: `on_key_released`, releases on losing focus; test app passes it on; README.
2. Demo 15's city: the `Free` view, its camera state, moving and looking, limits.
3. Demo 26: `F`, the keys while free, the mouse and touch, status and help, the run ignoring
   it; tests.
4. Checks, README (demo 26's row and its keys), status here.

## Open questions (my proposed answer in bold)

1. Fly freely (**fly, through walls**) or walk: at eye height on the streets, stopped by the
   buildings?
2. Keys: **`W` `S` `A` `D` `Q` `E` while `Free` is active (settings `W`, `S` then from the
   menu only)**, or other keys that clash with nothing (e.g. `I` `K` `J` `L`... but `I` and
   `L` are taken too; or the numeric keypad)?
3. Mouse look: **while holding the left button** or always (the pointer captured, `Esc` to
   let go)?
4. `Free` also in demo 15 (the same city, but nothing else of demo 26), or **only in demo 26**?
5. Remember where the free camera was between runs: **no**, or yes?

## Decisions

The user agreed to the proposed answers: it flies, through walls; `W` `A` `S` `D` `Q` `E` while
`Free` is active; looking while the left button is held; only in demo 26; its place isn't kept.

## Status

Done:

- Engine: `FeatherApp::on_key_released` (`crates/feather/src/featherapp.rs`), for the keys the
  app was told are down; on `Focused(false)` for every one still down (`app.rs`, `keys_down`).
  The test app passes it to the demo (`Demo::on_key_released`), not for its own keys (arrows,
  `H`).
- Demo 15's city: `View::Free` (a fifth camera, made in code as a copy of `Street`, so the
  scene files don't change), after `Above` in the tap cycle when `CityOptions::free_camera`
  (demo 26 only); it starts where the active camera is; `set_free_view` places it and moves the
  sky and the shadows with it.
- Demo 26 (`demo_026_city_benchmark/free_camera.rs`): held keys with a 0.07 s smoothing (fully
  going or stopped in about 0.2 s), `Shift` ×4, drag to turn (half a turn across the window's
  shorter side; dragging right turns right, down looks down), the wheel's or the pinch's zoom
  flies 25 m per factor e (5.6 m a wheel notch), eased in; limits 1.6-300 m up and the city's
  edge + 100 m. `F` toggles it (not during a run); a run switches to its cameras and drops it.
  The help line shows its keys while it is active.
- Test `city_benchmark_free_camera_is_flown_by_the_user` (`F`, `W` held a second about 8 m,
  stopping, drag turning 22.5° and looking down, the wheel, the ground limit, back with `F`,
  the tap cycle, `W` switching the rooms again afterwards); 92 + 3 tests pass.
- Checked on Windows (debug build, Medium): flying forward, up with `Shift`, turning, looking
  down onto the street, back to `Street` with `F`; no validation errors or warnings.

Still to do: the phone check (drag and pinch), with the other demo 26 checks.
