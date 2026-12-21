# Instancing: plan

Item 1 of [engine-performance-improvements.md](engine-performance-improvements.md): draw repeated
meshes (the city's people, cars, benches, lamps) with one instanced draw per group instead of one
draw per node. The goal is fewer draw calls, less uniform packing and fewer descriptor and push
constant updates per frame, in the main pass and in the shadow pass.

## What there is today

**C++ feather** (`guitarprompter/contrib/feather`) has no instancing: `Mesh::render` issues one
`glDrawElements` per node (`feather-Mesh.cpp:57`, `:108`). The only related tool is
`MeshMerger` (`feather-MeshMerger.h`): it merges two meshes into one, for static geometry.
GuitarPrompter doesn't draw repeated meshes. There is nothing to port; the design below is new.

**feather.rs** draws every visible node on its own (`collect_scene_draws`, `app.rs`):

- `Scene::draw_items` gives one `DrawItem` per visible node, culled per node; `sort_for_rendering`
  groups opaque items by (shader, material, mesh buffer) and puts transparent ones back to front.
- For each item, the engine:
  - resolves the pipeline and the textures;
  - builds `engine_uniforms` (model, view, projection, shadow matrix, texture rectangles);
  - packs every uniform block of the shader into the frame's arena (`pack_draw`), even blocks
    whose values are the same for every node (the camera);
  - fills the push constants;
  - pushes a `GpuDraw`.
- `record_draws` then:
  - binds the descriptor sets for every draw (its dynamic offsets differ);
  - pushes constants;
  - issues `cmd_draw_indexed` with an instance count of 1.
- The shadow pass (`shadowpass.rs`) draws every caster with the engine's `shadow.vert`. Each
  caster gets two matrices in push constants and its own `cmd_draw_indexed`.
- Demo 15's static meshes are already merged per block, so instancing is about the repeated,
  moving or scattered objects.
- The city shaders read the model matrix from push constants (`Object { mat4 model; }`). They read
  the per-node values from the `Lighting` uniform block: `tint`, `emissive`, `reflectivity`,
  `transparency`, rooms' `skyColor`/`groundColor`, and the billboards' `slide`, `next`, `blend`
  and `brightness`. That block also holds the scene-wide values (the sun, the fog).

### How much there is to group (demo 26, measured 2026-12-21)

The numbers come from a temporary counter in `collect_scene_draws`: main-pass items grouped by
(shader, transparency, material, mesh buffer, index range). It was a Windows release build during
benchmark runs, and the counter was removed afterwards.

| Level | Camera | draws | groups | groups if node uniforms must match |
| ----- | ------ | ----- | ------ | ---------------------------------- |
| Medium | Street | 600–810 | 69–78 | 180–230 |
| Medium | Above | 1,621 | 77 | 272 |
| Heavy | Street | 4,947 | 93 | 349 |
| Heavy | Crossroads | about 1,100 | 72 | about 218 |

The largest groups at Heavy:

| Mesh | Draws | Note |
| ---- | ----- | ---- |
| Person's thigh, shin, foot, upper arm, forearm | 572 each | two per person |
| Torso | 286 | |
| Seated passenger | 237 | |
| Seated driver | 159 | |
| Bench seat, bench base | 120 | |
| Lamp | 84 | |
| Billboard parts | 70 | |
| Bin | 68 | |
| Each hatchback part | 42 | |

About a quarter of the nodes carry uniforms of their own (1,343 of 4,947 at Heavy), mostly
shirt and upholstery tints and glass values. Those values must become per-instance data, or the
groups split (the last column).

The shadow pass has the same pattern: up to 1,591 shadow draws per frame at Medium (Above).

## Proposal

### Shaders opt in with an instance buffer

A shader that can be instanced declares its per-instance values as an array of structs in a
read-only storage buffer and indexes it with `gl_InstanceIndex`:

```glsl
struct Instance {
    mat4 model;      // the engine's model matrix (the shader's model_uniform name)
    vec4 tint;       // node uniforms, by member name
    float reflectivity;
    float transparency;
};
layout(std430, binding = 5) readonly buffer Instances {
    Instance instances[];
};

void main() {
    Instance inst = instances[gl_InstanceIndex];
    vec4 world = inst.model * vec4(inPosition, 1.0);
    // ...values the fragment shader needs go out as `flat` varyings
}
```

- **Reflection.** `ShaderLayout` gets `instance_block: Option<InstanceBlock>` (set, binding,
  stages, array stride, members with std430 offsets). It covers one storage buffer whose only
  member is a runtime array of a struct of the types `UniformType` already knows. Any other
  storage buffer is still refused.
- **Filling an instance.** Members are filled like uniform block members today (`fill_members`):
  - the engine's names first (the model matrix, and the texture rectangles if a shader wants
    them per instance);
  - then the node's dynamic uniforms.
