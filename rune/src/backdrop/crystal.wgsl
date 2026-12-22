// A bar of clear glass on a page of frosted glass: the line being sung stands on it. The page
// shows the window's background blurred. This shows it as it is, a little taller as a glass rod
// does, bent where the bar is rounded off, and never darker than the page round it.
//
// `rune-fx`'s lens can't lie on a page: it writes the pixels along its edge whole, mixed with what
// it looks through, and what it looks through isn't what the window shows there.
//
// rect: left, top, width and height in window pixels.
// window: its size in pixels, the pixels in a point, and the corner radius of `clip` in pixels.
// clip: left, top, right and bottom of what may be drawn, in window pixels.
// face: the corner radius in pixels, 1 where there is a picture to look at and 0 where the glass
//       only catches the light, and 1 where the frame blends in linear light.
struct Crystal {
    rect: vec4<f32>,
    window: vec4<f32>,
    clip: vec4<f32>,
    face: vec4<f32>,
}

@group(0) @binding(0) var<uniform> bar: Crystal;
@group(1) @binding(0) var behind: texture_2d<f32>;
@group(1) @binding(1) var smoothing: sampler;

struct Corner {
    @builtin(position) position: vec4<f32>,
    // In window pixels.
    @location(0) at: vec2<f32>,
}

// How far past the glass its shadow goes, in points.
const REACH: f32 = 30.0;
// How far in from its edge the glass is rounded off, and how thick it is, in points.
const BEVEL: f32 = 17.0;
const THICK: f32 = 24.0;
// How much taller its middle shows what is behind it.
const TALLER: f32 = 0.22;
// How far red and blue part from green where it bends.
const PARTED: f32 = 0.2;
// What the glass is made of: light enough for the dark, and dark enough for white words.
const BODY = vec3<f32>(0.42, 0.45, 0.50);
// Where the light comes from: above, and a little from the left.
const LIGHT = vec2<f32>(-0.42, -0.9075);

@vertex
fn quad_vertex(@builtin(vertex_index) id: u32) -> Corner {
    let reach = REACH * bar.window.z;
    let from = max(bar.rect.xy - reach, bar.clip.xy);
    let to = max(min(bar.rect.xy + bar.rect.zw + reach, bar.clip.zw), from);
    let at = mix(from, to, vec2<f32>(f32(id & 1u), f32(id >> 1u)));
    let clip = at / bar.window.xy * 2.0 - 1.0;
    return Corner(vec4<f32>(clip.x, -clip.y, 0.0, 1.0), at);
}

// Pixels from the edge of a box round its middle, less than nothing inside it.
fn past(from: vec2<f32>, half: vec2<f32>, round: f32) -> f32 {
    let radius = min(round, min(half.x, half.y));
    let corner = abs(from) - (half - radius);
    return length(max(corner, vec2<f32>(0.0))) + min(max(corner.x, corner.y), 0.0) - radius;
}

fn look(x: f32, y: f32) -> vec3<f32> {
    return textureSampleLevel(behind, smoothing, vec2<f32>(x, y), 0.0).rgb;
}

// The background at a place of the window. Behind a page it has half a pixel a point: this is as
// smooth between them as four looks make it, where one leaves a staircase along every edge.
fn seen(place: vec2<f32>) -> vec3<f32> {
    let size = vec2<f32>(textureDimensions(behind));
    let at = place / bar.window.xy * size - 0.5;
    let base = floor(at);
    let f = at - base;
    let g = 1.0 - f;
    let before = g * g * g / 6.0;
    let after = f * f * f / 6.0;
    let near = before + (4.0 + f * f * (3.0 * f - 6.0)) / 6.0;
    let far = 1.0 - near;
    let first = (base + 0.5 - before / near) / size;
    let last = (base + 1.5 + after / far) / size;
    return near.y * (near.x * look(first.x, first.y) + far.x * look(last.x, first.y))
        + far.y * (near.x * look(first.x, last.y) + far.x * look(last.x, last.y));
}

// How near `x` is to nothing, over a stretch of `wide`.
fn about(x: f32, wide: f32) -> f32 {
    return exp2(-(x * x) / (wide * wide));
}

