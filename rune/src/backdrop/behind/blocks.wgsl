// Blocks: the glass is laid in square blocks that a hand presses down (blocks.rs).
//
// own: how wide a block is, in points.
// Of each block, a row of the texture for each column of them: how far it is tipped across and down, and how deep it lies.
@group(1) @binding(2) var lie: texture_2d<f32>;

// How far a place is from the edge of a block, less than nothing inside it.
fn edge(at: vec2<f32>) -> f32 {
    let corner = abs(at) - 0.355;
    return length(max(corner, vec2<f32>(0.0))) + min(max(corner.x, corner.y), 0.0) - 0.13;
}

@fragment
fn quad_fragment(in: Corner) -> @location(0) vec4<f32> {
    let from = in.at - band.rect.xy;
    let side = band.own.x * band.window.z;
    let place = vec2<f32>((from.x - band.rect.z * 0.5) / side, from.y / side);
    let block = floor(place);
    var tip = vec2<f32>(0.0);
    var deep = 0.0;
    if band.told.y > 0.0 {
        let size = vec2<i32>(textureDimensions(lie));
        let at = vec2<i32>(i32(block.y), i32(block.x) + size.y / 2);
        let told = textureLoad(lie, clamp(at, vec2<i32>(0), size - 1), 0);
        tip = told.xy;
        deep = told.z;
    }
    // Pressed down it is further away, and tipped it is narrower that way.
    let small = (1.0 - 0.1 * clamp(deep, -0.6, 1.4)) * (1.0 - 0.35 * min(tip * tip, vec2<f32>(1.0)));
    let on = (place - block - 0.5) / small;
    let past = edge(on);
    let covers = clamp(0.5 - past * side * 0.9, 0.0, 1.0);
    let middle = vec2<f32>(band.rect.z * 0.5 + (block.x + 0.5) * side, (block.y + 0.5) * side);
    let rests = seen_at(middle);
    // Its face is a pillow, flat in its middle and round towards its edge.
    let slope = sign(on) * smoothstep(vec2<f32>(0.2), vec2<f32>(0.5), abs(on)) * 0.95 + tip * 1.25;
    let normal = normalize(vec3<f32>(slope, 1.0));
    let behind = middle - on * side * (0.9 + 1.5 * dot(on, on)) - tip * 1.3 * side;
    // A block that lies level has a little of the cover itself in it, and one that is stirred most of it.
    let open = clamp(abs(deep) * 0.9 + length(tip) * 0.7, 0.0, 1.0);
    let seen = mix(seen_at(behind), clear_at(behind) * 1.08, 0.15 + 0.75 * open);
    let sky = max(dot(normal, vec3<f32>(-0.314, -0.558, 0.768)), 0.0);
    var color = seen * (0.86 + 0.16 * sky);
    let lip = smoothstep(0.045, 0.0, abs(past + 0.035)) * max(dot(normalize(on + 1e-4), vec2<f32>(-0.507, -0.862)), 0.0);
    var light = 0.07 * pow(sky, 9.0) + 0.1 * lip;
    if band.lamp.z > 0.0 {
        let to = normalize(vec3<f32>((band.lamp.xy - in.at) / (60.0 * band.window.z), 1.0));
        let half = max(dot(normal, normalize(to + vec3<f32>(0.0, 0.0, 1.0))), 0.0);
        light += (0.95 * pow(half, 90.0) + 0.33 * pow(half, 14.0)) * near(in.at, 17.0) + 0.06 * near(in.at, 11.0);
    }
    light += 0.1 * min(length(tip), 1.0) * band.lamp.w;
    color += added(rests, light);
    let gap = seen_at(from) * (0.8 - 0.42 * clamp(abs(deep), 0.0, 1.0));
    color = legible(from, mix(gap, color, covers), rests, 0.7);
    if band.told.z < 1.0 {
        // It comes in the place of ribs.
        let across = across_rib(from);
        color = mix(faced(seen_at(bent(from, across)), across), color, band.told.z);
    }
    return laid(in, max(color, vec3<f32>(0.0)), 1.0);
}