- **Per group, not per node.** Everything outside the instance struct (uniform blocks and push
  constants) is packed once per group, from the group's first node.
- **Old path kept.** Shaders without an instance block are drawn as today, one draw per node.
  Nothing changes for demos that don't opt in.

### Grouping

- **Draw items stay per node.** Culling and the node walk don't change, so instancing reduces the
  work after `draw_items`, not before it.
- **Consecutive runs.** After sorting, consecutive opaque items with the same (pipeline,
  material, mesh buffer, first index, index count) form a group. The sort already puts them next
  to each other once its key includes the index range.
- **When a group splits.** A group also splits where a node's value differs from the group's
  for a uniform the shader reads *outside* the instance struct. For each shader, the engine
  keeps the list of node-supplied names its blocks and push constants read, and compares only
  those.
  - For the city shaders after they are converted, that list is empty or nearly so, so groups
    don't split.
- **Transparent items.** These are drawn back to front. Only runs of consecutive items with the
  same key become groups; the order is never changed for them.
- **One `GpuDraw` per group.** It gets `instance_count` and an instance buffer offset.
  `record_draws` passes `instance_count` to `cmd_draw_indexed`, with `first_instance` 0.

### GPU data

- **Instance buffer.** One storage buffer per swapchain image, grown like the uniform buffer.
  `FrameUniformBuffer` gains a usage flag, or a sibling type is added.
  - Each group's instances are written to it at an offset aligned to
    `minStorageBufferOffsetAlignment`.
  - The descriptor is `STORAGE_BUFFER_DYNAMIC`, so the descriptor sets are still cached per
    (image, textures) and the group's offset is a dynamic offset.
- **Dynamic offsets.** Vulkan takes dynamic offsets in (set, binding) order across *all*
  dynamic descriptors. Today they follow `uniform_blocks` order, which matches only because
  every dynamic descriptor is a uniform block. The packed offsets must be put in binding order
  once storage buffers join.
- **Pools.** Descriptor pool sizes and `write_descriptor_sets` gain the storage buffer type.
- **Limits.** A group is capped by `maxStorageBufferRange` (at least 2^27 bytes, about 1.3 million
  instances of 96 bytes), so no practical limit.

### Shadow pass

- **Batched by mesh, whatever the material.** The shadow pass uses the engine's own shader, so
  casters group by mesh range alone, across materials and shaders.
