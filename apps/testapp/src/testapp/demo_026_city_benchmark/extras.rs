//! The benchmark's extras: scene parts demo 15 doesn't have, each loading a path of the
//! engine the city alone doesn't (see `doc/archive/done-city-benchmark-plan.md`, *More scene parts*):
//!
//! - street furniture, benches and bins, as separate static nodes: the cost per node;
//! - billboards showing pictures (screenshots of other demos, `billboards.png`) that change
//!   every few seconds, their brightness changing every frame: packing uniforms that change;
//! - glass bus shelters: transparent nodes to sort;
//! - a departure board on every shelter, one-mesh text changing every second;
//! - people standing: in twos and threes talking on the sidewalks (one group a block, by the
//!   buildings) and waiting in the bus shelters, posed by the standing and talking clips every
//!   frame: more bones to pose (the walkers stopping at shop windows are the city's,
//!   `CityOptions::behaviours`).
//!
//! (Cars getting new nodes as they come back, the fifth part, is the city's
//! `CityOptions::recreate_cars`.)

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use anyhow::{anyhow, Result};
use cgmath::Rad;

use feather::assetsprovider::AssetsProvider;
use feather::atlas::ColorSpace;
use feather::math::{Mat4, Vec2, Vec3, Vec4};
use feather::mesh::Mesh;
use feather::meshbuildercuboid::MeshBuilderCuboid;
use feather::scene::Scene;
use feather::shader::{ShaderUniformNames, TextureRectNames};
use feather::uniform::UniformValue;
use feather::vertex::Vertex;
use feather::text::{create_text_material, HorizontalAlign, Text, TextBuilder, VerticalAlign};

use super::super::demo_015_city::{block_centre, BLOCK, CURB, SIDEWALK};
use super::super::random::Random;
use super::super::walking::{Body, Clips, PersonMeshes};

/// From a block's centre to the furniture along the curb, and to the shelters.
const FURNITURE_DISTANCE: f32 = BLOCK / 2.0 + SIDEWALK - 0.6;
const SHELTER_DISTANCE: f32 = BLOCK / 2.0 + SIDEWALK - 1.3;
/// The departure boards' text height, in metres.
const BOARD_TEXT_HEIGHT: f32 = 0.2;
const BOARD_COLOR: [f32; 4] = [1.0, 0.62, 0.12, 1.0];
const DESTINATIONS: [&str; 8] = [
    "Centrum", "Dworzec", "Lotnisko", "Stadion", "Port", "Uczelnia", "Szpital", "Zoo",
];

/// From a block's centre to the groups talking: on the buildings' side of the sidewalk, which
/// the walkers keep off (`CityOptions::behaviours`).
const GROUP_DISTANCE: f32 = BLOCK / 2.0 + 0.75;
/// How far the people in a group stand from its middle.
const GROUP_RADIUS: f32 = 0.5;
/// The shirts of the people standing.
const SHIRTS: [Vec3; 6] = [
    Vec3::new(0.75, 0.15, 0.12),
    Vec3::new(0.12, 0.28, 0.7),
    Vec3::new(0.9, 0.9, 0.88),
    Vec3::new(0.2, 0.45, 0.25),
    Vec3::new(0.85, 0.6, 0.15),
    Vec3::new(0.35, 0.3, 0.55),
];

/// A person standing, talking or not.
struct Stander {
    body: Body,
    talking: bool,
    /// Seconds into their clip at time 0.
    offset: f32,
}

/// The pictures in `billboards.png` (a 4 × 3 grid, `tools/make_billboards.py`).
pub(super) const PICTURES: u32 = 12;
/// How long the next picture takes to wipe in, in seconds.
const WIPE: f32 = 0.6;

/// A billboard's picture node and what it shows when.
struct Billboard {
    picture: usize,
    /// `0.0..1.0`: where it is in its brightness pulse and its blinks.
    phase: f32,
    /// The first picture, the step to the next (prime to `PICTURES`, so every picture comes),
    /// and the seconds each is shown.
    first: u32,
    step: u32,
    period: f32,
}

impl Billboard {
    /// The picture shown at `time`, the next one and how far it has wiped in (`0.0..1.0`).
    fn slides(&self, time: f32) -> (u32, u32, f32) {
        let t = time + self.phase * self.period;
        let k = (t / self.period).floor().max(0.0) as u32;
        let slide = (self.first + k * self.step) % PICTURES;
        let next = (slide + self.step) % PICTURES;
        let into = t - k as f32 * self.period;
        let blend = ((into - (self.period - WIPE)) / WIPE).clamp(0.0, 1.0);
        (slide, next, blend)
    }

    /// The picture's brightness at `time`: a slow pulse, off for a moment now and then.
    fn brightness(&self, time: f32) -> f32 {
        if (time * 0.23 + self.phase).fract() > 0.985 {
            0.08
        } else {
            1.6 + 0.25 * (time * 2.1 + self.phase * 6.3).sin()
        }
    }
}

