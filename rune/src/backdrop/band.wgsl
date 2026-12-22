// The light behind the heading of a list's page: a small soft picture under ribbed glass,
// strongest at the top and gone at the bottom.
//
// rect: left, top, width and height in window pixels.
// window: its size in pixels, the pixels in a point, the corner radius of `clip` in pixels.
// clip: left, top, right and bottom of what may be drawn, in window pixels.
// look: how much of the picture's width and height shows, how strongly, and 1 when the frame
//       blends in linear light.
// ribs: the width of one and how far it bends what is behind it, in pixels, and how far a
//       grain of noise moves a channel, which hides the steps eight bits leave in the light.
struct Band {
    rect: vec4<f32>,
    window: vec4<f32>,
    clip: vec4<f32>,
    look: vec4<f32>,
    ribs: vec4<f32>,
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
    let lit = sheen * (0.35 + 0.65 * dot(seen, vec3<f32>(0.2126, 0.7152, 0.0722)));
    var color = sqrt(seen * seen * (1.0 - 0.039 * groove) + 0.16 * lit);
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