- **New shader.** `shadow_instanced.vert` reads the model matrices from a storage buffer (the
  light's matrix stays a push constant). Each group is one draw.
- **Instanced shadows don't depend on the material's shader.** Casters are grouped whether or
  not their material's shader has an instance block: the shadow pass never used the material's
  vertex shader anyway.

### Statistics and the benchmark

- **Counters.**
  - `SceneStats::draws` keeps counting nodes drawn.
  - New `draw_calls` and `shadow_draw_calls` count the calls actually issued.
- **HUD and demo 26.** The HUD shows both. Demo 26's report adds them per camera, and
  `tools/perf_note.py` shows them.
- **Switch.** A switch turns instancing off (an engine setting, toggled by a key and the menu in
  demo 26), so one build can compare both. This was planned in
  [city-benchmark-plan.md](city-benchmark-plan.md).

### Demos

- **City shaders.**
  - Convert `demo_015_city_shader.vert/.frag` (demo 15 and demo 26's `Lit` shader), demo 26's
    window and billboard fragment shaders, and their scene files.
  - The model matrix moves into the instance struct.
  - The per-node `Lighting` members (`tint`, `emissive`, `reflectivity`, `transparency`, rooms'
    sky and ground colours, the billboards' slide values) move into the instance struct.
  - The scene-wide ones (the sun, sky, fog) stay in the uniform block.
- **Other demos** keep their shaders: they test the old path.

## Steps

1. **Profile first.** Split demo 26's collect time at Heavy into draw items, sorting, packing
   and the rest, with temporary timers. This tells how much instancing can save on the CPU,
   next to the GPU-side gain of fewer calls.
2. **Reflection.** `InstanceBlock` in `ShaderLayout`, with tests for std430 offsets and stride,
   and for refusing other storage buffers.
3. **Pipeline and frame buffers.**
   - The `STORAGE_BUFFER_DYNAMIC` descriptor.
   - Dynamic offsets in binding order, with a test.
   - The per-image instance buffer.
4. **Grouping in `collect_scene_draws`.**
   - The sort key gets the index range.
   - Groups split on differing non-instance node uniforms.
   - Instance packing; `GpuDraw::instance_count`.
   - Tests on `DrawItem` lists, for grouping and splitting.
5. **Shadow pass.** The instanced shadow shader and grouping of casters by mesh range.
6. **Statistics.** Draw call counters, the HUD, demo 26's report and `perf_note.py`, and the
   instancing switch.
7. **Demo shaders.** Convert the city shaders and scene files, then check demos 15 and 26 by eye
   on Windows and Android (people's shirts, glass, billboards, rooms, shadows) with validation
   layers on.
8. **Measure.**
   - Demo 26 at every level on Windows and the Galaxy S25, instancing on and off.
   - A perf note in `doc/perf/`.
   - Update the engine-performance item and the docs: `doc/scene-format.md` and the tutorial,
     on how a shader declares instance data.

Each step is its own commit; steps 2–6 leave everything drawn as before, because no shader has
an instance block until step 7.

## Open questions (my proposed answer in bold)

1. **Per-instance data source**: a storage buffer indexed by `gl_InstanceIndex`, or an instance
   vertex buffer (`input_rate INSTANCE`, attributes per member)? **Storage buffer**:
   - members keep their names and types, like uniform blocks, and reflection finds them;
   - no vertex attribute limit (a `mat4` takes 4 of the 16 guaranteed);
   - one more descriptor rather than a second vertex binding per pipeline;
   - reading a storage buffer in the vertex stage needs no extra feature in Vulkan 1.0.
2. **Who decides what is per instance**: the shader, by putting the member in the instance
   struct, or the scene file, by naming instance uniforms? **The shader**: one place, checked by
   reflection; the scene file needs nothing new.
3. **Groups with differing non-instance values**: split them (correct, but more draws), or warn
   and take the first node's value? **Split**, and report the shader and uniform once, like
   uniform issues, so the shader can move the value into the instance struct.
4. **Transparent nodes**: instance only consecutive runs, or none? **Consecutive runs only**:
   the back-to-front order stays exact, and glass of parked cars often comes in runs.
5. **Instancing switch**: an engine setting toggled at run time (a key in demo 26), or a build
   feature? **Run-time setting**, so a benchmark compares both in one build.
6. **Node picking**: none exists today, so instancing doesn't need to keep any per-draw
   identity. **Nothing to do.**

## Status

Plan only; nothing implemented.
