// What one can see past or through, so that it can't be drawn with the rest: gables cut to a shape,
// lattices, arches, railings, letters on a roof, somebody who waits, whatever was turned on a lathe,
// and cars, which are rounder than their box.

@vertex
fn cutout_vertex(@builtin(vertex_index) i: u32, t: Thing) -> Seen {
    let kind = i32(t.at.w);
    if kind == 3 {
        // A car's box is turned to where it goes.
        let ahead = vec3<f32>(t.made.x, 0.0, t.made.y);
        let aside = vec3<f32>(ahead.z, 0.0, -ahead.x);
        let to = ours() - t.at.xyz;
        let f = face(i, vec3<f32>(dot(to, aside), to.y, dot(to, ahead)));
        let p = t.at.xyz + (aside * f.l.x * t.size.x) + (ahead * f.l.z * t.size.z) + vec3<f32>(0.0, f.l.y * t.size.y, 0.0);
        return Seen(placed(p), p, aside * f.n.x + ahead * f.n.z + vec3<f32>(0.0, f.n.y, 0.0), t.at, t.size, t.color, t.made);
    }
    if kind == 26 {
        // A card that turns with us.
        let to = normalize(ours() - t.at.xyz).xz;
        let aside = normalize(vec3<f32>(to.y, 0.0, -to.x));
        let q = corner(min(i, 5u)) * step(f32(i), 5.5);
        let p = t.at.xyz + aside * q.x * t.size.x + vec3<f32>(0.0, q.y * t.size.y, 0.0);
        return Seen(placed(p), p, vec3<f32>(-aside.z, 0.0, aside.x), t.at, t.size, t.color, t.made);
    }
    let f = face(i, ours() - t.at.xyz);
    var p = t.at.xyz + f.l * t.size.xyz;
    if kind == 21 && f.l.y > 0.0 {
        p -= vec3<f32>(f.l.x * t.size.x, 0.0, f.l.z * t.size.z) * (1.0 - t.made.w);
    }
    var at = placed(p);
    if kind == 24 && t.made.x == 11.0 {
        // A hill counts as being as far off as its middle: what stands on this side of it is before it.
        at.z *= at.w / (at.w + t.size.x);
    }
    return Seen(at, p, f.n, t.at, t.size, t.color, t.made);
}

// How far inside a gable, in half its widths: `x` from its middle, `a` from its foot (0) to its top (1).
fn gabled(x: f32, a: f32, sort: i32) -> f32 {
    if sort == 1 {
        // Steps.
        return 1.0 - floor(a * 5.0) * 0.185 - x;
    }
    if sort == 2 {
        // A bell.
        return 0.20 + 0.80 * (1.0 - smoothstep(0.0, 0.78, a)) * (1.0 - 0.16 * sin(a * 12.0)) - x - step(0.90, a) * (a - 0.90) * 2.0;
    }
    if sort == 3 {
        // A neck between two scrolls.
        return 0.42 + 0.58 * exp(-max(a - 0.08, 0.0) * 10.0) - x - max(a - 0.86, 0.0) * 3.0;
    }
    if sort == 4 {
        return sqrt(max(1.0 - a * a, 0.0)) - x;
    }
    return 1.0 - a - x;
}

