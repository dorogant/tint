#!/usr/bin/env python3
"""Writes the outlines in ../icons.slint.

The kit's Icon fills one path, so a stroked symbol has to be given as the outline
of its strokes. Each icon here is described the way it would be drawn with a
round pen (lines, arcs, dots) plus filled shapes, and this turns the pen strokes
into closed outlines. Every outline runs clockwise, so overlapping pieces join
under the nonzero fill rule; a piece made with hole=True runs the other way and
cuts out of what it overlaps.

    python3 draw-icons.py > ../icons.slint
"""
import math


def n(v):
    """A coordinate as short as it can be written."""
    text = f"{v:.2f}".rstrip("0").rstrip(".")
    return "0" if text in ("-0", "") else text


def line(x0, y0, x1, y1, w):
    """A stroke with round ends."""
    length = math.hypot(x1 - x0, y1 - y0)
    r = w / 2
    dx, dy = (x1 - x0) / length, (y1 - y0) / length
    ox, oy = dy * r, -dx * r
    return (f"M{n(x0 + ox)} {n(y0 + oy)}L{n(x1 + ox)} {n(y1 + oy)}"
            f"A{n(r)} {n(r)} 0 0 1 {n(x1 - ox)} {n(y1 - oy)}"
            f"L{n(x0 - ox)} {n(y0 - oy)}A{n(r)} {n(r)} 0 0 1 {n(x0 + ox)} {n(y0 + oy)}Z")


def lines(points, w, closed=False):
    points = list(points)
    if closed:
        points.append(points[0])
    return "".join(line(*a, *b, w) for a, b in zip(points, points[1:]))


def at(cx, cy, r, degrees):
    a = math.radians(degrees)
    return cx + r * math.cos(a), cy + r * math.sin(a)


def arc(cx, cy, r, a0, a1, w):
    """A stroke along a circle from a0 to a1 degrees (clockwise on screen, 0 = east), round ends."""
    h = w / 2
    large = 1 if (a1 - a0) > 180 else 0
    o0, o1 = at(cx, cy, r + h, a0), at(cx, cy, r + h, a1)
    i0, i1 = at(cx, cy, r - h, a0), at(cx, cy, r - h, a1)
    return (f"M{n(o0[0])} {n(o0[1])}A{n(r + h)} {n(r + h)} 0 {large} 1 {n(o1[0])} {n(o1[1])}"
            f"A{n(h)} {n(h)} 0 0 1 {n(i1[0])} {n(i1[1])}"
            f"A{n(r - h)} {n(r - h)} 0 {large} 0 {n(i0[0])} {n(i0[1])}"
            f"A{n(h)} {n(h)} 0 0 1 {n(o0[0])} {n(o0[1])}Z")


def dot(cx, cy, r, hole=False):
    sweep = 0 if hole else 1
    return (f"M{n(cx - r)} {n(cy)}A{n(r)} {n(r)} 0 1 {sweep} {n(cx + r)} {n(cy)}"
            f"A{n(r)} {n(r)} 0 1 {sweep} {n(cx - r)} {n(cy)}Z")


def area(points):
    return sum(a[0] * b[1] - b[0] * a[1] for a, b in zip(points, points[1:] + points[:1])) / 2


def shape(points, round_=0.0, hole=False):
    """A filled polygon with its corners rounded by `round_` (a number, or one per corner)."""
    points = list(points)
    rounds = round_ if isinstance(round_, (list, tuple)) else [round_] * len(points)
    # Positive area is clockwise where y grows downward.
    if (area(points) > 0) == hole:
        points.reverse()
        rounds = list(reversed(rounds))
    out = []
    count = len(points)
    for i, (x, y) in enumerate(points):
        px, py = points[i - 1]
        qx, qy = points[(i + 1) % count]
        r = rounds[i]
        if r <= 0:
            out.append(("L", x, y))
            continue
        lp, lq = math.hypot(px - x, py - y), math.hypot(qx - x, qy - y)
        rp, rq = min(r, lp / 2), min(r, lq / 2)
        ax, ay = x + (px - x) / lp * rp, y + (py - y) / lp * rp
        bx, by = x + (qx - x) / lq * rq, y + (qy - y) / lq * rq
        out.append(("L", ax, ay))
        out.append(("Q", x, y, bx, by))
    text = ""
    for i, step in enumerate(out):
        if step[0] == "L":
            text += f"{'M' if i == 0 else 'L'}{n(step[1])} {n(step[2])}"
        else:
            text += f"Q{n(step[1])} {n(step[2])} {n(step[3])} {n(step[4])}"
    return text + "Z"


