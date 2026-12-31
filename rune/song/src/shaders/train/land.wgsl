// The ground an hour after sunset: fields, the bed of the line, roads, and water that has the sky and all
// that stands about it once more.

// A road or a river comes out of the distance, turns, goes along the line and leaves it the same way.
// How far a place is from its middle, below 0 on the inner side of its bends, and how far along it.
fn beside(p: vec2<f32>, way: vec4<f32>) -> vec2<f32> {
    let off = p.x - (way.z - way.w);
    let after = p.y > way.y;
    let past = max(select(way.x - p.y, p.y - way.y, after), 0.0);
    if past <= 0.0 {
        return vec2<f32>(off - way.w, p.y - way.x);
    }
    var at: vec2<f32>;
    if off > 0.0 {
        at = vec2<f32>(length(vec2<f32>(off, past)) - way.w, way.w * atan2(past, off));
    } else {
        at = vec2<f32>(past - way.w, way.w * PI * 0.5 - off);
    }
    return vec2<f32>(at.x, select(-at.y, way.y - way.x + at.y, after));
}

// Both end at the woods at the end of the land, a little sooner or later.
fn reaches(p: vec2<f32>) -> f32 {
    return smoothstep(-332.0, -322.0, p.x);
}

// How far inside a lake a place is: a box with round corners.
fn inland(p: vec2<f32>, water: vec4<f32>, wide: f32) -> f32 {
    let past = abs(p - vec2<f32>(water.z, (water.x + water.y) * 0.5)) - vec2<f32>(wide, (water.y - water.x) * 0.5) + water.w;
    return water.w - length(max(past, vec2<f32>(0.0))) - min(max(past.x, past.y), 0.0);
}

struct Spot {
    // On the ground: so far off to the side and along, as we see it, and as this stretch of the way has it.
    p: vec2<f32>,
    q: vec2<f32>,
    // How many metres a pixel takes there, and how steeply one looks at it.
    pixel: f32,
    slant: f32,
    // The sky's light on it, the lamps' light, and what it has of the world as wet ground does.
    sky: vec3<f32>,
    lamps: vec3<f32>,
    shine: vec3<f32>,
}

// Each field is its own strip of land, ploughed or grown its own way.
fn field(at: Spot) -> vec3<f32> {
    let strip = vec2<f32>(floor((at.q.x + 7.0 * sin(at.q.y * (2.0 * PI / 1250.0))) / 58.0), floor(at.q.y / 125.0) + place.way.x * 40.0);
    let h = hash22(strip + 40.0);
    let way = select(vec2<f32>(1.0, 0.0), vec2<f32>(0.28, 0.96), h.y > 0.55);
    let rows = mix(0.5 + 0.5 * sin(dot(at.q, way) * (2.0 * PI / 1.6)), 0.5, smoothstep(0.25, 0.8, at.pixel / 1.6));
    let grown = mix(vec3<f32>(0.050, 0.046, 0.030), vec3<f32>(0.036, 0.056, 0.026), h.x);
    return grown * (0.55 + 0.7 * rows) * (0.7 + 0.6 * soil3(at.q, vec2<f32>(0.21), 0.0)) * at.sky * 3.0;
}

// The bed of the line, with the other track on it.
fn track(at: Spot, c: vec3<f32>, bed: f32) -> vec3<f32> {
    let gravel = vec3<f32>(0.07, 0.066, 0.062) * at.sky * 2.0 * (0.6 + 0.8 * soil(at.q, vec2<f32>(5.0)));
    let thin = 0.05 + at.pixel * 0.6;
    let rail = max(bell(abs(abs(at.q.x + 4.5) - 0.72) / thin), bell(abs(abs(at.q.x + 9.6) - 0.72) / thin));
    let under = step(abs(abs(at.q.x + 7.05) - 2.55), 1.25) * (1.0 - smoothstep(0.1, 0.4, at.pixel));
    let sleeper = smoothstep(0.35, 0.5, abs(fract(at.q.y / 0.625) - 0.5)) * under;
    let puddles = smoothstep(0.52, 0.66, soil3(at.q, vec2<f32>(0.55, 0.23), 9.0));
    let lies = mix(c, gravel, bed) * (1.0 - 0.45 * sleeper);
    let steel = (place.low.rgb * 0.40 + vec3<f32>(0.002) + at.shine * 0.75) * rail * min(1.0, 0.09 / thin);
    return lies + steel + at.shine * (0.030 + 0.30 * puddles) * bed * (1.0 - 0.5 * sleeper);
}

// What lies about the houses: grass, and paving with the lamps drawn out on it.
fn floored(at: Spot, sort: f32) -> vec3<f32> {
    if sort > 1.5 {
        return vec3<f32>(0.030, 0.040, 0.018) * (0.7 + 0.6 * soil3(at.q, vec2<f32>(0.37), 0.0)) * at.sky * 3.0;
    }
    let slab = vec2<f32>(floor(at.q.x / 1.5), floor(at.q.y) + place.way.x * 5000.0);
    let stone = 0.86 + 0.24 * hash2(slab) * (1.0 - smoothstep(0.15, 0.6, at.pixel));
    let puddles = smoothstep(0.35, 0.75, soil3(at.q, vec2<f32>(0.55, 0.24), 3.0));
    return vec3<f32>(0.060, 0.058, 0.056) * stone * at.sky * 2.2 + at.shine * (0.09 + 0.36 * puddles);
}