// A front with its gable cut to a shape. After the point of `made.w`: how much light washes up it.
fn gable_front(t: Seen, look: Look) -> vec4<f32> {
    let paint = ink(t.color.rgb);
    let sky = place.sky.rgb * (0.35 + 0.8 * exp(-t.p.y / 11.0));
    if !look.front {
        let light = lamplight(t.p, t.n) * 0.318 + sky;
        return vec4<f32>(paint * light * 0.6, step(look.v, look.tall - min(look.tall * 0.5, look.wide * 0.6)));
    }
    let shape = i32(t.made.w);
    let wash = fract(t.made.w);
    let high = min(look.tall * 0.5, look.wide * 0.60);
    let a = (look.v - look.tall + high) / high;
    let x = abs(look.u / look.wide * 2.0 - 1.0);
    let inside = gabled(x, a, shape);
    if a > 0.0 && inside < 0.0 {
        return vec4<f32>(0.0);
    }
    // Its foot has windows, like the wall under it.
    if a <= 0.16 && inside * look.wide * 0.5 >= 0.16 || a <= 0.0 {
        return vec4<f32>(facade(t, look, i32(t.made.x), wash), 1.0);
    }
    let light = lamplight(t.p, t.n) * 0.318 + sky + WASH * wash * 0.22;
    let rim = max(1.0 - smoothstep(0.10, 0.24, inside * look.wide * 0.5), step(gabled(x, a + 0.22 / high, shape), 0.0)) * (1.0 - smoothstep(0.12, 0.5, look.soft.x));
    var c = mix(paint * (0.85 + 0.3 * fbm3(vec2<f32>(look.u, look.v))), vec3<f32>(0.40), rim * 0.8) * light;
    let hatch = cover(vec2<f32>(look.u - look.wide * 0.5, look.v - look.tall + high * 0.62), vec2<f32>(-0.42, 0.0), vec2<f32>(0.42, 0.95), look.soft);
    c = mix(c, select(vec3<f32>(0.003), vec3<f32>(0.35, 0.23, 0.12), rnd(t.size.w, 90.0) > 0.45), hatch * step(a, 0.75));
    return vec4<f32>(c, 1.0);
}

// Steel in crosses. `made`: how high a panel is, how thick a bar, how wide its top is against its foot.
fn steel(t: Seen, look: Look, light: vec3<f32>) -> vec4<f32> {
    let half_ = look.wide * 0.5 * mix(1.0, t.made.w, look.v / look.tall);
    let x = abs(look.u - look.wide * 0.5);
    let thick = max(t.made.z * 0.5, look.soft.x * 0.8);
    let q = fract(look.v / t.made.y);
    let slant = abs(x - half_ * abs(q * 2.0 - 1.0)) * 0.75;
    let bar = min(min(half_ - x, slant), min(q, 1.0 - q) * t.made.y);
    // Thinner than a pixel it widens to one and dims to match.
    return vec4<f32>(ink(t.color.rgb) * (light + place.sky.rgb * 0.25) * min(1.0, t.made.z * 0.5 / thick), step(bar, thick) * step(abs(t.n.y), 0.5));
}

// Arches. `made`: from one to the next, half an opening, how high it springs.
fn arches(t: Seen, look: Look, light: vec3<f32>) -> vec4<f32> {
    let paint = ink(t.color.rgb);
    let q = vec2<f32>(look.u - floor(look.u / t.made.y) * t.made.y - t.made.y * 0.5, look.v);
    let inside = select(-1.0, arched(q, t.made.z, t.made.w, 0.0), look.front);
    let lit = light + WASH * t.color.a * (0.1 + 0.9 * exp(-look.v / (1.5 + look.tall * 0.35)));
    if inside > 0.0 {
        // How thick the wall is, seen through the opening.
        let e = q + vec2<f32>(look.d.z, look.d.y) / max(abs(look.d.x), 0.05) * 2.0 * t.size.x;
        return vec4<f32>(paint * lit * 0.42, step(min(arched(e, t.made.z, t.made.w, 0.0), e.y + 0.2), 0.0));
    }
    let rim = 1.0 - smoothstep(0.30, 0.34, -inside);
    let band = span(look.v, look.tall - 1.1, look.tall - 0.8, look.soft.y);
    return vec4<f32>(paint * courses(look.u, look.v, 0.9, 0.45, 0.28, max(look.foot.x, look.foot.y)) * lit * (1.0 + 0.35 * rim + 0.5 * band), 1.0);
}