def box(x, y, w, h, r, hole=False):
    """A filled rounded rectangle."""
    sweep = 0 if hole else 1
    if hole:
        return (f"M{n(x + r)} {n(y)}A{n(r)} {n(r)} 0 0 0 {n(x)} {n(y + r)}L{n(x)} {n(y + h - r)}"
                f"A{n(r)} {n(r)} 0 0 0 {n(x + r)} {n(y + h)}L{n(x + w - r)} {n(y + h)}"
                f"A{n(r)} {n(r)} 0 0 0 {n(x + w)} {n(y + h - r)}L{n(x + w)} {n(y + r)}"
                f"A{n(r)} {n(r)} 0 0 0 {n(x + w - r)} {n(y)}Z")
    return (f"M{n(x + r)} {n(y)}L{n(x + w - r)} {n(y)}A{n(r)} {n(r)} 0 0 {sweep} {n(x + w)} {n(y + r)}"
            f"L{n(x + w)} {n(y + h - r)}A{n(r)} {n(r)} 0 0 {sweep} {n(x + w - r)} {n(y + h)}"
            f"L{n(x + r)} {n(y + h)}A{n(r)} {n(r)} 0 0 {sweep} {n(x)} {n(y + h - r)}"
            f"L{n(x)} {n(y + r)}A{n(r)} {n(r)} 0 0 {sweep} {n(x + r)} {n(y)}Z")


def frame(x, y, w, h, r, pen):
    """The outline of a rounded rectangle, drawn with the pen centred on it."""
    return (line(x + r, y, x + w - r, y, pen) + line(x + w, y + r, x + w, y + h - r, pen)
            + line(x + w - r, y + h, x + r, y + h, pen) + line(x, y + h - r, x, y + r, pen)
            + arc(x + w - r, y + r, r, 270, 360, pen) + arc(x + w - r, y + h - r, r, 0, 90, pen)
            + arc(x + r, y + h - r, r, 90, 180, pen) + arc(x + r, y + r, r, 180, 270, pen))


def star(cx, cy, outer, inner):
    return [at(cx, cy, outer if i % 2 == 0 else inner, -90 + 36 * i) for i in range(10)]


def bubble(pen=None, hole_marks=False):
    """A speech bubble with its tail at the lower left: its outline, or filled."""
    x, y, w, h, r = 3, 3.6, 18, 13, 3.6
    tail = [(6.6, 16.2), (6.6, 20.6), (11.4, 16.2)]
    if pen:
        body = frame(x, y, w, h, r, pen)
        # The tail is two strokes; the body's own stroke closes it.
        return body + line(6.6, 16.6, 6.6, 20.4, pen) + line(6.6, 20.4, 11.2, 16.6, pen)
    return box(x - 0.9, y - 0.9, w + 1.8, h + 1.8, r + 0.9) + shape([(5.7, 16), (5.7, 21.6), (12.6, 16)], 0.8)


def quotes(hole=False, cy=8.6, xs=(9.3, 14.7), r=1.75):
    """Two closing quotation marks, each a dot whose tail hangs down to the left."""
    out = ""
    for cx in xs:
        out += dot(cx, cy, r, hole)
        out += shape([(cx + r, cy), (cx + r, cy + 1), (cx - 0.9, cy + 4.6), (cx - 1.9, cy + 3.9), (cx + 0.2, cy + 0.8)], 0.5, hole)
    return out


def quote_lines():
    """Quotation marks beside the first of three lines of text."""
    return (quotes(cy=5.2, xs=(4.8, 9.8), r=1.6) + line(14.4, 6.4, 20.6, 6.4, 1.8)
            + line(3.4, 12.6, 20.6, 12.6, 1.8) + line(3.4, 18.2, 20.6, 18.2, 1.8))


PEN = 1.9

