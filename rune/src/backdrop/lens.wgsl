// The loupe on the chosen word of the surface switch. What is drawn under it is larger in the
// middle of the glass and as it is at the rim: a word swells, its first and last letters lean round
// it, and nothing jumps where the glass ends. `rune-fx`'s lens makes all of it larger alike and cuts
// what lies across its edge, and it looks once at a pixel, which leaves small words soft on a
// display at 125 %. This one looks five times, for each of the three colours it parts.
//
// rect: left, top, width and height in window pixels.
// window: its size in pixels, the pixels in a point, and the corner radius in pixels.
// glass: how much larger the middle is, how far the colours part at the sides, how bright the rim
// is, and 1 where the frame blends in linear light.
struct Lens {
    rect: vec4<f32>,
    window: vec4<f32>,
    glass: vec4<f32>,
}

@group(0) @binding(0) var<uniform> lens: Lens;
@group(1) @binding(0) var drawn: texture_2d<f32>;
@group(1) @binding(1) var smoothing: sampler;

struct Corner {
    @builtin(position) position: vec4<f32>,
    // In window pixels, from the middle of the glass.
    @location(0) from: vec2<f32>,
}

@vertex
fn quad_vertex(@builtin(vertex_index) id: u32) -> Corner {
    let half = lens.rect.zw * 0.5;
    let from = (vec2<f32>(f32(id & 1u), f32(id >> 1u)) * 2.0 - 1.0) * (half + 1.0);
    let clip = (lens.rect.xy + half + from) / lens.window.xy * 2.0 - 1.0;
    return Corner(vec4<f32>(clip.x, -clip.y, 0.0, 1.0), from);
}

fn look(x: f32, y: f32) -> vec4<f32> {
    return textureSampleLevel(drawn, smoothing, vec2<f32>(x, y), 0.0);
}

// What is drawn at a place of the window, between its pixels as well: Catmull-Rom from five looks
// that the sampler makes sixteen of, the corners being next to nothing.
fn seen(at: vec2<f32>) -> vec4<f32> {
    let size = vec2<f32>(textureDimensions(drawn));
    let base = floor(at - 0.5) + 0.5;
    let f = at - base;
    let w0 = f * (-0.5 + f * (1.0 - 0.5 * f));
    let w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
    let w2 = f * (0.5 + f * (2.0 - 1.5 * f));
    let w3 = f * f * (-0.5 + 0.5 * f);
    let w = w1 + w2;
    let first = (base - 1.0) / size;
    let middle = (base + w2 / w) / size;
    let last = (base + 2.0) / size;
    let color = look(middle.x, first.y) * (w.x * w0.y)
        + look(first.x, middle.y) * (w0.x * w.y)
        + look(middle.x, middle.y) * (w.x * w.y)
        + look(last.x, middle.y) * (w3.x * w.y)
        + look(middle.x, last.y) * (w.x * w3.y);
    let sum = w.x * w0.y + w0.x * w.y + w.x * w.y + w3.x * w.y + w.x * w3.y;
    return clamp(color / sum, vec4<f32>(0.0), vec4<f32>(1.0));
}

@fragment
fn quad_fragment(in: Corner) -> @location(0) vec4<f32> {
    let half = lens.rect.zw * 0.5;
    let point = lens.window.z;
    let radius = min(lens.window.w, min(half.x, half.y));
    let corner = abs(in.from) - (half - radius);
    let round = max(corner, vec2<f32>(0.0));
    let outside = length(round) + min(max(corner.x, corner.y), 0.0) - radius;

    // How much of a dome is over this place: all of it in the middle and none at the rim.
    let share = in.from / half;
    let dome = 1.0 - min(share.x * share.x + 0.35 * share.y * share.y, 1.0);
    let larger = 1.0 + lens.glass.x * dome;
    let middle = lens.rect.xy + half;
    let part = lens.glass.y * abs(share.x) * dome;
    let red = seen(middle + in.from / (larger + part));
    let green = seen(middle + in.from / larger);
    let blue = seen(middle + in.from / (larger - part));
    var color = vec4<f32>(red.r, green.g, blue.b, green.a);

    // Light from the upper left: a crescent under the rim that faces it, a faint one where it leaves
    // again on the far side, and a breath of it on the upper half. No line goes all the way round:
    // the switch has one round itself, and a second would be a ring of silver.
    let way = select(vec2<f32>(0.0, sign(in.from.y)), normalize(max(round, vec2<f32>(1e-4))) * sign(in.from), corner.x > 0.0);
    let facing = dot(way, vec2<f32>(-0.42, -0.9075));
    let line = (outside + 1.1 * point) / (0.9 * point);
    let faced = max(facing, 0.0);
    let away = max(-facing, 0.0);
    let rim = exp2(-line * line) * (0.32 * faced * faced * faced + 0.13 * away * away * away);
    let sheen = 0.055 * smoothstep(0.1, -1.0, share.y);
    let shade = 0.2 * smoothstep(-7.0 * point, 0.0, outside) * (0.6 - 0.4 * facing);
    var light = lens.glass.z * (rim + sheen);
    if lens.glass.w > 0.0 {
        light *= light;
    }
    color = vec4<f32>(color.rgb * (1.0 - shade) + light * color.a, color.a);
    return color * clamp(0.5 - outside, 0.0, 1.0);
}
