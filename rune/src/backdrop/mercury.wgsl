// Mercury: the window as a tray of liquid metal, dark under a room lit in the
// cover's colours, with a broad low wave running out from the playing cover
// every bar or two. Follows the shared prelude (the full-screen triangle, the
// dither and the legibility limiter are its).
//
// Four passes share this block. `ripple_fragment` moves the waves on by one
// tick: a wave equation on a square grid, the window a tray inside it with a
// beach at its walls. (`drop_fragment` does in a tick in which something falls.)
// `swell_fragment` works out how the slow swell tilts, on a
// grid half as fine, and `surface_fragment` adds that to the waves and writes
// how the surface tilts at each cell. `mercury_fragment` is the picture: for each
// pixel, what a mirror tilted that way shows of the room.
//
// colors: the cover's, each with its strongest channel raised to 1.
// motion: the cosine of how far the room has turned, the swell's depth, the glint the highs
//         strike, the lights' level.
// size: the picture's width and height in pixels, the grid's cells a side, how wide its beach is.
// tray: the window in the grid, in cells: left, top, width, height.
// edge: the first and last cells inside it: left, top, right, bottom.
// cover: the playing cover's centre from the window's top left and its radius, in window
//        heights; then how much of a dent it makes, 0 for none.
// wave: (speed x tick / cell) squared, the share of its pace a wave keeps each tick, the
//       share of its height, the sine of how far the room has turned.
// rocked: how far each of the swell's three waves has come, from 0 to a whole turn; then how
//         much of the last tick is still to come in the picture.
// slid: how far the fields that bend them have, one and then the other two: the part of a cell
//       and the whole cells. No clock is here. One that has run for hours leaves a coordinate
//       it is added to too few digits, and the metal's edges came out torn.
// drops: what fell this tick, each: centre in cells, radius in cells, how hard.
struct Pool {
    colors: array<vec4<f32>, 4>,
    motion: vec4<f32>,
    size: vec4<f32>,
    tray: vec4<f32>,
    edge: vec4<f32>,
    cover: vec4<f32>,
    wave: vec4<f32>,
    rocked: vec4<f32>,
    slid: vec4<f32>,
    drops: array<vec4<f32>, 2>,
}

@group(0) @binding(0) var<uniform> u: Pool;
@group(0) @binding(1) var before: texture_2d<f32>;
@group(0) @binding(2) var smoothing: sampler;
@group(0) @binding(3) var swells: texture_2d<f32>;
@group(0) @binding(4) var exact: sampler;

// Cells of the pool to one of the swell's, across and down, as `COARSE` in mercury.rs has it.
const COARSE: f32 = 2.0;

// How high a cell stands in the picture, which seldom falls on a tick: so much of the last one
// is still to come. Shown at whole ticks, a wave stood still in one frame and went on in the next.
fn held(cell: vec2<i32>) -> f32 {
    let at = textureLoad(before, clamp(cell, vec2<i32>(u.edge.xy), vec2<i32>(u.edge.zw)), 0).rg;
    return at.r - at.g * u.rocked.w;
}

// A drop: the surface pushed down where it lands and up in a ring round it,
// as much up as down, so the pool's level stays where it was.
fn push(at: vec2<f32>, drop: vec4<f32>) -> f32 {
    let away = at - drop.xy;
    let reach = dot(away, away) / max(drop.z * drop.z, 0.0001);
    return drop.w * (1.0 - reach) * exp2(-1.44269504 * reach);
}

