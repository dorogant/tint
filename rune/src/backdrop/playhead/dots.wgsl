// A dot for every place in the song, and round the one it is at bars that stand as tall as what is heard:
// the bass beside the caret, the treble at either end. Lit up to the caret and pale after it.
//
// own: the middle of the first dot, how far it is from each to the next, the number of the last one, and
//      half a dot's width. All of that is whole pixels, or no two dots would look the same.

// How far from the caret the bars go down to nothing, as a bell does, where no bar is left to be seen,
// and over how much of it the 48 bands are spread.
const WIDE = 42.0;
const FAR = 175.0;
const SPREAD = 112.0;
// How tall the tallest is, over and under the line.
const TALL = 15.0;

struct Bar {
    // How far it is from a pixel, and from the caret.
    off: f32,
    away: f32,
    // How much of it is a bar, 0 for a dot, and how much of it was played.
    stands: f32,
    played: f32,
    ink: vec3<f32>,
}

fn bar(number: f32, at: Here) -> Bar {
    let middle = line.own.x + number * line.own.y;
    let away = abs(middle - line.caret.x);
    var stands = 0.0;
    var up = line.own.w;
    if away < FAR {
        stands = bell(away, WIDE) * line.sound.w;
        up += TALL * stands * (0.10 + 0.90 * level(away / SPREAD).g);
    }
    let off = box(vec2<f32>(at.x - middle, at.h), vec2<f32>(line.own.w, up), line.own.w);
    let played = clamp((line.caret.x - middle) / line.own.y + 0.5, 0.0, 1.0);
    return Bar(off, away, stands, played, mix(ink(middle / at.long), WHITE, 0.18));
}

@fragment
fn quad_fragment(in: Corner) -> @location(0) vec4<f32> {
    let at = here(in.at);
    var paint = nothing();
    let nearest = floor((at.x - line.own.x) / line.own.y + 0.5);
    if nearest >= 0.0 && nearest <= line.own.z {
        let one = bar(nearest, at);
        // It gives way to the caret as that goes by.
        let clear = smoothstep(1.6, 4.2, one.away);
        let cover = within(one.off) * clear;
        if one.away < FAR + 3.0 * line.own.y {
            // The bars that were played light what is round them, each a little of its neighbours too.
            var light = one.ink * one.stands * one.played * clear * exp(-max(one.off, 0.0) / 2.4);
            for (var next = 1.0; next < 3.0; next += 1.0) {
                for (var side = -1.0; side < 2.0; side += 2.0) {
                    let number = nearest + side * next;
                    if number >= 0.0 && number <= line.own.z {
                        let other = bar(number, at);
                        light += other.ink * other.stands * other.played * smoothstep(1.6, 4.2, other.away) * exp(-max(other.off, 0.0) / 2.4);
                    }
                }
            }
            paint = lit(paint, light * 0.34 * (1.0 - cover));
        }
        let strong = mix(0.30 + 0.24 * one.stands, 0.97, one.played);
        paint = over(paint, mix(WHITE, one.ink, one.played), cover * strong);
    }
    return shown(caret(paint, at, ink(line.caret.x / at.long)));
}
