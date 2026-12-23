// How much of what a version draws there belongs behind the heading's words, 1 at the most: they stand beside the
// cover.
fn behind_words(from: vec2<f32>) -> f32 {
    let point = from / band.window.z;
    let right = band.rect.z / band.window.z;
    let half = band.cover.z;
    let across = smoothstep(0.0, 26.0, point.x - band.cover.x - half) * (1.0 - smoothstep(0.52, 0.7, point.x / right));
    return across * (1.0 - smoothstep(0.55, 0.8, abs(point.y - band.cover.y) / max(half, 1.0)));
}

// White words are to be read on it: `part` of what a version makes brighter than the glass at rest, `rests`, is taken
// back there.
fn legible(from: vec2<f32>, color: vec3<f32>, rests: vec3<f32>, part: f32) -> vec3<f32> {
    let bright = luma(color);
    return color * (1.0 - part * behind_words(from) * max(bright - luma(rests), 0.0) / max(bright, 0.01));
}
