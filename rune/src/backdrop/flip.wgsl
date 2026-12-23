// The playing disc as a coin that turns about its upright middle (flip.rs), seen from a little way off.
//
// rect: left, top, width and height of the disc in window pixels.
// window: its size in pixels, how far past the disc's square the coin may reach as a share of that, and 1 where the
//         frame blends in linear light.
// clip: left, top, right and bottom of what may be drawn, in window pixels.
// turn: the cosine and sine of how far round it is, and how much of it is left over the disc.
// shares: how much of each cover's width and height shows.
// ink: the cover's colour.
struct Coin {
    rect: vec4<f32>,
    window: vec4<f32>,
    clip: vec4<f32>,
    turn: vec4<f32>,
    shares: vec4<f32>,
    ink: vec4<f32>,
}

@group(0) @binding(0) var<uniform> coin: Coin;
@group(1) @binding(0) var one: texture_2d<f32>;
@group(1) @binding(1) var smoothing: sampler;
@group(1) @binding(2) var two: texture_2d<f32>;

struct Corner {
    @builtin(position) position: vec4<f32>,
    // In window pixels.
    @location(0) at: vec2<f32>,
}

// How thick it is and how far away the eye, in halves of its width, and how many slices the rim is looked for in.
const THICK: f32 = 0.075;
const EYE: f32 = 5.2;
const SLICES: i32 = 10;

@vertex
fn quad_vertex(@builtin(vertex_index) id: u32) -> Corner {
    let past = coin.rect.zw * coin.window.z;
    let from = max(coin.rect.xy - past, coin.clip.xy);
    let to = max(min(coin.rect.xy + coin.rect.zw + past, coin.clip.zw), from);
    let at = mix(from, to, vec2<f32>(f32(id & 1u), f32(id >> 1u)));
    let clip = at / coin.window.xy * 2.0 - 1.0;
    return Corner(vec4<f32>(clip.x, -clip.y, 0.0, 1.0), at);
}

// Where the line of sight through `p` meets the plane `deep` from the coin's middle along its axis, on that plane.
fn meets(p: vec2<f32>, deep: f32) -> vec2<f32> {
    let across = coin.turn.x;
    let along = coin.turn.y;
    let bent = across - p.x * along / EYE;
    let low = select(bent, select(-0.001, 0.001, bent >= 0.0), abs(bent) < 0.001);
    let u = (p.x * (1.0 - deep * across / EYE) - deep * along) / low;
    return vec2<f32>(u, p.y * (1.0 - (deep * across - u * along) / EYE));
}

// The cover on the side that is seen, at `w` from its middle in halves of its width. As it narrows a pixel covers more of
// it than one look takes in.
fn picture(w: vec2<f32>, front: bool, thin: f32) -> vec3<f32> {
    let share = select(coin.shares.zw, coin.shares.xy, front);
    let step = vec2<f32>((1.0 / max(thin, 0.1) - 1.0) / coin.rect.z * 0.33 * share.x, 0.0);
    let uv = 0.5 + w * 0.5 * share;
    var sum = vec3<f32>(0.0);
    for (var i = -1; i <= 1; i++) {
        let at = uv + step * f32(i);
        // Both are looked at: which one it is may differ from pixel to pixel for all the compiler knows.
        sum += select(textureSampleLevel(two, smoothing, at, 0.0).rgb, textureSampleLevel(one, smoothing, at, 0.0).rgb, front);
    }
    return sum / 3.0;
}

fn glint(away: f32, wide: f32) -> f32 {
    return exp(-away * away / (wide * wide));
}

@fragment
fn quad_fragment(in: Corner) -> @location(0) vec4<f32> {
    let radius = coin.rect.z * 0.5;
    let thin = abs(coin.turn.x);
    let side = select(-1.0, 1.0, coin.turn.x >= 0.0);
    // Lying flat, its face is as large as the disc.
    let p = (in.at - coin.rect.xy - coin.rect.zw * 0.5) / radius * (1.0 - THICK * 0.5 / EYE);
    if abs(p.x) > thin * 1.3 + THICK {
        return vec4<f32>(0.0);
    }
    var found = vec4<f32>(0.0);
    for (var slice = 0; slice <= SLICES; slice++) {
        // From the face that is seen back through its thickness.
        let q = meets(p, side * THICK * (0.5 - f32(slice) / f32(SLICES)));
        let covers = clamp(0.5 - (length(q) - 1.0) * max(thin, 0.1) * radius, 0.0, 1.0);
        if covers <= 0.0 {
            continue;
        }
        var color: vec3<f32>;
        if slice == 0 {
            let sheen = glint(q.x + q.y * 0.35 - coin.turn.y * 2.1 * side, 0.42) * abs(coin.turn.y);
            color = picture(vec2<f32>(q.x * side, q.y), side > 0.0, thin);
            color = color * (0.5 + 0.5 * thin) + sheen * (0.24 + 0.36 * color);
        } else {
            let lit = pow(0.5 + 0.5 * sin(q.y * 9.0 + 1.2), 2.2);
            color = mix(vec3<f32>(0.08, 0.085, 0.1), vec3<f32>(0.8, 0.81, 0.84), lit) * (0.55 + 0.45 * abs(coin.turn.y));
            color = mix(color, color * coin.ink.rgb * 1.6, 0.55);
        }
        found += vec4<f32>(color, 1.0) * covers * (1.0 - found.a);
        if found.a > 0.99 {
            break;
        }
    }
    let grain = fract(52.9829189 * fract(dot(floor(in.position.xy), vec2<f32>(0.06711056, 0.00583715)))) - 0.5;
    var color = clamp(found.rgb / max(found.a, 0.001) + grain * abs(coin.turn.y) / 255.0, vec3<f32>(0.0), vec3<f32>(1.0));
    if coin.window.w > 0.5 {
        color = select(pow((color + 0.055) / 1.055, vec3<f32>(2.4)), color / 12.92, color <= vec3<f32>(0.04045));
    }
    return vec4<f32>(color, 1.0) * found.a * coin.turn.z;
}
