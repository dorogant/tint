//! The places a train passes. A lot is 40 metres of the line, laid out by hand; a stretch goes
//! through the lots of its kind in an order of its own, so none comes twice before all have been.
//!
//! `u` runs along the line from a lot's middle, `v` away from it and `y` up, in metres.

use std::f64::consts::PI;

use bytemuck::{Pod, Zeroable};

use super::dice::chance;
use super::trees::Tree;

/// How long a lot is.
pub(crate) const LOT: f64 = 40.0;

/// Something that stands there, as the shader is handed it: a box, and what its kind makes of it.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct Thing {
    pub at: [f32; 3],
    pub kind: f32,
    /// Half its size.
    pub half: [f32; 3],
    pub seed: f32,
    /// Below 0 it is one of the cover's colours, -1 the first; then how strong, and how much of it is white.
    pub color: [f32; 3],
    pub shine: f32,
    pub made: [f32; 4],
}

/// A lamp (kind 0), the light under one in the haze (1), the light it lays on the ground (2), or a car's (3), which comes close.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct Lamp {
    pub at: [f32; 3],
    pub radius: f32,
    pub color: [f32; 3],
    pub kind: f32,
}

/// A tree that stands on a lot: which, where, a chance of its own, how large against its kind.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Plant {
    pub kind: Tree,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub chance: f64,
    pub size: f64,
}

/// What a kind of thing is drawn as (shaders/train/things.wgsl and cutouts.wgsl).
pub(crate) mod kind {
    pub const BOX: f64 = 0.0;
    pub const SHOPS: f64 = 1.0;
    pub const SIGN: f64 = 2.0;
    pub const CAR: f64 = 3.0;
    pub const PERSON: f64 = 4.0;
    pub const LIT: f64 = 5.0;
    pub const ROOF: f64 = 7.0;
    pub const WALL: f64 = 9.0;
    pub const GABLE: f64 = 12.0;
    pub const RIDGE: f64 = 13.0;
    pub const CLOCK: f64 = 15.0;
    pub const FRONT: f64 = 20.0;
    pub const STEEL: f64 = 21.0;
    pub const ARCHES: f64 = 22.0;
    pub const WORD: f64 = 23.0;
    pub const TURNED: f64 = 24.0;
    pub const RAIL: f64 = 25.0;
    pub const WALKER: f64 = 26.0;
}

/// What a wall is made of (shaders/train/facades.wgsl).
pub(crate) mod wall {
    pub const PLASTER: f64 = 0.0;
    pub const TENEMENT: f64 = 1.0;
    pub const BRICK: f64 = 2.0;
    pub const TIMBERED: f64 = 3.0;
    pub const GLASS: f64 = 6.0;
    pub const CHURCH: f64 = 8.0;
    pub const BOARDS: f64 = 9.0;
    pub const BLANK: f64 = 14.0;
    pub const HALL: f64 = 15.0;
}

/// What was turned on a lathe.
pub(crate) mod turned {
    pub const DRUM: f64 = 0.0;
    pub const ONION: f64 = 2.0;
    pub const DOME: f64 = 3.0;
    pub const CHIMNEY: f64 = 5.0;
    pub const SILO: f64 = 7.0;
    pub const TURRET: f64 = 8.0;
    pub const LANTERN: f64 = 10.0;
    pub const HILL: f64 = 11.0;
}

/// Of what: what light does on it.
pub(crate) mod of {
    pub const PLASTER: f64 = 0.0;
    pub const BRICK: f64 = 1.0;
    pub const METAL: f64 = 2.0;
    pub const CONCRETE: f64 = 3.0;
}

pub(crate) type Paint = [f64; 3];

pub(crate) const CREAM: Paint = [0.36, 0.31, 0.22];
pub(crate) const OCHRE: Paint = [0.34, 0.23, 0.10];
pub(crate) const ROSE: Paint = [0.33, 0.17, 0.13];
pub(crate) const MINT: Paint = [0.17, 0.26, 0.20];
pub(crate) const SKY: Paint = [0.17, 0.22, 0.30];
pub(crate) const GREY: Paint = [0.22, 0.22, 0.22];
pub(crate) const WHITE: Paint = [0.46, 0.45, 0.42];
pub(crate) const BRICK: Paint = [0.185, 0.072, 0.047];
pub(crate) const DARK: Paint = [0.110, 0.048, 0.036];
pub(crate) const CLAY: Paint = [0.29, 0.130, 0.070];
pub(crate) const SAND: Paint = [0.32, 0.27, 0.18];
pub(crate) const STONE: Paint = [0.29, 0.26, 0.21];
pub(crate) const PALE: Paint = [0.29, 0.29, 0.27];
pub(crate) const STEEL: Paint = [0.12, 0.13, 0.14];
pub(crate) const WOOD: Paint = [0.105, 0.058, 0.034];
pub(crate) const RED: Paint = [0.21, 0.046, 0.030];
pub(crate) const TAR: Paint = [0.034, 0.034, 0.036];
pub(crate) const GOLD: Paint = [0.55, 0.33, 0.09];
pub(crate) const GREEN: Paint = [0.05, 0.15, 0.10];
pub(crate) const BLUE: Paint = [0.035, 0.075, 0.16];
pub(crate) const SLATE: Paint = [0.040, 0.044, 0.050];
pub(crate) const TILE: Paint = [0.098, 0.041, 0.026];
pub(crate) const COPPER: Paint = [0.075, 0.150, 0.125];
const EARTH: Paint = [0.030, 0.034, 0.024];
pub(crate) const POST: Paint = [0.05, 0.05, 0.055];
/// What burns behind a pane or over a door.
pub(crate) const WARM: Paint = [1.0, 0.68, 0.36];

/// Words the letters on a roof can spell (`WORDS` in shaders/train/letters.wgsl).
pub(crate) const INN: f64 = 7.0;
pub(crate) const VINYL: f64 = 18.0;
pub(crate) const BISTRO: f64 = 27.0;
pub(crate) const STUDIO: f64 = 29.0;

/// One of the cover's colours, or that of the lamps (`LAMPS`): which, how strong, and how much of it is white.
pub(crate) fn tint(which: f64, strength: f64, white: f64) -> Paint {
    [-1.0 - which, strength, white]
}

/// After the cover's four: a warm light with a little of the first in it.
pub(crate) const LAMPS: f64 = 4.0;

/// What cars are painted.
pub(crate) const PAINTS: [Paint; 6] =
    [[0.020, 0.021, 0.025], [0.38, 0.38, 0.40], [0.09, 0.10, 0.12], [0.14, 0.03, 0.025], [-1.0, 0.22, 0.0], [0.02, 0.03, 0.05]];

/// A car that stands or drives there, and looks along `heading`: x and z each.
pub(crate) fn car([x, z]: [f64; 2], [dx, dz]: [f64; 2], paint: Paint) -> Thing {
    Thing {
        at: [x, 0.74, z].map(|x| x as f32),
        kind: kind::CAR as f32,
        half: [0.92, 0.74, 2.20],
        color: paint.map(|c| c as f32),
        made: [dx as f32, dz as f32, 0.0, 0.0],
        ..Thing::default()
    }
}

/// How high a hill is so far out from its middle, against its top and as a share of how far it reaches.
/// It comes out of the land without an edge.
fn rises(out: f64) -> f64 {
    (1.0 - out.min(1.0).powi(3)).powi(2)
}

/// An island: how far it reaches under the water, and how high it is over its foot.
pub(crate) const ISLAND: [f64; 2] = [12.0, 1.3];
/// How far under the water that is.
const SUNK: f64 = 0.35;

/// How high over the water it is so far out from its middle.
pub(crate) fn dry(out: f64) -> f64 {
    ISLAND[1] * rises(out / ISLAND[0]) - SUNK
}

