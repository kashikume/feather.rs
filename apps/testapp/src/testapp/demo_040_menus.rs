use std::collections::VecDeque;

use anyhow::{anyhow, Result};
use winit::event::MouseButton;
use winit::keyboard::KeyCode;

use feather::app::set_full_screen;
use feather::assetsprovider::AssetsProvider;
use feather::display::Display;
use feather::featherapp::{NextFrame, PointerKind};
use feather::math::Vec4;
use feather::scene::Scene;
use feather::text::{create_text_material, TextBuilder};
use feather_ui::{
    Align, Button, ButtonLook, Hud, Label, LayoutNswe, Menu, MenuBar, MenuId, MenuLook, MenuRow,
    MenuSide, PopupPlace, Rect, Slot, Spacer, Stack, UiEvent, Widget, WidgetId,
};

use super::testapp::Demo;

/// The UI is laid out as if the window were this many pixels high, like the app's HUD.
const UI_HEIGHT: f32 = 768.0;
/// Room left free for the app's HUD: its buttons on the sides, its panel at the bottom.
const SIDE_ROOM: f32 = 84.0;
const BOTTOM_ROOM: f32 = 124.0;
const GAP: f32 = 10.0;
const TEXT_HEIGHT: f32 = 24.0;
const ROW_HEIGHT: f32 = 32.0;
/// A row in the panel is as high as a finger hits well, in density-independent pixels, and no lower
/// than this, in UI units.
const TOUCH_ROW: f32 = 48.0;
const LEAST_TOUCH_ROW: f32 = 52.0;
const PANEL_WIDTH: f32 = 340.0;
const LOG_LINES: usize = 8;
const TEXT: Vec4 = Vec4::new(0.86, 0.9, 0.98, 1.0);
const TEXT_DISABLED: Vec4 = Vec4::new(0.25, 0.28, 0.36, 1.0);

const FILE: usize = 1;
const OPEN: usize = 2;
const SAVE: usize = 3;
const PLAYBACK: usize = 10;
const PLAY: usize = 11;
const STOP: usize = 12;
const REPEAT: usize = 13;
const SPEED: usize = 14;
const SECTIONS: usize = 15;
const VIEW: usize = 20;
const FULL_SCREEN: usize = 21;
/// Rows of which one is checked: their ids begin here.
const VIEWS: usize = 30;
const SPEEDS: usize = 40;
const SECTION: usize = 100;
const SECTION_COUNT: usize = 100;
const VIEW_NAMES: [&str; 3] = ["3D", "2.5D", "2D"];
const SPEED_NAMES: [&str; 4] = ["50 %", "75 %", "100 %", "125 %"];

/// What the menus change.
struct Player {
    playing: bool,
    repeat: bool,
    speed: usize,
    view: usize,
    section: usize,
    changed: bool,
}

/// Menus: a bar, the same menus as a panel at either side with rows for a finger, and a popup menu
/// (`Hud::add_menu_bar`, `open_menu_panel`, `open_menu`).
///
/// The right mouse button, or a button, opens the popup menu; F10 the bar's first one. One submenu has 100 rows
/// and opens at the checked one. `Space` and `R` are shortcuts, which also work while a menu is open: its rows
/// change at once. What is chosen is listed in the middle.
///
/// "Full screen" switches the window (`app::set_full_screen`), and its check mark follows Alt + Enter too
/// (`Display::full_screen`).
///
/// It draws only when something changed.
pub struct MenusDemo {
    hud: Hud,
    /// What keeps the left, right, upper and lower edge free.
    sides: [WidgetId<Spacer>; 4],
    log: WidgetId<Label>,
    events: VecDeque<String>,
    bar: WidgetId<MenuBar>,
    /// Open the panel at the left and at the right, and the popup menu.
    buttons: [WidgetId<Button>; 3],
    main: MenuId,
    popup: MenuId,
    look: MenuLook,
    player: Player,
    window: (u32, u32),
    display: Option<Display>,
}

fn sections() -> Menu {
    (0..SECTION_COUNT).fold(Menu::new(), |menu, i| {
        let name = ["Verse", "Chorus", "Bridge", "Solo"][i % 4];
        let text = format!("{}. {name}", i + 1);
        menu.row(MenuRow::new(SECTION + i, text).checked(false))
    })
}

/// Rows of which one is checked.
fn choice(first: usize, names: &[&str]) -> Menu {
    let names = names.iter().enumerate();
    names.fold(Menu::new(), |menu, (i, &name)| {
        menu.row(MenuRow::new(first + i, name).checked(false))
    })
}

fn play() -> MenuRow {
    MenuRow::new(PLAY, "Play").icon("▶").shortcut("Space")
}

