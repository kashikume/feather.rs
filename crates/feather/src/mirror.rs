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
//! to know nothing about mirrors.
//!
//! Mirrors show each other (`Scene::seen_mirrors`). Each is drawn at most once a frame, for the
//! eye that sees it most directly: the camera's, or else the camera's reflection in another
//! mirror. The deepest are drawn first, so a mirror seen in another one is there already; only
//! where mirrors see each other in a loop does one show the other as it was a frame ago, which
//! repeats the reflections endlessly. As a mirror has one texture, one seen both directly and in
//! another mirror is right directly, and there a little off.
//!
//! Seen from behind the glass left and right are swapped, so the
//! glass's shader samples the texture at `(1 - u, v)`.

use anyhow::{bail, Error, Result};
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
    /// Where the scene is seen from: the eye's reflection, behind the glass.
    pub eye: Point3,
}

/// A mirror's glass in the world.
struct Glass<'a> {
    model: Mat4,
    bounds: &'a Aabb,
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
    Ok(Some(MirrorView {
        view,
        projection,
        eye: Point3::new(reflected.x, reflected.y, reflected.z),
    }))
}

impl Scene {
    /// How `mirror` reflects the scene for the active camera, or `None` when the camera doesn't
    /// see it: its glass is hidden, out of the camera's view or seen from behind. Uses the
    /// transforms computed by `update_nodes`. Fails when the mirror can't work.
    pub fn mirror_view(&self, mirror: &Mirror) -> Result<Option<MirrorView>> {
        let Some(camera) = self.active_camera() else {
            return Ok(None);
        };
        let Some(glass) = self.mirror_glass(mirror)? else {
            return Ok(None);
        };
        let seen = camera.get_projection() * camera.get_view();
        glass.seen(camera.get_eye_position(), &seen, camera.get_far())
    }

    /// Which of `mirrors` to draw this frame, by handle, and how: those the active camera sees,
    /// and those seen in them, and so on. In the order to draw them: a mirror comes after all
    /// those seen in it, but for one of them where they see each other in a loop. And the
    /// mirrors that can't work, with why.
    pub fn seen_mirrors(
        &self,
        mirrors: &[&Mirror],
    ) -> (Vec<(usize, MirrorView)>, Vec<(usize, Error)>) {
        let mut problems = Vec::new();
        let Some(camera) = self.active_camera() else {
            return (Vec::new(), problems);
        };
        let mut glasses = Vec::new();
        for mirror in mirrors {
            // From the camera's eye only to learn whether the mirror can work: that doesn't
            // depend on where it is seen from.
            let glass = self.mirror_glass(mirror).and_then(|glass| {
                if let Some(glass) = &glass {
                    mirror_view(camera.get_eye_position(), &glass.model, glass.bounds, 1.0)?;
                }
                Ok(glass)
            });
            match glass {
                Ok(Some(glass)) => glasses.push((mirror.handle, glass)),
                Ok(None) => {}
                Err(e) => problems.push((mirror.handle, e)),
            }
        }

        // How each is seen: from the camera, then from each mirror seen, the nearest to the
        // camera (in reflections) first.
        let far = camera.get_far();
        let mut views: Vec<Option<MirrorView>> = vec![None; glasses.len()];
        let seen_from = |eye: Point3, view_projection: Mat4| -> Vec<(usize, MirrorView)> {
            let seen = |(i, (_, glass)): (usize, &(usize, Glass))| {
                let view = glass.seen(eye, &view_projection, far).ok().flatten()?;
                Some((i, view))
            };
            glasses.iter().enumerate().filter_map(seen).collect()
        };
        let direct = seen_from(
            camera.get_eye_position(),
            camera.get_projection() * camera.get_view(),
        );
        // The mirrors in the order found, and those each of them shows.
        let mut found = Vec::new();
        for (i, view) in direct {
            views[i] = Some(view);
            found.push(i);
        }
        let mut shows: Vec<Vec<usize>> = vec![Vec::new(); glasses.len()];
        let mut next = 0;
        while let Some(&i) = found.get(next) {
            next += 1;
            let view = views[i].unwrap();
            for (other, reflected) in seen_from(view.eye, view.projection * view.view) {
                if other == i {
                    continue;
                }
                shows[i].push(other);
                if views[other].is_none() {
                    views[other] = Some(reflected);
                    found.push(other);
                }
            }
        }

        // Depth first, each after what it shows.
        let mut order = Vec::new();
        let mut visited = vec![false; glasses.len()];
        for start in found {
            // The mirrors on the way to the current one, and how many each has gone through.
            let mut path = Vec::new();
            if !std::mem::replace(&mut visited[start], true) {
                path.push((start, 0));
            }
            while let Some((i, gone)) = path.last_mut() {
                if let Some(&other) = shows[*i].get(*gone) {
                    *gone += 1;
                    if !std::mem::replace(&mut visited[other], true) {
                        path.push((other, 0));
                    }
                } else {
                    order.push((glasses[*i].0, views[*i].unwrap()));
                    path.pop();
                }
            }
        }
        (order, problems)
    }

