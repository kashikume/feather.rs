//! Levels of detail: simpler meshes standing in for a mesh when it is far from the camera.
//!
//! A mesh is drawn as it is from distance 0. An app may add levels to it, each another mesh of
//! the scene and the distance from which it is drawn instead (`Scene::mesh_add_lod`), and a
//! distance from which nothing is (`Scene::mesh_hide_from`), which also saves the CPU's work for
//! the nodes left out. Every node with the mesh follows; `Node::get_mesh` still gives the base
//! mesh, and the material is the node's at every level.
//!
//! The distance is from the camera's eye to the nearest point of the base mesh's box, in the
//! scene's units, times `Scene::set_lod_distance_scale`. In a mirror it is from the eye's
//! reflection: what looks small in the mirror is simple there. A shadow is cast by
//! the mesh the camera sees, and by nothing where nothing is drawn.
//!
//! Through an orthographic camera distance doesn't make things smaller, so everything is drawn
//! as it is. Levels are chosen anew every frame: they change at once, without blending.
//!
//! Culling and `Scene::raycast` use the base mesh, so a level should stay within its box.

use anyhow::{bail, Result};

use super::camera::Projection;
use super::math::{Mat4, Point3};
use super::mesh::Mesh;
use super::object::Object;
use super::scene::Scene;

/// A simpler mesh, and the distance it is drawn from (`Scene::mesh_add_lod`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeshLod {
    pub mesh: usize,
    pub distance: f32,
}

/// How far a level may reach out of its base mesh's box without a warning, as a part of the
/// box's largest side: simplified round shapes differ a little.
const BOX_SLACK: f32 = 0.05;

/// Where a view's levels of detail are measured from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LodView {
    pub eye: Point3,
    /// Multiplies every level's distance (`Scene::set_lod_distance_scale`).
    pub distance_scale: f32,
}

impl Mesh {
    /// The handle of the mesh to draw for this one, on a node with the global transform
    /// `model`; `None` when it is too far to be drawn.
    pub(crate) fn level_seen(&self, view: &LodView, model: &Mat4) -> Option<usize> {
        let base = Some(self.get_handle());
        if self.lods.is_empty() && self.hidden_from.is_none() {
            return base;
        }
        let Some(bounds) = self.get_bounds() else {
            return base;
        };
        let distance2 = bounds.distance2(view.eye, model);
        let reached = |distance: f32| distance2 >= (distance * view.distance_scale).powi(2);
        if self.hidden_from.is_some_and(reached) {
            return None;
        }
        let level = self.lods.iter().rev().find(|lod| reached(lod.distance));
        level.map_or(base, |lod| Some(lod.mesh))
    }
}

fn check_distance(distance: f32) -> Result<()> {
    if !(distance > 0.0 && distance.is_finite()) {
        bail!("the distance must be a number above 0, got {distance}");
    }
    Ok(())
}

