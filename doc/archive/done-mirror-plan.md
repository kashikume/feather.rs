# Plan: a mirror

> Archived on 2026-12-31: done. Its check on the phone is in the open Android items
> ([../todo/android-plan.md](../todo/android-plan.md)).

Goal: **a flat, rectangular mirror in a scene**: a node whose glass shows the scene it stands
in, live, correct from wherever the camera is. First use: a new demo, the walker of demo 18 in
front of a mirror.

File references are relative to `crates/feather/src/`.

## Status (2026-12-28)

All steps done as proposed, with the proposed answers to the questions; only the phone is left:
the Android library builds, but demo 28 hasn't been run or measured there.

Details that weren't in the proposal:

- `TargetKind` (the window, or a scene texture with its samples) is part of `PipelineKey`;
  `Scene::mirror_view` says how a mirror is seen, or that it needn't be drawn.
- Mirrors are drawn after the texture scenes, so a live screen shows in a mirror.
- The clamping sampler is used for every scene texture, also demo 23's and 24's.
- A mirror whose node is removed goes with it; a scene texture belongs to one mirror at most.
- Mirrors of texture scenes aren't drawn (as scene textures: no nesting).
- **Mirrors in mirrors**, added after the first version, which showed them grey (question 2, item 6
  of the details below). `Scene::seen_mirrors` finds the mirrors the camera sees, those seen in
  them, and so on; each is drawn once, for the eye that sees it most directly, after those it
  shows. Only where they see each other in a loop does one show the other's picture of the frame
  before (`SceneTextureGpu::mirrored` tells whether there is one). Dark grey is left for a mirror
  with no picture yet, in the first frame, and for one that can't work. The other way, a texture
  for every reflection to a fixed depth, would be exact, at a drawing and a texture for each.
  Demo 28 got a second mirror, behind the camera, facing the first.
- The camera of demo 28 swings about 95° to each side instead of going round.

Checked on Windows:

- **Picture**: the sign reads backwards, the wall behind the mirror isn't in it, shadows are, and
  past the mirror's edge no texture pass is drawn. Demos 23, 24 and 26 look as before.
- **Two mirrors** in demo 28: each repeats in the other, smaller and smaller; validation clean
  again through F9, minimizing, resizing and changing the demo.
- **Synchronization validation**: no messages through F9, minimizing and restoring, resizing, and
  switching 28 → 0 → 28 → 23 → 24 → 28. That it does check this pass was seen by taking away the
  pass's last dependency in a copy: it then reports `SYNC-HAZARD-READ-AFTER-WRITE`.
- **Cost of the mirror** (release, 982 × 713 window, 1200 × 1000 texture, 4× MSAA, read from the
  HUD): the texture pass 0.3 ms of GPU time of 0.7 in all; collecting the draws 0.13 ms, 0.08
  when the mirror isn't seen.
- **Cost for scenes without one**: demo 26 at Heavy (shadows 2048), the builds in turn, two runs
  each: no difference beyond the runs' own spread.

  | fps | Street | Crossroads | Chase | Above |
  |---|---|---|---|---|
  | before | 112 / 117 | 118 / 120 | 106 / 112 | 51 / 48 |
  | after | 117 / 108 | 120 / 118 | 112 / 101 | 53 / 51 |

## What the C++ engine does

