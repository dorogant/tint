//! The land beside the line, in cells as long as a lot of houses. Each is laid out once, long before
//! it comes by, by how the song sounds then: woods, fields and lakes while it is quiet, villages and a
//! town over a river when it opens up. From then on it only passes.
//!
//! `x` is how far off something is, below 0 as everything beyond the glass; `y` is up, and `z` the way
//! the train goes, in metres.

use std::collections::VecDeque;
use std::f64::consts::{FRAC_PI_2, PI};
use std::ops::Range;

use bytemuck::{Pod, Zeroable};

use super::dice::{Dice, chance, wander};
use super::town::{self, CHURCHES, FAR, HAMLETS, HOMES, INN_LOT, LAMPS, LOT, Lamp, Lot, MILL, Plan, QUAY, SHORE, Thing, VILLAGE, kind};
use super::trees::{SHEET, Tree};

/// How many cells are laid out behind us and ahead. In a window 2.4 times as wide as it is high one
/// sees the woods at the end of the land, 460 metres off, up to 1050 metres ahead.
const BEHIND: i64 = 11;
const AHEAD: i64 = 26;

/// What is beside the line for a while.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Land {
    Wood,
    Field,
    Lake,
    Village,
    /// A town on the other bank of a river.
    Quay,
}

impl Land {
    /// How many cells it goes on for, and up to how many more. The town has no more lots than there
    /// are of its kind, so that none comes twice in it.
    fn long(self) -> [i64; 2] {
        match self {
            Land::Wood => [5, 3],
            Land::Field => [6, 3],
            Land::Lake => [10, 3],
            Land::Village => [6, 3],
            Land::Quay => [6, 2],
        }
    }

    /// How many cells more at either end, for the road or the river to come and to go.
    fn bend(self) -> i64 {
        if matches!(self, Land::Village | Land::Quay) { 2 } else { 0 }
    }

    fn is_wet(self) -> bool {
        matches!(self, Land::Lake | Land::Quay)
    }
}

/// What a song has the ride come to, while it is calm and while it is not.
const CALM: [Land; 5] = [Land::Wood, Land::Field, Land::Wood, Land::Lake, Land::Field];
const OPEN: [Land; 7] = [Land::Village, Land::Quay, Land::Field, Land::Lake, Land::Village, Land::Quay, Land::Wood];

#[derive(Clone, Copy)]
enum Field {
    /// Poplars along a road far off.
    Avenue,
    /// An oak here and there, and a hedge.
    Oak,
    /// Birches and willows behind a fence.
    Pasture,
    Orchard,
}

const FIELDS: [Field; 4] = [Field::Avenue, Field::Oak, Field::Pasture, Field::Orchard];

/// What grows in each wood, from the first to the last, and then all over again.
const WOODS: [&[Tree]; 5] = {
    use Tree::*;
    [
        &[Oak, Lime, Birch, Ash, Spruce, Oak2, Bare, Birch2],
        &[Birch, Birch2, Birch3, Birch, Spruce3, Birch2],
        &[Spruce, Spruce2, Spruce, Spruce3, Spruce2, Birch],
        &[Pine, Pine2, Pine, Pine2, Pine, Spruce3],
        &[Oak, Oak2, Leaning, Lime, Oak2, Ash],
    ]
};

/// A road or a river: it comes out of the distance, turns, goes along the line and leaves it the same
/// way. One that simply ended had cars drive into a lake and vanish.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Way {
    /// From where to where it goes along the line.
    from: f64,
    to: f64,
    /// How far off it does, how wide it turns there, and half its width.
    x: f64,
    turn: f64,
    half: f64,
}

const ROAD: Way = Way { from: 0.0, to: 0.0, x: -18.4, turn: 45.0, half: 3.2 };
const RIVER: Way = Way { from: 0.0, to: 0.0, x: -46.5, turn: 40.5, half: 30.5 };
/// How far off both come from and go to: behind the woods at the end of the land.
pub(crate) const AFAR: f64 = -330.0;

impl Way {
    /// How long its straight part far off is, before its first bend.
    fn lead(&self) -> f64 {
        self.x - self.turn - AFAR
    }

    fn long(&self) -> f64 {
        2.0 * self.lead() + PI * self.turn + self.to - self.from
    }

    /// Where one is after so many metres of it, and which way one looks: x and z each.
    fn at(&self, along: f64) -> [[f64; 2]; 2] {
        let (middle, bend) = (self.x - self.turn, FRAC_PI_2 * self.turn);
        let mut left = along - self.lead();
        if left < 0.0 {
            return [[middle + left, self.from - self.turn], [1.0, 0.0]];
        }
        if left < bend {
            let (sin, cos) = (left / self.turn).sin_cos();
            return [[middle + self.turn * sin, self.from - self.turn * cos], [cos, sin]];
        }
        left -= bend;
        if left < self.to - self.from {
            return [[self.x, self.from + left], [0.0, 1.0]];
        }
        left -= self.to - self.from;
        if left < bend {
            let (sin, cos) = (left / self.turn).sin_cos();
            return [[middle + self.turn * cos, self.to + self.turn * sin], [-sin, cos]];
        }
        [[middle - (left - bend), self.to + self.turn], [-1.0, 0.0]]
    }

    /// How far a place is from its middle; below 0 on the inner side of its bends. The shader has the
    /// same (`beside` in shaders/train/land.wgsl).
    #[cfg(test)]
    fn beside(&self, x: f64, z: f64) -> f64 {
        let past = (z - self.to).max(self.from - z).max(0.0);
        let off = x - (self.x - self.turn);
        if off > 0.0 && past > 0.0 { off.hypot(past) - self.turn } else { off.max(past) - self.turn }
    }
}

/// So much of one land.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Stretch {
    pub land: Land,
    /// How many of its land came before: each has other trees.
    nth: usize,
    /// Its first cell, and the first that isn't its own any more.
    first: i64,
    end: i64,
    /// What stands far off behind it (`FAR`), and in which cell.
    far: Option<(usize, i64)>,
}

impl Stretch {
    /// Where its houses are, or its water, without the bends at its ends: from which metre to which.
    fn inner(&self) -> [f64; 2] {
        [self.first + self.land.bend(), self.end - self.land.bend()].map(|cell| cell as f64 * LOT)
    }

    fn way(&self) -> Option<Way> {
        let [from, to] = self.inner();
        match self.land {
            Land::Village => Some(Way { from, to, ..ROAD }),
            Land::Quay => Some(Way { from, to, ..RIVER }),
            _ => None,
        }
    }
}

/// A tree as the shader is handed it: a card that turns with us.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct Leafy {
    /// Its foot, and how tall it is.
    pub at: [f32; 3],
    pub tall: f32,
    /// Where its picture is on the sheet: left, top, width and height, as shares of it.
    pub tile: [f32; 4],
    pub leaf: [f32; 3],
    pub bark: f32,
    /// Half its width; 1, or -1 to see it from the other side; half its depth; how far its middle is from its foot.
    pub half: f32,
    pub flip: f32,
    pub deep: f32,
    pub middle: f32,
}

