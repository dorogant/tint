// Port of `ReactiveShader.prelude` (Sources/Floe/Visualization/ReactiveShader.swift at tag v0.4.13):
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

// A number from 0 to 1 for each corner of a cell: the first two along its lower line, then the two
// along the next. A corner belongs to four cells and has to come out the same in each, so it is
// worked out in whole numbers, which every graphics card adds and multiplies alike. The Mac's hash
// is made of fractions: Intel's driver for Windows rounded a corner one way for one cell and
// another way for its neighbour, the hash had the two a tenth apart, and Fluid's ink had hard
// straight edges with stair steps in them.
fn corners(cell: vec2<i32>) -> vec4<f32> {
    let first = vec2<u32>(cell) * vec2<u32>(1597334677u, 3812015801u);
    let second = first + vec2<u32>(1597334677u, 3812015801u);
    var h = vec4<u32>(first.x, second.x, first.x, second.x) ^ vec4<u32>(first.y, first.y, second.y, second.y);
    h = (h ^ (h >> vec4<u32>(15u))) * 2246822519u;
    h ^= h >> vec4<u32>(13u);
    return vec4<f32>(h & vec4<u32>(0xffffffu)) * (1.0 / 16777216.0);
}

// Blended with a curve that has no bend left at a cell's edge. The Mac's stops being straight
// there, and what is warped by such noise twice over shows a crease along the line.
fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = p - i;
    let s = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let h = corners(vec2<i32>(i));
    return mix(mix(h.x, h.y, s.x), mix(h.z, h.w, s.x), s.y);
}

// Each octave turns the plane and doubles its pitch.
fn octave(p: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(0.8 * p.x - 0.6 * p.y, 0.6 * p.x + 0.8 * p.y) * 2.03 + 17.1;
}

// Four octaves, written out where Metal's has a loop: a translator puts a guard
// against endless loops into every loop it compiles, and clamps every index
// that isn't a constant. Drawn by wgpu, with this loop and Fluid's two over its
// blobs, a 973x616 frame on an M3 took 0.77 to 0.93 ms; written out, 0.53 to
// 0.66 (ten pairs of runs, taken in turn on a busy Mac; faster in every pair).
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
