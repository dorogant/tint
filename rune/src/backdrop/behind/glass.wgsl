// The light behind the heading of a list's page: a small soft picture under ribbed glass, strongest at the top and
// gone at the bottom. What the pointer does to it is in the shader of the version that was chosen, which comes
// after this and has the `quad_fragment`.
//
// rect: left, top, width and height in window pixels.
// window: its size in pixels, the pixels in a point of the smallest interface, the corner radius of `clip` in pixels.
// clip: left, top, right and bottom of what may be drawn, in window pixels.
// look: how much of the picture's width and height shows, how strongly, and 1 when the frame
//       blends in linear light.
// ribs: the width of one and how far it bends what is behind it, in pixels, how far a grain of
//       noise moves a channel, which hides the steps eight bits leave in the light, and how
//       bright the lamp may make that on the whole.
// lamp: where the pointer is in window pixels, how brightly the lamp it carries is lit, and how bright anything is
//       that the pointer adds, 1 as designed.
// told: the first of the rows of its texture that say something, how many there are, how far the version has come in,
//       0 to 1, and 1 where `clear` is in the glass's tones already.
// cover: the middle of the page's cover and how far its edges are from that, in points from the band's upper left corner.
// own: four numbers of the version's own.
struct Band {
    rect: vec4<f32>,
    window: vec4<f32>,
    clip: vec4<f32>,
    look: vec4<f32>,
    ribs: vec4<f32>,
    lamp: vec4<f32>,
    told: vec4<f32>,
    cover: vec4<f32>,
    own: vec4<f32>,
}

@group(0) @binding(0) var<uniform> band: Band;
@group(1) @binding(0) var soft: texture_2d<f32>;
@group(1) @binding(1) var smoothing: sampler;

struct Corner {
    @builtin(position) position: vec4<f32>,
    // In window pixels.
    @location(0) at: vec2<f32>,
}

@vertex
fn quad_vertex(@builtin(vertex_index) id: u32) -> Corner {
    let from = max(band.rect.xy, band.clip.xy);
    let to = max(min(band.rect.xy + band.rect.zw, band.clip.zw), from);
    let at = mix(from, to, vec2<f32>(f32(id & 1u), f32(id >> 1u)));
    let clip = at / band.window.xy * 2.0 - 1.0;
    return Corner(vec4<f32>(clip.x, -clip.y, 0.0, 1.0), at);
}

fn glint(away: f32, wide: f32) -> f32 {
    return exp(-away * away / (wide * wide));
}

fn luma(color: vec3<f32>) -> f32 {
    return dot(color, vec3<f32>(0.2126, 0.7152, 0.0722));
}

// From one side of a rib to the other, -0.5 to 0.5, at a place in the band.
fn across_rib(from: vec2<f32>) -> f32 {
    return fract((from.x - band.rect.z * 0.5) / band.ribs.x) - 0.5;
}

// Each rib is a lens: the strip behind it is seen turned round and squeezed.
fn bent(from: vec2<f32>, across: f32) -> vec2<f32> {
    let side = across * 2.0;
    return vec2<f32>(from.x - side * (1.0 + 0.35 * side * side) * band.ribs.y, from.y);
}

// Where in the picture a place in the band is.
fn place(from: vec2<f32>) -> vec2<f32> {
    return 0.5 + (from / band.rect.zw - 0.5) * band.look.xy;
}

// The soft light there.
fn seen_at(from: vec2<f32>) -> vec3<f32> {
    return textureSampleLevel(soft, smoothing, place(from), 0.0).rgb;
}

// That light on the front of a rib.
fn faced(seen: vec3<f32>, across: f32) -> vec3<f32> {
    let rib = band.ribs.x;
    // The groove between two ribs is dark, its lip and the ribs' lit side bright, over a bright
    // colour more so. Light is worked out as the square of what is shown, which is near enough.
    let groove = 1.0 - smoothstep(0.0, max(0.06, 2.0 / rib), 0.5 - abs(across));
    let sheen = 0.1 * glint(across + 0.22, 0.13) + 0.1 * glint(across + 0.34, 0.03) + 0.06 * glint(across - 0.44, max(0.025, 1.0 / rib));
    let lit = sheen * (0.35 + 0.65 * luma(seen));
    return sqrt(seen * seen * (1.0 - 0.039 * groove) + 0.16 * lit);
}

// What so much light adds to a pixel that shows `seen`. It has the colour of what is there, however dark that is,
// and is as bright on every cover.
fn added(seen: vec3<f32>, light: f32) -> vec3<f32> {
    let hue = seen / max(max(seen.r, max(seen.g, seen.b)), 0.1);
    return mix(hue, vec3<f32>(1.0), 0.15) * light * max(0.6 / band.look.z - luma(seen), 0.0);
}

// How much of the lamp's light comes to a place in the window, which goes `wide` ribs far.
fn near(at: vec2<f32>, wide: f32) -> f32 {
    let to = (at - band.lamp.xy) / band.ribs.x;
    return band.lamp.z * glint(to.x, wide) * glint(to.y, wide * 0.8);
}

// A colour as the frame blends it.
fn taken(color: vec3<f32>) -> vec3<f32> {
    if band.look.w < 0.5 {
        return color;
    }
    return select(pow((color + 0.055) / 1.055, vec3<f32>(2.4)), color / 12.92, color <= vec3<f32>(0.04045));
}

// 1 within the rounded corners of what the band is cut to, with a pixel of soft edge.
fn within(at: vec2<f32>) -> f32 {
    if band.window.w <= 0.0 {
        return 1.0;
    }
    let half = (band.clip.zw - band.clip.xy) * 0.5;
    let radius = min(band.window.w, min(half.x, half.y));
    let corner = abs(at - band.clip.xy - half) - (half - radius);
    let past = length(max(corner, vec2<f32>(0.0))) + min(max(corner.x, corner.y), 0.0) - radius;
    return clamp(0.5 - past, 0.0, 1.0);
}

// The pixel in the window, `more` times as strong as the light is there without the pointer.
fn laid(in: Corner, shown: vec3<f32>, more: f32) -> vec4<f32> {
    let grain = fract(52.9829189 * fract(dot(floor(in.position.xy), vec2<f32>(0.06711056, 0.00583715)))) - 0.5;
    let down = (in.at.y - band.rect.y) / band.rect.w;
    let kept = band.look.z * more * select(0.82 * (1.0 - down) / 0.6, 1.0 - 0.45 * down, down < 0.4) * within(in.at);
    return vec4<f32>(taken(shown + grain * band.ribs.z), 1.0) * clamp(kept, 0.0, 1.0);
}
