# Engine performance improvements (done)

Done items of [../todo/engine-performance-improvements.md](../todo/engine-performance-improvements.md),
from a review of the engine (`crates/feather`) on 2026-11-12. File references are relative to
`crates/feather/src/` and were taken before the changes.

## GPU

### 1. Don't store the multisampled color image

**Problem**: the render pass stores the MSAA color attachment (`store_op(STORE)`,
`pipeline.rs:28`), although only its resolve (the swapchain image) is read afterwards. On
tile-based GPUs (every Android device) this writes the whole multisampled image to memory every
frame.

**Proposal**: `AttachmentStoreOp::DONT_CARE` for attachment 0. The resolve attachment keeps
`STORE`.

**Check**: same image; GPU frame time and memory bandwidth (Android GPU Inspector or Snapdragon
Profiler) on the Galaxy S25 should drop, most visibly in demos that fill the screen.

**Done** (2026-11-14): the MSAA color attachment uses `DONT_CARE` (`create_render_pass`). The
image is unchanged. GPU time per frame (see *Measurements* below) drops by about 2 ms (10%) in
demo 15 on the S25 and by about 0.35 ms (30%) in demo 0 on Windows. Demo 16 on the S25 and the
City demos on Windows vary too much between runs to show a difference. Memory bandwidth wasn't
measured: the S25 offers no GPU counters to Perfetto without Android GPU Inspector.

### 2. Cheaper MSAA

**Problem**: `get_max_msaa_samples` (`physicaldevice.rs:104`) takes the highest sample count the
device offers (up to 64×), and every pipeline turns on sample-rate shading whenever the device
supports it (`pipeline.rs:519-521`, `min_sample_shading(0.2)`), so fragment shaders run on several
samples per pixel.

**Proposal**: cap the sample count at 4× (nearly free on tiled GPUs, the usual quality/cost
balance on desktop) and leave sample shading off by default, with a setting to turn it on.
Possibly let the app choose the sample count.

**Check**: edges look the same to the eye; GPU frame time in demos 15 and 16 on Windows and
Android.

**Done** (2026-11-14): `FeatherApp::render_settings` returns a `RenderSettings`
(`featherapp.rs`): `max_msaa_samples` (default 4; the engine takes the largest count up to it
that the device supports, `choose_msaa_samples`) and `sample_shading` (default off; enabled on
the device only when asked for and supported). The chosen count is logged at start-up. Both
the S25 and the Adreno X1-85 offer at most 4 samples, so the cap changes nothing on them: the
gain is sample shading being off. On the S25 GPU time drops from about 24 to 14 ms in demo 15
(26 to 40 fps) and from about 26 to 22 ms in demo 16 (about 26 to 30 fps); on Windows, demo 0
from 0.83 to 0.69 ms. Edges look the same (screenshots of demo 15 before and after, zoomed
3×); the inside of textured surfaces shows no visible difference at the phone's pixel density.

#### Measurements (2026-11-14)