fn repeat() -> MenuRow {
    let row = MenuRow::new(REPEAT, "Repeat").icon("🔁").shortcut("R");
    row.checked(false)
}

/// Disabled on Android, where only the user can change it; the check mark tells it there too.
fn full_screen() -> MenuRow {
    let row = MenuRow::new(FULL_SCREEN, "Full screen").shortcut("Alt + Enter");
    row.checked(false).enabled(!cfg!(target_os = "android"))
}

/// What the bar and the panel show.
fn main_menu() -> Menu {
    let file = Menu::new()
        .row(
            MenuRow::new(OPEN, "Open...")
                .icon("📂")
                .shortcut("Ctrl + O"),
        )
        .row(MenuRow::new(SAVE, "Save").icon("💾").shortcut("Ctrl + S"));
    let playback = Menu::new()
        .row(play())
        .row(MenuRow::new(STOP, "Stop").icon("⏹"))
        .separator()
        .row(repeat())
        .submenu(MenuRow::new(SPEED, "Speed"), choice(SPEEDS, &SPEED_NAMES))
        .separator()
        .submenu(MenuRow::new(SECTIONS, "Sections"), sections());
    let view = choice(VIEWS, &VIEW_NAMES).separator().row(full_screen());
    Menu::new()
        .submenu(MenuRow::new(FILE, "File"), file)
        .submenu(MenuRow::new(PLAYBACK, "Playback"), playback)
        .submenu(MenuRow::new(VIEW, "View"), view)
}

fn popup_menu() -> Menu {
    Menu::new()
        .row(play())
        .row(repeat())
        .separator()
        .submenu(MenuRow::new(SPEED, "Speed"), choice(SPEEDS, &SPEED_NAMES))
        .submenu(MenuRow::new(SECTIONS, "Sections"), sections())
        .separator()
        .row(full_screen())
}

impl MenusDemo {
    pub fn new(assets: &dyn AssetsProvider) -> Result<Self> {
        let mut scene = Scene::load(assets, "demo_040_menus_scene.json")?;
        let find = |what: &str, handle: Option<usize>| {
            handle.ok_or_else(|| anyhow!("the scene has no {what}"))
        };
        let font = find("atlas `Font`", scene.find_atlas("Font"))?;
        let signs = find("atlas `Signs`", scene.find_atlas("Signs"))?;
        let shader = find("shader `Text`", scene.find_shader("Text"))?;
        let mut text_material = |name: &str, atlas: usize| -> Result<usize> {
            let material = create_text_material(&mut scene, Some(name.into()), shader, atlas)?;
            let uniforms = scene.get_material_mut(material).unwrap().uniforms_mut();
            uniforms.set("color", TEXT);
            Ok(material)
        };
        let text = text_material("Text", font)?;
        let sign = text_material("Signs", signs)?;
        let material = |name: &str| find(&format!("material `{name}`"), scene.find_material(name));
        let button_look = [
            (ButtonLook::Normal, material("Button")?),
            (ButtonLook::Hover, material("Button hover")?),
            (ButtonLook::Pressed, material("Button pressed")?),
        ];
        let builder = TextBuilder::new(font).height(TEXT_HEIGHT);
        let sign_builder = TextBuilder::new(signs).height(TEXT_HEIGHT);
        let look = MenuLook::new(builder.clone(), text)
            .icons(sign_builder.clone(), sign)
            .check(sign_builder.clone(), sign, "✓")
            .arrows(sign_builder, sign, "▸", "◂")
            .background(material("Menu")?)
            .bar_background(material("Bar")?)
            .lit_material(material("Lit")?)
            .separator(material("Line")?, 11.0, 1.0)
            .colors(TEXT, TEXT_DISABLED)
            .row_height(ROW_HEIGHT)
            .padding(12.0, 5.0)
            .gap(10.0)
            .width(180.0, 420.0)
            .scrollbar(material("Track")?, material("Knob")?, 14.0);
        let focus = material("Focus")?;

        let mut hud = Hud::new(scene)?;
        hud.set_focus_ring(focus, 2.0)?;
        let main = hud.add_menu(main_menu());
        let popup = hud.add_menu(popup_menu());
        let mut button = |name: &str| {
            let button = button_look
                .iter()
                .fold(Button::new(), |b, &(look, m)| b.material_for(look, m));
            let label = Label::new(builder.clone(), text, name);
            let button = button.padding(14.0, 10.0).label(label);
            hud.add(button.with_align(Align::Start, Align::Center))
        };
        let buttons = [
            button("Panel left")?,
            button("Panel right")?,
            button("Popup menu")?,
        ];
        let bar = hud.add_menu_bar(main, &look)?;
        let log = Label::new(builder.clone(), text, "");
        let log = hud.add(log.with_align(Align::Center, Align::Center))?;
        let space = [hud.add(Spacer::new())?, hud.add(Spacer::new())?];
        let line = Stack::row()
            .with(buttons[0])
            .with_weight(space[0], 1.0)
            .with(buttons[2])
            .with_weight(space[1], 1.0)
            .with(buttons[1]);
        let line = hud.add(line)?;
        let inside = LayoutNswe::new()
            .with(Slot::North, bar)
            .with(Slot::Center, log)
            .with(Slot::South, line);
        let inside = hud.add(inside)?;
        let mut side = || hud.add(Spacer::new());
        let sides = [side()?, side()?, side()?, side()?];
        let [west, east, north, south] = sides;
        let root = LayoutNswe::new()
            .with(Slot::North, north)
            .with(Slot::South, south)
            .with(Slot::West, west)
            .with(Slot::East, east)
            .with(Slot::Center, inside);
        let root = hud.add(root)?;
        hud.set_root(Some(root.into()));
        let mut demo = Self {
            hud,
            sides,
            log,
            events: VecDeque::new(),
            bar,
            buttons,
            main,
            popup,
            look,
            player: Player {
                playing: false,
                repeat: true,
                speed: 2,
                view: 0,
                section: 41,
                changed: false,
            },
            window: (1024, 768),
            display: None,
        };
        demo.event("Right mouse button, F10, or the buttons below".into());
        demo.place()?;
        Ok(demo)
    }