pub(crate) fn island([x, z]: [f64; 2]) -> Thing {
    let [radius, high] = ISLAND;
    Thing {
        at: [x, high / 2.0 - SUNK, z].map(|x| x as f32),
        kind: kind::TURNED as f32,
        half: [radius, high / 2.0, radius].map(|x| x as f32),
        color: EARTH.map(|c| c as f32),
        made: [turned::HILL, of::PLASTER, 0.0, 0.0].map(|x| x as f32),
        ..Thing::default()
    }
}

pub(crate) fn shade(paint: Paint, by: f64) -> Paint {
    if paint[0] < 0.0 { [paint[0], paint[1] * by, paint[2]] } else { paint.map(|c| c * by) }
}

/// What a wall has besides its paint: how many are at home, how high a storey is (below 0 it has
/// windows on all its sides), how wide a bay, and how much light washes up it from its foot.
#[derive(Clone, Copy)]
pub(crate) struct Bays {
    lit: f64,
    rise: f64,
    bay: f64,
    wash: f64,
}

pub(crate) const fn bays(lit: f64, rise: f64, bay: f64, wash: f64) -> Bays {
    Bays { lit, rise, bay, wash }
}

/// A wall nobody lives behind.
pub(crate) const SHUT: Bays = bays(0.0, 3.0, 3.0, 0.0);
/// A gable with no windows in it.
pub(crate) const PLAIN: Bays = bays(0.0, 2.6, 2.4, 0.0);

/// A lot as it is laid out. The boxes are told by the middle of their foot on the side that looks
/// at the line: `[u, v, y]`, and how wide, how deep and how high they are.
pub(crate) struct Lot {
    seed: i64,
    /// How far off its first row stands: below 0, as everything beyond the glass is.
    x: f64,
    u: f64,
    v: f64,
    rolled: i64,
    pub solid: Vec<Thing>,
    pub cut: Vec<Thing>,
    pub lamps: Vec<Lamp>,
    pub trees: Vec<Plant>,
}

impl Lot {
    pub(crate) fn new(seed: i64, away: f64) -> Lot {
        Lot { seed, x: -away, u: 0.0, v: 0.0, rolled: 0, solid: Vec::new(), cut: Vec::new(), lamps: Vec::new(), trees: Vec::new() }
    }

    pub(crate) fn next(&mut self) -> f64 {
        self.rolled += 1;
        chance(self.seed, 999 + self.rolled)
    }

    pub(crate) fn between(&mut self, low: f64, high: f64) -> f64 {
        low + (high - low) * self.next()
    }

    pub(crate) fn of<T: Copy>(&mut self, list: &[T]) -> T {
        list[(self.next() * list.len() as f64) as usize % list.len()]
    }

    pub(crate) fn shuffled<T: Copy, const N: usize>(&mut self, mut list: [T; N]) -> [T; N] {
        for i in (1..N).rev() {
            list.swap(i, (self.next() * (i + 1) as f64) as usize);
        }
        list
    }

    /// Everything until the next one is set down so much further along and further off.
    pub(crate) fn at(&mut self, u: f64, v: f64) {
        (self.u, self.v) = (u, v);
    }

    /// How far along that is by now.
    pub(crate) fn middle(&self) -> f64 {
        self.u
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn thing(&mut self, [u, v, y]: [f64; 3], [w, d, h]: [f64; 3], kind: f64, color: Paint, shine: f64, made: [f64; 4]) -> Thing {
        let at = [self.x - self.v - v - d / 2.0, y + h / 2.0, LOT / 2.0 + self.u + u];
        Thing {
            at: at.map(|x| x as f32),
            kind: kind as f32,
            half: [d / 2.0, h / 2.0, w / 2.0].map(|x| x as f32),
            seed: self.next() as f32,
            color: color.map(|c| c as f32),
            shine: shine as f32,
            made: made.map(|x| x as f32),
        }
    }

    pub(crate) fn put(&mut self, at: [f64; 3], size: [f64; 3], kind: f64, color: Paint, shine: f64, made: [f64; 4]) {
        let thing = self.thing(at, size, kind, color, shine, made);
        self.solid.push(thing);
    }

    pub(crate) fn cut_out(&mut self, at: [f64; 3], size: [f64; 3], kind: f64, color: Paint, shine: f64, made: [f64; 4]) {
        let thing = self.thing(at, size, kind, color, shine, made);
        self.cut.push(thing);
    }

    pub(crate) fn block(&mut self, at: [f64; 3], size: [f64; 3], color: Paint) {
        self.put(at, size, kind::BOX, color, 0.0, [0.0; 4]);
    }

    /// A block with light washed up it.
    pub(crate) fn washed(&mut self, at: [f64; 3], size: [f64; 3], color: Paint, wash: f64) {
        self.put(at, size, kind::BOX, color, wash, [0.0; 4]);
    }

    pub(crate) fn lit(&mut self, at: [f64; 3], size: [f64; 3], color: Paint, strength: f64) {
        self.put(at, size, kind::LIT, color, strength, [0.0; 4]);
    }

    pub(crate) fn wall(&mut self, at: [f64; 3], size: [f64; 3], sort: f64, color: Paint, bays: Bays) {
        self.put(at, size, kind::WALL, color, bays.lit, [sort, bays.rise, bays.bay, bays.wash]);
    }

    /// Shops along the foot of a house, one every `each` metres; `open`: how many of them are lit.
    pub(crate) fn shops(&mut self, u: f64, v: f64, w: f64, d: f64, each: f64, open: f64) {
        self.put([u, v, 0.0], [w, d, 4.15], kind::SHOPS, [1.0; 3], 0.4, [each, open, 3.0, 3.0]);
    }

    /// A roof that draws in by `x` towards its top on the long sides and by `z` on the others.
    pub(crate) fn roof(&mut self, at: [f64; 3], size: [f64; 3], color: Paint, x: f64, z: f64) {
        self.put(at, size, kind::ROOF, color, 0.0, [0.0, x, z, z]);
    }

    /// A roof whose gable looks at us, with a wall under it.
    pub(crate) fn gable(&mut self, at: [f64; 3], size: [f64; 3], color: Paint, sort: f64, bays: Bays) {
        self.put(at, size, kind::GABLE, color, bays.lit, [sort, bays.rise, bays.bay, bays.wash]);
    }

    /// A roof along the line; `wall`: what its ends are painted.
    pub(crate) fn ridge(&mut self, at: [f64; 3], size: [f64; 3], color: Paint, wall: Paint) {
        self.put(at, size, kind::RIDGE, color, 0.0, [wall[0], wall[1], wall[2], 0.0]);
    }

    pub(crate) fn clock(&mut self, u: f64, v: f64, y: f64, radius: f64, color: Paint) {
        self.put([u, v, y - radius], [radius * 2.0, 0.12, radius * 2.0], kind::CLOCK, color, 0.8, [0.0; 4]);
    }

    /// A front whose gable is cut to a shape: 0 plain, 1 steps, 2 a bell, 3 a neck, 4 round.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn front(&mut self, u: f64, v: f64, w: f64, h: f64, shape: f64, sort: f64, color: Paint, bays: Bays) {
        let made = [sort, bays.rise, bays.bay, shape + bays.wash.max(0.0).min(0.98)];
        self.cut_out([u, v, 0.0], [w, 0.5, h], kind::FRONT, color, bays.lit, made);
    }

