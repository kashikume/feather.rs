# Plan: full screen and window from code

Status: done on 2027-01-02. How to use it is in the README, *Full screen*.

Tried on Windows, debug build, demo 40, by messages from a script in a window of its own desktop, on one screen: on and off from
the menu, and on with Alt + Enter, whose check mark follows; from a normal and a maximized window and back, to the same size and place;
asked for while minimized, which waits until the window is back; minimized and restored while in full screen; and opening in full
screen, then to the window, with a build changed for it. No processor time at rest, in full screen, back in the window, and minimized.

Not tried: several screens, real keys and a real mouse, and a call from another thread.

Goal: an app can switch its window to full screen and back, e.g. from a menu, and knows which it is, also after Alt + Enter.
guitarprompter.rs needs both (*Nice to have* in its `doc/todo/engine-requests.md`): full screen in the menu, and a toolbar that hides
itself in full screen.

## What C++ does

- `gp::Application` has `toggleFullScreen()` and `isInFullScreenMode()`; on Android they do nothing and return true. The HUD reads the
  state every frame, to choose what it shows.
- On Windows the full screen is a second window, without a frame, that takes over the rendering thread and the view, and the display's
  mode is changed to the size in the config (1920 × 1080 by default).
- Not to port: the second window, and changing the display's mode.

## What the engine has

Alt + Enter on Windows (`altenter.rs`, `toggle_full_screen` in `app.rs`): the same window covers the screen it is on, without a frame, and goes
back to the size and place it had. Before this, the app couldn't ask for it, and wasn't told.

## The API

```rust
feather::app::set_full_screen(true);    // covers the screen the window is on
feather::app::set_full_screen(false);   // the window as it was

pub struct Display {
    // ...
    pub full_screen: bool,              // told by FeatherApp::on_display_changed
}
```

- **`set_full_screen`** can be called from any thread, as `request_exit`; it is done by the loop right after. Before `App::run` it chooses how
  the window opens. Asking for what already is does nothing. If asked several times before the loop gets to it, the last one counts.
- **While the window is minimized** the request waits, as winit would take the minimized place for the one to go back to.
- **No toggle**: the app knows the state, so its menu row calls `set_full_screen(!display.full_screen)`.
- **The state is in `Display`**, because the layout depends on it as on the safe area: one place to lay out again, told before the first
  `on_resized`, after Alt + Enter too, and followed by a frame also when the app rests.
- **Alt + Enter** stays as it is, and goes the same way.
- **Android**: `set_full_screen` does nothing. `full_screen` was always true at first, as in C++, which is wrong in DeX and other
  windows. Since then the activity tells whether the app is in a window or a split screen (`androiddisplay::set_multi_window`).
  Tried on the Galaxy S25 (Android 17), on its own screen: started in full screen and in a floating window, and from one to the other
  and back while it runs; demo 40's check mark follows. Not tried: DeX, and a split screen.
- Apps don't change, except one that builds a `Display` with all its fields named.

Left out: changing the display's mode, choosing the screen, and remembering the state between runs, which the app can do with its
own settings and the call before `App::run`.

## Steps

1. `set_full_screen` and `Display::full_screen` in the engine, with unit tests.
2. The test app: a row "Full screen" with a check mark in demo 40's menus (View, and the popup menu); disabled on Android.
3. Windows, by a script: from the menu, with Alt + Enter (the check mark follows), from a normal and a maximized window and back, while
   minimized, at start, and no processor time at rest.
4. README (*The screen*), and the APK.
