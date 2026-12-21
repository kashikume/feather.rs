//! The ground of a city of more than one tile, built in code: the generated roads and grass
//! reach past one tile (the roads by the lanes' 55 m beyond the city, the grass by hundreds of
//! metres), and the generated intersections are textured by their position in the tile, so
//! repeated tiles would overlap or differ where they meet. One mesh of each covers the whole
//! city instead, laid out as `tools/generate_demo_015_city_assets.py` lays out one tile.

use anyhow::Result;

use feather::math::{Vec2, Vec3};
use feather::mesh::Mesh;
use feather::scene::Scene;
use feather::vertex::Vertex;

use super::{block_centre, street, BLOCK, BLOCKS, CURB, ROAD_HALF};

/// The park's block in a tile, as `generate_demo_015_city_assets.py` has it.
const PARK: (usize, usize) = (3, 1);

/// Flat quads facing up, as the generator's `Mesh.top` and `Mesh.strip` make them.
#[derive(Default)]
pub(super) struct Flat {
    vertices: Vec<Vertex>,
    indices: Vec<u32>,
}

impl Flat {
    /// A quad with corners `points` (counter-clockwise seen from above) and texture
    /// coordinates `uvs` as the generator writes them to the OBJ (the mesh converter turns v
    /// upside down, so this does too).
    fn quad(&mut self, points: [Vec3; 4], uvs: [(f32, f32); 4]) {
        let base = self.vertices.len() as u32;
        let normal = Vec3::new(0.0, 0.0, 1.0);
        for (point, (u, v)) in points.into_iter().zip(uvs) {
            self.vertices
                .push(Vertex::new(point, normal, Vec2::new(u, 1.0 - v)));
        }
        self.indices
            .extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    fn corners(lo: (f32, f32), hi: (f32, f32), z: f32) -> [Vec3; 4] {
        [
            Vec3::new(lo.0, lo.1, z),
            Vec3::new(hi.0, lo.1, z),
            Vec3::new(hi.0, hi.1, z),
            Vec3::new(lo.0, hi.1, z),
        ]
    }

    /// A rectangle textured by its position: the texture repeats every `tile` metres.
    fn top(&mut self, lo: (f32, f32), hi: (f32, f32), z: f32, tile: f32) {
        let uv = |x: f32, y: f32| (x / tile, -y / tile);
        self.quad(
            Self::corners(lo, hi, z),
            [
                uv(lo.0, lo.1),
                uv(hi.0, lo.1),
                uv(hi.0, hi.1),
                uv(lo.0, hi.1),
            ],
        );
    }

    /// A strip of road along X (`along_x`) or Y: the texture across it once, along it every
    /// `tile` metres.
    fn strip(&mut self, lo: (f32, f32), hi: (f32, f32), z: f32, along_x: bool, tile: f32) {
        let uvs = if along_x {
            let l = (hi.0 - lo.0) / tile;
            [(0.0, 0.0), (0.0, l), (1.0, l), (1.0, 0.0)]
        } else {
            let l = (hi.1 - lo.1) / tile;
            [(1.0, 0.0), (0.0, 0.0), (0.0, l), (1.0, l)]
        };
        self.quad(Self::corners(lo, hi, z), uvs);
    }

    pub(super) fn build(self, scene: &mut Scene, name: &str) -> Result<usize> {
        Ok(scene.add_mesh(Mesh::new(
            Some(name.to_string()),
            self.vertices,
            self.indices,
        )))
    }
}

/// The roads of a city `blocks` blocks wide, between its intersections and on to `far` from
/// the middle (where the lanes end).
pub(super) fn roads(blocks: usize, far: f32) -> Flat {
    let mut mesh = Flat::default();
    let mut edges = vec![-far];
    for k in 0..=blocks {
        let s = street(blocks, k);
        edges.extend([s - ROAD_HALF, s + ROAD_HALF]);
    }
    edges.push(far);
    for k in 0..=blocks {
        let s = street(blocks, k);
        for pair in edges.chunks(2) {
            let (a, b) = (pair[0], pair[1]);
            mesh.strip((a, s - ROAD_HALF), (b, s + ROAD_HALF), 0.0, true, 7.0);
            mesh.strip((s - ROAD_HALF, a), (s + ROAD_HALF, b), 0.0, false, 7.0);
        }
    }
    mesh
}

/// The squares where the streets of a city `blocks` blocks wide cross.
pub(super) fn intersections(blocks: usize) -> Flat {
    let mut mesh = Flat::default();
    for k in 0..=blocks {
        let s = street(blocks, k);
        for l in 0..=blocks {
            let t = street(blocks, l);
            mesh.top(
                (s - ROAD_HALF, t - ROAD_HALF),
                (s + ROAD_HALF, t + ROAD_HALF),
                0.0,
                7.0,
            );
        }
    }
    mesh
}

/// Grass under everything, `half` metres each way from the middle.
pub(super) fn grass(half: f32) -> Flat {
    let mut mesh = Flat::default();
    mesh.top((-half, -half), (half, half), -0.02, 4.0);
    mesh
}

/// The park's lawn in one tile (block `PARK` of the tile's blocks, at the curb's height): in the
/// tile's own grass mesh, which a city of more than one tile leaves out.
pub(super) fn park_lawn() -> Flat {
    let half = BLOCK / 2.0;
    let centre = |i: usize| block_centre(BLOCKS, i);
    let (cx, cy) = (centre(PARK.0), centre(PARK.1));
    let mut mesh = Flat::default();
    mesh.top((cx - half, cy - half), (cx + half, cy + half), CURB, 4.0);
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roads_leave_the_intersections_free_and_reach_the_lane_ends() {
        let mesh = roads(10, 305.0);
        // 11 streets, each way, 12 stretches between and around 11 crossings.
        assert_eq!(mesh.vertices.len(), 11 * 2 * 12 * 4);
        let xs = mesh.vertices.iter().map(|v| v.pos.x);
        let (min, max) = xs.fold((f32::MAX, f32::MIN), |(a, b), x| (a.min(x), b.max(x)));
        assert_eq!((min, max), (-305.0, 305.0));
        // Nothing in the middle of the crossing at (0, 0).
        for quad in mesh.vertices.chunks(4) {
            let (lo, hi) = (quad[0].pos, quad[2].pos);
            let inside = |a: f32, b: f32| a.min(b) < 0.0 && a.max(b) > 0.0;
            assert!(!(inside(lo.x, hi.x) && inside(lo.y, hi.y)), "{lo:?} {hi:?}");
        }
    }
}
