// Wave: every rib is a string of light that is held to its place (wave.rs).

// own: the last pixel of a row of the texture and its last row, and how many ribs there are left of the middle.

// How high the wave stands in each of its cells, which are as high as a rib is wide: a row for
// each rib, from the top of that down. In each pixel are the four cells `height` wants at once.
// As an array beside the numbers above they took Direct3D's compiler a second.
@group(1) @binding(2) var cells: texture_2d<f32>;

// How high it stands on a rib, `down` cells from its top: a cubic B-spline over four of them, which
// shows neither the cells nor where one ends.
fn height(rib: i32, down: f32) -> f32 {
    let row = floor(down - 0.5);
    let t = down - 0.5 - row;
    let s = 1.0 - t;
    let share = vec4<f32>(s * s * s, 4.0 + (3.0 * t - 6.0) * t * t, 4.0 + (3.0 * s - 6.0) * s * s, t * t * t) / 6.0;
    let along = rib + i32(band.own.z);
    let first = i32(band.told.x);
    // A byte each: 128 is flat, and 255 is 1.
    let last = vec2<i32>(i32(band.own.x), i32(band.own.y));
    let four = textureLoad(cells, clamp(vec2<i32>(i32(row) + 1, along), vec2<i32>(0), last), 0) * 255.0 - 128.0;
    return select(0.0, dot(share, four) / 127.0, along >= first && along < first + i32(band.told.y));
}

// What the pointer adds to the pixel at `at` in the window and `from` in the band, `across` of a rib
// from the middle of it, where the glass shows `seen`.
fn stirred(at: vec2<f32>, from: vec2<f32>, across: f32, seen: vec3<f32>) -> vec3<f32> {
    let wide = band.ribs.x;
    // Each rib is lit as a whole: by how many ribs its middle is from the lamp.
    let to = (vec2<f32>(at.x - across * wide, at.y) - band.lamp.xy) / wide;
    let near = band.lamp.z * glint(to.x, 11.7) * glint(to.y, 9.3);
    let rib = i32(floor((from.x - band.rect.z * 0.5) / wide));
    let here = height(rib, from.y / wide);
    let left = height(rib - 1, from.y / wide);
    let right = height(rib + 1, from.y / wide);
    // The thin light on a rib is on the side the lamp is on, and goes the way the wave leans.
    let lean = clamp(-to.x / 21.4, -0.34, 0.34) + clamp(0.5 * (right - left), -0.2, 0.2);
    // On a dark ground it is light that comes to it. The brighter the ground, the more of it is gathered from
    // the rest of the rib, as a lens does: then that is no brighter on the whole, and the words on it can be read.
    let thin = max(0.1, 1.0 / wide);
    let full = min(luma(seen) * band.look.z / band.ribs.w, 1.0);
    let line = glint(across - lean, thin) - full * thin * 1.772;
    // What is under it goes over from each rib into the next.
    let swell = mix(here, select(left, right, across > 0.0), abs(across));
    let light = near * (0.11 * (1.0 - full) + 0.75 * line) + band.lamp.w * (0.22 * swell + 0.75 * max(here, 0.0) * line);
    return added(seen, light);
}

@fragment
fn quad_fragment(in: Corner) -> @location(0) vec4<f32> {
    let from = in.at - band.rect.xy;
    let across = across_rib(from);
    let seen = seen_at(bent(from, across));
    var color = faced(seen, across);
    if band.lamp.z > 0.0 || band.told.y > 0.0 {
        color = max(color + stirred(in.at, from, across, seen), vec3<f32>(0.0));
    }
    return laid(in, color, 1.0);
}
