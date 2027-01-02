use std::collections::VecDeque;

use anyhow::{anyhow, Result};
use winit::event::MouseButton;
use winit::keyboard::KeyCode;

use feather::assetsprovider::AssetsProvider;
use feather::display::{Display, Insets};
use feather::featherapp::{NextFrame, PointerKind};
use feather::math::Vec4;
use feather::scene::Scene;
use feather::text::{create_text_material, TextBuilder};
use feather::textinput::{ActionKey, TextInput};
use feather_ui::widget::quad_transform;
use feather_ui::{
    Align, Button, ButtonLook, ClosedBy, Hud, Label, LayerId, LayoutContext, PopupPlace, Rect,
    ScrollArea, Scrollbar, Spacer, Stack, TextField, TextFieldLook, UiEvent, Widget, WidgetBase,
    WidgetId,
};

use super::testapp::Demo;

/// The UI is laid out as if the window were this many pixels high, like the app's HUD.
const UI_HEIGHT: f32 = 768.0;
/// Room left free for the app's HUD: its buttons on the sides, its panel at the bottom.
const SIDE_ROOM: f32 = 84.0;
const BOTTOM_ROOM: f32 = 124.0;
const GAP: f32 = 10.0;
const TEXT_HEIGHT: f32 = 26.0;
const DIALOG_WIDTH: f32 = 420.0;
const LIST_WIDTH: f32 = 200.0;
const LIST_ITEMS: usize = 40;
const ITEM_HEIGHT: f32 = 46.0;
const LOG_LINES: usize = 8;
/// A panel's background is under what it holds (at 0).
const BACKGROUND_Z: f32 = -0.05;
const TEXT: Vec4 = Vec4::new(0.86, 0.9, 0.98, 1.0);

