// Port of `ReactiveShader.highway`, in its order and with its numbers;
// shaders/pane.wgsl goes before it. A highway across the back of a rainy
// night, seen through the same wet pane as Rain. As a camera does it: the
// street is drawn sharp, in light that goes far above white (a head lamp is
// hundreds of times a wall); that picture is put out of focus, so each lamp
// spreads into a disc and the bright ones bloom; and the pane goes over it,
// where the mist shows the soft picture and each drop the sharp one, upside down.
//
// Four passes, as on the Mac, with each blur's source halved in between
// (`halve_fragment` does what Metal's `generateMipmaps` does):
//   highway_fragment -> sharp, halved twice
//   defocus_fragment -> soft (32 taps of sharp), halved twice
//   defocus_fragment -> bloom (64 taps of soft's quarter-size copy)
//   highway_pane_fragment -> the window, from all three
//
// Traffic thickens and speeds up with the song, tail lamps flare on the
// kick, the road's lamps follow the voice and the masts' beacons keep the
// beat. The road's lamps and the sky take half their colour from the cover
// and the hoarding all of it; head lamps stay white and tail lamps red,
// or it would not read as a road.
//
// colors: head lamps, tail lamps, the road's lamps, indicators, the hoarding's two (all linear light).
// motion: clock, the lamps' level, brake (the kick), beacon. size: width, height, glow, spare.
// cars: x (aspect-scaled), lane (0 nearest), kind (0 saloon, 1 estate, 2 van, 3 lorry), seed.
struct HighwayUniforms {
    colors: array<vec4<f32>, 6>,
    motion: vec4<f32>,
    size: vec4<f32>,
    cars: array<vec4<f32>, 10>,
}

// spread: the disc's radius (as a share of the height), aspect, how many taps (64 at most), which size of the picture to read.
// shape: 1 for a spread that fades out toward its rim, 0 for a lens's even disc; spares.
struct DefocusUniforms {
    spread: vec4<f32>,
    shape: vec4<f32>,
}

@group(0) @binding(0) var<uniform> street: HighwayUniforms;
@group(0) @binding(1) var<uniform> defocus: DefocusUniforms;
@group(0) @binding(2) var picture: texture_2d<f32>;
// Linear within a picture and between its sizes, clamped at the edges.
@group(0) @binding(3) var hw_sampler: sampler;
@group(0) @binding(4) var<uniform> pane: RainPaneUniforms;
@group(0) @binding(5) var sharp: texture_2d<f32>;
@group(0) @binding(6) var soft: texture_2d<f32>;
@group(0) @binding(7) var bloom: texture_2d<f32>;

// The pictures are drawn with y up and read back with y down.
fn hw_tex(uv: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(uv.x, 1.0 - uv.y);
}

fn hw_g(x: f32) -> f32 {
    return exp(-x * x);
}

fn hw_box(p: vec2<f32>, b: vec2<f32>, r: f32) -> f32 {
    let d = abs(p) - b + r;
    return length(max(d, vec2<f32>(0.0))) + min(max(d.x, d.y), 0.0) - r;
}

fn hw_smin(a: f32, b: f32, k: f32) -> f32 {
    let h = saturate(0.5 + 0.5 * (b - a) / k);
    return mix(b, a, h) - k * h * (1.0 - h);
}

// A lamp: its filament, and the faint halo a wet night puts round it.
fn hw_lamp(p: vec2<f32>, at: vec2<f32>, r: f32, c: vec3<f32>, power: f32) -> vec3<f32> {
    let d = p - at;
    let d2 = dot(d, d) / (r * r);
    return c * power * (exp(-d2) + 0.012 / (1.0 + d2 * 0.08));
}

// Rain in the air, which shows only where a light is behind it.
fn hw_rain(p: vec2<f32>, t: f32) -> f32 {
    // 130 to the picture's height: at 300 the streaks were finer than its pixels, and came out as a mesh of blocks.
    var n = noise(vec2<f32>(p.x * 130.0 + p.y * 26.0, p.y * 9.0 + t * 8.0));
    n *= n;
    return n * n * 4.0;
}

