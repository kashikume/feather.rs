# Cheaper hierarchy traversal: plan

> Archived on 2026-12-31: done. What it left open (transforms, memory of the inherited lists,
> `set_text`) is in item 2 of
> [../todo/text-performance-improvements.md](../todo/text-performance-improvements.md).

Item 1 of the engine list, now item 11 of [done-engine-performance-improvements.md](done-engine-performance-improvements.md). It also covers
item 2 of the text list, now in [done-text-performance-improvements.md](done-text-performance-improvements.md) (update only the
nodes that changed), for uniforms. The aim: a frame costs what changed in the scene, not how many
nodes it has, with no change in applications.

## What there is today

- **Children** are a `HashSet<usize>` in each node (`node.rs`). Walking them is slower than a list,
  and siblings come out in an order that changes from run to run.
- **Roots**: `Scene::root_nodes()` scans every node and builds a list, once in `update_nodes`
  and once in `draw_items`.
- **`Scene::update_nodes`** walks every node every frame (`update_subtree`, a stack):
  - `Node::update_dynamic_uniforms` copies the inherited list into `inherited_uniforms`, then
    rebuilds `dynamic_uniforms` from the material's list, the inherited one and the node's own,
    with a linear `set` per value;
  - `Node::update_global_transform` multiplies the parent's global transform by the node's;
  - `uniforms_for_children` allocates a new list (inherited overridden by own), and the stack
    holds a clone of it for every child.
- **Who reads the results**: packing (`dynamic_uniforms` for values; `uniforms`,
  `inherited_uniforms` and `inherited_from` for sharing blocks), text layout, tests and the test
  app. `draw_items` reads the global transforms.

### Measurements (2026-12-22, demo 26, Windows, release)

Temporary timers in `prepare_scenes`, removed afterwards. *Prepare* is all `update_nodes`
(animations and mesh buffers take under 0.01 ms).

| | Medium | Extreme |
| --- | --- | --- |
| Nodes | 5,049 | 90,350 |
| `update_nodes`, ms per frame | 1.5 | 30.8 |
| Inherited / dynamic / own uniforms per node | 8.9 / 11.8 / 0.55 | 9.0 / 11.8 / 0.40 |
| Nodes whose global transform changed in a frame | 3,400–3,560 | 71,500–76,200 |
| Nodes whose dynamic uniforms changed in a frame | 97–100 | 904–906 |

The same run at Extreme with parts of the work switched off:

| `update_nodes` doing | ms per frame |
| --- | --- |
| everything | 30.8 |
| transforms and the walk, no uniforms | 6.4 |
| the walk alone | 5.8 |

So at Extreme:

- **uniforms are 80 % of prepare** (24.5 ms), though only 1 % of the nodes' uniforms change in a
  frame: their values are copied (each `Uniform` holds up to a `mat4`, 72 bytes) about four
  times per node per frame;
- **the walk** is 5.8 ms (65 ns a node), the `HashSet`s and the root scan included;
- **transforms are 0.5 ms**, though 80 % of the nodes move (people, cars and what rides in them):
  skipping unchanged transforms would save little.

On the Galaxy S25 *prepare* is 55 ms at Extreme, with the same shape presumably.

## The C++ engine

`guitarprompter/contrib/feather`, `feather-Node.cpp`:

- Children are a `std::vector<Node::Ptr>`, in the order they were added.
- The global matrix is computed lazily (`get_global_matrix`, cached in a `std::optional`) and
  invalidated down the subtree when a node's matrix changes (`invalidateGlobalPos`).
- There is no inheritance at draw time: `setUniform(u, passToChildren)` copies the value into
  every existing descendant when it is set. A child added later doesn't get it.
- Every accessor takes the node's mutex (`__FEATHER_LOCK`).

Taken: the vector of children. Not taken:

- **Lazy transforms**: Rust computes every global transform in one pass; with 80 % of the nodes
  moving and 0.5 ms for all of them, invalidation would add bookkeeping for nothing.
- **Copying uniforms down at set time**: Rust's inheritance also covers nodes added later and
  values that change, and packing's shared blocks rely on knowing where inherited values come
  from (`inherited_from`).
- **Per-node locks**: scenes are changed from one thread.

## Proposal

### A. Children in a list, roots kept by the scene

