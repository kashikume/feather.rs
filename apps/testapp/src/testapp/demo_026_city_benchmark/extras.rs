//! The benchmark's extras: scene parts demo 15 doesn't have, each loading a path of the
//! engine the city alone doesn't (see `doc/todo/city-benchmark-plan.md`, *More scene parts*):
//!
//! - street furniture, benches and bins, as separate static nodes: the cost per node;
//! - billboards whose `emissive` changes every frame: packing uniforms that change;
//! - glass bus shelters: transparent nodes to sort;
//! - a departure board on every shelter, one-mesh text changing every second.
//!
//! (Cars getting new nodes as they come back, the fifth part, is the city's
//! `CityOptions::recreate_cars`.)

use std::f32::consts::{FRAC_PI_2, PI};

use anyhow::{anyhow, Result};
use cgmath::Rad;

use feather::assetsprovider::AssetsProvider;
use feather::atlas::ColorSpace;
use feather::math::{Mat4, Vec3, Vec4};
use feather::meshbuildercuboid::MeshBuilderCuboid;
use feather::scene::Scene;
use feather::shader::ShaderUniformNames;
use feather::text::{create_text_material, HorizontalAlign, Text, TextBuilder, VerticalAlign};

use super::super::demo_015_city::{block_centre, BLOCK, CURB, SIDEWALK};
use super::super::random::Random;

/// From a block's centre to the furniture along the curb, and to the shelters.
const FURNITURE_DISTANCE: f32 = BLOCK / 2.0 + SIDEWALK - 0.6;
const SHELTER_DISTANCE: f32 = BLOCK / 2.0 + SIDEWALK - 1.3;
/// The departure boards' text height, in metres.
const BOARD_TEXT_HEIGHT: f32 = 0.2;
const BOARD_COLOR: [f32; 4] = [1.0, 0.62, 0.12, 1.0];
const DESTINATIONS: [&str; 8] = [
    "Centrum", "Dworzec", "Lotnisko", "Stadion", "Port", "Uczelnia", "Szpital", "Zoo",
];

/// The extras, as built, with what changes every frame.
pub struct Extras {
    /// Billboard panels and their phase (`0.0..1.0`) in the colour cycle.
    billboards: Vec<(usize, f32)>,
    boards: Vec<Board>,
    /// The second the boards show (`None` before the first update).
    shown_second: Option<i64>,
}

/// A shelter's departure board.
struct Board {
    text: Text,
    line: u32,
    destination: &'static str,
    /// Seconds between buses, and how far into that the board was at time 0.
    period: u32,
    offset: u32,
}

/// The extras' meshes, built from cuboids, in local coordinates: X along the curb, +Y towards
/// the street, Z up from the sidewalk.
struct Meshes {
    bench_base: usize,
    bench_seat: usize,
    bin: usize,
    billboard_pole: usize,
    billboard_panel: usize,
    shelter_roof: usize,
    shelter_back: usize,
    shelter_side: usize,
    board: usize,
}

impl Meshes {
    fn build(scene: &mut Scene) -> Result<Self> {
        let mut cuboid = |name: &str, x: (f32, f32), y: (f32, f32), z: (f32, f32)| {
            MeshBuilderCuboid::new_same_walls(x, y, z).build(scene, Some(name.to_string()))
        };
        Ok(Self {
            bench_base: cuboid("bench base", (-0.7, 0.7), (-0.15, 0.1), (0.0, 0.4))?,
            bench_seat: cuboid("bench seat", (-0.8, 0.8), (-0.25, 0.18), (0.4, 0.47))?,
            bin: cuboid("bin", (-0.22, 0.22), (-0.22, 0.22), (0.0, 0.85))?,
            billboard_pole: cuboid("billboard pole", (-0.07, 0.07), (-0.07, 0.07), (0.0, 2.3))?,
            billboard_panel: cuboid("billboard panel", (-1.2, 1.2), (-0.08, 0.08), (2.3, 3.8))?,
            shelter_roof: cuboid("shelter roof", (-2.0, 2.0), (-0.95, 0.95), (2.45, 2.55))?,
            shelter_back: cuboid("shelter back", (-2.0, 2.0), (-0.95, -0.9), (0.0, 2.45))?,
            shelter_side: cuboid("shelter side", (-0.025, 0.025), (-0.9, 0.5), (0.0, 2.45))?,
            board: cuboid("board", (-0.9, 0.9), (0.9, 0.96), (2.05, 2.42))?,
        })
    }
}

