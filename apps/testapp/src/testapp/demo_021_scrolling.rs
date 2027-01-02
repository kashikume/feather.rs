use anyhow::{anyhow, Result};
use winit::event::MouseButton;

use feather::assetsprovider::AssetsProvider;
use feather::featherapp::{NextFrame, PointerKind};
use feather::math::Vec4;
use feather::scene::Scene;
use feather::text::{create_text_material, Text, TextBuilder, TextMethod};
use feather_ui::widget::{position_transform, quad_transform};
use feather_ui::{
    Align, Button, Hud, Label, LayoutContext, LayoutNswe, Rect, ScrollArea, Scrollbar, Slot,
    Spacer, UiEvent, Widget, WidgetBase, WidgetId,
};

use super::testapp::Demo;

/// The UI is laid out as if the window were this many pixels high, like the app's HUD.
const UI_HEIGHT: f32 = 768.0;
/// Room left free for the app's HUD: its buttons on the sides, its panel at the bottom.
const SIDE_ROOM: f32 = 84.0;
const BOTTOM_ROOM: f32 = 104.0;
const TITLE_HEIGHT: f32 = 32.0;
const MARGIN: f32 = 16.0;
const LINE_HEIGHT: f32 = 22.0;
/// Space between the list's edges and its text.
const PADDING: f32 = 10.0;
const SCROLLBAR_WIDTH: f32 = 16.0;
/// How far a line of mouse wheel scrolls the list.
const WHEEL_LINES: f32 = 3.0;
const LINE_COUNT: usize = 80;
/// Every third line, from the first, has a button marking it, left of its text.
const MARK_EVERY: usize = 3;
const MARK_WIDTH: f32 = 52.0;
const MARK_ROOM: f32 = MARK_WIDTH + 10.0;
/// The list's background is under the buttons (at 0), its text over it.
const BACKGROUND_Z: f32 = -0.1;
const TEXT_Z: f32 = 0.1;
const LINE_COLOR: [f32; 4] = [0.82, 0.86, 0.95, 1.0];
const MARKED_COLOR: [f32; 4] = [1.0, 0.72, 0.2, 1.0];

const PHRASES: &[&str] = &[
    "The quick brown fox jumps over the lazy dog.",
    "Scrollbars show which part of the list is in view.",
    "Drag the knob, click the track, or turn the wheel.",
    "Lines and letters are cut at the edges of the view.",
    "Pack my box with five dozen liquor jugs.",
    "Sphinx of black quartz, judge my vow.",
];

/// A long list of text lines in a view with a vertical and a horizontal scrollbar, made with
/// `feather_ui` in a scene of its own (`demo_021_scrolling_scene.json`).
///
/// The view is a `ScrollArea`, which scrolls the list both ways: turn the wheel over it, drag a
/// knob, click a track to move by a page, or drag the list with a finger. The scrollbars follow the
/// window's size and hide when everything fits. The app's HUD is drawn over the demo and takes the
/// mouse first, so the demo leaves room for it (`Spacer`s) and gets the rest.
///
/// The area cuts the list (`ListView`) at its edges, in the middle of a letter too. Every third
/// line has a button, `Mark`, that colours the line; it scrolls with the list and can be clicked
/// only where it is seen.
pub struct ScrollingDemo {
    hud: Hud,
    list: WidgetId<ListView>,
    /// Only the tests look at it.
    #[cfg(test)]
    area: WidgetId<ScrollArea>,
    marks: Vec<WidgetId<Button>>,
}

