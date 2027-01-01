# Plan: popups and modal dialogs in feather-ui

Status: **implemented**. Checked on Windows; on Android it only builds. What is there now is described in the README
(*Popups and dialogs*).

## Checked

- Unit tests of each rule below, and of demo 39.
- Windows, debug build, demo 39 by mouse and key messages sent to the window: menus at the top right, left and bottom left edges
  and at the pointer, a submenu by keyboard, the long list and the wheel over it, a click outside on a button, the window made smaller and larger with
  a popup and the dialog open; typing in the dialog, `H` and Space not reaching the app, Tab, and Esc. At rest, with the dialog open,
  about nothing (16 ms of processor time in 2 s). `FEATHER_CHECK_REST` and the validation layers report nothing.

## Left

- **The phone**, which wasn't connected: taps, a finger in the long list, the dialog above the on-screen keyboard, the safe
  area.
- **Back on Android**, see below.

Goal: something above the rest of a UI: popups (later menus) and modal dialogs, by finger, mouse and keyboard.
guitarprompter.rs needs it (6d in its `doc/todo/engine-requests.md`); menus (6g) are built on it.

## What C++ does

Nothing to port. `featherui` has one tree of widgets; GuitarPrompter's dialogs and menus are windows of Windows' own
(`easyui`, `easywin`), which Android hasn't.

## Layers

A stack of layers above the root, each with a widget of the app's as its content:

```rust
let menu = hud.open_popup(content, PopupPlace::Below(button.into()))?;
let ask = hud.open_dialog(content, Some(dim_material))?;
hud.close_layer(ask)?;
if !hud.close_top()? { /* back on Android: nothing was open */ }
```

- **Drawn** each 20 units in front of the one below, as transparent nodes are sorted by depth; the focus frame is in front of
  its own layer only. A dialog's dimming is between the two.
- **Input** goes to the top layer. If that is a popup, also to the popups right below it, its parents. Not to the root
  or a dialog below: a click there is one outside. Where two are on top of each other, only the upper one gets it.
- **Closing** is told by `UiEvent::LayerClosed`, with `ClosedBy::User` (Esc, back, a click outside) or `ClosedBy::App`
  (everything else). The popups that belong to a closed layer close with it, a dialog above it doesn't: a command of a menu may open a
  dialog and then close the menu. The content stays in the hud, to be opened again or removed.
- **Refusing**: after `set_ask_to_close(layer, true)` the user's closing only reports `UiEvent::CloseAsked`, and the app
  does what it likes.

## Popups

- **Where**: at a point, or below, above, right or left of a widget. It goes to the other side if only that has room, and else
  moves along until it is inside. Only if it is larger than the area is it made smaller, and cut.
- **Its widget**: the popup follows it, and closes when it is out of view, hidden or removed.
- **A click outside** closes all popups it is outside of, and is taken, with its release. A click in a parent closes those
  above and does what it does there.

## Dialogs

- In the middle of the area of `Hud::set_layer_area`, one for all layers, as what it keeps clear of (safe area, on-screen
  keyboard) is the same for all. Popups stay inside it too.

## Keyboard

- Tab stops and the focus are only those of the top layer. Opening a layer puts the focus aside, closing gives it back. If a layer in the
  middle closes, the one above it gives the focus back to where the closed one would have.
- With a dialog anywhere in the stack, the hud takes every key and text, also the repeats of a key the app had before. Only the
  release of such a key still goes to the app, which waits for it.
- With only popups open, what they don't use is a shortcut, as before.

## When layers change

Opening or closing ends what the pointer does: the widget that has the press gets `mouse_cancel`, scrolling and flings
stop, lit widgets go dark. The release is still taken. A click is over before the app hears of it, so it can't close what it opened.

## Not in it

Menus, animations, moving and resizing dialogs, windows of the system.

**Back on Android** doesn't reach apps yet: the activity ends the app (8 in guitarprompter.rs's requests, *Asking before
closing*). `close_top` is what an app calls then.

## Checks

- Unit tests of each rule, without a GPU, and of demo 39.
- Windows: demo 39, by messages and by eye, and at rest.
- The phone: taps, the on-screen keyboard with the dialog above it, the safe area.