Nothing to port. Neither the C++ feather nor GuitarPrompter has a mirror, reflections or scenes
drawn into textures (its only framebuffer object is the shadow map's).

## What feather.rs has today

- **Scene textures** (`scenetexture.rs`, demos 23 and 24): a texture drawn into every frame,
  before the window's pass, with its own MSAA, depth and mipmaps. This is most of a mirror.
- The camera's position reaches shaders only through the view matrix (`inverse(view)`), so
  highlights are right in any view the engine draws.
- Frustum culling takes any view-projection matrix (`Frustum::from_matrix`).

What keeps a mirror from being made with it:

1. A scene can't be drawn into **its own** texture: `collect_draws` refuses a texture scene that
   is also one of the window's. A second copy of the scene would have to be kept in step.
2. A scene is always drawn through its active camera, and `Camera` has only a symmetric
   perspective. A mirror needs one that is off to a side.
3. A scene's pipelines are built for **one** target at a time (`SceneGpuState::pipeline_target`).
   Drawn into a texture and the window in one frame, they would be destroyed and built again
   twice a frame, each time waiting for the GPU.
4. The texture sampler repeats (`gpuimage.rs`, `REPEAT`), so filtering at the glass's edge would
   mix in the opposite edge.

## The method: a camera behind the glass

The eye is reflected in the mirror's plane. From there, the scene is seen **through the glass as
through a window**: the frustum's sides go through the mirror's four edges, and its near plane is
the mirror's plane.

```
            wall | glass
                 |
  reflected eye  |                eye
        *  - - - | - - - - - - - - *
          \      |
            \    |     the scene
              \  |
                \|
        near plane = the glass
```

With the mirror's centre `c`, its normal `n`, its right `r` and up `u` seen from the front (unit
vectors), its half size `hw`, `hh`, and the eye `e`:

- distance: `d = (e - c)·n`; when `d` is 0 or less, the eye is behind the mirror: nothing to draw;
- reflected eye: `e' = e - 2 d n`;
- view: from `e'`, looking along `+n`, up `u`; its right is therefore `-r`;
- projection: `cgmath::frustum(left, right, bottom, top, d, d + far)`, then the usual Vulkan
  correction, with `q = c - e'`: `left = -q·r - hw`, `right = -q·r + hw`, `bottom = q·u - hh`,
  `top = q·u + hh`.

The texture then covers exactly the glass. The glass's shader samples it at `(1 - u, v)` of the
mesh's own texture coordinates, and does nothing else.

Why this one:

| | Camera behind the glass (proposed) | Reflected view matrix, sampled by screen position | Stencil: the scene again, in the window's pass | Ray tracing / cube map |
|---|---|---|---|---|
| Things behind the mirror | cut off by the near plane, for free | need an oblique near plane or clip distances in **every** shader | the same | - / wrong up close |
| Winding (back-face culling) | unchanged: it is an ordinary camera | flipped: a second set of pipelines | flipped | - |
| Shaders of the scene | unchanged | unchanged with an oblique plane | unchanged | - / unchanged |
| The glass's shader | one texture read | needs the window's size | none | complex |
| Culling | only what is seen through the glass | the whole reflected view | the whole reflected view | - |
| Resolution | fixed by the texture | the window's, or a part of it | the window's | - |
| Limits | flat rectangles | flat, any shape | flat, any shape | needs hardware / blurry |

Its weak points: a mirror filling the window shows its texture's resolution (a 1024-pixel texture
on a 1440-pixel window looks a little soft), and it doesn't suit very large surfaces such as
water or a shiny floor, seen in small part. Those would want the second column, and can come
later beside this.

**Checked with numbers** (3,000 random mirrors, eyes and points, a throwaway script): the
point of the glass where the eye sees a reflected point is where the texture has it (error under
1e-14), points in front get depths within 0..1, points behind are cut off, and triangles keep
their winding. The unit tests of `mirror.rs` check the same.

## Proposal

### API and scene file

A mirror joins a node (the glass) and a scene texture of the same scene:

```rust
let handle = scene.add_mirror(Mirror::new(glass_node, reflection_atlas))?;
```

```json
"atlases": [{ "name": "Reflection", "scene_texture": { "width": 768, "height": 1024 } }],
"mirrors": [{ "node": "Glass", "atlas": "Reflection" }]
```

- The glass's mesh must be a flat rectangle in its own XY plane facing +Z, as
  `MeshBuilderPlane` makes; its rectangle comes from `Mesh::get_bounds`, its place from the
  node's global transform. So a mirror can move, turn and hang from another node. A mesh that
  isn't flat, or a transform that shears it, is logged once and the mirror isn't drawn.
