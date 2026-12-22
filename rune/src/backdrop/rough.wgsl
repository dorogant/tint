// Shows a live background through rough glass that is made of slats, over the whole window, in the
// window's own pixels: each grain of it shows another place of the picture than its own, so that light
// runs out into the dark in single specks, and is a little lighter or darker than that.
//
// What a grain does is worked out once, and not for every pixel of every picture: `grains` (`rough.rs`)
// has a pixel for each of the window's, the same again after `SIDE` of them. It tells how far a grain
// throws what it shows, along its slat and across it, and how light it is, each from -1 to 1.
//
// reach: how far a grain looks past its own place, right and down along its slat, and then right and
// down across it, as shares of the picture.
// slats: which slat a place is on: its shares of the picture from the middle, right and down, times
// the first two, and the third. The last is how much lighter or darker than its place a grain may be.
// dusk: what is added to the picture to darken it, and how much of the picture is left.
// share: how much of the picture's width and of its height is shown, so that it covers the window
// without stretching.
struct Rough {
    reach: vec4<f32>,
    slats: vec4<f32>,
    dusk: vec4<f32>,
    share: vec4<f32>,
}

const SIDE: u32 = 256u;

@group(0) @binding(0) var<uniform> rough: Rough;
@group(1) @binding(0) var picture: texture_2d<f32>;
@group(1) @binding(1) var smoothing: sampler;
@group(1) @binding(2) var grains: texture_2d<f32>;

struct Corner {
    @builtin(position) position: vec4<f32>,
    // Where on the picture, from its middle, and which slat that is on.
    @location(0) at: vec3<f32>,
}

@vertex
fn quad_vertex(@builtin(vertex_index) id: u32) -> Corner {
    let corner = vec2<f32>(f32(id & 1u), f32(id >> 1u)) - 0.5;
    let at = corner * rough.share.xy;
    return Corner(vec4<f32>(2.0 * corner.x, -2.0 * corner.y, 0.0, 1.0), vec3<f32>(at, dot(at, rough.slats.xy) + rough.slats.z));
}

@fragment
fn whole_fragment(in: Corner) -> @location(0) vec4<f32> {
    let grain = textureLoad(grains, vec2<u32>(in.position.xy) & vec2<u32>(SIDE - 1u), 0).xyz;
    // The picture ends with the window. Where a grain would look past that it looks as far the other
    // way, or it would show the edge's own light, which can be another slat's.
    let far = rough.reach.xy * grain.x;
    let there = in.at.xy + far;
    let along = select(there, in.at.xy - far, any(abs(there) > vec2<f32>(0.5)));
    // Across its slat a grain looks less far the nearer it is to a seam, and never over one: the seams
    // stay sharp.
    let on = fract(in.at.z) * 2.0 - 1.0;
    let room = 1.0 - on * on;
    let at = along + rough.reach.zw * (grain.y * room * room) + 0.5;
    let color = textureSampleLevel(picture, smoothing, at, 0.0).rgb;
    return vec4<f32>(color * (rough.dusk.a + rough.slats.w * grain.z) + rough.dusk.rgb, 1.0);
}
