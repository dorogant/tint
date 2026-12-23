//! Blocks: the glass is laid in square blocks that float. A hand presses them down, they tip towards it, and the swell
//! runs on through the others.

use super::{Glass, Hand, Play, Told, halves};

/// How wide a block is, in ribs of the glass the others have.
const SIDE: f32 = 20.0 / 7.0;
/// How deep a hand presses the one it is on, and how far round it, in points.
const DEEP: f32 = 1.25;
const ROUND: f32 = 46.0;
/// How hard a block is drawn to where it lies, and by the ones beside it, and how fast it loses its pace.
const PULL: f32 = 150.0;
const JOINED: f32 = 260.0;
const SLOWS: f32 = 8.5;
/// How far it tips for what lies lower beside it.
const TIPS: f32 = 1.35;
/// The longest step in seconds that a swell can be worked out in.
const STEP: f32 = 1.0 / 180.0;
/// How fast the ring runs that a cover makes as it lands, in points a second, and how deep it presses.
const RING: f32 = 620.0;
const FALLS: f32 = 0.9;
/// What moves less than that, and lies nearer to its place, is still.
const STILL: f32 = 0.02;
const FLAT: f32 = 0.004;

#[derive(Default)]
pub(super) struct Blocks {
    glass: Option<Glass>,
    /// How deep a hand presses, how far the swell carries and how long it lasts, 1 as designed.
    knobs: [f32; 3],
    /// How many there are beside each other and below each other, with one more at each edge that does as its neighbour.
    size: [usize; 2],
    side: f32,
    deep: Vec<f32>,
    pace: Vec<f32>,
    /// Where the cover landed, and how far the ring of that has run.
    ring: Option<([f32; 2], f32)>,
    /// Something lies off its place.
    seen: bool,
    /// The shader was told last that nothing does.
    flat: bool,
}

impl Blocks {
    fn middle(&self, across: usize, down: usize, wide: f32) -> [f32; 2] {
        let half = (self.size[0] - 2) as f32 / 2.0;
        [wide * 0.5 + (across as f32 - half - 0.5) * self.side, (down as f32 - 0.5) * self.side]
    }
}

impl Play for Blocks {
    fn fit(&mut self, glass: Glass, knobs: [f32; 3]) {
        self.knobs = knobs;
        if self.glass.replace(glass) == Some(glass) {
            return;
        }
        self.side = (glass.rib * SIDE).max(4.0);
        // Two meet in the middle of the glass.
        let half = ((glass.size[0] * 0.5 / self.side - 1e-3).ceil().clamp(1.0, Glass::MOST as f32 / 4.0)) as usize;
        let down = ((glass.size[1] / self.side - 1e-3).ceil().clamp(1.0, 128.0)) as usize;
        self.size = [2 * half + 2, down + 2];
        let cells = self.size[0] * self.size[1];
        (self.deep, self.pace) = (vec![0.0; cells], vec![0.0; cells]);
        (self.ring, self.seen, self.flat) = (None, false, false);
    }

    fn land(&mut self, at: [f32; 2], half: f32) {
        if at.iter().all(|side| side.is_finite()) {
            self.ring = Some((at, half * 0.8));
        }
    }

    fn step(&mut self, dt: f32, hand: &Hand) -> bool {
        let Some(glass) = self.glass.filter(|_| dt > 0.0) else { return false };
        let lit = if hand.at.iter().all(|side| side.is_finite()) { hand.lit } else { 0.0 };
        let wide = glass.size[0];
        if let Some((_, far)) = &mut self.ring {
            *far += RING * dt;
            self.ring.take_if(|(_, far)| *far > wide);
        }
        if lit <= 0.0 && self.ring.is_none() && !self.seen {
            return false;
        }
        let [across, down] = self.size;
        let [presses, carries, lasts] = self.knobs;
        // Where each is wanted.
        let mut wanted = vec![0.0f32; self.deep.len()];
        for column in 1..across - 1 {
            for row in 1..down - 1 {
                let [x, y] = self.middle(column, row, wide);
                let off = (x - hand.at[0]).powi(2) + (y - hand.at[1]).powi(2);
                let mut press = if lit > 0.0 { lit * DEEP * (-off / (ROUND * ROUND)).exp() } else { 0.0 };
                if let Some(([left, top], far)) = self.ring {
                    let past = (x - left).hypot(y - top) - far;
                    press += FALLS * (-past * past / 1200.0).exp() * (1.0 - far / wide).max(0.0);
                }
                wanted[column * down + row] = press * presses;
            }
        }
        let steps = (dt / STEP).ceil().clamp(1.0, 40.0);
        let (h, slows) = ((dt / steps).min(STEP), (-SLOWS / lasts.max(0.1) * (dt / steps).min(STEP)).exp());
        let joined = JOINED * carries;
        for _ in 0..steps as usize {
            let last = (across - 1) * down;
            self.deep.copy_within(down..2 * down, 0);
            self.deep.copy_within(last - down..last, last);
            for column in self.deep.chunks_exact_mut(down) {
                (column[0], column[down - 1]) = (column[1], column[down - 2]);
            }
            for column in 1..across - 1 {
                for row in 1..down - 1 {
                    let at = column * down + row;
                    let is = self.deep[at];
                    let round = [at - down, at + down, at - 1, at + 1].map(|other| self.deep[other]);
                    let beside = round.into_iter().sum::<f32>() - 4.0 * is;
                    self.pace[at] = (self.pace[at] + (PULL * (wanted[at] - is) + joined * beside) * h) * slows;
                }
            }
            for (deep, pace) in self.deep.iter_mut().zip(&self.pace) {
                *deep += pace * h;
            }
        }
        let (mut off, mut most) = (0.0f32, 0.0f32);
        for (deep, pace) in self.deep.iter().zip(&self.pace) {
            (off, most) = (off.max(deep.abs()), most.max(pace.abs()));
        }
        if off < FLAT && most < STILL && lit <= 0.0 && self.ring.is_none() {
            self.deep.fill(0.0);
            self.pace.fill(0.0);
            self.seen = false;
            return false;
        }
        self.seen = true;
        most >= STILL || self.ring.is_some()
    }