    /// Keeps everything clear of the app's HUD and the edges of the screen.
    fn place(&mut self) -> Result<()> {
        let (width, height) = self.window;
        self.hud.set_window_size(width, height);
        if height > 0 {
            self.hud.set_scale(height as f32 / UI_HEIGHT);
        }
        let scale = self.hud.scale();
        let (width, height) = self.hud.size();
        let insets = self.display.map(|d| d.safe_area).unwrap_or_default();
        let inset = |pixels: u32| pixels as f32 / scale;
        let area = Rect::new(
            inset(insets.left) + SIDE_ROOM,
            inset(insets.top) + GAP,
            width - inset(insets.right) - SIDE_ROOM,
            height - inset(insets.bottom) - BOTTOM_ROOM,
        );
        self.hud.set_layer_area(Some(area));
        // The same for what is under the menus.
        let sides = [
            (area.left, 0.0),
            (width - area.right, 0.0),
            (0.0, area.top),
            (0.0, height - area.bottom),
        ];
        for (side, (width, height)) in self.sides.into_iter().zip(sides) {
            let side = self.hud.get_mut(side).unwrap();
            side.base_mut().set_size(width.max(0.0), height.max(0.0));
        }
        self.show()
    }

    /// The same look with rows for a finger.
    fn touch_look(&self) -> MenuLook {
        let dp = self.display.map_or(1.0, |d| d.scale_factor);
        let row = (TOUCH_ROW * dp / self.hud.scale()).max(LEAST_TOUCH_ROW);
        let look = self.look.clone().row_height(row).padding(18.0, 6.0);
        look.width(PANEL_WIDTH, PANEL_WIDTH)
    }

    fn event(&mut self, event: String) {
        log::info!("Menus: {event}");
        self.events.push_back(event);
        if self.events.len() > LOG_LINES {
            self.events.pop_front();
        }
    }

    /// Puts the state into the menus, open or not, and the events into their label.
    fn show(&mut self) -> Result<()> {
        let player = &self.player;
        let full_screen = self.display.unwrap_or_default().full_screen;
        let (play, icon) = if player.playing {
            ("Pause", "⏸")
        } else {
            ("Play", "▶")
        };
        for menu in [self.main, self.popup] {
            self.hud.set_menu_text(menu, PLAY, play);
            self.hud.set_menu_icon(menu, PLAY, icon);
            self.hud.set_menu_checked(menu, REPEAT, player.repeat);
            self.hud.set_menu_checked(menu, FULL_SCREEN, full_screen);
            self.hud.set_menu_enabled(menu, STOP, player.playing);
            self.hud.set_menu_enabled(menu, SAVE, player.changed);
            for (first, count, checked) in [
                (VIEWS, VIEW_NAMES.len(), player.view),
                (SPEEDS, SPEED_NAMES.len(), player.speed),
                (SECTION, SECTION_COUNT, player.section),
            ] {
                for i in 0..count {
                    self.hud.set_menu_checked(menu, first + i, i == checked);
                }
            }
        }
        let events: Vec<&str> = self.events.iter().map(String::as_str).collect();
        let events = events.join("\n");
        if self.hud.get(self.log).unwrap().text() != events {
            self.hud.get_mut(self.log).unwrap().set_text(events);
        }
        self.hud.update()
    }