// The cell `at` whose middle is, one tick on. `fallen` is what drops add to its pace.
fn onward(at: vec2<f32>, fallen: f32) -> vec4<f32> {
    let cell = vec2<i32>(at);
    if any(cell < vec2<i32>(u.edge.xy)) || any(cell > vec2<i32>(u.edge.zw)) {
        return vec4<f32>(0.0);
    }
    // The heights of the cell and the eight round it, four at a time from each of its corners:
    // from the lower left of the four, the way a clock doesn't go. Every cell beside this one is
    // in two of them and this one in all. Read one by one they were nine.
    let low = (at - 0.5) / u.size.z;
    let high = (at + 0.5) / u.size.z;
    let a = textureGather(0, before, exact, low);
    let b = textureGather(0, before, exact, vec2<f32>(high.x, low.y));
    let c = textureGather(0, before, exact, vec2<f32>(low.x, high.y));
    let d = textureGather(0, before, exact, high);
    // The nine-point curvature: with only the four beside, a wave comes out
    // faster along the grid than across it and turns square as it grows.
    let bend = (dot(a, vec4<f32>(2.0, -5.0, 2.0, 1.0)) + dot(b, vec4<f32>(-5.0, 2.0, 1.0, 2.0))
        + dot(c, vec4<f32>(1.0, 2.0, -5.0, 2.0)) + dot(d, vec4<f32>(2.0, 1.0, 2.0, -5.0))) / 6.0;
    let here = textureLoad(before, cell, 0).rg;
    // The last cells before the wall are a beach: a wave runs up it and is
    // gone. Sent back, it would cross the ones behind it, and a pool of
    // crossing waves is a net.
    let wall = vec2<f32>(cell - vec2<i32>(u.edge.xy));
    let other = vec2<f32>(vec2<i32>(u.edge.zw) - cell);
    let shore = 1.0 - clamp(min(min(wall.x, wall.y), min(other.x, other.y)) / u.size.w, 0.0, 1.0);
    let keeps = 1.0 - 0.24 * shore * shore;
    let pace = ((here.g + u.wave.x * bend) * u.wave.y + fallen) * keeps;
    return vec4<f32>((here.r + pace) * u.wave.z * keeps, pace, 0.0, 1.0);
}

@fragment
fn ripple_fragment(in: Vertex) -> @location(0) vec4<f32> {
    return onward(in.position.xy, 0.0);
}

@fragment
fn drop_fragment(in: Vertex) -> @location(0) vec4<f32> {
    let at = in.position.xy;
    return onward(at, push(at, u.drops[0]) + push(at, u.drops[1]));
}

// The field repeats after this many cells, as `CELLS` in mercury.rs has it.
const CELLS: f32 = 64.0;

// A number from 0 to 1 for each of a cell's four corners, from the two lines across and the two
// down it lies between: x and y of the first, then x and y of the second. A corner belongs to
// four cells and has to come out the same in each, so all go through the same sums, and `beyond`
// finds the second lines in a way that a driver can't see through: Intel's for Windows makes
// `i * 123.34 + 123.34` of (i + 1) * 123.34, which rounds otherwise. The prelude's corners are
// worked out in whole numbers; these are kept for the swell they make.
fn turns(lines: vec4<f32>) -> vec4<f32> {
    let p = fract(lines * vec4<f32>(123.34, 456.21, 123.34, 456.21));
    let q = p * (p + 45.32);
    let sum = q.xzxz + q.yyww;
    return fract((p.xzxz + sum) * (p.yyww + sum));
}

fn beyond(line: vec2<f32>) -> vec2<f32> {
    return floor(line + 1.5);
}