// Letters of light that stand on a roof. `made`: which word, of how many letters, and how bright.
fn roof_letters(t: Seen, look: Look) -> vec4<f32> {
    if !look.front {
        return vec4<f32>(0.0);
    }
    let many = t.made.y;
    let c = ink(t.color.rgb);
    let at = vec2<f32>((look.u - look.wide * 0.5) / look.wide * many * sign(t.n.x), look.v / look.tall);
    let k = spell(WORDS[u32(t.made.x)], u32(many), at, look.soft / vec2<f32>(look.wide / many, look.tall));
    let core = mix(c, vec3<f32>(1.0, 0.95, 0.88) * luma(c) * 1.4, 0.35 * smoothstep(0.6, 1.0, k));
    return vec4<f32>(core * t.made.z * k * place.beat.x, step(0.12, k));
}

// How wide a turned thing is at a height from 0 to 1, against its widest.
fn turned_at(y: f32, shape: i32) -> f32 {
    if shape == 2 {
        // An onion and its spike.
        let a = (y - 0.06) / 0.76;
        if a < 0.0 {
            return 0.62;
        }
        if a < 0.28 {
            return mix(0.64, 1.0, sin(a / 0.28 * PI * 0.5));
        }
        return select(0.035, max(pow(max(cos((a - 0.28) / 0.72 * PI * 0.5), 0.0), 1.55), 0.035), a < 1.0);
    }
    if shape == 3 {
        // A dome.
        return sqrt(max(1.0 - y * y, 0.0));
    }
    if shape == 5 {
        // A chimney, or a mill.
        return mix(1.0, 0.60, y) + 0.07 * step(0.955, y);
    }
    if shape == 7 {
        // A silo.
        return select(sqrt(max(1.0 - square((y - 0.93) / 0.07), 0.0)), 1.0, y < 0.93);
    }
    if shape == 8 {
        // A turret under its hat.
        return select(select((1.0 - y) / 0.40, 0.96, y < 0.60), 0.80, y < 0.56);
    }
    if shape == 11 {
        // A hill, which comes out of the land without an edge (`rises`).
        return pow(max(1.0 - sqrt(y), 0.0), 0.33333);
    }
    if shape == 10 {
        // A drum with a dome on it, and a lantern on that.
        if y < 0.48 {
            return select(1.0, 0.86, y < 0.44);
        }
        if y < 0.80 {
            return 0.90 * sqrt(max(1.0 - square((y - 0.48) / 0.34), 0.0)) + 0.10;
        }
        return 0.24 * (1.0 - smoothstep(0.90, 1.0, y));
    }
    return 1.0;
}