// A car from the side, over what is behind it. q: x along it (front at +0.5),
// y up from the road, in car lengths. `lit` is the road's lamps' light where it stands.
fn hw_car(behind: vec3<f32>, q: vec2<f32>, kind: f32, seed: f32, lit: f32, brake: f32, p: vec2<f32>, t: f32) -> vec3<f32> {
    var col = behind;
    let tail = street.colors[1].rgb;
    let lampc = street.colors[2].rgb;
    // Halogen or LED: every other car's lamps are the colder kind.
    let head = street.colors[0].rgb * select(vec3<f32>(0.86, 0.93, 1.0), vec3<f32>(1.0, 0.86, 0.66), fract(seed * 7.3) < 0.5);
    let glow = street.size.z;
    let wet = 0.4 + 0.6 * noise(vec2<f32>(p.x * 40.0, p.y * 300.0));
    // A saloon's cab sits in the middle and slopes at both ends; an estate's runs to the back; a van is a box.
    let roof = select(select(0.27, 0.235, kind < 1.5), 0.225, kind < 0.5);
    let mid = select(select(-0.06, -0.12, kind < 1.5), -0.05, kind < 0.5);
    let foot = select(select(0.42, 0.33, kind < 1.5), 0.27, kind < 0.5);
    let slope = select(0.12, 0.6, kind < 1.5);
    let tall = select(0.1, 0.07, kind < 1.5);
    let body = hw_box(q - vec2<f32>(0.0, 0.11), vec2<f32>(0.5, 0.07), 0.05);
    let cab = hw_box(q - vec2<f32>(mid, roof), vec2<f32>(max(0.05, foot - (q.y - 0.17) * slope), tall), 0.05);
    let d = hw_smin(body, cab, 0.05);
    let wr = min(length(q - vec2<f32>(0.31, 0.058)), length(q - vec2<f32>(-0.31, 0.058)));
    if q.y < 0.0 {
        // What the wet road gives back: the lamps as streaks, the car as a darker patch.
        col *= mix(1.0, 0.45, exp(q.y * 9.0) * step(abs(q.x), 0.5));
        col += head * (1.6 * glow * hw_g((q.x - 0.487) / 0.03) * exp(q.y * 4.5) * wet);
        col += tail * (0.5 * glow * brake * hw_g((q.x + 0.49) / 0.03) * exp(q.y * 4.5) * wet);
    }
    if d < 0.0 || wr < 0.058 {
        let paint = select(select(select(select(vec3<f32>(0.04), vec3<f32>(0.7, 0.7, 0.68), seed < 0.85),
                                         vec3<f32>(0.45, 0.05, 0.04), seed < 0.7),
                                  vec3<f32>(0.05, 0.08, 0.22), seed < 0.5),
                           vec3<f32>(0.5, 0.52, 0.55), seed < 0.3);
        var c = paint * (0.03 + 0.5 * lit);
        // The lamps overhead run along the roof and along the crease under the windows.
        c += lampc * lit * (0.45 * smoothstep(-0.035, -0.006, d) * smoothstep(0.12, 0.2, q.y) + 0.3 * hw_g((q.y - 0.168) / 0.006));
        let win = hw_box(q - vec2<f32>(mid, roof + 0.01), vec2<f32>(max(0.03, foot - 0.05 - (q.y - 0.19) * slope), tall - 0.025), 0.025);
        if win < 0.0 && abs(q.x - mid - 0.02) > 0.012 && kind < 1.5 {
            c = vec3<f32>(0.006, 0.008, 0.012) + lampc * lit * 0.1 * smoothstep(0.2, 0.28, q.y);
        }
        if win < 0.0 && kind > 1.5 && q.x > 0.2 {
            c = vec3<f32>(0.006, 0.008, 0.012) + lampc * lit * 0.1 * smoothstep(0.2, 0.3, q.y);
        }
        if wr < 0.072 && q.y < 0.11 {
            c *= 0.25;
        }
        if wr < 0.058 {
            c = vec3<f32>(0.004) + vec3<f32>(0.05) * (0.2 + lit) * (1.0 - smoothstep(0.03, 0.036, wr)) * smoothstep(0.012, 0.017, wr);
        }
        col = c;
    }
    col += hw_lamp(q, vec2<f32>(0.487, 0.135), 0.016, head, 20.0 * glow);
    col += hw_lamp(q, vec2<f32>(-0.49, 0.15), 0.015, tail, 8.0 * glow * brake);
    // Its beam through the rain, and the road ahead of it.
    let f = q.x - 0.5;
    if f > 0.0 {
        let w = 0.035 + f * 0.17;
        col += head * (glow * hw_g((q.y - 0.125 + f * 0.05) / w) * exp(-f * 1.4) * (0.06 / w) * (0.7 + 0.3 * hw_rain(p, t)));
        col += head * (0.5 * glow * hw_g((f - 0.7) / 0.6) * (1.0 - smoothstep(0.0, 0.07, abs(q.y))) * wet);
    } else if q.x < -0.5 {
        // And the spray it throws up behind, lit by whatever is near.
        let spray = hw_g((q.y - 0.06) / 0.08) * exp((q.x + 0.5) * 2.4) * (0.5 + 0.5 * noise(vec2<f32>(p.x * 30.0 - t * 3.0, p.y * 60.0)));
        col += (lampc * lit * 0.05 + tail * 0.06 * brake) * (spray * glow);
    }
    return col;
}

