// The glass of a small control: a capsule a little lighter than what is behind it, which shows
// through blurred and is bent where the glass is rounded off.
//
// `rune-fx`'s lens lights a line all the way round and shades the inside of it. On a control as low
// as these that is a frame of metal with a hole in it. Here the light is a hair wide, it falls on the
// upper left and leaves at the lower right, and in between the edge is hardly there.
//
// rect: left, top, width and height in window pixels.
// window: its size in pixels, the pixels in a point, and the corner radius of `clip` in pixels.
// clip: left, top, right and bottom of what may be drawn, in window pixels.
// face: the corner radius in pixels, how much of what is behind it the glass keeps and how much
//       light it adds to that, and 1 where the frame blends in linear light.
// dusk: what the window darkens its background with there, as the display takes it, and how much.
// looks: 1 where there is a picture to look through, and 0 where the glass is only laid over what
//        is there; how much of the rim shows `near`; and 1 where `behind` has deeper colours than
//        what this stands on.
struct Pill {
    rect: vec4<f32>,
    window: vec4<f32>,
    clip: vec4<f32>,
    face: vec4<f32>,
    dusk: vec4<f32>,
    looks: vec4<f32>,
}

@group(0) @binding(0) var<uniform> pill: Pill;
// What is behind it, blurred, and the same as it is.
@group(1) @binding(0) var behind: texture_2d<f32>;
@group(1) @binding(1) var smoothing: sampler;
@group(1) @binding(2) var near: texture_2d<f32>;

struct Corner {
    @builtin(position) position: vec4<f32>,
    // In window pixels.
    @location(0) at: vec2<f32>,
}

// How far past the glass its shadow goes, in points: as far as its slot lets it (`fx::SHADOW`).
const REACH: f32 = 24.0;
// How far in from its edge the glass is rounded off, and how thick it is, in the radius of its ends.
const BEVEL: f32 = 0.5;
const THICK: f32 = 1.1;
// Where the light comes from: above, and a little from the left.
const LIGHT = vec2<f32>(-0.42, -0.9075);
// From here on what is light behind the glass is held back, and as light as this it never gets: words
// of any size can be read on that, and some are only four fifths of white.
const KNEE: f32 = 0.30;
const MOST: f32 = 0.37;

const LUMA = vec3<f32>(0.2126, 0.7152, 0.0722);

@vertex
fn quad_vertex(@builtin(vertex_index) id: u32) -> Corner {
    let reach = REACH * pill.window.z;
    let from = max(pill.rect.xy - reach, pill.clip.xy);
    let to = max(min(pill.rect.xy + pill.rect.zw + reach, pill.clip.zw), from);
    let at = mix(from, to, vec2<f32>(f32(id & 1u), f32(id >> 1u)));
    let clip = at / pill.window.xy * 2.0 - 1.0;
    return Corner(vec4<f32>(clip.x, -clip.y, 0.0, 1.0), at);
}

// Pixels from the edge of a box round its middle, less than nothing inside it.
fn past(from: vec2<f32>, half: vec2<f32>, round: f32) -> f32 {
    let radius = min(round, min(half.x, half.y));
    let corner = abs(from) - (half - radius);
    return length(max(corner, vec2<f32>(0.0))) + min(max(corner.x, corner.y), 0.0) - radius;
}

// How near `x` is to nothing, over a stretch of `wide`.
fn about(x: f32, wide: f32) -> f32 {
    return exp2(-(x * x) / (wide * wide));
}

// From light to what a display shows of it, and back.
fn shown(light: vec3<f32>) -> vec3<f32> {
    return select(1.055 * pow(max(light, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.4)) - 0.055, light * 12.92, light <= vec3<f32>(0.0031308));
}

fn lit(color: vec3<f32>) -> vec3<f32> {
    return select(pow((color + 0.055) / 1.055, vec3<f32>(2.4)), color / 12.92, color <= vec3<f32>(0.04045));
}

// The panes' blur deepens the colours of what it is given, and lifts it (`down_fragment` in frost.wgsl). So
// small a glass goes with what is round it: with the panes' colours a blue window had teal buttons. This
// takes both back, but for a little of the colour, as the light that the glass adds has none.
fn plain(deep: vec3<f32>) -> vec3<f32> {
    return shown(mix(vec3<f32>(dot(deep, LUMA)), deep, 0.65));
}

fn blurred(color: vec3<f32>) -> vec3<f32> {
    return plain(lit(max((color - 0.11) / 0.68, vec3<f32>(0.0))));
}

