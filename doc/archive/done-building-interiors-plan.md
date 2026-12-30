# Plan: see-through building windows with rooms behind them (demo 26)

> Archived on 2026-12-31: done. Its check on the phone is in the open Android items
> ([../todo/android-plan.md](../todo/android-plan.md)).

Demo 26 (city benchmark) gets building windows you can see into: behind every pane a room
(an office, a flat, a shop on the ground floor, ...), different from window to window, some lit,
some with blinds down. Demo 15 keeps its buildings as they are, as for the car interiors
([done-car-interiors-plan.md](done-car-interiors-plan.md)).

File references are relative to `apps/testapp/src/testapp/` unless they start with `tools/`,
`crates/` or `apps/`.

## Decisions (2026-12-21)

1. **Interior mapping (B) in every window, and real rooms (A) for a few shops** on the ground
   floor along the Street camera's routes, behind transparent shop windows, with a shopkeeper.
2. Every window of every building.
3. Day only, with some rooms lit.
4. A switch of its own, `W` (both B and A), on by default.
5. The seven room types below.

## Status (2026-12-21)

Steps 1–4 done; on Windows checked (Medium and Heavy, every camera: rooms in perspective moving
as the camera passes, ground-floor shops, the real shops through their glass; the debug build
gives no validation errors from this), the Android library builds; the phone check is still to
do, with the rest of demo 26's.

What changed from the proposal:

