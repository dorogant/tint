// The song as it was heard: its bass, its voices and its treble stand one before the other on the thin line, lit up
// to where the song is and pale after it.
//
// What nobody has heard yet lies in a haze: two low ranges of hills with soft tops, that drift while the music plays.
// They are the same whatever the song, for nothing is known of it there. What is known is sharp and stands still, and
// takes their place as the song goes by.
//
// own: the stretch up to the caret that is known without a hole, in steps, and how much of the line there is
//      between what is known and the caret.

// How tall the bass, the voices and the treble stand where they are as loud as they get, and what 1 in
// the song's picture stands for (`CEILING` in tint-song's relief.rs).
const TALL = vec3<f32>(27.0, 20.0, 12.5);
const CEILING: f32 = 1.18;
// Over how many steps a stretch of it that is known comes out of nothing (`ENDS` there).
const ENDS: f32 = 5.0;
const ASH = vec3<f32>(0.78, 0.82, 0.90);
// How far down from its top a hill in the haze is there as a whole, in points.
const SOFT: f32 = 3.6;

fn cell(at: f32) -> vec4<f32> {
    return textureLoad(song, vec2<i32>(clamp(i32(at), 0, i32(textureDimensions(song).x) - 1), i32(line.song.z)), 0);
}

struct Seen {
    // The three ranges, and how much of it there is.
    tall: vec4<f32>,
    // How much taller it gets within a step.
    slope: vec3<f32>,
}

// The song at a place of it, in steps. It is a curve without a corner in it (a cubic B-spline): one
// step is up to eight pixels wide, and straight lines from each to the next looked cut out with scissors.
fn seen(place: f32) -> Seen {
    let at = place - 0.5;
    let first = floor(at);
    let f = at - first;
    let g = 1.0 - f;
    let a = cell(first - 1.0);
    let b = cell(first);
    let c = cell(first + 1.0);
    let d = cell(first + 2.0);
    let share = vec4<f32>(g * g * g, 4.0 + 3.0 * f * f * (f - 2.0), 4.0 + 3.0 * g * g * (g - 2.0), f * f * f) / 6.0;
    let turn = vec4<f32>(-g * g, f * (3.0 * f - 4.0), g * (4.0 - 3.0 * g), f * f) / 2.0;
    return Seen(a * share.x + b * share.y + c * share.z + d * share.w, (a * turn.x + b * turn.y + c * turn.z + d * turn.w).rgb);
}

// How one of the three ranges is drawn: its colour, how much of it there is at its top and at the foot,
// and how lit its crest is.
struct Range {
    ink: vec3<f32>,
    top: f32,
    foot: f32,
    crest: f32,
}

fn stand(under: Paint, h: f32, tall: f32, slope: f32, range: Range, shows: f32) -> Paint {
    let away = (h - tall) / sqrt(1.0 + slope * slope);
    let body = within(away) * mix(range.foot, range.top, clamp(h / max(tall, 0.01), 0.0, 1.0));
    let crest = range.crest * exp(-away * away / 0.3025);
    return lit(over(under, range.ink, body * shows), mix(range.ink, WHITE, 0.5) * crest * shows);
}

// How tall the far and the near hills in the haze are at a place, in points. No two of their waves are as long as each
// other, or drift as fast.
fn hills(x: f32) -> vec2<f32> {
    let gone = line.sound.z;
    return vec2<f32>(
        12.0 + 3.4 * sin(x * 0.042 + gone * 0.16) + 2.0 * sin(x * 0.078 - gone * 0.11 + 1.9),
        6.4 + 2.4 * sin(x * 0.055 - gone * 0.24 + 4.1) + 1.2 * sin(x * 0.108 + gone * 0.18 + 0.6),
    );
}

