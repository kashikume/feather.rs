# Instancing and shared uniform data: plan

> Archived on 2026-12-31: done. What it left open (its engine benchmark, transparent nodes) is in
> [../todo/engine-performance-improvements.md](../todo/engine-performance-improvements.md).

Item 1 of [engine-performance-improvements.md](../todo/engine-performance-improvements.md), done: now
item 8 of [done-engine-performance-improvements.md](done-engine-performance-improvements.md). The aim is an
engine that draws many nodes cheaply in any application, and stays easy to use:

- every application should gain without changing anything, wherever that is possible;
- where the shader has to take part, writing it should take one documented pattern, with no new
  API and nothing new in the scene format;
- a scene with nothing to group must not get slower.

Demo 26 serves as one measurement among others, not as the goal.

## What there is today

**C++ feather** (`guitarprompter/contrib/feather`) has no instancing: `Mesh::render` issues one
`glDrawElements` per node (`feather-Mesh.cpp:57`, `:108`). The only related tool is
`MeshMerger` (`feather-MeshMerger.h`): it merges two meshes into one, for static geometry.
GuitarPrompter doesn't draw repeated meshes. There is nothing to port; the design below is new.

**feather.rs** draws every visible node on its own (`collect_scene_draws`, `app.rs`):

- `Scene::draw_items` gives one `DrawItem` per visible node, culled per node; `sort_for_rendering`
  groups opaque items by (shader, material, mesh buffer) and puts transparent ones back to front.
- For each item, `pack_draw` writes *every* uniform block of the shader into the frame's arena
  (`uniformdata.rs`), followed by the push constants. A block's members come from:
  - the engine (`engine_uniforms`): the model matrix (per node); view, projection and shadow
    matrix (per frame); the texture rectangles (per material);
  - the node's dynamic uniforms: the material's uniforms, overridden by those inherited from
    ancestors, overridden by the node's own.
  So a block that reads only per-frame and material values (a camera block, a lighting block) is
  packed again, with the same bytes, for every node.
- `record_draws` binds the descriptor sets for every draw (its dynamic offsets differ), pushes
  constants and issues `cmd_draw_indexed` with an instance count of 1.
- The shadow pass (`shadowpass.rs`) draws every caster with the engine's own `shadow.vert`: two
  matrices in push constants and one `cmd_draw_indexed` per caster, whatever its material.
- Shaders choose freely where the model matrix goes (a push constant in most demos, or a member
  of a uniform block).

### How much repetition there is in a real scene (demo 26, 2026-12-21)

The numbers come from a temporary counter in `collect_scene_draws`: main-pass items grouped by
(shader, transparency, material, mesh buffer, index range). It was a Windows release build, and
the counter was removed afterwards.

| Level | Camera | draws | groups | groups if node uniforms must match |
| ----- | ------ | ----- | ------ | ---------------------------------- |
| Medium | Street | 600–810 | 69–78 | 180–230 |
| Heavy | Street | 4,947 | 93 | 349 |

- The largest groups are parts of people (572 of each limb mesh at Heavy), seated passengers,
  benches, lamps and car parts.
- About a quarter of the nodes carry uniforms of their own (tints, glass values).
- Shadow casters repeat the same way: up to 1,591 shadow draws per frame at Medium.

Any scene built from a library of props (a game level, a city, a crowd, a chart with many
identical markers) looks like this.

## Proposal

Three parts, from the most automatic to the one that needs the shader's help. Each is useful on
its own.

### A. Frame timing in `FrameStats` (diagnostics for every application)

- **What.** `FrameStats` gains the split of the collect time:
  - drawing items (walk and culling);
  - sorting;
  - packing uniforms;
  - recording the command buffer.
- **Who sees it.** The HUD and demo 26's reports show it; any application can log it.
- **Why first.** It tells where a frame goes before and after each change below, in any scene,
  not only in demo 26.

### B. Shared uniform blocks packed once (automatic)

- **When a block is shared.** A uniform block is shared by the draws of a frame when, for a
  draw:
  - it doesn't read the model matrix;
  - the node's own and inherited uniforms set none of the block's members.
  Its bytes then depend only on (shader, block, material) and the frame.
- **How.** The engine packs such a block once per frame and key, and gives every draw with that
  key the same offset.
  - For each shader, the names of each block (and whether it reads the model matrix) are
    worked out once, at reflection.
  - The test per draw only looks up the block's few names in the node's own and inherited
    uniforms. Both lists are empty for most nodes, so it costs next to nothing.
- **Who gains.** Every shader in every application, with no change: a camera block and a
  material-only lighting block are written once instead of once per node. Nodes with their own
  values for a block still get their own copy, as today.
