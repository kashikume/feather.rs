//! Demo 15: the city again, but every model is an OBJ and every texture is a PNG packed into
//! an atlas at build time (`tools/generate_demo_015_city_assets.py`). Geometry is denser than
//! demo 14 (recessed windows, richer people/trees). The vehicles are low-poly models imported
//! from an OBJ, with a texture of their own (`vehicles.png`).
//!
//! `CityAssetsDemo::with_options` builds a bigger or busier city, for demo 26 (the city
//! benchmark): the static city repeated in tiles, more cars and people, cars recreated as they
//! come back, shadows and culling switched, vehicles with see-through windows and an
//! interior (`interiors`), and rooms behind the buildings' windows (`rooms`).

mod ground;
mod interiors;
mod rooms;
mod traffic;

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use anyhow::{anyhow, Result};
use cgmath::{InnerSpace, Rad};
use winit::event::MouseButton;

use feather::assetsprovider::AssetsProvider;
use feather::math::{Mat4, Point3, Vec2, Vec3};
use feather::scene::Scene;
use feather::shadow::ShadowLight;

use super::random::Random;
use super::testapp::Demo;
use traffic::{signal, Axis, Car, Lane, Signal, Traffic, LANE_LENGTH};

/// Blocks along each side of one tile of the city (the generated static city).
pub(super) const BLOCKS: usize = 5;
pub(super) const PITCH: f32 = 50.0;
pub(super) const BLOCK: f32 = 36.0;
pub(super) const ROAD_HALF: f32 = 3.5;
pub(super) const SIDEWALK: f32 = 3.5;
pub(super) const CURB: f32 = 0.15;
const LANE_OFFSET: f32 = 1.75;
const ROUTE_HALF: f32 = 75.0;
const ROUTE_CORNER: f32 = 2.5;
const CAMERA_HEIGHT: f32 = 4.5;
const CAMERA_SPEED: f32 = 7.0;

const SHADOW_RADIUS: f32 = 75.0;
pub(super) const SHADOW_MAP_SIZE: u32 = 4096;
/// The sky dome's radius, the cameras' far plane and the fog's density (as in the scene file)
/// for one tile; a city of more tiles scales them.
const SKY_RADIUS: f32 = 480.0;
const FAR: f32 = 520.0;
const FOG_DENSITY: f32 = 0.0055;

const MAX_STEP: f32 = 1.0 / 30.0;

const LENS_HEIGHTS: [f32; 3] = [3.44, 3.1, 2.76];
const LENS_FRONT: f32 = 0.15;

/// The centre line of street `k` (`0..=blocks`) of a city `blocks` blocks wide.
pub(super) fn street(blocks: usize, k: usize) -> f32 {
    (k as f32 - blocks as f32 / 2.0) * PITCH
}

/// The centre of block `i` (`0..blocks`) of a city `blocks` blocks wide.
pub(super) fn block_centre(blocks: usize, i: usize) -> f32 {
    (i as f32 + 0.5 - blocks as f32 / 2.0) * PITCH
}

/// What `CityAssetsDemo::with_options` builds. The default is demo 15's city.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CityOptions {
    /// The static city (5×5 blocks) is repeated `tiles × tiles` times; streets, cars, people
    /// and lamps cover the whole of it.
    pub tiles: usize,
    /// Cars per `LANE_LENGTH` (the length of a one-tile city's lanes) of lane.
    pub cars_per_tile_lane: f32,
    pub people_per_block: usize,
    /// A car leaving the end of its lane gets a new node (the old one removed) instead of
    /// only being moved back.
    pub recreate_cars: bool,
    /// Vehicles with see-through windows, an interior, a driver and passengers (`interiors`),
    /// from demo 26's scene file instead of demo 15's.
    pub interiors: bool,
    /// Rooms behind the buildings' windows (interior mapping) and a few real shops along the
    /// Street camera's routes (`rooms`), from demo 26's scene file.
    pub rooms: bool,
}

impl Default for CityOptions {
    fn default() -> Self {
        Self {
            tiles: 1,
            cars_per_tile_lane: 6.0,
            people_per_block: 5,
            recreate_cars: false,
            interiors: false,
            rooms: false,
        }
    }
}

/// The scene files: demo 15's, and demo 26's (demo 15's with the vehicles' interiors and the
/// buildings' rooms).
const SCENE_FILE: &str = "demo_015_city_scene.json";
const INTERIORS_SCENE_FILE: &str = "demo_026_city_benchmark_scene.json";

/// A vehicle model: its mesh, its length (as the importer prints it), how often it comes up
/// (the weights add up to 1) and the colours its body is painted in (sRGB; the first is the
/// model's own).
struct CarModel {
    mesh: &'static str,
    length: f32,
    weight: f32,
    paints: &'static [[f32; 3]],
}

const MILK_WHITE: [f32; 3] = [0.94, 0.92, 0.88];
const SILVER: [f32; 3] = [0.74, 0.76, 0.79];
const NAVY: [f32; 3] = [0.08, 0.13, 0.36];
const SKY_BLUE: [f32; 3] = [0.60, 0.80, 0.93];
const RED_ORANGE: [f32; 3] = [0.93, 0.32, 0.17];
const PINK: [f32; 3] = [0.95, 0.68, 0.72];
const MINT: [f32; 3] = [0.52, 0.80, 0.66];
const YELLOW: [f32; 3] = [0.97, 0.82, 0.30];
const RED: [f32; 3] = [0.78, 0.12, 0.16];
const GREEN: [f32; 3] = [0.16, 0.42, 0.30];
const CHARCOAL: [f32; 3] = [0.16, 0.16, 0.18];

