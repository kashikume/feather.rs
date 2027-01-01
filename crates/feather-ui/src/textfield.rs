use std::ops::Range;

use anyhow::Result;
use feather::math::Vec4;
use feather::scene::Scene;
use feather::text::TextBuilder;
use feather::textinput::{ActionKey, TextInput, TextState};
use winit::keyboard::KeyCode;

use crate::button::{cut_label, set_color};
use crate::focus::KeyInput;
use crate::hud::Hud;
use crate::label::Label;
use crate::rect::Rect;
use crate::widget::{
    quad_transform, EventContext, LayoutContext, UiEvent, Widget, WidgetBase, WidgetId,
};

/// Shown in place of a character the font has no image for.
const MISSING: char = '?';

/// What a text field looks like: each can have a material for the background
/// (`TextField::material_for`) and a colour for the text (`TextField::color_for`). Where a look has
/// none, that of `Normal` is used.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum TextFieldLook {
    Normal,
    /// It has the keyboard focus: the user types into it.
    Focused,
    Disabled,
}

const LOOKS: usize = TextFieldLook::Disabled as usize + 1;

/// One line of text the user edits, with a physical or an on-screen keyboard.
///
/// A click or tap gives it the keyboard focus and places the cursor; so does Tab, but for the cursor.
/// While it has the focus the hud has text input on (`feather::textinput`): the app passes
/// `FeatherApp::on_text_input` on to `Hud::text_input`, and the keys to `Hud::key_pressed` and the
/// like. The field then takes all keys that type or edit: characters, Backspace, Delete, Left, Right,
/// Home, End, and Enter. The others are the app's, as are letters with Ctrl or Alt (not AltGr).
///
/// It reports `UiEvent::TextChanged` when the user changed the text, and `UiEvent::Confirmed` for
/// Enter and the on-screen keyboard's action key. It then keeps the focus: an app that is done with it
/// calls `Hud::clear_focus`, which also hides the on-screen keyboard.
///
/// A text wider than the field is moved so that the cursor is seen. An on-screen keyboard may select
/// text; what is typed then replaces it. Selecting with the mouse and the clipboard are not
/// supported.
///
/// Its preferred height is that of a line with the padding, unless another one is set; its width has
/// to be set, or it fills its space.
pub struct TextField {
    base: WidgetBase,
    state: TextState,
    action: ActionKey,
    builder: TextBuilder,
    label: Label,
    hint: Option<Label>,
    materials: [Option<usize>; LOOKS],
    colors: [Option<Vec4>; LOOKS],
    /// Of the selection, the line under what is composed, and the cursor.
    marks: [Option<usize>; 3],
    line: f32,
    padding: [f32; 2],
    enabled: bool,
    focused: bool,
    /// The background and the marks, once made.
    quads: Option<[usize; 4]>,
    /// How far the text is moved to the left.
    scroll: f32,
    /// Where each character begins, from the text's left end, and its byte; then the end.
    places: Vec<(f32, usize)>,
    /// The text `places` are of.
    measured: Option<String>,
}

impl TextField {
    /// An empty field, its text drawn as a `Label`'s is. For a text that is typed
    /// `TextMethod::NodePerGlyph` is the better one.
    pub fn new(builder: TextBuilder, material: usize) -> Self {
        let builder = builder.wrap(None);
        Self {
            base: WidgetBase::new(),
            state: TextState::default(),
            action: ActionKey::Done,
            label: Label::new(builder.clone(), material, ""),
            builder,
            hint: None,
            materials: [None; LOOKS],
            colors: [None; LOOKS],
            marks: [None; 3],
            line: 2.0,
            padding: [0.0; 2],
            enabled: true,
            focused: false,
            quads: None,
            scroll: 0.0,
            places: vec![(0.0, 0)],
            measured: None,
        }
    }

    /// The material of the background.
    pub fn material(self, material: usize) -> Self {
        self.material_for(TextFieldLook::Normal, material)
    }

    /// The material of the background for `look`.
    pub fn material_for(mut self, look: TextFieldLook, material: usize) -> Self {
        self.materials[look as usize] = Some(material);
        self
    }

    /// The colour of the text for `look`: the uniform `color` of its node, as `Button::color_for`.
    pub fn color_for(mut self, look: TextFieldLook, color: Vec4) -> Self {
        self.colors[look as usize] = Some(color);
        self
    }

