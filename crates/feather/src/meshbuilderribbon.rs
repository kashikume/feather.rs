use anyhow::{bail, Result};
use cgmath::{InnerSpace, Vector3};

use super::math::{Vec2, Vec3};
use super::mesh::Mesh;
use super::scene::Scene;
use super::vertex::Vertex;

/// Directions whose sine is below this count as parallel: the corner between them has no area.
const PARALLEL: f64 = 1e-6;

/// A strip through pairs of points: a left and a right one, pair after pair, each point with its
/// texture coordinates. The builder computes the normals, smooth from one segment to the next.
///
/// The strip is seen from the side where, going from the first pair to the last, `left` is on the
/// left; its normals point there. From behind it is invisible, as every mesh: for both sides,
/// build a second strip with left and right swapped. It can end (or start) in a point, with the
/// left and right points of that pair the same.
///
/// ```
/// use feather::math::{Vec2, Vec3};
/// use feather::meshbuilderribbon::MeshBuilderRibbon;
/// use feather::scene::Scene;
///
/// // 2 wide and 5 long, facing +Z.
/// let mut ribbon = MeshBuilderRibbon::new();
/// for v in [0.0, 1.0] {
///     ribbon.add_points(
///         Vec3::new(-1.0, 5.0 * v, 0.0), Vec2::new(0.0, v),
///         Vec3::new(1.0, 5.0 * v, 0.0), Vec2::new(1.0, v),
///     );
/// }
/// let mut scene = Scene::new();
/// let mesh = ribbon.build(&mut scene, None)?;
/// # anyhow::Ok(())
/// ```
///
/// A mesh doesn't change once built. To change a strip, build a new one, give it to the node
/// (`Scene::node_set_mesh`) and remove the old one (`Scene::remove_mesh`). Removing a node leaves
/// its mesh in the scene, so remove both when a strip is gone for good.
#[derive(Default)]
pub struct MeshBuilderRibbon {
    /// Left and right of each pair in turn. The normals are set by `build`.
    vertices: Vec<Vertex>,
}

impl MeshBuilderRibbon {
    pub fn new() -> Self {
        Self::default()
    }

    /// With room for `pairs` pairs of points.
    pub fn with_capacity(pairs: usize) -> Self {
        Self {
            vertices: Vec::with_capacity(pairs * 2),
        }
    }

    /// Adds the next pair of points, with their texture coordinates.
    pub fn add_points(
        &mut self,
        left: Vec3,
        left_uv: Vec2,
        right: Vec3,
        right_uv: Vec2,
    ) -> &mut Self {
        let normal = Vec3::new(0.0, 0.0, 0.0);
        self.vertices.push(Vertex::new(left, normal, left_uv));
        self.vertices.push(Vertex::new(right, normal, right_uv));
        self
    }

    /// Builds the mesh, named `name`, adds it to `scene` and returns its handle. Fails with fewer
    /// than 2 pairs of points, if a coordinate isn't finite, or if the strip has no area.
    pub fn build(mut self, scene: &mut Scene, name: Option<String>) -> Result<usize> {
        let pairs = self.vertices.len() / 2;
        if pairs < 2 {
            bail!("a ribbon needs at least 2 pairs of points, got {pairs}");
        }
        // More vertices than u32 indices can address.
        if self.vertices.len() as u64 > u32::MAX as u64 {
            bail!("a ribbon with {pairs} pairs of points has too many vertices");
        }
        for (i, v) in self.vertices.iter().enumerate() {
            let (p, t) = (v.pos, v.tex_coord);
            if ![p.x, p.y, p.z, t.x, t.y].iter().all(|c| c.is_finite()) {
                bail!("pair {} of a ribbon isn't finite: {p:?}, {t:?}", i / 2);
            }
        }
        let Some(normals) = normals(&self.vertices) else {
            bail!("a ribbon can't be empty: its {pairs} pairs of points enclose no area");
        };
        for (vertex, normal) in self.vertices.iter_mut().zip(normals) {
            vertex.normal = normal;
        }

        let mut indices = Vec::with_capacity((pairs - 1) * 6);
        for pair in 0..pairs as u32 - 1 {
            let [left, right, next_left, next_right] = [0, 1, 2, 3].map(|k| pair * 2 + k);
            // Counter-clockwise seen from the side the normals point to.
            indices.extend([left, right, next_right]);
            indices.extend([left, next_right, next_left]);
        }
        Ok(scene.add_mesh(Mesh::new(name, self.vertices, indices)))
    }
}

/// The unit normal of the surface with directions `u` and `v`, `None` if they are parallel or
/// one has no length.
fn unit_cross(u: Vector3<f64>, v: Vector3<f64>) -> Option<Vector3<f64>> {
    let lengths = u.magnitude() * v.magnitude();
    if lengths == 0.0 {
        return None;
    }
    let cross = u.cross(v) / lengths;
    let sine = cross.magnitude();
    (sine > PARALLEL).then(|| cross / sine)
}

