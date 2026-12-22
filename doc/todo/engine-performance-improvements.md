# Engine performance improvements

Findings from a review of the engine (`crates/feather`) on 2026-11-12, and from measuring demo 26
since: each item says what to check once it is done. Done items (MSAA store, cheaper MSAA, lazily
allocated attachments, frustum culling, uniform issues without strings, fewer descriptor set
lookups, sort keys computed once, instancing, pipelines kept across resizes, a pipeline cache),
with their measurements, are in
[../archive/done-engine-performance-improvements.md](../archive/done-engine-performance-improvements.md).
Demo 26 (the city benchmark) measures each change; its notes are in [../perf/](../perf/).

**Still to measure**:

- Frustum culling on the Galaxy S25 (frame rate and GPU time in demos 14 and 15 before and
  after, no popping at the screen edges, shadows of buildings out of view), see
  [../archive/done-frustum-culling-plan.md](../archive/done-frustum-culling-plan.md).
- The pipeline cache on Android: time to the first frame on the second start (Windows: the 10
  pipelines of demo 26 in 1.4–2.0 ms instead of 123 ms).
- The engine benchmark of [instancing-plan.md](instancing-plan.md) (*How it is checked*): copies
  of one mesh, all different meshes, a mix, with instancing on and off. Demo 27 covers the first.

Items already planned in [text-performance-improvements.md](text-performance-improvements.md)
are not repeated (removing
mesh buffers without `device_wait_idle`, updating only changed nodes, fewer per-draw allocations
in `collect_draws`, sorting less, text-specific work).

File references are relative to `crates/feather/src/`.

## Where a frame goes now

Demo 26 at Extreme (90,325 nodes, about 18,700 drawn a frame on Windows and 25,000 on the phone),
the engine's split (`FrameTimings`), ms per frame, after instancing
([Windows](../perf/2026-12-21_2349_3d6f6b6.md), [Android](../perf/2026-12-22_0006_656c788.md)):

| | prepare | pack | the demo's update | draw items | sort | record | frame |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Windows | 30.5 | 19.5 | 10.5 | 7.9 | 1.2 | 0.4 | 72.7 |
| Galaxy S25 | 55.1 | 45.1 | 18.9 | 11.6 | 3.1 | 0.9 | 142.5 |

These are from before item 1 below, which cuts *prepare* and *draw items*.