- **A side gain.** Draws that share every block offset and have no push constants can skip
  rebinding descriptor sets in `record_draws`.

### C. Instancing (one documented pattern in the shader)

Vulkan can't change uniform values or push constants within one instanced draw, so per-node
values must come from somewhere the shader indexes by instance. The shader has to take part; the
engine keeps that to one pattern.

#### The shader's side

The shader declares its per-instance values as an array of structs in a read-only storage
buffer and indexes it with `gl_InstanceIndex`:

```glsl
// Per-node values, one entry per drawn node (feather fills it).
struct Instance {
    mat4 model;          // the shader's model uniform name
    vec3 tint;           // any node uniform, by name
    float transparency;
};
layout(std430, binding = 5) readonly buffer Instances {
    Instance instances[];
};

void main() {
    Instance inst = instances[gl_InstanceIndex];
    vec4 world = inst.model * vec4(inPosition, 1.0);
    // values the fragment shader needs go out as `flat` varyings
}
```

- **Nothing to register.** Reflection finds the block: one storage buffer whose only member is
  a runtime array of a struct with members of the types `UniformType` knows. There is nothing to
  name in Rust or the scene file.
- **The same names.** Members are filled by name, the same way as uniform block members: first
  the engine's names (model matrix, texture rectangles), then the node's dynamic uniforms.
  Missing or mistyped members are reported once, like uniform issues today.
- **Per group, not per node.** Uniform blocks and push constants outside the struct are filled
  once per group, using part B.
- **Shaders without the block** are drawn one node at a time, as today. Existing applications
  keep working unchanged.

#### Grouping

- **Draw items stay per node.** Culling and the node walk don't change.
- **Runs of sorted items.** After sorting (its key gains the index range), consecutive opaque
  items with the same (pipeline, material, mesh buffer, first index, index count) form a group.
- **When a group splits.** A group also splits where a node's own or inherited uniforms give a
  different value to a member read *outside* the instance struct, so the image is always what
  it would be without instancing. The first such split per shader is logged once, naming the
  uniform, because moving it into the instance struct would remove the split.
- **Transparent items** group only in runs of consecutive equal items, so the back-to-front order
  is never changed.
- **One `GpuDraw` per group**, with `instance_count` and the instance data's offset;
  `record_draws` passes `instance_count` to `cmd_draw_indexed`.

#### GPU data

- **Instance buffer.** One storage buffer per swapchain image, grown like the uniform buffer.
  Each group's instances start at an offset aligned to `minStorageBufferOffsetAlignment`.
- **Descriptor.** The descriptor is `STORAGE_BUFFER_DYNAMIC`, so descriptor sets stay cached per
  (image, textures); the group's offset is a dynamic offset.
- **Dynamic offsets.** Vulkan takes dynamic offsets in (set, binding) order across all dynamic
  descriptors. Today they follow `uniform_blocks` order, which is right only while every dynamic
  descriptor is a uniform block. They must be put in binding order.
- **Pools and writes.** Descriptor pool sizes and `write_descriptor_sets` gain the storage
  buffer type.
- **Size.** `maxStorageBufferRange` is at least 2^27 bytes, so a group has no practical limit.

#### Shadow pass (automatic)

- **New shader.** The engine's shadow shader gets an instanced variant: the light's matrix stays a
  push constant, and the casters' model matrices go into the instance buffer.
- **Grouping.** Casters group by mesh range alone, whatever their material, because the shadow
  pass never used the material's shader.
- **Who gains.** Every application with shadows gains without any change.

#### Making it easy to use

- **Documentation.**
  - The pattern above goes into the tutorial and into the shader section of
    `doc/scene-format.md`.
  - It covers which values belong in the struct (anything that differs between nodes drawn
    with the same mesh and material) and passing them to the fragment shader as `flat`
    varyings.
- **A hint.** When a shader without an instance block draws the same mesh and material many
  times in one frame (say 32 or more), the engine logs a hint once per shader, naming the shader
  and the count.
- **A switch.** A run-time engine setting turns instancing off. It is meant for checking that
  an image doesn't change, and for comparing timings in one build. Demo 26 binds it to a key.

### Statistics

- `SceneStats::draws` keeps counting the nodes drawn.
- New `draw_calls` and `shadow_draw_calls` count the calls actually issued, alongside the timing
  split of part A.
- The HUD, demo 26's reports and `tools/perf_note.py` show them.

## How it is checked

- **Unit tests on engine data, without a GPU:**
  - shared-block detection;
  - grouping and splitting of `DrawItem` lists;
  - instance packing;
  - std430 reflection;
  - dynamic offsets in binding order.
