//! The keyboard: which widget has the focus, who gets a key, and the text input of the focused
//! widget.

use std::any::Any;
use std::collections::{HashMap, HashSet};

use anyhow::Result;
use feather::clip::ClipRect;
use feather::math::Vec2;
use feather::textinput::{self, ActionKey, TextInput, TextState};
use winit::keyboard::KeyCode;

use crate::hud::Hud;
use crate::rect::Rect;
use crate::scrollgrid::ScrollGrid;
use crate::widget::{position_transform, quad_transform, WidgetId};

/// The frame around the focused widget is in front of all widgets of its layer.
const RING_Z: f32 = 10.0;

/// A key pressed or repeated, as the focused widget gets it (`Widget::key_pressed`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct KeyInput {
    /// The physical key, whatever the keyboard layout makes of it. What it types comes as text.
    pub key: KeyCode,
    /// It is held down and repeats.
    pub repeat: bool,
    pub shift: bool,
    /// Ctrl, but not the one Windows adds to AltGr.
    pub ctrl: bool,
    /// The left Alt.
    pub alt: bool,
    /// The right Alt: with a letter it types another one, as ą on a Polish keyboard.
    pub alt_gr: bool,
    /// The Windows key.
    pub logo: bool,
}

impl KeyInput {
    /// Whether any modifier but Shift is down: then the key usually is a shortcut.
    pub fn has_modifier(&self) -> bool {
        self.ctrl || self.alt || self.alt_gr || self.logo
    }

    /// Whether the key types a character on most keyboards, so that a widget for text has to take it:
    /// a letter, digit, sign or Space, alone, with Shift or with AltGr.
    pub fn types(&self) -> bool {
        use KeyCode::*;
        let types = matches!(
            self.key,
            KeyA | KeyB
                | KeyC
                | KeyD
                | KeyE
                | KeyF
                | KeyG
                | KeyH
                | KeyI
                | KeyJ
                | KeyK
                | KeyL
                | KeyM
                | KeyN
                | KeyO
                | KeyP
                | KeyQ
                | KeyR
                | KeyS
                | KeyT
                | KeyU
                | KeyV
                | KeyW
                | KeyX
                | KeyY
                | KeyZ
                | Digit0
                | Digit1
                | Digit2
                | Digit3
                | Digit4
                | Digit5
                | Digit6
                | Digit7
                | Digit8
                | Digit9
                | Numpad0
                | Numpad1
                | Numpad2
                | Numpad3
                | Numpad4
                | Numpad5
                | Numpad6
                | Numpad7
                | Numpad8
                | Numpad9
                | NumpadAdd
                | NumpadComma
                | NumpadDecimal
                | NumpadDivide
                | NumpadEqual
                | NumpadMultiply
                | NumpadSubtract
                | Backquote
                | Backslash
                | BracketLeft
                | BracketRight
                | Comma
                | Equal
                | IntlBackslash
                | IntlRo
                | IntlYen
                | Minus
                | Period
                | Quote
                | Semicolon
                | Slash
                | Space
        );
        types && !self.ctrl && !self.alt && !self.logo
    }
}

fn is_modifier(key: KeyCode) -> bool {
    use KeyCode::*;
    matches!(
        key,
        ShiftLeft
            | ShiftRight
            | ControlLeft
            | ControlRight
            | AltLeft
            | AltRight
            | SuperLeft
            | SuperRight
    )
}

/// Who took the press of a key.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Owner {
    Widget(WidgetId),
    /// Tab and Esc, and every key while a dialog is open.
    Hud,
}

/// The keyboard's state in the hud.
#[derive(Default)]
pub(crate) struct Focus {
    /// The widget that has the focus.
    pub(crate) widget: Option<WidgetId>,
    /// The modifiers that are down.
    modifiers: Vec<KeyCode>,
    /// The keys down whose press the UI took.
    owned: Vec<(KeyCode, Owner)>,
    /// The last key pressed or repeated, while it is down, and who took it: the text it types comes
    /// after it, and belongs to the same.
    latest: Option<(KeyCode, Option<Owner>)>,
    /// While text input is on: the text the on-screen keyboard was last given, or gave.
    text: Option<TextState>,
    ring: Option<Ring>,
    /// What `textinput` was told.
    #[cfg(test)]
    pub(crate) told: Vec<Told>,
}