@fragment
fn quad_fragment(in: Corner) -> @location(0) vec4<f32> {
    let at = here(in.at);
    let on = at.x > -1.0 && at.x < at.long + 1.0 && at.h > -9.0 && at.h < 41.0;
    if at.near <= 0.0 && !on {
        return vec4<f32>(0.0);
    }
    let loud = line.sound.x;
    let kick = line.sound.y;
    let awake = line.sound.w;
    let own = ink(line.caret.x / at.long);
    var paint = nothing();

    // Where the song is, what sounds lights the line up from behind.
    if at.near > 0.0 {
        let round = exp(-length(vec2<f32>(at.past / 15.0, (at.h - 12.0) / 12.0)));
        paint = lit(paint, own * (0.05 + 0.26 * loud * awake) * round * at.near);
    }

    if on {
        let steps = line.song.y;
        let played = within(at.past);
        let ends = between(at);
        // The step that sounds isn't known before it is over. Up to the caret the line goes on as it was.
        let place = line.song.x + at.x * steps;
        let known = min(place, line.own.y);
        let goes_on = played * clamp((place - line.own.x) / ENDS, 0.0, 1.0) * select(1.0, line.own.z, place > known);
        let look = seen(select(place, known, goes_on > 0.0));
        let shows = smoothstep(0.0, 1.0, max(look.tall.a, goes_on));
        // Under the foot a short image of it all, as on a floor that shines.
        let up = select(-at.h * 2.4, at.h, at.h > 0.0);
        let mirrored = select(0.34 * exp(at.h / 2.6), 1.0, at.h > 0.0) * ends;
        let along = at.x / at.long;
        if shows < 1.0 {
            // They come out of the line where the song begins and go back into it where it ends, clear of the steps where
            // a song that is known all through does the same. What sounds lifts them where the song is.
            let rise = smoothstep(ENDS, ENDS + 18.0, min(place, f32(textureDimensions(song).x) - place));
            let near = exp(-(at.past / 17.0) * (at.past / 17.0)) * awake;
            let tall = hills(at.x) * rise * (1.0 + near * (0.9 * loud + 0.5 * kick));
            let most = mix(vec2<f32>(0.16, 0.14), vec2<f32>(0.44, 0.38), played);
            let much = most * smoothstep(vec2<f32>(0.0), vec2<f32>(SOFT), tall - up) * (1.0 - shows) * mirrored;
            paint = over(paint, mix(ASH, ink(along * 0.55), played), much.x);
            paint = over(paint, mix(ASH, ink(0.28 + along * 0.55), played), much.y);
        }
        if shows > 0.0 {
            // It is still being drawn where the song is.
            let close = exp(-(at.past / 11.0) * (at.past / 11.0)) * awake;
            let size = TALL * CEILING * (1.0 + close * (vec3<f32>(0.34 * kick, 0.20 * loud, 0.24 * kick) - 0.08));
            let tall = look.tall.rgb * size;
            let slope = look.slope * size * steps * select(1.0, 0.0, goes_on > 0.0 && place > known);
            let stands = f32(at.h > 0.0);
            let there = shows * mirrored;
            let far = mix(ASH, ink(along * 0.55) * 0.80, played);
            let middle = mix(ASH, ink(0.28 + along * 0.55), played);
            let front = mix(ASH, mix(ink(0.55 + along * 0.45), WHITE, 0.38), played);
            let bass = Range(far, mix(0.17, 0.82, played), mix(0.02, 0.22, played), mix(0.10, 0.50, played) * stands);
            let voices = Range(middle, mix(0.16, 0.84, played), mix(0.02, 0.24, played), mix(0.09, 0.50, played) * stands);
            let treble = Range(front, mix(0.17, 0.92, played), mix(0.03, 0.36, played), mix(0.08, 0.55, played) * stands);
            paint = stand(paint, up, tall.x, slope.x, bass, there);
            paint = stand(paint, up, tall.y, slope.y, voices, there);
            paint = stand(paint, up, tall.z, slope.z, treble, there);
        }
        paint = over(paint, WHITE, mix(0.24, 0.30, played) * thin(at.h) * ends);
    }
    // The caret stands over all of this, and its light falls on it.
    return shown(caret(paint, at, own));
}
