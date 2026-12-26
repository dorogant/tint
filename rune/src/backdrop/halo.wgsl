// The light round the playing disc on Now Playing: the cover's three colours travelling round its rim with a bloom
// outside it. The same light as `rune-fx`'s aura, after glow.wgsl there (MIT License,
// Copyright (c) 2026 Anomaly). That one covers the square round the disc and asks at every pixel of it which part of
// the rim is nearest, and what colour that has. Here the light is a ring of corners that know, and a pixel only asks
// how far it is from the rim.
//
// rect: left, top, width and height of the disc in window pixels.
// window: its size in pixels, the pixels in a point, and 1 where the frame blends in linear light.
// light: how strong it is, the bloom's radius in points, how many times the colours have been round, and how far a
//        grain of noise moves a channel, which hides the steps eight bits leave in the bloom.
// clip: left, top, right and bottom of what may be drawn, in window pixels.
// one, two, three: the colours, as light. And after the first the corner radius of `clip` in pixels, after the last how
//        wide the disc is seen, as a share of its height.
// side: towards where from the middle the light gathers, and how much of it does, 0 to 1.
struct Halo {
    rect: vec4<f32>,
    window: vec4<f32>,
    light: vec4<f32>,
    clip: vec4<f32>,
    one: vec4<f32>,
    two: vec4<f32>,
    three: vec4<f32>,
    side: vec4<f32>,
}

@group(0) @binding(0) var<uniform> halo: Halo;
@group(1) @binding(0) var nothing: texture_2d<f32>;
@group(1) @binding(1) var smoothing: sampler;

struct Corner {
    @builtin(position) position: vec4<f32>,
    // Points from the disc's middle.
    @location(0) from: vec2<f32>,
    // The rim's colour in that direction, and how much light comes from there.
    @location(1) light: vec4<f32>,
}

const TAU: f32 = 6.28318531;
// `PARTS` in halo.rs.
const PARTS: u32 = 192u;
// The hairline on the rim is as wide as this in points, though never less than a pixel, and lies this far inside it.
const HAIR: f32 = 0.6;
// So many of its widths further in, and so many of the bloom's radii further out, the light comes to less than half a
// step of 255.
const INSIDE: f32 = 2.9;
const OUTSIDE: f32 = 3.3;

fn pcg(v: u32) -> u32 {
    let s = v * 747796405u + 2891336453u;
    let w = ((s >> ((s >> 28u) + 4u)) ^ s) * 277803737u;
    return (w >> 22u) ^ w;
}

fn lean(cell: vec2<i32>) -> vec2<f32> {
    let turn = f32(pcg(bitcast<u32>(cell.x) ^ pcg(bitcast<u32>(cell.y) ^ pcg(1u))) >> 8u) * (TAU / 16777216.0);
    return vec2<f32>(cos(turn), sin(turn));
}

// Gradient noise, about -1 to 1, that begins again after six cells across: once round the rim.
fn swell(p: vec2<f32>) -> f32 {
    let i = vec2<i32>(floor(p));
    let f = p - floor(p);
    let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let left = i.x % 6;
    let right = (left + 1) % 6;
    let a = dot(lean(vec2<i32>(left, i.y)), f);
    let b = dot(lean(vec2<i32>(right, i.y)), f - vec2<f32>(1.0, 0.0));
    let c = dot(lean(vec2<i32>(left, i.y + 1)), f - vec2<f32>(0.0, 1.0));
    let d = dot(lean(vec2<i32>(right, i.y + 1)), f - vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y) * 1.41421;
}

// The three colours, each fading into the next round a loop from 0 to 1.
fn along(round: f32) -> vec3<f32> {
    let at = fract(round) * 3.0;
    let one = 1.0 - smoothstep(0.0, 1.0, min(at, 3.0 - at));
    let two = 1.0 - smoothstep(0.0, 1.0, abs(at - 1.0));
    let three = 1.0 - smoothstep(0.0, 1.0, abs(at - 2.0));
    return (halo.one.rgb * one + halo.two.rgb * two + halo.three.rgb * three) / max(one + two + three, 0.0001);
}

