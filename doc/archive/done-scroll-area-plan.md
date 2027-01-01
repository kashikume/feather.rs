# Plan: scrolling areas

> Archived on 2027-01-01: done. Its check on the phone is in the open Android items
> ([../todo/android-plan.md](../todo/android-plan.md)).

Goal: **an area of `feather-ui` that shows a part of something larger and is moved by finger, wheel
and scrollbar, also for lists of a thousand items.** Guitar Prompter needs it for its library of
about 1000 song cards. How to use it is in the [README](../../README.md#scrolling); this is why it is
as it is.

## Status

Done on 2027-01-01. No phone was connected: nothing was tried by finger, only in tests and with the
mouse.

The code is in `crates/feather-ui/src/`: `scroll.rs` (the position, dragging, flinging, the
scrollbars), `scrollarea.rs`, `scrollgrid.rs`, and who gets a press in `hud.rs`.

## Press or scroll

**The hud decides, not the widgets.** It knows the areas around what was pressed. Once the finger has
moved more than the distance, it cancels the widget's press, by the `mouse_cancel` that a pinch uses
too, and gives the drag to an area. So buttons, and widgets of an app's own, work in an area without
knowing of it. The alternative, a button that waits before it looks pressed, would make every button
slower to answer.

- The longer way, across or down, is the direction. The innermost area that can move that way takes
  it; else the innermost that scrolls on that axis.
- The content moves by what goes beyond the distance, so it doesn't jump.
- A widget that is itself dragged says so when pressed (`EventContext::keep_press`).
- A release far away without a move in between is no click either.

## Flinging

The speed comes from the finger's last 80 ms; one that stood still for 40 ms flings nothing. The way
is a formula of the time since the release (falling by a factor of e in 0.4 s), not a sum over frames:
it is the same at 60 and 120 frames a second. The time is the one of `on_update`, which is even, and
is given to `Hud::advance`. `update` stays for huds that don't scroll.

## Long lists

**The app is asked for widgets, every frame, with a closure** (`Hud::fill`), and is handed those that
went out of view. Instead of:

- a closure or a trait object kept in the grid: it would have to own or share the app's songs;
- events such as "item 17 is needed": the app would answer a frame later, and the row would be
  empty for that long;
- making all the widgets and hiding most: 1000 cards of several widgets are laid out at each change.

The grid keeps to items of one size, so what is in view is a division. It remembers the item at the top
and how far it is scrolled past, and works the position out from that when the width or the items
change. That item therefore stays also when one is put before it at the very beginning of the list.

A widget isn't given to another item while the app has events of it that it hasn't read, so that a click
is never taken for one on another card.

## Cancelled touches

winit reports Android's `ACTION_CANCEL` as `TouchPhase::Cancelled`. The engine turned it into a
release, which clicked the button under the finger. It calls `on_mouse_cancelled` now, as for a pinch.

## Changes an app notices

- `UiEvent` has a new variant, `Scrolled`: a `match` without `_` needs an arm.
- To scroll by finger: `Hud::advance(time)` in place of `update`, and `Hud::set_pointer_kind`.

## Checked

On Windows, a debug build with the validation layers and no messages from them: demos 33 and 21 in real
windows, driven by mouse messages from a script: wheel, dragging with *Mouse drag* on, a fling stopped by
a click that marks nothing, going to card 500, and resizing with the same cards at the top.

Tests: the scrolling tests are in `scroll_tests.rs`, with given times; one more runs demo 33. Thirteen
faults were put into the code one at a time, and the tests caught each.

Measured with `scrolling_benchmark` in the test app (release, Windows, 1600 × 900, no GPU), microseconds,
two runs alike:

| Cards   | Update at rest | Scrolling, median | Scrolling, 95 % | Walking the nodes, at rest / scrolling |
|---------|----------------|-------------------|-----------------|------------------------------------|
| 100     | 0.2            | 25                | 86 to 88        | 41 / 47                            |
| 1000    | 0.2            | 23                | 82              | 40 / 47                            |
| 100,000 | 0.2            | 23                | 82              | 40 / 47                            |

To run it again: `cargo test --release -p testapp --lib -- --ignored scrolling_benchmark --nocapture`.

## Left out

Bouncing at the ends, pull to refresh, snapping, scrolling by keyboard, zooming the content, items of
different heights.