/// The frame around the focused widget: a node with four bars under it.
struct Ring {
    node: usize,
    bars: [usize; 4],
    width: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Told {
    Start(TextState, ActionKey),
    Set(TextState),
    Stop,
}

impl Focus {
    fn input(&self, key: KeyCode, repeat: bool) -> KeyInput {
        let down = |k: KeyCode| self.modifiers.contains(&k);
        let alt_gr = down(KeyCode::AltRight);
        KeyInput {
            key,
            repeat,
            shift: down(KeyCode::ShiftLeft) || down(KeyCode::ShiftRight),
            ctrl: (down(KeyCode::ControlLeft) || down(KeyCode::ControlRight)) && !alt_gr,
            alt: down(KeyCode::AltLeft),
            alt_gr,
            logo: down(KeyCode::SuperLeft) || down(KeyCode::SuperRight),
        }
    }

    fn tell(&mut self, what: Told) {
        #[cfg(test)]
        self.told.push(what.clone());
        match what {
            Told::Start(state, action) => {
                self.text = Some(state.clone());
                textinput::start(state, action);
            }
            Told::Set(state) => {
                self.text = Some(state.clone());
                textinput::set(state);
            }
            Told::Stop => {
                self.text = None;
                textinput::stop();
            }
        }
    }
}

/// A hud that goes takes its text input with it.
impl Drop for Focus {
    fn drop(&mut self) {
        if self.text.is_some() {
            textinput::stop();
        }
    }
}

/// The keyboard focus, and what the app passes on of the keyboard.
impl Hud {
    /// The widget that has the keyboard focus.
    pub fn focus(&self) -> Option<WidgetId> {
        self.focus.widget.filter(|&id| self.can_focus(id))
    }

    /// Gives `widget` the keyboard focus, and scrolls it into view. Returns whether it has it now: not
    /// if it isn't shown, is disabled, is of a kind that takes none or is behind a popup or dialog. Then the focus stays where it is.
    pub fn set_focus(&mut self, widget: impl Into<WidgetId>) -> Result<bool> {
        let widget = widget.into();
        self.update()?;
        if !self.can_focus(widget) {
            return Ok(false);
        }
        self.give_focus(Some(widget))?;
        self.show_focus()?;
        Ok(true)
    }

    /// Takes the keyboard focus from the widget that has it.
    pub fn clear_focus(&mut self) -> Result<()> {
        self.give_focus(None)
    }

    /// Moves the focus to the next widget that takes it, as Tab does, or to the one before. After the
    /// last comes the first. Returns `false` if there is none.
    pub fn move_focus(&mut self, forward: bool) -> Result<bool> {
        self.update()?;
        let stops = self.stops();
        let Some(last) = stops.len().checked_sub(1) else {
            return Ok(false);
        };
        let at = stops.iter().position(|&s| Some(s) == self.focus.widget);
        let to = match (at, forward) {
            (Some(at), true) if at < last => at + 1,
            (_, true) => 0,
            (Some(at), false) if at > 0 => at - 1,
            (_, false) => last,
        };
        self.give_focus(Some(stops[to]))?;
        self.show_focus()?;
        Ok(true)
    }

    /// Scrolls the focused widget into view, if it isn't. The hud does so whenever the focus moves or
    /// a key is used; an app does when its areas got smaller, e.g. above an on-screen keyboard.
    pub fn show_focus(&mut self) -> Result<()> {
        self.update()?;
        let Some(focus) = self.focus.widget else {
            return Ok(());
        };
        let Some(widget) = self.store.get(focus) else {
            return Ok(());
        };
        let mut rect = widget.focus_rect();
        let part = rect != widget.base().rect();
        for area in self.path_to(focus) {
            // A widget that scrolls itself only has to show a part of it.
            if area == focus && !part {
                continue;
            }
            let way = self.store.scroll(area).map(|s| s.way_to(rect));
            let Some(way) = way.filter(|way| *way != [0.0; 2]) else {
                continue;
            };
            self.with_scroll(area, |s| {
                s.stop();
                s.move_by(way);
            })?;
            rect = Rect::from_size(
                rect.left - way[0],
                rect.top - way[1],
                rect.width(),
                rect.height(),
            );
        }
        self.update()
    }

    /// The material and the width, in UI units, of the frame drawn around the focused widget, just
    /// inside its rectangle and in front of everything. Without one the focus isn't seen, but for
    /// what widgets themselves show of it.
    pub fn set_focus_ring(&mut self, material: usize, width: f32) -> Result<()> {
        if let Some(old) = self.focus.ring.take() {
            self.scene.remove_node(old.node)?;
        }
        let root = self.root_node();
        let node = self
            .scene
            .create_node(Some("UI focus ring".to_string()), root)?;
        let mut bars = [0; 4];
        for bar in &mut bars {
            *bar = self.scene.create_node(None, node)?;
            let n = self.scene.get_node_mut(*bar).unwrap();
            n.set_transparent(true);
            n.set_mesh(self.square);
            self.scene.node_set_material(*bar, material)?;
        }
        self.focus.ring = Some(Ring { node, bars, width });
        self.dirty = true;
        Ok(())
    }

