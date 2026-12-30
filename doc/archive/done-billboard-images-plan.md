# Plan: billboards showing pictures (demo 26)

> Archived on 2026-12-31: done. Its check on the phone is in the open Android items
> ([../todo/android-plan.md](../todo/android-plan.md)).

Demo 26's billboards (one of the extras, `X`) are panels on poles on the sidewalks whose colour
changes every frame and which blink: plain colour, nothing on them. They should show pictures
instead: screenshots of the other demos, as adverts.

File references are relative to `apps/testapp/src/testapp/` unless they start with `tools/`,
`crates/`, `apps/` or `doc/`.

## Decisions (2026-12-21)

The proposals below, all: screenshots (no live screens), the 12 demos listed, pictures changing
every 6–10 s, backlit with the blinking kept as brightness, `H` kept in the test app.

## Status (2026-12-21)

Steps 1–4 done; on Windows checked (Street and Crossroads cameras: pictures the right way up on
both sides, changing; the debug build gives no validation errors or warnings), the Android
library builds; the phone check is still to do, with the rest of demo 26's.

What changed from the proposal:

- The billboards' shader and material are made in code (`extras.rs`), not in demo 26's scene
  file: the extras are also built on demo 15's scene file (vehicles' interiors and rooms both
  off). The picture is in the city atlas, which both scene files share.
- The picture is a mesh of its own (both sides, a little in front of the panel), a second node
  on the panel's place; the panel stays the dark `metal` cuboid as the frame. So a billboard is
  three nodes (pole, panel, picture) instead of two.
- The panel's own colour no longer changes; the picture's `slide`, `next`, `blend` and
  `brightness` are set every frame instead (four uniforms per billboard instead of one).
- Each billboard's order and period come from its phase (one random number, as before), so the
  rest of the extras are placed as before.
- Not measured against earlier runs yet (the last runs were made with MSAA 1, the app now
  starts with what `state.json` says).

## How the billboards are made today

- `demo_026_city_benchmark/extras.rs`: per block side, a pole and a panel (cuboids made in code,
  2.4 × 1.5 m, 16 cm thick), `metal` material (the city's `Lit` shader) tinted nearly black;
  one per block side: 100 billboards on Medium, 400 on Heavy, 900 on Extreme.
- `Extras::update` sets each panel's `emissive` every frame (a hue going round, off 15 % of the
  time): the point is to load the path of **uniforms changing every frame** (plan:
  `doc/archive/done-city-benchmark-plan.md`, *Blinking billboards*). That stays.

Neither the C++ feather nor GuitarPrompter has billboards, screenshots or anything to port. The
engine already has what's needed: atlases with several images, materials with textures; and
scene textures (a scene drawn into a texture every frame, demos 23 and 24) for the live option
below.

## Proposal

### The pictures

- **Screenshots of 12 demos** (the ones that look best small: 0 room, 6 vases, 8 spider,
  10 crawl, 13 shadows, 14 city, 16 balls, 17 vases with shadows, 20 animation, 22 tennis ball,
  23 drive-in, 25 zoom), 512 × 320 (the panel's 16:10), **without the HUD**, in one image
  `billboards.png` (a 4 × 3 grid, 2048 × 960) in the city atlas, as `apps/testapp/atlases/
  images/city/billboards.png`.
- **How they are taken, repeatably:** a key in the test app, `H`, hides the HUD and the side
  arrows (useful anyway, for screenshots); `tools/capture_billboards.ps1` starts the test app
  on each demo, waits a few seconds, presses `H`, captures the window's drawing area, closes it,
  and `tools/make_billboards.py` crops, scales and puts them in the grid. Both documented in the
  README; the PNG is committed, so the build doesn't need them.

### The billboards

- **The panel**: a mesh with a frame (the dark metal, as now) and a picture face on both sides
  (texture coordinates over one cell of the grid), instead of the cuboid.
- **A shader of its own** for the picture face (`demo_026_city_billboard_shader.frag`, on the
  city vertex shader): the picture lit from behind (its colours as light, not lit by the sun,
  as a backlit advert), with the city's fog. Uniforms per node:
  - `slide` (which picture) and `next` and `blend` (the next one, sliding or fading in): each
    billboard shows a picture for 6–10 s, then changes to another, each with its own order;
  - `brightness`, changed every frame (a slow pulse, and off for a moment now and then, as the
    blinking now): **uniforms still change every frame on every billboard**, so the benchmark's
    load stays.
- The frame keeps the `metal` material: two nodes per panel, as one now.

### Optional: live screens (scene textures)

A few billboards (e.g. 4 per tile, at the crossings the cameras see) could show **another demo
live**, drawn into a scene texture every frame, as the drive-in's screen: a real load for the
benchmark (a render pass, a scene and its mipmaps per screen), but a big one, and the demos
would have to run inside demo 26 (their scenes and updates). A switch of its own if so.

### Checking

- Tests: the billboards have the picture material and a slide in range; their uniforms change
  between frames; the slides change after 10 s.
- Windows: screenshots from the Street and Crossroads cameras (pictures readable, right way up,
  not mirrored on the back; changing); no validation errors; a run on Medium and Heavy with
  extras on, against the last ones.
- Android: the library builds; the phone with the rest of demo 26's checks.

## Steps

1. `H` in the test app (HUD and arrows hidden), the capture script and `make_billboards.py`;
   take the 12 screenshots; `billboards.png` in the city atlas.
2. The panel mesh and the billboard shader; materials in demo 26's scene file.
3. `Extras`: the picture nodes, slides and their changes, brightness every frame.
4. Tests, checks, README and the benchmark plan's note.

## Open questions (my proposed answer in bold)

1. **Screenshots (static pictures)**, or also a few **live screens** with demos drawn into
   scene textures (heavier, a load of its own)?
2. **The 12 demos above**, or others?
3. **Pictures changing every 6–10 s** (slide or fade), or one picture per billboard for good?
4. **Backlit** (bright, as an advert lit from behind; the blinking kept as its brightness), or
   **printed** (lit by the sun like a poster, no blinking)?
5. **`H` hides the HUD** in every demo (kept as a feature of the test app), or only for taking
   the pictures?
