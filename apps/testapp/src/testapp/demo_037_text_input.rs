use std::collections::VecDeque;

use anyhow::{anyhow, Result};
use winit::event::MouseButton;
use winit::keyboard::KeyCode;

use feather::assetsprovider::AssetsProvider;
use feather::featherapp::{NextFrame, PointerKind};
use feather::math::Vec4;
use feather::scene::Scene;
use feather::text::{create_text_material, TextBuilder};
use feather::textinput::{ActionKey, TextInput};
use feather_ui::{
    Align, Button, ButtonLook, Hud, Label, LayoutNswe, Slot, Spacer, Stack, TextField,
    TextFieldLook, UiEvent, Widget, WidgetId,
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
/// Around the text in its field.
const PADDING: f32 = 8.0;
const TEXT: Vec4 = Vec4::new(0.86, 0.9, 0.98, 1.0);
const DIM: Vec4 = Vec4::new(0.35, 0.38, 0.45, 1.0);
const REPLACEMENT: &str = "zażółć gęślą jaźń";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Command {
    Start,
    Stop,
    Clear,
    Replace,
    /// Selects everything.
    Select,
    /// Disables the field, or enables it.
    Disable,
}

const COMMANDS: [(Command, &str); 6] = [
    (Command::Start, "Start"),
    (Command::Stop, "Stop"),
    (Command::Clear, "Clear"),
    (Command::Replace, "Replace"),
    (Command::Select, "Select all"),
    (Command::Disable, "Disable"),
];

/// Typing into a `TextField`, with a physical or an on-screen keyboard. It shows the selection, the
/// cursor, and what the on-screen keyboard is composing (underlined), and stays above that keyboard.
/// The latest events are listed, each key with who took it: the UI, or the app, for which it would be
/// a shortcut.
///
/// It draws only when something changed, so an event that doesn't wake the engine is seen to be
/// missing.
pub struct TextInputDemo {
    hud: Hud,
    field: WidgetId<TextField>,
    log: WidgetId<Label>,
    south: WidgetId<Spacer>,
    buttons: Vec<(WidgetId<Button>, Command)>,
    /// The latest events, the newest last.
    events: VecDeque<String>,
    /// The window's height and how much of it the on-screen keyboard covers, in pixels.
    height: u32,
    keyboard: u32,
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
        let (focus, off) = (material("Focus")?, material("Field off")?);
        let (field, on) = (material("Field")?, material("Field on")?);
        let (selection, composing) = (material("Selection")?, material("Composing")?);
        let cursor = material("Cursor")?;
        let (normal, hover, pressed) = (
            material("Button")?,
            material("Button hover")?,
            material("Button pressed")?,
        );
        // The hint is darker than what is typed.
        let dim = create_text_material(&mut scene, Some("Hint".into()), shader, font)?;
        let uniforms = scene.get_material_mut(dim).unwrap().uniforms_mut();
        uniforms.set("color", DIM);
        let builder = TextBuilder::new(font).height(TEXT_HEIGHT);

        let mut hud = Hud::new(scene)?;
        hud.set_focus_ring(focus, 2.0)?;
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
        let field = TextField::new(builder.clone(), text)
            .material(field)
            .material_for(TextFieldLook::Focused, on)
            .material_for(TextFieldLook::Disabled, off)
            .color_for(TextFieldLook::Normal, TEXT)
            .color_for(TextFieldLook::Disabled, DIM)
            .selection_material(selection)
            .composing_material(composing)
            .cursor_material(cursor)
            .hint(Label::new(builder.clone(), dim, "Tap here, or press Tab"))
            .padding(PADDING, PADDING)
            .action(ActionKey::Search);
        let field = hud.add(field)?;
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
            events: VecDeque::new(),
            height: 768,
            keyboard: 0,
        };
        demo.show()?;
        Ok(demo)
    }

    /// Puts everything that is shown into the widgets.
    fn show(&mut self) -> Result<()> {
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

    fn act(&mut self, command: Command) -> Result<()> {
        match command {
            Command::Start => {}
            Command::Stop => return self.hud.clear_focus(),
            Command::Clear => self.hud.set_field_text(self.field, ""),
            Command::Replace => self.hud.set_field_text(self.field, REPLACEMENT),
            Command::Select => self.hud.get_mut(self.field).unwrap().select_all(),
            Command::Disable => {
                let enable = !self.hud.get(self.field).unwrap().is_enabled();
                self.hud.set_field_enabled(self.field, enable)?;
                let button = self.buttons.iter().find(|b| b.1 == command).unwrap().0;
                let text = if enable { "Disable" } else { "Enable" };
                self.hud.set_button_text(button, text);
                return Ok(());
            }
        }
        // The click on the button has taken the focus from the field.
        self.hud.set_focus(self.field)?;
        Ok(())
    }

    /// Does what the widgets tell, and shows it.
    fn act_on_events(&mut self) -> Result<()> {
        for event in self.hud.take_events() {
            match event {
                UiEvent::Clicked { widget } => {
                    let button = self.buttons.iter().find(|b| b.0 == widget);
                    if let Some(&(_, command)) = button {
                        self.event(format!("{command:?}"));
                        self.act(command)?;
                    }
                }
                UiEvent::Confirmed { .. } => {
                    let text = self.hud.get(self.field).unwrap().text();
                    self.event(format!("Confirmed \"{text}\""));
                    self.hud.clear_focus()?;
                }
                _ => {}
            }
        }
        self.show()
    }

    fn key(&mut self, what: &str, key: KeyCode, taken: bool) -> Result<()> {
        let whose = if taken { "the UI's" } else { "the app's" };
        self.event(format!("{what} {key:?}, {whose}"));
        self.act_on_events()
    }

    #[cfg(test)]
    pub fn hud(&mut self) -> (&mut Hud, WidgetId<TextField>) {
        (&mut self.hud, self.field)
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
        if self.hud.has_events() {
            self.act_on_events()?;
        }
        self.hud.update()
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
        self.hud.focus() == Some(self.field.into())
    }

    fn on_key_pressed(&mut self, key: KeyCode) -> Result<()> {
        let taken = self.hud.key_pressed(key)?;
        self.key("Pressed", key, taken)
    }

    fn on_key_repeated(&mut self, key: KeyCode) -> Result<()> {
        let taken = self.hud.key_repeated(key)?;
        self.key("Repeated", key, taken)
    }

    fn on_key_released(&mut self, key: KeyCode) -> Result<()> {
        let taken = self.hud.key_released(key)?;
        self.key("Released", key, taken)
    }

    fn on_text_input(&mut self, input: &TextInput) -> Result<()> {
        match input {
            TextInput::Typed(text) => {
                // The codes too, as the font doesn't have every character.
                let codes: Vec<String> = text
                    .chars()
                    .map(|c| format!("U+{:04X}", c as u32))
                    .collect();
                self.event(format!("Typed \"{text}\" {}", codes.join(" ")));
            }
            TextInput::Edited(state) => self.event(format!(
                "Edited \"{}\", selection {:?}, composing {:?}",
                state.text, state.selection, state.composing
            )),
            TextInput::Action | TextInput::Closed => self.event(format!("{input:?}")),
        }
        self.hud.text_input(input)?;
        self.act_on_events()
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
        if button == MouseButton::Left && pressed {
            self.hud.mouse_down(x, y)?;
        } else if button == MouseButton::Left {
            self.hud.mouse_up(x, y)?;
        }
        self.act_on_events()
    }

    fn on_mouse_cancelled(&mut self) -> Result<()> {
        self.hud.mouse_cancel()?;
        Ok(())
    }
}
