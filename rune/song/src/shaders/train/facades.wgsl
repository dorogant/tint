// The houses along the line, each sort with a face of its own (`wall` in train/town.rs). What a wall is
// made of: its sort, how high a storey is, below 0 with windows on all its sides, how wide a bay, and
// how much light washes up it from its foot. Its colour's alpha: how many are at home.

const WASH: vec3<f32> = vec3<f32>(1.0, 0.76, 0.48);

// A house's chances, or a window's: a number of its own for whatever is asked.
fn rnd(seed: f32, which: f32) -> f32 {
    return hash2(vec2<f32>(seed * 8191.0, which));
}

// Into a room behind a pane: where a look through it ends, in a box so wide, high and deep, and on
// what: 0 the far wall, 1 a side, 2 the ceiling, 3 the floor.
fn room(at: vec2<f32>, ray: vec3<f32>, size: vec3<f32>) -> vec4<f32> {
    let o = min(max(at, vec2<f32>(0.0)), size.xy);
    let r = select(ray, vec3<f32>(1e-4), abs(ray) < vec3<f32>(1e-4));
    let tx = (select(0.0, size.x, r.x > 0.0) - o.x) / r.x;
    let ty = (select(0.0, size.y, r.y > 0.0) - o.y) / r.y;
    let t = min(min(tx, ty), size.z / max(r.z, 1e-4));
    var side = 0.0;
    if tx <= t {
        side = 1.0;
    } else if ty <= t {
        side = select(3.0, 2.0, r.y > 0.0);
    }
    return vec4<f32>(o + r.xy * t, r.z * t, side);
}

// A shape that is soft by so much, from its middle to its edge.
fn blob(at: vec2<f32>, half_: vec2<f32>, soft: f32) -> f32 {
    return 1.0 - smoothstep(0.9, 1.1 + soft, length(at / half_));
}

// `close`: 1 for one that is looked into from across the street: its lamps are no brighter than one can bear there, and its goods larger.
fn shop(at: vec2<f32>, ray: vec3<f32>, wide: f32, id: f32, c: vec3<f32>, px: f32, close: f32) -> vec3<f32> {
    let hit = room(at, ray, vec3<f32>(wide, 3.3, 3.2 + 3.0 * rnd(id, 3.0)));
    let near = exp(-hit.z * 0.16);
    if hit.w == 2.0 {
        // Spots in the ceiling.
        let q = fract(vec2<f32>(hit.x / 1.3, hit.z / 1.1)) - 0.5;
        return c * (0.32 + 5.5 * (1.0 - smoothstep(0.10, 0.24 + px, length(q * vec2<f32>(1.3, 1.1)))) / (1.0 + 18.0 * px)) * near;
    }
    if hit.w == 3.0 {
        return c * 0.20 * near;
    }
    let sort = rnd(id, 5.0);
    let up = hit.y / 3.3;
    let along = select(hit.x, hit.z, hit.w == 1.0);
    let into = ray.xy / max(ray.z, 0.05);
    if sort < 0.34 {
        // A café: warm lamps on cords over the tables, and people at them.
        let q = at + into * 1.7;
        let i = floor(q.x / 1.15);
        let m = vec2<f32>(q.x - (i + 0.5) * 1.15, q.y - 2.05);
        let man = vec2<f32>(q.x - (i + 0.35 + 0.3 * hash1(i + id * 50.0)) * 1.15, q.y);
        let body = step(0.4, hash1(i * 1.7 + id * 31.0))
            * max(blob(man - vec2<f32>(0.0, 0.85), vec2<f32>(0.27, 0.42), px * 3.0), blob(man - vec2<f32>(0.0, 1.42), vec2<f32>(0.12, 0.16), px * 3.0));
        let patches = 0.75 + 0.5 * hash2(vec2<f32>((hit.x + hit.z) / 0.9, hit.y / 1.1));
        let wall = 0.26 * near * (0.35 + 0.65 * smoothstep(0.0, 0.7, up)) * patches + 0.22 / (1.0 + dot(m, m) * 9.0);
        return c * vec3<f32>(1.0, 0.86, 0.66) * mix(wall, 0.05, body) + c * vec3<f32>(1.0, 0.8, 0.5) * mix(6.0, 1.5, close) * exp(-dot(m, m) / square(0.10 + px));
    }
    if sort < 0.62 {
        // A window dressed with a few figures before a lit wall.
        let q = at + into * 0.75;
        let i = floor(q.x / 1.4);
        let man = vec2<f32>(q.x - (i + 0.5) * 1.4, q.y - 0.25);
        let upper = max(blob(man - vec2<f32>(0.0, 1.05), vec2<f32>(0.21, 0.40), px * 3.0), blob(man - vec2<f32>(0.0, 1.58), vec2<f32>(0.10, 0.14), px * 3.0));
        let body = step(0.35, hash1(i * 2.3 + id * 77.0)) * max(upper, blob(man - vec2<f32>(0.0, 0.38), vec2<f32>(0.13, 0.42), px * 3.0));
        let spot = bell((fract(along / 1.9 + id * 5.0) - 0.5) * (2.2 + 3.4 * up));
        let panel = 0.55 + 0.45 * step(0.42, hash1(floor(hit.x / 1.9 + id * 5.0) + id * 13.0));
        return c * mix((0.10 + 1.15 * spot * smoothstep(-0.05, 0.75, up) * panel) * near, 0.06, body);
    }
    // Shelves, each with its own goods, brighter towards the lamps.
    let shelf = floor(hit.y / 0.46);
    let g = hash22(vec2<f32>(floor(along / mix(0.13, 0.52, close) + shelf * 7.3) + floor(id * 911.0), shelf));
    let goods = mix(vec3<f32>(1.0), place.tint[u32(g.y * 3.99)].rgb, 0.45) * mix(0.10 + 0.80 * g.x * g.x, 0.26 + 0.24 * g.x, close);
    let gap = smoothstep(0.0, 0.05, abs(fract(hit.y / 0.46) - 0.96) * 0.46);
    return c * mix(goods * gap, vec3<f32>(0.5), smoothstep(0.06, 0.35, px)) * (0.30 + 0.75 * smoothstep(0.2, 3.1, hit.y)) * near;
}