/// The extras, as built, with what changes every frame.
pub struct Extras {
    billboards: Vec<Billboard>,
    standing: Vec<Stander>,
    clips: Clips,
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
    /// The picture on both sides of the panel.
    billboard_picture: usize,
    shelter_roof: usize,
    shelter_back: usize,
    shelter_side: usize,
    board: usize,
}

impl Meshes {
    fn build(scene: &mut Scene) -> Result<Self> {
        let billboard_picture = scene.add_mesh(picture_mesh());
        let mut cuboid = |name: &str, x: (f32, f32), y: (f32, f32), z: (f32, f32)| {
            MeshBuilderCuboid::new_same_walls(x, y, z).build(scene, Some(name.to_string()))
        };
        Ok(Self {
            bench_base: cuboid("bench base", (-0.7, 0.7), (-0.15, 0.1), (0.0, 0.4))?,
            bench_seat: cuboid("bench seat", (-0.8, 0.8), (-0.25, 0.18), (0.4, 0.47))?,
            bin: cuboid("bin", (-0.22, 0.22), (-0.22, 0.22), (0.0, 0.85))?,
            billboard_pole: cuboid("billboard pole", (-0.07, 0.07), (-0.07, 0.07), (0.0, 2.3))?,
            billboard_panel: cuboid("billboard panel", (-1.2, 1.2), (-0.08, 0.08), (2.3, 3.8))?,
            billboard_picture,
            shelter_roof: cuboid("shelter roof", (-2.0, 2.0), (-0.95, 0.95), (2.45, 2.55))?,
            shelter_back: cuboid("shelter back", (-2.0, 2.0), (-0.95, -0.9), (0.0, 2.45))?,
            shelter_side: cuboid("shelter side", (-0.025, 0.025), (-0.9, 0.5), (0.0, 2.45))?,
            board: cuboid("board", (-0.9, 0.9), (0.9, 0.96), (2.05, 2.42))?,
        })
    }
}

/// The materials of the city (`demo_015_city_scene.json`) the extras use, and the
/// billboards' (made here, as the city's scene file has it with or without demo 26's parts).
struct Materials {
    metal: usize,
    concrete: usize,
    billboard: usize,
}