    /// Steel in crosses: how high a panel is, how thick a bar, and how wide its top is against its foot.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn steel(&mut self, at: [f64; 3], size: [f64; 3], panel: f64, bar: f64, color: Paint, top: f64) {
        self.cut_out(at, size, kind::STEEL, color, 0.0, [0.0, panel, bar, top]);
    }

    /// Arches: from one to the next, half an opening, how high it springs.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn arches(&mut self, at: [f64; 3], size: [f64; 3], pitch: f64, half: f64, spring: f64, color: Paint, wash: f64) {
        self.cut_out(at, size, kind::ARCHES, color, wash, [0.0, pitch, half, spring]);
    }

    pub(crate) fn word(&mut self, at: [f64; 3], h: f64, which: f64, color: Paint, strength: f64) {
        let letters = 3.0 + (which / 8.0).floor();
        self.cut_out(at, [letters * h * 0.82, 0.16, h], kind::WORD, color, 0.0, [which, letters, strength, 0.0]);
    }

    /// Turned on a lathe: its shape, what of, light washed up it, and 1 for the windows of a stair.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn turn(&mut self, u: f64, v: f64, y: f64, radius: f64, h: f64, shape: f64, color: Paint, of: f64, wash: f64, windows: f64) {
        self.cut_out([u, v, y], [radius * 2.0, radius * 2.0, h], kind::TURNED, color, 0.0, [shape, of, wash, windows]);
    }

    /// Upright bars under a rail: from bar to bar, and how thick they are.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn rail(&mut self, at: [f64; 3], w: f64, h: f64, color: Paint, pitch: f64, bar: f64, wash: f64) {
        self.cut_out(at, [w, 0.04, h], kind::RAIL, color, wash, [0.0, pitch, bar, 0.0]);
    }

    /// A sign that stands out from a wall by `across`.
    pub(crate) fn sign(&mut self, at: [f64; 3], w: f64, h: f64, color: Paint, across: f64) {
        self.put(at, [w, across, h], kind::SIGN, shade(color, 0.5), 0.0, [0.9, 0.0, 0.0, 0.0]);
    }

    pub(crate) fn person(&mut self, u: f64, v: f64) {
        let coat = self.of(&[[0.05, 0.05, 0.06], [0.10, 0.07, 0.05], [0.04, 0.06, 0.09], tint(1.0, 0.25, 0.0)]);
        self.cut_out([u, v, 0.0], [0.60, 0.02, 1.72], kind::PERSON, coat, 0.0, [0.0; 4]);
    }

    /// Somebody close enough to have arms and legs, who stands there without an umbrella.
    pub(crate) fn someone(&mut self, u: f64, v: f64) {
        let coat = self.of(&[[0.030, 0.031, 0.036], [0.075, 0.052, 0.036], [0.030, 0.044, 0.070], tint(1.0, 0.20, 0.0)]);
        self.cut_out([u, v, 0.0], [1.24, 1.24, 2.16], kind::WALKER, coat, 0.0, [0.9, 0.0, 0.0, 0.0]);
    }

    pub(crate) fn lamp(&mut self, u: f64, v: f64, y: f64, strength: f64, radius: f64) {
        self.light(u, v, y, strength, radius, 0.0);
    }

    /// The light a lamp lays on the ground.
    pub(crate) fn pool(&mut self, u: f64, v: f64, radius: f64, strength: f64) {
        self.light(u, v, 0.0, strength, radius, 2.0);
    }

    pub(crate) fn light(&mut self, u: f64, v: f64, y: f64, strength: f64, radius: f64, kind: f64) {
        let at = [self.x - self.v - v, y, LOT / 2.0 + self.u + u];
        self.lamps.push(Lamp { at: at.map(|x| x as f32), radius: radius as f32, color: shade(WARM, strength).map(|c| c as f32), kind: kind as f32 });
    }

    pub(crate) fn post(&mut self, u: f64, v: f64, y: f64, strength: f64, reach: f64) {
        self.block([u, v, 0.0], [0.12, 0.12, y], POST);
        self.lamp(u, v, y, strength, 0.14);
        self.pool(u, v, reach, 0.055);
    }

    pub(crate) fn tree(&mut self, kind: Tree, u: f64, v: f64, size: f64, y: f64) {
        let plant = Plant { kind, x: self.x - self.v - v, y, z: LOT / 2.0 + self.u + u, chance: self.next(), size };
        self.trees.push(plant);
    }

    pub(crate) fn trees(&mut self, kinds: &[Tree], places: &[[f64; 3]]) {
        for &[u, v, size] in places {
            let kind = self.of(kinds);
            self.tree(kind, u, v, size, 0.0);
        }
    }

    /// Bushes in a row, with a gap for a gate.
    pub(crate) fn hedge(&mut self, v: f64, from: f64, to: f64, size: f64, gap: Option<f64>) {
        let mut u = from;
        while u < to {
            if gap.is_none_or(|gap| (u - gap).abs() > 3.0) {
                let kind = self.of(&[Tree::Bush, Tree::Bush2, Tree::Bush3]);
                let (along, off) = (self.between(-0.6, 0.6), self.between(-0.3, 0.3));
                let size = size * self.between(0.85, 1.2);
                self.tree(kind, u + along, v + off, size, 0.0);
            }
            u += 3.4;
        }
    }

    /// Parked: along the street, or with its nose to it.
    pub(crate) fn car(&mut self, u: f64, v: f64, along: bool) {
        let paint = self.of(&PAINTS);
        let (deep, heading) = if along { (0.9, [0.0, 1.0]) } else { (2.15, [1.0, 0.0]) };
        self.cut.push(car([self.x - self.v - v - deep, LOT / 2.0 + self.u + u], heading, paint));
    }

    /// A barge or a boat at the quay, with somebody on board.
    pub(crate) fn boat(&mut self, u: f64, v: f64, long: f64) {
        let paint = self.of(&[RED, GREEN, BLUE, WHITE, WOOD]);
        self.block([u, v, 0.05], [long, 3.0, 0.85], shade(paint, 0.5));
        self.block([u, v - 0.05, 0.8], [long + 0.4, 3.1, 0.16], shade(WHITE, 0.5));
        self.wall([u + long * 0.08, v + 0.5, 0.95], [long * 0.55, 2.0, 1.35], wall::GLASS, WOOD, bays(1.0, 1.35, 1.2, 0.0));
        self.block([u + long * 0.08, v + 0.3, 2.3], [long * 0.6, 2.3, 0.12], WHITE);
        self.block([u - long * 0.34, v + 1.2, 0.9], [0.10, 0.10, 4.4], WOOD);
        self.lamp(u - long * 0.34, v + 1.2, 5.3, 10.0, 0.08);
    }

    // ---- houses

    /// Plaster and stucco over shops: floors of tall windows, a broken roof with rooms in it,
    /// chimneys, balconies.
    pub(crate) fn tenement(&mut self, u: f64, v: f64, w: f64, floors: usize, wash: f64) {
        const FOOT: f64 = 4.15;
        const DEEP: f64 = 13.0;
        let paint = self.of(&[OCHRE, ROSE, MINT, CREAM, SKY, SAND, WHITE]);
        let rise = self.between(3.4, 3.8);
        let high = floors as f64 * rise;
        let top = FOOT + high;
        let bay = self.between(2.2, 2.8);
        let rooms = (w / 3.4).round().max(2.0);
        let each = self.between(4.2, 6.5);
        self.shops(u, v, w, DEEP, each, 0.85);
        self.block([u, v - 0.30, 3.95], [w + 0.1, 0.5, 0.30], shade(paint, 1.1));
        self.wall([u, v, FOOT], [w, DEEP, high], wall::TENEMENT, paint, bays(0.42, rise, bay, wash));
        self.block([u, v - 0.60, top], [w + 0.3, DEEP + 1.0, 0.42], shade(paint, 0.9));
        let cover = self.of(&[SLATE, TILE, SLATE, COPPER]);
        self.roof([u, v - 0.1, top + 0.42], [w, DEEP, 3.5], cover, 1.7, 0.25);
        self.block([u, v + 1.8, top + 3.9], [w - 1.0, DEEP - 4.0, 0.25], SLATE);
        for i in 0..rooms as usize {
            let a = u + (i as f64 + 0.5 - rooms / 2.0) * w / rooms;
            self.wall([a, v + 0.15, top + 0.7], [1.35, 1.9, 1.75], wall::PLASTER, shade(paint, 0.8), bays(0.48, 2.0, 1.35, 0.0));
            self.gable([a, v - 0.05, top + 2.45], [1.7, 2.1, 0.62], shade(paint, 0.8), wall::BLANK, SHUT);
        }
        for i in [-0.5, 0.5] {
            let (along, off) = (u + i * w * self.between(0.4, 0.8), v + self.between(3.0, 8.0));
            let size = [self.between(1.2, 2.4), 0.7, self.between(1.4, 2.4)];
            self.block([along, off, top + 3.6], size, BRICK);
        }
        let rows = (self.next() * 3.0) as usize;
        for q in 0..rows {
            let a = u + if rows == 1 { 0.0 } else { (q as f64 - 0.5) * w * 0.56 };
            for k in 0..floors - 1 {
                let y = FOOT + k as f64 * rise;
                self.block([a, v - 1.0, y + 0.38], [2.5, 1.0, 0.16], shade(paint, 0.8));
                self.rail([a, v - 1.0, y + 0.5], 2.5, 0.95, [0.05; 3], 0.15, 0.028, 0.0);
            }
        }
    }

    /// Narrow houses, each with its gable to the water or the street.
    pub(crate) fn gabled(&mut self, u: f64, v: f64, w: f64, shape: Option<f64>, high: Option<f64>, wash: Option<f64>) {
        const DEEP: f64 = 11.0;
        let shape = shape.unwrap_or_else(|| (self.next() * 4.0).floor());
        let sort = self.of(&[wall::BRICK, wall::TENEMENT, wall::PLASTER, wall::BRICK]);
        let h = high.unwrap_or_else(|| self.between(11.0, 16.0));
        let wash = wash.unwrap_or_else(|| if self.next() > 0.5 { 0.45 } else { 0.1 });
        let shop = self.next() > 0.45;
        let paint = if sort == wall::BRICK { self.of(&[BRICK, DARK, CLAY, WHITE]) } else { self.of(&[OCHRE, WHITE, MINT, ROSE, SKY, CREAM, CLAY]) };
        let gable = (h * 0.5).min(w * 0.60);
        let rise = self.between(2.9, 3.3);
        let bay = w / self.of(&[2.0, 3.0, 3.0]);
        self.front(u, v, w - 0.1, h, shape, sort, paint, bays(0.5, rise, bay, wash));
        self.wall([u, v + 0.45, 0.0], [w - 0.15, DEEP, h - gable], wall::BLANK, shade(paint, 0.5), SHUT);
        self.gable([u, v + 0.45, h - gable], [w - 0.15, DEEP, gable * 0.93], shade(paint, 0.5), wall::BLANK, PLAIN);
        self.block([u + w * 0.3, v + 3.0, h - gable * 0.9], [0.7, 0.7, gable * 0.9 + 0.9], BRICK);
        if shop {
            self.shops(u, v - 0.06, w - 0.3, 0.1, w, 1.0);
        } else {
            let a = u + w * 0.22;
            self.lit([a, v - 0.06, 0.5], [1.1, 0.1, 2.2], WARM, 0.10);
            self.block([a, v - 1.0, 0.0], [1.8, 1.0, 0.45], STONE);
            self.lamp(a - 0.9, v - 0.25, 2.5, 9.0, 0.08);
        }
        if self.next() > 0.6 {
            let which = (self.next() * 4.0).floor();
            self.sign([u - w * 0.36, v - 0.95, 3.4], 0.1, 0.95, tint(which, 1.0, 0.0), 0.8);
        }
    }

    /// Two floors of dark beams that lean out one over the other. `across`: its gable looks at us.
    pub(crate) fn timbered(&mut self, u: f64, v: f64, w: f64, across: bool, sign: bool) {
        const FLOORS: usize = 2;
        let paint = self.of(&[WHITE, CREAM, OCHRE, WHITE]);
        self.wall([u, v, 0.0], [w, 9.0, 3.0], wall::PLASTER, STONE, bays(0.55, 3.0, 3.0, 0.15));
        for k in 0..FLOORS {
            let k = k as f64;
            let out = 0.35 * (k + 1.0);
            self.wall([u, v - out, 3.0 + k * 2.75], [w + 0.1, 9.0 + out, 2.75], wall::TIMBERED, paint, bays(0.5, 2.75, 1.0, 0.42 - 0.16 * k));
        }
        let (y, front) = (3.0 + FLOORS as f64 * 2.75, v - 0.35 * FLOORS as f64);
        if across {
            self.gable([u, front, y], [w + 0.3, 10.0, w * 0.55], paint, wall::TIMBERED, bays(0.5, 2.75, 1.0, 0.12));
        } else {
            self.ridge([u, front - 0.5, y], [w + 0.6, 10.0, 5.6], TILE, paint);
            for s in [-0.27, 0.27] {
                self.wall([u + s * w, front + 0.5, y + 1.0], [1.5, 2.0, 1.35], wall::TIMBERED, paint, bays(0.6, 1.4, 1.5, 0.0));
                self.gable([u + s * w, front + 0.3, y + 2.35], [1.8, 2.3, 0.8], paint, wall::BLANK, PLAIN);
            }
        }
        // Its foot is well under the slope of the roof, or it would hang in the air beside it.
        self.block([u + w * 0.22, v + 4.0, y + 1.4], [0.85, 0.8, if across { w * 0.55 } else { 5.4 }], BRICK);
        self.lamp(u - w * 0.12, v - 0.55, 2.5, 14.0, 0.10);
        self.pool(u - w * 0.12, v - 1.5, 4.0, 0.05);
        if sign {
            self.sign([u + w * 0.36, v - 1.7, 3.5], 0.1, 1.0, tint(1.0, 1.0, 0.0), 0.9);
        }
    }

    /// Gothic: buttresses, pointed windows lit from inside, a steep roof, a tower with a clock and
    /// what it wears on top. `k`: how large it is.
    pub(crate) fn church(&mut self, u: f64, v: f64, k: f64) {
        const WASH: f64 = 0.85;
        let c = self.of(&[STONE, STONE, BRICK, WHITE, SAND]);
        let top = (self.next() * 3.0) as usize;
        self.wall([u + 6.0 * k, v, 0.0], [25.0 * k, 11.0 * k, 10.5 * k], wall::CHURCH, c, bays(0.8, 10.5 * k, 4.4 * k, WASH * 0.75));
        self.ridge([u + 6.0 * k, v - 0.5, 10.5 * k], [25.6 * k, 12.0 * k, 9.0 * k], SLATE, c);
        let a = u - 10.2 * k;
        self.wall([a, v + 1.0, 0.0], [7.4 * k, 7.4 * k, 20.0 * k], wall::BLANK, c, bays(0.0, 20.0, 7.0, WASH));
        self.wall([a, v + 0.8, 20.0 * k], [7.8 * k, 7.8 * k, 7.5 * k], wall::CHURCH, c, bays(0.8, 7.5 * k, 3.7 * k, WASH * 0.5));
        self.washed([a, v + 0.6, 19.6 * k], [8.2 * k, 8.2 * k, 0.5], shade(c, 1.1), WASH * 0.16);
        self.clock(a, v + 0.7, 17.0 * k, 1.45 * k, c);
        for s in [-1.0, 1.0] {
            for q in [0.8, 7.6] {
                self.roof([a + s * 3.5 * k, v + q * k, 27.5 * k], [1.2 * k, 1.2 * k, 4.2 * k], c, 0.6 * k, 0.6 * k);
            }
        }
        match top {
            0 => {
                let spire = self.of(&[COPPER, SLATE, COPPER]);
                self.roof([a, v + 0.9, 27.5 * k], [7.6 * k, 7.6 * k, 19.0 * k], spire, 3.8 * k, 3.8 * k);
            }
            1 => {
                self.turn(a, v + 1.1, 27.5 * k, 3.6 * k, 9.0 * k, turned::ONION, COPPER, of::METAL, 0.5, 0.0);
                self.turn(a, v + 3.6 * k, 34.2 * k, 1.5 * k, 7.0 * k, turned::ONION, COPPER, of::METAL, 0.35, 0.0);
            }
            _ => self.gable([a, v + 0.5, 27.5 * k], [8.2 * k, 8.4 * k, 7.4 * k], c, wall::BLANK, bays(0.0, 4.0, 9.0, 0.3)),
        }
        self.lit([a, v + 0.85, 0.2], [2.0 * k, 0.1, 3.0 * k], WARM, 0.28);
    }

    /// White walls and golden onions, a big one in the middle and four about it, and a bell tower.
    pub(crate) fn domes(&mut self, u: f64, v: f64, k: f64) {
        let c = WHITE;
        let roof = self.of(&[GOLD, GREEN, BLUE]);
        self.wall([u, v, 0.0], [15.0 * k, 15.0 * k, 9.5 * k], wall::CHURCH, c, bays(0.8, 9.5 * k, 5.0 * k, 0.9));
        self.washed([u, v - 0.2, 9.5 * k], [15.5 * k, 15.4 * k, 0.5], shade(c, 0.9), 0.10);
        self.roof([u, v, 10.0 * k], [15.0 * k, 15.0 * k, 1.8], COPPER, 3.0, 3.0);
        self.turn(u, v + 4.4 * k, 10.0 * k, 3.1 * k, 6.0 * k, turned::DRUM, c, of::PLASTER, 0.75, 1.0);
        self.turn(u, v + 3.6 * k, 16.0 * k, 3.9 * k, 10.0 * k, turned::ONION, roof, of::METAL, 0.55, 0.0);
        for s in [-1.0, 1.0] {
            for q in [0.6, 11.2] {
                self.turn(u + s * 5.3 * k, v + q * k, 10.0 * k, 1.35 * k, 3.6 * k, turned::DRUM, c, of::PLASTER, 0.7, 1.0);
                self.turn(u + s * 5.3 * k, v + q * k - 0.3, 13.6 * k, 1.75 * k, 5.2 * k, turned::ONION, roof, of::METAL, 0.5, 0.0);
            }
        }
        self.wall([u - 14.0 * k, v + 3.0, 0.0], [5.4 * k, 5.4 * k, 13.0 * k], wall::BLANK, c, bays(0.0, 13.0, 5.0, 0.9));
        self.arches([u - 14.0 * k, v + 2.9, 13.0 * k], [5.6 * k, 5.6 * k, 4.6 * k], 2.8 * k, 0.8 * k, 2.3 * k, c, 0.6);
        self.turn(u - 14.0 * k, v + 3.3, 17.6 * k, 2.6 * k, 7.6 * k, turned::ONION, roof, of::METAL, 0.5, 0.0);
        self.lit([u, v - 0.06, 0.3], [1.8, 0.1, 3.2], WARM, 0.30);
    }

    /// Arches with light under them, a stepped gable, a tower with a clock.
    pub(crate) fn town_hall(&mut self, u: f64, v: f64) {
        let c = self.of(&[BRICK, SAND]);
        self.lit([u, v + 3.6, 0.0], [24.0, 0.2, 4.4], WARM, 0.16);
        self.arches([u, v, 0.0], [25.0, 1.0, 5.2], 4.166, 1.55, 2.6, STONE, 0.5);
        self.block([u, v + 0.5, 4.9], [25.0, 10.0, 0.4], STONE);
        self.wall([u, v + 0.3, 5.3], [25.0, 13.0, 8.5], wall::TENEMENT, c, bays(0.7, 4.2, 3.12, 0.5));
        self.ridge([u, v - 0.1, 13.8], [25.6, 14.0, 7.5], TILE, c);
        self.front(u - 6.0, v + 0.1, 8.2, 22.0, 1.0, wall::TENEMENT, c, bays(0.7, 4.2, 2.7, 0.55));
        let a = u + 9.5;
        self.wall([a, v - 0.3, 5.2], [5.6, 5.6, 21.0], wall::BLANK, c, bays(0.0, 21.0, 5.0, 0.75));
        self.clock(a, v - 0.5, 23.4, 1.5, c);
        self.arches([a, v - 0.3, 26.2], [5.6, 5.6, 3.6], 2.8, 0.85, 1.9, STONE, 0.5);
        self.turn(a, v - 0.1, 29.8, 2.7, 9.0, turned::ONION, COPPER, of::METAL, 0.5, 0.0);
        self.lamp(a, v + 2.4, 28.0, 24.0, 0.3);
    }

    /// Brick terraces with bays, and a stack of chimneys to every two.
    pub(crate) fn terrace(&mut self, u: f64, v: f64) {
        const MANY: usize = 7;
        const W: f64 = 5.5;
        let c = self.of(&[BRICK, CLAY, DARK]);
        let long = MANY as f64 * W;
        self.wall([u, v, 0.0], [long, 9.0, 6.2], wall::BRICK, c, bays(0.5, 3.0, 2.75, 0.0));
        self.ridge([u, v - 0.3, 6.2], [long + 0.3, 9.6, 3.6], SLATE, c);
        for i in 0..MANY {
            let a = u + (i as f64 + 0.5 - MANY as f64 / 2.0) * W;
            self.wall([a - 1.1, v - 1.0, 0.0], [2.3, 1.05, 3.1], wall::BRICK, WHITE, bays(0.65, 3.1, 2.3, 0.0));
            self.roof([a - 1.1, v - 1.1, 3.1], [2.5, 1.2, 0.7], SLATE, 0.5, 0.5);
            let light = if i % 3 > 0 { WARM } else { tint((i % 4) as f64, 1.0, 0.0) };
            self.lit([a + 1.6, v - 0.05, 2.15], [0.8, 0.08, 0.35], light, 0.30);
            let door = self.of(&[GREEN, RED, BLUE, TAR]);
            self.block([a + 1.6, v - 0.05, 0.0], [0.95, 0.08, 2.1], door);
            if i % 2 > 0 {
                self.block([a - W / 2.0, v + 3.6, 7.4], [1.7, 0.8, 3.8], c);
                for s in [-0.5, 0.0, 0.5] {
                    self.block([a - W / 2.0 + s, v + 3.8, 11.2], [0.25, 0.3, 0.55], CLAY);
                }
            }
            if self.next() > 0.5 {
                self.lamp(a + 2.3, v - 0.15, 2.3, 8.0, 0.07);
            }
        }
        self.block([u, v - 4.4, 0.0], [long, 0.25, 0.75], shade(c, 0.8));
        for i in 0..5 {
            let along = u + (f64::from(i) - 2.0) * 7.6 + self.between(-2.0, 2.0);
            self.tree(Tree::Bush2, along, v - 3.2, 0.55, 0.0);
        }
    }

    pub(crate) fn villa(&mut self, u: f64, v: f64) {
        const H: f64 = 6.2;
        let c = self.of(&[WHITE, CREAM, MINT, ROSE]);
        let w = self.between(10.0, 13.0);
        self.wall([u, v, 0.0], [w, 10.0, H], wall::PLASTER, c, bays(0.5, 3.1, 2.7, 0.12));
        let roof = self.of(&[TILE, SLATE]);
        self.roof([u, v - 0.7, H], [w + 1.4, 11.4, 4.3], roof, 5.2, 4.2);
        self.block([u + w * 0.28, v + 4.0, H + 1.5], [0.9, 0.8, 4.0], BRICK);
        let s = if self.next() > 0.5 { 1.0 } else { -1.0 };
        self.wall([u + s * w * 0.28, v - 2.6, 0.0], [w * 0.42, 2.7, 2.9], wall::GLASS, WHITE, bays(1.0, 2.9, 1.0, 0.0));
        self.roof([u + s * w * 0.28, v - 2.8, 2.9], [w * 0.44, 2.9, 0.6], SLATE, 0.9, 0.5);
        self.lamp(u - s * w * 0.16, v - 0.3, 2.5, 14.0, 0.10);
        self.pool(u - s * w * 0.16, v - 2.0, 4.0, 0.07);
    }

    /// A house by itself: boards or plaster, its gable or its long side towards us.
    pub(crate) fn cottage(&mut self, u: f64, v: f64, how: Cottage) {
        const DEEP: f64 = 10.0;
        let sort = how.sort.unwrap_or_else(|| self.of(&[wall::PLASTER, wall::BOARDS, wall::PLASTER, wall::TIMBERED]));
        let across = how.across.unwrap_or_else(|| self.next() > 0.45);
        let w = how.wide.unwrap_or_else(|| self.between(7.5, 10.0));
        let floors = how.floors.unwrap_or_else(|| if self.next() > 0.6 { 2.0 } else { 1.0 });
        let c = if sort == wall::BOARDS {
            self.of(&[RED, WOOD, WHITE, GREEN, OCHRE])
        } else if sort == wall::TIMBERED {
            WHITE
        } else {
            self.of(&[CREAM, WHITE, SKY, OCHRE, ROSE])
        };
        let h = 0.4 + floors * 2.8;
        self.wall([u, v, 0.0], [w, DEEP, h], sort, c, bays(0.55, 2.8, 2.6, 0.0));
        if across {
            self.gable([u, v - 0.4, h], [w + 0.7, DEEP + 0.8, w * 0.52], c, sort, bays(0.55, 2.8, 2.4, 0.0));
        } else {
            let roof = self.of(&[TILE, SLATE]);
            self.ridge([u, v - 0.5, h], [w + 0.8, DEEP + 1.0, 4.8], roof, c);
        }
        self.block([u - w * 0.22, v + 4.4, h + 1.2], [0.8, 0.8, if across { w * 0.46 + 0.8 } else { 4.5 }], BRICK);
        self.lamp(u + w * 0.1, v - 0.3, 2.4, 12.0, 0.09);
        self.pool(u + w * 0.1, v - 1.6, 3.6, 0.06);
    }

    pub(crate) fn barn(&mut self, u: f64, v: f64) {
        const W: f64 = 13.0;
        let c = self.of(&[RED, WOOD]);
        self.wall([u, v, 0.0], [W, 19.0, 5.0], wall::BOARDS, c, bays(0.1, 5.0, 6.0, 0.0));
        self.gable([u, v - 0.3, 5.0], [W + 0.8, 19.6, W * 0.48], c, wall::BLANK, bays(0.0, 3.0, 6.0, 0.0));
        self.wall([u, v - 0.04, 0.1], [3.4, 0.06, 3.6], wall::HALL, WARM, bays(0.55, 3.6, 3.0, 0.0));
        self.lamp(u, v - 0.5, 6.4, 30.0, 0.14);
        self.pool(u, v - 3.0, 7.0, 0.10);
    }

    /// What stands along a street that leads away, or behind the first row: a house with windows on
    /// all its sides.
    pub(crate) fn town_house(&mut self, u: f64, v: f64, w: f64, d: f64, floors: f64) {
        let c = self.of(&[OCHRE, ROSE, CREAM, GREY, SKY, BRICK, MINT, SAND]);
        let sort = self.of(&[wall::TENEMENT, wall::TENEMENT, wall::PLASTER, wall::BRICK]);
        let shops = self.next() > 0.4;
        let roof = self.of(&[SLATE, TILE]);
        let rise = self.between(3.2, 3.6);
        let (y, h) = (if shops { 4.15 } else { 0.0 }, floors * rise);
        if shops {
            let each = self.between(4.5, 6.5);
            self.shops(u, v, w, d, each, 0.7);
        }
        let bay = self.between(2.4, 3.0);
        self.wall([u, v, y], [w, d, h], sort, c, bays(0.42, -rise, bay, 0.12));
        let high = self.between(2.6, 4.2);
        self.roof([u, v - 0.3, y + h], [w + 0.6, d + 0.6, high], roof, (d * 0.4).min(4.0), (w * 0.4).min(3.0));
        self.block([u + w * 0.2, v + d * 0.4, y + h + 1.2], [1.4, 0.8, 3.4], BRICK);
    }

    /// The lamps of a street that leads away from the line, in pairs, smaller and smaller.
    pub(crate) fn lane(&mut self, u: f64, w: f64, from: f64, to: f64) {
        const Y: f64 = 5.2;
        for (i, v) in std::iter::successors(Some(from + 4.0), |v| Some(v + 21.0)).take_while(|&v| v < to).enumerate() {
            for s in [-1.0, 1.0] {
                let a = u + s * (w / 2.0 - 0.7);
                if i < 3 {
                    self.block([a, v, 0.0], [0.11, 0.11, Y], TAR);
                }
                self.lamp(a - s * 0.5, v, Y, 30.0, 0.14);
                self.pool(a - s, v, 6.5, 0.06);
            }
        }
    }
}

