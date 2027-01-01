# Plan: click, double click, and a long press as the right click

> Archived on 2027-01-01: done. Its check on the phone is in the open Android items
> ([../todo/android-plan.md](../todo/android-plan.md)).

Goal: the engine tells an app **what a press turned out to be: a click, a double click, a right click
or a drag**, in the same way for a mouse and a finger, and as Windows does. A finger held still is the
right click.

It is decided **when the button or the finger is released**: only then is it known.

How to use it is in the [README](../../README.md#clicks). The code is `crates/feather/src/click.rs` and
`touch.rs`.

## What Windows does

| | Mouse (window messages) | Finger (XAML's events) |
|---|---|---|
| Click | down, up; nothing is held back to wait for a second click | `Tapped` |
| Double click | down, up, **double click**, up: it takes the place of the second down | `Tapped` for the first tap, `DoubleTapped` for the second, with no second `Tapped` |
| When it is double | the second press is within the time and the rectangle the user has set | within the time the user has set |
| Right click | the right button's down and up | held: `Holding`, then `RightTapped` **only when the finger is released** |

- So a single click always acts at once, and an app where the two mean different things has to undo or
  put off the first one itself. Microsoft's page for `DoubleTapped` says the same.
- On the computer this was written on the time is 500 ms and the rectangle 4 x 4 pixels
  (`GetDoubleClickTime`, `SM_CXDOUBLECLK`, `SM_CYDOUBLECLK`).
- Microsoft's pages read for this don't say what happens when a finger moves after being held, nor
  whether `DoubleTapped` comes at the second press or its release.

Sources: [WM_LBUTTONDBLCLK](https://learn.microsoft.com/en-us/windows/win32/inputdev/wm-lbuttondblclk),
[About Mouse Input](https://learn.microsoft.com/en-us/windows/win32/inputdev/about-mouse-input),
[RightTapped](https://learn.microsoft.com/en-us/uwp/api/windows.ui.xaml.uielement.righttapped),
[DoubleTapped](https://learn.microsoft.com/en-us/uwp/api/windows.ui.xaml.uielement.doubletapped).

## What we have today

- **The engine** passes presses, moves and releases on, and a finger as the left button. It tells
  nothing of what they add up to, and a finger can't make a right click.
- **Every app works it out itself**: demos 15 and 26 each have a distance for a tap, demo 26 a timer for
  its long press, Odk27K a distance and a double tap (400 ms, 40 pixels).
- **C++**: nothing to port. GuitarPrompter has neither a long press nor a double click. On Windows its
  `Overview` uses the right button's press (sets where playback ends) and its release over the same
  object (`alternateClick`), so a right click needs both.

## Proposal

### A new call: `on_click`

```rust
/// A press was released without having been dragged: a click. It comes right after the release's
/// `on_mouse_button`.
fn on_click(&mut self, _click: Click) -> Result<()> { Ok(()) }

pub struct Click {
    pub button: MouseButton,
    /// 1, or 2 for a double click. The click before it was told as 1.
    pub count: u32,
    /// Where it was pressed, in window pixels.
    pub x: f32,
    pub y: f32,
}
```

| What the user does                     | `on_click`                         |
|----------------------------------------|------------------------------------|
| click, tap                             | `Left`, 1                          |
| double click, double tap               | `Left`, 1, then `Left`, 2          |
| right click; a finger held, then lifted | `Right`, 1                         |
| drag, pinch, a cancelled press         | none                               |

A third quick click is a 1 again, as in Windows' messages.

### The calls there are today stay

Presses, moves and releases come at once, as now. **The left press isn't held back until the
release**: then a button wouldn't look pressed under a finger, a drag would begin late, and a touch
wouldn't stop a fling. Only what it *was* is told at the end. Existing apps see one difference, the
long press:

| Finger                                  | Calls                                                      |
|-----------------------------------------|------------------------------------------------------------|
| down, moves                             | as today: the left button                                  |
| lifts, not held                         | as today, and `on_click(Left)` if it didn't move             |
| **lifts after 0.5 s without having moved** | `on_mouse_cancelled()`, `on_mouse_left()`, `on_mouse_moved(x, y)`, `on_mouse_button(Right, true, x, y)`, `on_mouse_button(Right, false, x, y)`, `on_click(Right)`, `on_mouse_left()` |
| held, then moves                        | a drag with the left button, as today                      |

- The left press is **cancelled**, so nothing is clicked with the left button as well. Apps handle
  this already, as a pinch does the same.
- Code written for the right mouse button works without a change.
- **No question to the app is needed**, unlike in this plan's first version, where the right button
  went down during the hold. A knob or slider held and then moved is still dragged, as nothing is
  decided before the finger lifts.
- It changes one thing for every app: a button held longer than 0.5 s by a finger and released is
  right-clicked, not clicked. That is how Windows does it too.
- There is no right drag by finger, and nothing shows that the finger was held long enough.
- A mouse's left button held long stays a left click.

### When is it a click

| | Mouse | Finger |
|---|---|---|
| Moved at most, from the press | 4 density-independent pixels | 8 |
| Double: time between the two presses | `GetDoubleClickTime()` on Windows, 500 ms on Android | 400 ms |
| Double: distance between them | the system's rectangle on Windows, 4 on Android | 24 |
| Held for a right click | - | 500 ms |

Once moved too far it is a drag, even if it comes back. A press of another button, a pinch, a drag or
a cancelled press between two clicks makes the second a 1. So does a long press.

One difference from Windows' messages: the double click is told at the second **release**, not at
the second press. A finger's second press can still become a drag, a pinch or a long press.

### An app with a UI

`on_click` also comes for a click on a feather-ui button, because the engine doesn't know what is
there: two quick presses of "+" are a double click. The app leaves out clicks whose press its `Hud`
took, as it does for the press. The README shows how.

### In the engine

- `click.rs`, a small state machine without the system's types, given the time, so tests need no
  waiting. Both mice and the touch calls go through it.
- `TouchAsMouse` keeps when and where the finger went down and whether it moved too far, and makes
  the right click when it lifts. No timer is needed.
- Times are taken when the loop gets an event, so a slow frame between press and release would make a
  tap look longer. So a hold is counted only up to the last frame that began with the finger still down
  (`TouchAsMouse::still_down`): winit passes on all touches before it asks for a frame.

### In the test app

- `TestApp` passes `on_click` on unless its own HUD had the press.
- **Demo 26**: the right click opens the menu and a click switches cameras; its timer and distance go
  away. The menu opens when the finger lifts, no longer during the hold, and on Windows by a right
  click, no longer by holding the left button.
- **Demo 15**: its tap becomes `on_click`.
- **Demo 25** (the map): a double click zooms in on that point.

## Left out

- **Right clicks in feather-ui** (a context menu of a card). It needs the button in the widgets' calls.
- **A sign that the finger was held long enough** (Windows shows a square), and a vibration.
- **Windows touch screens**: the engine doesn't map touches there, and it hasn't been tried on one.
- **Odk27K and guitarprompter.rs**, in their own repositories after the engine is pushed. Odk27K can
  drop its timing; undoing what the first tap did stays its own.

## Steps

1. **`click.rs` and `touch.rs`**, with unit tests: click, double, triple; too late, too far; a drag that
   comes back; held and lifted; held and then moved; a pinch, a cancel and a suspend at each point;
   two buttons at once.
2. **`FeatherApp::on_click`** and the event loop, for the mouse on Windows and Android, and touch.
3. **The test app**: `TestApp`, demos 15, 25 and 26, with tests.
4. **Docs**: the README, `android.md` (*Touch*, *Mouse*), the phone checks in `android-plan.md`; this plan
   goes to the archive.
5. **The APK** to OneDrive. On the phone: whether the times and distances feel right, and holding a
   scrollbar's knob before dragging it.
