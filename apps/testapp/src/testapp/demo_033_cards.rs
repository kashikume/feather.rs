use anyhow::{anyhow, Result};
use winit::event::MouseButton;
use winit::keyboard::KeyCode;

use feather::assetsprovider::AssetsProvider;
use feather::featherapp::{NextFrame, PointerKind};
use feather::math::Vec4;
use feather::scene::Scene;
use feather::text::{create_text_material, TextBuilder, TextMethod};
use feather_ui::widget::quad_transform;
use feather_ui::{
    Align, Button, ButtonLook, DragScroll, Hud, Label, LayoutContext, LayoutNswe, Rect, ScrollArea,
    ScrollGrid, Scrollbar, Slot, Spacer, Stack, UiEvent, Widget, WidgetBase, WidgetId,
};

use super::testapp::Demo;

/// The UI is laid out as if the window were this many pixels high, like the app's HUD.
const UI_HEIGHT: f32 = 768.0;
/// Room left free for the app's HUD: its buttons on the sides, its panel at the bottom.
const SIDE_ROOM: f32 = 84.0;
const BOTTOM_ROOM: f32 = 104.0;
const MARGIN: f32 = 12.0;
const TEXT_HEIGHT: f32 = 22.0;
const SCROLLBAR_WIDTH: f32 = 16.0;

const CARD_COUNT: usize = 1000;
/// The least width of a card; they share what is left in the row.
const CARD_WIDTH: f32 = 220.0;
const CARD_HEIGHT: f32 = 96.0;
const CARD_GAP: f32 = 10.0;

/// The small area: what it shows of a board of `TILES` × `TILES` buttons.
const SMALL_SIZE: f32 = 240.0;
const TILES: usize = 8;
const TILE: f32 = 80.0;
const BUTTON_HEIGHT: f32 = 48.0;

/// A panel's background is under what it holds (at 0).
const BACKGROUND_Z: f32 = -0.05;

const WORDS: &[&str] = &[
    "Autumn", "River", "Morning", "Silver", "Winding", "Quiet", "Harbour", "Lantern", "Meadow",
    "Northern", "Paper",
];
const KINDS: &[&str] = &["Waltz", "Blues", "Song", "March", "Study", "Ballad", "Reel"];

/// What the buttons at the right do.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Action {
    /// A new card at the top of the list. The cards in view stay where they are.
    Add,
    /// The first card in view goes.
    Remove,
    /// Scrolls card 500 into view.
    Show,
    /// Lets the mouse drag the content too, or not.
    MouseDrag,
}

const BUTTONS: [(Action, &str); 4] = [
    (Action::Add, "Add on top"),
    (Action::Remove, "Remove first"),
    (Action::Show, "Go to 500"),
    (Action::MouseDrag, "Mouse drag"),
];

/// What a card is about.
struct Song {
    title: String,
    marked: bool,
}

/// The widgets of a card, used for one song after another.
struct Card {
    panel: WidgetId<Panel>,
    title: WidgetId<Label>,
    button: WidgetId<Button>,
}

/// A thousand cards, several in a row, in a list that makes widgets only for those in view
/// (`ScrollGrid`), and a small board of buttons that scrolls both ways (`ScrollArea`).
///
/// Drag them with a finger and let go, turn the wheel over them, or use the scrollbars. A tap on
/// a card's button marks the card; a finger that moves on from there scrolls.
///
/// With the keyboard: Tab goes to the cards, the arrows from card to card, and Enter marks one.
pub struct CardsDemo {
    hud: Hud,
    grid: WidgetId<ScrollGrid>,
    small: WidgetId<ScrollArea>,
    buttons: Vec<(WidgetId<Button>, Action)>,
    tiles: Vec<WidgetId<Button>>,
    status: WidgetId<Label>,
    /// What the last click did, for the status.
    last: String,
    songs: Vec<Song>,
    added: usize,
    cards: Vec<Card>,
    look: Look,
    mouse_drag: bool,
}

