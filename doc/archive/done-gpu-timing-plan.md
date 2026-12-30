# GPU time per pass: plan

> Archived on 2026-12-31: done. Its check on the phone is in the open Android items
> ([../todo/android-plan.md](../todo/android-plan.md)).

The engine says where a frame's time goes on the CPU (`FrameStats::timings`) but nothing about the
GPU. After the hierarchy traversal the GPU seemed to set the frame rate at demo 26's Extreme on
Windows, which step 2 showed to be wrong
(see item 13 of [done-engine-performance-improvements.md](done-engine-performance-improvements.md)),
and any application may meet the same question: which pass is the time spent in? The aim is an
answer in `FrameStats`, for every application, with no work on its side.

**Status**: all three steps are done on Windows (see *What step 1 found*, *What step 2 found* and
*What step 3 found*), and so is the fix step 3 found. On the phone the times are
there and the fix works ([measured](../perf/2026-12-22_1644_5c76864.md)); where its GPU's time goes, part by part, isn't
measured.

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
| Galaxy S25 (Adreno 830) | yes (demo 26's reports have the times) | not read | not read |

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
  parts add up to the total (but see *What step 1 found*: they aren't what each pass costs). A start at `TOP_OF_PIPE` would count the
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

### What step 1 found

Windows (Adreno X1-85), demo 26, release; temporary code, removed.

- **The total can be trusted.** With the GPU left idle before each frame, the time from the submit
  to its fence was 0.3-0.5 ms longer than the timestamps' total, at 4 ms as at 49 ms.
- **The parts aren't what each pass costs.** Extreme, the GPU idle before each frame, ms:

  | | shadows | the same shadow pass again | main | total |
  | --- | --- | --- | --- | --- |
  | as it is | 8.3 | | 10.7 | 19.0 |
  | shadow pass recorded twice | 8.3 | 7.5 | 3.6 | 19.5 |

  A second shadow pass costs almost nothing in total: *main* gets shorter by as much. With
  shadows off, *main* gets longer and the total hardly changes (Light: 4.0 and 3.6-3.9). The
  likely reason: the GPU processes the main pass's vertices while it draws the shadow passes, and
  *main* is only what is left after them. MSAA off took about 3 ms of *main*, and a smaller window
  nothing that could be seen, which fits a main pass limited by its vertices. So step 3 has to
  compare totals with things turned off, not read the parts.
- **The clock matters more than expected**: the same view took 19 ms in one session and 42 ms in
  another a few minutes earlier. Only runs in turn can be compared.
- **Main doesn't include waiting for the display** at Light: 2.0 ms of a 9 ms frame.
- **Is the GPU the limit at Extreme?** Not by itself: about 31 ms of a 52 ms frame, next to about
  35 ms of CPU work (*wait* and the waiting in *sync* left out). These are the once-a-second
  `debug` lines, single frames; step 2's means are needed to say more.
- **Minimizing the window ended the program**, before this step too: a frame drawn before winit
  said so made a swapchain of 0x0. Fixed on its own.

### What step 2 found

Windows, demo 26, release, whole runs; the same code with the timer and with it turned off, in
turn (off, on, on, off; Extreme off, on).

- **No cost that can be measured**, so the timer is always on (open question 1):

  | fps | off | on |
  | --- | --- | --- |
  | Light | 105.0, 94.4 | 100.5, 100.3 |
  | Medium | 101.8, 95.6 | 101.5 |
  | Heavy | 36.0, 35.1 | 36.1, 34.5 |
  | Extreme | 14.2 | 14.2 |

  Two runs of one build differ by up to 11 %, so a cost of a few percent at Light or Medium
  wouldn't show.
- **One run didn't finish**: the first Medium run with the timer hadn't written its report after
  300 s and was stopped. Its log was lost, so the reason isn't known; a minimized window or a
  key that stops the run would look the same. 20 starts and 9 whole Medium runs after it, all
  with the timer, went through with no error. If it happens again, keep the log.
  **Explained since, for two later runs** (2026-12-22, one in the
  [note](../perf/2026-12-22_1800_6601a6e.md), one of 26 runs with a watchdog in the engine): the
  program didn't hang. Their logs show the demo created a second time, without a run, and the
  watchdog saw frames going on for the whole 200 s. The demo's window takes the focus when it
  starts, and `W`, `I`, `X` or `L` typed then changes a setting, which creates the demo again and
  drops the run without a word. `W` posted to the window gives the same log and no report. Which key
  it was in those runs isn't recorded. This first run's log is lost, so for it the same is only likely.
  **Fixed**: during a run the demo ignores every key but `B`, and a run that ends with the demo
  (another demo, a setting changed in the menu) is logged as dropped.
- **The GPU isn't the limit at Extreme**: 34 ms of a 70 ms frame, next to 52 ms of CPU work.
- **The GPU and half of the CPU's work take turns.** Where the CPU waits, the frame is as long as
  the GPU's time plus the CPU's work after *wait* (draw items to present), to about 1-4 ms:

  | ms | GPU | CPU after *wait* | together | frame |
  | --- | --- | --- | --- | --- |
  | Extreme, all | 33.9 | 33.0 | 67.0 | 70.3 |
  | Extreme, Above | 58.8 | 75.9 | 134.6 | 137.9 |
  | Heavy, all | 15.4 | 11.1 | 26.4 | 27.7 |
  | Light, Above | 9.1 | 4.0 | 13.1 | 13.9 |

  So the CPU seems to start collecting a frame's draws only when the GPU has finished the frame
  before, though two frames may be in flight. That would also explain why freezing the texts
  only moved the time from *sync* to *wait*. If the two overlapped, Extreme could come near its
  52 ms of CPU work. The cause isn't known (which wait it is: the frame's fence, the image, or
  the image's fence): step 3 starts there, as it would help every application.

### What step 3 found

All of it, with the numbers: [../perf/2026-12-22_1247_f184d1d.md](../perf/2026-12-22_1247_f184d1d.md).

- **Each frame waits for the GPU to finish the one before**, because of a mistake: the fence kept
  for a swapchain image (`images_in_flight`) has been reused by the previous frame by the time the
  image comes round, with three images and two fences. Not waiting for it cut the frame by about
  30 % at Extreme's Above camera when no text changes.
- **The GPU's time has no single large part** there: shadows 8-9 ms of about 58, the other
  features less or within the noise, and the window's size no difference.

**The fix**, done ([../perf/2026-12-22_1313_48072d3.md](../perf/2026-12-22_1313_48072d3.md): Heavy +57 %, Extreme
+41 % when no text changes; Heavy +24 % in demo 26 as it is): keep with each image the number of the frame last drawn to it, and wait only
if that frame is still in flight. The rule as a function of its own, tested for 2 to 5 images;
validation clean (what belongs to an image, its command buffer, uniforms and queries, must not be
in use); demo 26 before and after, the builds in turn. Synchronization validation also found that
the main pass has to wait for the previous frame's writes to the shared colour and depth images,
which the old wait had hidden.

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
3. **Find what makes the GPU and the CPU take turns** (*What step 2 found*): *wait* split into its
   three waits, and how many images the swapchain has. Then **where the GPU's time goes** in
   demo 26 at Heavy and Extreme, on both devices: each of shadows, MSAA, extras, interiors, rooms and the window's size changed alone. A note in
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
