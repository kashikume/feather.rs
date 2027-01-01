# Plan: a skybox

Status: **implemented (2027-01-01), steps 1 to 6, all but the phone**, which wasn't connected. The text below is
the proposal as it was; what came out of it:

- **Directions** are right on the screen: with labelled faces (`make_sky.py --labels`) every letter is upright and on
  its side, and the ball and the mirror reflect the right ones.
- **The cities** look the same: of the same frozen moment in both builds at most 0.02 % of the pixels differ, by at
  most 1 of 255, so nothing in the distance loses to the sky either.
- **Performance** is the same: demo 26 at Heavy, two runs of each build in turn
  ([note](../perf/2027-01-01_2332_51a7f94.md)). Drawing the sky last doesn't show there as a gain on this GPU.
- **Checked on Windows**, debug build with validation, by messages from a script: demo 38 with dragging, F9, resizing,
  minimizing and changing demos; demos 14, 15 and 26 with minimizing and a click. Validation said nothing. Demo 38
  rests at 0 % of a core. All the workspace's tests pass. The APK is built and has the sky's files.
- **Not checked**: the Galaxy S25: nothing of this has run on it, so neither its picture (bands in the gradient) nor
  its GPU time is known. A scene with Y up, and a sky in a scene texture that isn't a mirror, weren't tried either.
- The questions at the end: sky nodes, no `set_skybox`; the sky from a script (it needs Blender, for numpy and its
  JPEG writer); all three cities moved.

Goal: **a scene can have a sky**: a picture infinitely far away, all around the camera, that the app doesn't have
to move, size or keep inside the far plane. First use: a new demo; then the cities' sky domes.

File references are relative to `crates/feather/src/`.

## What C++ does

Nothing to port. Neither the C++ feather nor GuitarPrompter has a skybox, a sky dome or cube maps. What is behind
a scene there is:

- **one colour**, `RenderingState::setClearColor`, which the prompters, the overview and the library set from
  their materials;
- in the library, **a picture on a plane** behind everything (`LibraryView::updateBackground`).

guitarprompter.rs doesn't ask for a sky either. It asks for the background colour (`doc/todo/engine-requests.md`
there; item 10 of [missing-features-vs-cpp.md](missing-features-vs-cpp.md)). That is a separate, smaller thing and
isn't part of this plan.

## What feather.rs has today

Demos 14, 15 and 26 draw a sky of their own: a dome of radius 480 around the camera, coloured by direction in its
shader. It works, but the app does everything:

1. **It moves the dome** to the active camera whenever the camera moves or is switched (`follow_active_camera`).
2. **The dome must fit** between the near and far planes: radius 480, `far` 520.
3. **It would be off in a mirror.** A mirror draws the scene from the reflected eye, but the dome stays around the
   camera. No demo with a mirror has a sky, so this doesn't show today.
4. **It is drawn at any time** among the opaque nodes, which are sorted by shader. Drawn early, it shades pixels
   that buildings then cover.
5. The mesh must face inwards, and the app must keep it out of shadows and picking.

A sky from **pictures** can't be made well: shaders may use only `sampler2D` (`shaderlayout.rs`), and images have
one layer (`images.rs`). One panorama wrapped around a sphere works today, but is squeezed at the poles.

## Proposal

Two parts that don't depend on each other:

- **A. Sky nodes**: an ordinary node, with its own material, drawn as a sky. This replaces all five points above
  and works with any shader, also the cities'.
- **B. Cube maps**: a texture of six pictures, for a sky made of images.

A skybox is a cube with a sky node and a cube map.

### A. Sky nodes

```rust
scene.get_node_mut(sky).unwrap().set_sky(true);
```
```json
{ "name": "Sky", "mesh": "Cube", "material": "Sky", "sky": true }
```

What the engine does differently for such a node:

| | How |
|---|---|
| Always around the eye | the shader gets the view matrix **without its translation**. The node's transform is then relative to the eye: turning the node turns the sky |
| Infinitely far | the shader gets a projection whose **z row is its w row**, a hair smaller: depth comes out just below 1 everywhere, and the near and far planes cut nothing off. The mesh's size doesn't matter |
| Drawn after the opaque nodes, before the transparent ones | its own class in `sort_for_rendering`. Covered pixels should fail the depth test before they are shaded, and glass blends over the sky |
| Several sky nodes | drawn in the order of the tree; transparent ones are blended (clouds or stars over a gradient) |
| Pipeline | no depth writes, `LESS_OR_EQUAL`, **no back-face culling**, so the default cuboid and sphere can be used from inside |
| Left out of | frustum culling, levels of detail, shadows and picking |

Since this happens in the matrices, the shader needs nothing special, and mirrors (an off-centre projection, their
own eye) and scene textures should work with no code of their own.

Not inherited: each node says for itself. Like the other matrices, the changed ones go under the names the shader
gave.

Limits, to be documented:

- **Perspective cameras only.** With an orthographic one the sky isn't drawn, and that is logged once.
- A sky covers the whole image, so with several scenes it belongs in the **first** one. In a later scene it would
  cover those before it.

### B. Cube maps

An atlas of a third kind, beside images and scene textures, so that materials, texture slots and scene files work as
they are:

```rust
Atlas::new_cube_map(assets, &CubeFaces { right, left, up, down, front, back }, name, color_space)?;
Atlas::cube_map_from_rgba(name, size, pixels /* six faces */, color_space);
```
```json
{ "name": "Sky", "cube_map": { "right": "sky_right.jpg", "left": "sky_left.jpg", "up": "sky_up.jpg",
                               "down": "sky_down.jpg", "front": "sky_front.jpg", "back": "sky_back.jpg" } }
```