/// What cards are made with.
struct Look {
    card: usize,
    card_marked: usize,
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
            .color_for(ButtonLook::On, Vec4::new(1.0, 0.62, 0.16, 1.0))
            .label(self.label(text))
    }

    fn label(&self, text: &str) -> Label {
        Label::new(self.builder.clone(), self.text, text)
    }
}

impl CardsDemo {
    pub fn new(assets: &dyn AssetsProvider) -> Result<Self> {
        Self::with_cards(assets, CARD_COUNT)
    }

    pub fn with_cards(assets: &dyn AssetsProvider, count: usize) -> Result<Self> {
        let mut scene = Scene::load(assets, "demo_033_cards_scene.json")?;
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
            card_marked: material("Card marked")?,
            button: [
                material("Button")?,
                material("Button hover")?,
                material("Button pressed")?,
            ],
            text,
            // A card's texts change when it is used for another song.
            builder: TextBuilder::new(font)
                .height(TEXT_HEIGHT)
                .method(TextMethod::NodePerGlyph),
        };
        let (track, track_hover) = (material("Track")?, material("Track hover")?);
        let (knob, knob_hover) = (material("Knob")?, material("Knob hover")?);
        let bar = |bar: Scrollbar| {
            let mut bar = bar
                .track_material(track)
                .track_hover_material(track_hover)
                .knob_material(knob)
                .knob_hover_material(knob_hover)
                .with_size(SCROLLBAR_WIDTH, SCROLLBAR_WIDTH);
            bar.set_min_knob_size(40.0);
            bar
        };

        let focus = material("Focus")?;

        let mut hud = Hud::new(scene)?;
        hud.set_focus_ring(focus, 3.0)?;
        let grid = ScrollGrid::new(count, CARD_WIDTH, CARD_HEIGHT)
            .gap(CARD_GAP)
            .vertical_bar(bar(Scrollbar::vertical()))
            .wheel_step(CARD_HEIGHT + CARD_GAP)
            .with_margin(MARGIN);
        let grid = hud.add(grid)?;

        let mut tiles = Vec::new();
        for i in 0..TILES * TILES {
            let (row, column) = (i / TILES, i % TILES);
            let text = format!("{}{}", (b'A' + row as u8) as char, column + 1);
            tiles.push(hud.add(look.button(&text).with_margin(3.0))?);
        }
        let board = Panel::new(look.card, |_, _| {
            let tile = |i: usize| {
                let (row, column) = (i / TILES, i % TILES);
                Rect::from_size(column as f32 * TILE, row as f32 * TILE, TILE, TILE)
            };
            (0..TILES * TILES).map(tile).collect()
        });
        let board = board.holding(tiles.iter().map(|t| t.untyped()).collect());
        let size = TILES as f32 * TILE;
        let board = hud.add(board.with_size(size, size))?;
        let small = ScrollArea::both(board)
            .vertical_bar(bar(Scrollbar::vertical()))
            .horizontal_bar(bar(Scrollbar::horizontal()));
        let small = hud.add(small.with_size(SMALL_SIZE, SMALL_SIZE))?;

        let mut buttons = Vec::new();
        // At the right, as the app's HUD covers the left corner.
        let mut side = Stack::column().gap(8.0).with(small).with_margin(MARGIN);
        for (action, text) in BUTTONS {
            let button = hud.add(look.button(text).with_size(0.0, BUTTON_HEIGHT))?;
            buttons.push((button, action));
            side.add(button);
        }
        let side = hud.add(side)?;

        let status = look.label("").with_align(Align::Start, Align::Start);
        let status = hud.add(status.with_margin(MARGIN))?;
        let middle = LayoutNswe::new()
            .with(Slot::East, side)
            .with(Slot::Center, grid);
        let middle = hud.add(middle)?;
        let west = hud.add(Spacer::new().with_size(SIDE_ROOM, 0.0))?;
        let east = hud.add(Spacer::new().with_size(SIDE_ROOM, 0.0))?;
        let south = hud.add(Spacer::new().with_size(0.0, BOTTOM_ROOM))?;
        let root = LayoutNswe::new()
            .with(Slot::North, status)
            .with(Slot::West, west)
            .with(Slot::East, east)
            .with(Slot::South, south)
            .with(Slot::Center, middle);
        let root = hud.add(root)?;
        hud.set_root(Some(root.into()));
        hud.set_window_size(1024, 768);