- The frame comes from a texture of its own per style, `<style>_window.png` (the frame's
  colour, alpha the frame's coverage), covering only the window opening; the rooms are
  `rooms.png` (5 faces × 7 room types, 128 px a face), and the shops `shop.png` (16 swatches);
  all in demo 15's city atlas (as `vehicle_interior.png`), so demo 15's meshes don't change.
- The window shader uses the city shader's vertex shader; its own fragment shader takes the
  window opening, how many rooms are offices (glass 85 %, concrete 60 %, stone 25 %, brick
  15 %), the reflectivity, the room depth (4 m), the distance past which rooms aren't traced
  (160 m) and the rooms' average colour as material uniforms.
- The room is picked from a hash of the bay's corner in the world, so every tile has its own
  rooms; lit: 20 % of the flats, 30 % of offices, 80 % of shops; blinds on 25 %.
- The real shops (about 22 a tile, `SHOP_SHARE` in the generator) face the streets 25 m and 75 m
  from a tile's middle, as the Street camera's routes do with one tile and with more; not at a
  building's corner. About 2,400 triangles each (goods as boxes): 53,000 a tile. The shops are
  lit by brighter sky and ground colours set on their node.
- The concrete style's panes (as wide as the bay) are a hair narrower than the bay in the
  windows meshes, so the shader finds the bay from the texture coordinates.

Measured (Windows, Snapdragon X Elite, release, 1280×960, shadows 4096, culling on, extras on,
interiors on, MSAA 1), rooms off → on:

| Level  | Nodes           | Street    | Crossroads | Chase     | Above     | All, p95       |
| ------ | --------------- | --------- | ---------- | --------- | --------- | -------------- |
| Medium | 2,416 → 2,488   | 120 → 120 | 120 → 120  | 120 → 120 | 114 → 102 | 10.7 → 11.6 ms |
| Heavy  | 13,450 → 13,738 | 69 → 65   | 90 → 87    | 64 → 61   | 25 → 24   | 40.8 → 43.1 ms |

(fps per camera; Medium is held at the display's 120 Hz.) The cost is mostly per pixel: about
5 % of the frame rate on Heavy, 10 % above the city on Medium, where the windows fill the
screen; few more nodes (4 windows nodes, the shops, their glass and 22 shopkeepers a tile).

### Corner rooms (2026-12-21)

The user saw different rooms through the two windows of a building's corner and asked for corner
rooms in 3D. Now:

- The generator marks the corner bays' panes in the whole part of their texture coordinate `u`
  (it was the bay's number, which the shader didn't use): 1 when the building's corner is on the
  bay's left (seen from outside), 2 on its right; only when both windows round the corner, in
  the same floor, can be seen (a block's buildings touch, and a window inside a neighbour is
  hidden: `Rooms.hidden`, so a block's buildings are made after it is laid out, in the same
  order). Pane edges at 0.001 and 0.999 of the bay (the OBJ keeps three decimals). About 3,000
  corner panes a tile in pairs; demo 15's meshes don't change.
- The window shader (`windowDepth`, the pane's set-back, is a new material uniform) traces a
  corner room in a frame both windows share: from where the two panes' planes meet, `bay -
  set-back` each way, as high as the floor. Its faces: the two inner walls (back and side
  textures, the same face from either window), floor, ceiling, and the two pane walls, in which
  the other window shows the sky (and its blinds, if down); the furniture card stands along the
  wall across from the left-corner window. The room's type, colours, light and blinds come from
  a hash of the frame's corner, so both windows show the same; no mirroring.
- Checked: a script replicating the frames gives the same room coordinates from both windows;
  on Windows (debug, Medium) a brick building's corner from both sides shows one room with the
  other window and the sky in its side wall; no validation errors. A test checks the panes come
  in pairs round the corners. The Android library builds.

## How the buildings are made today

- `tools/generate_demo_015_city_assets.py`, `facade_wall`: every building is four walls (and a
  roof), hollow inside, built a bay (3 m) and a floor (3.5 m) at a time. Each bay and floor has
  a window opening: the wall around it, **the pane set back into the wall** (4–20 cm, per
  style) and four reveals. All the buildings of one style are **one mesh**
  (`city_<style>_facade.obj`) in one node; four styles: glass, brick, concrete, stone.
- The pane's glass is **painted** into the style's texture (`glass_facade.png`, ...): a sky
  gradient with streaks, with the frame and mullions around it (alpha 0; the wall has alpha 1).
  The shader adds sky reflections (`reflectivity` 0.55 for glass, 0.12 for the others).
- Texture coordinates: `u` = the bay's number along the wall plus the position in the bay, `v`
  = the floor's number from the top plus the position in the floor. `WINDOWS` in the generator
  gives each style's window opening within a bay and floor.
- **About 19,200 windows per tile** (glass 6,700, brick 4,600, stone 4,300, concrete 3,600);
  Heavy has 4 tiles (77,000 windows), Extreme 9 (173,000).

Neither the C++ feather nor GuitarPrompter has anything like this: nothing to port.

## The choice: rooms as geometry, or drawn by the shader

**A. Rooms as geometry.** Behind each pane a box of 5 faces with a few pieces of furniture, and
a transparent pane. About 60 triangles a room: 1.2 M triangles per tile, 10 M on Extreme; and
the panes become transparent, so all of a style's windows (one node) are blended. Real depth,
real parallax, but a lot of geometry for rooms mostly seen from the street at a glance.

**B. Interior mapping (recommended).** The standard technique for this (used in city games):
the pane stays opaque and flat, and its **fragment shader traces a ray from the camera into a
virtual room box behind it** (as wide as the bay, as high as the floor, a few metres deep),
finds which of the room's faces the ray meets (back wall, side walls, floor, ceiling) and where,
and samples that face from a texture of rooms. It looks like a real room with correct
perspective as the camera moves, and costs **no geometry and no nodes**: only fragment-shader
work on the panes. For the benchmark it is a new kind of load (fragment-bound, heavier the more
window the screen shows), where the car interiors added nodes and transparent draws.

The rest of this plan is B everywhere, and A for a few shops (see *Shops* below).

## Proposal (B)

### Assets (generator)

1. **Panes in meshes of their own.** `facade_wall` also writes, for demo 26, each style's
   facade without the panes (`city_<style>_facade_open.obj`) and the panes alone
   (`city_<style>_windows.obj`); the texture coordinates as now, so the shader knows the bay
   and floor (`floor(uv)`) and the place in the window (`fract(uv)` against the style's window
   rectangle). Demo 15's `city_<style>_facade.obj` stays unchanged.
2. **A glass mask per style**: which pixels of the window are glass (not frame or mullion). In
   the alpha of a small `<style>_window.png` (the frame's colour, glass alpha 0) in the city
   atlas, so the shader draws the frame from it and the room where it is glass.
3. **A texture of rooms**, `rooms.png` (in the city atlas), painted in code like the other
   textures: for each room type its back wall, a side wall, the floor and the ceiling, and a
   **furniture layer** (a card with alpha halfway into the room, for depth: desks and screens,
   a sofa and a lamp, shelves). Room types:
   - office (desks, monitors, ceiling panels),
   - living room (sofa, picture, rug, floor lamp),
   - bedroom (bed, wardrobe),
   - kitchen (cabinets, table),
   - stairwell or corridor (plain, doors),
   - empty, unlit (dark, for variety),
   - shop (ground floor only: shelves, a counter, a bright ceiling).

### The window shader

`demo_026_city_window_shader` (vertex and fragment), with the city shader's lighting, fog and
shadows for the frame:

- **The room.** The facade's frame from the normal (`tangent = up × normal`); the room box
  behind the pane: the bay's width (3 m), the floor's height (3.5 m), `roomDepth` deep (4 m, a
  uniform). The ray from the camera, in the room's frame, meets the nearest of its five faces;
  the face and the point give the texture coordinates in the room type's square. The furniture
  card halfway in is met first if its alpha is not 0.
- **Which room.** A hash of the window's cell (the building's position from the world position,
  the bay and floor from `floor(uv)`, the tile) picks the room type (shops on the ground floor
  only, offices more often in glass towers, flats in brick and stone), its colours (a tint for
  walls and floor), mirrored or not, and whether it is **lit** (warm light added, 20 %) and
  whether **blinds** cover part of it (25 %: a blind down to a random height, drawn on the
  glass).
- **The glass.** The room is darkened (glass and a room seen from bright day are darker than
  outside), then the sky reflection is mixed in by the Fresnel term as now, so windows seen at a
  grazing angle still mostly reflect, and those faced look into the room. The style's tint
  (the glass towers' blue-green) stays.
- **Mipmaps and far windows.** Far away the room shrinks to a few pixels: past a distance (a
  uniform, ~150 m) the shader fades to the room's average colour, which also saves work.

Its material per style: `<style>_windows` (the style's window texture, the rooms texture, the
style's reflectivity and tint). Shadows as now (the panes cast and receive).

### Shops (A)

On the ground floor of the buildings facing the streets the Street camera drives along (local
±25 m and ±75 m: Medium's route is on ±75, Heavy's and Extreme's on tiles' ±25), about 16
windows per tile become shops with real geometry instead of an interior-mapped pane:

- the generator leaves their panes out of the `_windows` meshes and writes them into
  `city_shop_glass.obj` (drawn transparent, one node per tile), and a room behind each, 5 m
  deep: floor, walls and ceiling facing inwards, shelves along the walls with products (small
  boxes in many colours), a counter with a till, light panels in the ceiling (`city_shops.obj`,
  one node per tile, a texture of swatches);
- `city_shops.json` lists each shop's place and facing; the demo puts a shopkeeper (the
  pavement people's body and legs, standing) behind each counter.

### Demo 26

- A new switch **`W`** (windows), in the menu, the settings, the status and the report
  (`windows: true/false`), **on by default**; off: demo 15's facades, so runs compare.
- `CityOptions::window_rooms` (or one `interiors` setting for both cars and buildings, see the
  questions). With it the static city uses the `_facade_open` meshes plus the `_windows` ones,
  per tile like the rest.
- Demo 26's scene file (generator) gets the new meshes, textures, shader and materials.

### Cost

No more nodes or draws per tile than 4 (one windows node per style). The cost is per pixel of
window on screen: a ray-box test and two or three texture reads instead of one. On the Street
camera windows fill much of the screen; Above shows many small ones (where the far fade helps).
On the phone this is where it should show. The first runs with `W` on and off, on Windows and
the Galaxy S25, go into the plan.

### Checking

- Tests: the scene has the windows meshes and materials; with `W` off the facades are demo
  15's; the switch is kept and reported.
- The generator prints the windows per style (about 19,200 per tile).
- Windows: screenshots from the Street camera (rooms in perspective, moving correctly as the
  camera passes; ground-floor shops), up close and from afar (no shimmering, the fade), glass
  towers; no validation errors; runs on Medium and Heavy with `W` on and off.
- Android: the library builds; the phone with the rest of demo 26's checks (fragment cost).

## Steps

1. Generator: panes split out (`_facade_open`, `_windows`), the window textures with the glass
   mask, the rooms texture; demo 26's scene file.
2. The window shader: room box and ray, room types from the hash, furniture layer, lights and
   blinds, glass and reflection, far fade.
3. Demo 26: the static city with the windows (option), switch `W`, menu, settings, report.
4. Tests; Windows checks and runs; doc (README, this plan's status, the benchmark plan's note).