- `mirrors` is loaded after the nodes, and the node's name must be found.
- The app does nothing per frame: no texture scene to list, no camera to move.
- The glass's material is an ordinary one sampling the atlas. Tint, a dark edge or dirt are up to
  its shader.

### In the engine

1. **`mirror.rs`**: `Mirror`, and the pure function `mirror_view(eye, glass_transform, bounds,
   far)` giving the view and projection, or `None` from behind. Unit tests as in the check above.
2. **Pipelines for two targets**: `PipelineKey` gets the target's class (the window, or a texture
   with that many samples). All scene textures with the same formats and samples have compatible
   render passes, so mirrors share pipelines. `pipeline_target` goes away.
   This is the riskiest step; it is done first, alone, with nothing visible changing.
3. **`collect_scene_draws` takes the view** (view and projection matrices, the node to leave out,
   whether to make the shadow pass) instead of reading the active camera itself.
4. **`collect_draws`**: for each window scene, for each of its mirrors whose glass is visible, in
   the camera's frustum and seen from the front: a texture pass drawn from the mirror's view.
   The others cost nothing. The shadow map is made once a frame and used by all the views; it is
   already recorded before the texture passes.
5. **The glass is left out of its own mirror's pass** (a texture can't be read while it is drawn
   into).
6. **A mirror seen in a mirror** shows plain dark grey, not the magenta fallback. Real
   repetition is left for later (see the questions).
7. **A clamping sampler for scene textures.** Bindings already carry a sampler per texture.
8. **Stats**: `FrameStats::texture_scenes` gets an entry per mirror drawn, so the HUD and the GPU
   timer's texture part show its cost.

With an orthographic camera there is no eye to reflect: such a scene's mirrors are logged once
and not drawn.

### Cost

A mirror draws the scene once more, but only what is seen through the glass, and without the
shadow pass. The nodes are walked and packed again on the CPU, which in a scene like demo 26 is
the main cost; in a room it is nothing. For scale, a whole
frame of demo 23, with its 1280 × 544 texture and 4× MSAA, took 2.3 ms of GPU time on the S25
(`done-scene-texture-plan.md`). To be measured with the demo on both devices.

## Demo 28: the mirror

- Demo 18's person walks in a circle in front of a standing mirror with a wooden frame, on a
  floor with a wall behind the mirror (which must *not* show in it), with real shadows, also in
  the reflection.
- A few coloured things at the sides, and a text on the wall opposite the mirror: it reads
  backwards in the mirror, which shows at once that it is a reflection.
- The camera sways, so the parallax in the glass can be seen, and it passes the mirror's edge once
  a round.
- `demo_028_mirror_scene.json`, a glass shader (slightly green tint, darker towards the edge).

## Steps

1. Pipelines by target class (engine only; demos 23, 24 and 26 look and measure as before).
2. `mirror.rs` with its tests.
3. The view as a parameter, mirror passes, the glass left out, the sampler, the grey stand-in.
4. `Scene::add_mirror` / `remove_mirror`, `"mirrors"` in scene files, errors, tests.
5. Demo 28 and its test.
6. Docs: README (features, demo table, a "Mirrors" section), `scene-format.md`.
7. Check: Windows with synchronization validation; F9, minimize and resize; switching demos 23 → 28 → 24;
   the phone. Measure the pass's GPU and CPU time on both.

## Questions (answered as proposed)

1. **Shape of the API**: a `mirrors` list joining a node and an atlas (proposed), or
   `"mirror": true` on the node with the texture made by the engine? The list keeps the size and
   MSAA in the file where scene textures already have them, and the glass keeps an ordinary
   material.
2. **Mirrors in mirrors**: grey (proposed), or the other mirror's image from the frame before?
   The second gives endless repetition for almost no cost, but it is one frame late and, being
   drawn for the first mirror's eye, not quite right.
3. **Resolution**: fixed in the file (proposed), or following how big the glass is on the screen?
   Following means making the texture again as the camera moves; better added only if the
   demo looks soft.
4. **Where first**: a new demo 28 (proposed), or also rear-view mirrors on the city's cars? Those
   are many and small, and each would draw the city again: not proposed.