/// Forty metres of the line and all that stands beside them, laid out from where the cell begins.
struct Cell {
    number: i64,
    solid: Vec<Thing>,
    cut: Vec<Thing>,
    lamps: Vec<Lamp>,
    trees: Vec<Leafy>,
}

fn one<T: Copy>(of: &[T], share: f64) -> T {
    of[(share * of.len() as f64) as usize % of.len()]
}

impl Cell {
    fn lay(number: i64, stretch: &Stretch, lot: Option<usize>) -> Cell {
        let mut cell = Cell { number, solid: Vec::new(), cut: Vec::new(), lamps: Vec::new(), trees: Vec::new() };
        cell.distance(stretch);
        match stretch.land {
            Land::Wood => cell.wood(WOODS[stretch.nth % WOODS.len()], stretch.nth % WOODS.len()),
            Land::Field => cell.field(FIELDS[stretch.nth % FIELDS.len()]),
            Land::Lake => cell.lake(stretch),
            Land::Village | Land::Quay => {
                let bend = stretch.land.bend();
                let (after, before) = (number - (stretch.end - bend), stretch.first + bend - 1 - number);
                if after < 0 && before < 0 {
                    cell.houses(stretch, lot);
                } else {
                    // Everything about a bend is laid out from the cell next to the houses.
                    let road = stretch.land == Land::Village;
                    match (after, before) {
                        (0, _) if road => cell.crossroads(0.0, 1.0),
                        (_, 0) if road => cell.crossroads(LOT, -1.0),
                        (0, _) => cell.river_bend(0.0, 1.0),
                        (_, 0) => cell.river_bend(LOT, -1.0),
                        _ => {}
                    }
                }
            }
        }
        if !matches!(stretch.land, Land::Quay) || lot.is_none() {
            cell.verge();
        }
        cell
    }

    /// The same chance for the same thing in the same place every time.
    fn chance(&self, which: i64) -> f64 {
        chance(self.number, which + 13)
    }

    /// One of a kind: a little taller or lower than its kind is, a little lighter or darker, seen from either side.
    fn plant(&mut self, kind: Tree, x: f64, z: f64, own: f64, size: f64) {
        self.plant_on(kind, [x, 0.0, z], own, size);
    }

    fn plant_on(&mut self, kind: Tree, at: [f64; 3], own: f64, size: f64) {
        let tile = kind.tile();
        let part = |by: f64| own * by % 1.0;
        let scale = size * (0.84 + 0.32 * own);
        let light = 0.80 + 0.45 * part(7.31);
        let [red, green, blue] = kind.leaves();
        let [across, down] = SHEET.map(|side| side as f32);
        self.trees.push(Leafy {
            at: at.map(|x| x as f32),
            tall: tile.tall * scale as f32,
            tile: [tile.x as f32 / across, tile.y as f32 / down, tile.width as f32 / across, tile.height as f32 / down],
            leaf: [red * light * (0.92 + 0.2 * part(3.7)), green * light, blue * light].map(|c| c as f32),
            bark: 1.0,
            half: tile.wide * 0.5 * scale as f32,
            flip: if part(13.7) > 0.5 { 1.0 } else { -1.0 },
            deep: tile.deep * scale as f32,
            middle: (tile.left + tile.wide * 0.5) * scale as f32,
        });
    }

    fn block(&mut self, at: [f64; 3], half: [f64; 3], color: [f64; 3]) {
        self.solid.push(Thing {
            at: at.map(|x| x as f32),
            half: half.map(|x| x as f32),
            kind: kind::BOX as f32,
            color: color.map(|c| c as f32),
            ..Thing::default()
        });
    }

    fn lamp(&mut self, at: [f64; 3], radius: f64, color: [f64; 3], kind: f64) {
        self.lamps.push(Lamp { at: at.map(|x| x as f32), radius: radius as f32, color: color.map(|c| c as f32), kind: kind as f32 });
    }

    /// A lot of houses, so far off.
    fn build(&mut self, plan: Plan, away: f64, beside: &[Plan]) {
        let mut lot = Lot::new(self.number * 57 + 63_352, away);
        plan(&mut lot);
        beside.iter().for_each(|more| more(&mut lot));
        self.solid.append(&mut lot.solid);
        self.cut.append(&mut lot.cut);
        self.lamps.append(&mut lot.lamps);
        for tree in lot.trees {
            self.plant_on(tree.kind, [tree.x, tree.y, tree.z], tree.chance, tree.size);
        }
    }

    /// What is far off wherever we are: the lights of farms and lanes, woods in belts at the end of
    /// the land with gaps in them, and now and then a castle, a hamlet or a power line.
    fn distance(&mut self, stretch: &Stretch) {
        for j in 0..5 {
            if self.chance(200 + j) > 0.35 {
                let far = 260.0 + 900.0 * self.chance(210 + j).powf(1.5);
                let at = [-far, 3.0 + 14.0 * self.chance(220 + j), LOT * self.chance(230 + j)];
                let color = if self.chance(240 + j) > 0.8 { town::tint((self.number + j).rem_euclid(4) as f64, 26.0, 0.0) } else { town::tint(LAMPS, 26.0, 0.0) };
                self.lamp(at, 0.22, color, 0.0);
            }
        }
        if self.chance(1) > 0.16 {
            let kind = match self.chance(2) {
                x if x > 0.55 => Tree::Belt,
                x if x > 0.22 => Tree::Belt2,
                _ => Tree::Belt3,
            };
            self.plant(kind, AFAR - 130.0 * self.chance(3), LOT * self.chance(4), self.chance(5), 1.15);
        }
        // How many cells away what stands on this stretch's horizon is. The castle's hill is 190 metres wide.
        let from_far = stretch.far.map_or(i64::MAX, |(_, cell)| (cell - self.number).abs());
        if stretch.land == Land::Field && from_far > 3 && self.chance(6) > 0.62 {
            let kind = if self.chance(7) > 0.5 { Tree::Belt3 } else { Tree::Belt };
            self.plant(kind, -190.0 - 60.0 * self.chance(8), LOT * self.chance(9), self.chance(10), 0.95);
        }
        if let Some((which, _)) = stretch.far.filter(|_| from_far == 0) {
            let (plan, away) = FAR[which];
            self.build(plan, away, &[]);
        }
    }

    /// What grows between the track and what lies beyond it.
    fn verge(&mut self) {
        for j in 0..7 {
            let kind = if self.chance(600 + j) > 0.45 { Tree::Verge } else { Tree::Verge2 };
            let (x, z) = (-13.7 - 1.4 * self.chance(610 + j), (j as f64 + self.chance(620 + j) * 0.6) * 5.7);
            self.plant(kind, x, z, self.chance(630 + j), 0.80 + 0.3 * self.chance(640 + j));
        }
    }

