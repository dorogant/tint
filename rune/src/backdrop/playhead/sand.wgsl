// The song pours sand as it plays, and more of it the louder it is. What lies there is drawn here: a grid finer
// than a grain can be told from the next, with one grain in every cell, as high as the heap is there. The few that
// are in the air come one by one (`grain_vertex`), and where they are is worked out in sand.rs.
//
// own: the side of a cell, and how large a grain is against one on a display of two pixels to a point.

// What 65535 in the picture of the heap stands for (`HIGHEST` in sand.rs).
const HIGHEST = 32.0;

fn cell(at: f32) -> f32 {
    let kept = textureLoad(song, vec2<i32>(clamp(i32(at), 0, i32(textureDimensions(song).x) - 1), i32(line.song.z) + 2), 0);
    return (kept.r * 256.0 + kept.g) * 255.0 / 65535.0 * HIGHEST;
}

// How high it lies at a place, and how much higher a point further. A curve without corners, as Ridge's.
fn heap(x: f32) -> vec2<f32> {
    let at = line.song.x + x * line.song.y - 0.5;
    let first = floor(at);
    let f = at - first;
    let g = 1.0 - f;
    let kept = vec4<f32>(cell(first - 1.0), cell(first), cell(first + 1.0), cell(first + 2.0));
    let share = vec4<f32>(g * g * g, 4.0 + 3.0 * f * f * (f - 2.0), 4.0 + 3.0 * g * g * (g - 2.0), f * f * f) / 6.0;
    let turn = vec4<f32>(-g * g, f * (3.0 * f - 4.0), g * (4.0 - 3.0 * g), f * f) / 2.0;
    return vec2<f32>(dot(kept, share), dot(kept, turn) * line.song.y);
}

// What light makes of a grain of this kind, 0 to 1, in the cover's colour there.
fn grain(along: f32, light: f32, like: f32, glint: f32) -> vec3<f32> {
    let own = pow(ink(along), vec3<f32>(1.25 - 0.25 * light));
    let bright = mix(own, WHITE, clamp(0.04 + 0.46 * light * light * light + 0.5 * glint, 0.0, 1.0));
    return min(bright * (0.40 + 0.68 * light) * (0.82 + 0.32 * like) + 0.4 * glint, WHITE);
}

// How much of a pixel a grain covers that is so far away and so large, both in points.
fn covers(off: f32, wide: f32) -> f32 {
    return 1.0 - smoothstep(0.26, 0.5, off / (wide + 1.0 / line.window.z));
}

@fragment
fn quad_fragment(in: Corner) -> @location(0) vec4<f32> {
    let at = here(in.at);
    let own = ink(line.caret.x / at.long);
    var paint = nothing();
    if at.near > 0.0 {
        let round = exp(-length(vec2<f32>(at.past / 17.0, (at.h - 10.0) / 13.0)));
        paint = lit(paint, own * (0.05 + 0.22 * line.sound.x * line.sound.w) * round * at.near);
    }
    paint = over(paint, WHITE, 0.27 * thin(at.h) * between(at));
    if at.x > -1.0 && at.x < at.long + 1.0 && at.h > -1.0 && at.h < HIGHEST {
        let high = heap(at.x);
        if at.h < high.x + 1.5 {
            let side = line.own.x;
            let middle = vec2<i32>(floor(vec2<f32>(at.x, at.h) / side));
            // What the grains over this pixel are like, the last one on top. The colour is worked out once.
            var much = 0.0;
            var light = 0.0;
            var like = 0.0;
            var glint = 0.0;
            for (var up = -1; up <= 1; up += 1) {
                for (var along = -1; along <= 1; along += 1) {
                    let place = middle + vec2<i32>(along, up);
                    let one = chance(place);
                    let two = fract(one * 61.7);
                    let three = fract(one * 443.3);
                    let lies = (vec2<f32>(place) + 0.5 + 0.8 * (vec2<f32>(two, three) - 0.5)) * side;
                    let top = high.x + high.y * (lies.x - at.x);
                    // Up to the caret, and where the song has been.
                    let there = f32(lies.y > 0.0 && lies.y < top && lies.x > 0.0) * smoothstep(0.0, 0.7, line.caret.x - lies.x);
                    let cover = covers(distance(lies, vec2<f32>(at.x, at.h)), (0.58 + 0.34 * fract(one * 7.31)) * line.own.y) * there;
                    if cover > 0.0 {
                        let u = lies.y / max(top, 0.01);
                        let own_light = clamp(0.10 + 0.52 * pow(u, 1.6) + 0.55 * exp((lies.y - top) / 1.1) + 0.30 * high.y * u - 0.1 * two, 0.0, 1.0);
                        much = mix(much, 1.0, cover);
                        light = mix(light, own_light, cover);
                        like = mix(like, fract(one * 3.17), cover);
                        glint = mix(glint, smoothstep(0.975, 1.0, one), cover);
                    }
                }
            }
            if much > 0.0 {
                paint = over(paint, grain(at.x / at.long, light / much, like / much, glint / much), much);
            }
        }
    }
    return shown(caret(paint, at, own));
}

struct Flying {
    @builtin(position) position: vec4<f32>,
    // How far it is from the grain's middle, in points, and where that is.
    @location(0) off: vec2<f32>,
    @location(1) @interpolate(flat) place: vec2<f32>,
    // How large it is, how much light it gets, and what it is like.
    @location(2) @interpolate(flat) own: vec3<f32>,
}

// One that is in the air. `place`: how far along the line and how far over it; `own`: how much light it gets and what
// it is like, 0 to 1.
@vertex
fn grain_vertex(@builtin(vertex_index) id: u32, @location(0) place: vec2<f32>, @location(1) own: vec2<f32>) -> Flying {
    let wide = (0.58 + 0.34 * fract(own.y * 7.31)) * line.own.y;
    let reach = 0.5 * (wide + 1.0 / line.window.z);
    let off = (vec2<f32>(f32(id & 1u), f32(id >> 1u)) * 2.0 - 1.0) * reach;
    let at = vec2<f32>(line.rect.x, line.base.x) + vec2<f32>(place.x + off.x, -place.y - off.y) * line.window.z;
    return Flying(clip(at), off, place, vec3<f32>(wide, own));
}

@fragment
fn grain_fragment(in: Flying) -> @location(0) vec4<f32> {
    let place = in.place + in.off;
    // It passes behind the caret.
    let cover = covers(length(in.off), in.own.x) * (1.0 - within(beside(place.x - line.caret.x, place.y)));
    let along = in.place.x / (line.rect.z / line.window.z);
    return shown(over(nothing(), grain(along, in.own.y, fract(in.own.z * 3.17), smoothstep(0.975, 1.0, in.own.z)), cover));
}
