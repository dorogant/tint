// What the playhead's line on Now Playing is drawn with, whichever design it has: playhead.rs puts this
// before each of them.
//
// Nothing here looks at the window, which would have to be copied for that: it is all laid over it.
//
// Lengths are in points of the playhead. Places along the line are counted from where the song begins,
// and heights upward from the middle of its thin line, unless it says pixels.
//
// rect: left, top, width and height of the line's slot in window pixels.
// window: its size in pixels, the pixels in a point, and 1 where the frame blends in linear light.
// base: the middle of the thin line and half its thickness in window pixels, how much of all of this is
//       there, 0 to 1, and 1 where only the caret is to be drawn, on a line that is there without it.
// caret: where its middle is, half its height, how far over the thin line its middle is, and half its
//        thickness.
// sound: how loud the song is and how hard the last kick was, 0 to 1, a clock that runs while it sounds,
//        and how far it is awake: 1 while the song plays, on its way to 0 after.
// song: the step of the song that the line begins with, how many steps there are in a point, and the rows
//       of the two textures that are this line's.
// own: what a design has of its own.
// inks: the cover's four colours, along the line.
// tones: the string's.
//
// The arrays in it are only ever asked for an element by its number. Direct3D's compiler takes about a second
// over one that is worked out.
struct Line {
    rect: vec4<f32>,
    window: vec4<f32>,
    base: vec4<f32>,
    caret: vec4<f32>,
    sound: vec4<f32>,
    song: vec4<f32>,
    own: vec4<f32>,
    inks: array<vec4<f32>, 4>,
    tones: array<vec4<f32>, 4>,
}

@group(0) @binding(0) var<uniform> line: Line;
// For each step of the song how tall it stands in the three ranges and how much of it there is, and in
// two more rows how high the sand lies on it.
@group(1) @binding(0) var song: texture_2d<f32>;
// How loud each of 48 bands is, and in the next row the prism's rays.
@group(1) @binding(2) var levels: texture_2d<f32>;

struct Corner {
    @builtin(position) position: vec4<f32>,
    // In window pixels.
    @location(0) at: vec2<f32>,
}

// How far past the line its caret's light goes, sideways and up and down, and how far that of a caret
// alone does.
const REACH = vec2<f32>(26.0, 20.0);
const HALO = 9.5;
const WHITE = vec3<f32>(1.0);

@vertex
fn quad_vertex(@builtin(vertex_index) id: u32) -> Corner {
    let corner = vec2<f32>(f32(id & 1u), f32(id >> 1u));
    let reach = REACH * line.window.z;
    var at = mix(line.rect.xy - reach, line.rect.xy + line.rect.zw + reach, corner);
    if line.base.w > 0.5 {
        at.x = line.rect.x + (line.caret.x + mix(-HALO, HALO, corner.x)) * line.window.z;
    }
    return Corner(clip(at), at);
}

fn clip(at: vec2<f32>) -> vec4<f32> {
    let place = at / line.window.xy * 2.0 - 1.0;
    return vec4<f32>(place.x, -place.y, 0.0, 1.0);
}

// Where a pixel is: how far along the line and how far over it, how far past the caret's middle, how long
// the line is, and how much light of the caret there may be. That is gone before the picture ends on any
// side, or it would end in an edge.
struct Here {
    x: f32,
    h: f32,
    past: f32,
    long: f32,
    near: f32,
}

fn here(at: vec2<f32>) -> Here {
    let point = line.window.z;
    let x = (at.x - line.rect.x) / point;
    let past = x - line.caret.x;
    let outside = max(line.rect.y - at.y, at.y - line.rect.y - line.rect.w) / point;
    let near = clamp(3.0 - 3.0 * abs(past) / REACH.x, 0.0, 1.0) * clamp(2.0 - 2.0 * outside / REACH.y, 0.0, 1.0);
    return Here(x, (line.base.x - at.y) / point, past, line.rect.z / point, near);
}

// What is laid over the window: its colour, times how much of it there is, and how much of the
// window is left.
struct Paint {
    color: vec3<f32>,
    left: f32,
}

fn nothing() -> Paint {
    return Paint(vec3<f32>(0.0), 1.0);
}

fn over(under: Paint, ink: vec3<f32>, much: f32) -> Paint {
    return Paint(mix(under.color, ink, much), under.left * (1.0 - much));
}

