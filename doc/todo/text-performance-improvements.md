# Text performance improvements

Proposals following the measurements in [../text-performance.md](../text-performance.md). Most
help any large or changing scene, not only text. Done items are in
[../archive/done-text-performance-improvements.md](../archive/done-text-performance-improvements.md).

Ordered by expected gain for the cost of the change. The items keep their numbers, as other notes
refer to them.

## 2. What is left of updating only the changed nodes

Uniforms are recomputed only where they changed (done). Left:

- **Transforms** are still computed for every node: 0.5 ms for 90,000. The change numbers could
  cover them too, if a large static scene shows the need.
- **Memory of the inherited uniforms**: nodes with the same ancestor keep equal lists each, about
  1.5 KB a node; one shared list would do. Measure the memory first.
- **`set_text` got about 0.1 ms slower** for 2,000 glyphs with that change; why isn't known.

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
