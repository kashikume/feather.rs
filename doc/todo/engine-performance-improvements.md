# Engine performance improvements

Findings from a review of the engine (`crates/feather`) on 2026-11-12, and from measuring demo 26
since: each item says what to check once it is done. Done items (MSAA store, cheaper MSAA, lazily
allocated attachments, frustum culling, uniform issues without strings, fewer descriptor set
lookups, sort keys computed once, instancing, pipelines kept across resizes, a pipeline cache, a
cheaper hierarchy traversal, the last node's packing reused, no waits for the GPU between frames),
with their measurements, are in
[../archive/done-engine-performance-improvements.md](../archive/done-engine-performance-improvements.md).
Demo 26 (the city benchmark) measures each change; its notes are in [../perf/](../perf/).
The items keep their numbers, as other notes refer to them.

**Still to measure**:

- Frustum culling on the Galaxy S25 (frame rate and GPU time in demos 14 and 15 before and
  after, no popping at the screen edges, shadows of buildings out of view), see
  [../archive/done-frustum-culling-plan.md](../archive/done-frustum-culling-plan.md).
- The pipeline cache on Android: time to the first frame on the second start (Windows: the 10
  pipelines of demo 26 in 1.4–2.0 ms instead of 123 ms).
- The engine benchmark of [done-instancing-plan.md](../archive/done-instancing-plan.md) (*How it is checked*): copies
  of one mesh, all different meshes, a mix, with instancing on and off. Demo 27 covers the first.

Items already planned in [text-performance-improvements.md](text-performance-improvements.md)
are not repeated (transforms of unchanged nodes, fewer per-draw allocations in `collect_draws`,
sorting less, text-specific work).

File references are relative to `crates/feather/src/`.

## Where a frame goes now

Demo 26 at Extreme (90,325 nodes, about 8,900 drawn a frame on Windows, of 18,700 before levels of
detail), the engine's split (`FrameTimings`), mean ms per frame on Windows
([2026-12-30](../perf/2026-12-30_1935_228b303.md), levels on, two runs):

| the demo's update | pack | prepare | draw items | sort | record | sync | frame |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 11.8 | 5.8 | 3.7 | 3.4 | 0.5 | 0.4 | 0.2 | 26.3 |

The phone hasn't been measured since [2026-12-22](../perf/2026-12-22_1644_5c76864.md).

## CPU per frame

### 2. Packing per node

The first part, reusing the last node's result, is done: item 12 of
[done-engine-performance-improvements.md](../archive/done-engine-performance-improvements.md).
*Pack* halved then, and halved again at Extreme with levels of detail, which draw fewer nodes.

**Next**: split *pack* again; the split it had
([2026-12-22](../perf/2026-12-22_1656_5c76864.md)) is from before that change. Two ideas wait for it:

- resolving in advance where each member's value comes from (it was at most 10-11 % of *pack*);
- keeping packed bytes between frames, for nodes whose values don't change (needs change tracking).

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

**Check**: load time of demo 15; *sync* in a frame that adds or removes an atlas.

## Suggested order

The aim is a general engine that is easy to use, not a fast demo: changes that help every
application with no work on its side come first, and demo 26 is one measurement among others.
All of these need nothing from applications.

1. The new split of *pack* (item 2), to see whether anything there is still worth doing.
2. Items 3 and 4, small and local, each measured before and after with the timing split.
3. Item 5 once the interleaving is counted: it matters only for scenes with much transparency.
4. Item 6 is larger and needs its own design; it is about loading, not frames.
