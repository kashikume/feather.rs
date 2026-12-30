# Text performance improvements (done)

Done items of [../todo/text-performance-improvements.md](../todo/text-performance-improvements.md),
proposals following the measurements in [../text-performance.md](../text-performance.md).

## Cheaper uniform names

**Problem**: uniforms are looked up and copied by `String` name: cloning inherited uniforms,
building dynamic uniforms, setting glyph rectangles in `Text`, and matching shader members when
packing each draw.

**Proposal**: intern uniform names, giving each name a small id when it is first used
(`UniformName(u32)`, kept in a global or per-scene table). `Uniforms` stores ids and values
without allocations. Shader layouts store the ids of their members, so packing compares
integers. The public API can keep taking `&str`.

**Done**: `UniformName` (`uniformname.rs`) interns names in one table for the process.
`Uniforms` is a `Vec` of (id, value) without a `HashMap`, and nodes refill their inherited and
dynamic lists in place. Shader layout members and samplers are named by `UniformName`, and
`Shader` keeps its engine uniform names as ids (`ShaderUniformIds`). `Text` sets glyph
rectangles by id.

The CPU benchmark `text::tests::uniform_benchmark` (2,000 glyph nodes, no GPU;
`cargo test --release -p feather -- --ignored uniform_benchmark --nocapture`), measured on
2026-11-11, in ms per frame (mean of three runs each):

| | before | after |
|---|---|---|
| `set_text` of all 40 lines (glyph uniforms and transforms) | 0.58 | 0.27 |
| `update_nodes` | 2.98 | 0.41 |
| packing every draw's uniforms | 2.44 | 2.10 |

Packing barely changed: its cost is now mostly the per-draw allocations (*Fewer allocations per draw in `collect_draws`* in
[../todo/text-performance-improvements.md](../todo/text-performance-improvements.md)). The frame-time
scenarios of [../text-performance.md](../text-performance.md) weren't re-run (they need a
temporary demo that isn't in the repository).

**Check**: setting the four rectangle uniforms of 2,000 glyph nodes (1.8 ms) should get close
to the cost of one-mesh layout, and prepare and collect should drop further.

## GPU mesh buffers released without waiting for the device

Was item 1; done on 2026-12-22, moved here on 2026-12-31.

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

## Only the nodes that changed updated in `update_nodes`

Was item 2; done for uniforms on 2026-12-22, moved here on 2026-12-31.

**Done for uniforms** ([done-hierarchy-traversal-plan.md](done-hierarchy-traversal-plan.md)): nodes and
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
