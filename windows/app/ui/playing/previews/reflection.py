#!/usr/bin/env python3
"""Writes data/violet-haze-reflection.png, the card's reflection for the previews.

The same arithmetic as `reflection` in app/src/artwork.rs (keep them together):
the middle square's bottom strip, 0.2333 of a side, upside down, fading from
0.32 to nothing, with the card's corners (0.085 of a side) rounding its top.

    python3 reflection.py
"""
import math
import os

from PIL import Image

here = os.path.dirname(os.path.abspath(__file__))
cover = Image.open(os.path.join(here, "../../../../crates/artwork/tests/fixtures/synthetic/violet-haze.png")).convert("RGBA")
width, height = cover.size
side = min(width, height)
left, top = (width - side) // 2, (height - side) // 2
rows = min(side, max(1, math.ceil(side * 0.2333)))
radius = side * 0.085
out = Image.new("RGBA", (side, rows))
source = cover.load()
target = out.load()
for row in range(rows):
    light = 0.32 * (1 - (row + 0.5) / rows)
    for column in range(side):
        x, y = column + 0.5, row + 0.5
        coverage = 1.0
        if y < radius and (x < radius or x > side - radius):
            cx = radius if x < radius else side - radius
            coverage = min(1.0, max(0.0, radius - math.hypot(x - cx, y - radius) + 0.5))
        r, g, b, a = source[left + column, top + side - 1 - row]
        # Straight alpha here; the app keeps premultiplied pixels and scales all four.
        target[column, row] = (r, g, b, int(a * light * coverage))
out.save(os.path.join(here, "data/violet-haze-reflection.png"))
