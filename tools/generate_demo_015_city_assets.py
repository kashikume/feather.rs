#!/usr/bin/env python3
"""Generate demo 15 city textures, OBJ meshes, scenes and atlas lists.

The vehicles aren't generated: they are imported from a low-poly model, with their texture;
this only lists them in the scene and the atlas.

The OBJ files go to `apps/testapp/resources/`; the test app's build converts each into an
`.fmesh` file (see doc/fmesh-format.md), which is what the scene names.
"""

from __future__ import annotations

import json
import math
from dataclasses import dataclass
from pathlib import Path
from typing import Callable, Iterable

from PIL import Image


ROOT = Path(__file__).resolve().parents[1]
ATLAS_DIR = ROOT / "apps" / "testapp" / "atlases"
TEX_DIR = ATLAS_DIR / "images" / "city"
RES_DIR = ROOT / "apps" / "testapp" / "resources"


def mesh_file(name):
    """The file name (without extension) of the city mesh `name`, e.g. `roads_mesh` ->
    `city_roads`: named after the city, not the demo, so other demos can use it too."""
    return "city_" + name.removesuffix("_mesh")

BLOCKS = 5
PITCH = 50.0
BLOCK = 36.0
ROAD_HALF = 3.5
SIDEWALK = 3.5
CURB = 0.15
BAY = 3.0
FLOOR = 3.5
PARK = (3, 1)
LANE_LENGTH = 360.0

# Demo 15's vehicles, imported from a model: meshes `city_<name>.obj` and the texture
# `vehicles.png`. Not generated here.
VEHICLES = ["truck", "bus", "van", "sedan", "pickup", "suv", "delivery", "hatchback"]

PERSON = {
    "SKIN": (0.02, 0.02, 0.48, 0.48),
    "HAIR": (0.52, 0.02, 0.98, 0.48),
    "SHIRT": (0.02, 0.52, 0.48, 0.98),
    "PANTS": (0.52, 0.52, 0.98, 0.73),
    "SHOES": (0.52, 0.77, 0.98, 0.98),
}
SIGNAL = {
    "HOUSING": (0.02, 0.02, 0.48, 0.48),
    "RED": (0.52, 0.02, 0.98, 0.48),
    "YELLOW": (0.02, 0.52, 0.48, 0.98),
    "GREEN": (0.52, 0.52, 0.98, 0.98),
}


class Random:
    def __init__(self, seed: int):
        self.x = seed | 1

    def next(self) -> float:
        x = self.x & 0xFFFFFFFF
        x ^= (x << 13) & 0xFFFFFFFF
        x ^= x >> 17
        x ^= (x << 5) & 0xFFFFFFFF
        self.x = x & 0xFFFFFFFF
        return (self.x >> 8) / float(1 << 24)

    def range(self, lo: float, hi: float) -> float:
        return lo + (hi - lo) * self.next()


class Noise:
    def __init__(self, seed: int):
        self.seed = seed & 0xFFFFFFFF

    def hash(self, x: int, y: int) -> float:
        h = ((x & 0xFFFFFFFF) * 0x8DA6_B343) & 0xFFFFFFFF
        h ^= ((y & 0xFFFFFFFF) * 0xD816_3841) & 0xFFFFFFFF
        h ^= (self.seed * 0xCB1A_B31F) & 0xFFFFFFFF
        h ^= h >> 13
        h = (h * 0x5BD1_E995) & 0xFFFFFFFF
        h ^= h >> 15
        return (h & 0xFF_FFFF) / float(0x100_0000)

    def value(self, x: float, y: float, period: int) -> float:
        p = max(1, int(period))
        xi, yi = math.floor(x), math.floor(y)
        fx, fy = x - xi, y - yi
        sx, sy = fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy)

        def at(i: int, j: int) -> float:
            return self.hash(i % p, j % p)

        top = at(xi, yi) * (1.0 - sx) + at(xi + 1, yi) * sx
        bottom = at(xi, yi + 1) * (1.0 - sx) + at(xi + 1, yi + 1) * sx
        return top * (1.0 - sy) + bottom * sy

    def fbm(self, x: float, y: float, period: int, octaves: int) -> float:
        total = weight = scale = 1.0
        acc = self.value(x, y, period)
        for _ in range(1, octaves):
            weight *= 0.5
            scale *= 2.0
            acc += self.value(x * scale, y * scale, int(period * scale)) * weight
            total += weight
        return acc / total


def mix(a, b, t):
    return tuple(a[i] + (b[i] - a[i]) * t for i in range(3))


def clamp8(x):
    return int(max(0, min(1, x)) * 255 + 0.5)


def glass(u, v, noise):
    sky = mix((0.48, 0.62, 0.78), (0.08, 0.13, 0.22), v**0.7)
    streak = 0.07 * noise.value(u * 4.0 + v * 7.0, v * 2.0, 64)
    return (sky[0] + streak, sky[1] + streak, sky[2] + streak, 0.0)


def image(name: str, size: int, fn: Callable[[int, int, float, float], tuple[float, float, float, float]]):
    img = Image.new("RGBA", (size, size))
    px = img.load()
    for y in range(size):
        for x in range(size):
            u, v = (x + 0.5) / size, (y + 0.5) / size
            px[x, y] = tuple(clamp8(c) for c in fn(x, y, u, v))
    img.save(TEX_DIR / f"{name}.png")