/// What is settled of a cottage beforehand; the rest is left to chance.
#[derive(Clone, Copy, Default)]
pub(crate) struct Cottage {
    sort: Option<f64>,
    across: Option<bool>,
    wide: Option<f64>,
    floors: Option<f64>,
}

impl Cottage {
    fn across(across: bool) -> Cottage {
        Cottage { across: Some(across), ..Cottage::default() }
    }
}

const STREET: [Tree; 4] = [Tree::Lime, Tree::Maple, Tree::Ash, Tree::Birch3];
const GARDEN: [Tree; 6] = [Tree::Maple, Tree::Birch3, Tree::Bush3, Tree::Oak2, Tree::Spruce3, Tree::Willow];

/// A place, laid out. Whatever stands on one keeps within 20 metres of its middle.
pub(crate) type Plan = fn(&mut Lot);

pub(crate) const VILLAGE: [Plan; 8] = [village::church, village::terrace, village::villas, village::cottages, village::inn, village::domes, village::windmill, village::farm];
/// Which of them a village has one of and no more: a church of either kind, an inn, a mill. And what it has more of.
pub(crate) const CHURCHES: [usize; 2] = [0, 5];
pub(crate) const INN_LOT: usize = 4;
pub(crate) const MILL: usize = 6;
pub(crate) const HOMES: [usize; 4] = [1, 2, 3, 7];
/// What there is of a village on the other shore of a lake, beside its church.
pub(crate) const SHORE: [Plan; 5] = [village::cottages, village::inn, village::villas, village::farm, village::cottages];
pub(crate) const QUAY: [Plan; 7] = [quay::gables, quay::palace, quay::domes, quay::bridge, quay::wharf, quay::cathedral, quay::row];
/// What stands far off over the fields, and how far.
pub(crate) const FAR: [(Plan, f64); 4] = [(far::castle, 190.0), (far::hamlet, 170.0), (far::masts, 150.0), (far::hamlet, 170.0)];
/// Which of those have a church.
pub(crate) const HAMLETS: [usize; 2] = [1, 3];