impl ScrollingDemo {
    pub fn new(assets: &dyn AssetsProvider) -> Result<Self> {
        let mut scene = Scene::load(assets, "demo_021_scrolling_scene.json")?;
        let find = |what: &str, handle: Option<usize>| {
            handle.ok_or_else(|| anyhow!("the scene has no {what}"))
        };
        let font = find("atlas `Font`", scene.find_atlas("Font"))?;
        let text_shader = find("shader `Text`", scene.find_shader("Text"))?;
        let material = |name: &str| find(&format!("material `{name}`"), scene.find_material(name));
        let background = material("List")?;
        let (track, track_hover) = (material("Track")?, material("Track hover")?);
        let (knob, knob_hover) = (material("Knob")?, material("Knob hover")?);
        let mut text_material = |name: &str, color: [f32; 4]| -> Result<usize> {
            let material = create_text_material(&mut scene, Some(name.into()), text_shader, font)?;
            let uniforms = scene.get_material_mut(material).unwrap().uniforms_mut();
            uniforms.set("color", Vec4::from(color));
            Ok(material)
        };
        let title_material = text_material("Title text", [1.0, 1.0, 1.0, 1.0])?;
        let line_material = text_material("Line text", LINE_COLOR)?;

        let title = Label::new(
            TextBuilder::new(font).height(TITLE_HEIGHT),
            title_material,
            "Scrolling list",
        )
        .with_align(Align::Start, Align::Start)
        .with_margin(MARGIN);
        let lines_builder = TextBuilder::new(font)
            .height(LINE_HEIGHT)
            .method(TextMethod::NodePerGlyph);
        let scrollbar = |bar: Scrollbar| {
            bar.track_material(track)
                .track_hover_material(track_hover)
                .knob_material(knob)
                .knob_hover_material(knob_hover)
                .with_size(SCROLLBAR_WIDTH, SCROLLBAR_WIDTH)
        };

        let mut hud = Hud::new(scene)?;
        let title = hud.add(title)?;
        let mark = || {
            let label = Label::new(lines_builder.clone().height(15.0), line_material, "Mark");
            Button::new()
                .material(knob)
                .hover_material(knob_hover)
                .pressed_material(track_hover)
                .label(label)
                .with_margin(1.0)
        };
        let marks = (0..LINE_COUNT)
            .step_by(MARK_EVERY)
            .map(|_| hud.add(mark()))
            .collect::<Result<Vec<_>>>()?;
        let list = ListView::new(
            list_lines(),
            marks.clone(),
            lines_builder,
            line_material,
            background,
        );
        let list = hud.add(list)?;
        let area = ScrollArea::both(list)
            .vertical_bar(scrollbar(Scrollbar::vertical()))
            .horizontal_bar(scrollbar(Scrollbar::horizontal()))
            .wheel_step(WHEEL_LINES * LINE_HEIGHT)
            .with_margin(MARGIN);
        let area = hud.add(area)?;
        let room = |width, height| Spacer::new().with_size(width, height);
        let west = hud.add(room(SIDE_ROOM, 0.0))?;
        let east = hud.add(room(SIDE_ROOM, 0.0))?;
        let south = hud.add(room(0.0, BOTTOM_ROOM))?;
        let root = LayoutNswe::new()
            .with(Slot::North, title)
            .with(Slot::West, west)
            .with(Slot::East, east)
            .with(Slot::South, south)
            .with(Slot::Center, area);
        let root = hud.add(root)?;
        hud.set_root(Some(root.into()));
        hud.set_window_size(1024, 768);

        let mut demo = Self {
            hud,
            list,
            #[cfg(test)]
            area,
            marks,
        };
        demo.hud.update()?;
        Ok(demo)
    }

    /// Marks line `line`, or takes its mark away.
    fn toggle_mark(&mut self, line: usize) {
        let list = self.hud.get_mut(self.list).unwrap();
        let marked = !list.marked[line];
        list.marked[line] = marked;
        let node = list.texts[line].get_node();
        let color = if marked { MARKED_COLOR } else { LINE_COLOR };
        let node = self.hud.scene_mut().get_node_mut(node).unwrap();
        node.uniforms_mut().set("color", Vec4::from(color));
    }

    #[cfg(test)]
    pub fn hud(&mut self) -> &mut Hud {
        &mut self.hud
    }

    #[cfg(test)]
    pub fn parts(&self) -> (WidgetId<ListView>, WidgetId<ScrollArea>) {
        (self.list, self.area)
    }

    #[cfg(test)]
    pub fn marks(&self) -> &[WidgetId<Button>] {
        &self.marks
    }
}

