//! A small UI library on top of feather, after the C++ engine's `featherui`: widgets
//! (layouts, stacks, labels, buttons, text fields, scrollbars, scrolling areas), popups, dialogs and menus, laid out in the window, drawn
//! in a scene of their own and fed the mouse and the keyboard by a `Hud`.
//!
//! ```ignore
//! let mut hud = Hud::new(Scene::load(assets, "ui_scene.json")?)?;
//! let next = hud.add(Button::new().material(m).with_size(48.0, 96.0)
//!     .with_align(Align::End, Align::Center))?;
//! let root = hud.add(LayoutNswe::new().with(Slot::East, next))?;
//! hud.set_root(Some(root.into()));
//! // Every frame: hud.advance(time)?; on input: hud.mouse_down(x, y)? ...; then
//! for event in hud.take_events() {
//!     if event == (UiEvent::Clicked { widget: next.into() }) { /* ... */ }
//! }
//! ```

pub mod button;
pub mod focus;
pub mod hud;
pub mod label;
pub mod layers;
pub mod layout;
pub mod menu;
pub mod menus;
pub mod rect;
pub mod scroll;
pub mod scrollarea;
pub mod scrollbar;
pub mod scrollgrid;
pub mod stack;
pub mod textfield;
pub mod widget;

pub use button::{Button, ButtonLook};
pub use focus::KeyInput;
pub use hud::Hud;
pub use label::Label;
pub use layers::{ClosedBy, LayerId, PopupPlace};
pub use layout::{LayoutNswe, Slot, Spacer};
pub use menu::{Menu, MenuBar, MenuLook, MenuRow};
pub use menus::{MenuId, MenuSide};
pub use rect::Rect;
pub use scroll::{DragScroll, Scroll};
pub use scrollarea::ScrollArea;
pub use scrollbar::{Orientation, Scrollbar};
pub use scrollgrid::ScrollGrid;
pub use stack::Stack;
pub use textfield::{TextField, TextFieldLook};
pub use widget::{
    Align, EventContext, LayoutContext, UiEvent, Visibility, Widget, WidgetBase, WidgetId,
};

#[cfg(test)]
mod button_tests;
#[cfg(test)]
mod focus_tests;
#[cfg(test)]
mod layers_tests;
#[cfg(test)]
mod menus_tests;
#[cfg(test)]
mod scroll_tests;
#[cfg(test)]
mod stack_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod textfield_tests;