def make_textures():
    TEX_DIR.mkdir(parents=True, exist_ok=True)

    def grain(c, n, amount):
        k = 1.0 + amount * (n - 0.5)
        return (c[0] * k, c[1] * k, c[2] * k, c[3])

    n = Noise(11)
    image("glass_facade", 512, lambda _x, _y, u, v: (
        (0.80, 0.82, 0.86, 1.0) if (u < 0.025 or u > 0.975 or v < 0.025 or abs(u - 0.5) < 0.009 or abs(u - 0.25) < 0.006 or abs(u - 0.75) < 0.006)
        else (0.20, 0.22, 0.27, 1.0) if v > 0.81
        else glass(u, v / 0.81, n)
    ))

    n = Noise(12)
    def brick(_x, _y, u, v):
        row = math.floor(v * 30.0)
        bu = (u * 8.0 + (0.5 if row % 2 else 0.0)) % 1.0
        bv = (v * 30.0) % 1.0
        if 0.23 < u < 0.77 and 0.15 < v < 0.76:
            if u < 0.27 or u > 0.73 or v < 0.19 or abs(u - 0.5) < 0.01 or abs(v - 0.42) < 0.01:
                return (0.90, 0.89, 0.86, 0.0)
            return glass((u - 0.27) / 0.46, (v - 0.19) / 0.57, n)
        if 0.20 < u < 0.80 and 0.76 < v < 0.81:
            return (0.80, 0.78, 0.72, 0.0)
        if bu < 0.045 or bv < 0.11:
            return (0.72, 0.68, 0.62, 1.0)
        shade = 0.75 + 0.45 * n.value(math.floor(u * 8.0) * 7.3, row * 3.1, 64)
        return grain((0.62 * shade, 0.31 * shade, 0.23 * shade, 1.0), n.value(u * 20, v * 20, 64), 0.08)
    image("brick_facade", 512, brick)

    n = Noise(13)
    def concrete_facade(_x, _y, u, v):
        if 0.18 < v < 0.67:
            mullion = u < 0.018 or u > 0.982 or abs(u - 0.33) < 0.01 or abs(u - 0.66) < 0.01
            return (0.33, 0.33, 0.35, 0.0) if mullion else glass(u, (v - 0.18) / 0.49, n)
        line = abs(v - 0.84) < 0.007 or u < 0.006 or u > 0.994
        base = (0.60, 0.60, 0.58, 1.0) if line else (0.78, 0.77, 0.74, 1.0)
        return grain(base, n.fbm(u * 16, v * 16, 16, 4), 0.16)
    image("concrete_facade", 512, concrete_facade)

    n = Noise(14)
    def stone(_x, _y, u, v):
        if 0.30 < u < 0.70 and 0.10 < v < 0.82:
            if u < 0.33 or u > 0.67 or v < 0.13 or abs(u - 0.5) < 0.012:
                return (0.25, 0.22, 0.20, 0.0)
            return glass((u - 0.33) / 0.34, (v - 0.13) / 0.69, n)
        groove = (v * 8.0) % 1.0 < 0.045 or (u * 2.0) % 1.0 < 0.018
        base = (0.70, 0.64, 0.54, 1.0) if groove else (0.86, 0.80, 0.68, 1.0)
        return grain(base, n.fbm(u * 12, v * 12, 16, 4), 0.13)
    image("stone_facade", 512, stone)

    n = Noise(15)
    image("roof", 256, lambda x, y, u, v: (lambda k: (0.50 * k, 0.49 * k, 0.47 * k, 1.0))(0.75 + 0.5 * n.fbm(u * 8, v * 8, 8, 5) + 0.15 * (n.value(x * 0.9, y * 0.9, 230) - 0.5)))

    def asphalt_at(noise, x, y, u, v):
        k = 0.8 + 0.35 * noise.fbm(u * 4, v * 4, 4, 5) + 0.2 * (noise.value(x * 0.7, y * 0.7, 179) - 0.5)
        return (0.20 * k, 0.20 * k, 0.21 * k)

    n = Noise(16)
    def road(x, y, u, v):
        a = asphalt_at(n, x, y, u, v)
        edge = abs(u - 0.05) < 0.008 or abs(u - 0.95) < 0.008
        centre = abs(u - 0.5) < 0.010 and (v * 1.0) % 1.0 < 0.43
        if edge or centre:
            worn = 0.85 + 0.15 * n.value(u * 40, v * 40, 40)
            return (0.86 * worn, 0.86 * worn, 0.82 * worn, 1.0)
        return (*a, 1.0)
    image("road", 512, road)
    image("intersection", 256, lambda x, y, u, v: (*asphalt_at(n, x, y, u, v), 1.0))
    n = Noise(17)
    image("crosswalk", 256, lambda x, y, u, v: ((0.88, 0.88, 0.85, 1.0) if ((u * 7) % 1.0 < 0.5 and 0.08 < v < 0.92) else (*asphalt_at(n, x, y, u, v), 1.0)))

    n = Noise(18)
    def sidewalk(_x, _y, u, v):
        su, sv = (u * 4.0) % 1.0, (v * 4.0) % 1.0
        if su < 0.03 or sv < 0.03:
            return (0.45, 0.44, 0.42, 1.0)
        k = 0.9 + 0.2 * n.value(math.floor(u * 4) * 5.7, math.floor(v * 4) * 3.3, 64)
        return grain((0.72 * k, 0.70 * k, 0.66 * k, 1.0), n.fbm(u * 16, v * 16, 16, 4), 0.10)
    image("sidewalk", 256, sidewalk)

    n = Noise(19)
    image("concrete", 256, lambda _x, _y, u, v: grain((0.66, 0.65, 0.62, 1.0), n.fbm(u * 8, v * 8, 8, 4), 0.25))
    n = Noise(20)
    image("grass", 256, lambda x, y, u, v: (lambda k, dry, blade: tuple(list(c * k for c in mix((0.26, 0.46, 0.17), (0.45, 0.47, 0.22), max(0.0, dry - 0.45) * 2.5)) + [1.0]))(0.7 + 0.5 * n.fbm(u * 6, v * 6, 6, 5) + 0.25 * (n.value(x * 1.3, y * 0.6, 333) - 0.5), n.fbm(u * 2 + 3, v * 2, 2, 3), 0))
    n = Noise(21)
    image("bark", 256, lambda _x, _y, u, v: (lambda k: (0.36 * k, 0.27 * k, 0.19 * k, 1.0))(0.6 + 0.8 * n.fbm(u * 16, v * 2, 16, 4)))
    n = Noise(22)
    image("leaves", 256, lambda x, y, u, v: (lambda k, leaf: tuple(list(c * k for c in mix((0.16, 0.36, 0.10), (0.36, 0.50, 0.16), leaf)) + [1.0]))(0.45 + 0.8 * n.fbm(u * 8, v * 8, 8, 4) * (0.7 + 0.6 * n.value(x * 0.5, y * 0.5, 128)), n.value(x * 0.5, y * 0.5, 128)))
    n = Noise(23)
    image("metal", 256, lambda _x, _y, u, v: grain((0.25, 0.27, 0.28, 1.0), n.fbm(u * 4, v * 4, 4, 4), 0.2))

    make_person_texture()
    make_signal_texture()


def fill_region(px, size, r, fn):
    x0, y0, x1, y1 = [int(c * size) for c in r]
    pad = max(1, int(size * 0.004))
    for y in range(max(0, y0 - pad), min(size, y1 + pad)):
        for x in range(max(0, x0 - pad), min(size, x1 + pad)):
            u = (x + 0.5) / size
            v = (y + 0.5) / size
            xx = min(1, max(0, (u - r[0]) / (r[2] - r[0])))
            yy = min(1, max(0, (v - r[1]) / (r[3] - r[1])))
            px[x, y] = tuple(clamp8(c) for c in fn(xx, yy))


def make_person_texture():
    size = 512
    img = Image.new("RGBA", (size, size), (128, 128, 128, 255))
    px = img.load()
    n = Noise(25)
    for name, color, mask in [
        ("SKIN", (0.86, 0.66, 0.52), 0.0),
        ("HAIR", (0.20, 0.13, 0.08), 0.0),
        ("SHIRT", (0.92, 0.92, 0.92), 1.0),
        ("PANTS", (0.18, 0.25, 0.42), 0.0),
        ("SHOES", (0.12, 0.10, 0.09), 0.0),
    ]:
        fill_region(px, size, PERSON[name], lambda x, y, c=color, m=mask: (*[cc * (0.93 + 0.14 * n.fbm(x * 16, y * 16, 16, 3)) for cc in c], m))
    img.save(TEX_DIR / "person.png")


def make_signal_texture():
    size = 256
    img = Image.new("RGBA", (size, size), (20, 20, 20, 255))
    px = img.load()
    for name, color in [("HOUSING", (0.10, 0.10, 0.10)), ("RED", (0.32, 0.04, 0.03)), ("YELLOW", (0.34, 0.25, 0.03)), ("GREEN", (0.03, 0.24, 0.10))]:
        fill_region(px, size, SIGNAL[name], lambda x, y, c=color: (*c, 0.0))
    for y in range(size):
        for x in range(size):
            u, v = (x + 0.5) / size, (y + 0.5) / size
            if u >= 0.5 or v >= 0.5:
                lx, ly = (u * 2) % 1.0 - 0.5, (v * 2) % 1.0 - 0.5
                r = (lx * lx + ly * ly) ** 0.5
                old = tuple(c / 255.0 for c in px[x, y])
                if r > 0.42:
                    px[x, y] = tuple(clamp8(c) for c in (old[0] * 0.5, old[1] * 0.5, old[2] * 0.5, 0.0))
                elif ((lx + 0.15) ** 2 + (ly + 0.15) ** 2) ** 0.5 < 0.08:
                    px[x, y] = tuple(clamp8(c) for c in (old[0] + 0.25, old[1] + 0.25, old[2] + 0.25, 0.0))
    img.save(TEX_DIR / "signal.png")


@dataclass
class V:
    x: float
    y: float
    z: float

    def __add__(self, o): return V(self.x + o.x, self.y + o.y, self.z + o.z)
    def __sub__(self, o): return V(self.x - o.x, self.y - o.y, self.z - o.z)
    def __mul__(self, s: float): return V(self.x * s, self.y * s, self.z * s)
    def dot(self, o): return self.x * o.x + self.y * o.y + self.z * o.z
    def cross(self, o): return V(self.y * o.z - self.z * o.y, self.z * o.x - self.x * o.z, self.x * o.y - self.y * o.x)
    def norm(self):
        l = max(1e-9, math.sqrt(self.dot(self)))
        return self * (1.0 / l)


def mat_identity():
    return [[1, 0, 0, 0], [0, 1, 0, 0], [0, 0, 1, 0], [0, 0, 0, 1]]


def mat_mul(a, b):
    return [[sum(a[i][k] * b[k][j] for k in range(4)) for j in range(4)] for i in range(4)]


def tr(v):
    m = mat_identity()
    m[0][3], m[1][3], m[2][3] = v.x, v.y, v.z
    return m


def sc(s):
    return [[s, 0, 0, 0], [0, s, 0, 0], [0, 0, s, 0], [0, 0, 0, 1]]


def rz(a):
    c, s = math.cos(a), math.sin(a)
    return [[c, -s, 0, 0], [s, c, 0, 0], [0, 0, 1, 0], [0, 0, 0, 1]]


def rx(a):
    c, s = math.cos(a), math.sin(a)
    return [[1, 0, 0, 0], [0, c, -s, 0], [0, s, c, 0], [0, 0, 0, 1]]


