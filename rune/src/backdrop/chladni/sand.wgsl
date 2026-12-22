// The sand on Chladni's plate, after the Mac's shaders of the same picture
// (`ReactiveShader.sand`). `PRELUDE` goes before it.
//
// The grains are moved here, one thread to a grain: each is thrown about as hard
// as the plate moves under it and nudged down the slope of that motion, which is
// what a tilted, jumping surface does to a grain, so it ends on a line where the
// plate is still. Then each is drawn as a point of light into a picture that keeps
// a moment of the last frames, so a grain in flight leaves a short streak, and that
// picture is laid over the dark plate with the glow a little sand gives off.

// x and y from -1 to 1 across the window whatever its shape, so a resize moves no grain.
struct Grain {
    position: vec2<f32>,
    // How fast it is going, eased: what makes a flung grain pale and bright.
    heat: f32,
    random: u32,
}

// One step of the musical plate.
struct Shake {
    // Per tone four figures: waves one way and the other, and how far the figure
    // swings. The first one's last number is the first grain to move.
    modes: array<vec4<f32>, 16>,
    // The window's width over its height, the plate's half side in half heights,
    // the share of the motion with no figure, how hard the plate shakes.
    plate: vec4<f32>,
    // The share of its way to rest a grain covers in a step, how far from a still line
    // the laziest grain stops, the plate's jump, the step in sixtieths of a second.
    motion: vec4<f32>,
    // How many grains, the figure's mean square slope, the share of its pace the sand
    // keeps, the tension of a build.
    state: vec4<f32>,
    // What the bass pushes, the snare's ring, the cymbals' wash, a throw of the whole bed.
    accents: vec4<f32>,
}

// Drawing the grains, and the light they give.
struct Look {
    // Three sands and, third, the pale one a moving grain turns, as light.
    colors: array<vec4<f32>, 4>,
    // A grain's size in pixels, the share of its light it leaves this frame, loudness, hats.
    grain: vec4<f32>,
    // Width, height, a count of frames for the glints, width over height.
    frame: vec4<f32>,
    // Glow, blur, the leading tone's part and the supporting ones'.
    light: vec4<f32>,
}

struct Mode {
    shape: vec4<f32>,
    response: vec4<f32>,
}

struct Wave {
    modes: array<Mode, 3>,
    drive: vec4<f32>,
}

// One step of the aluminium plate (`physical::Uniforms`).
struct Metal {
    waves: array<Wave, 6>,
    plate: vec4<f32>,
    state: vec4<f32>,
    contacts: vec4<f32>,
}

@group(0) @binding(0) var<uniform> shake: Shake;
@group(0) @binding(1) var<storage, read_write> grains: array<Grain>;
@group(0) @binding(2) var<uniform> look: Look;
@group(0) @binding(3) var gathered: texture_2d<f32>;
@group(0) @binding(4) var smoothly: sampler;
@group(0) @binding(5) var<uniform> metal: Metal;
// A grain in the air over the aluminium plate: how fast it goes across and up the
// plate, how high it is, how fast it rises. Metres and seconds.
@group(0) @binding(6) var<storage, read_write> flights: array<vec4<f32>>;
@group(0) @binding(7) var<storage, read_write> counting: array<atomic<u32>>;
@group(0) @binding(8) var<storage, read> counted: array<u32>;

const PI: f32 = 3.141592653589793;

fn next_random(seed: u32) -> u32 {
    var s = seed;
    s ^= s << 13u;
    s ^= s >> 17u;
    s ^= s << 5u;
    return s;
}

fn share_of(random: u32) -> f32 {
    return f32(random >> 8u) * (1.0 / 16777216.0);
}

// The same number for a grain in every frame: which sand it is, how lazy.
fn nature(id: u32) -> f32 {
    var n = id * 747796405u + 2891336453u;
    n = ((n >> ((n >> 28u) + 4u)) ^ n) * 277803737u;
    return share_of(n ^ (n >> 22u));
}

// Heavy, ordinary and fine grains, the same ones across frames and resizes.
fn lightness(kind: f32) -> f32 {
    let sort = fract(kind * 47.0);
    if sort < 0.3 {
        return 0.68;
    }
    return select(1.35, 1.0, sort < 0.8);
}

