//! Mirrors: flat rectangles showing the scene they stand in.
//!
//! A mirror joins a node, its glass, with a scene texture (`Atlas::scene_texture`) of the same
//! scene. Every frame the glass is in view, the engine draws the scene once more, into that
//! texture, as the glass reflects it (`mirror_view`); the glass's material shows the texture.
//!
//! The scene is drawn from where the eye is reflected in the glass's plane, looking through the
//! glass as through a window: the sides of the view go through the glass's edges and its near
//! plane is the glass's plane. So the texture covers exactly the glass, nothing behind the mirror
//! gets in, and the view is an ordinary camera's: triangles keep their winding, and shaders need
//! to know nothing about mirrors. Seen from behind the glass left and right are swapped, so the
//! glass's shader samples the texture at `(1 - u, v)`.

use anyhow::{bail, Result};
use cgmath::{InnerSpace, Matrix};

use super::bounds::{Aabb, Frustum};
use super::camera::{Projection, VULKAN_CORRECTION};
use super::math::{Mat3, Mat4, Point3, Vec3};
use super::object::Object;
use super::scene::Scene;

/// A mirror of a scene (`Scene::add_mirror`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mirror {
    handle: usize,
    node: usize,
    atlas: usize,
}

impl Mirror {
    /// A mirror whose glass is the node `node`, its reflection drawn into the scene texture
    /// `atlas`.
    ///
    /// The node's mesh must be a flat rectangle in its own XY plane, facing +Z, with texture
    /// coordinates across it, as `MeshBuilderPlane` makes. The node can be moved, turned and
    /// scaled, but not sheared.
    pub fn new(node: usize, atlas: usize) -> Self {
        Self {
            handle: usize::MAX,
            node,
            atlas,
        }
    }

    /// Handle of the glass's node.
    pub fn get_node(&self) -> usize {
        self.node
    }

    /// Handle of the scene texture the reflection is drawn into.
    pub fn get_atlas(&self) -> usize {
        self.atlas
    }
}

impl Object for Mirror {
    fn get_name(&self) -> Option<String> {
        None
    }

    fn set_handle(&mut self, handle: usize) {
        self.handle = handle;
    }

    fn get_handle(&self) -> usize {
        self.handle
    }
}

/// How the scene is seen in a mirror: what its texture is drawn with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MirrorView {
    pub view: Mat4,
    /// For Vulkan's clip space (y down, depth 0..1), as `Camera::get_projection`.
    pub projection: Mat4,
}

/// The least cosine between the glass's sides taken for a sheared rectangle.
const SHEARED: f32 = 1e-3;
/// How thick the glass's mesh may be, and how near its plane the eye may come, as parts of the
/// glass's size.
const THIN: f32 = 1e-4;

/// The view reflected by a glass filling the XY rectangle of `bounds`, moved by `model`, seen
/// from `eye`; things up to `far` in front of the glass are drawn. `None` when the eye is behind
/// the glass or in its plane. Fails when the glass isn't a flat rectangle.
pub fn mirror_view(
    eye: Point3,
    model: &Mat4,
    bounds: &Aabb,
    far: f32,
) -> Result<Option<MirrorView>> {
    let half = bounds.half_extents();
    if half.z > THIN * half.x.max(half.y) {
        bail!("its mesh isn't flat (in its own XY plane)");
    }
    let (right, up) = (model.x.truncate() * half.x, model.y.truncate() * half.y);
    let (half_width, half_height) = (right.magnitude(), up.magnitude());
    if !(half_width > 0.0 && half_height > 0.0) {
        bail!("its glass has no area");
    }
    let (right, up) = (right / half_width, up / half_height);
    if right.dot(up).abs() > SHEARED {
        bail!("its glass is sheared, not a rectangle");
    }
    // The front: where the mesh's triangles face, also when the transform flips Z.
    let normal = right.cross(up);

    let center = (model * bounds.center().extend(1.0)).truncate();
    let eye = Vec3::new(eye.x, eye.y, eye.z);
    let distance = (eye - center).dot(normal);
    if distance <= THIN * half_width.max(half_height) {
        return Ok(None);
    }
    let reflected = eye - normal * (2.0 * distance);

    // Behind the glass, looking out through it: right is the glass's left.
    let (x, y, z) = (-right, up, -normal);
    let rotation = Mat3::from_cols(x, y, z).transpose();
    let mut view = Mat4::from(rotation);
    view.w = (rotation * -reflected).extend(1.0);

    // The glass's edges, on the near plane.
    let glass = center - reflected;
    let (cx, cy) = (glass.dot(x), glass.dot(y));
    let projection = VULKAN_CORRECTION
        * cgmath::frustum(
            cx - half_width,
            cx + half_width,
            cy - half_height,
            cy + half_height,
            distance,
            distance + far,
        );
    Ok(Some(MirrorView { view, projection }))
}