    /// Layer behind layer, no two alike: the front comes and goes, tall ones stand out over the rest,
    /// brushwood fills some of the gaps. It stands back behind a meadow, or it would shut the sky out
    /// for as long as it lasts.
    fn wood(&mut self, of: &[Tree], sort: usize) {
        const ROWS: [(f64, i64, f64, f64); 5] = [(-42.0, 5, 0.74, 0.34), (-50.0, 5, 0.92, 0.20), (-61.0, 5, 1.05, 0.12), (-76.0, 4, 1.16, 0.06), (-94.0, 4, 1.24, 0.0)];
        let sway = 13.0 * (wander(self.number as f64 * 0.53, 78) - 0.35);
        for (q, (x, many, size, gaps)) in (0..).zip(ROWS) {
            for j in 0..many {
                let place = q * 10 + j;
                let (off, own) = (self.chance(80 + place), self.chance(200 + place));
                if off < gaps {
                    continue;
                }
                let x = x - 8.0 * off - sway * (1.0 - q as f64 * 0.2);
                let z = (j as f64 + 1.7 * self.chance(140 + place) - 0.35) * LOT / many as f64;
                let size = size * (0.66 + 0.52 * self.chance(240 + place) + if own > 0.88 { 0.2 } else { 0.0 });
                self.plant(one(of, self.chance(20 + place)), x, z, own, size);
            }
        }
        let edge = -36.0 - sway;
        for j in 0..8 {
            if self.chance(300 + j) > 0.30 {
                let kind = one(&[Tree::Bush, Tree::Bush2, Tree::Bush3, Tree::Bush, Tree::Maple, Tree::Birch3, Tree::Bush3], self.chance(310 + j));
                let (x, z) = (edge - 9.0 * self.chance(320 + j), (j as f64 + self.chance(330 + j)) * 5.0);
                self.plant(kind, x, z, self.chance(340 + j), 0.62 + 0.7 * self.chance(350 + j));
            }
        }
        for j in 0..5 {
            let (x, z) = (edge + 3.0 - 5.0 * self.chance(360 + j), (j as f64 + self.chance(365 + j)) * 8.0);
            self.plant(Tree::Verge2, x, z, self.chance(370 + j), 1.1);
        }
        if self.chance(190) > 0.70 {
            let conifers = sort == 2 || sort == 3;
            let kinds: &[Tree] = if conifers { &[Tree::Spruce3, Tree::Birch3, Tree::Birch2] } else { &[Tree::Maple, Tree::Birch3, Tree::Leaning, Tree::Bare] };
            self.plant(one(kinds, self.chance(191)), -23.0 - 7.0 * self.chance(192), LOT * self.chance(193), self.chance(194), 0.82);
        }
    }

    fn field(&mut self, sort: Field) {
        match sort {
            Field::Avenue => {
                for j in 0..4 {
                    let kind = if self.chance(10 + j) > 0.5 { Tree::Poplar } else { Tree::Poplar2 };
                    let (x, z) = (-96.0 + 3.0 * self.chance(20 + j), j as f64 * 10.0 + 3.0 * self.chance(30 + j));
                    self.plant(kind, x, z, self.chance(40 + j), 0.94);
                }
                if self.chance(50) > 0.5 {
                    self.plant(Tree::Bush, -88.0, LOT * self.chance(51), self.chance(52), 1.0);
                }
            }
            Field::Orchard => {
                for (q, j) in (0..6).flat_map(|q| (0..6).map(move |j| (q, j))) {
                    let place = q * 6 + j;
                    if self.chance(700 + place) > 0.06 {
                        let (x, z) = (-27.0 - q as f64 * 7.2, j as f64 * 6.667 + 0.7 * self.chance(740 + place));
                        self.plant(Tree::Maple, x, z, self.chance(780 + place), 0.60);
                    }
                }
            }
            Field::Oak => {
                if self.chance(10) > 0.52 {
                    let kind = one(&[Tree::Oak, Tree::Oak2, Tree::Bare, Tree::Leaning, Tree::Lime], self.chance(11));
                    self.plant(kind, -36.0 - 34.0 * self.chance(12), LOT * self.chance(13), self.chance(14), 1.05);
                }
                for j in 0..5 {
                    let kind = one(&[Tree::Bush, Tree::Bush3, Tree::Bush2, Tree::Maple], self.chance(20 + j));
                    let (x, z) = (-104.0 - 5.0 * self.chance(30 + j), (j as f64 + self.chance(40 + j)) * 8.0);
                    self.plant(kind, x, z, self.chance(50 + j), 1.2);
                }
                if self.chance(60) > 0.5 {
                    let kind = one(&[Tree::Ash, Tree::Oak2, Tree::Lime], self.chance(61));
                    self.plant(kind, -106.0, LOT * self.chance(62), self.chance(63), 1.0);
                }
            }
            Field::Pasture => {
                for j in 0..2 {
                    if self.chance(10 + j) > 0.4 {
                        let kinds = [Tree::Birch, Tree::Maple, Tree::Willow, Tree::Leaning, Tree::Bush3, Tree::Birch2, Tree::Bare2];
                        let (x, z) = (-28.0 - 62.0 * self.chance(30 + j), LOT * self.chance(40 + j));
                        self.plant(one(&kinds, self.chance(20 + j)), x, z, self.chance(50 + j), 1.0);
                    }
                }
                for j in 0..8 {
                    self.block([-22.0, 0.62, f64::from(j) * 5.0], [0.05, 0.62, 0.05], [0.11, 0.095, 0.080]);
                }
                for y in [0.55, 1.05] {
                    self.block([-22.0, y, LOT / 2.0], [0.012, 0.012, LOT / 2.0], [0.09; 3]);
                }
            }
        }
    }