def ry(a):
    c, s = math.cos(a), math.sin(a)
    return [[c, 0, s, 0], [0, 1, 0, 0], [-s, 0, c, 0], [0, 0, 0, 1]]


def tp(m, p):
    return V(m[0][0] * p.x + m[0][1] * p.y + m[0][2] * p.z + m[0][3], m[1][0] * p.x + m[1][1] * p.y + m[1][2] * p.z + m[1][3], m[2][0] * p.x + m[2][1] * p.y + m[2][2] * p.z + m[2][3])


def td(m, p):
    return V(m[0][0] * p.x + m[0][1] * p.y + m[0][2] * p.z, m[1][0] * p.x + m[1][1] * p.y + m[1][2] * p.z, m[2][0] * p.x + m[2][1] * p.y + m[2][2] * p.z).norm()


class Mesh:
    def __init__(self):
        self.verts = []
        self.uvs = []
        self.norms = []
        self.faces = []

    def vertex(self, p, uv, n):
        self.verts.append(p)
        self.uvs.append(uv)
        self.norms.append(n.norm())
        return len(self.verts)

    def tri(self, a, b, c):
        self.faces.append((a, b, c))

    def quad(self, pts, uvs):
        n = (pts[1] - pts[0]).cross(pts[3] - pts[0]).norm()
        ids = [self.vertex(p, uv, n) for p, uv in zip(pts, uvs)]
        self.tri(ids[0], ids[1], ids[2])
        self.tri(ids[0], ids[2], ids[3])

    def facing_quad(self, pts, uvs, outward):
        """A flat quad facing `outward`, whatever the order of its corners: two triangles,
        no centre vertex (unlike `polygon`)."""
        if (pts[1] - pts[0]).cross(pts[3] - pts[0]).dot(outward) < 0:
            pts, uvs = pts[::-1], uvs[::-1]
        self.quad(pts, uvs)

    def polygon(self, points, uvs, outward):
        cen = V(sum(p.x for p in points) / len(points), sum(p.y for p in points) / len(points), sum(p.z for p in points) / len(points))
        cuv = (sum(u for u, _ in uvs) / len(uvs), sum(v for _, v in uvs) / len(uvs))
        normal = V(0, 0, 0)
        for a, b in zip(points, points[1:] + points[:1]):
            normal = normal + a.cross(b)
        flip = normal.dot(outward) < 0
        normal = (normal * (-1 if flip else 1)).norm()
        c = self.vertex(cen, cuv, normal)
        ids = [self.vertex(p, uv, normal) for p, uv in zip(points, uvs)]
        for i in range(len(ids)):
            a, b = ids[i], ids[(i + 1) % len(ids)]
            self.tri(c, b, a) if flip else self.tri(c, a, b)

    def top(self, lo, hi, z, tile):
        uv = lambda x, y: (x / tile, -y / tile)
        self.quad([V(lo[0], lo[1], z), V(hi[0], lo[1], z), V(hi[0], hi[1], z), V(lo[0], hi[1], z)], [uv(lo[0], lo[1]), uv(hi[0], lo[1]), uv(hi[0], hi[1]), uv(lo[0], hi[1])])

    def strip(self, lo, hi, z, along_x, tile):
        c = [V(lo[0], lo[1], z), V(hi[0], lo[1], z), V(hi[0], hi[1], z), V(lo[0], hi[1], z)]
        if along_x:
            l = (hi[0] - lo[0]) / tile
            uvs = [(0, 0), (0, l), (1, l), (1, 0)]
        else:
            l = (hi[1] - lo[1]) / tile
            uvs = [(1, 0), (0, 0), (0, l), (1, l)]
        self.quad(c, uvs)

    def box(self, mat, mn, mx, region=(0, 0, 1, 1), top=True, bottom=True):
        """A box from `mn` to `mx`. `top=False` / `bottom=False` leave those faces out, e.g.
        where another surface lies in the same plane: coplanar faces z-fight (flicker)."""
        r = region
        uv = [(r[0], r[3]), (r[2], r[3]), (r[2], r[1]), (r[0], r[1])]
        def p(x, y, z): return V(mx.x if x else mn.x, mx.y if y else mn.y, mx.z if z else mn.z)
        faces = [[p(0,0,0),p(1,0,0),p(1,0,1),p(0,0,1)], [p(1,0,0),p(1,1,0),p(1,1,1),p(1,0,1)], [p(1,1,0),p(0,1,0),p(0,1,1),p(1,1,1)], [p(0,1,0),p(0,0,0),p(0,0,1),p(0,1,1)]]
        if top:
            faces.append([p(0,0,1),p(1,0,1),p(1,1,1),p(0,1,1)])
        if bottom:
            faces.append([p(0,1,0),p(1,1,0),p(1,0,0),p(0,0,0)])
        for face in faces:
            self.quad([tp(mat, q) for q in face], uv)

    def cylinder(self, mat, radius, height, seg, side=(0,0,1,1), cap=(0,0,1,1), r_top=None):
        r_top = radius if r_top is None else r_top
        rows = []
        for i in range(seg + 1):
            a = i / seg * math.tau
            n = V(math.cos(a), math.sin(a), 0)
            u = side[0] + (side[2] - side[0]) * i / seg
            rows.append((self.vertex(tp(mat, n * radius), (u, side[3]), td(mat, n)), self.vertex(tp(mat, n * r_top + V(0, 0, height)), (u, side[1]), td(mat, n))))
        for i in range(seg):
            b0, t0 = rows[i]
            b1, t1 = rows[i + 1]
            self.tri(b0, b1, t1); self.tri(b0, t1, t0)
        for z, rr, up in [(height, r_top, 1), (0, radius, -1)]:
            n = td(mat, V(0, 0, up))
            cen = self.vertex(tp(mat, V(0, 0, z)), ((cap[0] + cap[2]) / 2, (cap[1] + cap[3]) / 2), n)
            ids = []
            for i in range(seg + 1):
                a = i / seg * math.tau
                ids.append(self.vertex(tp(mat, V(math.cos(a) * rr, math.sin(a) * rr, z)), ((cap[0]+cap[2])/2 + (cap[2]-cap[0])*0.5*math.cos(a), (cap[1]+cap[3])/2 + (cap[3]-cap[1])*0.5*math.sin(a)), n))
            for i in range(seg):
                self.tri(cen, ids[i], ids[i+1]) if up > 0 else self.tri(cen, ids[i+1], ids[i])

    def ellipsoid(self, mat, radii, seg, rings, region=(0,0,1,1), inward=False):
        grid = []
        for r in range(rings + 1):
            th = math.pi * r / rings
            row = []
            for s in range(seg + 1):
                ph = math.tau * s / seg
                unit = V(math.sin(th) * math.cos(ph), math.sin(th) * math.sin(ph), math.cos(th))
                p = V(unit.x * radii.x, unit.y * radii.y, unit.z * radii.z)
                n = V(unit.x / radii.x, unit.y / radii.y, unit.z / radii.z).norm()
                if inward:
                    n = n * -1
                uv = (region[0] + (region[2] - region[0]) * s / seg, region[1] + (region[3] - region[1]) * r / rings)
                row.append(self.vertex(tp(mat, p), uv, td(mat, n)))
            grid.append(row)
        for r in range(rings):
            for s in range(seg):
                a, b, c, d = grid[r][s], grid[r][s+1], grid[r+1][s], grid[r+1][s+1]
                if r > 0:
                    self.tri(a, b, c) if inward else self.tri(a, c, b)
                if r < rings - 1:
                    self.tri(b, d, c) if inward else self.tri(b, c, d)

    def write(self, path):
        def key3(p):
            return (round(p.x, 3), round(p.y, 3), round(p.z, 3))

        def key2(t):
            return (round(t[0], 3), round(t[1], 3))

        pos, uv, norm = [], [], []
        pos_i, uv_i, norm_i = {}, {}, {}
        refs = []
        for face in self.faces:
            out = []
            for raw in face:
                i = raw - 1
                pk, uk, nk = key3(self.verts[i]), key2(self.uvs[i]), key3(self.norms[i])
                if pk not in pos_i:
                    pos_i[pk] = len(pos) + 1
                    pos.append(pk)
                if uk not in uv_i:
                    uv_i[uk] = len(uv) + 1
                    uv.append(uk)
                if nk not in norm_i:
                    norm_i[nk] = len(norm) + 1
                    norm.append(nk)
                out.append((pos_i[pk], uv_i[uk], norm_i[nk]))
            refs.append(out)
        with open(path, "w", encoding="ascii", newline="\n") as f:
            f.write("# generated by tools/generate_demo_015_city_assets.py\n")
            for x, y, z in pos:
                f.write(f"v {x:g} {y:g} {z:g}\n")
            # Wavefront v = 0 at the bottom; the engine flips to top-left (v = 1 - obj_v).
            # Our region UVs are top-left (matching the PNGs), so write the flipped v here.
            for u, v in uv:
                f.write(f"vt {u:g} {1.0 - v:g}\n")
            for x, y, z in norm:
                f.write(f"vn {x:g} {y:g} {z:g}\n")
            for face in refs:
                f.write("f " + " ".join(f"{p}/{t}/{n}" for p, t, n in face) + "\n")


