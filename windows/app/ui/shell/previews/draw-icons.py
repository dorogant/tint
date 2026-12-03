#!/usr/bin/env python3
"""Writes the outlines in ../icons.slint.

The kit's Icon fills one path, so a stroked symbol has to be given as the outline
of its strokes. Each icon here is described the way it would be drawn with a
round pen (lines, arcs, dots, curves) plus filled shapes, and this turns the
pen strokes into closed outlines. Every outline runs clockwise, so overlapping
pieces join under the nonzero fill rule; a piece made with hole=True runs the
other way and cuts out of what it overlaps.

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
    """Strokes joined end to end; the round ends make the joins."""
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


def ring(cx, cy, r, w):
    return dot(cx, cy, r + w / 2) + dot(cx, cy, r - w / 2, hole=True)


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
    if hole:
        return (f"M{n(x + r)} {n(y)}A{n(r)} {n(r)} 0 0 0 {n(x)} {n(y + r)}L{n(x)} {n(y + h - r)}"
                f"A{n(r)} {n(r)} 0 0 0 {n(x + r)} {n(y + h)}L{n(x + w - r)} {n(y + h)}"
                f"A{n(r)} {n(r)} 0 0 0 {n(x + w)} {n(y + h - r)}L{n(x + w)} {n(y + r)}"
                f"A{n(r)} {n(r)} 0 0 0 {n(x + w - r)} {n(y)}Z")
    return (f"M{n(x + r)} {n(y)}L{n(x + w - r)} {n(y)}A{n(r)} {n(r)} 0 0 1 {n(x + w)} {n(y + r)}"
            f"L{n(x + w)} {n(y + h - r)}A{n(r)} {n(r)} 0 0 1 {n(x + w - r)} {n(y + h)}"
            f"L{n(x + r)} {n(y + h)}A{n(r)} {n(r)} 0 0 1 {n(x)} {n(y + h - r)}"
            f"L{n(x)} {n(y + r)}A{n(r)} {n(r)} 0 0 1 {n(x + r)} {n(y)}Z")


def frame(x, y, w, h, r, pen):
    """The outline of a rounded rectangle, drawn inside its bounds."""
    return box(x, y, w, h, r) + box(x + pen, y + pen, w - 2 * pen, h - 2 * pen, max(r - pen, 0.1), hole=True)


def normals(points, closed):
    out = []
    count = len(points)
    for i in range(count):
        a = points[(i - 1) % count] if closed or i > 0 else points[i]
        b = points[(i + 1) % count] if closed or i < count - 1 else points[i]
        length = math.hypot(b[0] - a[0], b[1] - a[1])
        dx, dy = (b[0] - a[0]) / length, (b[1] - a[1]) / length
        out.append((dy, -dx))
    return out


def outline(points, w):
    """The polygon round a curve given as closely spaced points, with round ends."""
    h = w / 2
    sides = normals(points, False)
    left = [(p[0] + s[0] * h, p[1] + s[1] * h) for p, s in zip(points, sides)]
    right = [(p[0] - s[0] * h, p[1] - s[1] * h) for p, s in zip(points, sides)]

    def cap(centre, start):
        angle = math.atan2(start[1] - centre[1], start[0] - centre[0])
        return [(centre[0] + h * math.cos(angle + math.pi * k / 6), centre[1] + h * math.sin(angle + math.pi * k / 6))
                for k in range(1, 6)]
    return left + cap(points[-1], left[-1]) + right[::-1] + cap(points[0], right[0])


def curve(points, w, hole=False):
    """A stroke along a smooth curve."""
    return shape(outline(points, w), 0, hole)


def loop(points, w):
    """A stroke round a closed smooth curve."""
    if area(points) < 0:
        points = points[::-1]
    h = w / 2
    sides = normals(points, True)
    outer = [(p[0] + s[0] * h, p[1] + s[1] * h) for p, s in zip(points, sides)]
    inner = [(p[0] - s[0] * h, p[1] - s[1] * h) for p, s in zip(points, sides)]
    return shape(outer) + shape(inner, 0, hole=True)


def star_points(cx, cy, outer, inner):
    return [at(cx, cy, outer if k % 2 == 0 else inner, -90 + 36 * k) for k in range(10)]


def spark(cx, cy, r):
    """A four-pointed twinkle with drawn-in sides."""
    k = r * 0.2
    return (f"M{n(cx)} {n(cy - r)}Q{n(cx + k)} {n(cy - k)} {n(cx + r)} {n(cy)}Q{n(cx + k)} {n(cy + k)} {n(cx)} {n(cy + r)}"
            f"Q{n(cx - k)} {n(cy + k)} {n(cx - r)} {n(cy)}Q{n(cx - k)} {n(cy - k)} {n(cx)} {n(cy - r)}Z")


def chevron(points, w=2.2):
    return lines(points, w)


def wave_row(y, amplitude=1.5, x0=2.8, x1=21.2):
    count = 36
    return [(x0 + (x1 - x0) * i / count, y - amplitude * math.sin(2 * math.pi * 2 * i / count)) for i in range(count + 1)]


def palette_points():
    out = []
    for i in range(72):
        t = 2 * math.pi * i / 72
        # A bite out of the lower right, where the thumb goes.
        bite = 1 - 0.36 * math.exp(-((math.atan2(math.sin(t - 0.72), math.cos(t - 0.72))) / 0.36) ** 2)
        out.append((12 + 9.3 * math.cos(t) * bite, 12.2 + 7.9 * math.sin(t) * bite))
    return out


def gear_points(teeth=8, outer=9.6, inner=7.4):
    out = []
    steps = teeth * 16
    for i in range(steps):
        t = 2 * math.pi * i / steps
        phase = (i % 16) / 16
        # Flat-topped teeth with sloped sides.
        if phase < 0.28:
            r = outer
        elif phase < 0.44:
            r = outer + (inner - outer) * (phase - 0.28) / 0.16
        elif phase < 0.84:
            r = inner
        else:
            r = inner + (outer - inner) * (phase - 0.84) / 0.16
        out.append((12 + r * math.cos(t - 0.28 * math.pi / teeth), 12 + r * math.sin(t - 0.28 * math.pi / teeth)))
    return out


def head(x, y, tx, ty, size):
    """An arrow head at a point, pointing along (tx, ty)."""
    nx, ny = -ty, tx
    return shape([(x + tx * size, y + ty * size),
                  (x - tx * size * 0.45 + nx * size, y - ty * size * 0.45 + ny * size),
                  (x - tx * size * 0.45 - nx * size, y - ty * size * 0.45 - ny * size)], 0.6)


def cross(cx, cy, reach, w, hole=False):
    """An X as one outline, so it can cut a hole."""
    a, b = reach, w / 2
    plus = [(-b, -a), (b, -a), (b, -b), (a, -b), (a, b), (b, b), (b, a), (-b, a), (-b, b), (-a, b), (-a, -b), (-b, -b)]
    c = math.sqrt(0.5)
    return shape([(cx + (x - y) * c, cy + (x + y) * c) for x, y in plus], 0.3, hole)


BUBBLE = [(6.5, 3.6), (17.5, 3.6), (21, 7.1), (21, 12.4), (17.5, 15.9), (11.6, 15.9), (7, 20), (7, 15.9), (6.5, 15.9), (3, 12.4), (3, 7.1)]
BUBBLE_ROUND = [3, 3, 3, 3, 3, 0.4, 0.8, 0.4, 0, 3, 3]

ICONS = [
    # The toolbar.
    ("chevron-left", "chevron.left", chevron([(14.6, 5.2), (8, 12), (14.6, 18.8)])),
    ("chevron-right", "chevron.right", chevron([(9.4, 5.2), (16, 12), (9.4, 18.8)])),
    ("chevron-down", "chevron.down", chevron([(5.2, 9), (12, 15.6), (18.8, 9)])),
    ("chevron-up", "chevron.up", chevron([(5.2, 15), (12, 8.4), (18.8, 15)], 2.6)),
    ("up-down", "chevron.up.chevron.down", chevron([(7.6, 9.4), (12, 5), (16.4, 9.4)], 2) + chevron([(7.6, 14.6), (12, 19), (16.4, 14.6)], 2)),
    ("waves", "water.waves", "".join(curve(wave_row(y), 1.7) for y in (6.2, 12, 17.8))),
    ("list", "list.bullet", "".join(dot(4.2, y, 1.35) + line(8.6, y, 20.6, y, 1.8) for y in (6, 12, 18))),
    ("speaker", "hifispeaker", frame(5.6, 2.2, 12.8, 19.6, 2.8, 1.7) + ring(12, 14.4, 2.75, 1.6) + dot(12, 7.3, 1.3)),
    ("speaker-filled", "hifispeaker.fill", box(5.6, 2.2, 12.8, 19.6, 2.8) + dot(12, 14.4, 3.6, hole=True) + dot(12, 14.4, 1.7) + dot(12, 7.3, 1.5, hole=True)),
    ("palette", "paintpalette", loop(palette_points(), 1.7) + "".join(dot(x, y, 1.3) for x, y in ((7.2, 11.4), (9.8, 8.2), (14, 7.6), (17.2, 10.2)))),
    ("gear", "gearshape", loop(gear_points(), 1.6) + ring(12, 12, 3, 1.6)),
    ("search", "magnifyingglass", ring(10.4, 10.4, 6, 2.2) + line(15.2, 15.2, 20.2, 20.2, 2.5)),
    ("clear", "xmark.circle.fill", dot(12, 12, 9.6) + cross(12, 12, 5.2, 1.9, hole=True)),
    # The sidebar.
    ("home", "house.fill", shape([(12, 2.6), (22, 11.4), (2, 11.4)], 1.2) + box(4.9, 9.6, 14.2, 11.4, 1.8) + box(10.2, 14.6, 3.6, 6.4, 0.7, hole=True) + box(16.4, 3.6, 2.4, 5.6, 0.6)),
    ("star-filled", "star.fill", shape(star_points(12, 12.6, 10.2, 4.3), 0.9)),
    ("star", "star", lines(star_points(12, 12.6, 9.6, 4.1), 1.5, closed=True)),
    ("stack", "square.stack.fill", box(4.6, 8.8, 14.8, 12.6, 3) + line(7, 5.9, 17, 5.9, 1.6) + line(9, 3.2, 15, 3.2, 1.4)),
    ("sparkles", "sparkles", spark(14, 13.4, 8) + spark(6.2, 5.8, 3.9) + spark(6, 18.6, 2.6)),
    ("chart", "chart.bar.fill", box(2.6, 11.4, 5.4, 9, 1.4) + box(9.3, 8.6, 5.4, 11.8, 1.4) + box(16, 5.8, 5.4, 14.6, 1.4)),
    ("pin", "pin.fill", box(7.6, 2.6, 8.8, 2.6, 1.3) + shape([(9, 4.6), (15, 4.6), (15.8, 11.6), (8.2, 11.6)]) + shape([(5.8, 14.6), (5.8, 13.6), (8.4, 10.6), (15.6, 10.6), (18.2, 13.6), (18.2, 14.6)], 0.8) + line(12, 14.6, 12, 21.4, 1.6)),
    ("playlist", "music.note.list", line(3.4, 6, 11.4, 6, 1.7) + line(3.4, 10.6, 11.4, 10.6, 1.7) + line(3.4, 15.2, 8, 15.2, 1.7) + line(17.6, 4.6, 17.6, 17, 1.7) + line(17.6, 4.6, 20.6, 5.8, 2.2) + dot(15.2, 17.4, 2.7)),
    ("more-circle", "ellipsis.circle", ring(12, 12, 9, 1.6) + "".join(dot(x, 12, 1.3) for x in (7.8, 12, 16.2))),
    ("ellipsis", "ellipsis", "".join(dot(x, 12, 2) for x in (4.6, 12, 19.4))),
    ("update", "arrow.down.circle.fill", dot(12, 12, 9.6) + shape([(11, 6.4), (13, 6.4), (13, 13.2), (15.7, 10.5), (17.1, 11.9), (12, 17), (6.9, 11.9), (8.3, 10.5), (11, 13.2)], 0.4, hole=True)),
    ("bars", "the playing bars beside a playlist", box(3.6, 9, 3.6, 11, 1.8) + box(10.2, 4, 3.6, 16, 1.8) + box(16.8, 11.6, 3.6, 8.4, 1.8)),
    # The bottom bar.
    ("quote-bubble", "quote.bubble", lines([(6.5, 3.6), (17.5, 3.6)], 1.6) + arc(17.5, 7.1, 3.5, 270, 360, 1.6) + lines([(21, 7.1), (21, 12.4)], 1.6) + arc(17.5, 12.4, 3.5, 0, 90, 1.6) + lines([(17.5, 15.9), (11.8, 15.9), (7.2, 19.8), (7.2, 15.9), (6.5, 15.9)], 1.6) + arc(6.5, 12.4, 3.5, 90, 180, 1.6) + lines([(3, 12.4), (3, 7.1)], 1.6) + arc(6.5, 7.1, 3.5, 180, 270, 1.6) + dot(9.2, 9.8, 1.4) + dot(14.8, 9.8, 1.4)),
    ("quote-bubble-filled", "quote.bubble.fill", shape(BUBBLE, BUBBLE_ROUND) + dot(9.2, 9.8, 1.5, hole=True) + dot(14.8, 9.8, 1.5, hole=True)),
    # Queue and Devices.
    ("refresh", "arrow.clockwise", arc(12, 12.6, 7.4, 20, 300, 1.9) + head(*at(12, 12.6, 7.4, 306), 0.81, 0.59, 3.6)),
    ("lock-open", "lock.open", box(5, 10.6, 14, 10.4, 2.4) + arc(12, 7.2, 4.2, 180, 360, 1.8) + line(7.8, 7.2, 7.8, 11, 1.8)),
    ("lock", "lock.fill", box(5, 10.6, 14, 10.4, 2.4) + arc(12, 7.6, 4, 180, 360, 1.9) + line(8, 7.6, 8, 11, 1.9) + line(16, 7.6, 16, 11, 1.9)),
    ("warning", "exclamationmark.triangle", lines([(12, 3.9), (21.2, 19.4), (2.8, 19.4)], 1.7, closed=True) + line(12, 9.6, 12, 14, 1.9) + dot(12, 16.8, 1.15)),
    ("queue-add", "text.badge.plus", line(3.4, 6, 14.4, 6, 1.7) + line(3.4, 11, 14.4, 11, 1.7) + line(3.4, 16, 9.4, 16, 1.7) + line(14.2, 16.6, 21, 16.6, 1.8) + line(17.6, 13.2, 17.6, 20, 1.8)),
    ("computer", "desktopcomputer", frame(2.4, 3.4, 19.2, 13.2, 2.2, 1.7) + line(12, 16.6, 12, 19.6, 2) + line(8, 20.4, 16, 20.4, 1.7)),
    ("phone", "iphone", frame(6.4, 2, 11.2, 20, 2.9, 1.7) + line(10.6, 4.9, 13.4, 4.9, 1.3)),
    ("tablet", "ipad", frame(4.2, 2.4, 15.6, 19.2, 2.6, 1.7) + line(10.6, 18.5, 13.4, 18.5, 1.2)),
    ("tv", "tv", frame(2, 4.2, 20, 13, 2.2, 1.7) + line(7.6, 20.2, 16.4, 20.2, 1.7)),
    ("car", "car", lines([(4.6, 11.2), (6.6, 6.2), (17.4, 6.2), (19.4, 11.2)], 1.7) + frame(2.6, 10.4, 18.8, 6.8, 2.2, 1.7) + line(6, 17.4, 6, 19.4, 2.6) + line(18, 17.4, 18, 19.4, 2.6) + dot(6.9, 13.8, 1.05) + dot(17.1, 13.8, 1.05)),
    ("gamepad", "gamecontroller", frame(1.8, 6.6, 20.4, 11, 5.5, 1.7) + line(7.6, 10.3, 7.6, 13.9, 1.5) + line(5.8, 12.1, 9.4, 12.1, 1.5) + dot(15.1, 13.3, 1.15) + dot(17.6, 11, 1.15)),
    ("check-circle", "checkmark.circle.fill", dot(12, 12, 9.6) + curve([(7.4, 12.4), (8.5, 13.5), (9.6, 14.6), (10.7, 15.7), (10.9, 15.7), (12, 14.4), (13.6, 12.5), (15.2, 10.6), (16.8, 8.7)], 2, hole=True)),
    ("check", "checkmark", lines([(5, 12.6), (9.8, 17.4), (19, 6.6)], 2.5)),
    # Live background.
    ("drop", "drop.fill", "M12 2.4C12 2.4 5.2 10 5.2 14.6A6.8 6.8 0 0 0 18.8 14.6C18.8 10 12 2.4 12 2.4Z"),
    ("rays", "rays", "".join(line(*at(12, 12, 4.6, a), *at(12, 12, 9.4, a), 1.9) for a in range(0, 360, 45))),
    ("rain", "cloud.rain.fill", dot(8.3, 10, 4.1) + dot(13.4, 8.1, 5.2) + dot(17.6, 11.2, 3.6) + box(4.2, 9.8, 17, 5, 2.5) + "".join(line(x, 17.4, x - 1, 20.4, 1.6) for x in (8.2, 12.5, 16.8))),
    ("road", "road.lanes", line(7.4, 3.6, 3.6, 20.4, 1.9) + line(16.6, 3.6, 20.4, 20.4, 1.9) + line(12, 3.8, 12, 6.6, 1.7) + line(12, 10.4, 12, 13.6, 1.7) + line(12, 17.4, 12, 20.2, 1.7)),
    ("chladni", "circle.grid.cross", "".join(ring(x, y, 2.9, 1.6) for x, y in ((12, 5.2), (5.2, 12), (18.8, 12), (12, 18.8)))),
    # Banners and onboarding.
    ("wifi-off", "wifi.exclamationmark", arc(10.6, 19.4, 13, 236, 300, 1.8) + arc(10.6, 19.4, 8.6, 232, 304, 1.8) + arc(10.6, 19.4, 4.2, 226, 312, 1.8) + dot(10.6, 19.4, 1.5) + line(19.8, 12.4, 19.8, 17, 1.9) + dot(19.8, 20, 1.15)),
    ("close", "xmark", line(6, 6, 18, 18, 2.2) + line(18, 6, 6, 18, 2.2)),
    ("logo", "circle.hexagongrid.fill", dot(12, 12, 10.6) + dot(12, 12, 1.95, hole=True) + "".join(dot(*at(12, 12, 5.4, a), 1.95, hole=True) for a in range(0, 360, 60))),
    ("copy", "doc.on.doc", frame(8.6, 7.4, 11.2, 13.8, 2.2, 1.6) + lines([(7, 15.8), (6.6, 15.8), (5.2, 14.4), (5.2, 5.2), (6.6, 3.8), (13.4, 3.8), (14.8, 5.2), (14.8, 5.8)], 1.6)),
    # Settings.
    ("waveform", "waveform", "".join(line(x, 12 - h, x, 12 + h, 1.8) for x, h in ((3.6, 2), (7.8, 6), (12, 9), (16.2, 4.5), (20.4, 2.4)))),
    ("play-circle", "play.circle", ring(12, 12, 9, 1.6) + shape([(10, 8), (16.4, 12), (10, 16)], 0.8)),
    ("download-circle", "arrow.down.circle", ring(12, 12, 9, 1.6) + line(12, 7.2, 12, 16, 1.7) + lines([(8.4, 12.6), (12, 16.2), (15.6, 12.6)], 1.7)),
    ("person-circle", "person.crop.circle", ring(12, 12, 9, 1.6) + dot(12, 9.6, 3) + arc(12, 21.4, 6.6, 222, 318, 1.9) + shape([at(12, 21.4, 6.6, a) for a in range(222, 319, 8)] + [(12, 20.6)], 0)),
    ("info-circle", "info.circle", ring(12, 12, 9, 1.6) + dot(12, 7.8, 1.2) + line(12, 11, 12, 16.6, 1.9)),
    ("wifi", "wifi", arc(12, 19.4, 13, 232, 308, 1.8) + arc(12, 19.4, 8.6, 230, 310, 1.8) + arc(12, 19.4, 4.2, 226, 314, 1.8) + dot(12, 19.4, 1.5)),
]

import sys

if sys.argv[1:] == ["sheet"]:
    # Every icon at the sizes the frame uses them, to look them over.
    print("""// Written by draw-icons.py sheet: every icon of ../icons.slint, large and at