    fn lake(&mut self, stretch: &Stretch) {
        for j in 0..6 {
            if self.chance(10 + j) > 0.3 {
                let at = [-176.0 - 40.0 * self.chance(20 + j), 2.2 + 6.0 * self.chance(30 + j).powi(2), LOT * self.chance(40 + j)];
                let color = if self.chance(50 + j) > 0.72 { town::tint((self.number + j).rem_euclid(4) as f64, 34.0, 0.0) } else { town::tint(LAMPS, 34.0, 0.0) };
                self.lamp(at, 0.19, color, 0.0);
            }
        }
        let shore = [Tree::Birch, Tree::Willow, Tree::Spruce, Tree::Bush3, Tree::Pine, Tree::Oak, Tree::Poplar, Tree::Ash, Tree::Spruce2];
        for j in 0..7 {
            if self.chance(85 + j) > 0.2 {
                let (x, z) = (-171.0 - 20.0 * self.chance(88 + j) * (j % 2) as f64, (j as f64 + self.chance(100 + j)) * 5.7);
                self.plant(one(&shore, self.chance(60 + j)), x, z, self.chance(110 + j), 0.92 + 0.25 * self.chance(120 + j));
            }
        }
        for j in 0..4 {
            let (x, z) = (-168.0 - 3.0 * self.chance(125 + j), (j as f64 + self.chance(129 + j)) * 10.0);
            self.plant(Tree::Bush, x, z, self.chance(135 + j), 1.3);
        }
        // The reeds swell into a bank, thin out and leave the water open.
        for j in 0..14 {
            let z = (j as f64 + self.chance(140 + j)) * LOT / 14.0;
            let thick = wander((self.number as f64 + z / LOT) * 1.9, 77) - 0.46;
            if thick > 0.0 || self.chance(200 + j) > 0.93 {
                let kind = one(&[Tree::Reeds, Tree::Reeds2, Tree::Reeds, Tree::Reeds3, Tree::Reeds2], self.chance(150 + j));
                let size = (0.36 + 1.5 * thick.max(0.0)).min(0.80) * (0.72 + 0.50 * self.chance(240 + j));
                self.plant(kind, -17.6 - 4.4 * self.chance(160 + j), z, self.chance(220 + j), size);
            }
        }
        if self.chance(170) > 0.46 {
            let kinds = [Tree::Willow, Tree::Birch2, Tree::Birch, Tree::Willow, Tree::Leaning, Tree::Bush3, Tree::Bare];
            self.plant(one(&kinds, self.chance(171)), -16.4 - self.chance(172), LOT * self.chance(173), self.chance(174), 0.86);
        }
        // An island, a flat hill with a few trees on it. None where the lake ends.
        if self.chance(180) > 0.80 && self.number > stretch.first + 1 && self.number < stretch.end - 2 {
            let x = -84.0 - 30.0 * self.chance(181);
            self.cut.push(town::island([x, 20.0]));
            for j in 0..7 {
                let (turn, out) = ((j as f64 + self.chance(187 + j)) / 7.0 * 2.0 * PI, 7.6 * self.chance(192 + j).sqrt());
                let kind = one(&[Tree::Pine2, Tree::Birch3, Tree::Bush3, Tree::Spruce3, Tree::Pine, Tree::Bush, Tree::Reeds2], self.chance(182 + j));
                let at = [x + turn.cos() * out, town::dry(out) - 0.08, 20.0 + turn.sin() * out];
                self.plant_on(kind, at, self.chance(197 + j), 0.72);
            }
        }
        // A few houses on the other shore, each with its own light on the water, and none in the castle's hill.
        let from_far = stretch.far.map_or(i64::MAX, |(_, cell)| (cell - self.number).abs());
        if self.chance(7) > 0.42 && from_far > 2 {
            // One church for all of them, unless there is one in the hamlet behind.
            let church = stretch.far.is_none_or(|(which, _)| !HAMLETS.contains(&which)) && self.number == stretch.first + 3;
            let plan = if church { VILLAGE[CHURCHES[stretch.nth % CHURCHES.len()]] } else { one(&SHORE, self.chance(8)) };
            self.build(plan, 178.0, &[]);
        }
    }

    fn houses(&mut self, stretch: &Stretch, lot: Option<usize>) {
        let lot = lot.unwrap_or(0);
        let [from, to] = stretch.inner();
        let (first, last) = (self.number as f64 * LOT <= from, (self.number + 1) as f64 * LOT >= to);
        if stretch.land == Land::Quay {
            self.build(QUAY[lot % QUAY.len()], 86.0, &[town::embankment]);
            self.street_lamps(QUAY_LAMPS, 0.0);
            for j in 0..7 {
                if self.chance(600 + j) > 0.3 {
                    let kind = if self.chance(605 + j) > 0.5 { Tree::Verge } else { Tree::Verge2 };
                    let (x, z) = (-13.9 - 0.8 * self.chance(610 + j), (j as f64 + self.chance(620 + j) * 0.6) * 5.7);
                    self.plant(kind, x, z, self.chance(630 + j), 0.7);
                }
            }
            return;
        }
        self.build(VILLAGE[lot % VILLAGE.len()], 29.0, &[]);
        self.street_lamps(STREET_LAMPS, 1.2);
        if first || last {
            for j in 0..5 {
                let kind = one(&[Tree::Bush, Tree::Bush2, Tree::Bush3, Tree::Maple], self.chance(700 + j));
                let z = if first { j as f64 * 3.4 } else { LOT - j as f64 * 3.4 };
                self.plant(kind, -13.9 - 0.6 * self.chance(710 + j), z, self.chance(720 + j), 0.45 + 0.25 * self.chance(730 + j));
            }
        }
    }

    /// The lamps along a road or a quay; `arm`: how far each reaches out from its post.
    fn street_lamps(&mut self, row: LampRow, arm: f64) {
        const IRON: [f64; 3] = [0.05, 0.05, 0.055];
        let from = self.number as f64 * LOT;
        let mut stands = (from / row.each).ceil() * row.each;
        while stands < from + LOT {
            let z = stands - from;
            self.block([row.x - arm, row.y / 2.0, z], [0.07, row.y / 2.0, 0.07], IRON);
            if arm > 0.0 {
                self.block([row.x - arm / 2.0, row.y, z], [arm / 2.0 + 0.05, 0.05, 0.05], IRON);
            }
            self.lamp([row.x, row.y - 0.06, z], 0.16, town::tint(LAMPS, 40.0, 0.0), 0.0);
            self.lamp([row.x, row.y, z], 2.8, town::tint(LAMPS, 0.010, 0.0), 1.0);
            stands += row.each;
        }
    }