/// The materials of the city (`demo_015_city_scene.json`) the extras use.
struct Materials {
    metal: usize,
    concrete: usize,
}

/// The tint making metal nearly black: the billboards' panels (lit by their `emissive`) and
/// the departure boards.
const DARK: Vec3 = Vec3::new(0.12, 0.12, 0.13);

impl Extras {
    /// Adds the extras to every block of a city `blocks` blocks wide, under `city`; the
    /// departure boards' text under a root node of their own (`Boards`): the text shader
    /// doesn't use the city's lighting uniforms.
    pub fn build(
        scene: &mut Scene,
        assets: &dyn AssetsProvider,
        blocks: usize,
        city: usize,
        random: &mut Random,
    ) -> Result<Self> {
        let meshes = Meshes::build(scene)?;
        let material = |scene: &Scene, name: &str| {
            scene
                .find_material(name)
                .ok_or_else(|| anyhow!("the scene has no material `{name}`"))
        };
        let materials = Materials {
            metal: material(scene, "metal")?,
            concrete: material(scene, "concrete")?,
        };
        let (text_material, font) = text_material(scene, assets)?;
        let boards_root = scene.create_root_node(Some("Boards".into()));
        let group = scene.create_node(Some("Extras".into()), city)?;

        let mut extras = Self {
            billboards: Vec::new(),
            boards: Vec::new(),
            shown_second: None,
        };
        let mut part = |scene: &mut Scene,
                        transform: Mat4,
                        mesh: usize,
                        material: usize,
                        shadow: bool|
         -> Result<usize> {
            let node = scene.create_node(None, group)?;
            scene.node_set_mesh(node, mesh)?;
            scene.node_set_material(node, material)?;
            let n = scene.get_node_mut(node).unwrap();
            n.set_transform(transform);
            n.set_casts_shadow(shadow);
            Ok(node)
        };
        for bi in 0..blocks {
            for bj in 0..blocks {
                let centre = Vec3::new(block_centre(blocks, bi), block_centre(blocks, bj), CURB);
                for side in 0..4 {
                    // Local +Y (towards the street) is outward: -Y, +X, +Y, -X.
                    let turn = [PI, -FRAC_PI_2, 0.0, FRAC_PI_2][side];
                    let at = |along: f32, distance: f32| {
                        let rotation = Mat4::from_angle_z(Rad(turn));
                        let offset = rotation * Vec4::new(along, distance, 0.0, 0.0);
                        Mat4::from_translation(centre + offset.truncate()) * rotation
                    };
                    // Between the generated trees and lamp posts, at -12, 0 and 12 m.
                    let bin = at(-16.0, FURNITURE_DISTANCE);
                    part(scene, bin, meshes.bin, materials.metal, true)?;
                    let benches: &[f32] = if side == 0 { &[16.0] } else { &[-6.0, 16.0] };
                    for &along in benches {
                        let bench = at(along, FURNITURE_DISTANCE);
                        part(scene, bench, meshes.bench_base, materials.concrete, true)?;
                        part(scene, bench, meshes.bench_seat, materials.metal, true)?;
                    }
                    let billboard = at(6.0, FURNITURE_DISTANCE);
                    part(
                        scene,
                        billboard,
                        meshes.billboard_pole,
                        materials.metal,
                        true,
                    )?;
                    let panel = part(
                        scene,
                        billboard,
                        meshes.billboard_panel,
                        materials.metal,
                        true,
                    )?;
                    let uniforms = scene.get_node_mut(panel).unwrap().uniforms_mut();
                    uniforms.set("tint", DARK);
                    extras.billboards.push((panel, random.next()));
                    if side == 0 {
                        let shelter = at(-6.0, SHELTER_DISTANCE);
                        extras.add_shelter(
                            scene,
                            &mut part,
                            shelter,
                            &meshes,
                            &materials,
                            (boards_root, text_material, font),
                            random,
                        )?;
                    }
                }
            }
        }
        extras.update(scene, 0.0)?;
        Ok(extras)
    }

