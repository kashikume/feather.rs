use std::f32::consts::TAU;

use anyhow::{anyhow, Result};
use cgmath::Rad;

use feather::animationclip::AnimationClip;
use feather::assetsprovider::AssetsProvider;
use feather::math::{Mat4, Point3, Vec3, Vec4};
use feather::scene::Scene;
use feather::skeleton::Skeleton;
use feather::text::{create_text_material, HorizontalAlign, Text, TextBuilder, VerticalAlign};

use super::testapp::Demo;

/// Radius of the circle the person walks along, and how fast (as in demo 18).
const PATH_RADIUS: f32 = 1.4;
const WALK_SPEED: f32 = 1.15;
/// The middle of the mirror's foot (`Frame` in the scene file): the camera goes round it, this
/// far away and this high.
const MIRROR: Point3 = Point3::new(0.0, 2.6, 0.0);
const CAMERA_DISTANCE: f32 = 7.2;
const CAMERA_HEIGHT: f32 = 1.9;
/// Seconds the camera takes to go to one side, to the other and back.
const CAMERA_PERIOD: f32 = 40.0;
/// Height of the sign's letters.
const SIGN_HEIGHT: f32 = 0.65;

/// Demo 28: mirrors. Demo 18's person walks between two, facing each other.
///
/// They are in the scene file (`demo_028_mirror_scene.json`): `mirrors` joins each glass, a
/// plane (`Glass`, and `Far glass` on the wall behind the camera), with a scene texture. The
/// engine does the rest: every frame a glass is in view, it draws the scene as the glass
/// reflects it into that texture, and the glass's shader shows it. This code never mentions the
/// mirrors' cameras.
///
/// The camera mostly sees the far mirror only in the near one, where it shows the near one
/// again, a frame late, and so on: the reflections go on and on.
///
/// To see that it is right: the sign on the wall behind the camera reads backwards in the
/// mirror, the wall behind the mirror doesn't show in it, the shadows do, and what is seen in it
/// moves as the camera does. The camera sways from side to side round the mirror and looks past
/// its edge once on each side: from there only the edge of its wall shows. The HUD has a
/// `Texture` line for each mirror drawn.
pub struct MirrorDemo {
    scene: Scene,
    skeleton: Skeleton,
    walk: AnimationClip,
    walker_node: usize,
}

impl MirrorDemo {
    pub fn new(assets: &dyn AssetsProvider) -> Result<Self> {
        let mut scene = Scene::load(assets, "demo_028_mirror_scene.json")?;
        let find = |what: &str, handle: Option<usize>| {
            handle.ok_or_else(|| anyhow!("the scene has no {what}"))
        };
        let walker_node = find("node `Walker`", scene.find_node("Walker"))?;
        let skeleton = Skeleton::from_nodes(&scene, walker_node)?;
        let walk = AnimationClip::load(assets, "demo_007_walker_walk.json")?;
        skeleton.check(&walk)?;

        let sign = find("node `Sign`", scene.find_node("Sign"))?;
        let font = find("atlas `Font`", scene.find_atlas("Font"))?;
        let shader = find("shader `Text`", scene.find_shader("Text"))?;
        let material = create_text_material(&mut scene, None, shader, font)?;
        let builder = TextBuilder::new(font)
            .height(SIGN_HEIGHT)
            .align(HorizontalAlign::Center, VerticalAlign::Center);
        let text = Text::create(&mut scene, sign, None, material, builder, "FEATHER")?;
        scene
            .get_node_mut(text.get_node())
            .unwrap()
            .uniforms_mut()
            .set("color", Vec4::new(1.0, 0.92, 0.75, 1.0));

        let mut demo = Self {
            scene,
            skeleton,
            walk,
            walker_node,
        };
        demo.update(0.0)?;
        Ok(demo)
    }
}

/// How far round the mirror the camera is at `time`, in degrees: 0 straight in front of it, 90
/// in its plane. Most of the time well in front; for a moment on each side, past the edge.
fn camera_angle(time: f32) -> f32 {
    let phase = time / CAMERA_PERIOD * TAU;
    68.0 * phase.sin() - 27.0 * (3.0 * phase).sin()
}

impl Demo for MirrorDemo {
    fn scene(&mut self) -> &mut Scene {
        &mut self.scene
    }

    fn update(&mut self, time: f32) -> Result<()> {
        // The person, as in demo 18.
        let pose = self.walk.sample(time);
        self.skeleton.apply(&mut self.scene, &pose)?;
        let angle = (WALK_SPEED * time / PATH_RADIUS) % TAU;
        let position = Vec3::new(PATH_RADIUS * angle.sin(), -PATH_RADIUS * angle.cos(), 0.0);
        let facing = Mat4::from_angle_z(Rad(angle - TAU / 4.0));
        self.scene
            .get_node_mut(self.walker_node)
            .unwrap()
            .set_transform(Mat4::from_translation(position) * facing);

        let angle = camera_angle(time).to_radians();
        let eye = Point3::new(
            MIRROR.x + CAMERA_DISTANCE * angle.sin(),
            MIRROR.y - CAMERA_DISTANCE * angle.cos(),
            CAMERA_HEIGHT,
        );
        if let Some(camera) = self.scene.active_camera_mut() {
            camera.set_eye_position(eye);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_camera_looks_past_the_mirrors_edge_once_on_each_side() {
        let steps = 4000;
        let angles: Vec<f32> = (0..=steps)
            .map(|i| camera_angle(i as f32 / steps as f32 * CAMERA_PERIOD))
            .collect();
        let crossings = |edge: f32| {
            angles
                .windows(2)
                .filter(|a| (a[0] < edge) != (a[1] < edge))
                .count()
        };
        // Over the edge and back.
        assert_eq!((crossings(90.0), crossings(-90.0)), (2, 2));
        let behind = angles.iter().filter(|a| a.abs() > 90.0).count();
        assert!(behind < steps / 8, "behind the mirror {behind} of {steps}");
        assert!(angles.iter().all(|a| a.abs() < 100.0));
    }
}