impl Scene {
    /// Draws the mesh `lod` instead of `mesh` from `distance` away (see the `lod` module). A mesh
    /// may have any number of levels, added in any order; the farthest one reached is drawn.
    ///
    /// Fails when either mesh doesn't exist, the distance isn't a number above 0, another level
    /// has it, it is where `mesh` isn't drawn any more (`mesh_hide_from`), or when one of the two
    /// would be both a level and a mesh with levels.
    pub fn mesh_add_lod(&mut self, mesh: usize, lod: usize, distance: f32) -> Result<()> {
        check_distance(distance)?;
        let Some(base) = self.get_mesh(mesh) else {
            bail!("Mesh {mesh} not found");
        };
        let Some(level) = self.get_mesh(lod) else {
            bail!("Mesh {lod} not found");
        };
        if mesh == lod {
            bail!("mesh {mesh} can't be a level of itself");
        }
        if !level.lods.is_empty() || level.hidden_from.is_some() {
            bail!("mesh {lod} has levels of its own");
        }
        if self
            .meshes
            .iter()
            .any(|m| m.lods.iter().any(|l| l.mesh == mesh))
        {
            bail!("mesh {mesh} is a level of another mesh");
        }
        if base.lods.iter().any(|l| l.distance == distance) {
            bail!("mesh {mesh} has a level from {distance} already");
        }
        if let Some(hidden) = base.hidden_from.filter(|&hidden| distance >= hidden) {
            bail!("mesh {mesh} isn't drawn from {hidden}, so not at {distance}");
        }
        if let (Some(outer), Some(inner)) = (base.get_bounds(), level.get_bounds()) {
            let size = outer.max - outer.min;
            let slack = size.x.max(size.y).max(size.z) * BOX_SLACK;
            if (0..3)
                .any(|i| inner.min[i] < outer.min[i] - slack || inner.max[i] > outer.max[i] + slack)
            {
                let name = |m: &Mesh| m.get_name().unwrap_or_else(|| m.get_handle().to_string());
                log::warn!(
                    "Mesh {}, a level of {}, reaches out of its box: it may disappear at the \
                     edges of the view",
                    name(level),
                    name(base)
                );
            }
        }
        let lods = &mut self.meshes.get_mut(mesh).unwrap().lods;
        let place = lods.partition_point(|l| l.distance < distance);
        lods.insert(
            place,
            MeshLod {
                mesh: lod,
                distance,
            },
        );
        Ok(())
    }

    /// Doesn't draw `mesh` from `distance` away (see the `lod` module); `None`: draws it however
    /// far it is, as without this call.
    ///
    /// Fails when the mesh doesn't exist or is a level of another one, or when the distance
    /// isn't a number above 0 and above those of the mesh's levels.
    pub fn mesh_hide_from(&mut self, mesh: usize, distance: Option<f32>) -> Result<()> {
        let Some(base) = self.get_mesh(mesh) else {
            bail!("Mesh {mesh} not found");
        };
        if let Some(distance) = distance {
            check_distance(distance)?;
            if self
                .meshes
                .iter()
                .any(|m| m.lods.iter().any(|l| l.mesh == mesh))
            {
                bail!("mesh {mesh} is a level of another mesh");
            }
            if let Some(last) = base.lods.last().filter(|l| l.distance >= distance) {
                bail!(
                    "mesh {mesh} has a level from {}, beyond {distance}",
                    last.distance
                );
            }
        }
        self.meshes.get_mut(mesh).unwrap().hidden_from = distance;
        Ok(())
    }

    /// Takes every level off `mesh`, and the distance it is hidden from. The levels' meshes stay
    /// in the scene.
    pub fn mesh_clear_lods(&mut self, mesh: usize) -> Result<()> {
        let Some(mesh) = self.meshes.get_mut(mesh) else {
            bail!("Mesh {mesh} not found");
        };
        mesh.lods.clear();
        mesh.hidden_from = None;
        Ok(())
    }

    /// Multiplies the distances of every level in the scene: below 1 simpler meshes come nearer
    /// (for a weaker device), above 1 they go farther (for a narrow field of view, which makes
    /// far things larger). `f32::INFINITY` turns the levels off. 1 by default.
    ///
    /// Fails when it isn't above 0.
    pub fn set_lod_distance_scale(&mut self, scale: f32) -> Result<()> {
        if !(scale > 0.0) {
            bail!("the distance scale must be above 0, got {scale}");
        }
        self.lod_distance_scale = scale;
        Ok(())
    }

    pub fn get_lod_distance_scale(&self) -> f32 {
        self.lod_distance_scale
    }

    /// Where the levels of detail are measured from when the scene is seen from `eye` with the
    /// active camera's projection; `None` when they aren't used.
    pub(crate) fn lod_view(&self, eye: Point3) -> Option<LodView> {
        let perspective = self.active_camera()?.get_projection_kind() == Projection::Perspective;
        perspective.then_some(LodView {
            eye,
            distance_scale: self.lod_distance_scale,
        })
    }

