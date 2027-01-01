use std::collections::VecDeque;
use std::ops::Range;

use anyhow::{anyhow, Result};
use winit::event::MouseButton;
use winit::keyboard::KeyCode;

use feather::assetsprovider::AssetsProvider;
use feather::featherapp::{NextFrame, PointerKind};
use feather::math::Vec4;
use feather::scene::Scene;
use feather::text::{create_text_material, TextBuilder};
use feather::textinput::{self, ActionKey, TextInput, TextState};
use feather_ui::widget::quad_transform;
use feather_ui::{
    Align, Button, ButtonLook, Hud, Label, LayoutContext, LayoutNswe, Rect, Slot, Spacer, Stack,
    UiEvent, Widget, WidgetBase, WidgetId,
};

use super::testapp::Demo;

/// The UI is laid out as if the window were this many pixels high, like the app's HUD.
const UI_HEIGHT: f32 = 768.0;
/// Room left free for the app's HUD: its buttons on the sides, its panel at the bottom.
const SIDE_ROOM: f32 = 84.0;
const BOTTOM_ROOM: f32 = 124.0;
const GAP: f32 = 10.0;
const TEXT_HEIGHT: f32 = 26.0;
const LOG_HEIGHT: f32 = 20.0;
const LOG_LINES: usize = 20;
/// Around the text in its field, and the cursor's and the underline's width.
const PADDING: f32 = 8.0;
const LINE: f32 = 2.0;
const TEXT: Vec4 = Vec4::new(0.86, 0.9, 0.98, 1.0);
/// What the font has no image for.
const MISSING: char = '?';
const REPLACEMENT: &str = "zażółć gęślą jaźń";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Command {
    Start,
    Stop,
    Clear,
    Replace,
    /// Selects everything.
    Select,
}

const COMMANDS: [(Command, &str); 5] = [
    (Command::Start, "Start"),
    (Command::Stop, "Stop"),
    (Command::Clear, "Clear"),
    (Command::Replace, "Replace"),
    (Command::Select, "Select all"),
];

/// Typing (`feather::textinput`): a line of text made of the engine's input alone, as an app would
/// have to do it without a text field. It shows the selection, the cursor, and what the on-screen
/// keyboard is composing (underlined), stays above that keyboard, and lists the latest events.
///
/// It draws only when something changed, so an event that doesn't wake the engine is seen to be
/// missing.
pub struct TextInputDemo {
    hud: Hud,
    field: WidgetId<Field>,
    log: WidgetId<Label>,
    south: WidgetId<Spacer>,
    buttons: Vec<(WidgetId<Button>, Command)>,
    state: TextState,
    on: bool,
    /// The latest events, the newest last.
    events: VecDeque<String>,
    /// The window's height and how much of it the on-screen keyboard covers, in pixels.
    height: u32,
    keyboard: u32,
}

/// The line of text.
struct Field {
    base: WidgetBase,
    state: TextState,
    on: bool,
    label: Label,
    builder: TextBuilder,
    materials: FieldMaterials,
    /// Background, selection, what is composed, cursor; once made.
    quads: Vec<usize>,
    /// How far the text is moved to the left, so that the cursor is seen.
    scroll: f32,
    /// Where each character begins, from the text's left end, and its byte; then the end.
    places: Vec<(f32, usize)>,
}

#[derive(Clone, Copy)]
struct FieldMaterials {
    off: usize,
    on: usize,
    selection: usize,
    composing: usize,
    cursor: usize,
}

impl Field {
    /// Where byte `at` of the text is, from the text's left end.
    fn x_of(&self, at: usize) -> f32 {
        let place = self.places.iter().find(|place| place.1 >= at);
        place.or(self.places.last()).map_or(0.0, |place| place.0)
    }

    /// The byte of the character boundary nearest to `x`, from the field's left edge.
    fn byte_at(&self, x: f32) -> usize {
        let x = x - PADDING + self.scroll;
        let distance = |place: &&(f32, usize)| (place.0 - x).abs();
        let nearest = self
            .places
            .iter()
            .min_by(|a, b| distance(a).total_cmp(&distance(b)));
        nearest.map_or(0, |place| place.1)
    }
}

impl Widget for Field {
    fn base(&self) -> &WidgetBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut WidgetBase {
        &mut self.base
    }

