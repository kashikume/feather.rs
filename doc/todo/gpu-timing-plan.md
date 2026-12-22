# GPU time per pass: plan

The engine says where a frame's time goes on the CPU (`FrameStats::timings`) but nothing about the
GPU. Since the hierarchy traversal the GPU sets the frame rate at demo 26's Extreme on Windows
(see *Suggested order* in [engine-performance-improvements.md](engine-performance-improvements.md)),
and any application may meet the same question: which pass is the time spent in? The aim is an
answer in `FrameStats`, for every application, with no work on its side.

## What there is today

- **One command buffer a frame** (`record_command_buffer`), one per swapchain image, submitted
  once with the frame's fence. In it, in order: a shadow pass per scene that has a shadow light,
  the texture scenes' passes (each with its mipmap blits), then the main pass, which draws all of
  the window's scenes, the HUD included, and resolves MSAA.
- **Uploads** (`end_single_time_commands`) are submitted on their own, during `sync`.
- **`FrameTimings::wait`** is the only hint: it is large when the GPU or the display is the limit,
  without telling them apart or saying which pass.
- **Vulkan 1.0**, no query pools anywhere.

### What the devices support

| | timestamps on the graphics queue | valid bits | period |
| --- | --- | --- | --- |
| Laptop (Adreno X1-85, native driver) | yes | 48 | 52.08 ns |
| Galaxy S25 (Adreno 830) | not checked: no phone connected | | |

From `vulkaninfo`, 2026-12-22. A tick of 52 ns is far finer than needed. 48 bits wrap after about
170 days, which the difference of two values has to survive.

## The C++ engine

- `guitarprompter/contrib/feather` (OpenGL) has no GPU timing: no timer queries, and Tracy is used
  for CPU zones only (`ZoneScoped`), not its GPU zones.
- GuitarPrompter's `DrawingStats` counts frames in the last half second (fps), objects in the
  cache and drawn nodes, and prints them in its HUD.

So there is nothing to port. The Rust engine's `FrameStats` and HUD already cover `DrawingStats`.

## Proposal

### A. Timestamps between the passes

`vkCmdWriteTimestamp` (Vulkan 1.0) at the borders of the passes, all of them at
`BOTTOM_OF_PIPE`: one before the first pass, one after the shadow passes, one after the texture
passes, one after the main pass. A part's time is the difference of its two borders.

- **Why borders and one stage**: a timestamp at `BOTTOM_OF_PIPE` is written once everything before
  it has finished, in submission order. So the first one also waits for the previous frame, the
  parts don't overlap, and they add up to the total. A start at `TOP_OF_PIPE` would count the
  previous frame's work into this one.
- **Not inside a pass**: these GPUs draw in tiles, so a pass's draws aren't finished one after the
  other, and a timestamp between two scenes of the main pass would mean nothing. What the main
  pass spends its time on is found by turning things off (step 3), not with timestamps.

### B. Reading them without waiting

- A query pool with four queries per swapchain image, like the command buffers, created and
  destroyed with them. Reset at the start of the command buffer (outside a render pass).
- Read when the image comes round again: `render` has just waited for the fence of the frame that
  last used it, so the results are there. No `WAIT` flag; if they aren't ready, that frame has no
  GPU times. An image not drawn yet, or a swapchain just recreated, has none either.
- So the times are those of an earlier frame, usually two or three back. The documentation says
  so; for means over many frames it makes no difference.
- The differences are taken modulo the valid bits, then multiplied by `timestampPeriod`: a
  function of its own, tested without a GPU.

### C. What applications see

```rust
pub struct FrameStats {
    // ...
    /// Where an earlier frame's time went on the GPU. `None` when the GPU can't tell, and for
    /// the first frames.
    pub gpu: Option<GpuTimings>,
}

/// In seconds, in the order the GPU does it.
pub struct GpuTimings {
    pub shadows: f32,   // every scene's shadow pass
    pub textures: f32,  // the texture scenes, with their mipmaps
    pub main: f32,      // the window's scenes, with the MSAA resolve
}                       // and total(), scaled(), AddAssign, like FrameTimings
```

- The test app's HUD gets a line, `GPU ms: shadows 1.2  textures 0.4  main 14.8`, left out when
  there is none.
- Demo 26's reports get `gpu_ms`, and `tools/perf_note.py` a table of it when the reports have it.
- The engine's own once-a-second `debug` line gets the total.

### What can mislead

- **Main may include waiting for the display**: the frame waits for its swapchain image at the
  colour output stage, so when the display is the limit (Light at 120 Hz), *main* can be longer
  than the drawing. To be checked at Light; if so, documented.
- **Clocks**: a GPU with little to do runs slower, so its times grow. Compare runs under the same
  load.
- **The driver** may reorder or merge work around tile rendering. The check below decides whether
  the numbers can be trusted.
- **Uploads** aren't in any part.

## How it is checked

- **Unit tests**: ticks to seconds, the wrap at the valid bits, a device without timestamps,
  adding and scaling, the HUD's line and the report's fields.
- **The numbers make sense** (demo 26, Windows):
  - where the GPU is the limit (Extreme, Above), the total is close to the frame time;
  - shadows off: *shadows* is about zero; no texture scene: *textures* is about zero (demo 23
    has one);
  - MSAA off, or a smaller window: *main* falls, *shadows* doesn't.
- **Cost**: demo 26 with and without, both builds in turn in one session. Expected: nothing
  measurable.
- **Validation** clean in debug, also when the window is resized and minimized.
- **Galaxy S25**: the same, where it reports timestamps; without them the HUD has no line and
  nothing else changes.

## Steps

Each step is its own commit, with tests:

1. **Timestamps and `FrameStats::gpu`** (parts A, B and the struct), the HUD's line and the
   `debug` line. The checks above on Windows; support looked up on the phone.
2. **Reports**: `gpu_ms` in demo 26's, a table in `perf_note.py`; the cost measured.
3. **Find where the GPU's time goes** in demo 26 at Heavy and Extreme, on both devices: each of
   shadows, MSAA, extras, interiors, rooms and the window's size changed alone. A note in
   `doc/perf/`, and the order of the next improvements decided from it.

## Open questions (my proposed answer in bold)

1. **Always on, or asked for by the application?** **Always on** if step 2 finds no cost: numbers
   that need no setup are the ones people look at. Otherwise a `FeatherApp` method like
   `instancing()`.
2. **A time per scene** instead of one for all shadow passes and one for all texture scenes?
   **Not now**: demo 26 has one of each at most. The borders make it easy to add to `SceneStats`
   later.
3. **An answer to "is it the CPU or the GPU?"** in `FrameStats`? **Not now**: the HUD shows the
   GPU's total next to the frame time, which is enough to see it, and a rule that is right with
   vsync and changing clocks needs these numbers first.
4. **Tracy or another profiler** instead? **No**: it needs a separate program and a build made
   for it. RenderDoc and Snapdragon Profiler remain for looking inside the main pass.