    /// Where the road of a village leaves the line, or comes to it: trees on both sides of it, far
    /// into the land. `end`: where the houses end, and `out` the way that leads on from there.
    fn crossroads(&mut self, end: f64, out: f64) {
        let kinds = one(&[[Tree::Poplar, Tree::Poplar2], [Tree::Lime, Tree::Ash], [Tree::Birch, Tree::Birch2], [Tree::Lime, Tree::Maple]], self.chance(400));
        for (side, j) in (0..2).flat_map(|side| (0..19).map(move |j| (side, j))) {
            let place = side * 20 + j;
            if self.chance(410 + place) > 0.08 {
                let x = -78.0 - 12.5 * j as f64 - 2.0 * self.chance(450 + place);
                let off = ROAD.turn + if side == 0 { -1.0 } else { 1.0 } * (6.2 + 0.8 * self.chance(490 + place));
                let own = self.chance(530 + place);
                self.plant(kinds[usize::from(self.chance(570 + place) > 0.5)], x, end + out * off, own, 0.74);
            }
        }
        // Inside the bend, and on its outer side.
        for j in 0..5 {
            let kind = one(&[Tree::Bush, Tree::Maple, Tree::Bush3, Tree::Birch3, Tree::Oak2, Tree::Bush2], self.chance(300 + j));
            let (x, off) = (-40.0 - 30.0 * self.chance(310 + j), 2.0 + 22.0 * self.chance(320 + j));
            self.plant(kind, x, end + out * off, self.chance(330 + j), 0.6 + 0.3 * self.chance(340 + j));
        }
        for j in 0..7 {
            let turn = (j as f64 + self.chance(350 + j)) / 7.0 * FRAC_PI_2;
            let reach = ROAD.turn + 7.0 + 7.0 * self.chance(360 + j);
            let kind = one(&[Tree::Bush, Tree::Bush2, Tree::Verge2, Tree::Bush3], self.chance(370 + j));
            let (x, off) = (ROAD.x - ROAD.turn + reach * turn.cos(), reach * turn.sin());
            self.plant(kind, x.min(-14.0), end + out * off, self.chance(380 + j), 0.5 + 0.3 * self.chance(390 + j));
        }
    }

    /// Where the river of a town leaves the line, or comes to it: trees on both banks of it.
    fn river_bend(&mut self, end: f64, out: f64) {
        let near = [Tree::Willow, Tree::Bush3, Tree::Lime, Tree::Poplar, Tree::Birch, Tree::Bush, Tree::Oak2, Tree::Ash];
        let [inner, outer] = [RIVER.turn - RIVER.half, RIVER.turn + RIVER.half];
        for (side, j) in (0..2).flat_map(|side| (0..16).map(move |j| (side, j))) {
            let place = side * 20 + j;
            let x = -96.0 - 14.0 * j as f64 - 9.0 * self.chance(410 + place);
            let off = if side == 0 { inner - 3.5 - 3.0 * self.chance(450 + place) } else { outer + 4.5 + 5.0 * self.chance(450 + place) };
            self.plant(one(&near, self.chance(490 + place)), x, end + out * off, self.chance(530 + place), 0.8 + 0.3 * self.chance(570 + place));
        }
        // The town's corner.
        for (j, [x, off]) in (0..).zip([[-80.6, 1.5], [-83.0, 4.6], [-88.0, 5.0]]) {
            self.plant(near[j as usize], x, end + out * off, self.chance(300 + j), 0.62);
        }
        // Reeds and bushes along the outer bank, where it comes close to us.
        for j in 0..22 {
            let turn = (0.10 + (j as f64 + self.chance(310 + j)) / 22.0 * 0.90) * FRAC_PI_2;
            let kind = one(&[Tree::Reeds, Tree::Reeds2, Tree::Bush, Tree::Reeds3, Tree::Bush3, Tree::Willow, Tree::Reeds2], self.chance(340 + j));
            let reach = outer + 2.6 + 3.0 * self.chance(370 + j) + if kind == Tree::Willow { 3.0 } else { 0.0 };
            let (x, off) = (RIVER.x - RIVER.turn + reach * turn.cos(), reach * turn.sin());
            self.plant(kind, x.min(-14.0), end + out * off, self.chance(395 + j), 0.55 + 0.25 * self.chance(420 + j));
        }
    }
}

/// Lamps along a road or a quay: how far off, how high, and how far from one to the next.
#[derive(Clone, Copy)]
struct LampRow {
    x: f64,
    y: f64,
    each: f64,
}

const STREET_LAMPS: LampRow = LampRow { x: -21.0, y: 7.0, each: 28.0 };
const QUAY_LAMPS: LampRow = LampRow { x: -79.5, y: 4.6, each: 20.0 };

fn shuffle<T>(list: &mut [T], dice: &mut Dice) {
    for i in (1..list.len()).rev() {
        list.swap(i, (dice.next() * (i + 1) as f64) as usize);
    }
}

/// The lots of a village: one church, one inn, a mill in half of them, and for the rest what there is more
/// of, no two alike side by side. Dealt from one pack for all villages, one of them had four churches.
fn village(nth: usize, many: usize, dice: &mut Dice) -> Vec<usize> {
    let mut lots = vec![CHURCHES[nth % CHURCHES.len()], INN_LOT];
    if nth % 4 < 2 {
        lots.push(MILL);
    }
    let mut homes = Deck::default();
    while lots.len() < many {
        lots.push(HOMES[homes.deal(HOMES.len(), dice)]);
    }
    loop {
        shuffle(&mut lots, dice);
        if lots.windows(2).all(|pair| pair[0] != pair[1]) {
            return lots;
        }
    }
}

/// Dealt like cards: each once before any comes again, and never the same twice running.
#[derive(Debug, Default)]
pub(crate) struct Deck {
    left: Vec<usize>,
    last: Option<usize>,
}

impl Deck {
    pub fn deal(&mut self, many: usize, dice: &mut Dice) -> usize {
        if self.left.is_empty() {
            self.left = (0..many).collect();
            shuffle(&mut self.left, dice);
            if self.left.last() == self.last.as_ref() && many > 1 {
                self.left.swap(0, many - 1);
            }
        }
        self.last = self.left.pop();
        self.last.unwrap_or(0)
    }
}

/// The whole of it.
pub(crate) struct Country {
    /// How far the train has come, in metres, and for how many seconds the cars have driven.
    gone: f64,
    time: f64,
    /// The cells in sight, from the last behind us to the farthest ahead, and the stretches they are of.
    cells: VecDeque<Cell>,
    stretches: VecDeque<Stretch>,
    dice: Dice,
    calm: Deck,
    open: Deck,
    far: Deck,
    /// What is still to be laid out of the village or the town that comes, the last of it first.
    lots: Vec<usize>,
    /// How many stretches of each land there were.
    seen: [usize; 5],
}

/// How the ride begins: the picture a window opens with.
const OPENING: [Stretch; 3] = [
    Stretch { land: Land::Field, nth: 0, first: -BEHIND, end: 5, far: Some((0, 2)) },
    Stretch { land: Land::Village, nth: 0, first: 5, end: 16, far: None },
    Stretch { land: Land::Lake, nth: 0, first: 16, end: 27, far: Some((1, 21)) },
];

impl Country {
    pub fn new() -> Country {
        let mut country = Country {
            gone: 0.0,
            time: 0.0,
            cells: VecDeque::new(),
            stretches: OPENING.into(),
            dice: Dice::new(8),
            calm: Deck::default(),
            open: Deck::default(),
            far: Deck { left: vec![2, 3], last: None },
            lots: Vec::new(),
            seen: [0; 5],
        };
        for stretch in OPENING {
            country.seen[stretch.land as usize] += 1;
        }
        country.come(false);
        country
    }

    /// So many metres on, in so many seconds. `loud`: whether the song has opened up.
    pub fn go(&mut self, metres: f64, seconds: f64, loud: bool) {
        self.gone += metres;
        self.time += seconds;
        self.come(loud);
    }