GPU time per frame from Vulkan timestamp queries at the start and end of each frame's command
buffer (a temporary module, not committed), averaged over 20–26 s after the demo loaded,
release builds. Variants: V0 the engine before items 1–3; V1 V0 with item 1; V2 items 1–3
(sample shading off); V3 V2 with sample shading turned on. Two runs each (V3 one), the second
in reverse order to show drift; the phone tapped to the demo (camera and traffic move, so runs
aren't identical frame by frame).

| GPU ms/frame | V0 | V1 | V3 | V2 |
|---|---|---|---|---|
| S25, demo 15 (2340×1080) | 25.7 / 26.9 | 23.9 / 22.8 | 24.2 | 13.8 / 14.4 |
| S25, demo 16 | 35.4 / 25.0 | 26.9 / 25.0 | 26.1 | 21.1 / 22.2 |
| Windows, demo 0 (1280×960) | 1.23 / 1.33 | 0.96 / 0.84 | 0.83 | 0.68 / 0.69 |
| Windows, demo 15 | 3.64 / 4.34 | 3.15 / 4.35 | 3.34 | 3.89 / 2.54 |
| Windows, demo 16 | 5.73 / 4.91 | 5.44 / 5.65 | 5.06 | 4.15 / 4.85 |

Frame rates on the S25 (`FIFO`, 120 Hz display): demo 15 26 → 40 fps, demo 16 21–28 → 30
fps. On Windows the frame rate follows the display (120 fps, sometimes more) in every variant,
so only GPU time tells them apart. The first S25 demo 16 run of V0 (35.4 ms) is an outlier.

### 3. Lazily allocated memory for the MSAA color and depth images

**Problem**: the multisampled color image is `TRANSIENT_ATTACHMENT` but allocated `DEVICE_LOCAL`
(`colorobjects.rs:28-29`); the depth image is neither transient nor lazily allocated
(`dephobjects.rs:30`). At phone resolutions with MSAA they take tens of MB that tiled GPUs never
need.

**Proposal**: give the depth image `TRANSIENT_ATTACHMENT` too, and allocate both from a
`LAZILY_ALLOCATED` memory type when the device has one, falling back to `DEVICE_LOCAL`. Needs
`get_memory_type_index` to try the preferred flags first.

**Check**: the app's memory use on the S25 (`dumpsys meminfo`, graphics) drops by about the size
of the two images; nothing changes on Windows (desktop GPUs have no lazily allocated memory).

**Done** (2026-11-14): the depth image is `TRANSIENT_ATTACHMENT` too, and `create_image` asks
for `LAZILY_ALLOCATED` memory for transient images, falling back to the requested properties
(`get_memory_type_index_preferring`, `choose_memory_type` in `other.rs`). Each transient image
logs its memory and size when made. Measured on the Galaxy S25 (demo 0, 2340×1080, 4× MSAA:
two images of 41 MB each): `GL mtrack` dropped from 93 MB to 12.7 MB, `Graphics` from 164 MB
to 84 MB and the total PSS from 233 MB to 155 MB. Background and back still draw. Contrary to
the guess above, Windows changes too on this machine: the Adreno X1-85 is a tiled GPU and has
lazily allocated memory, so both images are lazily allocated there as well (image unchanged,
no validation errors).

### 4. Frustum culling

**Problem**: `Scene::draw_items` (`scene.rs:453`) returned every visible node, so off-screen
nodes were packed, bound and drawn. Shadow casters were all drawn into the shadow map too.

**Proposal**: a bounding volume per mesh, tested against the planes of the active camera's
view-projection in `draw_items`; shadow casters tested against the light's view-projection
instead. Optionally whole subtrees.

**Check**: in the city demos, the number of draws and the collect time drop when the camera
looks at part of the city; nothing visible pops at the screen edges.

**Done** (2026-11-14), planned in [done-frustum-culling-plan.md](done-frustum-culling-plan.md):
each `Mesh` keeps a box around its vertices (`Mesh::get_bounds`, `bounds.rs`), and
`draw_items(Some(&Culling))` tests it, moved by the node's global transform, against the
camera's frustum (`DrawItem::in_view`) and, for casters, against the shadow light's
(`casts_shadow`). The shadow pass takes casters from all items, so buildings out of view still
cast shadows into it; the main pass keeps only `in_view` items, before sorting.
`Node::set_culled(false)` (scene files: `"culled": false`) opts a node out, for shaders that
move vertices beyond the mesh (demo 3's waving plates). No subtree culling. The engine reports
main-pass draws, culled nodes, shadow draws and collect time every frame
(`FeatherApp::on_frame_stats`, a `debug` log line about once a second), and the test app's HUD
shows them. Demo 15's static meshes are split per block so culling applies to them.

On Windows (release, camera moving): demo 15 draws 175–210 of about 1150 nodes (355–395 shadow
draws), collected in 0.35–0.7 ms; demo 16 draws 110–150 of about 720 (190–235 shadow draws),
0.3–0.4 ms. **Not measured yet** on the Galaxy S25 (frame rate and GPU time before and after),
nor checked by eye for popping and for shadows from out of view.

## CPU per frame

### 5. Don't rebuild already-reported uniform issues

**Problem**: every draw, every frame, `unused_uniforms` (`uniformdata.rs:246`) makes a `String`
for each node uniform the shader doesn't use, and `collect_scene_draws` (`app.rs:435-441`) clones
and hashes every issue to find it was already reported.

**Proposal**: make `UniformIssue` hold `UniformName` instead of `String` (copy, compare and hash
as integers), turning names into strings only when logging. Better still, check the issues once
per (shader, list of uniform names) and skip the check for draws already seen.

**Check**: collect time for a scene whose nodes carry uniforms their shader doesn't use.

**Done** (2026-12-21): `UniformIssue` holds `UniformName`s and is `Copy`; `unused_uniforms` adds
to the draw's list instead of returning a new one; `collect_scene_draws` inserts the issue itself
(no clone) into the reported set. No `String` is made unless an issue is new and logged. The
check per (shader, list of names) was left out: finding the draw's list of names costs about as
much as the check, which now allocates nothing. Measured with demo 26 on Windows, see
[../perf/2026-12-21_1608_3abe079.md](../perf/2026-12-21_1608_3abe079.md): collect time unchanged
within the noise (Light 2.32 → 2.38 ms, Extreme 53.7 → 52.3 ms).

### 6. Fewer descriptor set lookups

**Problem**: `ShaderPipeline::descriptor_sets` builds its key with `textures.to_vec()`
(`pipeline.rs:277`) and returns `cached.sets.clone()` (`pipeline.rs:284`): two allocations and the
hashing of a vector per draw.

**Proposal**: in `upload_uniforms`, reuse the previous draw's sets when its pipeline and textures
are the same (draws are grouped by shader, often by material). Make the key hashable without
allocating (a small fixed array, or a texture-combination id), and return the sets as a slice or a
small inline array.

**Check**: the "uniforms" part of the frame in the text measurement setup.

**Done** (2026-12-21): a draw's textures are `SamplerBindings` and its sets `DescriptorSets`
(`pipeline.rs`), inline arrays of at most `MAX_SAMPLERS` (8) and `MAX_SETS` (4), copied, compared
and hashed without allocating (`ShaderPipeline::create` refuses shaders with more); the cache key
is (swapchain image, `SamplerBindings`) and `descriptor_sets` returns the sets by value.
`upload_uniforms` gives a draw the previous draw's sets without a lookup when its scene, pipeline
and textures are the same. Measured with demo 26 rather than the text setup, on Windows, see
[../perf/2026-12-21_1620_f6fd059.md](../perf/2026-12-21_1620_f6fd059.md): collect time within
the noise (Light 2.38 → 2.20 ms, Extreme 52.3 → 53.6 ms).

### 7. Sort keys computed once

**Problem**: `sort_for_rendering` (`scene.rs:57`) computes each transparent item's depth inside
the comparator, a matrix-vector product per comparison. Opaque items are grouped by shader only.

**Proposal**: compute one key per item before sorting (depth for transparent items) and use
`sort_unstable_by_key` where order among equal items doesn't matter. Group opaque items by
(shader, material, mesh buffer) to cut descriptor set and vertex buffer binds.

**Check**: same image; fewer binds per frame (count them in `record_command_buffer`).

**Done** (2026-12-21): `sort_for_rendering` uses `sort_by_cached_key`, one key per item
(opaque: shader, material, mesh buffer; transparent: the depth's bits, ordered like
`f32::total_cmp`, farthest first). The sort stays stable: items with the same key keep the
order the scene gave them, which the tests rely on. `record_draws` counts what it binds;
`FrameStats::binds` (`BindCounts`: pipelines, changes of descriptor sets, mesh buffers) gives
them to the app, and demo 26's reports have them per camera. In demo 26 the old order already
bound no more than the new: with the shader-only order, Light and Medium bound 22–51 pipelines,
as many descriptor set changes and 17–46 mesh buffers per frame, because the city's materials
share their atlases and the scene has two mesh buffers. Little was left to save there. Measured
on Windows, see [../perf/2026-12-21_1634_a0b7329.md](../perf/2026-12-21_1634_a0b7329.md): collect
time within the noise (Light 2.20 → 2.30 ms, Extreme 53.6 → 53.1 ms), binds per camera the
same as with the old order.

## Instancing

### 8. Instancing

**Problem**: repeated meshes (the city's cars, buildings, lamps) are separate draws, each with its
own uniform packing and descriptor binding.

**Proposal**: group draws with the same mesh, material and pipeline and issue one instanced draw,
with per-instance data (model matrix, a few uniforms) in a storage or vertex buffer. This changes
how shaders read their per-node values, so it needs a design of its own.

**Check**: draw count and collect time in demo 15.

**Plan**: [done-instancing-plan.md](done-instancing-plan.md). It also covers a frame timing split in
`FrameStats`, uniform blocks shared by draws packed once (automatic, for every shader), and an
instanced shadow pass (automatic). Instancing in the main pass needs one documented pattern in
the shader. For scale: demo 26 at Heavy draws 4,947 nodes in 93 groups of the same mesh and
material.

**Done** (2026-12-21, Android measured 2026-12-22): all eight steps of the plan. Shaders opt
in with an instance block (`doc/scene-format.md`, "Instanced shaders"); the shadow pass is
instanced for every shader; the engine logs a hint for shaders that would gain. Demo 26 against the instanced
shadow pass alone ([2026-12-21_2349_3d6f6b6](../perf/2026-12-21_2349_3d6f6b6.md)): Light
+3.4 %, Medium +6.0 %, Heavy +14.8 %, Extreme +17.8 % fps; at Extreme 1,021 draw calls for
18,716 nodes and *pack* 25.97 → 19.50 ms, after removing per-value allocations and linear name
lookups from uniform packing. On the Galaxy S25 against bdbc861, before items 5–10 of this list
([2026-12-22_0006_656c788](../perf/2026-12-22_0006_656c788.md)): Light +88 %, Medium +47 %,
Heavy +120 %, Extreme +52 % fps.

## Pipelines and swapchain

### 9. Keep pipelines across resizes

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

### 10. A pipeline cache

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

Items 11 to 13 were done on 2026-12-22 and moved here on 2026-12-31, as they read then.

### 11. Cheaper hierarchy traversal

Was item 1 of the open list.

**Done** ([plan and status](done-hierarchy-traversal-plan.md), notes:
[Windows](../perf/2026-12-22_0942_8104855.md), [Android](../perf/2026-12-22_1127_451d5e5.md)): children in a list, a root list kept by the
scene, uniforms recomputed only where they can have changed. At Extreme on Windows, both builds
in the same session: *prepare* 35.5 → 4.0 ms, *draw items* 9.6 → 3.6 ms, 11.4 → 14.6 fps; on the Galaxy S25
59.3 → 6.3 ms, 13.5 → 6.7 ms, 6.4 → 8.4 fps, with no measurable gain at Light and Medium. Part
of the saved time is now spent in *sync*. What follows describes the engine before it.

**Problem**:

- Node children are a `HashSet<usize>` (`node.rs:13`): slower to walk than a list, and the
  drawing order of siblings is random.
- `update_subtree` (`scene.rs:539`) allocates the uniforms passed to children once per node and
  clones them once per child.
- `root_nodes()` (`scene.rs:504`) scans every node and allocates a list, twice per frame
  (`update_nodes`, `draw_items`).

This is most of *prepare*, the largest part of the frame at Heavy and Extreme.

**Proposal**: children as a `Vec<usize>` (removal is rare); a stack of computed parent uniforms
shared by siblings (index into a per-traversal arena instead of a clone per child); the scene
keeps its list of root nodes up to date in `create_root_node`, `disconnect_node` and
`remove_node`.

**Check**: *prepare* and *draw items* in demo 26 at Heavy and Extreme;
`text::tests::uniform_benchmark`'s `update_nodes` time.

**Plan**: [done-hierarchy-traversal-plan.md](done-hierarchy-traversal-plan.md). Measured first: at Extreme
uniforms are 80 % of *prepare* (24.5 of 30.8 ms) though only 1 % of the nodes' uniforms change in
a frame; the walk is 5.8 ms, transforms 0.5 ms. The plan also covers item 2 of the text list, now in
[done-text-performance-improvements.md](done-text-performance-improvements.md).

### 12. Packing: the last node's result reused

Was the first part of item 2 of the open list; what is left of it is still there.

**Done, its first part** ([measured](../perf/2026-12-22_1800_6601a6e.md)): the last node's result is reused, *pack* halved
(Extreme 26.7 → 13.6 ms), Heavy 53.9 → 62.6 fps and Extreme 18.8 → 24.9 on Windows; the phone isn't
measured. Before going on, *pack* has to be split again. What follows describes the engine before it.

**Problem**: *pack* is 19.5 ms at Extreme on Windows and 45 ms on the phone, about 1 µs per
drawn node. For every node, every frame, `pack_draw` looks up each uniform block's shared key
(a hash lookup per block), and for an instanced shader fills the blocks that miss it into a
scratch buffer to look them up by their bytes, then `pack_instance` fills the instance struct,
finding each member's value by name among the engine's values and the node's uniforms
(`uniformdata.rs`). Most nodes' values don't change from frame to frame; only their model
matrix does, when they move.

**Measured** ([the split](../perf/2026-12-22_1656_5c76864.md)): 93 % of the drawn nodes have the same shader, material and
mesh as the node before, yet each finds its block offsets, engine values and samplers again and makes
a whole draw that is thrown away. These four parts are about 73 % of *pack* on both devices; filling
the instances is 6-8 %.

**Proposal**: keep the last node's result while the next one has the same shader, transparency,
material and mesh.

- With the same material, reuse the pipeline, the samplers and the engine's values but the model
  matrix, whatever the mesh.
- With the same mesh too, and an instanced shader, add the node's instance to the last draw without
  making a draw, when its blocks are the same: the node's own uniforms set no member of a block,
  and it inherits from the same ancestor, or none of the blocks read inherited values. Otherwise
  look up only the blocks that can differ.
- Nothing is kept between frames, so there is nothing to invalidate. The test: the same draws,
  offsets and bytes as packing every node on its own.

Not first any more: resolving in advance where each member's value comes from (at most 10-11 % of
*pack*), and keeping packed bytes between frames (needs change tracking).

**Check**: *pack* in demo 26 at every level, on Windows and the phone; same picture.

### 13. No waits for the GPU between frames

What *sync* waited for after item 11 was measured: the GPU, when texts change (the first item of
[done-text-performance-improvements.md](done-text-performance-improvements.md), with the numbers).
Removing that wait gives at most 8 % at Heavy and 1 % at Extreme, because **on Windows the GPU
now sets the frame rate** at Extreme from every camera but Crossroads. The engine has GPU
times since then (`FrameStats::gpu`, [done-gpu-timing-plan.md](done-gpu-timing-plan.md)), and they show
**that was wrong**: at Extreme the GPU works 34 ms of a 70 ms frame, the CPU 52 ms, and the
CPU's work after *wait* and the GPU's took turns instead of overlapping. The phone wasn't
checked for this.

**The two waits that caused it**, for every application
([measured](../perf/2026-12-22_1247_f184d1d.md)):
- each frame waited for the previous one through a reused fence: **done**
  ([measured](../perf/2026-12-22_1313_48072d3.md)), Heavy +57 % and Extreme +41 % when no text
  changes, Heavy +24 % in demo 26 as it is;
- when a text changes, `device_wait_idle` in *sync* waited for the same frame: **done** (the first
  item of [done-text-performance-improvements.md](done-text-performance-improvements.md),
  [measured](../perf/2026-12-22_1531_5c76864.md)): Heavy +39 %, Extreme +36 % in demo 26 as it is.

Both together on the phone ([measured](../perf/2026-12-22_1644_5c76864.md)): about twice the
frames at Light, Medium (both now at the display's 60 fps) and Heavy (18 → 40 fps), Extreme
10.7 → 13.5. Found there: the display stays at 60 fps in a run though it can do 120, probably
because the engine doesn't ask for a rate; not checked.

### Where a frame went before items 11 to 13

Demo 26 at Extreme (90,325 nodes, about 18,700 drawn a frame on Windows and 25,000 on the phone),
the engine's split (`FrameTimings`), ms per frame, after instancing
([Windows](../perf/2026-12-21_2349_3d6f6b6.md), [Android](../perf/2026-12-22_0006_656c788.md)):

| | prepare | pack | the demo's update | draw items | sort | record | frame |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Windows | 30.5 | 19.5 | 10.5 | 7.9 | 1.2 | 0.4 | 72.7 |
| Galaxy S25 | 55.1 | 45.1 | 18.9 | 11.6 | 3.1 | 0.9 | 142.5 |

These are from before item 11, which cuts *prepare* and *draw items*.

Recording is no longer a cost (one call per group of nodes, about 40 shadow calls). What is left
is CPU work per node: *prepare* (animations, node transforms, inherited uniforms), *pack* (each
drawn node's uniform blocks and instance values) and walking the nodes for draw items.