    /// A key was pressed (`FeatherApp::on_key_pressed`). Returns whether the UI took it; if not, it is
    /// the app's shortcut.
    ///
    /// The focused widget gets it first. Then Tab and Shift + Tab move the focus through the widgets
    /// that are shown and enabled, those of the top popup or dialog if there is one. Esc closes that
    /// (`close_top`), or else takes the focus away. While a dialog is open, the UI takes every key.
    ///
    /// Pass all keys on, also Ctrl, Shift and Alt alone, and their repeats and releases: so the hud
    /// knows what is held down. Whoever took the press of a key has it until it is let go.
    pub fn key_pressed(&mut self, key: KeyCode) -> Result<bool> {
        self.update()?;
        if is_modifier(key) {
            if !self.focus.modifiers.contains(&key) {
                self.focus.modifiers.push(key);
            }
            if self.is_dialog_open() {
                self.focus.owned.push((key, Owner::Hud));
                return Ok(true);
            }
            return Ok(false);
        }
        self.focus.owned.retain(|owned| owned.0 != key);
        // Also if handling it fails: its text isn't the widget's before then.
        self.focus.latest = Some((key, None));
        let owner = self.key(self.focus.input(key, false))?;
        if let Some(owner) = owner {
            self.focus.owned.push((key, owner));
        }
        self.focus.latest = Some((key, owner));
        Ok(owner.is_some())
    }

    /// A key held down repeats (`FeatherApp::on_key_repeated`). Returns whether it is the UI's: whether
    /// that took the press, or a dialog is open.
    pub fn key_repeated(&mut self, key: KeyCode) -> Result<bool> {
        self.update()?;
        if is_modifier(key) {
            return Ok(self.is_dialog_open());
        }
        let owner = self.focus.owned.iter().find(|owned| owned.0 == key);
        let owner = owner.map(|owned| owned.1);
        self.focus.latest = Some((key, owner));
        let input = self.focus.input(key, true);
        match owner {
            None => return Ok(self.is_dialog_open()),
            Some(Owner::Hud) if key == KeyCode::Tab => {
                self.move_focus(!input.shift)?;
            }
            // Not another one that has got the focus since.
            Some(Owner::Widget(widget)) if self.focus.widget == Some(widget) => {
                self.widget_key(widget, input)?;
            }
            _ => {}
        }
        Ok(true)
    }

    /// A key was let go (`FeatherApp::on_key_released`). Returns whether it was the UI's.
    pub fn key_released(&mut self, key: KeyCode) -> Result<bool> {
        let focus = &mut self.focus;
        focus.modifiers.retain(|&k| k != key);
        if key == KeyCode::AltRight {
            // Windows adds a left Ctrl to AltGr, whose own release may not come.
            focus.modifiers.retain(|&k| k != KeyCode::ControlLeft);
        }
        if focus.latest.is_some_and(|latest| latest.0 == key) {
            focus.latest = None;
        }
        let before = focus.owned.len();
        focus.owned.retain(|owned| owned.0 != key);
        Ok(focus.owned.len() < before)
    }

    /// The user typed something (`FeatherApp::on_text_input`). Returns whether a widget took it, or a
    /// dialog is open.
    ///
    /// Text input is on while a widget for text has the focus; the hud calls `textinput` itself.
    pub fn text_input(&mut self, input: &TextInput) -> Result<bool> {
        let changed_by_app = self.changed_text().is_some();
        self.update()?;
        let (Some(widget), Some(known)) = (self.focus.widget, &self.focus.text) else {
            return Ok(self.is_dialog_open());
        };
        match input {
            // The key gave the widget the focus, as a shortcut: its letter isn't for the text.
            TextInput::Typed(_) => {
                if let Some((_, owner)) = self.focus.latest {
                    if owner != Some(Owner::Widget(widget)) {
                        let known = known.clone();
                        self.focus.tell(Told::Set(known));
                        return Ok(self.is_dialog_open());
                    }
                }
            }
            // Of the text before: it would come back.
            TextInput::Edited(_) if changed_by_app => return Ok(self.is_dialog_open()),
            TextInput::Edited(state) => self.focus.text = Some((*state).clone()),
            TextInput::Action | TextInput::Closed => {}
        }
        self.with_event(widget, |w, cx| w.text_input(input, cx))?;
        match input {
            TextInput::Typed(_) => {
                // Always, as `textinput` asks for it, also if nothing changed.
                let state = self.store.get(widget).and_then(|w| w.text_to_edit());
                if let Some(state) = state.map(|(state, _)| state.clone()) {
                    self.focus.tell(Told::Set(state));
                }
                self.show_focus()?;
            }
            TextInput::Edited(_) => self.show_focus()?,
            TextInput::Action | TextInput::Closed => {}
        }
        self.tell_keyboard();
        Ok(true)
    }

