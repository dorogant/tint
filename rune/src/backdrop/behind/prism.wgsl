// Prism: white light comes from the cover to the hand, and leaves it as a spectrum (prism.rs).
//
// own: where the light is split and where it comes from, in points from the band's upper left corner.
// The texture has one pixel: how far the spectrum has swung, in radians, how far it is open, how brightly it is lit,
// and how rough the glass is.
@group(1) @binding(2) var says: texture_2d<f32>;

// Red at 0 and violet at 1.
fn rainbow(at: f32) -> vec3<f32> {
    let red = 1.0 - smoothstep(0.18, 0.62, at) + 0.42 * glint(at - 1.0, 0.2);
    return pow(min(vec3<f32>(red, glint(at - 0.43, 0.25), smoothstep(0.42, 0.74, at)), vec3<f32>(1.0)), vec3<f32>(0.9));
}

@fragment
fn quad_fragment(in: Corner) -> @location(0) vec4<f32> {
    let from = in.at - band.rect.xy;
    let across = across_rib(from);
    let behind = bent(from, across);
    let seen = seen_at(behind);
    let color = faced(seen, across);
    if band.told.y <= 0.0 {
        return laid(in, color, 1.0);
    }
    let told = textureLoad(says, vec2<i32>(0), 0);
    let unit = band.window.z;
    let split = band.own.xy;
    let long = max(length(split - band.own.zw), 0.001);
    let ray = (split - band.own.zw) / long;
    // The glass is rough: each grain throws the light a little further off, the more so the further it has come.
    let spot = floor(from / unit * 1.6);
    let grain = vec2<f32>(chance(spot + 0.5), chance(spot + 9.5));
    var to = behind / unit - split;
    let far = length(to);
    to += (grain - 0.5) * (1.2 + far * 0.055) * told.a;
    let ahead = dot(to, ray);
    let off = dot(to, vec2<f32>(-ray.y, ray.x));
    let beam = (0.9 * glint(off, 1.5) + 0.3 * glint(off, 5.0) + 0.13 * glint(off, 20.0)) * smoothstep(60.0, 200.0, ahead + long);
    let quiet = 1.0 - 0.86 * behind_words(from);
    let wide = 0.4 * told.g;
    let at = (atan2(off, max(ahead, 0.001)) - told.r + wide) / (2.0 * wide);
    let fan = smoothstep(-0.04, 0.14, at) * (1.0 - smoothstep(0.86, 1.04, at)) * (1.15 * exp(-far / 95.0) + 0.72 * exp(-far / 330.0)) * smoothstep(2.0, 20.0, far);
    let hole = 1.3 * glint(far, 4.5) + 0.35 * glint(far, 16.0);
    var light = select(rainbow(clamp(at, 0.0, 1.0)) * fan, vec3<f32>(1.0, 0.98, 0.95) * beam, ahead < 0.0) + hole;
    let through = (0.55 + 0.95 * glint(across + 0.1, 0.2)) * (0.8 + 0.84 * mix(0.25, grain.x * grain.y, told.a));
    let lit = told.b * band.lamp.w * quiet;
    // It is laid over the glass as light is, and never glares.
    light *= through * lit * 1.9 * clamp(0.74 / band.look.z - luma(seen), 0.22, 1.0);
    return laid(in, 1.0 - (1.0 - color) * exp(-light), 1.0 + select(0.3 * lit * min(fan, 1.0), 0.0, ahead < 0.0));
}
