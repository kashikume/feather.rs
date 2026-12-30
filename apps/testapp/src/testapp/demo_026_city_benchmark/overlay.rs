//! What the benchmark draws over the city (its second scene, a `feather_ui::Hud` with the test
//! app HUD's font and materials, `testapp_hud_scene.json`):
//!
//! - at the top, in the middle (clear of the test app's buttons on the sides and its panel in
//!   the corner), a panel with status lines (the load, the switches, the load time, a run's
//!   progress or results) and a graph of the last frames' times;
//! - instead of it, when opened (a long press), a menu of buttons with the same settings as the
//!   keys, for touch screens.

use std::collections::VecDeque;

use anyhow::{anyhow, Result};

use feather::assetsprovider::AssetsProvider;
use feather::math::Vec4;
use feather::scene::Scene;
use feather::text::{create_text_material, TextBuilder};
use feather_ui::widget::quad_transform;
use feather_ui::{
    Align, Button, Hud, Label, LayoutContext, LayoutNswe, Rect, Slot, UiEvent, Visibility, Widget,
    WidgetBase, WidgetId,
};

/// The overlay is laid out as if the window were this many pixels high (as the test app's HUD).
const UI_HEIGHT: f32 = 768.0;
const MARGIN: f32 = 12.0;
const PADDING: f32 = 10.0;
const LINE_HEIGHT: f32 = 15.0;
const LINE_GAP: f32 = 3.0;
/// The status lines the panel has room for.
pub const LINES: usize = 12;
const PANEL_WIDTH: f32 = 520.0;
/// The frame-time graph: one bar per frame, the newest on the right; a bar of `GRAPH_HEIGHT`
/// is `GRAPH_MS` long or longer.
pub const GRAPH_FRAMES: usize = 120;
const GRAPH_HEIGHT: f32 = 60.0;
const GRAPH_MS: f32 = 50.0;
/// Frames up to this long are green, up to the second yellow, longer red.
const GRAPH_GOOD_MS: f32 = 17.0;
const GRAPH_SLOW_MS: f32 = 34.0;
const TEXT_COLOR: [f32; 4] = [0.85, 0.9, 0.95, 1.0];
const GOOD: [f32; 4] = [0.35, 0.85, 0.45, 0.9];
const SLOW: [f32; 4] = [0.95, 0.8, 0.25, 0.9];
const BAD: [f32; 4] = [0.95, 0.3, 0.25, 0.9];
const MENU_BUTTON_WIDTH: f32 = 340.0;
const MENU_BUTTON_HEIGHT: f32 = 44.0;
const MENU_TEXT_HEIGHT: f32 = 22.0;
/// The menu's distance from the window's edges.
const MENU_TOP: f32 = 40.0;

/// The menu's buttons, top to bottom.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuItem {
    Load,
    Shadows,
    Culling,
    Extras,
    Interiors,
    Rooms,
    Lods,
    Msaa,
    Run,
    Close,
}

impl MenuItem {
    pub const ALL: [MenuItem; 10] = [
        MenuItem::Load,
        MenuItem::Shadows,
        MenuItem::Culling,
        MenuItem::Extras,
        MenuItem::Interiors,
        MenuItem::Rooms,
        MenuItem::Lods,
        MenuItem::Msaa,
        MenuItem::Run,
        MenuItem::Close,
    ];
}

pub struct Overlay {
    hud: Hud,
    panel: WidgetId<StatusPanel>,
    menu: WidgetId<LayoutNswe>,
    buttons: Vec<WidgetId<Button>>,
    menu_open: bool,
}