mod village {
    use super::*;

    pub fn church(b: &mut Lot) {
        b.church(3.0, 26.0, 0.8);
        b.cottage(-14.6, 6.0, Cottage { sort: Some(wall::PLASTER), ..Cottage::across(true) });
        b.trees(&[Tree::Lime, Tree::Oak2, Tree::Birch3], &[[-5.0, 12.0, 0.74], [16.0, 12.0, 0.8], [18.6, 24.0, 0.74], [-19.0, 24.0, 0.7]]);
        b.hedge(6.0, -6.0, 19.0, 0.42, Some(4.0));
        for _ in 0..9 {
            let (u, v, h) = (6.0 + b.between(0.0, 10.0), b.between(12.0, 21.0), b.between(0.7, 1.2));
            b.block([u, v, 0.0], [0.6, 0.14, h], STONE);
        }
        b.post(-3.0, 9.0, 3.4, 18.0, 6.0);
    }

    pub fn terrace(b: &mut Lot) {
        b.terrace(0.0, 4.0);
        for i in 0..4 {
            if b.next() > 0.25 {
                b.car(-14.0 + f64::from(i) * 9.0, -2.6, true);
            }
        }
    }

    pub fn villas(b: &mut Lot) {
        b.villa(-10.5, 11.0);
        b.villa(10.5, 13.0);
        b.hedge(2.4, -19.0, 19.0, 0.50, Some(-10.0));
        b.trees(&GARDEN, &[[-18.4, 8.0, 0.7], [0.0, 9.0, 0.74], [1.4, 21.0, 0.9], [18.8, 7.0, 0.66], [-4.0, 25.0, 0.84]]);
        b.car(-1.8, 14.0, false);
    }