const CAR_MODELS: [CarModel; 8] = [
    CarModel {
        mesh: "hatchback_mesh",
        length: 3.82,
        weight: 0.2,
        paints: &[SKY_BLUE, PINK, YELLOW, MINT, RED_ORANGE],
    },
    CarModel {
        mesh: "sedan_mesh",
        length: 5.10,
        weight: 0.2,
        paints: &[NAVY, RED, CHARCOAL, GREEN, SILVER],
    },
    CarModel {
        mesh: "suv_mesh",
        length: 4.65,
        weight: 0.14,
        paints: &[RED_ORANGE, MINT, YELLOW, NAVY, MILK_WHITE],
    },
    CarModel {
        mesh: "van_mesh",
        length: 5.05,
        weight: 0.12,
        paints: &[MILK_WHITE, SILVER, SKY_BLUE],
    },
    CarModel {
        mesh: "delivery_mesh",
        length: 4.76,
        weight: 0.1,
        paints: &[PINK, MINT, YELLOW, SKY_BLUE],
    },
    CarModel {
        mesh: "truck_mesh",
        length: 9.59,
        weight: 0.1,
        paints: &[[0.20, 0.20, 0.36], RED, GREEN, MILK_WHITE],
    },
    CarModel {
        mesh: "pickup_mesh",
        length: 4.81,
        weight: 0.08,
        paints: &[MILK_WHITE, SILVER],
    },
    CarModel {
        mesh: "bus_mesh",
        length: 7.67,
        weight: 0.06,
        paints: &[[0.97, 0.63, 0.12]],
    },
];

/// An sRGB colour as the linear `tint` the shader multiplies the texture with.
fn linear(srgb: [f32; 3]) -> Vec3 {
    Vec3::new(srgb[0].powf(2.2), srgb[1].powf(2.2), srgb[2].powf(2.2))
}

pub(super) struct Person {
    body: usize,
    legs: [usize; 2],
    centre: Vec2,
    half: f32,
    distance: f32,
    speed: f32,
    direction: f32,
    height: f32,
}

/// Demo 15: same busy city as demo 14, loaded from OBJ meshes and a PNG atlas.
pub struct CityAssetsDemo {
    scene: Scene,
    options: CityOptions,
    /// Blocks along each side of the whole city: `BLOCKS * options.tiles`.
    blocks: usize,
    /// The `City` node: everything but the sky.
    city: usize,
    /// The shadow map's size, or no shadows.
    shadow_map_size: Option<u32>,
    /// Whether nodes are culled (`Node::set_culled`): new nodes get it too.
    culled: bool,
    /// For new cars' paints (`options.recreate_cars`).
    random: Random,
    /// The `Cars` node, the vehicles' meshes (`CAR_MODELS` order) and material, and each car's
    /// model.
    cars_group: usize,
    car_meshes: Vec<usize>,
    car_material: usize,
    car_kinds: Vec<usize>,
    /// The vehicles' interiors (`CityOptions::interiors`), and how many ride in each car.
    interiors: Option<interiors::CarInteriors>,
    car_riders: Vec<usize>,
    /// The shopkeepers in the shops (`CityOptions::rooms`).
    shopkeepers: usize,
    /// The cameras, in `View` order (named as the views in the scene file).
    cameras: [usize; View::ALL.len()],
    /// What the active camera shows.
    view: View,
    /// The car the `Chase` camera follows (an index into `traffic.cars`).
    chased: usize,
    /// Where the left button (or a finger) went down, while it is down.
    press: Option<(f32, f32)>,
    /// The shorter side of the window, in pixels: how far a tap may move is a part of it.
    window_side: f32,
    sky: usize,
    traffic: Traffic,
    car_nodes: Vec<usize>,
    people: Vec<Person>,
    lamps: Vec<([usize; 2], Axis, Mat4)>,
    last_time: Option<f32>,
}

/// The demo's cameras. A tap (or a click) switches to the next one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum View {
    /// Gliding through the streets, along `route`.
    Street,
    /// Fixed, above the intersection at the park.
    Crossroads,
    /// Behind a car, following it; another car each time.
    Chase,
    /// Circling high over the city.
    Above,
}

impl View {
    pub(super) const ALL: [View; 4] = [View::Street, View::Crossroads, View::Chase, View::Above];

    /// Also the camera's name in the scene file.
    pub(super) fn name(self) -> &'static str {
        match self {
            View::Street => "Street",
            View::Crossroads => "Crossroads",
            View::Chase => "Chase",
            View::Above => "Above",
        }
    }

    fn next(self) -> View {
        View::ALL[(self as usize + 1) % View::ALL.len()]
    }
}

