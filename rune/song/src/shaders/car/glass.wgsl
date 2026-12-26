// The side window of a car from inside, with its wing mirror, and round it the door. What is beyond the glass is out of
// focus: the eye is on the drops, and each of them holds the street once more, upside down and wide.

struct Pane {
    // How wide the window is against its height, how high a pixel is, how bright all of it comes out,
    // and how bright the drops are.
    size: vec4<f32>,
    // How long the lens is; the sine of the angle water stands on glass at; half the view a drop sees, across and up.
    lens: vec4<f32>,
    // How much breath is on it, how dirty the glass is, how much of the light all round lies over everything, and how
    // much of what is beyond comes as the glow about its lamps.
    look: vec4<f32>,
    // The middle of the wing mirror, and half its size.
    mirror: vec4<f32>,
}

@group(0) @binding(0) var<uniform> pane: Pane;
// The street out of focus, the glow about each lamp, and the light all round.
@group(0) @binding(4) var soft: texture_2d<f32>;
@group(0) @binding(6) var glow: texture_2d<f32>;
@group(0) @binding(7) var haze: texture_2d<f32>;
// The street behind us.
@group(0) @binding(8) var back: texture_2d<f32>;
@group(0) @binding(9) var marks: texture_2d<f32>;
@group(0) @binding(10) var grain: texture_2d<f32>;

// The larger of two, with the edge between them rounded.
fn rounded_max(a: f32, b: f32, by: f32) -> f32 {
    let h = saturate(0.5 + 0.5 * (a - b) / by);
    return mix(b, a, h) + by * h * (1.0 - h);
}

// The water as `wet_at` has it, but for where several drops have run into one: there the field is higher than in the middle of any,
// and up close such a drop would be flat, with an edge about it. How far out one is on it is told by how steep the field is, for as
// long as that isn't more than its height allows: a drop that several flowed into is one drop, round at its rim and shallow on top.
fn held_at(uv: vec2<f32>) -> Wet {
    let d = vec2<f32>(pane.size.y / pane.size.x, pane.size.y);
    let c = read(water, uv).xy;
    let across = read(water, uv + vec2<f32>(d.x, 0.0)).x - read(water, uv - vec2<f32>(d.x, 0.0)).x;
    let down = read(water, uv + vec2<f32>(0.0, d.y)).x - read(water, uv - vec2<f32>(0.0, d.y)).x;
    let grad = vec2<f32>(across, down) * 0.5;
    let steep = length(grad);
    let size = c.y / max(c.x, 1e-4);
    let alone = 1.5 * sqrt(max(1.0 - sqrt(saturate(c.x)), 0.0));
    let steepness = steep * size / pane.size.y * 0.5625 / sqrt(max(c.x, EDGE));
    let rounded = max(1.25 - c.x, 0.0);
    let capped = select(c.x, 1.0 - rounded * rounded, c.x > 0.75);
    let among = min(steepness, 1.5 * sqrt(max(1.0 - sqrt(saturate(capped)), 0.0)) + 0.16);
    let pixels = size / pane.size.y;
    let out = min(mix(alone, among, smoothstep(2.5, 6.0, pixels)), 1.0);
    // The rim is a fifth of the way in. Where that is less than a pixel, one would be black and the next one bright.
    let both = saturate(1.6 / max(pixels, 1e-3) - 0.2);
    return Wet(saturate((c.x - EDGE) / max(steep, 0.02) + 0.5), -grad / max(steep, 1e-5) * out * pane.lens.y, size, both);
}

// How far outside the opening of the door a place is, in heights of the window: the sill, which rises towards the rear, the
// roof, and the two posts.
fn outside(p: vec2<f32>) -> f32 {
    let wide = 0.5 * pane.size.x;
    let sill = p.y - 0.418 - 0.030 * p.x / wide;
    let rear = 0.012 + 0.030 * (p.y + 0.5) - p.x - wide;
    let front = p.x - wide - 0.035 + 0.064 * smoothstep(-0.75, 0.35, p.y);
    let roof = -p.y - 0.492 - 0.018 * p.x / wide;
    return rounded_max(rounded_max(sill, rear, 0.085), rounded_max(front, roof, 0.10), 0.085);
}

