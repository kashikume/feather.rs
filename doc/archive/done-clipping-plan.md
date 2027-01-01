# Plan: clipping

> Archived on 2027-01-01: done. Its check on the phone is in the open Android items
> ([../todo/android-plan.md](../todo/android-plan.md)).

Goal: **a node and everything below it is drawn only inside a rectangle, and a widget takes no
input outside it.** Guitar Prompter needs it for scrolling lists, menus and the tracks in its Edit
mode (request 4 in its `doc/todo/engine-requests.md`).

File references are relative to `crates/feather/src/` unless they start with `feather-ui/`, which
stands for `crates/feather-ui/src/`.

## Status

Done on 2027-01-01, with the proposed answers to the questions; only the phone is left: no phone was
connected, so the APK builds, but demo 21 hasn't been run there (see
[../todo/android-plan.md](../todo/android-plan.md)).

What came out differently:

- **Scenes without clips paid for them at first**: 0.3 ms more a frame for walking demo 26's 30,000
  nodes. The clip itself had made `Node` 16 to 24 bytes bigger than 7 cache lines, and the items
  longer. So a node's clip is in a `Box`, its name takes 8 bytes less, pixels are `u16`, and
  `draw_items` makes room for all items at once. The walk alone now takes about 12 % less than
  before clipping.
- **`GpuDraw::scissor` and `DrawItem::clip` are `None` for the whole image**, so nothing has to know
  the target's size but `record_draws`.
- **Widgets ask `EventContext::is_over`**, which also answers for the release over a cut-away part.
- Demo 21 passes cancelled presses on to its hud now (a pinch begun on a button or a knob).

Checked on Windows, debug builds, no validation messages: demo 21 driven by a script with the real
mouse (a button cut in half hovered and clicked on both sides of the edge, the wheel under a still
pointer, scrolling while resizing, very small, minimized); demos 9, 11, 12, 13, 23, 28, 29 and 31 draw
the same numbers of nodes, calls and shadows as before, and those that stand still the same pixels.
With clips put into copies of the scene files of demos 11 and 28: an overlay whose first draw is
clipped is still wholly over the room, a clipped sign is cut in the mirror too, and a box clipped
away keeps its shadow.

Demo 26 at Heavy, release builds, four runs before and one after: the same draws on every camera
(3,939.8 a frame in 457.1 calls); `draw_items` 1.13 to 1.20 ms before and 1.05 now, sorting 0.21 to
0.23 and 0.23, packing 1.93 to 2.08 and 1.91.

Demo 21 walks all its letters now, where it hid whole lines before: in a debug build `draw_items`
takes 3.5 ms instead of 1.3. Long lists should still hide the rows out of view.

## What the C++ engine does

Nothing to port: the C++ feather and GuitarPrompter never set a scissor. GuitarPrompter's library
(`gp.library-LibraryView.cpp`) moves one node holding all its buttons, and its page is the height
of the whole view.

## What feather.rs has today

- `record_draws` (commandbuffers.rs) sets the scissor once, to the whole target. It is dynamic
  state in every pipeline, so no pipeline and no shader changes.
- `Scene::draw_items` walks the visible nodes for one camera, so it is called once for each target:
  the window, a texture scene, a mirror. `Scene::update_nodes` runs without a camera.
- **Widgets' nodes aren't nested.** `Hud::add` puts every widget's node directly under `UI root`,
  whatever layout the widget is in. A clip on a list's node therefore wouldn't reach the widgets
  in the list.
- **No call moves a node to another parent.** There are only `disconnect_node` and `remove_node`.
  Widgets do move between layouts.

## Proposal: the scene

### The API

```rust
/// A rectangle in a node's own X and Y (Y up, as the node's meshes), at its Z = 0.
pub struct ClipRect { pub min: Vec2, pub max: Vec2 }

impl Node {
    pub fn set_clip(&mut self, clip: Option<ClipRect>);
    pub fn get_clip(&self) -> Option<ClipRect>;
}

impl Scene {
    /// Whether a clip cuts `node` away at the pixel `(x, y)` of the active camera's image.
    pub fn is_clipped_at(&self, node: usize, x: f32, y: f32) -> bool;
}
```

In a scene file: `"clip": { "min": [0, -100], "max": [200, 0] }` on a node.

**Coordinates: the node's own**, through its global transform and the camera of the image being
drawn. The rectangle then follows the node, the window's size and the camera's units, and an app
changes it only when the view itself changes. To scroll, put the clip on a node that stands still
and move its child.

A rectangle with `min` beyond `max`, or with a number that isn't finite, is empty: nothing is drawn.

### Rotated nodes and perspective cameras