- **An engine benchmark** (a test-app demo or an `#[ignore]` test), with three scene shapes:
  - N copies of one mesh;
  - N different meshes;
  - a mix.
  It is run with instancing on and off. The case with nothing to group must not get slower.
- **The same image.** Instancing on and off must give the same picture, checked by eye in the
  demos with validation layers on.
- **Demo 26** at every level on Windows and the Galaxy S25, with a note in `doc/perf/`.

## Steps

Each step is its own commit, with tests:

1. **Timing split** in `FrameStats` (part A), shown in the HUD and the reports.
2. **Shared uniform blocks** (part B). Measured on the engine benchmark and demo 26.
3. **Reflection of instance blocks** and the `STORAGE_BUFFER_DYNAMIC` descriptor, with dynamic
   offsets in binding order and the per-image instance buffer. No visible change.
4. **Grouping and instanced draws** in the main pass, with draw call counters and the switch.
   No visible change yet: no shader has an instance block.
5. **Instanced shadow pass**: every application with shadows gains here.
6. **Documentation and the hint**: the tutorial, `scene-format.md`, and the log hint.
7. **Examples**, which also serve as the check:
   - a small new demo drawing many copies of a mesh with per-instance colours, the shortest
     example of the pattern;
   - the city shaders (demos 15 and 26) converted, as the large example: people's shirts, glass,
     billboards and rooms keep their looks.
   Other demos keep their shaders, so they test the old path.
8. **Measure** with the engine benchmark and demo 26, on Windows and Android. Write a perf note
   and update the engine-performance item.

## Open questions (my proposed answer in bold)

1. **Source of the per-instance data**: a storage buffer indexed by `gl_InstanceIndex`, or an
   instance vertex buffer (`input_rate INSTANCE`, attributes per member)? **Storage buffer**:
   - members keep names and types like uniform blocks, so reflection and the fill-by-name code
     are the same;
   - no vertex attribute limit (a `mat4` takes 4 of the 16 guaranteed);
   - reading a storage buffer in the vertex stage needs no optional feature in Vulkan 1.0.
2. **Who decides what is per instance**: the shader (by putting the member in the struct), or
   the application (an API or scene-file list)? **The shader**: one place, checked by
   reflection, nothing new to learn in the API or the scene format.
3. **Differing values outside the struct**: split the group (always correct), or take the first
   node's value? **Split, and log it once** with the uniform's name.
4. **Shared blocks (part B) as their own item** in engine-performance-improvements.md, done
   before instancing? **Yes**: it helps every application with no shader change, and instancing
   builds on it for its per-group blocks.
5. **Order against items 2 and 3** (pipelines kept across resizes, a pipeline cache), which also
   help every application with no change and are smaller? **Do 2 and 3 before step 3 of this
   plan.** Steps 1 and 2 here can go first, since they tell what else is worth doing.

## Status

- **Step 1 done** (2026-12-21).
  - `FrameStats::timings` (`FrameTimings`) splits each frame into update, prepare, sync, wait,
    draw items, sort, pack, upload, record, and the previous frame's present.
  - The HUD shows it in two lines; the engine's debug log line has it; demo 26's reports have it
    per camera (`cpu_ms`); `tools/perf_note.py` adds a table.
  - First reading, demo 26 at Medium on Windows (release, all cameras, ms per frame):
    - pack 3.1, prepare 2.2, wait 2.2, sync 1.8, record 0.6, update 0.4, draw items 0.3,
      present 0.2, sort 0.1, upload 0.04;
    - together 11.0 of an 11.1 ms frame.
    - Walking and culling the nodes costs little. Packing the draws' uniforms
      (part B), `update_nodes` (`prepare`), and `sync` (the GPU state check plus the app's
      `on_render`, to be looked into) are where the CPU time goes.
