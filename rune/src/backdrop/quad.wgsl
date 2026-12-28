// Pixels from the edge of a box round its middle, less than nothing inside it.
fn past(from: vec2<f32>, half: vec2<f32>, round: f32) -> f32 {
    let radius = min(round, min(half.x, half.y));
    let corner = abs(from) - (half - radius);
    return length(max(corner, vec2<f32>(0.0))) + min(max(corner.x, corner.y), 0.0) - radius;
}

// How much is left at a pixel of what fades out toward the edges of `clip`: left, top, right and bottom. `soft` is over
// how many pixels it does at each, with none where that is sharp, and `gone` how many of those lie past the edge. As
// Rune has it in its clip.wgsl.
fn faded(at: vec2<f32>, clip: vec4<f32>, soft: vec4<f32>, gone: vec4<f32>) -> f32 {
    let inside = vec4<f32>(at - clip.xy, clip.zw - at);
    let way = clamp((inside + gone) / max(soft, vec4<f32>(0.001)), vec4<f32>(0.0), vec4<f32>(1.0));
    let whole = clamp(inside + 0.5, vec4<f32>(0.0), vec4<f32>(1.0));
    let kept = select(min(way * way * (3.0 - 2.0 * way), whole), vec4<f32>(1.0), soft <= vec4<f32>(0.0));
    return kept.x * kept.y * kept.z * kept.w;
}

