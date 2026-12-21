//! Vehicles with see-through windows and an interior, for demo 26 (`CityOptions::interiors`).
//!
//! Each vehicle comes from `tools/import_demo_015_city_vehicles.py` (see
//! `tools/vehicle_interiors.py`) as its body without the window faces (`<name>_open_mesh`), its
//! interior (`<name>_interior_mesh`: lining, floor, dashboard, seats, steering wheel, ...) and its
//! windows (`<name>_glass_front_mesh`, and `<name>_glass_rear_mesh` for most), listed in demo
//! 26's scene file; `city_vehicles.json` says where people sit. A car is its body's node with,
//! as children, the interior, the people and one node per glass part, drawn transparent.

use std::collections::BTreeMap;

use anyhow::{anyhow, Result};
use serde::Deserialize;

use feather::assetsprovider::AssetsProvider;
use feather::math::{Mat4, Vec3};
use feather::scene::Scene;

use super::{linear, Random};

/// Where people sit in the vehicles, as `tools/vehicle_interiors.py` writes it.
pub(super) const VEHICLES_FILE: &str = "city_vehicles.json";

#[derive(Clone, Debug, Deserialize)]
pub(super) struct Seat {
    pub x: f32,
    pub y: f32,
    /// The sitter's hip, above the ground.
    pub z: f32,
    pub driver: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub(super) struct VehicleData {
    /// The driver's seat first.
    pub seats: Vec<Seat>,
    /// The people's size in this vehicle.
    pub scale: f32,
    pub rear_glass: bool,
}

pub(super) type VehiclesData = BTreeMap<String, VehicleData>;

pub(super) fn load(assets: &dyn AssetsProvider) -> Result<VehiclesData> {
    let bytes = assets.get_asset(VEHICLES_FILE)?;
    Ok(serde_json::from_slice(&bytes)?)
}

/// What a car's windows look like: the front ones (windscreen and the front side windows) and
/// the rear ones. Colours are sRGB; `see_through` is how much of what is behind shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Glass {
    pub tint: [f32; 3],
    pub see_through: f32,
    pub reflectivity: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct GlassConfiguration {
    pub name: &'static str,
    pub front: Glass,
    pub rear: Glass,
    /// How often it comes up (the weights add up to 1).
    pub weight: f32,
    /// Also for buses and trucks.
    pub for_all: bool,
}

const CLEAR: Glass = Glass {
    tint: [0.92, 0.95, 0.95],
    see_through: 0.7,
    reflectivity: 0.55,
};
const LIGHT_TINT: Glass = Glass {
    tint: [0.62, 0.70, 0.78],
    see_through: 0.6,
    reflectivity: 0.6,
};

pub(super) const GLASS_CONFIGURATIONS: [GlassConfiguration; 5] = [
    GlassConfiguration {
        name: "clear",
        front: CLEAR,
        rear: CLEAR,
        weight: 0.4,
        for_all: true,
    },
    GlassConfiguration {
        name: "light tint",
        front: LIGHT_TINT,
        rear: LIGHT_TINT,
        weight: 0.25,
        for_all: true,
    },
    GlassConfiguration {
        name: "privacy",
        front: CLEAR,
        rear: Glass {
            tint: [0.12, 0.12, 0.13],
            see_through: 0.2,
            reflectivity: 0.6,
        },
        weight: 0.2,
        for_all: false,
    },
    GlassConfiguration {
        name: "green tint",
        front: Glass {
            tint: [0.60, 0.82, 0.66],
            see_through: 0.6,
            reflectivity: 0.6,
        },
        rear: Glass {
            tint: [0.60, 0.82, 0.66],
            see_through: 0.6,
            reflectivity: 0.6,
        },
        weight: 0.1,
        for_all: false,
    },
    GlassConfiguration {
        name: "mirrored",
        front: Glass {
            tint: [0.75, 0.60, 0.40],
            see_through: 0.35,
            reflectivity: 0.9,
        },
        rear: Glass {
            tint: [0.75, 0.60, 0.40],
            see_through: 0.35,
            reflectivity: 0.9,
        },
        weight: 0.05,
        for_all: false,
    },
];

/// Seat colours (sRGB): cars and vans, and the bus's.
const UPHOLSTERY: [[f32; 3]; 6] = [
    [0.25, 0.25, 0.27],
    [0.10, 0.10, 0.11],
    [0.72, 0.64, 0.52],
    [0.40, 0.26, 0.18],
    [0.20, 0.26, 0.40],
    [0.50, 0.12, 0.12],
];
const BUS_UPHOLSTERY: [[f32; 3]; 2] = [[0.20, 0.38, 0.28], [0.25, 0.38, 0.55]];

/// Shirt colours (linear), as the people on the pavements wear.
const SHIRTS: [[f32; 3]; 8] = [
    [0.8, 0.1, 0.1],
    [0.1, 0.3, 0.8],
    [0.95, 0.95, 0.95],
    [0.1, 0.1, 0.1],
    [0.9, 0.75, 0.1],
    [0.2, 0.6, 0.3],
    [0.6, 0.3, 0.7],
    [0.15, 0.55, 0.65],
];

/// What kind of vehicle, for who rides in it and its glass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Car,
    Van,
    Work,
    Bus,
}