/// How far a finger or the mouse may move between press and release for a tap, as a part of
/// the window's shorter side.
const TAP_SLOP: f32 = 0.04;
/// The `Chase` camera picks cars this near the middle of the city (along both axes), and
/// moves to another one when its car is past the edge of the city.
const CHASE_PICK: f32 = 80.0;
const CHASE_LEAVE: f32 = 125.0;
/// The `Above` camera's circle: radius, height and speed (radians per second).
const ABOVE_RADIUS: f32 = 95.0;
const ABOVE_HEIGHT: f32 = 60.0;
const ABOVE_SPEED: f32 = 0.05;

fn sun() -> Vec3 {
    Vec3::new(-0.52, -0.38, 0.62).normalize()
}

impl CityAssetsDemo {
    pub fn new(assets: &dyn AssetsProvider) -> Result<Self> {
        Self::with_random(assets, Random::from_seed(2024))
    }

    pub fn with_random(assets: &dyn AssetsProvider, random: Random) -> Result<Self> {
        Self::with_options(assets, random, CityOptions::default())
    }

    /// The city as `options` asks; `CityOptions::default()` gives demo 15's.
    pub fn with_options(
        assets: &dyn AssetsProvider,
        mut random: Random,
        options: CityOptions,
    ) -> Result<Self> {
        Ok(Self::with_options_timed(assets, &mut random, options)?.0)
    }

    /// The city as `options` asks, placed with `random` (which goes on for the caller), and the
    /// seconds taken loading the scene file (meshes, textures, shaders).
    pub(super) fn with_options_timed(
        assets: &dyn AssetsProvider,
        random: &mut Random,
        options: CityOptions,
    ) -> Result<(Self, f32)> {
        let start = std::time::Instant::now();
        let scene = if options.interiors || options.rooms {
            Scene::load(assets, INTERIORS_SCENE_FILE)?
        } else {
            Scene::load(assets, SCENE_FILE)?
        };
        let vehicles = match options.interiors {
            true => Some(interiors::load(assets)?),
            false => None,
        };
        let shops = match options.rooms {
            true => Some(rooms::load(assets)?),
            false => None,
        };
        let seconds = start.elapsed().as_secs_f32();
        let mut demo = Self::build(scene, random, options, vehicles.as_ref(), shops.as_ref())?;
        // New cars' paints (`CityOptions::recreate_cars`) from a generator of their own.
        demo.random = Random::from_seed((random.next() * u32::MAX as f32) as u32);
        Ok((demo, seconds))
    }

