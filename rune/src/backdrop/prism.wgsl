// Prism: slats of glass with a lamp behind them, and light on them from above. Follows the shared
// prelude.
//
// The slats lean from the top left to the bottom right. Each is flat in its middle and curls towards
// its seams, and what is seen through it is bent there: it climbs along the lower seam, blue the
// furthest, and falls back along the upper one, red the least. Some are turned up into the light that
// comes from above the window: it runs far down those, and they bend what they show more. On the
// others it is gone soon after it began.
//
// Either light begins with a crest, falls off behind it, through the cover's own colour into the
// dark, and has nothing before it but what the grain laid over this picture (`rough.wgsl`) throws
// there: pale dust. Where the glass doesn't bend, the lamp is seen as it is, a ring, and the light
// from above begins in one straight line.
//
// Places are in the window's heights from its middle: across the slats (up to the right) and
// along them (down to the right). What moves is worked out in prism.rs.
//
// colors: the cover's, one to a quarter of the lamp, and how much of its light each may show.
// size: the window's width in its heights, a pixel in heights, a slat's width, how far the glass is
// open: 0 as it bends the most, 1 where it is clear.
// lamp: across, along, the ring's radius, how bright the light from above is.
// ring: how far three waves and two bend it out of round, each as a cosine and a sine.
// front: how far before its crest a light is gone, and how far behind it a third of the lamp's is
// left; how pale a crest is; how much light lies on everything along the window's upper edge.
// glass: how strongly it bends, how far that splits the light, how bright the lamp is.
// turn: where round the lamp the colours begin (cosine, sine).
// glints: light that runs down the seams: how far along it is, how strong. Then how far along a
// slat the lamp comes again, and how soon its light falls off around it.
// slats: for each how far what it shows is moved along it, how far along it the light from above
// begins, where across the lamp its middle looks, and how far it is turned up, from 0 to 1.
struct Prism {
    colors: array<vec4<f32>, 4>,
    size: vec4<f32>,
    lamp: vec4<f32>,
    ring: vec4<f32>,
    front: vec4<f32>,
    glass: vec4<f32>,
    turn: vec4<f32>,
    glints: vec4<f32>,
    slats: array<vec4<f32>, 16>,
}

@group(0) @binding(0) var<uniform> u: Prism;

const E: f32 = 1.44269504;
const RED_TO_BLUE = vec3<f32>(-1.0, 0.0, 1.0);

// A light by how far `past` its crest a place is: as good as none before that, and behind it a long fall.
fn crest(past: vec3<f32>, soft: f32, tail: f32) -> vec3<f32> {
    let before = max(past, vec3<f32>(0.0)) / soft;
    return exp2(E * (min(past, vec3<f32>(0.0)) / tail - before * before));
}

// How far it is dust there and not yet the cover's colour. By the place and not by how bright it is: a
// weak light has a pale crest as well, and a strong one is full of colour behind it.
fn dust(past: vec3<f32>, far: f32) -> vec3<f32> {
    let behind = min(past, vec3<f32>(0.0)) / far;
    let most = 1.0 / (1.0 + behind * behind);
    return most * most;
}

