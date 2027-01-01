use anyhow::{anyhow, Result};
use winit::event::MouseButton;

use feather::assetsprovider::AssetsProvider;
use feather::featherapp::{NextFrame, PointerKind};
use feather::math::Vec4;
use feather::scene::Scene;
use feather::text::{create_text_material, TextBuilder, TextMethod};
use feather_ui::{
    Align, Button, ButtonLook, Hud, Label, LayoutNswe, ScrollArea, Scrollbar, Slot, Spacer, Stack,
    UiEvent, Widget, WidgetId,
};

use super::testapp::Demo;

/// The UI is laid out as if the window were this many pixels high, like the app's HUD.
const UI_HEIGHT: f32 = 768.0;
/// Room left free for the app's HUD: its buttons on the sides, its panel at the bottom.
const SIDE_ROOM: f32 = 84.0;
const BOTTOM_ROOM: f32 = 104.0;
const GAP: f32 = 10.0;
const TEXT_HEIGHT: f32 = 22.0;
const ICON_HEIGHT: f32 = 30.0;
const PADDING: (f32, f32) = (14.0, 9.0);
const MENU_WIDTH: f32 = 300.0;
const MENU_ICON_WIDTH: f32 = 34.0;
const SCROLLBAR_WIDTH: f32 = 16.0;
const TRACKS: usize = 4;
/// The bars of a track, for going back and forward.
const BARS: usize = 8;

const TEXT: Vec4 = Vec4::new(0.86, 0.9, 0.98, 1.0);
const TEXT_ON: Vec4 = Vec4::new(1.0, 0.62, 0.16, 1.0);
const TEXT_DISABLED: Vec4 = Vec4::new(0.2, 0.22, 0.29, 1.0);
const TEXT_ON_DISABLED: Vec4 = Vec4::new(0.3, 0.17, 0.05, 1.0);

/// The looks with their names and materials; no material: the one that stands in for it.
const LOOKS: [(ButtonLook, &str, Option<&str>); 8] = [
    (ButtonLook::Normal, "Normal", Some("Button")),
    (ButtonLook::Hover, "Hover", Some("Button hover")),
    (ButtonLook::Pressed, "Pressed", Some("Button pressed")),
    (ButtonLook::On, "On", Some("Button on")),
    (ButtonLook::OnHover, "On, hover", Some("Button on hover")),
    (
        ButtonLook::OnPressed,
        "On, pressed",
        Some("Button on pressed"),
    ),
    (ButtonLook::Disabled, "Disabled", Some("Button disabled")),
    (ButtonLook::OnDisabled, "On, disabled", None),
];

/// What the buttons do: one table for the toolbar and the menu.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Command {
    Rewind,
    Back,
    Play,
    Stop,
    Forward,
    Repeat,
    RunUp,
    Previous,
    Next,
    Language,
    /// Enables or disables `Count`.
    Enable,
    Count,
}

const TOOLBAR: [Command; 6] = [
    Command::Rewind,
    Command::Back,
    Command::Play,
    Command::Stop,
    Command::Forward,
    Command::Repeat,
];
/// With the text under the icon.
const TRACK_BUTTONS: [Command; 2] = [Command::Previous, Command::Next];
const MENU: [Command; 9] = [
    Command::Play,
    Command::Stop,
    Command::Back,
    Command::Forward,
    Command::Repeat,
    Command::RunUp,
    Command::Previous,
    Command::Next,
    Command::Language,
];

/// How a command is now.
struct State {
    text: String,
    icon: &'static str,
    enabled: bool,
    on: bool,
}

/// What the commands change.
#[derive(Default)]
struct Player {
    playing: bool,
    bar: usize,
    track: usize,
    repeat: bool,
    run_up: bool,
    polish: bool,
    counting: bool,
    count: usize,
}

