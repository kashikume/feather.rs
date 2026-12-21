"""Demo 26's buildings: rooms behind the windows. Used by `generate_demo_015_city_assets.py`.

- **Interior mapping** for every window: the panes are meshes of their own
  (`city_<style>_windows.obj`), drawn by `demo_026_city_window_shader`, which traces the view
  ray into a virtual room behind each pane and samples its faces from `rooms.png`. Each style's
  frame and mullions come from `<style>_window.png` (alpha 1 on the frame, 0 on the glass).
- **Real shops** for a few ground-floor windows along the Street camera's routes: a room with
  shelves, products, a counter and ceiling lights (`city_shops.obj`, textured from `shop.png`),
  behind a transparent pane (`city_shop_glass.obj`); `city_shops.json` gives where each
  shopkeeper stands and which way they face.

The textures go to `atlases/images/city/`, into the city atlas (as the vehicles' interior), so
demo 15's meshes don't change.
"""

from __future__ import annotations

import json
import math
from pathlib import Path

from PIL import Image, ImageDraw

from generate_demo_015_city_assets import V, Mesh, Noise, Random, clamp8

ROOM_TILE = 128
# Rooms: one row each, in this order (the shader's room numbers).
ROOM_TYPES = ["office", "living", "bedroom", "kitchen", "stairwell", "empty", "shop"]
# Faces: one column each (the shader's face numbers).
ROOM_FACES = ["back", "side", "floor", "ceiling", "furniture"]
# A room behind a window: as wide as a bay, as high as a floor, this deep (metres).
ROOM_DEPTH = 4.0

# Each style's window frame: its colour (sRGB) and where it is, in the window's own coordinates
# (`u` across, `v` down, 0..1 over the window opening of `WINDOWS`), as the facade textures
# paint it (`make_textures`).
FRAMES = {
    "glass": (0.80, 0.82, 0.86),
    "brick": (0.90, 0.89, 0.86),
    "concrete": (0.33, 0.33, 0.35),
    "stone": (0.25, 0.22, 0.20),
}


def is_frame(style: str, u: float, v: float) -> bool:
    """`u`, `v`: the facade texture's coordinates (within a bay and floor)."""
    if style == "glass":
        return u < 0.025 or u > 0.975 or v < 0.025 or abs(u - 0.5) < 0.009 or abs(u - 0.25) < 0.006 or abs(u - 0.75) < 0.006
    if style == "brick":
        return u < 0.27 or u > 0.73 or v < 0.19 or abs(u - 0.5) < 0.01 or abs(v - 0.42) < 0.01
    if style == "concrete":
        return u < 0.018 or u > 0.982 or abs(u - 0.33) < 0.01 or abs(u - 0.66) < 0.01
    if style == "stone":
        return u < 0.33 or u > 0.67 or v < 0.13 or abs(u - 0.5) < 0.012
    raise ValueError(style)


def make_window_texture(style: str, window: dict, path: Path):
    size = 256
    img = Image.new("RGBA", (size, size))
    px = img.load()
    (u0, u1), (v0, v1) = window["u"], window["v"]
    r, g, b = FRAMES[style]
    for y in range(size):
        for x in range(size):
            # Several samples a pixel, so thin mullions keep their width when filtered.
            covered = 0
            for sx in (0.25, 0.75):
                for sy in (0.25, 0.75):
                    u = u0 + (u1 - u0) * (x + sx) / size
                    v = v0 + (v1 - v0) * (y + sy) / size
                    covered += is_frame(style, u, v)
            a = covered / 4
            px[x, y] = (clamp8(r), clamp8(g), clamp8(b), clamp8(a))
    img.save(path)


# --- The rooms' texture --------------------------------------------------------------------


def rgb(c, k=1.0):
    return tuple(clamp8(min(1.0, x * k)) for x in c)


