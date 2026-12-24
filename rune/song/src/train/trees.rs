//! The trees beside the line, each grown once and from then on drawn from a picture of it.
//!
//! They grow the way real ones do: limbs reach for points of light scattered through the room their
//! crown has, a twig uses up the light around it, and a limb is as thick as all it carries asks for
//! (space colonization, after Runions, Lane and Prusinkiewicz, 2007). Leaves come last, and every
//! spray of them knows how much sky the ones above leave it. A model of a tree would cost thousands
//! of triangles for every one in sight; a picture costs two, and nobody goes round them on a train.

use std::f64::consts::{PI, TAU};
use std::sync::atomic::{AtomicUsize, Ordering};

use super::dice::{Dice, mix, wander};

/// The kinds, as they are named in `NURSERY`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Tree {
    Oak,
    Oak2,
    Lime,
    Ash,
    Maple,
    Leaning,
    Poplar,
    Poplar2,
    Birch,
    Birch2,
    Birch3,
    Spruce,
    Spruce2,
    Spruce3,
    Pine,
    Pine2,
    Willow,
    Bare,
    Bare2,
    Bush,
    Bush2,
    Bush3,
    /// A wood's edge from far away: whole trees side by side.
    Belt,
    Belt2,
    Belt3,
    /// What grows between the track and the field.
    Verge,
    Verge2,
    Reeds,
    Reeds2,
    Reeds3,
}

impl Tree {
    pub const COUNT: usize = 30;

    /// Where its picture is, and how large a tree it shows.
    pub fn tile(self) -> &'static Tile {
        &TILES[self as usize]
    }

    /// Its leaves' colour.
    pub(crate) fn leaves(self) -> [f64; 3] {
        LEAVES[self as usize]
    }
}

const LEAVES: [[f64; 3]; Tree::COUNT] = [
    [0.050, 0.060, 0.028],
    [0.046, 0.058, 0.026],
    [0.062, 0.078, 0.030],
    [0.060, 0.072, 0.034],
    [0.056, 0.070, 0.030],
    [0.052, 0.062, 0.030],
    [0.050, 0.066, 0.032],
    [0.052, 0.068, 0.030],
    [0.098, 0.100, 0.036],
    [0.090, 0.098, 0.036],
    [0.100, 0.104, 0.040],
    [0.022, 0.036, 0.026],
    [0.024, 0.038, 0.026],
    [0.030, 0.046, 0.030],
    [0.038, 0.052, 0.034],
    [0.036, 0.050, 0.032],
    [0.084, 0.094, 0.042],
    [0.050, 0.050, 0.040],
    [0.060, 0.066, 0.030],
    [0.046, 0.058, 0.028],
    [0.054, 0.064, 0.030],
    [0.050, 0.062, 0.028],
    [0.050, 0.062, 0.029],
    [0.026, 0.040, 0.028],
    [0.054, 0.066, 0.030],
    [0.062, 0.062, 0.036],
    [0.066, 0.063, 0.037],
    [0.078, 0.072, 0.046],
    [0.066, 0.074, 0.040],
    [0.084, 0.074, 0.046],
];

/// A tree's picture: what it shows in metres, and where it lies on the sheet in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tile {
    /// How far its left edge is from the foot, its width, its height and half its depth, in metres.
    pub left: f32,
    pub wide: f32,
    pub tall: f32,
    pub deep: f32,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// The sheet all the pictures lie on.
pub const SHEET: [u32; 2] = [2048, 1792];

