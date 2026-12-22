// The pointer's lamp on the cover that heads a list's page. What is drawn there comes out twice as
// bright as this says: a half leaves a colour as it is.
//
// rect: left, top, width and height in window pixels.
// window: its size in pixels, the corner radius in pixels, and 1 where the frame blends in linear light.
// lamp: where it is in window pixels, and how much of its light falls on the cover.
// look: how much of the soft picture's width and height shows, and 1 where there is one.
struct Gloss {
    rect: vec4<f32>,
    window: vec4<f32>,
    lamp: vec4<f32>,
    look: vec4<f32>,
}

@group(0) @binding(0) var<uniform> gloss: Gloss;
@group(1) @binding(0) var soft: texture_2d<f32>;
@group(1) @binding(1) var smoothing: sampler;

struct Corner {
    @builtin(position) position: vec4<f32>,
    // In window pixels.
    @location(0) at: vec2<f32>,
}

// The light is a soft band that leans by 20 degrees, as the one on Now Playing's card does: its
// direction, and how wide and how long it is, in halves of the cover's side.
const ACROSS = vec2<f32>(0.93969, 0.34202);
const WIDE: f32 = 0.54;
const LONG: f32 = 1.9;
// How much darker the cover gets, far from the lamp.
const SHADE: f32 = 0.18;
// How bright a gradient is taken to be, all over. The one behind the heading is as wide as the page, and has its
// colours in other places: lit by that, the cover had grey and violet patches.
const PLAIN: f32 = 0.65;

@vertex
fn quad_vertex(@builtin(vertex_index) id: u32) -> Corner {
    let at = gloss.rect.xy + gloss.rect.zw * vec2<f32>(f32(id & 1u), f32(id >> 1u));
    let clip = at / gloss.window.xy * 2.0 - 1.0;
    return Corner(vec4<f32>(clip.x, -clip.y, 0.0, 1.0), at);
}

// The colour of the cover, from what the ribs behind the heading show of it (`toned` in band.rs).
fn own(toned: vec3<f32>) -> vec3<f32> {
    let light = pow(clamp((toned - 0.07) / 0.8, vec3<f32>(0.0), vec3<f32>(1.2)), vec3<f32>(2.2));
    let grey = dot(light, vec3<f32>(0.2126, 0.7152, 0.0722));
    return pow(clamp(grey + (light - grey) / 1.5, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(1.0 / 2.2));
}

@fragment
fn quad_fragment(in: Corner) -> @location(0) vec4<f32> {
    let half = gloss.rect.zw * 0.5;
    let from = in.at - gloss.rect.xy - half;
    let to = (in.at - gloss.lamp.xy) / half;
    let across = dot(to, ACROSS) / WIDE;
    let along = (to.y * ACROSS.x - to.x * ACROSS.y) / LONG;
    let near = gloss.lamp.z * exp(-across * across - along * along);
    let away = gloss.lamp.z * SHADE * clamp((length(to) - 0.5) / 1.6, 0.0, 1.0);

    // As if the picture were laid over itself as light: a bright colour gets the less of it, so that
    // none is burnt out. How bright it is hereabouts is enough to know for that.
    let seen = textureSampleLevel(soft, smoothing, 0.5 + from / gloss.rect.zw * gloss.look.xy, 0.0).rgb;
    let bright = mix(vec3<f32>(PLAIN), own(seen), gloss.look.z);
    var times = (1.0 - away) * (1.0 + near * (1.0 - bright));

    let radius = min(gloss.window.z, min(half.x, half.y));
    let corner = abs(from) - (half - radius);
    let past = length(max(corner, vec2<f32>(0.0))) + min(max(corner.x, corner.y), 0.0) - radius;
    times = mix(vec3<f32>(1.0), times, clamp(0.5 - past, 0.0, 1.0));
    if gloss.window.w > 0.5 {
        times = pow(times, vec3<f32>(2.2));
    }
    return vec4<f32>(times * 0.5, 1.0);
}
