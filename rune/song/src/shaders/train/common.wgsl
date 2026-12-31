// What the train's shaders share beside the prelude: chances, and a few shapes.

const PI: f32 = 3.14159265;
// How wide the marks on the pane and the compartment in it are kept, against their height: for the widest window there is.
const WIDEST: f32 = 2.4;
// The clouds are kept as well: once round the sky and half a unit more at either end, where a look across the seam finds
// its neighbours. How high that sheet is, and how many rows it has to a unit.
const ROUND: f32 = 15.0;
const CLOUDS_HIGH: f32 = 12.0;
const CLOUD_ROWS: f32 = 64.0;

// The prelude's hash of a corner, for one place at a time: whole numbers, which come out the same on
// every graphics card.
fn mixed(a: u32, b: u32) -> u32 {
    var h = (a * 1597334677u) ^ (b * 3812015801u);
    h = (h ^ (h >> 15u)) * 2246822519u;
    return h ^ (h >> 13u);
}

fn part(h: u32) -> f32 {
    return f32(h & 0xffffffu) * (1.0 / 16777216.0);
}

fn hash1(n: f32) -> f32 {
    return part(mixed(bitcast<u32>(n), 77u));
}

fn hash2(p: vec2<f32>) -> f32 {
    let cell = vec2<u32>(vec2<i32>(floor(p)));
    return part(mixed(cell.x, cell.y));
}

fn hash22(p: vec2<f32>) -> vec2<f32> {
    let cell = vec2<u32>(vec2<i32>(floor(p)));
    let h = mixed(cell.x, cell.y);
    return vec2<f32>(part(h), part((h * 2654435761u) ^ (h >> 9u)));
}

fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

fn square(x: f32) -> f32 {
    return x * x;
}

fn bell(x: f32) -> f32 {
    return exp(-x * x);
}

// 1 between two places, with edges so soft.
fn span(x: f32, lo: f32, hi: f32, soft: f32) -> f32 {
    return smoothstep(lo - soft, lo + soft, x) * (1.0 - smoothstep(hi - soft, hi + soft, x));
}

fn cover(p: vec2<f32>, lo: vec2<f32>, hi: vec2<f32>, soft: vec2<f32>) -> f32 {
    return span(p.x, lo.x, hi.x, soft.x) * span(p.y, lo.y, hi.y, soft.y);
}

// The six corners of a card, as two triangles.
fn corner(i: u32) -> vec2<f32> {
    return vec2<f32>(select(-1.0, 1.0, i == 1u || i >= 4u), select(-1.0, 1.0, i == 2u || i == 3u || i == 5u));
}

// How far one is from the middle of the nearest of a row of things.
fn astray(x: f32, each: f32) -> f32 {
    return abs(fract(x / each) - 0.5) * each;
}
