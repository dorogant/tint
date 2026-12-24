// A compartment window from inside. What is beyond it, and in each drop that same view once more,
// upside down and wide; on the pane the breath of whoever sat here, the marks of hands and brushes,
// and the lit compartment, once in each of its two sheets.

struct Pane {
    // How wide the window is against its height, how high a pixel is, how bright all of it comes out,
    // and how bright the drops are.
    size: vec4<f32>,
    // How long the lens is; the sine of the angle water stands on glass at; half the view a drop sees, across and up.
    lens: vec4<f32>,
    // How much breath is on it, how lit the compartment is, how dirty the glass, and how much of the
    // light all round lies over everything.
    look: vec4<f32>,
    // The seats' cloth, in the cover's colours.
    seats: vec4<f32>,
    // The sine and cosine of where we look, how far the horizon is from the middle, and how high we are.
    eye: vec4<f32>,
    // Where the nearest masts stand along the line: the wires hang from one to the next.
    masts: vec4<f32>,
}

@group(0) @binding(0) var<uniform> pane: Pane;
@group(0) @binding(1) var smooth_: sampler;
@group(0) @binding(2) var water: texture_2d<f32>;
@group(0) @binding(3) var tracks: texture_2d<f32>;
// What is beyond: sharp, as far as a drop sees and at all its sizes, and as the glow round each lamp
// and the light all round.
@group(0) @binding(4) var sharp: texture_2d<f32>;
@group(0) @binding(5) var wide: texture_2d<f32>;
@group(0) @binding(6) var glow: texture_2d<f32>;
@group(0) @binding(7) var haze: texture_2d<f32>;
// The compartment by the lights in it, and the marks on the pane.
@group(0) @binding(8) var room: texture_2d<f32>;
@group(0) @binding(9) var marks: texture_2d<f32>;
// How the breath's drops lie, at every pixel of the picture.
@group(0) @binding(10) var grain: texture_2d<f32>;

// The field at a drop's rim: (1 - 1 / REACH²)².
const EDGE: f32 = 0.30864;
const LAMP: vec3<f32> = vec3<f32>(1.0, 0.74, 0.46);
// How bright a full pixel of the compartment's picture is, for each of the four lights in it.
const MOST: vec4<f32> = vec4<f32>(3.6, 0.36, 0.43, 0.82);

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
}

fn wet_at(uv: vec2<f32>) -> Wet {
    let d = vec2<f32>(pane.size.y / pane.size.x, pane.size.y);
    let c = read(water, uv).xy;
    let across = read(water, uv + vec2<f32>(d.x, 0.0)).x - read(water, uv - vec2<f32>(d.x, 0.0)).x;
    let down = read(water, uv + vec2<f32>(0.0, d.y)).x - read(water, uv - vec2<f32>(0.0, d.y)).x;
    let grad = vec2<f32>(across, down) * 0.5;
    let steep = length(grad);
    let out = 1.5 * sqrt(max(1.0 - sqrt(saturate(c.x)), 0.0));
    return Wet(saturate((c.x - EDGE) / max(steep, 0.02) + 0.5), -grad / max(steep, 1e-5) * min(out, 1.0) * pane.lens.y, c.y / max(c.x, 1e-4));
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
    // Towards the rim the water keeps the light to itself, and past the critical angle all of it.
    return light * (1.0 - 0.95 * pow(out, 9.0)) * pane.size.w;
}

