use anyhow::{anyhow, Result};
use winit::event::MouseButton;

use feather::assetsprovider::AssetsProvider;
use feather::featherapp::{NextFrame, PointerKind};
use feather::math::Vec4;
use feather::scene::Scene;
use feather::text::{create_text_material, TextBuilder, TextMethod};
use feather_ui::widget::quad_transform;
use feather_ui::{
    Align, Button, Hud, Label, LayoutContext, LayoutNswe, Rect, ScrollArea, Scrollbar, Slot,
    Spacer, Stack, UiEvent, Visibility, Widget, WidgetBase, WidgetId,
};

use super::testapp::Demo;

/// The UI is laid out as if the window were this many pixels high, like the app's HUD.
const UI_HEIGHT: f32 = 768.0;
/// Room left free for the app's HUD: its buttons on the sides, its panel at the bottom.
const SIDE_ROOM: f32 = 84.0;
const BOTTOM_ROOM: f32 = 104.0;
const GAP: f32 = 10.0;
const TEXT_HEIGHT: f32 = 22.0;
const BUTTON_WIDTH: f32 = 96.0;
const BUTTON_HEIGHT: f32 = 44.0;
const SCROLLBAR_WIDTH: f32 = 16.0;
/// The form at the right.
const FORM_WIDTH: f32 = 300.0;

const CARD_COUNT: usize = 24;
/// Of different lengths, so that the cards have different widths.
const TITLES: &[&str] = &[
    "Waltz",
    "Autumn River",
    "Blues in a Quiet Harbour",
    "Lantern",
    "Winding Paper March",
    "Reel",
    "Silver Morning",
];

/// A panel's background is under what it holds (at 0).
const BACKGROUND_Z: f32 = -0.05;

/// What the buttons at the top do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    /// Another card at the end.
    Add,
    /// The last card goes, out of the hud too.
    Remove,
    /// Every third card is gone, or back.
    Hide,
}

const BUTTONS: [(Action, &str); 3] = [
    (Action::Add, "Add"),
    (Action::Remove, "Remove"),
    (Action::Hide, "Hide"),
];

struct Card {
    panel: WidgetId<Panel>,
    content: WidgetId<Stack>,
    title: WidgetId<Label>,
    button: WidgetId<Button>,
}

/// Stacks (`feather_ui::Stack`) in each other: a column of a row of buttons, a row of three parts
/// that share its width as 1 : 2 : 3, and below them cards that wrap beside a form.
///
/// Resizing the window wraps the cards again, in an area that scrolls as far as they go. A card is
/// as large as what it holds; its button puts it first.
pub struct StacksDemo {
    hud: Hud,
    look: Look,
    buttons: Vec<(WidgetId<Button>, Action)>,
    message: WidgetId<Label>,
    #[cfg(test)]
    parts: [WidgetId<Panel>; 3],
    /// The wrapping row.
    wrap: WidgetId<Stack>,
    /// In the order they were added.
    cards: Vec<Card>,
    added: usize,
    hiding: bool,
}

/// What the widgets are made with.
struct Look {
    card: usize,
    button: [usize; 3],
    text: usize,
    builder: TextBuilder,
}

impl Look {
    fn button(&self, text: &str) -> Button {
        let [normal, hover, pressed] = self.button;
        Button::new()
            .material(normal)
            .hover_material(hover)
            .pressed_material(pressed)
            .label(self.label(text))
            .with_size(BUTTON_WIDTH, BUTTON_HEIGHT)
    }

    /// A text halfway up its row.
    fn label(&self, text: &str) -> Label {
        Label::new(self.builder.clone(), self.text, text).with_align(Align::Start, Align::Center)
    }
}

