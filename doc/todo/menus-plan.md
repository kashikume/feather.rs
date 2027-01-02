# Plan: menus in feather-ui

Status: done on 2027-01-02, but for what is under "Not tried". How to use them is in the README, *Menus*.

Tried on Windows, debug build, demo 40, by mouse and key messages from a script: the bar by click, hover and F10, the submenu of 100
rows by keyboard and wheel, a shortcut while a menu is open, the popup at the pointer, a submenu that opens to the left, the panel at both
sides with its levels and back, the window resized with a panel open; no processor time at rest with a panel open.
By unit tests only: fingers, and the submenu that opens when the pointer waits on its row (to messages from a script Windows
adds that the pointer left the window).

Not tried:

- The Galaxy S25, which wasn't connected: taps, dragging the long list, whether rows of 48 dp are hit well, and the panel beside the
  camera's cutout.
- Back on Android, which doesn't reach apps yet; `Hud::close_top` is unit tested.
- A real mouse and keyboard, and a touch screen on Windows.

Goal: a popup menu, a panel with the same menu for touch, and a menu bar, on top of the popups of
[popups-plan.md](popups-plan.md). guitarprompter.rs needs them (6g in its `doc/todo/engine-requests.md`).

## What C++ does

GuitarPrompter's menus are native ones of Windows (`easywin::Menu`): rows with a command each, a shortcut text after a tab, and
`setItemEnabled`, `setItemChecked` and `setName` by the row's id. Android has none of it. Not to port: the limit of 20
sections, as a native menu has a fixed block of ids, and commands as callbacks. The ids and the changes by id stay.

## Description

```rust
let file = Menu::new()
    .row(MenuRow::new(OPEN, "Open...").icon("📂").shortcut("Ctrl + O"))
    .separator()
    .row(MenuRow::new(REPEAT, "Repeat").checked(true))
    .submenu(MenuRow::new(SECTIONS, "Sections"), sections);
let menu = hud.add_menu(Menu::new().submenu(MenuRow::new(FILE, "File"), file));
hud.set_menu_checked(menu, REPEAT, false);      // also enabled, text, icon; any time, by id
```

- The hud keeps the description; what is open shows it and follows its changes. `menu_mut` changes anything, as the list of sections.
- Ids are the app's, unique in a menu, also for rows with a submenu.
- **One description for all**: a menu whose rows are `File`, `Edit`... is the bar's titles, and the first level of the panel.
- `MenuLook`, given when a menu is opened, has everything that is seen. So the same menu has high rows in the panel and low ones in the popup.

## Widgets

- `MenuList`, made by the hud: one level. It draws its rows itself, labels only for those in view, as one submenu has over 100. It
  scrolls by itself (`Scroll`), and is as high as its rows; the layer makes it smaller.
- `MenuBar`, in the app's layout: the titles.

## Popup and panel

- **Popup**: each level is a popup of its own beside its row, over the layers there are. It closes with its row, if that is scrolled away
  or goes.
- **Hover** opens a submenu after a quarter of a second, and closes the one of another row; else a pointer on its way to a submenu would
  lose it over the rows between. The hud needs frames for that time only.
- **Panel**: one layer, at the window's edge, as high as the area. It goes on under what the area leaves free at that side, with
  the rows clear of it. Its levels replace each other; back restores the position. The row that goes back stays at the top while the others scroll.

## Keyboard

- The top level has the focus as long as the menu is open, without the focus frame: the lit row shows it.
- Left and Right that have nothing to do are still taken, or they would seek in the song behind the menu.
- What the pointer lights and what the keys do is one row. A pointer that stands still doesn't take it back from the keys.
- Other keys stay the app's shortcuts, as with every popup.

## Events

`UiEvent::MenuChosen { menu, row }`, after the menu has closed and the focus is back, so that the app can open a dialog at once.
`LayerClosed` only for a menu the app opened, not for submenus and the bar's.

## Not in it

Letters underlined for Alt, menus torn off, native menus. Back on Android still doesn't reach apps (see popups-plan.md).

## Checks

- Unit tests of each rule, without a GPU, and of demo 40.
- Windows: demo 40 by mouse, keys and touch, and at rest.
- The phone: the panel with large rows, taps, the long list by finger.