// Light on what is there: never past white, however much of it falls on one place.
fn lit(under: Paint, light: vec3<f32>) -> Paint {
    let kept = exp(-light);
    return Paint(1.0 - kept + under.color * kept, under.left * dot(kept, vec3<f32>(1.0 / 3.0)));
}

// How much of a pixel lies inside an edge that is so many points away, less than nothing inside.
fn within(away: f32) -> f32 {
    return clamp(0.5 - away * line.window.z, 0.0, 1.0);
}

// How much of a pixel the thin line covers. It lies on whole ones, or it would be a smear on two.
fn thin(h: f32) -> f32 {
    return clamp(line.base.y + 0.5 - abs(h) * line.window.z, 0.0, 1.0);
}

// From where the song begins to where it ends.
fn between(at: Here) -> f32 {
    return within(-at.x) * within(at.x - at.long);
}

// The cover's colour at a share of the way along.
fn ink(along: f32) -> vec3<f32> {
    let at = clamp(along, 0.0, 1.0) * 3.0;
    let early = mix(line.inks[0].rgb, line.inks[1].rgb, smoothstep(0.0, 1.0, at));
    let late = mix(line.inks[2].rgb, line.inks[3].rgb, smoothstep(0.0, 1.0, at - 2.0));
    return mix(early, late, smoothstep(0.0, 1.0, at - 1.0));
}

// How far a point is from a box with round corners, less than nothing inside.
fn box(at: vec2<f32>, half: vec2<f32>, round: f32) -> f32 {
    let q = abs(at) - half + round;
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - round;
}

fn bell(away: f32, wide: f32) -> f32 {
    return exp(-away * away / (2.0 * wide * wide));
}

// What the texture of the levels holds at a share of the way from bass to treble: how loud it is there, and
// how loud a little to either side of it as well.
fn level(along: f32) -> vec4<f32> {
    let at = clamp(along, 0.0, 1.0) * 47.0;
    let first = i32(at);
    let row = i32(line.song.w);
    return mix(textureLoad(levels, vec2<i32>(first, row), 0), textureLoad(levels, vec2<i32>(min(first + 1, 47), row), 0), at - f32(first));
}

// A number from 0 to 1 that a place on a grid always has. In whole numbers, which every card counts alike.
fn chance(cell: vec2<i32>) -> f32 {
    var n = (bitcast<u32>(cell.x) * 1597334677u) ^ (bitcast<u32>(cell.y) * 3812015801u);
    n = (n ^ (n >> 15u)) * 2246822519u;
    n = (n ^ (n >> 13u)) * 3266489917u;
    return f32((n ^ (n >> 16u)) >> 8u) / 16777216.0;
}

fn noise(at: vec2<f32>) -> f32 {
    let cell = floor(at);
    let f = at - cell;
    let share = f * f * (3.0 - 2.0 * f);
    let first = vec2<i32>(cell);
    let low = mix(chance(first), chance(first + vec2<i32>(1, 0)), share.x);
    let high = mix(chance(first + vec2<i32>(0, 1)), chance(first + vec2<i32>(1, 1)), share.x);
    return mix(low, high, share.y);
}

// How far a pixel is from the caret, less than nothing inside. It is round at both ends.
fn beside(past: f32, h: f32) -> f32 {
    let half = line.caret.w;
    return length(vec2<f32>(past, max(abs(h - line.caret.z) - line.caret.y + half, 0.0))) - half;
}

// The place the song is at, a slim upright line, and the light it throws, which is `own`.
fn caret(under: Paint, at: Here, own: vec3<f32>) -> Paint {
    if at.near <= 0.0 {
        return under;
    }
    let away = abs(vec2<f32>(at.past, at.h - line.caret.z)) - vec2<f32>(1.0, line.caret.y);
    let off = length(max(away, vec2<f32>(0.0)));
    let light = (0.62 * exp(-off / 2.6) + 0.20 * exp(-off / 9.0)) * clamp(3.0 - off / 8.0, 0.0, 1.0);
    return over(lit(under, own * light * at.near), WHITE, within(beside(at.past, at.h)));
}

// In the colours the window is drawn in, and as much of it as there is to be.
fn shown(paint: Paint) -> vec4<f32> {
    let there = 1.0 - paint.left;
    var color = paint.color;
    if line.window.w > 0.5 && there > 0.0 {
        color = min(color / there, WHITE);
        color = select(pow((color + 0.055) / 1.055, vec3<f32>(2.4)), color / 12.92, color <= vec3<f32>(0.04045)) * there;
    }
    return vec4<f32>(color, there) * line.base.z;
}