class Tile:
    """Drawing into one face of one room: coordinates 0..1, `v` down."""

    def __init__(self, img: Image.Image, draw: ImageDraw.ImageDraw, column: int, row: int):
        self.img, self.draw = img, draw
        self.x0, self.y0 = column * ROOM_TILE, row * ROOM_TILE

    def rect(self, u0, v0, u1, v1, colour, alpha=1.0):
        s = ROOM_TILE
        box = [self.x0 + round(u0 * s), self.y0 + round(v0 * s), self.x0 + round(u1 * s) - 1, self.y0 + round(v1 * s) - 1]
        if box[2] < box[0] or box[3] < box[1]:
            return
        self.draw.rectangle(box, fill=rgb(colour) + (clamp8(alpha),))

    def fill(self, colour, noise: Noise | None = None, amount=0.0, alpha=1.0):
        px = self.img.load()
        for y in range(ROOM_TILE):
            for x in range(ROOM_TILE):
                k = 1.0 + (amount * (noise.fbm(x / 8.0, y / 8.0, 16, 3) - 0.5) if noise else 0.0)
                px[self.x0 + x, self.y0 + y] = rgb(colour, k) + (clamp8(alpha),)

    def planks(self, colour, n: Noise, across: bool = True):
        px = self.img.load()
        for y in range(ROOM_TILE):
            for x in range(ROOM_TILE):
                a, b = (x, y) if across else (y, x)
                board = b // 16
                k = 0.85 + 0.2 * n.value(board * 3.7, a / 40.0 + board, 64) + 0.08 * (n.fbm(a / 3.0, b / 12.0, 64, 2) - 0.5)
                if b % 16 == 0:
                    k *= 0.7
                px[self.x0 + x, self.y0 + y] = rgb(colour, k) + (255,)

    def checker(self, a, b, cells=8):
        px = self.img.load()
        for y in range(ROOM_TILE):
            for x in range(ROOM_TILE):
                c = a if ((x * cells // ROOM_TILE) + (y * cells // ROOM_TILE)) % 2 == 0 else b
                px[self.x0 + x, self.y0 + y] = rgb(c) + (255,)


def make_rooms_texture(path: Path) -> list[tuple[float, float, float]]:
    """Paints every room type's faces; gives each type's average colour (linear) for the
    shader's far windows."""
    img = Image.new("RGBA", (ROOM_TILE * len(ROOM_FACES), ROOM_TILE * 8), (0, 0, 0, 0))
    draw = ImageDraw.Draw(img)
    n = Noise(61)

    def tile(room: str, face: str) -> Tile:
        return Tile(img, draw, ROOM_FACES.index(face), ROOM_TYPES.index(room))

    # Walls are painted 3.5 m high and 3 m wide (back) or 4 m deep (side): heights as `v`
    # from the ceiling (0) to the floor (1). The furniture card stands halfway in.
    def skirting(t, colour=(0.5, 0.5, 0.5)):
        t.rect(0, 0.96, 1, 1, colour)

    # Office: grey carpet, light panels, a whiteboard; desks with screens and chairs.
    wall = (0.84, 0.85, 0.86)
    for face in ("back", "side"):
        t = tile("office", face)
        t.fill(wall, n, 0.05)
        skirting(t)
    t = tile("office", "back")
    t.rect(0.2, 0.3, 0.75, 0.55, (0.97, 0.97, 0.97))
    t.rect(0.2, 0.55, 0.75, 0.57, (0.6, 0.6, 0.62))
    t = tile("office", "side")
    t.rect(0.55, 0.3, 0.75, 0.96, (0.55, 0.45, 0.35))
    tile("office", "floor").fill((0.36, 0.38, 0.42), n, 0.3)
    t = tile("office", "ceiling")
    t.fill((0.92, 0.92, 0.9))
    for k in range(2):
        t.rect(0.2 + 0.4 * k, 0.15, 0.4 + 0.4 * k, 0.85, (1.0, 1.0, 0.97))
    t = tile("office", "furniture")
    for k in range(2):
        x = 0.06 + 0.5 * k
        t.rect(x, 0.72, x + 0.4, 0.75, (0.75, 0.72, 0.66))
        t.rect(x + 0.02, 0.75, x + 0.04, 1.0, (0.3, 0.3, 0.3))
        t.rect(x + 0.36, 0.75, x + 0.38, 1.0, (0.3, 0.3, 0.3))
        t.rect(x + 0.12, 0.6, x + 0.28, 0.71, (0.1, 0.1, 0.12))
        t.rect(x + 0.14, 0.62, x + 0.26, 0.69, (0.35, 0.55, 0.75))
        t.rect(x + 0.15, 0.78, x + 0.27, 0.86, (0.15, 0.15, 0.18))

    # Living room: warm walls, a picture and shelves, wooden floor; a sofa, a lamp, a plant.
    wall = (0.88, 0.80, 0.66)
    for face in ("back", "side"):
        t = tile("living", face)
        t.fill(wall, n, 0.06)
        skirting(t, (0.95, 0.95, 0.92))
    t = tile("living", "back")
    t.rect(0.3, 0.3, 0.62, 0.52, (0.25, 0.2, 0.15))
    t.rect(0.32, 0.32, 0.6, 0.5, (0.35, 0.55, 0.7))
    t.rect(0.32, 0.43, 0.6, 0.5, (0.3, 0.5, 0.25))
    t = tile("living", "side")
    t.rect(0.4, 0.35, 0.9, 0.96, (0.45, 0.3, 0.2))
    for k in range(4):
        t.rect(0.42, 0.42 + 0.14 * k, 0.88, 0.43 + 0.14 * k, (0.3, 0.2, 0.12))
        for b in range(6):
            t.rect(0.44 + b * 0.07, 0.36 + 0.14 * k, 0.49 + b * 0.07, 0.42 + 0.14 * k, [(0.7, 0.2, 0.2), (0.2, 0.4, 0.7), (0.9, 0.8, 0.3)][(b + k) % 3])
    tile("living", "floor").planks((0.6, 0.42, 0.26), n)
    tile("living", "ceiling").fill((0.95, 0.94, 0.9))
    t = tile("living", "furniture")
    t.rect(0.15, 0.74, 0.75, 0.94, (0.55, 0.22, 0.2))
    t.rect(0.15, 0.66, 0.75, 0.76, (0.6, 0.25, 0.22))
    t.rect(0.12, 0.7, 0.18, 0.94, (0.5, 0.2, 0.18))
    t.rect(0.72, 0.7, 0.78, 0.94, (0.5, 0.2, 0.18))
    t.rect(0.86, 0.45, 0.87, 1.0, (0.2, 0.2, 0.2))
    t.rect(0.83, 0.4, 0.9, 0.47, (1.0, 0.92, 0.7))
    t.rect(0.02, 0.85, 0.08, 1.0, (0.55, 0.35, 0.25))
    t.rect(0.0, 0.66, 0.1, 0.86, (0.25, 0.5, 0.22))

    # Bedroom: pale blue, a wardrobe, a bed.
    wall = (0.72, 0.8, 0.88)
    for face in ("back", "side"):
        t = tile("bedroom", face)
        t.fill(wall, n, 0.05)
        skirting(t, (0.95, 0.95, 0.95))
    t = tile("bedroom", "back")
    t.rect(0.6, 0.25, 0.95, 0.96, (0.78, 0.7, 0.58))
    t.rect(0.775, 0.25, 0.78, 0.96, (0.5, 0.42, 0.32))
    t = tile("bedroom", "side")
    t.rect(0.3, 0.3, 0.55, 0.5, (0.9, 0.9, 0.85))
    tile("bedroom", "floor").planks((0.7, 0.55, 0.38), n)
    tile("bedroom", "ceiling").fill((0.95, 0.95, 0.95))
    t = tile("bedroom", "furniture")
    t.rect(0.1, 0.55, 0.6, 0.78, (0.55, 0.4, 0.28))
    t.rect(0.1, 0.78, 0.6, 0.86, (0.95, 0.95, 0.97))
    t.rect(0.1, 0.84, 0.6, 0.97, (0.35, 0.45, 0.7))
    t.rect(0.65, 0.82, 0.8, 0.97, (0.55, 0.4, 0.28))

    # Kitchen: white tiles, cabinets and a worktop; a table and chairs.
    for face in ("back", "side"):
        t = tile("kitchen", face)
        t.fill((0.93, 0.93, 0.9), n, 0.03)
    t = tile("kitchen", "back")
    t.rect(0.0, 0.72, 1.0, 0.74, (0.3, 0.3, 0.32))
    t.rect(0.0, 0.74, 1.0, 0.98, (0.45, 0.6, 0.55))
    t.rect(0.0, 0.2, 1.0, 0.48, (0.45, 0.6, 0.55))
    for k in range(5):
        t.rect(0.2 * k, 0.2, 0.2 * k + 0.005, 0.48, (0.3, 0.4, 0.38))
        t.rect(0.2 * k, 0.74, 0.2 * k + 0.005, 0.98, (0.3, 0.4, 0.38))
    t = tile("kitchen", "side")
    t.rect(0.2, 0.25, 0.45, 0.98, (0.85, 0.85, 0.87))
    tile("kitchen", "floor").checker((0.85, 0.85, 0.82), (0.3, 0.3, 0.32))
    tile("kitchen", "ceiling").fill((0.96, 0.96, 0.96))
    t = tile("kitchen", "furniture")
    t.rect(0.25, 0.75, 0.75, 0.78, (0.65, 0.5, 0.35))
    t.rect(0.28, 0.78, 0.3, 1.0, (0.45, 0.33, 0.22))
    t.rect(0.7, 0.78, 0.72, 1.0, (0.45, 0.33, 0.22))
    for x in (0.15, 0.78):
        t.rect(x, 0.62, x + 0.04, 1.0, (0.45, 0.33, 0.22))
        t.rect(x - 0.02, 0.8, x + 0.08, 0.83, (0.45, 0.33, 0.22))

    # Stairwell: green-grey, a door, a handrail; nothing in the middle.
    for face in ("back", "side"):
        t = tile("stairwell", face)
        t.fill((0.62, 0.68, 0.62), n, 0.08)
        t.rect(0, 0.6, 1, 1, (0.48, 0.54, 0.48))
    t = tile("stairwell", "back")
    t.rect(0.35, 0.35, 0.65, 0.98, (0.55, 0.42, 0.3))
    t.rect(0.6, 0.65, 0.62, 0.68, (0.85, 0.8, 0.4))
    t = tile("stairwell", "side")
    for k in range(32):
        t.rect(k / 32, 0.55 - k * 0.015, (k + 1) / 32, 0.56 - k * 0.015, (0.25, 0.25, 0.25))
    tile("stairwell", "floor").fill((0.55, 0.55, 0.53), n, 0.2)
    tile("stairwell", "ceiling").fill((0.85, 0.85, 0.83))
    tile("stairwell", "furniture").fill((0, 0, 0), alpha=0.0)

    # Empty, unlit: bare grey, a few boxes.
    for face in ("back", "side", "ceiling"):
        tile("empty", face).fill((0.55, 0.55, 0.55), n, 0.2)
    tile("empty", "floor").fill((0.45, 0.44, 0.42), n, 0.3)
    t = tile("empty", "furniture")
    t.rect(0.1, 0.82, 0.3, 1.0, (0.6, 0.48, 0.32))
    t.rect(0.15, 0.7, 0.28, 0.82, (0.55, 0.43, 0.28))
    t.rect(0.7, 0.86, 0.85, 1.0, (0.6, 0.48, 0.32))

    # Shop (ground floor): white, shelves full of goods, a bright ceiling; a rack and a counter.
    goods = [(0.8, 0.2, 0.2), (0.2, 0.5, 0.8), (0.95, 0.8, 0.2), (0.3, 0.65, 0.3), (0.9, 0.5, 0.15), (0.6, 0.3, 0.6)]
    for face in ("back", "side"):
        t = tile("shop", face)
        t.fill((0.95, 0.95, 0.93))
        t.rect(0.0, 0.25, 1.0, 0.96, (0.75, 0.72, 0.68))
        r = Random(91 if face == "back" else 92)
        for k in range(5):
            y = 0.3 + 0.14 * k
            t.rect(0.0, y + 0.1, 1.0, y + 0.115, (0.5, 0.48, 0.45))
            x = 0.0
            while x < 1.0:
                w = 0.03 + 0.04 * r.next()
                t.rect(x, y + 0.1 - (0.04 + 0.05 * r.next()), min(1.0, x + w), y + 0.1, goods[int(r.next() * len(goods)) % len(goods)])
                x += w + 0.005
    tile("shop", "floor").checker((0.9, 0.9, 0.88), (0.75, 0.75, 0.73), 6)
    t = tile("shop", "ceiling")
    t.fill((0.95, 0.95, 0.95))
    for k in range(3):
        t.rect(0.1 + 0.3 * k, 0.1, 0.3 + 0.3 * k, 0.9, (1.0, 1.0, 1.0))
    t = tile("shop", "furniture")
    t.rect(0.6, 0.7, 0.95, 1.0, (0.4, 0.3, 0.22))
    t.rect(0.62, 0.66, 0.72, 0.7, (0.15, 0.15, 0.17))
    t.rect(0.05, 0.5, 0.35, 1.0, (0.6, 0.6, 0.6))
    r = Random(93)
    for k in range(4):
        for b in range(5):
            t.rect(0.06 + b * 0.058, 0.55 + 0.12 * k, 0.1 + b * 0.058, 0.6 + 0.12 * k, goods[int(r.next() * len(goods)) % len(goods)])

    img.save(path)

    averages = []
    px = img.load()
    for row in range(len(ROOM_TYPES)):
        total = [0.0, 0.0, 0.0]
        count = 0
        for column in range(4):
            for y in range(0, ROOM_TILE, 4):
                for x in range(0, ROOM_TILE, 4):
                    p = px[column * ROOM_TILE + x, row * ROOM_TILE + y]
                    for k in range(3):
                        total[k] += (p[k] / 255.0) ** 2.2
                    count += 1
        averages.append(tuple(c / count for c in total))
    return averages


# --- Shops with real geometry ---------------------------------------------------------------

SHOP_SWATCHES = ["floor", "wall_a", "wall_b", "wall_c", "shelf", "counter", "light", "till",
                 "goods_a", "goods_b", "goods_c", "goods_d", "goods_e", "goods_f", "glass", "ceiling"]
SHOP_COLOURS = {
    "floor": (0.82, 0.82, 0.8), "wall_a": (0.96, 0.95, 0.92), "wall_b": (0.85, 0.92, 0.86),
    "wall_c": (0.95, 0.88, 0.78), "shelf": (0.62, 0.6, 0.58), "counter": (0.45, 0.32, 0.22),
    "light": (1.0, 1.0, 0.98), "till": (0.12, 0.12, 0.14), "goods_a": (0.85, 0.2, 0.2),
    "goods_b": (0.2, 0.45, 0.85), "goods_c": (0.95, 0.8, 0.2), "goods_d": (0.3, 0.65, 0.3),
    "goods_e": (0.92, 0.5, 0.15), "goods_f": (0.6, 0.3, 0.65), "glass": (0.93, 0.95, 0.96),
    "ceiling": (0.95, 0.95, 0.95),
}
SHOP_GRID = 4
SHOP_SWATCH = 32


def shop_uv(swatch: str) -> tuple[float, float]:
    k = SHOP_SWATCHES.index(swatch)
    return (((k % SHOP_GRID) + 0.5) / SHOP_GRID, ((k // SHOP_GRID) + 0.5) / SHOP_GRID)


def make_shop_texture(path: Path):
    n = Noise(71)
    img = Image.new("RGBA", (SHOP_GRID * SHOP_SWATCH, SHOP_GRID * SHOP_SWATCH))
    px = img.load()
    for k, swatch in enumerate(SHOP_SWATCHES):
        x0, y0 = (k % SHOP_GRID) * SHOP_SWATCH, (k // SHOP_GRID) * SHOP_SWATCH
        alpha = 1.0 if swatch == "glass" else 0.0
        for y in range(SHOP_SWATCH):
            for x in range(SHOP_SWATCH):
                g = 1.0 + 0.04 * (n.fbm((x0 + x) / 3.0, (y0 + y) / 3.0, 128, 2) - 0.5)
                px[x0 + x, y0 + y] = rgb(SHOP_COLOURS[swatch], g) + (clamp8(alpha),)
    img.save(path)


class ShopBuilder:
    """Collects the shops' rooms and windows (in a tile's coordinates)."""

    def __init__(self):
        self.rooms = Mesh()
        self.glass = Mesh()
        self.keepers = []
        self.random = Random(1234)

    def frame(self, origin: V, along: V, outward: V):
        """Local (x across the bay, d into the building, z up) to the tile's coordinates."""
        inward = outward * -1
        up = V(0, 0, 1)

        def at(x, d, z):
            return origin + along * x + inward * d + up * z
        return at

    def quad(self, mesh, pts, facing, swatch):
        uv = shop_uv(swatch)
        mesh.facing_quad(pts, [uv] * 4, facing)

    def box(self, at, x0, d0, z0, x1, d1, z1, swatch, outward, along):
        """A box in the room's frame: every face facing out of the box."""
        up = V(0, 0, 1)
        inward = outward * -1
        c = lambda x, d, z: at(x, d, z)
        faces = [
            ([c(x0, d0, z0), c(x1, d0, z0), c(x1, d0, z1), c(x0, d0, z1)], outward),
            ([c(x0, d1, z0), c(x1, d1, z0), c(x1, d1, z1), c(x0, d1, z1)], inward),
            ([c(x0, d0, z0), c(x0, d1, z0), c(x0, d1, z1), c(x0, d0, z1)], along * -1),
            ([c(x1, d0, z0), c(x1, d1, z0), c(x1, d1, z1), c(x1, d0, z1)], along),
            ([c(x0, d0, z1), c(x1, d0, z1), c(x1, d1, z1), c(x0, d1, z1)], up),
            ([c(x0, d0, z0), c(x1, d0, z0), c(x1, d1, z0), c(x0, d1, z0)], up * -1),
        ]
        for pts, facing in faces:
            self.quad(self.rooms, pts, facing, swatch)

    def add(self, origin: V, along_bay: V, outward: V, height: float, pane: list[V]):
        """A shop behind the bay from `origin` (its bottom left, seen from outside, on the wall)
        `along_bay` wide, `height` high; `pane`: the window's corners, set back."""
        width = math.sqrt(along_bay.dot(along_bay))
        along = along_bay * (1.0 / width)
        at = self.frame(origin, along, outward)
        inward = outward * -1
        up = V(0, 0, 1)
        r = self.random
        depth = 5.0
        wall = ["wall_a", "wall_b", "wall_c"][int(r.next() * 3) % 3]
        x0, x1, top = 0.02, width - 0.02, height - 0.08
        # The room, its faces facing in.
        self.quad(self.rooms, [at(x0, 0, 0.01), at(x1, 0, 0.01), at(x1, depth, 0.01), at(x0, depth, 0.01)], up, "floor")
        self.quad(self.rooms, [at(x0, 0, top), at(x1, 0, top), at(x1, depth, top), at(x0, depth, top)], up * -1, "ceiling")
        self.quad(self.rooms, [at(x0, depth, 0), at(x1, depth, 0), at(x1, depth, top), at(x0, depth, top)], outward, wall)
        self.quad(self.rooms, [at(x0, 0, 0), at(x0, depth, 0), at(x0, depth, top), at(x0, 0, top)], along, wall)
        self.quad(self.rooms, [at(x1, 0, 0), at(x1, depth, 0), at(x1, depth, top), at(x1, 0, top)], along * -1, wall)
        # Ceiling lights.
        for k in range(3):
            d = 0.8 + 1.4 * k
            self.box(at, 0.8, d, top - 0.04, width - 0.8, d + 0.5, top - 0.005, "light", outward, along)
        goods = ["goods_a", "goods_b", "goods_c", "goods_d", "goods_e", "goods_f"]

        def shelf(xa, xb, da, db, facing_out):
            """Shelf boards with goods on them, uprights at the ends."""
            for z in (0.15, 0.6, 1.05, 1.5, 1.95):
                self.box(at, xa, da, z, xb, db, z + 0.03, "shelf", outward, along)
                # Goods: boxes of random sizes along the board.
                if facing_out == "x":
                    x = xa + 0.02
                    while x < xb - 0.1:
                        w = 0.08 + 0.12 * r.next()
                        h = 0.12 + 0.25 * r.next()
                        self.box(at, x, da + 0.03, z + 0.03, min(x + w, xb - 0.02), db - 0.03, z + 0.03 + h, goods[int(r.next() * 6) % 6], outward, along)
                        x += w + 0.02
                else:
                    d = da + 0.02
                    while d < db - 0.1:
                        w = 0.08 + 0.12 * r.next()
                        h = 0.12 + 0.25 * r.next()
                        self.box(at, xa + 0.03, d, z + 0.03, xb - 0.03, min(d + w, db - 0.02), z + 0.03 + h, goods[int(r.next() * 6) % 6], outward, along)
                        d += w + 0.02
            if facing_out == "x":
                for x in (xa, xb - 0.04):
                    self.box(at, x, da, 0, x + 0.04, db, 2.3, "shelf", outward, along)
            else:
                for d in (da, db - 0.04):
                    self.box(at, xa, d, 0, xb, d + 0.04, 2.3, "shelf", outward, along)

        shelf(0.15, width - 0.15, depth - 0.45, depth - 0.05, "x")
        shelf(0.05, 0.45, 1.2, depth - 0.6, "d")
        # The counter with a till, by the right wall near the window.
        cx0, cx1 = width - 1.1, width - 0.2
        self.box(at, cx0, 1.3, 0, cx1, 1.8, 1.0, "counter", outward, along)
        self.box(at, cx0 + 0.15, 1.4, 1.0, cx0 + 0.45, 1.65, 1.25, "till", outward, along)
        # The shopkeeper stands behind it, facing the street.
        keeper = at((cx0 + cx1) / 2, 2.25, 0)
        self.keepers.append({"x": round(keeper.x, 3), "y": round(keeper.y, 3), "z": round(keeper.z, 3),
                             "heading": round(math.atan2(outward.y, outward.x), 4)})
        # The window: transparent, in the pane's place.
        uv = shop_uv("glass")
        self.glass.facing_quad(pane, [uv] * 4, outward)


def write_shops_file(path: Path, builder: ShopBuilder):
    path.write_text(json.dumps({"shopkeepers": builder.keepers}, indent=2) + "\n", encoding="ascii")
