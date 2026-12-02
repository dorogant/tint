// Port of `ReactiveShader.prelude` (Sources/Floe/Visualization/ReactiveShader.swift):
// the full-screen triangle, value noise, anti-aliased lines, dithering and the
// legibility limiter. Metal's `half` is f32 here; the notes say where that shows.

struct Vertex {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn background_vertex(@builtin(vertex_index) id: u32) -> Vertex {
    var p = vec2<f32>(-1.0, -1.0);
    if id == 1u {
        p = vec2<f32>(3.0, -1.0);
    } else if id == 2u {
        p = vec2<f32>(-1.0, 3.0);
    }
    return Vertex(vec4<f32>(p, 0.0, 1.0), p * 0.5 + 0.5);
}

fn hash21(at: vec2<f32>) -> f32 {
    var p = fract(at * vec2<f32>(123.34, 456.21));
    p += dot(p, p + 45.32);
    return fract(p.x * p.y);
}

// Metal keeps the four corners and the blend in `half`, so its noise comes in
// steps of 1/2048 at the most; here it is smooth to 2^-24.
fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = p - i;
    let s = f * f * (3.0 - 2.0 * f);
    let a = hash21(i);
    let b = hash21(i + vec2<f32>(1.0, 0.0));
    let c = hash21(i + vec2<f32>(0.0, 1.0));
    let d = hash21(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, s.x), mix(c, d, s.x), s.y);
}

// Each octave turns the plane and doubles its pitch.
fn octave(p: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(0.8 * p.x - 0.6 * p.y, 0.6 * p.x + 0.8 * p.y) * 2.03 + 17.1;
}

// Four octaves, written out where Metal's has a loop: wgpu puts a guard
// against endless loops into every loop it compiles, and clamps every index
// that isn't a constant. With this loop and Fluid's two over its blobs, a
// 973x616 frame on an M3 took 0.77 to 0.93 ms; written out, 0.53 to 0.66
// (ten pairs of runs, taken in turn on a busy Mac; faster in every pair).
// The picture is the same to the byte.
fn fbm(at: vec2<f32>) -> f32 {
    var p = at;
    var sum = 0.5 * noise(p);
    p = octave(p);
    sum += 0.25 * noise(p);
    p = octave(p);
    sum += 0.125 * noise(p);
    p = octave(p);
    sum += 0.0625 * noise(p);
    return sum * (1.0 / 0.9375);
}

// Three-octave fbm for low-frequency domain warps where the fourth octave
// (1/16 amplitude) is smoothed away by the next warp layer anyway.
fn fbm3(at: vec2<f32>) -> f32 {
    var p = at;
    var sum = 0.5 * noise(p);
    p = octave(p);
    sum += 0.25 * noise(p);
    p = octave(p);
    sum += 0.125 * noise(p);
    return sum * (1.0 / 0.875);
}

// A Gaussian line profile pre-filtered for the pixel footprint: a line
// thinner than a pixel widens to one and dims to match, so its light is
// kept but it never breaks into stair steps.
fn line_profile(across2: f32, sigma: f32, pixel2: f32) -> f32 {
    let s2 = sigma * sigma + pixel2;
    return exp2((-0.5 * 1.44269504) * across2 / s2) * sigma * inverseSqrt(s2);
}

// Interleaved gradient noise, plus or minus half a code value, so dark
// gradients don't band in 8 bits.
fn dither(pixel: vec2<f32>) -> f32 {
    return (fract(52.9829189 * fract(dot(pixel, vec2<f32>(0.06711056, 0.00583715)))) - 0.5) * (1.0 / 255.0);
}

// White text stays readable: luma above the knee is compressed so it never
// passes the limit, keeping the colour's hue.
fn limit_luma(color: vec3<f32>, knee: f32, limit: f32) -> vec3<f32> {
    let c = max(color, vec3<f32>(0.0));
    let y = dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
    if y <= knee {
        return c;
    }
    let range = limit - knee;
    return c * ((knee + range * (1.0 - exp2((-(y - knee) / range) * 1.442695))) / y);
}

// For a target whose format ends in `Srgb`: the GPU encodes what a shader
// writes there, and these shaders write values that are encoded already (the
// Mac's layer is bgra8Unorm and takes them as they are). Decoding first leaves
// the same picture in the target, to the GPU's accuracy in encoding it.
fn encoded_for_srgb_target(c: vec4<f32>) -> vec4<f32> {
    let v = max(c.rgb, vec3<f32>(0.0));
    let low = v / 12.92;
    let high = pow((v + 0.055) / 1.055, vec3<f32>(2.4));
    return vec4<f32>(select(high, low, v <= vec3<f32>(0.04045)), c.a);
}
