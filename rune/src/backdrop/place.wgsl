// Lays a live background's finished picture into the window at a slot.
//
// rect: left, top, width, height in window pixels. window: its size in pixels,
// the slot's corner radius in pixels, then how the picture is cropped to cover
// the slot without stretching: a positive share of its width is shown, or a
// negative share of its height. 2 is added to that when the frame blends in
// linear light, and the picture, kept sRGB-encoded, is decoded on the way in.
// strength: how much of it covers what is under it, 0 to 1, how far a grain of noise moves
// a channel, which hides the steps eight bits leave in a gradient, and how far a pixel may look
// past its own place in the picture, right and down, as frosted glass has it.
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
    @location(0) at: vec2<f32>,
}

@vertex
fn quad_vertex(@builtin(vertex_index) id: u32) -> Corner {
    let corner = vec2<f32>(f32(id & 1u), f32(id >> 1u));
    let pixel = place.rect.xy + corner * place.rect.zw;
    let clip = pixel / place.window.xy * 2.0 - 1.0;
    return Corner(vec4<f32>(clip.x, -clip.y, 0.0, 1.0), corner);
}

// A number from -1 to 1 for a pixel, near 0 more often than not, and no two neighbours' alike.
fn chance(pixel: vec2<f32>) -> f32 {
    var x = vec2<u32>(pixel) * vec2<u32>(1664525u, 1013904223u) + 1013904223u;
    x += x.yx * 1664525u;
    x ^= x >> vec2<u32>(16u);
    x += x.yx * 1664525u;
    x ^= x >> vec2<u32>(16u);
    return (f32(x.x >> 8u) + f32(x.y >> 8u)) / 16777216.0 - 1.0;
}

@fragment
fn quad_fragment(in: Corner) -> @location(0) vec4<f32> {
    let linear = place.window.w > 1.0;
    let crop = place.window.w - select(0.0, 2.0, linear);
    var share = vec2<f32>(1.0, 1.0);
    if crop > 0.0 {
        share.x = crop;
    } else {
        share.y = -crop;
    }
    var at = 0.5 + (in.at - 0.5) * share;
    if place.strength.w != 0.0 {
        at += place.strength.zw * chance(in.position.xy);
    }
    var color = textureSampleLevel(picture, smoothing, at, 0.0);
    let grain = fract(52.9829189 * fract(dot(floor(in.position.xy), vec2<f32>(0.06711056, 0.00583715)))) - 0.5;
    color = vec4<f32>(color.rgb + grain * place.strength.y, color.a);
    if linear {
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
