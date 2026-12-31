// What a version says of each rib, from its top down: a row of the texture for each.
@group(1) @binding(2) var strips: texture_2d<f32>;

// Whether the version says something of the rib that has this row.
fn has(row: f32) -> bool {
    return row >= band.told.x && row < band.told.x + band.told.y;
}
