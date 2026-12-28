// Lays a live background's finished picture into the window at a slot.
//
// rect: left, top, width and height in window pixels.
// window: its size in pixels, the slot's corner radius in pixels, and 1 when the frame blends in
// linear light: the picture, kept sRGB-encoded, is decoded on the way in.
// strength: how much of it covers what is under it, 0 to 1, how far a grain of noise moves a
// channel, which hides the steps eight bits leave in a gradient, and what share of the picture's
// width and of its height is shown, so that it covers the slot without stretching.
// dusk: a colour it is darkened with, as the frame blends it, and how much of that.
struct Place {
    rect: vec4<f32>,
    window: vec4<f32>,
    strength: vec4<f32>,
    dusk: vec4<f32>,
}

@group(0) @binding(0) var<uniform> place: Place;
@group(1) @binding(0) var picture: texture_2d<f32>;
@group(1) @binding(1) var smoothing: sampler;

struct Corner {
    @builtin(position) position: vec4<f32>,
    // Where on the slot, and where on the picture.
    @location(0) at: vec2<f32>,
    @location(1) seen: vec2<f32>,
}

@vertex
fn quad_vertex(@builtin(vertex_index) id: u32) -> Corner {
    let corner = vec2<f32>(f32(id & 1u), f32(id >> 1u));
    let pixel = place.rect.xy + corner * place.rect.zw;
    let clip = pixel / place.window.xy * 2.0 - 1.0;
    return Corner(vec4<f32>(clip.x, -clip.y, 0.0, 1.0), corner, 0.5 + (corner - 0.5) * place.strength.zw);
}

@fragment
fn quad_fragment(in: Corner) -> @location(0) vec4<f32> {
    var color = textureSampleLevel(picture, smoothing, in.seen, 0.0);
    let grain = fract(52.9829189 * fract(dot(floor(in.position.xy), vec2<f32>(0.06711056, 0.00583715)))) - 0.5;
    color = vec4<f32>(color.rgb + grain * place.strength.y, color.a);
    if place.window.w > 0.0 {
        // Out of premultiplied, decoded, and back: what an `*Srgb` target encodes again.
        let alpha = max(color.a, 0.0001);
        let v = max(color.rgb / alpha, vec3<f32>(0.0));
        let low = v / 12.92;
        let high = pow((v + 0.055) / 1.055, vec3<f32>(2.4));
        color = vec4<f32>(select(high, low, v <= vec3<f32>(0.04045)) * color.a, color.a);
    }
    color = vec4<f32>(mix(color.rgb, place.dusk.rgb * color.a, place.dusk.a), color.a);
    // The slot's rounded corners, a pixel of soft edge.
    let half = place.rect.zw * 0.5;
    let radius = min(place.window.z, min(half.x, half.y));
    let from_corner = abs(in.at * place.rect.zw - half) - (half - radius);
    // Inside the straight part the distance has to go on falling, or a slot
    // with square corners is half covered all over.
    let outside = length(max(from_corner, vec2<f32>(0.0))) + min(max(from_corner.x, from_corner.y), 0.0) - radius;
    return color * clamp(0.5 - outside, 0.0, 1.0) * place.strength.x;
}

// The same for a picture without a gap in it that fills the window, as every live background does: no
// corner to round, and nothing under it that shows. A picture of Mercury takes an M3 a tenth less so.
// Of one that comes or goes the pass itself lays a share.
@fragment
fn whole_fragment(in: Corner) -> @location(0) vec4<f32> {
    let color = textureSampleLevel(picture, smoothing, in.seen, 0.0).rgb;
    return vec4<f32>(mix(color, place.dusk.rgb, place.dusk.a), 1.0);
}
