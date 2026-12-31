// What the pointer is on is lit behind ribbed glass (tiles.rs).
//
// rect: left, top, width and height in window pixels. Of a cover whose light falls round it, as far as that reaches.
// window: its size in pixels, the corner radius in pixels, and 1 where the frame blends in linear light.
// clip: left, top, right and bottom of what may be drawn, in window pixels.
// lamp: where the pointer's is in window pixels, how brightly it is lit, and how far the light has come out, 0 to 1.
// ribs: the width of one, how strongly the light shows at the most, the pixels in a point, and how it is lit: 0 along it,
//       1 round a cover, 2 all over.
// runs: along it: where in it the light begins, how far it reaches and over what length it comes up there, in pixels, and
//       how much of it is left at its end. Round a cover: that one's middle, half its side and its corner radius, in pixels.
// part: along it, the part of the soft picture's height that is seen, from and to. Round a cover, how far down and to the
//       sides of that the light may reach, in pixels.
struct Tile {
    rect: vec4<f32>,
    window: vec4<f32>,
    clip: vec4<f32>,
    lamp: vec4<f32>,
    ribs: vec4<f32>,
    runs: vec4<f32>,
    part: vec4<f32>,
}

@group(0) @binding(0) var<uniform> tile: Tile;
@group(1) @binding(0) var soft: texture_2d<f32>;
@group(1) @binding(1) var smoothing: sampler;

struct Corner {
    @builtin(position) position: vec4<f32>,
    // In window pixels.
    @location(0) at: vec2<f32>,
}

@vertex
fn quad_vertex(@builtin(vertex_index) id: u32) -> Corner {
    let from = max(tile.rect.xy, tile.clip.xy);
    let to = max(min(tile.rect.xy + tile.rect.zw, tile.clip.zw), from);
    let at = mix(from, to, vec2<f32>(f32(id & 1u), f32(id >> 1u)));
    let clip = at / tile.window.xy * 2.0 - 1.0;
    return Corner(vec4<f32>(clip.x, -clip.y, 0.0, 1.0), at);
}

fn glint(away: f32, wide: f32) -> f32 {
    return exp(-away * away / (wide * wide));
}

fn luma(color: vec3<f32>) -> f32 {
    return dot(color, vec3<f32>(0.2126, 0.7152, 0.0722));
}

// How far a rib carries what is seen `across` it to the side, in ribs.
fn bend(across: f32) -> f32 {
    return across * 2.0 * (1.0 + 1.4 * across * across) * 0.6;
}

// What is `seen` behind a rib with the groove beside it and the sheen on it.
fn ribbed(seen: vec3<f32>, across: f32) -> vec3<f32> {
    let rib = tile.ribs.x;
    let groove = 1.0 - smoothstep(0.0, max(0.06, 2.0 / rib), 0.5 - abs(across));
    let sheen = 0.1 * glint(across + 0.22, 0.13) + 0.1 * glint(across + 0.34, 0.03) + 0.06 * glint(across - 0.44, max(0.025, 1.0 / rib));
    return sqrt(seen * seen * (1.0 - 0.06 * groove) + 0.2 * sheen * (0.3 + 0.65 * luma(seen)));
}

// The lamp, thin on each rib on the side it is on. The brighter the ground, the less of it: a name is read there.
fn lamplight(at: vec2<f32>, seen: vec3<f32>, across: f32) -> vec3<f32> {
    let to = (at - tile.lamp.xy) / tile.ribs.z;
    let near = tile.lamp.z * glint(to.x, 58.0) * glint(to.y, 46.0);
    let hue = seen / max(max(seen.r, max(seen.g, seen.b)), 0.1);
    let line = glint(across - clamp(-to.x / 150.0, -0.34, 0.34), 0.11);
    let ground = min(luma(seen) * tile.ribs.y / 0.3, 1.0);
    return hue * near * mix(0.1 + 0.55 * line, 0.24 * (line - 0.195), ground);
}

// The light comes out from behind what stands at its beginning and runs along it.
fn along(from: vec2<f32>, at: vec2<f32>) -> vec4<f32> {
    let rib = tile.ribs.x;
    let across = fract((from.x - tile.runs.x) / rib) - 0.5;
    let far = clamp((from.x - bend(across) * rib - tile.runs.x) / max(tile.runs.y, 1.0), 0.0, 1.0);
    let front = tile.lamp.w * 1.35 - 0.1;
    var shows = (1.0 - smoothstep(front - 0.35, front, far)) * mix(1.0, tile.runs.w, smoothstep(0.0, 1.0, far));
    if tile.runs.z > 0.0 {
        shows *= smoothstep(0.0, tile.runs.z, from.x - tile.runs.x);
    }
    // The picture once more, turned round at that edge as in a mirror.
    let seen = textureSampleLevel(soft, smoothing, vec2<f32>(1.0 - far * 0.9, mix(tile.part.x, tile.part.y, from.y / tile.rect.w)), 0.0).rgb;
    return vec4<f32>(ribbed(seen, across) + lamplight(at, seen, across), shows * tile.ribs.y);
}