- All six must be square and of one size; otherwise loading fails and names the file. No `metadata`; whole only.
- On the GPU: one image with six layers and mipmaps, `CUBE_COMPATIBLE`, with a `CUBE` view. This is in Vulkan 1.0
  and needs no device feature; sizes up to 4096 are guaranteed.
- `SamplerBinding` remembers whether it is a `sampler2D` or a `samplerCube`. A material with the wrong kind of
  atlas in the slot gets a magenta fallback of the right kind and one warning. Binding the wrong kind would be
  invalid in Vulkan.

**Directions.** Cube maps are defined with Y up and left-handed; our scenes have Z up. With the usual file
naming and no pixels turned, the shader only swaps two coordinates, which also undoes the mirroring:

```glsl
// Front is +Y, right +X, up +Z.
outColor = texture(sky, direction.xzy);
```

For a scene with Y up (front -Z) it is `vec3(d.x, d.y, -d.z)`. Calculated with the
specification's face table, every face comes out upright and not mirrored; step 3 checks it on the screen with
labelled faces.

Any shader may use a cube map, so things can also **reflect the sky** (glass, a chrome ball) without further work
in the engine.

**Sizes.** At 1080 pixels high and a 60° field of view, one pixel of the sky falls on one of the screen at a face
size of about 1870:

| Face | On the GPU, with mipmaps | Looks |
|---|---|---|
| 512 | 8 MB | soft |
| 1024 | 32 MB | slightly soft; fine for clouds |
| 2048 | 128 MB | sharp |

An atlas also keeps its pixels in memory (`get_pixels`), which adds three quarters of that. The demo takes 1024.

### Why not otherwise

| | Why not |
|---|---|
| `Scene::set_skybox(cube_map)` with a shader in the engine | shortest for the app, but only for pictures: the cities' sky, turning, tinting, and blending two skies would each need an option. Apps write all their shaders today. It can be added later on top of A and B |
| Only a helper that moves the dome | leaves points 2, 3 and 4 |
| One panorama (equirectangular) as the engine's format | squeezed at the poles, and a seam where the mipmaps meet behind the viewer. As a **source** it is common: a tool can turn it into six faces |
| Drawing the sky first, without depth | simplest, but every pixel of it is shaded, also those covered later. This matters most on the phone |

## Steps

1. **Sky nodes**: `Node::set_sky` and `is_sky`, `DrawItem::sky`, sorting, the two matrices, `PipelineKey` and the
   pipeline's state, `"sky"` in scene files, picking.
   - Watch out: uniform blocks are shared between draws by shader and material (`SharedBlocks`), and `LastItem`
     keeps the matrices. Both must tell sky nodes apart, or a shader used for both kinds gets the wrong matrices.
   - Tests without a GPU: order; never culled; no shadow; not picked; depth just below 1 and the same direction for
     any eye, near and far, also with a mirror's projection; shared blocks kept apart.
2. **Cube maps**: `Atlas`, layers in `images.rs` and `gpuimage.rs`, `samplerCube` in reflection, the fallback,
   `"cube_map"` in scene files. Tests: reflection of both kinds, wrong sizes, a missing face, the wrong kind in a
   slot.
3. **Demo 38, Skybox**: turned by dragging, and resting while still. It shows a sky of six pictures, a chrome ball
   that reflects it, a pane of glass (order), and a mirror (point 3 above). First with six labelled faces to check
   the directions, then with the real sky.
4. **The cities** (14, 15, 26): their domes become sky nodes with the same shaders; moving the dome goes away, and
   the camera's `far` no longer depends on it. Compare pictures before and after, and run the city benchmark with
   both builds in turn: demo 26 is the yardstick for performance, so a change in it must be known and noted.
5. **Checks**: Windows with validation (F9, resizing, minimizing, changing demos); the Galaxy S25, with GPU time;
   the APK.
6. **Docs**: README (*Sky*, *Textures*, *Drawing order*, the demo list), scene-format.md, tutorial.

Steps 1 and 4 alone already give the cities their gain; 2 and 3 add pictures.

## Risks

- **Depth of very far things.** The sky's depth is a hair below 1, so an opaque node in the last bit before the far
  plane could lose to it. Expected to be far too small to see; step 4 looks at the cities' far buildings.
- **Seams between faces** in small mipmaps, as each face is reduced on its own. Not expected in a sky, which is
  enlarged; they could show in rough reflections, which aren't planned.
- **Bands in smooth gradients**, from 8 bits per channel and JPEG. To be looked at on the phone; PNG faces or a
  little noise in the picture help.

## Not included

HDR skies, lighting computed from the sky, clouds that move by themselves, drawing a scene into a cube map, fog in the
engine, and the background colour (item 10).

## Questions

1. **A sky node, or a ready-made `set_skybox`?** Proposed: the node; the ready-made one only if apps turn out to
   need it.
2. **Where does the demo's sky come from?** Proposed: made by a script in `tools/scripts` (gradient, sun, clouds),
   as the tennis ball's textures: no licence to mind. The other way: a CC0 photo panorama, which looks better and
   needs a script that turns it into six faces. You would choose the picture.
3. **Move the cities over (step 4)?** Proposed: yes, all three, with the measurement. Demo 26 could also stay as it
   is, to keep its numbers comparable with the earlier notes in `doc/perf`.