// The foot of a house: shops, a name over each door. `made`: how wide one is, how many are open, and 1 for those that
// are looked into from across the street.
fn shops(t: Seen, look: Look) -> vec3<f32> {
    let seed = t.size.w;
    let paint = mix(vec3<f32>(1.0, 0.92, 0.82), mix(vec3<f32>(1.0, 0.72, 0.55), vec3<f32>(0.82, 0.88, 1.0), rnd(seed, 12.0)), 0.5);
    let light = lamplight(t.p, t.n) * 0.318 + place.sky.rgb * 0.35;
    let rough = 0.8 + 0.4 * fbm3(vec2<f32>(look.u, t.p.y) * 0.9 + seed * 60.0);
    let wall = paint * (0.09 + 0.16 * rnd(seed, 11.0)) * rough * light;
    if abs(t.n.y) > 0.5 {
        return wall * 0.5;
    }
    let each = look.wide / max(round(look.wide / t.made.x), 1.0);
    let b = floor(look.u / each);
    let s = look.u - b * each;
    let v = look.v;
    let w = look.soft;
    let id = fract(seed * 7.13 + b * 0.377);
    let open = step(rnd(id, 21.0), t.made.y);
    let close = step(t.made.z, 1.5);
    let white = select(mix(vec3<f32>(1.0, 0.72, 0.42), vec3<f32>(1.0, 0.60, 0.28), close), vec3<f32>(0.90, 0.94, 1.0), rnd(id, 22.0) > 0.80);
    let c = mix(white, place.tint[u32(rnd(id, 23.0) * 3.99)].rgb, 0.06 + 0.42 * square(rnd(id, 24.0)))
        * mix(0.03, 0.22 + 0.55 * rnd(id, 25.0), open) * place.beat.y;
    let one = each / max(round(each / 1.7), 1.0);
    let bars = mix(1.0, span(fract(s / one) * one, 0.045, one - 0.045, w.x), 1.0 - smoothstep(0.3, 1.0, w.x));
    let glass = span(s, 0.30, each - 0.30, w.x) * span(v, 0.42, 2.95, w.y);
    var seen = wall * 0.55;
    if glass > 0.0 {
        let ray = vec3<f32>(select(look.d.x, look.d.z, look.front), look.d.y, max(-dot(look.d, t.n), 1e-3));
        let inside = shop(vec2<f32>(s, v), ray, each, id, c, max(look.foot.x, look.foot.y), close);
        seen = mix(seen, mix(inside, c * 0.45, smoothstep(0.5, 1.8, look.foot.x)) * bars, glass);
    }
    let sign = span(s, 0.45, each - 0.45, w.x) * span(v, 3.12, 3.78, w.y);
    if sign > 0.0 && open > 0.5 {
        let color = place.tint[u32(rnd(id, 26.0) * 3.99)].rgb;
        let at = vec2<f32>((s - each * 0.5) / 0.46, (v - 3.18) / 0.54);
        let k = some_word(floor(each * (0.6 + 0.8 * rnd(id, 28.0))), rnd(id, 33.0), at, w / vec2<f32>(0.46, 0.54));
        // Letters of light on a dark board, or dark ones on a lit one.
        let board = select(color * 4.6 * k + color * 0.05, mix(color * 0.95, vec3<f32>(1.4), k), rnd(id, 27.0) > mix(0.5, 0.28, close));
        seen = mix(seen, board * place.beat.x, sign);
    }
    return seen;
}

