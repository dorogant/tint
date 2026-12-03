#!/usr/bin/env python3
"""The visualizer's geometry, as the app has to build it, and the preview data made with it.

Each function takes the 48 levels (0…1, lowest band first, already multiplied
by the sensitivity setting and clamped) and returns the SVG path the app puts
in `Playing.visualizer`. This file is the reference to port to Rust: it is
VisualizerGeometry in Sources/Floe/Views/VisualizerView.swift, with the size
taken out. The Mac builds its outlines in points for the view's size; here
every outline is written in a fixed box that visualizer.slint stretches over
the element, so the app never needs to know how large the visualizer is drawn:

    ring kinds   1000 x 1000, centre (500, 500). The ring's outer edge is at
                 radius 500 and the cover's edge at 500 / 1.5.
    strip kinds  1000 x 100, the strip's whole width and height.

Stroke widths are not part of the path; visualizer.slint sets them in pixels.

    python3 visualizer.py        writes data/visualizer-<kind>-<rest|loud>.json
"""
import json
import math
import os

RING = 500.0           # the ring's outer radius
COVER = RING / 1.5     # the cover's edge (VisualizerView.ringScale)


def n(v):
    """One decimal is a tenth of a pixel at twice the largest size drawn."""
    text = f"{v:.1f}"
    return text[:-2] if text.endswith(".0") else text


def sample(levels, share):
    """The level at a share of the way from the lowest band (0) to the highest (1)."""
    position = min(max(share, 0.0), 1.0) * (len(levels) - 1)
    index = int(position)
    blend = position - index
    return levels[index] * (1 - blend) + levels[min(index + 1, len(levels) - 1)] * blend


def polar(angle, radius):
    return RING + math.cos(angle) * radius, RING + math.sin(angle) * radius


def radial_rays(levels):
    """168 hairlines round the cover, bass at the top and treble at the bottom, mirrored."""
    count = 168
    gap = COVER * 0.07
    width = 2 * math.pi * (COVER + gap) / count * 0.38
    start = COVER + gap + width / 2
    room = RING - start - width / 2
    out = []
    for i in range(count):
        turn = (i + 0.5) / count
        level = sample(levels, 2 * turn if turn < 0.5 else 2 * (1 - turn))
        angle = turn * 2 * math.pi - math.pi / 2
        a, b = polar(angle, start), polar(angle, start + room * (0.04 + 0.96 * level))
        out.append(f"M{n(a[0])} {n(a[1])}L{n(b[0])} {n(b[1])}")
    return "".join(out)


def rays(levels):
    """The rays unrolled: 120 that grow both ways from the middle line, bass in the centre."""
    count = 120
    reach = 46.7
    out = []
    for i in range(count):
        across = (i + 0.5) / count
        level = sample(levels, abs(2 * across - 1))
        x, half = across * 1000, reach * (0.03 + 0.97 * level)
        out.append(f"M{n(x)} {n(50 - half)}L{n(x)} {n(50 + half)}")
    return "".join(out)


def radial_bars(levels):
    """96 bars round the cover: each band twice, bass at the top, treble at the bottom."""
    count = len(levels) * 2
    inner = COVER + 6
    width = 2 * math.pi * inner / count * 0.5
    start = inner + width / 2
    room = RING - start - width / 2
    out = []
    for i in range(count):
        level = levels[i if i < len(levels) else count - i - 1]
        angle = (i + 0.5) / count * 2 * math.pi - math.pi / 2
        a, b = polar(angle, start), polar(angle, start + room * (0.05 + 0.95 * level))
        out.append(f"M{n(a[0])} {n(a[1])}L{n(b[0])} {n(b[1])}")
    return "".join(out)


def bars(levels):
    """The ring unrolled: 96 bars standing on the strip's floor, bass in the middle."""
    count = len(levels) * 2
    step = 1000 / count
    bottom, span = 96.5, 93.0
    out = []
    for i in range(count):
        level = levels[len(levels) - 1 - i] if i < len(levels) else levels[i - len(levels)]
        x = (i + 0.5) * step
        out.append(f"M{n(x)} {n(bottom)}L{n(x)} {n(bottom - span * (0.04 + 0.96 * level))}")
    return "".join(out)


def smoothed(levels, groups):
    """Neighbouring bands averaged into `groups`, then blurred once more (1 2 1)."""
    averaged = []
    for g in range(groups):
        lo, hi = g * len(levels) // groups, (g + 1) * len(levels) // groups
        averaged.append(sum(levels[lo:hi]) / max(1, hi - lo))
    return [(averaged[max(0, i - 1)] + 2 * averaged[i] + averaged[min(groups - 1, i + 1)]) / 4 for i in range(groups)]


# The halo's three layers, back to front: the share of the spectrum each shows,
# its petals, how far they reach into the room round the cover (at rest, and
# full), how pointed they are, and how fast the layer turns with `clock`.
TIERS = [
    ((0.00, 0.25), 4, 0.20, 1.00, 1.0, -0.05),
    ((0.25, 0.67), 6, 0.10, 0.68, 1.6, 0.08),
    ((0.67, 1.00), 10, 0.04, 0.48, 2.0, -0.13),
]