- **Step 2 done** (2026-12-21).
  - `pack_draw` takes a `Sharing` (`uniformdata.rs`). A block reading no per-node engine value
    (the model matrix), none of whose members the node's own uniforms set, is packed once per
    scene and frame for each (shader, block, material) and, when it reads inherited values,
    each ancestor they come from (`Node::inherited_from`), and its offset is reused
    (`SharedBlocks`).
  - Values set on a common ancestor (scene-wide lighting on a root node, as the city demos do)
    therefore don't stop sharing; a first version keyed without the ancestor shared almost
    nothing in demo 26 for that reason.
  - `record_draws` binds descriptor sets only when the layout, the sets or the dynamic offsets
    change (`BindCounts::descriptor_set_calls`, `set_calls` in demo 26's reports).
  - Measured in [../perf/](../perf/).
- The other steps are not started.
- **Step 3 done** (2026-12-21).
  - Reflection (`shaderlayout.rs`): `ShaderLayout::instances` (`InstanceBlock`) is a `readonly`
    storage buffer whose only member is a runtime array of structs; its members are found by
    name like uniform block members (`UniformLocation::Instance`). Anything else in a storage
    buffer, or a writable one, is refused with a message.
  - Descriptor: `STORAGE_BUFFER_DYNAMIC`, in the set layouts, pool sizes and writes. Dynamic
    offsets are in (set, binding) order (`ShaderLayout::instance_offset_index`).
  - GPU data: the instance data goes into the frame's existing buffer, which is now both a
    uniform and a storage buffer, instead of a second buffer per image: one growth path, one
    id for the descriptor sets. Offsets are aligned to the larger of the two offset
    alignments. The descriptor covers `MAX_INSTANCES_PER_DRAW` (1024) instances from a draw's
    offset, and the arena keeps the buffer large enough for that (`required_size`).
  - Until step 4, `pack_draw` writes one instance per draw, so an instanced shader already
    draws correctly, one node per draw call. Checked by converting demo 16's shader for a
    run (model and colour per instance, the instance block between two uniform blocks): the
    same picture, no validation messages; demo 26 unchanged.
- **Step 4 done** (2026-12-21).
  - Grouping happens while the draws are packed (`collect_scene_draws`): a node of an instanced
    shader whose draw has the same scene, pipeline, textures, mesh range, push constants and
    uniform block offsets as the last draw becomes another instance of it
    (`GpuDraw::takes_instance_of`, `instance_count`, at most `MAX_INSTANCES_PER_DRAW`). Equal
    block offsets mean equal bytes, because shared blocks (step 2) are packed once; a block of
    the node's own makes it a draw of its own, so the picture is what it would be without
    instancing. The instances are gathered per group and copied into the arena when it
    closes (`InstanceGroup`, `pack_instance`).
  - Opaque items are sorted by mesh range too (`sort_for_rendering`), so nodes with the same
    mesh come together; transparent ones keep their back-to-front order and group only when
    consecutive.
  - The first split by a value outside the instance struct is logged once per shader at
    `info`, naming the uniform (the node's own first, then inherited ones) or the push
    constants.
  - `SceneStats::draw_calls` counts the calls issued (`draws` still counts the nodes). The
    HUD shows "N draws (K calls)" when they differ; demo 26's reports have `draw_calls` and
    `tools/perf_note.py` shows it.
  - The switch is `FeatherApp::instancing` (read every frame, on by default); the test app
    passes it to the demo (`Demo::instancing`), and demo 26 binds it to N.
  - Checked with demo 16's shader converted for a run: 12 nodes in 2 calls with each ball's
    model and colour per instance, the same picture, no validation messages; with the colour
    left in a uniform block the balls are drawn apart and the log names `color`. Demo 26 draws
    as before (no instanced shader yet).
- **Step 5 done** (2026-12-21).
  - `shaders/shadow.vert` takes the light's matrix as a push constant and the casters' model
    matrices from a dynamic storage buffer (`mat4 models[]`, indexed by `gl_InstanceIndex`)
    in the frame's buffer. `ShadowRenderer` has its set layout, a pool and one descriptor set
    per swapchain image, rewritten when the frame's buffer is replaced.
  - `shadow_draws` sorts a scene's casters by mesh range (the pass only writes depth, so the
    order doesn't matter) and draws each run as one call, up to `MAX_INSTANCES_PER_DRAW`;
    with `FeatherApp::instancing` off, one call a caster. Every application with shadows
    gains, with no change to its shaders.
  - `SceneStats::shadow_draw_calls` counts the calls; the HUD shows "N shadow (K calls)",
    demo 26's reports and `tools/perf_note.py` have it.
  - Checked in the debug build with validation on: demo 26 at Light draws its 883 casters in
    41 calls, demo 16 its 11 balls in 1; shadows as before, with instancing on and off.
  - Measured on Windows at every level ([2026-12-21_2000_2f9d277](../perf/2026-12-21_2000_2f9d277.md)),
    against shared uniform blocks: Light +1.6 %, Medium +10.5 %, Heavy +9.6 %, Extreme +0.8 %
    fps, with about 40 shadow calls a frame instead of one per caster. The first run
    ([2026-12-21_1945_f18f402](../perf/2026-12-21_1945_f18f402.md)) found Extreme 8 % slower:
    step 4 sorted every shader's nodes by mesh, which made packing visit nodes out of order.
    Since 2f9d277 only instanced shaders' nodes are sorted by mesh.
- **Step 6 done** (2026-12-21).
  - Documentation: the pattern and its rules in `doc/scene-format.md` ("Instanced shaders"),
    a section in the README ("Instancing", and the features list), a pointer in the
    tutorial's "Where to go from here".
  - The hint: every `INSTANCING_HINT_INTERVAL` (60) frames, `scene::repeated_draws` counts per
    shader without an instance block the most nodes drawn with one mesh and material; from
    `INSTANCING_HINT_COUNT` (32) the engine logs a hint once per shader at `info`. Counting
    only every 60th frame keeps its hash map out of most frames. Demo 26 at Medium names Lit
    (75), Panel (61), Text (286) and Billboard (38): the shaders step 7 converts.
- **Step 7 done** (2026-12-21).
  - Demo 27, "Instancing": 64 × 64 cubes with a colour each, rising and falling in a ripple;
    the model matrix and the colour in an instance block (`demo_027_instancing_shader.vert`).
    `N` or a click switches instancing. In the debug build: 3,596 cubes drawn in 4 calls (up
    to 1,024 a call), the same picture with instancing off, no validation messages.
  - The city's shaders converted: `Lit` and `Window` share `demo_015_city_shader.vert`, whose
    instance struct holds the model, `tint`, `reflectivity`, `emissive` and `transparency`
    (people's shirts, car paint, glass, traffic lights); `Billboard` has its own vertex
    shader with `slide`, `next`, `blend` and `brightness`. The sun, sky and fog stay in the
    `Lighting` blocks.
  - The test app HUD's shaders too: `Text` (colour and the character's rectangle of the font
    atlas) and `Panel` (colour) have vertex shaders of their own,
    `testapp_hud_text_shader.vert` and `testapp_hud_panel_shader.vert`; demo 21 uses them as
    well. The HUD draws about 230–330 nodes in 5–6 calls.
  - Found by the city: people's parts inherit their lighting through the person's root node
    (which sets the shirt's `tint`), so the shared-block key, which includes the ancestor the
    inherited values come from, gave every person a `Lighting` block of its own, and no two
    people were drawn together. HUD buttons with different materials had the same problem
    with the camera block. Blocks of instanced shaders that miss the key are now also looked
    up by their bytes (`SharedBlocks`), so equal blocks get one offset whatever the node's
    ancestors or material. Test for it.
  - Demo 26 at Medium in the debug build: 1,133 nodes in 128 calls, the overlay's 126 in 11,
    no splits logged and no hints. Other demos keep their shaders and test the old path.
  - Demo 26 at Extreme, release, Windows, against the run before this step (same nodes,
    18,716 a frame): draw calls 18,716 → 1,023, record 2.94 → 0.41 ms, but pack 25.97 →
    30.68 ms, so the frame rate is the same (11.67 → 11.64 fps). Packing now fills an
    instance struct per node, and for the city's people hashes their `Lighting` block; which
    of the two costs more is for step 8 to find, and to bring pack back down.
- **Step 8 done** (2026-12-21 on Windows, 2026-12-22 on Android).
  - Profiling the slower packing of step 7 found three costs per draw, fixed in 3d6f6b6:
    `UniformValue::write_bytes` allocated for every value it wrote; `unused_uniforms` and the
    shared-block key scanned the shader's members for every node uniform (now `NameSet` bit
    sets in `ShaderLayout`); the shared-block maps used SipHash (now `fasthash::FastMap`).
  - Demo 26 against 2f9d277 ([2026-12-21_2349_3d6f6b6](../perf/2026-12-21_2349_3d6f6b6.md)):
    Light +3.4 %, Medium +6.0 %, Heavy +14.8 %, Extreme +17.8 % fps; at Extreme 1,021 draw
    calls for 18,716 nodes, *pack* 25.97 → 19.50 ms, *record* 2.94 → 0.39 ms.
  - Android, Galaxy S25, against bdbc861 (before all of this plan and items 5–7, 9 and 10
    of done-engine-performance-improvements.md;
    [2026-12-22_0006_656c788](../perf/2026-12-22_0006_656c788.md)): Light +88 %, Medium
    +47 %, Heavy +120 %, Extreme +52 % fps; 1,341 draw calls for 25,043 nodes at Extreme.
  - Not done: the engine benchmark with three scene shapes (copies of one mesh, all different,
    a mix). Demo 27 covers the first; the fixes above made the case with nothing to group
    faster, not slower, since they apply to every draw.
  - Left for later: from above at Extreme, 270 pipeline binds a frame (glass and rooms
    interleaving shaders in back-to-front order) keep the calls at 2,437; *prepare* (30.5 ms)
    is now the largest part of the frame.
