// A small face of liquid metal: the coin with Play on it, a slider's knob. The same metal as
// `rune-fx`'s, after `liquid_metal` in its fill.wgsl (MIT License, Copyright (c) 2026 Anomaly):
// a photo studio reflected in a polished, domed face whose ripples flow. The studio ends at a
// horizon as sharp as a knife, and on a coin fifty pixels wide that came out as a staircase. The
// ripples are smooth and dear, the studio is sharp and cheap: here a pixel works out its ripples
// once, and looks into the studio four times.
//
// rect: left, top, width and height in window pixels.
// window: its size in pixels, the pixels in a point, and the corner radius of `clip` in pixels.
// clip: left, top, right and bottom of what may be drawn, in window pixels.
// tint: what the metal reflects, as light, and how far its surface ripples.
// light: the studio's, and its contrast.
// face: the corner radius in pixels, the width of the rolled rim in points, how domed the face
//       is, and how much of a thin film's colours lies on it.
// flow: the size of a ripple in points, how far they have flowed, and the studio's tilt (cosine
//       and sine).
// frame: 1 where it blends in linear light.
struct Coin {
    rect: vec4<f32>,
    window: vec4<f32>,
    clip: vec4<f32>,
    tint: vec4<f32>,
    light: vec4<f32>,
    face: vec4<f32>,
    flow: vec4<f32>,
    frame: vec4<f32>,
}

@group(0) @binding(0) var<uniform> coin: Coin;
@group(1) @binding(0) var nothing: texture_2d<f32>;
@group(1) @binding(1) var smoothing: sampler;

struct Corner {
    @builtin(position) position: vec4<f32>,
    // In window pixels.
    @location(0) at: vec2<f32>,
}

@vertex
fn quad_vertex(@builtin(vertex_index) id: u32) -> Corner {
    let from = max(coin.rect.xy - 1.0, coin.clip.xy);
    let to = max(min(coin.rect.xy + coin.rect.zw + 1.0, coin.clip.zw), from);
    let at = mix(from, to, vec2<f32>(f32(id & 1u), f32(id >> 1u)));
    let clip = at / coin.window.xy * 2.0 - 1.0;
    return Corner(vec4<f32>(clip.x, -clip.y, 0.0, 1.0), at);
}

// Pixels from the edge of a box round its middle, less than nothing inside it.
fn past(from: vec2<f32>, half: vec2<f32>, round: f32) -> f32 {
    let radius = min(round, min(half.x, half.y));
    let corner = abs(from) - (half - radius);
    return length(max(corner, vec2<f32>(0.0))) + min(max(corner.x, corner.y), 0.0) - radius;
}

// The arrangement `rune-fx` gives every coin, hashed: the two that bend the ripples, the broad
// ones and the fine.
const SEEDS = vec4<u32>(460041413u, 1237737413u, 678955108u, 3660695293u);

fn pcg(v: u32) -> u32 {
    let s = v * 747796405u + 2891336453u;
    let w = ((s >> ((s >> 28u) + 4u)) ^ s) * 277803737u;
    return (w >> 22u) ^ w;
}

fn lean(cell: vec2<i32>, seed: u32) -> vec2<f32> {
    let turn = f32(pcg(bitcast<u32>(cell.x) ^ pcg(bitcast<u32>(cell.y) ^ seed)) >> 8u) * (6.28318531 / 16777216.0);
    return vec2<f32>(cos(turn), sin(turn));
}

// Gradient noise, about -1 to 1, and how it rises across and down.
fn swell(p: vec2<f32>, seed: u32) -> vec3<f32> {
    let cell = floor(p);
    let f = p - cell;
    let i = vec2<i32>(cell);
    let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let rise = 30.0 * f * f * (f * (f - 2.0) + 1.0);
    let ga = lean(i, seed);
    let gb = lean(i + vec2<i32>(1, 0), seed);
    let gc = lean(i + vec2<i32>(0, 1), seed);
    let gd = lean(i + vec2<i32>(1, 1), seed);
    let a = dot(ga, f);
    let b = dot(gb, f - vec2<f32>(1.0, 0.0)) - a;
    let c = dot(gc, f - vec2<f32>(0.0, 1.0)) - a;
    let d = dot(gd, f - vec2<f32>(1.0, 1.0)) - a - b - c;
    let slope = ga + u.x * (gb - ga) + u.y * (gc - ga) + u.x * u.y * (ga - gb - gc + gd) + rise * (vec2<f32>(b, c) + d * u.yx);
    return vec3<f32>(a + u.x * b + u.y * c + u.x * u.y * d, slope) * 1.41421;
}

fn bump(x: f32, w: f32) -> f32 {
    return exp(-(x * x) / (w * w));
}

// The studio by the direction it is seen in (down is +y, the viewer +z): a sky brightest just over
// the horizon, a soft box overhead, a tall strip of light to the right and a dim one to the left,
// over a floor that is nearly black under the horizon and lightens toward the viewer.
fn studio(r: vec3<f32>, contrast: f32) -> vec3<f32> {
    let up = -r.y;
    let e = up + 0.1;
    let over = max(e, 0.0);
    let sky = 0.2 + 0.6 * exp(-over * 3.2) + 0.45 * exp(-over * 24.0);
    let key = smoothstep(0.80, 0.95, dot(r, vec3<f32>(-0.29816, -0.81496, 0.49693))) * 2.4;
    let strip = bump(r.x - 0.6, 0.075) * smoothstep(-0.05, 0.2, e) * (1.0 - smoothstep(0.55, 0.9, up)) * 1.7;
    let left = bump(r.x + 0.72, 0.045) * smoothstep(0.0, 0.25, e) * (1.0 - smoothstep(0.4, 0.8, up)) * 0.55;
    let near = smoothstep(0.05, 1.0, -e);
    let pool = 0.16 * bump(r.x + 0.25, 0.35) * smoothstep(0.25, 0.9, -e);
    let ground = (0.014 + 0.3 * near * near + pool + 0.05 * bump(e + 0.06, 0.04)) / (contrast * contrast);
    let above = sky * mix(1.0, 0.82, clamp(contrast - 1.0, 0.0, 1.0)) + (key + strip + left) * contrast;
    return mix(ground * vec3<f32>(1.04, 1.0, 0.95), above * vec3<f32>(0.97, 0.99, 1.03), smoothstep(-0.014, 0.014, e));
}