    fn open_popup(&mut self, place: PopupPlace) -> Result<()> {
        self.hud.open_menu(self.popup, &self.look, place)?;
        Ok(())
    }

    fn open_panel(&mut self, side: MenuSide) -> Result<()> {
        let look = self.touch_look();
        self.hud.open_menu_panel(self.main, &look, side)?;
        Ok(())
    }

    /// Does what a row stands for, or its shortcut.
    fn act(&mut self, row: usize) {
        let player = &mut self.player;
        match row {
            PLAY => player.playing = !player.playing,
            STOP => player.playing = false,
            REPEAT => player.repeat = !player.repeat,
            SAVE => player.changed = false,
            // The check mark changes once it is so (`on_display_changed`).
            FULL_SCREEN => set_full_screen(!self.display.unwrap_or_default().full_screen),
            row if row >= SECTION => player.section = row - SECTION,
            row if row >= SPEEDS => {
                player.speed = row - SPEEDS;
                player.changed = true;
            }
            row if row >= VIEWS => player.view = row - VIEWS,
            _ => {}
        }
    }

    /// Does what the widgets tell, and shows it.
    fn act_on_events(&mut self) -> Result<()> {
        while self.hud.has_events() {
            for event in self.hud.take_events() {
                match event {
                    UiEvent::Clicked { widget } if widget == self.buttons[0] => {
                        self.open_panel(MenuSide::Left)?;
                    }
                    UiEvent::Clicked { widget } if widget == self.buttons[1] => {
                        self.open_panel(MenuSide::Right)?;
                    }
                    UiEvent::Clicked { widget } => self.open_popup(PopupPlace::Above(widget))?,
                    UiEvent::MenuChosen { menu, row } => {
                        let chosen = self.hud.menu(menu).and_then(|m| m.get_row(row));
                        let text = chosen.map(|row| row.text().to_string());
                        self.event(format!("Chosen: {}", text.unwrap_or_default()));
                        self.act(row);
                    }
                    UiEvent::LayerClosed { by, .. } => self.event(format!("Closed by {by:?}")),
                    _ => {}
                }
            }
        }
        self.show()
    }
}

#[cfg(test)]
impl MenusDemo {
    pub fn hud(&mut self) -> &mut Hud {
        &mut self.hud
    }

    pub fn said(&self, what: &str) -> bool {
        self.events.iter().any(|e| e == what)
    }

    /// Whether "Full screen" has its check mark, in the bar's menu and in the popup menu.
    pub fn full_screen_checked(&self) -> [Option<bool>; 2] {
        [self.main, self.popup].map(|menu| {
            let row = self.hud.menu(menu)?.get_row(FULL_SCREEN)?;
            Some(row.is_checked())
        })
    }

    /// The bar and the buttons, from the left.
    pub fn places(&self) -> (Rect, [Rect; 3]) {
        let rect = |id: WidgetId| self.hud.widget(id).unwrap().base().rect();
        let [left, right, popup] = self.buttons.map(|b| rect(b.into()));
        (rect(self.bar.into()), [left, popup, right])
    }
}

impl Demo for MenusDemo {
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
        self.act_on_events()
    }

    fn on_resized(&mut self, width: u32, height: u32) -> Result<()> {
        self.window = (width, height);
        self.place()
    }

    fn on_display_changed(&mut self, display: &Display) -> Result<()> {
        self.display = Some(*display);
        self.place()
    }

    /// The arrows, which else change the demo.
    fn wants_keys(&self) -> bool {
        self.hud.open_menu_id().is_some()
    }

    fn on_key_pressed(&mut self, key: KeyCode) -> Result<()> {
        if !self.hud.key_pressed(key)? {
            match key {
                KeyCode::F10 if !self.hud.close_menu()? => {
                    self.hud.open_bar_menu(self.bar)?;
                }
                KeyCode::Space => {
                    self.event("Shortcut: Space".into());
                    self.act(PLAY);
                }
                KeyCode::KeyR => {
                    self.event("Shortcut: R".into());
                    self.act(REPEAT);
                }
                _ => {}
            }
        }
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

    fn on_mouse_wheel(&mut self, delta_x: f32, delta_y: f32, x: f32, y: f32) -> Result<()> {
        self.hud.mouse_wheel(delta_x, delta_y, x, y)?;
        self.act_on_events()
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
            (MouseButton::Right, true) => {
                let scale = self.hud.scale();
                self.open_popup(PopupPlace::At(x / scale, y / scale))?;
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
