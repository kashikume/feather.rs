//! Finding what a ray meets in a scene, and so what is seen at a point of the window: picking
//! (`Scene::pick`).
//!
//! A ray is tested against the triangles of the meshes in memory, on the CPU. The nodes whose
//! box (`Mesh::get_bounds`) the ray misses are left out first, and the rest are tried from the
//! nearest box, until the next box starts beyond the nearest hit.
//!
//! What can be hit: every visible node (with visible ancestors) that has a mesh, but for those
//! with `Node::set_pickable(false)` and skies (`Node::set_sky`). Transparent nodes too. A node with a mesh and no material
//! isn't drawn, but it can be hit: a simple shape standing in for one that is hard to hit, like
//! a grille.
//!
//! The mesh is hit where its vertices are, with the node's transform from the last
//! `Scene::update_nodes`: vertices moved by the shader, and pixels it discards, aren't known
//! here. The mesh is the node's own, also where one of its levels of detail is drawn (see
//! `lod`), and also where a clip cuts it away, but for `Scene::pick` (see `clip`). A mirror or a scene texture is hit as the surface it is on.

use cgmath::{InnerSpace, Matrix, Matrix4, SquareMatrix, Vector3, Vector4};

use super::bounds::Aabb;
use super::math::{Mat4, Point3, Vec2, Vec3};
use super::mesh::Mesh;
use super::scene::Scene;

type DVec3 = Vector3<f64>;

/// A straight line from a point, or a part of it (`Camera::ray_through`, `Scene::raycast`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ray {
    pub origin: Point3,
    /// Of unit length, so that distances along the ray are the scene's.
    pub direction: Vec3,
    /// The part of the ray that counts, as distances from `origin`. `near` may be negative.
    pub near: f32,
    pub far: f32,
}

impl Ray {
    /// The whole ray from `origin` towards `direction` (of any length but 0).
    pub fn new(origin: Point3, direction: Vec3) -> Self {
        Self {
            origin,
            direction: direction.normalize(),
            near: 0.0,
            far: f32::INFINITY,
        }
    }

    /// The point `distance` along the ray.
    pub fn at(&self, distance: f32) -> Point3 {
        self.origin + self.direction * distance
    }
}

/// Where a ray met a node's mesh.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RayHit {
    pub node: usize,
    pub mesh: usize,
    /// Which triangle of the mesh: its indices start at three times this.
    pub triangle: usize,
    /// From the ray's origin.
    pub distance: f32,
    /// In the scene's space.
    pub position: Point3,
    /// Of the triangle (not smoothed), in the scene's space, on the side the ray came from.
    pub normal: Vec3,
    /// The mesh's texture coordinates there.
    pub tex_coord: Vec2,
}

/// How `Scene::raycast` looks for a hit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RaycastOptions {
    /// Whether triangles are hit from the back too. Off by default: they aren't drawn.
    pub back_faces: bool,
}

/// A ray in a mesh's own space. Its direction isn't of unit length, so distances along it stay
/// the scene's. In `f64`, so that small triangles far from the origin are hit exactly.
struct LocalRay {
    origin: DVec3,
    direction: DVec3,
    /// The model matrix mirrors: triangles are seen from the other side.
    mirrored: bool,
    inverse: Matrix4<f64>,
}

/// Where a `LocalRay` met a triangle.
#[derive(Debug)]
struct TriangleHit {
    distance: f64,
    /// How much of each corner there is in the point.
    weights: [f64; 3],
    back: bool,
}

impl LocalRay {
    /// `None` for a model matrix without an inverse (e.g. of scale 0): nothing of it is seen.
    fn new(ray: &Ray, model: &Mat4) -> Option<Self> {
        let model = model.cast::<f64>()?;
        let inverse = model.invert()?;
        let origin = ray.origin.cast::<f64>()?;
        let direction = ray.direction.cast::<f64>()?;
        Some(Self {
            origin: (inverse * Vector4::new(origin.x, origin.y, origin.z, 1.0)).truncate(),
            direction: (inverse * direction.extend(0.0)).truncate(),
            mirrored: model.determinant() < 0.0,
            inverse,
        })
    }

