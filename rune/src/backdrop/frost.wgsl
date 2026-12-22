// What is behind frosted glass: brought down to one pixel for every few points, blurred
// across, then blurred down and given the glass's own colours. Three small pictures.
//
// texel: a pixel of those, as a share of their width and height.
// share: how much of the new picture is laid over the last one. Under 1 while one
//        background gives way to another.
// linear: 1 where what is read is linear light. The rest of this is in display values, in
//         which the light of a lamp stays near it.
// within: left, top, right and bottom of what there is to see. Past it the last of it goes on.
struct Frost {
    texel: vec2<f32>,
    share: f32,
    linear: f32,
    within: vec4<f32>,
}

@group(0) @binding(0) var<uniform> frost: Frost;
@group(0) @binding(1) var behind: texture_2d<f32>;
@group(0) @binding(2) var smoothing: sampler;

// One triangle over the whole of the target.
@vertex
fn background_vertex(@builtin(vertex_index) id: u32) -> @builtin(position) vec4<f32> {
    let corner = vec2<f32>(f32((id << 1u) & 2u), f32(id & 2u));
    return vec4<f32>(corner * 2.0 - 1.0, 0.0, 1.0);
}

fn seen(at: vec2<f32>) -> vec3<f32> {
    return textureSampleLevel(behind, smoothing, clamp(at * frost.texel, frost.within.xy, frost.within.zw), 0.0).rgb;
}

fn shown(light: vec3<f32>) -> vec3<f32> {
    let low = light * 12.92;
    let high = 1.055 * pow(max(light, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(high, low, light <= vec3<f32>(0.0031308));
}

fn light(shown: vec3<f32>) -> vec3<f32> {
    let low = shown / 12.92;
    let high = pow((max(shown, vec3<f32>(0.0)) + 0.055) / 1.055, vec3<f32>(2.4));
    return select(high, low, shown <= vec3<f32>(0.04045));
}

// Sixteen looks at a pixel, or a thin line that moves would come and go.
fn row(at: vec2<f32>) -> vec3<f32> {
    return seen(at - vec2<f32>(0.375, 0.0)) + seen(at - vec2<f32>(0.125, 0.0)) + seen(at + vec2<f32>(0.125, 0.0)) + seen(at + vec2<f32>(0.375, 0.0));
}

@fragment
fn shrink_fragment(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let down = vec2<f32>(0.0, 0.125);
    let sum = row(at.xy - 3.0 * down) + row(at.xy - down) + row(at.xy + down) + row(at.xy + 3.0 * down);
    let mean = sum * 0.0625;
    return vec4<f32>(select(mean, shown(mean), frost.linear > 0.5), 1.0);
}

// The background half as blurred, for the pane that words are read on: stripes, lamps and waves keep
// their shapes there, and what is as fine as a letter is gone. The dark is lifted less, and what is
// light is held where words that wait their turn still stand out.
@fragment
fn sheer_fragment(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    var sum = vec3<f32>(0.0);
    var whole = 0.0;
    for (var down = -3; down <= 3; down++) {
        for (var across = -3; across <= 3; across++) {
            let away = vec2<f32>(f32(across), f32(down)) * 1.4;
            let weight = exp2(-dot(away, away) * 0.136);
            sum += seen(at.xy + away) * weight;
            whole += weight;
        }
    }
    let mean = sum / whole;
    let grey = dot(mean, vec3<f32>(0.2126, 0.7152, 0.0722));
    let deep = max(mix(vec3<f32>(grey), mean, 1.35), vec3<f32>(0.0));
    let held = deep * min(1.0, (0.2 + 0.18 * (1.0 - exp2(-max(grey - 0.2, 0.0) * 8.0))) / max(grey, 0.0001));
    return vec4<f32>((held * 0.88 + 0.07) * frost.share, frost.share);
}

fn blurred(at: vec2<f32>, along: vec2<f32>) -> vec3<f32> {
    // TAPS
}

@fragment
fn across_fragment(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    return vec4<f32>(blurred(at.xy, vec2<f32>(1.0, 0.0)), 1.0);
}

// `rune-fx`'s own frosted glass (`frosted` in its distort.wgsl), so that glass blurred there
// and glass blurred here are one material: the colours are deepened, and the dark is lifted.
@fragment
fn down_fragment(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let through = light(blurred(at.xy, vec2<f32>(0.0, 1.0)));
    let grey = dot(through, vec3<f32>(0.2126, 0.7152, 0.0722));
    let deep = max(mix(vec3<f32>(grey), through, 1.9), vec3<f32>(0.0));
    return vec4<f32>((shown(deep) * 0.68 + 0.11) * frost.share, frost.share);
}
