// Port of the second half of `ReactiveShader.rain`; shaders/pane.wgsl goes
// before it. A window at night in the rain. Beyond the glass the cover's
// colours hang as a slow haze, with tall smears of light the way a wet street
// returns its lamps; the mist on the pane puts all of it out of focus. A drop
// is a small lens: it shows the same view sharper, upside down and wide.
//
// How hard it rains follows the song. Each kick lands a few heavy drops and
// shakes the pane, the voice swells the lights, the hats glint on the drops.
// Nothing behind the glass has an edge. With the strobe setting on there is
// lightning, far off: it lights the mist, not the street.
//
// colors: the cover's five, as linear light. pale: the glints' colour.
// lamps: x (aspect-scaled), y, half height, spare. tints: each lamp's light, already scaled.
struct RainUniforms {
    pane: RainPaneUniforms,
    colors: array<vec4<f32>, 5>,
    pale: vec4<f32>,
    lamps: array<vec4<f32>, 10>,
    tints: array<vec4<f32>, 10>,
}

@group(0) @binding(0) var<uniform> u: RainUniforms;

// One lamp through glass that puts it `blur` out of focus: the same light
// whatever it is spread over.
fn lamp_light(uv: vec2<f32>, blur: f32, lamp: vec4<f32>, tint: vec4<f32>) -> vec3<f32> {
    let s = vec2<f32>(0.018 + blur * 0.075, lamp.z + blur * 0.08);
    let d = (uv - lamp.xy) / s;
    return tint.rgb * (exp(-dot(d, d)) * 0.006 / (s.x * s.y));
}

// What is beyond the glass. `blur` is how far out of focus this bit of
// glass puts it: the mist smears a lamp wide, a drop draws it thin.
fn rain_beyond(uv: vec2<f32>, blur: f32, aspect: f32) -> vec3<f32> {
    let q = vec2<f32>(uv.x / aspect, uv.y);
    let t = u.pane.motion.x * 0.05;
    let n1 = 0.5 + 0.5 * sin(q.x * 3.1 + t * 2.0 + sin(q.y * 2.3 - t) * 1.4);
    let n2 = 0.5 + 0.5 * sin(q.y * 2.7 - t * 1.6 + sin(q.x * 3.7 + t * 1.3) * 1.7);
    var c = mix(mix(u.colors[1].rgb, u.colors[0].rgb, n1), mix(u.colors[3].rgb, u.colors[2].rgb, n2 * 0.6),
                0.45 + 0.25 * sin(q.x * 2.0 + q.y * 3.0 + t * 3.0));
    c *= u.pane.size.z * (1.0 - smoothstep(0.1, 1.2, uv.y));
    // The night itself. Small on purpose: the gamma at the end lifts 0.003 of light to 0.09 of luma.
    c += vec3<f32>(0.0004, 0.0006, 0.0014);
    // The ten lamps in Metal's order, where Metal's has a loop (see `fbm` in the prelude).
    c += lamp_light(uv, blur, u.lamps[0], u.tints[0]);
    c += lamp_light(uv, blur, u.lamps[1], u.tints[1]);
    c += lamp_light(uv, blur, u.lamps[2], u.tints[2]);
    c += lamp_light(uv, blur, u.lamps[3], u.tints[3]);
    c += lamp_light(uv, blur, u.lamps[4], u.tints[4]);
    c += lamp_light(uv, blur, u.lamps[5], u.tints[5]);
    c += lamp_light(uv, blur, u.lamps[6], u.tints[6]);
    c += lamp_light(uv, blur, u.lamps[7], u.tints[7]);
    c += lamp_light(uv, blur, u.lamps[8], u.tints[8]);
    c += lamp_light(uv, blur, u.lamps[9], u.tints[9]);
    return c;
}

fn rain(in: Vertex) -> vec4<f32> {
    let aspect = u.pane.size.x / max(u.pane.size.y, 1.0);
    let uv = vec2<f32>(in.uv.x * aspect, in.uv.y + u.pane.motion.w);
    let wet = pane_drops(uv, u.pane.size.y, u.pane.motion, u.pane.kicks[0], u.pane.kicks[1], u.pane.kicks[2]);
    let off = wet.xy;
    let clear = wet.z;
    // The blur setting is the mist: none of it at 0, so the lamps stand clear
    // and the drops are at their sharpest; at 2 the pane is all but fogged
    // over and the drops are only a faint grain in it.
    let soft = u.pane.light.z;
    let mist = 0.25 + 0.7 * soft;
    let drops = select(mix(1.0, 0.4, soft - 1.0), mix(1.25, 1.0, soft), soft < 1.0);
    let bend = off * (0.16 * drops);
    // How much of the night one pixel of the drop takes in. A small drop packs a lamp into less than a
    // pixel, and read as sharp as a large one it was a mosaic: it draws its lamps as wide as it can show.
    let span = wet.w * 0.16 * drops / u.pane.size.y;
    let lens = max(min(mist, 0.2 + 0.3 * max(soft - 1.0, 0.0)), (span - 0.02) * 12.0);
    var col = rain_beyond(uv - bend, mix(mist, lens, clear), aspect) * (1.0 + 0.5 * clear * drops);
    // A darker rim and a glint on the side the light comes from give a drop its body.
    col *= 1.0 - 0.3 * drops * smoothstep(0.6, 1.0, saturate(length(off))) * clear;
    let glint = pow(saturate(dot(off, vec2<f32>(0.5, 0.86))), 5.0) * clear * drops;
    col += glint * (vec3<f32>(0.09, 0.1, 0.12) + u.pale.rgb * (0.1 + 0.6 * u.pane.light.x));
    col += vec3<f32>(0.0004, 0.0006, 0.001) * (1.0 - clear);
    // Lightning lights the mist from above, and every drop catches it.
    col += u.pane.light.y * (glint * 1.5 + vec3<f32>(0.23, 0.26, 0.34) * smoothstep(-0.2, 1.1, in.uv.y) * (0.25 + 0.75 * (1.0 - clear)));
    // Lamps roll off toward white instead of clipping.
    col = 1.0 - exp(col * -1.5);
    let v = in.uv - 0.5;
    col *= 1.0 - dot(v, v) * 0.7;
    let color = limit_luma(pow(max(col, vec3<f32>(0.0)), vec3<f32>(1.0f / 2.2f)), 0.38, 0.6);
    // Opaque: nothing of the cover backdrop shows through a pane this dark.
    return vec4<f32>(min(color, vec3<f32>(1.0)) * 0.9 + dither(in.position.xy), 1.0);
}

@fragment
fn rain_fragment(in: Vertex) -> @location(0) vec4<f32> {
    return rain(in);
}