// Turned on a lathe: the look goes on from the box until it meets it. `made`: its shape; what it is of,
// 0 plaster, 1 brick, 2 metal, 3 concrete; light washed up it; 1 for the windows of a stair.
fn turned(t: Seen, look: Look) -> vec4<f32> {
    let foot = vec3<f32>(t.at.x, t.at.y - t.size.y, t.at.z);
    let wide = t.size.x;
    let high = 2.0 * t.size.y;
    let shape = i32(t.made.x);
    let from_foot = t.p - foot;
    var far = 0.0;
    var met = false;
    for (var i = 0; i < 26; i++) {
        let q = from_foot + look.d * far;
        let y = q.y / high;
        if (y > 1.0 && look.d.y > 0.0) || far > 5.0 * wide {
            break;
        }
        let off = length(q.xz) - turned_at(saturate(y), shape) * wide;
        if off < 0.02 + 0.0006 * look.far {
            met = y >= 0.0 && y <= 1.0;
            break;
        }
        far += max(off * 0.62, 0.02 * wide);
    }
    if !met {
        return vec4<f32>(0.0);
    }
    let q = from_foot + look.d * far;
    let p = foot + q;
    let y = q.y / high;
    let r = max(length(q.xz), 1e-3);
    let rise = (turned_at(min(y + 0.004, 1.0), shape) - turned_at(max(y - 0.004, 0.0), shape)) / 0.008 * wide / high;
    let n = normalize(vec3<f32>(q.x / r, min(max(-rise, -2.0), 4.0), q.z / r));
    if shape == 11 {
        // Grass, as the fields about it have, with bushes and bare places.
        let grown = vec3<f32>(0.038, 0.050, 0.028) * (0.45 + 0.9 * fbm3(q.xz * 0.11 + t.size.w * 40.0)) * (0.75 + 0.5 * noise(q.xz * 0.9));
        return vec4<f32>(grown * (place.middle.rgb * 0.55 + place.low.rgb * 0.25) * 3.0 * (0.45 + 0.55 * n.y), 1.0);
    }
    let around = atan2(q.z, q.x) * wide;
    let hat = (shape == 8 && y > 0.58) || (shape == 10 && y > 0.48);
    let of_ = select(i32(t.made.y), 2, hat);
    var c = ink(t.color.rgb);
    if hat {
        c = select(vec3<f32>(0.035, 0.040, 0.046), vec3<f32>(0.075, 0.150, 0.125), rnd(t.size.w, 91.0) > 0.5);
    }
    // Two lamps at its foot wash it from either side.
    let sides = 0.06 + 1.05 * pow(saturate(n.x * 0.78 - n.z * 0.62), 1.6) + 0.34 * pow(saturate(n.x * 0.70 + n.z * 0.72), 1.6);
    let wash = WASH * t.made.z * (0.08 + 0.92 * exp(-q.y / (2.0 + high * 0.30))) * sides * select(0.72, 0.55, hat);
    let light = lamplight(p, n) * 0.318 + place.sky.rgb * (0.35 + 0.35 * n.y + 0.8 * exp(-p.y / 11.0));
    c *= 0.85 + 0.3 * fbm3(vec2<f32>(around, q.y) * 0.8 + t.size.w * 40.0);
    if of_ == 1 {
        c *= courses(around, q.y, 0.6, 0.3, 0.28, look.foot.y);
    } else if of_ == 3 {
        c *= 1.0 - 0.18 * (1.0 - smoothstep(0.0, 0.05, abs(fract(around / wide * 3.0) - 0.5)));
    } else if of_ == 2 {
        let back = reflect(look.d, n);
        let slant = pow(1.0 - saturate(-dot(look.d, n)), 3.0);
        let gilt = mix(c / max(max(c.r, c.g), c.b), vec3<f32>(1.0), 0.3);
        return vec4<f32>(c * (light + wash) * 0.8 + gilt * (place.sky.rgb * (0.25 + 0.9 * slant) * smoothstep(-0.5, 0.6, back.y)
            + gleam(p, back, 60.0) * 0.6 + wash * 0.55 * pow(saturate(0.6 - back.y), 3.0)), 1.0);
    }
    var shown = c * (light + wash);
    if i32(t.made.w) == 1 {
        let cell = vec2<f32>(floor(around / wide * 1.27324), floor(q.y / 3.6));
        let e = vec2<f32>((fract(around / wide * 1.27324) - 0.5) * wide * 0.7854, q.y - cell.y * 3.6 - 1.6);
        if abs(e.x) < 0.42 && abs(e.y) < 0.75 && rnd(hash2(cell + vec2<f32>(9.0, floor(t.size.w * 300.0))), 41.0) < 0.5 {
            shown = vec3<f32>(0.30, 0.21, 0.114);
        }
    }
    return vec4<f32>(shown, 1.0);
}

// Upright bars under a rail. `made`: 1 if they lie, as on a mill's sail; from bar to bar, and how thick they are.
fn railing(t: Seen, look: Look, light: vec3<f32>) -> vec4<f32> {
    let lie = t.made.x > 0.5;
    let thick = max(t.made.z * 0.5, select(look.soft.x, look.soft.y, lie) * 0.7);
    let bar = min(t.made.y * 0.5 - astray(select(look.u, look.v, lie), t.made.y), min(look.tall - look.v, look.v));
    let c = ink(t.color.rgb) * (light + place.sky.rgb * 0.2 + WASH * t.color.a) * min(1.0, t.made.z * 0.5 / thick);
    return vec4<f32>(c, step(bar, thick) * step(abs(t.n.y), 0.5));
}

