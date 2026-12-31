"""Makes the texture of demo 31's ribbons, apps/testapp/resources/ribbon.png.

Usage: python tools/scripts/make_ribbon_texture.py

A grey strip (64 x 512) with light edges and eight light arrow heads, one above the other. The
shader multiplies it by the ribbon's colour. Along a ribbon v goes from 0 to 1, and v = 0 is the
image's top row, so the arrow heads point down in the image to point along the ribbon; a ribbon
with wrong texture coordinates shows them turned or stretched.

Standard library only (the PNG is written with zlib).
"""

import os
import struct
import zlib

WIDTH, HEIGHT = 64, 512
ARROWS = 8
SAMPLES = 4           # per pixel and direction, for smooth edges
BASE, LIGHT = 0.62, 1.0
EDGE = 0.07           # width of the light edges, of the ribbon's width
THICKNESS = 0.28      # of an arrow head, of its cell's length
OUT = os.path.join(os.path.dirname(__file__), "../../apps/testapp/resources/ribbon.png")


def value(u, v):
    if u < EDGE or u > 1.0 - EDGE:
        return LIGHT
    across = abs(u - 0.5) * 2.0
    # How far behind the head's tip this place is, in cells.
    behind = 0.85 - (v * ARROWS) % 1.0 - across * 0.5
    return LIGHT if across < 0.62 and 0.0 < behind < THICKNESS else BASE


def main():
    rows = bytearray()
    for y in range(HEIGHT):
        rows.append(0)
        for x in range(WIDTH):
            total = sum(
                value((x + (i + 0.5) / SAMPLES) / WIDTH, (y + (j + 0.5) / SAMPLES) / HEIGHT)
                for i in range(SAMPLES) for j in range(SAMPLES))
            grey = round(255 * total / SAMPLES ** 2)
            rows += bytes((grey, grey, grey, 255))

    def chunk(kind, data):
        body = kind + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))

    header = struct.pack(">IIBBBBB", WIDTH, HEIGHT, 8, 6, 0, 0, 0)
    with open(OUT, "wb") as f:
        f.write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header)
                + chunk(b"IDAT", zlib.compress(bytes(rows), 9)) + chunk(b"IEND", b""))


if __name__ == "__main__":
    main()