@compute @workgroup_size(64)
fn sand_shake(@builtin(global_invocation_id) thread: vec3<u32>) {
    let id = thread.x + u32(shake.modes[0].w);
    if id >= u32(shake.state.x) {
        return;
    }
    var grain = grains[id];
    let aspect = shake.plate.x;
    let side = shake.plate.y;
    let kind = nature(id);
    let light = lightness(kind);
    var at = vec2<f32>(grain.position.x * aspect, grain.position.y);
    var random = next_random(grain.random);
    let first = share_of(random);
    random = next_random(random);
    let second = share_of(random);

    // The cosine and sine of every whole number of waves, each from the one before.
    let turn = at * (PI / side);
    let cosine = cos(turn);
    let sine = sin(turn);
    var c: array<vec2<f32>, 16>;
    var w: array<vec2<f32>, 16>;
    c[0] = vec2<f32>(1.0);
    w[0] = vec2<f32>(0.0);
    for (var n = 1u; n < 16u; n++) {
        c[n] = c[n - 1u] * cosine - w[n - 1u] * sine;
        w[n] = w[n - 1u] * cosine + c[n - 1u] * sine;
    }
    // The plate's motion under the grain, squared and summed over the tones (two of
    // different pitch never cancel), and which way it falls.
    var moving = 0.0;
    var slope = vec2<f32>(0.0);
    for (var tone = 0u; tone < 4u; tone++) {
        if shake.modes[tone * 4u].z == 0.0 {
            continue;
        }
        var swing = 0.0;
        var tilt = vec2<f32>(0.0);
        for (var i = 0u; i < 4u; i++) {
            let mode = shake.modes[tone * 4u + i];
            let p = u32(mode.x);
            let q = u32(mode.y);
            swing += mode.z * (c[p].x * c[q].y + c[q].x * c[p].y);
            tilt -= mode.z * vec2<f32>(mode.x * w[p].x * c[q].y + mode.y * w[q].x * c[p].y,
                                      mode.y * c[p].x * w[q].y + mode.x * c[q].x * w[p].y);
        }
        moving += swing * swing;
        slope += 2.0 * swing * tilt;
    }
    slope *= PI / side;

    let drive = shake.plate.w;
    let tick = shake.motion.w;
    let level = sqrt(moving + shake.plate.z);
    // Below what it takes to lift a grain the grain lies still. Each has its own idea of
    // that, so a line of sand has a width, as a ridge of it has.
    let lane = shake.motion.y * (0.35 + 0.65 * kind);
    let above = max(level - lane, 0.0);
    // Its step is its height above rest over the slope under it, held down by the
    // figure's own mean slope where there is hardly any: across a line it is most of the
    // way in a step of six, along it (down the slope of a fainter tone's figure) a crawl.
    let fall = slope * (0.5 / max(level, 0.03));
    var way = -(shake.motion.x * tick * above * light) * fall / (dot(fall, fall) + shake.state.y);
    let outward = at / side;
    let radius = length(outward);
    way += outward * (tick * (shake.accents.x * (1.0 - 0.65 * radius) + 0.024 * shake.accents.w * light / max(0.18, radius)));
    let far = length(way);
    let most = 0.05 * tick;
    if far > most {
        way *= most / far;
    }
    // Thrown as far as the figure moves under it: wide of the lines a grain is flung about
    // and lands anywhere, on them it only trembles with whatever has no figure. Flung
    // less, sand goes to the nearest point of each new figure and no further, and after a
    // few of them it lies in a few heaps where their lines happened to cross.
    // A snare loosens a narrow travelling band, and a cymbal's tail lofts the fine grains.
    let ring = saturate(1.0 - 4.0 * abs(radius - (1.0 - shake.accents.y)));
    let scatter = 0.018 * ring * shake.accents.y;
    let wash = shake.accents.z * max(0.0, light - 1.0) * 0.016;
    let tremble = 0.0022 * shake.state.w * light;
    let toss = (drive * (0.004 * above + 0.03 * min(moving, 2.0) + wash + tremble)
              + (shake.motion.z + scatter) * (0.3 + 0.7 * second)) * tick;
    let angle = first * 2.0 * PI;
    let flung = vec2<f32>(cos(angle), sin(angle)) * (toss * light * light);
    // After a pause the sand's time runs out. A grain's way to its line is cut by the
    // share of the pace that is left, its hopping by the root of that, as a random walk's
    // reach goes with the root of its time. Cut alike, the lines would draw in to a hair.
    let pace = shake.state.z;
    let speed = length(way + flung);
    at += way * pace + flung * sqrt(pace);
    // Sand that leaves the plate is gone; as much again is sprinkled on.
    if abs(at.x) > aspect + 0.04 || abs(at.y) > 1.04 {
        random = next_random(random);
        at.x = (share_of(random) * 2.0 - 1.0) * aspect;
        random = next_random(random);
        at.y = share_of(random) * 2.0 - 1.0;
    }
    // A grain keeps the glow it had as its time stops, so a paused plate looks like a playing one.
    grain.heat += (speed / max(tick, 0.01) - grain.heat) * (1.0 - pow(0.82, tick * pace));
    grain.position = vec2<f32>(at.x / aspect, at.y);
    grain.random = random;
    grains[id] = grain;
}

