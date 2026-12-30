# Plan: people in the city walking more naturally (demos 15 and 26)

> Archived on 2026-12-31: done. Its check on the phone is in the open Android items
> ([../todo/android-plan.md](../todo/android-plan.md)).

The people on the city's sidewalks walk stiffly: straight legs swinging from the hip like
scissors, arms hanging still, the body bobbing the wrong way, turning on the spot at the corners.
They should walk like people: knees bending, feet rolling, arms swinging, the body rising and
falling and swaying a little, turning in an arc.

File references are relative to `apps/testapp/src/testapp/` unless they start with `tools/`,
`crates/`, `apps/` or `doc/`.

## Decisions (2026-12-21)

1. **Every demo with walking city people**: 14 (its people built in code, split the same way),
   15 and 26.
2. Rigid parts on the engine's bones, driven by animation clips.
3. Knees and elbows: a person is a root node and 9 parts.
4. Always the new walk (no switch for the old one).
5. **New behaviours in demo 26** (with the extras, `X`): walkers now and then stop for a few
   seconds and turn to look at the shop windows; groups of two or three stand on the sidewalks
   and talk (gestures); people wait at the bus shelters. Clips for standing and talking besides
   the walk.

## Status (2026-12-21)

Done in demos 14, 15 and 26; tests pass (91 + 3); on Windows checked (demo 14, 15 and 26 up
close: knees, feet rolling, arms; people waiting in the shelters), no validation errors or
warnings in the debug build; the Android library builds; the phone check is still to do.

What changed from the proposal:

- **11 parts, not 9: feet of their own (`person_foot`, an `Ankle` bone).** With the shoe on the
  shin, the foot turns with the shin, ±20° on the ground: it slid 22 cm a step. Now the foot
  stays flat on the ground, strikes with the heel and rolls onto the toes. A person is a root
  and 11 parts: 12 nodes.
- **The walk clip is worked out, not keyed by hand** (`tools/make_person_clips.py`): where each
  foot is on the ground first, then the legs' angles from it (two-bone IK, the hip rolling
  sideways as the hips sway and turn, the foot's rotation undoing the leg's), the hips as high
  as the legs allow (they go up and down 5 cm). It checks the clip as the engine plays it
  (Catmull-Rom): the soles on the ground slide under 1 cm, stay within 2 mm of it.
- **One cycle is 1.2 m for a person of scale 1** (steps of 0.6 m). No step-length variety: a
  longer step with the same leg angles makes the feet slide (5 cm in the test); people still
  differ in speed (so cadence), size and arm swing (±25 %).
- **The corners were already rounded** (1 m): the plan was wrong there. But the people's loop
  was 8 × half long while the rounded path is shorter: once a loop, a person jumped 1.7 m.
  Fixed (`rounded_square_length`).
- Demo 14's person (`demo_014_city/geometry.rs`, `person_parts`) is cut the same way; its old
  `person_body` and `leg` are gone (demo 15's `person_mesh` and `leg_mesh` stay in the scene
  files, unused by the walkers).