fn person(t: Seen, look: Look) -> vec4<f32> {
    let q = vec2<f32>(look.u / look.wide * 2.0 - 1.0, look.v / look.tall);
    let body = length((q - vec2<f32>(0.0, 0.52)) / vec2<f32>(0.62, 0.32)) - 1.0;
    let head = length((q - vec2<f32>(0.0, 0.90)) / vec2<f32>(0.34, 0.085)) - 1.0;
    let legs = max(abs(abs(q.x) - 0.24) - 0.17, abs(q.y - 0.17) - 0.18);
    let light = lamplight(t.p, vec3<f32>(0.0, 1.0, 0.0)) * 0.2 + place.sky.rgb;
    return vec4<f32>(ink(t.color.rgb) * light, step(min(min(body, head), legs), 0.0) * step(abs(t.n.y), 0.5));
}

// How far from a stick so thick, between two places.
fn stick(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>, thick: f32) -> f32 {
    let along = b - a;
    return length(p - a - along * saturate(dot(p - a, along) / dot(along, along))) - thick;
}

// Somebody who walks, or stands, in a coat. Their colour's alpha: whether they have an umbrella, which is then what has the colour.
// `made`: where in a stride they are, how fast they go, and where to.
fn walker(t: Seen, look: Look) -> vec4<f32> {
    let aside = vec3<f32>(t.n.z, 0.0, -t.n.x);
    let q = vec2<f32>(dot(t.p - t.at.xyz, aside), t.p.y - t.at.y + t.size.y);
    // Which way across the picture, as far as it is across.
    let turn = dot(vec3<f32>(t.made.z, 0.0, t.made.w), aside);
    let tall = 0.94 + 0.10 * rnd(t.size.w, 5.0);
    let swing = sin(t.made.x);
    let hip = vec2<f32>(0.0, 0.88 * tall);
    let feet = vec4<f32>(0.32 * swing * turn + 0.07, 0.06 + 0.10 * max(cos(t.made.x), 0.0), -0.32 * swing * turn - 0.07, 0.06 + 0.10 * max(-cos(t.made.x), 0.0));
    let legs = min(stick(q, hip, feet.xy, 0.068), stick(q, hip, feet.zw, 0.068));
    // The coat is wider at its hem, and swings a little.
    let up = saturate((q.y / tall - 0.62) / 0.82);
    let coat = max(abs(q.x - 0.03 * swing * turn * (1.0 - up)) - mix(0.215, 0.165, up) - 0.05 * bell((up - 0.86) / 0.16), max(0.62 * tall - q.y, q.y - 1.46 * tall));
    let head = length((q - vec2<f32>(0.03 * turn, 1.60 * tall)) / vec2<f32>(0.095, 0.120)) - 1.0;
    let arm = stick(q, vec2<f32>(0.10 * turn, 1.34 * tall), vec2<f32>(0.20 * turn, 1.12 * tall), 0.055);
    let light = lamplight(t.p, vec3<f32>(0.0, 1.0, 0.0)) * 0.10 + place.sky.rgb * 0.8;
    let by_night = vec3<f32>(0.036, 0.034, 0.038) * (0.6 + 1.2 * rnd(t.size.w, 6.0));
    let open = t.color.a > 0.5;
    let own = select(ink(t.color.rgb), by_night, open);
    var c = vec4<f32>(own * light, step(min(min(legs, coat), arm), 0.0));
    c = mix(c, vec4<f32>(vec3<f32>(0.10, 0.065, 0.045) * light, 1.0), step(head, 0.0));
    if open {
        // Its rim hangs in little arches from one rib to the next.
        let at = q - vec2<f32>(0.10 * turn, 1.74 * tall);
        let wide = 0.56;
        let ribs = at.x / wide;
        let rim = 0.035 * abs(sin(asin(min(max(ribs, -1.0), 1.0)) * 3.0));
        let roof = length(vec2<f32>(ribs, max(at.y, 0.0) / 0.33)) - 1.0;
        let pole = stick(q, vec2<f32>(0.18 * turn, 1.14 * tall), vec2<f32>(0.10 * turn, 2.0 * tall), 0.012);
        c = mix(c, vec4<f32>(vec3<f32>(0.08) * light, 1.0), step(pole, 0.0));
        if at.y > rim && roof < 0.0 {
            // Wet cloth: the lamps lie on its top, and what is behind it shines through a little.
            let n = normalize(vec3<f32>(0.0, 0.35, 0.0) + aside * ribs * 0.9 + vec3<f32>(0.0, at.y / 0.33, 0.0) + t.n * 0.6);
            let shine = lamplight(t.p, n) * (0.30 * ink(t.color.rgb) + 0.035 * pow(saturate(1.0 + roof), 3.0));
            let fold = 0.75 + 0.25 * abs(cos(asin(min(max(ribs, -1.0), 1.0)) * 3.0));
            c = vec4<f32>(shine * fold + ink(t.color.rgb) * place.sky.rgb, 1.0);
        }
    }
    return vec4<f32>(c.rgb, c.a * step(0.5, look.far));
}

