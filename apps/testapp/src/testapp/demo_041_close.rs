use anyhow::{anyhow, Result};
use winit::event::MouseButton;
use winit::keyboard::KeyCode;

use feather::app::request_exit;
use feather::assetsprovider::AssetsProvider;
use feather::display::{Display, Insets};
use feather::featherapp::{NextFrame, PointerKind};
use feather::math::Vec4;
use feather::scene::Scene;
use feather::text::{create_text_material, TextBuilder};
use feather::textinput::{ActionKey, TextInput};
use feather_ui::{
    Align, Button, ButtonLook, Hud, Label, LayerId, Rect, Spacer, Stack, TextField, TextFieldLook,
    UiEvent, Widget, WidgetId,
};

use super::demo_039_popups::Panel;
use super::testapp::Demo;

/// The UI is laid out as if the window were this many pixels high, like the app's HUD.
const UI_HEIGHT: f32 = 768.0;
/// Room left free for the app's HUD: its buttons on the sides, its panel at the bottom.
const SIDE_ROOM: f32 = 84.0;
const BOTTOM_ROOM: f32 = 124.0;
const GAP: f32 = 10.0;
const TEXT_HEIGHT: f32 = 26.0;
const WIDTH: f32 = 460.0;
const TEXT: Vec4 = Vec4::new(0.86, 0.9, 0.98, 1.0);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Command {
    /// Save, and go on.
    Save,
    SaveAndEnd,
    Discard,
    Cancel,
}

/// Asking before the window closes (`FeatherApp::on_close_requested`).
///
/// A text can be changed and saved; the app keeps it between its runs. Closing the window with
/// unsaved changes opens a dialog: "Save" and "Discard" end the app (`app::request_exit`), "Cancel"
/// and Esc go back. Without changes the window closes at once. On Android nothing asks, as no window
/// is closed there.
///
/// It draws only when something changed.
pub struct CloseDemo {
    hud: Hud,
    root: WidgetId<Panel>,
    state: WidgetId<Label>,
    field: WidgetId<TextField>,
    buttons: Vec<(WidgetId<Button>, Command)>,
    dialog: WidgetId,
    /// What has the focus when the dialog opens.
    first: WidgetId<Button>,
    dim: usize,
    /// The open dialog.
    asking: Option<LayerId>,
    /// The text as it was saved last.
    saved: String,
    /// How often closing was refused.
    refused: usize,
    ended: bool,
    window: (u32, u32),
    /// What covers the window's edges, and how much of it the on-screen keyboard does, in pixels.
    insets: Insets,
    keyboard: u32,
}