// A lorry: a pale box, a cab, and its marker lamps.
fn hw_lorry(behind: vec3<f32>, q: vec2<f32>, lit: f32, brake: f32, p: vec2<f32>, t: f32) -> vec3<f32> {
    var col = behind;
    let head = street.colors[0].rgb;
    let tail = street.colors[1].rgb;
    let lampc = street.colors[2].rgb;
    let amber = street.colors[3].rgb;
    let glow = street.size.z;
    let trailer = hw_box(q - vec2<f32>(-0.09, 0.2), vec2<f32>(0.4, 0.15), 0.01);
    let cab = hw_box(q - vec2<f32>(0.41, 0.15), vec2<f32>(0.09, 0.11), 0.03);
    let wr = min(min(length(q - vec2<f32>(0.38, 0.03)), length(q - vec2<f32>(-0.3, 0.03))), length(q - vec2<f32>(-0.4, 0.03)));
    let wet = 0.4 + 0.6 * noise(vec2<f32>(p.x * 40.0, p.y * 300.0));
    if q.y < 0.0 {
        col *= mix(1.0, 0.45, exp(q.y * 9.0) * step(abs(q.x), 0.5));
        col += head * (0.9 * glow * hw_g((q.x - 0.497) / 0.02) * exp(q.y * 7.0) * wet);
    }
    if trailer < 0.0 {
        col = vec3<f32>(0.5, 0.5, 0.48) * (0.02 + 0.45 * lit) + lampc * lit * 0.3 * smoothstep(-0.03, -0.005, trailer) * step(0.3, q.y);
    }
    if cab < 0.0 {
        col = vec3<f32>(0.25, 0.04, 0.03) * (0.03 + 0.5 * lit);
    }
    if cab < 0.0 && q.y > 0.17 && q.x > 0.42 {
        col = vec3<f32>(0.006, 0.008, 0.012) + lampc * lit * 0.08;
    }
    if wr < 0.03 {
        col = vec3<f32>(0.004);
    }
    col += hw_lamp(q, vec2<f32>(0.497, 0.09), 0.009, head, 20.0 * glow) + hw_lamp(q, vec2<f32>(-0.49, 0.09), 0.008, tail, 8.0 * glow * brake);
    // The four marker lamps along its side, where Metal's has a loop.
    col += hw_lamp(q, vec2<f32>(-0.42f + 0.0f * 0.22f, 0.058), 0.004, amber, 9.0 * glow);
    col += hw_lamp(q, vec2<f32>(-0.42f + 1.0f * 0.22f, 0.058), 0.004, amber, 9.0 * glow);
    col += hw_lamp(q, vec2<f32>(-0.42f + 2.0f * 0.22f, 0.058), 0.004, amber, 9.0 * glow);
    col += hw_lamp(q, vec2<f32>(-0.42f + 3.0f * 0.22f, 0.058), 0.004, amber, 9.0 * glow);
    let f = q.x - 0.5;
    if f > 0.0 {
        let w = 0.02 + f * 0.17;
        col += head * (glow * hw_g((q.y - 0.08 + f * 0.03) / w) * exp(-f * 3.0) * (0.025 / w) * (0.7 + 0.3 * hw_rain(p, t)));
    } else if q.x < -0.5 {
        let spray = hw_g((q.y - 0.08) / 0.1) * exp((q.x + 0.5) * 4.0) * (0.5 + 0.5 * noise(vec2<f32>(p.x * 30.0 - t * 3.0, p.y * 60.0)));
        col += (lampc * lit * 0.07 + tail * 0.06 * brake) * (spray * glow);
    }
    return col;
}