def inset(r, pad=0.004):
    return (r[0] + pad, r[1] + pad, r[2] - pad, r[3] - pad)


def within(r, x, y):
    rr = inset(r)
    return (rr[0] + (rr[2] - rr[0]) * max(0, min(1, x)), rr[1] + (rr[3] - rr[1]) * max(0, min(1, y)))


# Each facade style's window opening within one bay and floor, in its texture's coordinates
# (u across, v down from the top of the floor): the painted frame and glass. Also how deep the
# window is set into the wall, and a patch of plain wall in the texture for the reveals.
WINDOWS = {
    "brick": {"u": (0.23, 0.77), "v": (0.15, 0.76), "depth": 0.15, "reveal": (0.05, 0.45)},
    "stone": {"u": (0.30, 0.70), "v": (0.10, 0.82), "depth": 0.20, "reveal": (0.15, 0.40)},
    "concrete": {"u": (0.0, 1.0), "v": (0.18, 0.67), "depth": 0.15, "reveal": (0.5, 0.92)},
    "glass": {"u": (0.025, 0.975), "v": (0.025, 0.81), "depth": 0.04, "reveal": (0.5, 0.012)},
}


class Rooms:
    """Demo 26's buildings (see `building_interiors.py`): the facades without their panes
    (`open`), the panes alone (`windows`), per style; and the shops, in place of the panes
    `shop` picks."""

    def __init__(self, styles):
        import building_interiors
        self.open = {s: Mesh() for s in styles}
        self.windows = {s: Mesh() for s in styles}
        self.shops = building_interiors.ShopBuilder()
        self.shop = None
        # The buildings of the block being made, as (min, max) boxes: a window inside one of
        # them (a neighbour's wall in front of it) can't be seen.
        self.solids = []

    def hidden(self, p: V) -> bool:
        return any(mn.x < p.x < mx.x and mn.y < p.y < mx.y and mn.z < p.z < mx.z for mn, mx in self.solids)


class Both:
    """Quads into two meshes."""

    def __init__(self, *meshes):
        self.meshes = [m for m in meshes if m is not None]

    def facing_quad(self, pts, uvs, outward):
        for m in self.meshes:
            m.facing_quad(pts, uvs, outward)


def facade_wall(mesh, a, b, z0, z1, style, rooms: Rooms | None = None):
    """A wall from `a` to `b` (looking at it from outside, `a` on the left), `z0` to `z1` high:
    a bay and floor at a time, the wall around each window opening, and the window set back
    into it: the pane (frame and glass from the texture) and the four reveals around it.
    With `rooms`, also demo 26's meshes (the same, the panes apart).

    In demo 26's panes the whole part of `u` isn't the bay's number but says which corner of the
    building the bay is at, for the window shader's corner rooms: 1 when the wall's corner on
    the left (`a`), 2 on the right (`b`), when both this window and the one round that corner
    (on the next wall, in the same floor) can be seen; 0 otherwise."""
    walls = Both(mesh, rooms.open[style]) if rooms else mesh
    length = math.sqrt((b.x - a.x) ** 2 + (b.y - a.y) ** 2)
    bays = max(1, round(length / BAY))
    floors = max(1, round((z1 - z0) / FLOOR))
    outward = V(b.y - a.y, a.x - b.x, 0).norm()
    along = (b - a) * (1.0 / bays)
    side = along.norm()
    up = V(0, 0, 1)
    window = WINDOWS[style]
    (u0, u1), (tv0, tv1) = window["u"], window["v"]
    # Heights within a floor, from its bottom (texture v runs from the top).
    h0, h1 = 1.0 - tv1, 1.0 - tv0
    back = outward * -window["depth"]
    ru, rv = window["reveal"]
    reveal_uv = [(ru - 0.004, rv + 0.004), (ru + 0.004, rv + 0.004), (ru + 0.004, rv - 0.004), (ru - 0.004, rv - 0.004)]

    for i in range(bays):
        for j in range(floors):
            origin = a + along * i + V(0, 0, z0 + j * FLOOR)

            def at(u, h, offset=V(0, 0, 0)):
                return origin + along * u + V(0, 0, FLOOR * h) + offset

            def uv(u, h):
                return (i + u, floors - j - h)

            def rect(ua, ub, ha, hb, offset, facing, into=None):
                into = into or walls
                if ub - ua < 1e-4 or hb - ha < 1e-4:
                    return
                corners = [(ua, ha), (ub, ha), (ub, hb), (ua, hb)]
                into.facing_quad([at(u, h, offset) for u, h in corners], [uv(u, h) for u, h in corners], facing)

            # The wall around the opening.
            rect(0.0, 1.0, 0.0, h0, V(0, 0, 0), outward)
            rect(0.0, 1.0, h1, 1.0, V(0, 0, 0), outward)
            rect(0.0, u0, h0, h1, V(0, 0, 0), outward)
            rect(u1, 1.0, h0, h1, V(0, 0, 0), outward)
            # The window, set back.
            rect(u0, u1, h0, h1, back, outward, mesh)
            if rooms:
                if rooms.shop and rooms.shop(origin + along * 0.5, outward, i, bays, j, z0):
                    rooms.shops.add(origin, along, outward, FLOOR, [at(u, h, back) for u, h in [(u0, h0), (u1, h0), (u1, h1), (u0, h1)]])
                else:
                    # Texture coordinates kept inside the bay (concrete's window is as wide as
                    # it), so the window shader finds the bay from them.
                    corner = 0
                    middle = (h0 + h1) / 2
                    if rooms.hidden(at(0.5, middle) + outward * 0.5):
                        pass
                    elif i == 0 and bays > 1 and not rooms.hidden(at(0, middle) - outward * (BAY / 2) - side * 0.5):
                        corner = 1
                    elif i == bays - 1 and bays > 1 and not rooms.hidden(at(1, middle) - outward * (BAY / 2) + side * 0.5):
                        corner = 2
                    ua, ub = max(u0, 0.001), min(u1, 0.999)
                    pts = [at(u, h, back) for u, h in [(ua, h0), (ub, h0), (ub, h1), (ua, h1)]]
                    uvs = [(corner + u, floors - j - h) for u, h in [(ua, h0), (ub, h0), (ub, h1), (ua, h1)]]
                    rooms.windows[style].facing_quad(pts, uvs, outward)
            # The reveals: sill, head and jambs, facing into the opening.
            front = [at(u0, h0), at(u1, h0), at(u1, h1), at(u0, h1)]
            rear = [p + back for p in front]
            for k, facing in enumerate([up, side * -1, up * -1, side]):
                q = [front[k], front[(k + 1) % 4], rear[(k + 1) % 4], rear[k]]
                walls.facing_quad(q, reveal_uv, facing)


def building(mesh, mn, mx, style, rooms=None):
    pts = [V(mn.x, mn.y, 0), V(mx.x, mn.y, 0), V(mx.x, mx.y, 0), V(mn.x, mx.y, 0)]
    for a, b in zip(pts, pts[1:] + pts[:1]):
        facade_wall(mesh, a, b, mn.z, mx.z, style, rooms)


def block_centre(i):
    return (i + 0.5 - BLOCKS / 2.0) * PITCH


def street(k):
    return (k - BLOCKS / 2.0) * PITCH


def split_lots(random):
    options = [[12], [6, 6], [4, 8], [7, 5], [4, 4, 4], [3, 5, 4], [5, 3, 4]]
    return [b * BAY for b in options[int(random.next() * len(options)) % len(options)]]


