"""Writes the city people's animation clips (demos 14, 15 and 26): walking, standing and talking,
for the person in parts (`person_torso`, `person_upper_arm`, ..., `person_foot` in
generate_demo_015_city_assets.py; bones placed by `walking.rs`).

    python tools/make_person_clips.py

The walk is one cycle (two steps) over a duration of 1: the demos play it by the distance walked,
not the time. Its hips' height is worked out here, so that the lowest point of the feet stays on
the ground; and the stride (the distance of one cycle, for a person of scale 1), so that the foot
on the ground doesn't slide. Both by the engine's own interpolation (Catmull-Rom, as
`AnimationClip::sample`). It prints the stride: `STRIDE` in walking.rs.

The person faces +X, Z up. Joints: rotations in degrees around X, Y, Z (applied X, then Y, then
Z, as the engine does); a positive rotation around Y swings a limb hanging down backwards.
"""

import json
import math
from pathlib import Path

RES_DIR = Path(__file__).resolve().parent.parent / "apps" / "testapp" / "resources"

# The bones' rest transforms, as walking.rs places them (scale 1).
HIPS_Z = 0.93
SHOULDER = (0.0, 0.235, 0.45)
ELBOW = (0.0, 0.0, -0.30)
HIP = (0.0, 0.09, -0.03)
KNEE = (0.0, 0.0, -0.44)
ANKLE = (0.0, 0.0, -0.41)
# The shoe's sole in the foot's frame (from the ankle): heel and toe.
SOLE = [(-0.06, 0.0, -0.051), (0.18, 0.0, -0.051)]
NO_POSE = ((0, 0, 0), (0, 0, 0))


# --- small matrix helpers (4x4, row-major lists) ---

def mat_mul(a, b):
    return [[sum(a[i][k] * b[k][j] for k in range(4)) for j in range(4)] for i in range(4)]


def tr(x, y, z):
    return [[1, 0, 0, x], [0, 1, 0, y], [0, 0, 1, z], [0, 0, 0, 1]]


def rot(axis, deg):
    c, s = math.cos(math.radians(deg)), math.sin(math.radians(deg))
    if axis == "x":
        return [[1, 0, 0, 0], [0, c, -s, 0], [0, s, c, 0], [0, 0, 0, 1]]
    if axis == "y":
        return [[c, 0, s, 0], [0, 1, 0, 0], [-s, 0, c, 0], [0, 0, 0, 1]]
    return [[c, -s, 0, 0], [s, c, 0, 0], [0, 0, 1, 0], [0, 0, 0, 1]]


def apply(m, p):
    q = list(p) + [1]
    return tuple(sum(m[i][k] * q[k] for k in range(4)) for i in range(3))


def invert(m):
    """The inverse of a rigid transform."""
    r = [[m[j][i] for j in range(3)] for i in range(3)]
    t = [-sum(r[i][k] * m[k][3] for k in range(3)) for i in range(3)]
    return [r[0] + [t[0]], r[1] + [t[1]], r[2] + [t[2]], [0, 0, 0, 1]]


def euler(m):
    """The rotations (degrees) around X, Y and Z of rotation `m` (= Z * Y * X)."""
    b = -math.asin(max(-1.0, min(1.0, m[2][0])))
    a = math.atan2(m[2][1], m[2][2])
    c = math.atan2(m[1][0], m[0][0])
    return math.degrees(a), math.degrees(b), math.degrees(c)


def pose_matrix(offset, rotation):
    m = tr(*offset)
    for axis, deg in (("z", rotation[2]), ("y", rotation[1]), ("x", rotation[0])):
        m = mat_mul(m, rot(axis, deg))
    return m


# --- the engine's interpolation (animationclip.rs, sample_keys) ---

