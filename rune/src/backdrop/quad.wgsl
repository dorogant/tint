// Pixels from the edge of a box round its middle, less than nothing inside it.
fn past(from: vec2<f32>, half: vec2<f32>, round: f32) -> f32 {
    let radius = min(round, min(half.x, half.y));
    let corner = abs(from) - (half - radius);
    return length(max(corner, vec2<f32>(0.0))) + min(max(corner.x, corner.y), 0.0) - radius;
}

