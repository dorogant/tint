// Letters, five dots wide and six tall, and the words that hang over the shops.

const FONT = array<u32, 27>(
    0u, 488177201u, 1025459774u, 520634895u, 1025033790u, 1057964575u, 1057964560u, 520734255u, 589284913u,
    138547332u, 34637358u, 590236209u, 554189343u, 599447089u, 597350001u, 488162862u, 1025047056u, 488166989u,
    1025047121u, 520553534u, 1044516996u, 588826158u, 588818756u, 588961649u, 581046609u, 581046404u, 1042424351u,
);

// Eight of three letters and eight each of four, five and six, five bits a letter: BAR SPA PUB TEA GYM ICE
// ART INN, KINO CAFE TAXI CLUB WINE DELI JAZZ BIKE, HOTEL PIZZA VINYL RADIO BOOKS SUSHI MUSIC PHOTO,
// MARKET BAKERY CINEMA BISTRO GARAGE STUDIO FLOWER OPTICS.
const WORDS = array<u32, 32>(
    18466u, 1555u, 2736u, 1204u, 14119u, 5225u, 21057u, 14793u,
    506155u, 170019u, 319540u, 87427u, 178487u, 307364u, 878634u, 175394u,
    12767720u, 1927472u, 13416758u, 16027698u, 20299234u, 9719475u, 3460781u, 16399632u,
    676710445u, 857910306u, 47364387u, 522865954u, 175163431u, 512906899u, 609992070u, 640995855u,
);

fn dot_at(rows: u32, x: i32, y: i32) -> f32 {
    if x < 0 || x > 4 || y < 0 || y > 5 {
        return 0.0;
    }
    return f32((rows >> u32((5 - y) * 5 + 4 - x)) & 1u);
}

// One letter in its cell, `x` to the right and `y` up from 0 to 1: the dots run into one another as
// a tube of light does.
fn glyph(code: u32, q: vec2<f32>, soft: vec2<f32>) -> f32 {
    let rows = FONT[min(code, 26u)];
    let s = vec2<f32>(q.x * 6.2 - 1.1, (1.0 - q.y) * 7.0 - 1.0);
    let c = vec2<i32>(floor(s));
    let f = s - floor(s);
    let upper = mix(dot_at(rows, c.x, c.y), dot_at(rows, c.x + 1, c.y), f.x);
    let lower = mix(dot_at(rows, c.x, c.y + 1), dot_at(rows, c.x + 1, c.y + 1), f.x);
    let b = min(max(max(soft.x * 6.0, soft.y * 7.0) * 0.8, 0.10), 0.5);
    return smoothstep(0.40 - b * 0.9, 0.40 + b, mix(upper, lower, f.y)) * mix(1.0, 0.8, smoothstep(0.3, 0.6, b));
}

// A word with its middle at 0, a letter 1 wide and 1 tall.
fn spell(word: u32, many: u32, p: vec2<f32>, soft: vec2<f32>) -> f32 {
    let x = p.x + f32(many) * 0.5;
    if x < 0.0 || x >= f32(many) || p.y < 0.0 || p.y > 1.0 {
        return 0.0;
    }
    return glyph((word >> (5u * u32(x))) & 31u, vec2<f32>(fract(x), p.y), soft);
}

// One of about so many letters.
fn some_word(many: f32, chance: f32, p: vec2<f32>, soft: vec2<f32>) -> f32 {
    let long = u32(min(max(many, 3.0), 6.0));
    return spell(WORDS[(long - 3u) * 8u + u32(chance * 7.99)], long, p, soft);
}