impl Player {
    fn state(&self, command: Command) -> State {
        let (english, polish, icon) = match command {
            Command::Rewind => ("To the start", "Na początek", "⏮"),
            Command::Back => ("Back", "Wstecz", "⏪"),
            Command::Play if self.playing => ("Pause", "Wstrzymaj", "⏸"),
            Command::Play => ("Play", "Odtwarzaj", "▶"),
            Command::Stop => ("Stop", "Zatrzymaj", "⏹"),
            Command::Forward => ("Forward", "Do przodu", "⏩"),
            Command::Repeat => ("Repeat", "Powtarzaj", "🔁"),
            Command::RunUp => ("Run-up", "Rozbieg", ""),
            Command::Previous => ("Previous track", "Poprzednia ścieżka", "▲"),
            Command::Next => ("Next track", "Następna ścieżka", "▼"),
            Command::Language => ("Po polsku", "In English", ""),
            Command::Enable => ("Enable the next", "Włącz następny", ""),
            Command::Count => ("Clicks", "Kliknięcia", ""),
        };
        let text = if self.polish { polish } else { english };
        let started = self.playing || self.bar > 0;
        State {
            text: match command {
                Command::Count => format!("{text}: {}", self.count),
                _ => text.to_string(),
            },
            icon,
            enabled: match command {
                Command::Rewind | Command::Back => self.bar > 0,
                Command::Forward => self.bar + 1 < BARS,
                Command::Stop => started,
                Command::Previous => self.track > 0,
                Command::Next => self.track + 1 < TRACKS,
                Command::Count => self.counting,
                _ => true,
            },
            on: match command {
                Command::Repeat => self.repeat,
                Command::RunUp => self.run_up,
                Command::Enable => self.counting,
                _ => false,
            },
        }
    }

    fn act(&mut self, command: Command) {
        match command {
            Command::Rewind => self.bar = 0,
            Command::Back => self.bar -= 1,
            Command::Play => self.playing = !self.playing,
            Command::Stop => (self.playing, self.bar) = (false, 0),
            Command::Forward => self.bar += 1,
            Command::Repeat => self.repeat = !self.repeat,
            Command::RunUp => self.run_up = !self.run_up,
            Command::Previous => (self.track, self.bar) = (self.track - 1, 0),
            Command::Next => (self.track, self.bar) = (self.track + 1, 0),
            Command::Language => self.polish = !self.polish,
            Command::Enable => self.counting = !self.counting,
            Command::Count => self.count += 1,
        }
    }

    fn status(&self) -> String {
        format!(
            "Track {} of {TRACKS}, bar {} of {BARS}",
            self.track + 1,
            self.bar + 1
        )
    }
}

/// Buttons (`feather_ui::Button`): every look side by side; a toolbar and a menu made of one table
/// of commands, which says in every frame what each one's text and icon are and whether it is on
/// and enabled; a button that enables another; and contents at the left, in the middle, at the
/// right, and too long.
pub struct ButtonsDemo {
    hud: Hud,
    player: Player,
    buttons: Vec<(WidgetId<Button>, Command)>,
    status: WidgetId<Label>,
}

/// What the widgets are made with.
struct Look {
    materials: [Option<usize>; LOOKS.len()],
    text: TextBuilder,
    text_material: usize,
    icons: TextBuilder,
    icon_material: usize,
}

impl Look {
    fn button(&self) -> Button {
        let mut button = Button::new()
            .color_for(ButtonLook::On, TEXT_ON)
            .color_for(ButtonLook::Disabled, TEXT_DISABLED)
            .color_for(ButtonLook::OnDisabled, TEXT_ON_DISABLED)
            .padding(PADDING.0, PADDING.1)
            .gap(GAP);
        for ((look, _, _), material) in LOOKS.into_iter().zip(self.materials) {
            if let Some(material) = material {
                button = button.material_for(look, material);
            }
        }
        button
    }

    fn label(&self, text: &str) -> Label {
        Label::new(self.text.clone(), self.text_material, text)
    }

    fn icon(&self) -> Label {
        Label::new(self.icons.clone(), self.icon_material, "")
    }