    /// The material of the cursor. Without one it isn't seen; so it is for the next two.
    pub fn cursor_material(mut self, material: usize) -> Self {
        self.marks[2] = Some(material);
        self
    }

    /// The material behind selected text.
    pub fn selection_material(mut self, material: usize) -> Self {
        self.marks[0] = Some(material);
        self
    }

    /// The material of the line under the word an on-screen keyboard is still working on.
    pub fn composing_material(mut self, material: usize) -> Self {
        self.marks[1] = Some(material);
        self
    }

    /// The width of the cursor and of the line under what is composed (default 2).
    pub fn line_width(mut self, width: f32) -> Self {
        self.line = width;
        self
    }

    /// What is shown while the field is empty. Of the label, its own size, alignment and margin don't
    /// matter.
    pub fn hint(mut self, hint: Label) -> Self {
        self.hint = Some(hint);
        self
    }

    /// The space kept free left and right of the text, and above and below it (default 0). The second
    /// counts only for the preferred height, as the text is in the middle.
    pub fn padding(mut self, horizontal: f32, vertical: f32) -> Self {
        self.padding = [horizontal, vertical];
        self
    }

    /// What the action key of Android's on-screen keyboard says (default `ActionKey::Done`).
    pub fn action(mut self, action: ActionKey) -> Self {
        self.action = action;
        self
    }

    /// `set_text`, for building fields.
    pub fn with_text(mut self, text: impl Into<String>) -> Self {
        self.set_text(text);
        self
    }

    /// `set_enabled`, for building fields.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.set_enabled(enabled);
        self
    }

    pub fn text(&self) -> &str {
        &self.state.text
    }

    /// The text with the cursor or selection, and what an on-screen keyboard is composing.
    pub fn state(&self) -> &TextState {
        &self.state
    }

    /// Changes the text, with the cursor at its end. The one it has changes nothing. In a hud,
    /// `Hud::set_field_text` needs no layout when nothing changes.
    pub fn set_text(&mut self, text: impl Into<String>) {
        let text = text.into();
        if text != self.state.text {
            self.state = TextState::new(text);
        }
    }

    pub fn clear(&mut self) {
        self.set_text("");
    }

    /// Selects all of the text: what is typed next replaces it.
    pub fn select_all(&mut self) {
        self.state.selection = 0..self.state.text.len();
        self.state.composing = None;
    }

    /// Enables or disables the field. Disabled, it takes no focus, and loses it.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Whether it has the keyboard focus.
    pub fn is_focused(&self) -> bool {
        self.focused
    }

    pub fn look(&self) -> TextFieldLook {
        match (self.enabled, self.focused) {
            (false, _) => TextFieldLook::Disabled,
            (true, true) => TextFieldLook::Focused,
            (true, false) => TextFieldLook::Normal,
        }
    }

    /// The cursor, or the end of the selection, in the hud's units as of the last layout: e.g. to put
    /// suggestions under it.
    pub fn cursor_rect(&self) -> Rect {
        let rect = self.base.rect();
        let (top, bottom) = self.text_span();
        let left = rect.left + self.padding[0] - self.scroll + self.x_of(self.state.selection.end);
        Rect::new(left, rect.top + top, left + self.line, rect.top + bottom)
    }

    /// The top and the bottom of the text in the field.
    fn text_span(&self) -> (f32, f32) {
        let height = self.label.text_size().height;
        let top = (self.base.rect().height() - height) / 2.0;
        (top, top + height)
    }

    /// Where byte `at` of the text is, from the text's left end.
    fn x_of(&self, at: usize) -> f32 {
        let place = self.places.iter().find(|place| place.1 >= at);
        place.or(self.places.last()).map_or(0.0, |place| place.0)
    }

    /// The byte of the character boundary nearest to `x`, from the field's left edge.
    fn byte_at(&self, x: f32) -> usize {
        let x = x - self.padding[0] + self.scroll;
        let distance = |place: &&(f32, usize)| (place.0 - x).abs();
        let nearest = self
            .places
            .iter()
            .min_by(|a, b| distance(a).total_cmp(&distance(b)));
        nearest.map_or(0, |place| place.1)
    }

    /// Takes over what the user made of the text, and tells the app if it is another one.
    fn change(&mut self, state: TextState, cx: &mut EventContext) {
        let changed = state.text != self.state.text;
        self.state = state;
        cx.request_layout();
        if changed {
            let widget = cx.id();
            cx.emit_once(UiEvent::TextChanged { widget });
        }
    }

    /// The text after what `key` does in it; `None` for a key that does nothing in a text.
    fn edited(&self, key: KeyCode) -> Option<TextState> {
        let mut state = self.state.clone();
        state.composing = None;
        let Range { start, end } = state.selection;
        let before = state.text.get(..start).and_then(|t| t.chars().next_back());
        let after = state.text.get(end..).and_then(|t| t.chars().next());
        let previous = start - before.map_or(0, char::len_utf8);
        let next = end + after.map_or(0, char::len_utf8);
        let selected = start < end;
        let cursor = match key {
            KeyCode::Backspace | KeyCode::Delete => {
                if !selected && key == KeyCode::Backspace {
                    state.selection = previous..end;
                } else if !selected {
                    state.selection = start..next;
                }
                state.insert("");
                return Some(state);
            }
            KeyCode::ArrowLeft if selected => start,
            KeyCode::ArrowRight if selected => end,
            KeyCode::ArrowLeft => previous,
            KeyCode::ArrowRight => next,
            KeyCode::Home => 0,
            KeyCode::End => state.text.len(),
            _ => return None,
        };
        state.selection = cursor..cursor;
        Some(state)
    }
}