    /// Fills `scene` (demo 15's, as loaded) with the city.
    fn build(
        mut scene: Scene,
        random: &mut Random,
        options: CityOptions,
        vehicles: Option<&interiors::VehiclesData>,
        shops: Option<&rooms::ShopsData>,
    ) -> Result<Self> {
        let tiles = options.tiles.max(1);
        let options = CityOptions { tiles, ..options };
        let blocks = BLOCKS * tiles;
        let find = |what: &str, handle: Option<usize>| {
            handle.ok_or_else(|| anyhow!("the scene has no {what}"))
        };
        let city = find("node `City`", scene.find_node("City"))?;
        let sky = find("node `Sky`", scene.find_node("Sky"))?;
        let mut cameras = [0; View::ALL.len()];
        for (camera, view) in cameras.iter_mut().zip(View::ALL) {
            *camera = scene
                .find_camera(view.name())
                .ok_or_else(|| anyhow!("the scene has no camera `{}`", view.name()))?;
        }
        scene.set_active_camera(cameras[View::Street as usize])?;
        let statics = find("node `Static`", scene.find_node("Static"))?;
        if tiles > 1 {
            let scale = tiles as f32;
            for &camera in &cameras {
                scene.get_camera_mut(camera).unwrap().set_far(FAR * scale);
            }
            scene
                .get_node_mut(city)
                .unwrap()
                .uniforms_mut()
                .set("fogDensity", FOG_DENSITY / scale);
        }

        scene
            .get_node_mut(sky)
            .unwrap()
            .uniforms_mut()
            .set("sunDirection", sun());
        scene
            .get_node_mut(city)
            .unwrap()
            .uniforms_mut()
            .set("sunDirection", sun());

        let material = |scene: &Scene, name: &str| -> Result<usize> {
            scene
                .find_material(name)
                .ok_or_else(|| anyhow!("the scene has no material `{name}`"))
        };
        let mesh = |scene: &Scene, name: &str| -> Result<usize> {
            scene
                .find_mesh(name)
                .ok_or_else(|| anyhow!("the scene has no mesh `{name}`"))
        };

        let facade_tints = [
            ("glass_facade", Vec3::new(1.0, 1.0, 1.0)),
            ("brick_facade", Vec3::new(1.0, 0.92, 0.85)),
            ("concrete_facade", Vec3::new(0.95, 0.97, 1.0)),
            ("stone_facade", Vec3::new(1.0, 0.96, 0.9)),
        ];
        // The generated city is one tile; a bigger city repeats it, a tile's width apart.
        let tile_width = BLOCKS as f32 * PITCH;
        let mut tile_nodes = Vec::new();
        for i in 0..tiles {
            for j in 0..tiles {
                let node = if tiles == 1 {
                    statics
                } else {
                    let node = scene.create_node(Some(format!("Tile {i} {j}")), statics)?;
                    let offset = |k: usize| (k as f32 - (tiles - 1) as f32 / 2.0) * tile_width;
                    scene
                        .get_node_mut(node)
                        .unwrap()
                        .set_transform(Mat4::from_translation(Vec3::new(
                            offset(i),
                            offset(j),
                            0.0,
                        )));
                    node
                };
                tile_nodes.push(node);
            }
        }
        // The shopkeepers' shirts and heights from a generator of their own, so the rest of the
        // city is placed the same with rooms or without.
        let mut shop_random = Random::from_seed(77);
        let mut shopkeepers = 0;
        for &tile in &tile_nodes {
            for (name, tint) in facade_tints {
                let node = scene.create_node(Some(name.to_string()), tile)?;
                let facade = rooms::facade_mesh(name, shops.is_some());
                scene.node_set_mesh(node, mesh(&scene, &facade)?)?;
                scene.node_set_material(node, material(&scene, name)?)?;
                let n = scene.get_node_mut(node).unwrap();
                n.set_casts_shadow(true);
                n.uniforms_mut().set("tint", tint);
            }
            if let Some(shops) = shops {
                let styles: Vec<&str> = facade_tints.iter().map(|(name, _)| *name).collect();
                shopkeepers += rooms::add_tile(&mut scene, tile, &styles, shops, &mut shop_random)?;
            }
            Self::add_static(&mut scene, tile, tiles == 1)?;
        }
        if tiles > 1 {
            // One ground for the whole city (see `ground`).
            let far = (blocks as f32 * PITCH + (LANE_LENGTH - BLOCKS as f32 * PITCH)) / 2.0;
            let grass_half = 600.0 + (tiles - 1) as f32 * tile_width / 2.0;
            for (name, built, material_name) in [
                ("Roads", ground::roads(blocks, far), "road"),
                (
                    "Intersections",
                    ground::intersections(blocks),
                    "intersection",
                ),
                ("Grass", ground::grass(grass_half), "grass"),
            ] {
                let mesh = built.build(&mut scene, &format!("city {name}"))?;
                let node = scene.create_node(Some(name.to_string()), statics)?;
                scene.node_set_mesh(node, mesh)?;
                scene.node_set_material(node, material(&scene, material_name)?)?;
                scene.get_node_mut(node).unwrap().set_casts_shadow(true);
            }
        }

        let car_meshes = CAR_MODELS
            .iter()
            .map(|model| mesh(&scene, model.mesh))
            .collect::<Result<Vec<usize>>>()?;
        let car_material = material(&scene, "vehicles")?;
        let interiors = match vehicles {
            Some(vehicles) => {
                let names: Vec<&str> = CAR_MODELS
                    .iter()
                    .map(|model| model.mesh.trim_end_matches("_mesh"))
                    .collect();
                Some(interiors::CarInteriors::new(&scene, vehicles, &names)?)
            }
            None => None,
        };
        let cars_group = scene.create_node(Some("Cars".into()), city)?;

        let mut demo = Self {
            scene,
            options,
            blocks,
            city,
            shadow_map_size: Some(SHADOW_MAP_SIZE),
            culled: true,
            random: Random::from_seed(1),
            cars_group,
            car_meshes,
            car_material,
            car_kinds: Vec::new(),
            interiors,
            car_riders: Vec::new(),
            shopkeepers,
            cameras,
            view: View::Street,
            chased: 0,
            press: None,
            window_side: 768.0,
            sky,
            traffic: Traffic {
                lanes: Vec::new(),
                cars: Vec::new(),
            },
            car_nodes: Vec::new(),
            people: Vec::new(),
            lamps: Vec::new(),
            last_time: None,
        };
        demo.add_lamps()?;
        demo.add_traffic(random)?;
        demo.add_people(random)?;
        demo.update(0.0)?;
        Ok(demo)
    }

    /// The tile's static parts but the facades: roofs, streets, trees, poles; and the roads,
    /// intersections and grass with `ground` (see `ground` for when not).
    fn add_static(scene: &mut Scene, tile: usize, ground: bool) -> Result<()> {
        let material = |scene: &Scene, name: &str| -> Result<usize> {
            scene
                .find_material(name)
                .ok_or_else(|| anyhow!("the scene has no material `{name}`"))
        };
        let mesh = |scene: &Scene, name: &str| -> Result<usize> {
            scene
                .find_mesh(name)
                .ok_or_else(|| anyhow!("the scene has no mesh `{name}`"))
        };
        for (node_name, mesh_name, material_name) in [
            ("Roofs", "roofs_mesh", "roof"),
            ("Roads", "roads_mesh", "road"),
            ("Intersections", "intersections_mesh", "intersection"),
            ("Crosswalks", "crosswalks_mesh", "crosswalk"),
            ("Sidewalks", "sidewalks_mesh", "sidewalk"),
            ("Curbs", "curbs_mesh", "concrete"),
            ("Grass", "grass_mesh", "grass"),
            ("Tree trunks", "tree_trunks_mesh", "bark"),
            ("Tree tops", "tree_tops_mesh", "leaves"),
            ("Poles", "poles_mesh", "metal"),
            ("Traffic lights", "traffic_lights_mesh", "signal"),
        ] {
            if !ground && ["Roads", "Intersections", "Grass"].contains(&node_name) {
                continue;
            }
            let node = scene.create_node(Some(node_name.to_string()), tile)?;
            scene.node_set_mesh(node, mesh(scene, mesh_name)?)?;
            scene.node_set_material(node, material(scene, material_name)?)?;
            scene.get_node_mut(node).unwrap().set_casts_shadow(true);
        }
        Ok(())
    }

