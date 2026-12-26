// A tree's picture as it is taken: limbs as tapered strokes, leaves as small blades, seen from far to one
// side. Kept of it: how far towards us it is, how much sky it has, and what it is, below a half a leaf
// and how light, above it bark.

struct Shot {
    // Its middle, and one over half its size.
    view: vec4<f32>,
    // Half its depth, and the number of the first spray of this lot.
    deep: vec4<f32>,
}

@group(0) @binding(0) var<uniform> shot: Shot;

// A limb: from where, half its width; to where, half its width; its tone, the sky at either end, and 1 for bark with marks.
struct Stroke {
    @location(0) root: vec4<f32>,
    @location(1) tip: vec4<f32>,
    @location(2) made: vec4<f32>,
}

// Leaves about the end of a twig: where, and a leaf's length; which way, and how far they spread; their
// kind, their sky, their tone, and how many of them are there.
struct Spray {
    @location(0) at: vec4<f32>,
    @location(1) way: vec4<f32>,
    @location(2) made: vec4<f32>,
}

struct Bit {
    @builtin(position) position: vec4<f32>,
    @location(0) q: vec3<f32>,
    @location(1) told: vec3<f32>,
    @location(2) @interpolate(flat) bark: f32,
}

fn shown(p: vec3<f32>) -> vec4<f32> {
    return vec4<f32>((p.xy - shot.view.xy) * shot.view.zw, min(max(0.5 + 0.49 * p.z / shot.deep.x, 0.01), 0.99), 1.0);
}

fn corner(i: u32) -> vec2<f32> {
    return vec2<f32>(select(-1.0, 1.0, i == 1u || i >= 4u), select(-1.0, 1.0, i == 2u || i == 3u || i == 5u));
}

@vertex
fn limb_vertex(@builtin(vertex_index) i: u32, s: Stroke) -> Bit {
    let q = corner(i);
    let end = q.y > 0.0;
    let d = s.tip.xy - s.root.xy;
    let along = d / max(length(d), 1e-4);
    let n = vec2<f32>(-along.y, along.x);
    let c = select(s.root, s.tip, end);
    let p = c.xy + n * q.x * c.w + along * q.y * c.w * 0.45;
    let at = shown(vec3<f32>(p, c.z));
    return Bit(at, vec3<f32>(q.x, n.y, p.y), vec3<f32>(at.z, select(s.made.y, s.made.z, end), s.made.x), s.made.w);
}

// Four chances for each leaf of a spray, the same every time.
fn rolls(spray: u32, leaf: u32) -> vec4<f32> {
    let a = mixed(spray * 97u + 13u, leaf * 31u + 7u);
    let b = mixed(a, 0x5bd1e995u);
    return vec4<f32>(part(a), part((a * 2654435761u) ^ (a >> 11u)), part(b), part((b * 2654435761u) ^ (b >> 11u)));
}

// Any way at all, from two chances.
fn anywhere(up: f32, turn: f32) -> vec3<f32> {
    let r = sqrt(max(1.0 - up * up, 0.0));
    return vec3<f32>(cos(turn * 2.0 * PI) * r, up, sin(turn * 2.0 * PI) * r);
}