impl Widget for TextField {
    fn base(&self) -> &WidgetBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut WidgetBase {
        &mut self.base
    }

    fn measure(&mut self, cx: &mut LayoutContext) -> Result<()> {
        let atlas = self.builder.get_atlas();
        let shown = |scene: &Scene, c: char| {
            // One line: a line break in a text the app gave is a space.
            if c.is_whitespace() || c.is_control() {
                return ' ';
            }
            let region = scene
                .get_atlas(atlas)
                .and_then(|font| font.get_region(&(c as u32).to_string()));
            region.map_or(MISSING, |_| c)
        };
        let shown: String = self
            .state
            .text
            .chars()
            .map(|c| shown(cx.scene(), c))
            .collect();
        if self.measured.as_ref() != Some(&self.state.text) {
            self.places.clear();
            let mut x = 0.0;
            for ((at, _), c) in self.state.text.char_indices().zip(shown.chars()) {
                self.places.push((x, at));
                let c = c.encode_utf8(&mut [0; 4]).to_string();
                x += self.builder.measure(cx.scene(), &c)?.width;
            }
            self.places.push((x, self.state.text.len()));
            self.label.set_text(shown);
            self.measured = Some(self.state.text.clone());
        }
        self.label.update_text(cx)?;
        if let Some(hint) = &mut self.hint {
            hint.update_text(cx)?;
        }
        let height = self.label.text_size().height + 2.0 * self.padding[1];
        self.base.set_measured_size(self.base.width(), height);
        Ok(())
    }

    fn arrange(&mut self, cx: &mut LayoutContext) -> Result<Vec<(WidgetId, Rect)>> {
        let (width, height) = (self.base.rect().width(), self.base.rect().height());
        let inside = Rect::new(self.padding[0], 0.0, width - self.padding[0], height);
        let room = inside.width().max(0.0);
        let cursor = self.x_of(self.state.selection.end);
        // Its beginning, unless the user works on it; then the cursor, without a gap at the end.
        let most = (self.x_of(self.state.text.len()) - room).max(0.0);
        self.scroll = if self.focused {
            self.scroll
                .min(most)
                .clamp((cursor - room).max(0.0), cursor)
        } else {
            0.0
        };
        let left = inside.left - self.scroll;
        let (top, bottom) = self.text_span();

        let quads = match self.quads {
            Some(quads) => quads,
            None => {
                let mut quads = [0; 4];
                for quad in &mut quads {
                    *quad = cx.create_quad(None)?;
                }
                *self.quads.insert(quads)
            }
        };
        let look = self.look() as usize;
        let background = self.materials[look].or(self.materials[0]);
        let span = |range: &Range<usize>, top: f32| {
            let x = |at| (left + self.x_of(at)).clamp(inside.left, inside.right.max(inside.left));
            Rect::new(x(range.start), top, x(range.end), bottom)
        };
        let selection = Some(&self.state.selection).filter(|s| !s.is_empty());
        let composing = self.state.composing.as_ref();
        let cursor = Rect::new(left + cursor, top, left + cursor + self.line, bottom);
        // What is seen of the user's work, only while they work on it.
        let mark = |k: usize| self.marks[k].filter(|_| self.focused);
        let all = Rect::from_size(0.0, 0.0, width, height);
        let drawn = [
            background.map(|m| (all, m)),
            mark(0).zip(selection).map(|(m, s)| (span(s, top), m)),
            mark(1)
                .zip(composing)
                .map(|(m, c)| (span(c, bottom - self.line), m)),
            mark(2).map(|m| (cursor, m)),
        ];
        for (k, (node, drawn)) in quads.into_iter().zip(drawn).enumerate() {
            if let Some(quad) = cx.scene().get_node_mut(node) {
                quad.set_visible(drawn.is_some());
            }
            if let Some((rect, material)) = drawn {
                cx.scene().node_set_material(node, material)?;
                cx.set_transform(node, quad_transform(rect, 0.01 * k as f32))?;
            }
        }

        self.label.place_text(cx, left, top)?;
        cut_label(&self.label, left, top, inside, cx)?;
        if self.colors.iter().any(Option::is_some) {
            let color = self.colors[look].or(self.colors[0]);
            set_color(cx.scene(), Some(&self.label), color);
        }
        if let Some(hint) = &self.hint {
            let top = (height - hint.text_size().height) / 2.0;
            hint.place_text(cx, inside.left, top)?;
            cut_label(hint, inside.left, top, inside, cx)?;
            let node = hint.text_node();
            if let Some(node) = node.and_then(|n| cx.scene().get_node_mut(n)) {
                node.set_visible(self.state.text.is_empty());
            }
        }
        Ok(Vec::new())
    }

