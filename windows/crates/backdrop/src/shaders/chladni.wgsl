struct SandUniforms {
    modes: array<vec4<f32>, 16>,
    plate: vec4<f32>,
    motion: vec4<f32>,
    state: vec4<f32>,
    colors: array<vec4<f32>, 4>,
    frame: vec4<f32>,
    light: vec4<f32>,
}

struct Grain {
    position: vec2<f32>,
    heat: f32,
    seed: u32,
}

@group(0) @binding(0) var<uniform> u: SandUniforms;
@group(0) @binding(1) var<storage, read_write> grains: array<Grain>;
@group(0) @binding(2) var sand_light: texture_2d<f32>;
@group(0) @binding(3) var soft: sampler;

const PI: f32 = 3.141592653589793;

fn next_seed(seed: u32) -> u32 {
    return seed * 1664525u + 1013904223u;
}

fn unit(seed: u32) -> f32 {
    return f32(seed >> 8u) * (1.0 / 16777216.0);
}

fn grain_seed(id: u32) -> f32 {
    let value = id * 747796405u + 2891336453u;
    let hash = ((value >> ((value >> 28u) + 4u)) ^ value) * 277803737u;
    return unit(hash ^ (hash >> 22u));
}

@compute @workgroup_size(64)
fn sand_step(@builtin(global_invocation_id) index: vec3<u32>) {
    let id = index.x;
    if id >= u32(u.state.x) { return; }
    var grain = grains[id];
    let aspect = u.plate.x;
    var pos = grain.position * vec2<f32>(aspect, 1.0);
    let turn = pos * (PI / u.plate.y);
    let cosine = cos(turn);
    let sine = sin(turn);
    var c: array<vec2<f32>, 16>;
    var w: array<vec2<f32>, 16>;
    c[0] = vec2<f32>(1.0);
    w[0] = vec2<f32>(0.0);
    for (var wave = 1u; wave < 16u; wave++) {
        c[wave] = c[wave - 1u] * cosine - w[wave - 1u] * sine;
        w[wave] = w[wave - 1u] * cosine + c[wave - 1u] * sine;
    }
    var moving = 0.0;
    var slope = vec2<f32>(0.0);
    for (var voice = 0u; voice < 4u; voice++) {
        if u.modes[voice * 4u].z == 0.0 { continue; }
        var displacement = 0.0;
        var gradient = vec2<f32>(0.0);
        for (var slot = 0u; slot < 4u; slot++) {
            let mode = u.modes[voice * 4u + slot];
            let p = u32(mode.x);
            let q = u32(mode.y);
            displacement += mode.z * (c[p].x * c[q].y + c[q].x * c[p].y);
            gradient -= mode.z * vec2<f32>(mode.x * w[p].x * c[q].y + mode.y * w[q].x * c[p].y,
                                          mode.y * c[p].x * w[q].y + mode.x * c[q].x * w[p].y);
        }
        moving += displacement * displacement;
        slope += 2.0 * displacement * gradient;
    }
    let level = sqrt(max(0.0, moving + u.plate.z));
    let lane = u.motion.y * (0.35 + 0.65 * grain_seed(id));
    let above = max(level - lane, 0.0);
    let fall = slope * (0.5 * PI / (u.plate.y * max(level, 0.03)));
    let tick = u.motion.w;
    let drift = -(u.motion.x * tick * above) * fall / (dot(fall, fall) + u.state.y);
    let downhill = drift * min(1.0, 0.05 * tick / max(length(drift), 0.00001));
    grain.seed = next_seed(grain.seed);
    let angle = unit(grain.seed) * 2.0 * PI;
    grain.seed = next_seed(grain.seed);
    let toss = (u.plate.w * (0.004 * above + 0.03 * min(moving, 2.0)) + u.motion.z * (0.3 + 0.7 * unit(grain.seed))) * tick;
    let flung = vec2<f32>(cos(angle), sin(angle)) * toss;
    pos += downhill * u.state.z + flung * sqrt(u.state.z);
    if abs(pos.x) > aspect + 0.04 || abs(pos.y) > 1.04 {
        grain.seed = next_seed(grain.seed);
        pos.x = (unit(grain.seed) * 2.0 - 1.0) * aspect;
        grain.seed = next_seed(grain.seed);
        pos.y = unit(grain.seed) * 2.0 - 1.0;
    }
    let speed = length(downhill + flung) / max(tick, 0.01);
    grain.heat = mix(grain.heat, speed, 1.0 - pow(0.82, tick * u.state.z));
    grain.position = pos / vec2<f32>(aspect, 1.0);
    grains[id] = grain;
}

