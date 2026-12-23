// A mesh gradient: four colours, each at a place it drifts round, that run into each other.
// `rune-fx`'s, after `mesh_gradient` in its fill.wgsl (MIT License, Copyright (c) 2026 Anomaly).
//
// rect: left, top, width and height in window pixels.
// window: its size in pixels, the corner radius of `clip` in pixels, and 1 where the frame blends in
//         linear light.
// clip: left, top, right and bottom of what may be drawn, in window pixels.
// face: the corner radius in pixels, how far a grain of noise moves a channel, which hides the steps
//       eight bits leave, what bends it, and how far it has flowed.
// down: how far down each colour is, as a share of the height.
// colors: each in OKLab, and how far right it is, as a share of the width.
struct Mesh {
    rect: vec4<f32>,
    window: vec4<f32>,
    clip: vec4<f32>,
    face: vec4<f32>,
    down: vec4<f32>,
    colors: array<vec4<f32>, 4>,
}

@group(0) @binding(0) var<uniform> mesh: Mesh;

struct Corner {
    @builtin(position) position: vec4<f32>,
    // In window pixels.
    @location(0) at: vec2<f32>,
}

@vertex
fn quad_vertex(@builtin(vertex_index) id: u32) -> Corner {
    let from = max(mesh.rect.xy - 1.0, mesh.clip.xy);
    let to = max(min(mesh.rect.xy + mesh.rect.zw + 1.0, mesh.clip.zw), from);
    let at = mix(from, to, vec2<f32>(f32(id & 1u), f32(id >> 1u)));
    let clip = at / mesh.window.xy * 2.0 - 1.0;
    return Corner(vec4<f32>(clip.x, -clip.y, 0.0, 1.0), at);
}

fn stirred(number: u32) -> u32 {
    let state = number * 747796405u + 2891336453u;
    let word = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
    return (word >> 22u) ^ word;
}

// What a corner of the noise's grid adds `from` there.
fn slope(corner: vec2<i32>, from: vec2<f32>, seed: u32) -> f32 {
    let number = stirred(bitcast<u32>(corner.x) ^ stirred(bitcast<u32>(corner.y) ^ stirred(seed)));
    let turn = f32(number >> 8u) * (6.2831853 / 16777216.0);
    return cos(turn) * from.x + sin(turn) * from.y;
}

fn noise(at: vec2<f32>, seed: u32) -> f32 {
    let cell = floor(at);
    let corner = vec2<i32>(cell);
    let f = at - cell;
    let ease = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let above = mix(slope(corner, f, seed), slope(corner + vec2<i32>(1, 0), f - vec2<f32>(1.0, 0.0), seed), ease.x);
    let below = mix(slope(corner + vec2<i32>(0, 1), f - vec2<f32>(0.0, 1.0), seed), slope(corner + vec2<i32>(1, 1), f - vec2<f32>(1.0, 1.0), seed), ease.x);
    return mix(above, below, ease.y) * 1.41421;
}

// Pixels from the edge of a box round its middle, less than nothing inside it.
fn past(from: vec2<f32>, half: vec2<f32>, round: f32) -> f32 {
    let radius = min(round, min(half.x, half.y));
    let corner = abs(from) - (half - radius);
    return length(max(corner, vec2<f32>(0.0))) + min(max(corner.x, corner.y), 0.0) - radius;
}

@fragment
fn quad_fragment(in: Corner) -> @location(0) vec4<f32> {
    let from = in.at - mesh.rect.xy;
    var place = from / mesh.rect.zw;
    let seed = u32(mesh.face.z);
    let flowed = mesh.face.w;
    place += 0.0315 * vec2<f32>(noise(place * 2.1 + vec2<f32>(flowed * 0.11, 0.0), seed + 5u), noise(place * 2.1 + vec2<f32>(3.7, -flowed * 0.09), seed + 9u));

    // How much of each colour there is: the more, the nearer it is.
    let shape = mesh.rect.zw / max(mesh.rect.z, mesh.rect.w);
    let across = (place.x - vec4<f32>(mesh.colors[0].w, mesh.colors[1].w, mesh.colors[2].w, mesh.colors[3].w)) * shape.x;
    let down = (place.y - mesh.down) * shape.y;
    let much = pow(across * across + down * down + 0.004, vec4<f32>(-1.6));
    let sum = mesh.colors[0].xyz * much.x + mesh.colors[1].xyz * much.y + mesh.colors[2].xyz * much.z + mesh.colors[3].xyz * much.w;
    let lab = sum / dot(much, vec4<f32>(1.0));

    let root = vec3<f32>(
        lab.x + 0.39633778 * lab.y + 0.21580376 * lab.z,
        lab.x - 0.10556135 * lab.y - 0.06385417 * lab.z,
        lab.x - 0.08948418 * lab.y - 1.29148555 * lab.z,
    );
    let cone = root * root * root;
    let light = clamp(vec3<f32>(
        4.07674166 * cone.x - 3.30771159 * cone.y + 0.23096993 * cone.z,
        -1.26843800 * cone.x + 2.60975740 * cone.y - 0.34131940 * cone.z,
        -0.00419609 * cone.x - 0.70341861 * cone.y + 1.70761470 * cone.z,
    ), vec3<f32>(0.0), vec3<f32>(1.0));
    var color = select(1.055 * pow(light, vec3<f32>(1.0 / 2.4)) - 0.055, light * 12.92, light <= vec3<f32>(0.0031308));
    let grain = fract(52.9829189 * fract(dot(floor(in.position.xy), vec2<f32>(0.06711056, 0.00583715)))) - 0.5;
    color = max(color + grain * mesh.face.y, vec3<f32>(0.0));
    if mesh.window.w > 0.5 {
        color = select(pow((color + 0.055) / 1.055, vec3<f32>(2.4)), color / 12.92, color <= vec3<f32>(0.04045));
    }

    // Its corners and those of what it is cut to, a pixel of soft edge each.
    let half = mesh.rect.zw * 0.5;
    var kept = clamp(0.5 - past(from - half, half, mesh.face.x), 0.0, 1.0);
    if mesh.window.z > 0.0 {
        let room = (mesh.clip.zw - mesh.clip.xy) * 0.5;
        kept *= clamp(0.5 - past(in.at - mesh.clip.xy - room, room, mesh.window.z), 0.0, 1.0);
    }
    return vec4<f32>(color, 1.0) * kept;
}
