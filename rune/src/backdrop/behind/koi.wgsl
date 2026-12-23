// Koi: they swim behind the glass, and each rib shows them a little out of place (koi.rs).
//
// A row of the texture for each: where its head is (whole steps of 16 points and the rest, across and down), six more
// places along it from there, each with how thick it is, and how thick its head is, how far away it can still be seen, how
// much gold is in it, and 1 when it is out.
@group(1) @binding(2) var shoal: texture_2d<f32>;

const JOINTS: i32 = 7;

@fragment
fn quad_fragment(in: Corner) -> @location(0) vec4<f32> {
    let from = in.at - band.rect.xy;
    let across = across_rib(from);
    let seen = seen_at(bent(from, across));
    let rests = faced(seen, across) + added(seen, 0.05 * near(in.at, 11.0));
    var color = rests;
    if band.told.y <= 0.0 {
        return laid(in, max(color, vec3<f32>(0.0)), 1.0);
    }
    let unit = band.window.z;
    let side = across * 2.0;
    // A rib draws in what is beside the strip behind it.
    let at = vec2<f32>(from.x - side * (1.0 + 0.35 * side * side) * band.ribs.x * 0.6, from.y) / unit;
    let own = seen_at(band.rect.zw * vec2<f32>(0.5, 0.3));
    let cool = mix(own / max(max(own.r, max(own.g, own.b)), 0.1), vec3<f32>(1.0), 0.2);
    let quiet = 1.0 - 0.7 * behind_words(from);
    var strong = 0.0;
    for (var fish = 0; fish < i32(band.told.y); fish++) {
        let head = textureLoad(shoal, vec2<i32>(0, fish), 0);
        let last = textureLoad(shoal, vec2<i32>(JOINTS, fish), 0);
        let to = at - vec2<f32>(head.x * 16.0 + head.y, head.z * 16.0 + head.w);
        if last.w <= 0.0 || dot(to, to) > last.y * last.y {
            continue;
        }
        var away = 99.0;
        var along = 0.0;
        var one = vec3<f32>(0.0, 0.0, last.x);
        for (var joint = 1; joint < JOINTS; joint++) {
            let two = textureLoad(shoal, vec2<i32>(joint, fish), 0).xyz;
            let long = two.xy - one.xy;
            let part = clamp(dot(to - one.xy, long) / max(dot(long, long), 0.01), 0.0, 1.0);
            let past = length(to - one.xy - long * part) - mix(one.z, two.z, part);
            if past < away {
                away = past;
                along = (f32(joint - 1) + part) / f32(JOINTS - 1);
            }
            one = two;
        }
        let body = smoothstep(1.0, -2.2, away) * band.told.z;
        let core = smoothstep(-1.0, -7.5, away);
        let halo = exp(-max(away, 0.0) / 13.0) * (1.0 - body) * band.told.z;
        let white = smoothstep(0.4, 0.6, noise(vec2<f32>(along * 4.5 + f32(fish) * 7.3, f32(fish) * 3.1)));
        let ink = mix(cool, vec3<f32>(0.98, 0.46, 0.2), last.z);
        let skin = mix(ink * (0.85 + 0.5 * core), vec3<f32>(1.25, 1.18, 1.08), 0.85 * white) * (1.0 - 0.3 * along);
        color = 1.0 - (1.0 - color) * exp(-ink * halo * 0.32 * band.lamp.w * quiet);
        color = mix(color, skin * (0.3 + 0.7 * quiet), body * (0.95 - 0.5 * along));
        strong = max(strong, (body * (1.0 - 0.6 * along) + 0.25 * halo) * quiet);
    }
    // They are as bright on a pale cover, whose light is let through less.
    return laid(in, max(legible(from, color, rests, 0.4), vec3<f32>(0.0)), mix(1.0, max(1.75, 0.95 / band.look.z), strong));
}