def halo(levels, clock):
    """Three closed outlines of petals in one path. `clock` is a count of seconds
    that runs only while music plays (the Mac's VisualizationModel.flow); the
    layers turn with it, each its own way."""
    room = RING - COVER - 8
    samples = 120
    out = []
    for (low, high), petals, rest, reach, sharpness, spin in TIERS:
        heights = smoothed(levels[int(low * len(levels)):int(high * len(levels))], petals)
        points = []
        for i in range(samples):
            angle = i / samples * 2 * math.pi
            u = (angle / (2 * math.pi) * petals) % petals
            k = int(u)
            f = u - k
            eased = f * f * (3 - 2 * f)
            blended = (0.12 + 0.88 * heights[k]) * (1 - eased) + (0.12 + 0.88 * heights[(k + 1) % petals]) * eased
            petal = ((1 + math.cos(2 * math.pi * u)) / 2) ** sharpness
            radius = COVER + room * (rest + (reach - rest) * blended * petal)
            points.append(polar(angle + clock * spin - math.pi / 2, radius))
        # Catmull-Rom through every sample, written as cubic curves.
        out.append(f"M{n(points[0][0])} {n(points[0][1])}")
        for i in range(samples):
            p0, p1 = points[(i - 1) % samples], points[i]
            p2, p3 = points[(i + 1) % samples], points[(i + 2) % samples]
            out.append(f"C{n(p1[0] + (p2[0] - p0[0]) / 6)} {n(p1[1] + (p2[1] - p0[1]) / 6)} "
                       f"{n(p2[0] - (p3[0] - p1[0]) / 6)} {n(p2[1] - (p3[1] - p1[1]) / 6)} {n(p2[0])} {n(p2[1])}")
        out.append("Z")
    return "".join(out)


def beads(levels, clock):
    """A chain of twelve beads drifting sideways, bass in the middle. The Mac
    draws a second, dimmer chain through the pinches; one path has one
    brightness, so that one is left out."""
    half = smoothed(levels, len(levels))
    mirrored = half[::-1] + half
    count, steps, reach = 12.0, 288, 46.4
    phase = clock * 1.1

    def height(t):
        t = min(max(t, 0.0), 1.0)
        x = t * (len(mirrored) - 1)
        i = int(x)
        f = x - i
        level = mirrored[i] * (1 - f) + mirrored[min(i + 1, len(mirrored) - 1)] * f
        return reach * (0.08 + 0.92 * level) * math.sqrt(math.sin(math.pi * t))

    top = []
    for i in range(steps + 1):
        t = i / steps
        angle = math.pi * count * t + phase
        centre = (math.floor(angle / math.pi) + 0.5) * math.pi
        edge = min(1.0, math.sin(math.pi * t) * 4)
        swell = height((centre - phase) / (math.pi * count)) * abs(math.sin(angle)) * edge
        top.append((t * 1000, 50 - swell))
    out = [f"M{n(top[0][0])} {n(top[0][1])}"]
    out += [f"L{n(x)} {n(y)}" for x, y in top[1:]]
    out += [f"L{n(x)} {n(100 - y)}" for x, y in reversed(top)]
    return "".join(out) + "Z"


def loud():
    """Made-up levels for a loud moment: a strong bass, a dip, voices, a bright top."""
    levels = []
    for k in range(48):
        x = k / 47
        shape = 0.95 * math.exp(-x * 3.2) + 0.55 * math.exp(-((x - 0.42) / 0.16) ** 2) + 0.3 * math.exp(-((x - 0.8) / 0.1) ** 2)
        ripple = 0.72 + 0.28 * math.sin(k * 2.4) * math.sin(k * 0.7 + 1.3)
        levels.append(min(1.0, max(0.0, shape * ripple)))
    return levels


KINDS = [
    ("rays-ring", "rays", "circular", radial_rays),
    ("rays-strip", "rays", "strip", rays),
    ("bars-ring", "bars", "circular", radial_bars),
    ("bars-strip", "bars", "strip", bars),
    ("wave-ring", "wave", "circular", lambda levels: halo(levels, 3.0)),
    ("wave-strip", "wave", "strip", lambda levels: beads(levels, 3.0)),
]

if __name__ == "__main__":
    folder = os.path.join(os.path.dirname(os.path.abspath(__file__)), "data")
    for name, shape, style, build in KINDS:
        for state, levels in (("rest", [0.0] * 48), ("loud", loud())):
            data = {
                "Playing.visualizer-shape": {"@enum": f"VisualizerShape.{shape}"},
                "Playing.visualizer-style": {"@enum": f"VisualizerStyle.{style}"},
                "Playing.visualizer": build(levels),
            }
            with open(os.path.join(folder, f"visualizer-{name}-{state}.json"), "w") as file:
                json.dump(data, file, indent=1)
                file.write("\n")