    /// Traffic-light lamp discs, one per approach, driven every frame.
    fn add_lamps(&mut self) -> Result<()> {
        let city = self.city;
        let lamp_mesh = self
            .scene
            .find_mesh("lamp_mesh")
            .ok_or_else(|| anyhow!("the scene has no mesh `lamp_mesh`"))?;
        let metal = self
            .scene
            .find_material("metal")
            .ok_or_else(|| anyhow!("the scene has no material `metal`"))?;
        for k in 0..=self.blocks {
            let s = street(self.blocks, k);
            for l in 0..=self.blocks {
                let t = street(self.blocks, l);
                for (corner, axis, facing) in [
                    ((-1.0, -1.0), Axis::X, PI),
                    ((1.0, 1.0), Axis::X, 0.0),
                    ((1.0, -1.0), Axis::Y, -FRAC_PI_2),
                    ((-1.0, 1.0), Axis::Y, FRAC_PI_2),
                ] {
                    let base = Vec3::new(
                        s + corner.0 * (ROAD_HALF + 1.0),
                        t + corner.1 * (ROAD_HALF + 1.0),
                        CURB,
                    );
                    let head = Mat4::from_translation(base) * Mat4::from_angle_z(Rad(facing));
                    // Two discs: red and yellow light together before green.
                    let mut lamps = [0; 2];
                    for lamp in &mut lamps {
                        *lamp = self.scene.create_node(None, city)?;
                        self.scene.node_set_mesh(*lamp, lamp_mesh)?;
                        self.scene.node_set_material(*lamp, metal)?;
                        self.scene
                            .get_node_mut(*lamp)
                            .unwrap()
                            .set_casts_shadow(true);
                    }
                    self.lamps.push((lamps, axis, head));
                }
            }
        }
        Ok(())
    }

    fn add_traffic(&mut self, random: &mut Random) -> Result<()> {
        let blocks = self.blocks;
        let crossings: Vec<f32> = (0..=blocks).map(|k| street(blocks, k)).collect();
        let stop_back = ROAD_HALF + 3.6;
        // As long as the city is wide, and 110 m more (`LANE_LENGTH` for one tile).
        let length = blocks as f32 * PITCH + (LANE_LENGTH - BLOCKS as f32 * PITCH);
        for k in 0..=blocks {
            let s = street(blocks, k);
            for (axis, offset, direction) in [
                (Axis::X, s - LANE_OFFSET, 1.0),
                (Axis::X, s + LANE_OFFSET, -1.0),
                (Axis::Y, s + LANE_OFFSET, 1.0),
                (Axis::Y, s - LANE_OFFSET, -1.0),
            ] {
                self.traffic.lanes.push(Lane::new(
                    axis, offset, direction, &crossings, stop_back, length,
                ));
            }
        }

        let count = (self.options.cars_per_tile_lane * length / LANE_LENGTH)
            .round()
            .max(1.0) as usize;
        let spacing = length / count as f32;
        for lane in 0..self.traffic.lanes.len() {
            for c in 0..count {
                let distance = c as f32 * spacing + random.range(0.0, (spacing - 15.0).max(0.0));
                let mut pick = random.next();
                let kind = CAR_MODELS
                    .iter()
                    .position(|model| {
                        pick -= model.weight;
                        pick < 0.0
                    })
                    .unwrap_or(0);
                let model = &CAR_MODELS[kind];
                // Buses and trucks drive slower.
                let cruise = random.range(8.0, 13.0) * if model.length > 7.0 { 0.8 } else { 1.0 };
                self.traffic.cars.push(Car {
                    lane,
                    distance,
                    length: model.length,
                    speed: cruise * 0.5,
                    cruise,
                });
                let (node, riders) = self.create_car_node(kind, random)?;
                self.car_kinds.push(kind);
                self.car_nodes.push(node);
                self.car_riders.push(riders);
            }
        }
        Ok(())
    }

    /// A node for a car of model `kind`, in one of its paints; with `interiors`, its interior,
    /// glass and riders as children. Gives the node and how many ride in it.
    fn create_car_node(&mut self, kind: usize, random: &mut Random) -> Result<(usize, usize)> {
        let model = &CAR_MODELS[kind];
        let node = self.scene.create_node(None, self.cars_group)?;
        let body = match &self.interiors {
            Some(interiors) => interiors.body(kind),
            None => self.car_meshes[kind],
        };
        self.scene.node_set_mesh(node, body)?;
        self.scene.node_set_material(node, self.car_material)?;
        let paint =
            model.paints[(random.next() * model.paints.len() as f32) as usize % model.paints.len()];
        let n = self.scene.get_node_mut(node).unwrap();
        n.set_casts_shadow(true);
        n.set_culled(self.culled);
        n.uniforms_mut().set("tint", linear(paint));
        let riders = match &self.interiors {
            Some(interiors) => {
                interiors
                    .dress(&mut self.scene, node, kind, random, self.culled)?
                    .people
            }
            None => 0,
        };
        Ok((node, riders))
    }