        let song = |i: usize| Song {
            title: format!(
                "{} {} {}",
                i + 1,
                WORDS[i % WORDS.len()],
                KINDS[i % KINDS.len()]
            ),
            marked: false,
        };
        let mut demo = Self {
            hud,
            grid,
            small,
            buttons,
            tiles,
            status,
            last: String::new(),
            songs: (0..count).map(song).collect(),
            added: 0,
            cards: Vec::new(),
            look,
            mouse_drag: false,
        };
        demo.show()?;
        Ok(demo)
    }

    /// Does what was clicked, gives the cards that came into view their widgets, and tells what is
    /// in view.
    fn show(&mut self) -> Result<()> {
        self.hud.update()?;
        for event in self.hud.take_events() {
            match event {
                UiEvent::Clicked { widget } => self.clicked(widget),
                UiEvent::ItemActivated { item, .. } => self.mark(item),
                _ => {}
            }
        }
        self.fill()?;

        let in_view = self.hud.get(self.grid).unwrap().items_in_view();
        let status = format!(
            "Cards {} to {} of {}. {}",
            in_view.start + 1,
            in_view.end,
            self.songs.len(),
            self.last
        );
        // Changing a widget lays all of them out again.
        if self.hud.get(self.status).unwrap().text() != status {
            self.hud.get_mut(self.status).unwrap().set_text(status);
            self.hud.update()?;
        }
        Ok(())
    }

    fn clicked(&mut self, widget: WidgetId) {
        if let Some(item) = self.hud.item_of(self.grid, widget) {
            self.mark(item);
        } else if let Some(tile) = self.tiles.iter().position(|&t| t == widget) {
            let (row, column) = (tile / TILES, tile % TILES);
            self.last = format!("Tile {}{}", (b'A' + row as u8) as char, column + 1);
        } else if let Some(&(_, action)) = self.buttons.iter().find(|b| b.0 == widget) {
            self.act(action);
        }
    }

    fn mark(&mut self, item: usize) {
        let song = &mut self.songs[item];
        song.marked = !song.marked;
        let what = if song.marked { "Marked" } else { "Unmarked" };
        self.last = format!("{what} {}", song.title);
        self.hud.get_mut(self.grid).unwrap().refresh_item(item);
    }

    fn act(&mut self, action: Action) {
        let grid = self.hud.get_mut(self.grid).unwrap();
        match action {
            Action::Add => {
                self.added += 1;
                let title = format!("New card {}", self.added);
                self.last = format!("Added {title}");
                let marked = false;
                self.songs.insert(0, Song { title, marked });
                grid.insert_items(0, 1);
            }
            Action::Remove => {
                let first = grid.items_in_view().start;
                if first < self.songs.len() {
                    grid.remove_items(first..first + 1);
                    self.last = format!("Removed {}", self.songs.remove(first).title);
                }
            }
            Action::Show => grid.show_item(499),
            Action::MouseDrag => {
                self.mouse_drag = !self.mouse_drag;
                let drag = if self.mouse_drag {
                    DragScroll::Always
                } else {
                    DragScroll::Touch
                };
                grid.scroll_mut().set_drag(drag);
                let small = self.hud.get_mut(self.small).unwrap();
                small.scroll_mut().set_drag(drag);
                let button = self.buttons.iter().find(|b| b.1 == action).unwrap().0;
                self.hud.get_mut(button).unwrap().set_on(self.mouse_drag);
            }
        }
    }

    /// Gives the songs in view their cards: new ones, or those of songs out of view.
    fn fill(&mut self) -> Result<()> {
        let (cards, songs, look) = (&mut self.cards, &self.songs, &self.look);
        self.hud.fill(self.grid, |hud, item, used| {
            let song = &songs[item];
            let card = match used.and_then(|w| cards.iter().find(|c| c.panel == w)) {
                Some(card) => card,
                None => {
                    cards.push(Card::new(hud, look)?);
                    &cards[cards.len() - 1]
                }
            };
            let material = if song.marked {
                look.card_marked
            } else {
                look.card
            };
            hud.get_mut(card.panel).unwrap().background = Some(material);
            hud.get_mut(card.title).unwrap().set_text(&song.title);
            let label = hud.get_mut(card.button).unwrap().get_label_mut().unwrap();
            label.set_text(if song.marked { "Unmark" } else { "Mark" });
            Ok(card.panel.into())
        })
    }

    #[cfg(test)]
    pub fn hud(&mut self) -> &mut Hud {
        &mut self.hud
    }

    #[cfg(test)]
    pub fn parts(&self) -> (WidgetId<ScrollGrid>, WidgetId<ScrollArea>) {
        (self.grid, self.small)
    }

    /// The title and the button of the card for `item`, which has to be in view.
    #[cfg(test)]
    pub fn card(&self, item: usize) -> (String, WidgetId<Button>) {
        let grid = self.hud.get(self.grid).unwrap();
        let panel = grid.widget_of(item).unwrap();
        let card = self.cards.iter().find(|c| c.panel == panel).unwrap();
        let title = self.hud.get(card.title).unwrap().text().to_string();
        (title, card.button)
    }
}

