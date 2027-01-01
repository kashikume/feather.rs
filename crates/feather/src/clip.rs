//! Clipping: a node, with everything below it, drawn only inside a rectangle
//! (`Node::set_clip`), e.g. a list that scrolls in its view.
//!
//! The rectangle is in the node's own X and Y, so it follows the node, the window's size and the
//! camera. What is under several clips is drawn in what they have in common.
//!
//! The renderer cuts with the GPU's scissor, an upright rectangle of whole pixels: the smallest
//! one around the clip's four corners as the camera sees them. For a node that isn't rotated, seen
//! by an orthographic camera, that is the clip itself. For a rotated node or a perspective camera
//! it cuts too little, never too much. What of the clip is behind the camera doesn't count.
//!
//! Clips that share an edge share it in pixels too: no gap and no overlap, wherever the edge is.
//!
//! - Nodes wholly outside their clip aren't drawn at all (but for those with
//!   `Node::set_culled(false)`, which the scissor cuts); nothing is drawn under an empty clip.
//! - Nodes with different clips aren't drawn together as instances; those cut to the same pixels
//!   are, whichever nodes their clips are on.
//! - A texture scene is clipped in its texture's pixels. In a mirror, a clipped node is clipped
//!   as the mirror sees it, by the same rule.
//! - Shadows aren't clipped: a clip is about the camera's image, and the light has another. What
//!   is cut away still casts its whole shadow.
//! - `Scene::pick` doesn't find what is cut away. `Scene::raycast` does, as its ray needn't be the
//!   camera's; see `Scene::is_clipped_at`.

use cgmath::Vector4;

use super::bounds::Frustum;
use super::math::{Mat4, Vec2, Vec4};
use super::scene::Scene;

/// A rectangle in a node's own X and Y (Y up, as in its meshes), at its Z = 0. With `min` beyond
/// `max`, or a number that isn't finite, it is empty. See the module's documentation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClipRect {
    pub min: Vec2,
    pub max: Vec2,
}

impl ClipRect {
    pub fn new(min: Vec2, max: Vec2) -> Self {
        Self { min, max }
    }

    fn is_empty(&self) -> bool {
        let numbers = [self.min.x, self.min.y, self.max.x, self.max.y];
        !numbers.iter().all(|n| n.is_finite())
            || self.min.x >= self.max.x
            || self.min.y >= self.max.y
    }
}

/// Whole pixels of an image, from its top left corner with Y going down: `left..right` and
/// `top..bottom`. Images are at most 65,535 pixels wide and high (GPUs draw into 16,384 or so).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PixelRect {
    pub left: u16,
    pub top: u16,
    pub right: u16,
    pub bottom: u16,
}

impl PixelRect {
    const EMPTY: Self = Self {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };

    pub fn is_empty(&self) -> bool {
        self.left >= self.right || self.top >= self.bottom
    }

    /// Whether the point `(x, y)` is in one of the pixels.
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.left as f32
            && x < self.right as f32
            && y >= self.top as f32
            && y < self.bottom as f32
    }

    /// The pixels in both; every empty rectangle is the same one.
    fn intersection(&self, other: &Self) -> Self {
        let both = Self {
            left: self.left.max(other.left),
            top: self.top.max(other.top),
            right: self.right.min(other.right),
            bottom: self.bottom.min(other.bottom),
        };
        if both.is_empty() {
            Self::EMPTY
        } else {
            both
        }
    }
}

/// How the image that is drawn sees the scene: what turns a clip into pixels.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ClipView {
    view_projection: Mat4,
    width: u16,
    height: u16,
}

/// A clip in effect on a part of the scene, cut to those around it.
#[derive(Clone, Debug)]
pub(crate) struct ActiveClip {
    pub pixels: PixelRect,
    /// What the camera sees through those pixels; `None` when there are none.
    pub frustum: Option<Frustum>,
}

impl ClipView {
    pub fn new(view_projection: Mat4, width: u32, height: u32) -> Self {
        Self {
            view_projection,
            width: width.min(u16::MAX as u32) as u16,
            height: height.min(u16::MAX as u32) as u16,
        }
    }