- `Node::children` becomes a `Vec<usize>`, in the order the children were added; `remove_child`
  keeps the order of the others (O(n), and removing is rare). `get_children` returns
  `&[usize]`. The drawing order of siblings with equal sort keys becomes the order they were
  added, the same in every run.
- The scene keeps a list of its root nodes, updated in `create_root_node`, `disconnect_node`,
  `remove_node` and wherever a node gains or loses its parent. `update_nodes` and `draw_items`
  start from it.

### B. Uniforms recomputed only when they can have changed

A node's `inherited_uniforms` and `dynamic_uniforms` depend only on its own uniforms, its
material's uniforms, and what its parent passes to its children. Each of those gets a change
counter, and `update_nodes` recomputes a node's lists only when one of them differs from what it
last used:

- **The node's own uniforms**: `Node::uniforms_mut` takes a new value from the scene's counter
  (one `u64` for the whole scene, so a removed node's handle given to a new node can't repeat an
  old value). A node created, reparented or given another material counts as changed.
- **The material's uniforms**: `Material::uniforms_mut` does the same, so changing a material
  updates every node that uses it.
- **What the parent passes down**: a node's list for its children is its inherited list
  overridden by its own uniforms. When a node recomputes, it compares the new list with the old
  one, and takes a new counter value only if it differs. Each node remembers the parent and the
  parent's value it was computed from.

The walk stays a single pass over all nodes (transforms need it), but a node whose counters
match does no uniform work. Where nothing changed, nothing is copied or allocated:

- A node stores its list for children only when it has uniforms of its own; otherwise its
  children read its inherited list.
- A child that recomputes copies its parent's list into a scratch list reused for the walk
  (the parent and the child are both in the scene's node store, so it can't borrow one while
  changing the other).

What packing, text and applications read doesn't change: `inherited_uniforms`,
`dynamic_uniforms` and `inherited_from` keep their meaning and are up to date after
`update_nodes`, as now. `Scene::update_node` (recompute one subtree now) keeps working and forces
the recompute.

Values that change every frame are cheapest on the nodes that use them, or on their nearest
common ancestor. A value set every frame on the root (a time, a light that moves) makes every
node recompute, as every frame does today: no worse, but no gain. The documentation says so.

### C. `SceneStats` counts the recomputed nodes

`SceneStats::nodes_updated`: how many nodes recomputed their uniforms in the frame. The HUD and
demo 26's reports show it; it makes the check below visible in any application.

## How it is checked

- **Unit tests** on scenes without a GPU:
  - a value changed on a node reaches its descendants, and only that subtree recomputes;
  - a material's value changed reaches every node with that material;
  - a node reparented, given another material, or created under an existing parent gets the
    right lists; a removed node's handle reused by a new one doesn't keep old lists;
  - setting a value to what it already was doesn't recompute the children;
  - the lists after any sequence of changes equal those a full recompute gives (a test that
    does both);
  - siblings in the order they were added; the root list after creating, disconnecting and
    removing nodes.
- **Demo 26** at every level on Windows and the Galaxy S25, with a note in `doc/perf/`.
  Expected at Extreme on Windows: *prepare* from 30.8 ms to about the walk's cost (a few ms),
  *draw items* lower with the lists.
- **Text**: the text demos and `text::tests::uniform_benchmark`'s `update_nodes` time; a static
  scene should spend close to nothing in *prepare* beyond the walk.
- **The same picture** in every demo (people's shirts, cars' paint, glass, billboards, text
  colours), in the debug build with validation on.

## Steps

Each step is its own commit, with tests:

1. **Children as a list and the scene's root list** (part A). Measured: *prepare* and *draw
   items* in demo 26.
2. **Change counters and recomputing only changed uniforms** (part B), with
   `SceneStats::nodes_updated` in the HUD and the reports (part C). Measured the same way.
3. **Measure** at every level on Windows and Android; a perf note; this plan's status, item 1 of
   engine-performance-improvements.md and item 2 of text-performance-improvements.md updated.

## Open questions (my proposed answer in bold)

1. **How changes are noticed**: change counters on nodes and materials, compared during the walk
   (**yes**: no change to how applications set values), or setters that go through the scene
   and mark nodes dirty (every `get_node_mut().uniforms_mut()` in applications would change).
2. **Compare a recomputed list before passing it on**: **yes**. Applications often set the same
   value again (the test app sets billboard values every frame, many of them unchanged); the
   comparison costs one pass over the list, much less than recomputing the subtree.