    fn calm(&mut self) {
        self.deep.fill(0.0);
        self.pace.fill(0.0);
        (self.ring, self.seen) = (None, false);
    }

    fn field(&self) -> [u32; 2] {
        [(self.size[1].max(3) - 2) as u32, (self.size[0].max(3) - 2) as u32]
    }

    fn tell(&mut self, told: &mut Told) {
        told.own = [self.side, 0.0, 0.0, 0.0];
        if !self.seen || self.size[0] < 3 {
            return;
        }
        let [across, down] = self.size;
        told.rows = 0..across - 2;
        for column in 1..across - 1 {
            for at in column * down + 1..column * down + down - 1 {
                let tips = |one: usize, other: usize| (self.deep[one] - self.deep[other]) * TIPS;
                halves(&[tips(at - down, at + down), tips(at - 1, at + 1), self.deep[at], 0.0], &mut told.cells);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: f32 = 1.0 / 60.0;

    fn blocks(knobs: [f32; 3]) -> Blocks {
        let mut blocks = Blocks::default();
        blocks.fit(Glass { size: [800.0, 280.0], rib: 7.0 }, knobs);
        blocks
    }

    fn at(blocks: &Blocks, column: usize, row: usize) -> f32 {
        blocks.deep[column * blocks.size[1] + row]
    }

    #[test]
    fn a_hand_presses_the_one_it_is_on_and_they_lie_level_again() {
        let mut blocks = blocks([1.0; 3]);
        assert_eq!((blocks.size, blocks.field()), ([42, 16], [14, 40]));
        let hand = Hand { at: blocks.middle(20, 7, 800.0), lit: 1.0, ..Hand::default() };
        let rests = (0..600).position(|_| !blocks.step(FRAME, &hand)).expect("it never rests under a hand");
        assert!(at(&blocks, 20, 7) > 0.4 && at(&blocks, 20, 7) > at(&blocks, 22, 7) && at(&blocks, 36, 7).abs() < 0.02);
        // The ones beside it tip towards it, each its own way.
        let mut told = Told::default();
        blocks.tell(&mut told);
        let tip = |column: usize| told.cells[((column - 1) * 14 + 6) * 8 + 1] >> 7;
        assert_ne!(tip(18), tip(22), "they tip the same way");
        let gone = (0..600).position(|_| !blocks.step(FRAME, &Hand::default())).expect("it never lies level");
        assert!(rests < 180 && gone < 180 && blocks.deep.iter().all(|deep| *deep == 0.0), "{rests} {gone}");
    }

    #[test]
    fn it_is_as_steady_with_every_knob_all_the_way_and_long_frames() {
        for (knobs, dt) in [([2.0, 2.5, 2.5], FRAME), ([2.0, 2.5, 2.5], 0.1), ([0.3, 0.0, 0.4], 0.004)] {
            let mut blocks = blocks(knobs);
            blocks.land([130.0; 2], 100.0);
            for step in 0..400 {
                let hand = Hand { at: [400.0 + 300.0 * (step as f32 * 0.3).sin(), 100.0], lit: 1.0, ..Hand::default() };
                blocks.step(dt, &hand);
            }
            assert!(blocks.deep.iter().all(|deep| deep.abs() < 6.0), "{knobs:?} at {dt} s");
        }
    }
}