    fn measure(&mut self, cx: &mut LayoutContext) -> Result<()> {
        let atlas = self.builder.get_atlas();
        let has = |scene: &Scene, c: char| {
            let font = scene.get_atlas(atlas);
            c == ' ' || font.is_some_and(|f| f.get_region(&(c as u32).to_string()).is_some())
        };
        let shown = |c| if has(cx.scene(), c) { c } else { MISSING };
        let shown: String = self.state.text.chars().map(shown).collect();
        self.places.clear();
        let mut x = 0.0;
        for ((at, _), c) in self.state.text.char_indices().zip(shown.chars()) {
            self.places.push((x, at));
            x += self
                .builder
                .measure(cx.scene(), c.encode_utf8(&mut [0; 4]))?
                .width;
        }
        self.places.push((x, self.state.text.len()));
        self.label.set_text(shown);
        self.label.update_text(cx)?;
        Ok(())
    }

    fn arrange(&mut self, cx: &mut LayoutContext) -> Result<Vec<(WidgetId, Rect)>> {
        let (width, height) = (self.base.rect().width(), self.base.rect().height());
        let room = (width - 2.0 * PADDING).max(0.0);
        let cursor = self.x_of(self.state.selection.end);
        self.scroll = self.scroll.clamp((cursor - room).max(0.0), cursor);
        let left = PADDING - self.scroll;
        let (top, bottom) = (PADDING, height - PADDING);
        let span = |range: &Range<usize>, top: f32| {
            let x = |at| left + self.x_of(at);
            Rect::new(x(range.start), top, x(range.end), bottom)
        };
        let m = self.materials;
        let nothing = Rect::new(0.0, 0.0, 0.0, 0.0);
        let composing = self.state.composing.as_ref();
        let cursor = Rect::new(left + cursor, top, left + cursor + LINE, bottom);
        let quads = [
            (
                Rect::from_size(0.0, 0.0, width, height),
                if self.on { m.on } else { m.off },
            ),
            (span(&self.state.selection, top), m.selection),
            (
                composing.map_or(nothing, |range| span(range, bottom - LINE)),
                m.composing,
            ),
            (if self.on { cursor } else { nothing }, m.cursor),
        ];
        for (k, (rect, material)) in quads.into_iter().enumerate() {
            if k == self.quads.len() {
                self.quads.push(cx.create_quad(Some(material))?);
            }
            let node = cx.scene().get_node_mut(self.quads[k]);
            if let Some(node) = node {
                node.set_material(material);
            }
            cx.set_transform(self.quads[k], quad_transform(rect, 0.01 * k as f32))?;
        }
        self.label.place_text(cx, left, top)?;
        Ok(Vec::new())
    }
}

impl TextInputDemo {
    pub fn new(assets: &dyn AssetsProvider) -> Result<Self> {
        let mut scene = Scene::load(assets, "demo_037_text_input_scene.json")?;
        let find = |what: &str, handle: Option<usize>| {
            handle.ok_or_else(|| anyhow!("the scene has no {what}"))
        };
        let font = find("atlas `Font`", scene.find_atlas("Font"))?;
        let shader = find("shader `Text`", scene.find_shader("Text"))?;
        let text = create_text_material(&mut scene, Some("Text".into()), shader, font)?;
        let uniforms = scene.get_material_mut(text).unwrap().uniforms_mut();
        uniforms.set("color", TEXT);
        let material = |name: &str| find(&format!("material `{name}`"), scene.find_material(name));
        let materials = FieldMaterials {
            off: material("Field")?,
            on: material("Field on")?,
            selection: material("Selection")?,
            composing: material("Composing")?,
            cursor: material("Cursor")?,
        };
        let (normal, hover, pressed) = (
            material("Button")?,
            material("Button hover")?,
            material("Button pressed")?,
        );
        let builder = TextBuilder::new(font).height(TEXT_HEIGHT);

        let mut hud = Hud::new(scene)?;
        let mut row = Stack::wrapping_row().gap(GAP);
        let mut buttons = Vec::new();
        for (command, name) in COMMANDS {
            let button = Button::new()
                .material_for(ButtonLook::Normal, normal)
                .material_for(ButtonLook::Hover, hover)
                .material_for(ButtonLook::Pressed, pressed)
                .padding(14.0, 9.0)
                .label(Label::new(builder.clone(), text, name));
            let button = hud.add(button)?;
            buttons.push((button, command));
            row.add(button);
        }
        let row = hud.add(row)?;
        let mut base = WidgetBase::new();
        base.set_height(TEXT_HEIGHT + 2.0 * PADDING);
        base.set_clips(true);
        let field = hud.add(Field {
            base,
            state: TextState::default(),
            on: false,
            label: Label::new(builder.clone(), text, ""),
            builder: builder.clone(),
            materials,
            quads: Vec::new(),
            scroll: 0.0,
            places: Vec::new(),
        })?;
        // Cut at its top, as the newest event is at its bottom.
        let log = Label::new(builder.height(LOG_HEIGHT), text, "");
        let log = hud.add(log.with_align(Align::Start, Align::End))?;
        let mut space = Stack::column()
            .with(log)
            .with_align(Align::Fill, Align::End);
        space.base_mut().set_clips(true);
        let space = hud.add(space)?;
        let all = Stack::column()
            .gap(GAP)
            .with_weight(space, 1.0)
            .with(row)
            .with(field)
            .with_margin(GAP);
        let all = hud.add(all)?;
        let west = hud.add(Spacer::new().with_size(SIDE_ROOM, 0.0))?;
        let east = hud.add(Spacer::new().with_size(SIDE_ROOM, 0.0))?;
        let south = hud.add(Spacer::new().with_size(0.0, BOTTOM_ROOM))?;
        let root = LayoutNswe::new()
            .with(Slot::West, west)
            .with(Slot::East, east)
            .with(Slot::South, south)
            .with(Slot::Center, all);
        let root = hud.add(root)?;
        hud.set_root(Some(root.into()));
        hud.set_window_size(1024, 768);

        let mut demo = Self {
            hud,
            field,
            log,
            south,
            buttons,
            state: TextState::new("Tap here"),
            on: false,
            events: VecDeque::new(),
            height: 768,
            keyboard: 0,
        };
        demo.show()?;
        Ok(demo)
    }