- Demo 26's behaviours (with the extras, `X`): six in ten walkers stop every 12–35 s for 3–7 s,
  slowing into the standing clip (the poses blended) and turning to the buildings; one group of
  two or three a block stands talking by the buildings (the walkers keep 1.35–2.25 m from the
  block's edge then, instead of 0.55–2.25 m); one to three people wait in each shelter. Medium:
  112 standing. The status line and the report count them (`standing`).

Measured (Windows, release, all cameras, the same settings: shadows 4096, culling, extras,
interiors, rooms, MSAA 4), before → after:

| Level  | Nodes            | Draws         | Collect (ms) | Update (ms) | fps          |
| ------ | ---------------- | ------------- | ------------ | ----------- | ------------ |
| Medium | 2,588 → 5,058    | 672 → 1,309   | 1.8 → 3.2    | 0.06 → 0.36 | 109 → 90     |
| Heavy  | 14,138 → 30,387  | 2,884 → 5,994 | 7.2 → 15.9   | 0.35 → 3.24 | 45 → 24      |

The people now cost much more: twice the draws (11 per person instead of 3, and the people
standing), and the animation (a clip sampled and a skeleton posed per person per frame).

## How they walk today

- `tools/generate_demo_015_city_assets.py`: a person is **two meshes**: `person_mesh` (head,
  neck, torso, hips, and the **arms fixed to the body**, ~3,700 triangles) and `leg_mesh` (thigh,
  shin and shoe in one rigid piece, ~670 triangles), in the `person` texture's regions, the
  shirt tinted per node.
- `demo_015_city.rs`, `place`: each person is a body node and two leg nodes (3 nodes). Every
  frame each walks on around its block (`square_loop`, a square with sharp corners) and:
  - the legs swing ±26° from the hip (`0.45 * sin(step)`), with no knee or ankle;
  - the body bobs up by `0.03 * |sin(step)|`: **highest when the legs are furthest apart**, where
    a walking body is lowest;
  - one step is 0.75 m whatever the person's height or speed (1.1–1.6 m/s), so the feet slide;
  - at a block's corner the heading jumps by 90°.
- People per city: 125 on demo 15 and Medium, 1,200 on Heavy, 4,500 on Extreme (demo 26).

The engine already has what a better walk needs: **bones and animation clips**
(`Skeleton::from_nodes`, `AnimationClip`, README *Bones and animation*). Demo 7 walks a person
with it: named nodes as joints (`Hips`, `LeftHip`, `LeftKnee`, `LeftAnkle`, `LeftShoulder`,
`LeftElbow`, ...), body parts hanging from them, and a 1.1 s walk cycle in
`demo_007_walker_walk.json` (hips, knees, ankles, shoulders, elbows, the hips' bob). Rigid
parts, no skinning, as for the city's people now.

Neither the C++ feather nor GuitarPrompter has walking or bones to port.

## Proposal

### The person in parts (generator)

`person_mesh` split at the joints, each part a mesh of its own, with its origin at its joint
(so a rotation bends it there):

| Part | Mesh | Hangs from |
| ---- | ---- | ---------- |
| torso, neck, head, hips | `person_torso_mesh` | the person's node (`Hips` bone) |
| upper arm (×2) | `person_upper_arm_mesh` | `Left/RightShoulder` |
| forearm with hand (×2) | `person_forearm_mesh` | `Left/RightElbow` |
| thigh (×2) | `person_thigh_mesh` | `Left/RightHip` |
| shin with shoe (×2) | `person_shin_mesh` | `Left/RightKnee` |

Foot and shin as one part (no ankle node): 9 nodes a person instead of 3 (the bones are the
parts' nodes themselves, named). The old `person_mesh` and `leg_mesh` stay as they are for
whatever else uses them (demo 26's shopkeepers, seated people are separate meshes).

### The walk (demo)

- **A city walk clip**, `demo_015_city_walk.json`: demo 7's cycle adapted to these joints (no
  ankle: its roll folded into the knee and hip), plus the torso turning a little against the
  hips (±4°), the hips swaying sideways (±2 cm) and the body's bob at twice the step rate,
  lowest when both feet are down.
- **No sliding feet**: the cycle's phase comes from the distance walked, not the time: one cycle
  is two steps, a step `0.72 × height` metres long; so faster people take longer steps more
  often, and the feet stay put on the ground.
- **One `Skeleton` per person** (made once from its nodes) and **one pose per person per frame**
  (`clip.sample(phase)`, applied): the engine's animation path, now under load (125 to 4,500
  skeletons a frame), which suits the benchmark.
- **Rounded corners**: `square_loop` with a 1.5 m radius at each corner, the heading following
  the arc.
- A little variety: each person's cadence ±8 % and arm swing ±25 % (from their own random
  numbers, so the city is placed as before).

### Cost

People go from 3 to 9 nodes: Medium +750 nodes (2,600 → 3,350), Heavy +7,200, Extreme +27,000
(to about 63,000 with everything on). And 9 transforms a person a frame, from the clip. That's a
real load on Extreme; demo 26 could keep its people count, or a switch could turn the walk off
(old people), see the questions.

### Checking

- Tests: a person has its 9 parts; the pose changes with the distance walked, not the time;
  heading continuous at the corners; feet (shin's lowest point) not sliding over a step on the
  ground (within a few cm).
- Windows: demo 15 and demo 26 from the Street and Chase cameras up close (walking, arms, knees,
  corners); demo 26 runs on Medium and Heavy before and after.
- Android: the library builds; the phone with the rest of demo 26's checks.

## Steps

1. Generator: the person's parts as meshes (`person_torso`, `person_upper_arm`,
   `person_forearm`, `person_thigh`, `person_shin`), in both scene files.
2. The walk clip `demo_015_city_walk.json`.
3. `demo_015_city.rs`: people built from the parts with named joints and a skeleton each; the
   phase from the distance; rounded corners; variety.
4. Tests, checks, measurements, README (demo 15's row, the people) and the benchmark plan's
   note.

## Open questions (my proposed answer in bold)

1. **Demo 15 and demo 26 both** (they share the people), or only demo 26?
2. **Rigid parts on the engine's bones and a walk clip** (as demo 7), or the joints driven
   by formulas in code (no clip, a little cheaper, less like the engine's real path)?
3. **9 nodes a person** (knees and elbows), or cheaper: 7 (whole arms, no elbows)?
4. In demo 26: **always the new walk** (the load grows), or a switch for the old one, to compare
   with the runs made before?
5. Anything more than walking: **no**, or people stopping at the crossings and waiting for the
   lights, some standing and talking?
