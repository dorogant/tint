// A thin line and the caret on it: what stands in for a design whose shader is still being made, or can't
// be made on this card. And the caret alone, where the visualizer's strip is the line.

// How soft the light of a caret alone is, in points.
const SOFT = 2.5;

// How much of a soft edge at 0 there is so far inside it.
fn soft(inside: f32) -> f32 {
    let x = inside / SOFT * 0.70710678;
    let a = abs(x);
    let r = 1.0 + (0.278393 + (0.230389 + 0.078108 * a * a) * a) * a;
    return 0.5 + 0.5 * sign(x) * (1.0 - 1.0 / (r * r * r * r));
}

fn alone(past: f32, h: f32) -> Paint {
    let up = h - line.caret.z;
    let wide = soft(past + line.caret.w) - soft(past - line.caret.w);
    let tall = soft(up + line.caret.y) - soft(up - line.caret.y);
    return over(over(nothing(), WHITE, 0.5 * wide * tall), WHITE, within(beside(past, h)));
}

@fragment
fn quad_fragment(in: Corner) -> @location(0) vec4<f32> {
    let at = here(in.at);
    if line.base.w > 0.5 {
        return shown(alone(at.past, at.h));
    }
    let played = within(at.past);
    let color = mix(WHITE, mix(ink(at.x / at.long), WHITE, 0.18), played);
    let paint = over(nothing(), color, mix(0.27, 0.90, played) * thin(at.h) * between(at));
    return shown(caret(paint, at, ink(line.caret.x / at.long)));
}
