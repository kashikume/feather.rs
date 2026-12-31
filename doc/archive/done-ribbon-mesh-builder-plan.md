# Ribbon mesh builder: plan

> Archived on 2026-12-31: done. Its check on the phone is in the open Android items
> ([../todo/android-plan.md](../todo/android-plan.md)).

Goal: **a strip built from pairs of points**, each point with its texture coordinates, with the
normals computed by the builder. Guitar Prompter draws the tails of long notes with it: straight,
bent, shaking (vibrato, tremolo) and sliding to another fret.

Covered item 20 of [missing-features-vs-cpp.md](../todo/missing-features-vs-cpp.md)
(`feather-MeshBuilderRibbon`), now in
[done-missing-features-vs-cpp.md](done-missing-features-vs-cpp.md).

**Status** (2026-12-31): **done, but for running it on the phone.** The builder is in
`crates/feather/src/meshbuilderribbon.rs`; scene files have it as `"ribbon"`
([scene-format.md](../scene-format.md#ribbons)); demo 31 shows it.

- **Decided**: ribbons in scene files, and a demo of their own.
- **Checked on Windows** in demo 31, a debug build with the validation layers, for about 20 s: the
  strips are lit and textured as they should be, the numbers of meshes and mesh buffers stay the
  same while the pennant's mesh is replaced every frame, the process's memory stays at 105 MB, and
  the layers report nothing about the demo.
- **Different from the plan**: the demo's scene file has a small strip of its own, the light line at
  the front of the board.

The rest is the plan as it was before.

## The C++ engine

`guitarprompter/contrib/feather/src/feather/feather-MeshBuilderRibbon.{h,cpp}`:

```cpp
void reserve(size_t numPairs);
void addPoints(const Mesh::Point& p1, const Mesh::TexCoord& p1t,
               const Mesh::Point& p2, const Mesh::TexCoord& p2t);
Mesh::Ptr generate(idtype cacheId DEFAULT_ID);
```

- Each `addPoints` adds two vertices. From the second pair on it also adds two triangles, joining
  the pair to the one before. Neighbouring segments share vertices, so the strip is shaded smoothly.
- `generate` computes the normals. For every vertex it takes, in each segment the vertex belongs to
  (one or two), the normal of the corner there, and averages them.
- The mesh gets a new name from a counter and goes to the global cache.
- **Which side is seen**: the engine draws triangles that are clockwise on the screen
  (`glCullFace(GL_FRONT)`). With `p1` on the left, `p2` on the right and the pairs going up, the
  strip is seen from the front and is invisible from behind.

### How Guitar Prompter uses it

Only `src/gp/prompter3d/gp.prompter3d-NoteView3d.cpp` does, in two places, both with the material's
`sustain` texture (32 × 256, a part of an atlas), a `color` uniform and lighting:

- **`addSustainTail`**: the tail of a note, along +Y (time), `x - width` to `x + width` across, `u`
  0 to 1 across and `v` 0 to 1 along. It is one segment for a plain note, and a pair every 0.3 units
  for a bend or a vibrato, or 0.6 for a tremolo. Bends and vibrato move the pairs along Z; slides and
  tremolo along X.
- **`addSlideIn`**: one slanted segment, before the note.

A tail is built once, when its note's view is made. While the note plays, its node moves and a
shader discards what is behind the fretboard, so the mesh never changes.

`guitarprompter.rs` asks for this as number 11 in its `doc/todo/engine-requests.md`, for its
milestone M5.

### Not to be ported

I ran the C++ arithmetic on small strips to check the first three.

1. **The normals point away from the viewer.** A flat strip seen from +Z gets normals of (0, 0, -1).
   Guitar Prompter hides it with a light from below the fretboard: `mainLight` is
   (0.3, 0.4, **-0.5**). In feather.rs normals point to the side that is seen, as in the plane, the
   ball and the cuboid.
2. **NaN normals** where a corner has no area: a strip ending in a point (both points of a pair the
   same), a pair added twice, or a strip of a single pair (0 / 0).
3. **Normals shorter than 1** where the strip bends, as the average isn't normalized: 0.71 at a
   right angle. Its shaders normalize them again, so it doesn't show there.
4. **Too few pairs** are only caught by an `assert` in `reserve`, which needn't be called.
5. **The global counter and cache name**: a workaround for the cache, which feather.rs doesn't
   have. The name is the caller's here.

Three more are in Guitar Prompter, not in the engine. They matter when its views are ported:

- **`addSlideIn` looks mirrored.** The strip starts at `posX - fromX` in a node placed at `posX`;
  to start at the fret it slides from, that should be `fromX - posX`. The slide to the next note
  has the right sign. Found by reading, not seen on the screen.
- **Bent and shaking tails end too early**, by up to one step: the number of steps is rounded
  down, but the step's length stays.
- **The light** has to be turned round, because of number 1.

## Proposed API

`crates/feather/src/meshbuilderribbon.rs`:

```rust
/// A strip through pairs of points: a left and a right one, pair after pair.
///
/// It is seen from the side where, going from the first pair to the last, `left` is on the left.
#[derive(Default)]
pub struct MeshBuilderRibbon { /* vertices */ }

impl MeshBuilderRibbon {
    pub fn new() -> Self;
    /// With room for `pairs` pairs.
    pub fn with_capacity(pairs: usize) -> Self;
    /// Adds the next pair of points, with their texture coordinates.
    pub fn add_points(&mut self, left: Vec3, left_uv: Vec2, right: Vec3, right_uv: Vec2) -> &mut Self;
    /// Builds the mesh, named `name`, adds it to `scene` and returns its handle.
    pub fn build(self, scene: &mut Scene, name: Option<String>) -> Result<usize>;
}
```

A note's tail:

```rust
let mut tail = MeshBuilderRibbon::with_capacity(steps + 1);
for i in 0..=steps {
    let t = i as f32 / steps as f32;
    let (x, z) = offset(t);
    tail.add_points(
        Vec3::new(x - width, t * length, z), Vec2::new(0.0, t),
        Vec3::new(x + width, t * length, z), Vec2::new(1.0, t),
    );
}
let mesh = tail.build(&mut scene, None)?;
```

- **The same points in the same order show the same side as in C++**, so Guitar Prompter's calls
  can be ported as they are. Only the triangles' order differs: feather.rs draws the
  counter-clockwise ones.
- **Normals**: as in C++, each vertex averages its corners in the segments before and after it,
  each counting the same. New: they are turned to the visible side and normalized. A corner without area
  takes its segment's normal instead (the cross product of its diagonals), so a strip can end in a
  point. A vertex that still has none takes the normal of the nearest pair that has one.
- **`build` fails** with fewer than 2 pairs, with a coordinate that isn't finite, when the strip has
  no area at all, or with more vertices than `u32` indices can address.
- **One side only**, as the engine doesn't draw back faces. For both sides, build a second strip
  with left and right swapped. Shadows are cast from both sides already (the shadow pass culls
  nothing).
- **Changing a strip**: build a new mesh, give it to the node with `node_set_mesh` and remove the
  old one with `Scene::remove_mesh`, as `Text` does. Removing a node leaves its mesh in the scene,
  so an app making a strip per note has to remove both. The doc comment will say so.

### Scene files

```json
{ "name": "Pennant", "ribbon": [
  { "left": [-1, 0, 0], "right": [1, 0, 0], "left_uv": [0, 0], "right_uv": [1, 0] },
  { "left": [0, 3, 0], "right": [0, 3, 0], "left_uv": [0, 1], "right_uv": [1, 1] }
] }
```

An array of at least 2 pairs, all four fields required. Guitar Prompter doesn't need it, but every
other builder can be used from a scene file, and it is a small addition (question 1).

### Test app

A new demo, **31 Ribbons**: a dark board seen at a slant, with five textured, lit strips on it, like
Guitar Prompter's tails: straight, bend, vibrato, tremolo and slide. Above them a pennant ending in
a point waves; its mesh is built again every frame, which shows how to replace a strip. The light
makes wrong normals visible, the texture wrong coordinates (question 2).

## Steps

1. **The builder**, with unit tests:
   - two pairs give 4 vertices and 2 triangles, n pairs 2n and 2(n - 1), with the positions and
     texture coordinates given;
   - on flat, bent and slanted strips the triangles face the same side as their normals, and a flat
     strip going up is seen from +Z;
   - normals have length 1, and at a right-angled fold lie halfway between the two sides;
   - a strip ending in a point, one starting in a point and one with a repeated pair have finite
     normals;
   - what must fail does, and adds no mesh to the scene.
2. **Scene files**: `"ribbon"` in `scenefile.rs`, with tests as for the plane (the mesh, a wrong
   one, two sources at once).
3. **Demo 31**: its scene file, shaders and texture, in `DEMOS`, with a test that replacing the
   pennant doesn't leave meshes behind.
4. **Checks**: all the workspace's tests; demo 31 on Windows, with the validation layers; the
   debug APK built and copied to OneDrive. Running it on the phone goes to the list in
   [android-plan.md](../todo/android-plan.md).
5. **Docs**: README (features, demo list, source tree, builders in code, table of scene file
   fields), `doc/scene-format.md` ("Meshes", and "Other mesh sources" at its end). Item 20 moves to
   [done-missing-features-vs-cpp.md](done-missing-features-vs-cpp.md); items 21-26 get
   renumbered, with the "item 23" mentioned under "UI ideas". This plan becomes
   `doc/archive/done-ribbon-mesh-builder-plan.md`.

Not part of it: `guitarprompter.rs`'s `engine-requests.md`, which calls this "item 21" and has
other old item numbers. It is another repository; its entry moves to *Done* there once this has a
commit.

## Questions

1. **Ribbons in scene files too?** Recommended: yes, for consistency with the other builders.
   Without it step 2 falls away.
2. **A new demo 31?** Recommended: yes. Nothing in the test app has a use for a strip now, and unit
   tests can't show whether it looks right.