    /// Puts everything that is shown into the widgets.
    fn show(&mut self) -> Result<()> {
        let field = self.hud.get_mut(self.field).unwrap();
        field.state = self.state.clone();
        field.on = self.on;
        let events: Vec<&str> = self.events.iter().map(String::as_str).collect();
        self.hud
            .get_mut(self.log)
            .unwrap()
            .set_text(events.join("\n"));
        // The keyboard covers the app's HUD too, so there is no need for both.
        let keyboard = self.keyboard as f32 / self.hud.scale();
        let south = self.hud.get_mut(self.south).unwrap();
        south.base_mut().set_height(keyboard.max(BOTTOM_ROOM));
        self.hud.update()
    }

    fn event(&mut self, event: String) {
        log::info!("Text input: {event}");
        self.events.push_back(event);
        if self.events.len() > LOG_LINES {
            self.events.pop_front();
        }
    }

    fn act(&mut self, command: Command) {
        match command {
            Command::Start => {
                self.on = true;
                textinput::start(self.state.clone(), ActionKey::Search);
            }
            Command::Stop => self.stop(),
            Command::Clear => self.change(TextState::default()),
            Command::Replace => self.change(TextState::new(REPLACEMENT)),
            Command::Select => self.change(TextState {
                selection: 0..self.state.text.len(),
                ..self.state.clone()
            }),
        }
    }

    fn stop(&mut self) {
        self.on = false;
        self.state.composing = None;
        textinput::stop();
    }

    /// Changes the text from here, not from the on-screen keyboard: which is told.
    fn change(&mut self, state: TextState) {
        self.state = TextState {
            composing: None,
            ..state
        };
        textinput::set(self.state.clone());
    }

    /// Does what a key does in a text; returns whether it does anything.
    fn edit(&mut self, key: KeyCode) -> bool {
        let text = &self.state.text;
        let Range { start, end } = self.state.selection;
        let before = text[..start].chars().next_back().map_or(0, char::len_utf8);
        let after = text[end..].chars().next().map_or(0, char::len_utf8);
        let moved = |at: usize| at..at;
        let mut state = self.state.clone();
        match key {
            KeyCode::Backspace | KeyCode::Delete => {
                if start == end && key == KeyCode::Backspace {
                    state.selection = start - before..end;
                } else if start == end {
                    state.selection = start..end + after;
                }
                state.insert("");
            }
            KeyCode::ArrowLeft if start < end => state.selection = moved(start),
            KeyCode::ArrowRight if start < end => state.selection = moved(end),
            KeyCode::ArrowLeft => state.selection = moved(start - before),
            KeyCode::ArrowRight => state.selection = moved(end + after),
            KeyCode::Home => state.selection = moved(0),
            KeyCode::End => state.selection = moved(text.len()),
            _ => return false,
        }
        self.change(state);
        true
    }

    fn key(&mut self, key: KeyCode, how: &str) -> Result<()> {
        self.event(format!("{how} {key:?}"));
        if self.on && !self.edit(key) && key == KeyCode::Escape {
            self.stop();
        }
        self.show()
    }

    #[cfg(test)]
    pub fn state(&self) -> (&TextState, bool) {
        (&self.state, self.on)
    }