// Where a grain lies on the grid that says how thick the sand is.
fn cell_at(position: vec2<f32>) -> vec2<f32> {
    let offset = position * metal.plate.xy;
    let turned = metal.contacts.z * offset + metal.contacts.w * vec2<f32>(-offset.y, offset.x);
    return (turned * 0.70710678 + 1.0) * (0.5 * metal.contacts.x) - 0.5;
}

@compute @workgroup_size(64)
fn sand_count(@builtin(global_invocation_id) thread: vec3<u32>) {
    let id = thread.x;
    if id >= u32(metal.state.x) {
        return;
    }
    let place = cell_at(grains[id].position);
    let side = u32(metal.contacts.x);
    let cell = u32(place.x) + side * u32(place.y);
    let part = fract(place);
    let amount = vec4<u32>(round(256.0 * vec4<f32>(1.0 - part.x, part.x, 1.0 - part.x, part.x)
                                       * vec4<f32>(1.0 - part.y, 1.0 - part.y, part.y, part.y)));
    atomicAdd(&counting[cell], amount.x);
    atomicAdd(&counting[cell + 1u], amount.y);
    atomicAdd(&counting[cell + side], amount.z);
    atomicAdd(&counting[cell + side + 1u], amount.w);
}

// Which way a grain is pushed by the sand it lies in, and by the frame that holds the plate.
fn pressure_at(position: vec2<f32>) -> vec2<f32> {
    let place = cell_at(position);
    let side = u32(metal.contacts.x);
    let cell = u32(place.x) + side * u32(place.y);
    let part = fract(place);
    var push = vec2<f32>(0.0);
    var packed = 0.0;
    for (var corner = 0u; corner < 4u; corner++) {
        let right = corner & 1u;
        let up = corner >> 1u;
        let index = cell + up * side + right;
        let portion = select(1.0 - part.x, part.x, right == 1u) * select(1.0 - part.y, part.y, up == 1u);
        packed += portion * f32(counted[index]);
        push += portion * (vec2<f32>(f32(counted[index - 1u]), f32(counted[index - side]))
                         - vec2<f32>(f32(counted[index + 1u]), f32(counted[index + side])));
    }
    push = metal.contacts.y * (metal.contacts.z * push + metal.contacts.w * vec2<f32>(push.y, -push.x));
    let crowd = smoothstep(3.0, 8.0, packed * metal.contacts.y);
    let wall = sign(position) * smoothstep(vec2<f32>(0.94), vec2<f32>(1.0), abs(position));
    return crowd * push / (length(push) + 2.0) - 1.25 * wall;
}