// Gradient noise with a fifth-order blend, about -0.7 to 0.7. The prelude's
// value noise is even where two cells meet, and a mirror shows that as a net.
// `cells` are whole ones it has slid by besides. Then how it rises across and down.
fn soft(p: vec2<f32>, cells: vec2<f32>) -> vec3<f32> {
    let at = floor(p);
    let f = p - at;
    let i = at + cells;
    let s = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let steep = 30.0 * f * f * (f * (f - 2.0) + 1.0);
    let lines = vec4<f32>(i, beyond(i));
    let angles = turns(lines - CELLS * floor(lines / CELLS)) * 6.2831853;
    let across = cos(angles);
    let down = sin(angles);
    let ta = vec2<f32>(across.x, down.x);
    let tb = vec2<f32>(across.y, down.y);
    let tc = vec2<f32>(across.z, down.z);
    let td = vec2<f32>(across.w, down.w);
    let a = dot(ta, f);
    let b = dot(tb, f - vec2<f32>(1.0, 0.0));
    let c = dot(tc, f - vec2<f32>(0.0, 1.0));
    let d = dot(td, f - vec2<f32>(1.0, 1.0));
    let upper = mix(a, b, s.x);
    let lower = mix(c, d, s.x);
    let rise = mix(mix(ta, tb, s.x), mix(tc, td, s.x), s.y) + steep * vec2<f32>(mix(b - a, d - c, s.y), lower - upper);
    return vec3<f32>(mix(upper, lower, s.y), rise);
}

// The swell: how the liquid lies at rest. Three long waves cross the
// tray, each on its own heading at its own pace, through a slow field that
// bends their crests, over one broad lazy rise: a tray of something heavy,
// rocked. Crests that run on across the window are what make it a liquid.
// Hills of fine noise, under any light with an edge, come out as the closed
// blobs of camouflage.
//
// The heights are 0.043 sin(...) + 0.026 sin(...) + 0.014 sin(...) + 0.06 soft(...), of a
// place that is itself moved by 0.42 of the field. Nobody asks for them: this is how they
// tilt, worked out by the chain rule. As the difference between heights on either side it
// took four times as long.
fn swell(p: vec2<f32>) -> vec2<f32> {
    let x = soft(p * 0.8 + vec2<f32>(0.0, u.slid.x), vec2<f32>(0.0, u.slid.y));
    let y = soft(p * 0.8 + vec2<f32>(5.2, 1.3) - u.slid.z, vec2<f32>(-u.slid.w));
    let q = p + 0.42 * vec2<f32>(x.x, y.x);
    let one = vec2<f32>(1.5, 7.5);
    let two = vec2<f32>(-0.8, 10.4);
    let three = vec2<f32>(4.5, 12.5);
    let tilt = 0.043 * cos(dot(q, one) + u.rocked.x) * one
        + 0.026 * cos(dot(q, two) + u.rocked.y + 1.7) * two
        + 0.014 * cos(dot(q, three) - u.rocked.z + 4.1) * three
        + (0.06 * 1.1) * soft(q * 1.1 + vec2<f32>(u.slid.z, 3.7), vec2<f32>(u.slid.w, 0.0)).yz;
    return tilt + (0.42 * 0.8) * (tilt.x * x.yz + tilt.y * y.yz);
}

// The shortest of its waves is 70 cells of the pool long. Read back from half of them,
// smoothly, it loses a two-hundredth of its height, and is a quarter of the work.
@fragment
fn swell_fragment(in: Vertex) -> @location(0) vec4<f32> {
    return vec4<f32>(swell((in.position.xy * COARSE - u.tray.xy) / u.tray.w), 0.0, 1.0);
}

// Where a texture `side` cells wide is read for a cubic B-spline over the cells round a place,
// and how much each of the two reads across and down weighs. Four smoothed reads do for sixteen.
// A straight read is flat within a cell and breaks at its edge, which a mirror shows as facets.
struct Spline {
    near: vec2<f32>,
    far: vec2<f32>,
    low: vec2<f32>,
    high: vec2<f32>,
}

fn spline(cells: vec2<f32>, side: f32) -> Spline {
    let x = cells - 0.5;
    let i = floor(x);
    let f = x - i;
    let g = 1.0 - f;
    let w0 = g * g * g / 6.0;
    let w1 = (3.0 * f * f * f - 6.0 * f * f + 4.0) / 6.0;
    let w3 = f * f * f / 6.0;
    let w2 = 1.0 - w0 - w1 - w3;
    let low = w0 + w1;
    let high = w2 + w3;
    return Spline((i - 0.5 + w1 / low) / side, (i + 1.5 + w3 / high) / side, low, high);
}