impl Scene {
    /// How `mirror` reflects the scene for the active camera, or `None` when it needn't be
    /// drawn: its glass is hidden, out of the camera's view or seen from behind. Uses the
    /// transforms computed by `update_nodes`. Fails when the mirror can't work.
    pub fn mirror_view(&self, mirror: &Mirror) -> Result<Option<MirrorView>> {
        if self
            .get_atlas(mirror.atlas)
            .is_none_or(|a| a.get_scene_texture().is_none())
        {
            bail!("atlas {} isn't a scene texture", mirror.atlas);
        }
        let Some(node) = self.get_node(mirror.node) else {
            bail!("node {} not found", mirror.node);
        };
        let Some(bounds) = node.get_mesh().and_then(|m| self.get_mesh(m)?.get_bounds()) else {
            bail!("its node has no mesh");
        };
        let Some(camera) = self.active_camera() else {
            return Ok(None);
        };
        if camera.get_projection_kind() != Projection::Perspective {
            bail!("the camera is orthographic; mirrors need a perspective one");
        }

        let mut ancestor = Some(node);
        while let Some(n) = ancestor {
            if !n.is_visible() {
                return Ok(None);
            }
            ancestor = n.get_parent().and_then(|p| self.get_node(p));
        }
        let model = node.get_global_transform().unwrap_or(node.get_transform());
        let view = mirror_view(camera.get_eye_position(), &model, bounds, camera.get_far())?;
        let frustum = Frustum::from_matrix(&(camera.get_projection() * camera.get_view()));
        Ok(view.filter(|_| frustum.intersects(bounds, &model)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::atlas::{Atlas, SceneTextureOptions};
    use crate::camera::{Camera, ScreenOrigin, ScreenUnits};
    use crate::math::{Vec2, Vec4};
    use crate::meshbuilderplane::MeshBuilderPlane;
    use cgmath::{Deg, SquareMatrix};

    /// A 2 x 3 glass, off its node's origin.
    fn glass() -> Aabb {
        Aabb::new(Vec3::new(-0.5, 0.0, 0.0), Vec3::new(1.5, 3.0, 0.0))
    }

    /// The glass somewhere in the world, turned, scaled and facing its `+Z`.
    fn models() -> Vec<Mat4> {
        let place = Mat4::from_translation(Vec3::new(3.0, -2.0, 1.0));
        let turn = Mat4::from_angle_x(Deg(75.0)) * Mat4::from_angle_y(Deg(-30.0));
        vec![
            Mat4::identity(),
            Mat4::from_angle_x(Deg(90.0)),
            place * turn,
            place * turn * Mat4::from_nonuniform_scale(0.5, 2.0, 7.0),
            place * turn * Mat4::from_nonuniform_scale(1.0, 1.0, -1.0),
        ]
    }

    fn point(v: Vec4) -> Point3 {
        Point3::new(v.x, v.y, v.z)
    }

    /// Where `p` is in the texture: `(u, v, depth)`, `v` down.
    fn project(view: &MirrorView, p: Vec3) -> Vec3 {
        let c = view.projection * view.view * p.extend(1.0);
        Vec3::new((c.x / c.w + 1.0) / 2.0, (c.y / c.w + 1.0) / 2.0, c.z / c.w)
    }

    /// Eyes in front of the glass, in units of its own space (z: distance).
    const EYES: [(f32, f32, f32); 5] = [
        (0.5, 1.5, 2.0),
        (0.0, 1.0, 0.1),
        (-6.0, 1.0, 1.0),
        (4.0, 9.0, 3.0),
        (0.5, -5.0, 12.0),
    ];

    /// The glass's own axes in the world, of unit length: right, up, front; and its centre.
    fn axes(model: &Mat4) -> (Vec3, Vec3, Vec3, Vec3) {
        let right = model.x.truncate().normalize();
        let up = model.y.truncate().normalize();
        let center = (model * glass().center().extend(1.0)).truncate();
        (right, up, right.cross(up), center)
    }

    #[test]
    fn the_texture_has_what_the_glass_reflects() {
        for model in models() {
            let (right, up, front, center) = axes(&model);
            for (ex, ey, distance) in EYES {
                let eye = center + right * ex + up * ey + front * distance;
                let view = mirror_view(Point3::new(eye.x, eye.y, eye.z), &model, &glass(), 50.0)
                    .unwrap()
                    .unwrap();
                for at in [(0.1, 0.2), (0.5, 0.5), (0.9, 0.3), (0.25, 0.95)] {
                    // A point of the glass at texture coordinates `at` (v down, as
                    // `MeshBuilderPlane` has them) ...
                    let b = glass();
                    let on_glass = (model
                        * Vec4::new(
                            b.min.x + (b.max.x - b.min.x) * at.0,
                            b.max.y - (b.max.y - b.min.y) * at.1,
                            0.0,
                            1.0,
                        ))
                    .truncate();
                    // ... shows whatever the reflected ray hits: the angles are the same.
                    let ray = on_glass - eye;
                    let reflected = ray - front * (2.0 * ray.dot(front));
                    for t in [0.01, 1.0, 3.0] {
                        let seen = project(&view, on_glass + reflected * t);
                        let error = Vec2::new(seen.x - (1.0 - at.0), seen.y - at.1);
                        assert!(error.magnitude() < 2e-3, "{seen:?} for {at:?}");
                        assert!(seen.z > 0.0 && seen.z < 1.0, "{seen:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn things_behind_the_glass_are_cut_off() {
        for model in models() {
            let (_, _, front, center) = axes(&model);
            let eye = center + front * 2.0;
            let view = mirror_view(Point3::new(eye.x, eye.y, eye.z), &model, &glass(), 50.0)
                .unwrap()
                .unwrap();
            assert!(project(&view, center + front * 0.01).z > 0.0);
            assert!(project(&view, center - front * 0.01).z < 0.0);
            let frustum = Frustum::from_matrix(&(view.projection * view.view));
            let small = Aabb::new(Vec3::new(-0.1, -0.1, -0.1), Vec3::new(0.1, 0.1, 0.1));
            let at = |d: f32| Mat4::from_translation(center + front * d);
            assert!(frustum.intersects(&small, &at(0.5)));
            assert!(!frustum.intersects(&small, &at(-0.5)));
        }
    }

    #[test]
    fn the_view_is_an_ordinary_cameras() {
        // A rotation, not a reflection: triangles keep their winding. And its inverse has the
        // reflected eye, which shaders take for the camera.
        for model in models() {
            let (right, _, front, center) = axes(&model);
            let eye = center + right + front * 2.0;
            let view = mirror_view(Point3::new(eye.x, eye.y, eye.z), &model, &glass(), 50.0)
                .unwrap()
                .unwrap();
            assert!((view.view.determinant() - 1.0).abs() < 1e-4);
            let camera = point(view.view.invert().unwrap().w);
            let expected = center + right - front * 2.0;
            assert!((Vec3::new(camera.x, camera.y, camera.z) - expected).magnitude() < 1e-4);
        }
    }

    #[test]
    fn nothing_from_behind_or_in_the_plane() {
        let at = |z| mirror_view(Point3::new(0.5, 1.0, z), &Mat4::identity(), &glass(), 50.0);
        assert!(at(1.0).unwrap().is_some());
        assert!(at(0.0).unwrap().is_none());
        assert!(at(-1.0).unwrap().is_none());
    }

    #[test]
    fn a_glass_that_is_no_flat_rectangle_is_an_error() {
        let eye = Point3::new(0.0, 0.0, 5.0);
        let error = |model: Mat4, bounds: Aabb| {
            mirror_view(eye, &model, &bounds, 50.0)
                .unwrap_err()
                .to_string()
        };
        let thick = Aabb::new(Vec3::new(-1.0, -1.0, -0.1), Vec3::new(1.0, 1.0, 0.1));
        assert!(error(Mat4::identity(), thick).contains("flat"));
        let mut sheared = Mat4::identity();
        sheared.y.x = 0.3;
        assert!(error(sheared, glass()).contains("sheared"));
        assert!(error(Mat4::from_scale(0.0), glass()).contains("no area"));
    }

    /// A scene with a 2 x 2 mirror at the origin facing +Z, its camera 5 in front of it.
    fn scene() -> (Scene, usize) {
        let mut scene = Scene::new();
        let mesh = MeshBuilderPlane::new((-1.0, 1.0), (-1.0, 1.0), (1, 1))
            .build(&mut scene, None)
            .unwrap();
        let root = scene.create_root_node(None);
        let node = scene.create_node(None, root).unwrap();
        scene.node_set_mesh(node, mesh).unwrap();
        let atlas = scene.add_atlas(Atlas::scene_texture(
            None,
            64,
            64,
            SceneTextureOptions { msaa: true },
        ));
        let mut camera = Camera::perspective();
        look(&mut camera, 5.0, 0.0);
        scene.add_camera(camera);
        let mirror = scene.add_mirror(Mirror::new(node, atlas)).unwrap();
        scene.update_nodes();
        (scene, mirror)
    }

    fn look(camera: &mut Camera, z: f32, target_z: f32) {
        camera.set_view(
            Point3::new(0.0, 0.0, z),
            Point3::new(0.0, 0.0, target_z),
            Vec3::new(0.0, 1.0, 0.0),
        );
    }

    fn view_in(scene: &Scene, mirror: usize) -> Result<Option<MirrorView>> {
        scene.mirror_view(scene.get_mirror(mirror).unwrap())
    }

    #[test]
    fn a_mirror_is_drawn_only_while_its_front_is_in_view() {
        let (mut scene, mirror) = scene();
        assert!(view_in(&scene, mirror).unwrap().is_some());
        // Looking away; then from behind.
        look(scene.active_camera_mut().unwrap(), 5.0, 9.0);
        assert!(view_in(&scene, mirror).unwrap().is_none());
        look(scene.active_camera_mut().unwrap(), -5.0, 0.0);
        assert!(view_in(&scene, mirror).unwrap().is_none());
        look(scene.active_camera_mut().unwrap(), 5.0, 0.0);
        assert!(view_in(&scene, mirror).unwrap().is_some());
        // Hidden with its parent.
        let root = scene.root_nodes()[0];
        scene.get_node_mut(root).unwrap().set_visible(false);
        assert!(view_in(&scene, mirror).unwrap().is_none());
    }

    #[test]
    fn an_orthographic_camera_has_no_mirrors() {
        let (mut scene, mirror) = scene();
        let flat = scene.add_camera(Camera::orthographic(
            ScreenOrigin::Center,
            ScreenUnits::Height(4.0),
        ));
        scene.set_active_camera(flat).unwrap();
        let error = view_in(&scene, mirror).unwrap_err().to_string();
        assert!(error.contains("orthographic"), "{error}");
    }

    #[test]
    fn mirrors_are_checked_when_added_and_go_with_their_nodes() {
        let (mut scene, mirror) = scene();
        let (node, atlas) = {
            let m = scene.get_mirror(mirror).unwrap();
            (m.get_node(), m.get_atlas())
        };
        let mut error = |m: Mirror| scene.add_mirror(m).unwrap_err().to_string();
        assert!(error(Mirror::new(99, atlas)).contains("Node 99"));
        assert!(error(Mirror::new(node, 99)).contains("Atlas 99"));
        // One texture, one mirror.
        assert!(error(Mirror::new(node, atlas)).contains("another mirror's"));

        scene.remove_node(node).unwrap();
        assert!(scene.get_mirror(mirror).is_none());
        assert_eq!(scene.mirrors().count(), 0);
    }

    #[test]
    fn a_removed_mirror_frees_its_texture() {
        let (mut scene, mirror) = scene();
        let again = scene.get_mirror(mirror).unwrap().clone();
        scene.remove_mirror(mirror);
        assert_eq!(scene.mirrors().count(), 0);
        scene.add_mirror(again).unwrap();
        assert_eq!(scene.mirrors().count(), 1);
    }
}
