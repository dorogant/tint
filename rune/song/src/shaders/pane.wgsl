// The wet pane Rain and Highway share: the first half of `ReactiveShader.rain`,
// in its order and with its numbers. Each kind's own module comes after this.
//
// motion: clock, running clock, rain amount, pane jolt. size: width, height, haze level, spare.
// light: glint (hats), lightning, blur setting, spare. kicks: age, seed, strength, spare.
struct RainPaneUniforms {
    motion: vec4<f32>,
    size: vec4<f32>,
    light: vec4<f32>,
    kicks: array<vec4<f32>, 3>,
}

fn rain_hash(n: f32) -> f32 {
    return hash21(vec2<f32>(n, n * 0.618 + 3.1));
}

fn rain_hash2(p: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(hash21(p), hash21(p + vec2<f32>(17.17, 31.7)));
}

// A drop's round face: 1 inside `flat` of its size, 0 at its edge. Metal's ends there and is as hard
// as that; here half a pixel more on both sides, or a small drop in a small picture had steps for a
// rim. `pixel` is one of the picture's, and so the two edges are never the same, not even where
// a drop has no size yet (landed this instant) and Metal's divides by zero.
fn drop_face(size: f32, flat_part: f32, pixel: f32, d: f32) -> f32 {
    return 1.0 - smoothstep(size * flat_part - 0.5 * pixel, size + 0.5 * pixel, d);
}

// How much of what is beyond the glass a drop packs into one step across it, against a flat pane:
// one over its size, and nearly twice that in its rim, where the view turns back on itself.
fn drop_packs(face: f32, size: f32, pixel: f32) -> f32 {
    return min(face * 4.0, 1.0) * (1.0 + 3.2 * face * (1.0 - face)) / max(size, pixel);
}

// Whether a drop of so many pixels across is one, 0…1. Every drop dries to nothing, and the last of
// it was a hard square of the picture, two or three of the window's where the picture is a small one.
fn drop_shows(size: f32, height: f32) -> f32 {
    return smoothstep(0.7, 1.9, size * height);
}

// Drops that run down the pane. Each lives in one cell of a grid that
// itself slides down; inside its cell the drop climbs at the same pace, so
// it hangs still on the glass, then lets go and runs a cell's height. xy:
// which way the drop bends the view, z: how far it has cleared the mist,
// w: how much of the view it packs into itself (`drop_packs`).
fn rain_running(uv: vec2<f32>, scale: f32, phase: f32, seed: f32, amount: f32, height: f32) -> vec4<f32> {
    let wide = 3.2;
    var st = uv * scale * vec2<f32>(wide, 1.0);
    st.y += rain_hash(floor(st.x) * 7.3 + seed) * 10.0 + phase;
    let id = floor(st);
    let gv = st - id - 0.5;
    let n = hash21(id + seed);
    // More rain puts a drop in more of the cells; a drop grows in as its turn comes.
    let on = smoothstep(0.0, 0.15, amount * 1.15 - n);
    if on < 0.01 {
        return vec4<f32>(0.0);
    }
    let pixel = scale / height;
    let tau = fract(phase + n * 17.0);
    let yl = select(0.35 - 0.7 * smoothstep(0.7, 1.0, tau), tau - 0.35, tau < 0.7);
    let xc = (n - 0.5) * 0.4 + 0.05 * sin(uv.y * scale * 9.0 + n * 6.28);
    var p = gv - vec2<f32>(xc, yl);
    p.x /= wide;
    let run = smoothstep(0.7, 0.8, tau) * (1.0 - smoothstep(0.9, 1.0, tau));
    // Stretched while it runs, and always a little heavier below.
    let q = vec2<f32>(p.x, p.y * (1.0 - 0.3 * run) + p.x * p.x * 6.0);
    let r = (0.04 + 0.035 * hash21(id + 3.0 + seed)) * on;
    let m = drop_face(r, 0.55, pixel, length(q)) * drop_shows(r / scale, height);
    var off = q / r * m;
    // What it leaves behind: a wiped path, and beads that shrink as they dry.
    let above = gv.y - yl;
    let w = r * 0.7;
    let trail = (1.0 - smoothstep(w * 0.4, w, abs(p.x))) * smoothstep(0.0, 0.05, above) * (1.0 - smoothstep(0.0, 0.6, above));
    let tp = vec2<f32>(p.x, (fract(gv.y * 9.0 + n * 5.0) - 0.5) / 9.0);
    let tr = r * 0.4 * (1.0 - smoothstep(0.05, 0.6, above)) * step(0.03, above);
    // A bead too small to see is none.
    let bead = max(tr, 0.0005);
    let tm = drop_face(bead, 0.5, pixel, length(tp)) * drop_shows(tr / scale, height);
    off += tp / bead * tm;
    return vec4<f32>(off, max(max(m, tm), trail * 0.65), max(drop_packs(m, r, pixel), drop_packs(tm, bead, pixel)) * scale);
}

