# Plan: the app may refuse that the window is closed

Status: done on 2027-01-02.

Tried on Windows, debug build, demo 41, by messages from a script in a window of its own desktop: `SC_CLOSE`, which the X, the
window's menu and the taskbar send, Alt + F4 as key messages, both at rest and with the dialog already open; `SC_CLOSE` while minimized,
from a normal, a maximized and a full screen window; save, discard and cancel. No processor time at rest, before and with the dialog.

Then tried by hand by the user, who reported no faults: the X, Alt + F4, and the taskbar while minimized.

Goal: an app can ask about unsaved changes before its window closes. guitarprompter.rs needs it (8 in its
`doc/todo/engine-requests.md`). How to use it is in the README, *Closing the window*.

## What C++ does

`easywin::Window::setOnClose` takes `WM_CLOSE` for a function of the app's. GuitarPrompter doesn't ask about changes with
it. Nothing to port but the idea.

## The call

```rust
fn on_close_requested(&mut self) -> Result<bool> { Ok(true) }   // whether the window may close
```

- Windows sends the same message for the X, Alt + F4, the window's menu and the taskbar, and winit makes `CloseRequested` of it.
  The app is asked there, each time.
- **No** leaves everything as it is. Like any input it is followed by frames, so a resting app shows its dialog at
  once. A minimized window is restored after the answer: to the size it had, maximized and full screen too.
- **An error** is logged, as that of other calls, and counts as no: an app that failed to ask hasn't saved anything.
- **`app::request_exit`** never asks. A close that comes between it and the end of the loop isn't asked about either.

Not done, as not needed: asking when Windows shuts down or the user signs out, and anything on Android, where no such event
comes; `on_suspended` and `on_destroy` are as before.

## Steps

1. The call in `FeatherApp`, and `App::run`'s answer to `CloseRequested`.
2. Demo 41: a text with unsaved changes, and a dialog with save, discard and cancel.
3. Windows: the X, Alt + F4, the taskbar while minimized (also from maximized and full screen), at rest, and closing again with the dialog open.
