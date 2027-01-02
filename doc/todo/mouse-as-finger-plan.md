# Plan: the mouse as a finger

Status: done on 2027-01-02.

Goal: an app's touch interface can be tried on Windows with a mouse alone. guitarprompter.rs needs it (13 in its
`doc/todo/engine-requests.md`), for `guitar-prompter.exe /touch`. How to use it is in the README, *The mouse as a finger*.

The C++ feather and GuitarPrompter have nothing like it.

## How

- `app::set_mouse_as_finger(bool)`, read when `App::run` starts. The app reads its command line itself.
- The event loop passes the left button and the moves to `TouchAsMouse`, which makes calls of Android's touches, so a press,
  a drag, a long press and their thresholds are the same as there.
- `on_pointer_kind(Touch)` comes once, after `on_create`.
- The wheel with Ctrl zooms, in place of two fingers. Without Ctrl, and the other buttons: nothing.
- When the window loses the focus, a press is cancelled, as its release may never come.
- The test app takes `/touch` before or after the demo's number, whatever the case.

## Tried

On Windows, debug build, by messages from a script: demo 40 (no hovering, a tap, the right button does nothing, holding opens the
popup menu, 0 ms of processor time in 2 s at rest), demo 21 (the list dragged and flung, the wheel does nothing; without
`/touch` the wheel scrolls and dragging doesn't; losing the focus during a drag ends it, and the next one works), demo 25 (the wheel zooms with Ctrl only).

Not tried: a real mouse, a touch screen on Windows.