    pub fn cottages(b: &mut Lot) {
        b.cottage(-13.4, 4.0, Cottage::across(true));
        b.cottage(0.0, 9.0, Cottage::across(false));
        b.cottage(13.6, 5.0, Cottage::across(true));
        b.trees(&GARDEN, &[[-6.6, 5.0, 0.56], [6.8, 11.0, 0.7], [19.0, 14.0, 0.74], [-19.0, 15.0, 0.8]]);
        b.hedge(-0.4, 4.0, 19.0, 0.40, Some(13.0));
        b.hedge(0.4, -19.0, -4.0, 0.38, Some(-13.0));
    }

    pub fn inn(b: &mut Lot) {
        b.timbered(-7.0, 4.0, 15.0, false, true);
        b.timbered(6.4, 6.0, 9.0, true, false);
        b.cottage(16.6, 9.0, Cottage { wide: Some(7.0), ..Cottage::across(true) });
        b.word([-7.0, 3.2, 8.7], 1.05, INN, tint(1.0, 1.0, 0.2), 1.3);
        b.trees(&[Tree::Lime, Tree::Oak], &[[-18.0, 3.0, 0.8]]);
        for u in [-11.6, -2.6] {
            b.block([u, 1.4, 0.0], [1.8, 0.8, 0.75], WOOD);
            b.lamp(u, 1.8, 2.7, 12.0, 0.08);
            b.pool(u, 1.4, 3.0, 0.08);
        }
        b.person(-12.6, 1.2);
        b.person(-3.6, 1.0);
    }

