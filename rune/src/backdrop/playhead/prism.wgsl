// White light that runs from the song's beginning up to a small prism, and what that makes of it: a ray for each
// part of what is heard, the bass red and lowest, the treble violet and highest. The louder a part is, the brighter
// its ray and the further it goes.
//
// What a real one does to the window behind it is left out, for nothing here looks at the window: that shows
// through it a little darker.
//
// own: how large the prism is, from its middle to its side.

const RAYS = 18;
// How round its corners are.
const ROUND = 1.3;
// What 1 in a ray's colour stands for (`RAY` in ear.rs).
const RAY = 2.6;
const COLD = vec3<f32>(0.80, 0.87, 1.0);

// Red at 0, over gold and green, to violet at 1.
fn spectrum(at: f32) -> vec3<f32> {
    let s = clamp(at, 0.0, 1.0) * 5.0;
    var color = mix(vec3<f32>(0.90, 0.10, 0.26), vec3<f32>(1.0, 0.45, 0.20), clamp(s, 0.0, 1.0));
    color = mix(color, vec3<f32>(0.98, 0.84, 0.50), clamp(s - 1.0, 0.0, 1.0));
    color = mix(color, vec3<f32>(0.30, 0.93, 0.74), clamp(s - 2.0, 0.0, 1.0));
    color = mix(color, vec3<f32>(0.20, 0.56, 1.0), clamp(s - 3.0, 0.0, 1.0));
    return mix(color, vec3<f32>(0.56, 0.30, 1.0), clamp(s - 4.0, 0.0, 1.0));
}

// The rays at a place `go` past where they leave the prism.
fn rays(at: Here, go: f32) -> vec3<f32> {
    if go < 0.0 || abs(at.h) > 22.0 {
        return vec3<f32>(0.0);
    }
    let loud = line.sound.x;
    let awake = line.sound.w;
    let spread = 1.0 + 15.0 * (1.0 - exp(-go / 120.0));
    let up = at.h / spread;
    // The haze between them.
    let along = 0.5 + 0.5 * up;
    let edge = up * up / 0.9025;
    let all = mix(0.12, level(along).r * 0.8 + 0.1, awake);
    var light = spectrum(along) * all * 0.55 * exp(-edge * edge) * exp(-go / (46.0 + 60.0 * loud * awake)) * 2.4 / (1.0 + spread * 0.32);
    // Of the rays only those near enough to light this pixel: at the prism that is all of them.
    let wide = 0.30 + go * 0.0011;
    let apart = 2.0 * spread / f32(RAYS);
    let nearest = along * f32(RAYS) - 0.5;
    let reach = 3.0 * wide / apart + 0.5;
    let first = max(i32(ceil(nearest - reach)), 0);
    let last = min(i32(floor(nearest + reach)), RAYS - 1);
    let row = i32(line.song.w) + 1;
    for (var number = first; number <= last; number += 1) {
        let ray = textureLoad(levels, vec2<i32>(number, row), 0);
        let off = (f32(number) - nearest) * apart;
        light += ray.rgb * RAY * bell(off, wide) * (0.36 / wide) * exp(-go / (32.0 + 150.0 * ray.a));
    }
    return light * (1.0 - smoothstep(at.long - 30.0, at.long + 1.0, at.x));
}

// How far a point is from it, seen from its end as it stands on its base. The light goes through a little under
// its middle.
fn prism(at: vec2<f32>, size: f32) -> f32 {
    let slope = 1.7320508;
    var q = vec2<f32>(abs(at.x) - size, at.y + size / slope);
    if q.x + slope * q.y > 0.0 {
        q = vec2<f32>(q.x - slope * q.y, -slope * q.x - q.y) / 2.0;
    }
    q.x -= clamp(q.x, -2.0 * size, 0.0);
    return -length(q) * sign(q.y) - ROUND;
}

