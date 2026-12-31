// Trees: each a card that turns with us, lit as the round thing it is a picture of. As we pass, its
// nearer boughs slide over the farther ones: the picture knows how far towards us every leaf is.

@group(0) @binding(2) var smooth_: sampler;
@group(0) @binding(3) var sheet: texture_2d<f32>;

// How many pixels high the sheet is (`SHEET`).
const SHEET_HIGH: f32 = 1792.0;

struct Tree {
    // Its foot, and how tall it is.
    @location(0) at: vec4<f32>,
    // Where its picture is on the sheet: left, top, width and height, as shares of it.
    @location(1) tile: vec4<f32>,
    // Its leaves' colour, and how light its bark is.
    @location(2) leaf: vec4<f32>,
    // Half its width; 1, or -1 to see it from the other side; half its depth; how far its middle is from its foot.
    @location(3) shape: vec4<f32>,
}

struct Leafy {
    @builtin(position) position: vec4<f32>,
    // Across it from -1 to 1, and up it from 0 to 1.
    @location(0) m: vec2<f32>,
    @location(1) p: vec3<f32>,
    @location(2) @interpolate(flat) tile: vec4<f32>,
    @location(3) @interpolate(flat) leaf: vec4<f32>,
    @location(4) @interpolate(flat) shape: vec4<f32>,
    // Which way we look at it, x and z; which of the sheet's sizes to read; how far a leaf slides aside.
    @location(5) @interpolate(flat) way: vec4<f32>,
}

@vertex
fn tree_vertex(@builtin(vertex_index) i: u32, t: Tree) -> Leafy {
    let q = vec2<f32>(select(-1.0, 1.0, i == 1u || i >= 4u), select(0.0, 1.0, i == 2u || i == 3u || i == 5u));
    let far = max(length(t.at.xz), 0.5);
    let d = t.at.xz / far;
    let x = t.shape.w * t.shape.y + q.x * t.shape.x;
    let p = t.at.xyz + vec3<f32>(d.y * x, t.at.w * q.y, -d.x * x);
    let texels = t.tile.w * SHEET_HIGH / t.at.w;
    let pixels = eye.lens.y / (2.0 * eye.lens.w * far);
    let size = min(max(log2(texels / pixels) - 0.35, 0.0), 5.0);
    return Leafy(placed(p), q, p, t.tile, t.leaf, t.shape, vec4<f32>(d, size, 0.42 * d.y * t.shape.z / t.shape.x));
}

// Its picture there: how far towards us, how much sky it has, and what it is, below a half a leaf and
// how light, above it bark; premultiplied.
fn pictured(t: Leafy, m: vec2<f32>, size: f32) -> vec4<f32> {
    let u = saturate(vec2<f32>(0.5 + 0.5 * m.x * t.shape.y, 1.0 - m.y));
    return textureSampleLevel(sheet, smooth_, t.tile.xy + u * t.tile.zw, size) * step(abs(m.x), 1.0);
}

@fragment
fn tree_fragment(in: Leafy) -> @location(0) vec4<f32> {
    let m = in.m;
    let size = in.way.z;
    // Where the leaf that shows here stands when seen from straight ahead: guessed, and guessed again from there.
    var from_ahead = m;
    if abs(in.way.w) > 0.004 {
        for (var i = 0; i < 2; i++) {
            let c = pictured(in, from_ahead, size + 2.0);
            from_ahead.x = m.x - in.way.w * (c.r / max(c.a, 0.02) * 2.0 - 1.0) * smoothstep(0.02, 0.3, c.a);
        }
    }
    let c = pictured(in, from_ahead, size);
    if c.a < 0.004 {
        return vec4<f32>(0.0);
    }
    let deep = c.r / c.a * 2.0 - 1.0;
    let open = c.g / c.a;
    let tone = c.b / c.a;
    let bark = smoothstep(0.46, 0.55, tone);
    let d = in.way.xy;
    let right = vec2<f32>(d.y, -d.x);
    let n = normalize(vec3<f32>(m.x * 0.9, (m.y - 0.52) * 1.7, 0.30 + deep));
    let sun = vec2<f32>(sin(place.low.w), cos(place.low.w));
    let behind = dot(sun, d);
    let limbs = mix(vec3<f32>(0.050, 0.040, 0.032), vec3<f32>(0.42, 0.40, 0.37), square(saturate((tone - 0.56) / 0.40))) * in.leaf.a;
    let own = mix(in.leaf.rgb * (0.40 + 2.5 * tone), limbs, bark);
    // Light from overhead on what looks up, the evening's glow on what looks that way, and a little from all round.
    let side = max(n.x * dot(sun, right) - n.z * behind + 0.25, 0.0) / 1.25;
    var light = place.high.rgb * (0.35 + 0.65 * saturate(n.y * 0.5 + 0.5)) * open * 4.6 + place.middle.rgb * open * (0.62 + 0.48 * n.y) * 2.2
        + place.low.rgb * (side * (0.2 + 0.8 * open) * 0.85 + 0.05);
    let out = vec3<f32>(right.x * n.x - d.x * n.z, n.y, right.y * n.x - d.y * n.z);
    light += lamplight(in.p, normalize(out + vec3<f32>(0.0, -0.15, 0.0))) * 0.318 * (0.25 + 0.75 * open);
    // Thin leaves with the glow behind them let some of it through.
    let through = in.leaf.rgb * vec3<f32>(1.15, 1.25, 0.65) * place.low.rgb * max(behind, 0.0) * open * open * 0.9 * (1.0 - bark);
    return vec4<f32>(hazed(own * light + through, in.p, length(in.p - ours())) * c.a, c.a);
}