    pub fn domes(b: &mut Lot) {
        b.domes(3.0, 18.0, 0.84);
        b.trees(&[Tree::Birch, Tree::Birch2, Tree::Birch3, Tree::Lime], &[[-17.6, 7.0, 0.8], [14.4, 9.0, 0.8], [18.6, 19.0, 0.9]]);
        b.pool(3.0, 13.0, 14.0, 0.10);
        b.hedge(4.0, -19.0, 19.0, 0.36, Some(3.0));
    }

    pub fn windmill(b: &mut Lot) {
        b.turn(2.0, 11.0, 0.0, 4.6, 15.0, turned::CHIMNEY, WHITE, of::PLASTER, 0.75, 1.0);
        b.turn(2.0, 12.6, 14.4, 3.0, 4.4, turned::DOME, WOOD, of::METAL, 0.4, 0.0);
        // An axle out of its cap, two beams across that, and on each of their four arms a sail: a lattice,
        // and the frame round it.
        const AXLE: f64 = 15.1;
        b.block([2.0, 9.9, AXLE - 0.35], [0.7, 3.2, 0.7], WOOD);
        b.block([2.0, 10.3, AXLE - 10.4], [0.34, 0.2, 20.8], WOOD);
        b.block([2.0, 10.3, AXLE - 0.17], [20.8, 0.2, 0.34], WOOD);
        for [u, y, w, h] in [[2.0, 1.2, 1.9, 9.0], [2.0, -10.2, 1.9, 9.0], [7.7, -0.95, 9.0, 1.9], [-3.7, -0.95, 9.0, 1.9]] {
            // Its rungs go across the arm.
            let stands = if h > w { 1.0 } else { 0.0 };
            b.cut_out([u, 10.2, AXLE + y], [w, 0.04, h], kind::RAIL, WHITE, 0.22, [stands, 0.48, 0.09, 0.0]);
            b.rail([u, 10.25, AXLE + y], w, h, WHITE, if w > h { 9.0 } else { 1.9 }, 0.2, 0.26);
        }
        b.cottage(-13.0, 7.0, Cottage { sort: Some(wall::PLASTER), wide: Some(11.0), ..Cottage::across(false) });
        b.trees(&GARDEN, &[[13.0, 14.0, 0.8], [18.0, 9.0, 0.7], [-4.0, 22.0, 0.8]]);
        b.pool(2.0, 8.0, 10.0, 0.12);
    }

    pub fn farm(b: &mut Lot) {
        b.barn(-10.0, 14.0);
        let sort = b.of(&[wall::BRICK, wall::PLASTER, wall::BOARDS]);
        b.cottage(9.0, 10.0, Cottage { sort: Some(sort), across: Some(false), wide: Some(13.0), floors: Some(2.0) });
        b.turn(-17.4, 17.0, 0.0, 1.9, 12.0, turned::SILO, PALE, of::CONCRETE, 0.2, 0.0);
        b.trees(&[Tree::Oak, Tree::Lime, Tree::Maple], &[[1.0, 7.0, 0.8], [18.6, 13.0, 0.8]]);
        for i in 0..9 {
            b.block([-18.0 + f64::from(i) * 4.5, 1.0, 0.0], [0.12, 0.12, 1.15], WOOD);
        }
        for y in [0.55, 1.0] {
            b.block([0.0, 1.0, y], [37.0, 0.05, 0.09], WOOD);
        }
    }
}

/// Every lot at the river has it: the wall at the water's edge, with its railing and bollards.
pub(crate) fn embankment(b: &mut Lot) {
    b.washed([0.0, -9.2, 0.0], [40.0, 0.7, 0.95], STONE, 0.04);
    b.rail([0.0, -9.0, 0.95], 40.0, 0.95, TAR, 0.42, 0.04, 0.0);
    for i in 0..4 {
        b.block([-15.0 + f64::from(i) * 10.0, -9.5, 0.0], [0.5, 0.4, 0.8], TAR);
    }
}

mod quay {
    use super::*;

    pub fn gables(b: &mut Lot) {
        let mut u = -19.8;
        for shape in b.shuffled([1.0, 0.0, 3.0, 2.0, 1.0, 4.0, 2.0]) {
            let w = b.between(5.4, 6.5);
            if u + w < 20.4 {
                let (high, wash) = (b.between(11.0, 18.0), if b.next() > 0.35 { 0.6 } else { 0.15 });
                b.gabled(u + w / 2.0, 0.0, w, Some(shape), Some(high), Some(wash));
            }
            u += w + 0.05;
        }
        b.boat(-9.0, -12.8, 13.0);
        b.boat(8.0, -12.8, 10.0);
        b.trees(&STREET, &[[-6.0, -4.0, 0.4], [13.0, -4.0, 0.42]]);
        b.church(6.0, 70.0, 1.0);
    }