    /// A glass shelter at `transform`, with its departure board.
    #[allow(clippy::too_many_arguments)]
    fn add_shelter(
        &mut self,
        scene: &mut Scene,
        part: &mut impl FnMut(&mut Scene, Mat4, usize, usize, bool) -> Result<usize>,
        transform: Mat4,
        meshes: &Meshes,
        materials: &Materials,
        (boards_root, text_material, font): (usize, usize, usize),
        random: &mut Random,
    ) -> Result<()> {
        part(scene, transform, meshes.shelter_roof, materials.metal, true)?;
        let board = part(scene, transform, meshes.board, materials.metal, true)?;
        let uniforms = scene.get_node_mut(board).unwrap().uniforms_mut();
        uniforms.set("tint", DARK);
        let glass = [
            transform,
            transform * Mat4::from_translation(Vec3::new(-1.975, 0.0, 0.0)),
            transform * Mat4::from_translation(Vec3::new(1.975, 0.0, 0.0)),
        ];
        for (k, glass) in glass.into_iter().enumerate() {
            let mesh = if k == 0 {
                meshes.shelter_back
            } else {
                meshes.shelter_side
            };
            let node = part(scene, glass, mesh, materials.metal, false)?;
            let n = scene.get_node_mut(node).unwrap();
            n.set_transparent(true);
            let uniforms = n.uniforms_mut();
            uniforms.set("tint", Vec3::new(0.55, 0.75, 0.8));
            uniforms.set("reflectivity", 0.45f32);
            uniforms.set("transparency", 0.6f32);
        }

        // The board's face, readable from the street: the text's XY plane stood up facing +Y.
        let builder = TextBuilder::new(font)
            .height(BOARD_TEXT_HEIGHT)
            .align(HorizontalAlign::Center, VerticalAlign::Center);
        let text = Text::create(scene, boards_root, None, text_material, builder, "")?;
        let n = scene.get_node_mut(text.get_node()).unwrap();
        n.set_transform(
            transform
                * Mat4::from_translation(Vec3::new(0.0, 0.97, 2.235))
                * Mat4::from_angle_z(Rad(PI))
                * Mat4::from_angle_x(Rad(FRAC_PI_2)),
        );
        n.uniforms_mut().set("color", Vec4::from(BOARD_COLOR));
        let pick = |random: &mut Random, n: usize| (random.next() * n as f32) as usize % n;
        let period = 120 + 60 * pick(random, 8) as u32;
        self.boards.push(Board {
            text,
            line: 1 + pick(random, 40) as u32,
            destination: DESTINATIONS[pick(random, DESTINATIONS.len())],
            period,
            offset: pick(random, period as usize) as u32,
        });
        Ok(())
    }

    /// Billboards change colour every frame (and blink); boards count down every second.
    pub fn update(&mut self, scene: &mut Scene, time: f32) -> Result<()> {
        for &(panel, phase) in &self.billboards {
            let lit = (time * 0.7 + phase).fract() < 0.85;
            let colour = if lit {
                hue((time * 0.08 + phase).fract()) * 1.3
            } else {
                Vec3::new(0.0, 0.0, 0.0)
            };
            if let Some(node) = scene.get_node_mut(panel) {
                node.uniforms_mut().set("emissive", colour);
            }
        }
        let second = time.floor() as i64;
        if self.shown_second != Some(second) {
            self.shown_second = Some(second);
            for board in &mut self.boards {
                let left = board.period - (second as u32 + board.offset) % board.period;
                let text = format!(
                    "{:>2}  {:<9} {}:{:02}",
                    board.line,
                    board.destination,
                    left / 60,
                    left % 60
                );
                board.text.set_text(scene, &text)?;
            }
        }
        Ok(())
    }
}

/// Demo 9's regular font and text shader, added to the scene, and a material drawing with
/// them: the material and the font atlas.
fn text_material(scene: &mut Scene, assets: &dyn AssetsProvider) -> Result<(usize, usize)> {
    let font = scene.create_atlas_from_png(
        assets,
        "demo_009_text_regular_atlas.png",
        Some("demo_009_text_regular_atlas.atlas"),
        Some("Board font".into()),
        ColorSpace::Srgb,
    )?;
    let shader = scene.create_shader(
        Some("Board text".into()),
        &assets.get_asset("demo_009_text_shader.vert.spv")?,
        &assets.get_asset("demo_009_text_shader.frag.spv")?,
        ShaderUniformNames::matrices("model", "view", "proj").with_texture_sampler("font", None),
    )?;
    let material = create_text_material(scene, Some("Board text".into()), shader, font)?;
    Ok((material, font))
}

/// A bright colour of hue `h` (`0.0..1.0`), linear.
fn hue(h: f32) -> Vec3 {
    let channel = |offset: f32| {
        let x = ((h + offset).fract() * 6.0 - 3.0).abs() - 1.0;
        x.clamp(0.0, 1.0)
    };
    Vec3::new(channel(0.0), channel(2.0 / 3.0), channel(1.0 / 3.0))
}
