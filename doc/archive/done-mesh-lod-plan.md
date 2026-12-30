# Levels of detail for meshes: plan

> Archived on 2026-12-31: done. Its check on the phone is in the open Android items
> ([../todo/android-plan.md](../todo/android-plan.md)).

Goal: **far objects are drawn with fewer triangles**. A mesh is shown from distance 0; an app may
add simpler meshes, each with the least distance from the camera at which it is used.

File references are relative to `crates/feather/src/`.

**Status** (2026-12-30): **done, but for measuring on the phone**, which wasn't connected. How to
use it is in the [README](../../README.md#levels-of-detail); the code is in `lod.rs`.

- **Measured on Windows** ([note](../perf/2026-12-30_1935_228b303.md)): from above the city the frame
  rate rises from 50 to 68 at Heavy and from 19 to 31 at Extreme; in Heavy's streets it hardly
  changes. More than [simpler people alone](../perf/2026-12-30_1857_f45bb9d.md) promised, as the last
  level, drawing nothing, takes work off the CPU too.
- **Decided**: levels on the mesh; a last level that draws nothing, `Scene::mesh_hide_from`
  (`hidden_from` in scene files).
- **Different from the plan**: a mesh that is a level can't get levels either; `Scene::pick` misses
  nodes too far to be drawn; demo 15's scene file has the levels too, as demo 26 loads it without
  the interiors and rooms, but demo 15 doesn't use them.

The rest is the plan as it was before.

## Is it worth it?

**Yes, as a small feature of the engine, but it won't raise demo 26's frame rate much by itself.**
It takes work off the GPU, and in demo 26 the CPU is now mostly the limit.

### Where the triangles are

Demo 26 on the CPU only (a temporary test, removed): `Scene::draw_items` with culling at
1280×960, one moment per camera. Distances are from the eye to the nearest point of the node's
box. Millions of triangles in the main pass:

| Level, camera | under 25 m | 25-50 m | 50-100 m | over 100 m | all | over 100 m |
| --- | --- | --- | --- | --- | --- | --- |
| Medium, Street | 0.59 | 0.03 | 0.14 | 0.13 | 0.89 | 14 % |
| Heavy, Street | 0.63 | 0.06 | 0.24 | 2.22 | 3.14 | 71 % |
| Heavy, Above | 0.00 | 0.00 | 0.35 | 8.83 | 9.18 | 96 % |
| Extreme, Street | 0.60 | 0.09 | 0.39 | 7.05 | 8.14 | 87 % |
| Extreme, Above | 0.00 | 0.00 | 0.00 | 26.00 | 26.01 | 100 % |

- **Most are people**: at Extreme from Above, walkers' parts are 14.5 million triangles and people
  sitting in vehicles 2.7, together 66 % of all. A walker's torso has 2,376 triangles, a seated
  person 1,024, and at over 100 m they are a few pixels high.
- **An estimate**: with a quarter of the triangles for these people over 100 m, the main pass has
  about 50 % fewer triangles at Extreme Above, 44 % at Extreme Street, 33 % at Heavy Street and
  6 % at Medium Street.
- **Shadows** also draw 1.0 to 4.3 million triangles. How many of them are far wasn't measured.

### What that gives

- **GPU**: [an earlier experiment](../perf/2026-12-22_1247_f184d1d.md) found that a window of a
  quarter of the area hardly changes the GPU's time, so it is probably the vertices, "which only
  fewer or simpler meshes (levels of detail) would reduce".
- **Frame rate**: only where the GPU is the limit. From the last reports, ms:

  | | GPU | CPU without *wait* | *wait* |
  | --- | --- | --- | --- |
  | Windows, Heavy Above | 27-28 | about 22 | 6 |
  | Windows, Extreme Above | 53-54 | 60 or more | 0.1 |
  | Galaxy S25, Heavy Above | 37 | 45 | 0.2 |

  So of these three only Heavy Above on Windows could get faster at once, by at most about 6 ms of
  28. (The phone's numbers are from before *pack* was halved; its CPU time should be lower now.)
- **Elsewhere**: less heat and battery use on the phone, room for more detailed near meshes, and
  gains for apps with few nodes and heavy meshes, where the CPU has little to do.

### What it doesn't help

- **Merged meshes.** `city_tree_tops` (128,400 triangles) and the facades (55,000-107,000) are one
  mesh per 250 m tile: the camera is usually in or near the tile's box. They would first have to
  be split into cells, as demo 14 does (`MeshData::split_into_cells`).
- **The number of nodes.** A far walker is still 11 drawn nodes, each packed every frame. Replacing
  a whole subtree by one node is another feature; an app can do it with `set_visible`.
- **Small scenes**, where everything is near. They must not pay for it.

## The C++ engine and GuitarPrompter

Nothing to port: a node has one mesh (`feather-Node.h`), and neither has levels of detail.

## How it fits the engine

Well: one place chooses the mesh, and the rest follows from the draw item.

| Part | Effect |
| --- | --- |
| `Scene::draw_items` | The only place that turns a node's mesh into a range of a buffer. The choice goes here, after culling. |
| Mesh buffers | Meshes added together share a buffer (`build_missing_mesh_buffers`), so changing level needs no other buffer. |
| Instancing | Items are sorted by mesh, so each level is a group: at most one draw call more per level and material. |
| Packing | Reuses the last node's result while the mesh is the same: a little less often, at the borders between levels. |
| Shadow pass | Takes the same draw items, so a caster has the level the camera sees and the shadow matches it. |
| Shaders, materials | No change: a level has the same material. |

What needs care:

- **Mirrors** collect their own items, from `MirrorView::eye`. That is the right eye to measure
  from: the reflection is as small as if seen from there.
- **Culling** keeps using the base mesh's box. A level must stay inside it (documented; a warning
  is logged when one doesn't).
- **Orthographic cameras**: distance doesn't change the size, so always the base mesh.
- **`draw_items(None)`** has no camera: the base mesh, as today.
- **Picking** ([done-picking-plan.md](done-picking-plan.md), a plan too) and a mirror's glass use the base
  mesh.

## Proposal

### Levels on the mesh, not on the node

The original idea was a list on the node. I propose the list on the **mesh**:

```rust
scene.mesh_add_lod(torso, torso_simple, 60.0)?;  // from 60 units away
scene.mesh_add_lod(torso, torso_box, 150.0)?;
```

- **Set once**: demo 26 at Extreme has thousands of nodes with the torso mesh. On the node, each
  needs its own list, and every place creating nodes has to fill it.
- **Changing the mesh works**: the city swaps meshes with `node_set_mesh` (closed and open
  facades); on the node the list would have to be swapped too.
- **Nodes don't grow**, and one without levels costs one check of an empty list.
- **What is lost**: nodes with the same mesh can't have different distances. If that is ever
  needed, a factor on the node (`Node::set_lod_scale`) covers it.

Rules:

- Fails when a mesh doesn't exist, the distance isn't a finite number above 0, the distance is
  already used, or the level is the mesh itself or has levels of its own.
- Levels are kept sorted by distance; the last one whose distance is reached is used.
- `Scene::remove_mesh` also takes the mesh out of other meshes' levels.
- `Node::get_mesh` still gives the base mesh.

### The distance

From the eye to the **nearest point of the mesh's box**, in world units. The centre would be
cheaper, but wrong for large meshes: one could be simplified while the camera stands next to it.

`Scene::set_lod_distance_scale(f32)`, 1 by default, multiplies every distance: one number for a
weaker device, or for a camera with a narrow field of view, where far things look larger.

### Scene files

```json
"meshes": [
  { "name": "Torso", "file": "torso.fmesh",
    "lods": [{ "mesh": "Torso simple", "distance": 60 }] },
  { "name": "Torso simple", "file": "torso_simple.fmesh" }
]
```

### Statistics

`SceneStats::triangles` and `shadow_triangles`, shown in the test app's HUD and in demo 26's
reports (done). Without them nobody can tell whether levels work.

### Left out

- **Smooth change between levels.** The mesh changes at once, which can be seen when the distance
  is too small. Blending needs support in every shader.
- **A margin against flicker** when a node stays right at the border. It needs a state per node and
  per view, while `draw_items` changes nothing now. To be added if it is seen.
- **Choosing by size on the screen.** It handles the field of view and window size by itself, but
  distances are easier to understand and set.
- **Making the simpler meshes.** The app provides them (Blender's Decimate, a sphere with fewer
  segments). A `--simplify` option of `mesh-converter` could come later.

## Steps

1. **Done.** **Triangle counts** in `SceneStats`, the HUD and demo 26's reports.
2. **Done on Windows.** **Measure the gain before building it**: demo 26 with the people's meshes temporarily replaced
   by ones with a quarter of the triangles, at every distance. This is the most the people's
   levels can give. Windows and the phone, Heavy and Extreme, GPU time and fps. **If the GPU's time
   hardly falls, stop here.**
3. **Done.** **The engine**: `Scene::mesh_add_lod`, the choice in `draw_items` (`Culling` gets the eye, or
   none for an orthographic camera), mirrors, `remove_mesh`. Tests: the choice at and around each
   distance, scaled and rotated nodes, an eye inside the box, orthographic, no culling, a mirror's
   eye, shadows using the same level, instancing groups, removal.
4. **Done.** **Scene files**: `lods`, with errors for unknown names and bad distances.
5. **Done on Windows.** **Demo 26**: simpler people, a key to switch levels on and off, a line in the report. Compare
   the pictures and the times.
6. **Done.** **Docs**: README, scene-format.md, tutorial, a note in `doc/perf`.
