// The metal that Play is made of, as a thread of it in a groove, drawn out behind a drop that is where the
// song is. A kick sends a ripple back along it.
//
// own: how large the drop is.

// How large a drop the thread runs into, and how far round the place where they meet they are one.
const MERGE = 7.0;

// The thread at a place along it: how thick it is, and how much thicker a point further.
fn thread(x: f32) -> vec2<f32> {
    let back = max(line.caret.x - x, 0.0);
    let flow = line.sound.z;
    let hit = line.sound.y * exp(-back / 60.0);
    let hum = 0.4 * line.sound.x * exp(-back / 160.0);
    let a = back * 0.17 - flow * 7.0;
    let b = back * 0.075 - flow * 2.6;
    let ripple = hit * sin(a) + hum * sin(b);
    let slope = hit * (0.17 * cos(a) - sin(a) / 60.0) + hum * (0.075 * cos(b) - sin(b) / 160.0);
    return vec2<f32>(2.05 + 0.6 * ripple * line.sound.w, -0.6 * slope * line.sound.w);
}

struct Body {
    // How far it is, less than nothing inside, which way that leads, and how thick it is there.
    off: f32,
    lean: vec2<f32>,
    round: f32,
}

fn body(past: f32, h: f32, thick: vec2<f32>) -> Body {
    let from = vec2<f32>(past - clamp(past, -line.caret.x, 0.0), h);
    let off = max(length(from), 1e-3);
    // It gives a little when it is hit.
    let give = line.sound.y * line.sound.w;
    let shape = vec2<f32>(1.0 - 0.07 * give, 1.0 + 0.09 * give);
    let q = vec2<f32>(past, h) / shape;
    let far = max(length(q), 1e-3);
    let line_off = off - thick.x;
    let drop_off = (far - line.own.x) * min(shape.x, shape.y);
    // One runs into the other (Inigo Quilez's smooth minimum, whose slope is a mix of theirs by the same share).
    let share = clamp(0.5 + 0.5 * (line_off - drop_off) / MERGE, 0.0, 1.0);
    let lean = mix(from / off - vec2<f32>(thick.y, 0.0), q / far, share);
    return Body(
        mix(line_off, drop_off, share) - MERGE * share * (1.0 - share),
        lean / max(length(lean), 1e-3),
        mix(thick.x, line.own.x, smoothstep(0.1, 1.0, share)),
    );
}

// The room it stands in, much as the coin has it: a wide bright sky with a frame across it, a dark line of things
// along the horizon, and a floor that shines close by.
fn studio(look: vec3<f32>, flow: f32) -> vec3<f32> {
    let up = look.y + 0.06 * sin(look.x * 3.4 + flow * 0.7);
    let across = look.x + 0.10 * up;
    var sky = mix(0.52, 1.12, smoothstep(0.10, 0.55, up)) * mix(1.0, 0.62, smoothstep(0.80, 1.0, up));
    sky *= 1.0 - 0.55 * (1.0 - smoothstep(0.03, 0.10, abs(across - 0.34))) * smoothstep(0.15, 0.4, up);
    let land = 0.035 + 0.05 * smoothstep(-0.30, 0.02, up);
    let ground = mix(0.20, 0.78, smoothstep(0.28, 0.80, -up)) * mix(1.0, 0.55, smoothstep(0.80, 1.0, -up));
    let light = mix(mix(land, sky, smoothstep(0.02, 0.13, up)), ground, smoothstep(0.20, 0.34, -up));
    return light * vec3<f32>(0.97, 0.985, 1.02);
}

// What is mirrored in it at a place, and how much of it there is.
fn metal(past: f32, h: f32, thick: vec2<f32>, sway: f32, hue: vec3<f32>) -> vec4<f32> {
    let it = body(past, h, thick);
    let t = clamp(1.0 + it.off / it.round, 0.0, 0.99);
    let face = normalize(vec3<f32>(it.lean * t, sqrt(1.0 - t * t)) + vec3<f32>(0.0, sway, 0.0));
    let look = vec3<f32>(2.0 * face.z * face.xy, 2.0 * face.z * face.z - 1.0);
    let seen = studio(look, line.sound.z);
    // It takes a little of the cover's colour, as the coin takes the room's.
    let color = mix(seen, seen * hue, 1.0 - 0.55 * smoothstep(3.0, 6.0, it.round));
    let cover = within(it.off);
    return vec4<f32>(color * cover, cover);
}

@fragment
fn quad_fragment(in: Corner) -> @location(0) vec4<f32> {
    let at = here(in.at);
    let own = ink(line.caret.x / at.long);
    let give = line.sound.y * line.sound.w;
    // The groove it lies in, all along the song. Light gathers at its lower lip.
    let groove = box(vec2<f32>(at.x - 0.5 * at.long, at.h), vec2<f32>(0.5 * at.long + 2.4, 2.5), 2.5);
    let inside = within(groove);
    var paint = over(nothing(), vec3<f32>(0.0), 0.60 * inside);
    paint = lit(paint, vec3<f32>(0.13 * smoothstep(-0.9, -0.2, groove) * inside * select(0.45, 1.5, at.h < 0.0)));
    if at.near > 0.0 {
        paint = lit(paint, own * (0.03 + 0.16 * give) * exp(-length(vec2<f32>(at.past / 13.0, at.h / 9.0))) * at.near * clamp(3.0 - abs(at.h) / 12.0, 0.0, 1.0));
        let shade = length(vec2<f32>(at.past, (at.h + 2.2) / 0.85)) - line.own.x;
        paint = over(paint, vec3<f32>(0.0), 0.55 * exp(-max(shade, 0.0) / 2.8) * at.near);
    }
    // Four looks at a pixel: what is mirrored in something this small is finer than one.
    if at.x > -4.0 && at.past < line.own.x + 3.0 && abs(at.h) < line.own.x + 3.0 {
        let thick = thread(at.x);
        let sway = 0.13 * (noise(vec2<f32>(at.x * 0.06 - line.sound.z * 0.5, 9.0)) - 0.5);
        let hue = mix(WHITE, ink(at.x / at.long) * 1.3, 0.34);
        let q = 0.25 / line.window.z;
        let all = metal(at.past - q, at.h - q, thick, sway, hue) + metal(at.past + q, at.h - q, thick, sway, hue)
            + metal(at.past - q, at.h + q, thick, sway, hue) + metal(at.past + q, at.h + q, thick, sway, hue);
        let one = all * 0.25;
        paint = Paint(paint.color * (1.0 - one.a) + min(one.rgb, vec3<f32>(one.a)), paint.left * (1.0 - one.a));
    }
    return shown(paint);
}
