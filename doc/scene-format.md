# Scene file format

A scene file describes a whole `Scene` in JSON:
- the objects it uses: atlases, meshes, shaders and materials;
- the cameras it can be seen through;
- the tree of nodes that places those objects in the world.

Load one with:

```rust
let assets = create_assets_provider("assets")?;
let scene = Scene::load(&*assets, "demo_000_viking_room_scene.json")?;
let room = scene.find_node("Room").unwrap();
```

`Scene::from_json(assets, text)` does the same from JSON text that is already in memory.

The loader is in [`crates/feather/src/scenefile.rs`](../crates/feather/src/scenefile.rs).

## Principles

- **Names, not handles.** Every object in a list has a name, and other objects refer to it by
  that name. Handles are given out when the scene is loaded and never appear in the file.
- **No binary data.** Images, atlas metadata, meshes and shaders are separate files. The scene file holds only
  their asset names, which are read through the `AssetsProvider`. On Windows that means paths
  relative to the `assets/` directory next to the executable, e.g.
  `"viking_room.jpg"` or `"textures/wall.png"` (always with `/`).
- **Strict.** Unknown fields, duplicate names, unknown names and wrong value types are errors.
  The error message says where the problem is, so a typo never goes unnoticed.

## Example

The viking room used by the test app ([`apps/testapp/resources/demo_000_viking_room_scene.json`](../apps/testapp/resources/demo_000_viking_room_scene.json)):

```json
{
  "atlases": [
    { "name": "Room atlas", "bitmap": "viking_room.jpg" }
  ],
  "meshes": [
    { "name": "Room", "file": "viking_room.fmesh" }
  ],
  "shaders": [
    {
      "name": "Basic",
      "vertex": "demo_000_viking_room_shader.vert.spv",
      "fragment": "demo_000_viking_room_shader.frag.spv",
      "model_uniform": "model",
      "view_uniform": "view",
      "projection_uniform": "proj",
      "texture_samplers": ["texSampler"]
    }
  ],
  "materials": [
    {
      "name": "Room",
      "shader": "Basic",
      "texture": { "atlas": "Room atlas" }
    }
  ],
  "cameras": [
    {
      "name": "Camera",
      "perspective": { "fov": 45 },
      "eye": [2, 2, 2],
      "target": [0, 0, 0],
      "up": [0, 0, 1],
      "near": 0.1,
      "far": 10
    }
  ],
  "root": {
    "name": "Scene root",
    "children": [
      { "name": "Room", "mesh": "Room", "material": "Room" }
    ]
  }
}
```

## Top level