/// The normal of every vertex: the average of the strip's normals at that corner in the segments
/// before and after it. `None` if the whole strip has no area.
fn normals(vertices: &[Vertex]) -> Option<Vec<Vec3>> {
    let pairs = vertices.len() / 2;
    let at = |i: usize| vertices[i].pos.cast::<f64>().unwrap();

    let mut sums = vec![Vector3::new(0.0, 0.0, 0.0); vertices.len()];
    for first in (0..vertices.len() - 2).step_by(2) {
        let [left, right, next_left, next_right] = [0, 1, 2, 3].map(|k| at(first + k));
        let (across, next_across) = (right - left, next_right - next_left);
        let (along_left, along_right) = (next_left - left, next_right - right);
        // For corners without an area of their own, as where the strip ends in a point.
        let segment = unit_cross(next_right - left, next_left - right);
        let corners = [
            (across, along_left),
            (across, along_right),
            (next_across, along_left),
            (next_across, along_right),
        ];
        for (k, (across, along)) in corners.into_iter().enumerate() {
            if let Some(normal) = unit_cross(across, along).or(segment) {
                sums[first + k] += normal;
            }
        }
    }

    // `None` where there was nothing to add, or where the strip folds back onto itself.
    let known: Vec<Option<Vec3>> = sums
        .into_iter()
        .map(|sum| {
            let length = sum.magnitude();
            (length > PARALLEL).then(|| (sum / length).cast::<f32>().unwrap())
        })
        .collect();

    // The others get the normal of the nearest pair that has one, their own first.
    let of_pair = |pair: usize, side: usize| known[pair * 2 + side].or(known[pair * 2 + 1 - side]);
    let mut next_known = vec![None; pairs];
    let mut next = None;
    for pair in (0..pairs).rev() {
        if of_pair(pair, 0).is_some() {
            next = Some(pair);
        }
        next_known[pair] = next;
    }
    let mut out = Vec::with_capacity(vertices.len());
    let mut previous = None;
    for pair in 0..pairs {
        if of_pair(pair, 0).is_some() {
            previous = Some(pair);
        }
        let nearest = match (previous, next_known[pair]) {
            (Some(p), Some(n)) if n - pair < pair - p => n,
            (Some(p), _) => p,
            (None, n) => n?,
        };
        out.extend([of_pair(nearest, 0)?, of_pair(nearest, 1)?]);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::object::Object;

    type Point = [f32; 3];

    /// A strip through `pairs`, with `u` 0 on the left and 1 on the right, and `v` the number of
    /// the pair.
    fn ribbon(pairs: &[(Point, Point)]) -> MeshBuilderRibbon {
        let mut builder = MeshBuilderRibbon::with_capacity(pairs.len());
        for (i, &(left, right)) in pairs.iter().enumerate() {
            let v = i as f32;
            builder.add_points(
                left.into(),
                Vec2::new(0.0, v),
                right.into(),
                Vec2::new(1.0, v),
            );
        }
        builder
    }

    fn build(pairs: &[(Point, Point)]) -> (Vec<Vertex>, Vec<u32>) {
        let mut scene = Scene::new();
        let mesh = ribbon(pairs)
            .build(&mut scene, Some("ribbon".to_string()))
            .unwrap();
        let mesh = scene.get_mesh(mesh).unwrap();
        assert_eq!(mesh.get_name(), Some("ribbon".to_string()));
        (mesh.vertices.clone(), mesh.indices.clone())
    }

    fn assert_close(a: Vec3, b: Vec3) {
        assert!((a - b).magnitude() < 1e-5, "{a:?} isn't {b:?}");
    }

    /// Every normal has length 1, and every triangle with an area faces the side its vertices'
    /// normals point to.
    fn assert_well_formed(vertices: &[Vertex], indices: &[u32]) {
        for v in vertices {
            assert!((v.normal.magnitude() - 1.0).abs() < 1e-5, "{v:?}");
        }
        for triangle in indices.chunks(3) {
            let [a, b, c] = [0, 1, 2].map(|k| vertices[triangle[k] as usize]);
            let facing = (b.pos - a.pos).cross(c.pos - a.pos);
            if facing.magnitude() < 1e-6 {
                continue;
            }
            for v in [a, b, c] {
                assert!(v.normal.dot(facing) > 0.0, "{triangle:?} faces away: {v:?}");
            }
        }
    }

    #[test]
    fn two_pairs_make_a_rectangle_facing_positive_z() {
        let (vertices, indices) = build(&[
            ([-1.0, 0.0, 0.0], [1.0, 0.0, 0.0]),
            ([-1.0, 3.0, 0.0], [1.0, 3.0, 0.0]),
        ]);
        let corners: Vec<_> = vertices
            .iter()
            .map(|v| (v.pos.x, v.pos.y, v.tex_coord.x, v.tex_coord.y))
            .collect();
        assert_eq!(
            corners,
            [
                (-1.0, 0.0, 0.0, 0.0),
                (1.0, 0.0, 1.0, 0.0),
                (-1.0, 3.0, 0.0, 1.0),
                (1.0, 3.0, 1.0, 1.0),
            ]
        );
        assert_eq!(indices, [0, 1, 3, 0, 3, 2]);
        for v in &vertices {
            assert_eq!(v.normal, Vec3::unit_z());
        }
        assert_well_formed(&vertices, &indices);
    }

    #[test]
    fn left_and_right_swapped_show_the_other_side() {
        let (vertices, indices) = build(&[
            ([1.0, 0.0, 0.0], [-1.0, 0.0, 0.0]),
            ([1.0, 3.0, 0.0], [-1.0, 3.0, 0.0]),
        ]);
        for v in &vertices {
            assert_eq!(v.normal, -Vec3::unit_z());
        }
        assert_well_formed(&vertices, &indices);
    }

    #[test]
    fn wavy_and_twisted_strips_face_their_normals() {
        let wave: Vec<_> = (0..20)
            .map(|i| {
                let t = i as f32 * 0.3;
                let (x, z) = ((t * 0.7).cos(), t.sin());
                ([x - 0.5, t, z], [x + 0.5, t, z])
            })
            .collect();
        let twist: Vec<_> = (0..20)
            .map(|i| {
                let t = i as f32 * 0.3;
                let (s, c) = t.sin_cos();
                ([-c, t, -s], [c, t, s])
            })
            .collect();
        for pairs in [wave, twist] {
            let (vertices, indices) = build(&pairs);
            assert_eq!(vertices.len(), 20 * 2);
            assert_eq!(indices.len(), 19 * 6);
            assert!(indices.iter().all(|&i| (i as usize) < vertices.len()));
            assert_well_formed(&vertices, &indices);
        }
    }

    #[test]
    fn normals_at_a_fold_are_halfway() {
        // Along +Y, then straight up.
        let (vertices, indices) = build(&[
            ([-1.0, 0.0, 0.0], [1.0, 0.0, 0.0]),
            ([-1.0, 1.0, 0.0], [1.0, 1.0, 0.0]),
            ([-1.0, 1.0, 5.0], [1.0, 1.0, 5.0]),
        ]);
        let half = 0.5f32.sqrt();
        for side in [0, 1] {
            assert_close(vertices[side].normal, Vec3::unit_z());
            assert_close(vertices[2 + side].normal, Vec3::new(0.0, -half, half));
            assert_close(vertices[4 + side].normal, -Vec3::unit_y());
        }
        assert_well_formed(&vertices, &indices);
    }

    #[test]
    fn points_and_repeated_pairs_have_normals() {
        let start = ([-1.0, 0.0, 0.0], [1.0, 0.0, 0.0]);
        let end = ([-1.0, 1.0, 0.0], [1.0, 1.0, 0.0]);
        let tip = |y| ([0.0, y, 0.0], [0.0, y, 0.0]);
        for pairs in [
            vec![start, tip(1.0)],
            vec![tip(-1.0), start],
            vec![tip(-1.0), start, end, tip(2.0)],
            vec![start, start, start, start, end],
            vec![start, end, end, end, end],
            // A line without width in the middle and at the end.
            vec![start, tip(1.0), tip(2.0), tip(3.0), tip(4.0)],
        ] {
            let (vertices, indices) = build(&pairs);
            for v in &vertices {
                assert_close(v.normal, Vec3::unit_z());
            }
            assert_well_formed(&vertices, &indices);
        }
    }

    #[test]
    fn small_and_large_strips_have_normals() {
        for size in [1e-15, 1e15] {
            let (vertices, _) = build(&[
                ([-size, 0.0, 0.0], [size, 0.0, 0.0]),
                ([-size, size, 0.0], [size, size, 0.0]),
            ]);
            for v in &vertices {
                assert_close(v.normal, Vec3::unit_z());
            }
        }
    }

    #[test]
    fn folding_back_keeps_unit_normals() {
        let (vertices, _) = build(&[
            ([-1.0, 0.0, 0.0], [1.0, 0.0, 0.0]),
            ([-1.0, 1.0, 0.0], [1.0, 1.0, 0.0]),
            ([-1.0, 0.0, 0.0], [1.0, 0.0, 0.0]),
        ]);
        for v in &vertices {
            assert!((v.normal.magnitude() - 1.0).abs() < 1e-5, "{v:?}");
        }
    }

    #[test]
    fn invalid_ribbons_fail() {
        let start = ([-1.0, 0.0, 0.0], [1.0, 0.0, 0.0]);
        let line = ([2.0, 0.0, 0.0], [3.0, 0.0, 0.0]);
        let nan = ([-1.0, f32::NAN, 0.0], [1.0, 1.0, 0.0]);
        let mut scene = Scene::new();
        for (pairs, message) in [
            (vec![], "at least 2 pairs"),
            (vec![start], "at least 2 pairs"),
            (vec![start, start], "no area"),
            (vec![start, line], "no area"),
            (vec![start, nan], "pair 1 of a ribbon isn't finite"),
        ] {
            let error = ribbon(&pairs).build(&mut scene, None).unwrap_err();
            assert!(error.to_string().contains(message), "{error}");
        }
        assert_eq!(scene.meshes.iter().count(), 0);
    }
}