    /// Where between `near` and `far` the ray enters `bounds`, if it does.
    fn enters(&self, bounds: &Aabb, near: f64, far: f64) -> Option<f64> {
        let (mut near, mut far) = (near, far);
        for axis in 0..3 {
            let (origin, direction) = (self.origin[axis], self.direction[axis]);
            let (min, max) = (bounds.min[axis] as f64, bounds.max[axis] as f64);
            if direction == 0.0 {
                if origin < min || origin > max {
                    return None;
                }
                continue;
            }
            let (a, b) = ((min - origin) / direction, (max - origin) / direction);
            // A little wider than it is, so that rounding never loses a hit on its side.
            let slack = 1e-12 * a.abs().max(b.abs());
            near = near.max(a.min(b) - slack);
            far = far.min(a.max(b) + slack);
        }
        (near <= far).then_some(near)
    }

    /// Where the line of the ray meets a triangle, at any distance, also behind the origin.
    ///
    /// Each weight says on which side of an edge the ray passes. It is computed from the edge's
    /// two ends alone, and swapping them changes only its sign, so a ray at the edge two
    /// triangles share can't miss both.
    fn meets(&self, corners: [Vec3; 3]) -> Option<TriangleHit> {
        let [a, b, c] =
            corners.map(|p| DVec3::new(p.x as f64, p.y as f64, p.z as f64) - self.origin);
        let d = self.direction;
        let sides = [d.dot(c.cross(b)), d.dot(a.cross(c)), d.dot(b.cross(a))];
        if sides.iter().any(|s| *s < 0.0) && sides.iter().any(|s| *s > 0.0) {
            return None;
        }
        // Positive from the front (counter-clockwise), 0 edge-on.
        let sum: f64 = sides.iter().sum();
        if sum == 0.0 {
            return None;
        }
        let weights = sides.map(|s| s / sum);
        let point = a * weights[0] + b * weights[1] + c * weights[2];
        Some(TriangleHit {
            distance: point.dot(d) / d.magnitude2(),
            weights,
            back: (sum < 0.0) != self.mirrored,
        })
    }
}

/// The corners of the mesh's triangle `indices`; `None` when an index is out of range.
fn corners<T>(mesh: &Mesh, indices: &[u32], of: impl Fn(usize) -> T) -> Option<[T; 3]> {
    let count = mesh.get_vertices().len();
    let corner = |i: usize| {
        let index = indices[i] as usize;
        (index < count).then(|| of(index))
    };
    Some([corner(0)?, corner(1)?, corner(2)?])
}

impl Scene {
    /// What is seen at `(x, y)`, in pixels from the image's top left corner like the mouse
    /// events' positions, through the active camera: the nearest hit of `Camera::ray_through`.
    /// `None` where there is nothing, or without a camera. Nodes too far to be drawn
    /// (`Scene::mesh_hide_from`) aren't hit, nor are nodes where a clip cuts them away
    /// (`Node::set_clip`); `raycast` hits both.
    ///
    /// Only of this scene: an app that draws several asks them from the last to the first, and
    /// its UI before them.
    pub fn pick(&self, x: f32, y: f32) -> Option<RayHit> {
        let ray = self.active_camera()?.ray_through(x, y);
        self.raycast_where(&ray, &RaycastOptions::default(), |hit| {
            self.is_near_enough(hit.node) && !self.is_clipped_at(hit.node, x, y)
        })
    }

    /// The nearest hit of `ray`, see `raycast`'s module documentation for what can be hit. Uses
    /// the global transforms computed by `update_nodes`.
    pub fn raycast(&self, ray: &Ray, options: &RaycastOptions) -> Option<RayHit> {
        self.raycast_where(ray, options, |_| true)
    }

