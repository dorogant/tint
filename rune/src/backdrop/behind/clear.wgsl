// The cover itself behind the glass, for the versions that show it.
@group(1) @binding(3) var clear: texture_2d<f32>;

// The brightest the picture may be on the page. White words lie on it.
const CLEAREST: f32 = 0.3;

// The picture there, smooth between its pixels, which are larger than the window's: a cubic B-spline in four looks.
fn smooth_at(at: vec2<f32>) -> vec3<f32> {
    let size = vec2<f32>(textureDimensions(clear));
    let from = floor(at * size - 0.5);
    let t = at * size - 0.5 - from;
    let s = 1.0 - t;
    let second = 4.0 + (3.0 * t - 6.0) * t * t;
    let first = s * s * s + second;
    let low = (from - 0.5 + second / first) / size;
    let high = (from + 1.5 + t * t * t / (6.0 - first)) / size;
    let share = first / 6.0;
    let upper = mix(textureSampleLevel(clear, smoothing, vec2<f32>(high.x, low.y), 0.0).rgb, textureSampleLevel(clear, smoothing, low, 0.0).rgb, share.x);
    let lower = mix(textureSampleLevel(clear, smoothing, high, 0.0).rgb, textureSampleLevel(clear, smoothing, vec2<f32>(low.x, high.y), 0.0).rgb, share.x);
    return mix(lower, upper, share.y);
}

// A colour of the picture as the band shows it: in the glass's tones, which `soft` is in already, and what is bright
// drawn in, the brighter the more.
fn uncovered(color: vec3<f32>) -> vec3<f32> {
    var shown = color;
    if band.told.w < 0.5 {
        let light = pow(shown, vec3<f32>(2.2));
        let grey = luma(light);
        shown = pow(max(grey + (light - grey) * 1.5, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2)) * 0.8 + 0.07;
    }
    let over = luma(shown) * band.look.z / CLEAREST;
    return shown / sqrt(sqrt(1.0 + over * over * over * over));
}

// What there is at a place in the band, without the ribs.
fn clear_at(from: vec2<f32>) -> vec3<f32> {
    return uncovered(smooth_at(place(from)));
}