impl Overlay {
    pub fn new(assets: &dyn AssetsProvider) -> Result<Self> {
        let mut scene = Scene::load(assets, "testapp_hud_scene.json")?;
        let find = |what: &str, handle: Option<usize>| {
            handle.ok_or_else(|| anyhow!("the HUD scene has no {what}"))
        };
        let font = find("atlas `Font`", scene.find_atlas("Font"))?;
        let text_shader = find("shader `Text`", scene.find_shader("Text"))?;
        let panel_material = find("material `Panel`", scene.find_material("Panel"))?;
        let hover = find(
            "material `Button hover`",
            scene.find_material("Button hover"),
        )?;
        let pressed = find(
            "material `Button pressed`",
            scene.find_material("Button pressed"),
        )?;
        let text_material =
            create_text_material(&mut scene, Some("Status text".into()), text_shader, font)?;
        scene
            .get_material_mut(text_material)
            .unwrap()
            .uniforms_mut()
            .set("color", Vec4::from(TEXT_COLOR));

        let line_builder = TextBuilder::new(font).height(LINE_HEIGHT);
        let panel = StatusPanel {
            base: WidgetBase::new(),
            lines: (0..LINES)
                .map(|_| Label::new(line_builder.clone(), text_material, ""))
                .collect(),
            frames: VecDeque::new(),
            material: panel_material,
            background: None,
            bars: Vec::new(),
        }
        .with_align(Align::Center, Align::Start)
        .with_margin(MARGIN);

        let mut hud = Hud::new(scene)?;
        let panel = hud.add(panel)?;
        let mut buttons = Vec::new();
        for _ in MenuItem::ALL {
            let label = Label::new(
                TextBuilder::new(font).height(MENU_TEXT_HEIGHT),
                text_material,
                "",
            );
            let button = Button::new()
                .material(panel_material)
                .hover_material(hover)
                .pressed_material(pressed)
                .label(label)
                .with_size(MENU_BUTTON_WIDTH, MENU_BUTTON_HEIGHT)
                .with_align(Align::Center, Align::Start)
                .with_margin(3.0);
            buttons.push(hud.add(button)?);
        }
        // A column: each button in the north of a layout whose centre has the next ones.
        let mut column: Option<WidgetId> = None;
        for &button in buttons.iter().rev() {
            let mut layout = LayoutNswe::new().with(Slot::North, button);
            if let Some(below) = column {
                layout = layout.with(Slot::Center, below);
            }
            column = Some(hud.add(layout)?.into());
        }
        // Closed until a long press.
        let mut menu = LayoutNswe::new()
            .with(Slot::Center, column.unwrap())
            .with_margin(MENU_TOP);
        menu.base_mut().set_visibility(Visibility::Gone);
        let menu = hud.add(menu)?;
        let root = LayoutNswe::new()
            .with(Slot::North, panel)
            .with(Slot::Center, menu);
        let root = hud.add(root)?;
        hud.set_root(Some(root.into()));

        Ok(Self {
            hud,
            panel,
            menu,
            buttons,
            menu_open: false,
        })
    }

    pub fn scene(&mut self) -> &mut Scene {
        self.hud.scene_mut()
    }

    pub fn set_window_size(&mut self, width: u32, height: u32) {
        self.hud.set_window_size(width, height);
        if height > 0 {
            self.hud.set_scale(height as f32 / UI_HEIGHT);
        }
    }

    /// Shows `lines` (at most `LINES`) in the panel.
    pub fn set_lines(&mut self, lines: &[String]) {
        let panel = self.hud.get(self.panel).unwrap();
        let same = panel.lines.iter().map(|label| label.text()).eq(lines
            .iter()
            .map(String::as_str)
            .chain(std::iter::repeat(""))
            .take(LINES));
        if same {
            return;
        }
        let panel = self.hud.get_mut(self.panel).unwrap();
        for (k, label) in panel.lines.iter_mut().enumerate() {
            label.set_text(lines.get(k).cloned().unwrap_or_default());
        }
    }

    /// Adds a frame to the graph (seconds).
    pub fn add_frame(&mut self, seconds: f32) {
        let panel = self.hud.get_mut(self.panel).unwrap();
        panel.frames.push_back(seconds * 1000.0);
        while panel.frames.len() > GRAPH_FRAMES {
            panel.frames.pop_front();
        }
    }

    pub fn is_menu_open(&self) -> bool {
        self.menu_open
    }

    pub fn set_menu_open(&mut self, open: bool) {
        if open == self.menu_open {
            return;
        }
        self.menu_open = open;
        let shown = |shown: bool| {
            if shown {
                Visibility::Automatic
            } else {
                Visibility::Gone
            }
        };
        let menu = self.hud.get_mut(self.menu).unwrap();
        menu.base_mut().set_visibility(shown(open));
        let panel = self.hud.get_mut(self.panel).unwrap();
        panel.base_mut().set_visibility(shown(!open));
    }

    /// The menu's button texts, in `MenuItem::ALL` order.
    pub fn set_menu_texts(&mut self, texts: [String; 10]) {
        for (&button, text) in self.buttons.iter().zip(texts) {
            let current = self.hud.get(button).unwrap().get_label().map(|l| l.text());
            if current != Some(text.as_str()) {
                if let Some(label) = self.hud.get_mut(button).unwrap().get_label_mut() {
                    label.set_text(text);
                }
            }
        }
    }