def sample_keys(keys, time, duration):
    if not keys:
        return (0.0, 0.0, 0.0)
    if len(keys) == 1:
        return keys[0][1]
    n = len(keys)
    time = time % duration
    i = max((k for k in range(n) if keys[k][0] <= time), default=n - 1)
    if time < keys[0][0]:
        i -= n

    def key(k):
        loops = k // n
        t, v = keys[k % n]
        return t + loops * duration, v

    (t0, p0), (t1, p1), (t2, p2), (t3, p3) = key(i - 1), key(i), key(i + 1), key(i + 2)
    span = t2 - t1
    s = (time - t1) / span
    out = []
    for a, b, c, d in zip(p0, p1, p2, p3):
        m1 = (c - a) / (t2 - t0) * span
        m2 = (d - b) / (t3 - t1) * span
        s2, s3 = s * s, s * s * s
        out.append(b * (2 * s3 - 3 * s2 + 1) + m1 * (s3 - 2 * s2 + s) + c * (-2 * s3 + 3 * s2) + m2 * (s3 - s2))
    return tuple(out)


def sample(clip, time):
    return {
        bone: (sample_keys(ch.get("offset", []), time, clip["duration"]),
               sample_keys(ch.get("rotation", []), time, clip["duration"]))
        for bone, ch in clip["bones"].items()
    }


def feet(pose):
    """The soles' points (heel, toe) of both feet in the person's frame: [left, right]."""
    hips = mat_mul(tr(0, 0, HIPS_Z), pose_matrix(*pose.get("Hips", NO_POSE)))
    out = []
    for side, name in ((1, "Left"), (-1, "Right")):
        hip = mat_mul(hips, mat_mul(tr(HIP[0], side * HIP[1], HIP[2]), pose_matrix(*pose.get(f"{name}Hip", NO_POSE))))
        knee = mat_mul(hip, mat_mul(tr(*KNEE), pose_matrix(*pose.get(f"{name}Knee", NO_POSE))))
        foot = mat_mul(knee, mat_mul(tr(*ANKLE), pose_matrix(*pose.get(f"{name}Ankle", NO_POSE))))
        out.append([apply(foot, p) for p in SOLE])
    return out


# --- the clips ---

def channel(keys, shift=0.0, duration=1.0):
    """Keys `[(time, (x, y, z))]` shifted in time (wrapping) and sorted."""
    return sorted((round((t + shift) % duration, 4), [round(c, 3) for c in v]) for t, v in keys)


# The walk, over one cycle u in 0..1 (two steps) from the left heel striking, the hips going
# STRIDE forward. Each foot is on the ground for STANCE of its cycle: it strikes with the heel
# (toe up), turns down on it until flat, stays flat while the body goes over it, then the heel
# rises as it turns on the toes, and it leaves; then it swings forward, lifted, to strike again.
# Where the foot is on the ground (so where its ankle is) comes first; the legs' angles are worked
# out from it (two-bone IK), the hips as high as the legs allow.
STRIDE = 1.2          # metres a cycle, for a person of scale 1
STANCE = 0.6
OVER = 0.27           # the hips are over the flat foot's ankle this far into its cycle
STRIKE_PITCH = -12.0  # the foot's pitch (degrees, positive toe down) as the heel strikes
FLAT = (0.08, 0.38)   # the foot flat from, to
TOE_OFF_PITCH = 28.0
LIFT = 0.08
THIGH = -KNEE[2]
SHIN = -ANKLE[2]
HEEL, TOE = SOLE
LEAN = 3.0
STEPS = 30


def rotate_pitch(p, deg):
    """(x, z) of point `p` (x, y, z) turned by `deg` around Y (positive: +x goes down)."""
    c, s = math.cos(math.radians(deg)), math.sin(math.radians(deg))
    return c * p[0] + s * p[2], -s * p[0] + c * p[2]


def smooth(v):
    v = min(max(v, 0.0), 1.0)
    return v * v * (3 - 2 * v)