/// The pictures' face, on both sides of a billboard's panel, a little in front of it: 2.24 ×
/// 1.4 m (16:10), texture coordinates over the picture (v down), seen the right way round
/// from either side.
fn picture_mesh() -> Mesh {
    let (x, y, z0, z1) = (1.12, 0.085, 2.35, 3.75);
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    for (side, normal) in [(1.0, Vec3::new(0.0, 1.0, 0.0)), (-1.0, Vec3::new(0.0, -1.0, 0.0))] {
        let base = vertices.len() as u32;
        // Seen from the side the normal points to, the picture's left is at +X for the front
        // (+Y) and at -X for the back.
        let left = x * side;
        for (px, z, u, v) in [(left, z0, 0.0, 1.0), (-left, z0, 1.0, 1.0), (-left, z1, 1.0, 0.0), (left, z1, 0.0, 0.0)] {
            vertices.push(Vertex::new(Vec3::new(px, y * side, z), normal, Vec2::new(u, v)));
        }
        indices.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    Mesh::new(Some("billboard picture".into()), vertices, indices)
}

/// The billboards' material: the pictures from the city atlas, drawn by the billboard shader.
fn billboard_material(scene: &mut Scene, assets: &dyn AssetsProvider) -> Result<usize> {
    let pictures = scene
        .find_atlas("City")
        .and_then(|atlas| scene.get_atlas(atlas))
        .and_then(|atlas| atlas.get_texture("billboards"))
        .ok_or_else(|| anyhow!("the city atlas has no `billboards` picture"))?;
    let shader = scene.create_shader(
        Some("Billboard".into()),
        &assets.get_asset("demo_026_city_billboard_shader.vert.spv")?,
        &assets.get_asset("demo_026_city_billboard_shader.frag.spv")?,
        ShaderUniformNames::matrices("model", "view", "proj")
            .with_texture_sampler(
                "picture",
                Some(TextureRectNames::new("umin", "umax", "vmin", "vmax")),
            )
            .with_shadow("lightViewProj", "shadowMap"),
    )?;
    let material = scene.create_material(Some("billboard".into()), shader)?;
    scene
        .get_material_mut(material)
        .unwrap()
        .set_texture(Some(pictures));
    Ok(material)
}

/// The tint making metal nearly black: the billboards' panels and the departure boards.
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
            billboard: billboard_material(scene, assets)?,
        };
        let (text_material, font) = text_material(scene, assets)?;
        let boards_root = scene.create_root_node(Some("Boards".into()));
        let group = scene.create_node(Some("Extras".into()), city)?;
        let standing_group = scene.create_node(Some("Standing".into()), city)?;
        let person_meshes = PersonMeshes::find(scene)?;
        // Where the shelters are, for the people waiting in them.
        let mut shelters = Vec::new();

        let mut extras = Self {
            billboards: Vec::new(),
            standing: Vec::new(),
            clips: Clips::load(assets)?,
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
                    let picture = part(
                        scene,
                        billboard,
                        meshes.billboard_picture,
                        materials.billboard,
                        false,
                    )?;
                    // Which pictures, in what order and how fast, from its phase.
                    let phase = random.next();
                    let mut own = Random::from_seed((phase * u32::MAX as f32) as u32 | 1);
                    extras.billboards.push(Billboard {
                        picture,
                        phase,
                        first: (own.next() * PICTURES as f32) as u32 % PICTURES,
                        step: [1, 5, 7, 11][(own.next() * 4.0) as usize % 4],
                        period: own.range(6.0, 10.0),
                    });
                    if side == 0 {
                        let shelter = at(-6.0, SHELTER_DISTANCE);
                        shelters.push((shelter, turn));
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
        // People standing: a group a block talking, and some waiting in each shelter.
        let person = |extras: &mut Self,
                          scene: &mut Scene,
                          random: &mut Random,
                          at: Vec3,
                          heading: f32,
                          talking: bool|
         -> Result<()> {
            let shirt = SHIRTS[(random.next() * SHIRTS.len() as f32) as usize % SHIRTS.len()];
            let body = Body::build(scene, standing_group, &person_meshes, shirt)?;
            body.place(scene, at, heading, random.range(0.93, 1.07));
            extras.standing.push(Stander {
                body,
                talking,
                offset: random.range(0.0, 10.0),
            });
            Ok(())
        };
        for bi in 0..blocks {
            for bj in 0..blocks {
                let centre = Vec3::new(block_centre(blocks, bi), block_centre(blocks, bj), CURB);
                let side = (random.next() * 4.0) as usize % 4;
                let turn = [PI, -FRAC_PI_2, 0.0, FRAC_PI_2][side];
                // Off the shelter (side 0, at -8 to -4 m), the bins and benches.
                let along = match side {
                    0 => random.range(-2.0, 10.0),
                    _ => random.range(-10.0, 10.0),
                };
                let rotation = Mat4::from_angle_z(Rad(turn));
                let middle = centre + (rotation * Vec4::new(along, GROUP_DISTANCE, 0.0, 0.0)).truncate();
                let count = if random.next() < 0.5 { 2 } else { 3 };
                let start = random.range(0.0, TAU);
                for k in 0..count {
                    let angle = start + k as f32 * TAU / count as f32 + random.range(-0.3, 0.3);
                    let at = middle + Vec3::new(angle.cos(), angle.sin(), 0.0) * GROUP_RADIUS;
                    // Facing the middle, more or less.
                    let heading = angle + PI + random.range(-0.25, 0.25);
                    let talking = random.next() < 0.7;
                    person(&mut extras, scene, random, at, heading, talking)?;
                }
            }
        }
        for (shelter, turn) in shelters {
            let waiting = 1 + (random.next() * 3.0) as usize % 3;
            let mut along = random.range(-1.6, -0.9);
            for _ in 0..waiting {
                let at = (shelter * Vec4::new(along, random.range(-0.45, -0.2), 0.0, 1.0)).truncate();
                // Facing the street (the shelter's +Y), looking out for the bus.
                let heading = turn + FRAC_PI_2 + random.range(-0.5, 0.5);
                person(&mut extras, scene, random, at, heading, false)?;
                along += random.range(0.9, 1.3);
            }
        }
        if let Some(stander) = extras.standing.first() {
            stander.body.check(&extras.clips.stand)?;
            stander.body.check(&extras.clips.talk)?;
        }
        extras.update(scene, 0.0)?;
        Ok(extras)
    }

    /// The people standing (talking or waiting).
    pub fn standing_count(&self) -> usize {
        self.standing.len()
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

    /// Billboards change their brightness every frame and their picture every few seconds;
    /// boards count down every second; the people standing move a little, every frame.
    pub fn update(&mut self, scene: &mut Scene, time: f32) -> Result<()> {
        for stander in &self.standing {
            let clip = match stander.talking {
                true => &self.clips.talk,
                false => &self.clips.stand,
            };
            stander.body.pose(scene, &clip.sample(time + stander.offset))?;
        }
        for billboard in &self.billboards {
            let (slide, next, blend) = billboard.slides(time);
            if let Some(node) = scene.get_node_mut(billboard.picture) {
                let uniforms = node.uniforms_mut();
                uniforms.set("slide", UniformValue::Float(slide as f32));
                uniforms.set("next", UniformValue::Float(next as f32));
                uniforms.set("blend", UniformValue::Float(blend));
                uniforms.set("brightness", UniformValue::Float(billboard.brightness(time)));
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
    let font = scene.create_atlas_from_image(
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
