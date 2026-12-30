# City benchmark (demo 26): plan

> Archived on 2026-12-31: done, and measured since on Windows and the Galaxy S25: the notes are in
> [../perf/](../perf/), not in a `doc/performance.md`. What is left to check on the phone is in the
> open Android items ([../todo/android-plan.md](../todo/android-plan.md)).

Goal: a **standard load for measuring the engine**, built on demo 15's city: adjustable load,
repeatable runs with a report, switches for engine features, and scene parts that exercise the
paths listed in [engine-performance-improvements.md](../todo/engine-performance-improvements.md) and
[text-performance-improvements.md](../todo/text-performance-improvements.md). Every optimisation on
those lists says "Check: … in demo 15"; today each check needs temporary timers and a temporary
demo (see [../text-performance.md](../text-performance.md), *Setup*).

A **new demo, 26 "City benchmark"**, rather than demo 15 changed: demo 15 stays the showcase
it is; demo 26 uses the same assets and the same city code (demo 15's `CityAssetsDemo`, given
options), and adds the controls, the run and the new scene parts.

File references are relative to `apps/testapp/src/testapp/` unless they start with `crates/`.

## Status (2026-12-20)

Steps 1–6 and 8 are done; see the README's *The city benchmark* for how to use it. Still to do:

- **Step 7 on the Galaxy S25**: the APK's library builds (`cargo ndk -t arm64-v8a build -p
  testapp --lib`), but nothing was checked on the phone yet: the long-press menu, a run, the
  report under `files/bench`, and the baseline measurements for `doc/performance.md`.
- **Windows baseline** in `doc/performance.md`: one run so far (below), not yet written up.

Later (2026-12-21): the vehicles' interiors (`I`, on by default, see
[done-car-interiors-plan.md](done-car-interiors-plan.md)). With them on, Medium is no longer demo 15's city
and the numbers below aren't comparable; turn them off to compare. Likewise the buildings' rooms (`W`, on
by default, see [done-building-interiors-plan.md](done-building-interiors-plan.md)).

What changed from the plan:

- **The ground of a tiled city is built in code** (`demo_015_city/ground.rs`): the generated
  roads reach 55 m past their tile and the grass 600 m, and the intersections are textured by
  their position in the tile, so repeated tiles would z-fight where they overlap. With more
  than one tile, one roads mesh, one intersections mesh and one grass mesh cover the whole
  city, laid out as the generator lays out one tile; demo 15 still uses the generated ones.
- **The status is a panel of the demo's own** (a second scene, `overlay.rs`), at the top in
  the middle (clear of the test app's arrow buttons and its panel), not a line under the HUD's
  title. The menu replaces it while open.
- The extras' boards and billboards are dark-tinted metal (the `signal` texture has the traffic
  lights' lenses on it).
- `CityOptions::cars_per_tile_lane` counts cars per 360 m of lane, as the level table does.

First run (Windows, Snapdragon X Elite, release, 1280×960, Heavy, shadows 4096, culling on,
extras on, MSAA 4): Street 83 fps (p95 15.6 ms, collect 3.5 ms, 1,020 draws), Crossroads 95 fps,
Chase 87 fps, Above 31 fps (p95 41.5 ms, collect 11.6 ms, 4,403 draws). Extreme (25,000 nodes)
shows about 38 fps on the street.

## What the C++ engine and GuitarPrompter do

- **C++ feather**: only a count, `RenderingState::m_stats.nodesRendered`
  (`feather-RenderingState.h`, filled in `feather-RenderingBatcher.cpp`), reset every frame. No
  timers, no benchmark mode, no stress scene. feather.rs already has more: `FrameStats` with
  draws, culled, shadow draws, resources and `collect_time`, shown in the HUD
  (`testapp_hud.rs`).
- **GuitarPrompter**: nothing for performance testing.

Nothing to port; everything below is new.

## What demo 15 has

- A fixed load: 5×5 blocks (`BLOCKS`), the static city as a dozen merged meshes generated at
  build time by `tools/generate_demo_015_city_assets.py` (its own `BLOCKS = 5`), 6 cars per lane
  × 24 lanes = 144 cars, 5 people per block = 125 people (3 nodes each), 144 lamps × 2 discs.
- Four cameras switched by a tap: `Street`, `Crossroads`, `Chase`, `Above`.
- A shadow light following the camera, 4096² map (`SHADOW_MAP_SIZE`), every node casting
  shadows; frustum culling on (the engine's default).
- Time from `Demo::update(time)`, i.e. the wall clock; random placement from a fixed seed (2024).
- `Traffic::step` sorts every lane's cars by scanning all cars per lane: O(lanes × cars), fine
  for 144 cars, not for thousands (it would be the demo's cost, not the engine's).
- Demos get only the assets when created; they can't keep settings or write files, and keys
  don't reach them (`TestApp::on_key_pressed` handles only the arrows).

What the engine allows without changes:

- Shadow map size per frame (`ShadowLight::directional_snapped(.., map_size)`; `app.rs`
  recreates the map when the wanted size changes); shadows off with `set_shadow_light(None)`.
- Culling per node (`Node::set_culled`).
- MSAA only at start (`FeatherApp::render_settings`, "Read once, when the engine starts").
- The GPU's name isn't available to the app (only logged by `physicaldevice.rs`).

## Proposal

### 1. Demo 15's city with options

`CityAssetsDemo::with_options(assets, random, CityOptions { tiles, cars_per_km, people_per_block })`;
`CityAssetsDemo::new` gives today's city (1 tile, 6 cars per 360 m lane, 5 people per block),
so demo 15 doesn't change.

- **Tiles**: the static city (the `Static` node's children) repeated `tiles × tiles` times at an
  offset of `BLOCKS * PITCH` (250 m). Neighbouring tiles share their edge street, which is then
  drawn twice with identical vertices (same depth: no z-fighting with a `LESS` test). Streets,
  lanes, lamps and people are laid out over the whole city (`tiles * BLOCKS` blocks), so a
  shared street has one set of lanes and lamps. Tiling keeps the asset generator and the APK
  size unchanged, and gives many identical static nodes, which is what instancing (item 1 of
  the engine list) is for.
- Lanes get their own length (the city's width plus 110 m, 360 m for one tile) instead of
  `LANE_LENGTH`; cars per lane follow the length.
- `Traffic::step` groups the cars by lane once per step (O(cars log cars)).
- Cameras scale with the city: the `Street` route on the street nearest `75 m × tiles`, the
  `Above` circle and the `Chase` limits × tiles, the far plane × tiles.

### 2. Load levels

| | Light | Medium (demo 15) | Heavy | Extreme |
|---|---|---|---|---|
| City tiles | 1×1 | 1×1 | 2×2 | 3×3 |
| Cars per 360 m of lane | 3 | 6 | 12 | 14 |
| People per block | 2 | 5 | 12 | 20 |

Changing the level recreates the demo (same seed, settings kept): simpler than adding and
removing nodes in place, and the load time is measured on the way (see 5). The test app does
the recreating: the demo asks for it (`DemoAction::Recreate`, see 7).

### 3. Engine switches

Each one a setting of the demo, kept in `state.json`, written into the report:

- **Shadows**: off / 1024 / 2048 / 4096.
- **Frustum culling**: on / off (`set_culled(false)` on every node). Closes the "still to
  measure" item of the engine list: culling's gain on the Galaxy S25.
- **MSAA**: 1 / 4, for the whole app, applied at the next start (`TestApp::render_settings`
  reads `state.json`); the demo shows the samples in use and the ones for the next start.
- **Extras** (section 6): on / off. A switch rather than a part of the load levels, so that
  every level can be measured with and without them.
- Later, as the engine gets them: **instancing** on/off (item 1), so one run compares both.

### 4. Benchmark run

A run started from the demo (see 7), the same on every device:

- **Fixed time step**: the demo's own clock advances 1/60 s per frame during a run, whatever the
  wall clock does, so every run renders the same frames (a slow device just takes longer). The
  frame time measured is the real one (`std::time::Instant` between `update` calls).
- **Script**: 2 s warm-up, then each camera in turn for 10 s (`Street`, `Crossroads`, `Chase`,
  `Above`); the run starts from the demo's start time and `Chase` from a car picked the same
  way each time.
- **Measured per camera**: frame time mean, p50, p95, p99 and worst; FPS; mean `collect_time`;
  mean draws, culled and shadow draws (from `on_frame_stats`, passed to the demo by a new
  `Demo::on_frame_stats`); mean time of the demo's own update (simulation and placing nodes),
  so it can be told apart from the engine's work.
- **Report**: shown on screen at the end, logged, and written as JSON to the app storage
  (`bench/<unix time>_<level>.json`) with the OS, build profile, window size, load level,
  switches, node counts and load time. The demo asks the test app to write it
  (`DemoAction::WriteJson`). On Android it is fetched with `run-as` as in `doc/android.md`,
  *Storage*.
- **Frame-time graph**: the last 120 frames as bars, on outside runs too: hitches show at once
  (pipelines rebuilt after a resize or F9, item 2 of the engine list).

### 5. Load time

Time from the start of the demo's creation to its first update, split into loading the scene
file (meshes, textures, shaders) and building the nodes; shown on screen and written in the
report. The check for the pipeline cache (item 3) and fewer allocations and waits on upload
(item 10).

### 6. More scene parts (extras), each for a path on the optimisation lists

1. **Street furniture as separate nodes**: benches, bins and street lamps (built from cuboids
   with `MeshBuilderCuboid`, textured from the city atlas) along every block's sidewalks:
   hundreds to thousands of identical static nodes. The per-node cost alone (items 1, 7, 8).
2. **Blinking billboards**: panels on poles on the sidewalks whose `emissive` changes every
   frame: many nodes with changing uniforms. Uniform packing and descriptor set lookups
   (items 4, 5). Later (2026-12-21) they show pictures, screenshots of other demos,
   and their brightness changes every frame instead of their colour
   ([done-billboard-images-plan.md](done-billboard-images-plan.md)).

Later (2026-12-21) the people walk on bones (11 parts and a root each, posed by clips every
frame), and the extras add people standing and talking, waiting in the shelters, and walkers
stopping at the shop windows ([done-walking-people-plan.md](done-walking-people-plan.md)): a load of its
own, many more nodes and draws and the engine's animation path; Heavy went from 45 to 24 fps.
3. **Glass bus shelters**: transparent panels (the city shader gets a `transparency` uniform,
   0 by default, so demo 15 looks the same). Sorting transparent items (item 6).
4. **Departure boards**: a one-mesh text on every shelter, counting down every second. The GPU
   waits when changing text
   ([text-performance-improvements.md](../todo/text-performance-improvements.md), item 1). The font and
   text shader are demo 9's, added to the scene in code.
5. **Cars coming and going**: a car leaving the end of its lane gets a new node (the old one
   removed) instead of only being moved back. `remove_node`, `ObjDB::remove` (item 9),
   allocations.

### 7. Test app support

- `DemoInfo::create` gets a `DemoContext`: the assets, the demo's stored settings (JSON) and the
  MSAA samples in use and for the next start.
- `Demo::settings()` (JSON, saved under the demo's number in `state.json`'s `demo_settings`),
  `Demo::on_key_pressed` (keys the test app doesn't use), `Demo::on_frame_stats`,
  `Demo::take_actions()` → `DemoAction::{Recreate, WriteJson { name, json }, SetMsaa(samples)}`.

### 8. Controls

- **Keys** (Windows): `L` next load level, `B` start / stop a run, `S` next shadow setting,
  `C` culling, `X` extras, `M` MSAA (next start).
- **Touch** (Android): a tap still switches cameras; a long press (0.6 s, without moving) opens a
  menu with the same settings and a "Run benchmark" button (feather-ui buttons in the demo's
  own HUD scene, `testapp_hud_scene.json`); a tap outside it closes it.
- A status line under the HUD title shows the level, switches, load time and, during a run, its
  progress; after a run, the report's summary.

## Steps

1. Test app support (section 7); tests.
2. Demo 15's city with options (section 1), demo 15 unchanged; faster `Traffic::step`; tests.
3. Demo 26: load levels, switches, settings, keys, status line.
4. Frame-time graph, load time, benchmark run and report. Tests for the statistics and the
   report.
5. Extras (section 6).
6. Touch menu.
7. Measure on Windows and the Galaxy S25: every load level with default switches, then Heavy
   with each switch; results in `doc/performance.md` as the baseline for the optimisation
   lists.
8. Docs: README (demo table, keys), `doc/android.md` (fetching reports), tutorial.

## Decisions

- A new demo 26 sharing demo 15's code and assets; demo 15 unchanged.
- Tiling, not a bigger generated city.
- Report in the HUD, the log and a JSON file.
- Long-press menu on Android.
- Fixed time step during a run.
- All five extras, behind one switch.
