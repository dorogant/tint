// The place beyond the glass, in metres: `x` to the right, `y` up and `z` the way the train goes. We are
// at 0, so high above the ground, and everything out there has an `x` below 0.

struct Eye {
    // How high it is; 1, or -1 to see the world as still water has it; the sine and cosine of where it looks.
    at: vec4<f32>,
    // One over the tangents of half the view, across and up; how far the horizon is from its middle, up
    // the picture; one over how many pixels high it is.
    lens: vec4<f32>,
}

struct Place {
    // The haze in the air: its colour, and how much of it a metre holds.
    air: vec4<f32>,
    // The haze that lies on the ground: its colour, and how much of it a metre holds down there.
    lying: vec4<f32>,
    // The light low over the roofs, and how high the haze lies.
    sky: vec4<f32>,
    // The evening's light low down, and where the sun went; higher up; and overhead.
    low: vec4<f32>,
    middle: vec4<f32>,
    high: vec4<f32>,
    // How strongly signs shine, shops, and lamps; seconds that went by.
    beat: vec4<f32>,
    // How far we have come: in stretches of 5000 metres, how far into this one, and in all. The view of
    // still water follows, as in its `Eye`. Last how late it is: 0 in the evening, 1 at night.
    way: vec4<f32>,
    mirror: vec4<f32>,
    // The cover's colours, and that of the lamps.
    tint: array<vec4<f32>, 5>,
    // Street lamps in rows: how far off, how high, how far apart, and where one of them stands; where
    // a row begins and ends, and how strong it is.
    rows: array<vec4<f32>, 4>,
    stands: array<vec4<f32>, 4>,
    // Lakes and rivers: where each begins and ends, how far off its middle is, how round its corners are
    // or how wide it turns; half its width, how ragged its shore is along the line and elsewhere, and 1
    // for a lake or 2 for a river.
    waters: array<vec4<f32>, 4>,
    shores: array<vec4<f32>, 4>,
    // Roads, as rivers are told.
    roads: array<vec4<f32>, 4>,
    // The ground about houses: where it begins and ends, how near it comes; 1 paving, 2 grass.
    floors: array<vec4<f32>, 4>,
}

@group(0) @binding(0) var<uniform> eye: Eye;
@group(0) @binding(1) var<uniform> place: Place;

// Where something is in the picture. Near is 1 and far is 0: a depth told so is as exact far off as close by.
fn placed(p: vec3<f32>) -> vec4<f32> {
    let far = p.x * eye.at.z + p.z * eye.at.w;
    let across = p.x * eye.at.w - p.z * eye.at.z;
    return vec4<f32>(across * eye.lens.x, (p.y * eye.at.y - eye.at.x) * eye.lens.y + eye.lens.z * far, 0.3, far);
}

fn ours() -> vec3<f32> {
    return vec3<f32>(0.0, eye.at.x * eye.at.y, 0.0);
}

// What is left of a light over there, through the haze in the air and the one on the ground.
fn hazed(c: vec3<f32>, p: vec3<f32>, far: f32) -> vec3<f32> {
    let seen = mix(place.air.rgb, c, exp(-far * place.air.a));
    // The lower haze gets thinner the higher one looks.
    let a = eye.at.x / place.sky.a;
    let b = max(p.y, 0.0) / place.sky.a;
    let thick = select((exp(-a) - exp(-b)) / (b - a), exp(-a), abs(b - a) < 1e-3);
    return mix(place.lying.rgb, seen, exp(-far * place.lying.a * thick));
}

// A colour as it is told, or one of the cover's: -1 the first, -2 the second; then how strong it is, and how much of it white.
fn ink(c: vec3<f32>) -> vec3<f32> {
    if c.r < -0.5 {
        return mix(place.tint[u32(-c.r - 0.5)].rgb, vec3<f32>(1.0, 0.90, 0.76), c.b) * c.g;
    }
    return c;
}

// The light of the street lamps on something that looks along `n`.
fn streetlight(p: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
    var sum = 0.0;
    for (var r = 0; r < 4; r++) {
        let row = place.rows[r];
        let stand = place.stands[r];
        if row.z <= 0.0 {
            break;
        }
        // Sixty metres from the last one there is nothing left of it.
        if p.z < stand.x - 60.0 || p.z > stand.y + 60.0 {
            continue;
        }
        let nearest = round((p.z - row.w) / row.z);
        for (var j = -1; j <= 1; j++) {
            let z = (nearest + f32(j)) * row.z + row.w;
            if z < stand.x || z > stand.y {
                continue;
            }
            let to = vec3<f32>(row.x - p.x, row.y - p.y, z - p.z);
            let far2 = max(dot(to, to), 0.6);
            let way = to / sqrt(far2);
            sum += stand.z * max(dot(n, way), 0.0) * (0.07 + 0.93 * pow(max(way.y, 0.0), 1.3)) / far2;
        }
    }
    return place.tint[4].rgb * sum;
}

// The light that falls out of the train's windows at night: it goes along with us, and the land runs through it.
// A window is 1.3 metres wide and there is one every two metres; the farther off, the more their lights are one.
fn ours_light(p: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
    if place.way.w <= 0.0 {
        return vec3<f32>(0.0);
    }
    let off = -p.x;
    let from_window = vec3<f32>(off, 2.5 - p.y, 0.0);
    let far2 = dot(from_window, from_window);
    let facing = max(dot(n, from_window) / sqrt(far2), 0.0) * 0.75 + 0.25;
    let one = 0.5 + 0.5 * cos((p.z + 0.35) * PI);
    let shafts = mix(smoothstep(0.18, 0.72, one) * 1.55, 0.86, smoothstep(3.0, 10.0, off));
    // Under the sill there is none of it: the light of a lamp in the ceiling comes to the ground two metres out.
    return vec3<f32>(1.0, 0.72, 0.42) * place.way.w * facing * shafts * smoothstep(1.6, 4.2, off + p.y * 0.8) * square(24.0 / (24.0 + far2)) * 0.96;
}

// All the light on something that looks along `n` but the sky's.
fn lamplight(p: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
    return streetlight(p, n) + ours_light(p, n) * 3.14;
}

// The same lamps as something smooth has them, seen on along `way`.
fn gleam(p: vec3<f32>, way: vec3<f32>, sharp: f32) -> vec3<f32> {
    var sum = 0.0;
    for (var r = 0; r < 4; r++) {
        let row = place.rows[r];
        let stand = place.stands[r];
        if row.z <= 0.0 {
            break;
        }
        let nearest = round((p.z + way.z * 6.0 - row.w) / row.z);
        for (var j = -1; j <= 1; j++) {
            let z = (nearest + f32(j)) * row.z + row.w;
            if z < stand.x || z > stand.y {
                continue;
            }
            sum += stand.z * exp((dot(way, normalize(vec3<f32>(row.x - p.x, row.y - p.y, z - p.z))) - 1.0) * sharp);
        }
    }
    return place.tint[4].rgb * sum * 0.02;
}