def tree(bark, leaves, base, size, random):
    full = (0, 0, 1, 1)
    t = mat_mul(tr(base), sc(size))
    bark.cylinder(t, 0.17, 3.3, 8, (0, 0, 1, 2), full, r_top=0.10)
    clumps = []
    for _ in range(3):
        clumps.append((V(random.range(-0.7, 0.7), random.range(-0.7, 0.7), random.range(3.4, 4.4)), V(random.range(1.3, 1.8), random.range(1.3, 1.8), random.range(1.1, 1.5))))
    h = int((base.x * 17 + base.y * 31) * 1000) & 0xFFFFFFFF
    local = Random(h or 17)
    for _ in range(2):
        clumps.append((V(local.range(-0.55, 0.55), local.range(-0.55, 0.55), local.range(3.55, 4.25)), V(local.range(1.1, 1.55), local.range(1.1, 1.55), local.range(0.9, 1.25))))
    for off, radii in clumps:
        leaves.ellipsoid(mat_mul(t, tr(off)), radii, 10, 7, (0, 0, 3, 2))


def lamp_post(metal, base, side):
    full = (0, 0, 1, 1)
    pole = tr(base)
    metal.cylinder(pole, 0.08, 6.5, 8, full, full)
    turn = rz(math.radians(180 + 90 * side))
    m = mat_mul(pole, turn)
    metal.box(m, V(-0.06, -0.06, 6.3), V(0.06, 2.6, 6.42), full)
    metal.box(m, V(-0.17, 2.0, 6.14), V(0.17, 2.75, 6.32), full)
    metal.cylinder(mat_mul(m, mat_mul(tr(V(0, 2.48, 6.12)), rx(math.pi / 2))), 0.18, 0.45, 10, full, full)


def traffic_light(signals, metal, base, facing):
    full = (0, 0, 1, 1)
    head = mat_mul(tr(base), rz(facing))
    metal.cylinder(tr(base), 0.08, 2.6, 8, full, full)
    signals.box(head, V(-0.22, -0.26, 2.46), V(-0.17, 0.26, 3.74), SIGNAL["HOUSING"])
    signals.box(head, V(-0.17, -0.17, 2.56), V(0.16, 0.17, 3.64), SIGNAL["HOUSING"])
    for z, reg in zip((3.44, 3.1, 2.76), (SIGNAL["RED"], SIGNAL["YELLOW"], SIGNAL["GREEN"])):
        lens = mat_mul(head, mat_mul(tr(V(0.15, 0, z)), ry(math.pi / 2)))
        signals.cylinder(lens, 0.11, 0.025, 12, reg, reg)
        signals.box(head, V(0.15, -0.14, z + 0.11), V(0.36, 0.14, z + 0.14), SIGNAL["HOUSING"])


# Demo 26's shops: on the ground floor, facing the streets the Street camera drives along (in
# a tile's coordinates: 75 m from the middle with one tile, 25 m with more), not at a corner.
SHOP_STREETS = (25.0, 75.0)
SHOP_SHARE = 0.05


def shop_picker():
    random = Random(4321)

    def shop(centre, outward, i, bays, j, z0):
        if z0 > CURB + 0.01 or j != 0 or i == 0 or i == bays - 1:
            return False
        p = centre + outward * (SIDEWALK + ROAD_HALF)
        line, along = (p.x, p.y) if abs(outward.x) > 0.5 else (p.y, p.x)
        if min(abs(abs(line) - s) for s in SHOP_STREETS) > 0.5 or abs(along) > 75.0:
            return False
        return random.next() < SHOP_SHARE
    return shop


def make_city_meshes(rooms: Rooms | None = None):
    styles = ["glass", "brick", "concrete", "stone"]
    facades = {s: Mesh() for s in styles}
    roofs = Mesh(); roads = Mesh(); intersections = Mesh(); crosswalks = Mesh()
    sidewalks = Mesh(); curbs = Mesh(); grass = Mesh()
    trunks = Mesh(); tops = Mesh(); poles = Mesh(); signals = Mesh()
    random = Random(2024)

    grass.top((-600, -600), (600, 600), -0.02, 4)
    for bi in range(BLOCKS):
        for bj in range(BLOCKS):
            cx, cy = block_centre(bi), block_centre(bj)
            outer = BLOCK / 2 + SIDEWALK
            lo, hi = (cx - outer, cy - outer), (cx + outer, cy + outer)
            # Two-step beveled curb: a short lower skirt and an inset top skirt. The top skirt
            # has no top face: it would lie at CURB, in the plane of the sidewalk and the park's
            # lawn, and z-fight with them (the lawn and pavers flickered).
            curbs.box(mat_identity(), V(lo[0], lo[1], 0), V(hi[0], hi[1], CURB * 0.55), (0, 0, 1, 1), bottom=False)
            inset_lo, inset_hi = (lo[0] + 0.10, lo[1] + 0.10), (hi[0] - 0.10, hi[1] - 0.10)
            curbs.box(mat_identity(), V(inset_lo[0], inset_lo[1], CURB * 0.55), V(inset_hi[0], inset_hi[1], CURB), (0, 0, 1, 1), top=False, bottom=False)
            if (bi, bj) == PARK:
                inner = BLOCK / 2
                lawn_lo, lawn_hi = (cx - inner, cy - inner), (cx + inner, cy + inner)
                for a, b in [(lo, (hi[0], lawn_lo[1])), ((lo[0], lawn_hi[1]), hi), ((lo[0], lawn_lo[1]), (lawn_lo[0], lawn_hi[1])), ((lawn_hi[0], lawn_lo[1]), (hi[0], lawn_hi[1]))]:
                    sidewalks.top(a, b, CURB, 2)
                grass.top(lawn_lo, lawn_hi, CURB, 4)
                for _ in range(14):
                    tree(trunks, tops, V(cx + random.range(-inner + 3, inner - 3), cy + random.range(-inner + 3, inner - 3), CURB), random.range(0.9, 1.4), random)
            else:
                sidewalks.top(lo, hi, CURB, 2)
                centre_distance = math.sqrt(cx * cx + cy * cy)
                tallest = 5 + 15 * max(0, 1 - centre_distance / 150)
                xs, ys = split_lots(random), split_lots(random)
                # The block's buildings are made after it is laid out, so that each knows its
                # neighbours (`Rooms.hidden`); in the same order.
                planned = []
                x0 = cx - BLOCK / 2
                for w in xs:
                    y0 = cy - BLOCK / 2
                    for d in ys:
                        style = styles[int(random.next() * len(styles)) % len(styles)]
                        floors = max(3, round(3 + random.next() * (tallest - 3)))
                        mn, mx = V(x0, y0, CURB), V(x0 + w, y0 + d, CURB + floors * FLOOR)
                        planned.append((style, mn, mx))
                        roofs.top((mn.x, mn.y), (mx.x, mx.y), mx.z, 8)
                        if floors >= 8 and w >= 12 and d >= 12 and random.next() < 0.5:
                            more = round(2 + random.next() * 6)
                            tmn, tmx = V(mn.x + BAY, mn.y + BAY, mx.z), V(mx.x - BAY, mx.y - BAY, mx.z + more * FLOOR)
                            planned.append((style, tmn, tmx))
                            roofs.top((tmn.x, tmn.y), (tmx.x, tmx.y), tmx.z, 8)
                        y0 += d
                    x0 += w
                if rooms:
                    rooms.solids = [(mn, mx) for _, mn, mx in planned]
                for style, mn, mx in planned:
                    building(facades[style], mn, mx, style, rooms)
            curb_line = BLOCK / 2 + SIDEWALK - 1.1
            for side in range(4):
                for k in range(3):
                    along = -12 + 12 * k
                    dx, dy = [(along, -curb_line), (curb_line, along), (-along, curb_line), (-curb_line, -along)][side]
                    p = V(cx + dx, cy + dy, CURB)
                    lamp_post(poles, p, side) if k == 1 else tree(trunks, tops, p, random.range(0.7, 0.85), random)

    far = LANE_LENGTH / 2
    edges = [-far]
    for k in range(BLOCKS + 1):
        edges += [street(k) - ROAD_HALF, street(k) + ROAD_HALF]
    edges.append(far)
    for k in range(BLOCKS + 1):
        s = street(k)
        for a, b in zip(edges[0::2], edges[1::2]):
            roads.strip((a, s - ROAD_HALF), (b, s + ROAD_HALF), 0, True, 7)
            roads.strip((s - ROAD_HALF, a), (s + ROAD_HALF, b), 0, False, 7)
        for l in range(BLOCKS + 1):
            t = street(l)
            intersections.top((s - ROAD_HALF, t - ROAD_HALF), (s + ROAD_HALF, t + ROAD_HALF), 0, 7)
            w, z = 3, 0.005
            crosswalks.strip((s + ROAD_HALF, t - ROAD_HALF), (s + ROAD_HALF + w, t + ROAD_HALF), z, True, w)
            crosswalks.strip((s - ROAD_HALF - w, t - ROAD_HALF), (s - ROAD_HALF, t + ROAD_HALF), z, True, w)
            crosswalks.strip((s - ROAD_HALF, t + ROAD_HALF), (s + ROAD_HALF, t + ROAD_HALF + w), z, False, w)
            crosswalks.strip((s - ROAD_HALF, t - ROAD_HALF - w), (s + ROAD_HALF, t - ROAD_HALF), z, False, w)
            for corner, facing in [((-1, -1), math.pi), ((1, 1), 0), ((1, -1), -math.pi / 2), ((-1, 1), math.pi / 2)]:
                traffic_light(signals, poles, V(s + corner[0] * (ROAD_HALF + 1), t + corner[1] * (ROAD_HALF + 1), CURB), facing)

    return {
        "glass_facade_mesh": facades["glass"], "brick_facade_mesh": facades["brick"],
        "concrete_facade_mesh": facades["concrete"], "stone_facade_mesh": facades["stone"],
        "roofs_mesh": roofs, "roads_mesh": roads, "intersections_mesh": intersections,
        "crosswalks_mesh": crosswalks, "sidewalks_mesh": sidewalks, "curbs_mesh": curbs,
        "grass_mesh": grass, "tree_trunks_mesh": trunks, "tree_tops_mesh": tops,
        "poles_mesh": poles, "traffic_lights_mesh": signals,
    }


