"""Demo 26's vehicles: see-through windows and an interior, from the same source as demo 15's.

Used by `import_demo_015_city_vehicles.py`, which writes, besides each vehicle's
`city_<name>.obj` (demo 15's, unchanged):

- `city_<name>_open.obj`: the body without its window faces (holes where the windows were);
- `city_<name>_glass_front.obj` and, when the vehicle has windows behind its front seats,
  `city_<name>_glass_rear.obj`: the window faces, pushed out by 1 cm, on the glass swatch;
- `city_<name>_interior.obj`: a lining (the body's faces copied facing inwards), the floor, the
  firewall and the dashboard, seats, a steering wheel, a centre console, a mirror, and in the
  bus a partition behind the driver and handrails;
- `city_vehicles.json`: where people sit in each vehicle (the driver first) and how big they
  are, and whether it has rear glass. The demo seats `city_seated_driver` and
  `city_seated_passenger` (made by `generate_demo_015_city_assets.py`) there.

The interior has a texture of its own, `atlases/images/city/vehicle_interior.png`: a swatch
per surface. The upholstery and glass swatches have alpha 1, so the node's `tint` colours them
(the seats per car, the glass per glass configuration).

The windows are faces of the closed body in a colour of their own, a different one per vehicle:
`WINDOWS` lists them. The cabins are measured by hand from the source (`CABINS`), in the
vehicle's coordinates: X forward, Y to the left, Z up, metres, the ground at Z 0. Traffic keeps
to the right, so the driver sits on the left (+Y).
"""

from __future__ import annotations

import json
import math
from dataclasses import dataclass, field
from pathlib import Path

from PIL import Image

from generate_demo_015_city_assets import V, Mesh, Noise, clamp8, mat_identity, mat_mul, tr, ry, tp

# The faces that are windows: (material, lowest point above) per vehicle. The materials are
# the source's (the vehicle's paint already renamed `paint`).
WINDOWS = {
    "truck": [("sky blue_1", 0.0)],
    "bus": [("sky blue_1", 0.0), ("milk-white_1", 1.3)],
    "van": [("sky blue_1", 0.0)],
    "sedan": [("sky blue_1", 0.0), ("milk-white_1", 0.0)],
    # Not the headlamp bar, which is glass-coloured too.
    "pickup": [("sky blue_1", 0.89)],
    # The windscreen is `default`, as are bits low on the body.
    "suv": [("sky blue_1", 0.0), ("default", 1.0)],
    "delivery": [("sky blue_1", 0.0)],
    "hatchback": [("milk-white_1", 0.0)],
}


@dataclass
class Row:
    """A row of seats: where the sitters' hips are along the vehicle, and across it."""

    hip: float
    seats: list[float]
    # One wide seat for the row instead of one per sitter.
    bench: bool = False
    # Seats with headrests (the bus's have none).
    headrests: bool = True


@dataclass
class Cabin:
    # The floor's top, the seat cushions' top.
    floor: float
    cushion: float
    # The inside's half-width, for the floor, dashboard and walls.
    half: float
    # The floor's rear end, and the firewall (the front of the footwells).
    x0: float
    x1: float
    # The dashboard: from `dash[0]` to `dash[1]` along the vehicle, its top at `dash[2]`.
    dash: tuple[float, float, float]
    # The driver's seat, across.
    driver: float
    rows: list[Row]
    # Window faces whose middle is ahead of this are the front glass, the others the rear.
    split: float
    # `None`, or at `x0`: "shelf" (a wall up to the belt line and a parcel shelf over the
    # boot), or "full" (a bulkhead up to `roof`: the truck's and delivery truck's cargo box,
    # the pickup's bed).
    rear: str | None = None
    belt: float = 0.0
    roof: float = 0.0
    # The people's size (the toy-like cabins are low).
    scale: float = 1.0
    # The rear-view mirror: along, height.
    mirror: tuple[float, float] | None = None
    # A centre console between the front seats.
    console: bool = True
    # Only these objects of the source are lined (default: all but the tyres).
    lined: list[str] | None = None
    # The bus: a partition behind the driver and handrails along the ceiling.
    bus: bool = False