**The clip is the smallest upright rectangle of pixels around the clip's four corners as seen on
the screen.** For a node that isn't rotated, seen by an orthographic camera, that is the rectangle
itself. Otherwise it cuts too little, never too much. It changes smoothly as the node turns. A
part behind the camera is cut off before the corners are taken; a clip wholly behind it is empty.

### Where it is computed

In `draw_items`, during the walk, and **nothing is stored in the nodes**:

- The walk's stack carries, beside the node, the index of the clip it is under. Index 0 is the
  whole target. A node with a clip adds an entry: its rectangle in pixels, cut to its parent's.
- So a clip can't be left over from an old parent, and the same node gets the right pixels in each
  target. `update_nodes` doesn't change.
- `Culling` gets the target's size. Without `culling`, as in tests, nothing is clipped.
- `DrawItem` gets the rectangle in pixels, and `GpuDraw` a `scissor`.

### Pixels and rounding

An edge at `x` becomes the first pixel whose middle isn't before it: `ceil(x - 0.5 - 1/256)`.

- Each edge is rounded by itself, never the size. Two clips that share an edge get the same pixel,
  so there is no gap and no overlap.
- It is the GPU's own rule for triangles, so a background quad and a clip with the same rectangle
  end at the same pixel.
- The 1/256 covers a shared edge reached through two nodes' transforms, where one gives 100.5 and
  the other 100.49999. Halves are common (a scale of 1.5). The rule can still split such a pair at
  another fraction, in a range as narrow as the float error.

The rectangle is cut to the parent's, starting from the whole target, before it becomes a
`vk::Rect2D`. Offsets are then never negative and nothing overflows. A clip that covers the whole
target equals no clip, and is drawn together with unclipped nodes.

### What isn't drawn

- **An empty clip**: no node under it goes to the main pass, also with `set_culled(false)`.
- **Nodes wholly outside their clip** (the nice-to-have): each clip has its own `Frustum`, made
  from the view-projection narrowed to the clip's pixels. A clipped node is tested against it
  *instead of* the camera's, so it costs no extra test. Nodes with `set_culled(false)` are still
  drawn, and cut by the scissor.
- They count as `culled` in the statistics.

Each node of a long list is still visited. An app with thousands of rows should keep hiding rows
or make only those in view; that belongs to the scrolling area.

### Drawing together

| Place | Change |
|---|---|
| `repeated` in app.rs | also needs the same scissor as the group's draw |
| `takes_instance_of` | compares `scissor` |
| `differs_only_in_uniforms` | compares `scissor`, or the log would blame a uniform |
| `sort_for_rendering` | for instanced shaders, the clip comes last in the key of opaque items, so equal clips stay together |
| `repeated_draws` (the instancing hint) | counts per clip |

All of them compare pixels, not the node the clip came from. Transparent items keep their order, by
depth and then by hierarchy, so a list's glyphs stay next to each other.

### clear_depth

Two things make this simpler than it looks; both get a test or a check:

- `vkCmdClearAttachments` takes its own rectangle and isn't cut by the scissor. It keeps getting
  the whole target.
- Clipped-away nodes are left out before draws are made, and `clear_depth` is given afterwards to
  the first draw there is. If a scene has none left, nothing needs clearing for it, and the next
  scene clears for itself.

That step moves to a small function, so it can be tested without a GPU.

### Recording

`record_draws` remembers the scissor last set, at first the whole target, and sets another only
when a draw's differs. Without clips it makes the one call it makes today.

### Mirrors, scene textures, shadows, picking

- **Scene textures**: as the window, with their own size and camera.
- **Mirrors**: a clipped node is clipped in its reflection too, by the same rule through the
  mirror's camera. Mirrors need a perspective camera, so it is usually the rectangle around the
  corners. A glass that is itself clipped away still has its reflection drawn: wasted time, not a
  wrong picture.
- **Shadows aren't clipped.** A clip is about the camera's image, and the light has another. A
  caster cut away from the picture still casts its whole shadow, as one outside the view does.
- **Picking**: `Scene::pick` doesn't find what is cut away at that pixel; it goes on to what is seen
  there. `raycast` and `raycast_where` ignore clips, since their ray needn't be the camera's. An app
  that casts the camera's ray itself can call `is_clipped_at` in `accept`.

## Proposal: feather-ui

### The API

```rust
impl WidgetBase {
    /// Draws the widget and those it places only inside its rectangle (off by default).
    pub fn set_clips(&mut self, clips: bool);
    pub fn clips(&self) -> bool;
}

impl EventContext<'_> {
    /// Whether `(x, y)` is in the widget's rectangle and not cut away.
    pub fn is_over(&self, x: f32, y: f32) -> bool;
}
```

The widget's own nodes are cut too: demo 21's list draws its lines itself.

### Drawing