    fn add_people(&mut self, random: &mut Random) -> Result<()> {
        let city = self.city;
        let blocks = self.blocks;
        let body = self
            .scene
            .find_mesh("person_mesh")
            .ok_or_else(|| anyhow!("the scene has no mesh `person_mesh`"))?;
        let leg = self
            .scene
            .find_mesh("leg_mesh")
            .ok_or_else(|| anyhow!("the scene has no mesh `leg_mesh`"))?;
        let person_material = self
            .scene
            .find_material("person")
            .ok_or_else(|| anyhow!("the scene has no material `person`"))?;
        let group = self.scene.create_node(Some("People".into()), city)?;
        let shirts = [
            Vec3::new(0.8, 0.1, 0.1),
            Vec3::new(0.1, 0.3, 0.8),
            Vec3::new(0.95, 0.95, 0.95),
            Vec3::new(0.1, 0.1, 0.1),
            Vec3::new(0.9, 0.75, 0.1),
            Vec3::new(0.2, 0.6, 0.3),
            Vec3::new(0.6, 0.3, 0.7),
            Vec3::new(0.15, 0.55, 0.65),
        ];
        for bi in 0..blocks {
            for bj in 0..blocks {
                for _ in 0..self.options.people_per_block {
                    let node = self.scene.create_node(None, group)?;
                    self.scene.node_set_mesh(node, body)?;
                    self.scene.node_set_material(node, person_material)?;
                    let shirt =
                        shirts[(random.next() * shirts.len() as f32) as usize % shirts.len()];
                    let n = self.scene.get_node_mut(node).unwrap();
                    n.set_casts_shadow(true);
                    n.uniforms_mut().set("tint", shirt);
                    let mut legs = [0; 2];
                    for leg_node in &mut legs {
                        *leg_node = self.scene.create_node(None, node)?;
                        self.scene.node_set_mesh(*leg_node, leg)?;
                        self.scene.node_set_material(*leg_node, person_material)?;
                        self.scene
                            .get_node_mut(*leg_node)
                            .unwrap()
                            .set_casts_shadow(true);
                    }
                    let half = BLOCK / 2.0 + SIDEWALK / 2.0 + random.range(-1.2, 0.5);
                    self.people.push(Person {
                        body: node,
                        legs,
                        centre: Vec2::new(block_centre(blocks, bi), block_centre(blocks, bj)),
                        half,
                        distance: random.range(0.0, 8.0 * half),
                        speed: random.range(1.1, 1.6),
                        direction: if random.next() < 0.5 { 1.0 } else { -1.0 },
                        height: random.range(0.92, 1.08),
                    });
                }
            }
        }
        Ok(())
    }

    /// Moves everything on by `dt` seconds; returns the cars that left the end of their lane
    /// (and came back at its start).
    fn simulate(&mut self, time: f32, dt: f32) -> Vec<usize> {
        let before: Vec<f32> = self.traffic.cars.iter().map(|car| car.distance).collect();
        self.traffic.step(time, dt);
        let wrapped = self
            .traffic
            .cars
            .iter()
            .zip(before)
            .enumerate()
            .filter(|(_, (car, before))| car.distance < *before)
            .map(|(index, _)| index)
            .collect();
        for person in &mut self.people {
            let loop_length = 8.0 * person.half;
            person.distance =
                (person.distance + person.speed * dt * person.direction).rem_euclid(loop_length);
        }
        wrapped
    }

    /// Gives car `index` a new node, in a new paint, removing its old one.
    fn recreate_car(&mut self, index: usize) -> Result<()> {
        self.scene.remove_node(self.car_nodes[index])?;
        let mut random = std::mem::replace(&mut self.random, Random::from_seed(1));
        let created = self.create_car_node(self.car_kinds[index], &mut random);
        self.random = random;
        (self.car_nodes[index], self.car_riders[index]) = created?;
        Ok(())
    }