CABINS = {
    "sedan": Cabin(floor=0.42, cushion=0.64, half=0.78, x0=-1.40, x1=0.65, dash=(0.42, 0.95, 1.08), driver=0.38,
                   rows=[Row(-0.05, [0.38, -0.38]), Row(-0.92, [0.42, 0.0, -0.42], bench=True)],
                   split=-0.30, rear="shelf", belt=1.06, mirror=(0.54, 1.50)),
    "hatchback": Cabin(floor=0.40, cushion=0.66, half=0.62, x0=-1.62, x1=0.62, dash=(0.42, 0.92, 1.14), driver=0.32,
                       rows=[Row(0.0, [0.32, -0.32]), Row(-0.82, [0.32, -0.32], bench=True)],
                       split=-0.35, mirror=(0.47, 1.55)),
    "suv": Cabin(floor=0.50, cushion=0.78, half=0.85, x0=-1.95, x1=0.52, dash=(0.32, 0.70, 1.18), driver=0.40,
                 rows=[Row(-0.05, [0.40, -0.40]), Row(-0.95, [0.42, 0.0, -0.42], bench=True)],
                 split=-0.40, mirror=(0.45, 1.62)),
    "van": Cabin(floor=0.40, cushion=0.66, half=0.80, x0=-2.30, x1=0.80, dash=(0.62, 1.28, 1.18), driver=0.38,
                 rows=[Row(0.25, [0.38, -0.38]), Row(-0.70, [0.40, 0.0, -0.40], bench=True),
                       Row(-1.60, [0.40, 0.0, -0.40], bench=True)],
                 split=-0.10, mirror=(0.70, 1.60)),
    "pickup": Cabin(floor=0.32, cushion=0.55, half=0.88, x0=-0.62, x1=1.25, dash=(1.00, 1.38, 1.00), driver=0.42,
                    rows=[Row(0.45, [0.42, -0.42])], split=0.20, rear="full", roof=1.42, scale=0.95),
    "delivery": Cabin(floor=0.42, cushion=0.66, half=0.66, x0=0.27, x1=1.10, dash=(0.95, 1.40, 1.10), driver=0.32,
                      rows=[Row(0.55, [0.32, -0.32])], split=-10.0, rear="full", roof=1.48, scale=0.88,
                      console=False),
    "truck": Cabin(floor=1.00, cushion=1.45, half=0.92, x0=2.58, x1=4.20, dash=(4.00, 4.45, 1.75), driver=0.50,
                   rows=[Row(3.55, [0.50, -0.50])], split=-10.0, rear="full", roof=2.65, mirror=(4.25, 2.20),
                   lined=["car_cabin"]),
    "bus": Cabin(floor=0.95, cushion=1.30, half=1.0, x0=-3.62, x1=2.05, dash=(1.75, 2.30, 1.55), driver=0.62,
                 rows=[Row(1.30, [0.62])]
                 + [Row(x, [0.80, 0.42, -0.42, -0.80], headrests=False) for x in (0.45, -0.30, -1.05, -1.80, -2.55, -3.25)],
                 split=1.0, console=False, bus=True, roof=2.38),
}

# The interior's texture: a swatch per surface, in a 4 x 2 grid.
SWATCHES = ["upholstery", "trim", "dash", "carpet", "metal", "glass", "instruments", "wheel"]
COLUMNS, ROWS = 4, 2
SWATCH = 64
MARGIN = 0.25
COLOURS = {
    # Grey: `tint` gives each car's upholstery its colour.
    "upholstery": (0.85, 0.85, 0.85),
    "trim": (0.58, 0.56, 0.53),
    "dash": (0.11, 0.11, 0.12),
    "carpet": (0.17, 0.17, 0.18),
    "metal": (0.74, 0.75, 0.78),
    # Near white: `tint` gives the glass its colour.
    "glass": (0.93, 0.95, 0.96),
    "instruments": (0.05, 0.05, 0.06),
    "wheel": (0.07, 0.07, 0.07),
}
TINTED = {"upholstery", "glass"}


