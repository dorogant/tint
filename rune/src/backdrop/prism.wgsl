// Prism: a lamp behind slanted glass. Follows the shared prelude.
//
// The glass is a row of slats that lean from the top left to the bottom right, each a rib as
// thick in its middle as it is wide. Such a rib shows what is behind it stretched in its middle
// and squeezed at its seams, so of a round lamp only satin ribbons are left; the glass splits the
// light it bends, which gives the seams their coloured edges. Where the glass doesn't bend, the
// lamp is seen as it is: a ring of light with a second one inside it.
//
// Places are in the window's heights from its middle: across the slats (up to the right) and
// along them (down to the right). What moves is worked out in prism.rs.
//
// colors: the cover's, one to a quarter of the lamp.
// size: the window's width in its heights, a pixel in heights, a slat's width, how soft the light is.
// lamp: across, along, the ring's radius, how much of the ring's light is inside it.
// ring: how far three waves and two bend it out of round, each as a cosine and a sine.
// side: the same three numbers of the second lamp, then how bright it is.
// glass: how strongly it bends, how much of that goes along the slats, how far it splits the
// light, how bright the lamp is.
// turn: where round the lamp the colours begin (cosine, sine), how white its brightest places
// are, how much light the seams catch by themselves.
// glints: light that runs down the seams: how far along it is, how strong. Then how far along a
// slat the lamp comes again, and how soon its light falls off around it.
// slats: for each how far what it shows is moved along it, how bright that is, and where across
// the lamp its middle looks.
struct Prism {
    colors: array<vec4<f32>, 4>,
    size: vec4<f32>,
    lamp: vec4<f32>,
    ring: vec4<f32>,
    side: vec4<f32>,
    glass: vec4<f32>,
    turn: vec4<f32>,
    glints: vec4<f32>,
    slats: array<vec4<f32>, 16>,
}

@group(0) @binding(0) var<uniform> u: Prism;

const E: f32 = 1.44269504;

// The light of a ring round (0, 0), for red, green and blue by themselves: a sharp outer edge,
// a long fall inwards, and a smaller ring that lies off its middle.
fn lamp(across: vec3<f32>, along: vec3<f32>, radius: f32, hollow: f32, soft: f32) -> vec3<f32> {
    let far = sqrt(across * across + along * along) + 1e-4;
    let c = across / far;
    let s = along / far;
    let three = c * (4.0 * c * c - 3.0) * u.ring.x + s * (3.0 - 4.0 * s * s) * u.ring.y;
    let two = (c * c - s * s) * u.ring.z + 2.0 * s * c * u.ring.w;
    let past = far - radius * (1.0 + three + two);
    let fall = select(vec3<f32>(3.1), vec3<f32>(1.0), past > vec3<f32>(0.0)) * soft;
    let edge = past / fall;
    let rim = exp2(-E * edge * edge);
    let inner = vec2<f32>(0.16, 0.10) * radius;
    let near = (sqrt((across - inner.x) * (across - inner.x) + (along - inner.y) * (along - inner.y)) - 0.46 * radius) / (1.7 * soft);
    return rim + hollow * (exp2(-E * near * near) + 0.25 * smoothstep(vec3<f32>(0.0), vec3<f32>(-radius), past));
}

@fragment
fn prism_fragment(in: Vertex) -> @location(0) vec4<f32> {
    let from = vec2<f32>((in.uv.x - 0.5) * u.size.x, 0.5 - in.uv.y);
    let across = (from.x - from.y) * 0.70710678;
    let along = (from.x + from.y) * 0.70710678;
    let half = 0.5 * u.size.z;
    let place = across / u.size.z + 0.5;
    let number = floor(place);
    let slat = u.slats[clamp(i32(number) + 8, 0, 15)];

    // -1 to 1 from one seam to the next, and how steep the rib is there. It bends light by that.
    let x = (place - number) * 2.0 - 1.0;
    let steep = x * inverseSqrt(1.03 - x * x);
    let split = 1.0 + u.glass.z * vec3<f32>(-1.0, 0.0, 1.0);
    let bent = u.glass.x * steep * half * split;
    let seen = slat.z + x * half - bent;
    let down = along + slat.x + u.glass.y * bent;

    // A slat shows the lamp again and again, so it can slide on for ever. The lamp itself stands:
    // the closer to it, the brighter.
    let soft = u.size.w;
    let again = u.glints.z;
    let below = down - u.lamp.y;
    let other = u.side.y - down;
    let first = lamp(seen - u.lamp.x, below - again * round(below / again), u.lamp.z, u.lamp.w, soft);
    let second = lamp(u.side.x - seen, other - again * round(other / again), u.side.z, 0.5 * u.lamp.w, 1.3 * soft) * u.side.w;
    let far = vec2<f32>(across, along) - u.lamp.xy;
    let close = exp2(-E * dot(far, far) * u.glints.w);
    let light = (first + second) * slat.y * u.glass.w * close;

    // Each quarter of the lamp has one of the cover's colours, and they run into each other.
    let toward = vec2<f32>(seen.y - u.lamp.x, sin(below.y / again * 6.2831853) * again / 6.2831853);
    let way = toward / (length(toward) + 0.12);
    let a = 0.5 + 0.5 * dot(way, u.turn.xy);
    let b = 0.5 + 0.5 * dot(way, vec2<f32>(-u.turn.y, u.turn.x));
    let hue = mix(mix(u.colors[0].rgb, u.colors[1].rgb, a), mix(u.colors[2].rgb, u.colors[3].rgb, a), b);
    let deep = hue * hue;
    let pale = mix(hue, vec3<f32>(1.0), 0.6);
    let hot = light * light * light;
    let glow = 0.12 * close * slat.y * u.glass.w * (1.0 - dot(deep, vec3<f32>(0.2126, 0.7152, 0.0722)));
    var color = deep * (0.075 + glow) + mix(deep, hue, min(light, vec3<f32>(1.0))) * light * 0.5 + pale * hot * light * u.turn.z;

    // The seams: a slat's own shadow on its lower side, a line of caught light on its upper one.
    let edge = (1.0 - abs(x)) * half;
    let pixel = u.size.y;
    let shadow = exp2(-E * edge / 0.016);
    color *= 1.0 - select(0.35, 0.75, x < 0.0) * shadow;
    let run = along - u.glints.x + number * 0.05;
    let glint = u.glints.y * exp2(-E * run * run / 0.045);
    let line = line_profile(edge * edge, 0.0008, pixel * pixel * 0.3) * select(0.25, 1.0, x > 0.0);
    color += pale * line * (u.turn.w + 0.5 * light + glint);

    color = limit_luma(color, 0.32, 0.5);
    return vec4<f32>(min(color, vec3<f32>(1.0)) + dither(in.position.xy), 1.0);
}