    /// Whether the mesh of `node` is near enough to the active camera to be drawn.
    pub(crate) fn is_near_enough(&self, node: usize) -> bool {
        let seen = || {
            let view = self.lod_view(self.active_camera()?.get_eye_position())?;
            let node = self.get_node(node)?;
            let mesh = self.get_mesh(node.get_mesh()?)?;
            let model = node.get_global_transform().unwrap_or(node.get_transform());
            Some(mesh.level_seen(&view, &model).is_some())
        };
        seen().unwrap_or(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::{Camera, ScreenOrigin, ScreenUnits};
    use crate::math::Vec3;
    use crate::meshbuildercuboid::MeshBuilderCuboid;
    use crate::raycast::{Ray, RaycastOptions};
    use crate::scene::{sort_for_rendering, Culling, DrawItem};
    use crate::shader::tests::{basic_names, FRAG, VERT};
    use cgmath::SquareMatrix;

    fn cube(scene: &mut Scene) -> usize {
        MeshBuilderCuboid::default().build(scene, None).unwrap()
    }

    /// A camera at the origin looking along +X, and a unit cube at each x (the nearest point half
    /// a unit nearer), drawn as meshes `[base, simple, simplest]`: `simple` from 10, `simplest`
    /// from 20, nothing from 30. All cast shadows.
    fn scene(xs: &[f32]) -> (Scene, [usize; 3], Vec<usize>) {
        let mut scene = Scene::new();
        let meshes = [0; 3].map(|_| cube(&mut scene));
        // Added in the other order: they are kept by distance.
        scene.mesh_add_lod(meshes[0], meshes[2], 20.0).unwrap();
        scene.mesh_add_lod(meshes[0], meshes[1], 10.0).unwrap();
        scene.mesh_hide_from(meshes[0], Some(30.0)).unwrap();
        let shader = scene
            .create_shader(None, VERT, FRAG, basic_names())
            .unwrap();
        let material = scene.create_material(None, shader).unwrap();
        let root = scene.create_root_node(None);
        let nodes = xs
            .iter()
            .map(|&x| {
                let node = scene.create_node(None, root).unwrap();
                scene.node_set_mesh(node, meshes[0]).unwrap();
                scene.node_set_material(node, material).unwrap();
                let n = scene.get_node_mut(node).unwrap();
                n.set_transform(Mat4::from_translation(Vec3::new(x, 0.0, 0.0)));
                n.set_casts_shadow(true);
                node
            })
            .collect();
        let mut camera = Camera::perspective();
        camera.set_near_far(0.1, 1000.0);
        camera.set_view(
            Point3::new(0.0, 0.0, 0.0),
            Point3::new(1.0, 0.0, 0.0),
            Vec3::unit_z(),
        );
        scene.add_camera(camera);
        scene.build_missing_mesh_buffers().unwrap();
        scene.update_nodes();
        (scene, meshes, nodes)
    }

    fn items_from(scene: &Scene, eye: Point3) -> Vec<DrawItem> {
        let camera = scene.active_camera().unwrap();
        let view_projection = camera.get_projection() * camera.get_view();
        scene.draw_items(Some(
            &Culling::new(&view_projection, None).with_lod(scene.lod_view(eye)),
        ))
    }

    fn items(scene: &Scene) -> Vec<DrawItem> {
        items_from(scene, scene.active_camera().unwrap().get_eye_position())
    }

    /// The mesh drawn by each item.
    fn drawn(scene: &Scene, items: &[DrawItem]) -> Vec<usize> {
        let first = |mesh: usize| {
            let data = scene.get_mesh(mesh).unwrap().mesh_buffer_data.as_ref();
            data.unwrap().index_begin_index as u32
        };
        let meshes: Vec<usize> = scene.meshes.iter().map(|m| m.get_handle()).collect();
        let mesh = |i: &DrawItem| *meshes.iter().find(|&&m| first(m) == i.first_index).unwrap();
        items.iter().map(mesh).collect()
    }

    #[test]
    fn the_farthest_level_reached_is_drawn() {
        let (scene, [base, simple, simplest], nodes) =
            scene(&[2.0, 10.4, 10.5, 20.4, 20.5, 30.4, 30.5, 90.0]);
        let items = items(&scene);
        assert_eq!(
            drawn(&scene, &items),
            [base, base, simple, simple, simplest, simplest]
        );
        // The two too far aren't listed, not even as shadow casters.
        let listed: Vec<usize> = items.iter().map(|i| i.node).collect();
        assert_eq!(listed, nodes[..6]);
        assert!(items.iter().all(|i| i.in_view && i.casts_shadow));
        // The nodes keep their mesh.
        assert!(nodes
            .iter()
            .all(|&n| scene.get_node(n).unwrap().get_mesh() == Some(base)));
    }

    #[test]
    fn distances_are_measured_to_the_box_as_it_stands() {
        let (mut scene, [base, simple, _], nodes) = scene(&[14.0]);
        assert_eq!(drawn(&scene, &items(&scene)), [simple]);
        // Ten times as large, its near side is 9 away.
        let model = Mat4::from_translation(Vec3::new(14.0, 0.0, 0.0)) * Mat4::from_scale(10.0);
        scene.get_node_mut(nodes[0]).unwrap().set_transform(model);
        scene.update_nodes();
        assert_eq!(drawn(&scene, &items(&scene)), [base]);
        // The eye inside it.
        scene
            .get_node_mut(nodes[0])
            .unwrap()
            .set_transform(Mat4::from_scale(100.0));
        scene.update_nodes();
        assert_eq!(drawn(&scene, &items(&scene)), [base]);
    }

    #[test]
    fn measured_from_the_eye_given_as_a_mirrors() {
        let (scene, [_, simple, simplest], _) = scene(&[15.0]);
        assert_eq!(drawn(&scene, &items(&scene)), [simple]);
        let mirrored = items_from(&scene, Point3::new(-10.0, 0.0, 0.0));
        assert_eq!(drawn(&scene, &mirrored), [simplest]);
        assert!(items_from(&scene, Point3::new(-20.0, 0.0, 0.0)).is_empty());
    }

    #[test]
    fn the_scale_multiplies_the_distances() {
        let (mut scene, [base, simple, simplest], _) = scene(&[15.0, 90.0]);
        assert_eq!(scene.get_lod_distance_scale(), 1.0);
        scene.set_lod_distance_scale(0.5).unwrap();
        assert_eq!(drawn(&scene, &items(&scene)), [simplest]);
        scene.set_lod_distance_scale(4.0).unwrap();
        assert_eq!(drawn(&scene, &items(&scene)), [base, simplest]);
        scene.set_lod_distance_scale(8.0).unwrap();
        assert_eq!(drawn(&scene, &items(&scene)), [base, simple]);
        // Infinite: no levels.
        scene.set_lod_distance_scale(f32::INFINITY).unwrap();
        assert_eq!(drawn(&scene, &items(&scene)), [base, base]);
        for bad in [0.0, -1.0, f32::NAN] {
            assert!(scene.set_lod_distance_scale(bad).is_err());
        }
        assert_eq!(scene.get_lod_distance_scale(), f32::INFINITY);
    }

    #[test]
    fn everything_is_drawn_as_it_is_without_a_perspective_camera_or_culling() {
        let (mut scene, [base, ..], _) = scene(&[15.0, 90.0]);
        assert_eq!(drawn(&scene, &scene.draw_items(None)), [base, base]);
        let flat = Camera::orthographic(ScreenOrigin::Center, ScreenUnits::Pixels);
        let flat = scene.add_camera(flat);
        scene.set_active_camera(flat).unwrap();
        assert_eq!(scene.lod_view(Point3::new(0.0, 0.0, 0.0)), None);
    }

    #[test]
    fn nodes_never_culled_have_levels_too() {
        let (mut scene, [_, simple, _], nodes) = scene(&[15.0, 90.0]);
        for node in nodes {
            scene.get_node_mut(node).unwrap().set_culled(false);
        }
        assert_eq!(drawn(&scene, &items(&scene)), [simple]);
    }

    #[test]
    fn nodes_of_a_level_are_sorted_together() {
        let (scene, [base, simple, simplest], _) = scene(&[25.0, 2.0, 15.0, 3.0, 26.0, 16.0]);
        let mut items = items(&scene);
        sort_for_rendering(&mut items, &Mat4::identity(), |_| true);
        assert_eq!(
            drawn(&scene, &items),
            [base, base, simple, simple, simplest, simplest]
        );
    }

    #[test]
    fn removed_levels_are_forgotten() {
        let (mut scene, [base, simple, simplest], _) = scene(&[25.0]);
        scene.remove_mesh(simplest).unwrap();
        assert_eq!(
            scene.get_mesh(base).unwrap().get_lods(),
            [MeshLod {
                mesh: simple,
                distance: 10.0
            }]
        );
        assert_eq!(drawn(&scene, &items(&scene)), [simple]);
        scene.mesh_clear_lods(base).unwrap();
        assert_eq!(scene.get_mesh(base).unwrap().get_hidden_from(), None);
        assert_eq!(drawn(&scene, &items(&scene)), [base]);
        assert!(scene.get_mesh(simple).is_some());
        assert!(scene.mesh_clear_lods(simplest).is_err());
    }

    #[test]
    fn wrong_levels_are_refused() {
        let (mut scene, [base, simple, _], _) = scene(&[]);
        let other = cube(&mut scene);
        for bad in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            assert!(scene.mesh_add_lod(base, other, bad).is_err(), "{bad}");
            assert!(scene.mesh_hide_from(base, Some(bad)).is_err(), "{bad}");
        }
        let error = |result: Result<()>| result.unwrap_err().to_string();
        assert!(error(scene.mesh_add_lod(99, other, 5.0)).contains("99 not found"));
        assert!(error(scene.mesh_add_lod(base, 99, 5.0)).contains("99 not found"));
        assert!(error(scene.mesh_add_lod(base, base, 5.0)).contains("itself"));
        assert!(error(scene.mesh_add_lod(base, other, 10.0)).contains("already"));
        assert!(error(scene.mesh_add_lod(base, other, 30.0)).contains("isn't drawn from 30"));
        assert!(error(scene.mesh_add_lod(other, base, 5.0)).contains("levels of its own"));
        assert!(error(scene.mesh_add_lod(simple, other, 5.0)).contains("level of another"));
        assert!(error(scene.mesh_hide_from(simple, Some(5.0))).contains("level of another"));
        assert!(error(scene.mesh_hide_from(base, Some(20.0))).contains("beyond 20"));
        assert!(error(scene.mesh_hide_from(99, None)).contains("99 not found"));
        // Nothing changed, and a mesh may be a level of several.
        assert_eq!(scene.get_mesh(base).unwrap().get_lods().len(), 2);
        assert_eq!(scene.get_mesh(base).unwrap().get_hidden_from(), Some(30.0));
        scene.mesh_add_lod(other, simple, 5.0).unwrap();
        scene.mesh_hide_from(base, None).unwrap();
        scene.mesh_hide_from(base, None).unwrap();
    }

    #[test]
    fn picking_misses_what_is_too_far_to_be_drawn() {
        let (mut scene, _, nodes) = scene(&[90.0, 25.0]);
        scene
            .active_camera_mut()
            .unwrap()
            .set_screen_dimention(100, 100);
        // The base mesh is hit where a level is drawn.
        assert_eq!(scene.pick(50.0, 50.0).map(|h| h.node), Some(nodes[1]));
        scene.get_node_mut(nodes[1]).unwrap().set_visible(false);
        assert_eq!(scene.pick(50.0, 50.0), None);
        // A ray of the app's own isn't a view: it hits it.
        let ray = Ray::new(Point3::new(0.0, 0.0, 0.0), Vec3::unit_x());
        let hit = scene.raycast(&ray, &RaycastOptions::default());
        assert_eq!(hit.map(|h| h.node), Some(nodes[0]));
    }
}
