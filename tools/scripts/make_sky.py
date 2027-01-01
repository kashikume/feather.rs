"""Writes the skybox demo's sky (demo 38): the six faces of a cube map, sky_<face>.jpg.

Usage: blender --background --python tools/scripts/make_sky.py -- <output dir> [size] [--labels]

The repository's copies are made with:
    blender --background --python tools/scripts/make_sky.py -- apps/testapp/resources

Size is the faces' width and height in pixels, 1024 by default. The faces are as the engine's
`CubeFaces` wants them: seen from the inside, front +Y, right +X, up +Z.

The picture is computed for every pixel's direction, so the faces meet without seams: a blue
gradient, paler at the horizon, the sun (towards `SUN`, as the demo's light), clouds on a flat
layer above, and hills in the haze. The same numbers always give the same picture.

With --labels, every face instead has its own colour, a letter (Front, Back, Left, Right, Up,
Down) and a border: to check which face is where, and that none is turned or mirrored.

Runs in Blender for its numpy and its JPEG writer; nothing else of it is used.
"""

import os
import sys

import bpy
import numpy as np

# Towards the sun; the demo's scene file has the same as its light.
SUN = np.array([0.75, 0.45, 0.5])
SUN = SUN / np.linalg.norm(SUN)

QUALITY = 90

# For image coordinates u (right) and v (down), -1..1: the direction seen there.
FACES = {
    "right": lambda u, v, one: (one, -u, -v),
    "left": lambda u, v, one: (-one, u, -v),
    "up": lambda u, v, one: (u, v, one),
    "down": lambda u, v, one: (u, -v, -one),
    "front": lambda u, v, one: (u, one, -v),
    "back": lambda u, v, one: (-u, -one, -v),
}

LETTERS = {
    "right": ("11110 10001 10001 11110 10100 10010 10001", (0.75, 0.25, 0.20)),
    "left": ("10000 10000 10000 10000 10000 10000 11111", (0.20, 0.60, 0.65)),
    "up": ("10001 10001 10001 10001 10001 10001 01110", (0.25, 0.40, 0.80)),
    "down": ("11110 10001 10001 10001 10001 10001 11110", (0.45, 0.35, 0.25)),
    "front": ("11111 10000 10000 11110 10000 10000 10000", (0.25, 0.60, 0.25)),
    "back": ("11110 10001 10001 11110 10001 10001 11110", (0.70, 0.60, 0.20)),
}


def smoothstep(e0, e1, x):
    t = np.clip((x - e0) / (e1 - e0), 0.0, 1.0)
    return t * t * (3.0 - 2.0 * t)


def mix(a, b, t):
    return a + (b - a) * t


def noise(x, y, table):
    """Smooth noise, 0..1, from a square table of random numbers that repeats."""
    n = table.shape[0]
    xi, yi = np.floor(x), np.floor(y)
    tx, ty = x - xi, y - yi
    tx, ty = (t * t * t * (t * (t * 6.0 - 15.0) + 10.0) for t in (tx, ty))
    x0, y0 = xi.astype(np.int64) % n, yi.astype(np.int64) % n
    x1, y1 = (x0 + 1) % n, (y0 + 1) % n
    top = mix(table[y0, x0], table[y0, x1], tx)
    bottom = mix(table[y1, x0], table[y1, x1], tx)
    return mix(top, bottom, ty)


def fractal(x, y, table, octaves):
    total, amplitude, weight = 0.0, 0.5, 0.0
    for octave in range(octaves):
        total = total + amplitude * noise(x + 17.3 * octave, y - 9.1 * octave, table)
        weight += amplitude
        amplitude *= 0.5
        # Turned a little each time, so that the grids don't show.
        x, y = 1.6 * x - 1.2 * y, 1.2 * x + 1.6 * y
    return total / weight