// A room with somebody at home, through a window so large. Some have drawn the curtains, some let the
// blind down, one watches television.
fn home(at: vec2<f32>, size: vec2<f32>, id: f32, ray: vec3<f32>, px: f32) -> vec3<f32> {
    let strong = 0.55 + 2.4 * rnd(id, 42.0) * rnd(id, 43.0);
    let sort = rnd(id, 47.0);
    let up = at.y / size.y;
    if sort < 0.08 {
        let alive = 0.55 + 0.45 * noise(vec2<f32>(place.beat.w * 0.9 + id * 90.0, id * 50.0));
        return vec3<f32>(0.30, 0.50, 1.0) * 0.20 * alive * (0.35 + 0.65 * up);
    }
    if sort > 0.24 && sort < 0.32 {
        return vec3<f32>(0.86, 0.94, 1.0) * (0.24 + 0.30 * up) * strong;
    }
    // What one sees of the room: its paper, brighter about the lamp, and the lamp.
    let from_corner = at + vec2<f32>(0.8, 0.9);
    let wide = size.x + 1.6;
    let hit = room(from_corner, ray, vec3<f32>(wide, 2.8, 3.6));
    let p = hit.xyz - vec3<f32>(wide * 0.5, 2.25, 1.9);
    let paper = mix(vec3<f32>(0.9, 0.82, 0.7), place.tint[u32(rnd(id, 2.0) * 3.99)].rgb, 0.30 * rnd(id, 4.0));
    let bulb = distance(from_corner + ray.xy / max(ray.z, 0.05) * 1.9, vec2<f32>(wide * 0.5, 2.25));
    let inside = mix(vec3<f32>(1.0, 0.60, 0.28), vec3<f32>(1.0, 0.84, 0.62), rnd(id, 1.0))
        * (paper * (0.10 + 0.55 / (0.6 + dot(p, p))) + 2.4 * exp(-min(bulb / (0.13 + px), 12.0)));
    let warm = mix(vec3<f32>(1.0, 0.58, 0.26), vec3<f32>(1.0, 0.82, 0.58), rnd(id, 48.0));
    let fine = 1.0 - smoothstep(0.02, 0.06, px);
    if sort < 0.24 {
        let slat = mix(0.55, 0.30 + 0.70 * smoothstep(0.2, 0.6, abs(fract(at.y / 0.075) - 0.5) * 2.0), fine);
        return mix(inside, warm * 0.34 * slat, step(rnd(id, 49.0) * 0.6, up)) * strong;
    }
    let drawn = 0.5 * rnd(id, 44.0) * size.x;
    let cloth = mix(warm, place.tint[u32(rnd(id, 45.0) * 3.99)].rgb, 0.40 * rnd(id, 46.0)) * (0.17 + 0.05 * sin(at.x * 55.0) * fine) * (0.5 + 0.5 * up);
    var c = mix(cloth, inside, span(at.x, drawn, size.x - drawn, 0.03 + px));
    // Now and then somebody stands there, or a plant on the sill.
    if sort > 0.93 {
        let m = vec2<f32>(at.x - (0.35 + 0.3 * rnd(id, 50.0)) * size.x, at.y);
        c *= 1.0 - 0.9 * max(blob(m - vec2<f32>(0.0, 0.35), vec2<f32>(0.24, 0.55), px * 4.0), blob(m - vec2<f32>(0.0, 1.02), vec2<f32>(0.12, 0.16), px * 4.0));
    } else if sort > 0.80 {
        let m = vec2<f32>(at.x - 0.7 * size.x, at.y);
        c *= 0.2 + 0.8 * smoothstep(0.75, 1.15, length((m - vec2<f32>(0.0, 0.18)) / vec2<f32>(0.22, 0.24)) + 0.5 * (noise(m * 22.0) - 0.5));
    }
    return c * strong;
}