    /// Whether `id` may have the focus, as of the last layout: only in the top popup or dialog, if there
    /// is one.
    pub(crate) fn can_focus(&self, id: WidgetId) -> bool {
        let top = self.top_layer();
        self.store.get(id).is_some_and(|w| {
            let base = w.base();
            base.layer() == top && base.shown() && w.is_visible() && w.takes_focus()
        })
    }

    /// Takes the focus from a widget that is no longer shown or enabled. Returns whether it did.
    pub(crate) fn check_focus(&mut self) -> Result<bool> {
        let lost = self.focus.widget.is_some_and(|id| !self.can_focus(id));
        if lost {
            self.give_focus(None)?;
        }
        Ok(lost)
    }

    /// Moves the focus, and text input with it.
    pub(crate) fn give_focus(&mut self, to: Option<WidgetId>) -> Result<()> {
        let from = self.focus.widget;
        if from == to {
            return Ok(());
        }
        self.focus.widget = to;
        // The frame is placed with the layout.
        self.dirty = true;
        if let Some(from) = from {
            self.with_event(from, |w, cx| w.focus_changed(false, cx))?;
        }
        if let Some(to) = to {
            self.enter_grids(to);
            self.with_event(to, |w, cx| w.focus_changed(true, cx))?;
        }
        self.start_text();
        Ok(())
    }

    /// A click on `widget`, or on none, at `(x, y)` in UI units: moves the focus.
    pub(crate) fn click_focus(&mut self, widget: Option<WidgetId>, x: f32, y: f32) -> Result<()> {
        if widget.is_some_and(|widget| self.is_menu(widget)) {
            return Ok(());
        }
        let takes = match widget {
            Some(widget) => self.with_event(widget, |w, cx| w.clicked(x, y, cx))? == Some(true),
            None => false,
        };
        let to = widget.filter(|&id| takes && self.can_focus(id));
        if to.is_some() && to == self.focus.widget {
            // Shows an on-screen keyboard the user has hidden.
            self.start_text();
        }
        self.give_focus(to)?;
        self.show_focus()
    }

    /// Text input for the focused widget: on, or off if it has no text.
    fn start_text(&mut self) {
        let widget = self.focus.widget.and_then(|id| self.store.get(id));
        let text = widget.and_then(|w| w.text_to_edit());
        match text.map(|(state, action)| (state.clone(), action)) {
            Some((state, action)) => self.focus.tell(Told::Start(state, action)),
            None if self.focus.text.is_some() => self.focus.tell(Told::Stop),
            None => {}
        }
    }

    /// The text of the focused widget, if it isn't the one the on-screen keyboard has.
    fn changed_text(&self) -> Option<&TextState> {
        let known = self.focus.text.as_ref()?;
        let (now, _) = self.store.get(self.focus.widget?)?.text_to_edit()?;
        let same = now.text == known.text && now.selection == known.selection;
        (!same).then_some(now)
    }

    /// Tells the on-screen keyboard of a text that was changed here.
    pub(crate) fn tell_keyboard(&mut self) {
        if let Some(text) = self.changed_text().cloned() {
            self.focus.tell(Told::Set(text));
        }
    }

    /// Gives a key press to the focused widget, then to the hud.
    fn key(&mut self, input: KeyInput) -> Result<Option<Owner>> {
        self.forget_menu_pointer();
        self.menus.by_key = true;
        let owner = self.key_to(input);
        self.menus.by_key = false;
        owner
    }

    fn key_to(&mut self, input: KeyInput) -> Result<Option<Owner>> {
        if let Some(widget) = self.focus.widget {
            if self.widget_key(widget, input)? {
                return Ok(Some(Owner::Widget(widget)));
            }
        }
        let dialog = self.is_dialog_open();
        let taken = match input.key {
            _ if input.has_modifier() => false,
            KeyCode::Escape if self.close_top()? => true,
            KeyCode::Tab => self.move_focus(!input.shift)?,
            KeyCode::Escape if self.focus.widget.is_some() => {
                self.give_focus(None)?;
                true
            }
            _ => false,
        };
        Ok((taken || dialog).then_some(Owner::Hud))
    }

