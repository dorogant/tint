// What a version says of each rib, from its top down: a row of the texture for each.
@group(1) @binding(2) var strips: texture_2d<f32>;

// That `down` cells from the top: a cubic B-spline over four of them in two looks, which shows neither the cells nor
// where one ends.
fn along(row: f32, down: f32) -> vec4<f32> {
    let size = vec2<f32>(textureDimensions(strips));
    let from = floor(down - 0.5);
    let t = down - 0.5 - from;
    let s = 1.0 - t;
    let second = 4.0 + (3.0 * t - 6.0) * t * t;
    let first = s * s * s + second;
    let at = vec2<f32>(from - 0.5 + second / first, from + 1.5 + t * t * t / (6.0 - first)) / size.x;
    let on = (row + 0.5) / size.y;
    let near = textureSampleLevel(strips, smoothing, vec2<f32>(at.x, on), 0.0);
    let far = textureSampleLevel(strips, smoothing, vec2<f32>(at.y, on), 0.0);
    return mix(far, near, first / 6.0);
}

// Whether the version says something of the rib that has this row.
fn has(row: f32) -> bool {
    return row >= band.told.x && row < band.told.x + band.told.y;
}
