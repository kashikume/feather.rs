# Plan: finding what was clicked (picking)

> Archived on 2026-12-31: done. Step 7 is in Odk27K, which uses `raycast_where` now. Its check on the
> phone is in the open Android items ([../todo/android-plan.md](../todo/android-plan.md)).

Goal: **an app gives the engine a point of the window and gets back the node whose mesh is seen
there**, with the place that was hit. A ray goes from the camera through the pixel, and the
nearest triangle it meets wins. The same ray can be cast from anywhere, e.g. for what is ahead of
a walker.

The idea comes from Odk27K, a feather.rs app showing a house, where a click opens a window or
starts the walk. Odk27K wrote it for itself; it belongs in the engine.

File references are relative to `crates/feather/src/` unless they start with `Odk27K/`, which
stands for `../Odk27K/Odk27K/src/` beside this repository.

## Status

Steps 1–6 done on 2026-12-30, with the proposed answers to the questions; only the phone is left:
the APK builds, but demo 29 hasn't been run or measured there. Step 7, Odk27K, is not started.

What came out differently:

- **Which side of a triangle is its front** goes by its corners in the scene, as the GPU does it.
  So a node mirrored by its transform is hit where it is drawn: on what were its insides. For the
  same reason demo 29 has no mirrored cuboid, which would only look broken; tests cover it.
- **The box is tested also for nodes with `set_culled(false)`**: rays meet the mesh's own
  vertices, which its box always holds. Leaving it out would have changed nothing.
- **Triangles are tested in `f64`**, by a method in which a ray can't slip through the edge two
  triangles share.
- **Demo 29's text** (name and distance) is the HUD's caption. The flat view needs the `O` key,
  so it can't be reached on a phone.

Checked on Windows, in demo 29's window (debug build): the pin stands at the pixel clicked, in
perspective and in the flat view, and after resizing; dragging turns the camera and clicks
nothing; the grille is hit between its bars; no validation messages.

**Speed**, `Scene::pick` in demo 26's city at Heavy, over a grid of points of a 1600 × 900 image
(`picking_in_the_city`, an ignored test of the test app; one run each, on a Snapdragon X Elite):

| Camera | release, median | release, longest | debug, median |
|---|---|---|---|
| Street | 6.1 ms | 7.3 ms | 283 ms |
| Crossroads | 5.9 ms | 11.6 ms | 287 ms |
| Chase | 6.5 ms | 10.0 ms | 308 ms |
| Above | 4.2 ms | 10.2 ms | 221 ms |

So no tree of boxes for now: a click is fine. Picking every frame in such a scene would need it.

## What Odk27K does

- `Odk27K/pick.rs`: `Ray::through(camera, at, window)` makes the ray; `Ray::hit(mesh, transform)`
  tests every triangle of a mesh (Möller–Trumbore) and returns the nearest distance;
  `Ray::passes(line, reach)` tells whether the ray passes near a line segment (for LED strips,
  too thin to hit).
- `Odk27K/lib.rs`, `hit_among`: goes through the app's own list of parts, skips hidden ones and
  those a filter refuses, and keeps the nearest hit. `pick`, `pick_along`, `hit_along`,
  `switch_at` and `walk_to` are built on it.
- A click is a press and a release with the pointer never more than 12 pixels away in between
  (`TAP_SLIP`), that the HUD didn't take.

What its uses need from the engine:

| Use in Odk27K | Needs |
|---|---|
| Opening a window or a door | the nearest node, and from it the app's own object |
| A double click starting the walk | the point that was hit; walls shown see-through left out |
| Light switches | the point that was hit |
| A gate, also clicked between its bars (`ShownPart::target`) | a simpler mesh standing in for the drawn one |
| The section (what is before a plane is cut away) | going on past a hit that isn't there |

### What not to carry over

- **Orthographic cameras work only partly**: `ScreenUnits::Pixels` gets a perspective ray,
  `ScreenOrigin` is ignored (the middle is assumed), and rays start a fixed 100 m back.
- **Near and far are ignored**, so something nearer than the near plane, which isn't drawn, can
  be hit.
- **Both sides of a triangle are hit**, while the engine draws only front faces (`pipeline.rs`,
  `CullModeFlags::BACK`). A click can land on a wall that isn't seen.
- **No boxes**: every triangle of every visible part is moved to world space at every click, though
  `Mesh::get_bounds` is there. The app notes that finding the hit "takes a while" and keeps that
  time out of its double click.
