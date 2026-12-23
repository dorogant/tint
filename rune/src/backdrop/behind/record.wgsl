// Record: it slides out of its sleeve behind the glass (record.rs).
//
// own: its middle in points from the band's upper left corner, how far it has turned, and how large it is.
// The texture has one pixel: how much it shines, and how far it has come out, 0 to 1.
@group(1) @binding(2) var says: texture_2d<f32>;

@fragment
fn quad_fragment(in: Corner) -> @location(0) vec4<f32> {
    let from = in.at - band.rect.xy;
    let across = across_rib(from);
    let seen = seen_at(bent(from, across));
    var glass = faced(seen, across) + added(seen, 0.06 * near(in.at, 11.0));
    if band.told.y <= 0.0 {
        return laid(in, glass, 1.0);
    }
    let unit = band.window.z;
    let pixel = 1.0 / unit;
    let told = textureLoad(says, vec2<i32>(0), 0);
    let big = band.own.w;
    // Its shade on what is behind it, a little lower.
    let past = max(length(from * pixel - band.own.xy - vec2<f32>(3.0, 8.0)) - big, 0.0);
    glass *= 1.0 - 0.42 * exp(-past / 14.0) * told.g * band.told.z;
    let rests = laid(in, glass, 1.0);
    let side = across * 2.0;
    let to = vec2<f32>(from.x - side * (1.0 + 0.35 * side * side) * band.ribs.x * 0.62, from.y) * pixel - band.own.xy;
    let far = length(to);
    let soft_edge = max(pixel, 0.6) * 1.2;
    let covers = clamp((big - far) / soft_edge + 0.5, 0.0, 1.0) * 0.94 * band.told.z
        * (1.0 - smoothstep(0.7, 1.0, from.y / band.rect.w)) * within(in.at);
    if covers <= 0.0 {
        return rests;
    }
    let part = far / big;
    let way = to / max(far, 0.01);
    let quiet = 1.0 - 0.6 * behind_words(from);
    let tint = mix(seen / max(max(seen.r, max(seen.g, seen.b)), 0.1), vec3<f32>(1.0), 0.45);
    // Light stands across the grooves in two cones, one of the room's and one of the hand's, and flickers as they turn.
    let lamp = normalize(band.lamp.xy * pixel - band.rect.xy * pixel - band.own.xy + vec2<f32>(0.01, -0.02));
    let room = abs(dot(way, vec2<f32>(-0.6, -0.8)));
    let hand = abs(dot(way, lamp)) * step(0.001, band.lamp.z);
    let cone = 0.35 * pow(room, 34.0) + min(band.lamp.z, 1.0) * pow(hand, 26.0);
    // The grooves are finer than a pixel of a coarse display, which then shows none.
    let groove = mix(0.5, 0.5 + 0.5 * sin(far * 2.4), smoothstep(0.9, 1.6, unit));
    let angle = atan2(to.y, to.x);
    let flicker = 0.85 + 0.3 * (0.5 + 0.5 * sin(angle * 2.0 - band.own.z * 2.0 + far * 0.05));
    let tracks = abs(part - vec4<f32>(0.52, 0.64, 0.74, 0.87));
    let track = glint(min(min(tracks.x, tracks.y), min(tracks.z, tracks.w)), 0.0095);
    var disc = vec3<f32>(0.04, 0.041, 0.047) + 0.018 * groove;
    let grooved = (0.75 + 0.25 * groove) * (1.0 - 0.6 * track) * flicker * smoothstep(0.35, 0.42, part);
    disc += tint * told.r * quiet * (0.55 * cone * grooved
        + 0.1 * near(in.at, 8.0) + 0.16 * glint(far - big + 1.6, 1.0));
    // Its label is the cover, cut round, with the hole.
    let inner = big * 0.337;
    let label = clamp((inner - far) / soft_edge + 0.5, 0.0, 1.0);
    if label > 0.0 {
        let turn = vec2<f32>(cos(band.own.z), sin(band.own.z));
        let on = vec2<f32>(to.x * turn.x + to.y * turn.y, to.y * turn.x - to.x * turn.y) / big;
        let print = textureSampleLevel(clear, smoothing, on * 1.3 + 0.5, 0.0).rgb * 0.9;
        disc = mix(disc, print * (0.35 + 0.65 * quiet), label);
    }
    disc = mix(disc, vec3<f32>(0.02), clamp((big * 0.027 - far) / soft_edge + 0.5, 0.0, 1.0));
    disc += 0.12 * glint(far - inner, 0.8);
    disc *= 1.0 + 0.16 * (glint(across + 0.12, 0.18) - 0.35);
    disc += 0.035 * glint(across + 0.34, 0.05);
    return vec4<f32>(taken(clamp(disc, vec3<f32>(0.0), vec3<f32>(1.0))), 1.0) * covers + rests * (1.0 - covers);
}