def sky(d, table):
    """Colours (sRGB, 0..1) in the directions `d` (unit vectors, last axis x, y, z)."""
    x, y, z = d[..., 0], d[..., 1], d[..., 2]
    up = np.maximum(z, 0.0)[..., None]
    horizon = np.array([0.74, 0.84, 0.93])
    color = mix(horizon, np.array([0.13, 0.33, 0.68]), up ** 0.55)

    sun = np.maximum(d @ SUN, 0.0)[..., None]
    warm = np.array([1.0, 0.95, 0.82])
    color = color + warm * (0.22 * sun ** 8 + 0.35 * sun ** 90)

    # Clouds on a flat layer: closer together towards the horizon, where the haze takes them.
    away = 1.0 / (np.maximum(z, 0.0) + 0.09)
    cx, cy = x * away * 1.3 + 3.7, y * away * 1.3 + 8.2
    bend = fractal(cx * 0.7, cy * 0.7, table, 3)
    shape = fractal(cx + 1.5 * bend, cy + 1.1 * bend, table, 7)
    cover = smoothstep(0.50, 0.68, shape)
    # Thicker away from the sun's side: darker.
    side = fractal(cx + 1.5 * bend + 0.22 * SUN[0], cy + 1.1 * bend + 0.22 * SUN[1], table, 5)
    shade = np.clip(0.55 + 2.6 * (shape - side) - 0.9 * (shape - 0.6), 0.0, 1.0)[..., None]
    cloud = mix(np.array([0.62, 0.68, 0.77]), np.array([1.0, 0.99, 0.97]), shade)
    cloud = cloud + warm * 0.12 * sun ** 6
    cover = (cover * smoothstep(0.015, 0.22, z))[..., None]
    color = mix(color, cloud, cover * 0.93)

    # The sun itself, behind the clouds.
    disc = smoothstep(0.99955, 0.99975, d @ SUN)[..., None]
    color = mix(color, np.array([1.0, 0.99, 0.94]), disc * (1.0 - 0.8 * cover))

    # Hills, one range behind the other, each paler. Their heights go by direction on a circle,
    # so they close.
    flat = np.sqrt(x * x + y * y) + 1e-9
    ax, ay = x / flat, y / flat
    slope = z / flat
    ranges = [
        (0.085, 2.6, 30.0, (0.56, 0.67, 0.78)),
        (0.055, 4.1, 50.0, (0.41, 0.53, 0.60)),
        (0.022, 6.3, 70.0, (0.28, 0.40, 0.36)),
    ]
    for height, scale, offset, tone in ranges:
        top = height * (2.0 * fractal(ax * scale + offset, ay * scale + offset, table, 6) - 0.45)
        there = smoothstep(0.0, 0.0022, top - slope)[..., None]
        color = mix(color, np.array(tone), there)
    # The land in front of them: darker downwards.
    below = smoothstep(0.0, 0.9, -z)[..., None]
    grain = fractal(x / (np.abs(z) + 0.05) * 2.0, y / (np.abs(z) + 0.05) * 2.0, table, 5)
    land = mix(np.array([0.29, 0.41, 0.34]), np.array([0.20, 0.27, 0.17]), below)
    land = land * (0.86 + 0.28 * grain[..., None])
    return mix(color, land, smoothstep(0.004, 0.03, -z)[..., None])


def label(name, u, v):
    rows, tone = LETTERS[name]
    bits = np.array([[int(c) for c in row] for row in rows.split()])
    color = np.broadcast_to(np.array(tone), u.shape + (3,)).copy()
    column = np.floor((u / 0.9 + 0.5) * 5).astype(int)
    row = np.floor((v / 1.26 + 0.5) * 7).astype(int)
    inside = (column >= 0) & (column < 5) & (row >= 0) & (row < 7)
    lit = np.zeros(u.shape, bool)
    lit[inside] = bits[row[inside], column[inside]] == 1
    color[lit] = 1.0
    color[np.maximum(np.abs(u), np.abs(v)) > 0.97] = 0.05
    return color


def save(path, color):
    size = color.shape[0]
    image = bpy.data.images.new(os.path.basename(path), size, size)
    pixels = np.ones((size, size, 4), np.float32)
    # Blender's rows go from the bottom up.
    pixels[..., :3] = np.clip(color[::-1], 0.0, 1.0)
    image.pixels.foreach_set(pixels.ravel())
    image.file_format = "JPEG"
    image.filepath_raw = os.path.abspath(path)
    image.save(quality=QUALITY)


def main():
    args = sys.argv[sys.argv.index("--") + 1:]
    labels = "--labels" in args
    args = [a for a in args if a != "--labels"]
    out = args[0]
    size = int(args[1]) if len(args) > 1 else 1024
    os.makedirs(out, exist_ok=True)
    table = np.random.RandomState(38).rand(256, 256)

    step = (np.arange(size) + 0.5) / size * 2.0 - 1.0
    u, v = np.meshgrid(step, step)
    for name, direction in FACES.items():
        if labels:
            color = label(name, u, v)
        else:
            d = np.stack(direction(u, v, np.ones_like(u)), axis=-1)
            color = sky(d / np.linalg.norm(d, axis=-1, keepdims=True), table)
        path = os.path.join(out, f"sky_{name}.jpg")
        save(path, color)
        print("wrote", path)


main()
