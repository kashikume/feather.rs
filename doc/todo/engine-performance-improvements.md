# Engine performance improvements

Findings from a review of the engine (`crates/feather`) on 2026-11-12: each item says what to
check once it is done. Done items (MSAA store, cheaper MSAA, lazily allocated attachments,
frustum culling, uniform issues without strings, fewer descriptor set lookups, sort keys computed
once), with their measurements, are in
[../archive/done-engine-performance-improvements.md](../archive/done-engine-performance-improvements.md).
Demo 26 (the city benchmark) measures each change; its notes are in [../perf/](../perf/).

**Still to measure**: frustum culling on the Galaxy S25 (frame rate and GPU time in demos 14 and
15 before and after, no popping at the screen edges, shadows of buildings out of view), see
[../archive/done-frustum-culling-plan.md](../archive/done-frustum-culling-plan.md).

Items already planned in [text-performance-improvements.md](text-performance-improvements.md)
are not repeated (removing
mesh buffers without `device_wait_idle`, updating only changed nodes, fewer per-draw allocations
in `collect_draws`, sorting less, text-specific work).

Ordered by expected gain for the cost of the change. File references are relative to
`crates/feather/src/`.

## GPU

### 1. Instancing

**Problem**: repeated meshes (the city's cars, buildings, lamps) are separate draws, each with its
own uniform packing and descriptor binding.

**Proposal**: group draws with the same mesh, material and pipeline and issue one instanced draw,
with per-instance data (model matrix, a few uniforms) in a storage or vertex buffer. This changes
how shaders read their per-node values, so it needs a design of its own.

**Check**: draw count and collect time in demo 15.

**Plan**: [instancing-plan.md](instancing-plan.md). It also covers a frame timing split in
`FrameStats`, uniform blocks shared by draws packed once (automatic, for every shader), and an
instanced shadow pass (automatic). Instancing in the main pass needs one documented pattern in
the shader. For scale: demo 26 at Heavy draws 4,947 nodes in 93 groups of the same mesh and
material.

**Done** (2026-12-21, Android measured 2026-12-22): all eight steps of the plan. Shaders opt in with an instance
block (`doc/scene-format.md`, "Instanced shaders"); the shadow pass is instanced for every
shader; the engine logs a hint for shaders that would gain. Demo 26 against the instanced
shadow pass alone ([2026-12-21_2349_3d6f6b6](../perf/2026-12-21_2349_3d6f6b6.md)): Light
+3.4 %, Medium +6.0 %, Heavy +14.8 %, Extreme +17.8 % fps; at Extreme 1,021 draw calls for
18,716 nodes and *pack* 25.97 → 19.50 ms, after removing per-value allocations and linear name
lookups from uniform packing. On the Galaxy S25 against bdbc861, before items 1–6
([2026-12-22_0006_656c788](../perf/2026-12-22_0006_656c788.md)): Light +88 %, Medium +47 %,
Heavy +120 %, Extreme +52 % fps.

## Pipelines and swapchain

### 2. Keep pipelines across resizes

**Problem**: viewport and scissor are fixed in each pipeline (`pipeline.rs:487-503`), so
`destroy_swapchain` (`app.rs:789-792`) destroys every pipeline, and they are all recreated at the
next frame: every resize, rotation and Android resume rebuilds them.

**Proposal**: make viewport and scissor dynamic state (the shadow pass already does, see
`record_shadow_pass`) and set them when recording. Keep pipelines while the render pass is
compatible (same color and depth format and sample count); recreate them only when that changes.

**Check**: resizing the window and F9 (suspend/resume) don't log pipeline creation; no hitch after
a resize.

**Done** (2026-12-21): pipelines take viewport and scissor as dynamic state, set by `record_draws`
for its render area (the window, or a scene texture); the pipeline key no longer holds the size.
The window's render pass outlives the swapchain: `destroy_swapchain` keeps it and the pipelines,
and `create_swapchain_objects` replaces both only if the swapchain format changed. Checked in demo
26 (debug, validation on): 10 pipelines at start (logged at `debug`, "Pipeline created"), none
after two resizes and F9; the image is right at the new size, scene textures included.

### 3. A pipeline cache

**Problem**: pipelines are created without a cache (`PipelineCache::null()`, `pipeline.rs:567`),
so each first draw of a shader compiles it from scratch, at every start.

**Proposal**: one `vk::PipelineCache` for the device, loaded from a file at start and saved at
`destroy` (on Android, in the app's internal storage). The driver checks that the data matches
the device and ignores it otherwise.

**Check**: time to the first frame on the second start, especially on Android.

**Done** (2026-12-21): `pipelinecache.rs`. The app names its storage with `FeatherApp::storage`
(default `None`, nothing kept); the engine creates one `vk::PipelineCache` at start from
`feather/pipeline_cache.bin` there, if its header names this vendor, device and cache UUID, and
uses it for every pipeline (the shadow pass's too, through `PipelineTarget::cache`). It is saved
when the app is suspended (Android may kill the process after that) and when the engine is
destroyed. Windows, release, demo 26: the 10 pipelines take 123 ms to create without the cache
and 1.4–2.0 ms with it (265 KB). **Not measured on Android** (the phone wasn't connected); the
Android build compiles.

## CPU per frame

### 4. Cheaper hierarchy traversal

**Problem**:

- Node children are a `HashSet<usize>` (`node.rs:13`): slower to walk than a list, and the
  drawing order of siblings is random.
- `update_subtree` (`scene.rs:442-446`) allocates the uniforms passed to children once per node and
  clones them once per child.
- `root_nodes()` scans every node and allocates a list, twice per frame (`update_nodes`,
  `draw_items`).

**Proposal**: children as a `Vec<usize>` (removal is rare); a stack of computed parent uniforms
shared by siblings (index into a per-traversal arena instead of a clone per child); the scene
keeps its list of root nodes up to date in `create_root_node`, `disconnect_node` and
`remove_node`.

**Check**: `text::tests::uniform_benchmark`'s `update_nodes` time.

### 5. Reuse per-frame buffers

**Problem**: the uniform arena (`app.rs:253`), the draw list and the draw items are created
empty every frame and grow by reallocation.

**Proposal**: keep them in `App` (or `SceneGpuState`) and clear them at the start of each frame.
The arena could also be written straight into the mapped uniform buffer, saving the copy in
`upload_uniforms`, once the buffer is chosen before packing.

**Check**: allocation count per frame (for example with a counting global allocator in a test).

### 6. `Object::get_name` without cloning

**Problem**: `Object::get_name` returns `Option<String>`, cloning the name at every call.
`ObjDB::remove` calls it on every object while looking for another one with the same name, so
removing many named objects costs O(n²) allocations.

**Proposal**: return `Option<&str>`. Callers that need a `String` convert explicitly.

**Check**: removing a subtree of 2,000 named nodes.

## Loading and uploads

### 7. Fewer allocations and waits when uploading

**Problem**: every `create_buffer` is its own `vkAllocateMemory` (`buffers.rs:111`), and every
copy waits for the whole queue (`queue_wait_idle` in `end_single_time_commands`, `other.rs:63`).
A mesh buffer takes four allocations and two waits; a texture waits for its copy and again for
its mipmaps. Devices limit the number of allocations (4,096 on many), and each one is slow.
`get_memory_type_index` also queries the memory properties at every call.

**Proposal**:

- A simple sub-allocator: large blocks per memory type, buffers placed inside them.
- One staging buffer and one submission for a mesh buffer's vertices and indices, and for a
  texture's copy and mipmaps; wait on a fence instead of the queue.
- Query the memory properties once, at device creation.

Together with item 1 of [text-performance-improvements.md](text-performance-improvements.md)
(uploads without waiting), this also helps text that changes every frame.

**Check**: load time of demo 15; "sync" time for changing one-mesh text.

## Suggested order

The aim is a general engine that is easy to use, not a fast demo: changes that help every
application with no work on its side come first, and demo 26 is one measurement among others.

1. Steps 1–2 of [instancing-plan.md](instancing-plan.md): a frame timing split in `FrameStats`
   (where the collect time goes, in any scene) and uniform blocks shared by draws packed once.
   The last three CPU items done (uniform issues, descriptor sets, sort keys) moved demo 26's
   collect time by less than its noise, so the timing split comes before any more guessing.
2. Items 2 and 3: pipelines kept across resizes and a pipeline cache matter most for Android
   resume and rotation, and need nothing from applications.
3. The rest of item 1: the instanced shadow pass (automatic), then main-pass instancing (one
   documented pattern in the shader). Done, measured on Windows and Android.
4. Items 4–6, small and local, each measured before and after with the timing split.
5. Item 7 is larger and needs its own design.
