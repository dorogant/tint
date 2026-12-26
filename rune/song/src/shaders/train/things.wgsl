// Everything out there that was built: boxes, whose faces are worked out by what they are. The kinds
// are told in train/town.rs.

struct Thing {
    // The middle of its box, and its kind.
    @location(0) at: vec4<f32>,
    // Half its size, and a number of its own.
    @location(1) size: vec4<f32>,
    // Its colour, and how far it shines by itself.
    @location(2) color: vec4<f32>,
    // What its kind makes of these.
    @location(3) made: vec4<f32>,
}

struct Seen {
    @builtin(position) position: vec4<f32>,
    @location(0) p: vec3<f32>,
    @location(1) @interpolate(flat) n: vec3<f32>,
    @location(2) @interpolate(flat) at: vec4<f32>,
    @location(3) @interpolate(flat) size: vec4<f32>,
    @location(4) @interpolate(flat) color: vec4<f32>,
    @location(5) @interpolate(flat) made: vec4<f32>,
}

fn corner(i: u32) -> vec2<f32> {
    return vec2<f32>(select(-1.0, 1.0, i == 1u || i >= 4u), select(-1.0, 1.0, i == 2u || i == 3u || i == 5u));
}

// One of the three faces of a box that look at us: a place on it, from -1 to 1, and where it looks.
struct Face {
    l: vec3<f32>,
    n: vec3<f32>,
}

fn face(i: u32, towards: vec3<f32>) -> Face {
    let q = corner(i % 6u);
    let s = select(vec3<f32>(-1.0), vec3<f32>(1.0), towards > vec3<f32>(0.0));
    if i < 6u {
        return Face(vec3<f32>(s.x, q.y, q.x), vec3<f32>(s.x, 0.0, 0.0));
    }
    if i < 12u {
        return Face(vec3<f32>(q.x, q.y, s.z), vec3<f32>(0.0, 0.0, s.z));
    }
    return Face(vec3<f32>(q.x, s.y, q.y), vec3<f32>(0.0, s.y, 0.0));
}

@vertex
fn thing_vertex(@builtin(vertex_index) i: u32, t: Thing) -> Seen {
    let f = face(i, ours() - t.at.xyz);
    let kind = i32(t.at.w);
    var p = t.at.xyz + f.l * t.size.xyz;
    if kind == 0 {
        // A box may climb towards us.
        p.y += f.l.x * t.made.y;
    } else if f.l.y > 0.0 {
        // A roof draws in towards its top, on one side or on both.
        if kind == 7 {
            p -= vec3<f32>(f.l.x * t.made.y, 0.0, f.l.z * t.made.z);
        } else if kind == 12 {
            p.z = t.at.z;
        } else if kind == 13 {
            p.x = t.at.x;
        }
    }
    return Seen(placed(p), p, f.n, t.at, t.size, t.color, t.made);
}

// A place on a thing, and how one looks at it.
struct Look {
    p: vec3<f32>,
    n: vec3<f32>,
    // Which way we look there, and how far it is.
    d: vec3<f32>,
    far: f32,
    // Metres a pixel takes on that face, and the softest an edge on it gets.
    foot: vec2<f32>,
    soft: vec2<f32>,
    // Along the face and up it, from its corner; how wide and how tall it is; whether it looks at the line.
    u: f32,
    v: f32,
    wide: f32,
    tall: f32,
    front: bool,
}

fn looked(in: Seen) -> Look {
    let front = abs(in.n.x) > 0.5;
    let on = select(select(in.p.xz, in.p.xy, abs(in.n.z) > 0.5), in.p.zy, front);
    let ray = in.p - ours();
    let far = length(ray);
    let foot = fwidth(on);
    let from_corner = in.p - in.at.xyz + in.size.xyz;
    return Look(
        in.p, in.n, ray / far, far, foot, max(foot * 0.6, vec2<f32>(0.012)),
        select(from_corner.x, from_corner.z, front), from_corner.y,
        2.0 * select(in.size.x, in.size.z, front), 2.0 * in.size.y, front,
    );
}