| Field       | Type              | Required | Description                                |
| ----------- | ----------------- | -------- | ------------------------------------------ |
| `atlases`   | array of atlases  | no       | Images that textures are cut from          |
| `meshes`    | array of meshes   | no       | Geometry                                   |
| `shaders`   | array of shaders  | no       | Vertex + fragment programs                 |
| `materials` | array of materials| no       | A shader with uniform values               |
| `shadow_light` | object         | no       | The light casting the scene's shadows, see [Shadows](#shadows) |
| `cameras`   | array of cameras  | no       | What the scene can be seen through, see [Cameras](#cameras) |
| `active_camera` | string        | no       | Name of the camera the scene is drawn through (default: the first) |
| `root`      | node              | **yes**  | The root of the node tree                  |
| `mirrors`   | array of mirrors  | no       | Nodes showing the scene's reflection, see [Mirrors](#mirrors) |

The lists are loaded in this order:
1. atlases;
2. meshes;
3. shaders;
4. materials;
5. cameras;
6. nodes;
7. mirrors.

So an object can only refer to objects of a kind loaded before it. Within a list, the order of
items doesn't matter.

Names must be unique within each list (cameras don't need one, but named cameras must have
different names). The same name may be used in different lists: a mesh and a
material can both be called `"Room"`.

## Atlases

An atlas is an image that textures are cut from, with optional metadata naming its textures.

| Field      | Type   | Required | Description                                 |
| ---------- | ------ | -------- | ------------------------------------------- |
| `name`     | string | yes      | Unique among atlases                        |
| `bitmap`   | string | see below | PNG or JPEG asset                          |
| `scene_texture` | object | see below | A texture another scene is drawn into, see [Scene textures](#scene-textures) |
| `cube_map` | object | see below | Six images, for a sky and what reflects it, see [Cube maps](#cube-maps) |
| `metadata` | string | no       | `.atlas` asset naming rectangles of the bitmap |
| `color_space` | string | no    | `"srgb"` (default): colours; `"linear"`: data, e.g. a normal map |

The bitmap is a PNG (any color type and bit depth) or a JPEG (baseline or progressive), told
apart by its content, not by its extension; the image is converted to 8-bit RGBA. JPEG suits
photo-like images used whole. Use PNG for images packed into an atlas with `metadata` and for
normal maps: JPEG has no transparency, and loses detail around sharp edges. On the GPU the atlas becomes one image with mipmaps: an sRGB image by default, so shaders read its colours
converted to linear values (a stored 128 reads as about 0.22), or with `"color_space": "linear"`
a plain one, read as stored (128 reads as about 0.5). Normal maps and other images that hold
numbers, not colours, need `"linear"`.

The metadata lists one texture per line, `name x y width height`, in pixels from the top-left
corner of the image (the name may contain spaces; empty lines are skipped):

```
plate_01 1 1 128 128
plate_02 1 131 128 128
```

The atlas creator (`tools/atlas-creator`) writes such a file next to the atlas it packs; the test
app builds its atlases this way from `.atlist` lists (see the README). Without `metadata` only
the whole atlas can be used as a texture.

An atlas has exactly one of `bitmap`, `scene_texture` and `cube_map`.

### Scene textures

A scene texture is an atlas with no image of its own: every frame, the application draws
another scene into it (a texture scene, `FeatherApp::get_texture_scene`, see the README's
[Scenes in textures](../README.md#scenes-in-textures)). Materials use it like any atlas, e.g. a
cinema screen showing a live scene.

```json
{ "name": "Screen", "scene_texture": { "width": 1280, "height": 544 } }
```

| Field    | Type    | Required | Description                                                |
| -------- | ------- | -------- | ---------------------------------------------------------- |
| `width`  | integer | yes      | Width in pixels, above 0                                   |
| `height` | integer | yes      | Height in pixels, above 0; the texture scene's camera gets the aspect `width / height` |
| `msaa`   | boolean | no       | Draw with the device's multisampling, resolved into the texture (default `true`) |

It holds sRGB colours (no `color_space`) and has no `metadata`: the whole texture is used. Its
mipmaps are made again every frame. Texture coordinates outside 0–1 give the edge's colour (other
atlases repeat). Until a scene is drawn into it, it samples as the fallback texture.

A scene texture can also hold a mirror's reflection of its own scene, see [Mirrors](#mirrors).

### Cube maps

A cube map is an atlas of six images, the inside of a cube's faces, sampled with a direction by a
shader's `samplerCube`:

```json
{ "name": "Sky", "cube_map": {
  "right": "sky_right.jpg", "left": "sky_left.jpg",
  "up": "sky_up.jpg", "down": "sky_down.jpg",
  "front": "sky_front.jpg", "back": "sky_back.jpg" } }
```

All six are required, PNG or JPEG, square and of one size. Seen from the inside, `right` is +X,
`front` +Y and `up` +Z when the shader samples with `direction.xzy`; see
[Cube maps](../README.md#cube-maps) in the README for that and for sizes. `color_space` is as for
a `bitmap`; there is no `metadata`, the whole cube map is used.

### Textures

Textures are not listed in the file: a material names the atlas and, optionally, the texture
of each of its texture slots (see [Materials](#materials)). A texture is the rectangle of the
atlas that the metadata gives for its name, or the whole atlas when no name is given.

Shaders always sample the whole atlas. To use only a texture's rectangle, a shader declares
`float` uniforms for its edges, names them with the sampler in its `texture_samplers` (see
[Shaders](#shaders)), and maps its coordinates with them:

```glsl
layout(binding = 2) uniform TextureRect { float umin; float umax; float vmin; float vmax; } rect;
...
outColor = texture(atlas, mix(vec2(rect.umin, rect.vmin), vec2(rect.umax, rect.vmax), uv));
```

The engine fills them from the texture in that sampler's slot (UV space, 0–1 across the atlas,
`v` = 0 at the top row). Whole-atlas textures don't need them.

### Normal maps

A normal map is a texture in its own slot, from a `"linear"` atlas, mapped with the same
texture coordinates as the colour texture. Its pixels are tangent-space normals: red along `+u`,
green up in the image (along `-v`), blue out of the surface, each mapped from -1..1 to 0..255
(the usual OpenGL convention).

Meshes have no tangents. The fragment shader builds the tangent frame at each pixel from the
screen-space derivatives of the position and of the texture coordinates, which works with every
mesh source (C. Schueler, "Normal Mapping Without Precomputed Tangents"):

```glsl
// Columns: the directions of growing u and growing v, and the normal.
mat3 tangentFrame(vec3 normal, vec3 position, vec2 uv) {
    vec3 dp1 = dFdx(position);
    vec3 dp2 = dFdy(position);
    vec2 duv1 = dFdx(uv);
    vec2 duv2 = dFdy(uv);
    vec3 dp2perp = cross(dp2, normal);
    vec3 dp1perp = cross(normal, dp1);
    vec3 t = dp2perp * duv1.x + dp1perp * duv2.x;
    vec3 b = dp2perp * duv1.y + dp1perp * duv2.y;
    // Undo the sign of dot(normal, cross(dp1, dp2)): Vulkan's framebuffer y goes down.
    float side = dot(normal, cross(dp1, dp2)) < 0.0 ? -1.0 : 1.0;
    float scale = side * inversesqrt(max(dot(t, t), dot(b, b)));
    return mat3(t * scale, b * scale, normal);
}
...
vec3 n = texture(normalMap, uv).xyz * 2.0 - 1.0;
mat3 frame = tangentFrame(normalize(worldNormal), worldPosition, uv);
vec3 bent = normalize(frame[0] * n.x - frame[1] * n.y + frame[2] * n.z);
```

`position` and `normal` must be in the same space (e.g. world space). Demo 22 (the tennis ball,
`demo_022_tennis_ball_shader.frag`) uses it.

## Meshes

A mesh comes either from a file or is a cuboid, a plane, a sphere or a ribbon generated by the
engine. Give exactly one of `file`, `cuboid`, `plane`, `sphere` and `ribbon`.

| Field    | Type   | Required | Description                     |
| -------- | ------ | -------- | ------------------------------- |
| `name`   | string | yes      | Unique among meshes             |
| `file`   | string | one of   | `.fmesh` or `.obj` asset        |
| `cuboid` | object | one of   | A box, see below                |
| `plane`  | object | one of   | A flat grid, see below          |
| `sphere` | object | one of   | A ball, see below               |
| `ribbon` | array  | one of   | A strip through pairs of points, see below |
| `lods`   | array  | no       | Simpler meshes for far away, see [Levels of detail](#levels-of-detail) |
| `hidden_from` | number | no  | The distance from which the mesh isn't drawn |

The file's extension picks how it's read:

- **`.fmesh`**: feather's binary mesh ([fmesh-format.md](fmesh-format.md)), made from an OBJ by
  the `mesh-converter` tool. The test app's `build.rs` converts every OBJ of `resources/` into
  an `.fmesh` asset, so its scene files name `.fmesh` files.
- **`.obj`**: a Wavefront OBJ, read when the scene loads. It must have positions, texture
  coordinates and normals. Faces are triangulated, and OBJ materials (`.mtl`) are ignored.

Both give the same mesh; the `.fmesh` loads about ten times faster and is much smaller.

### Levels of detail

A mesh far from the camera can be drawn as a simpler one, and farther still not at all:

```json
"meshes": [
  { "name": "Torso", "file": "torso.fmesh",
    "lods": [
      { "mesh": "Torso simple", "distance": 25 },
      { "mesh": "Torso simplest", "distance": 60 }
    ],
    "hidden_from": 400 },
  { "name": "Torso simple", "file": "torso_simple.fmesh" },
  { "name": "Torso simplest", "sphere": { "segments": 5, "rings": 4 } }
]
```

Each entry of `lods` has two fields, both required:

| Field      | Type   | Description                                                     |
| ---------- | ------ | --------------------------------------------------------------- |
| `mesh`     | string | Another mesh of the file, listed before or after this one       |
| `distance` | number | From how far it is drawn instead, above 0, in the scene's units |

Nodes name the base mesh (`"mesh": "Torso"`) and follow its levels. The distance is from the
camera to the nearest point of the mesh's box. The entries may be in any order, but no two with the
same distance, and all nearer than `hidden_from`. A level can't have `lods` or `hidden_from` of its
own; it may serve several meshes. How it works is in the README,
["Levels of detail"](../README.md#levels-of-detail).

### Cuboids

A box with walls parallel to the axes. All fields are optional: `"cuboid": {}` is a 1×1×1 cube
centred on the origin (`MeshBuilderCuboid::default()`).

| Field | Type                       | Default       | Description                                 |
| ----- | -------------------------- | ------------- | ------------------------------------------- |
| `x`   | `[min, max]`               | `[-0.5, 0.5]` | Extent along X                              |
| `y`   | `[min, max]`               | `[-0.5, 0.5]` | Extent along Y                              |
| `z`   | `[min, max]`               | `[-0.5, 0.5]` | Extent along Z                              |
| `u`   | array of `[min, max]`      | `[[0, 1]]`    | Horizontal texture coordinates of each wall |
| `v`   | array of `[min, max]`      | `[[0, 1]]`    | Vertical texture coordinates of each wall   |

- Without `u` and `v`, every wall shows the whole texture.
- The lists are used wall by wall, in the order: Z min, X max, Z max, X min, Y min, Y max. A
  list shorter than 6 repeats, so `[[0, 0.5], [0.5, 1]]` alternates between the two halves.

A unit cube centred on the origin, and a 1×1×2 column standing on the XY plane:

```json
{ "name": "Cube", "cuboid": {} },
{ "name": "Column", "cuboid": { "z": [0, 2] } }
```

To get other sizes, a unit cube can also be scaled by its node's `transform`, as the cuboid demo
does.

### Planes

A flat rectangle in the XY plane (z = 0) facing +Z, split into a grid so that vertex shaders can
bend it (`MeshBuilderPlane`). All fields are optional: `"plane": {}` is a 1×1 square centred on
the origin, as one cell.

| Field      | Type               | Default       | Description                  |
| ---------- | ------------------ | ------------- | ---------------------------- |
| `x`        | `[min, max]`       | `[-0.5, 0.5]` | Extent along X               |
| `y`        | `[min, max]`       | `[-0.5, 0.5]` | Extent along Y               |
| `segments` | `[columns, rows]`  | `[1, 1]`      | Number of cells, at least 1  |

The whole texture covers the plane as seen from +Z: `u` goes from 0 at `x` min to 1 at `x` max,
`v` from 0 at the top (`y` max) to 1 at the bottom. The plates of the waving atlas demo hang from their
top edge:

```json
{ "name": "Plate", "plane": { "x": [-0.5, 0.5], "y": [-1, 0], "segments": [12, 12] } }
```

### Spheres

A ball centred on the origin, with its poles on the Z axis (`MeshBuilderSphere`). All fields
are optional: `"sphere": {}` is a ball of diameter 1, like the default cuboid.

| Field      | Type   | Default | Description                                      |
| ---------- | ------ | ------- | ------------------------------------------------ |
| `radius`   | number | `0.5`   | Radius, greater than 0                           |
| `segments` | number | `48`    | Slices around the Z axis, at least 3             |
| `rings`    | number | `24`    | Bands from pole to pole, at least 2              |

The texture wraps around the ball like a world map in equirectangular projection: `u` goes from
0 to 1 eastwards starting at -X (so +X is the middle of the image), `v` from 0 at the north pole
(+Z) to 1 at the south pole. More segments and rings make a smoother ball. The globe demo:

```json
{ "name": "Ball", "sphere": { "radius": 1.0, "segments": 96, "rings": 48 } }
```

### Ribbons

A strip through pairs of points (`MeshBuilderRibbon`): an array of at least 2 pairs, in order along
the strip. All fields of a pair are required:

| Field      | Type        | Description                          |
| ---------- | ----------- | ------------------------------------ |
| `left`     | `[x, y, z]` | The left point                       |
| `right`    | `[x, y, z]` | The right point                      |
| `left_uv`  | `[u, v]`    | Texture coordinates of `left`        |
| `right_uv` | `[u, v]`    | Texture coordinates of `right`       |

The strip is seen from the side where, going from the first pair to the last, `left` is on the
left, and is invisible from behind. Its normals are computed, smooth from one pair to the next. A
strip can end in a point, with `left` and `right` the same. A pennant in the XY plane, facing +Z:

```json
{ "name": "Pennant", "ribbon": [
  { "left": [0, 1, 0], "right": [0, 0, 0], "left_uv": [0, 0], "right_uv": [0, 1] },
  { "left": [3, 0.5, 0], "right": [3, 0.5, 0], "left_uv": [1, 0], "right_uv": [1, 1] }
] }
```

Strips with many pairs, or that change, are easier to build in code, as demo 31 does.

## Shaders

| Field                | Type   | Required | Description                                         |
| -------------------- | ------ | -------- | --------------------------------------------------- |
| `name`               | string | yes      | Unique among shaders                                |
| `vertex`             | string | yes      | SPIR-V asset of the vertex stage                    |
| `fragment`           | string | yes      | SPIR-V asset of the fragment stage                  |
| `model_uniform`      | string | no       | Uniform that receives the node's model matrix       |
| `view_uniform`       | string | no       | Uniform that receives the camera's view matrix      |
| `projection_uniform` | string | no       | Uniform that receives the camera's projection matrix |
| `texture_samplers`   | array  | see below | Samplers that sample the material's textures, in slot order |
| `shadow_matrix_uniform` | string | no    | Uniform that receives the shadow light's view-projection matrix (`mat4`), see [Shadows](#shadows) |
| `shadow_map_sampler` | string | no       | Sampler that samples the shadow map instead of a texture |

The test app's build compiles GLSL files from `apps/testapp/shaders/` into `assets/` as `<file>.spv`, so
`shaders/demo_000_viking_room_shader.vert` is referenced as
`"demo_000_viking_room_shader.vert.spv"`.

`texture_samplers` lists the shader's samplers that sample the node's material's textures, at
most four: the first samples the texture in slot 0, the next slot 1, and so on. **Every sampler
of the shader must be listed**, except the `shadow_map_sampler`; a shader with no other samplers
leaves the field out. A `samplerCube` takes a [cube map](#cube-maps), a `sampler2D` any other atlas.
Each entry is either the sampler's name, or an object that also names the
four `float` uniforms that get the edges of that slot's texture (see [Textures](#textures)):

| Field     | Type   | Required | Description                               |
| --------- | ------ | -------- | ----------------------------------------- |
| `sampler` | string | yes      | Name of the sampler                       |
| `umin`    | string | yes      | Uniform that receives the texture's left edge   |
| `umax`    | string | yes      | Uniform that receives the texture's right edge  |
| `vmin`    | string | yes      | Uniform that receives the texture's top edge    |
| `vmax`    | string | yes      | Uniform that receives the texture's bottom edge |

```json
"texture_samplers": [
  { "sampler": "atlas", "umin": "umin", "umax": "umax", "vmin": "vmin", "vmax": "vmax" },
  "normalMap"
]
```

The three matrix uniforms and the texture edges are filled by the engine for every node drawn.
When given, each name must exist in the shader, in a uniform block or in push constants: the
matrices as `mat4`, the edges as `float`. Leave a field out if the shader doesn't use that value.

Other uniforms (in blocks and push constants) take their values from materials and nodes, matched
by the GLSL member name.

### Instanced shaders

A shader can let the engine draw many nodes with one draw call. Nodes are drawn together when
they use the same shader, material and mesh and differ only in values the shader reads per
instance (nodes with different materials are drawn together too when their materials differ
only in such values and have the same textures). Nothing in the scene file changes: the shader
declares those values, and the engine finds them in its SPIR-V.

The per-instance values are an array of structs in a `readonly` storage buffer, indexed with
`gl_InstanceIndex`:

```glsl
// Per-node values, one entry per node drawn; the engine fills them by name.
struct Instance {
    mat4 model;     // the shader's model_uniform
    vec4 tint;      // any uniform of the node, as in a uniform block
};
layout(std430, binding = 3) readonly buffer Instances {
    Instance instances[];
};

layout(location = 0) flat out vec4 fragTint;

void main() {
    Instance inst = instances[gl_InstanceIndex];
    gl_Position = camera.proj * camera.view * inst.model * vec4(inPosition, 1.0);
    fragTint = inst.tint;   // values the fragment stage needs go out as `flat` varyings
}
```

- **The block.** One storage buffer whose only member is an array without a size, of a struct
  whose members have the types of [Uniforms](#uniforms) (`std430` layout). It may be declared
  in both stages, the same in each. Other storage buffers, and one without `readonly`, are
  refused.
- **The members** are filled like uniform block members: the engine's values under the names
  given above (`model_uniform`, texture edges, ...), then the node's uniforms. Names are shared
  with the rest of the shader, so a name is either in the struct or in a block, not both.
- **What goes in the struct**: whatever differs between nodes drawn with the same mesh and
  material, at least the model matrix. Values outside the struct (uniform blocks, push
  constants) are the same for the whole draw: nodes for which they differ are drawn apart,
  and the engine logs once, at `info`, which value kept them apart.
- **Several in one draw**: up to 1024 nodes; more are drawn in further calls. Transparent nodes
  are drawn together only when they come one after the other in back-to-front order.
- **Shaders without the block** draw one node per call, as before. When such a shader draws one
  mesh with one material 32 times or more in a frame, the engine logs a hint once, naming the
  shader.
- **Shadows** need nothing from the shader: the shadow pass draws casters with the same mesh
  together for every shader.

Demo 27 of the test app (`demo_027_instancing_shader.vert`) is the shortest example; the city's
shaders (`demo_015_city_shader.vert`, used by demos 15 and 26) and the test app HUD's
(`testapp_hud_text_shader.vert`) are larger ones.

`FeatherApp::instancing` turns it off at run time (one call per node, the same picture), to
compare. The HUD of the test app shows the draw calls next to the nodes drawn.

## Materials

| Field      | Type   | Required | Description                         |
| ---------- | ------ | -------- | ----------------------------------- |
| `name`     | string | yes      | Unique among materials              |
| `shader`   | string | yes      | Name of a shader                    |
| `texture`  | object | no       | The texture in slot 0, see below    |
| `textures` | array  | no       | The textures of slots 0, 1, ... (at most four); `null` leaves a slot empty |
| `uniforms` | object | no       | Uniform values, see [Uniforms](#uniforms) |

A material has four texture slots; its shader's `texture_samplers` sample them in order. Give
either `texture` (slot 0 only) or `textures`, not both. Each texture names an atlas and,
optionally, a texture from the atlas's metadata:

| Field   | Type   | Required | Description                                              |
| ------- | ------ | -------- | -------------------------------------------------------- |
| `atlas` | string | yes      | Name of an atlas                                         |
| `name`  | string | no       | Texture name from the atlas's metadata; without it, the whole atlas |

```json
{ "name": "Room", "shader": "Basic", "texture": { "atlas": "Room atlas" } },
{ "name": "Plate 1", "shader": "Waving", "texture": { "atlas": "Plates", "name": "plate_01" } },
{ "name": "Tennis ball", "shader": "Tennis ball",
  "textures": [{ "atlas": "Felt" }, { "atlas": "Felt normals" }] }
```

A texture sampler whose slot is empty draws magenta, and a warning is logged.

## Nodes

`root` is a node; every node can have `children`.

| Field       | Type             | Required | Description                                    |
| ----------- | ---------------- | -------- | ---------------------------------------------- |
| `name`      | string           | no       | Used by `Scene::find_node` and in errors       |
| `mesh`      | string           | no       | Name of a mesh                                 |
| `material`  | string           | no       | Name of a material                             |
| `transform` | object           | no       | Position relative to the parent, see [Transforms](#transforms) |
| `visible`   | boolean          | no       | `false` hides the node and its descendants (default `true`) |
| `transparent` | boolean        | no       | `true` blends the node over what is behind it, using its shader's output alpha; drawn after opaque nodes, back to front (default `false`, not inherited) |
| `casts_shadow` | boolean       | no       | `true` makes the node's mesh cast a shadow when the scene has a `shadow_light` (default `false`, not inherited) |
| `sky`       | boolean          | no       | `true` draws the node around the eye and infinitely far away, after the opaque nodes, see [Sky](../README.md#sky) (default `false`, not inherited). Its transform is relative to the eye; it is never culled, casts no shadow and can't be hit by rays |
| `culled`    | boolean          | no       | `false` draws the node even when its mesh is outside the camera's (or the shadow light's) view; for shaders that move vertices beyond the mesh (default `true`, not inherited) |
| `pickable`  | boolean          | no       | `false` keeps rays from hitting the node's mesh, see [Picking](../README.md#picking) (default `true`, not inherited). A node with a `mesh` and no `material` isn't drawn, but can be hit |
| `clip`      | object           | no       | Draws the node and its descendants only inside a rectangle in the node's own X and Y: its corners `min` and `max`, each `[x, y]`, see [Clipping](../README.md#clipping), e.g. `{ "min": [0, -200], "max": [300, 0] }` |
| `uniforms`  | object           | no       | Uniform values, see [Uniforms](#uniforms)      |
| `children`  | array of nodes   | no       | Child nodes                                    |

- A node is drawn when it is visible, its ancestors are visible, and it has both a mesh and a
  material.
- Nodes without a mesh are useful for grouping: their transform and uniforms apply to their
  children.
- Node names don't have to be unique. `Scene::find_node` returns the first node with the name,
  so give unique names to the nodes the application looks up.

## Uniforms

`uniforms` is an object that maps uniform names to values. Each value is an object with one
field, named after the GLSL type:

| Key       | JSON value                    | GLSL type   |
| --------- | ----------------------------- | ----------- |
| `float`   | number                        | `float`     |
| `int`     | integer                       | `int`       |
| `uint`    | non-negative integer          | `uint`      |
| `bool`    | `true` / `false`              | `bool`      |
| `vec2`    | array of 2 numbers            | `vec2`      |
| `vec3`    | array of 3 numbers            | `vec3`      |
| `vec4`    | array of 4 numbers            | `vec4`      |
| `ivec2`, `ivec3`, `ivec4` | array of 2, 3, 4 integers | `ivec2`, `ivec3`, `ivec4` |
| `uvec2`, `uvec3`, `uvec4` | array of 2, 3, 4 non-negative integers | `uvec2`, `uvec3`, `uvec4` |
| `mat2`    | array of 4 numbers, column-major  | `mat2`  |
| `mat3`    | array of 9 numbers, column-major  | `mat3`  |
| `mat4`    | array of 16 numbers, column-major | `mat4`  |

Example:

```json
"uniforms": {
  "tint":       { "vec4": [1.0, 0.8, 0.8, 1.0] },
  "shininess":  { "float": 32 },
  "lit":        { "bool": true }
}
```

Column-major means the numbers are listed column by column. A translation by (5, 6, 7) is:

```json
{ "mat4": [1, 0, 0, 0,  0, 1, 0, 0,  0, 0, 1, 0,  5, 6, 7, 1] }
```

### Which value a node's shader gets

Each node's uniforms are combined in three layers. A later layer overrides an earlier one with
the same name:

1. the uniforms of the node's material;
2. the uniforms inherited from its ancestor nodes (their own uniforms, not their materials');
3. the node's own uniforms.

The engine then adds the model, view and projection matrices and the edges of the material's
textures under the shader's names. Those always win over values from the file.

The file isn't checked against the shaders. Problems that depend on the shader are logged once
as warnings while drawing, not reported when loading:
- a shader uniform that has no value;
- a value whose type doesn't match the shader;
- a value the shader doesn't use.

## Transforms

A transform positions a node relative to its parent. It is either a matrix:

| Field    | Type                | Description                     |
| -------- | ------------------- | ------------------------------- |
| `matrix` | array of 16 numbers | Column-major 4×4 matrix         |

or any combination of:

| Field         | Type                         | Default     | Description                        |
| ------------- | ---------------------------- | ----------- | ---------------------------------- |
| `translation` | array of 3 numbers           | `[0, 0, 0]` | Offset                             |
| `rotation`    | array of 3 numbers           | `[0, 0, 0]` | Degrees around X, then Y, then Z   |
| `scale`       | number or array of 3 numbers | `1`         | Uniform or per-axis scale          |

These are applied scale first, then rotation, then translation, i.e. `T × Rz × Ry × Rx × S`.
`matrix` can't be combined with the other fields. Without `transform`, a node has the identity
transform.

```json
"transform": { "translation": [0, -1.2, 0.3], "rotation": [0, 0, 45], "scale": 0.5 }
```

The engine uses a right-handed coordinate system. The viking room's camera has Z pointing up.

## Errors

Loading fails, and nothing of the scene is kept, when:
- the JSON is invalid, or a field is unknown or has the wrong type;
- two items in the same list have the same name;
- an atlas hasn't exactly one of `bitmap`, `scene_texture` and `cube_map`, a scene texture has a
  size of 0, `metadata` or a `color_space`, or a cube map has `metadata`, lacks a face, or its
  images aren't square and of one size;
- a name refers to an object that doesn't exist (e.g. `"mesh": "Rom"`), or a material names a
  texture its atlas's metadata doesn't have, or has both `texture` and `textures`, or more
  than four textures;
- a file is missing or invalid (not a PNG or JPEG, `.atlas`, OBJ or SPIR-V), or a metadata rectangle is
  outside its atlas;
- a shader uses resources the engine doesn't support, or its matrix or texture edge uniform
  names are wrong, or it has a sampler that is neither in `texture_samplers` nor the
  `shadow_map_sampler`, or more than four texture samplers;
- a transform has both `matrix` and translation/rotation/scale;
- a camera has both or neither of `perspective` and `orthographic`, or invalid settings (see
  [Cameras](#cameras)), or `active_camera` names no camera.

The message lists where the problem is, from the outside in:

```
Cannot load scene demo_000_viking_room_scene.json: node `Scene root`: node `Room`: unknown mesh `Rom`
```

## Shadows

`shadow_light` is a directional light, like the sun, casting the scene's shadows:

```json
"shadow_light": { "direction": [-1, 0.6, -1.2], "center": [0, 0, 1], "radius": 10.5, "map_size": 2048 }
```

| Field       | Type      | Required | Description                                          |
| ----------- | --------- | -------- | ---------------------------------------------------- |
| `direction` | [x, y, z] | yes      | The direction the light's rays go (need not be normalized) |
| `center`    | [x, y, z] | no       | The middle of the area that gets shadows (default `[0, 0, 0]`) |
| `radius`    | number    | yes      | The area's radius: shadows are cast within it (above 0) |
| `map_size`  | integer   | no       | Width and height of the shadow map in pixels (default 2048) |

Before each frame, the engine draws the nodes with `"casts_shadow": true` from the light into a
shadow map. Shaders receive shadows by naming a `shadow_matrix_uniform` (a `mat4`, the light's
view-projection matrix) and a `shadow_map_sampler`, and comparing depths (see the README's
[Shadows](../README.md#shadows)). A smaller radius gives sharper shadows in a smaller area.

## Cameras

A scene is drawn through its active camera. `cameras` lists the scene's cameras, which are added
in that order; the first one is the active camera, unless `active_camera` names another. A
scene without cameras isn't drawn until the application adds one (`Scene::add_camera`).
Applications find cameras with `Scene::find_camera`, move them, and switch the active one with
`Scene::set_active_camera`.

```json
"cameras": [
  { "name": "Street", "perspective": { "fov": 60 },
    "eye": [0, -75, 4.5], "target": [18, -75, 3.3], "up": [0, 0, 1], "near": 0.2, "far": 520 },
  { "name": "Overlay", "orthographic": { "origin": "top_left", "height": 768 } }
],
"active_camera": "Street"
```

| Field          | Type      | Required | Description                                            |
| -------------- | --------- | -------- | ------------------------------------------------------ |
| `name`         | string    | no       | Used by `Scene::find_camera`, `active_camera` and in errors |
| `perspective`  | object    | one of   | A perspective projection, see below                    |
| `orthographic` | object    | one of   | A flat projection, for 2D scenes, see below            |
| `eye`          | [x, y, z] | no       | Where the camera is                                    |
| `target`       | [x, y, z] | no       | The point it looks at (not `eye`)                      |
| `up`           | [x, y, z] | no       | Which way is up on the screen (not zero)               |
| `near`, `far`  | number    | no       | The visible depth range along the view direction (`near` below `far`) |

`perspective`:

| Field | Type   | Default | Description                                   |
| ----- | ------ | ------- | --------------------------------------------- |
| `fov` | number | `45`    | Vertical field of view in degrees, 0 to 180   |

Defaults: `eye` `[2, 2, 2]`, `target` `[0, 0, 0]`, `up` `[0, 1, 0]`, `near` `0.1`, `far` `10`.
`near` must be above 0.

`orthographic`:

| Field    | Type   | Default    | Description                                            |
| -------- | ------ | ---------- | ------------------------------------------------------ |
| `origin` | string | `"center"` | Where (0, 0) is on the screen: `"top_left"`, `"center"` or `"bottom_left"` |
| `height` | number | none       | The screen's height in scene units, above 0; the width follows the window's aspect ratio. Without it, one unit per pixel |

Defaults: `eye` `[0, 0, 0]`, `target` `[0, 0, -1]` and `up` `[0, 1, 0]`, so it shows the XY
plane with Y up; `near` `-1000` and `far` `1000`, so objects between z = -1000 and z = 1000 are
visible, the nearer ones (greater z) over the farther ones. With `"origin": "top_left"` and
`"height": 768`, the screen spans x `0..width` and y `-768..0`.

## Mirrors

A mirror joins a node, its glass, with a [scene texture](#scene-textures). While the glass is in
view, the engine draws the scene into the texture as the glass reflects it (see the README's
[Mirrors](../README.md#mirrors)); nothing is needed from the application. Mirrors show each other.

```json
"mirrors": [{ "node": "Glass", "atlas": "Reflection" }]
```

| Field   | Type   | Required | Description                                                    |
| ------- | ------ | -------- | -------------------------------------------------------------- |
| `node`  | string | yes      | Name of the glass's node; no other node may have it            |
| `atlas` | string | yes      | Name of a scene texture; each mirror needs its own             |

The node's mesh must be a flat rectangle in its own XY plane facing +Z, like a
[`plane`](#planes), and its transform must not shear it. Its material shows the texture, with a
shader that samples it at `(1 - u, v)`. Demo 28 of the test app
([`demo_028_mirror_scene.json`](../apps/testapp/resources/demo_028_mirror_scene.json)) has two.

## Not in the format yet

- **Moving lights:** `shadow_light` is fixed; applications move it with `Scene::set_shadow_light`.
- **Other mesh sources:** only OBJ files, cuboids, planes, spheres and ribbons; other generated
  meshes must be created in code.
- **Which scene draws into a scene texture:** set by the application
  (`FeatherApp::get_texture_scene`), as scenes don't know each other.
- **More than one root node.**
