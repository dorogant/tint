// The plain glass of a window's large panes: what is behind it, blurred already, under a
// veil, with rounded corners and a shadow round it.
//
// rect: left, top, width and height in window pixels.
// window: its size in pixels, the pane's corner radius in pixels, the pixels in a point.
// clip: left, top, right and bottom of what may be drawn, in window pixels.
// shown: what the glass makes of a channel `c` behind it, from 0 to 1, for red, green and blue:
//        shown[0] + c * (shown[1] + c * (shown[2] + c * shown[3])). In the fourth place of the
//        first is how much the pane hides, of the second how dark its shadow is, and of the
//        third the corner radius of `clip` in pixels.
struct Pane {
    rect: vec4<f32>,
    window: vec4<f32>,
    clip: vec4<f32>,
    shown: array<vec4<f32>, 4>,
}

@group(0) @binding(0) var<uniform> pane: Pane;
@group(1) @binding(0) var behind: texture_2d<f32>;
@group(1) @binding(1) var smoothing: sampler;

struct Corner {
    @builtin(position) position: vec4<f32>,
    // In window pixels.
    @location(0) at: vec2<f32>,
}

// How far past the pane its shadow goes, in points.
const REACH: f32 = 30.0;

@vertex
fn quad_vertex(@builtin(vertex_index) id: u32) -> Corner {
    let reach = REACH * pane.window.w;
    let from = max(pane.rect.xy - reach, pane.clip.xy);
    let to = max(min(pane.rect.xy + pane.rect.zw + reach, pane.clip.zw), from);
    let at = mix(from, to, vec2<f32>(f32(id & 1u), f32(id >> 1u)));
    let clip = at / pane.window.xy * 2.0 - 1.0;
    return Corner(vec4<f32>(clip.x, -clip.y, 0.0, 1.0), at);
}

// Pixels from the edge of a box round its middle, less than nothing inside it.
fn past(from: vec2<f32>, half: vec2<f32>, round: f32) -> f32 {
    let radius = min(round, min(half.x, half.y));
    let corner = abs(from) - (half - radius);
    return length(max(corner, vec2<f32>(0.0))) + min(max(corner.x, corner.y), 0.0) - radius;
}

@fragment
fn quad_fragment(in: Corner) -> @location(0) vec4<f32> {
    let half = pane.rect.zw * 0.5;
    let from = in.at - pane.rect.xy - half;
    let edge = past(from, half, pane.window.z);
    let within = clamp(0.5 - edge, 0.0, 1.0);
    let hides = pane.shown[0].a * within;
    // The shadow falls outside the pane only: `rune-fx`'s, for the glass that is drawn there.
    var shadow = 0.0;
    if within < 1.0 {
        let point = pane.window.w;
        let below = max(past(from - vec2<f32>(0.0, 5.0 * point), half, pane.window.z) / point + 2.0, 0.0);
        let near = max(edge / point, 0.0);
        shadow = pane.shown[1].a * (0.55 * exp2(-0.00890552 * below * below) + 0.45 * exp2(-0.24044917 * near * near)) * (1.0 - within);
    }
    let c = textureSampleLevel(behind, smoothing, in.at / pane.window.xy, 0.0).rgb;
    let color = pane.shown[0].rgb + c * (pane.shown[1].rgb + c * (pane.shown[2].rgb + c * pane.shown[3].rgb));
    var kept = 1.0;
    if pane.shown[2].a > 0.0 {
        let cut = (pane.clip.zw - pane.clip.xy) * 0.5;
        kept = clamp(0.5 - past(in.at - pane.clip.xy - cut, cut, pane.shown[2].a), 0.0, 1.0);
    }
    return vec4<f32>(color * hides, hides + shadow * (1.0 - hides)) * kept;
}