@compute @workgroup_size(64)
fn sand_fly(@builtin(global_invocation_id) thread: vec3<u32>) {
    let id = thread.x;
    if id >= u32(metal.state.x) {
        return;
    }
    var grain = grains[id];
    var flight = vec4<f32>(0.0);
    if id < u32(metal.state.w) {
        flight = flights[id];
    }
    let location = (grain.position * metal.plate.xy + 1.0) * (0.5 * PI);
    let gravity = metal.plate.w;
    let gain = metal.state.z;
    // The plate under the grain: how hard it is thrown and how fast it goes, over all
    // the tones, and which way that falls.
    var acceleration2 = 0.0;
    var velocity2 = 0.0;
    var slope = vec2<f32>(0.0);
    var arrows: array<vec2<f32>, 6>;
    for (var tone = 0u; tone < 6u; tone++) {
        let drive = metal.waves[tone].drive;
        if drive.w == 0.0 {
            continue;
        }
        var swing = vec2<f32>(0.0);
        var across = vec2<f32>(0.0);
        var along = vec2<f32>(0.0);
        for (var i = 0u; i < 3u; i++) {
            let mode = metal.waves[tone].modes[i];
            let angles = location.xyxy * mode.shape.xyyx;
            let s = sin(angles);
            let c = cos(angles);
            let reach = mode.shape.zw;
            swing += mode.response.xy * dot(s.xz * s.yw, reach);
            across += mode.response.xy * dot(c.xz * s.yw * mode.shape.xy, reach);
            along += mode.response.xy * dot(s.xz * c.yw * mode.shape.yx, reach);
        }
        let arrow = (swing * drive.x + vec2<f32>(-swing.y, swing.x) * drive.y) * gain;
        arrows[tone] = arrow;
        let power = dot(arrow, arrow);
        acceleration2 += power;
        velocity2 += power * drive.z * drive.z;
        slope += vec2<f32>(dot(across, swing), dot(along, swing)) * (dot(drive.xy, drive.xy) * gain * gain * drive.z * drive.z);
        // Two tones close together beat: the plate swells and stills as they meet and part.
        for (var other = 0u; other < tone; other++) {
            let before = metal.waves[other].drive;
            let close = 1.0 - abs(drive.w - before.w) / 30.0;
            if before.w == 0.0 || close <= 0.0 {
                continue;
            }
            let beat = 2.0 * close * dot(arrow, arrows[other]);
            acceleration2 += beat;
            velocity2 += beat * drive.z * before.z;
        }
    }
    // Sand leaves the plate only where it is thrown harder than it falls.
    let lift = saturate(1.0 - gravity * gravity / max(acceleration2, 0.001));
    let launch = min(0.24, sqrt(max(0.0, velocity2 * lift)));
    var drift = -slope * (PI / metal.plate.z);
    drift *= 0.45 / (length(drift) + gravity * 0.12);
    var travelled = vec2<f32>(0.0);
    var remaining = metal.state.y;
    var random = grain.random;
    // Its hops within the step, one after another: up, over, and off the plate again.
    for (var hop = 0u; hop < 8u; hop++) {
        if remaining <= 0.0 {
            break;
        }
        if flight.z <= 0.0 && flight.w <= 0.0 {
            if launch == 0.0 {
                flight = vec4<f32>(0.0);
                break;
            }
            random = next_random(random);
            let angle = 2.0 * PI * share_of(random);
            random = next_random(random);
            let rebound = max(launch, -flight.w * 0.35);
            let rise = rebound * (0.65 + 0.35 * share_of(random));
            flight = vec4<f32>(0.38 * flight.xy + rise * (drift + 0.52 * vec2<f32>(cos(angle), sin(angle))), flight.z, rise);
        }
        let impact = sqrt(flight.w * flight.w + 2.0 * gravity * flight.z);
        let landing = (flight.w + impact) / gravity;
        let duration = min(landing, remaining);
        travelled += flight.xy * duration;
        if duration >= landing {
            flight = vec4<f32>(flight.xy, 0.0, -impact);
        } else {
            let height = max(0.0, flight.z + duration * (flight.w - 0.5 * gravity * duration));
            flight = vec4<f32>(flight.xy, height, flight.w - gravity * duration);
        }
        remaining -= duration;
    }
    // Only what is on the plate, or nearly, is pushed by the sand around it.
    let contact = saturate(1.0 - flight.z / 0.0005) * saturate(launch * 40.0);
    travelled += pressure_at(grain.position) * (0.48 * metal.plate.z / metal.contacts.x) * min(1.0, metal.state.y * 60.0) * contact;
    let position = grain.position + travelled * (2.0 / (metal.plate.z * metal.plate.xy));
    // The frame turns a grain back.
    let sideways = select(flight.xy, -0.5 * flight.xy, abs(position) > vec2<f32>(1.0));
    grain.position = sign(position) * min(abs(position), max(vec2<f32>(0.0), 2.0 - abs(position)));
    grain.random = random;
    grain.heat += (min(0.009, length(sideways) * 0.06) - grain.heat) * (1.0 - exp(-metal.state.y * 15.0));
    flights[id] = vec4<f32>(sideways, flight.zw);
    grains[id] = grain;
}

struct Splat {
    @builtin(position) position: vec4<f32>,
    @location(0) point: vec2<f32>,
    @location(1) tint: vec3<f32>,
}