    pub fn update(&mut self) -> Result<()> {
        // The graph changes every frame.
        self.hud.get_mut(self.panel);
        self.hud.update()
    }

    pub fn mouse_move(&mut self, x: f32, y: f32) -> Result<bool> {
        self.hud.mouse_move(x, y)
    }

    pub fn mouse_left(&mut self) -> Result<()> {
        self.hud.mouse_left()
    }

    /// Returns whether a button took it.
    pub fn mouse_button(&mut self, pressed: bool, x: f32, y: f32) -> Result<bool> {
        if pressed {
            self.hud.mouse_down(x, y)
        } else {
            self.hud.mouse_up(x, y)
        }
    }

    pub fn mouse_cancel(&mut self) -> Result<bool> {
        self.hud.mouse_cancel()
    }

    /// The menu items clicked since the last call.
    pub fn take_clicks(&mut self) -> Vec<MenuItem> {
        let buttons = self.buttons.clone();
        self.hud
            .take_events()
            .into_iter()
            .filter_map(|event| match event {
                UiEvent::Clicked { widget } => buttons
                    .iter()
                    .position(|&b| b.untyped() == widget)
                    .map(|k| MenuItem::ALL[k]),
                _ => None,
            })
            .collect()
    }
}

/// The panel at the top: status lines over a frame-time graph, on a see-through background. It
/// is as high as its lines (up to the last one with text) and the graph; it ignores the mouse.
pub struct StatusPanel {
    base: WidgetBase,
    lines: Vec<Label>,
    /// The last frames' times, in milliseconds, oldest first.
    frames: VecDeque<f32>,
    material: usize,
    background: Option<usize>,
    bars: Vec<usize>,
}

impl StatusPanel {
    /// The lines up to the last one with text.
    fn shown_lines(&self) -> usize {
        self.lines
            .iter()
            .rposition(|line| !line.text().is_empty())
            .map_or(0, |k| k + 1)
    }
}

impl Widget for StatusPanel {
    fn base(&self) -> &WidgetBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut WidgetBase {
        &mut self.base
    }

    fn measure(&mut self, cx: &mut LayoutContext) -> Result<()> {
        for line in &mut self.lines {
            line.update_text(cx)?;
        }
        let height =
            self.shown_lines() as f32 * (LINE_HEIGHT + LINE_GAP) + GRAPH_HEIGHT + 2.0 * PADDING;
        self.base.set_size(PANEL_WIDTH, height);
        Ok(())
    }

    fn arrange(&mut self, cx: &mut LayoutContext) -> Result<Vec<(WidgetId, Rect)>> {
        let background = match self.background {
            Some(node) => node,
            None => *self.background.insert(cx.create_quad(Some(self.material))?),
        };
        let rect = self.base.rect();
        let local = Rect::from_size(0.0, 0.0, rect.width(), rect.height());
        cx.set_transform(background, quad_transform(local, 0.0))?;
        let mut top = PADDING;
        for line in &self.lines[..self.shown_lines()] {
            line.place_text(cx, PADDING, top)?;
            top += LINE_HEIGHT + LINE_GAP;
        }

        while self.bars.len() < GRAPH_FRAMES {
            let bar = cx.create_quad(Some(self.material))?;
            self.bars.push(bar);
        }
        let bottom = top + GRAPH_HEIGHT;
        let width = (PANEL_WIDTH - 2.0 * PADDING) / GRAPH_FRAMES as f32;
        let first = GRAPH_FRAMES - self.frames.len();
        for (k, &bar) in self.bars.iter().enumerate() {
            let ms = if k >= first {
                self.frames[k - first]
            } else {
                0.0
            };
            let height = (ms / GRAPH_MS).min(1.0) * GRAPH_HEIGHT;
            let left = PADDING + k as f32 * width;
            let shape = Rect::new(left, bottom - height, left + width * 0.8, bottom);
            cx.set_transform(bar, quad_transform(shape, 0.1))?;
            let color = if ms <= GRAPH_GOOD_MS {
                GOOD
            } else if ms <= GRAPH_SLOW_MS {
                SLOW
            } else {
                BAD
            };
            let node = cx.scene().get_node_mut(bar).unwrap();
            node.set_visible(height > 0.0);
            node.uniforms_mut().set("color", Vec4::from(color));
        }
        Ok(Vec::new())
    }
}