/// How each kind is grown, and how many pixels of its picture a metre of it gets.
enum Way {
    Crown(Crown),
    Poplar { tall: f64, wide: f64 },
    Birch { tall: f64, wide: f64, stems: usize },
    Spruce { tall: f64, wide: f64, low: f64, thin: f64 },
    Pine { tall: f64, wide: f64, bare: f64 },
    Willow { tall: f64, wide: f64 },
    Bare { tall: f64, wide: f64, trunk: f64, balls: usize },
    Belt { many: usize, of: &'static [Tree] },
    Bush { tall: f64, wide: f64, stems: usize, leaf: f64, tone: f64, heads: usize },
    Verge { blades: usize, umbels: usize },
    Reeds { tall: f64, wide: f64, many: usize, cats: usize },
}

/// A broad crown on a short trunk.
#[derive(Clone, Copy)]
struct Crown {
    tall: f64,
    wide: f64,
    trunk: f64,
    many: usize,
    size: f64,
    each: usize,
    ragged: f64,
    under: f64,
    leaf: f64,
    tone: f64,
    foot: f64,
    wild: f64,
    up: f64,
    lean: f64,
}

const CROWN: Crown = Crown {
    tall: 12.0,
    wide: 12.0,
    trunk: 2.2,
    many: 24,
    size: 0.37,
    each: 100,
    ragged: 0.11,
    under: -0.72,
    leaf: 0.128,
    tone: 0.22,
    foot: 0.32,
    wild: 0.26,
    up: 0.08,
    lean: 0.0,
};

const NURSERY: [(u32, f64, Way); Tree::COUNT] = {
    use Tree::*;
    [
        (11, 30.0, Way::Crown(Crown { wide: 13.0, ..CROWN })),
        (23, 30.0, Way::Crown(Crown { tall: 13.0, wide: 11.6, trunk: 2.6, size: 0.34, many: 27, ..CROWN })),
        (
            5,
            29.0,
            Way::Crown(Crown { tall: 14.0, wide: 8.8, trunk: 2.0, many: 28, size: 0.40, tone: 0.27, foot: 0.26, ragged: 0.08, under: -0.84, ..CROWN }),
        ),
        (
            37,
            28.0,
            Way::Crown(Crown {
                tall: 14.6,
                wide: 10.4,
                trunk: 3.7,
                many: 19,
                size: 0.33,
                each: 84,
                ragged: 0.17,
                up: 0.2,
                tone: 0.28,
                under: -0.55,
                ..CROWN
            }),
        ),
        (61, 40.0, Way::Crown(Crown { tall: 7.0, wide: 7.0, trunk: 1.5, many: 17, size: 0.44, each: 80, foot: 0.16, leaf: 0.11, ..CROWN })),
        (
            71,
            36.0,
            Way::Crown(Crown { tall: 9.4, wide: 9.0, trunk: 2.3, many: 17, size: 0.38, each: 90, lean: 1.0, ragged: 0.20, wild: 0.34, under: -0.6, ..CROWN }),
        ),
        (3, 23.0, Way::Poplar { tall: 19.5, wide: 4.4 }),
        (8, 25.0, Way::Poplar { tall: 17.0, wide: 3.7 }),
        (4, 30.0, Way::Birch { tall: 13.0, wide: 6.0, stems: 1 }),
        (15, 31.0, Way::Birch { tall: 12.0, wide: 5.2, stems: 2 }),
        (26, 34.0, Way::Birch { tall: 9.5, wide: 4.4, stems: 1 }),
        (2, 26.0, Way::Spruce { tall: 17.5, wide: 6.6, low: 0.8, thin: 1.0 }),
        (9, 28.0, Way::Spruce { tall: 14.0, wide: 5.6, low: 1.6, thin: 0.84 }),
        (14, 34.0, Way::Spruce { tall: 8.0, wide: 4.4, low: 0.25, thin: 1.0 }),
        (6, 26.0, Way::Pine { tall: 16.5, wide: 8.0, bare: 0.56 }),
        (21, 28.0, Way::Pine { tall: 13.6, wide: 7.6, bare: 0.50 }),
        (7, 36.0, Way::Willow { tall: 9.7, wide: 11.0 }),
        (12, 32.0, Way::Bare { tall: 13.2, wide: 10.8, trunk: 2.8, balls: 0 }),
        (19, 28.0, Way::Bare { tall: 15.8, wide: 8.4, trunk: 4.6, balls: 5 }),
        (31, 56.0, Way::Bush { tall: 2.8, wide: 4.2, stems: 9, leaf: 0.092, tone: 0.24, heads: 5 }),
        (44, 62.0, Way::Bush { tall: 2.0, wide: 3.4, stems: 7, leaf: 0.092, tone: 0.30, heads: 4 }),
        (52, 50.0, Way::Bush { tall: 4.2, wide: 3.8, stems: 6, leaf: 0.11, tone: 0.24, heads: 3 }),
        (5, 11.0, Way::Belt { many: 21, of: &[Oak, Oak2, Lime, Ash, Maple] }),
        (8, 11.0, Way::Belt { many: 27, of: &[Spruce, Spruce2, Spruce, Pine, Birch] }),
        (13, 11.0, Way::Belt { many: 15, of: &[Oak2, Ash, Poplar, Maple, Bare, Lime, Maple] }),
        (1, 100.0, Way::Verge { blades: 420, umbels: 15 }),
        (2, 100.0, Way::Verge { blades: 470, umbels: 5 }),
        (3, 78.0, Way::Reeds { tall: 2.5, wide: 7.0, many: 230, cats: 0 }),
        (8, 84.0, Way::Reeds { tall: 1.7, wide: 8.0, many: 190, cats: 14 }),
        (21, 74.0, Way::Reeds { tall: 3.0, wide: 4.4, many: 170, cats: 0 }),
    ]
};

const fn tile(room: [f32; 4], place: [u32; 4]) -> Tile {
    let ([left, wide, tall, deep], [x, y, width, height]) = (room, place);
    Tile { left, wide, tall, deep, x, y, width, height }
}

/// What each of them comes to take once it is grown, written out so that a ride can be laid out
/// before a single tree has grown. They lie on the sheet along shelves, the tallest first.
pub const TILES: [Tile; Tree::COUNT] = [
    tile([-6.933, 14.144, 12.513, 7.199], [1579, 480, 425, 376]),
    tile([-6.300, 12.563, 13.198, 6.777], [10, 480, 377, 396]),
    tile([-5.321, 10.267, 13.540, 5.258], [397, 480, 298, 393]),
    tile([-5.367, 10.675, 15.010, 5.582], [1448, 10, 299, 421]),
    tile([-4.096, 8.262, 7.044, 4.260], [1005, 886, 331, 282]),
    tile([-3.861, 10.134, 9.482, 4.834], [420, 886, 365, 342]),
    tile([-2.715, 5.204, 19.982, 2.702], [10, 10, 120, 460]),
    tile([-2.296, 4.706, 17.176, 2.186], [1075, 10, 118, 430]),
    tile([-3.380, 7.525, 13.074, 3.822], [705, 480, 226, 393]),
    tile([-3.851, 7.607, 12.157, 3.254], [1333, 480, 236, 377]),
    tile([-2.889, 5.873, 9.851, 3.167], [795, 886, 200, 335]),
    tile([-3.268, 7.406, 17.512, 3.455], [140, 10, 193, 456]),
    tile([-3.092, 5.625, 14.012, 3.288], [941, 480, 158, 393]),
    tile([-2.354, 5.104, 8.012, 2.648], [1346, 886, 174, 273]),
    tile([-4.826, 9.001, 16.427, 4.057], [1203, 10, 235, 428]),
    tile([-4.180, 7.608, 13.612, 3.697], [1109, 480, 214, 382]),
    tile([-5.745, 11.107, 9.602, 4.997], [10, 886, 400, 346]),
    tile([-6.281, 12.966, 13.876, 6.623], [343, 10, 415, 445]),
    tile([-5.349, 10.573, 15.602, 5.156], [768, 10, 297, 437]),
    tile([-2.795, 5.223, 2.631, 1.718], [972, 1463, 293, 148]),
    tile([-1.988, 3.986, 2.028, 1.519], [1512, 1650, 248, 126]),
    tile([-2.450, 4.850, 3.539, 1.803], [10, 1463, 243, 177]),
    tile([-30.537, 61.106, 13.312, 10.135], [1275, 1463, 673, 147]),
    tile([-28.946, 58.510, 16.918, 8.078], [1251, 1242, 644, 187]),
    tile([-30.712, 60.093, 18.712, 9.976], [579, 1242, 662, 206]),
    tile([-3.655, 7.317, 1.264, 1.105], [770, 1650, 732, 127]),
    tile([-3.740, 7.499, 1.287, 1.119], [10, 1650, 750, 129]),
    tile([-3.461, 7.162, 2.698, 1.346], [10, 1242, 559, 211]),
    tile([-4.051, 8.317, 1.809, 1.348], [263, 1463, 699, 152]),
    tile([-2.433, 5.048, 3.075, 1.349], [1530, 886, 374, 228]),
];

/// What a spray is made of.
#[derive(Clone, Copy)]
enum Leaf {
    Broad = 0,
    Needles = 1,
    Tuft = 2,
    Hanging = 3,
    Umbel = 4,
}

/// A grown tree, as its picture is drawn.
#[derive(Clone, Debug, Default)]
pub struct Grown {
    /// A piece of a limb: from x, y, z and half its width there; to x, y, z and half its width there;
    /// how light its bark is, the sky at either end, 1 for bark with marks on it.
    pub strokes: Vec<[f32; 12]>,
    /// Leaves about a twig's end: x, y, z, how long a leaf is; which way the twig points and how far
    /// they spread; what they are, how much sky they have, their tone, how many of them are there.
    pub sprays: Vec<[f32; 12]>,
}

/// Grows all of them, side by side on as many threads as the machine has to spare. `None` once
/// nobody waits for them any more.
pub fn grow(gone: &(dyn Fn() -> bool + Sync)) -> Option<Vec<Grown>> {
    let mut grown: Vec<Option<Grown>> = (0..Tree::COUNT).map(|_| None).collect();
    let belt = |kind: usize| matches!(NURSERY[kind].2, Way::Belt { .. });
    let single: Vec<usize> = (0..Tree::COUNT).filter(|&kind| !belt(kind)).collect();
    for (kind, tree) in side_by_side(&single, gone, |kind| one(kind, &[])) {
        grown[kind] = Some(tree);
    }
    if gone() {
        return None;
    }
    let belts: Vec<usize> = (0..Tree::COUNT).filter(|&kind| belt(kind)).collect();
    for (kind, tree) in side_by_side(&belts, gone, |kind| one(kind, &grown)) {
        grown[kind] = Some(tree);
    }
    grown.into_iter().collect()
}

fn side_by_side(kinds: &[usize], gone: &(dyn Fn() -> bool + Sync), make: impl Fn(usize) -> Grown + Sync) -> Vec<(usize, Grown)> {
    // One is left for the window that is waiting.
    let hands = std::thread::available_parallelism().map_or(2, |n| n.get().saturating_sub(1)).max(1).min(8);
    let next = AtomicUsize::new(0);
    let work = || {
        let mut done = Vec::new();
        while let Some(&kind) = kinds.get(next.fetch_add(1, Ordering::Relaxed)) {
            if gone() {
                break;
            }
            done.push((kind, make(kind)));
        }
        done
    };
    std::thread::scope(|scope| {
        let others: Vec<_> = (1..hands).map(|_| scope.spawn(work)).collect();
        let mut done = work();
        for other in others {
            done.extend(other.join().unwrap_or_default());
        }
        done
    })
}

fn one(kind: usize, kin: &[Option<Grown>]) -> Grown {
    let (seed, _, way) = &NURSERY[kind];
    let tree = match *way {
        Way::Crown(how) => crown(*seed, how),
        Way::Poplar { tall, wide } => poplar(*seed, tall, wide),
        Way::Birch { tall, wide, stems } => birch(*seed, tall, wide, stems),
        Way::Spruce { tall, wide, low, thin } => spruce(*seed, tall, wide, low, thin),
        Way::Pine { tall, wide, bare } => pine(*seed, tall, wide, bare),
        Way::Willow { tall, wide } => willow(*seed, tall, wide),
        Way::Bare { tall, wide, trunk, balls } => bare(*seed, tall, wide, trunk, balls),
        Way::Belt { many, of } => return belt(*seed, many, of, kin),
        Way::Bush { tall, wide, stems, leaf, tone, heads } => bush(*seed, tall, wide, stems, leaf, tone, heads),
        Way::Verge { blades, umbels } => verge(*seed, blades, umbels),
        Way::Reeds { tall, wide, many, cats } => reeds(*seed, tall, wide, many, cats),
    };
    Grown {
        strokes: tree.strokes.iter().map(|stroke| stroke.map(|x| x as f32)).collect(),
        sprays: tree.sprays.iter().map(|spray| spray.map(|x| x as f32)).collect(),
    }
}

type Spot = [f64; 3];

fn length(v: Spot) -> f64 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

/// Its length, or 1 if it has none.
fn some(length: f64) -> f64 {
    if length == 0.0 { 1.0 } else { length }
}

fn less(a: Spot, b: Spot) -> Spot {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn between(a: Spot, b: Spot, share: f64) -> Spot {
    [mix(a[0], b[0], share), mix(a[1], b[1], share), mix(a[2], b[2], share)]
}

/// The room a crown has.
struct Room {
    low: f64,
    high: f64,
    wide: f64,
    many: usize,
    size: f64,
    each: usize,
    under: f64,
    ragged: f64,
    x: f64,
}

/// How limbs reach for the light: how far a step takes them, how far they see, how near they have to
/// come to use it up, how much they strive upwards and how wildly they go.
struct Reach {
    step: f64,
    sees: f64,
    uses: f64,
    up: f64,
    wild: f64,
    /// The first node that may put out a limb.
    first: usize,
}

struct Twigs {
    many: usize,
    long: f64,
    thin: f64,
    up: f64,
    wild: f64,
    twice: usize,
}

struct Leaves {
    size: f64,
    spread: f64,
    thin: f64,
    kind: Leaf,
    tone: f64,
    above: f64,
    of: f64,
}

struct Sapling {
    dice: Dice,
    at: Vec<Spot>,
    /// The node each grew from.
    from: Vec<Option<u32>>,
    thick: Vec<f32>,
    strokes: Vec<[f64; 12]>,
    sprays: Vec<[f64; 12]>,
}

impl Sapling {
    fn new(seed: u32) -> Sapling {
        Sapling { dice: Dice::new(seed), at: Vec::new(), from: Vec::new(), thick: Vec::new(), strokes: Vec::new(), sprays: Vec::new() }
    }

    fn node(&mut self, at: Spot, from: Option<usize>) -> usize {
        self.at.push(at);
        self.from.push(from.map(|from| from as u32));
        self.at.len() - 1
    }

    /// A trunk along these places, with a node every `step`.
    fn stem(&mut self, way: &[Spot], step: f64) {
        let mut last = self.node(way[0], None);
        for pair in way.windows(2) {
            let many = (length(less(pair[1], pair[0])) / step).round().max(1.0) as usize;
            for k in 1..=many {
                last = self.node(between(pair[0], pair[1], k as f64 / many as f64), Some(last));
            }
        }
    }

    /// Somewhere on a ball.
    fn ball(&mut self) -> Spot {
        let up = self.dice.range(-1.0, 1.0);
        let (sine, cosine) = self.dice.range(0.0, TAU).sin_cos();
        let wide = (1.0 - up * up).sqrt();
        [cosine * wide, up, sine * wide]
    }

    /// The ends of a crown's boughs, as balls all over an egg, with the light in them, most of it outside.
    fn boughs(&mut self, room: Room) -> Vec<Spot> {
        let mut light = Vec::with_capacity(room.many * room.each);
        let (middle, tall, wide) = ((room.low + room.high) / 2.0, (room.high - room.low) / 2.0, room.wide / 2.0);
        for i in 0..room.many {
            let v = 1.0 - (i as f64 + 0.5) / room.many as f64 * (1.0 - room.under);
            let turn = i as f64 * 2.39996 + self.dice.range(-0.45, 0.45);
            let ring = (1.0 - v * v).max(0.0).sqrt();
            let size = room.size * self.dice.range(0.70, 1.28);
            let out = 1.0 - size * 0.72 + self.dice.range(-room.ragged, room.ragged);
            let radius = size * wide.min(tall * 1.1);
            let c = [room.x + turn.cos() * ring * wide * out, middle + v * tall * out, turn.sin() * ring * wide * out];
            for _ in 0..room.each {
                let mut q = self.ball();
                if q[1] < -0.25 {
                    q[1] *= -0.7;
                }
                let l = radius * (0.24 + 0.76 * self.dice.next()).sqrt();
                light.push([c[0] + q[0] * l, c[1] + (q[1] - 0.25) * l * 0.80, c[2] + q[2] * l]);
            }
        }
        light
    }

    /// Limbs reach for the light, a step at a time, from whatever node is nearest to it; what a twig
    /// comes close to is used up.
    fn reach(&mut self, light: &[Spot], how: Reach) {
        const ROUNDS: usize = 90;
        let mut least = f64::INFINITY;
        for at in &self.at[how.first..] {
            for spot in light {
                least = least.min(length(less(*spot, *at)));
            }
        }
        let sees = how.sees.max(least + 1.2);
        // Side by side, for the machine to go through several at once: this is what growing costs.
        let [xs, ys, zs] = [0, 1, 2].map(|axis| light.iter().map(|spot| spot[axis]).collect::<Vec<f64>>());
        let mut near = vec![u32::MAX; light.len()];
        // The square of the way to the nearest node; below 0 for light that is used up.
        let mut dist = vec![(sees * sees) as f32; light.len()];
        let mut kid: Vec<Option<u32>> = Vec::new();
        let mut slot: Vec<u32> = Vec::new();
        let mut fresh = how.first;
        for _ in 0..ROUNDS {
            let many = self.at.len();
            for node in fresh..many {
                let [x, y, z] = self.at[node];
                for (((dist, near), lx), (ly, lz)) in dist.iter_mut().zip(&mut near).zip(&xs).zip(ys.iter().zip(&zs)) {
                    let (a, b, c) = (lx - x, ly - y, lz - z);
                    let q = a * a + b * b + c * c;
                    let closer = q < f64::from(*dist);
                    *dist = if closer { q as f32 } else { *dist };
                    *near = if closer { node as u32 } else { *near };
                }
            }
            fresh = many;
            // Who is pulled, in the order they are found, which way, and by which light.
            let mut pulled: Vec<(usize, Spot, Vec<usize>)> = Vec::new();
            slot.clear();
            slot.resize(many, u32::MAX);
            for i in 0..light.len() {
                if dist[i] < 0.0 || near[i] == u32::MAX {
                    continue;
                }
                if f64::from(dist[i]) < how.uses * how.uses {
                    dist[i] = -1.0;
                    continue;
                }
                let node = near[i] as usize;
                let far = f64::from(dist[i]).sqrt();
                if slot[node] == u32::MAX {
                    slot[node] = pulled.len() as u32;
                    pulled.push((node, [0.0; 3], Vec::new()));
                }
                let (_, pull, by) = &mut pulled[slot[node] as usize];
                for axis in 0..3 {
                    pull[axis] += (light[i][axis] - self.at[node][axis]) / far;
                }
                by.push(i);
            }
            if pulled.is_empty() {
                break;
            }
            kid.resize(many, None);
            for (node, pull, by) in pulled {
                let l = some(length(pull));
                let x = pull[0] / l + how.wild * self.dice.range(-1.0, 1.0);
                let y = pull[1] / l + how.up + how.wild * self.dice.range(-1.0, 1.0);
                let z = pull[2] / l + how.wild * self.dice.range(-1.0, 1.0);
                let m = how.step / some(length([x, y, z]));
                let from = self.at[node];
                let to = [from[0] + x * m, from[1] + y * m, from[2] + z * m];
                // It would only grow the same twig once more: that light can't be reached from here.
                if let Some(last) = kid[node] {
                    let way = length(less(self.at[last as usize], to));
                    if way * way < (how.step * 0.4) * (how.step * 0.4) {
                        for i in by {
                            dist[i] = -1.0;
                        }
                        continue;
                    }
                }
                kid[node] = Some(self.node(to, Some(node)) as u32);
            }
        }
    }

    /// Twigs of their own accord, off every node that carries little.
    fn sprout(&mut self, how: Twigs) {
        for j in 1..self.at.len() {
            let Some(p) = self.from[j] else { continue };
            if f64::from(self.thick[j]) > how.thin {
                continue;
            }
            for _ in 0..how.many {
                if self.dice.next() < 0.18 {
                    continue;
                }
                let q = self.ball();
                let (at, way) = (self.at[j], less(self.at[j], self.at[p as usize]));
                let l = some(length(way));
                let way = [way[0] / l + q[0] * how.wild, way[1] / l + q[1] * how.wild + how.up, way[2] / l + q[2] * how.wild];
                let l = how.long * self.dice.range(0.6, 1.35) / some(length(way));
                let end = [at[0] + way[0] * l, at[1] + way[1] * l, at[2] + way[2] * l];
                let e = self.node(end, Some(j));
                for _ in 0..how.twice {
                    let w = self.ball();
                    let on = [
                        end[0] + (way[0] * 0.7 + w[0] * 0.8) * l * 0.6,
                        end[1] + (way[1] * 0.7 + w[1] * 0.8 + 0.2) * l * 0.6,
                        end[2] + (way[2] * 0.7 + w[2] * 0.8) * l * 0.6,
                    ];
                    self.node(on, Some(e));
                }
            }
        }
    }

    /// A limb's girth is the sum of what it carries, as Leonardo had it.
    fn thicken(&mut self, tip: f64, power: f64, foot: f64) {
        let many = self.at.len();
        let mut thick = vec![0.0_f32; many];
        for j in (0..many).rev() {
            thick[j] = if thick[j] > 0.0 { f64::from(thick[j]).powf(1.0 / power) as f32 } else { tip as f32 };
            if let Some(p) = self.from[j] {
                thick[p as usize] = (f64::from(thick[p as usize]) + f64::from(thick[j]).powf(power)) as f32;
            }
        }
        if foot > 0.0 {
            let most = (0..many).filter(|&j| self.from[j].is_none()).fold(tip * 3.0, |most, j| most.max(f64::from(thick[j])));
            for thick in &mut thick {
                let now = f64::from(*thick);
                *thick = mix(now, now * foot / most, unit((now - tip * 2.0) / (most - tip * 2.0))) as f32;
            }
        }
        self.thick = thick;
    }

    /// The strokes the wood is drawn with. bark: 0.55 is dark, 1 white; `pale` is what it is from
    /// three metres above `low`.
    fn wood(&mut self, bark: f64, pale: f64, low: f64, flare: f64) {
        for j in 1..self.at.len() {
            let Some(p) = self.from[j] else { continue };
            let (a, b, thick) = (self.at[p as usize], self.at[j], f64::from(self.thick[j]));
            let foot = |y: f64| 1.0 + (flare - 1.0) * (-y / 0.35).exp();
            let start = f64::from(self.thick[p as usize]).min(thick * 1.22 + 0.003) * foot(a[1]);
            let marks = if thick > 0.05 { 1.0 } else { 0.0 };
            self.strokes.push([a[0], a[1], a[2], start, b[0], b[1], b[2], thick * foot(b[1]), mix(bark, pale, unit((a[1] - low) / 3.0)), 1.0, 1.0, marks]);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn spray(&mut self, at: Spot, size: f64, way: Spot, spread: f64, kind: Leaf, tone: f64, share: f64) {
        self.sprays.push([at[0], at[1], at[2], size, way[0], way[1], way[2], spread, f64::from(kind as u8), 1.0, tone, share]);
    }

    /// Leaves at the end of every twig that is thin enough.
    fn leaf(&mut self, how: Leaves) {
        for j in 1..self.at.len() {
            let Some(p) = self.from[j] else { continue };
            // Every twig takes its chance, though all of them have leaves: the sketch the trees were chosen in rolls here.
            if f64::from(self.thick[j]) > how.thin || self.at[j][1] < how.above || self.dice.next() > 1.0 {
                continue;
            }
            let way = less(self.at[j], self.at[p as usize]);
            let l = some(length(way));
            let spread = how.spread * self.dice.range(0.8, 1.2);
            let tone = (how.tone + self.dice.range(-0.12, 0.12)).max(0.02).min(0.44);
            self.spray(self.at[j], how.size, way.map(|x| x / l), spread, how.kind, tone, how.of);
        }
    }

    /// How much sky each spray and limb still has: straight up and slantwise through all the leaves in
    /// the way. `dense`: how much of it a leaf takes; `cell`: how finely the room is told apart.
    fn shade(mut self, dense: f64, cell: f64) -> Sapling {
        if self.sprays.is_empty() {
            for stroke in &mut self.strokes {
                (stroke[9], stroke[10]) = (0.62, 0.62);
            }
            return self;
        }
        let (mut low, mut high) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for spray in &self.sprays {
            for axis in 0..3 {
                low[axis] = low[axis].min(spray[axis]);
                high[axis] = high[axis].max(spray[axis]);
            }
        }
        let size: [i64; 3] = std::array::from_fn(|axis| ((high[axis] - low[axis]) / cell).ceil() as i64 + 1);
        let of = |at: Spot| -> Option<usize> {
            let place: [i64; 3] = std::array::from_fn(|axis| ((at[axis] - low[axis]) / cell).floor() as i64);
            let inside = (0..3).all(|axis| (0..size[axis]).contains(&place[axis]));
            inside.then(|| ((place[1] * size[2] + place[2]) * size[0] + place[0]) as usize)
        };
        let mut leaves = vec![0.0_f64; (size[0] * size[1] * size[2]) as usize];
        for spray in &self.sprays {
            if let Some(cell) = of([spray[0], spray[1], spray[2]]) {
                leaves[cell] += 1.0;
            }
        }
        let ways: [([f64; 3], f64); 7] = std::array::from_fn(|i| {
            if i == 0 {
                return ([0.0, 1.0, 0.0], 0.28);
            }
            let (sine, cosine) = ((i - 1) as f64 * TAU / 6.0 + 0.3).sin_cos();
            ([cosine * 0.78, 0.62, sine * 0.78], 0.12)
        });
        let sky = |at: Spot| -> f64 {
            ways.iter()
                .map(|(way, share)| {
                    let mut met = 0.0;
                    for step in 0..14 {
                        let l = (0.7 + f64::from(step)) * cell;
                        let there = [at[0] + way[0] * l, at[1] + way[1] * l, at[2] + way[2] * l];
                        match of(there) {
                            Some(cell) => met += leaves[cell],
                            None if there[1] > high[1] => break,
                            None => {}
                        }
                    }
                    share * (-dense * met).exp()
                })
                .sum()
        };
        for spray in &mut self.sprays {
            spray[9] = sky([spray[0], spray[1], spray[2]]);
        }
        for stroke in &mut self.strokes {
            stroke[9] = 0.10 + 0.75 * sky([stroke[0], stroke[1], stroke[2]]);
            stroke[10] = 0.10 + 0.75 * sky([stroke[4], stroke[5], stroke[6]]);
        }
        self
    }
}

fn unit(x: f64) -> f64 {
    x.max(0.0).min(1.0)
}

/// A broad crown on a short trunk: oaks, limes, maples by the figures.
fn crown(seed: u32, how: Crown) -> Sapling {
    let mut t = Sapling::new(seed);
    let top = how.lean + t.dice.range(-0.12, 0.12);
    t.stem(&[[0.0; 3], [how.lean * 0.4, how.trunk * 0.55, 0.05], [top, how.trunk, 0.0]], 0.4);
    let light = t.boughs(Room {
        low: how.trunk * 0.80,
        high: how.tall,
        wide: how.wide,
        many: how.many,
        size: how.size,
        each: how.each,
        under: how.under,
        ragged: how.ragged,
        x: how.lean,
    });
    t.reach(&light, Reach { step: 0.36, sees: 4.5, uses: 0.54, up: how.up, wild: how.wild, first: 0 });
    t.thicken(0.010, 2.35, 0.0);
    t.sprout(Twigs { many: 2, long: 0.30, thin: 0.024, up: 0.2, wild: 0.9, twice: 0 });
    t.thicken(0.0085, 2.35, how.foot);
    t.wood(0.60, 0.60, 0.0, 1.5);
    t.leaf(Leaves { size: how.leaf, spread: 0.34, thin: 0.0150, kind: Leaf::Broad, tone: how.tone, above: 0.0, of: 1.0 });
    t.shade(0.155, 0.6)
}

fn poplar(seed: u32, tall: f64, wide: f64) -> Sapling {
    let mut t = Sapling::new(seed);
    t.stem(&[[0.0; 3], [0.1, tall * 0.3, 0.0], [-0.1, tall * 0.7, 0.05], [0.0, tall * 0.95, 0.0]], 0.5);
    let light: Vec<Spot> = (0..2700)
        .map(|_| {
            let v = t.dice.next().powf(1.05);
            let y = mix(1.2, tall, v);
            let r = wide / 2.0
                * (0.55 + 2.2 * v).min(1.0)
                * (1.0 - ((v - 0.38) / 0.62).max(0.0).powf(1.7)).max(0.04)
                * (0.74 + 0.46 * wander(y * 0.9 + 40.0, i64::from(seed)));
            let a = t.dice.range(0.0, TAU);
            let q = r * (0.35 + 0.65 * t.dice.next()).powf(0.6);
            [a.cos() * q, y, a.sin() * q]
        })
        .collect();
    t.reach(&light, Reach { step: 0.42, sees: 2.6, uses: 0.52, up: 0.95, wild: 0.16, first: 0 });
    t.thicken(0.010, 2.35, 0.0);
    t.sprout(Twigs { many: 2, long: 0.27, thin: 0.024, up: 0.8, wild: 0.55, twice: 0 });
    t.thicken(0.0085, 2.35, 0.30);
    t.wood(0.62, 0.62, 0.0, 1.5);
    t.leaf(Leaves { size: 0.118, spread: 0.28, thin: 0.0150, kind: Leaf::Broad, tone: 0.25, above: 0.0, of: 1.0 });
    t.shade(0.12, 0.6)
}

/// Pale stems, limbs that climb, and long fine twigs that hang from their ends.
fn birch(seed: u32, tall: f64, wide: f64, stems: usize) -> Sapling {
    let mut t = Sapling::new(seed);
    let mut tops = Vec::new();
    for s in 0..stems {
        let l = if stems > 1 { (s as f64 - (stems as f64 - 1.0) / 2.0) * 1.5 } else { 0.0 };
        let h = tall * if s > 0 { 0.86 } else { 1.0 };
        let (b, s) = (t.dice.range(-0.3, 0.3), s as f64);
        tops.push((l, h));
        t.stem(&[[l * 0.12, 0.0, s * 0.2], [l * 0.4 + b * 0.5, h * 0.3, s * 0.3], [l * 0.8 + b, h * 0.62, s * 0.3], [l + b * 0.6, h * 0.97, s * 0.2]], 0.4);
    }
    let mut light: Vec<Spot> = Vec::new();
    for (l, h) in tops {
        for _ in 0..620 / stems + 200 {
            let v = t.dice.next().powf(0.8);
            let y = mix(h * 0.28, h * 0.98, v);
            let r = wide / 2.0 * (PI * unit(0.22 + 0.80 * v)).sin().max(0.0).powf(0.8) * (0.7 + 0.5 * wander(y * 1.1, i64::from(seed) + 5)) + 0.25;
            let a = t.dice.range(0.0, TAU);
            let q = r * (0.2 + 0.8 * t.dice.next()).sqrt();
            light.push([l + a.cos() * q, y, a.sin() * q]);
        }
    }
    t.reach(&light, Reach { step: 0.34, sees: 3.0, uses: 0.56, up: 0.62, wild: 0.16, first: 0 });
    t.thicken(0.010, 2.35, 0.0);
    t.sprout(Twigs { many: 1, long: 0.30, thin: 0.02, up: 0.1, wild: 0.8, twice: 0 });
    t.thicken(0.0065, 2.4, 0.0);
    let mut ends = Vec::new();
    for j in 1..t.at.len() {
        if f64::from(t.thick[j]) < 0.0085 && t.dice.next() < 0.30 {
            ends.push(j);
        }
    }
    t.leaf(Leaves { size: 0.082, spread: 0.27, thin: 0.0105, kind: Leaf::Broad, tone: 0.30, above: 0.0, of: 0.8 });
    for end in ends {
        let mut at = t.at[end];
        let out = some(at[0].hypot(at[2]));
        let long = t.dice.range(0.35, 1.5);
        let mut way = [at[0] / out * 0.55 + t.dice.range(-0.4, 0.4), 0.1, 0.0];
        way[2] = at[2] / out * 0.55 + t.dice.range(-0.4, 0.4);
        let mut last = end;
        for _ in 0..(long / 0.22).ceil() as usize {
            way = [way[0] * 0.80, way[1] - 0.32, way[2] * 0.80];
            let m = 0.22 / length(way);
            if at[1] + way[1] * m < 1.2 {
                break;
            }
            let next = [at[0] + way[0] * m, at[1] + way[1] * m, at[2] + way[2] * m];
            last = t.node(next, Some(last));
            let tone = 0.31 + t.dice.range(-0.08, 0.08);
            t.spray(at, 0.080, way.map(|x| x * m / 0.22), 0.24, Leaf::Hanging, tone, 0.55);
            at = next;
        }
    }
    t.thicken(0.0048, 2.5, 0.135 / (stems as f64).sqrt());
    t.wood(0.70, 0.97, 0.3, 1.35);
    t.shade(0.085, 0.6)
}

/// Whorls of boughs up a straight trunk, each sagging and then lifting its tip, hung with twigs.
fn spruce(seed: u32, tall: f64, wide: f64, low: f64, thin: f64) -> Sapling {
    let mut t = Sapling::new(seed);
    t.stem(&[[0.0; 3], [0.06, tall * 0.5, 0.0], [0.0, tall, 0.0]], 0.5);
    t.thick = t.at.iter().map(|at| (tall * 0.013 * (1.0 - at[1] / tall).max(0.0).powf(0.9)).max(0.012) as f32).collect();
    t.wood(0.58, 0.58, 0.0, 1.3);
    let mut y = low;
    while y < tall - 0.35 {
        let v = 1.0 - y / tall;
        let many = (mix(3.0, 6.4, v.sqrt()) * thin * t.dice.range(0.8, 1.2)).round() as usize;
        let first = t.dice.range(0.0, TAU);
        for i in 0..many {
            let a = first + (i as f64 + t.dice.range(-0.4, 0.4)) * TAU / many as f64;
            let (sine, cosine) = a.sin_cos();
            let side = 0.62 + 0.62 * wander(y * 0.55 + cosine * 1.7 + 30.0, i64::from(seed));
            let grown = if t.dice.next() < 0.16 { t.dice.range(0.35, 0.65) } else { t.dice.range(0.78, 1.10) };
            let long = wide / 2.0 * (v.powf(0.92) * 1.12).min(1.0) * side * grown + 0.02;
            let rise = mix(0.95, -0.34, (v * 1.8).min(1.0)) + t.dice.range(-0.10, 0.10);
            let parts = (long / 0.28).round().max(2.0);
            let (thick, full) = (0.010 + 0.009 * long, (0.07 + long / 1.7).min(1.0));
            let mut p = [0.0, y, 0.0];
            for k in 1..=parts as usize {
                let u = k as f64 / parts;
                let bend = rise * (0.35 + u).min(1.0) * u - 0.24 * v * (u * PI * 0.8).sin() + 0.17 * v * u * u * u;
                let q = [cosine * long * u, y + long * bend, sine * long * u];
                let (start, end) = (thick * (1.15 - u + 1.0 / parts), thick * (1.1 - u));
                t.strokes.push([p[0], p[1], p[2], start, q[0], q[1], q[2], end, 0.57, 1.0, 1.0, 0.0]);
                // Twigs to both sides, shorter towards the tip; the older the bough, the more they hang.
                for w in [-1.0, 1.0] {
                    for back in [0.0, 0.5] {
                        if t.dice.next() < 0.08 {
                            continue;
                        }
                        let f = u - back / parts;
                        let l = (0.07 + 0.50 * (1.0 - f).max(0.0).powf(0.75)) * full * t.dice.range(0.55, 1.35);
                        let out = t.dice.range(0.45, 0.85);
                        let hang = -0.15 - 0.85 * v * t.dice.next();
                        let tone = (0.15 + 0.13 * f + t.dice.range(-0.06, 0.06)).max(0.02).min(0.44);
                        let way = [cosine * out - sine * w * 0.75, hang, sine * out + cosine * w * 0.75];
                        t.spray(between(p, q, 1.0 - back), 0.085, way, l, Leaf::Needles, tone, 0.9);
                    }
                }
                p = q;
            }
            t.spray(p, 0.06, [cosine, 0.15, sine], 0.13 * full + 0.04, Leaf::Needles, 0.30, 0.6);
        }
        y += mix(0.32, 0.20, y / tall) * t.dice.range(0.7, 1.3);
    }
    t.spray([0.0, tall - 0.62, 0.0], 0.035, [0.0, 1.0, 0.0], 0.62, Leaf::Needles, 0.28, 0.6);
    t.shade(0.055, 0.5)
}

/// It lost its lower limbs long ago: a long bare trunk and plates of needles.
fn pine(seed: u32, tall: f64, wide: f64, bare: f64) -> Sapling {
    const PLATES: usize = 17;
    let mut t = Sapling::new(seed);
    let b = t.dice.range(-0.5, 0.5);
    t.stem(&[[0.0; 3], [b * 0.5, tall * 0.3, 0.0], [b, tall * 0.62, 0.1], [b * 0.5, tall * 0.90, 0.0]], 0.45);
    let trunk = t.at.len() as f64;
    let mut light: Vec<Spot> = Vec::with_capacity(PLATES * 105);
    for i in 0..PLATES {
        let v = (i as f64 + 0.5) / PLATES as f64;
        let a = i as f64 * 2.4 + t.dice.range(-0.4, 0.4);
        let y = mix(tall * bare, tall * 0.97, v.powf(0.9));
        let out = wide / 2.0 * (PI * (0.20 + 0.66 * v)).sin().powf(0.8) * t.dice.range(0.38, 0.80) * if v > 0.9 { 0.25 } else { 1.0 };
        let r = t.dice.range(1.15, 1.95) * (1.0 - 0.22 * v);
        let c = [b * 0.7 + a.cos() * out, y, a.sin() * out];
        for _ in 0..105 {
            let mut q = t.ball();
            if q[1] < -0.2 {
                q[1] *= -0.6;
            }
            let l = t.dice.next().cbrt();
            light.push([c[0] + q[0] * r * l, c[1] + (q[1] - 0.2) * r * 0.52 * l, c[2] + q[2] * r * l]);
        }
    }
    t.reach(&light, Reach { step: 0.33, sees: 3.4, uses: 0.43, up: 0.16, wild: 0.30, first: (trunk * 0.50) as usize });
    t.thicken(0.010, 2.35, 0.0);
    t.sprout(Twigs { many: 2, long: 0.22, thin: 0.022, up: 0.6, wild: 0.9, twice: 0 });
    // The stumps of the limbs it lost.
    for _ in 0..9 {
        let j = (trunk * t.dice.range(0.18, 0.55)) as usize;
        let a = t.dice.range(0.0, TAU);
        let l = t.dice.range(0.3, 1.1);
        let (foot, mut last) = (t.at[j], j);
        for q in 1..4 {
            let q = f64::from(q);
            last = t.node([foot[0] + a.cos() * l * q / 3.0, foot[1] + 0.12 * q - 0.05 * q * q, foot[2] + a.sin() * l * q / 3.0], Some(last));
        }
    }
    t.thicken(0.011, 2.4, 0.21);
    t.wood(0.60, 0.76, tall * 0.22, 1.4);
    t.leaf(Leaves { size: 0.19, spread: 0.1, thin: 0.0165, kind: Leaf::Tuft, tone: 0.23, above: tall * (bare - 0.10), of: 1.0 });
    t.shade(0.075, 0.5)
}

/// Long strands from a wide dome down to the water.
fn willow(seed: u32, tall: f64, wide: f64) -> Sapling {
    let mut t = Sapling::new(seed);
    t.stem(&[[0.0; 3], [0.2, 1.1, 0.0], [0.1, 1.9, 0.1]], 0.4);
    let light = t.boughs(Room { low: 2.6, high: tall, wide: wide * 0.82, many: 15, size: 0.34, each: 60, under: -0.05, ragged: 0.10, x: 0.0 });
    t.reach(&light, Reach { step: 0.40, sees: 4.5, uses: 0.74, up: 0.14, wild: 0.28, first: 0 });
    t.thicken(0.010, 2.35, 0.0);
    for j in 1..t.at.len() {
        if f64::from(t.thick[j]) > 0.0150 || t.dice.next() > 0.92 {
            continue;
        }
        let mut at = t.at[j];
        let out = some(at[0].hypot(at[2]));
        let falls = if t.dice.next() < 0.3 { t.dice.range(0.45, 0.85) } else { t.dice.range(0.05, 0.60) };
        let end = (at[1] * falls + (1.0 - out / wide * 2.0) * 1.4).max(0.35);
        let mut way = [at[0] / out * 0.8 + t.dice.range(-0.4, 0.4), 0.35, 0.0];
        way[2] = at[2] / out * 0.8 + t.dice.range(-0.4, 0.4);
        let mut last = j;
        for _ in 0..30 {
            if at[1] <= end {
                break;
            }
            way = [way[0] * 0.76 + t.dice.range(-0.05, 0.05), way[1] - 0.42, way[2] * 0.76];
            let m = 0.30 / length(way);
            let next = [at[0] + way[0] * m, at[1] + way[1] * m, at[2] + way[2] * m];
            last = t.node(next, Some(last));
            let tone = 0.29 + t.dice.range(-0.09, 0.09);
            t.spray(at, 0.135, way.map(|x| x * m / 0.3), 0.33, Leaf::Hanging, tone, 0.62);
            at = next;
        }
    }
    t.thicken(0.005, 2.6, 0.36);
    t.wood(0.60, 0.60, 0.0, 1.5);
    t.shade(0.040, 0.6)
}

/// No leaves on it: all of its twigs against the sky, and now and then a ball of mistletoe.
fn bare(seed: u32, tall: f64, wide: f64, trunk: f64, balls: usize) -> Sapling {
    let mut t = Sapling::new(seed);
    t.stem(&[[0.0; 3], [0.1, trunk * 0.6, 0.0], [0.0, trunk, 0.0]], 0.4);
    let light = t.boughs(Room { low: trunk, high: tall, wide, many: 24, size: 0.36, each: 92, under: -0.62, ragged: 0.12, x: 0.0 });
    t.reach(&light, Reach { step: 0.34, sees: 4.5, uses: 0.50, up: 0.22, wild: 0.24, first: 0 });
    t.thicken(0.010, 2.35, 0.0);
    t.sprout(Twigs { many: 2, long: 0.40, thin: 0.020, up: 0.35, wild: 0.7, twice: 2 });
    t.thicken(0.0052, 2.3, 0.27);
    t.wood(0.60, 0.60, 0.0, 1.5);
    let many = t.at.len() as f64;
    for _ in 0..balls {
        let mut j = 0;
        for _ in 0..200 {
            if j > 0 && t.thick[j] <= 0.05 && t.at[j][1] >= tall * 0.45 {
                break;
            }
            j = t.dice.range(many * 0.2, many * 0.7) as usize;
        }
        let (middle, size) = (t.at[j], t.dice.range(0.32, 0.58));
        for _ in 0..46 {
            let b = t.ball();
            let l = size * t.dice.next().powf(0.4);
            t.spray([middle[0] + b[0] * l, middle[1] + b[1] * l, middle[2] + b[2] * l], 0.09, b, 0.14, Leaf::Broad, 0.28, 1.0);
        }
    }
    t.shade(0.12, 0.6)
}

/// Whole trees side by side, some behind the others, a third of their leaves made larger.
fn belt(seed: u32, many: usize, of: &[Tree], kin: &[Option<Grown>]) -> Grown {
    const WIDE: f64 = 66.0;
    let (mut dice, mut belt) = (Dice::new(seed), Grown::default());
    for i in 0..many {
        let kind = of[(dice.next() * of.len() as f64) as usize];
        let k = dice.range(0.62, 1.0);
        let m = if dice.next() > 0.5 { k } else { -k };
        let x = ((i as f64 + 0.5 + dice.range(-0.4, 0.4)) / many as f64 - 0.5) * (WIDE - 10.0);
        let z = if i % 3 > 0 { dice.range(-5.0, 0.0) } else { dice.range(1.0, 5.0) };
        let Some(Some(tree)) = kin.get(kind as usize) else { continue };
        let dim = if z > 0.0 { 1.0 } else { 0.8 };
        let one = if tree.sprays.len() > 4000 { 7 } else { 3 };
        let first = (dice.next() * one as f64) as usize;
        let (k, m, x, z) = (k as f32, m as f32, x as f32, z as f32);
        belt.strokes.extend(tree.strokes.iter().filter(|w| w[3] >= 0.03).map(|w| {
            [w[0] * m + x, w[1] * k, w[2] * k + z, w[3] * k, w[4] * m + x, w[5] * k, w[6] * k + z, w[7] * k, w[8], w[9] * dim, w[10] * dim, 0.0]
        }));
        let wide = if one > 3 { 1.5 } else { 1.25 };
        belt.sprays.extend(tree.sprays.iter().skip(first).step_by(one).map(|w| {
            [w[0] * m + x, w[1] * k, w[2] * k + z, w[3] * k * 1.7, w[4] * m.signum(), w[5], w[6], w[7] * k * wide, w[8], w[9] * dim, w[10], w[11]]
        }));
    }
    belt
}

/// Many thin stems from the ground.
fn bush(seed: u32, tall: f64, wide: f64, stems: usize, leaf: f64, tone: f64, heads: usize) -> Sapling {
    let mut t = Sapling::new(seed);
    let tops: Vec<Spot> = (0..heads)
        .map(|i| {
            let x = (i as f64 + 0.5 + t.dice.range(-0.3, 0.3)) / heads as f64 * 2.0 - 1.0;
            [x, t.dice.range(0.68, 1.0), t.dice.range(-0.5, 0.5)]
        })
        .collect();
    for i in 0..stems {
        let x = (i as f64 - (stems as f64 - 1.0) / 2.0) / stems as f64 * wide * 0.72 + t.dice.range(-0.15, 0.15);
        let z = t.dice.range(-0.5, 0.5);
        let up = [x * 1.08 + t.dice.range(-0.1, 0.1), tall * 0.16, z * 1.1];
        t.stem(&[[x, 0.0, z], up], 0.2);
    }
    let mut light: Vec<Spot> = Vec::new();
    for [x, h, z] in tops {
        let top = tall * h * (1.0 - (x * 0.82) * (x * 0.82)).max(0.12).sqrt();
        for _ in 0..1100_usize.div_ceil(heads) {
            let q = t.ball();
            let (l, r) = (t.dice.next().powf(0.40), wide * 0.30);
            light.push([x * wide * 0.33 + q[0] * r * l, (top * 0.5 + q[1] * top * 0.5 * l).max(0.05), z * wide * 0.25 + q[2] * r * l]);
        }
    }
    t.reach(&light, Reach { step: 0.22, sees: 2.0, uses: 0.31, up: 0.2, wild: 0.34, first: 0 });
    t.thicken(0.010, 2.35, 0.0);
    t.sprout(Twigs { many: 1, long: 0.24, thin: 0.03, up: 0.3, wild: 0.9, twice: 0 });
    t.thicken(0.006, 2.4, 0.035);
    t.wood(0.60, 0.60, 0.0, 1.0);
    t.leaf(Leaves { size: leaf, spread: 0.22, thin: 0.0125, kind: Leaf::Broad, tone, above: 0.0, of: 1.0 });
    t.shade(0.12, 0.4)
}

/// Grass gone to seed, cow parsley, a dock or two.
fn verge(seed: u32, blades: usize, umbels: usize) -> Sapling {
    const TALL: f64 = 1.25;
    const WIDE: f64 = 7.0;
    /// A blade that bends as it goes up, and where it ends.
    fn curve(t: &mut Sapling, [x, z]: [f64; 2], h: f64, bend: f64, r: f64, tone: f64, parts: usize) -> Spot {
        let (mut p, one) = ([x, 0.0, z], 1.0 / parts as f64);
        for k in 1..=parts {
            let u = k as f64 * one;
            let q = [x + bend * u * u, h * u * (1.0 - 0.12 * bend.abs() * u), z];
            t.strokes.push([p[0], p[1], p[2], r * (1.1 - u + one), q[0], q[1], q[2], r * (1.05 - u), tone, 0.35 + 0.6 * (u - one), 0.35 + 0.6 * u, 0.0]);
            p = q;
        }
        p
    }
    let mut t = Sapling::new(seed);
    for _ in 0..blades {
        let x = t.dice.range(-0.5, 0.5) * WIDE * 0.97;
        let h = TALL * t.dice.range(0.25, 0.72) * (0.65 + 0.5 * wander(x * 1.4 + 9.0, i64::from(seed)));
        let z = t.dice.range(-1.0, 1.0);
        let bend = t.dice.range(-0.30, 0.30);
        let tone = t.dice.range(0.16, 0.42);
        let e = curve(&mut t, [x, z], h, bend, 0.011, tone, 4);
        if t.dice.next() > 0.66 {
            let lean = t.dice.range(-0.25, 0.25);
            let long = t.dice.range(0.09, 0.16);
            t.spray([e[0], e[1] - 0.02, e[2]], 0.035, [lean, 1.0, 0.0], long, Leaf::Needles, 0.40, 0.55);
        }
    }
    for _ in 0..umbels {
        let x = t.dice.range(-0.47, 0.47) * WIDE;
        let h = TALL * t.dice.range(0.52, 0.96);
        let z = t.dice.range(-0.8, 0.8);
        let big = t.dice.range(0.6, 1.05);
        let bend = t.dice.range(-0.16, 0.16);
        let e = curve(&mut t, [x, z], h, bend, 0.010, 0.24, 5);
        for k in 0..7 {
            let a = (f64::from(k) / 6.0 - 0.5) * 1.9 + t.dice.range(-0.1, 0.1);
            let l = 0.13 * big * t.dice.range(0.8, 1.15);
            let q = [e[0] + a.sin() * l, e[1] + a.cos() * l * 0.62, z + t.dice.range(-0.08, 0.08)];
            t.strokes.push([e[0], e[1], e[2], 0.005, q[0], q[1], q[2], 0.004, 0.25, 0.9, 0.95, 0.0]);
            t.spray(q, 0.018, [0.0, 1.0, 0.0], 0.036 * big, Leaf::Umbel, 0.43, 1.0);
        }
        for s in [0.42, 0.62] {
            for w in [-1.0, 1.0] {
                t.spray([x, h * s, z], 0.10, [w * 0.8, 0.5, 0.0], 0.22, Leaf::Hanging, 0.24, 1.0);
            }
        }
    }
    t
}

/// Thickest and tallest in the middle of a clump, single ones at its ends, so that clumps set side by
/// side make one uneven bank. `cats`: how many bulrushes stand among them.
fn reeds(seed: u32, tall: f64, wide: f64, many: usize, cats: usize) -> Sapling {
    let mut t = Sapling::new(seed);
    for i in 0..many {
        let cat = i < cats;
        let a = (t.dice.next() + t.dice.next() + t.dice.next()) / 1.5 - 1.0;
        let x = a * wide * 0.49;
        let z = t.dice.range(-1.2, 1.2);
        let grown = if cat { t.dice.range(0.74, 0.98) } else { t.dice.range(0.40, 0.96) };
        let h = tall * grown * (1.0 - 0.50 * a * a) * (0.68 + 0.46 * wander(x * 0.8 + 3.0, i64::from(seed)));
        let bend = if cat { t.dice.range(-0.05, 0.12) } else { t.dice.range(-0.10, 0.34) * (1.0 + a.abs()) };
        let tone = t.dice.range(0.22, 0.46);
        let mut p = [x, 0.0, z];
        for k in 1..=5 {
            let u = f64::from(k) / 5.0;
            let q = [x + bend * u * u, h * u, z];
            t.strokes.push([p[0], p[1], p[2], 0.013 * (1.15 - 0.6 * u), q[0], q[1], q[2], 0.013 * (1.0 - 0.6 * u), tone, 0.3 + 0.6 * (u - 0.2), 0.3 + 0.6 * u, 0.0]);
            p = q;
            // A leaf that goes up and breaks over.
            if (2..5).contains(&k) && t.dice.next() >= if cat { 0.7 } else { 0.25 } {
                let w = if t.dice.next() > 0.4 { 1.0 } else { -1.0 };
                let l = t.dice.range(0.25, 0.80);
                let b = t.dice.range(0.2, 0.95);
                let m = [q[0] + w * l * 0.5, q[1] + l * b, z];
                let out = q[0] + w * l * t.dice.range(0.85, 1.2);
                let e = [out, q[1] + l * (b - t.dice.range(0.05, 0.65)), z];
                t.strokes.push([q[0], q[1], q[2], 0.013, m[0], m[1], m[2], 0.011, tone * 0.9, 0.5, 0.8, 0.0]);
                t.strokes.push([m[0], m[1], m[2], 0.011, e[0], e[1], e[2], 0.002, tone * 0.9, 0.8, 0.8, 0.0]);
            }
        }
        if cat {
            t.strokes.push([p[0], p[1] - 0.30, z, 0.026, p[0] + bend * 0.05, p[1] - 0.06, z, 0.024, 0.16, 0.8, 0.8, 0.0]);
        } else if t.dice.next() > 0.35 {
            for k in 0..4 {
                let k = f64::from(k);
                t.spray([p[0] + k * 0.035, p[1] - 0.02 + k * 0.045 - k * k * 0.008, z], 0.075, [0.55, 0.8, 0.0], 0.15, Leaf::Needles, 0.33, 0.8);
            }
        }
    }
    t
}

#[cfg(test)]
impl Grown {
    /// Left, width, height and half the depth of what it takes, in metres.
    fn takes(&self) -> [f32; 4] {
        let mut room = [f32::INFINITY, f32::NEG_INFINITY, 0.0, 0.5];
        let ends = self.strokes.iter().map(|s| [s[4], s[5], s[6], s[7]]);
        let leaves = self.sprays.iter().map(|s| [s[0], s[1], s[2], (s[3] * 0.5 + s[7] * 0.8).min(0.42)]);
        for [x, y, z, r] in ends.chain(leaves) {
            room = [room[0].min(x - r), room[1].max(x + r), room[2].max(y + r), room[3].max(z.abs() + r)];
        }
        [room[0], room[1] - room[0], room[2], room[3]]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ride is laid out by the table, and the sheet is cut up by it: a tree has to be the one it says.
    #[test]
    fn every_tree_grows_into_the_room_its_picture_has() {
        let started = std::time::Instant::now();
        let grown = grow(&|| false).expect("somebody waits for them");
        println!("grown in {:?}", started.elapsed());
        for (kind, (tree, tile)) in grown.iter().zip(&TILES).enumerate() {
            let [left, wide, tall, deep] = tree.takes();
            println!("{kind:2} {left:.3} {wide:.3} {tall:.3} {deep:.3}  {} strokes, {} sprays", tree.strokes.len(), tree.sprays.len());
            for (is, told) in [(left, tile.left), (left + wide, tile.left + tile.wide), (tall, tile.tall)] {
                assert!((is - told).abs() < 0.02 * tile.wide.max(tile.tall), "{kind}: {is} m, and the table says {told}");
            }
            assert!(tree.strokes.iter().chain(&tree.sprays).flatten().all(|x| x.is_finite()), "{kind} holds what is no number");
        }
    }

    #[test]
    fn the_pictures_lie_apart_on_their_sheet() {
        for (i, a) in TILES.iter().enumerate() {
            assert!(a.x + a.width <= SHEET[0] && a.y + a.height <= SHEET[1], "{i} hangs over the sheet's edge");
            for (j, b) in TILES.iter().enumerate().skip(i + 1) {
                let apart = a.x + a.width + 8 <= b.x || b.x + b.width + 8 <= a.x || a.y + a.height + 8 <= b.y || b.y + b.height + 8 <= a.y;
                assert!(apart, "{i} and {j} lie too close: their smaller pictures would run into each other");
            }
            // A picture has as many pixels a metre as its kind is told to have.
            assert_eq!(a.width, (f64::from(a.wide) * NURSERY[i].1).ceil() as u32, "{i}");
        }
    }
}