Recording is no longer a cost (one call per group of nodes, about 40 shadow calls). What is left
is CPU work per node: *prepare* (animations, node transforms, inherited uniforms), *pack* (each
drawn node's uniform blocks and instance values) and walking the nodes for draw items.

## CPU per frame

### 1. Cheaper hierarchy traversal

**Done** ([plan and status](hierarchy-traversal-plan.md), notes:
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

**Plan**: [hierarchy-traversal-plan.md](hierarchy-traversal-plan.md). Measured first: at Extreme
uniforms are 80 % of *prepare* (24.5 of 30.8 ms) though only 1 % of the nodes' uniforms change in
a frame; the walk is 5.8 ms, transforms 0.5 ms. The plan also covers item 2 of
[text-performance-improvements.md](text-performance-improvements.md).

### 2. Packing per node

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

### 3. Reuse per-frame buffers

**Problem**: the uniform arena (`app.rs:450`), the draw list (`app.rs:446`) and the draw items
are created empty every frame and grow by reallocation.

**Proposal**: keep them in `App` (or `SceneGpuState`) and clear them at the start of each frame.
The arena could also be written straight into the mapped uniform buffer, saving the copy in
`upload_uniforms`, once the buffer is chosen before packing.

**Check**: allocation count per frame (for example with a counting global allocator in a test).

### 4. `Object::get_name` without cloning

**Problem**: `Object::get_name` returns `Option<String>`, cloning the name at every call.
`ObjDB::remove` calls it on every object while looking for another one with the same name, so
removing many named objects costs O(n²) allocations.

**Proposal**: return `Option<&str>`. Callers that need a `String` convert explicitly.

**Check**: removing a subtree of 2,000 named nodes.

## GPU

### 5. Fewer pipeline changes among transparent nodes

**Problem**: transparent nodes are drawn back to front, so where shaders' transparent nodes
interleave in depth, each change is a pipeline bind and a draw call of its own. Demo 26 from
above at Extreme binds 270 pipelines a frame and keeps 2,437 draw calls for 44,759 nodes
(glass of cars and shelters, the rooms' windows).

**Proposal**: first find which nodes interleave (count pipeline changes by shader pair in
`record_draws`). Transparent nodes whose screen areas don't overlap may be drawn in any order;
sorting them in depth buckets by shader, or drawing see-through glass that never overlaps
other glass as one group, would cut the changes without changing the picture.

**Check**: pipeline binds and draw calls from above in demo 26; the same picture with glass in
front of glass.

## Loading and uploads

### 6. Fewer allocations and waits when uploading

**Problem**: every `create_buffer` is its own `vkAllocateMemory` (`buffers.rs:111`), and every
copy waits for the whole queue (`queue_wait_idle` in `end_single_time_commands`, `other.rs:93`).
A mesh buffer takes two allocations and, since
[2026-12-22](../perf/2026-12-22_1531_5c76864.md), no wait: a frame's new ones share one staging buffer and
one submission. A texture waits for its copy and again for
its mipmaps. Devices limit the number of allocations (4,096 on many), and each one is slow.
`get_memory_type_index` also queries the memory properties at every call.

**Proposal**:

- A simple sub-allocator: large blocks per memory type, buffers placed inside them.
- One submission for a texture's copy and mipmaps, not waited for, as mesh buffers have now
  (`meshuploads.rs`, `retired.rs`).
- Query the memory properties once, at device creation.

Together with item 1 of [text-performance-improvements.md](text-performance-improvements.md)
(uploads without waiting), this also helps text that changes every frame.

**Check**: load time of demo 15; "sync" time for changing one-mesh text.

## Suggested order

The aim is a general engine that is easy to use, not a fast demo: changes that help every
application with no work on its side come first, and demo 26 is one measurement among others.
All of these need nothing from applications.

1. Item 1, the hierarchy traversal: done. What *sync* waits for since then is
   measured too: the GPU, when texts change (item 1 of
   [text-performance-improvements.md](text-performance-improvements.md), with the numbers).
   Removing that wait gives at most 8 % at Heavy and 1 % at Extreme, because **on Windows the GPU
   now sets the frame rate** at Extreme from every camera but Crossroads. The engine has GPU
   times since then (`FrameStats::gpu`, [gpu-timing-plan.md](gpu-timing-plan.md)), and they show
   **that was wrong**: at Extreme the GPU works 34 ms of a 70 ms frame, the CPU 52 ms, and the
   CPU's work after *wait* and the GPU's took turns instead of overlapping. The phone wasn't
   checked for this.

   **The two waits that caused it**, for every application
   ([measured](../perf/2026-12-22_1247_f184d1d.md)):
   - each frame waited for the previous one through a reused fence: **done**
     ([measured](../perf/2026-12-22_1313_48072d3.md)), Heavy +57 % and Extreme +41 % when no text
     changes, Heavy +24 % in demo 26 as it is;
   - when a text changes, `device_wait_idle` in *sync* waited for the same frame: **done** (item 1
     of [text-performance-improvements.md](text-performance-improvements.md),
     [measured](../perf/2026-12-22_1531_5c76864.md)): Heavy +39 %, Extreme +36 % in demo 26 as it is.

   Both together on the phone ([measured](../perf/2026-12-22_1644_5c76864.md)): about twice the
   frames at Light, Medium (both now at the display's 60 fps) and Heavy (18 → 40 fps), Extreme
   10.7 → 13.5. Found there: the display stays at 60 fps in a run though it can do 120, probably
   because the engine doesn't ask for a rate; not checked.
2. **Next**: item 2, packing per node. *Pack* is split ([measured](../perf/2026-12-22_1656_5c76864.md)); reusing the last
   node's result is **done** ([measured](../perf/2026-12-22_1800_6601a6e.md)): *pack* halved, Heavy +16 %, Extreme +32 %.
3. Items 3 and 4, small and local, each measured before and after with the timing split.
4. Item 5 once the interleaving is counted: it matters only for scenes with much transparency.
5. Item 6 is larger and needs its own design; it is about loading, not frames.
