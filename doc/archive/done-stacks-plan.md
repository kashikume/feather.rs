# Plan: stacks

> Archived on 2027-01-01: done. Its check on the phone is in the open Android items
> ([../todo/android-plan.md](../todo/android-plan.md)).

Goal: **layouts of `feather-ui` that place any number of widgets in a row, a column, or a row that
goes on in the next line.** Guitar Prompter needs them for its song cards, rows of buttons, menus, a
form and dialogs. How to use them is in the [README](../../README.md#stacks); this is why they are as
they are. The C++ engine has nothing like it: its featherui has only `layout_nswe`.

The code is `crates/feather-ui/src/stack.rs`, its tests `stack_tests.rs`.

## One type

`Stack::row()`, `Stack::column()`, `Stack::wrapping_row()`, filled by `with(widget)` as `LayoutNswe`
is, or `with_weight(widget, 1.0)`. Adding, moving and removing are the same for all three, so three
types would have had the same methods three times.

The weight belongs to the place in the stack, not to the widget's base: it means nothing anywhere else.
A widget with a weight ignores its preferred size, so equal weights give equal widths (a form's texts
and fields line up from row to row). The stack's preferred size does count it: it is the one at which
every share is at least what its widget prefers.

## Height from width

`measure` goes from the children up and knows no width. Added is one method with a default,
`Widget::height_at(width, cx)`: the preferred height. Nothing changes for widgets that don't have it.
It is asked while arranging, parents first, when widths are known: by the stacks, `LayoutNswe` (north
and south), `ScrollArea`, and the hud for widgets that don't fill their height. They ask through
`LayoutContext::outer_height_at`, which takes margin, alignment and visibility into account.

Instead of:

- a width given to `measure`: changes a method every app's widget has, and a width isn't known there
  for children of a row;
- laying out twice, the second time with the widths of the first: twice the work for every change, and
  a wrapping row in another needs a third time.

A widget asks again for what is below it, so a layout takes the number of widgets times how deep stacks
are in each other. It grows with the number in a stack, not with its square (tested by counting).

## Edges

Each edge is worked out from the sizes and weights before it, in `f64`, and is one number for both
neighbours; the last share ends at the stack's own edge. Edges aren't rounded to whole pixels: areas
scroll by parts of pixels, and the parts would change size while they do.

A line is full when it is over by more than 0.01 units, so that a row given just the width it asked for
doesn't wrap because of rounding.

## Handles to removed widgets

The hud gives a removed widget's place to the next one added, and a handle was only that place. A
widget removed from the hud but not from its stack would have shown up again as another one. Handles
have a serial number now, so an old one names nothing, as `Hud::remove` always said.

## In the test app

Demo 34 is new. Demo 26's menu was ten `LayoutNswe` in each other, and demo 33's buttons were placed by
a calculation: both are stacks. `InfoPanel` stays a widget of its own: with every second line indented,
a least width and lines that come and go in pairs, it would have become longer.

## Checked

On Windows, debug builds with the validation layers and no messages from them, in real windows driven
by a script: demo 34 at 60 widths without a seam between the three parts, its buttons, the wheel; demo
33; demo 26's menu at two window sizes. Twelve faults were put into the code one at a time, and the
tests caught each. Nothing was tried on a phone.

## Left out

Columns aligned over several rows, animated places, order from right to left. A `Label` with wrapped
text still breaks where its `TextBuilder` says, not at the width it gets.