def person_body():
    m = Mesh()
    def at(x, y, z): return tr(V(x, y, z))
    for t, r, reg in [
        (at(0,0,1.645), V(0.105,0.095,0.12), PERSON["SKIN"]),
        (at(-0.012,0,1.69), V(0.11,0.102,0.095), PERSON["HAIR"]),
        (at(0,0,1.49), V(0.055,0.055,0.075), PERSON["SKIN"]),
        (at(0,0,1.31), V(0.12,0.19,0.19), PERSON["SHIRT"]),
        (at(0,0,1.08), V(0.105,0.16,0.145), PERSON["SHIRT"]),
        (at(0,0,0.93), V(0.11,0.17,0.105), PERSON["PANTS"]),
    ]:
        m.ellipsoid(t, r, 18, 12, reg)
    for side in (-1, 1):
        m.ellipsoid(mat_mul(at(0, side * 0.235, 1.23), rx(math.radians(9 * side))), V(0.05,0.048,0.16), 14, 10, PERSON["SHIRT"])
        m.ellipsoid(mat_mul(at(0.01, side * 0.28, 0.95), rx(math.radians(7 * side))), V(0.042,0.04,0.14), 14, 10, PERSON["SKIN"])
        m.ellipsoid(mat_mul(at(0.015, side * 0.305, 0.765), rx(math.radians(5 * side))), V(0.045,0.03,0.07), 12, 8, PERSON["SKIN"])
    return m


# A person in parts for walking on bones (demos 15 and 26; demo 14 builds the same in code,
# `demo_014_city/geometry.rs`): each part's origin at its joint, the person facing +X, standing
# on z = 0. The joints (`walking.rs` places the bones there): the hips 0.93 up; from them the
# hip joints (0, ±0.09, -0.03) and shoulders (0, ±0.235, 0.45); the knees 0.44 below the hip
# joints, the ankles 0.41 below the knees; the elbows 0.30 below the shoulders.
HIPS_Z = 0.93


class RoughMesh(Mesh):
    """A mesh whose ellipsoids have few triangles, for a level of detail. They are a little
    larger, so that seen from afar they are as thick as the round ones, whose corners they cut."""
    def __init__(self, seg, rings):
        super().__init__()
        self.seg, self.rings = seg, rings

    def ellipsoid(self, mat, radii, seg, rings, region=(0,0,1,1), inward=False):
        step = math.tau / self.seg
        grow = min(math.sqrt(step / math.sin(step)), 1.08)
        super().ellipsoid(mat, radii * grow, self.seg, self.rings, region, inward)


# Simpler people for far away (`"lods"` in the scene files): for each level, how round its
# ellipsoids are and how far from the camera it starts. The seated people are as simple as the
# first level already, so they have only the second.
PERSON_LODS = [("mid", (8, 5), 25), ("far", (5, 4), 60)]
# From where parts of people aren't drawn at all: they are smaller than a pixel by then.
PERSON_HIDDEN_FROM = {
    "person_foot_mesh": 120, "person_forearm_mesh": 200, "person_upper_arm_mesh": 300,
    "person_torso_mesh": 400, "person_thigh_mesh": 400, "person_shin_mesh": 400,
    "seated_driver_mesh": 150, "seated_passenger_mesh": 150,
}


def lod_name(name, level):
    """`person_foot_mesh`, `far` -> `person_foot_far_mesh`."""
    return f"{name.removesuffix('_mesh')}_{level}_mesh"


def person_lods():
    """The meshes of the walking people's levels of detail, by name."""
    parts = {
        "person_torso_mesh": person_torso, "person_upper_arm_mesh": person_upper_arm,
        "person_forearm_mesh": person_forearm, "person_thigh_mesh": person_thigh,
        "person_shin_mesh": person_shin, "person_foot_mesh": person_foot,
    }
    return {lod_name(name, level): part(lambda: RoughMesh(*detail)) for level, detail, _ in PERSON_LODS for name, part in parts.items()}


def seated_lods():
    """The same for the seated people."""
    level, detail, _ = PERSON_LODS[-1]
    return {lod_name(f"seated_{who}_mesh", level): seated_person(who == "driver", lambda: RoughMesh(*detail)) for who in ("driver", "passenger")}


def add_lods(meshes):
    """Joins the scene file's `meshes` that have simpler versions with them."""
    names = {mesh["name"] for mesh in meshes}
    for mesh in meshes:
        name = mesh["name"]
        lods = [{"mesh": lod_name(name, level), "distance": distance} for level, _, distance in PERSON_LODS if lod_name(name, level) in names]
        if lods:
            mesh["lods"] = lods
        if name in PERSON_HIDDEN_FROM:
            mesh["hidden_from"] = PERSON_HIDDEN_FROM[name]


def person_torso(mesh=Mesh):
    """Head, neck, chest, belly and hips, from the hips' joint."""
    m = mesh()
    def at(x, y, z): return tr(V(x, y, z - HIPS_Z))
    for t, r, reg in [
        (at(0,0,1.645), V(0.105,0.095,0.12), PERSON["SKIN"]),
        (at(-0.012,0,1.69), V(0.11,0.102,0.095), PERSON["HAIR"]),
        (at(0,0,1.49), V(0.055,0.055,0.075), PERSON["SKIN"]),
        (at(0,0,1.31), V(0.12,0.19,0.19), PERSON["SHIRT"]),
        (at(0,0,1.08), V(0.105,0.16,0.145), PERSON["SHIRT"]),
        (at(0,0,0.93), V(0.11,0.17,0.105), PERSON["PANTS"]),
    ]:
        m.ellipsoid(t, r, 18, 12, reg)
    return m


def person_upper_arm(mesh=Mesh):
    """From the shoulder down to the elbow (the same for both sides)."""
    m = mesh()
    m.ellipsoid(tr(V(0, 0, -0.15)), V(0.05, 0.048, 0.17), 14, 10, PERSON["SHIRT"])
    return m


def person_forearm(mesh=Mesh):
    """From the elbow: the forearm and the hand."""
    m = mesh()
    m.ellipsoid(tr(V(0.01, 0, -0.13)), V(0.042, 0.04, 0.15), 14, 10, PERSON["SKIN"])
    m.ellipsoid(tr(V(0.015, 0, -0.32)), V(0.045, 0.03, 0.07), 12, 8, PERSON["SKIN"])
    return m


def person_thigh(mesh=Mesh):
    """From the hip joint down to the knee."""
    m = mesh()
    m.ellipsoid(tr(V(0, 0, -0.22)), V(0.075, 0.07, 0.25), 14, 10, PERSON["PANTS"])
    return m


def person_shin(mesh=Mesh):
    """From the knee down to the ankle."""
    m = mesh()
    m.ellipsoid(tr(V(-0.01, 0, -0.19)), V(0.056, 0.053, 0.23), 14, 10, PERSON["PANTS"])
    return m


def person_foot(mesh=Mesh):
    """From the ankle: the shoe, its sole 0.051 below the ankle."""
    m = mesh()
    m.ellipsoid(tr(V(0.06, 0, -0.015)), V(0.12, 0.045, 0.036), 12, 8, PERSON["SHOES"])
    return m


