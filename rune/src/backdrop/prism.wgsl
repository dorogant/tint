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

// What a lamp gives: its light, for red, green and blue by themselves, and how near the brightest line of
// its ring is.
struct Light {
    all: vec3<f32>,
    edge: f32,
}

// The light of a ring round (0, 0): a sharp outer edge, a long fall inwards, and a smaller ring that
// lies off its middle.
fn lamp(across: vec3<f32>, along: vec3<f32>, radius: f32, hollow: f32, soft: f32) -> Light {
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
    let all = rim + hollow * (exp2(-E * near * near) + 0.25 * smoothstep(vec3<f32>(0.0), vec3<f32>(-radius), past));
    // As a Gaussian, with nothing further off.
    let thin = past.g / (0.84 * soft);
    let near_edge = max(1.0 - thin * thin, 0.0);
    return Light(all, near_edge * near_edge * near_edge * near_edge);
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
    let second = lamp(u.side.x - seen, other - again * round(other / again), u.side.z, 0.5 * u.lamp.w, 1.3 * soft);
    let far = vec2<f32>(across, along) - u.lamp.xy;
    let close = exp2(-E * dot(far, far) * u.glints.w);
    // Towards its seams a slat loses blue first, then green and red last, as the edge of thick glass
    // does: from the cover's colour the light goes through mint into wine red.
    let lost = saturate(abs(x) * vec3<f32>(7.4, 5.0, 3.8) - vec3<f32>(6.25, 3.5, 2.28));
    let kept = 1.0 - min(u.glass.x, 1.0) * lost * lost;
    let strong = slat.y * u.glass.w * close;
    let light = (first.all + second.all * u.side.w) * strong * kept;

    // Each quarter of the lamp has one of the cover's colours, and they run into each other.
    let toward = vec2<f32>(seen.y - u.lamp.x, sin(below.y / again * 6.2831853) * again / 6.2831853);
    let way = toward / (length(toward) + 0.12);
    let a = 0.5 + 0.5 * dot(way, u.turn.xy);
    let b = 0.5 + 0.5 * dot(way, vec2<f32>(-u.turn.y, u.turn.x));
    let hue = mix(mix(u.colors[0].rgb, u.colors[1].rgb, a), mix(u.colors[2].rgb, u.colors[3].rgb, a), b);
    let deep = hue * hue;
    let pale = mix(hue, vec3<f32>(1.0), 0.12);
    let hot = light * light * light;
    let glow = 0.12 * strong * (1.0 - dot(deep, vec3<f32>(0.2126, 0.7152, 0.0722)));
    var color = deep * (0.095 + glow) + mix(deep, hue, 0.4 * min(light, vec3<f32>(1.0))) * light * 0.68 + pale * hot * light * u.turn.z;
    // What is left where a colour is lost shows as itself, whatever the cover's colours are, or a blue
    // cover would have no red at its seams: wine red, mint and blue.
    let split_off = max(light - light.gbg, vec3<f32>(0.0));
    color += mat3x3<f32>(0.36, 0.06, 0.13, 0.08, 0.25, 0.17, 0.03, 0.11, 0.36) * split_off;

    // The seams: a slat's own shadow, deeper on its lower side, and on its upper one a thin mirror, which
    // goes from violet through blue to cyan and back on its way along the seam.
    let edge = (1.0 - abs(x)) * half;
    let pixel = u.size.y;
    let shadow = exp2(-E * edge / 0.016);
    color *= 1.0 - select(0.35, 0.75, x < 0.0) * shadow;
    let run = along - u.glints.x + number * 0.05;
    let glint = u.glints.y * exp2(-E * run * run / 0.045);
    let turning = abs(fract(0.83 * along + 0.37 * number) * 2.0 - 1.0);
    let mirror = mix(vec3<f32>(0.40, 0.30, 0.94), vec3<f32>(0.16, 0.72, 0.86), turning);
    let off = edge - 0.0024;
    let line = line_profile(off * off, 0.0013, pixel * pixel * 0.3) * select(0.3, 1.0, x > 0.0);
    color += mix(mirror, hue, 0.25) * (line * (u.turn.w + 0.45 * close + glint) + shadow * shadow * 0.16 * close);

    color = limit_luma(color, 0.34, 0.58);
    // The brightest line of each ring may pass that limit, for nobody sees it as a line: the grain laid
    // over it (`place.wgsl`) throws it apart into single white specks, which is what makes the glass rough.
    let edge_light = (first.edge + second.edge * u.side.w) * strong * kept.b;
    color = mix(color, mix(hue, vec3<f32>(1.0), 0.7) * 0.95, min(0.75 * edge_light, 0.9));
    return vec4<f32>(min(color, vec3<f32>(1.0)) + dither(in.position.xy), 1.0);
}