@fragment
fn surface_fragment(in: Vertex) -> @location(0) vec4<f32> {
    let cell = vec2<i32>(in.position.xy);
    // Per cell, turned into per window height: `tray.w` cells make the height.
    let waves = vec2<f32>(
        held(cell + vec2<i32>(1, 0)) - held(cell - vec2<i32>(1, 0)),
        held(cell + vec2<i32>(0, 1)) - held(cell - vec2<i32>(0, 1)),
    ) * (0.5 * u.tray.w);
    let at = spline(in.position.xy / COARSE, u.size.z / COARSE);
    let slow = textureSampleLevel(swells, smoothing, at.near, 0.0).rg * (at.low.x * at.low.y)
        + textureSampleLevel(swells, smoothing, vec2<f32>(at.far.x, at.near.y), 0.0).rg * (at.high.x * at.low.y)
        + textureSampleLevel(swells, smoothing, vec2<f32>(at.near.x, at.far.y), 0.0).rg * (at.low.x * at.high.y)
        + textureSampleLevel(swells, smoothing, at.far, 0.0).rg * (at.high.x * at.high.y);
    // The whole tilt, then the waves' share of it: they catch a light of their own.
    return vec4<f32>(waves + u.motion.y * slow, waves);
}

// The surface's tilt at a place in the grid, in cells.
fn tilt(cells: vec2<f32>) -> vec4<f32> {
    let at = spline(cells, u.size.z);
    return textureSampleLevel(before, smoothing, at.near, 0.0) * (at.low.x * at.low.y)
        + textureSampleLevel(before, smoothing, vec2<f32>(at.far.x, at.near.y), 0.0) * (at.high.x * at.low.y)
        + textureSampleLevel(before, smoothing, vec2<f32>(at.near.x, at.far.y), 0.0) * (at.low.x * at.high.y)
        + textureSampleLevel(before, smoothing, at.far, 0.0) * (at.high.x * at.high.y);
}

// e^-(x/width)^2: a light's falloff either side of where it is.
fn gauss(x: f32, width: f32) -> f32 {
    let k = x / width;
    return exp2(-1.44269504 * k * k);
}

// A light with one soft side and one hard: nothing under `from`, full at
// `peak`, and cut off within `edge` past it. Red, green and blue at once.
fn band(x: vec3<f32>, from: f32, peak: f32, edge: f32) -> vec3<f32> {
    let rise = smoothstep(vec3<f32>(from), vec3<f32>(peak), x);
    return rise * rise * (vec3<f32>(1.0) - smoothstep(vec3<f32>(peak), vec3<f32>(peak + edge), x));
}

// The direction the key light lies in, across the window, and the one square to it.
const KEY = vec2<f32>(-0.45, -0.893);
const ACROSS = vec2<f32>(0.893, -0.45);