- The transform comes from the app's data, not from the node, and only the node's own visibility
  is checked, not its ancestors'.

## What the C++ engine does

Nothing to port. A search of the C++ feather and GuitarPrompter found no rays and no picking in
3D; GuitarPrompter only tests its HUD widgets' rectangles (`HudWidget::hitTest`), which
`feather-ui` already does.

## What feather.rs has today

- `Mesh` keeps its vertices and indices in memory after the upload, and has its box (`Aabb`).
- `Node::get_global_transform`, computed by `Scene::update_nodes` every frame before drawing. When
  a click arrives, it is where the node was in the last frame prepared: what the user clicked on.
- `Camera` knows its projection, and the size of the image it was last drawn into.
- `Scene::draw_items` walks the visible nodes, hiding the descendants of hidden ones.
- Mouse positions are pixels of the drawing area from its top left corner, on Android too, where
  a finger comes as the left button.

Missing: a ray, its tests against a box and a triangle, and the walk that puts them together.

## Proposal

Rays on the CPU, in a new module, `raycast.rs`. The other known way, drawing node numbers into an
image and reading back the pixel, needs a render pass and a wait for the GPU, gives no answer
until a later frame, and can't cast a ray that isn't the camera's.

### The API

```rust
pub struct Ray {
    pub origin: Point3,
    pub direction: Vec3, // unit length
    /// The part of the ray that counts, as distances from `origin`.
    pub near: f32,
    pub far: f32,
}

pub struct RayHit {
    pub node: usize,
    pub mesh: usize,
    pub triangle: usize,
    pub distance: f32,
    pub position: Point3, // in the scene
    pub normal: Vec3,     // of the triangle, in the scene, towards the ray's origin
    pub tex_coord: Vec2,
}

impl Camera {
    /// Through the pixel (x, y), as the mouse events give it.
    pub fn ray_through(&self, x: f32, y: f32) -> Ray;
}

impl Scene {
    /// What is seen at (x, y) through the active camera.
    pub fn pick(&self, x: f32, y: f32) -> Option<RayHit>;
    /// The nearest hit of any ray.
    pub fn raycast(&self, ray: &Ray, options: &RaycastOptions) -> Option<RayHit>;
    /// The nearest hit that `accept` accepts; past the others the ray goes on.
    pub fn raycast_where(
        &self,
        ray: &Ray,
        options: &RaycastOptions,
        accept: impl FnMut(&RayHit) -> bool,
    ) -> Option<RayHit>;
}
```

In an app:

```rust
// on_mouse_button, after the HUD didn't take it:
if let Some(hit) = self.scene.pick(x, y) {
    if let Some(&sash) = self.sash_of_node.get(&hit.node) {
        self.toggle(sash);
    }
}
```

`accept` covers the section (refuse hits before the plane), see-through walls (refuse by node) and
holes in a texture (look at `tex_coord`). `RaycastOptions` has `back_faces` (off) for rays that
aren't about what is seen.

### Which nodes can be hit

- Visible ones, with all their ancestors visible, as in `draw_items`.
- Transparent ones too: a window pane is what one clicks. An app that wants to go through them
  refuses them in `accept`.
- `Node::set_pickable(false)` leaves out one node, not its children, as `set_culled` and
  `set_casts_shadow` do; `"pickable": false` in scene files. For skies, grounds and effects.
- **A node with a mesh and no material isn't drawn but can be hit.** That is the stand-in: for
  Odk27K's gate, a child node with a cuboid, and the bars themselves not pickable. The hit names
  the child, so the app maps it too, or looks at `Node::get_parent`.

### How it works

1. **The ray.** Built from the camera's position, axes and field of view or visible area, not by
   inverting the matrix, which loses precision when far / near is large. Perspective: from the
   eye, with `near` and `far` turned from depths into distances along this ray. Orthographic:
   parallel to the view, from the pixel's place, for both `ScreenUnits` and all three
   `ScreenOrigin`s; `near` may be negative, as it is for 2D cameras.
2. **Candidates.** Walk the visible nodes. Take the ray into each mesh's own space with the
   inverse of the node's transform, and test it against the mesh's box. The direction isn't made
   unit length there, so distances stay the scene's under any scale. A transform with no inverse
   (scale 0) is skipped: nothing of it is seen.
