use anyhow::{anyhow, Result};

use feather::assetsprovider::AssetsProvider;
use feather::featherapp::{Display, NextFrame};
use feather::math::Vec4;
use feather::scene::Scene;
use feather::text::{create_text_material, TextBuilder};
use feather_ui::widget::quad_transform;
use feather_ui::{Hud, Label, LayoutContext, Rect, Widget, WidgetBase, WidgetId};

use super::testapp::Demo;

/// The size a finger hits well, in density-independent pixels (dp).
const TARGET: f32 = 48.0;
/// The outline's width, in window pixels: an edge that is off by one is seen.
const OUTLINE: f32 = 2.0;
const TEXT_HEIGHT: f32 = 20.0;
const LINE_GAP: f32 = 4.0;
/// Room above the texts: the targets' height, as at a narrow window they would meet.
const TEXT_TOP: f32 = TARGET + 12.0;
const TEXT: Vec4 = Vec4::new(0.86, 0.9, 0.98, 1.0);

/// What the engine tells of the screen (`FeatherApp::on_display_changed`): the scale factor and the
/// safe area's insets in numbers, the safe area outlined, and a square of 48 dp in each of its
/// corners, which nothing should cut. What is outside the safe area is red.
///
/// Its HUD's units are density-independent pixels: its scale is the display's. It draws only when
/// something changed, so a change that doesn't wake the engine is seen to be missing.
pub struct DisplayDemo {
    hud: Hud,
    view: WidgetId<DisplayView>,
    display: Display,
    window: (u32, u32),
}

/// Draws all of it; as large as the window.
struct DisplayView {
    base: WidgetBase,
    lines: Vec<Label>,
    /// The safe area in the HUD's units, and a window pixel in them.
    safe: Rect,
    pixel: f32,
    materials: Materials,
    /// The quads, once made: the window, the safe area, the outline's sides, the targets.
    quads: Vec<usize>,
}

#[derive(Clone, Copy)]
struct Materials {
    outside: usize,
    inside: usize,
    outline: usize,
    target: usize,
}

impl DisplayView {
    /// The safe area's sides, drawn inside it.
    fn outline(&self) -> [Rect; 4] {
        let (s, w) = (self.safe, OUTLINE * self.pixel);
        [
            Rect::new(s.left, s.top, s.right, s.top + w),
            Rect::new(s.left, s.bottom - w, s.right, s.bottom),
            Rect::new(s.left, s.top, s.left + w, s.bottom),
            Rect::new(s.right - w, s.top, s.right, s.bottom),
        ]
    }

    /// The squares in the safe area's corners.
    fn targets(&self) -> [Rect; 4] {
        let s = self.safe;
        let (right, bottom) = (s.right - TARGET, s.bottom - TARGET);
        [
            (s.left, s.top),
            (right, s.top),
            (right, bottom),
            (s.left, bottom),
        ]
        .map(|(x, y)| Rect::from_size(x, y, TARGET, TARGET))
    }
}

impl Widget for DisplayView {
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
        Ok(())
    }

    fn arrange(&mut self, cx: &mut LayoutContext) -> Result<Vec<(WidgetId, Rect)>> {
        let window = self.base.rect();
        let window = Rect::from_size(0.0, 0.0, window.width(), window.height());
        let m = self.materials;
        let mut quads = vec![(window, m.outside), (self.safe, m.inside)];
        quads.extend(self.targets().map(|rect| (rect, m.target)));
        quads.extend(self.outline().map(|rect| (rect, m.outline)));
        for (k, (rect, material)) in quads.into_iter().enumerate() {
            if k == self.quads.len() {
                self.quads.push(cx.create_quad(Some(material))?);
            }
            cx.set_transform(self.quads[k], quad_transform(rect, 0.01 * k as f32))?;
        }
        let middle = (self.safe.left + self.safe.right) / 2.0;
        let mut top = self.safe.top + TEXT_TOP;
        for line in &self.lines {
            line.place_text(cx, middle - line.text_size().width / 2.0, top)?;
            top += TEXT_HEIGHT + LINE_GAP;
        }
        Ok(Vec::new())
    }
}

impl DisplayDemo {
    pub fn new(assets: &dyn AssetsProvider) -> Result<Self> {
        let mut scene = Scene::load(assets, "demo_036_display_scene.json")?;
        let find = |what: &str, handle: Option<usize>| {
            handle.ok_or_else(|| anyhow!("the scene has no {what}"))
        };
        let font = find("atlas `Font`", scene.find_atlas("Font"))?;
        let shader = find("shader `Text`", scene.find_shader("Text"))?;
        let text = create_text_material(&mut scene, Some("Text".into()), shader, font)?;
        let uniforms = scene.get_material_mut(text).unwrap().uniforms_mut();
        uniforms.set("color", TEXT);
        let material = |name: &str| find(&format!("material `{name}`"), scene.find_material(name));
        let materials = Materials {
            outside: material("Outside")?,
            inside: material("Inside")?,
            outline: material("Outline")?,
            target: material("Target")?,
        };
        let line = || Label::new(TextBuilder::new(font).height(TEXT_HEIGHT), text, "");

        let mut hud = Hud::new(scene)?;
        let view = hud.add(DisplayView {
            base: WidgetBase::new(),
            lines: (0..4).map(|_| line()).collect(),
            safe: Rect::default(),
            pixel: 1.0,
            materials,
            quads: Vec::new(),
        })?;
        hud.set_root(Some(view.into()));
        let mut demo = Self {
            hud,
            view,
            display: Display::default(),
            window: (1024, 768),
        };
        demo.show()?;
        Ok(demo)
    }

    /// Lays everything out for the window and the display as they are now.
    fn show(&mut self) -> Result<()> {
        let (width, height) = self.window;
        let Display {
            scale_factor: scale,
            safe_area: insets,
            ..
        } = self.display;
        self.hud.set_window_size(width, height);
        self.hud.set_scale(scale);
        let view = self.hud.get_mut(self.view).unwrap();
        view.pixel = 1.0 / scale;
        view.safe = Rect::new(
            insets.left as f32 / scale,
            insets.top as f32 / scale,
            width.saturating_sub(insets.right) as f32 / scale,
            height.saturating_sub(insets.bottom) as f32 / scale,
        );
        let texts = [
            format!("Scale factor {scale}"),
            format!("Left {}  top {}", insets.left, insets.top),
            format!("Right {}  bottom {}", insets.right, insets.bottom),
            format!("Window {width} x {height}"),
        ];
        for (line, text) in view.lines.iter_mut().zip(texts) {
            line.set_text(text);
        }
        self.hud.update()
    }

    /// What the texts say, and the safe area and the targets in window pixels.
    #[cfg(test)]
    pub fn shown(&self) -> (Vec<&str>, Rect, [Rect; 4]) {
        let view = self.hud.get(self.view).unwrap();
        let pixels = |r: Rect| {
            let scale = self.hud.scale();
            Rect::new(
                r.left * scale,
                r.top * scale,
                r.right * scale,
                r.bottom * scale,
            )
        };
        let lines = view.lines.iter().map(|line| line.text()).collect();
        (lines, pixels(view.safe), view.targets().map(pixels))
    }
}

impl Demo for DisplayDemo {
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

    fn update(&mut self, _time: f32) -> Result<()> {
        self.hud.update()
    }

    fn on_resized(&mut self, width: u32, height: u32) -> Result<()> {
        self.window = (width, height);
        self.show()
    }

    fn on_display_changed(&mut self, display: &Display) -> Result<()> {
        self.display = *display;
        self.show()
    }
}