    /// The nearest hit of `ray` that `accept` accepts; the ray goes on past the others, e.g.
    /// through nodes the app wants to see through, or holes in a texture. `accept` is asked
    /// about hits in no particular order, and not about those beyond one it has accepted.
    pub fn raycast_where(
        &self,
        ray: &Ray,
        options: &RaycastOptions,
        mut accept: impl FnMut(&RayHit) -> bool,
    ) -> Option<RayHit> {
        let (near, far) = (ray.near as f64, ray.far as f64);

        // The nodes whose box the ray enters, and where.
        let mut candidates = Vec::new();
        let mut stack: Vec<usize> = self.root_nodes().iter().rev().copied().collect();
        while let Some(handle) = stack.pop() {
            let Some(node) = self.get_node(handle).filter(|n| n.is_visible()) else {
                continue;
            };
            stack.extend(node.get_children().iter().rev());
            if !node.is_pickable() || node.is_sky() {
                continue;
            }
            let Some(mesh_handle) = node.get_mesh() else {
                continue;
            };
            let Some(mesh) = self.get_mesh(mesh_handle) else {
                continue;
            };
            let Some(bounds) = mesh.get_bounds() else {
                continue;
            };
            let model = node.get_global_transform().unwrap_or(node.get_transform());
            let Some(local) = LocalRay::new(ray, &model) else {
                continue;
            };
            if let Some(start) = local.enters(bounds, near, far) {
                candidates.push((start, handle, mesh_handle, mesh, local));
            }
        }
        candidates.sort_by(|a, b| a.0.total_cmp(&b.0));

        let mut best: Option<(f64, RayHit)> = None;
        for (start, node, mesh_handle, mesh, local) in &candidates {
            if best.as_ref().is_some_and(|(distance, _)| start > distance) {
                break;
            }
            let vertices = mesh.get_vertices();
            for (triangle, indices) in mesh.get_indices().chunks_exact(3).enumerate() {
                let Some(points) = corners(mesh, indices, |i| vertices[i].pos) else {
                    continue;
                };
                let Some(met) = local.meets(points) else {
                    continue;
                };
                let nearest = best.as_ref().map_or(f64::INFINITY, |b| b.0);
                let within = met.distance >= near && met.distance <= far;
                if !within || met.distance >= nearest || met.back && !options.back_faces {
                    continue;
                }

                let [a, b, c] = points.map(|p| DVec3::new(p.x as f64, p.y as f64, p.z as f64));
                // Normals go to the scene by the inverse, transposed.
                let normal = local.inverse.transpose() * (b - a).cross(c - a).extend(0.0);
                let normal = normal.truncate().normalize();
                let normal = Vec3::new(normal.x as f32, normal.y as f32, normal.z as f32);
                let away = normal.dot(ray.direction) > 0.0;
                let mut tex_coord = Vec2::new(0.0, 0.0);
                for (index, weight) in indices.iter().zip(met.weights) {
                    tex_coord += vertices[*index as usize].tex_coord * weight as f32;
                }
                let distance = met.distance as f32;
                let hit = RayHit {
                    node: *node,
                    mesh: *mesh_handle,
                    triangle,
                    distance,
                    position: ray.at(distance),
                    normal: if away { -normal } else { normal },
                    tex_coord,
                };
                if accept(&hit) {
                    best = Some((met.distance, hit));
                }
            }
        }
        best.map(|(_, hit)| hit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::{Camera, ScreenOrigin, ScreenUnits};
    use crate::clip::ClipRect;
    use crate::meshbuildercuboid::MeshBuilderCuboid;
    use crate::vertex::Vertex;
    use cgmath::{Deg, EuclideanSpace};

    /// A right triangle in the XY plane, facing +Z, with its texture coordinates its x and y.
    fn triangle(scene: &mut Scene) -> usize {
        mesh(scene, &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]])
    }

    fn mesh(scene: &mut Scene, points: &[[f32; 3]]) -> usize {
        let vertex = |p: &[f32; 3]| Vertex::new((*p).into(), Vec3::unit_z(), Vec2::new(p[0], p[1]));
        let indices = (0..points.len() as u32).collect();
        scene.add_mesh(Mesh::new(
            None,
            points.iter().map(vertex).collect(),
            indices,
        ))
    }

    fn cube(scene: &mut Scene) -> usize {
        MeshBuilderCuboid::new_same_walls((-0.5, 0.5), (-0.5, 0.5), (-0.5, 0.5))
            .build(scene, None)
            .unwrap()
    }