def region(swatch: str) -> tuple[float, float, float, float]:
    """The middle of `swatch`'s square, as (u0, v0, u1, v1), v down."""
    k = SWATCHES.index(swatch)
    x, y = (k % COLUMNS) / COLUMNS, (k // COLUMNS) / ROWS
    mx, my = MARGIN / COLUMNS, MARGIN / ROWS
    return (x + mx, y + my, x + 1 / COLUMNS - mx, y + 1 / ROWS - my)


def centre(swatch: str) -> tuple[float, float]:
    r = region(swatch)
    return ((r[0] + r[2]) / 2, (r[1] + r[3]) / 2)


def make_texture(path: Path):
    n = Noise(47)
    img = Image.new("RGBA", (COLUMNS * SWATCH, ROWS * SWATCH))
    px = img.load()
    for k, swatch in enumerate(SWATCHES):
        x0, y0 = (k % COLUMNS) * SWATCH, (k // COLUMNS) * SWATCH
        c = COLOURS[swatch]
        alpha = 1.0 if swatch in TINTED else 0.0
        for y in range(y0, y0 + SWATCH):
            for x in range(x0, x0 + SWATCH):
                grain = n.fbm(x / 3.0, y / 3.0, 256, 3) - 0.5
                amount = {"upholstery": 0.12, "carpet": 0.25, "trim": 0.06}.get(swatch, 0.02)
                k_ = 1.0 + amount * grain
                rgb = [cc * k_ for cc in c]
                if swatch == "instruments":
                    # Two lit dials.
                    u, v = (x - x0) / SWATCH, (y - y0) / SWATCH
                    for cu in (0.38, 0.62):
                        d = math.hypot(u - cu, v - 0.5)
                        if 0.07 < d < 0.1:
                            rgb = [0.35, 0.75, 0.95]
                px[x, y] = tuple(clamp8(v) for v in rgb) + (clamp8(alpha),)
    img.save(path)


def is_window(name: str, material: str, points: list[V]) -> bool:
    return any(material == m and min(p.z for p in points) > z for m, z in WINDOWS[name])


def newell(points: list[V]) -> V:
    n = V(0, 0, 0)
    for a, b in zip(points, points[1:] + points[:1]):
        n = n + V((a.y - b.y) * (a.z + b.z), (a.z - b.z) * (a.x + b.x), (a.x - b.x) * (a.y + b.y))
    return n


def middle(points: list[V]) -> V:
    return sum(points[1:], points[0]) * (1 / len(points))


def key(p: V) -> tuple[float, float, float]:
    return (round(p.x, 4), round(p.y, 4), round(p.z, 4))


def fan(mesh: Mesh, points: list[V], uv: tuple[float, float], triangulate):
    """A flat face, wound as given, all on one point of the texture."""
    n = newell(points)
    if math.sqrt(n.dot(n)) < 1e-9:
        return
    n = n.norm()
    ids = [mesh.vertex(p, uv, n) for p in points]
    for i, j, k in triangulate(points, n):
        mesh.tri(ids[i], ids[j], ids[k])


def glass_meshes(name: str, faces, flip: bool, triangulate) -> tuple[Mesh, Mesh]:
    """The window faces, pushed out by 1 cm, split into front and rear at the cabin's
    `split`."""
    cabin = CABINS[name]
    front, rear = Mesh(), Mesh()
    for obj, material, ps in faces:
        if obj.startswith("tire") or not is_window(name, material, ps):
            continue
        if flip:
            ps = ps[::-1]
        n = newell(ps)
        if math.sqrt(n.dot(n)) < 1e-9:
            continue
        out = n.norm() * 0.01
        mesh = front if middle(ps).x > cabin.split else rear
        fan(mesh, [p + out for p in ps], centre("glass"), triangulate)
    return front, rear


def lining(mesh: Mesh, name: str, faces, flip: bool, triangulate):
    """The body's faces above the floor, copied facing inwards and moved in by 3 cm along the
    vertex normals (averaged over the faces meeting there, so the lining has no gaps)."""
    cabin = CABINS[name]
    chosen = []
    for obj, material, ps in faces:
        if obj.startswith("tire") or is_window(name, material, ps):
            continue
        if cabin.lined is not None and obj not in cabin.lined:
            continue
        if flip:
            ps = ps[::-1]
        if middle(ps).z < cabin.floor - 0.02:
            continue
        n = newell(ps)
        if math.sqrt(n.dot(n)) < 1e-9:
            continue
        chosen.append((ps, n.norm()))
    normals: dict[tuple, V] = {}
    for ps, n in chosen:
        for p in ps:
            normals[key(p)] = normals.get(key(p), V(0, 0, 0)) + n
    uv = centre("trim")
    for ps, _ in chosen:
        inner = [p - normals[key(p)].norm() * 0.03 for p in ps]
        fan(mesh, inner[::-1], uv, triangulate)


class Shell:
    """The body's faces, for measuring how wide the inside is."""

    def __init__(self, name: str, faces, triangulate):
        self.triangles = []
        cabin = CABINS[name]
        for obj, material, ps in faces:
            if obj.startswith("tire") or is_window(name, material, ps):
                continue
            if cabin.lined is not None and obj not in cabin.lined:
                continue
            n = newell(ps)
            if math.sqrt(n.dot(n)) < 1e-9:
                continue
            for i, j, k in triangulate(ps, n.norm()):
                self.triangles.append((ps[i], ps[j], ps[k]))

    def side(self, x: float, z: float, sign: float) -> float | None:
        """How far from the middle the body is at `x`, `z`, towards +Y (`sign` 1) or -Y: the
        nearest face a ray from the middle meets."""
        best = None
        for a, b, c in self.triangles:
            # The triangle in the XZ plane: is (x, z) inside, and at what Y?
            d = (b.x - a.x) * (c.z - a.z) - (c.x - a.x) * (b.z - a.z)
            if abs(d) < 1e-12:
                continue
            u = ((x - a.x) * (c.z - a.z) - (c.x - a.x) * (z - a.z)) / d
            v = ((b.x - a.x) * (z - a.z) - (x - a.x) * (b.z - a.z)) / d
            if u < 0 or v < 0 or u + v > 1:
                continue
            y = (a.y + u * (b.y - a.y) + v * (c.y - a.y)) * sign
            if y > 0.05 and (best is None or y < best):
                best = y
        return best

    def top(self, x: float, above: float) -> float | None:
        """The body's lowest face higher than `above` in the middle at `x` (seen from below)."""
        best = None
        for a, b, c in self.triangles:
            d = (b.x - a.x) * (c.y - a.y) - (c.x - a.x) * (b.y - a.y)
            if abs(d) < 1e-12:
                continue
            u = ((x - a.x) * (c.y - a.y) - (c.x - a.x) * (0 - a.y)) / d
            v = ((b.x - a.x) * (0 - a.y) - (x - a.x) * (b.y - a.y)) / d
            if u < 0 or v < 0 or u + v > 1:
                continue
            z = a.z + u * (b.z - a.z) + v * (c.z - a.z)
            if z > above and (best is None or z < best):
                best = z
        return best

    def half(self, x0: float, x1: float, z0: float, z1: float, most: float) -> float:
        """The inside's half-width over a box's span, at most `most`: the narrowest the body
        is there, less the lining and a little room."""
        h = most
        for i in range(7):
            x = x0 + (x1 - x0) * i / 6
            for j in range(4):
                z = z0 + (z1 - z0) * j / 3
                for sign in (1.0, -1.0):
                    y = self.side(x, z, sign)
                    if y is not None:
                        h = min(h, y - 0.06)
        return max(h, 0.1)


def box(mesh: Mesh, mn: V, mx: V, swatch: str, mat=None):
    mesh.box(mat if mat is not None else mat_identity(), mn, mx, region(swatch))


def rotated_about(pivot: V, angle: float):
    """A turn about the Y axis through `pivot`: a positive angle tips +Z towards +X."""
    return mat_mul(tr(pivot), mat_mul(ry(angle), tr(V(-pivot.x, -pivot.y, -pivot.z))))


def seat(mesh: Mesh, cabin: Cabin, shell: Shell, row: Row, ys: list[float], width: float):
    """A seat (or a bench, for several sitters at `ys`) for the row: a base, a cushion, a back
    leaning back and headrests; no wider than the body there."""
    h, c, f = row.hip, cabin.cushion, cabin.floor
    room = shell.half(h - 0.3, h + 0.36, f + 0.05, c + 0.5, cabin.half)
    lo, hi = max(min(ys) - width / 2, -room), min(max(ys) + width / 2, room)
    box(mesh, V(h - 0.05, lo + 0.05, f), V(h + 0.25, hi - 0.05, c - 0.12), "dash")
    box(mesh, V(h - 0.14, lo, c - 0.12), V(h + 0.36, hi, c), "upholstery")
    tilt = rotated_about(V(h - 0.14, 0, c - 0.04), math.radians(-12))
    back = 0.48 if row.headrests else 0.42
    box(mesh, V(h - 0.25, lo, c - 0.04), V(h - 0.14, hi, c - 0.04 + back), "upholstery", tilt)
    if row.headrests:
        for y in ys:
            box(mesh, V(h - 0.24, y - 0.12, c + back - 0.02), V(h - 0.15, y + 0.12, c + back + 0.17), "upholstery", tilt)


def torus(mesh: Mesh, mat, radius: float, tube: float, segments: int, sides: int, swatch: str):
    """A ring about the local Z axis."""
    uv = centre(swatch)
    grid = []
    for i in range(segments):
        a = math.tau * i / segments
        ring = []
        for j in range(sides):
            b = math.tau * j / sides
            n = V(math.cos(a) * math.cos(b), math.sin(a) * math.cos(b), math.sin(b))
            p = V(math.cos(a) * radius, math.sin(a) * radius, 0) + n * tube
            world_n = tp(mat, p + n) - tp(mat, p)
            ring.append(mesh.vertex(tp(mat, p), uv, world_n))
        grid.append(ring)
    for i in range(segments):
        for j in range(sides):
            a, b = grid[i][j], grid[(i + 1) % segments][j]
            c, d = grid[(i + 1) % segments][(j + 1) % sides], grid[i][(j + 1) % sides]
            mesh.tri(a, b, c)
            mesh.tri(a, c, d)


# Where a seated person's hip is above the cushion, and their hands on the wheel from the hip
# (as `city_seated_driver` is made, at scale 1).
HIP_ABOVE_CUSHION = 0.06
WHEEL_FROM_HIP = (0.47, 0.40)


def interior_mesh(name: str, faces, flip: bool, triangulate) -> tuple[Mesh, list[dict]]:
    """The interior and where people sit, the driver first."""
    cabin = CABINS[name]
    shell = Shell(name, faces, triangulate)
    mesh = Mesh()
    lining(mesh, name, faces, flip, triangulate)
    f = cabin.floor

    def half(x0, x1, z0, z1):
        return shell.half(x0, x1, z0, z1, cabin.half)

    def across(x0, x1, z0, z1, swatch):
        w = half(x0, x1, z0, z1)
        box(mesh, V(x0, -w, z0), V(x1, w, z1), swatch)

    # The floor, in pieces along the vehicle, each as wide as the body allows.
    steps = max(1, round((cabin.x1 - cabin.x0) / 0.4))
    for i in range(steps):
        a = cabin.x0 + (cabin.x1 - cabin.x0) * i / steps
        b = cabin.x0 + (cabin.x1 - cabin.x0) * (i + 1) / steps
        across(a, b, f - 0.04, f, "carpet")
    d0, d1, top = cabin.dash
    across(cabin.x1 - 0.03, cabin.x1, f, top - 0.28, "carpet")
    across(d0, d1, top - 0.28, top, "dash")
    box(mesh, V(d0 - 0.02, cabin.driver - 0.17, top), V(d0 + 0.12, cabin.driver + 0.17, top + 0.07), "instruments")
    if cabin.rear == "shelf":
        across(cabin.x0, cabin.x0 + 0.03, f, cabin.belt, "trim")
        across(cabin.x0 - 0.45, cabin.x0 + 0.03, cabin.belt - 0.02, cabin.belt, "trim")
    elif cabin.rear == "full":
        # Up to the roof, or to the body where it is lower (the pickup's bed).
        ceiling = min(cabin.roof, *(shell.top(x, f + 0.3) or cabin.roof for x in (cabin.x0, cabin.x0 + 0.03)))
        across(cabin.x0, cabin.x0 + 0.03, f, ceiling - 0.03, "trim")

    seats = []
    for k, row in enumerate(cabin.rows):
        width = 0.48 if row.headrests else 0.38
        if row.bench:
            seat(mesh, cabin, shell, row, row.seats, width)
        elif cabin.bus and k > 0:
            for pair in (row.seats[:2], row.seats[2:]):
                seat(mesh, cabin, shell, row, pair, width)
        else:
            for y in row.seats:
                seat(mesh, cabin, shell, row, [y], width)
        for y in row.seats:
            seats.append({"x": row.hip, "y": y, "z": cabin.cushion + HIP_ABOVE_CUSHION * cabin.scale, "driver": not seats})

    # The steering wheel in front of the driver, leaning back, on a column into the dashboard.
    s = cabin.scale
    hip = cabin.rows[0].hip
    wheel = V(hip + WHEEL_FROM_HIP[0] * s, cabin.driver, cabin.cushion + (HIP_ABOVE_CUSHION + WHEEL_FROM_HIP[1]) * s)
    place = mat_mul(tr(wheel), ry(math.radians(-65)))
    torus(mesh, place, 0.17, 0.02, 14, 4, "wheel")
    box(mesh, V(-0.16, -0.02, -0.012), V(0.16, 0.02, 0.012), "wheel", place)
    box(mesh, V(-0.035, -0.035, -0.2), V(0.035, 0.035, 0.0), "wheel", mat_mul(place, tr(V(0, 0, -0.01))))

    if cabin.console:
        front = cabin.rows[0].hip
        box(mesh, V(front - 0.1, -0.07, f), V(d0, 0.07, cabin.cushion + 0.04), "dash")
        lever = front + 0.32
        box(mesh, V(lever - 0.012, -0.012, cabin.cushion + 0.04), V(lever + 0.012, 0.012, cabin.cushion + 0.16), "metal")
        box(mesh, V(lever - 0.025, -0.025, cabin.cushion + 0.16), V(lever + 0.025, 0.025, cabin.cushion + 0.2), "dash")
    if cabin.mirror is not None:
        x, z = cabin.mirror
        box(mesh, V(x - 0.02, -0.11, z - 0.035), V(x + 0.02, 0.11, z + 0.035), "dash")
    if cabin.bus:
        # The partition behind the driver, and the handrails along the ceiling with poles down
        # to the seats.
        behind = cabin.rows[0].hip - 0.32
        box(mesh, V(behind - 0.03, 0.15, f), V(behind, half(behind - 0.03, behind, f, f + 1.05), f + 1.05), "trim")
        rail = cabin.roof - 0.12
        for y in (0.22, -0.22):
            box(mesh, V(cabin.x0 + 0.2, y - 0.015, rail - 0.015), V(behind - 0.1, y + 0.015, rail + 0.015), "metal")
            for x in (0.1, -1.4, -2.9):
                box(mesh, V(x - 0.015, y - 0.015, f), V(x + 0.015, y + 0.015, rail), "metal")
    return mesh, seats


def write_vehicle(name: str, faces, size: V, flip: bool, body_mesh, triangulate, res_dir: Path, mesh_file) -> dict:
    """Writes the vehicle's open body, glass and interior; gives its entry for
    `city_vehicles.json`."""
    opened = body_mesh(faces, size, flip, lambda obj, material, ps: obj.startswith("tire") or not is_window(name, material, ps))
    front, rear = glass_meshes(name, faces, flip, triangulate)
    interior, seats = interior_mesh(name, faces, flip, triangulate)
    if not front.faces:
        raise ValueError(f"{name}: no windows found")
    opened.write(res_dir / f"{mesh_file(name + '_open_mesh')}.obj")
    front.write(res_dir / f"{mesh_file(name + '_glass_front_mesh')}.obj")
    if rear.faces:
        rear.write(res_dir / f"{mesh_file(name + '_glass_rear_mesh')}.obj")
    interior.write(res_dir / f"{mesh_file(name + '_interior_mesh')}.obj")
    print(f"{name:10s} open={len(opened.faces):5d}  glass front={len(front.faces):3d} rear={len(rear.faces):3d}"
          f"  interior={len(interior.faces):5d}  seats={len(seats)}")
    return {"seats": seats, "scale": CABINS[name].scale, "rear_glass": bool(rear.faces)}


def write_vehicles_file(path: Path, vehicles: dict):
    path.write_text(json.dumps(vehicles, indent=2) + "\n", encoding="ascii")
