// The water on a pane and what is seen through it, and how light becomes a picture. The pane's own shader has the
// numbers: `pane.size` is how wide the window is against its height, how high a pixel is, how bright all of it comes
// out and how bright the drops are, and `pane.lens` how long the lens is, the sine of the angle water stands on
// glass at, and half the view a drop sees, across and up.

@group(0) @binding(1) var smooth_: sampler;
@group(0) @binding(2) var water: texture_2d<f32>;
@group(0) @binding(3) var tracks: texture_2d<f32>;
// What is beyond as far as a drop sees, at all its sizes.
@group(0) @binding(5) var wide: texture_2d<f32>;

// The field at a drop's rim: (1 - 1 / REACH²)².
const EDGE: f32 = 0.30864;

fn read(t: texture_2d<f32>, uv: vec2<f32>) -> vec4<f32> {
    return textureSampleLevel(t, smooth_, uv, 0.0);
}

// Smooth between pixels in both ways at once: a lamp a pixel wide stays round when it is enlarged.
fn smoothly(t: texture_2d<f32>, uv: vec2<f32>) -> vec4<f32> {
    let size = vec2<f32>(textureDimensions(t));
    let at = uv * size - 0.5;
    let i = floor(at);
    let f = at - i;
    let f2 = f * f;
    let f3 = f2 * f;
    let w0 = (1.0 - 3.0 * f + 3.0 * f2 - f3) / 6.0;
    let w1 = (4.0 - 6.0 * f2 + 3.0 * f3) / 6.0;
    let w3 = f3 / 6.0;
    let a = w0 + w1;
    let b = 1.0 - a;
    let p = (i - 0.5 + w1 / a) / size;
    let q = (i + 1.5 + w3 / b) / size;
    let upper = read(t, p) * a.x + read(t, vec2<f32>(q.x, p.y)) * b.x;
    let lower = read(t, vec2<f32>(p.x, q.y)) * a.x + read(t, q) * b.x;
    return upper * a.y + lower * b.y;
}

// How light far above white becomes a picture white text can lie on. The curve has a long shoulder, so a
// lamp keeps falling off towards its rim and never turns into a flat disc; the limit is taken on the
// brightness, and the colour is half film's, which bleaches in a lamp's core, and half its own.
fn shown_as(y: f32) -> f32 {
    let r = sqrt(max(y, 0.0));
    return r / (r + 0.42) * y / (y + 0.011);
}

fn fitted(c: vec3<f32>, wanted: f32) -> vec3<f32> {
    let most = max(c.r, max(c.g, c.b));
    if most <= 1.0 {
        return c;
    }
    return wanted + (c - wanted) * ((1.0 - wanted) / (most - wanted));
}

// `around`: the light there is all round, which tells a small lamp in the dark from a wall of light.
fn developed(light: vec3<f32>, around: f32, corners_: f32) -> vec3<f32> {
    let y = max(luma(light), 1e-5);
    let broad = shown_as(around);
    var v = shown_as(y);
    let limit = max(mix(1.0, 0.62, smoothstep(0.40, 0.78, broad)), mix(0.62, 1.0, smoothstep(0.02, 0.24, v - broad)));
    let knee = limit - 0.36;
    if v > knee {
        v = knee + 0.36 * (1.0 - exp((knee - v) / 0.36));
    }
    let wanted = pow(v, 2.2) * corners_;
    let film = pow(vec3<f32>(shown_as(light.r), shown_as(light.g), shown_as(light.b)), vec3<f32>(2.2));
    let bleached = fitted(film * (wanted / max(luma(film), 1e-5)), wanted);
    return pow(saturate(mix(fitted(light * (wanted / y), wanted), bleached, 0.5)), vec3<f32>(1.0 / 2.2));
}

struct Wet {
    // How much of this pixel is water.
    inside: f32,
    // Which way its face leans: 0 in the middle, the sine of its angle at the rim.
    slope: vec2<f32>,
    size: f32,
    // How far a pixel has the drop's dark rim and its middle in it alike.
    both: f32,
}

fn wet_at(uv: vec2<f32>) -> Wet {
    let d = vec2<f32>(pane.size.y / pane.size.x, pane.size.y);
    let c = read(water, uv).xy;
    let across = read(water, uv + vec2<f32>(d.x, 0.0)).x - read(water, uv - vec2<f32>(d.x, 0.0)).x;
    let down = read(water, uv + vec2<f32>(0.0, d.y)).x - read(water, uv - vec2<f32>(0.0, d.y)).x;
    let grad = vec2<f32>(across, down) * 0.5;
    let steep = length(grad);
    let out = 1.5 * sqrt(max(1.0 - sqrt(saturate(c.x)), 0.0));
    return Wet(saturate((c.x - EDGE) / max(steep, 0.02) + 0.5), -grad / max(steep, 1e-5) * min(out, 1.0) * pane.lens.y, c.y / max(c.x, 1e-4), 0.0);
}

fn wide_at(q: vec2<f32>, level: f32) -> vec3<f32> {
    return textureSampleLevel(wide, smooth_, q / pane.lens.zw * 0.5 + 0.5, level).rgb;
}

// What a drop shows. A look leaves the water at a slant and is bent back across the drop: the picture
// stands on its head.
fn through(p: vec2<f32>, wet: Wet) -> vec3<f32> {
    // The weight of a large one hangs in its foot, which is steeper there.
    let heavy = saturate(wet.size * (860.0 / 9.0));
    let n = wet.slope + vec2<f32>(0.0, 0.13 * heavy * (1.0 - dot(wet.slope, wet.slope)));
    let s = min(length(n), 0.985);
    let out = min(1.333 * s, 1.0);
    let turn = n / max(s, 1e-4) * min(tan(min(asin(out) - asin(s), 1.2)), 1.25) * pane.lens.x;
    // As much of the view as one pixel of the drop packs together.
    let packs = pane.size.y / max(wet.size, 2.0 * pane.size.y) * pane.lens.x * (0.35 + 1.1 * s * s);
    let level = log2(max(packs / (2.0 * pane.lens.w / f32(textureDimensions(wide).y)), 1.0));
    let light = vec3<f32>(wide_at(p - turn * 0.975, level).r, wide_at(p - turn, level).g, wide_at(p - turn * 1.03, level).b);
    // Towards the rim the water keeps the light to itself, and past the critical angle all of it: four tenths of a whole drop's.
    return light * (1.0 - 0.95 * mix(pow(out, 9.0), 0.4, wet.both)) * pane.size.w;
}