    fn add(scene: &mut Scene, parent: usize, mesh: usize, transform: Mat4) -> usize {
        let node = scene.create_node(None, parent).unwrap();
        scene.node_set_mesh(node, mesh).unwrap();
        scene.get_node_mut(node).unwrap().set_transform(transform);
        node
    }

    fn at(x: f32, y: f32, z: f32) -> Mat4 {
        Mat4::from_translation(Vec3::new(x, y, z))
    }

    fn down(x: f32, y: f32) -> Ray {
        Ray::new(Point3::new(x, y, 10.0), -Vec3::unit_z())
    }

    fn hit(scene: &Scene, ray: &Ray) -> Option<RayHit> {
        scene.raycast(ray, &RaycastOptions::default())
    }

    fn assert_close(a: Vec3, b: Vec3) {
        assert!((a - b).magnitude() < 1e-4, "{a:?} != {b:?}");
    }

    #[test]
    fn a_hit_says_where_it_is() {
        let mut scene = Scene::new();
        let root = scene.create_root_node(None);
        let mesh = triangle(&mut scene);
        let node = add(&mut scene, root, mesh, at(2.0, 0.0, 1.0));
        scene.update_nodes();

        let met = hit(&scene, &down(2.25, 0.5)).unwrap();
        assert_eq!((met.node, met.mesh, met.triangle), (node, mesh, 0));
        assert!((met.distance - 9.0).abs() < 1e-5);
        assert_close(met.position.to_vec(), Vec3::new(2.25, 0.5, 1.0));
        assert_close(met.normal, Vec3::unit_z());
        assert_close(met.tex_coord.extend(0.0), Vec3::new(0.25, 0.5, 0.0));

        // Beside it, before the near end, beyond the far one, and behind the ray.
        assert_eq!(hit(&scene, &down(2.75, 0.5)), None);
        let part = |near, far| Ray {
            near,
            far,
            ..down(2.25, 0.5)
        };
        assert!(hit(&scene, &part(8.0, 10.0)).is_some());
        assert_eq!(hit(&scene, &part(9.5, 20.0)), None);
        assert_eq!(hit(&scene, &part(0.0, 8.5)), None);
        let away = Ray::new(Point3::new(2.25, 0.5, 0.0), -Vec3::unit_z());
        assert_eq!(hit(&scene, &away), None);
        // A negative near end reaches behind the origin, as a flat camera's.
        assert!(hit(&scene, &Ray { near: -5.0, ..away }).is_some());
        // Edge-on there is nothing to see.
        let along = Ray::new(Point3::new(-5.0, 0.25, 1.0), Vec3::unit_x());
        assert_eq!(hit(&scene, &along), None);
    }

    #[test]
    fn what_a_clip_cuts_away_is_not_picked() {
        let mut scene = Scene::new();
        let mut camera = Camera::orthographic(ScreenOrigin::TopLeft, ScreenUnits::Pixels);
        camera.set_screen_dimention(200, 100);
        let camera = scene.add_camera(camera);
        scene.set_active_camera(camera).unwrap();
        let root = scene.create_root_node(None);
        let mesh = cube(&mut scene);
        // A card before a bigger one, in a view that ends at the middle of the card.
        let big = Mat4::from_translation(Vec3::new(50.0, -50.0, -2.0));
        let big = big * Mat4::from_nonuniform_scale(80.0, 80.0, 1.0);
        let back = add(&mut scene, root, mesh, big);
        let view = scene.create_node(None, root).unwrap();
        let small = at(50.0, -50.0, 0.0) * Mat4::from_nonuniform_scale(20.0, 20.0, 1.0);
        let card = add(&mut scene, view, mesh, small);
        let clip = ClipRect::new(Vec2::new(0.0, -50.0), Vec2::new(200.0, 0.0));
        scene.get_node_mut(view).unwrap().set_clip(Some(clip));
        scene.update_nodes();

        let picked = |x, y| scene.pick(x, y).map(|h| h.node);
        assert_eq!(picked(50.0, 45.0), Some(card));
        assert_eq!(picked(50.0, 49.9), Some(card));
        assert_eq!(picked(50.0, 50.1), Some(back));
        assert!(scene.is_clipped_at(card, 50.0, 55.0));
        assert!(!scene.is_clipped_at(back, 50.0, 55.0));
        // A ray of the app's own hits what is there.
        let ray = scene.active_camera().unwrap().ray_through(50.0, 55.0);
        assert_eq!(hit(&scene, &ray).map(|h| h.node), Some(card));
    }