impl Kind {
    fn of(name: &str) -> Kind {
        match name {
            "bus" => Kind::Bus,
            "van" => Kind::Van,
            "truck" | "delivery" | "pickup" => Kind::Work,
            _ => Kind::Car,
        }
    }

    /// How many ride in it, the driver included, at most `seats`.
    fn occupancy(self, seats: usize, random: &mut Random) -> usize {
        let r = random.next();
        let n = match self {
            // Mostly one or two.
            Kind::Car => match r {
                r if r < 0.45 => 1,
                r if r < 0.75 => 2,
                r if r < 0.9 => 3,
                _ => 4,
            },
            Kind::Van => 1 + (r * 3.0) as usize,
            Kind::Work => 1 + (r * 2.0) as usize,
            Kind::Bus => 6 + (r * seats.saturating_sub(5) as f32) as usize,
        };
        n.clamp(1, seats.max(1))
    }
}

struct Model {
    kind: Kind,
    open: usize,
    interior: usize,
    glass_front: usize,
    glass_rear: Option<usize>,
    seats: Vec<Seat>,
    scale: f32,
}

/// The car models' parts, in the order of the city's `CAR_MODELS`.
pub(super) struct CarInteriors {
    models: Vec<Model>,
    interior_material: usize,
    glass_material: usize,
    person_material: usize,
    driver_mesh: usize,
    passenger_mesh: usize,
}

/// What `CarInteriors::dress` gave a car.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Dressed {
    pub glass: &'static str,
    pub people: usize,
}

impl CarInteriors {
    /// `names`: the vehicles' names (`sedan`, ...) in `CAR_MODELS` order.
    pub(super) fn new(scene: &Scene, data: &VehiclesData, names: &[&str]) -> Result<Self> {
        let mesh = |name: &str| {
            scene
                .find_mesh(name)
                .ok_or_else(|| anyhow!("the scene has no mesh `{name}`"))
        };
        let material = |name: &str| {
            scene
                .find_material(name)
                .ok_or_else(|| anyhow!("the scene has no material `{name}`"))
        };
        let mut models = Vec::new();
        for name in names {
            let vehicle = data
                .get(*name)
                .ok_or_else(|| anyhow!("{VEHICLES_FILE} has no vehicle `{name}`"))?;
            models.push(Model {
                kind: Kind::of(name),
                open: mesh(&format!("{name}_open_mesh"))?,
                interior: mesh(&format!("{name}_interior_mesh"))?,
                glass_front: mesh(&format!("{name}_glass_front_mesh"))?,
                glass_rear: if vehicle.rear_glass {
                    Some(mesh(&format!("{name}_glass_rear_mesh"))?)
                } else {
                    None
                },
                seats: vehicle.seats.clone(),
                scale: vehicle.scale,
            });
        }
        Ok(Self {
            models,
            interior_material: material("vehicle_interior")?,
            glass_material: material("vehicle_glass")?,
            person_material: material("person")?,
            driver_mesh: mesh("seated_driver_mesh")?,
            passenger_mesh: mesh("seated_passenger_mesh")?,
        })
    }

    /// The body of a car of model `kind`: without its window faces.
    pub(super) fn body(&self, kind: usize) -> usize {
        self.models[kind].open
    }

