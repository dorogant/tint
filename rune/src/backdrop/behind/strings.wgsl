// Strings: each rib holds a string of light, which a hand pulls along and lets go (strings.rs).
//
// own: how many ribs there are left of the middle, how many ribs far a string may be pulled, and how many rows the
//      texture has.
// A row of the texture is a string from its top down: how far it is from its place and how wide the blur of its swing
// is, in points, how bright it is, and how far to the side it goes with each step down.

// The light of the string that is held to this rib, at a place in the band.
fn string(rib: f32, from: vec2<f32>) -> f32 {
    let unit = band.window.z;
    let middle = band.rect.z * 0.5 + (rib + 0.5) * band.ribs.x;
    var says = vec4<f32>(0.0);
    if has(rib + band.own.x) {
        says = textureSampleLevel(strips, smoothing, vec2<f32>(from.y / band.rect.w, (rib + band.own.x + 0.5) / band.own.z), 0.0);
    }
    let away = (from.x - middle - says.r * unit) / sqrt(1.0 + says.a * says.a);
    let thin = max(0.62 * unit, 0.8);
    let wide = thin + says.g * unit;
    let lit = 0.2 * near(band.rect.xy + vec2<f32>(middle, from.y), 9.0) + says.b * band.lamp.w;
    return lit * glint(away, wide) * pow(thin / wide, 0.75);
}

@fragment
fn quad_fragment(in: Corner) -> @location(0) vec4<f32> {
    let from = in.at - band.rect.xy;
    let across = across_rib(from);
    let seen = seen_at(bent(from, across));
    let rib = floor((from.x - band.rect.z * 0.5) / band.ribs.x);
    var light = 0.0;
    // Where none has been touched there is the one of this rib alone.
    let row = rib + band.own.x;
    let past = select(0.0, band.own.y, row + band.own.y >= band.told.x && row - band.own.y < band.told.x + band.told.y);
    for (var other = -past; other <= past; other += 1.0) {
        light += string(rib + other, from);
    }
    light = 1.25 * light + 0.07 * near(in.at, 11.0);
    let rests = faced(seen, across);
    return laid(in, legible(from, rests + added(seen, light), rests, 0.45), 1.0);
}