@vertex
fn leaf_vertex(@builtin(vertex_index) i: u32, @builtin(instance_index) nth: u32, s: Spray) -> Bit {
    let id = u32(shot.deep.y) + nth;
    let k = i / 6u;
    let f = f32(k);
    let c = corner(i % 6u);
    let h = rolls(id, k);
    let g = rolls(id + 77777u, k + 40u);
    if k > 0u && rolls(id + 5555u, k).x > s.made.w {
        return Bit(vec4<f32>(2.0, 2.0, 0.0, 1.0), vec3<f32>(0.0), vec3<f32>(0.0), 0.0);
    }
    // Where the leaf is, which way it points, how long and how wide it is, and how much sky it has.
    var o = vec3<f32>(0.0);
    var way = vec2<f32>(1.0, 0.0);
    var long = s.at.w;
    var wide = 0.5 * long;
    var sky = s.made.y;
    let spread = s.way.w;
    let ahead = s.way.xy / max(length(s.way.xy), 1e-3);
    let side = select(1.0, -1.0, (k & 1u) == 0u);
    switch u32(s.made.x) {
        case 1u: {
            // Needles: the twig itself, then shorter ones off it to both sides.
            if k == 0u {
                o = s.way.xyz * spread * 0.5;
                way = ahead;
                long = length(s.way.xy) * spread * 1.15;
                wide = 0.045;
            } else {
                let t = (f + 0.4) / 14.0;
                let a = side * (0.65 + 0.5 * h.x);
                let turned = vec2<f32>(ahead.x * cos(a) - ahead.y * sin(a), ahead.x * sin(a) + ahead.y * cos(a));
                way = normalize(turned + vec2<f32>(0.0, -0.28));
                long *= (1.25 - 0.7 * t) * (0.7 + 0.6 * h.y);
                wide = 0.028 + 0.02 * h.z;
                o = s.way.xyz * spread * t + vec3<f32>(way * long * 0.42, (h.w - 0.5) * 0.1);
            }
            sky *= 0.80 + 0.35 * h.z;
        }
        case 2u: {
            // A pine's tuft: needles off the end of a twig, up and out.
            let v = anywhere(h.x * 1.5 - 0.5, h.y);
            let q = normalize(vec3<f32>(v.x, v.y + 0.35, v.z) + s.way.xyz * 0.45);
            long *= 0.7 + 0.5 * h.z;
            o = q * long * 0.5;
            let flat_ = max(length(q.xy), 0.15);
            way = q.xy / flat_;
            long *= flat_;
            wide = 0.034;
            sky *= 0.60 + 0.60 * saturate(q.y * 0.6 + 0.4);
        }
        case 3u: {
            // Leaves that hang along a strand.
            way = normalize(ahead + vec2<f32>(-ahead.y, ahead.x) * side * (0.35 + 0.8 * h.y) + vec2<f32>(0.0, -0.25));
            long *= 0.65 + 0.6 * h.z;
            wide = long * (0.24 + 0.22 * h.w);
            o = s.way.xyz * spread * (f + h.x) / 14.0 + vec3<f32>(way * long * 0.45, (g.x - 0.5) * 0.12);
            sky *= 0.70 + 0.6 * g.y;
        }
        case 4u: {
            // The flowers of an umbel, all at one height.
            let a = h.x * 2.0 * PI;
            o = vec3<f32>(cos(a), sin(a) * 0.22, sin(a)) * sqrt(h.y) * spread;
            long *= 0.8 + 0.6 * h.z;
            wide = long;
            sky = 1.0;
        }
        default: {
            // Broad leaves, any way round, in a ball about the twig's end.
            let up = h.x * 2.0 - 1.0;
            o = anywhere(up, h.y) * vec3<f32>(1.0, 0.78, 1.0) * spread * pow(0.12 + 0.88 * h.z, 0.45) + s.way.xyz * spread * 0.25;
            way = vec2<f32>(cos(g.x * 2.0 * PI), sin(g.x * 2.0 * PI));
            long *= 0.62 + 0.6 * h.w;
            wide = long * (0.22 + 0.42 * g.y);
            sky *= (0.62 + 0.42 * up) * (0.70 + 0.6 * g.z);
        }
    }
    let along = way * (c.x + c.y) * 0.5 * long * 0.5;
    let across = vec2<f32>(-way.y, way.x) * (c.x - c.y) * 0.5 * wide * 0.5;
    let at = shown(s.at.xyz + o + vec3<f32>(along + across, 0.0));
    return Bit(at, vec3<f32>(0.0), vec3<f32>(at.z, saturate(sky), min(max(s.made.z + (g.w - 0.5) * 0.10, 0.01), 0.45)), 0.0);
}

@fragment
fn grown_fragment(in: Bit) -> @location(0) vec4<f32> {
    var sky = in.told.y;
    var tone = in.told.z;
    if tone > 0.5 {
        // Round: the side that is up has more sky.
        sky *= 0.62 + 0.38 * in.q.x * in.q.y + 0.25 * (1.0 - in.q.x * in.q.x);
        if in.bark > 0.5 {
            // Bark cracks along the limb, and a pale one has dark lips across it.
            let lips = smoothstep(0.62, 0.72, noise(vec2<f32>(in.q.x * 1.6 + 3.0, in.q.z * 9.0))) * smoothstep(0.72, 0.9, tone);
            let cracks = noise(vec2<f32>(in.q.x * 7.0 + 5.0 * in.told.x, in.q.z * 2.2));
            tone = max(0.55, tone * (0.90 + 0.18 * cracks) - 0.30 * lips);
        }
    }
    return vec4<f32>(in.told.x, sky, tone, 1.0);
}
