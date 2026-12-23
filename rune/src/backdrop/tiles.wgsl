// Home's tile under the pointer: the light of its cover comes out into it, behind ribbed glass (tiles.rs).
//
// rect: left, top, width and height in window pixels.
// window: its size in pixels, the corner radius in pixels, and 1 where the frame blends in linear light.
// clip: left, top, right and bottom of what may be drawn, in window pixels.
// lamp: where the pointer's is in window pixels, how brightly it is lit, and how far the light has come out, 0 to 1.
// ribs: the width of one, how strongly the light shows at the most, and the pixels in a point.
struct Tile {
    rect: vec4<f32>,
    window: vec4<f32>,
    clip: vec4<f32>,
    lamp: vec4<f32>,
    ribs: vec4<f32>,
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

@fragment
fn quad_fragment(in: Corner) -> @location(0) vec4<f32> {
    let from = in.at - tile.rect.xy;
    // The cover is as wide as the tile is high, and the light comes from its edge.
    let side = tile.rect.w;
    let rib = tile.ribs.x;
    let across = fract((from.x - side) / rib) - 0.5;
    let bent = from.x - across * 2.0 * (1.0 + 1.4 * across * across) * rib * 0.6;
    let far = clamp((bent - side) / max(tile.rect.z - side, 1.0), 0.0, 1.0);
    let front = tile.lamp.w * 1.35 - 0.1;
    // Whole behind the cover's edge, and running out towards the tile's other end.
    let shows = (1.0 - smoothstep(front - 0.35, front, far)) * mix(1.0, 0.36, smoothstep(0.0, 1.0, far));
    // The cover once more, turned round at that edge as in a mirror.
    let seen = textureSampleLevel(soft, smoothing, vec2<f32>(1.0 - far * 0.9, 0.12 + 0.76 * from.y / side), 0.0).rgb;
    let groove = 1.0 - smoothstep(0.0, max(0.06, 2.0 / rib), 0.5 - abs(across));
    let sheen = 0.1 * glint(across + 0.22, 0.13) + 0.1 * glint(across + 0.34, 0.03) + 0.06 * glint(across - 0.44, max(0.025, 1.0 / rib));
    var color = sqrt(seen * seen * (1.0 - 0.06 * groove) + 0.2 * sheen * (0.3 + 0.65 * luma(seen)));
    // The lamp, thin on each rib on the side it is on. The brighter the ground, the less of it: a name is read there.
    let to = (in.at - tile.lamp.xy) / tile.ribs.z;
    let near = tile.lamp.z * glint(to.x, 58.0) * glint(to.y, 46.0);
    let hue = seen / max(max(seen.r, max(seen.g, seen.b)), 0.1);
    let line = glint(across - clamp(-to.x / 150.0, -0.34, 0.34), 0.11);
    let ground = min(luma(seen) * tile.ribs.y / 0.3, 1.0);
    color += hue * near * mix(0.1 + 0.55 * line, 0.24 * (line - 0.195), ground);

    let half = tile.rect.zw * 0.5;
    let radius = min(tile.window.z, min(half.x, half.y));
    let corner = abs(from - half) - (half - radius);
    let past = length(max(corner, vec2<f32>(0.0))) + min(max(corner.x, corner.y), 0.0) - radius;
    let grain = fract(52.9829189 * fract(dot(floor(in.position.xy), vec2<f32>(0.06711056, 0.00583715)))) - 0.5;
    color = clamp(color + grain / 255.0, vec3<f32>(0.0), vec3<f32>(1.0));
    if tile.window.w > 0.5 {
        color = select(pow((color + 0.055) / 1.055, vec3<f32>(2.4)), color / 12.92, color <= vec3<f32>(0.04045));
    }
    return vec4<f32>(color, 1.0) * (shows * tile.ribs.y * clamp(0.5 - past, 0.0, 1.0));
}
