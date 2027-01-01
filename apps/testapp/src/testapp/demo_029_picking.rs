use anyhow::{anyhow, Result};
use cgmath::{Angle, Deg, InnerSpace, Matrix4};
use winit::event::MouseButton;
use winit::keyboard::KeyCode;

use feather::assetsprovider::AssetsProvider;
use feather::camera::{Projection, ScreenUnits};
use feather::featherapp::NextFrame;
use feather::math::{Mat4, Point3, Vec3};
use feather::object::Object;
use feather::raycast::RayHit;
use feather::scene::Scene;
use feather::uniform::UniformValue;

use super::testapp::Demo;

/// A press that moves farther than this, in pixels, is a drag, not a click.
const CLICK_SLIP: f32 = 12.0;
/// Dragging across the window's shorter side turns the camera this much, in degrees.
const TURN_PER_SIDE: f32 = 180.0;
/// What the camera goes round, how far from it, and how high it may look from, in degrees.
const TARGET: Point3 = Point3::new(0.0, 0.0, 0.6);
const DISTANCE: f32 = 11.0;
const PITCH: (f32, f32) = (5.0, 85.0);
/// The colour of what was clicked: this much of the way to white.
const HIGHLIGHT: f32 = 0.6;

/// Demo 29: picking. A click finds the object under the pointer (`Scene::pick`).
///
/// The object turns lighter, a red pin stands on the place that was hit, along the surface's
/// normal, and the HUD names the object and how far it is. A click beside everything takes that
/// away. Dragging turns the camera; `O` switches between perspective and a flat view: picking
/// is the same in both.
///
/// In the scene file (`demo_029_picking_scene.json`), the floor and the pin are not
/// `pickable`. Neither are the grille's bars: among them is a cuboid without a material, which
/// isn't drawn but can be hit, so the grille can be clicked between its bars.
pub struct PickingDemo {
    scene: Scene,
    marker: usize,
    /// What was clicked, and its own colour.
    picked: Option<(usize, Vec3)>,
    caption: String,
    /// Where the camera is round `TARGET`, in degrees.
    yaw: f32,
    pitch: f32,
    press: Option<Press>,
    /// The window's shorter side, in pixels.
    side: f32,
}

/// The left button, or a finger, that is down.
struct Press {
    start: (f32, f32),
    last: (f32, f32),
    dragging: bool,
}

impl PickingDemo {
    pub fn new(assets: &dyn AssetsProvider) -> Result<Self> {
        let scene = Scene::load(assets, "demo_029_picking_scene.json")?;
        let marker = scene
            .find_node("Marker")
            .ok_or_else(|| anyhow!("the scene has no node `Marker`"))?;
        let mut demo = Self {
            scene,
            marker,
            picked: None,
            caption: String::new(),
            yaw: 0.0,
            pitch: 25.0,
            press: None,
            side: 768.0,
        };
        // As much of the scene in the flat view as in perspective.
        if let Some(camera) = demo.scene.active_camera_mut() {
            let height = 2.0 * DISTANCE * Deg(camera.get_fov() / 2.0).tan();
            camera.set_units(ScreenUnits::Height(height));
        }
        demo.place_camera();
        demo.show(None)?;
        Ok(demo)
    }

    fn place_camera(&mut self) {
        let (yaw, pitch) = (Deg(self.yaw), Deg(self.pitch));
        let from = Vec3::new(
            yaw.sin() * pitch.cos(),
            -yaw.cos() * pitch.cos(),
            pitch.sin(),
        );
        if let Some(camera) = self.scene.active_camera_mut() {
            camera.set_view(TARGET + from * DISTANCE, TARGET, Vec3::unit_z());
        }
    }

