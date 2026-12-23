// The drop that a saved song's plus lets go (shed.rs): pinched off there, it runs over to a row that reaches out for it and
// swallows it.
//
// holds: left, top, right and bottom of the least that has all of it in it, in window pixels.
// window: its size in pixels, the pixels in a point, and 1 where the frame blends in linear light.
// row: left, top, width and height of the row.
// ends: where it comes from and where it runs to. over: what its way bends towards, and how round the row is.
// ink: its colour.
// is: how far along its way it is, 0 to 1, and for how many seconds it has been in the row.
struct Drop {
    holds: vec4<f32>,
    window: vec4<f32>,
    row: vec4<f32>,
    ends: vec4<f32>,
    over: vec4<f32>,
    ink: vec4<f32>,
    runs: vec4<f32>,
}

@group(0) @binding(0) var<uniform> drop: Drop;
@group(1) @binding(0) var nothing: texture_2d<f32>;
@group(1) @binding(1) var smoothing: sampler;

struct Corner {
    @builtin(position) position: vec4<f32>,
    // In window pixels.
    @location(0) at: vec2<f32>,
}

@vertex
fn quad_vertex(@builtin(vertex_index) id: u32) -> Corner {
    let at = mix(drop.holds.xy, drop.holds.zw, vec2<f32>(f32(id & 1u), f32(id >> 1u)));
    let clip = at / drop.window.xy * 2.0 - 1.0;
    return Corner(vec4<f32>(clip.x, -clip.y, 0.0, 1.0), at);
}

fn glint(away: f32, wide: f32) -> f32 {
    return exp(-away * away / (wide * wide));
}

// Two shapes that run into each other like water from `wide` on.
fn join(one: f32, two: f32, wide: f32) -> f32 {
    let near = max(wide - abs(one - two), 0.0) / wide;
    return min(one, two) - near * near * wide * 0.25;
}

fn path(share: f32) -> vec2<f32> {
    let at = clamp(share, 0.0, 1.0);
    return mix(mix(drop.ends.xy, drop.over.xy, at), mix(drop.over.xy, drop.ends.zw, at), at);
}

// The body, from where it is back to where it was a moment ago.
fn body(p: vec2<f32>, head: f32, tail: f32) -> f32 {
    let to = path(drop.runs.x);
    let long = path(drop.runs.x - 0.085) - to;
    let along = clamp(dot(p - to, long) / max(dot(long, long), 0.01), 0.0, 1.0);
    return length(p - to - long * along) - mix(head, tail, along);
}

fn plate(p: vec2<f32>) -> f32 {
    let half = drop.row.zw * 0.5;
    let round = min(drop.over.z, half.y);
    let corner = abs(p - drop.row.xy - half) - half + round;
    return length(max(corner, vec2<f32>(0.0))) + min(max(corner.x, corner.y), 0.0) - round;
}

// How far `p` is from its edge, less than nothing inside it.
fn shape(p: vec2<f32>) -> f32 {
    let unit = drop.window.z;
    let share = drop.runs.x;
    let left = (1.0 - smoothstep(0.0, 0.16, drop.runs.y)) * unit;
    var away = body(p, 8.6 * left, 3.2 * left);
    // Two that it loses on the way.
    away = join(away, length(p - path(share - 0.15)) - 2.6 * left * smoothstep(0.12, 0.3, share), 7.0 * unit);
    away = join(away, length(p - path(share - 0.215)) - 1.7 * left * smoothstep(0.2, 0.4, share), 5.0 * unit);
    if share < 0.2 {
        away = join(away, length(p - drop.ends.xy) - 6.5 * unit * (1.0 - smoothstep(0.0, 0.2, share)), 9.0 * unit);
    }
    let reaches = smoothstep(0.7, 0.98, share);
    if reaches > 0.0 {
        away = join(away, plate(p) + 3.0 * unit * (1.0 - reaches), 26.0 * unit * reaches * (1.0 - 0.7 * (1.0 - left / unit)));
    }
    return away;
}

@fragment
fn quad_fragment(in: Corner) -> @location(0) vec4<f32> {
    let unit = drop.window.z;
    let away = shape(in.at);
    let covers = clamp(0.5 - away, 0.0, 1.0);
    if covers <= 0.0 {
        return vec4<f32>(0.0);
    }
    let step = vec2<f32>(0.75 * unit, 0.0);
    let slope = vec2<f32>(shape(in.at + step.xy) - shape(in.at - step.xy), shape(in.at + step.yx) - shape(in.at - step.yx)) / (1.5 * unit);
    let deep = clamp(-away / (8.0 * unit), 0.0, 1.0);
    let rise = sqrt(1.0 - (1.0 - deep) * (1.0 - deep));
    let normal = normalize(vec3<f32>(slope * (1.0 - rise), 0.35 + rise));
    let lamp = normalize(vec3<f32>(-0.5, -0.75, 0.7));
    let lit = max(dot(normal, lamp), 0.0);
    let shine = pow(max(reflect(-lamp, normal).z, 0.0), 34.0);
    // In the row it is thin, so that the name stays readable, and a wave runs through it.
    let after = drop.runs.y;
    let own = body(in.at, 8.6 * unit, 3.2 * unit) + 14.0 * unit * smoothstep(0.0, 0.14, after);
    let within = smoothstep(3.0 * unit, -3.0 * unit, plate(in.at)) * smoothstep(-2.0 * unit, 7.0 * unit, own);
    let across = (in.at.x - drop.row.x) / drop.row.z;
    let wave = select(0.0, glint(across - 1.0 + after * 2.1, 0.22), after > 0.0);
    var color = min(drop.ink.rgb * (0.42 + 0.75 * lit) + 0.85 * shine * (1.0 - 0.7 * within) + 0.2 * (1.0 - rise) * drop.ink.rgb, vec3<f32>(1.0));
    let shows = covers * mix(0.96, 0.2 + 0.34 * wave, within) * exp(-after * 3.4) * (1.0 - smoothstep(0.55, 0.94, after));
    if drop.window.w > 0.5 {
        color = select(pow((color + 0.055) / 1.055, vec3<f32>(2.4)), color / 12.92, color <= vec3<f32>(0.04045));
    }
    return vec4<f32>(color, 1.0) * shows;
}