    fn widget_key(&mut self, widget: WidgetId, input: KeyInput) -> Result<bool> {
        let taken = self.with_event(widget, |w, cx| w.key_pressed(&input, cx))? == Some(true);
        if taken {
            self.answer_menu(widget)?;
            self.show_focus()?;
        }
        Ok(taken)
    }

    /// Where Tab stops, in order (`Widget::focus_order`). Of a grid's items only the current one is looked into: the
    /// others may have no widgets, and the grid itself stands for the item.
    fn stops(&self) -> Vec<WidgetId> {
        let mut stops = Vec::new();
        let mut seen = HashSet::new();
        let mut stack: Vec<WidgetId> = self.top_root().into_iter().collect();
        while let Some(id) = stack.pop() {
            let Some(widget) = self.store.get(id) else {
                continue;
            };
            if !seen.insert(id) || !widget.base().shown() || !widget.is_visible() {
                continue;
            }
            let rect = widget.base().rect();
            if widget.takes_focus() && rect.width() > 0.0 && rect.height() > 0.0 {
                stops.push(id);
            }
            let children = match (widget as &dyn Any).downcast_ref::<ScrollGrid>() {
                Some(grid) => {
                    let item = grid.focused_item().and_then(|item| grid.widget_of(item));
                    let item = item.filter(|&w| self.store.is_shown(w));
                    let item = item.and_then(|w| self.store.get(w));
                    item.map(|w| w.focus_order()).unwrap_or_default()
                }
                None => widget.focus_order(),
            };
            stack.extend(children.into_iter().rev());
        }
        stops
    }

    /// `id` and the widgets it is in, from the inside out.
    fn path_to(&self, id: WidgetId) -> Vec<WidgetId> {
        let mut parents = HashMap::new();
        for parent in self.roots().into_iter().flat_map(|root| self.tree(root)) {
            for child in self
                .store
                .get(parent)
                .map(|w| w.children())
                .unwrap_or_default()
            {
                parents.entry(child).or_insert(parent);
            }
        }
        let mut path = vec![id];
        while let Some(&parent) = parents.get(&path[path.len() - 1]) {
            if path.contains(&parent) {
                break;
            }
            path.push(parent);
        }
        path
    }

    /// A widget inside an item of a grid is about to get the focus: the item is the current one.
    fn enter_grids(&mut self, id: WidgetId) {
        for inside in self.path_to(id).windows(2) {
            let Some(widget) = self.store.get_mut(inside[1]) else {
                continue;
            };
            if let Some(grid) = (widget as &mut dyn Any).downcast_mut::<ScrollGrid>() {
                if let Some(item) = grid.item_of(inside[0]) {
                    grid.set_focused_item(item);
                }
            }
        }
    }

    /// After a layout: puts the frame around the focused widget, or hides it.
    pub(crate) fn place_ring(&mut self) -> Result<()> {
        let Some(ring) = &self.focus.ring else {
            return Ok(());
        };
        let widget = self.focus.widget.filter(|&id| self.can_focus(id));
        let widget = widget.and_then(|id| self.store.get(id));
        let widget = widget.filter(|w| !w.draws_focus());
        let ring_z = RING_Z + self.layer_z(widget.and_then(|w| w.base().layer()));
        let Some(node) = self.scene.get_node_mut(ring.node) else {
            return Ok(());
        };
        node.set_visible(widget.is_some());
        let Some(widget) = widget else {
            return Ok(());
        };
        let rect = widget.focus_rect();
        let mut clip = widget.base().clip();
        if let Some(scroll) = widget.as_scroll().filter(|_| rect != widget.base().rect()) {
            let view = scroll.view();
            clip = Some(clip.map_or(view, |clip| clip.intersection(&view)));
        }
        node.set_transform(position_transform(rect.left, rect.top, ring_z));
        node.set_clip(clip.map(|c| {
            ClipRect::new(
                Vec2::new(c.left - rect.left, rect.top - c.bottom),
                Vec2::new(c.right - rect.left, rect.top - c.top),
            )
        }));
        let (width, height) = (rect.width(), rect.height());
        let line = ring.width.min(width / 2.0).min(height / 2.0);
        let bars = [
            Rect::new(0.0, 0.0, width, line),
            Rect::new(0.0, height - line, width, height),
            Rect::new(0.0, line, line, height - line),
            Rect::new(width - line, line, width, height - line),
        ];
        for (&node, bar) in ring.bars.iter().zip(bars) {
            if let Some(node) = self.scene.get_node_mut(node) {
                node.set_transform(quad_transform(bar, 0.0));
            }
        }
        Ok(())
    }
}
