use anyhow::{anyhow, Result};
use winit::event::MouseButton;
use winit::keyboard::KeyCode;

use feather::assetsprovider::AssetsProvider;
use feather::math::{Mat4, Vec3};
use feather::scene::Scene;

use super::demo_016_bouncing_balls::hsv_to_rgb;
use super::testapp::Demo;

/// Cubes along each side of the grid.
const GRID: usize = 64;
/// From one cube's middle to the next.
const SPACING: f32 = 1.2;
/// Width of a cube (the mesh is a unit cube).
const WIDTH: f32 = 0.9;
/// The lowest cube and how much higher the waves make them.
const MIN_HEIGHT: f32 = 0.5;
const WAVE_HEIGHT: f32 = 4.0;

/// Demo 27: instancing, the shortest example. 64 × 64 cubes, each its own node with its own
/// colour, rise and fall in a ripple. They share one mesh and one material, and the shader
/// (`demo_027_instancing_shader.vert`) reads the values that differ between them (the model
/// matrix and the colour) from an instance block, so the engine draws all 4,096 in one call.
///
/// `N` or a click (a tap) turns instancing off and on (`Demo::instancing`): the picture stays
/// the same, the HUD shows one draw call per node instead of one in all.
pub struct InstancingDemo {
    scene: Scene,
    /// The cubes' nodes and where they stand on the grid.
    cubes: Vec<(usize, f32, f32)>,
    instancing: bool,
}

impl InstancingDemo {
    pub fn new(assets: &dyn AssetsProvider) -> Result<Self> {
        let mut scene = Scene::load(assets, "demo_027_instancing_scene.json")?;
        let find = |what: &str, handle: Option<usize>| {
            handle.ok_or_else(|| anyhow!("the scene has no {what}"))
        };
        let parent = find("node `Cubes`", scene.find_node("Cubes"))?;
        let mesh = find("mesh `Cube`", scene.find_mesh("Cube"))?;
        let material = find("material `Cube`", scene.find_material("Cube"))?;

        let mut cubes = Vec::with_capacity(GRID * GRID);
        for row in 0..GRID {
            for column in 0..GRID {
                let x = (column as f32 - (GRID - 1) as f32 / 2.0) * SPACING;
                let y = (row as f32 - (GRID - 1) as f32 / 2.0) * SPACING;
                let node = scene.create_node(None, parent)?;
                scene.node_set_mesh(node, mesh)?;
                scene.node_set_material(node, material)?;
                // A node's own value, read from the instance struct: the hue goes round the
                // middle.
                let hue = (y.atan2(x) / std::f32::consts::TAU).rem_euclid(1.0);
                scene
                    .get_node_mut(node)
                    .unwrap()
                    .uniforms_mut()
                    .set("color", hsv_to_rgb(hue, 0.7, 0.95));
                cubes.push((node, x, y));
            }
        }
        let mut demo = Self {
            scene,
            cubes,
            instancing: true,
        };
        demo.place_cubes(0.0);
        Ok(demo)
    }

    /// Stands every cube on the ground, as high as the ripple is at its place at `time`.
    fn place_cubes(&mut self, time: f32) {
        for &(node, x, y) in &self.cubes {
            let height = height(x, y, time);
            let transform = Mat4::from_translation(Vec3::new(x, y, height / 2.0))
                * Mat4::from_nonuniform_scale(WIDTH, WIDTH, height);
            self.scene
                .get_node_mut(node)
                .unwrap()
                .set_transform(transform);
        }
    }
}

/// How high the cube at (`x`, `y`) is at `time`: rings running out from the middle.
fn height(x: f32, y: f32, time: f32) -> f32 {
    let distance = (x * x + y * y).sqrt();
    let wave = 0.5 + 0.5 * (distance * 0.3 - time * 2.5).sin();
    MIN_HEIGHT + WAVE_HEIGHT * wave
}

impl Demo for InstancingDemo {
    fn scene(&mut self) -> &mut Scene {
        &mut self.scene
    }

    fn update(&mut self, time: f32) -> Result<()> {
        self.place_cubes(time);
        Ok(())
    }

    fn caption(&self) -> Option<&str> {
        Some(if self.instancing {
            "instancing on (N)"
        } else {
            "instancing off (N)"
        })
    }

    fn instancing(&self) -> bool {
        self.instancing
    }

    fn on_key_pressed(&mut self, key: KeyCode) -> Result<()> {
        if key == KeyCode::KeyN {
            self.instancing = !self.instancing;
        }
        Ok(())
    }

    fn on_mouse_button(
        &mut self,
        button: MouseButton,
        pressed: bool,
        _x: f32,
        _y: f32,
    ) -> Result<()> {
        if button == MouseButton::Left && pressed {
            self.instancing = !self.instancing;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cubes_stay_between_the_lowest_and_highest() {
        for step in 0..200 {
            let time = step as f32 * 0.05;
            for (x, y) in [(0.0, 0.0), (10.0, -3.0), (-38.0, 38.0)] {
                let h = height(x, y, time);
                assert!((MIN_HEIGHT - 1e-4..=MIN_HEIGHT + WAVE_HEIGHT + 1e-4).contains(&h));
            }
        }
    }

    #[test]
    fn the_ripple_runs_outwards() {
        // A crest at distance d at time t is further out a moment later.
        let crest = |time: f32| {
            (0..400)
                .map(|i| i as f32 * 0.05)
                .filter(|&d| d < 20.0)
                .max_by(|&a, &b| height(a, 0.0, time).total_cmp(&height(b, 0.0, time)))
                .unwrap()
        };
        let t = 0.4;
        assert!(crest(t + 0.1) > crest(t));
    }
}