// The light falls out from behind a cover to all sides, and furthest down.
fn round_it(from: vec2<f32>, at: vec2<f32>) -> vec4<f32> {
    let rib = tile.ribs.x;
    let unit = tile.ribs.z;
    let side = tile.runs.z;
    let to = from - tile.runs.xy;
    let across = fract((to.x + side) / rib) - 0.5;
    let bent = vec2<f32>(to.x - bend(across) * rib * 0.55, to.y);
    // The nearest place on the cover, and how far it is from there.
    let core = vec2<f32>(side - tile.runs.w);
    let inner = clamp(bent, -core, core);
    let edge = inner + (bent - inner) * min(1.0, tile.runs.w / max(length(bent - inner), 0.001));
    let away = (bent - edge) / unit;
    let down = smoothstep(-side * 0.2, side, bent.y);
    var seen = textureSampleLevel(soft, smoothing, 0.5 + (edge * 0.8 - away * unit * 0.6) / (2.0 * side), 0.0).rgb;
    seen *= min(1.0, tile.ribs.y / max(luma(seen), 0.01));
    // It gives way in the room there is: to the next cover, and to the end of the words.
    let run = vec2<f32>(mix(9.0, 17.0, down), select(7.0, 27.0, away.y > 0.0)) * mix(0.4, 1.0, tile.lamp.w);
    let gone = smoothstep(tile.part.x, tile.part.x - 12.0 * unit, abs(to.x)) * smoothstep(tile.part.y, tile.part.y - 14.0 * unit, to.y);
    let near = tile.lamp.z * glint(length(at - tile.lamp.xy) / unit, 90.0);
    let shows = tile.lamp.w * exp(-dot(away / run, away / run)) * mix(0.5, 0.95, down) * gone * (0.74 + 0.5 * near);
    return vec4<f32>(ribbed(seen, across) + 0.6 * lamplight(at, seen, across), min(shows, 0.9));
}

// The whole of it goes behind ribs, and what is seen through them moves out of the hand's way.
fn over_all(from: vec2<f32>, at: vec2<f32>) -> vec4<f32> {
    let rib = tile.ribs.x;
    let across = fract(from.x / rib) - 0.5;
    let slip = clamp((tile.lamp.xy - tile.rect.xy) / tile.rect.zw - 0.5, vec2<f32>(-0.5), vec2<f32>(0.5)) * vec2<f32>(0.34, 0.2) * tile.lamp.w;
    let seen = textureSampleLevel(soft, smoothing, vec2<f32>(from.x - tile.lamp.w * bend(across) * rib * 1.6, from.y) / tile.rect.zw - slip, 0.0).rgb;
    return vec4<f32>(ribbed(seen * 0.94, across) + lamplight(at, seen, across) * 0.55, tile.lamp.w);
}

@fragment
fn quad_fragment(in: Corner) -> @location(0) vec4<f32> {
    let from = in.at - tile.rect.xy;
    var lit: vec4<f32>;
    if tile.ribs.w < 0.5 {
        lit = along(from, in.at);
    } else if tile.ribs.w < 1.5 {
        lit = round_it(from, in.at);
    } else {
        lit = over_all(from, in.at);
    }
    let half = tile.rect.zw * 0.5;
    let radius = min(tile.window.z, min(half.x, half.y));
    let corner = abs(from - half) - (half - radius);
    let past = length(max(corner, vec2<f32>(0.0))) + min(max(corner.x, corner.y), 0.0) - radius;
    let grain = fract(52.9829189 * fract(dot(floor(in.position.xy), vec2<f32>(0.06711056, 0.00583715)))) - 0.5;
    var color = clamp(lit.rgb + grain / 255.0, vec3<f32>(0.0), vec3<f32>(1.0));
    if tile.window.w > 0.5 {
        color = select(pow((color + 0.055) / 1.055, vec3<f32>(2.4)), color / 12.92, color <= vec3<f32>(0.04045));
    }
    return vec4<f32>(color, 1.0) * (lit.a * clamp(0.5 - past, 0.0, 1.0));
}