    pub fn gone(&self) -> f64 {
        self.gone
    }

    /// Lays out what comes into sight and forgets what has gone.
    fn come(&mut self, loud: bool) {
        let here = (self.gone / LOT).floor() as i64;
        let mut next = self.cells.back().map_or(-BEHIND, |cell| cell.number + 1);
        while next <= here + AHEAD {
            while self.stretches.back().is_none_or(|last| last.end <= next) {
                self.go_on(next, loud);
            }
            let stretch = *self.stretches.iter().find(|stretch| next < stretch.end).expect("a stretch for every cell");
            let bend = stretch.land.bend();
            if bend > 0 && next == stretch.first + bend {
                let many = (stretch.end - stretch.first - 2 * bend) as usize;
                self.lots = if stretch.land == Land::Village { village(stretch.nth, many, &mut self.dice) } else { (0..QUAY.len()).collect() };
                if stretch.land == Land::Quay {
                    shuffle(&mut self.lots, &mut self.dice);
                }
            }
            let inside = next >= stretch.first + bend && next < stretch.end - bend;
            let lot = if inside { self.lots.pop() } else { None };
            self.cells.push_back(Cell::lay(next, &stretch, lot));
            next += 1;
        }
        while self.cells.front().is_some_and(|cell| cell.number < here - BEHIND) {
            self.cells.pop_front();
        }
        while self.stretches.front().is_some_and(|stretch| stretch.end <= here - BEHIND) {
            self.stretches.pop_front();
        }
    }

    /// The next stretch, from the cell `first` on: never the land that was just there, and no water after water.
    fn go_on(&mut self, first: i64, loud: bool) {
        let last = self.stretches.back().map(|stretch| stretch.land);
        let land = loop {
            let land = if loud { OPEN[self.open.deal(OPEN.len(), &mut self.dice)] } else { CALM[self.calm.deal(CALM.len(), &mut self.dice)] };
            if last != Some(land) && !(land.is_wet() && last.is_some_and(Land::is_wet)) {
                break land;
            }
        };
        let [least, more] = land.long();
        let end = first + 2 * land.bend() + least + (self.dice.next() * more as f64) as i64;
        let far = matches!(land, Land::Field | Land::Lake).then(|| (self.far.deal(FAR.len(), &mut self.dice), (first + end) / 2));
        let nth = self.seen[land as usize];
        self.seen[land as usize] += 1;
        self.stretches.push_back(Stretch { land, nth, first, end, far });
    }

    /// Everything that can be seen from where the train is.
    pub fn gather(&self, look: &Look, sight: &mut Sight) {
        sight.clear();
        for cell in &self.cells {
            let from = (cell.number as f64 * LOT - self.gone) as f32;
            let moved = |thing: &Thing| Thing { at: [thing.at[0], thing.at[1], thing.at[2] + from], ..*thing };
            let seen = |thing: &Thing| look.sees(thing.at[0], thing.at[2], thing.half[0].hypot(thing.half[2]));
            sight.solid.extend(cell.solid.iter().map(moved).filter(seen));
            sight.cut.extend(cell.cut.iter().map(moved).filter(seen));
            for lamp in &cell.lamps {
                sight.lamp(look, Lamp { at: [lamp.at[0], lamp.at[1], lamp.at[2] + from], ..*lamp });
            }
            for tree in &cell.trees {
                sight.tree(look, Leafy { at: [tree.at[0], tree.at[1], tree.at[2] + from], ..*tree });
            }
        }
        for stretch in &self.stretches {
            if let Some(road) = stretch.way().filter(|_| stretch.land == Land::Village) {
                self.drive(&road, stretch.first, look, sight);
            }
        }
    }

    /// The cars on a village's road. All that go the same way are equally fast, or one would drive through another.
    fn drive(&self, road: &Way, village: i64, look: &Look, sight: &mut Sight) {
        const MANY: [usize; 2] = [3, 2];
        const FAST: [f64; 2] = [13.2, 14.6];
        for (way, many) in MANY.into_iter().enumerate() {
            for nth in 0..many {
                let own = |which: i64| chance(village, 2000 + which + (way * 40 + nth * 4) as i64);
                let along = ((nth as f64 + 0.6 * own(0)) / many as f64 * road.long() + FAST[way] * self.time).rem_euclid(road.long());
                let ahead = if way == 0 { 1.0 } else { -1.0 };
                let [[x, z], heading] = road.at(if way == 0 { along } else { road.long() - along });
                let [dx, dz] = heading.map(|d| d * ahead);
                // On the right-hand side of the road.
                let (x, z) = (x + dz * road.half / 2.0, z - dx * road.half / 2.0 - self.gone);
                if !look.sees(x as f32, z as f32, 3.0) {
                    continue;
                }
                sight.cut.push(town::car([x, z], [dx, dz], town::PAINTS[(own(1) * town::PAINTS.len() as f64) as usize % town::PAINTS.len()]));
                let lamps = if own(2) > 0.5 { [0.80, 0.90, 1.0] } else { [1.0, 0.90, 0.72] };
                let at = |front: f64, side: f64, y: f64| [x + dx * front + dz * side, y, z + dz * front - dx * side].map(|x| x as f32);
                let mut light = |at: [f32; 3], radius: f32, color: [f64; 3], strength: f64, kind: f32| {
                    sight.lamp(look, Lamp { at, radius, color: color.map(|c| (c * strength) as f32), kind });
                };
                for side in [-0.62, 0.62] {
                    light(at(2.12, side, 0.68), 0.075, lamps, 30.0, 0.0);
                    light(at(-2.12, side, 0.80), 0.070, [1.0, 0.07, 0.03], 16.0, 0.0);
                }
                light(at(7.0, 0.0, 0.0), 5.2, lamps, 0.050, 2.0);
            }
        }
    }

