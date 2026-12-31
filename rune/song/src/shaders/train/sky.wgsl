// The sky over a place, what its ground is told apart by, and what is wet of it has the world by.

@group(0) @binding(2) var smooth_: sampler;
@group(0) @binding(3) var clouds: texture_2d<f32>;
// What still water mirrors, and the same drawn out downwards, as wet ground has it.
@group(0) @binding(4) var mirrored: texture_2d<f32>;
@group(0) @binding(5) var wet: texture_2d<f32>;

// Where a place of the picture looks: `x` to the right and `y` up from the middle.
fn sighted(uv: vec2<f32>) -> vec2<f32> {
    let q = uv * 2.0 - 1.0;
    return vec2<f32>(q.x, q.y - eye.lens.z) / eye.lens.xy;
}

fn ridge(turn: f32, pitch: f32, seed: f32) -> f32 {
    return 0.60 * noise(vec2<f32>(turn * pitch, seed)) + 0.28 * noise(vec2<f32>(turn * pitch * 2.7, seed + 9.0))
        + 0.12 * noise(vec2<f32>(turn * pitch * 7.1, seed + 17.0));
}

// How much of a cloud is there. They lie one behind the other: towards the horizon a pixel takes many of the sheet's rows.
fn clouds_at(turn: f32, up: f32) -> f32 {
    let q = vec2<f32>(turn * 3.0 + place.beat.w * 0.0025, up * 15.0 / (0.35 + up));
    let rows = CLOUD_ROWS * 5.25 / square(0.35 + up) * 2.0 * eye.lens.w / eye.lens.y;
    let at = vec2<f32>((fract(q.x / ROUND) * ROUND + 0.5) / (ROUND + 1.0), q.y / CLOUDS_HIGH);
    return textureSampleLevel(clouds, smooth_, at, log2(max(rows, 1.0))).r;
}

fn heaven(d: vec3<f32>) -> vec3<f32> {
    let up = max(d.y, 0.0) / max(length(d.xz), 1e-3);
    let turn = atan2(d.x, d.z);
    let sun = bell((turn - place.low.w) / 0.62);
    var c = mix(place.low.rgb * (0.55 + 0.75 * sun), place.middle.rgb, 1.0 - exp(-up * 5.2));
    c = mix(c, place.high.rgb, 1.0 - exp(-max(up - 0.10, 0.0) * 2.6));
    // Long clouds, lit from below where the sun went.
    if up > 0.0 {
        let cloud = clouds_at(turn, up) * smoothstep(0.015, 0.09, up);
        c = mix(c, place.low.rgb * (0.35 + 1.5 * sun) * exp(-up * 3.2) + place.middle.rgb * 0.28, cloud * 0.78);
    }
    // Hills, one behind the other, each a little nearer to the colour of the air.
    if up < 0.09 {
        let soft = 0.6 * eye.lens.w / eye.lens.y + 0.0006;
        let air = mix(place.low.rgb * (0.40 + 0.5 * sun), place.air.rgb, 0.4);
        let dark = vec3<f32>(0.0008, 0.0010, 0.0014) + place.high.rgb * 0.10;
        for (var i = 0; i < 4; i++) {
            let k = f32(i);
            // The nearer ones go by faster.
            let at = turn * 0.9 + place.way.z / (4200.0 - k * 980.0);
            let top = (0.018 + 0.030 * ridge(at, 3.0 + k * 1.7, 3.0 + k * 11.0)) * (1.25 - 0.18 * k);
            c = mix(c, mix(dark, air, 0.78 - 0.17 * k), 1.0 - smoothstep(top - soft, top + soft, up));
        }
    }
    let deep = place.lying.a * place.sky.a * exp(-eye.at.x / place.sky.a) / max(abs(d.y), 2e-3);
    return mix(c, place.lying.rgb, 1.0 - exp(-deep));
}

// Noise over the ground. It never comes again and never jumps, however far we go: the place is told
// from where this stretch of 5000 metres begins, and `cells` is how many whole cells of the noise lie
// before that. Each octave turns the plane by a triangle of 3, 4 and 5 and doubles its pitch, so that
// a whole number of cells stays one, for as many as 25 go into.
fn lattice(p: vec2<f32>, cells: vec2<i32>) -> f32 {
    let i = floor(p);
    let f = p - i;
    let s = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let h = corners(vec2<i32>(i) + cells);
    return mix(mix(h.x, h.y, s.x), mix(h.z, h.w, s.x), s.y);
}

fn cells_before(pitch: f32) -> i32 {
    return i32(round(place.way.x * 5000.0 * pitch));
}

fn soil(q: vec2<f32>, pitch: vec2<f32>) -> f32 {
    return lattice(q * pitch, vec2<i32>(0, cells_before(pitch.y)));
}

fn soil3(q: vec2<f32>, pitch: vec2<f32>, aside: f32) -> f32 {
    let n = cells_before(pitch.y);
    var p = q * pitch;
    var sum = 0.5 * lattice(p + aside, vec2<i32>(0, n));
    p = vec2<f32>(0.8 * p.x - 0.6 * p.y, 0.6 * p.x + 0.8 * p.y) * 2.0;
    sum += 0.25 * lattice(p + aside + 17.1, vec2<i32>(-6 * n, 8 * n) / 5);
    p = vec2<f32>(0.8 * p.x - 0.6 * p.y, 0.6 * p.x + 0.8 * p.y) * 2.0;
    sum += 0.125 * lattice(p + aside + 34.7, vec2<i32>(-96 * n, 28 * n) / 25);
    return sum * (1.0 / 0.875);
}

// Where the view of still water has what one sees when looking there.
fn mirrored_at(view: vec2<f32>) -> vec2<f32> {
    return (view * place.mirror.xy + vec2<f32>(0.0, place.mirror.z)) * vec2<f32>(0.5, -0.5) + 0.5;
}

// The sky alone, for the view of still water. How near things are goes along in alpha: what is drawn
// out by the ride is drawn out by as much.
@fragment
fn sky_fragment(in: Vertex) -> @location(0) vec4<f32> {
    let view = sighted(in.uv);
    return vec4<f32>(heaven(vec3<f32>(view.x * eye.at.w + eye.at.z, abs(view.y), eye.at.w - view.x * eye.at.z)), 0.0005);
}
