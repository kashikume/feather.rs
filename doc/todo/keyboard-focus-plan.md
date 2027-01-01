# Plan: keyboard focus and a text field in feather-ui

Status: **implemented**. Checked on Windows; on Android it only builds. What is there now is described in the README
(*Keyboard focus*, *Text fields*).

## Checked

- Unit tests of each rule below, and of demos 33 and 37.
- Windows, debug build, by key and mouse messages sent to the window: in demo 33 Tab, the arrows to cards that had no widget,
  Enter, and Tab into a card and through an area that scrolls; in demo 37 typing with Polish letters, editing, a text wider
  than the field, a click that places the cursor, all three looks, the selection, Enter and Esc. At rest both take no
  processor time. `FEATHER_CHECK_REST` finds nothing in either.

## Left

- **The phone**, which wasn't connected: taps, the on-screen keyboard, a finger dragging over a field. A button that gives the focus
  back to the field (as demo 37's `Clear` does) switches text input off and on again; whether the keyboard flickers is to be seen.
- **Windows, by hand**: AltGr, Shift + Tab, and Ctrl and Alt with letters on a real keyboard; messages can't hold modifiers
  down, so these are only unit tested.
- guitarprompter.rs, in its own repository.

Goal: a UI that can be used with the keyboard, and a one-line text field, on Windows and Android. guitarprompter.rs
needs both for the library's search and for song information (6e and 6f in its `doc/todo/engine-requests.md`).

## What C++ does

Nothing to port. Its widgets get no keys; `LibraryView::onKeyDown` adds key codes to the search itself, `A` to `Z` and
digits only (see [text-input-plan.md](text-input-plan.md)).

## Step 1: focus

The app passes its keys on, and what the hud doesn't take is a shortcut:

```rust
fn on_key_pressed(&mut self, key: KeyCode) -> Result<()> {
    if !self.hud.key_pressed(key)? { self.shortcut(key); }
    Ok(())
}   // also key_repeated, key_released, text_input
```

- **Who gets a key**: the focused widget (`Widget::key_pressed`), then the hud for Tab and Esc.
- **A key has one owner from press to release.** Who took the press gets its repeats and its release; a widget that has
  lost the focus since gets nothing more, and neither does the app. So Enter that closes a field isn't Restart a moment
  later because it is still held.
- **Modifiers**: the hud follows them from the keys it is given. Right Alt is AltGr, also with the Ctrl that Windows
  adds to it, and never Alt.
- **Tab stops**: the widgets for which `Widget::takes_focus` is true, in the order the user reads them
  (`Widget::focus_order`: a `LayoutNswe`'s center comes before its south), going round at the ends.
  Enabled buttons, enabled text fields, grids that have items. Widgets of an app's own opt in.
- **A `ScrollGrid` is one stop**, with a current item. Arrows move it, Enter reports `UiEvent::ItemActivated`. Tab goes on
  to the widgets *in* the current item, then past the grid. Otherwise Tab would go through every button of every item
  that happens to have a widget, and never reach the others. In a grid of one column, Left and Right stay shortcuts.
- **Clicks**: a mouse click decides at the press, a finger when it lifts without having scrolled. Only a widget that says
  so (`Widget::clicked`) gets the focus; any other click clears it.
- **Seen**: a frame inside the focused widget's rectangle, drawn by the hud above everything, clipped like the widget
  (`Hud::set_focus_ring`, with a material of the app's, as for everything a hud draws). Inside, as a list's edges
  would cut one around it. In a grid it is around the current item, also before that has a widget.
- **Scrolling into view** counts as the user's scrolling: reported as `Scrolled`.

## Step 2: text field

`TextField`, from demo 37's `Field` and `edit`.

- **The hud talks to `feather::textinput`**, not the widget: a widget gives its text and action key
  (`Widget::text_to_edit`), and the hud starts, sets and stops. So going from one field to another doesn't stop in between, which
  would hide the on-screen keyboard, and `set` isn't forgotten after any change, the app's included.
- **Text belongs to the key before it.** The text of a key comes after its press. If a shortcut gives a field the
  focus, its letter must not be typed there: text is dropped while the last key pressed is one the field didn't get.
- **Old text**: if the app has changed the text and the on-screen keyboard's edit of the old one arrives before the
  hud has passed that on, the edit is dropped.
- **Enter** confirms and leaves the focus where it is; the app clears it if it is done.

## Not in it

Selecting with the mouse or Shift, the clipboard, moving by words, a blinking cursor (the app could not rest), and Layers
and menus (6d, 6g).

## Checks

- Unit tests of each rule above, without a GPU.
- Windows: demo 33 (grid, buttons) and demo 37 (field), by key messages and by eye; at rest.
- The phone: keys, taps, the on-screen keyboard, a finger dragging over a field.
