// What is done to a picture as a whole: taken down in size, put out of focus, drawn out by wet ground
// or by the ride. `way`: what each of them is told.

@group(0) @binding(0) var<uniform> way: vec4<f32>;
@group(0) @binding(1) var picture: texture_2d<f32>;
@group(0) @binding(2) var smooth_: sampler;

fn read(uv: vec2<f32>) -> vec4<f32> {
    return textureSampleLevel(picture, smooth_, uv, 0.0);
}

// So much of it, from there on.
@fragment
fn taken_fragment(in: Vertex) -> @location(0) vec4<f32> {
    return read(vec2<f32>(in.uv.x, 1.0 - in.uv.y) * way.xy + way.zw);
}

// The bell of a lens, along one way: the step from one look to the next, and how fast it falls.
@fragment
fn lens_fragment(in: Vertex) -> @location(0) vec4<f32> {
    let uv = vec2<f32>(in.uv.x, 1.0 - in.uv.y);
    var sum = read(uv);
    var all = 1.0;
    for (var i = 1; i <= 12; i++) {
        let x = f32(i);
        let k = exp(-x * x * way.z);
        sum += (read(uv + way.xy * x) + read(uv - way.xy * x)) * k;
        all += 2.0 * k;
    }
    return sum / all;
}

// The same with the long tail that wet ground gives it.
@fragment
fn tail_fragment(in: Vertex) -> @location(0) vec4<f32> {
    let uv = vec2<f32>(in.uv.x, 1.0 - in.uv.y);
    var sum = read(uv);
    var all = 1.0;
    for (var i = 1; i <= 12; i++) {
        let x = f32(i);
        let k = max(1.0 / (1.0 + x * x * way.z) - 0.02, 0.0);
        sum += (read(uv + way.xy * x) + read(uv - way.xy * x)) * k;
        all += 2.0 * k;
    }
    return sum / all;
}

// The shutter stays open while the train goes on: each place is drawn out sideways by how near it is.
// Told: how far something a metre off goes meanwhile, in widths of the picture, and a pixel.
@fragment
fn moved_fragment(in: Vertex) -> @location(0) vec4<f32> {
    let uv = vec2<f32>(in.uv.x, 1.0 - in.uv.y);
    let here = read(uv);
    var near = here.a;
    // Something nearer beside it will have swept over it.
    for (var i = 1; i <= 4; i++) {
        let least = f32(i) * 0.030;
        let aside = vec2<f32>(way.x * least, 0.0);
        let after = read(uv + aside).a;
        let before = read(uv - aside).a;
        near = max(near, max(after * step(least, after), before * step(least, before)));
    }
    let long = min(near * way.x, 0.16);
    if long < way.y * 0.6 {
        return vec4<f32>(here.rgb, 1.0);
    }
    let shift = (hash2(in.position.xy) - 0.5) * 0.8 + 0.5;
    var sum = vec3<f32>(0.0);
    for (var i = 0; i < 16; i++) {
        sum += read(uv + vec2<f32>(((f32(i) + shift) / 16.0 - 0.5) * long, 0.0)).rgb;
    }
    return vec4<f32>(sum / 16.0, 1.0);
}
