#!/usr/bin/env python3
"""Puts the screenshots taken by `capture_billboards.ps1` together into `billboards.png`, the
pictures demo 26's billboards show: each cropped to the middle at 16:10 (the panels' shape),
scaled to 512 x 320, in a 4 x 3 grid (2048 x 960), in the order given (the billboard shader's
picture numbers). The image goes into the city atlas (`apps/testapp/atlases/images/city/`)."""

from __future__ import annotations

import argparse
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parents[1]
DEMOS = [0, 6, 8, 10, 13, 14, 16, 17, 20, 22, 23, 25]
COLUMNS, ROWS = 4, 3
WIDTH, HEIGHT = 512, 320


def crop_to(img: Image.Image, aspect: float) -> Image.Image:
    w, h = img.size
    if w / h > aspect:
        cw = round(h * aspect)
        x = (w - cw) // 2
        return img.crop((x, 0, x + cw, h))
    ch = round(w / aspect)
    y = (h - ch) // 2
    return img.crop((0, y, w, y + ch))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--shots", type=Path, default=ROOT / "target" / "billboards")
    parser.add_argument("--out", type=Path, default=ROOT / "apps" / "testapp" / "atlases" / "images" / "city" / "billboards.png")
    args = parser.parse_args()
    sheet = Image.new("RGB", (WIDTH * COLUMNS, HEIGHT * ROWS))
    for k, demo in enumerate(DEMOS):
        shot = Image.open(args.shots / f"demo_{demo}.png").convert("RGB")
        picture = crop_to(shot, WIDTH / HEIGHT).resize((WIDTH, HEIGHT), Image.LANCZOS)
        sheet.paste(picture, ((k % COLUMNS) * WIDTH, (k // COLUMNS) * HEIGHT))
    sheet.save(args.out)
    print(f"{args.out}: {len(DEMOS)} pictures")


if __name__ == "__main__":
    main()