// What a face that leans by `tilt` shows of it. The lights roll off instead of being cut.
fn shown(tilt: vec2<f32>, reflects: vec3<f32>) -> vec3<f32> {
    let n = normalize(vec3<f32>(tilt, 1.0));
    let r = 2.0 * n.z * n.xy;
    let turned = vec2<f32>(coin.flow.z * r.x - coin.flow.w * r.y, coin.flow.w * r.x + coin.flow.z * r.y);
    let c = studio(vec3<f32>(turned, 2.0 * n.z * n.z - 1.0), coin.light.a) * reflects;
    return select(c, 0.78 + 0.22 * (1.0 - exp((0.78 - c) / 0.22)), c > vec3<f32>(0.78));
}

@fragment
fn quad_fragment(in: Corner) -> @location(0) vec4<f32> {
    let half = coin.rect.zw * 0.5;
    let from = in.at - coin.rect.xy - half;
    let edge = past(from, half, coin.face.x);
    let point = coin.window.z;

    // How the face leans: over its rim, over its dome, and in the ripples, which calm toward the rim.
    let rim = clamp(1.0 + edge / (point * max(coin.face.y, 0.5)), 0.0, 0.92);
    let corner = abs(from) - (half - min(coin.face.x, min(half.x, half.y)));
    let bent = max(corner, vec2<f32>(0.0));
    let straight = select(vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), corner.x > corner.y);
    let way = select(straight, bent / max(length(bent), 0.00001), length(bent) > 0.0) * sign(from);
    var tilt = way * rim / sqrt(1.0 - rim * rim) + from / half * vec2<f32>(0.44, 0.8) * coin.face.z;
    let u = from / (point * coin.flow.x);
    let t = coin.flow.y;
    let warp = vec2<f32>(swell(u * 0.6 + vec2<f32>(t * 0.05, 1.7), SEEDS.x).x, swell(u * 0.6 + vec2<f32>(4.3, -t * 0.06), SEEDS.y).x);
    let p = u + warp * 0.9;
    let broad = swell(p + vec2<f32>(0.0, t * 0.11), SEEDS.z);
    let fine = swell(vec2<f32>(0.8 * p.x - 0.6 * p.y, 0.6 * p.x + 0.8 * p.y) * 2.03 - vec2<f32>(t * 0.07, 0.0), SEEDS.w);
    let slope = broad.yz + 1.015 * vec2<f32>(0.8 * fine.y + 0.6 * fine.z, 0.8 * fine.z - 0.6 * fine.y);
    let ripples = coin.tint.a * 0.42 * (1.0 - 0.6 * rim * rim);
    tilt -= slope * ripples;

    // The metal's own colour face on, nearly white along the rim, with a film's where it bends most.
    let facing = 1.0 / sqrt(dot(tilt, tilt) + 1.0);
    let away = 1.0 - facing;
    let away2 = away * away;
    var reflects = coin.tint.rgb + (1.0 - coin.tint.rgb) * (away2 * away2 * away);
    let film = coin.face.w * clamp(smoothstep(0.04, 0.45, away) + length(slope) * ripples * 0.8, 0.0, 1.0);
    let phase = 1.6 * away + 0.35 * (broad.x + 0.5 * fine.x);
    reflects *= mix(vec3<f32>(1.0), 1.0 + 0.45 * cos(6.28318531 * (phase + vec3<f32>(0.0, 0.33, 0.67))), film) * coin.light.rgb;

    // How the lean changes from this pixel to the next. Direct3D's plain `dpdx` is one value for
    // four pixels, and a knob of twenty-four points came out little smoother than with one look.
    let right = dpdxFine(tilt);
    let down = dpdyFine(tilt);
    // Light is averaged as the square of what is shown, which is near enough.
    var color = sqrt(shown(tilt - 0.125 * right - 0.375 * down, reflects));
    color += sqrt(shown(tilt + 0.375 * right - 0.125 * down, reflects));
    color += sqrt(shown(tilt + 0.125 * right + 0.375 * down, reflects));
    color += sqrt(shown(tilt - 0.375 * right + 0.125 * down, reflects));
    color = color * color * 0.0625;
    if coin.frame.x < 0.5 {
        color = select(1.055 * pow(color, vec3<f32>(1.0 / 2.4)) - 0.055, color * 12.92, color <= vec3<f32>(0.0031308));
    }
    var kept = clamp(0.5 - edge, 0.0, 1.0);
    if coin.window.w > 0.0 {
        let cut = (coin.clip.zw - coin.clip.xy) * 0.5;
        kept *= clamp(0.5 - past(in.at - coin.clip.xy - cut, cut, coin.window.w), 0.0, 1.0);
    }
    return vec4<f32>(color, 1.0) * kept;
}