@fragment
fn quad_fragment(in: Corner) -> @location(0) vec4<f32> {
    let at = here(in.at);
    let loud = line.sound.x;
    let flow = line.sound.z;
    let awake = line.sound.w;
    let size = line.own.x;
    // From its middle to its faces, at the height of the light.
    let face = size * 0.667 + ROUND * 1.155;
    let ahead = max(at.past, 0.0);
    var paint = over(nothing(), WHITE, 0.24 * thin(at.h) * within(face - at.past) * between(at) * (1.0 - 0.85 * exp(-ahead / 90.0) * awake));

    // The beam, with a little dust in it.
    let ends = max(-at.x, 0.0);
    let side = 1.0 - smoothstep(-7.0, 7.0, at.past + face + 0.577 * (at.h + 2.0));
    var light = vec3<f32>(3.0 * bell(at.h, 0.56) * within(-at.x) * within(at.past + face));
    if side > 0.0 && ends < 12.0 {
        let dust = 0.6 + 1.6 * noise(vec2<f32>(at.x * 0.05 - flow * 0.5, at.h * 0.35)) * noise(vec2<f32>(at.x * 0.017 + flow * 0.2, 4.0));
        let near = 0.55 + 0.45 * exp(-max(-at.past, 0.0) / 160.0);
        let glow = 0.50 * exp(-abs(at.h) / 1.5) * exp(-ends / 1.5)
            + (0.05 + 0.16 * loud * awake) * near * dust * exp(-abs(at.h) / 5.5) * smoothstep(-6.0, 44.0, at.x);
        light += mix(COLD, ink(at.x / at.long), 0.45) * glow * side * clamp(3.0 - abs(at.h) / 12.0, 0.0, 1.0);
    }
    light += rays(at, at.past - face + 0.4);
    paint = lit(paint, light);

    // The prism keeps a little light from what is round it, and throws some.
    if abs(at.past) > 40.0 {
        return shown(paint);
    }
    let place = vec2<f32>(at.past, at.h);
    let off = prism(place, size);
    let cover = within(off);
    let thrown = (0.05 + 0.10 * loud * awake) * exp(-max(off, 0.0) / 5.0) * clamp(3.0 - off / 8.0, 0.0, 1.0);
    paint = lit(paint, vec3<f32>(0.85, 0.9, 1.0) * thrown * (1.0 - cover));
    if off < 1.0 {
        let e = vec2<f32>(0.35, 0.0);
        let lean = vec2<f32>(prism(place + e.xy, size) - prism(place - e.xy, size), prism(place + e.yx, size) - prism(place - e.yx, size)) / 0.7;
        let deep = clamp(-off / (size * 0.58), 0.0, 1.0);
        let thick = 1.0 - deep;
        var glass = Paint(vec3<f32>(0.012), 0.80);
        glass = lit(glass, vec3<f32>(0.80, 0.88, 1.0) * (0.16 * thick * thick * (0.6 - 0.4 * lean.x) + 0.07 * smoothstep(-9.0, 9.0, at.h - at.past)));
        // The light inside: white where it enters, coming apart on its way through.
        let go = clamp((at.past + face) / (2.0 * face), 0.0, 1.0);
        let wide = 0.55 + 1.25 * pow(go, 1.6);
        let split = mix(WHITE, spectrum(0.5 + 0.5 * at.h / (wide * 1.9)) * 1.5, smoothstep(0.30, 0.95, go));
        let haze = mix(WHITE, line.inks[1].rgb, 0.4) * (0.07 + 0.10 * loud * awake) * exp(-abs(at.h) / 4.0);
        glass = lit(glass, split * mix(2.6, 1.5, go) * bell(at.h, wide) + haze);
        // Its faces, edge on: the left one meets the light, the right one takes on the colours it lets out.
        let rim = smoothstep(-1.15, -0.45, off);
        let parted = 0.55 * smoothstep(0.2, 0.7, lean.x) * exp(-at.h * at.h / 40.0);
        let faced = mix(WHITE, spectrum(0.5 + 0.5 * clamp(at.h / 5.0, -1.0, 1.0)) * 1.3, parted);
        let shine = 0.24 + 0.74 * max(dot(lean, vec2<f32>(-0.8, 0.6)), 0.0) + 0.22 * max(-lean.y, 0.0) + 0.60 * exp(-at.h * at.h / 14.0) * abs(lean.x);
        glass = lit(glass, faced * rim * shine * 1.25);
        paint = Paint(mix(paint.color, glass.color, cover), mix(paint.left, glass.left, cover));
    }
    return shown(paint);
}
