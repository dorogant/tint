# The visualizer's geometry, to port to Rust

The view (`visualizer.slint`) is one `Path` whose `commands` is
`Playing.visualizer`. The app rebuilds that string once per frame of analysis
while music plays and in sight, and leaves it alone otherwise. This page is the
function from the analysis to that string. `previews/visualizer.py` is the same
thing as running code (it writes the preview data); port either, they agree.
The Mac's original is `VisualizerGeometry` in `Sources/Floe/Views/VisualizerView.swift`.

## Input

- `l[0..48]`: the 48 band levels, lowest band first, each already multiplied
  by the sensitivity setting and clamped to 0…1. All zeros is the figure at
  rest (what the app writes when playback stops, once).
- `shape`: `rays`, `bars` or `wave` (`Playing.visualizer-shape`).
- `style`: `circular` (round the cover) or `strip` (`Playing.visualizer-style`).
  The card cover always uses the strip.
- `clock` (wave only): seconds of music played, a clock that runs only while
  music plays (the Mac's `VisualizationModel.flow`).

The size of the view is not an input: every figure is written in a fixed box
that the view stretches over itself.

- circular: a 1000 x 1000 box, centre `C = (500, 500)`, outer edge `R = 500`,
  the cover's edge `K = R / 1.5 = 333.33`.
- strip: a 1000 x 100 box.

Numbers are written with one decimal and a trailing `.0` dropped
(`f"{v:.1f}"`); `M x y` / `L x y` / `C x1 y1 x2 y2 x y` / `Z`, no separators
between commands. `polar(a, r) = (500 + cos(a)·r, 500 + sin(a)·r)`.

`sample(l, s)`: the level a share `s` (0…1) of the way from the lowest band to
the highest, linear between neighbouring bands:
`p = clamp(s,0,1)·47; i = floor(p); f = p − i; l[i]·(1−f) + l[min(i+1,47)]·f`.

## rays, circular — 168 hairlines

```
gap = K·0.07; w = 2π(K+gap)/168·0.38; start = K + gap + w/2; room = R − start − w/2
for i in 0..168:
    t = (i + 0.5)/168
    v = sample(l, t < 0.5 ? 2t : 2(1−t))          # bass at the top, mirrored
    a = t·2π − π/2
    M polar(a, start)  L polar(a, start + room·(0.04 + 0.96·v))
```

## rays, strip — 120 lines growing both ways from the middle

```
for i in 0..120:
    x = (i + 0.5)/120
    h = 46.7·(0.03 + 0.97·sample(l, |2x − 1|))    # bass in the centre
    M (1000x, 50 − h)  L (1000x, 50 + h)
```

## bars, circular — 96 bars, each band twice

```
inner = K + 6; w = 2π·inner/96·0.5; start = inner + w/2; room = R − start − w/2
for i in 0..96:
    v = i < 48 ? l[i] : l[95 − i]
    a = (i + 0.5)/96·2π − π/2
    M polar(a, start)  L polar(a, start + room·(0.05 + 0.95·v))
```

## bars, strip — 96 bars standing on the floor, bass in the middle

```
for i in 0..96:
    v = i < 48 ? l[47 − i] : l[i − 48]
    x = (i + 0.5)·1000/96
    M (x, 96.5)  L (x, 96.5 − 93·(0.04 + 0.96·v))
```

## wave, circular — three closed outlines of petals ("halo")

`smoothed(v, n)`: average neighbouring bands into `n` groups
(group g covers `v[g·len/n .. (g+1)·len/n]`, integer division), then blur
once with weights 1 2 1 (ends repeat themselves).

The three layers, back to front, as
(share of the bands, petals, rest, reach, sharpness, spin):

```
(0.00–0.25,  4, 0.20, 1.00, 1.0, −0.05)    bass
(0.25–0.67,  6, 0.10, 0.68, 1.6,  0.08)    mids
(0.67–1.00, 10, 0.04, 0.48, 2.0, −0.13)    treble
```

```
room = R − K − 8
for each layer:
    hts = smoothed(l[floor(lo·48) .. floor(hi·48)], petals)
    for j in 0..120:
        a = j/120·2π
        u = (a/2π·petals) mod petals; k = floor(u); f = u − k; e = f²(3 − 2f)
        b = (0.12 + 0.88·hts[k])·(1 − e) + (0.12 + 0.88·hts[(k+1) mod petals])·e
        petal = ((1 + cos 2πu)/2) ^ sharpness
        P[j] = polar(a + clock·spin − π/2, K + room·(rest + (reach − rest)·b·petal))
    M P[0], then for j in 0..120 one Catmull-Rom segment through P[j-1], P[j], P[j+1], P[j+2]
    (indices wrap):  C  P[j] + (P[j+1] − P[j−1])/6   P[j+1] − (P[j+2] − P[j])/6   P[j+1]
    Z
```

## wave, strip — a closed chain of twelve beads

```
half = smoothed(l, 48); m = reverse(half) ++ half          # 96, bass in the middle
height(t) = 46.4·(0.08 + 0.92·lerp(m, clamp(t,0,1)·95))·sqrt(sin(π·clamp(t,0,1)))
phase = clock·1.1
for i in 0..=288:
    t = i/288
    a = 12π·t + phase
    centre = (floor(a/π) + 0.5)·π
    swell = height((centre − phase)/(12π)) · |sin a| · min(1, 4·sin(πt))
    top[i] = (1000t, 50 − swell)
M top[0], L top[1..288], then L (x, 100 − y) for top[288..0] in reverse, Z
```

## What the view adds

Stroke widths and colours are the view's, not the path's: rays and bars are
stroked (round caps), the wave is filled and outlined. The brushes take the
cover's colour from `PlayingTheme.visualizer` and `visualizer-pale`, which
the app should set with the highlight (`tokens.slint` says how the Mac mixes
them). `visualizer.slint`'s header lists what one path can't do that the
Mac's layers do (per-layer brightness, the bars' glow, the beads' second chain).

## Cost

The string is about 4 KB for rays, 2 KB for bars, 12 KB for the halo. Build it
into one reused `String` and hand Slint a `SharedString`; only this one
property changes per frame, so Slint redraws only the visualizer's area.