    /// A button that always shows one look, whatever the mouse does.
    fn sample(&self, index: usize) -> Button {
        let (look, name, _) = LOOKS[index];
        let sample = self.button().label(self.label(name));
        match look {
            ButtonLook::On => sample.on(true),
            ButtonLook::Disabled => sample.enabled(false),
            ButtonLook::OnDisabled => sample.on(true).enabled(false),
            // These need a pointer: shown by a button with that look as its normal one.
            _ => {
                let material = self.materials[index].unwrap();
                let on = matches!(look, ButtonLook::OnHover | ButtonLook::OnPressed);
                let sample = Button::new().material(material).label(self.label(name));
                let sample = sample.padding(PADDING.0, PADDING.1);
                sample.color_for(ButtonLook::Normal, if on { TEXT_ON } else { TEXT })
            }
        }
    }
}

impl ButtonsDemo {
    pub fn new(assets: &dyn AssetsProvider) -> Result<Self> {
        let mut scene = Scene::load(assets, "demo_035_buttons_scene.json")?;
        let find = |what: &str, handle: Option<usize>| {
            handle.ok_or_else(|| anyhow!("the scene has no {what}"))
        };
        let font = find("atlas `Font`", scene.find_atlas("Font"))?;
        let icon_font = find("atlas `Icons`", scene.find_atlas("Icons"))?;
        let shader = find("shader `Text`", scene.find_shader("Text"))?;
        let text_material = create_text_material(&mut scene, Some("Text".into()), shader, font)?;
        let icon_material =
            create_text_material(&mut scene, Some("Icons".into()), shader, icon_font)?;
        for material in [text_material, icon_material] {
            let uniforms = scene.get_material_mut(material).unwrap().uniforms_mut();
            uniforms.set("color", TEXT);
        }
        let material = |name: &str| find(&format!("material `{name}`"), scene.find_material(name));
        let mut materials = [None; LOOKS.len()];
        for ((_, _, name), slot) in LOOKS.into_iter().zip(&mut materials) {
            *slot = name.map(material).transpose()?;
        }
        let builder = |font, height| {
            let builder = TextBuilder::new(font).height(height);
            builder.method(TextMethod::NodePerGlyph)
        };
        let look = Look {
            materials,
            text: builder(font, TEXT_HEIGHT),
            text_material,
            icons: builder(icon_font, ICON_HEIGHT),
            icon_material,
        };
        let bar = Scrollbar::vertical()
            .track_material(material("Track")?)
            .track_hover_material(material("Track hover")?)
            .knob_material(material("Knob")?)
            .knob_hover_material(material("Knob hover")?)
            .with_size(SCROLLBAR_WIDTH, SCROLLBAR_WIDTH);

        let mut hud = Hud::new(scene)?;
        let mut buttons = Vec::new();

        let mut samples = Stack::wrapping_row().gap(GAP);
        for index in 0..LOOKS.len() {
            samples.add(hud.add(look.sample(index))?);
        }
        let samples = hud.add(samples)?;

        // Icons alone, then icons above their texts, then a text alone.
        let mut toolbar = Stack::wrapping_row().gap(GAP);
        for command in TOOLBAR {
            let button = hud.add(look.button().icon(look.icon()))?;
            buttons.push((button, command));
            toolbar.add(button);
        }
        for command in TRACK_BUTTONS {
            let button = look.button().icon(look.icon()).label(look.label(""));
            let button = hud.add(button.icon_above().gap(0.0).padding(PADDING.0, 4.0))?;
            buttons.push((button, command));
            toolbar.add(button);
        }
        for command in [Command::RunUp, Command::Enable, Command::Count] {
            let button = hud.add(look.button().label(look.label("")))?;
            buttons.push((button, command));
            toolbar.add(button);
        }
        let toolbar = hud.add(toolbar)?;

        // Rows that do nothing: where the contents are in a button that is too wide, and one too
        // narrow for its text.
        let mut places = Stack::row().gap(GAP);
        for (align, text) in [
            (Align::Start, "Left"),
            (Align::Center, "Middle"),
            (Align::End, "Right"),
            (
                Align::Start,
                "A text too long for its button, however wide it is",
            ),
        ] {
            let button = look.button().label(look.label(text)).content_align(align);
            places = places.with_weight(hud.add(button)?, 1.0);
        }
        let places = hud.add(places)?;

        // The rows of a menu have the same room for an icon, whether they have one or not.
        let mut menu = Stack::column().gap(1.0);
        for command in MENU {
            let button = look.button().icon(look.icon()).label(look.label(""));
            let button = button
                .content_align(Align::Start)
                .icon_width(MENU_ICON_WIDTH);
            let button = hud.add(button)?;
            buttons.push((button, command));
            menu.add(button);
        }
        let menu = hud.add(menu)?;
        let menu = ScrollArea::vertical(menu).vertical_bar(bar);
        let menu = hud.add(menu.with_size(MENU_WIDTH, 0.0))?;
        let status = look.label("").with_align(Align::Start, Align::Start);
        let status = hud.add(status)?;
        // The menu at the right, as the app's HUD covers the left corner.
        let lower = Stack::row().gap(2.0 * GAP).with_weight(status, 1.0);
        let lower = hud.add(lower.with(menu))?;

        let all = Stack::column()
            .gap(2.0 * GAP)
            .with(samples)
            .with(toolbar)
            .with(places)
            .with_weight(lower, 1.0)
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
            player: Player::default(),
            buttons,
            status,
        };
        demo.show()?;
        Ok(demo)
    }

    /// Does what was clicked, then shows every command as it is now.
    fn show(&mut self) -> Result<()> {
        for event in self.hud.take_events() {
            let UiEvent::Clicked { widget } = event else {
                continue;
            };
            let button = self.buttons.iter().find(|b| b.0 == widget);
            // An earlier click of the same frame may have disabled it.
            if let Some(&(_, command)) = button {
                if self.player.state(command).enabled {
                    self.player.act(command);
                }
            }
        }
        for &(button, command) in &self.buttons {
            let state = self.player.state(command);
            self.hud.set_button_text(button, &state.text);
            self.hud.set_button_icon(button, state.icon);
            self.hud.set_button_enabled(button, state.enabled)?;
            self.hud.set_button_on(button, state.on)?;
        }
        let status = self.player.status();
        if self.hud.get(self.status).unwrap().text() != status {
            self.hud.get_mut(self.status).unwrap().set_text(status);
        }
        self.hud.update()
    }

    #[cfg(test)]
    pub fn hud(&mut self) -> &mut Hud {
        &mut self.hud
    }

    /// The buttons of `command`: in the toolbar, in the menu or both.
    #[cfg(test)]
    pub fn buttons(&self, command: Command) -> Vec<WidgetId<Button>> {
        let of = self.buttons.iter().filter(|b| b.1 == command);
        of.map(|b| b.0).collect()
    }
}

impl Demo for ButtonsDemo {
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
        self.show()
    }

    fn on_resized(&mut self, width: u32, height: u32) -> Result<()> {
        self.hud.set_window_size(width, height);
        if height > 0 {
            self.hud.set_scale(height as f32 / UI_HEIGHT);
        }
        self.hud.update()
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
        if button == MouseButton::Left {
            if pressed {
                self.hud.mouse_down(x, y)?;
            } else {
                self.hud.mouse_up(x, y)?;
            }
        }
        Ok(())
    }

    fn on_mouse_cancelled(&mut self) -> Result<()> {
        self.hud.mouse_cancel()?;
        Ok(())
    }

    fn on_mouse_wheel(&mut self, delta_x: f32, delta_y: f32, x: f32, y: f32) -> Result<()> {
        self.hud.mouse_wheel(delta_x, delta_y, x, y)?;
        Ok(())
    }
}