// A sign that stands out from a wall on an arm: lit from inside, something round on it, a line of
// writing under that.
fn hanging_sign(t: Seen, l: vec3<f32>, c: vec3<f32>) -> vec3<f32> {
    if abs(t.n.y) > 0.5 {
        return c * 0.07 * place.beat.x;
    }
    let q = select(l.xy, l.zy, abs(t.n.x) > 0.5);
    let shape = select(t.size.y / t.size.x, t.size.y / t.size.z, abs(t.n.x) > 0.5);
    let round_ = 1.0 - smoothstep(0.50, 0.56, length(vec2<f32>(q.x, (q.y - 0.25) * shape) - 0.2 * (t.size.w - 0.5)));
    let written = step(q.y, -0.55) * step(0.35, fract(q.y * 9.0)) * step(abs(q.x), 0.7);
    return mix(c * 1.2, vec3<f32>(1.5), max(round_, written) * 0.64) * place.beat.x;
}

// A clock, lit from inside. It has the same time every evening, and its hands move.
fn clock(l: vec3<f32>, look: Look, strength: f32) -> vec4<f32> {
    let q = l.zy;
    let r = length(q);
    let turn = vec2<f32>(4.9, 1.1 + place.beat.w * 0.0017);
    let big = vec2<f32>(sin(turn.y), cos(turn.y));
    let small = vec2<f32>(sin(turn.x), cos(turn.x));
    let ticks = smoothstep(0.80, 0.90, cos(atan2(q.x, q.y) * 12.0)) * span(r, 0.70, 0.86, 0.03);
    let long = (1.0 - smoothstep(0.03, 0.06, abs(q.x * big.y - q.y * big.x))) * step(0.0, dot(q, big)) * step(r, 0.80);
    let short = (1.0 - smoothstep(0.045, 0.075, abs(q.x * small.y - q.y * small.x))) * step(0.0, dot(q, small)) * step(r, 0.52);
    let face_ = 1.0 - smoothstep(0.90, 0.93 + look.foot.x / look.wide * 2.0, r);
    return vec4<f32>(vec3<f32>(1.0, 0.86, 0.62) * strength * (1.0 - 0.9 * max(ticks, max(long, short))), face_);
}

// Nothing here can be seen through, so the graphics card needn't draw what is hidden by it.
@fragment
fn thing_fragment(in: Seen) -> @location(0) vec4<f32> {
    let look = looked(in);
    let l = (in.p - in.at.xyz) / in.size.xyz;
    let kind = i32(in.at.w);
    let paint = ink(in.color.rgb);
    var c = paint;
    if kind == 9 || (kind == 12 && look.front) {
        c = facade(in, look, i32(in.made.x), in.made.w);
    } else if kind == 1 {
        c = shops(in, look);
    } else if kind == 7 || kind == 12 || (kind == 13 && abs(in.n.z) < 0.5) {
        // Behind a gable: slate or tiles, by chance.
        let own = select(paint, select(vec3<f32>(0.040, 0.044, 0.050), vec3<f32>(0.095, 0.040, 0.026), rnd(in.size.w, 91.0) > 0.5), kind == 12);
        c = roofed(in, look, own);
    } else if kind == 13 {
        c = in.made.rgb * (0.85 + 0.3 * fbm3(vec2<f32>(look.u, look.v))) * (lamplight(in.p, in.n) * 0.318 + place.sky.rgb * 0.5);
    } else if kind == 2 {
        c = hanging_sign(in, l, paint);
    } else if kind == 5 {
        c = paint * in.color.a;
    } else if kind == 15 {
        c = paint * place.sky.rgb;
        if look.front {
            let dial = clock(l, look, in.color.a);
            c = mix(c, dial.rgb, dial.a);
        }
    } else {
        c = paint * (lamplight(in.p, in.n) * 0.318 + place.sky.rgb * 0.5 + WASH * in.color.a * 1.2);
    }
    return vec4<f32>(hazed(c, in.p, look.far), 1.0 / max(look.far, 1.0));
}