// the size it is used.
import { Theme } from "../../theme.slint";
import { Icon } from "../../kit/icon.slint";
import { ShellIcons } from "../icons.slint";

export component IconSheet inherits Window {
    background: #1c1c1e;
    default-font-family: Theme.font;""")
    for i, (name, symbol, _) in enumerate(ICONS):
        x, y = 16 + (i % 8) * 144, 12 + (i // 8) * 78
        print(f"    Icon {{ x: {x}px; y: {y}px; glyph: ShellIcons.{name}; size: 40px; }}")
        print(f"    Icon {{ x: {x + 52}px; y: {y + 4}px; glyph: ShellIcons.{name}; size: 15px; tint: #ffffffd0; }}")
        print(f"    Text {{ x: {x}px; y: {y + 46}px; text: \"{name}\"; color: #ffffff99; font-size: 10px; }}")
    print("}")
    sys.exit()

print("""// The frame's icon outlines, each an SVG path in a 24 by 24 box, filled, in the
// shape of kit/icons.slint so they can be folded into it. Drawn for Tint to
// stand where the Mac app uses a system symbol (named in each comment); the
// system's own outlines are not copied.
//
// Written by previews/draw-icons.py, which describes each icon as pen strokes
// and turns them into outlines: change an icon there and run it again.
export global ShellIcons {""")
for name, symbol, path in ICONS:
    print(f"    // {symbol}")
    print(f"    out property <string> {name}: \"{path}\";")
print("}")
