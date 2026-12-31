use std::f32::consts::{PI, TAU};

use anyhow::{anyhow, Result};

use feather::assetsprovider::AssetsProvider;
use feather::easing::Easing;
use feather::math::{Vec2, Vec3};
use feather::meshbuilderribbon::MeshBuilderRibbon;
use feather::scene::Scene;

use super::testapp::Demo;

/// The tails go along Y, from `-LENGTH / 2` to `LENGTH / 2`.
const LENGTH: f32 = 8.0;
const HALF_WIDTH: f32 = 0.42;
/// Segments of the tails that aren't straight.
const SEGMENTS: usize = 96;

/// The pennant, from its pole along X to its point: its length, half its height at the pole, and
/// how far its waves swing. A wave is `WAVE_LENGTH` long and passes in `WAVE_TIME` seconds.
const PENNANT_LENGTH: f32 = 8.5;
const PENNANT_HALF_HEIGHT: f32 = 0.75;
const PENNANT_SEGMENTS: usize = 64;
const SWING: f32 = 0.4;
const WAVE_LENGTH: f32 = 3.4;
const WAVE_TIME: f32 = 1.6;

/// Demo 31: ribbons, strips built from pairs of points (`MeshBuilderRibbon`).
///
/// On the board lie five strips like the tails Guitar Prompter gives to long notes: a straight
/// one, a bend, a vibrato, a tremolo and a slide. They are built once. Above them waves a
/// pennant that ends in a point; its mesh is built again for every frame, and the old one
/// removed.
///
/// The builder computes the normals, so the light shows the shape of every strip. The arrow heads
/// of the texture point from the first pair of points to the last.
pub struct RibbonsDemo {
    scene: Scene,
    pennant: usize,
}

/// A tail's name, its number of segments, and how far its middle is moved along X and Z at
/// `t` (0 to 1) of its length.
type Tail = (&'static str, usize, fn(f32) -> (f32, f32));

const TAILS: [Tail; 5] = [
    ("Straight", 1, |_| (0.0, 0.0)),
    // Up, held, and back.
    ("Bend", SEGMENTS, |t| {
        let up = Easing::SineInOut.apply((t / 0.35).min(1.0));
        let back = Easing::SineInOut.apply(((t - 0.6) / 0.3).clamp(0.0, 1.0));
        (0.0, 1.3 * (up - back))
    }),
    ("Vibrato", SEGMENTS, |t| (0.0, 0.2 * (t * TAU * 6.0).sin())),
    // To the sides and back, in straight lines.
    ("Tremolo", SEGMENTS, |t| {
        (0.3 * (t * TAU * 6.0).sin().asin() / (PI / 2.0), 0.0)
    }),
    ("Slide", SEGMENTS, |t| {
        let across = Easing::SineInOut.apply(((t - 0.3) / 0.4).clamp(0.0, 1.0));
        (1.2 * across, 0.0)
    }),
];

impl RibbonsDemo {
    pub fn new(assets: &dyn AssetsProvider) -> Result<Self> {
        let mut scene = Scene::load(assets, "demo_031_ribbons_scene.json")?;
        let find = |scene: &Scene, name: &str| {
            scene
                .find_node(name)
                .ok_or_else(|| anyhow!("the scene has no node `{name}`"))
        };
        for (name, segments, offset) in TAILS {
            let node = find(&scene, name)?;
            let mesh = tail(segments, offset).build(&mut scene, Some(name.to_string()))?;
            scene.node_set_mesh(node, mesh)?;
        }
        let pennant = find(&scene, "Pennant")?;
        let mut demo = Self { scene, pennant };
        demo.wave(0.0)?;
        Ok(demo)
    }

    /// Gives the pennant its shape at `time`: a new mesh in place of the old one.
    fn wave(&mut self, time: f32) -> Result<()> {
        let old = self.scene.get_node(self.pennant).unwrap().get_mesh();
        let mesh = pennant(time).build(&mut self.scene, Some("Pennant".to_string()))?;
        self.scene.node_set_mesh(self.pennant, mesh)?;
        if let Some(old) = old {
            self.scene.remove_mesh(old)?;
        }
        Ok(())
    }
}

fn tail(segments: usize, offset: fn(f32) -> (f32, f32)) -> MeshBuilderRibbon {
    let mut ribbon = MeshBuilderRibbon::with_capacity(segments + 1);
    for i in 0..=segments {
        let t = i as f32 / segments as f32;
        let (x, z) = offset(t);
        let y = (t - 0.5) * LENGTH;
        ribbon.add_points(
            Vec3::new(x - HALF_WIDTH, y, z),
            Vec2::new(0.0, t),
            Vec3::new(x + HALF_WIDTH, y, z),
            Vec2::new(1.0, t),
        );
    }
    ribbon
}

/// Seen from -Y, so its left side, going away from the pole, is the upper one.
fn pennant(time: f32) -> MeshBuilderRibbon {
    let mut ribbon = MeshBuilderRibbon::with_capacity(PENNANT_SEGMENTS + 1);
    for i in 0..=PENNANT_SEGMENTS {
        let t = i as f32 / PENNANT_SEGMENTS as f32;
        let x = t * PENNANT_LENGTH;
        // Still at the pole, and swinging the more the farther from it.
        let y = SWING * (t * PI / 2.0).sin() * ((x / WAVE_LENGTH - time / WAVE_TIME) * TAU).sin();
        let half = PENNANT_HALF_HEIGHT * (1.0 - t);
        // The texture's middle stays in the middle, and its edges are cut off along the sides.
        ribbon.add_points(
            Vec3::new(x, y, half),
            Vec2::new(0.5 * t, t),
            Vec3::new(x, y, -half),
            Vec2::new(1.0 - 0.5 * t, t),
        );
    }
    ribbon
}

impl Demo for RibbonsDemo {
    fn scene(&mut self) -> &mut Scene {
        &mut self.scene
    }

    fn update(&mut self, time: f32) -> Result<()> {
        self.wave(time)
    }
}