3. **Skip unchanged transforms too**: **not now**. 0.5 ms for 90,000 nodes at Extreme, and most
   of them move; it can come later with the same counters if a static scene shows the need.
4. **Share inherited lists between nodes** (all nodes with the same `inherited_from` have equal
   lists; one shared list each would save memory, about 1.5 KB of lists per node now, so about
   130 MB at Extreme): **later**, after measuring memory; with B the copies no longer cost time.
5. **One walk for `update_nodes` and `draw_items`**: **no**. `draw_items` runs per culling setup
   and skips hidden subtrees, `update_nodes` must reach every node; with part A both walks are
   cheap.

## Status

- **Step 1 done.** `Node::children` is a `Vec` in the order the children were added
  (`get_children` returns `&[usize]`; `add_child`, `remove_child` and `set_parent` are now
  `pub(crate)`, so only the scene changes the hierarchy). The scene keeps `roots`, updated in
  `create_root_node`, `disconnect_node` and `remove_node`; `Scene::root_nodes()` returns it.
  `update_nodes` and `draw_items` walk children in order, so draws that sort equal keep the
  hierarchy's order in every run (README, "Drawing order and transparency"). Tests for the
  order of children and draws, the root list, and a disconnected subtree's uniforms.
  Demo 26 on Windows (release), against the reports of 3d6f6b6:

  | | Heavy | Extreme |
  | --- | --- | --- |
  | fps | 38.5 → 43.7 | 13.75 → 15.71 |
  | *prepare*, ms | 11.0 → 9.0 | 30.5 → 24.5 |
  | *draw items*, ms | 2.14 → 0.97 | 7.86 → 2.89 |

  The walk was costlier than the timers in "Measurements" showed (6 ms of *prepare* at
  Extreme, not 5.8 for the whole walk): the `HashSet`s also slowed the uniform work done per
  child. Same picture in the debug build of demo 26, validation clean.
- **Step 2 done.** Change numbers (`uniforms::next_change`, unique in the process) on a node's
  own uniforms and a material's (both changed by `uniforms_mut`), and on what each node passes
  to its children (changed only when the list or its source really changed). A node keeps what
  its lists were computed from (`UniformSources`: own, material and parent, with their handles);
  `update_nodes` recomputes them only when that differs, and still computes every transform.
  A node with uniforms of its own keeps the list for its children; the others' children read
  their inherited list. `update_node` uses the same walk. `SceneStats::nodes_updated`, shown in
  the HUD ("5049 nodes (316 updated)") and in demo 26's reports; README, "Uniforms". Tests:
  only the changed subtree recomputes; the same value set again stops at the node; a material's
  change reaches its nodes; new, disconnected and reused nodes; and 300 rounds of random changes
  (creating, removing, disconnecting, setting and removing values, changing materials and their
  values) checked against lists computed from scratch.
  Demo 26 on Windows (release), against step 1:

  | | Heavy | Extreme |
  | --- | --- | --- |
  | fps | 43.7 → 51.8 | 15.71 → 19.62 |
  | *prepare*, ms | 9.0 → 1.9 | 24.5 → 3.6 |
  | nodes updated per frame | 909 of 30,391 | 1,977 of 90,325 |

  *Draw items*, *pack* and *update* are unchanged (within the runs' noise). Same picture in the
  debug build (demos 0 and 26), validation clean.
- **Step 3 done; the plan is complete.**
  [Windows](../perf/2026-12-22_0942_8104855.md), every level, against the engine from before the
  plan built and run in the same session: *prepare* at Extreme 35.5 → 4.0 ms, *draw items* 9.6 →
  3.6 ms; fps Light +1 %, Medium +1 %, Heavy +16 %, Extreme +29 %. The computer was slower than
  when steps 1 and 2 were measured, so the numbers there and here don't compare. Part of the
  saved time is now spent waiting in *sync* and *wait*. `uniform_benchmark`: `update_nodes`
  about 0.57 → 0.05 ms for 2,000 glyph nodes, `set_text` about 0.1 ms slower.
  [Galaxy S25](../perf/2026-12-22_1127_451d5e5.md), both builds in one session: *prepare* 81–89 % lower at every level
  (Extreme 59.3 → 6.3 ms); fps Extreme +31 %, Heavy +7 % (one run each), Light and Medium no
  measurable gain. *Sync* grows there too. What *sync* waits for
  was measured after (text-performance-improvements.md, item 1). Left open: why `set_text` is
  slower.