@fragment
fn prism_fragment(in: Vertex) -> @location(0) vec4<f32> {
    let spot = vec2<f32>((in.uv.x - 0.5) * u.size.x, 0.5 - in.uv.y);
    let across = (spot.x - spot.y) * 0.70710678;
    let along = (spot.x + spot.y) * 0.70710678;
    let half = 0.5 * u.size.z;
    let place = across / u.size.z + 0.5;
    let number = floor(place);
    let slat = u.slats[clamp(i32(number) + 8, 0, 15)];

    // -1 to 1 from one seam to the next, and how steep the glass is there: hardly at all over most of a
    // slat, and fifty times as much where it ends.
    let x = (place - number) * 2.0 - 1.0;
    let steep = x / (1.02 - abs(x));
    let turned = slat.w;
    let bent = u.glass.x * (0.8 + 2.2 * turned) * steep * (1.0 + u.glass.y * RED_TO_BLUE);
    // Where along the slat it looks. Its colours lie a little apart all over it, further the more it is
    // turned up, so a light begins warm and ends cool.
    let shown = along - bent - (0.003 + 0.013 * turned * turned) * RED_TO_BLUE;
    // Where across the lamp: nearly the same place from seam to seam while the glass bends, or the round lamp
    // would cross it at a slant.
    let open = u.size.w;
    let seen = slat.z + x * half * mix(0.18, 1.0, open) + 0.9 * bent;

    // The lamp: a ring round (0, 0). A slat shows it again and again, so it can slide on for ever. The lamp
    // itself stands: the closer to it, the brighter.
    let again = u.glints.z;
    let below = shown + slat.x - u.lamp.y;
    let down = below - again * round(below / again);
    let aside = seen - u.lamp.x;
    let far = sqrt(aside * aside + down * down) + 1e-4;
    let c = aside / far;
    let s = down / far;
    let three = c * (4.0 * c * c - 3.0) * u.ring.x + s * (3.0 - 4.0 * s * s) * u.ring.y;
    let two = (c * c - s * s) * u.ring.z + 2.0 * s * c * u.ring.w;
    let past = far - u.lamp.z * (1.0 + three + two);
    let away = vec2<f32>(across, along) - u.lamp.xy;
    let close = exp2(-E * dot(away, away) * u.glints.w);
    // Its lower edge is the weaker one, as if the light on it came from above too.
    let ring = crest(past, u.front.x, u.front.y) * (0.75 - 0.3 * s) * ((0.72 + 0.5 * turned) * u.glass.z * close);

    // The light from above, which begins near the window's upper edge. As the glass opens that edge is straight.
    let before = slat.y + x * half * open - shown;
    let above = crest(before, u.front.x, 0.055 + 0.25 * turned) * (0.2 + 1.15 * turned) * u.lamp.w;

    // Each quarter of the lamp has one of the cover's colours, and they run into each other.
    let toward = vec2<f32>(slat.z - u.lamp.x, sin(below.y / again * 6.2831853) * again / 6.2831853);
    let way = toward / (length(toward) + 0.12);
    let a = 0.5 + 0.5 * dot(way, u.turn.xy);
    let b = 0.5 + 0.5 * dot(way, vec2<f32>(-u.turn.y, u.turn.x));
    let hue = mix(mix(u.colors[0], u.colors[1], a), mix(u.colors[2], u.colors[3], a), b);

    // A crest has more light than what is behind it, the most where it runs into a seam.
    let bends = x * x * x * x * (1.0 - open);
    let more = 0.45 + 0.35 * bends;
    // At a seam the dust reaches further: there lies yellow, between the white and the red that is left last.
    let reach = 0.05 + 0.06 * bends;
    let dusty = ring * dust(past, reach) + above * dust(before, reach);
    let light = ring + above + more * dusty;
    // As on film the lights run into white and don't end there at once.
    let plain = 1.0 - exp2(-E * 2.45 * light);
    // What the bend has split is as bright as it was and has more colour: a rainbow and not a tinge.
    let lit = clamp(plain + 0.45 * bends * (plain - dot(plain, vec3<f32>(1.0 / 3.0))), vec3<f32>(0.0), vec3<f32>(1.0));
    let pale = u.front.z * dusty / (ring + above + 1e-4) * (0.72 + 0.4 * lit);
    // What is left in the dark: the colour as it is in the shade, the lighter the deeper it is by itself, and
    // lightest along the top, where some of the light from above lies on every slat.
    let high = 0.5 + spot.y;
    let deep = hue.rgb * hue.rgb;
    let shade = deep * (0.05 + 0.2 * (1.0 - dot(deep, vec3<f32>(0.2126, 0.7152, 0.0722)))) * (1.15 - 0.5 * high);
    let wash = u.front.w * exp2(-E * high / 0.2) * (0.35 + 1.3 * turned);
    var color = shade * (1.0 - 0.6 * lit) + hue.rgb * (hue.a * wash) * (1.0 - lit);
    color += mix(hue.rgb, vec3<f32>(1.0), pale) * (0.95 * hue.a * lit);

    // The seams: a hair of shadow, and beside it on a slat's upper side a thin mirror that goes from violet
    // through blue to cyan and back on its way, seen here and there and where a glint runs over it.
    let edge = (1.0 - abs(x)) * half;
    let fine = u.size.y * u.size.y * 0.25;
    color *= (1.0 - 0.35 * line_profile(edge * edge, 0.0011, fine)) * (1.0 - 0.22 * exp2(-E * edge / 0.0075));
    let off = edge - 0.0022;
    let line = line_profile(off * off, 0.0008, fine) * select(0.25, 1.0, x > 0.0);
    let turning = abs(fract(0.83 * along + 0.37 * number) * 2.0 - 1.0);
    let mirror = mix(vec3<f32>(0.40, 0.30, 0.94), vec3<f32>(0.16, 0.72, 0.86), turning);
    let run = along - u.glints.x + number * 0.05;
    let glint = u.glints.y * exp2(-E * run * run / 0.045);
    let here = 0.5 + 0.5 * sin(3.1 * along + 2.4 * number);
    color += mirror * line * (0.2 * here * here * (1.0 - 0.7 * high) + 0.5 * glint);

    color = limit_luma(color, 0.45, 0.70);
    return vec4<f32>(min(color, vec3<f32>(1.0)) + dither(in.position.xy), 1.0);
}
