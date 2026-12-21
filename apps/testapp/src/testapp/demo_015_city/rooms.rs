//! Demo 26's buildings with rooms behind their windows (`CityOptions::rooms`), made by
//! `tools/building_interiors.py`:
//!
//! - every window is a pane of its own (`<style>_windows_mesh`), drawn by the window shader,
//!   which traces the view ray into a virtual room behind it (interior mapping): no geometry,
//!   only fragment work; the facades come without their panes (`<style>_facade_open_mesh`);
//! - a few ground-floor windows along the Street camera's routes are real shops: a room with
//!   shelves, goods, a counter and lights (`shops_mesh`), behind transparent glass
//!   (`shop_glass_mesh`), with a shopkeeper behind the counter (`city_shops.json`).

use anyhow::{anyhow, Result};
use cgmath::Rad;
use serde::Deserialize;

use feather::assetsprovider::AssetsProvider;
use feather::math::{Mat4, Vec3};
use feather::scene::Scene;
use feather::uniform::UniformValue;

use crate::testapp::random::Random;

/// Where a shopkeeper stands (in a tile's coordinates) and the way they face (radians from +x).
#[derive(Debug, Deserialize)]
pub(super) struct Shopkeeper {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub heading: f32,
}

#[derive(Debug, Deserialize)]
pub(super) struct ShopsData {
    pub shopkeepers: Vec<Shopkeeper>,
}

pub(super) fn load(assets: &dyn AssetsProvider) -> Result<ShopsData> {
    let bytes = assets.get_asset("city_shops.json")?;
    Ok(serde_json::from_slice(&bytes)?)
}

/// The facades' meshes with `rooms`: without their panes.
pub(super) fn facade_mesh(style_facade: &str, rooms: bool) -> String {
    if rooms {
        format!("{style_facade}_open_mesh")
    } else {
        format!("{style_facade}_mesh")
    }
}

/// The light in the shops (the city's sky and ground colours, which light what the sun
/// doesn't, set brighter on the shops' node).
const SHOP_SKY: Vec3 = Vec3::new(1.05, 1.02, 0.95);
const SHOP_GROUND: Vec3 = Vec3::new(0.85, 0.8, 0.72);

const SHIRTS: [Vec3; 5] = [
    Vec3::new(0.15, 0.35, 0.75),
    Vec3::new(0.8, 0.15, 0.12),
    Vec3::new(0.2, 0.55, 0.3),
    Vec3::new(0.95, 0.95, 0.95),
    Vec3::new(0.85, 0.6, 0.1),
];

/// Adds to `tile` the panes of every style (`styles`: `glass_facade`, ...), the shops with their
/// glass and shopkeepers. Gives the number of shopkeepers.
pub(super) fn add_tile(
    scene: &mut Scene,
    tile: usize,
    styles: &[&str],
    shops: &ShopsData,
    random: &mut Random,
) -> Result<usize> {
    let mesh = |scene: &Scene, name: &str| -> Result<usize> {
        scene
            .find_mesh(name)
            .ok_or_else(|| anyhow!("the scene has no mesh `{name}`"))
    };
    let material = |scene: &Scene, name: &str| -> Result<usize> {
        scene
            .find_material(name)
            .ok_or_else(|| anyhow!("the scene has no material `{name}`"))
    };
    for style_facade in styles {
        let style = style_facade.trim_end_matches("_facade");
        let node = scene.create_node(Some(format!("{style} windows")), tile)?;
        scene.node_set_mesh(node, mesh(scene, &format!("{style}_windows_mesh"))?)?;
        scene.node_set_material(node, material(scene, &format!("{style}_windows"))?)?;
        scene.get_node_mut(node).unwrap().set_casts_shadow(true);
    }

    let shop_node = {
        let node = scene.create_node(Some("Shops".into()), tile)?;
        scene.node_set_mesh(node, mesh(scene, "shops_mesh")?)?;
        scene.node_set_material(node, material(scene, "shop")?)?;
        let uniforms = scene.get_node_mut(node).unwrap().uniforms_mut();
        uniforms.set("skyColor", SHOP_SKY);
        uniforms.set("groundColor", SHOP_GROUND);
        node
    };
    let glass = scene.create_node(Some("Shop glass".into()), tile)?;
    scene.node_set_mesh(glass, mesh(scene, "shop_glass_mesh")?)?;
    scene.node_set_material(glass, material(scene, "shop_glass")?)?;
    {
        let node = scene.get_node_mut(glass).unwrap();
        node.set_transparent(true);
        node.uniforms_mut().set("tint", Vec3::new(0.9, 0.95, 0.96));
        node.uniforms_mut()
            .set("transparency", UniformValue::Float(0.7));
    }

    let body = mesh(scene, "person_mesh")?;
    let leg = mesh(scene, "leg_mesh")?;
    let person = material(scene, "person")?;
    for keeper in &shops.shopkeepers {
        let node = scene.create_node(None, shop_node)?;
        scene.node_set_mesh(node, body)?;
        scene.node_set_material(node, person)?;
        let shirt = SHIRTS[(random.next() * SHIRTS.len() as f32) as usize % SHIRTS.len()];
        let height = random.range(0.92, 1.06);
        {
            let n = scene.get_node_mut(node).unwrap();
            n.uniforms_mut().set("tint", shirt);
            n.set_transform(
                Mat4::from_translation(Vec3::new(keeper.x, keeper.y, keeper.z))
                    * Mat4::from_angle_z(Rad(keeper.heading))
                    * Mat4::from_scale(height),
            );
        }
        for side in [-1.0, 1.0] {
            let leg_node = scene.create_node(None, node)?;
            scene.node_set_mesh(leg_node, leg)?;
            scene.node_set_material(leg_node, person)?;
            scene
                .get_node_mut(leg_node)
                .unwrap()
                .set_transform(Mat4::from_translation(Vec3::new(0.0, side * 0.09, 0.9)));
        }
    }
    Ok(shops.shopkeepers.len())
}