fn rounded(p: vec3<f32>, half_: vec3<f32>, round_: f32) -> f32 {
    let q = abs(p) - half_ + round_;
    return length(max(q, vec3<f32>(0.0))) + min(max(q.x, max(q.y, q.z)), 0.0) - round_;
}

// How far a place is from a car, in the car's own metres: `x` across, `y` up from the road, `z` ahead;
// and from its tyres.
fn car_at(p: vec3<f32>) -> vec2<f32> {
    let x = abs(p.x);
    let wheel = vec2<f32>(abs(p.z) - 1.34, p.y - 0.32);
    let up = saturate((p.y - 0.80) / 0.62);
    // The bonnet falls towards the front, and the sides draw in at both ends.
    let nose = 0.10 * smoothstep(0.6, 2.2, p.z) * smoothstep(0.5, 0.9, p.y);
    var body = rounded(vec3<f32>(x, p.y - 0.60 + nose, p.z), vec3<f32>(0.88 - 0.10 * square(p.z / 2.2), 0.31, 2.14), 0.17);
    body = max(body, 0.37 - length(wheel) - 4.0 * max(0.60 - x, 0.0));
    let cabin = rounded(vec3<f32>(x, p.y - 1.02, p.z + 0.28 + 0.16 * up), vec3<f32>(0.78 - 0.17 * up, 0.42, 1.42 - 0.62 * up), 0.13) * 0.86;
    let k = saturate(0.5 + 0.5 * (body - cabin) / 0.10);
    let tyre = max(length(wheel) - 0.31, abs(x - 0.74) - 0.10);
    return vec2<f32>(mix(body, cabin, k) - 0.10 * k * (1.0 - k), tyre);
}