    /// Also when it is disabled, so that the press doesn't go to what is behind.
    fn mouse_down(&mut self, _x: f32, _y: f32, _cx: &mut EventContext) -> Result<bool> {
        Ok(true)
    }

    fn clicked(&mut self, x: f32, _y: f32, cx: &mut EventContext) -> Result<bool> {
        if self.enabled {
            let at = self.byte_at(x - self.base.rect().left);
            self.state.selection = at..at;
            self.state.composing = None;
            cx.request_layout();
        }
        Ok(self.enabled)
    }

    fn takes_focus(&self) -> bool {
        self.enabled
    }

    fn focus_changed(&mut self, focused: bool, cx: &mut EventContext) -> Result<()> {
        self.focused = focused;
        self.state.composing = None;
        cx.request_layout();
        Ok(())
    }

    fn key_pressed(&mut self, input: &KeyInput, cx: &mut EventContext) -> Result<bool> {
        if input.alt || input.logo {
            return Ok(false);
        }
        if matches!(input.key, KeyCode::Enter | KeyCode::NumpadEnter) {
            let confirms = !input.has_modifier();
            if confirms && !input.repeat {
                let widget = cx.id();
                cx.emit(UiEvent::Confirmed { widget });
            }
            return Ok(confirms);
        }
        if let Some(state) = self.edited(input.key) {
            self.change(state, cx);
            return Ok(true);
        }
        // What it types comes as text.
        Ok(input.types())
    }

    fn text_to_edit(&self) -> Option<(&TextState, ActionKey)> {
        Some((&self.state, self.action))
    }

    fn text_input(&mut self, input: &TextInput, cx: &mut EventContext) -> Result<()> {
        match input {
            TextInput::Typed(text) => {
                let mut state = self.state.clone();
                state.insert(text);
                self.change(state, cx);
            }
            // With its selection, which what is typed next replaces.
            TextInput::Edited(state) => self.change((*state).clone(), cx),
            TextInput::Action => {
                let widget = cx.id();
                cx.emit(UiEvent::Confirmed { widget });
            }
            // A physical keyboard may go on typing.
            TextInput::Closed => {}
        }
        Ok(())
    }
}

/// What an app sets on its text fields, also in every frame: what is already there costs a comparison.
/// Handles of removed fields are ignored.
impl Hud {
    /// Changes the text of a field (`TextField::set_text`).
    pub fn set_field_text(&mut self, field: WidgetId<TextField>, text: &str) {
        if self.get(field).is_some_and(|f| f.text() != text) {
            self.get_mut(field).unwrap().set_text(text);
            self.tell_keyboard();
        }
    }

    /// Enables or disables a field (`TextField::set_enabled`).
    pub fn set_field_enabled(&mut self, field: WidgetId<TextField>, enabled: bool) -> Result<()> {
        if self.get(field).is_some_and(|f| f.enabled != enabled) {
            self.get_mut(field).unwrap().set_enabled(enabled);
            self.check_focus()?;
        }
        Ok(())
    }
}