    #[test]
    fn backs_are_hit_only_when_asked_for() {
        let mut scene = Scene::new();
        let root = scene.create_root_node(None);
        let mesh = triangle(&mut scene);
        let node = add(&mut scene, root, mesh, Mat4::identity());
        scene.update_nodes();
        let up = Ray::new(Point3::new(0.25, 0.25, -3.0), Vec3::unit_z());
        let both = RaycastOptions { back_faces: true };
        assert_eq!(hit(&scene, &up), None);
        let met = scene.raycast(&up, &both).unwrap();
        assert_close(met.normal, -Vec3::unit_z());

        // Mirrored by its transform, its corners go the other way round: it is drawn from the
        // other side.
        let mirror = Mat4::from_nonuniform_scale(-1.0, 1.0, 1.0);
        scene.get_node_mut(node).unwrap().set_transform(mirror);
        scene.update_nodes();
        let up = Ray::new(Point3::new(-0.25, 0.25, -3.0), Vec3::unit_z());
        let met = hit(&scene, &up).unwrap();
        assert_close(met.normal, -Vec3::unit_z());
        assert_eq!(hit(&scene, &down(-0.25, 0.25)), None);
        assert!(scene.raycast(&down(-0.25, 0.25), &both).is_some());
    }

    #[test]
    fn a_ray_at_a_shared_edge_does_not_slip_through() {
        let mut scene = Scene::new();
        let root = scene.create_root_node(None);
        // Two triangles sharing the edge from a to b, at places without exact numbers.
        let (a, b) = ([0.1, 0.2, 0.3], [1.3, 0.9, 0.7]);
        let mesh = mesh(&mut scene, &[a, b, [0.0, 1.1, 0.4], b, a, [1.2, -0.3, 0.6]]);
        let turned = Mat4::from_angle_x(Deg(12.0)) * Mat4::from_angle_z(Deg(33.0));
        add(&mut scene, root, mesh, turned);
        scene.update_nodes();
        let ends = [a, b].map(|p| (turned * Vec3::from(p).extend(1.0)).truncate());
        for i in 1..2000 {
            let on = ends[0] + (ends[1] - ends[0]) * (i as f32 / 2000.0);
            let from = Point3::new(0.3, 0.7, 9.0);
            assert!(hit(&scene, &Ray::new(from, on - from.to_vec())).is_some());
        }
    }

    #[test]
    fn small_triangles_far_away_are_hit_exactly() {
        let mut scene = Scene::new();
        let root = scene.create_root_node(None);
        let mesh = triangle(&mut scene);
        add(&mut scene, root, mesh, Mat4::from_scale(0.01));
        scene.update_nodes();
        let ray = |x: f32| Ray::new(Point3::new(x, 0.004, 5000.0), -Vec3::unit_z());
        assert!(hit(&scene, &ray(0.0059)).is_some());
        assert_eq!(hit(&scene, &ray(0.0061)), None);
    }

    #[test]
    fn the_nearest_hit_wins_wherever_the_boxes_start() {
        let mut scene = Scene::new();
        let root = scene.create_root_node(None);
        // A long slope whose box starts at z = 5, but which is at z = -2.5 under the ray.
        let slope = mesh(
            &mut scene,
            &[[-9.0, -9.0, -5.0], [9.0, -9.0, 5.0], [-9.0, 9.0, -5.0]],
        );
        let slope = add(&mut scene, root, slope, Mat4::identity());
        let cube = cube(&mut scene);
        let near = add(&mut scene, root, cube, at(-4.5, 0.0, 0.0));
        let far = add(&mut scene, root, cube, at(-4.5, 0.0, -6.0));
        scene.update_nodes();
        let ray = down(-4.5, 0.0);
        assert_eq!(hit(&scene, &ray).unwrap().node, near);

        // Refused, each gives way to the next.
        let options = RaycastOptions::default();
        let but = |refused: &[usize]| {
            scene
                .raycast_where(&ray, &options, |h| !refused.contains(&h.node))
                .map(|h| h.node)
        };
        assert_eq!(but(&[near]), Some(slope));
        assert_eq!(but(&[near, slope]), Some(far));
        assert_eq!(but(&[near, slope, far]), None);
    }

