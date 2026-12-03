struct Scene { colors: array<vec4<f32>,5>, sound: vec4<f32>, look: vec4<f32> }
@group(0) @binding(0) var<uniform> scene: Scene;

fn beams(uv: vec2<f32>) -> vec3<f32> {
    var light = vec3<f32>(0.0);
    let depth = 1.03 - uv.y;
    let count = u32(scene.look.z);
    let haze = 0.52 + 0.48 * noise(uv * 5.0 + scene.sound.x * 0.14);
    for (var index = 0u; index < count; index++) {
        let seed = f32(index) * 2.39996;
        let head = (f32(index) + 0.5) / f32(count);
        let swing = 0.34 * sin(scene.sound.x * 0.55 + seed) + 0.08 * scene.sound.y * cos(seed);
        let cross = (uv.x - head) * scene.look.x - depth * swing;
        let radius = 0.009 + depth * (0.077 + 0.03 * scene.sound.z);
        light += scene.colors[index % 5u].rgb * exp(-cross * cross / (radius * radius)) * (0.16 + 0.45 * uv.y) * haze;
    }
    return light;
}

fn rain(uv: vec2<f32>) -> vec3<f32> {
    let position = vec2<f32>(uv.x * scene.look.x, uv.y);
    var light = vec3<f32>(0.0);
    for (var index = 0u; index < 5u; index++) {
        let salt = f32(index) + 1.0;
        let center = vec2<f32>(hash21(vec2<f32>(salt, 1.0)) * scene.look.x, 0.18 + 0.5 * hash21(vec2<f32>(salt, 4.0)));
        let delta = position - center;
        light += scene.colors[index].rgb * exp(-dot(delta,delta) * (18.0 + salt * 2.0)) * (0.19 + 0.12 * scene.sound.z);
    }
    let column = position.x * 32.0;
    let seed = hash21(vec2<f32>(floor(column), 8.0));
    let run = position.y * 5.0 + scene.sound.x * (0.38 + seed) + seed * 12.0;
    let drop = vec2<f32>((fract(column) - 0.5) * 1.8, (fract(run) - 0.23) * 4.8);
    let rim = exp(-abs(length(drop) - 0.21) * 28.0);
    let tail = exp(-abs(drop.x) * 28.0) * smoothstep(0.0, 0.3, drop.y) * exp(-max(0.0, drop.y) * 1.8);
    let wet = smoothstep(0.0, 0.18, seed - 0.4 + min(0.55, scene.sound.y * 0.55));
    return light + (rim + tail) * wet * scene.colors[4].rgb * (0.13 + 0.36 * scene.sound.w) * (0.3 + seed);
}

fn highway(uv: vec2<f32>) -> vec3<f32> {
    let horizon = 0.53;
    let sky = exp(-abs(uv.y - horizon) * 8.0);
    var light = scene.colors[1].rgb * sky * (0.12 + 0.09 * scene.sound.z);
    let depth = max(0.005, horizon - uv.y);
    let lane = (uv.x - 0.5) * scene.look.x / depth;
    let travel = 1.0 / depth + scene.sound.x * 2.8;
    let dashes = smoothstep(0.15, 0.35, sin(travel * 1.7));
    let road = exp(-abs(abs(lane) - 1.35) * 35.0) + dashes * exp(-abs(lane) * 48.0);
    light += scene.colors[3].rgb * road * depth * 0.9 * step(uv.y, horizon);
    for (var index = 0u; index < 6u; index++) {
        let distance = 1.0 + fract(f32(index) / 6.0 - scene.sound.x * 0.035) * 17.0;
        let side = select(-1.0, 1.0, index % 2u == 0u);
        let lamp = vec2<f32>(side * 1.6 / distance, 0.38 / distance);
        let delta = vec2<f32>((uv.x - 0.5) * scene.look.x, uv.y - horizon) - lamp;
        light += scene.colors[index % 5u].rgb * exp(-length(delta) * distance * 19.0) * (0.5 + 0.4 * scene.sound.w);
        let travel_car = fract(f32(index) * 0.382 + side * scene.sound.x * (0.027 + 0.002 * f32(index)));
        let near = 1.0 / (1.3 + travel_car * 15.0);
        let car = vec2<f32>(side * 0.59 * near, -0.51 * near);
        let from_car = vec2<f32>((uv.x - 0.5) * scene.look.x, uv.y - horizon) - car;
        let pair = vec2<f32>(abs(from_car.x) - near * 0.07, from_car.y);
        let streak = length(pair * vec2<f32>(1.0, select(1.0, 0.36, pair.y < 0.0)));
        let lamps = select(vec3<f32>(0.95, 0.81, 0.61), vec3<f32>(0.92, 0.19, 0.08), side > 0.0);
        light += lamps * exp(-streak * 42.0 / near) * (0.52 + 0.42 * scene.sound.y);
    }
    return light;
}

fn scene_color(input: Vertex) -> vec4<f32> {
    var light: vec3<f32>;
    if scene.look.w < 0.5 { light = beams(input.uv); }
    else if scene.look.w < 1.5 { light = rain(input.uv); }
    else { light = highway(input.uv); }
    light = limit_luma(light * (0.65 + 0.35 * scene.look.y), 0.38, 0.6);
    return vec4<f32>(clamp(light * 0.9 + dither(input.position.xy), vec3<f32>(0.0), vec3<f32>(0.9)), 0.9);
}
@fragment fn scene_fragment(input: Vertex) -> @location(0) vec4<f32> { return scene_color(input); }
@fragment fn scene_srgb(input: Vertex) -> @location(0) vec4<f32> { return encoded_for_srgb_target(scene_color(input)); }