    /// The land's own numbers for the shader: at most four roads, waters and places with houses, the nearest.
    pub fn told(&self) -> Told {
        let mut told = Told::default();
        let mut near: Vec<&Stretch> = self.stretches.iter().filter(|stretch| stretch.land.is_wet() || stretch.land.bend() > 0).collect();
        let from = |stretch: &Stretch| (stretch.first as f64 * LOT - self.gone).max(self.gone - stretch.end as f64 * LOT);
        near.sort_by(|a, b| from(a).total_cmp(&from(b)));
        let (mut waters, mut roads, mut floors, mut rows) = (0, 0, 0, 0);
        let here = |[from, to]: [f64; 2]| [(from - self.gone) as f32, (to - self.gone) as f32];
        for stretch in near {
            let [z0, z1] = here(stretch.inner());
            if stretch.land.is_wet() && waters < 4 {
                // A lake ends a little before its last cell does: its shore wanders.
                (told.waters[waters], told.shores[waters]) = if stretch.land == Land::Lake {
                    ([z0 + 9.0, z1 - 9.0, -88.0, 34.0], [70.0, 1.0, 1.0, 1.0])
                } else {
                    ([z0, z1, RIVER.x as f32, RIVER.turn as f32], [RIVER.half as f32, 0.03, 0.30, 2.0])
                };
                waters += 1;
            }
            let row = match stretch.land {
                Land::Village => Some((STREET_LAMPS, 52.0)),
                Land::Quay => Some((QUAY_LAMPS, 34.0)),
                _ => None,
            };
            if let Some((row, strength)) = row.filter(|_| rows < 4) {
                told.rows[rows] = [row.x, row.y, row.each, -self.gone.rem_euclid(row.each)].map(|x| x as f32);
                told.stands[rows] = [z0, z1, strength, 0.0];
                rows += 1;
            }
            if stretch.land == Land::Village && roads < 4 {
                told.roads[roads] = [z0, z1, ROAD.x as f32, ROAD.turn as f32];
                roads += 1;
            }
            if stretch.land.bend() > 0 && floors < 4 {
                // Paving in the town, grass about a village.
                told.floors[floors] = [z0, z1, if stretch.land == Land::Quay { -77.0 } else { -13.6 }, if stretch.land == Land::Quay { 1.0 } else { 2.0 }];
                floors += 1;
            }
        }
        told
    }
}

/// What the shaders are told of the land in sight. A row that isn't there is all zeros.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Told {
    /// Where each begins and ends, how far off its middle is, how wide it turns or how round its corners are.
    pub waters: [[f32; 4]; 4],
    /// Half its width, how ragged its shore is along the line and in its bends, and 1 for a lake or 2 for a river.
    pub shores: [[f32; 4]; 4],
    pub roads: [[f32; 4]; 4],
    /// Where the ground of a place begins and ends and how near it comes; 1 paving, 2 grass.
    pub floors: [[f32; 4]; 4],
    /// Street lamps: how far off, how high, how far apart, and where one of them stands.
    pub rows: [[f32; 4]; 4],
    /// Where they begin and end, and how strong they are.
    pub stands: [[f32; 4]; 4],
}

/// Which way we look, and how far to the sides.
#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub sin: f32,
    pub cos: f32,
    /// The tangent of half the angle the widest view of the place has.
    pub wide: f32,
}

impl Look {
    /// Whether something so wide round this place can be seen at all.
    pub(crate) fn sees(&self, x: f32, z: f32, wide: f32) -> bool {
        let (far, side) = (x * self.sin + z * self.cos, (x * self.cos - z * self.sin).abs());
        far > -wide && side < far * self.wide + wide * (1.0 + self.wide)
    }
}

/// Trees and lamps that stand about as far off as one another. The trees are laid over what is behind
/// them, and so the lamps have to come in between, each where it stands.
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    pub trees: Range<u32>,
    pub lamps: Range<u32>,
    /// One over how far off that is.
    pub near: f32,
}

/// Where each layer ends, metres off.
const LAYERS: [f32; 24] = [
    600.0, 380.0, 260.0, 190.0, 145.0, 115.0, 95.0, 80.0, 68.0, 58.0, 50.0, 44.0, 38.5, 34.0, 30.0, 26.5, 23.5, 21.0, 18.5, 16.5, 14.5, 12.5, 10.0, 0.0,
];

/// What is in sight, as it is drawn. Kept from picture to picture for the room it has.
#[derive(Default)]
pub struct Sight {
    pub solid: Vec<Thing>,
    pub cut: Vec<Thing>,
    /// The farthest first, as the layers have them.
    pub trees: Vec<Leafy>,
    pub lamps: Vec<Lamp>,
    pub layers: Vec<Layer>,
    far_trees: Vec<(f32, Leafy)>,
    far_lamps: Vec<(f32, Lamp)>,
}

impl Sight {
    pub(crate) fn clear(&mut self) {
        self.solid.clear();
        self.cut.clear();
        self.trees.clear();
        self.lamps.clear();
        self.layers.clear();
        self.far_trees.clear();
        self.far_lamps.clear();
    }

    pub(crate) fn block(&mut self, at: [f32; 3], half: [f32; 3], color: [f32; 3]) {
        self.solid.push(Thing { at, half, kind: kind::BOX as f32, color, ..Thing::default() });
    }

    /// A bar across the line, `z` along it: from one place to another, each told by how far off and how high it is.
    pub(crate) fn strut(&mut self, [off, low]: [f32; 2], [to, high]: [f32; 2], z: f32, thick: f32, color: [f32; 3]) {
        let (at, half) = ([(off + to) / 2.0, (low + high) / 2.0, z], [(to - off) / 2.0, thick, thick]);
        self.solid.push(Thing { at, half, kind: kind::BOX as f32, color, made: [0.0, (high - low) / 2.0, 0.0, 0.0], ..Thing::default() });
    }

    pub(crate) fn lamp(&mut self, look: &Look, lamp: Lamp) {
        if look.sees(lamp.at[0], lamp.at[2], lamp.radius) {
            self.light(lamp);
        }
    }

    /// One of which that is settled.
    pub(crate) fn light(&mut self, lamp: Lamp) {
        self.far_lamps.push((lamp.at[0].hypot(lamp.at[2]), lamp));
    }

    fn tree(&mut self, look: &Look, tree: Leafy) {
        let far = tree.at[0].hypot(tree.at[2]);
        if far > 2.0 && look.sees(tree.at[0], tree.at[2], tree.half + tree.middle.abs()) {
            self.far_trees.push((far, tree));
        }
    }

