// The bars beside what plays (bars.rs): six upright strokes with round ends, the middle of each on the slot's.
//
// rect: left, top, width and height of the slot in window pixels.
// window: its size in pixels, and the pixels in one of the 24 parts the slot is wide.
// ink: their colour, as the frame blends it.
// first, last: half of each bar's height, in those parts, without its ends.
struct Bars {
    rect: vec4<f32>,
    window: vec4<f32>,
    ink: vec4<f32>,
    first: vec4<f32>,
    last: vec4<f32>,
}

@group(0) @binding(0) var<uniform> bars: Bars;
@group(1) @binding(0) var nothing: texture_2d<f32>;
@group(1) @binding(1) var smoothing: sampler;

struct Corner {
    @builtin(position) position: vec4<f32>,
    // In parts, from the middle of the first bar.
    @location(0) at: vec2<f32>,
}

@vertex
fn quad_vertex(@builtin(vertex_index) id: u32) -> Corner {
    let corner = vec2<f32>(f32(id & 1u), f32(id >> 1u));
    let pixel = bars.rect.xy + corner * bars.rect.zw;
    let clip = pixel / bars.window.xy * 2.0 - 1.0;
    let from = (corner - vec2<f32>(0.0, 0.5)) * bars.rect.zw / bars.window.z - vec2<f32>(2.0, 0.0);
    return Corner(vec4<f32>(clip.x, -clip.y, 0.0, 1.0), from);
}

@fragment
fn quad_fragment(in: Corner) -> @location(0) vec4<f32> {
    // They stand four parts apart and are two wide: no more than one is near.
    let bar = clamp(round(in.at.x / 4.0), 0.0, 5.0);
    let which = u32(bar);
    let tall = select(bars.last[which & 3u], bars.first[which & 3u], which < 4u);
    let past = length(vec2<f32>(in.at.x - bar * 4.0, max(abs(in.at.y) - tall, 0.0))) - 1.0;
    return bars.ink * clamp(0.5 - past * bars.window.z, 0.0, 1.0);
}