@fragment
fn quad_fragment(in: Corner) -> @location(0) vec4<f32> {
    let half = bar.rect.zw * 0.5;
    let middle = bar.rect.xy + half;
    let from = in.at - middle;
    let point = bar.window.z;
    let edge = past(from, half, bar.face.x);
    let within = clamp(0.5 - edge, 0.0, 1.0);

    // The shadow falls outside the glass only, as a pane's does.
    var shadow = 0.0;
    if within < 1.0 {
        let below = max(past(from - vec2<f32>(0.0, 5.0 * point), half, bar.face.x) / point + 2.0, 0.0);
        let close = max(edge / point, 0.0);
        shadow = 0.28 * (0.55 * exp2(-0.00890552 * below * below) + 0.45 * exp2(-0.24044917 * close * close)) * (1.0 - within);
    }
    var kept = 1.0;
    if bar.window.w > 0.0 {
        let cut = (bar.clip.zw - bar.clip.xy) * 0.5;
        kept = clamp(0.5 - past(in.at - bar.clip.xy - cut, cut, bar.window.w), 0.0, 1.0);
    }
    if within <= 0.0 {
        return vec4<f32>(0.0, 0.0, 0.0, shadow) * kept;
    }

    // The way out of the glass from here, and how deep in it this is, in points.
    let corner = abs(from) - (half - min(bar.face.x, min(half.x, half.y)));
    let bent = max(corner, vec2<f32>(0.0));
    let straight = select(vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), corner.x > corner.y);
    let way = select(straight, bent / max(length(bent), 0.00001), length(bent) > 0.0) * sign(from);
    let deep = max(-edge, 0.0) / point;
    let place = from / half;

    // Lighter toward the top, which the light falls on.
    let haze = 0.12 + 0.14 * smoothstep(0.5, -1.0, place.y);
    // A line of light just inside the rim that faces the light and one where it leaves again, each
    // brightest at a place of its own, and what gathers in the glass along them. In between the
    // rim is hardly seen: a line as bright all the way round would be a frame of silver.
    let toward = max(dot(way, LIGHT), 0.0);
    let away = max(-dot(way, LIGHT), 0.0);
    let gleam = toward * toward * (0.38 + 0.62 * about(place.x + 0.55, 0.6));
    let leaving = away * away * (0.34 + 0.66 * about(place.x - 0.6, 0.55));
    let line = about(deep - 0.75, 0.6) * (0.07 + 0.62 * gleam + 0.40 * leaving);
    let light = line + about(deep, 5.0) * (0.07 * gleam + 0.12 * leaving);

    var color = vec3<f32>(0.0);
    var hides = 1.0;
    if bar.face.y > 0.0 {
        // How light turns in a rounded edge of glass: hard at the rim, and soon hardly at all.
        let u = 1.0 - clamp(deep / BEVEL, 0.0, 1.0);
        let turn = way * u * u * (0.3 + 0.82 * u * u * u * u * u * u) * THICK * point;
        let seat = middle + vec2<f32>(from.x, from.y / (1.0 + TALLER * (1.0 - place.y * place.y)));
        color = seen(seat - turn);
        if u > 0.0 {
            color = vec3<f32>(seen(seat - turn * (1.0 - PARTED)).r, color.g, seen(seat - turn * (1.0 + PARTED)).b);
        }
        // What is light behind it keeps its own colour.
        let lit = smoothstep(0.08, 0.42, dot(color, vec3<f32>(0.2126, 0.7152, 0.0722)));
        color = mix(mix(color, BODY, haze * (1.0 - 0.8 * lit)), vec3<f32>(1.0), light);
    } else {
        color = mix(BODY * haze * 0.5, vec3<f32>(1.0), light);
        hides = 1.0 - (1.0 - haze * 0.5) * (1.0 - light);
    }
    if bar.face.z > 0.0 {
        color = select(pow((color + 0.055) / 1.055, vec3<f32>(2.4)), color / 12.92, color <= vec3<f32>(0.04045));
    }
    return vec4<f32>(color * within, hides * within + shadow * (1.0 - within)) * kept;
}