fn road(at: Spot, along: vec2<f32>) -> vec3<f32> {
    let dash = step(0.45, abs(fract(along.y / 10.0) - 0.5) * 2.0);
    let line = bell(along.x / (0.07 + at.pixel)) * dash * min(1.0, 0.10 / (at.pixel + 0.02));
    let worn = 0.7 + 0.5 * fbm3(along * vec2<f32>(1.1, 0.16) + 60.0);
    return vec3<f32>(0.040) * worn * at.sky * 2.0 + at.shine * (0.12 + 0.36 * noise(along * vec2<f32>(1.3, 0.5) + 60.0))
        + vec3<f32>(0.30) * line * (at.sky + at.lamps * 2.0);
}

// Still water has the sky, and every light on the other shore, a little shaken.
fn water(at: Spot, view: vec2<f32>) -> vec3<f32> {
    let clock = place.beat.w;
    let ripples = vec2<f32>(soil(at.q + vec2<f32>(clock * 0.39, 0.0), vec2<f32>(0.9, 0.35)), soil(at.q - vec2<f32>(clock * 0.24, 0.0), vec2<f32>(2.1, 0.8)));
    let wave = (ripples - 0.5) * (1.0 - smoothstep(0.6, 3.0, at.pixel));
    let m = mirrored_at(view + vec2<f32>(wave.x * 0.004, (wave.x + wave.y) * 0.016));
    let seen = mix(textureSampleLevel(wet, smooth_, m, 0.0).rgb, textureSampleLevel(mirrored, smooth_, m, 0.0).rgb, 0.55);
    return seen * (0.04 + 0.96 * pow(1.0 - at.slant, 5.0)) + vec3<f32>(0.0006, 0.0010, 0.0014);
}

@fragment
fn land_fragment(in: Vertex) -> @location(0) vec4<f32> {
    let view = sighted(in.uv);
    let d = vec3<f32>(view.x * eye.at.w + eye.at.z, view.y, eye.at.w - view.x * eye.at.z);
    if d.y > -9e-4 {
        return vec4<f32>(heaven(d), 0.0005);
    }
    let far = eye.at.x / -d.y;
    var at: Spot;
    at.p = d.xz * far;
    at.q = vec2<f32>(at.p.x, at.p.y + place.way.y);
    at.slant = -d.y / length(d);
    at.pixel = far * 2.0 * eye.lens.w / eye.lens.y / max(at.slant, 0.012);
    at.sky = place.middle.rgb * 0.55 + place.low.rgb * 0.25;
    at.lamps = streetlight(vec3<f32>(at.p.x, 0.0, at.p.y), vec3<f32>(0.0, 1.0, 0.0)) * 0.318;
    // What comes out of our own windows lies on everything as the sky's light does.
    at.sky += ours_light(vec3<f32>(at.p.x, 0.0, at.p.y), vec3<f32>(0.0, 1.0, 0.0));
    at.shine = textureSampleLevel(wet, smooth_, mirrored_at(view), 0.0).rgb;

    var c = field(at);
    if abs(at.q.x) < 16.0 {
        c = track(at, c, 1.0 - smoothstep(11.6, 13.4, abs(at.q.x) + soil(at.q, vec2<f32>(0.8)) * 1.2));
    }
    for (var i = 0; i < 4; i++) {
        let floor_ = place.floors[i];
        if floor_.w < 0.5 {
            break;
        }
        let ragged = select(0.0, 2.4 * (soil(at.q, vec2<f32>(0.45)) - 0.5), floor_.w > 1.5);
        let there = cover(at.p + ragged, vec2<f32>(-170.0, floor_.x), vec2<f32>(floor_.z, floor_.y), vec2<f32>(at.pixel + 0.4));
        if there > 0.004 {
            c = mix(c, floored(at, floor_.w), there);
        }
    }
    for (var i = 0; i < 4; i++) {
        let way = place.roads[i];
        if way.w <= 0.0 {
            break;
        }
        let along = beside(at.p, way);
        let there = (1.0 - smoothstep(3.2 - at.pixel, 3.2 + at.pixel, abs(along.x))) * reaches(at.p);
        if there > 0.004 {
            c = mix(c, road(at, along), there);
        }
    }
    c += vec3<f32>(0.05, 0.05, 0.04) * at.lamps;
    for (var i = 0; i < 4; i++) {
        let lake = place.waters[i];
        let shore = place.shores[i];
        if shore.w < 0.5 {
            break;
        }
        var inside: f32;
        var ragged: f32;
        if shore.w < 1.5 {
            // The near shore keeps to its reeds, and the ends wander.
            inside = inland(at.p, lake, shore.x);
            ragged = mix(select(0.5, 0.22, at.p.x > lake.z), 1.0, smoothstep(40.0, 0.0, min(at.p.y - lake.x, lake.y - at.p.y)));
        } else {
            inside = shore.x - abs(beside(at.p, lake).x);
            ragged = mix(shore.y, shore.z, smoothstep(0.0, 30.0, max(lake.x - at.p.y, at.p.y - lake.y)));
        }
        if inside < -16.0 {
            continue;
        }
        let wander = ((soil3(at.q, vec2<f32>(0.045), 0.0) - 0.5) * 26.0 + (soil(at.q, vec2<f32>(0.4)) - 0.5) * 1.6) * ragged;
        let there = smoothstep(-at.pixel - 0.25, at.pixel + 0.25, inside + wander) * select(1.0, reaches(at.p), shore.w > 1.5);
        if there > 0.004 {
            c = mix(c, water(at, view), there);
        }
    }
    let away = length(d) * far;
    return vec4<f32>(hazed(c, vec3<f32>(at.p.x, 0.0, at.p.y), away), 1.0 / max(far, 1.0));
}