/// The demo's lines: numbered, cycling through `PHRASES`, with one much longer line to scroll
/// sideways.
fn list_lines() -> Vec<String> {
    (0..LINE_COUNT)
        .map(|i| {
            let phrase = PHRASES[i % PHRASES.len()];
            if i == 7 {
                format!("{:>3}  {}", i + 1, PHRASES.join(" "))
            } else {
                format!("{:>3}  {phrase}", i + 1)
            }
        })
        .collect()
}

impl Demo for ScrollingDemo {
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
        for event in self.hud.take_events() {
            if let UiEvent::Clicked { widget } = event {
                if let Some(i) = self.marks.iter().position(|&m| m == widget) {
                    self.toggle_mark(i * MARK_EVERY);
                }
            }
        }
        Ok(())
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

/// A list of text lines on a background, as large as its lines, with buttons before some of them.
pub struct ListView {
    base: WidgetBase,
    lines: Vec<String>,
    marks: Vec<WidgetId<Button>>,
    /// Which lines are marked.
    marked: Vec<bool>,
    builder: TextBuilder,
    material: usize,
    background_material: usize,
    texts: Vec<Text>,
    background: Option<usize>,
}

impl ListView {
    fn new(
        lines: Vec<String>,
        marks: Vec<WidgetId<Button>>,
        builder: TextBuilder,
        material: usize,
        background_material: usize,
    ) -> Self {
        Self {
            base: WidgetBase::new(),
            marked: vec![false; lines.len()],
            lines,
            marks,
            builder,
            material,
            background_material,
            texts: Vec::new(),
            background: None,
        }
    }

    #[cfg(test)]
    pub fn is_marked(&self, line: usize) -> bool {
        self.marked[line]
    }

    /// The text of each line.
    #[cfg(test)]
    pub fn texts(&self) -> &[Text] {
        &self.texts
    }
}

impl Widget for ListView {
    fn base(&self) -> &WidgetBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut WidgetBase {
        &mut self.base
    }

    fn children(&self) -> Vec<WidgetId> {
        self.marks.iter().map(|m| m.untyped()).collect()
    }

    /// Builds the lines' texts the first time.
    fn measure(&mut self, cx: &mut LayoutContext) -> Result<()> {
        if self.texts.len() == self.lines.len() {
            return Ok(());
        }
        let anchor = cx.anchor();
        let mut width: f32 = 0.0;
        for line in &self.lines {
            let text = Text::create(
                cx.scene(),
                anchor,
                None,
                self.material,
                self.builder.clone(),
                line,
            )?;
            width = width.max(text.get_size().width);
            self.texts.push(text);
        }
        self.base.set_size(
            MARK_ROOM + width + 2.0 * PADDING,
            self.lines.len() as f32 * LINE_HEIGHT + 2.0 * PADDING,
        );
        Ok(())
    }

    fn arrange(&mut self, cx: &mut LayoutContext) -> Result<Vec<(WidgetId, Rect)>> {
        let background = match self.background {
            Some(node) => node,
            None => *self
                .background
                .insert(cx.create_quad(Some(self.background_material))?),
        };
        let rect = self.base.rect();
        let (width, height) = (rect.width(), rect.height());
        cx.set_transform(
            background,
            quad_transform(Rect::from_size(0.0, 0.0, width, height), BACKGROUND_Z),
        )?;

        for (i, text) in self.texts.iter().enumerate() {
            let y = PADDING + i as f32 * LINE_HEIGHT;
            let transform = position_transform(PADDING + MARK_ROOM, y, TEXT_Z);
            cx.set_transform(text.get_node(), transform)?;
        }
        let mark = |(i, &id): (usize, &WidgetId<Button>)| {
            let (x, y) = (PADDING, PADDING + (i * MARK_EVERY) as f32 * LINE_HEIGHT);
            let space = Rect::from_size(rect.left + x, rect.top + y, MARK_WIDTH, LINE_HEIGHT);
            (id.untyped(), space)
        };
        Ok(self.marks.iter().enumerate().map(mark).collect())
    }
}