    fn place(&mut self, time: f32) {
        for (car, &node) in self.traffic.cars.iter().zip(&self.car_nodes) {
            let lane = &self.traffic.lanes[car.lane];
            let (x, y, heading) = lane.place(car.distance - car.length / 2.0);
            self.scene.get_node_mut(node).unwrap().set_transform(
                Mat4::from_translation(Vec3::new(x, y, 0.0)) * Mat4::from_angle_z(Rad(heading)),
            );
        }

        for person in &self.people {
            let (p, heading) = square_loop(person.half, person.distance);
            let heading = if person.direction > 0.0 {
                heading
            } else {
                heading + PI
            };
            let step = person.distance / 0.75 * PI;
            let swing = 0.45 * step.sin();
            let bob = 0.03 * step.sin().abs();
            let position = Vec3::new(person.centre.x + p.x, person.centre.y + p.y, CURB + bob);
            self.scene.get_node_mut(person.body).unwrap().set_transform(
                Mat4::from_translation(position)
                    * Mat4::from_angle_z(Rad(heading))
                    * Mat4::from_scale(person.height),
            );
            for (k, &leg) in person.legs.iter().enumerate() {
                let side = if k == 0 { -1.0 } else { 1.0 };
                self.scene.get_node_mut(leg).unwrap().set_transform(
                    Mat4::from_translation(Vec3::new(0.0, side * 0.09, 0.9 - bob))
                        * Mat4::from_angle_y(Rad(swing * side)),
                );
            }
        }

        const RED_GLOW: (usize, Vec3) = (0, Vec3::new(4.0, 0.2, 0.12));
        const YELLOW_GLOW: (usize, Vec3) = (1, Vec3::new(4.0, 2.6, 0.15));
        const GREEN_GLOW: (usize, Vec3) = (2, Vec3::new(0.15, 3.6, 0.8));
        for &(lamps, axis, head) in &self.lamps {
            // The second lamp is lit only with red and yellow together.
            let (first, second) = match signal(axis, time) {
                Signal::Red => (RED_GLOW, None),
                Signal::Yellow => (YELLOW_GLOW, None),
                Signal::Green => (GREEN_GLOW, None),
                Signal::RedYellow => (RED_GLOW, Some(YELLOW_GLOW)),
            };
            for (lamp, glow) in lamps.into_iter().zip([Some(first), second]) {
                let node = self.scene.get_node_mut(lamp).unwrap();
                node.set_visible(glow.is_some());
                if let Some((lens, colour)) = glow {
                    node.set_transform(
                        head * Mat4::from_translation(Vec3::new(
                            LENS_FRONT,
                            0.0,
                            LENS_HEIGHTS[lens],
                        )),
                    );
                    node.uniforms_mut().set("emissive", colour);
                }
            }
        }

        let scale = self.options.tiles as f32;
        let route_half = self.route_half();
        let distance = time * CAMERA_SPEED;
        let (eye, _) = route(route_half, distance);
        let (ahead, _) = route(route_half, distance + 18.0);
        let eye = Point3::new(eye.x, eye.y, CAMERA_HEIGHT);
        let target = Point3::new(ahead.x, ahead.y, CAMERA_HEIGHT - 1.2);
        self.set_view(View::Street, eye, target);

        // Behind the chased car, a little above it, looking ahead of it.
        let (x, y, _) = self.car_place(self.chased);
        if x.abs().max(y.abs()) > CHASE_LEAVE * scale {
            self.chased = self.pick_chased(self.chased);
        }
        let (x, y, heading) = self.car_place(self.chased);
        let forward = Vec3::new(heading.cos(), heading.sin(), 0.0);
        let back = self.traffic.cars[self.chased].length / 2.0 + 8.0;
        let car = Point3::new(x, y, 0.0);
        self.set_view(
            View::Chase,
            car - forward * back + Vec3::new(0.0, 0.0, 4.0),
            car + forward * 8.0 + Vec3::new(0.0, 0.0, 1.0),
        );

        let angle = time * ABOVE_SPEED;
        self.set_view(
            View::Above,
            Point3::new(
                ABOVE_RADIUS * scale * angle.cos(),
                ABOVE_RADIUS * scale * angle.sin(),
                ABOVE_HEIGHT * scale,
            ),
            Point3::new(0.0, 0.0, 0.0),
        );

        follow_active_camera(
            &mut self.scene,
            self.sky,
            SKY_RADIUS * scale,
            self.shadow_map_size,
        );
    }

    /// The `Street` camera's route: around the street nearest 75 m from the middle for every
    /// tile.
    fn route_half(&self) -> f32 {
        let tiles = self.options.tiles as f32;
        let k = (ROUTE_HALF * tiles / PITCH + self.blocks as f32 / 2.0).round();
        street(self.blocks, k as usize)
    }

    fn set_view(&mut self, view: View, eye: Point3, target: Point3) {
        self.scene
            .get_camera_mut(self.cameras[view as usize])
            .unwrap()
            .set_view(eye, target, Vec3::new(0.0, 0.0, 1.0));
    }

    /// The middle of car `index` on the ground, and its heading.
    fn car_place(&self, index: usize) -> (f32, f32, f32) {
        let car = &self.traffic.cars[index];
        self.traffic.lanes[car.lane].place(car.distance - car.length / 2.0)
    }

    /// The first car after `after` (going round) that is near the middle of the city.
    fn pick_chased(&self, after: usize) -> usize {
        let count = self.traffic.cars.len();
        (1..=count)
            .map(|k| (after + k) % count)
            .find(|&index| {
                let (x, y, _) = self.car_place(index);
                x.abs().max(y.abs()) < CHASE_PICK * self.options.tiles as f32
            })
            .unwrap_or(after)
    }

    /// Switches to the next camera; the `Chase` camera follows another car each time.
    pub(super) fn next_view(&mut self) -> Result<()> {
        self.show_view(self.view.next())
    }

    /// Switches to camera `view`; the `Chase` camera follows another car each time.
    pub(super) fn show_view(&mut self, view: View) -> Result<()> {
        self.view = view;
        if self.view == View::Chase {
            self.chased = self.pick_chased(self.chased);
        }
        self.scene
            .set_active_camera(self.cameras[self.view as usize])?;
        if let Some(time) = self.last_time {
            self.place(time);
        }
        Ok(())
    }
}

/// For demo 26 (the city benchmark).
impl CityAssetsDemo {
    pub(super) fn options(&self) -> CityOptions {
        self.options
    }

    /// Blocks along each side of the whole city.
    pub(super) fn blocks(&self) -> usize {
        self.blocks
    }

    /// The `City` node: everything but the sky.
    pub(super) fn city_node(&self) -> usize {
        self.city
    }

    pub(super) fn view(&self) -> View {
        self.view
    }

