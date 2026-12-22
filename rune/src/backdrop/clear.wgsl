// What clear glass looks through: the window's background as the window has it, but for its
// brightest places. Follows the shared prelude (the full-screen triangle and the limiter are its).
//
// The picture is held back inside the glass only. A lens mixes every pixel of its edge with
// what it was given for behind it there, and where that isn't what the window shows, a ring
// one pixel wide stands round the glass.
//
// dusk: what the window darkens its background with, as the display takes it, and how much.
// picture: the window's pixels in one of the picture's, across and down, how many pieces of
// glass there are, and over how many of the window's pixels the light is let go at an edge.
// last: how much is still seen of the background this one takes the place of, and that one's
// pixels in one of the picture's, across and down.
// glass: for each its left, top, width and height in window pixels, the same of the shape it
// runs together with, then its corner radius and how near the two begin to, 0 when it is alone.
struct Glass {
    rect: vec4<f32>,
    second: vec4<f32>,
    round: vec4<f32>,
}

struct Numbers {
    dusk: vec4<f32>,
    picture: vec4<f32>,
    last: vec4<f32>,
    glass: array<Glass, 12>,
}

@group(0) @binding(0) var<uniform> numbers: Numbers;
@group(0) @binding(1) var picture: texture_2d<f32>;
@group(0) @binding(2) var leaving: texture_2d<f32>;

// Pixels from the edge of a box, less than nothing inside it.
fn past(at: vec2<f32>, rect: vec4<f32>, round: f32) -> f32 {
    let half = rect.zw * 0.5;
    let radius = min(round, min(half.x, half.y));
    let corner = abs(at - rect.xy - half) - (half - radius);
    return length(max(corner, vec2<f32>(0.0))) + min(max(corner.x, corner.y), 0.0) - radius;
}

@fragment
fn clear_fragment(in: Vertex) -> @location(0) vec4<f32> {
    var seen = textureLoad(picture, vec2<i32>(in.position.xy), 0).rgb;
    if numbers.last.x > 0.0 {
        seen = mix(seen, textureLoad(leaving, vec2<i32>(in.position.xy * numbers.last.yz), 0).rgb, numbers.last.x);
    }
    let color = mix(seen, numbers.dusk.rgb, numbers.dusk.a);
    let held = limit_luma(color, 0.26, 0.46);
    // Most of a background is dark, and stays as it is wherever it is.
    if all(held == max(color, vec3<f32>(0.0))) {
        return vec4<f32>(color, 1.0);
    }
    let at = in.position.xy * numbers.picture.xy;
    var inside = 0.0;
    for (var one = 0u; one < u32(numbers.picture.z); one++) {
        let glass = numbers.glass[one];
        var edge = past(at, glass.rect, glass.round.x);
        let reach = glass.round.y;
        if reach > 0.0 {
            let second = past(at, glass.second, reach + glass.second.z);
            let near = max(reach - abs(edge - second), 0.0) / reach;
            edge = min(edge, second) - near * near * reach * 0.25;
        }
        inside = max(inside, clamp(-(edge + 0.5) / numbers.picture.w, 0.0, 1.0));
    }
    return vec4<f32>(mix(color, held, inside), 1.0);
}
