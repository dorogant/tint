// What never changes and is drawn once, when the train is made: the marks on the glass, and the clouds.

fn banks(q: vec2<f32>) -> f32 {
    return fbm(q * vec2<f32>(1.0, 1.9) + 5.0) * 0.72 + fbm(q * vec2<f32>(2.3, 6.5) + 31.0) * 0.36;
}

// Long clouds, all the way round the sky and a little farther (`clouds_at`). They begin as they end, or one
// would see the seam come by.
@fragment
fn clouds_fragment(in: Vertex) -> @location(0) vec4<f32> {
    let x = (fract((in.uv.x * (ROUND + 1.0) - 0.5) / ROUND) - 1.0) * ROUND;
    let turned = smoothstep(-ROUND, 2.0 - ROUND, x) * PI * 0.5;
    var sum = 0.0;
    // They are finer upwards than the sheet has rows.
    for (var i = 0; i < 4; i++) {
        let y = (1.0 - in.uv.y) * CLOUDS_HIGH + (f32(i) - 1.5) * 0.25 / CLOUD_ROWS;
        let here = (banks(vec2<f32>(x, y)) - 0.54) * sin(turned) + (banks(vec2<f32>(x + ROUND, y)) - 0.54) * cos(turned);
        sum += smoothstep(0.42, 0.74, 0.54 + here);
    }
    return vec4<f32>(sum * 0.25, 0.0, 0.0, 1.0);
}

// What hands and brushes left on the glass, and how unevenly breath lies on it.
@fragment
fn marks_fragment(in: Vertex) -> @location(0) vec4<f32> {
    let p = (vec2<f32>(in.uv.x, 1.0 - in.uv.y) - 0.5) * vec2<f32>(WIDEST, 1.0);
    let c = p - vec2<f32>(-0.9, 1.4);
    let swirl = noise(vec2<f32>(length(c) * 95.0, atan2(c.x, c.y) * 7.0)) * noise(vec2<f32>(length(c) * 31.0, 4.0));
    let palm = smoothstep(0.52, 0.80, fbm(p * 6.3 + 21.0));
    return vec4<f32>(fbm3(p * vec2<f32>(2.0, 4.2) + 3.0), (0.25 + 0.9 * palm + 0.8 * swirl) * 0.5, 0.0, 1.0);
}

// The drops of the breath on the pane, too fine to see one by one: once for a picture of one size.
@fragment
fn grain_fragment(in: Vertex) -> @location(0) vec4<f32> {
    // The picture's height is all it has to go by: its pixels are square.
    let high = in.position.y / (1.0 - in.uv.y);
    let p = in.position.xy / high;
    return vec4<f32>(noise(p * 410.0) * 0.6 + noise(p * 230.0 + 9.0) * 0.4, noise(p * 390.0 + 31.0), 0.0, 1.0);
}
