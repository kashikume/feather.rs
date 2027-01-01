# Plan: buttons with states and icons

> Archived on 2027-01-01: done. Its check on the phone is in the open Android items
> ([../todo/android-plan.md](../todo/android-plan.md)).

Goal: **a `Button` of `feather-ui` that can show a command**: disabled, on or off, an icon next to the
text, contents that don't have to be in the middle, and a size that follows them. Guitar Prompter's
toolbar and menus are built from one table of commands; in C++ each has a `CommandState` (`enabled`,
`checked`) and an icon, and the toolbar had a second picture for a command that is on. How to use it is
in the [README](../../README.md#buttons); this is why it is as it is.

The code is `crates/feather-ui/src/button.rs`, its tests `button_tests.rs`.

## Two labels, not any widget

The button has two labels, text and icon, and places them itself. The other way was a button that
holds any widget, such as a `Stack`. That needs a way for the contents to learn the button's state, a
rule that they take no input, and a widget for each part, all for the two contents that are needed.
The stack also couldn't keep the icon's room in a row that has none. A widget with other contents can be
written by an app.

## Looks

One look at a time, of eight, and not a flag for each state with its own material: what "on and under the
pointer" looks like is for the app to say. Missing ones fall back as the README's table says:

- `OnHover` to `On` before `Hover`: a switch that stops looking on under the pointer is misleading.
- `OnPressed` to `Pressed` before `On`: pressing is short, and on a phone it is the only sign that the
  tap arrived.
- `OnDisabled` to `Disabled` before `On`: that it can't be clicked matters more.

`ButtonLook` is `#[non_exhaustive]`, for the look of the keyboard's focus.

## Colours

The text's colour is a uniform on its node, not a material for each state. Glyphs with one material are
one draw call whatever their colours; a material for each state would start a new call at every button
whose state differs from the one before. Demo 35 draws 259 nodes in 10 calls. The price: the shader needs
a uniform called `color`, and a change of colour makes the scene work out the uniforms of that text's
glyphs again. Without an instance block in the shader every glyph is a call anyway.

Backgrounds do have a material for each look, as before, so there the calls follow the states.

Icons are a little behind the texts. At the same depth nodes are drawn in the order of the widgets, so
icon and text would take turns, two calls for each button.

A button that was given no colours doesn't touch the uniform: Guitar Prompter sets it by hand today.

## Setting states in every frame

`Hud::get_mut` can't know what is done with the widget, so it always asks for a layout.
`Hud::set_button_enabled` and `set_button_on` compare, change the button's nodes at once and never ask
for one. The methods are on the hud, as only it has both the widget and the scene.

The button knows whether the pointer is over it while it is disabled too. So it lights up when it is
enabled, and the hud needs to know nothing about it.

## Size

`WidgetBase` now knows whether its width and height were set. `set_measured_size` is for a widget's
`measure` and counts only where none was. Padding, gap and icon room are 0 by default, as margins and
gaps are elsewhere, so buttons that exist look the same.

## Checked

- The draws of demos 21, 30, 32, 33 and 34, of the test app's HUD and of demo 26's menu before and after
  the change of `Button`: node, mesh, material, place, clip and uniforms, after 40 presses each across the
  window for the demos. The same, but for the playing cursor of demo 30, which goes by the clock.
- On Windows, a debug build without validation messages, in real windows driven by a script: demo 35's
  toolbar, menu, disabled buttons and the one that enables another; demo 26's menu; demos 30 and 32.
- By tests only: lighting up under the pointer without a press, as the script's pointer isn't the real
  one and Windows says at once that it left.
- Nothing was tried on a phone.

One thing is different for a button with a `hover_material` and no `material`: its background goes when the
pointer does. It used to stay.

## Left out

"…" at the end of a text that is cut; a button that switches itself; images as icons.
