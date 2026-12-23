// A number from 0 to 1 for each whole place, and what lies between four of them.
fn chance(place: vec2<f32>) -> f32 {
    var three = fract(place.xyx * 0.1031);
    three += dot(three, three.yzx + 33.33);
    return fract((three.x + three.y) * three.z);
}

fn noise(at: vec2<f32>) -> f32 {
    let from = floor(at);
    let part = at - from;
    let way = part * part * (3.0 - 2.0 * part);
    let upper = mix(chance(from), chance(from + vec2<f32>(1.0, 0.0)), way.x);
    let lower = mix(chance(from + vec2<f32>(0.0, 1.0)), chance(from + vec2<f32>(1.0, 1.0)), way.x);
    return mix(upper, lower, way.y);
}
