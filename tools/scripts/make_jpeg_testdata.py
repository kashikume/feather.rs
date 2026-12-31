"""Writes the JPEG files that the engine's image decoder is tested with, and what they hold.

Usage: python tools/scripts/make_jpeg_testdata.py <output dir>

The repository's copies are made with:
    python tools/scripts/make_jpeg_testdata.py crates/feather/testdata/jpeg

Each <name>.jpg comes with <name>.png, its pixels as Pillow (libjpeg-turbo) decodes them, converted
to RGB. The picture is 50 x 34, so its right and bottom blocks are only partly used: a colour
gradient with a red rectangle and a green ellipse. Needs Pillow.
"""

import sys
from pathlib import Path

from PIL import Image, ImageDraw

WIDTH, HEIGHT = 50, 34


def picture():
    image = Image.new("RGB", (WIDTH, HEIGHT))
    for y in range(HEIGHT):
        for x in range(WIDTH):
            image.putpixel((x, y), (x * 255 // (WIDTH - 1), y * 255 // (HEIGHT - 1), 128))
    draw = ImageDraw.Draw(image)
    draw.rectangle((5, 5, 20, 15), fill=(220, 30, 30))
    draw.ellipse((26, 12, 44, 30), fill=(30, 190, 60))
    return image


def main():
    out = Path(sys.argv[1])
    out.mkdir(parents=True, exist_ok=True)
    rgb = picture()
    files = {
        "baseline_444": (rgb, {"subsampling": "4:4:4"}),
        "baseline_420": (rgb, {"subsampling": "4:2:0"}),
        "progressive": (rgb, {"subsampling": "4:2:0", "progressive": True}),
        "restart": (rgb, {"subsampling": "4:4:4", "restart_marker_blocks": 2}),
        "grey": (rgb.convert("L"), {}),
        # Pillow stores CMYK as Adobe does: inverted, with Adobe's marker.
        "cmyk": (rgb.convert("CMYK"), {}),
    }
    for name, (image, options) in files.items():
        path = out / f"{name}.jpg"
        image.save(path, quality=92, **options)
        with Image.open(path) as decoded:
            decoded.convert("RGB").save(out / f"{name}.png", optimize=True)


if __name__ == "__main__":
    main()