impl Card {
    fn new(hud: &mut Hud, look: &Look) -> Result<Self> {
        let title = hud.add(look.label("").with_align(Align::Start, Align::Start))?;
        let button = hud.add(look.button(""))?;
        let panel = Panel::new(look.card, |width, height| {
            vec![
                Rect::new(12.0, 10.0, width, height),
                Rect::new(width - 102.0, height - 46.0, width - 10.0, height - 10.0),
            ]
        });
        let panel = panel.holding(vec![title.into(), button.into()]);
        let panel = hud.add(panel)?;
        Ok(Self {
            panel,
            title,
            button,
        })
    }
}

impl Demo for CardsDemo {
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

    /// The arrows, while they go from card to card.
    fn wants_keys(&self) -> bool {
        self.hud.focus() == Some(self.grid.into())
    }

    fn on_key_pressed(&mut self, key: KeyCode) -> Result<()> {
        self.hud.key_pressed(key)?;
        Ok(())
    }

    fn on_key_repeated(&mut self, key: KeyCode) -> Result<()> {
        self.hud.key_repeated(key)?;
        Ok(())
    }

    fn on_key_released(&mut self, key: KeyCode) -> Result<()> {
        self.hud.key_released(key)?;
        Ok(())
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

/// Widgets on a background, placed by a function of the panel's width and height.
pub struct Panel {
    base: WidgetBase,
    /// The background's material; `None`: no background.
    background: Option<usize>,
    node: Option<usize>,
    held: Vec<WidgetId>,
    places: fn(f32, f32) -> Vec<Rect>,
}

impl Panel {
    fn new(background: impl Into<Option<usize>>, places: fn(f32, f32) -> Vec<Rect>) -> Self {
        Self {
            base: WidgetBase::new(),
            background: background.into(),
            node: None,
            held: Vec::new(),
            places,
        }
    }

    fn holding(mut self, held: Vec<WidgetId>) -> Self {
        self.held = held;
        self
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
        self.held.clone()
    }

    fn arrange(&mut self, cx: &mut LayoutContext) -> Result<Vec<(WidgetId, Rect)>> {
        let rect = self.base.rect();
        let (width, height) = (rect.width(), rect.height());
        if let Some(material) = self.background {
            let node = match self.node {
                Some(node) => node,
                None => *self.node.insert(cx.create_quad(None)?),
            };
            cx.scene().node_set_material(node, material)?;
            let all = Rect::from_size(0.0, 0.0, width, height);
            cx.set_transform(node, quad_transform(all, BACKGROUND_Z))?;
        }
        let place = |r: Rect| {
            let (left, top) = (rect.left + r.left, rect.top + r.top);
            Rect::from_size(left, top, r.width(), r.height())
        };
        let places = (self.places)(width, height).into_iter().map(place);
        Ok(self.held.iter().copied().zip(places).collect())
    }
}