def foot_on_ground(u):
    """A foot at phase `u` of its own cycle (0: its heel striking): its ankle's (x, z), x from
    where the hips were at the cycle's start; and its pitch."""
    u %= 1.0
    flat_x = OVER * STRIDE

    def at_heel(pitch):
        hx, hz = rotate_pitch(HEEL, pitch)
        return flat_x + HEEL[0] - hx, -hz

    def at_toe(pitch):
        tx, tz = rotate_pitch(TOE, pitch)
        return flat_x + TOE[0] - tx, -tz

    if u < FLAT[0]:
        pitch = STRIKE_PITCH * (1 - smooth(u / FLAT[0]))
        return (*at_heel(pitch), pitch)
    if u < FLAT[1]:
        return flat_x, -HEEL[2], 0.0
    if u < STANCE:
        pitch = TOE_OFF_PITCH * ((u - FLAT[1]) / (STANCE - FLAT[1])) ** 1.5
        return (*at_toe(pitch), pitch)
    # Swing: from leaving the toes to the next heel strike, a stride on.
    v = (u - STANCE) / (1.0 - STANCE)
    x0, z0 = at_toe(TOE_OFF_PITCH)
    x1, z1 = at_heel(STRIKE_PITCH)
    x1 += STRIDE
    e = smooth(v)
    pitch = TOE_OFF_PITCH + (STRIKE_PITCH - TOE_OFF_PITCH) * smooth(v * 1.25)
    return x0 + (x1 - x0) * e, z0 + (z1 - z0) * e + LIFT * math.sin(math.pi * v ** 0.85), pitch


def ankle_from_hips(u, shift):
    """A foot's ankle (x, z) from where the hips are at u, and its pitch; the foot's cycle
    `shift` ahead of the left one's."""
    own = (u + shift) % 1.0
    x, z, pitch = foot_on_ground(own)
    return x - STRIDE * own, z, pitch


def leg_angles(tx, ty, tz):
    """The hip's roll and swing and the knee's bend (degrees, as the bones' rotations) that put
    the ankle at (tx, ty, tz) from the hip joint, in the hips' frame. The engine turns a bone's
    points around X first, then Y: the hip's roll (X) tilts the leg's plane sideways, so the
    ankle reaches `ty`; its swing (Y) and the knee's bend move the ankle in that plane."""
    def roll_for(knee):
        reach = THIGH + SHIN * math.cos(knee)
        return math.asin(max(-1.0, min(1.0, ty / reach))), reach
    # The knee's bend making the leg as long (in X and Z) as the ankle is far, by bisection.
    target = math.hypot(tx, tz)
    def length(knee):
        roll, reach = roll_for(knee)
        return math.hypot(SHIN * math.sin(knee), math.cos(roll) * reach)
    low, high = 0.0, math.pi * 0.9
    if length(low) <= target:
        knee = 0.0
    else:
        for _ in range(60):
            mid = (low + high) / 2
            low, high = (mid, high) if length(mid) > target else (low, mid)
        knee = (low + high) / 2
    roll, reach = roll_for(knee)
    # The ankle in the leg's plane before the swing: (-SHIN sin knee, -cos(roll) reach); the
    # swing turns it to (tx, tz). Around Y by `swing`: x' = c x + s z, z' = -s x + c z.
    px, pz = -SHIN * math.sin(knee), -math.cos(roll) * reach
    swing = math.atan2(px * tz - pz * tx, px * tx + pz * tz)
    return math.degrees(roll), math.degrees(-swing), math.degrees(knee)


