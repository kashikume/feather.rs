//! Skies: nodes drawn infinitely far away, all around the eye (`Node::set_sky`).
//!
//! A sky node is an ordinary node with a mesh around the origin (a cuboid, a sphere) and a
//! material whose shader colours it by direction, computed or from a cube map
//! (`Atlas::new_cube_map`). The engine draws it differently:
//!
//! - its shader gets the view matrix without the eye's position (`sky_view`), so the sky is always
//!   around the eye, also a mirror's. The node's transform is relative to the eye: turning the
//!   node turns the sky, moving the camera doesn't;
//! - its shader gets a projection that puts everything at the far end of the depth range
//!   (`sky_projection`): the near and far planes cut nothing off, and the size of the mesh doesn't
//!   matter;
//! - it is drawn after the opaque nodes, which hide it, and before the transparent ones, which
//!   blend over it. Several sky nodes are drawn in the order of the tree, each over the ones
//!   before; transparent ones are blended;
//! - both sides of its triangles are drawn, so any closed mesh can be used from inside;
//! - it is never culled, has no levels of detail, casts no shadow and isn't hit by rays.
//!
//! Only perspective cameras see skies. A sky covers everything drawn before its scene, so of
//! several scenes in a window it belongs in the first.

use cgmath::{Matrix, Vector4};

use super::math::Mat4;

/// The depth of a sky, just before the far plane (1): less than what the depth buffer is
/// cleared to, so that rounding can't put it behind the far plane, which would cut it off.
const SKY_DEPTH: f32 = 1.0 - 1.0 / (1 << 20) as f32;

/// `view` as a sky's shader gets it: only turning, without the eye's position.
pub fn sky_view(view: &Mat4) -> Mat4 {
    let mut view = *view;
    view.w = Vector4::new(0.0, 0.0, 0.0, 1.0);
    view
}

/// The perspective `projection` as a sky's shader gets it: the same place in the image, at the
/// depth `SKY_DEPTH` however far away.
pub fn sky_projection(projection: &Mat4) -> Mat4 {
    let mut rows = projection.transpose();
    rows.z = rows.w * SKY_DEPTH;
    rows.transpose()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::Camera;
    use crate::math::{Point3, Vec3};
    use crate::scene::Scene;
    use cgmath::EuclideanSpace;

    fn camera(eye: Point3, near: f32, far: f32) -> Camera {
        let mut camera = Camera::perspective();
        camera.set_screen_dimention(1600, 900).set_near_far(near, far).set_view(
            eye,
            eye + Vec3::new(1.0, 2.0, 0.5),
            Vec3::unit_z(),
        );
        camera
    }

    fn seen(projection: &Mat4, view: &Mat4, point: Vec3) -> Vec3 {
        let clip = projection * view * point.extend(1.0);
        // In front of the eye, and between the near and far planes.
        assert!(clip.w > 0.0 && clip.z >= 0.0 && clip.z <= clip.w, "{clip:?}");
        clip.truncate() / clip.w
    }

    #[test]
    fn a_sky_is_seen_in_its_direction_at_the_far_end_from_anywhere() {
        let direction = Vec3::new(1.2, 2.0, 0.3);
        for (eye, near, far) in [
            (Point3::new(0.0, 0.0, 0.0), 0.1, 10.0),
            (Point3::new(300.0, -4000.0, 7.0), 0.5, 20.0),
            (Point3::new(-5.0, 2.0, 1.0), 2.0, 5000.0),
        ] {
            let camera = camera(eye, near, far);
            let (view, projection) = (camera.get_view(), camera.get_projection());
            // Something in that direction in the scene, between the planes.
            let there = eye.to_vec() + direction * near * 2.0;
            let expected = seen(&projection, &view, there);
            for size in [0.001, 1.0, 1.0e6] {
                let sky = seen(&sky_projection(&projection), &sky_view(&view), direction * size);
                assert!((sky.x - expected.x).abs() < 1e-3, "{sky:?} {expected:?}");
                assert!((sky.y - expected.y).abs() < 1e-3, "{sky:?} {expected:?}");
                assert!(sky.z < 1.0 && sky.z > 0.999_99, "{sky:?}");
            }
        }
    }

    #[test]
    fn an_off_centre_projection_keeps_its_place_in_the_image() {
        // As a mirror's: the frustum goes through the glass, off to a side.
        let projection = cgmath::frustum(-0.2f32, 1.0, -0.1, 0.5, 1.0, 50.0);
        // Vulkan's depth, 0 to 1.
        let correction = Mat4::new(
            1.0, 0.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, 0.5, 0.0, 0.0, 0.0, 0.5, 1.0,
        );
        let projection = correction * projection;
        let view = camera(Point3::new(1.0, 2.0, 3.0), 0.1, 10.0).get_view();
        let direction = Vec3::new(1.0, 1.8, 0.7);
        let sky = seen(&sky_projection(&projection), &sky_view(&view), direction);
        let clip = projection * sky_view(&view) * (direction * 10.0).extend(1.0);
        assert!((sky.x - clip.x / clip.w).abs() < 1e-5);
        assert!((sky.y - clip.y / clip.w).abs() < 1e-5);
    }

    #[test]
    fn nodes_are_no_skies_by_default() {
        let mut scene = Scene::new();
        let root = scene.create_root_node(None);
        assert!(!scene.get_node(root).unwrap().is_sky());
        scene.get_node_mut(root).unwrap().set_sky(true);
        assert!(scene.get_node(root).unwrap().is_sky());
        // Not inherited.
        let child = scene.create_node(None, root).unwrap();
        assert!(!scene.get_node(child).unwrap().is_sky());
    }
}