    /// The pixels `clip` leaves of the image, on a node with the global transform `model`.
    pub fn pixels(&self, clip: &ClipRect, model: &Mat4) -> PixelRect {
        if clip.is_empty() {
            return PixelRect::EMPTY;
        }
        let to_image = (self.view_projection * model).cast::<f64>().unwrap();
        let corners = [
            (clip.min.x, clip.min.y),
            (clip.max.x, clip.min.y),
            (clip.max.x, clip.max.y),
            (clip.min.x, clip.max.y),
        ]
        .map(|(x, y)| to_image * Vector4::new(x as f64, y as f64, 0.0, 1.0));

        // The box around the corners before the camera, and around the points where the edges
        // that go behind it end.
        const NEAREST: f64 = 1e-5;
        let (mut left, mut top) = (f64::INFINITY, f64::INFINITY);
        let (mut right, mut bottom) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
        let mut add = |p: Vector4<f64>| {
            let x = (p.x / p.w + 1.0) / 2.0 * self.width as f64;
            let y = (p.y / p.w + 1.0) / 2.0 * self.height as f64;
            (left, right) = (left.min(x), right.max(x));
            (top, bottom) = (top.min(y), bottom.max(y));
        };
        for (i, &a) in corners.iter().enumerate() {
            let b = corners[(i + 1) % 4];
            if a.w >= NEAREST {
                add(a);
            }
            if (a.w >= NEAREST) != (b.w >= NEAREST) {
                add(a + (b - a) * ((NEAREST - a.w) / (b.w - a.w)));
            }
        }
        if !(left < right && top < bottom) {
            return PixelRect::EMPTY;
        }
        let pixels = PixelRect {
            left: edge(left, self.width),
            top: edge(top, self.height),
            right: edge(right, self.width),
            bottom: edge(bottom, self.height),
        };
        pixels.intersection(&pixels)
    }

    /// `clip`, on a node with the global transform `model`, inside `outer`. `None` when it cuts
    /// nothing off the image.
    pub fn activate(
        &self,
        clip: &ClipRect,
        model: &Mat4,
        outer: Option<&ActiveClip>,
    ) -> Option<ActiveClip> {
        let whole = PixelRect {
            left: 0,
            top: 0,
            right: self.width,
            bottom: self.height,
        };
        let outer = outer.map_or(whole, |o| o.pixels);
        let pixels = self.pixels(clip, model).intersection(&outer);
        (pixels != whole).then(|| ActiveClip {
            pixels,
            frustum: (!pixels.is_empty()).then(|| self.frustum(&pixels)),
        })
    }

    /// What is seen through `pixels`: the view-projection with them stretched over the image.
    fn frustum(&self, pixels: &PixelRect) -> Frustum {
        let axis = |start: u16, end: u16, size: u16| {
            let (start, end, size) = (start as f32, end as f32, size as f32);
            (size / (end - start), (size - (start + end)) / (end - start))
        };
        let (scale_x, move_x) = axis(pixels.left, pixels.right, self.width);
        let (scale_y, move_y) = axis(pixels.top, pixels.bottom, self.height);
        let stretch = Mat4::from_cols(
            Vec4::new(scale_x, 0.0, 0.0, 0.0),
            Vec4::new(0.0, scale_y, 0.0, 0.0),
            Vec4::new(0.0, 0.0, 1.0, 0.0),
            Vec4::new(move_x, move_y, 0.0, 1.0),
        );
        Frustum::from_matrix(&(stretch * self.view_projection))
    }
}

/// The first pixel after an edge at `x`: the first one whose middle isn't before it, as the GPU
/// draws a triangle ending there. An edge that should be at the middle of a pixel but came out a
/// little off (by its node's transform) still goes to the same side of it.
fn edge(x: f64, size: u16) -> u16 {
    (x - 0.5 - 1.0 / 256.0).ceil().clamp(0.0, size as f64) as u16
}

