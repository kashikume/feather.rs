# Text performance improvements

Proposals following the measurements in [../text-performance.md](../text-performance.md). Most
help any large or changing scene, not only text. Done items are in
[../archive/done-text-performance-improvements.md](../archive/done-text-performance-improvements.md).

Ordered by expected gain for the cost of the change.

## 1. Release removed GPU mesh buffers without waiting for the device

**Done** ([measured](../perf/2026-12-22_1531_5c76864.md)): demo 26 at Heavy 42 → 59 fps, at Extreme
15.1 → 20.5, *sync* at most 0.2 ms; the same as with its text frozen. Removed buffers wait in a queue
(`retired.rs`) until no frame uses them; the data of all of a frame's new mesh buffers goes in one
submission (`meshuploads.rs`) that nothing waits for. The *Check* below (one text, the 2026-11-10
setup) wasn't run. Atlases still wait, when added and when removed. What follows describes the
engine before it.

**Problem**: removing a mesh buffer makes `sync_gpu_state` call `device_wait_idle`, 3–4 ms in
every frame where a text changes, whatever its size.

**Proposal**: instead of waiting, queue the removed `GpuMeshBuffer` with the frame it was last
used in, and destroy it once that frame's fence has signalled (after `MAX_FRAMES_IN_FLIGHT`
frames). Destroy everything still queued in `release_scene_gpu_state` and `destroy`, after their
existing waits.

**Also**: `GpuMeshBuffer::upload` waits for its staging copy. Uploads could be recorded into a
command buffer submitted before the frame's draws, with the staging buffers freed through the
same deferred queue, so nothing waits.

**Measured in demo 26** (2026-12-22, Windows, release, temporary timers): nearly all of *sync*
(15 ms a frame at Extreme, 8 at Heavy) is this: about three quarters `device_wait_idle` when a
changed text's old buffer is removed, a quarter the `queue_wait_idle` that ends every upload
(`end_single_time_commands`). It comes from the benchmark's own panel, whose text changes in
half the frames or more. With that text frozen (the most a fix could give there):

| | fps | *sync*, ms | *wait*, ms |
| --- | --- | --- | --- |
| Heavy | 34.8 → 37.5 | 8.1 → 0.1 | 4.7 → 10.3 |
| Extreme | 14.6 → 14.8 | 15.2 → 0.1 | 4.7 → 19.1 |

So a fix helps where the CPU and the GPU are close (Heavy's Street, Crossroads and Chase: +10 to
13 %), and any application whose texts change often. At Extreme the same time was spent in *wait*
instead, not because of the GPU's speed but because of a second wait for the same frame, through a
reused fence ([found later](../perf/2026-12-22_1247_f184d1d.md)). With both gone, the frame at the Above camera is
about 30 % shorter. The fence is fixed since
([measured](../perf/2026-12-22_1313_48072d3.md)): demo 26 at Heavy has 42.5 fps
with its changing text and 57.4 with it frozen, which is what this item can gain there now.

**Check**: a one-mesh text changing every frame should cost about what the text's layout costs
(0.03 ms for 20 characters) instead of 3.9 ms of sync.

## 2. Update only the nodes that changed in `update_nodes`

**Done for uniforms** ([hierarchy-traversal-plan.md](hierarchy-traversal-plan.md)): nodes and
materials have change numbers that `update_nodes` compares. 2,000 glyph nodes: about 0.57 →
0.05 ms. Transforms are still computed for every node (0.5 ms for 90,000). What follows
describes the engine before it.

**Problem**: `Scene::update_nodes` recomputes the uniforms and global transform of every node
every frame: 8.3 ms for 2,043 nodes, even when nothing changed.

**Proposal**: mark a node dirty when its transform, uniforms, material or parent change (and
when its material's uniforms change), and recompute only dirty subtrees. This needs the node and
material setters to go through the scene, or a change counter on nodes and materials that
`update_nodes` compares with the one it last saw.

**Check**: static scenes should spend close to nothing in prepare, whatever their number of
nodes.

## 3. Fewer allocations per draw in `collect_draws`

**Problem**: every draw allocates small vectors (sampler atlases, engine uniforms, texture views,
uniform block offsets, push constants) and looks every shader member up by name: 6.4 ms for 2,000
draws.

**Proposal**:

- Precompute, per shader, the list of members to fill and where each value comes from (engine
  value or uniform id), once, when the shader's pipeline is created.
- Reuse buffers across draws and frames (`SmallVec`, or one arena per frame for offsets and push
  constants).
- Compute the per-material part (texture views, sampler atlases) once per material per frame.

**Check**: collect for 2,000 glyph nodes should be well under 1 ms.

## 4. Sort less

**Problem**: every transparent node is a sorting item, so each glyph node is sorted on its own
every frame.

**Proposal**: sort only when the camera or a transparent node's transform changed, reusing the
previous order otherwise (it is nearly sorted, so an insertion sort is cheap).

## 5. Text-specific

- `Text::set_text` with `NodePerGlyph` could skip glyph nodes whose character and place didn't
  change.
- One-mesh text that changes often could keep its vertex buffer and overwrite it in place
  (fixed capacity, a host-visible buffer per frame in flight) instead of building a new mesh:
  this needs the renderer to support updating a mesh buffer's contents.