    pub(super) fn car_count(&self) -> usize {
        self.traffic.cars.len()
    }

    pub(super) fn people_count(&self) -> usize {
        self.people.len()
    }

    /// How many ride in the cars (drivers included); none without `CityOptions::interiors`.
    pub(super) fn riders_count(&self) -> usize {
        self.car_riders.iter().sum()
    }

    /// How many shopkeepers stand in the shops; none without `CityOptions::rooms`.
    pub(super) fn shopkeepers_count(&self) -> usize {
        self.shopkeepers
    }

    /// Draws shadows into a map of `size` texels square, or no shadows.
    pub(super) fn set_shadow_map_size(&mut self, size: Option<u32>) {
        self.shadow_map_size = size;
        if let Some(time) = self.last_time {
            self.place(time);
        }
    }

    /// Whether every node, and every node created later by the city, is culled
    /// (`Node::set_culled`).
    pub(super) fn set_culled(&mut self, culled: bool) {
        self.culled = culled;
        for node in self.scene.nodes.iter_mut() {
            node.set_culled(culled);
        }
    }
}

/// Puts the sky dome (`sky_radius`) around the scene's active camera and the shadows (a map of
/// `shadow_map_size`, or none) around what it sees, moving by whole texels.
fn follow_active_camera(
    scene: &mut Scene,
    sky: usize,
    sky_radius: f32,
    shadow_map_size: Option<u32>,
) {
    let Some(camera) = scene.active_camera() else {
        return;
    };
    let (eye, target) = (camera.get_eye_position(), camera.get_target_position());
    scene.get_node_mut(sky).unwrap().set_transform(
        Mat4::from_translation(Vec3::new(eye.x, eye.y, eye.z)) * Mat4::from_scale(sky_radius),
    );
    let Some(map_size) = shadow_map_size else {
        scene.set_shadow_light(None);
        return;
    };

    // Low cameras see the streets ahead of them; high ones the ground around their target.
    let forward = target - eye;
    let centre = if eye.z > 20.0 {
        target
    } else {
        eye + Vec3::new(forward.x, forward.y, 0.0).normalize() * (SHADOW_RADIUS * 0.45)
    };
    let centre = Point3::new(centre.x, centre.y, 6.0);
    scene.set_shadow_light(Some(ShadowLight::directional_snapped(
        -sun(),
        centre,
        SHADOW_RADIUS,
        map_size,
    )));
}

impl Demo for CityAssetsDemo {
    fn scene(&mut self) -> &mut Scene {
        &mut self.scene
    }

    fn update(&mut self, time: f32) -> Result<()> {
        let mut dt = (time - self.last_time.unwrap_or(time)).clamp(0.0, 0.5);
        self.last_time = Some(time);
        let mut t = time - dt;
        let mut wrapped = Vec::new();
        while dt > 0.0 {
            let step = dt.min(MAX_STEP);
            t += step;
            wrapped.extend(self.simulate(t, step));
            dt -= step;
        }
        if self.options.recreate_cars {
            wrapped.sort_unstable();
            wrapped.dedup();
            for index in wrapped {
                self.recreate_car(index)?;
            }
        }
        self.place(time);

        Ok(())
    }

    fn caption(&self) -> Option<&str> {
        Some(self.view.name())
    }

    fn on_resized(&mut self, width: u32, height: u32) -> Result<()> {
        self.window_side = width.min(height).max(1) as f32;
        Ok(())
    }

    /// A tap (or a click): press and release without moving far. Drags don't count.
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
            self.press = Some((x, y));
        } else if let Some((px, py)) = self.press.take() {
            if (x - px).hypot(y - py) <= TAP_SLOP * self.window_side {
                self.next_view()?;
            }
        }
        Ok(())
    }

    fn on_mouse_left(&mut self) -> Result<()> {
        // Touches end with the pointer leaving, after the release; a mouse leaving the window
        // while pressed shouldn't count as a tap later.
        self.press = None;
        Ok(())
    }
}

fn square_loop(half: f32, distance: f32) -> (Vec2, f32) {
    rounded_square(half, 1.0, distance)
}

fn route(half: f32, distance: f32) -> (Vec2, f32) {
    rounded_square(half, ROUTE_CORNER, distance)
}

fn rounded_square(half: f32, radius: f32, distance: f32) -> (Vec2, f32) {
    let straight = 2.0 * (half - radius);
    let arc = FRAC_PI_2 * radius;
    let side = straight + arc;
    let d = distance.rem_euclid(4.0 * side);
    let k = (d / side).floor() as i32;
    let local = d - k as f32 * side;
    let (p, heading) = if local < straight / 2.0 {
        (Vec2::new(local, -half), 0.0)
    } else if local < straight / 2.0 + arc {
        let a = (local - straight / 2.0) / radius;
        let c = Vec2::new(half - radius, -half + radius);
        (c + Vec2::new(a.sin(), -a.cos()) * radius, a)
    } else {
        (
            Vec2::new(half, -half + radius + (local - straight / 2.0 - arc)),
            FRAC_PI_2,
        )
    };
    let turn = k as f32 * FRAC_PI_2;
    let (s, c) = turn.sin_cos();
    let rotated = Vec2::new(p.x * c - p.y * s, p.x * s + p.y * c);
    (rotated, (heading + turn).rem_euclid(TAU))
}