`Hud::arrange` passes the clip down in UI units: the parent's, cut to the widget's rectangle if it
clips. Since widgets' nodes aren't nested, **each widget's node gets its own `ClipRect`**, moved to
the node's corner. Widgets in one list end with the same pixels, so they are drawn together. Every
layout sets it again, or removes it, so a widget moved to another layout keeps nothing. The camera
takes care of the scale and the window's size.

The hud also keeps each widget's clip for the input.

### Input

- **Press and wheel**: `hit_in` skips a widget, and so its children, where its clip doesn't contain
  the point. What lies under the cut-away part gets it.
- **Hover**: a widget whose clip doesn't contain the pointer hears `mouse_move` at infinity, as
  `mouse_left` does today. Existing widgets go dark without a change.
- **Scrolled away under a still pointer**: the hud remembers where the pointer is, until
  `mouse_left`. After a layout, and with no press held, it tells the widgets again. So widgets can
  hear `mouse_move` without a movement, also in apps without clips, where hover becomes right after
  any layout.
- **A press begun inside** gets `mouse_drag` and `mouse_up` with the real position, as today: a
  scrollbar's knob needs it.
- **Releasing a button over its cut-away part isn't a click**, as releasing beside it isn't.
  `Button` and `Scrollbar` use `is_over` for their hover.
- A clip contains its left and top edges but not its right and bottom ones, so of two neighbours
  only one gets the point.

## Demo 21

- `ListView` clips. The code hiding lines and letters goes, and so do the remarks that there is no
  clipping.
- Some lines get a `Button`, a child of the list, that scrolls with it. Clicking marks the line.
  Half cut away at the edge, it can be clicked and lit only where it is seen.
- Its test, which now asks which lines are hidden, asks which are drawn (`draw_items`).

## Steps

1. **Scene**: `ClipRect`, the pixels (a new module, `clip.rs`), `draw_items`, scene files, `pick`.
2. **Drawing**: `scissor` in `GpuDraw`, drawing together, sorting, `record_draws`.
3. **feather-ui**: `set_clips`, `arrange`, input, `Button` and `Scrollbar`.
4. **Demo 21**.
5. **Checks** on Windows and, if it is connected, on the phone.
6. **Docs**: README (the scene, feather-ui, demo 21), scene-format.md, android-plan.md, "Clipping"
   out of missing-features-vs-cpp.md; this plan to `doc/archive`. Then commit and push.

## Tests

| What | Where |
|---|---|
| inherited, nested, removed, after `disconnect_node` | clip.rs, on `draw_items` |
| empty, outside the target, partly outside | clip.rs |
| neighbours sharing an edge, over many fractions and scales | clip.rs |
| rotated, perspective, partly behind the camera | clip.rs |
| another target size gives other pixels | clip.rs |
| nodes outside their clip left out; casters kept | scene.rs |
| together with equal clips, apart with different ones; sorting | commandbuffers.rs, scene.rs |
| `clear_depth` with the first draw clipped, left out, or none left | app.rs |
| `pick` past what is cut away | raycast.rs |
| press, hover and wheel inside and outside; a still pointer; a drag that leaves; a release on the cut-away part; another scale; a widget moved to another layout | feather-ui/tests.rs |
| half a button clicked | demo 21 |

The shortcut (`repeated`) needs a device. Its condition on the scissor is checked by demo 21's draw
count, unless it can be taken out into a function cheaply.

## Checks

Draw counts and pictures are taken **before the first change**, to compare with.

- Demo 21, debug build with the validation layers: scrolling, resizing, minimizing, the button at
  both edges.
- Demos with mirrors, scene textures and shadows look as before.
- The draws and draw calls of demos without clips are the same. Demo 26: the same draws, and
  `draw_items` and `sort` times within the spread between runs.
- On the phone: demo 21 by finger. If no phone is connected, the APK is built and this goes to
  android-plan.md as not checked.

## Risks

- **The cost for scenes without clips**: the walk's stack and `DrawItem` grow by a few bytes per
  node. Demo 26 tells.
- **Demo 21 draws and walks more nodes**: hiding a line skipped all its letters, and now each is
  tested. To be measured; about 80 lines should not show.
- **Hover after a layout** reaches apps without clips. An app's widget that takes `mouse_move` for a
  real movement would notice.

## Questions

1. **Are shadows left whole?** Proposed: yes.
2. **Is releasing a button over its cut-away part no click?** Proposed: no click.
3. **Is hover refreshed after every layout, also in huds without clips?** Proposed: yes, as it is
   wrong there today too. The other way: only where something clips.
4. **Does `set_clips` cut the widget's own drawing, not only its children?** Proposed: yes. A frame
   that should stick out goes on a widget around it.

## Not part of this

The scrolling area itself, dragging with a finger, round or rotated clips, and moving a node to
another parent.