3. **Triangles.** Candidates from the nearest box to the farthest; stop when the next box starts
   farther than the best hit. Indices are read by threes, with no copy of the mesh.
4. **Front faces** as the GPU sees them: a mirroring transform (negative determinant) turns them
   over, so the sign of the determinant counts.

### Speed

No tree of triangles in the first version. Measured on this PC with a scratch program (one
synthetic mesh of 2 million triangles, `rustc -O`, median of 21): about 7 ms, i.e. **3.6 ns a
triangle**. By that, the largest mesh of the test app (`city_tree_tops`, 128,400 triangles) would
take about 0.5 ms, once per node whose box the ray meets. That is fine for a click. Not known yet:
a whole scene, a phone, and a debug build, which will be much slower.

For picking every frame (highlighting what is under the pointer) in a scene like demo 26 it may be
too slow. If measuring shows so, the next step is a tree of boxes per mesh, built at the first ray
that needs it; `Odk27K/sight.rs` has one to start from. The API wouldn't change.

### Limits, to be documented

- **Vertices moved by a shader** (demo 3's waving) are hit where the mesh is, not where they are
  drawn.
- **Pixels a shader discards**, or that are fully transparent, are still hit; use `accept`.
- **A mirror is hit as its glass**; the ray doesn't go on into the reflection. The same for
  scene textures, though `tex_coord` and `Camera::ray_through` on the other scene's camera are
  enough for an app to do it.
- **Several scenes**: `pick` asks one. The app asks its scenes from the last drawn to the first.
- Things added or moved since the last frame are where `update_nodes` last put them.

### The demo

**Demo 29, picking**: demo 17's vases and a few cuboids, one of them mirrored by its transform, on
a ground that isn't pickable. A click highlights the node and puts a small marker at the hit,
standing along the normal; its name and distance show as text. Dragging turns the camera, `O`
switches between perspective and orthographic. One object is a grille with a stand-in, so that it
can be clicked between its bars.

## Steps

1. `raycast.rs`: `Ray` against a box and a triangle, with tests.
2. `Camera::ray_through`, with tests.
3. `Scene::raycast`, `raycast_where` and `pick`; `Node::set_pickable`, and `pickable` in scene
   files.
4. Demo 29.
5. Measure: a click in demo 26 at Heavy, release and debug, and on the phone. Decide about the
   tree of boxes.
6. Docs: README (features, a section *Picking*, the demo table), `doc/scene-format.md`, the
   tutorial's *Where to go from here*. Build the APK.
7. Separately, in Odk27K: replace `pick.rs` and `hit_among`. It takes the engine from GitHub, so
   the engine has to be pushed first. `Ray::passes` and `sight.rs` stay there.

## Checking

- **Ray against projection**: for cameras of both kinds, every origin and unit, and several window
  shapes, a point on the ray projected with `get_projection() * get_view()` comes back to the
  pixel, and `near` and `far` land on depth 0 and 1. This ties picking to what is drawn.
- **Triangles**: hit, missed, behind the ray, from the back, edge-on; rays aimed at the edge two
  triangles share don't slip through.
- **Boxes**: rays parallel to an axis, starting inside, a flat box (a plane's).
- **Scene**: the nearer of two wins, also when its box starts farther; rotated, non-uniformly
  scaled, mirrored and zero-scaled nodes; hidden ancestors; not pickable; no material; a refused
  hit gives way to the next, also within one mesh.
- **Against brute force**: random scenes and rays give the same hit with and without the boxes.
- On Windows: demo 29 by hand in both projections, after resizing, and on a screen with
  scaling. On the phone: by finger.

## Questions (the proposed answers, in bold, were taken)

1. **Back faces ignored by default**, as they aren't drawn, or hit from both sides as in Odk27K?
   Odk27K can keep its behaviour with `back_faces`.
2. **Every mesh pickable by default**, with `set_pickable(false)` for the exceptions, or only
   nodes marked for it?
3. **A mesh without a material as the stand-in**, or an explicit `Node::set_pick_mesh(mesh)`, with
   which the hit names the drawn node itself?
4. Telling a click from a drag: **left to the app for now**, or also in the engine, as an
   `on_click` that comes when the pointer didn't slip? Odk27K and demo 29 both need it, and the
   allowed slip should depend on the screen's density, so it may deserve a plan of its own.
5. **A demo of its own (29)**, or picking added to an existing one?