    /// Where `mirror`'s glass is; `None` while it is hidden. Fails when the mirror can't work.
    fn mirror_glass(&self, mirror: &Mirror) -> Result<Option<Glass<'_>>> {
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
        if self
            .active_camera()
            .is_some_and(|c| c.get_projection_kind() != Projection::Perspective)
        {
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
        Ok(Some(Glass { model, bounds }))
    }
}

impl Glass<'_> {
    /// How the glass reflects the scene for `eye`, if its front is in what `view_projection`
    /// shows.
    fn seen(&self, eye: Point3, view_projection: &Mat4, far: f32) -> Result<Option<MirrorView>> {
        let view = mirror_view(eye, &self.model, self.bounds, far)?;
        let frustum = Frustum::from_matrix(view_projection);
        Ok(view.filter(|_| frustum.intersects(self.bounds, &self.model)))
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
            assert!((view.eye - camera).magnitude() < 1e-4);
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

    /// Adds a 2 x 2 mirror to `scene` (from `scene()`), placed by `transform`.
    fn add_mirror(scene: &mut Scene, transform: Mat4) -> usize {
        let mesh = scene.meshes.iter().next().unwrap().get_handle();
        let root = scene.root_nodes()[0];
        let node = scene.create_node(None, root).unwrap();
        scene.node_set_mesh(node, mesh).unwrap();
        scene.get_node_mut(node).unwrap().set_transform(transform);
        let options = SceneTextureOptions { msaa: true };
        let atlas = scene.add_atlas(Atlas::scene_texture(None, 64, 64, options));
        let mirror = scene.add_mirror(Mirror::new(node, atlas)).unwrap();
        scene.update_nodes();
        mirror
    }

    fn seen(scene: &Scene) -> Vec<(usize, MirrorView)> {
        let (seen, problems) = scene.seen_mirrors(&scene.mirrors().collect::<Vec<_>>());
        assert!(problems.is_empty(), "{problems:?}");
        seen
    }

    #[test]
    fn a_mirror_behind_the_camera_is_seen_in_the_one_before_it() {
        let (mut scene, front) = scene();
        // Behind the camera (which is at z = 5), facing the first mirror.
        let turned = Mat4::from_angle_y(Deg(180.0));
        let back = add_mirror(
            &mut scene,
            Mat4::from_translation(Vec3::new(0.0, 0.0, 8.0)) * turned,
        );
        assert!(
            view_in(&scene, back).unwrap().is_none(),
            "the camera sees it"
        );

        // The deeper one first; each once, though they see each other for ever.
        let order = seen(&scene);
        assert_eq!(order.iter().map(|s| s.0).collect::<Vec<_>>(), [back, front]);
        // The camera's reflection in the first, and that one's in the second.
        let near = |p: Point3, z: f32| (p - Point3::new(0.0, 0.0, z)).magnitude() < 1e-3;
        assert!(near(order[1].1.eye, -5.0), "{:?}", order[1].1.eye);
        assert!(near(order[0].1.eye, 21.0), "{:?}", order[0].1.eye);

        // The camera looks away from both: nothing.
        let camera = scene.active_camera_mut().unwrap();
        camera.set_view(
            Point3::new(0.0, 0.0, 5.0),
            Point3::new(9.0, 0.0, 5.0),
            Vec3::new(0.0, 1.0, 0.0),
        );
        assert!(seen(&scene).is_empty());
    }

    #[test]
    fn mirrors_the_camera_sees_are_drawn_for_the_camera() {
        // Two at a right angle, as in a corner: each is in the other too.
        let (mut scene, front) = scene();
        let place = Mat4::from_translation(Vec3::new(-1.0, 0.0, 1.0));
        let side = add_mirror(&mut scene, place * Mat4::from_angle_y(Deg(90.0)));
        look(scene.active_camera_mut().unwrap(), 5.0, 0.0);
        let order = seen(&scene);
        assert_eq!(order.len(), 2);
        for (mirror, view) in order {
            assert!(mirror == front || mirror == side);
            assert_eq!(Some(view), view_in(&scene, mirror).unwrap());
        }
    }

    #[test]
    fn without_a_loop_a_mirror_comes_after_those_it_shows() {
        // The camera sees both. The small one, before the first and facing it at a slant, is
        // seen in the first or shows it, as the camera moves: whichever way, and in whichever
        // order they are listed, the one shown comes first.
        let shown_in = |scene: &Scene, order: &[(usize, MirrorView)], a: usize, b: usize| {
            let glass = scene
                .mirror_glass(scene.get_mirror(a).unwrap())
                .unwrap()
                .unwrap();
            let by = order.iter().find(|s| s.0 == b).unwrap().1;
            let seen = glass.seen(by.eye, &(by.projection * by.view), 100.0);
            seen.unwrap().is_some()
        };
        let mut one_way = [0, 0];
        for step in 0..360 {
            let (mut scene, front) = scene();
            let place = Mat4::from_translation(Vec3::new(-2.5, 0.0, 1.5));
            let turn = Mat4::from_angle_y(Deg(step as f32));
            let side = add_mirror(&mut scene, place * turn);
            look(scene.active_camera_mut().unwrap(), 5.0, 0.0);
            for listed in [[front, side], [side, front]] {
                let listed = listed.map(|m| scene.get_mirror(m).unwrap());
                let (order, _) = scene.seen_mirrors(&listed);
                if order.len() < 2 {
                    continue;
                }
                let (first, second) = (order[0].0, order[1].0);
                let forward = shown_in(&scene, &order, first, second);
                let backward = shown_in(&scene, &order, second, first);
                assert!(forward || !backward, "at {step}: {second} is a frame late");
                if forward && !backward {
                    one_way[(first == front) as usize] += 1;
                }
            }
        }
        assert!(one_way.iter().sum::<i32>() > 0, "{one_way:?}");
    }

    #[test]
    fn mirrors_that_do_not_see_each_other_stay_out() {
        let (mut scene, front) = scene();
        // On the same wall out of view, and behind the first mirror, facing away or towards it.
        add_mirror(
            &mut scene,
            Mat4::from_translation(Vec3::new(50.0, 0.0, 0.0)),
        );
        let behind = Mat4::from_translation(Vec3::new(0.0, 0.0, -3.0));
        add_mirror(&mut scene, behind * Mat4::from_angle_y(Deg(180.0)));
        let order = seen(&scene);
        assert_eq!(order.iter().map(|s| s.0).collect::<Vec<_>>(), [front]);
    }

    #[test]
    fn a_mirror_that_cannot_work_is_a_problem_and_the_others_are_drawn() {
        let (mut scene, front) = scene();
        let mut sheared = Mat4::identity();
        sheared.y.x = 0.5;
        let bad = add_mirror(&mut scene, sheared);
        let (seen, problems) = scene.seen_mirrors(&scene.mirrors().collect::<Vec<_>>());
        assert_eq!(seen.iter().map(|s| s.0).collect::<Vec<_>>(), [front]);
        assert_eq!(problems.len(), 1);
        assert_eq!(problems[0].0, bad);
        assert!(problems[0].1.to_string().contains("sheared"));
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