def leg_mesh():
    m = Mesh()
    m.ellipsoid(tr(V(0, 0, -0.22)), V(0.075, 0.07, 0.24), 14, 10, PERSON["PANTS"])
    m.ellipsoid(tr(V(-0.01, 0, -0.62)), V(0.055, 0.052, 0.22), 14, 10, PERSON["PANTS"])
    m.ellipsoid(tr(V(0.06, 0, -0.865)), V(0.12, 0.045, 0.036), 12, 8, PERSON["SHOES"])
    return m


def limb(m, a, b, radius, region, seg=8, rings=5):
    """An ellipsoid from `a` to `b`, `radius` thick: an arm or a leg."""
    d = b - a
    length = math.sqrt(d.dot(d))
    z = d.norm()
    x = (V(0, 0, 1) if abs(z.z) < 0.9 else V(1, 0, 0)).cross(z).norm()
    y = z.cross(x)
    c = (a + b) * 0.5
    mat = [[x.x, y.x, z.x, c.x], [x.y, y.y, z.y, c.y], [x.z, y.z, z.z, c.z], [0, 0, 0, 1]]
    m.ellipsoid(mat, V(radius, radius, length / 2 + radius * 0.4), seg, rings, region)


def seated_person(driving, mesh=Mesh):
    """A person sitting, for demo 26's vehicles: the hip at the origin, facing +X, the hands on a
    steering wheel 0.47 m ahead and 0.4 m up (`driving`) or on the lap. Low-poly (ellipsoids of
    8 x 5), as it is seen through glass and mostly from afar. In the person texture's regions,
    the shirt tinted by the node's `tint`."""
    m = mesh()
    def at(x, y, z): return tr(V(x, y, z))
    for t, r, reg in [
        (at(0.0, 0, 0.03), V(0.13, 0.17, 0.1), PERSON["PANTS"]),
        (at(-0.03, 0, 0.18), V(0.1, 0.16, 0.14), PERSON["SHIRT"]),
        (at(-0.06, 0, 0.38), V(0.11, 0.19, 0.18), PERSON["SHIRT"]),
        (at(-0.07, 0, 0.69), V(0.105, 0.095, 0.12), PERSON["SKIN"]),
        (at(-0.085, 0, 0.735), V(0.11, 0.102, 0.095), PERSON["HAIR"]),
    ]:
        m.ellipsoid(t, r, 8, 5, reg)
    limb(m, V(-0.07, 0, 0.5), V(-0.07, 0, 0.6), 0.05, PERSON["SKIN"])
    for side in (-1, 1):
        shoulder = V(-0.06, side * 0.21, 0.48)
        if driving:
            elbow, hand = V(0.17, side * 0.23, 0.3), V(0.4, side * 0.17, 0.42)
        else:
            elbow, hand = V(-0.02, side * 0.24, 0.22), V(0.24, side * 0.15, 0.12)
        limb(m, shoulder, elbow, 0.05, PERSON["SHIRT"])
        limb(m, elbow, hand, 0.042, PERSON["SKIN"])
        hip, knee, ankle = V(0.0, side * 0.1, 0.02), V(0.42, side * 0.11, 0.04), V(0.46, side * 0.11, -0.36)
        limb(m, hip, knee, 0.075, PERSON["PANTS"])
        limb(m, knee, ankle, 0.055, PERSON["PANTS"])
        m.ellipsoid(tr(ankle + V(0.06, 0, -0.03)), V(0.12, 0.045, 0.036), 8, 5, PERSON["SHOES"])
    return m


def lamp_mesh():
    """The lit lens, placed by the demo where `traffic_light` puts the painted one (0.025 deep,
    0.11 wide): smaller and deeper, so it stands 1 cm proud of it instead of z-fighting with it,
    the painted lens showing around it as a rim."""
    m = Mesh()
    m.cylinder(ry(math.pi / 2), 0.1, 0.035, 24)
    return m


def sky_dome():
    m = Mesh()
    m.ellipsoid(mat_identity(), V(1, 1, 1), 48, 24, inward=True)
    return m


def make_scene_files(mesh_names, demo_026):
    stems = ["glass_facade", "brick_facade", "concrete_facade", "stone_facade", "roof", "road", "intersection", "crosswalk", "sidewalk", "concrete", "grass", "bark", "leaves", "metal", "signal", "vehicles", "person"]
    # The atlas also holds demo 26's vehicle interiors (made by import_demo_015_city_vehicles.py),
    # its window frames, rooms and shops, and its billboards' pictures (tools/make_billboards.py).
    demo_026_stems = ["vehicle_interior"] + [f"{style}_window" for style in WINDOWS] + ["rooms", "shop", "billboards"]
    with open(ATLAS_DIR / "demo_015_city_atlas.atlist", "w", encoding="ascii", newline="\n") as f:
        f.write("\n".join(f"images/city/{s}.png" for s in stems + demo_026_stems) + "\n")
    mats = []
    for s in stems:
        if s == "glass_facade":
            vals = (90.0, 0.9, 0.55)
        elif s == "vehicles":
            vals = (60.0, 0.7, 0.25)
        elif s in ("concrete_facade", "stone_facade", "brick_facade"):
            vals = (40.0, 0.25, 0.12)
        elif s == "metal":
            vals = (30.0, 0.4, 0.1)
        elif s in ("leaves", "grass"):
            vals = (6.0, 0.05, 0.0)
        else:
            vals = (12.0, 0.1, 0.0)
        mats.append({"name": s, "shader": "Lit", "texture": {"atlas": "City", "name": s}, "uniforms": {"shininess": {"float": vals[0]}, "specularStrength": {"float": vals[1]}, "reflectivity": {"float": vals[2]}}})
    scene = {
        "atlases": [{"name": "City", "bitmap": "demo_015_city_atlas.png", "metadata": "demo_015_city_atlas.atlas"}],
        "meshes": [{"name": name, "file": f"{mesh_file(name)}.fmesh"} for name in mesh_names],
        "shaders": [
            {"name": "Lit", "vertex": "demo_015_city_shader.vert.spv", "fragment": "demo_015_city_shader.frag.spv", "model_uniform": "model", "view_uniform": "view", "projection_uniform": "proj", "texture_samplers": [{"sampler": "albedoMap", "umin": "umin", "umax": "umax", "vmin": "vmin", "vmax": "vmax"}], "shadow_matrix_uniform": "lightViewProj", "shadow_map_sampler": "shadowMap"},
            {"name": "Sky", "vertex": "demo_015_city_sky_shader.vert.spv", "fragment": "demo_015_city_sky_shader.frag.spv", "model_uniform": "model", "view_uniform": "view", "projection_uniform": "proj"},
        ],
        "materials": [{"name": "Sky", "shader": "Sky"}] + mats,
        # A tap switches between them, in this order. `Street` moves along its route through the
        # streets, `Chase` follows a car and `Above` circles over the city, every frame, moved
        # by the demo; `Crossroads` stays above the intersection at the park.
        "cameras": [
            {"name": "Street", "perspective": {"fov": 60.0}, "eye": [0.0, -75.0, 4.5], "target": [18.0, -75.0, 3.3], "up": [0.0, 0.0, 1.0], "near": 0.2, "far": 520.0},
            {"name": "Crossroads", "perspective": {"fov": 50.0}, "eye": [52.0, -58.0, 38.0], "target": [25.0, -25.0, 0.0], "up": [0.0, 0.0, 1.0], "near": 0.5, "far": 520.0},
            {"name": "Chase", "perspective": {"fov": 60.0}, "eye": [0.0, -90.0, 4.0], "target": [10.0, -90.0, 1.2], "up": [0.0, 0.0, 1.0], "near": 0.2, "far": 520.0},
            {"name": "Above", "perspective": {"fov": 55.0}, "eye": [95.0, 0.0, 60.0], "target": [0.0, 0.0, 0.0], "up": [0.0, 0.0, 1.0], "near": 1.0, "far": 520.0},
        ],
        "root": {"name": "Scene root", "children": [
            {"name": "Sky", "mesh": "sky_dome_mesh", "material": "Sky", "sky": True, "uniforms": {"sunColor": {"vec3": [1.6, 1.45, 1.2]}, "skyColor": {"vec3": [0.14, 0.32, 0.72]}, "horizonColor": {"vec3": [0.62, 0.7, 0.8]}, "groundColor": {"vec3": [0.28, 0.27, 0.26]}}},
            {"name": "City", "uniforms": {"sunColor": {"vec3": [1.6, 1.45, 1.2]}, "skyColor": {"vec3": [0.14, 0.32, 0.72]}, "horizonColor": {"vec3": [0.62, 0.7, 0.8]}, "groundColor": {"vec3": [0.28, 0.27, 0.26]}, "fogDensity": {"float": 0.0055}, "tint": {"vec3": [1.0, 1.0, 1.0]}, "emissive": {"vec3": [0.0, 0.0, 0.0]}, "transparency": {"float": 0.0}}, "children": [{"name": "Static"}]},
        ]},
    }
    add_lods(scene["meshes"])
    (RES_DIR / "demo_015_city_scene.json").write_text(json.dumps(scene, indent=2) + "\n", encoding="ascii")
    make_benchmark_scene_file(scene, demo_026)


