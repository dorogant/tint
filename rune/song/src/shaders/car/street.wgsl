// The ground of a street in the rain, as wide as tint_song's car/street.rs has it: asphalt with water standing where it
// is worn, the kerbs, paving in front of the houses, and the mouths of the side streets. Whatever shines over
// there is in it once more.

// How far off the middle of the street is; from there, how far the kerbs are, and the houses.
const MIDDLE: f32 = 1.87;
const KERB: f32 = 7.43;
const FRONTS: f32 = 11.63;
// How wide the pavements of a side street are, and how round its corners.
const PAVED: f32 = 2.5;
const ROUNDED: f32 = 3.2;

// The nearest side street: how far inside its mouth a place is, below 0 outside, how far from its middle, and how far
// before its first house's end.
fn mouth(z: f32) -> vec3<f32> {
    var nearest = vec3<f32>(-60.0, 60.0, 60.0);
    for (var i = 0; i < 4; i++) {
        let one = place.roads[i];
        if one.w < 0.5 {
            break;
        }
        let from_middle = z - 0.5 * (one.x + one.y);
        let inside = 0.5 * (one.y - one.x) - abs(from_middle);
        if inside > nearest.x {
            nearest = vec3<f32>(inside, from_middle, one.x - z);
        }
    }
    return nearest;
}

// Stripes so wide, with as much between them.
fn striped(x: f32, wide: f32, soft: f32) -> f32 {
    let from_edge = astray(x, 2.0 * wide) - 0.5 * wide;
    return 1.0 - smoothstep(-soft, soft, from_edge);
}

@fragment
fn land_fragment(in: Vertex) -> @location(0) vec4<f32> {
    let view = sighted(in.uv);
    let d = vec3<f32>(view.x * eye.at.w + eye.at.z, view.y, eye.at.w - view.x * eye.at.z);
    if d.y > -9e-4 {
        return vec4<f32>(heaven(d), 0.0005);
    }
    let far = eye.at.x / -d.y;
    let p = d.xz * far;
    let q = vec2<f32>(p.x, p.y + place.way.y);
    let slant = -d.y / length(d);
    let pixel = far * 2.0 * eye.lens.w / eye.lens.y / max(slant, 0.012);
    let soft = pixel * 0.6 + 0.01;

    // The road and the side streets are one, with round corners: how far inside it a place is.
    let off = abs(p.x + MIDDLE);
    let side = mouth(p.y);
    let ways = vec2<f32>(KERB - off, side.x - PAVED);
    let turn = vec2<f32>(ROUNDED) + ways;
    var road = max(ways.x, ways.y);
    if road < 0.0 && min(turn.x, turn.y) > 0.0 {
        road = length(max(turn, vec2<f32>(0.0))) - ROUNDED;
    }
    let paved = 1.0 - smoothstep(-soft, soft, road);

    // What it is made of: worn asphalt, and slabs.
    let near = 1.0 - smoothstep(0.02, 0.12, pixel);
    let slab = vec2<f32>(floor(q.x / 0.6), floor(q.y / 0.6)) + vec2<f32>(0.0, floor(place.way.x * 5000.0 / 0.6));
    let joint = min(astray(q.x + 0.3, 0.6), astray(q.y + 0.3, 0.6));
    let asphalt = 0.034 + 0.030 * soil3(q, vec2<f32>(0.37, 0.21), 5.0);
    let slabs = (0.062 + 0.034 * mix(0.5, hash2(slab), near)) * (1.0 - 0.4 * (1.0 - smoothstep(0.0, 0.02 + pixel, joint)) * near);
    var stone = mix(asphalt, slabs, paved);
    stone = mix(stone, 0.13, 1.0 - smoothstep(0.09, 0.12 + pixel, abs(road + 0.09)));

    // What is painted on it.
    let along = q.y;
    var line = (1.0 - smoothstep(0.06, 0.07 + soft, off)) * step(0.34, abs(fract(along / 9.0) - 0.5) * 2.0) * step(side.x, -7.0);
    // Over our street before a crossing and after it, and over the side street.
    let before = abs(abs(side.y) - 9.8);
    line = max(line, striped(p.x, 0.5, soft) * (1.0 - smoothstep(1.5 - soft, 1.5 + soft, before)) * step(off, KERB - 0.3));
    let over = abs(off - KERB - 2.5);
    line = max(line, striped(side.y + 0.25, 0.5, soft) * (1.0 - smoothstep(1.4 - soft, 1.4 + soft, over)) * smoothstep(-0.02, 0.02, side.x - PAVED - 0.3));
    line = max(line, (1.0 - smoothstep(0.2, 0.2 + soft, abs(off - KERB - 6.3))) * step(side.y, 0.0) * step(PAVED + 0.2, side.x));
    let worn = 0.55 + 0.45 * soil(q, vec2<f32>(3.1, 2.3));
    stone = mix(stone, 0.34 * worn, saturate(line) * 0.62 * step(0.0, road));

    // Water stands where the asphalt is worn, runs along the kerb, and lies thin on all the rest.
    let dips = soil3(q, vec2<f32>(0.55, 0.30), 9.0);
    let gutter = span(road, 0.02, 0.45, 0.05 + pixel);
    let stands = max(smoothstep(0.54, 0.72, dips + 0.05 * (1.0 - paved)), gutter * 0.8);
    // It is asphalt, and no canal: what shines over there is drawn out on it and broken up by its grain, and nowhere
    // does it ripple.
    let fine = 1.0 - smoothstep(0.012, 0.06, pixel);
    let grain = (vec2<f32>(soil(q, vec2<f32>(19.0)), soil(q + 3.7, vec2<f32>(19.0))) - 0.5) * fine;
    let rough = vec2<f32>(soil(q, vec2<f32>(1.7)), soil(q + 9.1, vec2<f32>(1.7))) - 0.5;
    let lean = (grain * 0.07 + rough * 0.012) * (1.0 - 0.7 * stands);
    let m = mirrored_at(view + vec2<f32>(lean.x * slant * 1.6, lean.y));
    let long = textureSampleLevel(wet, smooth_, m, 0.0).rgb;
    let sharp = textureSampleLevel(mirrored, smooth_, m, 0.0).rgb;
    let gives = 0.02 + 0.98 * pow(1.0 - slant, 5.0);
    let back = mix(long, sharp, stands * 0.5) * gives * mix(0.55 + 0.6 * grain.x, 0.95, stands);

    // The light on it: the lamps', the town's, and what falls out of the shops.
    let lamps = streetlight(vec3<f32>(p.x, 0.0, p.y), vec3<f32>(0.0, 1.0, 0.0)) * 0.318;
    let shops = vec3<f32>(1.0, 0.78, 0.52) * place.beat.y * 0.055 * exp(min(off - FRONTS, 0.0) * 0.45) * (1.0 - smoothstep(-2.0, 1.0, side.x));
    var c = stone * vec3<f32>(0.95, 0.98, 1.0) * mix(1.0, 0.5, stands) * (lamps + shops + place.sky.rgb * 0.8) + stone * long * 0.6 + back;
    if off > FRONTS && side.x < 0.0 {
        c = vec3<f32>(0.0);
    }
    return vec4<f32>(hazed(c, vec3<f32>(p.x, 0.0, p.y), length(d) * far), 1.0 / max(far, 1.0));
}