// What a mirror lying flat shows of the room over it, by the direction `r` a
// ray leaves it in (x to the right, y down the window, z toward the listener).
// The room is dark straight overhead, so the pool at rest is black where it
// lies flat. A soft box up and to the left is the key, nearly white, with a
// thin strip beyond it. Across from it a wall is washed in the cover's second
// colour, so a wave has one pale flank and one coloured. Both come on slowly
// as the surface leans toward them and stop at an edge: a flank of satin that
// ends in a line, which is how polished metal shows a light. They sit within
// the lean the swell has at rest. Further out the pool only brushed them, and
// with no waves on it was a dim wash that read as nothing (0.056 bright on
// average, against 0.09 to 0.12 now). Two lamps at the sides take the other
// two colours. The highs play the strip: each hat strikes a glint off it. It is
// a thin line. A light as broad as the box, struck that often, would flicker.
fn studio(r: vec3<f32>, light: f32) -> vec3<f32> {
    let lead = u.colors[0].rgb;
    let second = u.colors[1].rgb;
    let third = u.colors[2].rgb;
    let fourth = u.colors[3].rgb;
    let d = r.xy;
    let toward = dot(d, KEY);
    let along = dot(d, ACROSS);
    // Read a hair apart for red, green and blue: polished metal splits a
    // light's edge into a thin fringe of colour.
    let fringe = vec3<f32>(-0.006, 0.0, 0.006);
    let lean = vec3<f32>(toward) + fringe;
    let key = mix(lead, vec3<f32>(1.0), 0.7) * (band(lean, 0.05, 0.33, 0.03) * 0.7 + band(lean, 0.4, 0.44, 0.02) * (0.3 + 0.24 * u.motion.z)) * gauss(along, 0.6);
    let wall = second * (band(-lean, 0.06, 0.34, 0.035) * 0.42) * gauss(along, 0.7);
    // The two at the sides have no edge: edges that cross make a grid of cells.
    let lamp = third * (0.2 * gauss(along - 0.36, 0.2) * gauss(toward, 0.34));
    let low = fourth * (0.18 * gauss(along + 0.36, 0.2) * gauss(toward, 0.34));
    return lead * 0.012 + vec3<f32>(0.004, 0.005, 0.008) + (key + wall + lamp + low) * light;
}

// The light a wave has where the metal lies flat: more with its lean, and none where that is steep.
fn sheen(lean: f32) -> f32 {
    return smoothstep(0.01, 0.14, lean) * (1.0 - smoothstep(0.14, 0.34, lean));
}

@fragment
fn mercury_fragment(in: Vertex) -> @location(0) vec4<f32> {
    // The prelude's uv has y up; the grid and the cover are measured from the top.
    let top = vec2<f32>(in.uv.x, 1.0 - in.uv.y);
    // A wave is seen by what it does to the lights it passes under: they bend over
    // it and come straight again. Drawn in lines of light it was a ring round the
    // cover, and with a few of them out the pool was a target.
    let tilts = tilt(u.tray.xy + top * u.tray.zw);
    var slope = tilts.rg;
    let aspect = u.size.x / max(u.size.y, 1.0);
    let p = vec2<f32>(top.x * aspect, top.y);
    // The cover lies in the pool and the metal climbs its edge a little.
    if u.cover.w > 0.0 {
        let away = p - u.cover.xy;
        let far = max(length(away), 0.0001);
        let lip = (far - u.cover.z) / (0.045 + 0.1 * u.cover.z);
        slope -= (away / far) * (u.cover.w * 1.5 * exp2(-lip * lip * 1.44269504));
    }
    // The mirror's normal leans as the surface does, and the ray leaves at twice that lean.
    let n = vec3<f32>(-slope, 1.0) * inverseSqrt(1.0 + dot(slope, slope));
    // The room turns slowly round the pool, so no light sits in one place.
    let c = u.motion.x;
    let s = u.wave.w;
    let leaves = 2.0 * n.z * n.xy;
    let r = vec3<f32>(c * leaves.x - s * leaves.y, s * leaves.x + c * leaves.y, 2.0 * n.z * n.z - 1.0);
    var color = studio(r, u.motion.w);
    // Where the metal lies flat no light is near enough to bend. There a wave has a
    // faint one of its own, straight overhead: pale on the side that faces the key,
    // in the cover's second colour on the other.
    let lean = 2.0 * dot(vec2<f32>(c * tilts.b - s * tilts.a, s * tilts.b + c * tilts.a), KEY);
    let pale = mix(u.colors[0].rgb, vec3<f32>(1.0), 0.75);
    color += (pale * (sheen(lean) * 0.085) + u.colors[1].rgb * (sheen(-lean) * 0.055)) * u.motion.w;
    color = limit_luma(color, 0.36, 0.58);
    return vec4<f32>(min(color, vec3<f32>(1.0)) + dither(in.position.xy), 1.0);
}