// Small drops that land, sit and dry.
fn rain_sitting(uv: vec2<f32>, scale: f32, clock: f32, amount: f32, height: f32) -> vec4<f32> {
    let st = uv * scale;
    let id = floor(st);
    let gv = st - id - 0.5;
    let epoch = clock * 0.1 + hash21(id) * 7.0;
    let born = floor(epoch);
    let life = epoch - born;
    let r = rain_hash2(id + born * 13.1);
    let here = smoothstep(0.0, 0.1, 0.2 + 0.65 * amount - r.y);
    if here <= 0.0 {
        return vec4<f32>(0.0);
    }
    let pixel = scale / height;
    let d = gv - (rain_hash2(id + born * 5.7) - 0.5) * 0.6;
    let size = (0.08 + 0.2 * r.x) * smoothstep(0.0, 0.03, life) * (1.0 - life) * here;
    let m = drop_face(size, 0.5, pixel, length(d)) * drop_shows(size / scale, height);
    return vec4<f32>(d / max(size, 0.001) * m, m, drop_packs(m, size, pixel) * scale);
}

// One heavy drop that hit the pane on a kick, with the ring it throws.
fn rain_strike(uv: vec2<f32>, kick: vec4<f32>, height: f32) -> vec4<f32> {
    let age = kick.x;
    let seed = kick.y;
    let strength = kick.z;
    if strength <= 0.0 || age > 2.6 {
        return vec4<f32>(0.0);
    }
    let pixel = 4.2 / height;
    let st = uv * 4.2 + seed * vec2<f32>(3.1, 7.7);
    let id = floor(st);
    let gv = st - id - 0.5;
    let r = rain_hash2(id + seed);
    if r.x > 0.1 + 0.12 * strength {
        return vec4<f32>(0.0);
    }
    let d2 = gv - (rain_hash2(id + seed + 9.0) - 0.5) * 0.3;
    let d = length(d2);
    let size = (0.09 + 0.08 * r.y) * smoothstep(0.0, 0.05, age) * (1.0 - smoothstep(1.2, 2.6, age));
    let m = drop_face(size, 0.5, pixel, d) * drop_shows(size / 4.2, height);
    // The ring stays inside the drop's own cell, or the next cell would cut it.
    let e = (d - size - age * 0.45) / 0.02;
    let ring = exp(-e * e) * (1.0 - smoothstep(0.0, 0.4, age));
    // The ring bends as steeply as it is thin.
    let packs = max(drop_packs(m, size, pixel), ring * 30.0);
    return vec4<f32>(d2 / max(size, 0.001) * m + d2 / max(d, 0.001) * ring * 0.7, max(m, ring * 0.5), packs * 4.2);
}

// The last three heavy drops, where Metal's has a loop over them.
fn rain_struck(uv: vec2<f32>, k0: vec4<f32>, k1: vec4<f32>, k2: vec4<f32>, height: f32) -> vec4<f32> {
    let a = rain_strike(uv, k0, height);
    let b = rain_strike(uv, k1, height);
    let c = rain_strike(uv, k2, height);
    return vec4<f32>(a.xy + b.xy + c.xy, max(max(a.zw, b.zw), c.zw));
}

// Every drop on the pane at `uv`, in a picture `height` pixels high. xy: which
// way they bend the view, z: how far they have cleared the mist, 0…1, w: how
// far that bend changes over the pane's height, at most.
fn pane_drops(uv: vec2<f32>, height: f32, motion: vec4<f32>, k0: vec4<f32>, k1: vec4<f32>, k2: vec4<f32>) -> vec4<f32> {
    let phase = motion.y;
    let amount = motion.z;
    let a = rain_running(uv, 2.2, phase, 0.0, amount, height);
    let b = rain_running(uv * 1.3 + 3.7, 3.3, phase * 1.4, 11.0, amount, height / 1.3);
    let s1 = rain_sitting(uv, 27.0, motion.x, amount, height);
    let s2 = rain_sitting(uv + 5.3, 13.0, motion.x, amount, height);
    let k = rain_struck(uv, k0, k1, k2, height);
    let off = a.xy + b.xy + s1.xy * 0.6 + s2.xy * 0.7 + k.xy;
    let clear = saturate(max(max(a.z, b.z), max(max(s1.z, s2.z), k.z)));
    let packs = max(max(a.w, b.w * 1.3), max(max(s1.w * 0.6, s2.w * 0.7), k.w));
    return vec4<f32>(off, clear, packs);
}