@fragment
fn glass_fragment(in: Vertex) -> @location(0) vec4<f32> {
    let uv = vec2<f32>(in.uv.x, 1.0 - in.uv.y);
    let p = (uv - 0.5) * vec2<f32>(pane.size.x, 1.0);
    let around = read(haze, uv).rgb;
    let near = read(glow, uv).rgb;
    let mark = read(marks, p / vec2<f32>(WIDEST, 1.0) + 0.5).rg;
    let edge = 1.2 * pane.size.y;

    // Breath on the pane, drops too fine to see one by one: it takes the sharpness of what is beyond and
    // gives it back as light, except where water ran.
    let lies = pane.look.x * (0.35 + 1.3 * mark.x);
    let ran = read(tracks, uv).x;
    let grained = read(grain, uv).rg;
    let breath = lies * (1.0 - smoothstep(0.10, 0.62, ran + (grained.x - 0.5) * 0.22));
    let shaken = uv + (grained - 0.5) * 0.0014 * breath;
    let clear = smoothly(soft, shaken).rgb * (1.0 - pane.look.w) + near * pane.look.w + around * pane.look.z;
    var light = mix(clear, (clear * 0.07 + near * 0.13 + around * 0.86) * (0.92 + 0.16 * grained.x), breath);
    light += near * 0.175 * bell((ran - 0.32) / 0.14) * lies;
    let marked = pane.look.y * mark.y * 2.0;
    light = light * (1.0 - 0.10 * marked) + (near * 0.16 + around * 0.10) * marked;

    // The mirror on the door, a little out of focus: its glass has the street behind us and our own flank, its shell
    // the lamps over it.
    let q = (p - pane.mirror.xy) / pane.mirror.zw;
    if max(abs(q.x), abs(q.y)) < 2.4 {
        let bent = vec2<f32>(q.x * (1.0 + 0.10 * q.y) - 0.05 * q.y, q.y);
        let shape = pow(pow(abs(bent.x), 3.4) + pow(abs(bent.y), 3.4), 1.0 / 3.4);
        let blurred = 0.007 / pane.mirror.w;
        let shell = 1.0 - smoothstep(1.17 - blurred, 1.17 + blurred, shape);
        let glass = 1.0 - smoothstep(1.0 - blurred, 1.0 + blurred, shape);
        let from_foot = abs(p.y - pane.mirror.y - 0.050 - 0.10 * (p.x - pane.mirror.x)) - 0.030;
        let foot = (1.0 - smoothstep(-0.008, 0.008, from_foot)) * step(pane.mirror.x, p.x);
        let rim = 1.0 - smoothstep(-1.1, 0.2, q.y);
        light = mix(light, vec3<f32>(0.0016, 0.0017, 0.0021) + around * (0.02 + 0.16 * rim * rim), max(shell, foot * 0.98));
        var seen = read(back, vec2<f32>(0.5 - 0.5 * bent.x, 0.5 + 0.5 * bent.y)).rgb * vec3<f32>(0.62, 0.72, 0.80) + around * 0.02;
        // The door behind us, with the light of the street along its edge.
        let flank = bent.x - 0.80 + 0.10 * bent.y;
        seen = mix(seen, vec3<f32>(0.0012) + around * (0.03 + 0.30 * bell((flank - 0.05) / 0.05)), smoothstep(-0.03, 0.03, flank));
        light = mix(light, seen, glass);
    }

    let wet = held_at(uv);
    if wet.inside > 0.0 {
        light = mix(light, through(p, wet) + around * 0.10, wet.inside);
    }

    // Rubber round the glass, and then the door, which has only what falls on it.
    let d = outside(p);
    if d > -0.06 {
        let falls = read(haze, vec2<f32>(uv.x, 0.70)).rgb;
        let seal = vec3<f32>(0.0011) + falls * 0.055 * bell((d - 0.0065) / 0.0032);
        let door = vec3<f32>(0.0010, 0.0010, 0.0012) + falls * (0.060 * exp(-max(d - 0.017, 0.0) * 34.0) + 0.006) * smoothstep(0.012, 0.022, d);
        light *= 1.0 - 0.45 * smoothstep(-0.050, 0.0, d);
        light = mix(light, mix(seal, door, smoothstep(0.014, 0.018, d)), smoothstep(-edge, edge, d));
    }
    let v = uv - 0.5;
    let c = developed(light * pane.size.z, luma(around) * pane.size.z, 1.0 - 0.55 * dot(v, v));
    return vec4<f32>(c + dither(in.position.xy), 1.0);
}