impl CloseDemo {
    pub fn new(assets: &dyn AssetsProvider, settings: Option<&serde_json::Value>) -> Result<Self> {
        let saved = settings.and_then(|s| s["text"].as_str());
        let saved = saved.unwrap_or("Autumn River").to_string();

        // The same font and materials.
        let mut scene = Scene::load(assets, "demo_039_popups_scene.json")?;
        let find = |what: &str, handle: Option<usize>| {
            handle.ok_or_else(|| anyhow!("the scene has no {what}"))
        };
        let font = find("atlas `Font`", scene.find_atlas("Font"))?;
        let shader = find("shader `Text`", scene.find_shader("Text"))?;
        let text = create_text_material(&mut scene, Some("Text".into()), shader, font)?;
        let uniforms = scene.get_material_mut(text).unwrap().uniforms_mut();
        uniforms.set("color", TEXT);
        let material = |name: &str| find(&format!("material `{name}`"), scene.find_material(name));
        let (dialog, dim, focus) = (material("Dialog")?, material("Dim")?, material("Focus")?);
        let (field, field_on) = (material("Field")?, material("Field on")?);
        let (selection, composing) = (material("Selection")?, material("Composing")?);
        let cursor = material("Cursor")?;
        let look = [
            (ButtonLook::Normal, material("Button")?),
            (ButtonLook::Hover, material("Button hover")?),
            (ButtonLook::Pressed, material("Button pressed")?),
        ];
        let builder = TextBuilder::new(font).height(TEXT_HEIGHT);

        let mut hud = Hud::new(scene)?;
        hud.set_focus_ring(focus, 2.0)?;
        let mut buttons = Vec::new();
        let mut button = |hud: &mut Hud, name: &str, command: Command| {
            let button = look.iter().fold(Button::new(), |b, &(look, material)| {
                b.material_for(look, material)
            });
            let label = Label::new(builder.clone(), text, name);
            let button = hud.add(button.padding(14.0, 9.0).label(label))?;
            buttons.push((button, command));
            anyhow::Ok(button)
        };

        let about = "Change the text, then close the window";
        let about = hud.add(Label::new(builder.clone(), text, about))?;
        let field = TextField::new(builder.clone(), text)
            .material(field)
            .material_for(TextFieldLook::Focused, field_on)
            .selection_material(selection)
            .composing_material(composing)
            .cursor_material(cursor)
            .padding(8.0, 8.0)
            .action(ActionKey::Done);
        let field = hud.add(field)?;
        hud.set_field_text(field, &saved);
        let save = button(&mut hud, "Save", Command::Save)?;
        let state = hud.add(Label::new(builder.clone(), text, ""))?;
        let mut form = Stack::column()
            .gap(GAP)
            .with(about)
            .with(field)
            .with(save)
            .with(state);
        form.base_mut().set_width(WIDTH);
        form.base_mut().set_align(Align::Center, Align::Start);
        let form = hud.add(form)?;
        let space = hud.add(Spacer::new())?;
        let root = hud.add(Stack::column().with(form).with_weight(space, 1.0))?;
        // `place` says where in the window it is.
        let root = hud.add(Panel::new(None, root, 0.0))?;
        hud.set_root(Some(root.into()));

        let question = Label::new(builder.clone(), text, "Save the changes before closing?");
        let question = hud.add(question)?;
        let first = button(&mut hud, "Save", Command::SaveAndEnd)?;
        let answers = Stack::row()
            .gap(GAP)
            .with_weight(first, 1.0)
            .with_weight(button(&mut hud, "Discard", Command::Discard)?, 1.0)
            .with_weight(button(&mut hud, "Cancel", Command::Cancel)?, 1.0);
        let answers = hud.add(answers)?;
        let asks = hud.add(Stack::column().gap(2.0 * GAP).with(question).with(answers))?;
        let mut asks = Panel::new(Some(dialog), asks, 16.0);
        asks.base.set_width(WIDTH);
        let asks = hud.add(asks)?;

        let mut demo = Self {
            hud,
            root,
            state,
            field,
            buttons,
            dialog: asks.into(),
            first,
            dim,
            asking: None,
            saved,
            refused: 0,
            ended: false,
            window: (1024, 768),
            insets: Insets::default(),
            keyboard: 0,
        };
        demo.place()?;
        Ok(demo)
    }

    /// Keeps everything clear of the app's HUD, the edges of the screen and the on-screen keyboard.
    fn place(&mut self) -> Result<()> {
        let (width, height) = self.window;
        self.hud.set_window_size(width, height);
        if height > 0 {
            self.hud.set_scale(height as f32 / UI_HEIGHT);
        }
        let scale = self.hud.scale();
        let (width, height) = self.hud.size();
        let inset = |pixels: u32| pixels as f32 / scale;
        let mut area = Rect::new(
            inset(self.insets.left) + SIDE_ROOM,
            inset(self.insets.top) + 4.0 * GAP,
            width - inset(self.insets.right) - SIDE_ROOM,
            height - inset(self.insets.bottom) - BOTTOM_ROOM,
        );
        self.hud.get_mut(self.root).unwrap().inside = Some(area);
        // The keyboard covers the app's HUD too.
        area.bottom = area.bottom.min(height - inset(self.keyboard));
        self.hud.set_layer_area(Some(area));
        self.show()
    }

    pub fn is_changed(&self) -> bool {
        self.text() != self.saved
    }

    fn text(&self) -> &str {
        self.hud.get(self.field).unwrap().text()
    }

    fn show(&mut self) -> Result<()> {
        let mut state = if self.is_changed() {
            "Not saved: closing asks".to_string()
        } else {
            "Saved: closing just closes".to_string()
        };
        if self.refused > 0 {
            state += &format!("\nClosing refused: {}", self.refused);
        }
        if self.hud.get(self.state).unwrap().text() != state {
            self.hud.get_mut(self.state).unwrap().set_text(state);
        }
        self.hud.update()
    }