def walk_clip():
    # The pelvis turns with the leg going forward (left forward: turned right, negative Z) and
    # sways over the leg it stands on; the body leans forward a little.
    def hips_rotation(u):
        return (0.0, LEAN, -4.0 * math.cos(2 * math.pi * u))

    def sway(u):
        return 0.018 * math.sin(2 * math.pi * u)

    names = [f"{side}{joint}" for side in ("Left", "Right") for joint in ("Hip", "Knee", "Ankle")]
    bones = {name: {"rotation": []} for name in names}
    hips = {"rotation": [], "offset": []}
    reach = 0.985 * (THIGH + SHIN)
    for k in range(STEPS):
        u = k / STEPS
        rotation = hips_rotation(u)
        now = [ankle_from_hips(u, shift) for shift in (0.0, 0.5)]
        # As high as the legs reach (at 98.5 % of their length).
        height = HIPS_Z
        for x, z, _ in now:
            height = min(height, z + math.sqrt(max(reach ** 2 - x ** 2, 0.0)) - HIP[2])
        offset = (0.0, sway(u), height - HIPS_Z)
        inverse = invert(mat_mul(tr(0, 0, HIPS_Z), pose_matrix(offset, rotation)))
        for (name, side), (x, z, pitch) in zip((("Left", 1), ("Right", -1)), now):
            # The ankle in the hips' frame, from the hip joint: under the hip joint sideways.
            lx, ly, lz = apply(inverse, (x, side * HIP[1], z))
            roll, swing, knee = leg_angles(lx - HIP[0], ly - side * HIP[1], lz - HIP[2])
            # The foot pointing ahead, pitched, whatever the hips and the leg turn: the ankle's
            # rotation is the leg's undone, then the pitch.
            leg = mat_mul(pose_matrix((0, 0, 0), rotation),
                          mat_mul(pose_matrix((0, 0, 0), (roll, swing, 0.0)), pose_matrix((0, 0, 0), (0.0, knee, 0.0))))
            foot = euler(mat_mul(invert(leg), rot("y", pitch)))
            for joint, value in (("Hip", (roll, swing, 0.0)), ("Knee", (0.0, knee, 0.0)), ("Ankle", foot)):
                bones[f"{name}{joint}"]["rotation"].append((round(u, 4), [round(c, 2) for c in value]))
        hips["rotation"].append((round(u, 4), [round(c, 3) for c in rotation]))
        hips["offset"].append((round(u, 4), [round(c, 4) for c in offset]))
    bones["Hips"] = hips
    # The arms swing against the legs: the left one forward when the right leg is.
    for name, shift in (("Left", 0.5), ("Right", 0.0)):
        bones[f"{name}Shoulder"] = {"rotation": channel([(0.0, (0.0, 15.0, 0.0)), (0.5, (0.0, -17.0, 0.0))], shift)}
        bones[f"{name}Elbow"] = {"rotation": channel([(0.0, (0.0, -8.0, 0.0)), (0.5, (0.0, -24.0, 0.0))], shift)}
    return {"name": "Walk", "duration": 1.0, "bones": bones}


def check(clip):
    """How well the clip keeps to the ground, as the engine plays it, the hips going STRIDE a
    cycle: the worst a sole point on the ground (below 5 mm) slides on it, forward or sideways,
    and the lowest
    sole point's height (below 0: in the ground; above: floating)."""
    steps = 600
    slide = 0.0
    lowest = []
    planted = {}
    for k in range(steps + 1):
        u = k / steps
        points = [p for foot in feet(sample(clip, u)) for p in foot]
        lowest.append(min(p[2] for p in points))
        for i, p in enumerate(points):
            ground = (p[0] + STRIDE * u, p[1])
            if p[2] < 0.005:
                start = planted.setdefault(i, ground)
                slide = max(slide, math.hypot(ground[0] - start[0], ground[1] - start[1]))
            else:
                planted.pop(i, None)
    return slide, min(lowest), max(lowest)


