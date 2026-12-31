#!/usr/bin/env python3
"""Makes the sounds of demo 30 (`apps/testapp/resources/demo_030_*.wav`): four short ones, and a
guitar phrase that can be played over and over. Everything is computed here, from nothing but the
seed below, so the files are the same every time.

    python tools/make_sounds.py
"""

from __future__ import annotations

import math
import random
import struct
import wave
from pathlib import Path

OUT = Path(__file__).resolve().parents[1] / "apps" / "testapp" / "resources"
RATE = 44100


def pluck(hz: float, seconds: float, damping: float = 0.996) -> list[float]:
    """A plucked string (Karplus and Strong): noise going round, a little softer every time."""
    # The averaging below delays by half a sample; the rest of the period is made up by reading
    # between two samples, or high notes would be out of tune.
    period = RATE / hz - 0.5
    size = int(period)
    part = period - size
    string = [random.uniform(-1, 1) for _ in range(size + 1)]
    # Softer than a pick: less of the highest tones.
    string = [(string[i] + string[i - 1]) / 2 for i in range(size + 1)]
    out = []
    for i in range(int(seconds * RATE)):
        out.append(string[0])
        first = string[0] * part + string[1] * (1 - part)
        second = string[1] * part + string[2] * (1 - part)
        string.pop(0)
        string.append(damping * (first + second) / 2)
    return out


def bell() -> list[float]:
    partials = [(1, 1.0, 1.6), (2.76, 0.6, 1.0), (5.40, 0.35, 0.6), (8.93, 0.2, 0.35)]
    return [
        sum(
            a * math.sin(2 * math.pi * 660 * r * i / RATE) * math.exp(-i / RATE / (d / 5))
            for r, a, d in partials
        )
        for i in range(int(1.4 * RATE))
    ]


def drum() -> list[float]:
    out, phase = [], 0.0
    for i in range(int(0.5 * RATE)):
        t = i / RATE
        phase += (50 + 130 * math.exp(-t * 35)) / RATE
        out.append(math.sin(2 * math.pi * phase) * math.exp(-t * 9))
    return out


def shaker() -> list[float]:
    out, last = [], 0.0
    for i in range(int(0.18 * RATE)):
        t = i / RATE
        noise = random.uniform(-1, 1)
        out.append((noise - last) * min(1, t * 150) * math.exp(-t * 28))
        last = noise
    return out


def phrase() -> list[float]:
    """Am, F, C, G picked in eighths at 100 beats a minute. What still sounds at the end is added
    to the beginning, where it is heard when the phrase starts over."""
    a = 110.0
    chords = [[0, 7, 12, 15], [-4, 3, 8, 12], [3, 7, 12, 15], [-2, 2, 10, 14]]
    pattern = [0, 2, 3, 1, 3, 2, 1, 2]
    step = int(0.3 * RATE)
    out = [0.0] * (step * len(pattern) * len(chords))
    for c, chord in enumerate(chords):
        for n, string in enumerate(pattern):
            at = (c * len(pattern) + n) * step
            volume = 1.0 if n == 0 else 0.7
            for i, s in enumerate(pluck(a * 2 ** (chord[string] / 12), 1.5)):
                out[(at + i) % len(out)] += s * volume
    return out


def write(name: str, samples: list[float], peak: float) -> None:
    # The last few milliseconds fade out, except where the end meets the beginning.
    if name != "phrase":
        fade = int(0.01 * RATE)
        for i in range(fade):
            samples[-1 - i] *= i / fade
    scale = peak * 32767 / max(abs(s) for s in samples)
    path = OUT / f"demo_030_{name}.wav"
    with wave.open(str(path), "wb") as f:
        f.setnchannels(1)
        f.setsampwidth(2)
        f.setframerate(RATE)
        f.writeframes(b"".join(struct.pack("<h", round(s * scale)) for s in samples))
    print(f"{path.name}: {len(samples) / RATE:.2f} s, {path.stat().st_size // 1024} KB")


def main() -> None:
    random.seed(30)
    write("string", pluck(196.0, 1.5), 0.5)
    write("bell", bell(), 0.4)
    write("drum", drum(), 0.7)
    write("shaker", shaker(), 0.35)
    write("phrase", phrase(), 0.6)


if __name__ == "__main__":
    main()