struct Splat {
    @builtin(position) position: vec4<f32>,
    @location(0) point: vec2<f32>,
    @location(1) tint: vec3<f32>,
}

@vertex
fn sand_vertex(@builtin(vertex_index) corner: u32, @builtin(instance_index) id: u32,
               @location(0) position: vec2<f32>, @location(1) temperature: f32) -> Splat {
    let point = vec2<f32>(f32(corner & 1u), f32(corner >> 1u)) * 2.0 - 1.0;
    let seed = grain_seed(id);
    let heat = clamp(temperature * 55.0, 0.0, 1.0);
    let radius = length(vec2<f32>(position.x * u.frame.x / u.frame.y, position.y));
    let base = select(select(u.colors[3].rgb, u.colors[1].rgb, seed < 0.75), u.colors[0].rgb, seed < 0.4);
    let sand = mix(base, mix(u.colors[0].rgb, u.colors[1].rgb, smoothstep(0.2, 1.6, radius)), 0.5);
    let glint = select(0.0, 1.0, fract(seed * 91.7 + u.frame.z * 0.618) < u.light.w * 0.04);
    let color = mix(sand, u.colors[2].rgb, max(heat * 0.85, glint));
    let bright = (0.55 + 0.45 * u.light.z) * (0.5 + 0.5 * fract(seed * 7.3)) + heat * 1.2 + glint * 2.0;
    let size = u.frame.w * (0.75 + 0.6 * fract(seed * 3.1) + heat * 0.7 + glint * 1.6);
    return Splat(vec4<f32>(position + point * size / u.frame.xy, 0.0, 1.0), point, color * (0.65 * bright));
}

@fragment
fn sand_grain(in: Splat) -> @location(0) vec4<f32> {
    return vec4<f32>(in.tint * (1.0 - smoothstep(0.25, 1.0, length(in.point))), 0.0);
}

fn sand_picture(in: Vertex) -> vec4<f32> {
    let uv = vec2<f32>(in.uv.x, 1.0 - in.uv.y);
    let pixel = 1.0 / u.frame.xy;
    let grains = textureSample(sand_light, soft, uv).rgb;
    let offset = pixel * (1.5 + u.light.y);
    let haze = (textureSample(sand_light, soft, uv + offset).rgb
              + textureSample(sand_light, soft, uv - offset).rgb
              + textureSample(sand_light, soft, uv + vec2<f32>(offset.x, -offset.y)).rgb
              + textureSample(sand_light, soft, uv + vec2<f32>(-offset.x, offset.y)).rgb) * (0.1 * u.light.x);
    let pos = (in.uv * 2.0 - 1.0) * vec2<f32>(u.frame.x / u.frame.y, 1.0);
    let metal = (u.colors[0].rgb + u.colors[1].rgb) * (0.028 * (1.0 - 0.32 * min(1.0, dot(pos, pos) * 0.3)));
    return vec4<f32>(limit_luma(metal + grains + haze, 0.24, 0.50) + dither(in.position.xy), 1.0);
}

@fragment
fn sand_composite(in: Vertex) -> @location(0) vec4<f32> {
    return sand_picture(in);
}

@fragment
fn sand_composite_srgb(in: Vertex) -> @location(0) vec4<f32> {
    return encoded_for_srgb_target(sand_picture(in));
}