    /// The field in window pixels, and where its cursor is.
    #[cfg(test)]
    pub fn field(&self) -> (Rect, f32) {
        let scale = self.hud.scale();
        let field = self.hud.get(self.field).unwrap();
        let r = field.base().rect();
        let cursor = r.left + PADDING - field.scroll + field.x_of(self.state.selection.end);
        let rect = [r.left, r.top, r.right, r.bottom].map(|v| v * scale);
        (
            Rect::new(rect[0], rect[1], rect[2], rect[3]),
            cursor * scale,
        )
    }
}

/// A demo that goes takes its text input with it.
impl Drop for TextInputDemo {
    fn drop(&mut self) {
        textinput::stop();
    }
}

impl Demo for TextInputDemo {
    fn scene(&mut self) -> &mut Scene {
        self.hud.scene_mut()
    }

    fn next_frame(&self) -> NextFrame {
        if self.hud.needs_frame() {
            NextFrame::Now
        } else {
            NextFrame::WhenNeeded
        }
    }

    fn update(&mut self, time: f32) -> Result<()> {
        self.hud.advance(time)?;
        let events = self.hud.take_events();
        if events.is_empty() {
            return self.hud.update();
        }
        for event in events {
            let UiEvent::Clicked { widget } = event else {
                continue;
            };
            let button = self.buttons.iter().find(|b| b.0 == widget);
            if let Some(&(_, command)) = button {
                self.event(format!("{command:?}"));
                self.act(command);
            }
        }
        self.show()
    }

    fn on_resized(&mut self, width: u32, height: u32) -> Result<()> {
        self.height = height;
        self.hud.set_window_size(width, height);
        if height > 0 {
            self.hud.set_scale(height as f32 / UI_HEIGHT);
        }
        self.show()
    }

    fn wants_keys(&self) -> bool {
        self.on
    }

    fn on_key_pressed(&mut self, key: KeyCode) -> Result<()> {
        self.key(key, "Pressed")
    }

    fn on_key_repeated(&mut self, key: KeyCode) -> Result<()> {
        self.key(key, "Repeated")
    }

    fn on_key_released(&mut self, key: KeyCode) -> Result<()> {
        self.event(format!("Released {key:?}"));
        self.show()
    }

    fn on_text_input(&mut self, input: &TextInput) -> Result<()> {
        match *input {
            TextInput::Typed(text) => {
                // The codes too, as the font doesn't have every character.
                let codes: Vec<String> = text
                    .chars()
                    .map(|c| format!("U+{:04X}", c as u32))
                    .collect();
                self.event(format!("Typed \"{text}\" {}", codes.join(" ")));
                let mut state = self.state.clone();
                state.insert(text);
                self.change(state);
            }
            TextInput::Edited(state) => {
                self.event(format!(
                    "Edited \"{}\", selection {:?}, composing {:?}",
                    state.text, state.selection, state.composing
                ));
                self.state = state.clone();
            }
            TextInput::Action => {
                self.event("Action".into());
                self.stop();
            }
            TextInput::Closed => self.event("Closed".into()),
        }
        self.show()
    }

    fn on_keyboard_area_changed(&mut self, height: u32) -> Result<()> {
        self.keyboard = height;
        self.event(format!("The keyboard covers {height} of {}", self.height));
        self.show()
    }

    fn on_pointer_kind(&mut self, kind: PointerKind) -> Result<()> {
        self.hud.set_pointer_kind(kind);
        Ok(())
    }

    fn on_mouse_moved(&mut self, x: f32, y: f32) -> Result<()> {
        self.hud.mouse_move(x, y)?;
        Ok(())
    }

    fn on_mouse_left(&mut self) -> Result<()> {
        self.hud.mouse_left()
    }

    fn on_mouse_button(
        &mut self,
        button: MouseButton,
        pressed: bool,
        x: f32,
        y: f32,
    ) -> Result<()> {
        if button != MouseButton::Left {
            return Ok(());
        }
        if !pressed {
            self.hud.mouse_up(x, y)?;
            return Ok(());
        }
        let scale = self.hud.scale();
        let field = self.hud.get(self.field).unwrap();
        let (rect, x_in, y_in) = (field.base().rect(), x / scale, y / scale);
        if (rect.left..rect.right).contains(&x_in) && (rect.top..rect.bottom).contains(&y_in) {
            // A tap puts the cursor there, and shows the keyboard if it is hidden.
            let at = field.byte_at(x_in - rect.left);
            self.change(TextState {
                selection: at..at,
                ..self.state.clone()
            });
            self.act(Command::Start);
            return self.show();
        }
        self.hud.mouse_down(x, y)?;
        Ok(())
    }

    fn on_mouse_cancelled(&mut self) -> Result<()> {
        self.hud.mouse_cancel()?;
        Ok(())
    }
}