    pub fn palace(b: &mut Lot) {
        let c = b.of(&[CREAM, SAND, WHITE]);
        b.wall([0.0, 5.0, 0.0], [39.0, 14.0, 5.2], wall::PLASTER, shade(c, 0.8), bays(0.5, 5.2, 3.25, 0.8));
        b.wall([0.0, 5.0, 5.2], [39.0, 14.0, 9.6], wall::TENEMENT, c, bays(0.6, 4.8, 3.25, 0.8));
        b.washed([0.0, 4.4, 14.8], [39.4, 15.0, 0.5], c, 0.12);
        b.roof([0.0, 4.7, 15.3], [39.0, 14.0, 5.0], COPPER, 5.0, 5.0);
        b.wall([0.0, 3.0, 0.0], [11.6, 4.0, 16.4], wall::TENEMENT, shade(c, 1.1), bays(0.8, 5.4, 3.8, 1.0));
        b.gable([0.0, 2.7, 16.4], [12.4, 4.0, 3.4], c, wall::BLANK, bays(0.0, 4.0, 12.0, 0.8));
        for (u, y, radius, h) in [(-17.0, 14.8, 3.0, 9.0), (0.0, 17.0, 4.4, 14.0), (17.0, 14.8, 3.0, 9.0)] {
            b.turn(u, 9.5, y, radius, h, turned::LANTERN, COPPER, of::METAL, 0.6, 0.0);
        }
        for i in 0..6 {
            b.turn((f64::from(i) - 2.5) * 2.1, 2.8, 5.2, 0.36, 10.4, turned::CHIMNEY, c, of::PLASTER, 1.2, 0.0);
        }
        b.pool(0.0, 0.0, 18.0, 0.10);
    }

    pub fn domes(b: &mut Lot) {
        b.domes(5.0, 9.0, 1.1);
        b.gabled(-17.0, 0.0, 6.0, None, None, None);
        b.trees(&[Tree::Lime, Tree::Oak2], &[[17.4, 3.0, 0.6], [18.0, 14.0, 0.7]]);
        b.boat(4.0, -12.8, 14.0);
        b.pool(5.0, 4.0, 15.0, 0.12);
    }

    /// A street down to the water, with the town hall at the end of it.
    pub fn bridge(b: &mut Lot) {
        b.town_house(-13.5, 0.0, 13.0, 13.0, 4.0);
        b.town_house(13.6, 0.0, 12.8, 13.0, 3.0);
        b.lane(0.0, 13.0, -4.0, 130.0);
        for [u, v, floors] in [[-13.6, 15.0, 4.0], [13.6, 15.0, 4.0], [-14.0, 36.0, 3.0], [14.0, 38.0, 4.0]] {
            b.town_house(u, v, 14.0, 19.0, floors);
        }
        b.town_hall(0.0, 96.0);
        b.boat(13.0, -12.8, 9.0);
    }

    pub fn wharf(b: &mut Lot) {
        for (i, u) in [-13.4, 0.0, 13.4].into_iter().enumerate() {
            let c = b.of(&[BRICK, DARK, CLAY]);
            let h = 15.0 + 2.0 * (i % 2) as f64;
            b.wall([u, 0.0, 0.0], [13.2, 20.0, h], wall::BRICK, c, bays(0.5, -3.0, 2.6, 0.35));
            b.gable([u, -0.1, h], [13.6, 20.6, 5.4], c, wall::BRICK, bays(0.5, 2.8, 3.0, 0.1));
            b.block([u, -1.3, h + 3.6], [0.3, 1.5, 0.3], TAR);
        }
        let word = b.of(&[STUDIO, VINYL, BISTRO]);
        b.word([0.0, -0.6, 11.2], 1.6, word, tint(0.0, 1.0, 0.0), 1.5);
        b.boat(-10.0, -12.8, 15.0);
        b.boat(10.0, -12.8, 12.0);
        for u in [-14.0, 0.0, 14.0] {
            b.lamp(u, -0.5, 4.2, 20.0, 0.12);
        }
    }

    pub fn cathedral(b: &mut Lot) {
        b.church(-2.0, 16.0, 1.35);
        b.trees(&[Tree::Lime, Tree::Lime, Tree::Willow], &[[-19.0, 4.0, 0.62], [10.0, 3.0, 0.6], [18.0, 5.0, 0.66]]);
        b.gabled(16.8, 9.0, 6.4, None, None, None);
        b.pool(-6.0, 8.0, 18.0, 0.10);
        b.boat(10.0, -12.8, 10.0);
    }

    pub fn row(b: &mut Lot) {
        b.tenement(-13.4, 0.0, 13.4, 4, 0.6);
        b.tenement(0.2, 0.2, 13.4, 3, 0.6);
        b.gabled(10.6, 0.0, 6.6, Some(1.0), None, None);
        b.gabled(17.2, 0.0, 6.2, Some(2.0), None, None);
        b.boat(0.0, -12.8, 16.0);
    }
}

mod far {
    use super::*;

    /// On a wooded hill.
    pub fn castle(b: &mut Lot) {
        const Y: f64 = 30.0;
        // How far the hill reaches, how high it is, and how deep its foot lies in the field.
        const REACH: f64 = 95.0;
        const HIGH: f64 = 34.0;
        const DEEP: f64 = 1.0;
        b.turn(0.0, 0.0, -DEEP, REACH, HIGH, turned::HILL, EARTH, of::PLASTER, 0.0, 0.0);
        for [u, v, radius, h] in [[-24.0, 82.0, 5.0, 24.0], [-6.0, 80.0, 4.0, 17.0], [13.0, 81.0, 6.4, 34.0], [27.0, 84.0, 4.4, 20.0]] {
            b.turn(u, v - radius, Y, radius, h, turned::TURRET, STONE, of::BRICK, 0.9, 1.0);
        }
        b.wall([1.0, 84.0, Y], [50.0, 14.0, 11.0], wall::BLANK, STONE, bays(0.0, 12.0, 60.0, 0.8));
        b.wall([3.0, 90.0, Y], [22.0, 14.0, 17.0], wall::TENEMENT, STONE, bays(0.5, 4.4, 3.6, 0.7));
        b.ridge([3.0, 89.0, Y + 17.0], [23.0, 15.0, 8.0], SLATE, STONE);
        const MANY: usize = 46;
        for i in 0..MANY {
            let turn = (i as f64 + b.next()) / MANY as f64 * PI;
            let out = 93.0 * b.between(0.16, 1.0).sqrt();
            let kind = b.of(&[Tree::Oak, Tree::Lime, Tree::Oak2, Tree::Spruce, Tree::Ash, Tree::Bush, Tree::Birch3]);
            let size = b.between(0.7, 1.0);
            let y = HIGH * rises(out / REACH) - DEEP - 0.4;
            b.tree(kind, turn.cos() * out, REACH - turn.sin() * out, size, y.max(-0.2));
        }
    }

    pub fn hamlet(b: &mut Lot) {
        b.at(6.0, 26.0);
        b.church(0.0, 0.0, 0.9);
        for [u, v] in [[-34.0, 6.0], [-17.0, 22.0], [30.0, 12.0], [44.0, 30.0], [-48.0, 30.0], [20.0, 48.0]] {
            b.at(u, v);
            b.cottage(0.0, 0.0, Cottage::default());
        }
        b.at(0.0, 0.0);
        let places = [[-26.0, 14.0, 1.0], [-6.0, 12.0, 1.0], [18.0, 18.0, 1.0], [37.0, 20.0, 1.0], [-42.0, 40.0, 1.0], [2.0, 52.0, 1.0]];
        b.trees(&[Tree::Lime, Tree::Oak2, Tree::Birch3, Tree::Ash], &places);
        for u in [-24.0, 0.0, 24.0] {
            b.lamp(u, 0.0, 5.0, 40.0, 0.18);
            b.pool(u, 0.0, 9.0, 0.10);
        }
    }

    /// A power line over the fields.
    pub fn masts(b: &mut Lot) {
        for i in 0..5 {
            let (u, v) = (-170.0 + f64::from(i) * 84.0, f64::from(i) * 14.0);
            b.steel([u, v, 0.0], [8.0, 8.0, 34.0], 5.0, 0.34, STEEL, 0.14);
            for y in [23.0, 29.0] {
                b.steel([u, v + 3.0, y], [19.0, 1.2, 1.6], 2.0, 0.22, STEEL, 1.0);
            }
        }
    }
}