// A mast over what is behind it, with the red lamps that keep the beat. `m` is which of the three.
fn hw_mast(behind: vec3<f32>, p: vec2<f32>, m: f32, top: f32, aspect: f32, hz: f32, glow: f32, beacon: f32) -> vec3<f32> {
    var col = behind;
    let tail = street.colors[1].rgb;
    let mx = aspect * (0.16 + 0.3 * m) + 0.03 * m;
    if abs(p.x - mx) < 0.0009 && p.y > hz && p.y < top {
        col = vec3<f32>(0.004);
    }
    col += hw_lamp(p, vec2<f32>(mx, top), 0.0024, tail, 7.0 * glow * beacon) + hw_lamp(p, vec2<f32>(mx, 0.5 * (top + hz) + 0.02), 0.0016, tail, 1.5 * glow);
    return col;
}

@fragment
fn highway_fragment(in: Vertex) -> @location(0) vec4<f32> {
    let aspect = street.size.x / max(street.size.y, 1.0);
    let p = vec2<f32>(in.uv.x * aspect, in.uv.y);
    let t = street.motion.x;
    let level = street.motion.y;
    let brake = street.motion.z;
    let beacon = street.motion.w;
    let glow = street.size.z;
    let head = street.colors[0].rgb;
    let lampc = street.colors[2].rgb;
    // The horizon, the road's near and far edge, its middle, and the lamps' spacing.
    let hz = 0.56;
    let near = 0.392;
    let far = 0.505;
    let median = 0.452;
    let gap = 0.52;
    let over = max(p.y - hz, 0.0);
    // The sky, the town's glow on it, and low cloud that takes the glow.
    // All of it faint: the gamma at the end lifts 0.02 of light to a quarter of the way to white,
    // and what the sky takes of the frame's light the lamps can't have.
    var col = vec3<f32>(0.0015, 0.002, 0.004) + lampc * (0.006 * glow * exp(-over * 7.0));
    col += lampc * (0.007 * glow * fbm3(vec2<f32>(p.x * 1.4 + t * 0.012, p.y * 5.0)) * exp(-over * 3.5));
    // The town beyond the road, some of its windows lit.
    let bx = floor(p.x * 24.0);
    let roofline = hz + 0.01 + 0.055 * hash21(vec2<f32>(bx, 3.1)) * hash21(vec2<f32>(bx, 0.7));
    if p.y < roofline {
        col = vec3<f32>(0.003, 0.004, 0.006);
        let w = vec2<f32>(p.x * 170.0, p.y * 230.0);
        let wi = floor(w);
        let wf = w - wi - 0.5;
        col += mix(lampc, head, hash21(wi.yx + 5.0)) * (0.5 * glow * step(0.88, hash21(wi + bx)) * step(abs(wf.x), 0.28) * step(abs(wf.y), 0.3));
    }
    // A hoarding over the roofs, in the cover's own colours.
    // It stands between two of the road's lamps, 0.39 along: under one, it was a box in the lamp's glare.
    let hd = p - vec2<f32>(0.39, 0.66);
    if (abs(hd.x - 0.05) < 0.0015 || abs(hd.x + 0.05) < 0.0015) && p.y > hz && hd.y < 0.0 {
        col = vec3<f32>(0.004);
    }
    let board = hw_box(hd, vec2<f32>(0.085, 0.036), 0.003);
    if board < 0.0 {
        // A poster in two broad bands of the cover's colours, inside a pale frame, lit by its own lamps from below.
        var face = select(street.colors[5].rgb, street.colors[4].rgb, hd.x + hd.y * 0.9 < -0.012);
        face = select(face, head * 0.5, board > -0.0045);
        col = face * (glow * (1.5 + 1.3 * (1.0 - smoothstep(-0.036, 0.036, hd.y))));
    }
    col += hw_lamp(p, vec2<f32>(0.39f - 0.05f, 0.617), 0.0022, head, 4.0 * glow) + hw_lamp(p, vec2<f32>(0.39f + 0.05f, 0.617), 0.0022, head, 4.0 * glow);
    // Masts, with the red lamps that keep the beat: three, where Metal's has a loop.
    col = hw_mast(col, p, 0.0, 0.7, aspect, hz, glow, beacon);
    col = hw_mast(col, p, 1.0, 0.7f + 0.035f, aspect, hz, glow, beacon);
    col = hw_mast(col, p, 2.0, 0.7, aspect, hz, glow, beacon);
    if p.y < hz {
        col = vec3<f32>(0.0025, 0.003, 0.004);
    }
    let xn = floor((p.x - 0.13) / gap + 0.5) * gap + 0.13;
    let lit = hw_g((p.x - xn) / 0.17) * level;
    if p.y < far && p.y > near {
        let wet = 0.55 + 0.45 * noise(vec2<f32>(p.x * 50.0, p.y * 400.0));
        col = vec3<f32>(0.003, 0.0035, 0.0045) + lampc * (0.03 * lit * wet);
        let lanes = min(abs(p.y - 0.4275), abs(p.y - 0.4775));
        let edges = min(abs(p.y - 0.3975), abs(p.y - 0.501));
        col += vec3<f32>(0.05, 0.05, 0.045) * ((0.2 + lit) * (1.0 - smoothstep(0.0004, 0.0012, lanes)) * step(fract(p.x * 7.0), 0.4));
        col += vec3<f32>(0.04) * ((0.2 + lit) * (1.0 - smoothstep(0.0004, 0.0012, edges)));
        if abs(p.y - median) < 0.004 {
            col = vec3<f32>(0.012) + lampc * 0.05 * lit;
        }
    }
    if p.y <= near {
        col = vec3<f32>(0.003, 0.0035, 0.004);
        if p.y > 0.386 {
            col = vec3<f32>(0.012) + lampc * 0.04 * lit;
        }
        if p.y < 0.3 {
            // Our side of it: wet ground with the road's lamps in it, brightest where it has pooled.
            col = vec3<f32>(0.004, 0.005, 0.007);
            let pooled = 0.35 + 0.65 * smoothstep(0.35, 0.65, noise(vec2<f32>(p.x * 3.0, p.y * 14.0)));
            let streak = hw_g((p.x - xn - 0.014) / 0.02) * (1.0 - smoothstep(0.02, 0.3, p.y)) * (0.35 + 0.65 * noise(vec2<f32>(p.x * 28.0, p.y * 240.0)));
            col += lampc * (0.7 * glow * streak * pooled * level);
        }
    }
    if abs(p.x - xn) < 0.0014 && p.y > median && p.y < 0.625 {
        col = vec3<f32>(0.008) + lampc * 0.03;
    }
    let lamp = vec2<f32>(xn + 0.014, 0.622);
    if abs(p.y - 0.625) < 0.0012 && p.x > xn && p.x < lamp.x {
        col = vec3<f32>(0.01);
    }
    let below = lamp.y - p.y;
    if below > 0.0 && below < 0.24 {
        // The rain is what shows the lamp's light on its way down.
        let w = 0.01 + below * 0.34;
        // By the root of the glow setting: at 200% the cone filled to the text limit and swallowed the lamp at its head.
        // And nearly smooth: from this far off a lamp's rain is a glow, not streaks, which came out as blocks.
        col += lampc * (sqrt(glow) * hw_g((p.x - lamp.x) / w) * exp(-below * 8.0) * (0.008 / w) * (0.88 + 0.12 * hw_rain(p, t)) * level);
    }
    // A real loop, far lanes first: a car is 150 lines, and ten copies of it
    // would be a long compile on Direct3D. Its bound is a constant.
    for (var i = 0; i < 10; i++) {
        let c = street.cars[i];
        let foot = select(select(select(0.482, 0.462, c.y < 2.5), 0.428, c.y < 1.5), 0.404, c.y < 0.5);
        let scale = select(select(select(0.74, 0.8, c.y < 2.5), 0.92, c.y < 1.5), 1.0, c.y < 0.5);
        let dir = select(-1.0, 1.0, c.y < 1.5);
        let len = select(select(0.105, 0.115, c.z > 1.5), 0.2, c.z > 2.5) * scale;
        var q = (p - vec2<f32>(c.x, foot)) / len;
        q.x *= dir;
        if abs(q.x) > 2.8 || q.y > 0.9 || q.y < -0.7 {
            continue;
        }
        let lit_there = hw_g((c.x - (floor((c.x - 0.13) / gap + 0.5) * gap + 0.13)) / 0.17) * level;
        if c.z > 2.5 {
            col = hw_lorry(col, q, lit_there, brake, p, t);
        } else {
            col = hw_car(col, q, c.z, c.w, lit_there, brake, p, t);
        }
    }
    // The lantern itself: a bright head, and the ball of lit rain round it that says "lamp" from a distance.
    col += hw_lamp(p, lamp, 0.006, lampc, 18.0 * glow * level);
    let ball = (p - lamp) / 0.03;
    col += lampc * (0.4 * sqrt(glow) * level * exp(-dot(ball, ball)));
    return vec4<f32>(col, 1.0);
}