    #[test]
    fn a_refused_hit_gives_way_to_the_next_in_its_mesh() {
        let mut scene = Scene::new();
        let root = scene.create_root_node(None);
        let mut points = Vec::new();
        for z in [0.0, 2.0, 1.0] {
            points.extend([[0.0, 0.0, z], [1.0, 0.0, z], [0.0, 1.0, z]]);
        }
        let mesh = mesh(&mut scene, &points);
        add(&mut scene, root, mesh, Mat4::identity());
        scene.update_nodes();
        let below = |z: f32| {
            let accept = |h: &RayHit| h.position.z < z;
            scene
                .raycast_where(&down(0.2, 0.2), &RaycastOptions::default(), accept)
                .map(|h| h.triangle)
        };
        assert_eq!(below(9.0), Some(1));
        assert_eq!(below(1.5), Some(2));
        assert_eq!(below(0.5), Some(0));
        assert_eq!(below(-0.5), None);
    }

    #[test]
    fn transforms_place_what_is_hit() {
        let mut scene = Scene::new();
        let root = scene.create_root_node(None);
        let cube = cube(&mut scene);
        // A child of a turned, squeezed parent.
        let parent = scene.create_node(None, root).unwrap();
        let turned = at(5.0, 0.0, 0.0)
            * Mat4::from_angle_y(Deg(45.0))
            * Mat4::from_nonuniform_scale(2.0, 1.0, 0.5);
        scene.get_node_mut(parent).unwrap().set_transform(turned);
        let child = add(&mut scene, parent, cube, Mat4::identity());
        let flat = add(&mut scene, root, cube, Mat4::from_scale(0.0));
        scene.update_nodes();

        let met = hit(&scene, &down(5.0, 0.0)).unwrap();
        assert_eq!(met.node, child);
        // The wide side is 0.25 from the middle, seen at 45 degrees.
        let height = 0.25 * 2f32.sqrt();
        assert!((met.position.z - height).abs() < 1e-4, "{met:?}");
        let half = 0.5f32.sqrt();
        assert_close(met.normal, Vec3::new(half, 0.0, half));

        // Of scale 0 nothing is seen.
        assert_ne!(flat, child);
        assert_eq!(hit(&scene, &down(0.0, 0.0)), None);
    }

    #[test]
    fn what_can_be_hit() {
        let mut scene = Scene::new();
        let root = scene.create_root_node(None);
        let cube = cube(&mut scene);
        let parent = scene.create_node(None, root).unwrap();
        let node = add(&mut scene, parent, cube, Mat4::identity());
        // Under it, a child of its own.
        let child = add(&mut scene, node, cube, at(0.0, 0.0, -2.0));
        scene.update_nodes();
        let found = |scene: &Scene| hit(scene, &down(0.0, 0.0)).map(|h| h.node);

        // It has no material: not drawn, but hit; transparent too.
        assert_eq!(found(&scene), Some(node));
        scene.get_node_mut(node).unwrap().set_transparent(true);
        assert_eq!(found(&scene), Some(node));

        // A sky isn't hit, its child still is.
        scene.get_node_mut(node).unwrap().set_sky(true);
        assert_ne!(hit(&scene, &down(0.2, 0.2)).map(|h| h.node), Some(node));
        scene.get_node_mut(node).unwrap().set_sky(false);

        // Not pickable, its child still is; hidden, or under a hidden node, neither.
        scene.get_node_mut(node).unwrap().set_pickable(false);
        assert_eq!(found(&scene), Some(child));
        scene.get_node_mut(node).unwrap().set_visible(false);
        assert_eq!(found(&scene), None);
        scene.get_node_mut(node).unwrap().set_visible(true);
        scene.get_node_mut(parent).unwrap().set_visible(false);
        assert_eq!(found(&scene), None);
    }