    /// Puts the trees and the lamps in their layers, once all are there.
    pub(crate) fn sort(&mut self) {
        self.far_trees.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
        self.far_lamps.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
        let (mut tree, mut lamp, mut before) = (0, 0, LAYERS[0] * 1.5);
        for ends in LAYERS {
            let (first_tree, first_lamp) = (tree, lamp);
            while self.far_trees.get(tree).is_some_and(|(far, _)| *far >= ends) {
                tree += 1;
            }
            while self.far_lamps.get(lamp).is_some_and(|(far, _)| *far >= ends) {
                lamp += 1;
            }
            if tree > first_tree || lamp > first_lamp {
                let near = 1.0 / (ends * before).sqrt().max(6.0);
                self.layers.push(Layer { trees: first_tree as u32..tree as u32, lamps: first_lamp as u32..lamp as u32, near });
            }
            before = ends;
        }
        self.trees.extend(self.far_trees.iter().map(|(_, tree)| *tree));
        self.lamps.extend(self.far_lamps.iter().map(|(_, lamp)| *lamp));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How far inside the water a place is, by the shapes the shader is told, without the wandering of
    /// their shores. Below 0 it is dry.
    fn deep(told: &Told, [x, z]: [f32; 2]) -> f32 {
        if f64::from(x) < AFAR {
            return f32::NEG_INFINITY;
        }
        let waters = told.waters.iter().zip(&told.shores).filter(|(_, shore)| shore[3] > 0.0);
        let one = |(water, shore): (&[f32; 4], &[f32; 4])| {
            let &[from, to, middle, round] = water;
            if shore[3] == 1.0 {
                let (dx, dz) = ((x - middle).abs() - shore[0] + round, (z - (from + to) / 2.0).abs() - (to - from) / 2.0 + round);
                return round - dx.max(0.0).hypot(dz.max(0.0)) - dx.max(dz).min(0.0);
            }
            let way = Way { from: from.into(), to: to.into(), x: middle.into(), turn: round.into(), half: shore[0].into() };
            shore[0] - way.beside(x.into(), z.into()).abs() as f32
        };
        waters.map(one).fold(f32::NEG_INFINITY, f32::max)
    }

    /// A ride of sixty kilometres, a little further each time, now calm and now loud.
    fn ride(mut look: impl FnMut(&Country)) {
        let mut country = Country::new();
        for step in 0..1500 {
            look(&country);
            country.go(LOT, 2.0, step / 40 % 2 == 1);
        }
    }

    #[test]
    fn a_road_and_a_river_come_out_of_the_distance_and_go_back_there() {
        for way in [Way { from: 100.0, to: 380.0, ..ROAD }, Way { from: -40.0, to: 200.0, ..RIVER }] {
            let steps = (way.long() * 4.0) as usize;
            let mut last = way.at(0.0);
            for step in 1..=steps {
                let now = way.at(step as f64 * way.long() / steps as f64);
                let [dx, dz] = [now[0][0] - last[0][0], now[0][1] - last[0][1]];
                let went = dx.hypot(dz);
                assert!(went > 0.2 && went < 0.26, "a jump of {went} m at {:?}", now[0]);
                assert!((dx * now[1][0] + dz * now[1][1]) / went > 0.999, "looks aside at {:?}", now[0]);
                assert!(way.beside(now[0][0], now[0][1]).abs() < 0.01, "{:?} is off its middle", now[0]);
                last = now;
            }
            assert!((way.at(0.0)[0][0] - AFAR).abs() < 0.01 && (last[0][0] - AFAR).abs() < 0.01);
        }
    }

    #[test]
    fn nothing_stands_in_the_water_and_no_car_comes_near_it() {
        // Reeds do, and what is on an island.
        let reeds = [Tree::Reeds, Tree::Reeds2, Tree::Reeds3].map(|kind| [kind.tile().x as f32 / SHEET[0] as f32, kind.tile().y as f32 / SHEET[1] as f32]);
        let (mut wet, mut looked, mut cars) = (Vec::new(), 0, 0);
        ride(|country| {
            let told = country.told();
            // The cells in the middle, whose waters are all among the four told.
            for cell in country.cells.iter().filter(|cell| (cell.number as f64 * LOT - country.gone).abs() < 100.0) {
                let from = (cell.number as f64 * LOT - country.gone) as f32;
                for tree in &cell.trees {
                    looked += 1;
                    let at = [tree.at[0], tree.at[2] + from];
                    if tree.at[1] == 0.0 && !reeds.contains(&[tree.tile[0], tree.tile[1]]) && deep(&told, at) > 0.5 {
                        wet.push((cell.number, at, deep(&told, at), tree.tall));
                    }
                }
                for thing in cell.solid.iter().filter(|thing| thing.half[1] > 2.4 && thing.at[1] - thing.half[1] < 0.5) {
                    looked += 1;
                    let at = [thing.at[0], thing.at[2] + from];
                    if deep(&told, at) > 0.0 {
                        wet.push((cell.number, at, deep(&told, at), thing.half[1] * 2.0));
                    }
                }
            }
            let mut sight = Sight::default();
            country.gather(&Look { sin: -1.0, cos: 0.0, wide: 3.0 }, &mut sight);
            for car in sight.cut.iter().filter(|thing| thing.kind == kind::CAR as f32) {
                cars += 1;
                let shore = -deep(&told, [car.at[0], car.at[2]]);
                assert!(shore > 12.0, "a car {shore} m from the water at {:?}", car.at);
            }
        });
        assert!(looked > 100_000 && cars > 300, "{looked} things and {cars} cars");
        assert!(wet.is_empty(), "{} stand in water: {:?}", wet.len(), &wet[..wet.len().min(12)]);
    }

    #[test]
    fn a_village_has_one_church_and_no_two_lots_alike_side_by_side() {
        let mut dice = Dice::new(8);
        let [least, more] = Land::Village.long();
        for nth in 0..200 {
            let many = (least + nth as i64 % more) as usize;
            let lots = village(nth, many, &mut dice);
            assert_eq!(lots.len(), many);
            let count = |of: &[usize]| lots.iter().filter(|lot| of.contains(lot)).count();
            assert_eq!([count(&CHURCHES), count(&[INN_LOT])], [1, 1], "{lots:?}");
            assert!(count(&[MILL]) < 2 && count(&HOMES) > 2 && lots.windows(2).all(|pair| pair[0] != pair[1]), "{lots:?}");
        }
        // The lots are told by their number, so the lists have to go together.
        let all = [CHURCHES.as_slice(), &[INN_LOT, MILL], &HOMES].concat();
        assert!((0..VILLAGE.len()).all(|lot| all.contains(&lot)) && all.len() == VILLAGE.len());
        assert!(Land::Quay.long().iter().sum::<i64>() as usize <= QUAY.len() + 1);
    }

    #[test]
    fn the_land_goes_on_without_a_gap_and_never_twice_the_same() {
        let mut lands = Vec::new();
        ride(|country| {
            let numbers: Vec<_> = country.cells.iter().map(|cell| cell.number).collect();
            let here = (country.gone / LOT).floor() as i64;
            assert_eq!(numbers, (here - BEHIND..=here + AHEAD).collect::<Vec<_>>());
            for pair in country.stretches.iter().zip(country.stretches.iter().skip(1)) {
                assert_eq!(pair.0.end, pair.1.first);
                assert!(pair.0.land != pair.1.land && !(pair.0.land.is_wet() && pair.1.land.is_wet()), "{pair:?}");
            }
            let last = country.stretches.back().expect("a stretch");
            if lands.last().is_none_or(|(first, _)| *first != last.first) {
                lands.push((last.first, last.land));
            }
        });
        let count = |land| lands.iter().filter(|(_, one)| *one == land).count();
        let all = [Land::Wood, Land::Field, Land::Lake, Land::Village, Land::Quay].map(count);
        println!("{all:?} of {}", lands.len());
        assert!(all.iter().all(|many| *many >= lands.len() / 12), "{all:?}");
    }
}