    /// Gives `car` (a node with `body(kind)`) its interior, people and glass, with seat colours,
    /// riders and a glass configuration from `random`.
    pub(super) fn dress(
        &self,
        scene: &mut Scene,
        car: usize,
        kind: usize,
        random: &mut Random,
        culled: bool,
    ) -> Result<Dressed> {
        let model = &self.models[kind];
        let pick = |random: &mut Random, len: usize| (random.next() * len as f32) as usize % len;

        let upholstery = if model.kind == Kind::Bus {
            BUS_UPHOLSTERY[pick(random, BUS_UPHOLSTERY.len())]
        } else {
            UPHOLSTERY[pick(random, UPHOLSTERY.len())]
        };
        let interior = scene.create_node(None, car)?;
        scene.node_set_mesh(interior, model.interior)?;
        scene.node_set_material(interior, self.interior_material)?;
        let n = scene.get_node_mut(interior).unwrap();
        n.set_culled(culled);
        n.uniforms_mut().set("tint", linear(upholstery));

        // The driver, and passengers on seats picked at random.
        let riders = model.kind.occupancy(model.seats.len(), random);
        let mut free: Vec<usize> = (1..model.seats.len()).collect();
        let mut taken = vec![0];
        for _ in 1..riders {
            taken.push(free.swap_remove(pick(random, free.len())));
        }
        for &k in &taken {
            let seat = &model.seats[k];
            let person = scene.create_node(None, car)?;
            let mesh = if seat.driver {
                self.driver_mesh
            } else {
                self.passenger_mesh
            };
            scene.node_set_mesh(person, mesh)?;
            scene.node_set_material(person, self.person_material)?;
            let height = model.scale * (0.92 + 0.08 * random.next());
            let shirt = SHIRTS[pick(random, SHIRTS.len())];
            let n = scene.get_node_mut(person).unwrap();
            n.set_culled(culled);
            n.set_transform(
                Mat4::from_translation(Vec3::new(seat.x, seat.y, seat.z))
                    * Mat4::from_scale(height),
            );
            n.uniforms_mut().set("tint", Vec3::from(shirt));
        }

        let configuration = self.glass_configuration(model.kind, random);
        let parts = [
            Some((model.glass_front, configuration.front)),
            model.glass_rear.map(|mesh| (mesh, configuration.rear)),
        ];
        for (mesh, glass) in parts.into_iter().flatten() {
            let node = scene.create_node(None, car)?;
            scene.node_set_mesh(node, mesh)?;
            scene.node_set_material(node, self.glass_material)?;
            let n = scene.get_node_mut(node).unwrap();
            n.set_transparent(true);
            n.set_culled(culled);
            let uniforms = n.uniforms_mut();
            uniforms.set("tint", linear(glass.tint));
            uniforms.set("transparency", glass.see_through);
            uniforms.set("reflectivity", glass.reflectivity);
        }
        Ok(Dressed {
            glass: configuration.name,
            people: taken.len(),
        })
    }

    fn glass_configuration(&self, kind: Kind, random: &mut Random) -> &'static GlassConfiguration {
        let allowed = |c: &GlassConfiguration| c.for_all || !matches!(kind, Kind::Bus | Kind::Work);
        let total: f32 = GLASS_CONFIGURATIONS
            .iter()
            .filter(|c| allowed(c))
            .map(|c| c.weight)
            .sum();
        let mut pick = random.next() * total;
        for configuration in GLASS_CONFIGURATIONS.iter().filter(|c| allowed(c)) {
            pick -= configuration.weight;
            if pick < 0.0 {
                return configuration;
            }
        }
        &GLASS_CONFIGURATIONS[0]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn occupancy_stays_within_the_seats() {
        let mut random = Random::from_seed(7);
        for kind in [Kind::Car, Kind::Van, Kind::Work, Kind::Bus] {
            for seats in [2, 4, 5, 25] {
                for _ in 0..200 {
                    let n = kind.occupancy(seats, &mut random);
                    assert!((1..=seats).contains(&n), "{kind:?} {seats}: {n}");
                }
            }
        }
    }

    #[test]
    fn glass_weights_add_up_to_one() {
        let total: f32 = GLASS_CONFIGURATIONS.iter().map(|c| c.weight).sum();
        assert!((total - 1.0).abs() < 1e-5);
    }
}