// Out of focus as a lens puts it: every point of the picture spread over a disc.
@fragment
fn defocus_fragment(in: Vertex) -> @location(0) vec4<f32> {
    let uv = hw_tex(in.uv);
    var sum = vec3<f32>(0.0);
    let taps = defocus.spread.z;
    var total = 0.0;
    // The taps are never turned per pixel to hide their gaps: that drew a mesh round every lamp.
    for (var i = 0; i < 64; i++) {
        let fi = f32(i) + 0.5;
        if fi > taps {
            break;
        }
        let a = fi * 2.39996;
        let r = sqrt(fi / taps) * defocus.spread.x;
        // The glow wet glass spreads has no rim. As an even disc it drew a ring round each lamp.
        let weight = mix(1.0, 1.0 - smoothstep(0.55, 1.0, fi / taps), defocus.shape.x);
        total += weight;
        // From the picture at half its size where it has one (`spread.w`), so each tap takes in
        // the ground between it and the next: read at full size, a tap is a point, and a lamp
        // or a streak of rain between two taps was simply missed.
        sum += textureSampleLevel(picture, hw_sampler, uv + vec2<f32>(cos(a) * r / defocus.spread.y, sin(a) * r), defocus.spread.w).rgb * weight;
    }
    return vec4<f32>(sum / total, 1.0);
}