// The wires from mast to mast, the lower two over the middle of the other track: how much of them lies there.
fn wires(p: vec2<f32>) -> f32 {
    if p.y > pane.eye.z - 0.06 {
        return 0.0;
    }
    let v = vec2<f32>(p.x, pane.eye.z - p.y) / pane.lens.x;
    let across = v.x * pane.eye.y + pane.eye.x;
    if across > -0.05 {
        return 0.0;
    }
    var sum = 0.0;
    for (var i = 0; i < 4; i++) {
        // How high each is at a mast, and how far it hangs down between two that are 60 metres apart.
        var hang = vec2<f32>(5.42, 0.05);
        if i == 1 {
            hang = vec2<f32>(6.72, 0.95);
        } else if i == 2 {
            hang = vec2<f32>(7.55, 0.95);
        } else if i == 3 {
            hang = vec2<f32>(7.95, 1.05);
        }
        let far = select(-9.60, -13.35, i > 1) / across;
        let z = far * (pane.eye.y - v.x * pane.eye.x);
        var span_ = pane.masts.xy;
        if z > pane.masts.z {
            span_ = pane.masts.zw;
        } else if z > pane.masts.y {
            span_ = pane.masts.yz;
        }
        let long = span_.y - span_.x;
        let u = saturate((z - span_.x) / long);
        // Between two that are far apart it is drawn tighter, or the upper one would hang through the lower.
        let high = hang.x - hang.y * 4.0 * u * (1.0 - u) * square(min(long / 60.0, 1.1));
        let pixel = far * 1.25 * pane.size.y / pane.lens.x;
        let off = abs(pane.eye.w + v.y * far - high) / max(pixel, 0.012);
        sum += (1.0 - smoothstep(0.35, 1.35, off)) * min(1.0, 0.020 / pixel) * 0.9;
    }
    return min(sum, 0.85);
}

@fragment
fn glass_fragment(in: Vertex) -> @location(0) vec4<f32> {
    let uv = vec2<f32>(in.uv.x, 1.0 - in.uv.y);
    let p = (uv - 0.5) * vec2<f32>(pane.size.x, 1.0);
    let fixed_ = p / vec2<f32>(WIDEST, 1.0) + 0.5;
    let around = read(haze, uv).rgb;
    let near = read(glow, uv).rgb;
    let mark = read(marks, fixed_).rg;

    // Breath on the pane, drops too fine to see one by one: it takes the sharpness of what is beyond and
    // gives it back as light, except where water ran.
    let lies = pane.look.x * (0.35 + 1.3 * mark.x);
    let ran = read(tracks, uv).x;
    let grained = read(grain, uv).rg;
    let fine = grained.x;
    let breath = lies * (1.0 - smoothstep(0.10, 0.62, ran + (fine - 0.5) * 0.22));
    let shaken = uv + (grained - 0.5) * 0.0014 * breath;
    let clear = smoothly(sharp, shaken).rgb * 0.82 + near * 0.18 + around * pane.look.w;
    var light = mix(clear, (clear * 0.07 + near * 0.13 + around * 0.86) * (0.92 + 0.16 * fine), breath);
    light += near * 0.175 * bell((ran - 0.32) / 0.14) * lies;
    light *= 1.0 - 0.8 * wires(p);

    // Marks on the glass, seen where a light stands behind them.
    let marked = pane.look.z * mark.y * 2.0;
    light = light * (1.0 - 0.10 * marked) + (near * 0.16 + around * 0.10) * marked;

    // The compartment: its lamp, on what has no colour and on the seats, the corridor's light, and what
    // comes in from outside. Its picture holds the square roots.
    let lit = read(room, fixed_);
    let by = lit * lit * MOST;
    let inside = (LAMP * (by.r * vec3<f32>(1.0, 0.92, 0.82) + by.g * pane.seats.rgb) + vec3<f32>(0.62, 0.80, 1.0) * by.b + around * by.a) * pane.look.y;
    light += inside;

    let wet = wet_at(uv);
    if wet.inside > 0.0 {
        // In every drop hangs the lamp over us, small and bright.
        let hat = bell(length(wet.slope / pane.lens.y - vec2<f32>(-0.10, -0.66)) / 0.13) * smoothstep(0.0025, 0.007, wet.size);
        light = mix(light, through(p, wet) + around * 0.08 + inside * 0.62 + LAMP * pane.look.y * 9.0 * hat, wet.inside);
    }
    let v = uv - 0.5;
    let c = developed(light * pane.size.z, luma(around) * pane.size.z, 1.0 - 0.6 * dot(v, v));
    return vec4<f32>(c + dither(in.position.xy), 1.0);
}