    /// Shows what a click hit, if anything, instead of what was shown before.
    fn show(&mut self, hit: Option<RayHit>) -> Result<()> {
        if let Some((node, color)) = self.picked.take() {
            self.set_color(node, color);
        }
        let Some(hit) = hit else {
            self.caption = "click something".to_string();
            self.scene
                .get_node_mut(self.marker)
                .unwrap()
                .set_visible(false);
            return Ok(());
        };

        // The grille's stand-in isn't drawn: what was clicked is the grille, its parent.
        let node = self.scene.get_node(hit.node).unwrap();
        let object = match node.get_material() {
            Some(_) => hit.node,
            None => node.get_parent().unwrap_or(hit.node),
        };
        let node = self.scene.get_node(object).unwrap();
        let name = node.get_name().unwrap_or_default();
        self.caption = format!("{name}, {:.2} away", hit.distance);
        if let Some(UniformValue::Vec3(color)) = node.uniforms().get("color").cloned() {
            self.picked = Some((object, color));
            let white = Vec3::new(1.0, 1.0, 1.0);
            self.set_color(object, color + (white - color) * HIGHLIGHT);
        }

        let marker = self.scene.get_node_mut(self.marker).unwrap();
        marker.set_transform(standing_on(hit.position, hit.normal));
        marker.set_visible(true);
        Ok(())
    }

    fn set_color(&mut self, node: usize, color: Vec3) {
        if let Some(node) = self.scene.get_node_mut(node) {
            node.uniforms_mut().set("color", color);
        }
    }
}

/// Puts what stands on the XY plane at `place`, with +Z along `normal` (of unit length).
fn standing_on(place: Point3, normal: Vec3) -> Mat4 {
    // Any direction that isn't along the normal gives the other two axes.
    let other = if normal.z.abs() < 0.9 {
        Vec3::unit_z()
    } else {
        Vec3::unit_x()
    };
    let x = other.cross(normal).normalize();
    let y = normal.cross(x);
    Matrix4::from_cols(
        x.extend(0.0),
        y.extend(0.0),
        normal.extend(0.0),
        place.to_homogeneous(),
    )
}

impl Demo for PickingDemo {
    fn scene(&mut self) -> &mut Scene {
        &mut self.scene
    }

    fn next_frame(&self) -> NextFrame {
        NextFrame::WhenNeeded
    }

    fn update(&mut self, _time: f32) -> Result<()> {
        Ok(())
    }

    fn caption(&self) -> Option<&str> {
        Some(&self.caption)
    }

    fn on_resized(&mut self, width: u32, height: u32) -> Result<()> {
        self.side = width.min(height).max(1) as f32;
        Ok(())
    }

    fn on_mouse_button(
        &mut self,
        button: MouseButton,
        pressed: bool,
        x: f32,
        y: f32,
    ) -> Result<()> {
        if button != MouseButton::Left {
            return Ok(());
        }
        if pressed {
            self.press = Some(Press {
                start: (x, y),
                last: (x, y),
                dragging: false,
            });
        } else if self.press.take().is_some_and(|press| !press.dragging) {
            let hit = self.scene.pick(x, y);
            self.show(hit)?;
        }
        Ok(())
    }

    fn on_mouse_moved(&mut self, x: f32, y: f32) -> Result<()> {
        let Some(press) = &mut self.press else {
            return Ok(());
        };
        press.dragging |= (x - press.start.0).hypot(y - press.start.1) > CLICK_SLIP;
        if press.dragging {
            let (dx, dy) = (x - press.last.0, y - press.last.1);
            press.last = (x, y);
            let turn = TURN_PER_SIDE / self.side;
            self.yaw = (self.yaw - dx * turn) % 360.0;
            self.pitch = (self.pitch + dy * turn).clamp(PITCH.0, PITCH.1);
            self.place_camera();
        }
        Ok(())
    }

    /// A finger turned into a pinch: no click.
    fn on_mouse_cancelled(&mut self) -> Result<()> {
        self.press = None;
        Ok(())
    }

    fn on_key_pressed(&mut self, key: KeyCode) -> Result<()> {
        if key == KeyCode::KeyO {
            if let Some(camera) = self.scene.active_camera_mut() {
                camera.set_projection(match camera.get_projection_kind() {
                    Projection::Perspective => Projection::Orthographic,
                    Projection::Orthographic => Projection::Perspective,
                });
            }
        }
        Ok(())
    }
}