    fn save(&mut self) {
        self.saved = self.text().to_string();
    }

    /// Ends the app, without asking again.
    fn end(&mut self) {
        self.ended = true;
        request_exit();
    }

    fn act(&mut self, command: Command) -> Result<()> {
        match command {
            Command::Save => self.save(),
            // The app writes the demo's settings when it ends.
            Command::SaveAndEnd => {
                self.save();
                self.end();
            }
            Command::Discard => self.end(),
            Command::Cancel => {
                if let Some(layer) = self.asking {
                    self.hud.close_layer(layer)?;
                }
            }
        }
        Ok(())
    }

    /// Does what the widgets tell, and shows it.
    fn act_on_events(&mut self) -> Result<()> {
        while self.hud.has_events() {
            for event in self.hud.take_events() {
                match event {
                    UiEvent::Clicked { widget } => {
                        let button = self.buttons.iter().find(|b| b.0 == widget);
                        if let Some(&(_, command)) = button {
                            self.act(command)?;
                        }
                    }
                    UiEvent::Confirmed { .. } => self.save(),
                    UiEvent::LayerClosed { layer, .. } if self.asking == Some(layer) => {
                        self.asking = None;
                    }
                    _ => {}
                }
            }
        }
        self.show()
    }
}

#[cfg(test)]
impl CloseDemo {
    pub fn is_asking(&self) -> bool {
        self.asking.is_some()
    }

    pub fn ends(&self) -> bool {
        self.ended
    }
}

impl Demo for CloseDemo {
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

    fn settings(&self) -> Option<serde_json::Value> {
        Some(serde_json::json!({ "text": self.saved }))
    }

    fn update(&mut self, time: f32) -> Result<()> {
        self.hud.advance(time)?;
        self.act_on_events()
    }

    fn on_close_requested(&mut self) -> Result<bool> {
        if !self.is_changed() {
            return Ok(true);
        }
        self.refused += 1;
        // Closed again while the dialog is open: it stays as it is.
        if self.asking.is_none() {
            self.asking = Some(self.hud.open_dialog(self.dialog, Some(self.dim))?);
            self.hud.set_focus(self.first)?;
        }
        self.show()?;
        Ok(false)
    }

    fn on_resized(&mut self, width: u32, height: u32) -> Result<()> {
        self.window = (width, height);
        self.place()
    }

    fn on_display_changed(&mut self, display: &Display) -> Result<()> {
        self.insets = display.safe_area;
        self.place()
    }

    fn on_keyboard_area_changed(&mut self, height: u32) -> Result<()> {
        self.keyboard = height;
        self.place()
    }

    fn wants_keys(&self) -> bool {
        self.hud.is_dialog_open() || self.hud.focus() == Some(self.field.into())
    }

    fn on_key_pressed(&mut self, key: KeyCode) -> Result<()> {
        self.hud.key_pressed(key)?;
        self.act_on_events()
    }

    fn on_key_repeated(&mut self, key: KeyCode) -> Result<()> {
        self.hud.key_repeated(key)?;
        self.act_on_events()
    }

    fn on_key_released(&mut self, key: KeyCode) -> Result<()> {
        self.hud.key_released(key)?;
        self.act_on_events()
    }

    fn on_text_input(&mut self, input: &TextInput) -> Result<()> {
        self.hud.text_input(input)?;
        self.act_on_events()
    }

    fn on_pointer_kind(&mut self, kind: PointerKind) -> Result<()> {
        self.hud.set_pointer_kind(kind);
        Ok(())
    }

    fn on_mouse_moved(&mut self, x: f32, y: f32) -> Result<()> {
        self.hud.mouse_move(x, y)?;
        self.act_on_events()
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
        match (button, pressed) {
            (MouseButton::Left, true) => {
                self.hud.mouse_down(x, y)?;
            }
            (MouseButton::Left, false) => {
                self.hud.mouse_up(x, y)?;
            }
            _ => {}
        }
        self.act_on_events()
    }

    fn on_mouse_cancelled(&mut self) -> Result<()> {
        self.hud.mouse_cancel()?;
        Ok(())
    }
}