ICONS = [
    ("shuffle", "shuffle",
     lines([(2.6, 7), (7.2, 7), (14.6, 17), (18.4, 17)], PEN)
     + lines([(2.6, 17), (7.2, 17), (9.3, 14.2)], PEN) + lines([(12.5, 9.8), (14.6, 7), (18.4, 7)], PEN)
     + shape([(17.6, 13.7), (22, 17), (17.6, 20.3)], 0.7) + shape([(17.6, 3.7), (22, 7), (17.6, 10.3)], 0.7)),
    ("previous", "backward.fill",
     shape([(12.3, 5.4), (12.3, 18.6), (0.6, 12)], 1.2) + shape([(23.6, 5.4), (23.6, 18.6), (11.9, 12)], 1.2)),
    ("next", "forward.fill",
     shape([(11.7, 5.4), (23.4, 12), (11.7, 18.6)], 1.2) + shape([(0.4, 5.4), (12.1, 12), (0.4, 18.6)], 1.2)),
    ("repeat", "repeat",
     arc(7.2, 11.2, 4.2, 180, 270, PEN) + line(7.2, 7, 17, 7, PEN) + shape([(16.4, 3.7), (20.8, 7), (16.4, 10.3)], 0.7)
     + arc(16.8, 12.8, 4.2, 0, 90, PEN) + line(16.8, 17, 7, 17, PEN) + shape([(7.6, 13.7), (3.2, 17), (7.6, 20.3)], 0.7)),
    # The loop of "repeat" with its upper arrow drawn shorter, so a "1" fits in
    # the corner it leaves, as the system's repeat.1 has it. An earlier "1" in
    # place of the arrow head read as part of the arrow at 21 px.
    ("repeat-one", "repeat.1",
     arc(7.2, 11.2, 4.2, 180, 270, PEN) + line(7.2, 7, 13, 7, PEN) + shape([(12.4, 3.7), (16.8, 7), (12.4, 10.3)], 0.7)
     + lines([(18.9, 4.3), (20.7, 2.9), (20.7, 9.3)], 1.8)
     + arc(16.8, 13.4, 3.6, 0, 90, PEN) + line(16.8, 17, 7, 17, PEN) + shape([(7.6, 13.7), (3.2, 17), (7.6, 20.3)], 0.7)),
    ("speaker", "speaker.wave.3.fill, the speaker alone",
     shape([(1.6, 9.2), (5, 9.2), (9.8, 5), (9.8, 19), (5, 14.8), (1.6, 14.8)], [1, 0.4, 1.2, 1.2, 0.4, 1])),
    ("wave-1", "speaker.wave.3.fill, the nearest wave", arc(9.6, 12, 3.6, -38, 38, 1.7)),
    ("wave-2", "speaker.wave.3.fill, the middle wave", arc(9.6, 12, 7, -40, 40, 1.7)),
    ("wave-3", "speaker.wave.3.fill, the farthest wave", arc(9.6, 12, 10.4, -41, 41, 1.7)),
    ("speaker-muted", "speaker.slash.fill",
     shape([(4.6, 9.2), (8, 9.2), (9.2, 8.2), (12.8, 11.8), (12.8, 19), (8, 14.8), (4.6, 14.8)], [1, 0.4, 0, 0, 1.2, 0.4, 1])
     + shape([(10.6, 6.9), (12.8, 5), (12.8, 9.1)], [0, 1.2, 0])
     + line(5.4, 4.6, 19.4, 19.4, 1.8)),
    ("star", "star", lines(star(12, 12.6, 9.6, 4.3), 1.5, closed=True)),
    ("star-filled", "star.fill", shape(star(12, 12.6, 10.3, 4.9), 0.9)),
    ("chevron-down", "chevron.down", lines([(5.4, 8.8), (12, 15.4), (18.6, 8.8)], 2.6)),
    ("display", "tv", frame(2.6, 4.4, 18.8, 12.4, 2.6, 1.8) + line(8, 20.2, 16, 20.2, 1.8)),
    ("lyrics", "quote.bubble", bubble(pen=1.7) + quotes()),
    ("lyrics-filled", "quote.bubble.fill", bubble() + quotes(hole=True)),
    ("options", "slider.horizontal.3",
     "".join(line(3, y, 21, y, 1.7) + dot(x, y, 2.7) for x, y in ((8.4, 5.6), (15.6, 12), (9.6, 18.4)))),
    ("note", "music.note",
     dot(8.2, 17.6, 3.5) + line(10.8, 17.4, 10.8, 5.4, 1.8)
     + shape([(9.9, 4.6), (18.2, 2.6), (18.2, 7.4), (9.9, 9.4)], 0.9)),
    ("ellipsis", "ellipsis", dot(4.4, 12, 2.5) + dot(12, 12, 2.5) + dot(19.6, 12, 2.5)),
    ("lines", "text.quote", quote_lines()),
    ("piano", "pianokeys",
     frame(3, 4.6, 18, 14.8, 2.4, 1.7) + line(9, 13, 9, 19, 1.5) + line(15, 13, 15, 19, 1.5)
     + box(7.2, 4.6, 3.6, 8.2, 0.8) + box(13.2, 4.6, 3.6, 8.2, 0.8)),
    ("no-signal", "wifi.exclamationmark",
     arc(10.4, 18.4, 12.6, 226, 290, 1.9) + arc(10.4, 18.4, 7.4, 228, 312, 1.9) + dot(10.4, 17.6, 1.9)
     + line(20, 10.4, 20, 15.8, 2) + dot(20, 19.4, 1.25)),
    ("follow", "text.line.first.and.arrowtriangle.forward",
     shape([(2.4, 3.4), (8, 6.6), (2.4, 9.8)], 0.8) + line(11.4, 6.6, 21, 6.6, 1.8)
     + line(3.3, 12.6, 21, 12.6, 1.8) + line(3.3, 18.4, 21, 18.4, 1.8)),
]


HEADER = """// The playing surfaces' icon outlines, each an SVG path in a 24 by 24 box, filled,
// in the shape of kit/icons.slint so they can be folded into it. Drawn for Tint
// to stand where the Mac app uses a system symbol (named in each comment); the
// system's own outlines are not copied.
//
// Written by previews/draw-icons.py, which describes each icon as pen strokes
// and turns them into outlines: change an icon there and run it again.
export global PlayingIcons {
"""

if __name__ == "__main__":
    print(HEADER, end="")
    for name, symbol, path in ICONS:
        print(f"    // {symbol}")
        print(f"    out property <string> {name}: \"{path}\";")
    print("}")