    #[test]
    fn picking_finds_what_the_camera_shows() {
        use crate::camera::Camera;
        let mut scene = Scene::new();
        let root = scene.create_root_node(None);
        let cube = cube(&mut scene);
        assert_eq!(scene.pick(400.0, 300.0), None);

        let mut camera = Camera::perspective();
        camera
            .set_near_far(1.0, 20.0)
            .set_view(
                Point3::new(0.0, -10.0, 0.0),
                Point3::new(0.0, 0.0, 0.0),
                Vec3::unit_z(),
            )
            .set_screen_dimention(800, 600);
        scene.add_camera(camera);
        let right_up = add(&mut scene, root, cube, at(2.0, 0.0, 1.0));
        // Before the near plane and beyond the far one: not drawn.
        add(&mut scene, root, cube, at(0.0, -9.6, 0.0));
        add(&mut scene, root, cube, at(0.0, 15.0, 0.0));
        scene.update_nodes();

        assert_eq!(scene.pick(400.0, 300.0), None);
        let camera = scene.active_camera().unwrap();
        let seen = camera.get_projection() * camera.get_view();
        let middle = seen * Vec3::new(2.0, 0.0, 1.0).extend(1.0);
        let (x, y) = (middle.x / middle.w, middle.y / middle.w);
        let (x, y) = ((x + 1.0) * 400.0, (y + 1.0) * 300.0);
        assert!(x > 400.0 && y < 300.0, "to the right and up: {x}, {y}");
        assert_eq!(scene.pick(x, y).unwrap().node, right_up);
    }

    /// Leaving nodes out by their boxes, and in the order of the boxes, changes nothing.
    #[test]
    fn boxes_change_nothing() {
        let mut seed = 7u32;
        let mut random = |from: f32, to: f32| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            from + (to - from) * (seed >> 8) as f32 / (1 << 24) as f32
        };
        let mut scene = Scene::new();
        let root = scene.create_root_node(None);
        let mut nodes = Vec::new();
        for _ in 0..60 {
            let mut point = || [random(-1.0, 1.0), random(-1.0, 1.0), random(-1.0, 1.0)];
            let points: Vec<_> = (0..24).map(|_| point()).collect();
            let mesh = mesh(&mut scene, &points);
            let transform = at(random(-4.0, 4.0), random(-4.0, 4.0), random(-4.0, 4.0))
                * Mat4::from_angle_x(Deg(random(0.0, 360.0)))
                * Mat4::from_nonuniform_scale(random(0.3, 2.0), random(-2.0, -0.3), 1.0);
            nodes.push((add(&mut scene, root, mesh, transform), points, transform));
        }
        scene.update_nodes();

        let mut hits = 0;
        for i in 0..2000 {
            let origin = Point3::new(random(-8.0, 8.0), random(-8.0, 8.0), random(-8.0, 8.0));
            let to = Vec3::new(random(-3.0, 3.0), random(-3.0, 3.0), random(-3.0, 3.0));
            let ray = Ray::new(origin, to - origin.to_vec());
            let options = RaycastOptions {
                back_faces: i % 2 == 0,
            };
            let mut nearest: Option<(f64, usize, usize)> = None;
            for (node, points, transform) in &nodes {
                let local = LocalRay::new(&ray, transform).unwrap();
                for (triangle, points) in points.chunks_exact(3).enumerate() {
                    let corners = [points[0].into(), points[1].into(), points[2].into()];
                    let met = local.meets(corners);
                    let met = met.filter(|m| m.distance >= 0.0 && (options.back_faces || !m.back));
                    if let Some(met) = met {
                        if nearest.is_none_or(|n| met.distance < n.0) {
                            nearest = Some((met.distance, *node, triangle));
                        }
                    }
                }
            }
            let found = scene.raycast(&ray, &options);
            assert_eq!(
                found.map(|h| (h.node, h.triangle)),
                nearest.map(|n| (n.1, n.2))
            );
            hits += found.is_some() as i32;
        }
        assert!((200..2000).contains(&hits), "{hits} hits of 2000");
    }
}
