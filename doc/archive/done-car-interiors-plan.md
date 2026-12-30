# Plan: cars with see-through windows and an interior (demo 26)

> Archived on 2026-12-31: done. Its check on the phone is in the open Android items
> ([../todo/android-plan.md](../todo/android-plan.md)).

Demo 26 (city benchmark) gets vehicles whose windows you can see through, with a full interior
behind them: seats, a dashboard, a steering wheel, door panels, a driver and passengers, and
glass in several configurations (clear, tinted, privacy rear windows, ...). Demo 15 and the
drive-in demos (23, 24) keep today's vehicles.

File references are relative to `apps/testapp/src/testapp/` unless they start with `tools/`,
`crates/` or `apps/`.

## Decisions (2026-12-21)

1. **Only demo 26.** Demos 15, 23 and 24 keep `city_<name>.obj` as it is; the new meshes are
   written next to them, under names of their own.
2. **A full interior, a driver and passengers**, in the bus too.
3. **Glass in different configurations**, picked per car.
4. (Not answered; kept as proposed) **a switch in demo 26** for the interiors, to measure
   their cost.
5. **Low-poly people inside** (about 900 triangles each).
6. **Interiors on by default**, at every level.
7. **Glass configuration random per car.**

## Status (2026-12-21)

Steps 1–6 done; on Windows checked (Light to Extreme, the Chase and Street cameras looking into
cars, no validation errors), the Android library builds; the phone check is still to do, with
the rest of demo 26's.

What changed from the proposal:

- The interior has a texture of its own, `vehicle_interior.png` (8 swatches, the upholstery and
  glass ones tinted per car), added to demo 15's city atlas, instead of growing `vehicles.png`:
  so demo 15's vehicle meshes and texture stay byte for byte as they were.
- The interior's widths (floor, dashboard, walls, seats) are measured from the body (rays from
  the middle to its faces), as the bodies narrow towards the front and the top; the cargo
  bulkheads go up to the body where it is lower than the roof (the pickup's bed).
- The seated people are about 1,000 triangles each (ellipsoids of 8 × 5), not 900.
- Seat colours too are picked per car (6 for cars and vans, 2 for the bus).
- With `I` off the cars come from demo 15's scene file, exactly as before.

Measured (Windows, Snapdragon X Elite, release, 1280×960, shadows 4096, culling on, extras on,
MSAA 4), interiors off → on:

| Level  | Nodes          | Street     | Crossroads | Chase     | Above     | All, p95        |
| ------ | -------------- | ---------- | ---------- | --------- | --------- | --------------- |
| Medium | 1,630 → 2,416  | 120 → 120  | 120 → 120  | 120 → 120 | 119 → 104 | 11.2 → 12.9 ms  |
| Heavy  | 8,711 → 13,450 | 90 → 65    | 103 → 84   | 95 → 58   | 34 → 24   | 29.9 → 43.3 ms  |

(fps per camera; Medium is held at the display's 120 Hz.) On Heavy the collect time goes from
4.4 to 7.1 ms over all cameras, from 10.3 to 16.1 ms above the city (6,776 draws instead of 4,403).

## How the vehicles are made today

- `tools/import_demo_015_city_vehicles.py` imports them from a Cinema 4D OBJ
  (`cars-obj.obj`, kept outside the repository, in `Downloads\cars-obj` here): eight toy-like
  vehicles, each a closed body (one or a few objects) plus tyres. It writes one
  `resources/city_<name>.obj` per vehicle and one texture, `atlases/images/city/vehicles.png`: a
  4 × 3 grid of swatches, one per source material (paint, glass, rubber, ...), 11 of them used.
- **The windows are just faces of the closed body**, flush with it, in a colour of their own,
  and the colour varies from vehicle to vehicle. Faces per source material (after
  triangulation), first guess from `--preview`:

  | Vehicle   | Windows look like                                            |
  | --------- | ------------------------------------------------------------ |
  | truck     | `sky blue_1` (25), the cab's windscreen and side windows     |
  | bus       | `sky blue_1` (50) windscreen; the side windows `milk-white_1` |
  | van       | `sky blue_1` (20)                                            |
  | sedan     | `milk-white_1` (8); `sky blue_1` has only 2 faces            |
  | pickup    | `blue_1` and `sky blue_1` (10): the big windscreen           |
  | suv       | `sky blue_1` (14)                                            |
  | delivery  | `sky blue_1` (8)                                             |
  | hatchback | `milk-white_1` or `blue_1`; its paint is `sky blue_1`, so paint and glass share a colour |

  So the windows can't be found by one material: they are listed per vehicle (a material, plus
  a filter where the material is used elsewhere too: above the belt line, not facing down).
- Every car is **one node** today: the vehicle's mesh, the `vehicles` material (city shader,
  `reflectivity` 0.25) and its paint as the node's `tint` (which only colours the paint
  swatch, alpha 1). `create_car_node` in `demo_015_city.rs`, shared by demos 15 and 26.