impl StacksDemo {
    pub fn new(assets: &dyn AssetsProvider) -> Result<Self> {
        let mut scene = Scene::load(assets, "demo_034_stacks_scene.json")?;
        let find = |what: &str, handle: Option<usize>| {
            handle.ok_or_else(|| anyhow!("the scene has no {what}"))
        };
        let font = find("atlas `Font`", scene.find_atlas("Font"))?;
        let text_shader = find("shader `Text`", scene.find_shader("Text"))?;
        let text = create_text_material(&mut scene, Some("Text".into()), text_shader, font)?;
        let uniforms = scene.get_material_mut(text).unwrap().uniforms_mut();
        uniforms.set("color", Vec4::new(0.86, 0.9, 0.98, 1.0));
        let material = |name: &str| find(&format!("material `{name}`"), scene.find_material(name));
        let look = Look {
            card: material("Card")?,
            button: [
                material("Button")?,
                material("Button hover")?,
                material("Button pressed")?,
            ],
            text,
            builder: TextBuilder::new(font)
                .height(TEXT_HEIGHT)
                .method(TextMethod::NodePerGlyph),
        };
        let part_materials = [
            material("Part 1")?,
            material("Part 2")?,
            material("Part 3")?,
        ];
        let bar = Scrollbar::vertical()
            .track_material(material("Track")?)
            .track_hover_material(material("Track hover")?)
            .knob_material(material("Knob")?)
            .knob_hover_material(material("Knob hover")?)
            .with_size(SCROLLBAR_WIDTH, SCROLLBAR_WIDTH);

        let mut hud = Hud::new(scene)?;

        // The buttons; the message takes what they leave.
        let message = hud.add(look.label("Resize the window"))?;
        let mut bar_row = Stack::row().gap(GAP).with_weight(message, 1.0);
        let mut buttons = Vec::new();
        for (action, text) in BUTTONS {
            let button = hud.add(look.button(text))?;
            buttons.push((button, action));
            bar_row.add(button);
        }
        let bar_row = hud.add(bar_row)?;

        // Three parts without a gap between them.
        let mut parts = Vec::new();
        let mut parts_row = Stack::row();
        for (material, text) in part_materials.into_iter().zip(["1", "2", "3"]) {
            let label = look.label(text).with_align(Align::Center, Align::Center);
            let label = hud.add(label.with_margin(6.0))?;
            let part = hud.add(Panel::new(material, label))?;
            parts_row = parts_row.with_weight(part, (parts.len() + 1) as f32);
            parts.push(part);
        }
        let parts_row = hud.add(parts_row)?;

        // The cards, and a form at the right, as the app's HUD covers the left corner.
        let wrap = hud.add(Stack::wrapping_row().gap(GAP))?;
        let area = hud.add(ScrollArea::vertical(wrap).vertical_bar(bar))?;
        let form = Self::form(&mut hud, &look)?;
        let lower = Stack::row().gap(GAP).with_weight(area, 1.0).with(form);
        let lower = hud.add(lower)?;

        let all = Stack::column()
            .gap(GAP)
            .with(bar_row)
            .with(parts_row)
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
            look,
            buttons,
            message,
            #[cfg(test)]
            parts: [parts[0], parts[1], parts[2]],
            wrap,
            cards: Vec::new(),
            added: 0,
            hiding: false,
        };
        for _ in 0..CARD_COUNT {
            demo.add_card()?;
        }
        demo.hud.update()?;
        Ok(demo)
    }

    /// A column of rows: a text beside a field twice as wide, and two buttons of the same width.
    fn form(hud: &mut Hud, look: &Look) -> Result<WidgetId<Panel>> {
        let mut column = Stack::column().gap(GAP).with_margin(GAP);
        for (name, value) in [("Title", "Waltz"), ("Artist", "Unknown"), ("Tempo", "96")] {
            let name = hud.add(look.label(name))?;
            let value = hud.add(look.button(value))?;
            let row = Stack::row().gap(GAP);
            let row = row.with_weight(name, 1.0).with_weight(value, 2.0);
            column.add(hud.add(row)?);
        }
        // What is left between the fields and the buttons; the form is as wide as this.
        let between = hud.add(Spacer::new().with_size(FORM_WIDTH, 0.0))?;
        column = column.with_weight(between, 1.0);
        let cancel = hud.add(look.button("Cancel"))?;
        let save = hud.add(look.button("Save"))?;
        let row = Stack::row().gap(GAP);
        column.add(hud.add(row.with_weight(cancel, 1.0).with_weight(save, 1.0))?);
        let column = hud.add(column)?;
        hud.add(Panel::new(look.card, column))
    }

    fn add_card(&mut self) -> Result<()> {
        let title = TITLES[self.added % TITLES.len()];
        self.added += 1;
        let title = format!("{} {title}", self.added);
        let title = self.hud.add(self.look.label(&title))?;
        let button = self.hud.add(self.look.button("First"))?;
        let content = Stack::column().gap(GAP).with(title).with(button);
        let content = self.hud.add(content.with_margin(GAP))?;
        let panel = self.hud.add(Panel::new(self.look.card, content))?;
        self.hud.get_mut(self.wrap).unwrap().add(panel);
        self.cards.push(Card {
            panel,
            content,
            title,
            button,
        });
        self.show_hidden();
        Ok(())
    }

    /// Hides every third card, or none.
    fn show_hidden(&mut self) {
        for (i, card) in self.cards.iter().enumerate() {
            let visibility = if self.hiding && i % 3 == 2 {
                Visibility::Gone
            } else {
                Visibility::Automatic
            };
            let panel = self.hud.get_mut(card.panel).unwrap();
            panel.base_mut().set_visibility(visibility);
        }
    }

    /// Does what was clicked.
    fn show(&mut self) -> Result<()> {
        for event in self.hud.take_events() {
            let UiEvent::Clicked { widget } = event else {
                continue;
            };
            let message = if let Some(&(_, action)) = self.buttons.iter().find(|b| b.0 == widget) {
                self.act(action)?
            } else if let Some(card) = self.cards.iter().find(|c| c.button == widget) {
                let wrap = self.hud.get_mut(self.wrap).unwrap();
                wrap.move_to(card.panel, 0);
                format!("{} first", self.hud.get(card.title).unwrap().text())
            } else {
                continue;
            };
            self.hud.get_mut(self.message).unwrap().set_text(message);
        }
        self.hud.update()
    }

    fn act(&mut self, action: Action) -> Result<String> {
        match action {
            Action::Add => self.add_card()?,
            Action::Remove => {
                if let Some(card) = self.cards.pop() {
                    self.hud.get_mut(self.wrap).unwrap().remove(card.panel);
                    self.hud.remove(card.panel)?;
                    self.hud.remove(card.content)?;
                    self.hud.remove(card.title)?;
                    self.hud.remove(card.button)?;
                }
            }
            Action::Hide => {
                self.hiding = !self.hiding;
                self.show_hidden();
                let button = self.buttons.iter().find(|b| b.1 == action).unwrap().0;
                let label = self.hud.get_mut(button).unwrap().get_label_mut().unwrap();
                label.set_text(if self.hiding { "Show" } else { "Hide" });
            }
        }
        Ok(format!("{} cards", self.cards.len()))
    }

    #[cfg(test)]
    pub fn hud(&mut self) -> &mut Hud {
        &mut self.hud
    }

    #[cfg(test)]
    pub fn cards(&self) -> WidgetId<Stack> {
        self.wrap
    }

    #[cfg(test)]
    pub fn parts(&self) -> [WidgetId<Panel>; 3] {
        self.parts
    }

    #[cfg(test)]
    pub fn button(&self, action: Action) -> WidgetId<Button> {
        self.buttons.iter().find(|b| b.1 == action).unwrap().0
    }

    /// The cards that take space and their buttons, in the order they stand.
    #[cfg(test)]
    pub fn shown_cards(&self) -> Vec<(WidgetId, WidgetId<Button>)> {
        let held = self.hud.get(self.wrap).unwrap().children();
        let shown = |&id: &WidgetId| self.hud.widget(id).unwrap().takes_space();
        let card = |id: WidgetId| {
            let card = self.cards.iter().find(|c| c.panel == id).unwrap();
            (id, card.button)
        };
        held.into_iter().filter(shown).map(card).collect()
    }
}

