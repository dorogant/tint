// Lamps, as points of light that never get smaller than a pixel: they only get weaker. And the light
// under one in the haze, and what it lays on the ground. A car's (3) may come so close that one sees where such a point
// ends, so theirs fall off to nothing there.

struct Lamp {
    // Where it is, and its radius.
    @location(0) at: vec4<f32>,
    // Its light, and which of the three it is.
    @location(1) color: vec4<f32>,
}

struct Lit {
    @builtin(position) position: vec4<f32>,
    @location(0) q: vec2<f32>,
    @location(1) @interpolate(flat) color: vec4<f32>,
    // How far below the lamp, or how large the light on the ground is.
    @location(2) own: f32,
}

@vertex
fn lamp_vertex(@builtin(vertex_index) i: u32, lamp: Lamp) -> Lit {
    let q = vec2<f32>(select(-1.0, 1.0, i == 1u || i >= 4u), select(-1.0, 1.0, i == 2u || i == 3u || i == 5u));
    let at = placed(lamp.at.xyz);
    let light = ink(lamp.color.rgb) * place.beat.z * exp(-max(at.w, 0.0) * place.air.a);
    let kind = lamp.color.a;
    // Nothing is behind us, and still water has no light on it.
    if at.w < 0.6 || (kind == 2.0 && eye.at.y < 0.0) {
        return Lit(vec4<f32>(2.0, 2.0, 2.0, 1.0), q, vec4<f32>(0.0), 0.0);
    }
    if kind == 1.0 {
        let y = q.y * 0.5 + 0.5;
        var foot = placed(vec3<f32>(lamp.at.x, lamp.at.y * y, lamp.at.z));
        foot.x += q.x * lamp.at.w * (1.12 - y) * eye.lens.x;
        return Lit(foot, vec2<f32>(q.x, y), vec4<f32>(light, 1.0), 1.0 - y);
    }
    if kind == 2.0 {
        let ground = placed(vec3<f32>(lamp.at.x + q.x * lamp.at.w, 0.03, lamp.at.z + q.y * lamp.at.w));
        return Lit(ground, q, vec4<f32>(light, 2.0), lamp.at.w);
    }
    let wide = lamp.at.w * eye.lens.xy / at.w;
    let shown = max(wide, vec2<f32>(eye.lens.w * eye.lens.x / eye.lens.y, eye.lens.w) * 1.3);
    let left = square(wide.y / shown.y);
    // A little nearer than it is, or its own post would hide it.
    return Lit(vec4<f32>(at.xy + q * shown * 2.5 * at.w, at.z * (1.0 + 0.35 / at.w), at.w), q * 2.5, vec4<f32>(light * left, kind), 0.0);
}

@fragment
fn lamp_fragment(in: Lit) -> @location(0) vec4<f32> {
    if in.color.a == 1.0 {
        let fall = square(1.0 - in.q.x * in.q.x) / (0.12 + in.own * in.own * 6.0);
        return vec4<f32>(in.color.rgb * fall * (1.0 - smoothstep(0.75, 1.0, in.own) * 0.6), 0.0);
    }
    let r2 = dot(in.q, in.q);
    if in.color.a == 2.0 {
        let g = in.q * in.own;
        let puddles = 0.10 + 1.1 * square(fbm3(g * vec2<f32>(0.45, 0.22) + in.own));
        return vec4<f32>(in.color.rgb * square(saturate(1.0 - r2)) / (0.25 + r2 * 3.0) * puddles * (0.75 + 0.5 * noise(g * 3.0)), 0.0);
    }
    if in.color.a == 3.0 {
        // A small core, and the glare about it: with the one alone a headlight in the mirror is a flat disc.
        return vec4<f32>(in.color.rgb * (1.5 * exp(-3.4 * r2) + 0.05 * exp(-0.6 * r2)) * square(saturate(1.0 - r2 / 6.25)), 0.0);
    }
    return vec4<f32>(in.color.rgb * exp(-r2), 0.0);
}