def make_benchmark_scene_file(scene, demo_026):
    """Demo 26's scene: demo 15's, plus the vehicles with see-through windows and an interior
    (`import_demo_015_city_vehicles.py` writes them and `city_vehicles.json`), the seated
    people, and their materials: `vehicle_interior` (the seats tinted per car) and
    `vehicle_glass` (drawn transparent; tint and transparency per car)."""
    vehicles = json.loads((RES_DIR / "city_vehicles.json").read_text(encoding="ascii"))
    names = ["seated_driver_mesh", "seated_passenger_mesh"] + [lod_name(f"seated_{who}_mesh", PERSON_LODS[-1][0]) for who in ("driver", "passenger")]
    for name in VEHICLES:
        names += [f"{name}_open_mesh", f"{name}_interior_mesh", f"{name}_glass_front_mesh"]
        if vehicles[name]["rear_glass"]:
            names.append(f"{name}_glass_rear_mesh")
    scene = json.loads(json.dumps(scene))
    scene["meshes"] += [{"name": name, "file": f"{mesh_file(name)}.fmesh"} for name in names]
    for name, texture, vals in [("vehicle_interior", "vehicle_interior", (20.0, 0.2, 0.0)), ("vehicle_glass", "vehicle_interior", (90.0, 1.0, 0.6))]:
        scene["materials"].append({"name": name, "shader": "Lit", "texture": {"atlas": "City", "name": texture}, "uniforms": {"shininess": {"float": vals[0]}, "specularStrength": {"float": vals[1]}, "reflectivity": {"float": vals[2]}}})
    # The buildings' rooms (`building_interiors.py`): the facades without panes, the panes drawn
    # by the window shader (frame and rooms textures; the style's window opening, how often its
    # rooms are offices, its reflectivity), the shops and their glass.
    scene["meshes"] += [{"name": name, "file": f"{mesh_file(name)}.fmesh"} for name in demo_026["meshes"]]
    add_lods(scene["meshes"])
    scene["shaders"].append({
        "name": "Window", "vertex": "demo_015_city_shader.vert.spv", "fragment": "demo_026_city_window_shader.frag.spv",
        "model_uniform": "model", "view_uniform": "view", "projection_uniform": "proj",
        "texture_samplers": [
            {"sampler": "frameMap", "umin": "frameUmin", "umax": "frameUmax", "vmin": "frameVmin", "vmax": "frameVmax"},
            {"sampler": "roomsMap", "umin": "roomsUmin", "umax": "roomsUmax", "vmin": "roomsVmin", "vmax": "roomsVmax"},
        ],
        "shadow_matrix_uniform": "lightViewProj", "shadow_map_sampler": "shadowMap",
    })
    offices = {"glass": 0.85, "concrete": 0.6, "brick": 0.15, "stone": 0.25}
    reflectivity = {"glass": 0.55, "concrete": 0.35, "brick": 0.3, "stone": 0.3}
    for style, window in WINDOWS.items():
        (u0, u1), (v0, v1) = window["u"], window["v"]
        scene["materials"].append({
            "name": f"{style}_windows", "shader": "Window",
            "textures": [{"atlas": "City", "name": f"{style}_window"}, {"atlas": "City", "name": "rooms"}],
            "uniforms": {
                "windowU0": {"float": u0}, "windowU1": {"float": u1}, "windowV0": {"float": v0}, "windowV1": {"float": v1},
                "officeShare": {"float": offices[style]}, "reflectivity": {"float": reflectivity[style]},
                "shininess": {"float": 90.0}, "specularStrength": {"float": 0.9},
                "roomDepth": {"float": 4.0}, "roomsFar": {"float": 160.0},
                "windowDepth": {"float": window["depth"]},
                "roomAverage": {"vec3": [round(c, 4) for c in demo_026["room_average"]]},
            },
        })
    for name, vals in [("shop", (12.0, 0.1, 0.0)), ("shop_glass", (90.0, 1.0, 0.5))]:
        scene["materials"].append({"name": name, "shader": "Lit", "texture": {"atlas": "City", "name": "shop"}, "uniforms": {"shininess": {"float": vals[0]}, "specularStrength": {"float": vals[1]}, "reflectivity": {"float": vals[2]}}})
    (RES_DIR / "demo_026_city_benchmark_scene.json").write_text(json.dumps(scene, indent=2) + "\n", encoding="ascii")


def make_rooms(rooms: Rooms) -> dict:
    """Demo 26's buildings: writes the open facades, the windows, the shops and their files,
    and the textures; gives what its scene file needs."""
    import building_interiors as bi
    for style, window in WINDOWS.items():
        bi.make_window_texture(style, window, TEX_DIR / f"{style}_window.png")
    averages = bi.make_rooms_texture(TEX_DIR / "rooms.png")
    bi.make_shop_texture(TEX_DIR / "shop.png")
    meshes = {}
    for style in WINDOWS:
        meshes[f"{style}_facade_open_mesh"] = rooms.open[style]
        meshes[f"{style}_windows_mesh"] = rooms.windows[style]
    meshes["shops_mesh"] = rooms.shops.rooms
    meshes["shop_glass_mesh"] = rooms.shops.glass
    for name, mesh in meshes.items():
        mesh.write(RES_DIR / f"{mesh_file(name)}.obj")
        print(f"{name:24s} vertices={len(mesh.verts):7d} triangles={len(mesh.faces):7d}")
    bi.write_shops_file(RES_DIR / "city_shops.json", rooms.shops)
    windows = sum(len(rooms.windows[s].faces) // 2 for s in WINDOWS)
    print(f"windows per tile: {windows} ({', '.join(f'{s} {len(rooms.windows[s].faces) // 2}' for s in WINDOWS)}), shops: {len(rooms.shops.keepers)}")
    average = [sum(a[k] for a in averages) / len(averages) for k in range(3)]
    return {"meshes": list(meshes), "room_average": average}


def main():
    RES_DIR.mkdir(parents=True, exist_ok=True)
    make_textures()
    rooms = Rooms(list(WINDOWS))
    rooms.shop = shop_picker()
    meshes = make_city_meshes(rooms)
    demo_026 = make_rooms(rooms)
    meshes.update({
        "person_mesh": person_body(),
        "person_torso_mesh": person_torso(),
        "person_upper_arm_mesh": person_upper_arm(),
        "person_forearm_mesh": person_forearm(),
        "person_thigh_mesh": person_thigh(),
        "person_shin_mesh": person_shin(),
        "person_foot_mesh": person_foot(),
        "leg_mesh": leg_mesh(),
        "lamp_mesh": lamp_mesh(),
        "sky_dome_mesh": sky_dome(),
        **person_lods(),
    })
    # Demo 26's only: not in demo 15's scene file.
    for name, mesh in {"seated_driver_mesh": seated_person(True), "seated_passenger_mesh": seated_person(False), **seated_lods()}.items():
        mesh.write(RES_DIR / f"{mesh_file(name)}.obj")
        print(f"{name:24s} vertices={len(mesh.verts):7d} triangles={len(mesh.faces):7d}")
    for name, mesh in meshes.items():
        mesh.write(RES_DIR / f"{mesh_file(name)}.obj")
    make_scene_files(list(meshes.keys()) + [f"{name}_mesh" for name in VEHICLES], demo_026)
    total = 0
    for name, mesh in meshes.items():
        path = RES_DIR / f"{mesh_file(name)}.obj"
        size = path.stat().st_size
        total += size
        print(f"{name:24s} vertices={len(mesh.verts):7d} triangles={len(mesh.faces):7d} size={size/1048576:6.2f} MiB")
    print(f"OBJ total: {total/1048576:.2f} MiB")


if __name__ == "__main__":
    main()