// The same with what isn't blurred: deepened first, step for step. A channel that is cut off at nothing
// there would tell the rim from the rest, and be a frame round it.
fn clear(color: vec3<f32>) -> vec3<f32> {
    let light = lit(color);
    return plain(max(mix(vec3<f32>(dot(light, LUMA)), light, 1.9), vec3<f32>(0.0)));
}

fn sharp(place: vec2<f32>) -> vec3<f32> {
    return textureSampleLevel(near, smoothing, place / pill.window.xy, 0.0).rgb;
}

fn held(color: vec3<f32>) -> vec3<f32> {
    let luma = dot(color, LUMA);
    let range = MOST - KNEE;
    let most = KNEE + range * (1.0 - exp2(-max(luma - KNEE, 0.0) / range * 1.442695));
    return select(color, color * most / max(luma, 0.0001), luma > KNEE);
}

@fragment
fn quad_fragment(in: Corner) -> @location(0) vec4<f32> {
    let half = pill.rect.zw * 0.5;
    let middle = pill.rect.xy + half;
    let from = in.at - middle;
    let point = pill.window.z;
    let edge = past(from, half, pill.face.x);
    let within = clamp(0.5 - edge, 0.0, 1.0);

    // One wide shadow, and none that hugs the edge: that would draw it once more, in black.
    var shadow = 0.0;
    if within < 1.0 {
        let below = max(past(from - vec2<f32>(0.0, 4.0 * point), half, pill.face.x) / point, 0.0);
        shadow = 0.14 * about(below, 11.0) * (1.0 - within);
    }
    var kept = 1.0;
    if pill.window.w > 0.0 {
        let cut = (pill.clip.zw - pill.clip.xy) * 0.5;
        kept = clamp(0.5 - past(in.at - pill.clip.xy - cut, cut, pill.window.w), 0.0, 1.0);
    }
    if within <= 0.0 {
        return vec4<f32>(0.0, 0.0, 0.0, shadow) * kept;
    }

    // The way out of the glass from here, and how deep in it this is, in points.
    let corner = abs(from) - (half - min(pill.face.x, min(half.x, half.y)));
    let bent = max(corner, vec2<f32>(0.0));
    let straight = select(vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), corner.x > corner.y);
    let way = select(straight, bent / max(length(bent), 0.00001), length(bent) > 0.0) * sign(from);
    let deep = max(-edge, 0.0) / point;
    let place = from / half;

    // A hair of light on the rim that faces it, going out toward the right, and a fainter one where
    // it leaves again, going out toward the left.
    let toward = max(dot(way, LIGHT), 0.0);
    let away = max(-dot(way, LIGHT), 0.0);
    let gleam = toward * toward * about(place.x + 0.8, 0.72);
    let leaving = away * away * about(place.x - 0.8, 0.72);
    let light = about(deep - 0.5, max(0.5, 0.6 / point)) * (0.05 + 0.36 * gleam + 0.24 * leaving);

    let haze = pill.face.z * (1.0 - 0.12 * place.y);
    var color = vec3<f32>(0.0);
    var hides = 1.0;
    if pill.looks.x > 0.0 {
        // How light turns in a rounded edge of glass: hard at the rim, and soon hardly at all.
        let radius = min(pill.face.x, min(half.x, half.y));
        let u = 1.0 - clamp(-edge / (BEVEL * radius), 0.0, 1.0);
        let seat = in.at - way * u * u * (0.3 + 0.82 * u * u * u * u * u * u) * THICK * radius;
        color = textureSampleLevel(behind, smoothing, seat / pill.window.xy, 0.0).rgb;
        if pill.looks.z > 0.0 {
            color = blurred(color);
        }
        if u > 0.0 && pill.looks.y > 0.0 {
            let side = vec2<f32>(-way.y, way.x) * point;
            let there = (sharp(seat - side * 2.4) + sharp(seat - side * 0.8) + sharp(seat + side * 0.8) + sharp(seat + side * 2.4)) * 0.25;
            color = mix(color, clear(there), pill.looks.y * u * (2.0 - u));
        }
        color = held(mix(color, pill.dusk.rgb, pill.dusk.a) * pill.face.y + haze);
        color = mix(color, vec3<f32>(1.0), light);
    } else {
        color = vec3<f32>(mix(haze, 1.0, light));
        hides = 1.0 - pill.face.y * (1.0 - light);
    }
    if pill.face.w > 0.0 {
        color = lit(color);
    }
    return vec4<f32>(color * within, hides * within + shadow * (1.0 - within)) * kept;
}
