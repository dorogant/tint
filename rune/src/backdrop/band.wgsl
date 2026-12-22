// The light behind the heading of a list's page: a small soft picture under ribbed glass,
// strongest at the top and gone at the bottom.
//
// rect: left, top, width and height in window pixels.
// window: its size in pixels, the pixels in a point, the corner radius of `clip` in pixels.
// clip: left, top, right and bottom of what may be drawn, in window pixels.
// look: how much of the picture's width and height shows, how strongly, and 1 when the frame
//       blends in linear light.
// ribs: the width of one and how far it bends what is behind it, in pixels, how far a grain of
//       noise moves a channel, which hides the steps eight bits leave in the light, and how
//       bright the lamp may make that on the whole.
// lamp: where the pointer is in window pixels, and how brightly the lamp it carries is lit.
// wake: the first of the ribs the lamp's wake is on, counted from the one right of the middle, and
//       how many there are.
// cells: how high the wake stands there (wake.rs), rib by rib and from the top down, a cell as high
//       as a rib is wide. A byte each, sixteen to a vector: 128 is flat, and 255 is 1.
struct Band {
    rect: vec4<f32>,
    window: vec4<f32>,
    clip: vec4<f32>,
    look: vec4<f32>,
    ribs: vec4<f32>,
    lamp: vec4<f32>,
    wake: vec4<f32>,
    cells: array<vec4<u32>, 1980>,
}

const ROWS: i32 = 44;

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

// How high the wake stands in one cell of a rib. The glass is a mirror at its upper and lower edge.
fn cell(rib: i32, row: i32) -> f32 {
    let along = rib - i32(band.wake.x);
    if along < 0 || along >= i32(band.wake.y) {
        return 0.0;
    }
    let at = u32(along * ROWS + clamp(row, 0, ROWS - 1));
    let four = band.cells[at / 16u][(at / 4u) % 4u];
    return (f32((four >> (8u * (at % 4u))) & 255u) - 128.0) / 127.0;
}

// And anywhere on a rib, `down` cells from its top: a cubic B-spline over four of them, which shows
// neither the cells nor where one ends.
fn height(rib: i32, down: f32) -> f32 {
    let row = floor(down - 0.5);
    let t = down - 0.5 - row;
    let s = 1.0 - t;
    let share = vec4<f32>(s * s * s, 4.0 + (3.0 * t - 6.0) * t * t, 4.0 + (3.0 * s - 6.0) * s * s, t * t * t) / 6.0;
    let at = i32(row);
    return dot(share, vec4<f32>(cell(rib, at - 1), cell(rib, at), cell(rib, at + 1), cell(rib, at + 2)));
}

// What the pointer adds to the pixel at `at` in the window and `from` in the band, `across` of a rib
// from the middle of it, where the glass shows `seen`.
fn stirred(at: vec2<f32>, from: vec2<f32>, across: f32, seen: vec3<f32>) -> vec3<f32> {
    let wide = band.ribs.x;
    // Each rib is lit as a whole: by how many ribs its middle is from the lamp.
    let to = (vec2<f32>(at.x - across * wide, at.y) - band.lamp.xy) / wide;
    let near = band.lamp.z * glint(to.x, 11.7) * glint(to.y, 9.3);
    let rib = i32(floor((from.x - band.rect.z * 0.5) / wide));
    let here = height(rib, from.y / wide);
    let left = height(rib - 1, from.y / wide);
    let right = height(rib + 1, from.y / wide);
    // The thin light on a rib is on the side the lamp is on, and goes the way the wake leans.
    let lean = clamp(-to.x / 21.4, -0.34, 0.34) + clamp(0.5 * (right - left), -0.2, 0.2);
    // On a dark ground it is light that comes to it. The brighter the ground, the more of it is gathered from
    // the rest of the rib, as a lens does: then that is no brighter on the whole, and the words on it can be read.
    let thin = max(0.1, 1.0 / wide);
    let full = min(luma(seen) * band.look.z / band.ribs.w, 1.0);
    let line = glint(across - lean, thin) - full * thin * 1.772;
    // What is under it goes over from each rib into the next.
    let swell = mix(here, select(left, right, across > 0.0), abs(across));
    let light = near * (0.11 * (1.0 - full) + 0.75 * line) + 0.22 * swell + 0.75 * max(here, 0.0) * line;
    // It has the colour of what is there, however dark that is, and is as bright on every cover.
    let hue = seen / max(max(seen.r, max(seen.g, seen.b)), 0.1);
    return mix(hue, vec3<f32>(1.0), 0.15) * light * max(0.6 / band.look.z - luma(seen), 0.0);
}

@fragment
fn quad_fragment(in: Corner) -> @location(0) vec4<f32> {
    let from = in.at - band.rect.xy;
    // From one side of a rib to the other, -0.5 to 0.5.
    let rib = band.ribs.x;
    let across = fract((from.x - band.rect.z * 0.5) / rib) - 0.5;
    // Each is a lens: the strip behind it is seen turned round and squeezed.
    let side = across * 2.0;
    let bent = vec2<f32>(from.x - side * (1.0 + 0.35 * side * side) * band.ribs.y, from.y) / band.rect.zw;
    let seen = textureSampleLevel(soft, smoothing, 0.5 + (bent - 0.5) * band.look.xy, 0.0).rgb;
    // The groove between two ribs is dark, its lip and the ribs' lit side bright, over a bright
    // colour more so. Light is worked out as the square of what is shown, which is near enough.
    let groove = 1.0 - smoothstep(0.0, max(0.06, 2.0 / rib), 0.5 - abs(across));
    let sheen = 0.1 * glint(across + 0.22, 0.13) + 0.1 * glint(across + 0.34, 0.03) + 0.06 * glint(across - 0.44, max(0.025, 1.0 / rib));
    let lit = sheen * (0.35 + 0.65 * luma(seen));
    var color = sqrt(seen * seen * (1.0 - 0.039 * groove) + 0.16 * lit);
    if band.lamp.z > 0.0 || band.wake.y > 0.0 {
        color = max(color + stirred(in.at, from, across, seen), vec3<f32>(0.0));
    }
    let grain = fract(52.9829189 * fract(dot(floor(in.position.xy), vec2<f32>(0.06711056, 0.00583715)))) - 0.5;
    color += grain * band.ribs.z;
    if band.look.w > 0.5 {
        color = select(pow((color + 0.055) / 1.055, vec3<f32>(2.4)), color / 12.92, color <= vec3<f32>(0.04045));
    }
    let down = from.y / band.rect.w;
    var kept = band.look.z * select(0.82 * (1.0 - down) / 0.6, 1.0 - 0.45 * down, down < 0.4);
    if band.window.w > 0.0 {
        // The rounded corners of what it is cut to, a pixel of soft edge.
        let half = (band.clip.zw - band.clip.xy) * 0.5;
        let radius = min(band.window.w, min(half.x, half.y));
        let corner = abs(in.at - band.clip.xy - half) - (half - radius);
        let past = length(max(corner, vec2<f32>(0.0))) + min(max(corner.x, corner.y), 0.0) - radius;
        kept *= clamp(0.5 - past, 0.0, 1.0);
    }
    return vec4<f32>(color, 1.0) * clamp(kept, 0.0, 1.0);
}