fn shown(light: vec3<f32>) -> vec3<f32> {
    let high = 1.055 * pow(max(light, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(high, light * 12.92, light <= vec3<f32>(0.0031308));
}

fn decoded(shown: vec3<f32>) -> vec3<f32> {
    let high = pow((max(shown, vec3<f32>(0.0)) + 0.055) / 1.055, vec3<f32>(2.4));
    return select(high, shown / 12.92, shown <= vec3<f32>(0.04045));
}

fn half() -> f32 {
    return halo.rect.z * 0.5 / halo.window.z;
}

// Two corners for each part of the ring, one inside the rim and one past the light. The last two are the first.
@vertex
fn quad_vertex(@builtin(vertex_index) id: u32) -> Corner {
    let round = f32((id >> 1u) % PARTS) / f32(PARTS);
    let pixel = 1.0 / halo.window.z;
    let past = halo.light.y * OUTSIDE;
    let under = HAIR + max(HAIR, pixel) * INSIDE;
    // The straight sides between the outer corners would cut into the light.
    let outer = (half() + past) / cos(TAU * 0.5 / f32(PARTS));
    let far = select(max(half() - under, 0.0), outer, (id & 1u) == 1u);
    let from = vec2<f32>(cos(round * TAU), sin(round * TAU)) * far;
    let at = halo.rect.xy + halo.rect.zw * 0.5 + from * vec2<f32>(halo.three.w, 1.0) * halo.window.z;
    let clip = at / halo.window.xy * 2.0 - 1.0;
    // How strong it is differs a little along the rim, and never falls below seven tenths.
    let gathered = halo.side.z * smoothstep(0.55, 1.0, dot(vec2<f32>(cos(round * TAU), sin(round * TAU)), halo.side.xy));
    let strong = (0.85 + 0.15 * swell(vec2<f32>(round * 6.0, halo.light.z * 1.7 + 3.0))) * (1.0 + 1.1 * gathered);
    return Corner(vec4<f32>(clip.x, -clip.y, 0.0, 1.0), from, vec4<f32>(along(round - halo.light.z), strong * halo.light.x * 1.1));
}

// Pixels from the edge of a box round its middle, less than nothing inside it.
fn beyond(from: vec2<f32>, half: vec2<f32>, round: f32) -> f32 {
    let corner = abs(from) - (half - min(round, min(half.x, half.y)));
    return length(max(corner, vec2<f32>(0.0))) + min(max(corner.x, corner.y), 0.0) - min(round, min(half.x, half.y));
}

// How much of the pixel that lies there from the disc's middle may be drawn.
fn kept(from: vec2<f32>) -> f32 {
    let at = halo.rect.xy + halo.rect.zw * 0.5 + from * vec2<f32>(halo.three.w, 1.0) * halo.window.z;
    let half = (halo.clip.zw - halo.clip.xy) * 0.5;
    return clamp(0.5 - beyond(at - halo.clip.xy - half, half, halo.one.w), 0.0, 1.0);
}

@fragment
fn quad_fragment(in: Corner) -> @location(0) vec4<f32> {
    return light(in) * kept(in.from);
}

fn light(in: Corner) -> vec4<f32> {
    let pixel = 1.0 / halo.window.z;
    let past = length(in.from) - half();
    let out = max(past, 0.0) / halo.light.y;
    // A tight light on the rim that carries most of it, and a wide one.
    let bloom = (0.65 * exp(-out * out / 0.1225) + 0.35 * exp(-out * out / 1.44)) * (1.0 - smoothstep(2.25, 4.5, out));
    let lit = 1.0 - exp(-bloom * smoothstep(-pixel, pixel, past) * in.light.a);
    let across = (past + HAIR) / max(HAIR, pixel);
    let hair = 0.54 * halo.light.x * exp(-across * across);
    let shines = in.light.rgb * lit + mix(in.light.rgb, vec3<f32>(1.0), 0.6) * hair;
    let covers = lit * 0.15;

    let noise = fract(52.9829189 * fract(dot(floor(in.position.xy), vec2<f32>(0.06711056, 0.00583715)))) - 0.5;
    if halo.window.w > 0.5 {
        let seen = shown(shines);
        let grain = noise * halo.light.w * smoothstep(0.0, 0.012, max(seen.r, max(seen.g, seen.b)));
        return vec4<f32>(decoded(max(seen + grain, vec3<f32>(0.0))), covers);
    }
    // The part that covers what is there is a colour, and what goes beyond that is light on top of it.
    let cover = min(shines, vec3<f32>(covers));
    let seen = shown(cover / max(covers, 0.000001)) * covers + shown(shines - cover);
    let grain = noise * halo.light.w * smoothstep(0.0, 0.012, max(seen.r, max(seen.g, seen.b)));
    return vec4<f32>(max(seen + grain, vec3<f32>(0.0)), covers);
}