// How far inside an opening with an arch over it; `point` 0 is a round one, 1 a pointed one.
fn arched(q: vec2<f32>, half_: f32, spring: f32, point: f32) -> f32 {
    if q.y < spring {
        return half_ - abs(q.x);
    }
    let r = half_ * (1.0 + point);
    return r - length(vec2<f32>(abs(q.x) + r - half_, q.y - spring));
}

// Stones or bricks, each a little lighter or darker, for as long as one can tell them apart.
fn courses(u: f32, v: f32, wide: f32, high: f32, by: f32, px: f32) -> f32 {
    let row = floor(v / high);
    return 1.0 + by * (hash2(vec2<f32>(u / wide + 0.5 * row, row)) - 0.5) * (1.0 - smoothstep(high * 0.35, high * 1.1, px));
}

// Under the slopes of a gable a window is there whole or not at all: whether one keeps clear of the
// roof whose top is so high, and whose outer edge so far from the middle.
fn whole_at(t: Seen, look: Look, top: f32, out: f32) -> f32 {
    return select(1.0, step(out + 0.25, 0.5 * look.wide * (1.0 - top / look.tall)), i32(t.at.w) == 12);
}

fn facade(t: Seen, look: Look, sort: i32, wash: f32) -> vec3<f32> {
    let u = look.u;
    let v = look.v;
    let w = look.soft;
    let px = max(look.foot.x, look.foot.y);
    let seed = t.size.w;
    let ray = vec3<f32>(select(look.d.x, look.d.z, look.front), look.d.y, max(-dot(look.d, t.n), 1e-3));
    let lived_in = look.front || t.made.y < 0.0;

    // The light on it: the lamps', the sky's between the houses, and what is washed up it from its foot.
    let lamps = lamplight(t.p, t.n);
    let each = look.wide / max(round(look.wide / min(max(t.made.z, 1.4), 4.2)), 1.0);
    let off = 0.5 * each - astray(u, each);
    let beam = 0.24 + 0.17 * v;
    let cones = min(each / (1.77 * beam), 3.4) * (bell(off / beam) + bell((each - off) / beam));
    let washed = wash * 0.62 * (0.05 + 0.95 * exp(-v / (1.3 + 0.26 * look.tall))) * mix(cones, 1.0, smoothstep(0.6, 1.6, w.x / each * 4.0));
    let light = lamps * 0.318 + place.sky.rgb * (0.30 + 0.85 * exp(-t.p.y / 11.0)) + WASH * washed * select(0.25, 1.0, look.front);
    let own = ink(t.color.rgb);
    var wall = own * (0.70 + 0.60 * fbm3(vec2<f32>(u, t.p.y) * 0.9 + seed * 60.0)) * light;
    if abs(t.n.y) > 0.5 {
        return wall * 0.5;
    }

    // Which window it is, and the place in its bay.
    let rise = abs(t.made.y);
    let bay = look.wide / max(round(look.wide / max(t.made.z, 0.5)), 1.0);
    let i = floor(u / bay);
    let j = floor(v / rise);
    var q = vec2<f32>(u - i * bay, v - j * rise);
    var whose = hash2(vec2<f32>(i + floor(seed * 997.0) + select(300.0, 0.0, look.front), j + 31.0));
    // At night fewer are still up, and one light is on in a room that has several small windows. It gets late in one
    // house after the other.
    if bay < 1.3 && rnd(seed, 80.0) < place.way.w {
        whose = hash2(vec2<f32>(floor((i + floor(seed * 7.0)) / 3.0) + floor(seed * 997.0) + select(300.0, 0.0, look.front), j + 31.0));
    }
    let share = t.color.a * select(0.35, 1.0, lived_in) * mix(1.0, 0.72, place.way.w);
    let dark = vec3<f32>(0.0015) + place.sky.rgb * (0.16 + 0.5 * pow(1.0 - saturate(ray.z), 3.0)) + lamps * 0.020;
    // Far off a wall is what its windows come to.
    let far = smoothstep(0.55, 1.5, look.foot.x / bay * 2.0);
    var whole = whole_at(t, look, (j + 0.86) * rise, abs((i + 0.5) * bay - 0.5 * look.wide) + 0.34 * bay);
    let near = (1.0 - far) * whole;

    // What the sorts where people live leave for the end: the pane from its lower corner, how much of it
    // is there, its bars, and what of the wall there is far off.
    var lo = vec2<f32>(0.0);
    var size = vec2<f32>(1.0);
    var hole = 0.0;
    var bars = 1.0;
    var dim = 0.7;
    var blurred = far;
    var after = 1.0;
    switch sort {
        case 1: {
            // An old tenement: tall windows in their surrounds, a gable or a shelf over each, bands between
            // the floors, stones up its edges.
            let floors = round(look.tall / rise);
            size = vec2<f32>(bay * (0.38 + 0.08 * rnd(seed, 14.0)), rise * 0.60);
            lo = vec2<f32>((bay - size.x) * 0.5, rise * 0.17);
            let hi = lo + size;
            let x = abs(q.x - bay * 0.5);
            let above = q.y - hi.y;
            let blind = !lived_in && rnd(seed, 61.0) < 0.75;
            blurred = select(far, 0.0, blind);
            if !blind {
                hole = cover(q, lo, hi, w);
                if rnd(seed, 62.0) > 0.72 && j == floors - 1.0 {
                    hole = smoothstep(-w.x, w.x, arched(vec2<f32>(q.x - bay * 0.5, q.y - lo.y), size.x * 0.5, size.y - size.x * 0.5, 0.0)) * step(lo.y, q.y);
                }
                let trim = cover(q, lo - vec2<f32>(0.15, 0.12), hi + vec2<f32>(0.15, 0.14), w);
                var hood = span(above, 0.17, 0.32, w.y) * step(x, size.x * 0.5 + 0.28);
                if j == 0.0 && rnd(seed, 63.0) > 0.35 {
                    hood = step(0.16, above) * (1.0 - smoothstep(-w.x, w.x, x - (0.62 - above) * 2.1)) * step(x, size.x * 0.5 + 0.34);
                }
                let sill = cover(q, vec2<f32>(lo.x - 0.18, lo.y - 0.24), vec2<f32>(hi.x + 0.18, lo.y - 0.12), w);
                let shade = span(above, 0.02, 0.15, w.y) * step(x, size.x * 0.5 + 0.2);
                wall *= (1.0 + (0.85 * trim * (1.0 - hole) + hood) * near) * (1.0 - 0.45 * shade * near) * (1.0 + 0.8 * sill * near);
                let cross_ = max(span(x, -1.0, 0.035, w.x), span(q.y, lo.y + size.y * 0.68, lo.y + size.y * 0.68 + 0.07, w.y));
                bars = 1.0 - 0.88 * cross_ * (1.0 - smoothstep(0.05, 0.3, w.x));
            }
            let band = max(1.0 - smoothstep(0.10, 0.16, abs(v - 0.16)), 1.0 - smoothstep(0.12, 0.18, abs(v - look.tall + rise * 1.02)));
            let corner_ = step(min(u, look.wide - u), 0.42 + 0.22 * step(0.5, fract(v / 0.9))) * step(rnd(seed, 64.0), 0.5);
            after = (1.0 + 0.75 * band * (1.0 - smoothstep(0.1, 0.5, w.y))) * (1.0 + 0.4 * corner_ * (1.0 - smoothstep(0.1, 0.4, w.x)));
        }
        case 2: {
            // Brick: white sashes of many panes, a pale stone over each window and one under it.
            size = vec2<f32>(min(bay * 0.44, 1.25), rise * 0.56);
            lo = vec2<f32>((bay - size.x) * 0.5, rise * 0.24);
            let hi = lo + size;
            wall *= courses(u, v, 0.26, 0.09, 0.20, px);
            let over = cover(q, vec2<f32>(lo.x - 0.16, hi.y + 0.02), vec2<f32>(hi.x + 0.16, hi.y + 0.26), w);
            let under = cover(q, vec2<f32>(lo.x - 0.12, lo.y - 0.16), vec2<f32>(hi.x + 0.12, lo.y - 0.02), w);
            let dent = span(v, look.tall - 0.62, look.tall - 0.42, w.y) * step(0.5, fract(u / 0.36));
            wall = mix(wall, vec3<f32>(0.34, 0.32, 0.28) * light, max(over, under) * near) * (1.0 + 0.55 * dent * (1.0 - smoothstep(0.08, 0.2, px)));
            let blind = !lived_in && rnd(seed, 61.0) < 0.6;
            blurred = select(far, 0.0, blind);
            if !blind {
                hole = cover(q, lo, hi, w);
                let cell = size / vec2<f32>(2.0, 4.0);
                let g = abs(fract((q - lo) / cell) - 0.5) * cell;
                let lines = max(smoothstep(cell.x * 0.5 - 0.030 - w.x, cell.x * 0.5 - 0.012, g.x), smoothstep(cell.y * 0.5 - 0.030 - w.y, cell.y * 0.5 - 0.012, g.y));
                bars = 1.0 - 0.75 * lines * (1.0 - smoothstep(0.03, 0.12, w.x));
                wall = mix(wall, vec3<f32>(0.40) * light, saturate(cover(q, lo - 0.05, hi + 0.05, w) - hole) * near);
            }
        }
        case 3: {
            // Half-timbered: dark beams, plaster in between, small windows in twos and threes.
            let post = 0.96;
            let k = floor(u / post);
            let a = u - k * post;
            let fine = 1.0 - smoothstep(0.10, 0.35, w.x);
            let upright = 1.0 - smoothstep(0.085, 0.10 + w.x, min(a, post - a));
            let lying = max(1.0 - smoothstep(0.12, 0.14 + w.y, min(q.y, rise - q.y)), 1.0 - smoothstep(0.06, 0.075 + w.y, abs(q.y - rise * 0.40)));
            var timber = max(upright, lying);
            let h = hash22(vec2<f32>(k + floor(seed * 773.0), j + 7.0));
            let low = q.y / (rise * 0.40);
            if h.x < 0.30 && low < 1.0 {
                timber = max(timber, 1.0 - smoothstep(0.085, 0.11 + w.x, abs(select(a, post - a, h.y > 0.5) / post - low) * 0.66));
            }
            wall = mix(wall, vec3<f32>(0.030, 0.019, 0.013) * light, timber * fine + 0.25 * (1.0 - fine));
            whose = hash2(vec2<f32>(floor(k / 2.0) + floor(seed * 997.0), j));
            whole = whole_at(t, look, (j + 0.86) * rise, abs((k + 0.5) * post - 0.5 * look.wide) + 0.5 * post);
            q.x = a;
            lo = vec2<f32>(0.12, rise * 0.44);
            size = vec2<f32>(post - 0.24, rise * 0.42);
            hole = select(0.0, cover(q, lo, lo + size, w), h.x > 0.44) * fine;
            let g = abs(fract((q - lo) / vec2<f32>(0.36, 0.38)) - 0.5);
            bars = 1.0 - 0.6 * smoothstep(0.42, 0.47, max(g.x, g.y)) * (1.0 - smoothstep(0.02, 0.07, px));
            blurred = 0.0;
        }
        case 6: {
            // Glass all round, warm inside: a garden room, a boat's cabin.
            let k = floor(u / 4.2);
            let fin = smoothstep(0.455, 0.485, abs(fract(u / bay) - 0.5)) * (1.0 - smoothstep(0.05, 0.25, w.x));
            let slab = 1.0 - span(q.y, 0.42, rise - 0.05, w.y);
            let back = place.sky.rgb * (0.22 + 1.6 * pow(1.0 - saturate(ray.z), 3.0)) + gleam(t.p, reflect(look.d, t.n), 90.0) * 0.5;
            let hit = room(vec2<f32>(u - k * 4.2, q.y - 0.42), ray, vec3<f32>(4.2, rise - 0.47, 3.0));
            let id = hash2(vec2<f32>(k + floor(seed * 613.0) + select(50.0, 0.0, look.front), j));
            let glow = 0.30 + 1.1 * exp(-0.9 * distance(hit.xyz, vec3<f32>(2.1, rise * 0.6, 1.5)));
            let inside = mix(vec3<f32>(1.0, 0.60, 0.30), vec3<f32>(1.0, 0.78, 0.52), id) * (0.24 + 0.36 * rnd(id, 4.0)) * glow * select(1.0, 0.45, hit.w == 3.0) * t.color.a;
            return mix(mix(inside + back * 0.5, own * light * 0.6 + back * 0.3, slab), own * light * 1.6, fin);
        }
        case 8: {
            // A church's side: buttresses, and pointed windows with their glass lit from within.
            let a = vec2<f32>(q.x - bay * 0.5, v - look.tall * 0.20);
            let inside = arched(a, min(bay * 0.21, 1.1), look.tall * 0.44, 1.1);
            let open = step(0.0, a.y);
            let glazed = smoothstep(-w.x, w.x, inside) * open;
            let pier = smoothstep(bay * 0.5 - 0.62, bay * 0.5 - 0.50, abs(a.x));
            wall *= (1.0 + 0.55 * pier) * courses(u, v, 0.8, 0.4, 0.14, px) * (1.0 + 0.5 * (1.0 - smoothstep(0.0, 0.25, -inside)) * (1.0 - glazed) * open);
            let g = a / vec2<f32>(0.34, 0.48);
            let h = hash22(floor(g) + floor(seed * 211.0) + i * 9.0);
            let lead = 1.0 - 0.8 * smoothstep(0.40, 0.47, max(abs(fract(g.x) - 0.5), abs(fract(g.y) - 0.5))) * (1.0 - smoothstep(0.03, 0.12, px));
            let glass = mix(place.tint[u32(h.x * 3.99)].rgb, vec3<f32>(1.0, 0.72, 0.36), 0.35 + 0.4 * step(0.6, h.y)) * (0.42 + 0.75 * h.y);
            return mix(wall, glass * lead * (1.0 - 0.6 * span(a.x, -0.05, 0.05, w.x)), glazed);
        }
        case 9: {
            // Boards, upright, and a small window with a cross in it here and there.
            let board = 0.80 + 0.35 * hash1(floor(u / 0.19) + floor(seed * 311.0));
            let gap = smoothstep(0.0, 0.03 + w.x, astray(u, 0.19) - 0.08) * (1.0 - smoothstep(0.02, 0.08, px));
            wall *= board * (1.0 - 0.45 * gap);
            size = vec2<f32>(min(1.05, bay * 0.4), 1.15);
            lo = vec2<f32>((bay - size.x) * 0.5, rise * 0.34);
            let there = step(0.35, rnd(whose, 70.0)) * whole;
            hole = cover(q, lo, lo + size, w) * there;
            wall = mix(wall, vec3<f32>(0.38) * light, saturate(cover(q, lo - 0.11, lo + size + 0.11, w) * there - hole));
            bars = 1.0 - 0.85 * max(span(q.x, bay * 0.5 - 0.03, bay * 0.5 + 0.03, w.x), span(q.y, lo.y + 0.56, lo.y + 0.62, w.y));
            blurred = 0.0;
        }
        case 14: {
            // Stone, with a slot for a window in a tower.
            let a = vec2<f32>(q.x - bay * 0.5, fract(v / 5.2) * 5.2);
            let slot = cover(a, vec2<f32>(-0.28, 2.2), vec2<f32>(0.28, 3.7), w) * step(5.5, look.wide) * step(9.0, look.tall);
            return mix(wall * courses(u, v, 0.9, 0.45, 0.16, px), vec3<f32>(0.004), slot * 0.9);
        }
        case 15: {
            // Through a barn's gate: lamps under its roof, and the straw stacked in it.
            let hit = room(vec2<f32>(u, v), ray, vec3<f32>(look.wide, look.tall, 9.0));
            let bales = 0.62 + 0.38 * step(0.22, abs(fract(hit.y / 0.9 + 0.5 * floor((hit.x + hit.z) / 1.2)) - 0.5) * 2.0);
            let paint = select(bales * (0.30 + 0.70 * smoothstep(0.0, look.tall * 0.8, hit.y)), 0.30, hit.w > 1.5);
            return own * t.color.a * exp(-hit.z * 0.10) * paint + dark * 0.5;
        }
        default: {
            // Plain plaster: casements, a sill, shutters on some.
            size = vec2<f32>(bay * (0.40 + 0.14 * rnd(seed, 14.0)), rise * 0.50);
            lo = vec2<f32>((bay - size.x) * 0.5, rise * 0.29);
            let hi = lo + size;
            hole = cover(q, lo, hi, w);
            bars = 1.0 - 0.85 * span(q.x, bay * 0.5 - 0.035, bay * 0.5 + 0.035, w.x) * (1.0 - smoothstep(0.1, 0.4, w.x));
            if rnd(seed, 73.0) > 0.55 {
                let wings = cover(q, vec2<f32>(lo.x - size.x * 0.42, lo.y), vec2<f32>(lo.x - 0.03, hi.y), w)
                    + cover(q, vec2<f32>(hi.x + 0.03, lo.y), vec2<f32>(hi.x + size.x * 0.42, hi.y), w);
                let paint = select(vec3<f32>(0.05, 0.11, 0.09), vec3<f32>(0.16, 0.06, 0.04), rnd(seed, 74.0) > 0.5);
                wall = mix(wall, paint * light * (0.8 + 0.4 * step(0.5, fract(q.y / 0.11))), saturate(wings) * near);
            }
            wall = mix(wall, vec3<f32>(0.42) * light, saturate(cover(q, lo - 0.08, hi + 0.08, w) - hole) * near);
            dim = 0.75;
        }
    }
    let plain = wall;
    hole *= whole;
    if hole > 0.0 {
        var pane = dark;
        if rnd(whose, 41.0) < share {
            pane = home(q - lo, size, whose, ray, px);
        }
        wall = mix(wall, pane * bars, hole);
    }
    return mix(wall, plain * dim + vec3<f32>(1.0, 0.70, 0.42) * share * 0.085, blurred) * after;
}

// Rows of tiles or slates, wet, with the evening on their slope.
fn roofed(t: Seen, look: Look, own: vec3<f32>) -> vec3<f32> {
    let up = normalize(t.n + vec3<f32>(0.0, 0.8, 0.0));
    let rows = fract(t.p.y * 3.3 + 0.12 * hash1(floor(look.u * 2.8)));
    let tiles = 0.86 + 0.24 * mix(rows, 0.5, smoothstep(0.08, 0.25, look.foot.y));
    let slant = pow(1.0 - saturate(-dot(look.d, up)), 3.0);
    return own * (0.7 + 0.5 * fbm3(vec2<f32>(look.u, look.v) * 1.3 + t.size.w * 50.0)) * tiles * (lamplight(t.p, up) * 0.318 + place.sky.rgb * 1.5)
        + place.sky.rgb * (0.03 + 0.24 * slant);
}