// A car, dark paint under a clear coat. `made`: where it goes, and 1 if it stands there without lights.
fn car(t: Seen, look: Look) -> vec4<f32> {
    let ahead = vec3<f32>(t.made.x, 0.0, t.made.y);
    let aside = vec3<f32>(ahead.z, 0.0, -ahead.x);
    let from_middle = t.p - t.at.xyz;
    var p = vec3<f32>(dot(from_middle, aside), t.p.y, dot(from_middle, ahead));
    let d = vec3<f32>(dot(look.d, aside), look.d.y, dot(look.d, ahead));
    let fine = 0.003 + 0.0006 * look.far;
    var far = 0.0;
    var off = vec2<f32>(1.0);
    for (var i = 0; i < 22; i++) {
        off = car_at(p + d * far);
        let nearest = min(off.x, off.y);
        if nearest < fine || far > 6.0 {
            break;
        }
        far += nearest;
    }
    if min(off.x, off.y) > fine * 3.0 {
        return vec4<f32>(0.0);
    }
    p += d * far;
    let e = vec2<f32>(0.012, 0.0);
    let here = min(off.x, off.y);
    let slope = vec3<f32>(car_at(p + e.xyy).x, car_at(p + e.yxy).x, car_at(p + e.yyx).x) - off.x;
    let n = normalize(slope + 1e-5);
    let out = aside * n.x + ahead * n.z + vec3<f32>(0.0, n.y, 0.0);
    let there = t.at.xyz + aside * p.x + ahead * p.z + vec3<f32>(0.0, p.y - t.at.y, 0.0);
    let light = lamplight(there, out) * 0.318 + place.sky.rgb * (0.55 + 0.45 * n.y);
    if off.y <= here + 1e-4 {
        // A tyre, and its wheel.
        let wheel = length(vec2<f32>(abs(p.z) - 1.34, p.y - 0.32));
        return vec4<f32>(mix(vec3<f32>(0.10), vec3<f32>(0.012), smoothstep(0.18, 0.21, wheel)) * light, 1.0);
    }
    let up = (p.y - 0.80) / 0.62;
    let post = min(abs(p.z + 0.32), abs(p.z + 1.26 - 0.3 * up));
    let pane = span(up, 0.16, 0.82, 0.04) * select(step(abs(p.x), 0.66 - 0.14 * up), step(0.05, post) * step(abs(p.z + 0.40), 1.12 - 0.46 * up), abs(n.x) > 0.55) * step(n.y, 0.85);
    var c = ink(t.color.rgb);
    // Gaps about the doors, and the dark strip along the sill.
    let gap = min(min(abs(p.z + 0.32), abs(p.z - 0.62)), abs(p.z + 1.24));
    c *= 1.0 - 0.6 * (1.0 - smoothstep(0.006, 0.014 + look.foot.x, gap)) * step(0.55, abs(n.x)) * step(0.36, p.y) * step(p.y, 0.92);
    c = mix(c, vec3<f32>(0.012), smoothstep(0.42, 0.36, p.y));
    let back = reflect(look.d, out);
    let shiny = 0.04 + 0.7 * pow(1.0 - saturate(-dot(look.d, out)), 4.0);
    let mirrored_ = place.sky.rgb * (0.4 + 1.2 * smoothstep(-0.1, 0.35, back.y)) + gleam(there, back, 260.0);
    var shown = c * light * (1.0 - pane) + mirrored_ * mix(shiny, shiny + 0.10, pane) + vec3<f32>(0.0012) * pane;
    // The lamps' glasses, lit.
    let lamp = span(p.y, 0.60 - 0.02 * p.z, 0.72, 0.015) * span(abs(p.x), 0.48, 0.80, 0.02);
    let glasses = step(1.90, p.z) * vec3<f32>(1.0, 0.92, 0.78) * 3.0 + step(p.z, -1.96) * vec3<f32>(1.0, 0.06, 0.03) * 1.6;
    shown += lamp * glasses * (1.0 - 0.996 * t.made.z);
    return vec4<f32>(shown, 1.0);
}

@fragment
fn cutout_fragment(in: Seen) -> @location(0) vec4<f32> {
    let look = looked(in);
    let light = lamplight(in.p, in.n) * 0.318 + place.sky.rgb * (0.35 + 0.8 * exp(-in.p.y / 11.0));
    var c = vec4<f32>(0.0);
    switch i32(in.at.w) {
        case 3: {
            c = car(in, look);
        }
        case 4: {
            c = person(in, look);
        }
        case 20: {
            c = gable_front(in, look);
        }
        case 21: {
            c = steel(in, look, light);
        }
        case 22: {
            c = arches(in, look, light);
        }
        case 23: {
            c = roof_letters(in, look);
        }
        case 24: {
            c = turned(in, look);
        }
        case 26: {
            c = walker(in, look);
        }
        default: {
            c = railing(in, look, light);
        }
    }
    if c.a < 0.5 {
        discard;
    }
    return vec4<f32>(hazed(c.rgb, in.p, look.far), 1.0 / max(look.far, 1.0));
}