- People on the pavements are a body node (`person_mesh`, ellipsoids, about 1.7 m) with two leg
  nodes, in the `person` material, the shirt colour as `tint`.
- The engine draws transparent nodes after the opaque ones, back to front by node, without
  writing depth, with back faces culled (`crates/feather/src/pipeline.rs`), so one car's panes
  never hide each other: from outside only the near panes face the camera. The city shader
  already has `transparency` (demo 26's bus shelters).

The C++ feather has the same transparency (`feather-RenderingBatcher.cpp`: opaque, then
transparent nodes sorted); nothing there about vehicles. Nothing to port.

## Proposal

### Assets (the importer)

The importer keeps writing `city_<name>.obj` unchanged and, from the same source, adds per
vehicle:

1. **`city_<name>_open.obj`, the body** without its window faces: holes where the windows were.
2. **`city_<name>_glass_front.obj`** and **`city_<name>_glass_rear.obj`, the windows**: the
   removed faces, split at the driver's seat back (windscreen and front side windows; the rest),
   so a car can have darker rear windows. Pushed out by 1 cm so they never z-fight with the
   frames.
3. **`city_<name>_interior.obj`, the cabin**, placed from the cabin's box (the bounding box of
   the window faces gives its height and length, the body's width at that height its width),
   with a small per-vehicle table to shift or scale where that lands badly:
   - **a lining**: every body face around the cabin copied facing inwards (reversed winding,
     moved in by 3 cm): headliner, door panels, floor. Without it you would see through the
     car, as the far side's faces face away and are culled;
   - **seats** with cushion, back and headrest, slightly bevelled boxes: two front seats and a
     rear bench in the cars, two or three front seats in the van, pickup, delivery truck and
     the truck's cab, rows of double seats on both sides of the bus's aisle with the driver's
     seat apart;
   - **a dashboard** with an instrument cluster, **a steering wheel** (a low-poly ring and a
     column), a centre console with a gear lever, **a rear-view mirror**, and in the bus a
     partition behind the driver and handrails.

   Each vehicle's seats are listed as places (position, facing) in the importer's output, a
   small JSON file `resources/city_vehicle_seats.json`, which the demo reads to seat people.
4. **`city_seated_person.obj`**: a seated figure (head, torso, arms forward to the wheel or on
   the lap, thighs level, shins down), made like `person_body` but **low-poly** (ellipsoids of
   10 × 6 instead of 18 × 12, about 900 triangles instead of about 3,000): seen through glass,
   at a distance, more detail would only cost. One mesh in the person texture's regions, so the
   shirt is the node's `tint` as on the pavements; the driver's variant has the arms forward.

The vehicles' texture grows from 4 × 3 to 4 × 4 swatches: **upholstery** (dark grey, fine grain),
**trim** (lighter grey for the lining), **dashboard** (near black). The glass swatch becomes
light and even: the shader reflects the sky, and the tint comes from the glass configuration.

`generate_demo_015_city_assets.py` writes a scene file of demo 26's own,
`demo_026_city_benchmark_scene.json`: demo 15's, plus the new meshes and a `vehicle_glass`
material (the city shader, the vehicles texture, `reflectivity` 0.6, `specularStrength` 1.0).
Demo 26 loads it instead of demo 15's; `CityOptions` gets `interiors: bool`, and with it
`create_car_node` makes the car below. Demo 15 is unchanged.

### A car in demo 26

The car node as now (the `_open` body, its paint), with children:

- **interior**: the `vehicles` material, opaque, casting no shadow (the body's shadow falls on
  it anyway; the shadow pass doesn't grow);
- **driver** and **passengers**: `city_seated_person` nodes on the seat places, shirts from the
  pavement people's colours, height 0.92–1.08. Occupancy per car, random: cars 1–4 (mostly 1–2),
  vans and trucks 1–2, the bus 6 to all seats. No shadows;
- **glass front** and **glass rear**: transparent, no shadow, so the sun falls into the car, in
  the car's glass configuration.

**Glass configurations** (per car, random with weights; per-node uniforms `tint`,
`transparency`, `reflectivity`):

| Configuration | Front                         | Rear                          | Share |
| ------------- | ----------------------------- | ----------------------------- | ----- |
| Clear         | neutral, 70 % see-through     | the same                      | 40 %  |
| Light tint    | blue-grey, 60 %               | the same                      | 25 %  |
| Privacy       | neutral, 70 %                 | near black, 20 %              | 20 %  |
| Green tint    | green, 60 %                   | the same                      | 10 %  |
| Mirrored      | bronze, 35 %, reflectivity 0.9 | the same                     | 5 %   |

The bus and the truck use Clear or Light tint only. Recreated cars (extras) get a new
configuration and new people with the new node.

**Switch `I`** (and a menu line): interiors on/off. Off is today's car: one node with
`city_<name>.obj`, opaque glass. It recreates the demo, like the load level, and is kept with
the other settings in `state.json` and written into the report (`interiors: true/false`).

### Cost

Per car, 1 node becomes about 6 on average (body, interior, two panes, about 2 people; the bus
about 20). Demo 26 levels with interiors on, roughly:

| Level   | Cars | Car nodes now | With interiors | Transparent nodes |
| ------- | ---- | ------------- | -------------- | ----------------- |
| Medium  | 144  | 144           | ~ 900          | 288               |
| Heavy   | 880  | 880           | ~ 5,500        | 1,760             |
| Extreme | 2,112 | 2,112        | ~ 13,000       | 4,224             |

That is the load the benchmark lacked: many transparent nodes to sort and blend every frame, and
many small nodes inside others' bounds (culling can't skip what the camera sees through the
glass). Medium is no longer "demo 15's city" when interiors are on; the level table in
`city-benchmark-plan.md` and the first measurements there get a note, and reports carry
`interiors`.

### Checking

- Tests: the new meshes and the seats file load; a car with interiors has its interior, people
  and two transparent panes; with interiors off one node; the switch is kept in the settings;
  occupancy within the seats.
- The importer prints per vehicle the window faces removed (front and rear) and the seats; a
  vehicle with no windows or no seats fails. `--preview` draws the windows highlighted.
- Windows: Chase and Street cameras, looking into passing cars; screenshots up close of each
  vehicle and each glass configuration (a test view or a key to park cars at the crossroads may
  be needed); no validation errors; a run on Heavy with interiors on and off.
- Android: the APK builds; the phone check with the rest of demo 26's.

## Steps

1. Importer: window faces per vehicle (checked against `--preview`), `_open` bodies, front and
   rear glass.
2. Importer: the texture's new swatches, the lining, seats, dashboard and the rest; the seats
   file. `city_seated_person.obj` (generator).
3. Demo 26's scene file (generator), `vehicle_glass`.
4. Demo 26: `CityOptions::interiors`, cars with interior, people and glass configurations;
   switch `I`, menu, settings, report.
5. Tests; Windows check; Heavy measured with interiors on and off.
6. Docs: README (demo 26 row and *The city benchmark*), the importer's docstring, the benchmark
   plan's note.