impl Scene {
    /// Whether a clip (`Node::set_clip`), of the node itself or around it, cuts `node` away at
    /// `(x, y)` in the active camera's image, in pixels from its top left corner like the mouse
    /// events' positions. For the `accept` of a `Scene::raycast_where` with the camera's ray;
    /// `Scene::pick` already asks. Uses the global transforms computed by `update_nodes`.
    pub fn is_clipped_at(&self, node: usize, x: f32, y: f32) -> bool {
        let mut view = None;
        let mut next = Some(node);
        while let Some(node) = next.and_then(|n| self.get_node(n)) {
            next = node.get_parent();
            let Some(clip) = node.get_clip() else {
                continue;
            };
            if view.is_none() {
                let Some(camera) = self.active_camera() else {
                    return false;
                };
                let (width, height) = camera.get_screen_dimention();
                let view_projection = camera.get_projection() * camera.get_view();
                view = Some(ClipView::new(view_projection, width, height));
            }
            let model = node.get_global_transform().unwrap_or(node.get_transform());
            if !view.unwrap().pixels(&clip, &model).contains(x, y) {
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::{Camera, ScreenOrigin, ScreenUnits};
    use crate::math::{Point3, Vec3};
    use crate::meshbuilderplane::MeshBuilderPlane;
    use crate::scene::{Culling, DrawItem};
    use crate::shader::ShaderUniformNames;
    use cgmath::{Deg, SquareMatrix};

    const VERT: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/shaders/basic.vert.spv"));
    const FRAG: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/shaders/basic.frag.spv"));

    fn clip(left: f32, bottom: f32, right: f32, top: f32) -> ClipRect {
        ClipRect::new(Vec2::new(left, bottom), Vec2::new(right, top))
    }

    fn px(left: u16, top: u16, right: u16, bottom: u16) -> PixelRect {
        PixelRect {
            left,
            top,
            right,
            bottom,
        }
    }

    fn at(x: f32, y: f32) -> Mat4 {
        Mat4::from_translation(Vec3::new(x, y, 0.0))
    }

    /// A camera with a unit a pixel, (0, 0) at the top left corner, Y up.
    fn flat() -> Camera {
        Camera::orthographic(ScreenOrigin::TopLeft, ScreenUnits::Pixels)
    }

    fn view_of(mut camera: Camera, width: u32, height: u32) -> ClipView {
        camera.set_screen_dimention(width, height);
        ClipView::new(camera.get_projection() * camera.get_view(), width, height)
    }

    /// A scene with a root; nodes in it are squares of 10 × 10 units up and right of their place.
    struct Fixture {
        scene: Scene,
        root: usize,
        mesh: usize,
        material: usize,
    }

    fn fixture() -> Fixture {
        let mut scene = Scene::new();
        let camera = scene.add_camera(flat());
        scene.set_active_camera(camera).unwrap();
        let root = scene.create_root_node(None);
        let mesh = MeshBuilderPlane::new((0.0, 10.0), (0.0, 10.0), (1, 1))
            .build(&mut scene, None)
            .unwrap();
        let shader = scene
            .create_shader(
                None,
                VERT,
                FRAG,
                ShaderUniformNames::default().with_texture_sampler("texSampler", None),
            )
            .unwrap();
        let material = scene.create_material(None, shader).unwrap();
        scene.build_missing_mesh_buffers().unwrap();
        Fixture {
            scene,
            root,
            mesh,
            material,
        }
    }

    impl Fixture {
        fn add(&mut self, parent: usize, x: f32, y: f32) -> usize {
            let node = self.scene.create_node(None, parent).unwrap();
            self.scene.node_set_mesh(node, self.mesh).unwrap();
            self.scene.node_set_material(node, self.material).unwrap();
            self.scene
                .get_node_mut(node)
                .unwrap()
                .set_transform(at(x, y));
            node
        }

        fn set(&mut self, node: usize, clip: Option<ClipRect>) {
            self.scene.get_node_mut(node).unwrap().set_clip(clip);
        }

        /// What is drawn in an image of `width` × `height`.
        fn items(&mut self, width: u32, height: u32) -> Vec<DrawItem> {
            self.scene.update_nodes();
            let camera = self.scene.active_camera_mut().unwrap();
            camera.set_screen_dimention(width, height);
            let matrix = camera.get_projection() * camera.get_view();
            let culling = Culling::new(&matrix, None).with_target_size(width, height);
            self.scene.draw_items(Some(&culling))
        }

        /// The clip of `node` in a 200 × 100 image; `None` when the node isn't drawn.
        fn drawn(&mut self, node: usize) -> Option<Option<PixelRect>> {
            let items = self.items(200, 100);
            let item = items.iter().find(|i| i.node == node && i.in_view)?;
            Some(item.clip)
        }
    }

    #[test]
    fn a_clip_is_inherited_nested_changed_and_removed() {
        let mut f = fixture();
        let list = f.add(f.root, 20.0, -50.0);
        let row = f.add(list, 0.0, 0.0);
        let deep = f.add(row, 2.0, 2.0);
        let beside = f.add(f.root, 20.0, -50.0);
        assert_eq!(f.drawn(deep), Some(None));

        f.set(list, Some(clip(0.0, 0.0, 30.0, 40.0)));
        let cut = Some(Some(px(20, 10, 50, 50)));
        for node in [list, row, deep] {
            assert_eq!(f.drawn(node), cut);
        }
        assert_eq!(f.drawn(beside), Some(None));

        // Inside another clip: what both have in common.
        f.set(row, Some(clip(-5.0, 5.0, 8.0, 100.0)));
        assert_eq!(f.drawn(list), cut);
        assert_eq!(f.drawn(row), Some(Some(px(20, 10, 28, 45))));
        assert_eq!(f.drawn(deep), Some(Some(px(20, 10, 28, 45))));

        // It follows its node.
        f.scene
            .get_node_mut(list)
            .unwrap()
            .set_transform(at(25.0, -50.0));
        assert_eq!(f.drawn(deep), Some(Some(px(25, 10, 33, 45))));

        f.set(list, None);
        assert_eq!(f.drawn(list), Some(None));
        assert_eq!(f.drawn(deep), Some(Some(px(20, 0, 33, 45))));
        f.set(row, None);
        assert_eq!(f.drawn(deep), Some(None));
    }

    #[test]
    fn a_disconnected_node_and_one_in_a_removed_ones_place_have_no_clip() {
        let mut f = fixture();
        let list = f.add(f.root, 20.0, -50.0);
        let row = f.add(list, 0.0, 0.0);
        f.set(list, Some(clip(0.0, 0.0, 5.0, 5.0)));
        assert_eq!(f.drawn(row), Some(Some(px(20, 45, 25, 50))));
        f.scene.disconnect_node(row).unwrap();
        f.scene
            .get_node_mut(row)
            .unwrap()
            .set_transform(at(20.0, -50.0));
        assert_eq!(f.drawn(row), Some(None));

        f.scene.remove_node(list).unwrap();
        let new = f.add(f.root, 20.0, -50.0);
        assert_eq!(new, list);
        assert_eq!(f.drawn(new), Some(None));
    }

    #[test]
    fn nothing_is_drawn_under_an_empty_clip_or_one_outside_the_image() {
        let mut f = fixture();
        let list = f.add(f.root, 20.0, -50.0);
        let row = f.add(list, 0.0, 0.0);
        f.scene.get_node_mut(row).unwrap().set_culled(false);
        f.scene.get_node_mut(row).unwrap().set_casts_shadow(true);
        for none in [
            clip(5.0, 5.0, 5.0, 8.0),
            clip(8.0, 0.0, 2.0, 10.0),
            clip(f32::NAN, 0.0, 5.0, 5.0),
            clip(0.0, 0.0, f32::INFINITY, 5.0),
            clip(-90.0, 0.0, -30.0, 10.0),
            clip(500.0, 0.0, 1e30, 10.0),
            clip(0.0, 60.0, 10.0, 90.0),
            clip(0.0, -1e30, 10.0, -60.0),
        ] {
            f.set(list, Some(none));
            let items = f.items(200, 100);
            // The caster still casts its shadow.
            let left: Vec<_> = items.iter().map(|i| (i.node, i.in_view)).collect();
            assert_eq!(left, [(row, false)], "{none:?}");
            assert!(items[0].casts_shadow);
        }
        // Partly outside, it is cut to the image.
        f.set(list, Some(clip(-1e9, -1e9, 5.0, 5.0)));
        assert_eq!(f.drawn(row), Some(Some(px(0, 45, 25, 100))));
        // All around the image, it is no clip.
        f.set(list, Some(clip(-1e9, -1e9, 1e9, 1e9)));
        assert_eq!(f.drawn(row), Some(None));
    }

    #[test]
    fn nodes_outside_their_clip_are_left_out() {
        let mut f = fixture();
        let list = f.scene.create_node(None, f.root).unwrap();
        let rows: Vec<_> = (0..1000)
            .map(|i| f.add(list, 0.0, -10.0 * (i + 1) as f32))
            .collect();
        // Pixels 25 to 55: rows 2 to 5.
        f.set(list, Some(clip(0.0, -55.0, 50.0, -25.0)));
        let nodes: Vec<_> = f.items(200, 20_000).iter().map(|i| i.node).collect();
        assert_eq!(nodes, rows[2..6]);

        // One that is never culled is drawn, and cut.
        f.scene.get_node_mut(rows[9]).unwrap().set_culled(false);
        assert_eq!(f.drawn(rows[9]), Some(Some(px(0, 25, 50, 55))));
    }

    #[test]
    fn pixels_are_those_of_the_image_drawn() {
        let mut f = fixture();
        f.scene
            .active_camera_mut()
            .unwrap()
            .set_units(ScreenUnits::Height(100.0));
        let node = f.add(f.root, 10.0, -20.0);
        f.set(node, Some(clip(0.0, 0.0, 10.0, 10.0)));
        assert_eq!(f.items(200, 100)[0].clip, Some(px(10, 10, 20, 20)));
        assert_eq!(f.items(600, 300)[0].clip, Some(px(30, 30, 60, 60)));
    }

    #[test]
    fn neighbours_neither_overlap_nor_leave_a_gap() {
        for scale in [1.0, 1.25, 1.5, 0.73] {
            let mut camera = flat();
            camera.set_units(ScreenUnits::Height(1000.0 / scale));
            let view = view_of(camera, 1000, 1000);
            for i in 0..2000 {
                let scrolled = i as f32 * 0.125;
                // The same edge, reached through two nodes.
                let upper = view.pixels(&clip(0.0, -30.0, 50.0, 0.0), &at(0.0, -scrolled));
                let lower = view.pixels(&clip(0.0, 0.0, 50.0, 40.0), &at(0.0, -scrolled - 70.0));
                assert_eq!(upper.bottom, lower.top, "{scale} {scrolled}");
            }
        }
    }

    #[test]
    fn edges_go_where_a_triangles_would() {
        // A pixel is in when its middle is: on the left edge too, on the right one not.
        assert_eq!(
            [10.0, 10.4, 10.5, 10.6].map(|x| edge(x, 99)),
            [10, 10, 10, 11]
        );
        // What should be a half doesn't depend on how it was rounded.
        assert_eq!(edge(10.499_99, 99), edge(10.500_01, 99));
        assert_eq!([-5.0, 1e300].map(|x| edge(x, 99)), [0, 99]);
    }

    #[test]
    fn a_rotated_clip_cuts_to_the_box_around_it() {
        let view = view_of(flat(), 200, 200);
        let square = clip(-10.0, -10.0, 10.0, 10.0);
        let turned = at(100.0, -100.0) * Mat4::from_angle_z(Deg(45.0));
        // Half the diagonal is 14.14.
        assert_eq!(view.pixels(&square, &turned), px(86, 86, 114, 114));
        // Edge-on, nothing is left of it.
        let edge_on = at(100.0, -100.0) * Mat4::from_angle_y(Deg(90.0));
        assert!(view.pixels(&square, &edge_on).right - view.pixels(&square, &edge_on).left <= 1);
    }

    #[test]
    fn a_perspective_camera_sees_the_clip_where_it_sees_the_node() {
        let mut camera = Camera::perspective();
        camera.set_view(
            Point3::new(0.0, 0.0, 10.0),
            Point3::new(0.0, 0.0, 0.0),
            Vec3::unit_y(),
        );
        camera.set_fov(90.0);
        let view = view_of(camera, 200, 200);
        // 10 units away, 20 units are seen: 10 pixels a unit.
        let square = clip(-2.0, -1.0, 2.0, 1.0);
        let here = Mat4::identity();
        assert_eq!(view.pixels(&square, &here), px(80, 90, 120, 110));

        // A floor that goes on behind the camera: from the horizon down, all the way.
        let floor = at(0.0, -5.0) * Mat4::from_angle_x(Deg(-90.0));
        let long = view.pixels(&clip(-1000.0, -1000.0, 1000.0, 1000.0), &floor);
        assert_eq!((long.left, long.right, long.bottom), (0, 200, 200));
        assert!((100..=102).contains(&long.top), "{long:?}");

        // Wholly behind it.
        let behind = Mat4::from_translation(Vec3::new(0.0, 0.0, 20.0));
        assert!(view.pixels(&square, &behind).is_empty());
    }
}