/// Where the buttons at the edges want the menu: outside, so that it goes to the other side.
const EDGES: [(&str, fn(WidgetId) -> PopupPlace); 8] = [
    ("Above", PopupPlace::Above),
    ("Above", PopupPlace::Above),
    ("Right", PopupPlace::RightOf),
    ("Left", PopupPlace::LeftOf),
    ("Right", PopupPlace::RightOf),
    ("Left", PopupPlace::LeftOf),
    ("Below", PopupPlace::Below),
    ("Below", PopupPlace::Below),
];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Command {
    /// The menu, beside the button at an edge.
    Menu(usize),
    Submenu,
    List,
    Dialog,
    /// Does nothing but close the menus.
    Item(&'static str),
    Save,
    Discard,
    Cancel,
}

/// Popups and a modal dialog above a UI (`Hud::open_popup`, `Hud::open_dialog`).
///
/// A button at each edge opens a menu on its outer side, where there is no room; a click with the right
/// mouse button opens it there. From the menu open a submenu and a list that is longer than the window. The
/// dialog has a text field and buttons, and stays above the on-screen keyboard; Esc is its "Cancel".
/// What happens is listed in the middle.
///
/// It draws only when something changed.
pub struct PopupsDemo {
    hud: Hud,
    root: WidgetId<Panel>,
    log: WidgetId<Label>,
    events: VecDeque<String>,
    buttons: Vec<(WidgetId<Button>, Command)>,
    menu: WidgetId,
    submenu: WidgetId,
    list: WidgetId,
    dialog: WidgetId,
    field: WidgetId<TextField>,
    dim: usize,
    /// The open ones, by name.
    open: Vec<(LayerId, &'static str)>,
    window: (u32, u32),
    /// What covers the window's edges, and how much of it the on-screen keyboard does, in pixels.
    insets: Insets,
    keyboard: u32,
}

impl PopupsDemo {
    pub fn new(assets: &dyn AssetsProvider) -> Result<Self> {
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
        let (popup, dialog, dim) = (material("Popup")?, material("Dialog")?, material("Dim")?);
        let (track, knob) = (material("Track")?, material("Knob")?);
        let (field, field_on) = (material("Field")?, material("Field on")?);
        let (selection, composing) = (material("Selection")?, material("Composing")?);
        let (cursor, focus) = (material("Cursor")?, material("Focus")?);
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

        let mut edges = Vec::new();
        for (i, (name, _)) in EDGES.iter().enumerate() {
            edges.push(button(&mut hud, name, Command::Menu(i))?);
        }
        let space = |hud: &mut Hud| hud.add(Spacer::new());
        let line = |hud: &mut Hud, held: &[WidgetId]| {
            let mut row = Stack::row();
            for (i, &id) in held.iter().enumerate() {
                if i > 0 {
                    row = row.with_weight(space(hud)?, 1.0);
                }
                row.add(id);
            }
            hud.add(row)
        };
        let any = |i: usize| edges[i].untyped();
        let log = Label::new(builder.clone(), text, "");
        let log = hud.add(log.with_align(Align::Center, Align::Start))?;
        let ask = button(&mut hud, "Dialog", Command::Dialog)?;
        hud.get_mut(ask)
            .unwrap()
            .base_mut()
            .set_align(Align::Center, Align::Start);
        let top = line(&mut hud, &[any(0), any(1), any(2)])?;
        let middle = line(&mut hud, &[any(3), ask.into(), any(4)])?;
        let bottom = line(&mut hud, &[any(5), any(6), any(7)])?;
        let root = Stack::column()
            .gap(GAP)
            .with(top)
            .with_weight(log, 1.0)
            .with(middle)
            .with_weight(space(&mut hud)?, 1.0)
            .with(bottom);
        let root = hud.add(root)?;
        // `place` says where in the window it is.
        let root = hud.add(Panel::new(None, root, 0.0))?;
        hud.set_root(Some(root.into()));

        let mut column = |hud: &mut Hud, rows: &[(&str, Command)]| {
            let mut column = Stack::column().gap(2.0);
            for &(name, command) in rows {
                column.add(button(hud, name, command)?);
            }
            hud.add(column)
        };
        let menu = [
            ("Submenu", Command::Submenu),
            ("Long list", Command::List),
            ("Something", Command::Item("Something")),
        ];
        let menu = column(&mut hud, &menu)?;
        let menu = hud.add(Panel::new(Some(popup), menu, 4.0))?;
        let submenu = [
            ("A dialog", Command::Dialog),
            ("Nothing", Command::Item("Nothing")),
        ];
        let submenu = column(&mut hud, &submenu)?;
        let submenu = hud.add(Panel::new(Some(popup), submenu, 4.0))?;
        let list = column(
            &mut hud,
            &[("An item", Command::Item("An item")); LIST_ITEMS],
        )?;
        let bar = Scrollbar::vertical()
            .track_material(track)
            .knob_material(knob)
            .with_size(16.0, 16.0);
        let height = LIST_ITEMS as f32 * ITEM_HEIGHT;
        let list = ScrollArea::vertical(list).vertical_bar(bar);
        let list = hud.add(list.with_size(LIST_WIDTH, height))?;
        let list = hud.add(Panel::new(Some(popup), list, 4.0))?;

        let question = Label::new(builder.clone(), text, "Save changes? The song's title:");
        let question = hud.add(question)?;
        let field = TextField::new(builder.clone(), text)
            .material(field)
            .material_for(TextFieldLook::Focused, field_on)
            .selection_material(selection)
            .composing_material(composing)
            .cursor_material(cursor)
            .padding(8.0, 8.0)
            .action(ActionKey::Done);
        let field = hud.add(field)?;
        hud.set_field_text(field, "Autumn River");
        let mut answers = Stack::row().gap(GAP);
        for (name, command) in [
            ("Save", Command::Save),
            ("Discard", Command::Discard),
            ("Cancel", Command::Cancel),
        ] {
            answers = answers.with_weight(button(&mut hud, name, command)?, 1.0);
        }
        let answers = hud.add(answers)?;
        let held = Stack::column()
            .gap(GAP)
            .with(question)
            .with(field)
            .with(answers);
        let held = hud.add(held)?;
        let mut asks = Panel::new(Some(dialog), held, 16.0);
        asks.base.set_width(DIALOG_WIDTH);
        let asks = hud.add(asks)?;

        let mut demo = Self {
            hud,
            root,
            log,
            events: VecDeque::new(),
            buttons,
            menu: menu.into(),
            submenu: submenu.into(),
            list: list.into(),
            dialog: asks.into(),
            field,
            dim,
            open: Vec::new(),
            window: (1024, 768),
            insets: Insets::default(),
            keyboard: 0,
        };
        demo.event("Click a button, or the right mouse button".into());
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
        let [left, top, right, bottom] = [
            self.insets.left,
            self.insets.top,
            self.insets.right,
            self.insets.bottom,
        ]
        .map(|inset| inset as f32 / scale);
        let mut area = Rect::new(
            left + SIDE_ROOM,
            top + GAP,
            width - right - SIDE_ROOM,
            height - (bottom + BOTTOM_ROOM),
        );
        self.hud.get_mut(self.root).unwrap().inside = Some(area);
        // The keyboard covers the app's HUD too.
        area.bottom = area.bottom.min(height - self.keyboard as f32 / scale);
        self.hud.set_layer_area(Some(area));
        self.show()
    }

    fn event(&mut self, event: String) {
        log::info!("Popups: {event}");
        self.events.push_back(event);
        if self.events.len() > LOG_LINES {
            self.events.pop_front();
        }
    }

    /// Puts the events into their label.
    fn show(&mut self) -> Result<()> {
        let events: Vec<&str> = self.events.iter().map(String::as_str).collect();
        let events = events.join("\n");
        if self.hud.get(self.log).unwrap().text() != events {
            self.hud.get_mut(self.log).unwrap().set_text(events);
        }
        self.hud.update()
    }

    fn popup(&mut self, name: &'static str, content: WidgetId, place: PopupPlace) -> Result<()> {
        let layer = self.hud.open_popup(content, place)?;
        self.open.push((layer, name));
        self.event(format!("{name} opened"));
        Ok(())
    }

    pub fn open_menu(&mut self, place: PopupPlace) -> Result<()> {
        self.popup("Menu", self.menu, place)
    }

    fn close(&mut self, name: &str) -> Result<()> {
        match self.open.iter().find(|o| o.1 == name) {
            Some(&(layer, _)) => self.hud.close_layer(layer),
            None => Ok(()),
        }
    }

    fn act(&mut self, command: Command, button: WidgetId) -> Result<()> {
        match command {
            Command::Menu(edge) => self.open_menu(EDGES[edge].1(button))?,
            Command::Submenu => self.popup("Submenu", self.submenu, PopupPlace::RightOf(button))?,
            Command::List => self.popup("List", self.list, PopupPlace::RightOf(button))?,
            Command::Dialog => {
                let layer = self.hud.open_dialog(self.dialog, Some(self.dim))?;
                self.open.push((layer, "Dialog"));
                self.event("Dialog opened".into());
                // "Cancel" is the app's.
                self.hud.set_ask_to_close(layer, true);
                self.hud.set_focus(self.field)?;
                // What it was opened from.
                self.close("Menu")?;
            }
            Command::Item(name) => {
                self.event(format!("{name} chosen"));
                self.close("Menu")?;
            }
            Command::Save => self.answer(true)?,
            Command::Discard | Command::Cancel => self.answer(false)?,
        }
        Ok(())
    }

    fn answer(&mut self, save: bool) -> Result<()> {
        self.close("Dialog")?;
        let text = self.hud.get(self.field).unwrap().text().to_string();
        self.event(if save {
            format!("Saved \"{text}\"")
        } else {
            "Cancelled".into()
        });
        Ok(())
    }

    fn closed(&mut self, event: UiEvent) {
        if let UiEvent::LayerClosed { layer, by } = event {
            let at = self.open.iter().position(|o| o.0 == layer);
            if let Some((_, name)) = at.map(|at| self.open.remove(at)) {
                let by = match by {
                    ClosedBy::User => "the user",
                    ClosedBy::App => "the app",
                };
                self.event(format!("{name} closed by {by}"));
            }
        }
    }

    /// Does what the widgets tell, and shows it.
    fn act_on_events(&mut self) -> Result<()> {
        while self.hud.has_events() {
            for event in self.hud.take_events() {
                match event {
                    UiEvent::Clicked { widget } => {
                        let button = self.buttons.iter().find(|b| b.0 == widget);
                        if let Some(&(_, command)) = button {
                            self.act(command, widget)?;
                        }
                    }
                    UiEvent::Confirmed { .. } => self.answer(true)?,
                    UiEvent::CloseAsked { .. } => self.answer(false)?,
                    event => self.closed(event),
                }
            }
        }
        self.show()
    }
}

#[cfg(test)]
impl PopupsDemo {
    pub fn hud(&mut self) -> &mut Hud {
        &mut self.hud
    }

    pub fn said(&self, what: &str) -> bool {
        self.events.iter().any(|e| e == what)
    }

    /// The buttons at the edges.
    pub fn edges(&self) -> Vec<WidgetId> {
        let is_edge = |b: &&(WidgetId<Button>, Command)| matches!(b.1, Command::Menu(_));
        let edges = self.buttons.iter().filter(is_edge);
        edges.map(|b| b.0.untyped()).collect()
    }

    /// Where the button with a text is that is shown last, in the top layer if it is there.
    pub fn rect_of(&self, text: &str) -> Rect {
        let shown = |b: &&(WidgetId<Button>, Command)| {
            let node = self.hud.node(b.0).unwrap();
            let shown = self.hud.scene().get_node(node).unwrap().is_visible();
            shown && self.hud.get(b.0).unwrap().get_label().unwrap().text() == text
        };
        let button = self.buttons.iter().rfind(shown).expect(text).0;
        self.hud.get(button).unwrap().base().rect()
    }

    pub fn menu_rect(&self) -> Option<Rect> {
        let open = self.open.iter().any(|o| o.1 == "Menu");
        open.then(|| self.hud.widget(self.menu).unwrap().base().rect())
    }

    /// Where the buttons are, which popups stay in too.
    pub fn area(&self) -> Rect {
        self.hud.get(self.root).unwrap().inside.unwrap()
    }
}

impl Demo for PopupsDemo {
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
        self.insets = display.safe_area;
        self.place()
    }

    fn on_keyboard_area_changed(&mut self, height: u32) -> Result<()> {
        self.keyboard = height;
        self.place()
    }

    fn wants_keys(&self) -> bool {
        self.hud.is_dialog_open()
    }

    fn on_key_pressed(&mut self, key: KeyCode) -> Result<()> {
        if !self.hud.key_pressed(key)? {
            self.event(format!("{key:?} is the app's"));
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
            (MouseButton::Right, true) if !self.hud.is_dialog_open() => {
                self.close("Menu")?;
                let scale = self.hud.scale();
                self.open_menu(PopupPlace::At(x / scale, y / scale))?;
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

/// A background around one widget.
pub(super) struct Panel {
    pub(super) base: WidgetBase,
    background: Option<usize>,
    node: Option<usize>,
    held: WidgetId,
    padding: f32,
    /// Where the widget goes, if not all over the panel.
    pub(super) inside: Option<Rect>,
}

impl Panel {
    pub(super) fn new(background: Option<usize>, held: impl Into<WidgetId>, padding: f32) -> Self {
        Self {
            base: WidgetBase::new(),
            background,
            node: None,
            held: held.into(),
            padding,
            inside: None,
        }
    }
}

impl Widget for Panel {
    fn base(&self) -> &WidgetBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut WidgetBase {
        &mut self.base
    }

    fn children(&self) -> Vec<WidgetId> {
        vec![self.held]
    }

    fn measure(&mut self, cx: &mut LayoutContext) -> Result<()> {
        if let Some(held) = cx.widget(self.held) {
            let (width, height) = (held.base().outer_width(), held.base().outer_height());
            let around = 2.0 * self.padding;
            self.base.set_measured_size(width + around, height + around);
        }
        Ok(())
    }

    fn height_at(&self, width: f32, cx: &LayoutContext) -> f32 {
        let around = 2.0 * self.padding;
        cx.outer_height_at(self.held, width - around) + around
    }

    fn arrange(&mut self, cx: &mut LayoutContext) -> Result<Vec<(WidgetId, Rect)>> {
        let rect = self.base.rect();
        if let Some(material) = self.background {
            let node = match self.node {
                Some(node) => node,
                None => *self.node.insert(cx.create_quad(Some(material))?),
            };
            let all = Rect::from_size(0.0, 0.0, rect.width(), rect.height());
            cx.set_transform(node, quad_transform(all, BACKGROUND_Z))?;
        }
        let inside = self.inside.unwrap_or_else(|| rect.shrink(self.padding));
        Ok(vec![(self.held, inside)])
    }
}