def idle_clip():
    """Standing: breathing, the weight moving slowly from foot to foot, the arms hanging."""
    d = 4.0
    return {"name": "Stand", "duration": d, "bones": {
        "Hips": {
            "offset": [(0.0, [0, 0.0, 0.0]), (1.0, [0, 0.012, -0.004]), (2.0, [0, 0.0, 0.0]), (3.0, [0, -0.012, -0.004])],
            "rotation": [(0.0, [0, 1.0, 0]), (1.0, [1.2, 1.5, -2]), (2.0, [0, 1.0, 0]), (3.0, [-1.2, 1.5, 2])],
        },
        "LeftShoulder": {"rotation": [(0.0, [0, 2, 0]), (2.0, [0, -1, 0])]},
        "RightShoulder": {"rotation": [(1.0, [0, 1, 0]), (3.0, [0, -2, 0])]},
        "LeftElbow": {"rotation": [(0.0, [0, -8, 0]), (2.0, [0, -12, 0])]},
        "RightElbow": {"rotation": [(1.0, [0, -10, 0]), (3.0, [0, -6, 0])]},
        "LeftHip": {"rotation": [(0.0, [0, -2, 0]), (2.0, [0, -1, 0])]},
        "RightHip": {"rotation": [(0.0, [0, 2, 0]), (2.0, [0, 1, 0])]},
        "LeftKnee": {"rotation": [(0.0, [0, 2, 0]), (1.0, [0, 1, 0]), (3.0, [0, 5, 0])]},
        "RightKnee": {"rotation": [(0.0, [0, 2, 0]), (1.0, [0, 5, 0]), (3.0, [0, 1, 0])]},
    }}


def talk_clip():
    """Standing and talking: the right hand gestures (forearm up, turning out and back), the
    left now and then; the body turns a little and nods with the words."""
    d = 3.2
    return {"name": "Talk", "duration": d, "bones": {
        "Hips": {
            "offset": [(0.0, [0, 0.0, 0.0]), (1.6, [0, 0.01, -0.003])],
            "rotation": [(0.0, [0, 1.5, 0]), (0.5, [0, 3.5, 3]), (1.2, [0, 1.0, -2]), (2.0, [0, 3.0, 4]), (2.7, [0, 1.5, 0])],
        },
        "RightShoulder": {"rotation": [(0.0, [0, -10, 0]), (0.4, [-14, -30, 6]), (0.9, [-6, -22, -4]), (1.4, [-16, -34, 10]), (2.1, [-4, -14, 0]), (2.7, [0, -6, 0])]},
        "RightElbow": {"rotation": [(0.0, [0, -40, 0]), (0.4, [0, -85, 0]), (0.9, [0, -70, 0]), (1.4, [0, -92, 0]), (2.1, [0, -60, 0]), (2.7, [0, -30, 0])]},
        "LeftShoulder": {"rotation": [(0.0, [0, 0, 0]), (1.2, [6, -12, 0]), (1.8, [8, -18, -5]), (2.4, [0, -2, 0])]},
        "LeftElbow": {"rotation": [(0.0, [0, -10, 0]), (1.2, [0, -45, 0]), (1.8, [0, -60, 0]), (2.4, [0, -12, 0])]},
        "LeftHip": {"rotation": [(0.0, [0, -2, 0]), (1.6, [0, -1, 0])]},
        "RightHip": {"rotation": [(0.0, [0, 2, 0]), (1.6, [0, 1, 0])]},
        "LeftKnee": {"rotation": [(0.0, [0, 2, 0]), (1.6, [0, 4, 0])]},
        "RightKnee": {"rotation": [(0.0, [0, 3, 0]), (1.6, [0, 1, 0])]},
    }}


def write(clip, name):
    text = json.dumps(clip, indent=1)
    (RES_DIR / name).write_text(text + "\n", encoding="ascii")


def main():
    walk = walk_clip()
    slide, low, high = check(walk)
    write(walk, "city_person_walk.json")
    write(idle_clip(), "city_person_stand.json")
    write(talk_clip(), "city_person_talk.json")
    heights = [k[1][2] for k in walk["bones"]["Hips"]["offset"]]
    print(f"stride {STRIDE} m a cycle (scale 1); soles on the ground slide up to {slide * 100:.1f} cm, "
          f"the lowest point {low * 100:.1f}..{high * 100:.1f} cm; hips {min(heights) * 100:.1f}..{max(heights) * 100:.1f} cm")


if __name__ == "__main__":
    main()