impl Demo for StacksDemo {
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

/// A background under one widget, as large as it with its margin.
pub struct Panel {
    base: WidgetBase,
    background: usize,
    node: Option<usize>,
    content: WidgetId,
}

impl Panel {
    fn new(background: usize, content: impl Into<WidgetId>) -> Self {
        Self {
            base: WidgetBase::new(),
            background,
            node: None,
            content: content.into(),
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
        vec![self.content]
    }

    fn measure(&mut self, cx: &mut LayoutContext) -> Result<()> {
        if let Some(content) = cx.widget(self.content) {
            let (width, height) = (content.base().outer_width(), content.base().outer_height());
            self.base.set_size(width, height);
        }
        Ok(())
    }

    fn height_at(&self, width: f32, cx: &LayoutContext) -> f32 {
        cx.outer_height_at(self.content, width)
    }

    fn arrange(&mut self, cx: &mut LayoutContext) -> Result<Vec<(WidgetId, Rect)>> {
        let rect = self.base.rect();
        let node = match self.node {
            Some(node) => node,
            None => *self.node.insert(cx.create_quad(Some(self.background))?),
        };
        let all = Rect::from_size(0.0, 0.0, rect.width(), rect.height());
        cx.set_transform(node, quad_transform(all, BACKGROUND_Z))?;
        Ok(vec![(self.content, rect)])
    }
}
