# Mouse on Android: plan

Goal: **a mouse connected to an Android device works as on Windows**: every button, the wheel,
and moving without a button (hover), through the same `FeatherApp` calls. The case in mind: a
phone on a monitor through a USB hub, with a mouse and a keyboard. Fingers work as today.

Steps 1 to 4, 6 and 7 are done; no real mouse was tried on a device yet.

## What happens today

- **Android** sends mouse events to the activity in two ways: presses and drags as touch events
  (`dispatchTouchEvent`), and hover, the wheel and every single button's press and release as
  generic motion events (`dispatchGenericMotionEvent`).
- **GameActivity** passes both to native code; its default filter lets the mouse through.
- **winit** (0.30.13, and the commit the workspace is patched to) turns every down, move and up
  into `WindowEvent::Touch`, without the button or that it was a mouse, and drops the rest
  (`None // TODO mouse events`).
- **The engine** (`touch.rs`) takes a touch as the left button. So every button is the left one,
  and there is no wheel and no hover.

## What the C++ side does

Nothing to port. GuitarPrompter's `AndroidApp::handleInput` calls `onMouseLeftDown`,
`onMouseLeftUp` and `onMouseMove` for every pointer, mouse or finger, and has no case for hover
or the wheel (they are logged as unknown). On Windows it has separate calls for the right and
middle buttons and the wheel, as `FeatherApp` does.

## Proposal

### The activity takes mouse events before winit does

`MainActivity` overrides `dispatchTouchEvent` and `dispatchGenericMotionEvent`. An event from a
mouse (`SOURCE_MOUSE`, so also a touchpad's, whose tool may be a finger) goes to the engine through a native method and is consumed,
so winit never sees it and it can't press twice. Anything else goes to `super`, as today. This
is the way back already takes (`nativeRequestExit`).

Alternatives not proposed:
- **Patching winit.** The workspace does point winit at an upstream commit, but this would be a
  fork of our own to maintain, and every app needs the same patch lines in its `Cargo.toml`.
- **In each app.** The same code again in every one.

### In the engine: `androidmouse.rs`

- `feather::androidmouse::event(action, buttons, x, y, scroll_x, scroll_y)`, called from the
  activity's UI thread, puts the event in a queue and wakes the loop (`LOOP_PROXY`, as
  `request_exit` does). The loop's thread empties the queue before drawing a frame.
- `AndroidMouse`, a small state machine without Android types, so it is tested on Windows as
  `TouchAsMouse` is. It gives the calls to make:

  | Android                                  | `FeatherApp`                                    |
  |------------------------------------------|-------------------------------------------------|
  | hover enter / move, move with a button   | `on_mouse_moved`                                |
  | the set of buttons down changed          | `on_mouse_button` for each that changed         |
  | `ACTION_SCROLL`                          | `on_mouse_wheel`, and `on_zoom` as on Windows   |
  | hover exit, with nothing after it        | `on_mouse_left`                                 |
  | `ACTION_CANCEL`, or suspended            | left: `on_mouse_cancelled`; others: released    |

- **Buttons come from the event's `buttonState`**, compared with the last one, not from which
  action it was: Android reports a press both as `DOWN` and as `BUTTON_PRESS`, and a second
  button only as the latter. Compared, each change is passed on once. Primary, secondary,
  tertiary and forward are `Left`, `Right`, `Middle` and `Forward`; back is left to Android.
- **Hover exit is held back** for 50 ms: Android also sends it right before a press, where
  `on_mouse_left` would drop the highlight and end what the app is doing. (Waiting only until the
  queue is empty wouldn't do: the loop may empty it between the two.)
- **A finger down** makes the mouse let go and leave first, or its leaving, told late, would end
  the finger's drag.
- The mouse and the wheel share the code Windows uses (cursor, `WheelZoom`, window title), moved
  out of `on_window_event` into functions both call.

### Mouse or finger: `on_pointer_kind`

A new method of `FeatherApp`, doing nothing by default, so existing apps compile unchanged:

```rust
/// Called before the first mouse call that comes from another kind of pointer than the last.
fn on_pointer_kind(&mut self, _kind: PointerKind) -> Result<()>   // Mouse or Touch
```

`Mouse` is assumed on Windows and `Touch` on Android until told otherwise. Apps need it where a
drag should differ: a finger pulls the view along, a mouse turns it.

### In each app

- `MainActivity`: the two overrides and `nativeMouseEvent`; `android.rs`: its JNI function, one
  line calling the engine.
- **Odk27K** (a separate repository, after the engine is pushed): the direction of looking around
  in the walk is chosen by `cfg!(target_os = "android")` in `on_mouse_moved`; it should be by
  `PointerKind`. Its right-button drag needs no change.

## Risks, to check on the device

- **Back.** A mouse's side button arrives as back on Android, and some devices are said to do
  this for the right button. Back ends the app. With apps targeting Android 16+ the back
  callback doesn't say what caused it. If the right button does it on the S25, the callback has
  to ignore a back that comes together with a mouse button.
- **Esc** reaches winit as `KeyCode::Escape`; whether Android also makes it back isn't known.
- **The keyboard** should work already (winit passes keys on), but has never been tried.
- **On a monitor** the window may have another size, density or refresh rate, and Samsung DeX
  shows apps in windows. Whether the activity survives plugging the monitor in, and whether
  positions match in a DeX window, has to be tried.
- **A touchpad's** two-finger scroll is sent as a drag without buttons, not as a wheel. It is
  left out here; such events must not be taken for a press.

## Steps

1. *Done.* **`AndroidMouse`** and the queue, with unit tests: each button alone and two together, a
   press reported twice, hover exit before a press and alone, wheel, cancel, suspend.
2. *Done.* **The event loop**: the shared mouse functions, emptying the queue, `on_pointer_kind`.
   Windows behaves as before (checked in the window: the right, middle and left buttons, each
   pressed and released once).
3. *Done.* **The test app**: `MainActivity`, `android.rs`, and a line logging mouse calls to check with.
4. *Done*, 2027-01-01, on the Galaxy S25. **On the phone, without the hub**: events injected through Android's
   input API: hover, the left and the right button, the wheel.
5. **On the phone with the hub, monitor, mouse and keyboard**: every button, hover, wheel, drags,
   a finger and the mouse in turn, Esc, the side buttons, plugging in and out while running.
   Needs the user.
6. *Done.* **Docs**: `android.md` (a new *Mouse*), README, and a pointer in the tutorial, whose app
   stays without it.
7. *Done.* **Odk27K**, once the engine is pushed (see *In each app*).

## Decided

1. **The mouse's side "back" button** leaves the app, as back does everywhere on Android.
2. **Esc** is only a key for the app, as on Windows.