// The next smaller size of a picture, as Metal's `generateMipmaps` makes it on
// an Apple GPU: one filtered tap at each new pixel's centre (measured there:
// 7 pixels to 3 gave weights 1/3 and 2/3 on the first two, then the fourth
// alone). `picture` is bound with only the size being halved.
@fragment
fn halve_fragment(in: Vertex) -> @location(0) vec4<f32> {
    return textureSampleLevel(picture, hw_sampler, hw_tex(in.uv), 0.0);
}

// How much a light weighs where it meets a darker one, so that half of each looks like half of each
// once the film's curve has been over them: that is at its middle by 0.07.
fn dulled(c: vec3<f32>) -> f32 {
    return 1.0 / (1.0 + 14.0 * max(c.r, max(c.g, c.b)));
}

fn film(y: f32) -> f32 {
    return pow(saturate((y * (2.51 * y + 0.03)) / (y * (2.43 * y + 0.59) + 0.14)), 1.0f / 2.2f);
}

fn highway_pane(in: Vertex) -> vec4<f32> {
    let aspect = pane.size.x / max(pane.size.y, 1.0);
    let st = hw_tex(in.uv);
    let uv = vec2<f32>(in.uv.x * aspect, in.uv.y + pane.motion.w);
    // The drops are Rain's and no finer: a third layer of droplets a pixel or two across
    // stood one to a cell and read as a grid of dots over everything lit.
    let wet = pane_drops(uv, pane.size.y, pane.motion, pane.kicks[0], pane.kicks[1], pane.kicks[2]);
    let off = wet.xy;
    let clear = wet.z;
    // The blur setting, as in Rain, is the mist: at 0 the pane is all but clear.
    let mistiness = pane.light.z;
    let drops = select(mix(1.0, 0.4, mistiness - 1.0), mix(1.25, 1.0, mistiness), mistiness < 1.0);
    // Nothing bends the street but the drops. Every read names its size of the
    // picture: the soft ones are smaller than the window, so Metal's own choice
    // is their full size too, and Direct3D can't take a gradient inside a branch.
    var mist = textureSampleLevel(soft, hw_sampler, st, 0.0).rgb * 0.85 + textureSampleLevel(bloom, hw_sampler, st, 0.0).rgb * (0.06 + 0.16 * mistiness);
    // Light runs up and down wet glass: three steps each way, where Metal's has a loop.
    var streak = textureSampleLevel(bloom, hw_sampler, st + vec2<f32>(0.0, 1.0f * 0.04f), 0.0).rgb + textureSampleLevel(bloom, hw_sampler, st - vec2<f32>(0.0, 1.0f * 0.04f), 0.0).rgb;
    streak += textureSampleLevel(bloom, hw_sampler, st + vec2<f32>(0.0, 2.0f * 0.04f), 0.0).rgb + textureSampleLevel(bloom, hw_sampler, st - vec2<f32>(0.0, 2.0f * 0.04f), 0.0).rgb;
    streak += textureSampleLevel(bloom, hw_sampler, st + vec2<f32>(0.0, 3.0f * 0.04f), 0.0).rgb + textureSampleLevel(bloom, hw_sampler, st - vec2<f32>(0.0, 3.0f * 0.04f), 0.0).rgb;
    mist += streak * 0.033;
    // A drop is a small lens: the street sharp, upside down and wide, its colours a little apart.
    let r = vec2<f32>(off.x / aspect, -off.y) * (0.2 * drops);
    let around = textureSampleLevel(bloom, hw_sampler, st, 0.0).rgb;
    var col = mist;
    let shows = smoothstep(0.15, 0.95, clear) * min(1.0, drops);
    if shows > 0.0 {
        // How much of the street one pixel of the drop takes in, in the street's own pixels: a drop packs a
        // fifth of it into itself, and a small one had a lamp in one pixel and none in the next. So each pixel
        // looks at four places inside what it takes in, the colours a little further apart from one to the
        // next, and at a smaller picture of the street the more that is.
        let size = vec2<f32>(textureDimensions(sharp));
        let span = 0.2 * drops * wet.w * size.y / pane.size.y;
        let level = max(1.0, log2(max(span, 1.0)) - 0.5);
        let step = 1.5 * span / size;
        let a = textureSampleLevel(sharp, hw_sampler, st - r * 0.96 + vec2<f32>(-0.125, -0.375) * step, level).rgb;
        let b = textureSampleLevel(sharp, hw_sampler, st - r * 0.987 + vec2<f32>(0.125, 0.375) * step, level).rgb;
        let c = textureSampleLevel(sharp, hw_sampler, st - r * 1.013 + vec2<f32>(0.375, -0.125) * step, level).rgb;
        let d = textureSampleLevel(sharp, hw_sampler, st - r * 1.04 + vec2<f32>(-0.375, 0.125) * step, level).rgb;
        // A lamp is a thousand times the wall behind it, and the plain mean of the two is still a lamp:
        // each edge of one was a stair of whole pixels. Weighed by what the eye makes of them it is an edge.
        let e = vec4<f32>(dulled(a), dulled(b), dulled(c), dulled(d));
        let red = e * vec4<f32>(1.5, 1.0, 0.5, 0.0);
        let green = e * vec4<f32>(0.5, 1.0, 1.0, 0.5);
        let blue = e * vec4<f32>(0.0, 0.5, 1.0, 1.5);
        let one = vec4<f32>(1.0);
        var lens = vec3<f32>(dot(vec4<f32>(a.r, b.r, c.r, d.r), red) / dot(red, one),
                             dot(vec4<f32>(a.g, b.g, c.g, d.g), green) / dot(green, one),
                             dot(vec4<f32>(a.b, b.b, c.b, d.b), blue) / dot(blue, one));
        // The street sharp ends at a quarter of its size. Beyond that it is the soft one, and then its glow.
        lens = mix(lens, textureSampleLevel(soft, hw_sampler, st - r, level).rgb, saturate((level - 1.4) * 1.25));
        lens = mix(lens, textureSampleLevel(bloom, hw_sampler, st - r, 0.0).rgb, saturate(level - 2.4));
        lens = lens * 1.15 + around * 0.12;
        let of_lens = shows * dulled(lens);
        let of_mist = (1.0 - shows) * dulled(mist);
        col = (lens * of_lens + mist * of_mist) / (of_lens + of_mist);
    }
    col *= 1.0 - 0.35 * drops * smoothstep(0.6, 1.0, saturate(length(off))) * clear;
    let glint = pow(saturate(dot(off, vec2<f32>(0.5, 0.86))), 5.0) * clear * drops;
    col += glint * (vec3<f32>(0.03) + around * 1.6) * (1.0 + 1.5 * pane.light.x);
    // Lightning, as in Rain, and held lower: here small lamps may pass the text limit, a lit sky may not.
    col += pane.light.y * (glint * 1.5 + vec3<f32>(0.1, 0.115, 0.15) * smoothstep(-0.2, 1.1, in.uv.y) * (0.25 + 0.75 * (1.0 - clear)));
    // A film's shoulder and the text limit, both taken on the brightness alone, and the colour
    // fitted to what is left: a lamp keeps its colour as it rolls off. Taken channel by channel
    // a sodium lamp went white, and limited afterwards it went grey in an orange halo.
    let luma = vec3<f32>(0.2126, 0.7152, 0.0722);
    col *= 2.6;
    let y = max(dot(col, luma), 0.0001);
    var shown = film(y);
    // A lamp is small, so it may go brighter than text allows a whole frame to, as Beams' cores do.
    // How much light there is all round says which it is: a lamp stands in the dark, a lit sky doesn't.
    let wide = film(dot(around, luma) * 2.6);
    // And so does anything much brighter than what is round it, however lit that is: a lamp at
    // the head of its own cone was being held to the cone's level, and the lantern vanished into it.
    let limit = max(mix(0.92, 0.62, smoothstep(0.5, 0.85, wide)), mix(0.62, 0.92, smoothstep(0.04, 0.2, shown - wide)));
    // A long shoulder under the limit, 0.34 of it: with a short one, at a high glow setting
    // everything lit sat at the limit together, and a lamp's ball of light was a flat disc.
    let knee = limit - 0.34;
    if shown > knee {
        shown = knee + 0.34 * (1.0 - exp2((knee - shown) / 0.34 * 1.442695));
    }
    let v = in.uv - 0.5;
    let wanted = pow(shown, 2.2) * (1.0 - dot(v, v) * 0.7);
    col *= wanted / y;
    // Where that asks for more red than there is, the colour pales toward white at the same brightness.
    let most = max(col.r, max(col.g, col.b));
    if most > 1.0 {
        col = wanted + (col - wanted) * ((1.0 - wanted) / (most - wanted));
    }
    let color = pow(saturate(col), vec3<f32>(1.0f / 2.2f));
    // Opaque, as Rain is.
    return vec4<f32>(min(color, vec3<f32>(1.0)) * 0.92 + dither(in.position.xy), 1.0);
}

@fragment
fn highway_pane_fragment(in: Vertex) -> @location(0) vec4<f32> {
    return highway_pane(in);
}