@vertex
fn grain_vertex(@builtin(vertex_index) corner: u32, @builtin(instance_index) id: u32,
                @location(0) position: vec2<f32>, @location(1) warmth: f32) -> Splat {
    let point = vec2<f32>(f32(corner & 1u), f32(corner >> 1u)) * 2.0 - 1.0;
    let kind = nature(id);
    let light = lightness(kind);
    // A grain in motion turns pale and bright, and settles back into its colour.
    let heat = saturate(warmth * 55.0);
    let radius = length(vec2<f32>(position.x * look.frame.w, position.y));
    var sand = look.colors[3].rgb;
    if kind < 0.4 {
        sand = look.colors[0].rgb;
    } else if kind < 0.75 {
        sand = look.colors[1].rgb;
    }
    sand = mix(sand, mix(look.colors[0].rgb, look.colors[1].rgb, smoothstep(0.2, 1.6, radius)), 0.5);
    // Heavy grains hold the main lines in the lead's colour; the cover's other shades
    // come through in the lighter, more mobile sand.
    let fine = saturate((light - 0.68) * 1.5);
    sand = mix(sand, look.colors[0].rgb, look.light.z * (1.0 - fine) * 0.65);
    sand = mix(sand, look.colors[3].rgb, look.light.w * fine * 0.75);
    // A hat lights mostly fine grains, a different handful each frame.
    let glint = select(0.0, 1.0, fract(kind * 91.7 + look.frame.z * 0.618) <= look.grain.w * 0.04 * light && look.grain.w > 0.0);
    let color = mix(sand, look.colors[2].rgb, max(heat * 0.85, glint));
    let bright = (0.4 + 0.6 * look.grain.z) * (0.5 + 0.5 * fract(kind * 7.3)) + heat * 1.2 + glint * 3.0;
    let size = max(1.0, look.grain.x * (1.3 - 0.4 * light + 0.3 * fract(kind * 3.1) + heat * 0.7 + glint * 1.6));
    return Splat(vec4<f32>(position + point * size / look.frame.xy, 0.0, 1.0), point, color * (0.6 * bright * look.grain.y));
}

@fragment
fn grain_fragment(in: Splat) -> @location(0) vec4<f32> {
    return vec4<f32>(in.tint * (1.0 - smoothstep(0.3, 1.0, length(in.point))), 1.0);
}

// Over the light of the frames before: what is taken from it is its alpha, and nothing is added.
@fragment
fn fade_fragment(in: Vertex) -> @location(0) vec4<f32> {
    return vec4<f32>(0.0, 0.0, 0.0, look.grain.y);
}

// Half the size of what it reads: a tap between four pixels is their mean.
@fragment
fn halve_fragment(in: Vertex) -> @location(0) vec4<f32> {
    return textureSampleLevel(gathered, smoothly, vec2<f32>(in.uv.x, 1.0 - in.uv.y), 0.0);
}

@fragment
fn sand_fragment(in: Vertex) -> @location(0) vec4<f32> {
    let uv = vec2<f32>(in.uv.x, 1.0 - in.uv.y);
    let pixel = 1.0 / look.frame.xy;
    let glow = look.light.x;
    let blur = look.light.y;
    let soften = saturate(blur - 1.0);
    let crisp = saturate(1.0 - blur);
    // Blur melts the grains into their lines, by reading them from between the picture and
    // its smaller copies: every grain apart at none, half of each spread over its neighbours
    // as designed, and at the soft end a line of light with no grain left in it.
    let sand = textureSampleLevel(gathered, smoothly, uv, 0.5 * min(blur, 1.0) + 1.5 * soften).rgb;
    // The glow: the same light from smaller copies, four taps to each so a copy's own
    // pixels don't show as squares.
    var near = vec3<f32>(0.0);
    var wide = vec3<f32>(0.0);
    for (var i = 0u; i < 4u; i++) {
        let corner = vec2<f32>(f32(i & 1u), f32(i >> 1u)) * 2.0 - 1.0;
        near += textureSampleLevel(gathered, smoothly, uv + corner * pixel * 2.0, 2.0).rgb;
        wide += textureSampleLevel(gathered, smoothly, uv + corner * pixel * 6.0, 3.6).rgb;
    }
    // The haze has a ceiling of its own: where sand is flung about the whole plate it would
    // add up to a flat fog, and the song's title would stand on that.
    var haze = near * 0.25 * glow * (0.3 + 0.3 * soften) * (1.0 - 0.7 * crisp)
             + wide * 0.25 * glow * (0.45 + 0.35 * soften) * (1.0 - 0.5 * crisp);
    haze *= 0.12 / (0.12 + dot(haze, vec3<f32>(0.2126, 0.7152, 0.0722)));
    let light = sand * (0.55 + 0.45 * min(glow, 1.0)) * (1.0 - 0.45 * soften) + haze;
    // The plate: dark metal with a little of the cover's colour, darker toward the corners.
    let place = vec2<f32>((in.uv.x - 0.5) * look.frame.w, in.uv.y - 0.5) * 2.0;
    let plate = (look.colors[0].rgb + look.colors[1].rgb) * (0.022 * (1.0 - 0.32 * saturate(dot(place, place) * 0.3)));
    return vec4<f32>(limit_luma(plate + light, 0.32, 0.56) + dither(in.position.xy), 1.0);
}
