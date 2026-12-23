// A string between the song's beginning and the caret, which holds it down as a finger does. It swings in
// the four loudest tones that sound, and what is seen of it is what a camera sees that looks for a while:
// a string is slowest at the ends of its swing, so those are the brightest. Paused it is a straight line.
//
// tones: half a wave of each, how far it swings, and how far back from the caret that reaches.

const PI = 3.14159265;

// How much light one of them leaves at a height, in a string `wide` in its middle.
fn swung(tone: vec4<f32>, back: f32, h: f32, left: f32, wide: f32) -> f32 {
    let far = tone.y * abs(sin(PI * back / tone.x)) * exp(-back / tone.z) * left;
    let slow = sqrt(max(far * far - h * h, 0.0) + wide * wide * 1.4);
    let arc = (1.0 - smoothstep(far - 0.5 * wide, far + wide, abs(h))) / (PI * slow);
    let core = exp(-h * h / (2.0 * wide * wide)) / (wide * 2.5066);
    return mix(core, arc, smoothstep(0.25 * wide, 1.4 * wide, far));
}

@fragment
fn quad_fragment(in: Corner) -> @location(0) vec4<f32> {
    let at = here(in.at);
    let back = -at.past;
    let loud = line.sound.x;
    let awake = line.sound.w;
    var paint = over(nothing(), WHITE, 0.27 * thin(at.h) * within(back) * between(at));

    // Next to nothing of it is no string yet: it lights up as there comes to be one.
    let born = smoothstep(2.0, 26.0, line.caret.x);
    var light = vec3<f32>(0.0);
    if back > -1.0 && at.x > -1.0 {
        // It is held at its beginning as well.
        let left = (1.0 - exp(-max(at.x, 0.0) / 16.0)) * awake;
        let behind = max(back, 0.0);
        light += swung(line.tones[0], behind, at.h, left, 0.60) * 3.1 * mix(ink(0.05), WHITE, 0.12);
        light += swung(line.tones[1], behind, at.h, left, 0.48) * 2.4 * mix(ink(0.42), WHITE, 0.12);
        light += swung(line.tones[2], behind, at.h, left, 0.48) * 2.2 * mix(ink(0.75), WHITE, 0.18);
        light += swung(line.tones[3], behind, at.h, left, 0.48) * 1.6 * WHITE;
        light *= within(-at.x) * within(at.past);
    }
    // What it lights round it, strongest where it is held, and ending as softly as it began.
    let ends = max(-at.x, 0.0);
    let off = length(vec2<f32>(ends, at.h));
    let reach = select(exp(back / 9.0), exp(-back / (90.0 + 120.0 * loud)), back > 0.0);
    let halo = (0.06 + 0.32 * loud * awake) * reach * exp(-off / (4.0 + 7.0 * loud)) + select(0.0, 0.10, back > 0.0) * exp(-off / 3.0);
    // All of it is gone before the picture ends.
    let kept = clamp(3.0 - abs(at.h) / 12.0, 0.0, 1.0) * exp(-ends / 3.0) * clamp(3.0 - max(ends, at.past) / 8.0, 0.0, 1.0);
    light += mix(ink(at.x / at.long), WHITE, 0.10) * halo * kept;
    paint = lit(paint, light * born);
    return shown(caret(paint, at, ink(line.caret.x / at.long)));
}
