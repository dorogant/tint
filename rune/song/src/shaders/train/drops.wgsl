// The water on the pane as a field: 1 in the middle of a drop, EDGE at its rim and 0 at REACH times its
// size. Where two drops come close their fields add up past EDGE between them, so they bridge and flow
// together as water does. Told are the field, and it times the drop's size.

const REACH: f32 = 1.5;

// How wide the window is against its height, and how high a pixel is.
@group(0) @binding(0) var<uniform> pane: vec4<f32>;

fn onto(p: vec2<f32>) -> vec4<f32> {
    return vec4<f32>(p.x * 2.0 / pane.x, -p.y * 2.0, 0.0, 1.0);
}

fn corner(i: u32) -> vec2<f32> {
    return vec2<f32>(select(-1.0, 1.0, i == 1u || i >= 4u), select(-1.0, 1.0, i == 2u || i == 3u || i == 5u));
}

fn field(far: f32) -> f32 {
    let k = max(1.0 - far * far, 0.0);
    return k * k;
}

struct Drop {
    @builtin(position) position: vec4<f32>,
    @location(0) p: vec2<f32>,
    // Its size and how far it sags; and how its rim wanders.
    @location(1) @interpolate(flat) size: vec2<f32>,
    @location(2) @interpolate(flat) rim: vec4<f32>,
}

@vertex
fn drop_vertex(@builtin(vertex_index) i: u32, @location(0) at: vec4<f32>, @location(1) how: vec4<f32>) -> Drop {
    let q = corner(i) * REACH * 1.3;
    let s = at.w * 2.0 * PI;
    let t = fract(at.w * 17.31) * 2.0 * PI;
    let two = how.y * (0.35 + 0.65 * fract(at.w * 7.7));
    let three = how.y * 0.62 * fract(at.w * 13.3);
    let p = at.xy + q * vec2<f32>(1.0 - how.x, 1.0 + how.x) * at.z;
    return Drop(onto(p), q, vec2<f32>(at.z, how.z), vec4<f32>(cos(s) * two, sin(s) * two, cos(t) * three, sin(t) * three));
}

@fragment
fn drop_fragment(in: Drop) -> @location(0) vec4<f32> {
    // No drop on glass is a circle: its rim holds on to the glass here and gives way there. And the
    // weight hangs in its foot.
    var q = in.p;
    q.x *= 1.0 - 0.16 * in.size.y * q.y;
    q.y += 0.10 * in.size.y;
    let far = max(length(q), 1e-4);
    let e = q / far;
    let e2 = vec2<f32>(e.x * e.x - e.y * e.y, 2.0 * e.x * e.y);
    let e3 = vec2<f32>(e2.x * e.x - e2.y * e.y, e2.x * e.y + e2.y * e.x);
    let k = field(far / (1.0 + dot(e2, in.rim.xy) + dot(e3, in.rim.zw)) / REACH);
    return vec4<f32>(k, k * in.size.x, 0.0, 0.0);
}

// One that runs is a body along eight places of its way, thinner towards the last: x, y and its size there.
struct Run {
    @location(0) a: vec4<f32>,
    @location(1) b: vec4<f32>,
    @location(2) c: vec4<f32>,
    @location(3) d: vec4<f32>,
    @location(4) e: vec4<f32>,
    @location(5) f: vec4<f32>,
    @location(6) g: vec4<f32>,
    @location(7) h: vec4<f32>,
}

struct Runner {
    @builtin(position) position: vec4<f32>,
    @location(0) p: vec2<f32>,
    @location(1) @interpolate(flat) a: vec4<f32>,
    @location(2) @interpolate(flat) b: vec4<f32>,
    @location(3) @interpolate(flat) c: vec4<f32>,
    @location(4) @interpolate(flat) d: vec4<f32>,
    @location(5) @interpolate(flat) e: vec4<f32>,
    @location(6) @interpolate(flat) f: vec4<f32>,
    @location(7) @interpolate(flat) g: vec4<f32>,
    @location(8) @interpolate(flat) h: vec4<f32>,
}

@vertex
fn runner_vertex(@builtin(vertex_index) i: u32, r: Run) -> Runner {
    // Its head is the widest.
    let wide = r.a.z * REACH;
    let lo = min(min(min(r.a.xy, r.b.xy), min(r.c.xy, r.d.xy)), min(min(r.e.xy, r.f.xy), min(r.g.xy, r.h.xy))) - wide;
    let hi = max(max(max(r.a.xy, r.b.xy), max(r.c.xy, r.d.xy)), max(max(r.e.xy, r.f.xy), max(r.g.xy, r.h.xy))) + wide;
    let p = mix(lo, hi, corner(i) * 0.5 + 0.5);
    return Runner(onto(p), p, r.a, r.b, r.c, r.d, r.e, r.f, r.g, r.h);
}

// How far a place is from one piece of it, and how large it is there, flowing into the pieces before it.
fn piece(p: vec2<f32>, a: vec4<f32>, b: vec4<f32>, before: vec2<f32>) -> vec2<f32> {
    let d = b.xy - a.xy;
    let t = saturate(dot(p - a.xy, d) / max(dot(d, d), 1e-9));
    let size = mix(a.z, b.z, t);
    let far = distance(p, a.xy + d * t) / max(size, 1e-5);
    let h = saturate(0.5 + (before.x - far) / 0.5);
    return vec2<f32>(mix(before.x, far, h) - 0.25 * h * (1.0 - h), mix(before.y, size, h));
}

@fragment
fn runner_fragment(in: Runner) -> @location(0) vec4<f32> {
    var told = piece(in.p, in.a, in.b, vec2<f32>(9.0, 0.0));
    told = piece(in.p, in.b, in.c, told);
    told = piece(in.p, in.c, in.d, told);
    told = piece(in.p, in.d, in.e, told);
    told = piece(in.p, in.e, in.f, told);
    told = piece(in.p, in.f, in.g, told);
    told = piece(in.p, in.g, in.h, told);
    let k = field(told.x / REACH);
    return vec4<f32>(k, k * told.y, 0.0, 0.0);
}

// Where one ran there is no breath on the pane any more.
struct Track {
    @builtin(position) position: vec4<f32>,
    @location(0) p: vec2<f32>,
    @location(1) @interpolate(flat) ends: vec4<f32>,
    // Its size, and how much of it is left.
    @location(2) @interpolate(flat) how: vec4<f32>,
}

@vertex
fn track_vertex(@builtin(vertex_index) i: u32, @location(0) ends: vec4<f32>, @location(1) how: vec4<f32>) -> Track {
    let wide = how.x * 1.5 + 2.0 * pane.y;
    let p = mix(min(ends.xy, ends.zw) - wide, max(ends.xy, ends.zw) + wide, corner(i) * 0.5 + 0.5);
    return Track(onto(p), p, ends, how);
}

@fragment
fn track_fragment(in: Track) -> @location(0) vec4<f32> {
    let d = in.ends.zw - in.ends.xy;
    let t = saturate(dot(in.p - in.ends.xy, d) / max(dot(d, d), 1e-10));
    return vec4<f32>((1.0 - smoothstep(0.6, 1.3, distance(in.p, in.ends.xy + d * t) / in.how.x)) * in.how.y);
}
