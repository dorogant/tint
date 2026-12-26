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
    // The seats' cloth, in the cover's colours, and how late it is: 0 in the evening, 1 at night, when the eye is on
    // the drops, and all that is beyond them or in the glass is out of focus.
    seats: vec4<f32>,
    // The sine and cosine of where we look, how far the horizon is from the middle, and how high we are.
    eye: vec4<f32>,
    // Where the nearest masts stand along the line: the wires hang from one to the next.
    masts: vec4<f32>,
    // What the glass leaves of the place beyond it: as it is, a little and further out of focus, and as a glow.
    misted: vec4<f32>,
}

@group(0) @binding(0) var<uniform> pane: Pane;
// What is beyond: sharp, and as the glow round each lamp and the light all round.
@group(0) @binding(4) var sharp: texture_2d<f32>;
@group(0) @binding(6) var glow: texture_2d<f32>;
@group(0) @binding(7) var haze: texture_2d<f32>;
// The compartment by the lights in it, and the marks on the pane.
@group(0) @binding(8) var room: texture_2d<f32>;
@group(0) @binding(9) var marks: texture_2d<f32>;
// How the breath's drops lie, at every pixel of the picture.
@group(0) @binding(10) var grain: texture_2d<f32>;
// By night: what is beyond, a little and further out of focus, and the compartment as well.
@group(0) @binding(11) var misted: texture_2d<f32>;
@group(0) @binding(12) var soft: texture_2d<f32>;
@group(0) @binding(13) var soft_room: texture_2d<f32>;

const LAMP: vec3<f32> = vec3<f32>(1.0, 0.74, 0.46);
// How far the wires are out of focus at night, in heights of the window.
const BLURRED: f32 = 0.0030;
// How bright a full pixel of the compartment's picture is, for each of the four lights in it.
const MOST: vec4<f32> = vec4<f32>(3.6, 0.36, 0.43, 0.82);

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
        let away = abs(pane.eye.w + v.y * far - high);
        var wire = (1.0 - smoothstep(0.35, 1.35, away / max(pixel, 0.012))) * min(1.0, 0.020 / pixel);
        if pane.seats.w > 0.0 {
            let blurred = max(pane.seats.w * BLURRED * far / pane.lens.x, 0.45 * pixel);
            wire = mix(wire, bell(away / (1.414 * blurred)) * min(1.0, 0.030 / (2.507 * blurred)), min(pane.seats.w * 4.0, 1.0));
        }
        sum += wire * 0.9;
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
    var clear = near * pane.misted.w + around * pane.look.w;
    if pane.misted.x > 0.0 {
        clear += smoothly(sharp, shaken).rgb * pane.misted.x;
    }
    if pane.misted.y > 0.0 {
        clear += smoothly(misted, shaken).rgb * pane.misted.y + smoothly(soft, uv).rgb * pane.misted.z;
    }
    var light = mix(clear, (clear * 0.07 + near * 0.13 + around * 0.86) * (0.92 + 0.16 * fine), breath);
    light += near * 0.175 * bell((ran - 0.32) / 0.14) * lies;
    light *= 1.0 - 0.8 * wires(p);

    // Marks on the glass, seen where a light stands behind them.
    let marked = pane.look.z * mark.y * 2.0;
    light = light * (1.0 - 0.10 * marked) + (near * 0.16 + around * 0.10) * marked;

    // The compartment: its lamp, on what has no colour and on the seats, the corridor's light, and what
    // comes in from outside. Its picture holds the square roots.
    let lit = mix(read(room, fixed_), read(soft_room, fixed_), pane.seats.w);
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
