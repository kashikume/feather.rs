use anyhow::Result;
use cgmath::{Angle, Deg};
use winit::event::MouseButton;

use feather::assetsprovider::AssetsProvider;
use feather::featherapp::NextFrame;
use feather::math::{Point3, Vec3};
use feather::scene::Scene;

use super::testapp::Demo;

/// Dragging across the window's shorter side turns the camera this much, in degrees.
const TURN_PER_SIDE: f32 = 90.0;
/// The circle the camera goes on, round the ball, and how high.
const DISTANCE: f32 = 7.0;
const EYE_HEIGHT: f32 = 1.7;
/// How far down and up the camera may look, in degrees.
const PITCH: (f32, f32) = (-85.0, 85.0);

/// Demo 38: a skybox. A sky from six pictures, all around and infinitely far away.
///
/// The sky is a cube with the scene file's `"sky": true` (`Node::set_sky`), whose shader samples
/// a cube map (`"cube_map"`, `Atlas::new_cube_map`). It is one unit big, and the camera is well
/// outside it: the engine draws it around the eye, behind everything. This code never mentions
/// it.
///
/// The chrome ball samples the same cube map in the direction it reflects. The pane of coloured
/// glass is blended over the sky, and the mirror shows the sky behind the camera: what is right
/// in one picture must be right in the others. The pictures are made by
/// `tools/scripts/make_sky.py`; the light comes from their sun.
///
/// Dragging turns the camera: to the side it goes round the ball, up and down it looks up and
/// down. While nothing is dragged, the demo rests.
pub struct SkyboxDemo {
    scene: Scene,
    /// Where the camera looks, in degrees: 0 to the front (+Y), growing to the left; and up.
    yaw: f32,
    pitch: f32,
    /// Where the pointer that turns the camera was last.
    drag: Option<(f32, f32)>,
    /// The window's shorter side, in pixels.
    side: f32,
}

impl SkyboxDemo {
    pub fn new(assets: &dyn AssetsProvider) -> Result<Self> {
        let mut demo = Self {
            scene: Scene::load(assets, "demo_038_skybox_scene.json")?,
            yaw: 0.0,
            pitch: 2.0,
            drag: None,
            side: 768.0,
        };
        demo.place_camera();
        Ok(demo)
    }

    fn place_camera(&mut self) {
        let (yaw, pitch) = (Deg(self.yaw), Deg(self.pitch));
        let ahead = Vec3::new(-yaw.sin(), yaw.cos(), 0.0);
        let eye = Point3::new(0.0, 0.0, EYE_HEIGHT) - ahead * DISTANCE;
        let look = ahead * pitch.cos() + Vec3::unit_z() * pitch.sin();
        if let Some(camera) = self.scene.active_camera_mut() {
            camera.set_view(eye, eye + look, Vec3::unit_z());
        }
    }
}

impl Demo for SkyboxDemo {
    fn scene(&mut self) -> &mut Scene {
        &mut self.scene
    }

    fn update(&mut self, _time: f32) -> Result<()> {
        Ok(())
    }

    /// Only dragging changes anything, and after input the engine draws by itself.
    fn next_frame(&self) -> NextFrame {
        NextFrame::WhenNeeded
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
        if button == MouseButton::Left {
            self.drag = pressed.then_some((x, y));
        }
        Ok(())
    }

    fn on_mouse_moved(&mut self, x: f32, y: f32) -> Result<()> {
        if let Some(last) = self.drag {
            self.drag = Some((x, y));
            // The sky goes with the pointer.
            let turn = TURN_PER_SIDE / self.side;
            self.yaw = (self.yaw + (x - last.0) * turn) % 360.0;
            self.pitch = (self.pitch + (y - last.1) * turn).clamp(PITCH.0, PITCH.1);
            self.place_camera();
        }
        Ok(())
    }

    fn on_mouse_cancelled(&mut self) -> Result<()> {
        self.drag = None;
        Ok(())
    }
}
