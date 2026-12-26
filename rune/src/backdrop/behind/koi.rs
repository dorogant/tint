//! Koi: something lives behind the glass. They come in over its upper edge, above a hand, keep up with it wherever it
//! goes, and leave the way they came when it does.

use super::{Dice, Glass, Hand, Play, Told, halves};
use std::f32::consts::TAU;

/// As many as there are, as designed and at the most.
const SHOAL: f32 = 6.0;
const MOST: usize = 12;
/// The places along one that its body is drawn through, how far they are from each other and how thick it is there, in
/// points. The last is its tail.
const JOINTS: usize = 7;
const LONG: f32 = 10.5;
const TAIL: f32 = 13.5;
const GIRTH: [f32; JOINTS] = [6.0, 9.6, 10.4, 8.6, 5.9, 3.0, 5.0];
/// The cells of a row: its head, the other joints, its colours.
const CELLS: usize = JOINTS + 1;
/// The fastest one swims after a hand, how fast it comes in, and how fast it leaves, in points a second.
const SWIMS: f32 = 1500.0;
const ENTERS: f32 = 520.0;
const LEAVES: f32 = 480.0;
/// How much faster one swims for every point it is away from its place.
const EAGER: f32 = 5.0;
/// Its tail beats no faster than that, in radians a second: the display's pictures would show it beat backwards.
const BEATS: f32 = 24.0;
/// How far above the glass nothing of its light is seen any more.
const UNSEEN: f32 = 40.0;
/// How many seconds they are out for when the cover lands.
const OUT: f32 = 1.1;
/// Two nearer than that make room.
const ROOM: f32 = 36.0;
/// Seconds after which the last of them are gone, however slowly they swim.
const HOME: f32 = 4.0;

struct Fish {
    /// Where its head is, which way that points, how fast it goes, and how far its tail has beaten.
    at: [f32; 2],
    points: f32,
    pace: f32,
    beat: f32,
    big: f32,
    /// Where it stays round a hand: in which direction and how far off.
    seat: f32,
    far: f32,
    joints: [[f32; 2]; JOINTS],
    /// It is above the glass, where nobody sees it.
    home: bool,
}

impl Fish {
    /// How long it is from its head to its tail's end.
    fn long(&self, size: f32) -> f32 {
        (LONG * (JOINTS - 2) as f32 + TAIL) * self.big * size
    }

    /// It comes in over the glass's upper edge there, and heads down.
    fn enter(&mut self, x: f32, size: f32) {
        self.at = [x, -UNSEEN];
        (self.points, self.pace, self.home) = (TAU / 4.0, ENTERS, false);
        let part = self.long(size) / (JOINTS - 1) as f32;
        self.joints = std::array::from_fn(|joint| [x, -UNSEEN - part * joint as f32]);
    }
}

pub(super) struct Koi {
    glass: Option<Glass>,
    /// How many there are, how large and how quick, 1 as designed.
    knobs: [f32; 3],
    shoal: Vec<Fish>,
    /// The cover that landed: its middle, and how far its edges are from that.
    cover: [f32; 3],
    /// Seconds a hand has been there, and that they are still out for that cover.
    been: f32,
    out: f32,
    /// Seconds since anything called them out.
    alone: f32,
}

impl Default for Koi {
    fn default() -> Koi {
        let cover = [150.0, 150.0, 117.0];
        Koi { glass: None, knobs: [1.0; 3], shoal: Vec::new(), cover, been: 0.0, out: 0.0, alone: 0.0 }
    }
}

impl Koi {
    fn stock(&mut self) {
        let mut dice = Dice::default();
        self.shoal = (0..MOST).map(|number| {
            let seat = number as f32 * TAU * 0.381_966 + dice.roll() * 0.4;
            let at = [0.0, -UNSEEN];
            Fish {
                at,
                points: seat,
                pace: 0.0,
                beat: dice.roll() * TAU,
                big: 0.78 + 0.44 * dice.roll(),
                seat,
                far: 30.0 + 40.0 * dice.roll(),
                joints: [at; JOINTS],
                home: true,
            }
        }).collect();
    }

    fn count(&self) -> usize {
        ((SHOAL * self.knobs[0]).round() as usize).clamp(1, MOST)
    }
}

impl Play for Koi {
    fn fit(&mut self, glass: Glass, knobs: [f32; 3]) {
        (self.glass, self.knobs) = (Some(glass), knobs);
        if self.shoal.is_empty() {
            self.stock();
        }
    }

    fn land(&mut self, [x, y]: [f32; 2], half: f32) {
        if [x, y, half].iter().all(|part| part.is_finite() && part.abs() < 1e5) {
            (self.cover, self.out) = ([x, y, half], OUT);
        }
    }

    fn step(&mut self, dt: f32, hand: &Hand) -> bool {
        let Some(glass) = self.glass.filter(|_| dt > 0.0) else { return false };
        let dt = dt.min(0.05);
        let there = hand.lit > 0.3 && hand.at.iter().chain(&hand.pace).all(|side| side.is_finite() && side.abs() < 1e5);
        self.been = if there { self.been + dt } else { 0.0 };
        self.out = (self.out - dt).max(0.0);
        self.alone = if there || self.out > 0.0 { 0.0 } else { self.alone + dt };
        let ([left, top, half], [_, size, quick]) = (self.cover, self.knobs);
        let count = self.count();
        let heads: Vec<[f32; 2]> = self.shoal.iter().take(count).map(|fish| fish.at).collect();
        let mut moves = self.out > 0.0;
        for (number, fish) in self.shoal.iter_mut().enumerate().take(count) {
            let (sin, cos) = fish.seat.sin_cos();
            let comes = there && self.been > number as f32 * 0.05;
            // Where it wants to be, and how fast that place goes: one that only swam to where the hand is would stay
            // behind for as long as the hand moves.
            let (goal, goes, fastest) = if comes {
                let lowest = (glass.size[1] - 60.0).max(15.0);
                ([hand.at[0] + cos * fish.far * 1.25, (hand.at[1] + sin * fish.far * 0.8).clamp(14.0, lowest)], hand.pace, SWIMS)
            } else if self.out > 0.0 {
                let down = half * (0.9 * (number % 2) as f32 - 0.6) + 12.0 * number as f32;
                ([left + half + 100.0 + 130.0 * (number % 3) as f32, top + down], [0.0; 2], ENTERS)
            } else {
                let gone = -fish.long(size) - UNSEEN;
                fish.home |= fish.at[1] < gone || self.alone > HOME;
                if fish.home {
                    fish.pace = 0.0;
                    continue;
                }
                // Further up than it has to go, or it would slow down on its way out.
                ([fish.at[0] + 40.0 * fish.points.cos(), gone - 150.0], [0.0; 2], LEAVES)
            };
            if fish.home {
                // Next to each other and not all in one place, above where they are wanted.
                fish.enter(goal[0] + cos * 30.0, size);
            }
            let [mut x, mut y] = [goal[0] - fish.at[0], goal[1] - fish.at[1]];
            let far = x.hypot(y);
            let eager = EAGER * quick;
            (x, y) = (x + goes[0] / eager, y + goes[1] / eager);
            let wanted = x.hypot(y) * eager;
            let wanted = if far < 5.0 && wanted < 40.0 { 0.0 } else { wanted.min(fastest * quick) };
            // Those that are nearly there hold their place, or two whose places are close would push each other for good.
            for (other, head) in heads.iter().enumerate().filter(|(other, _)| *other != number && far > ROOM) {
                let (beside, below) = (fish.at[0] - head[0], fish.at[1] - head[1]);
                let off = beside.hypot(below);
                if off < ROOM && off > 0.1 && wanted > 0.0 {
                    let by = (ROOM - off) * 2.0 / off * if other < number { 1.0 } else { 0.6 };
                    (x, y) = (x + beside * by, y + below * by);
                }
            }
            let mut turn = y.atan2(x) - fish.points;
            turn -= (turn / TAU).round() * TAU;
            let nimble = (3.4 + fish.pace / 38.0) * dt * quick;
            if wanted > 2.0 {
                fish.points += turn.clamp(-nimble, nimble);
            }
            let keeps = if wanted > fish.pace { 12.0 } else { 7.0 };
            fish.pace += (wanted * (0.35 + 0.65 * turn.cos().max(0.0)) - fish.pace) * (1.0 - (-dt * keeps).exp());
            if wanted < 1.0 && fish.pace < 0.8 {
                fish.pace = 0.0;
            }
            if fish.pace > 0.0 {
                fish.beat = (fish.beat + dt * (fish.pace * 0.062 + 1.4).min(BEATS)) % (TAU * 64.0);
            }
            let wag = fish.beat.sin() * (fish.pace / 60.0).min(1.0) * 0.42;
            let (sin, cos) = (fish.points + wag * 0.35).sin_cos();
            let lowest = (glass.size[1] - 30.0).max(9.0);
            fish.at = [fish.at[0] + cos * fish.pace * dt, (fish.at[1] + sin * fish.pace * dt).min(lowest)];
            fish.joints[0] = fish.at;
            for joint in 1..JOINTS {
                let ([ahead, over], [x, y]) = (fish.joints[joint - 1], fish.joints[joint]);
                let long = if joint == JOINTS - 1 { TAIL } else { LONG } * fish.big * size;
                let (mut back, mut down) = (x - ahead, y - over);
                let far = back.hypot(down);
                (back, down) = if far < 0.01 { (-cos, -sin) } else { (back / far, down / far) };
                let bends = (fish.beat - joint as f32 * 0.85).sin() * (fish.pace / 70.0).min(1.0) * 0.1 * joint as f32 / 3.0;
                fish.joints[joint] = [ahead + (back - down * bends) * long, over + (down + back * bends) * long];
            }
            moves |= fish.pace > 0.0;
        }
        moves
    }

    fn calm(&mut self) {
        (self.been, self.out, self.alone) = (0.0, 0.0, 0.0);
        self.stock();
    }

    fn field(&self) -> [u32; 2] {
        [CELLS as u32, MOST as u32]
    }

    fn tell(&mut self, told: &mut Told) {
        let count = self.count();
        if self.shoal.iter().take(count).all(|fish| fish.home) {
            return;
        }
        told.rows = 0..count;
        for (number, fish) in self.shoal.iter().take(count).enumerate() {
            let ([x, y], big) = (fish.at, fish.big * self.knobs[1]);
            // Half a float has eleven bits, and a window is wider than that: whole steps of 16 points, and the rest.
            let whole = [(x / 16.0).floor(), (y / 16.0).floor()];
            halves(&[whole[0], x - whole[0] * 16.0, whole[1], y - whole[1] * 16.0], &mut told.cells);
            for ([left, top], girth) in fish.joints.iter().zip(GIRTH).skip(1) {
                halves(&[left - x, top - y, girth * big, 0.0], &mut told.cells);
            }
            // How thick its head is, how far it goes from there, how much gold is in it, and whether there is anything of it.
            let gold = [0.95, 0.0, 0.85, 0.0, 1.0, 0.2][number % 6];
            let reach = LONG * (JOINTS - 2) as f32 + TAIL + UNSEEN;
            halves(&[GIRTH[0] * big, reach * big.max(0.6), gold, f32::from(u8::from(!fish.home))], &mut told.cells);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: f32 = 1.0 / 60.0;
    const COVER: [f32; 3] = [130.0, 130.0, 100.0];

    fn koi(knobs: [f32; 3]) -> Koi {
        let mut koi = Koi::default();
        koi.fit(Glass { size: [900.0, 300.0], rib: 7.0 }, knobs);
        koi.step(FRAME, &hand([0.0; 2], 0.0, 0.0));
        koi
    }

    fn hand(at: [f32; 2], lit: f32, pace: f32) -> Hand {
        Hand { at, lit, pace: [pace, 0.0], cover: Some(COVER) }
    }

    fn off(koi: &Koi, [x, y]: [f32; 2]) -> f32 {
        koi.shoal.iter().take(koi.count()).map(|fish| (fish.at[0] - x).hypot(fish.at[1] - y)).fold(0.0, f32::max)
    }

    /// How far the middle of them is from a hand that sweeps over the glass and back, on the mean and at the most, once
    /// they are there. The hand is as fast as `quickest` in the middle of its way.
    fn trails(quickest: f32) -> (f32, f32) {
        let mut koi = koi([1.0; 3]);
        let (reach, count) = (250.0, koi.count() as f32);
        let (mut sum, mut most) = (0.0f32, 0.0f32);
        for frame in 0..900 {
            let (sin, cos) = (frame as f32 * FRAME * quickest / reach).sin_cos();
            let x = 450.0 + reach * sin;
            koi.step(FRAME, &hand([x, 120.0], 1.0, quickest * cos));
            if frame >= 180 {
                let middle = koi.shoal[..koi.count()].iter().map(|fish| fish.at[0]).sum::<f32>() / count;
                (sum, most) = (sum + (middle - x).abs(), most.max((middle - x).abs()));
            }
        }
        (sum / 720.0, most)
    }

    #[test]
    fn they_keep_up_with_a_hand() {
        for quickest in [300.0, 800.0, 1600.0] {
            let (mean, most) = trails(quickest);
            println!("behind a hand at {quickest}: {mean:.0} on the mean, {most:.0} at the most");
            assert!(most < 0.13 * quickest + 30.0, "{most} behind a hand at {quickest}");
        }
    }

    #[test]
    fn they_come_to_a_hand_stay_there_and_leave() {
        for knobs in [[1.0; 3], [0.4, 0.6, 0.5], [2.0, 1.6, 1.8]] {
            let mut koi = koi(knobs);
            let mut told = Told::default();
            koi.tell(&mut told);
            assert!(told.rows.is_empty(), "they are seen before anybody comes");
            let comes = hand([500.0, 120.0], 1.0, 0.0);
            let rests = (0..900).position(|_| !koi.step(FRAME, &comes)).expect("they never stay") as f32 * FRAME;
            assert!(off(&koi, [500.0, 120.0]) < 130.0, "{knobs:?}: one stays away, {}", off(&koi, [500.0, 120.0]));
            let leaves = hand([500.0, 120.0], 0.0, 0.0);
            let gone = (0..900).position(|_| !koi.step(FRAME, &leaves)).expect("they never leave") as f32 * FRAME;
            assert!(rests < 9.0 && gone < HOME + 0.2, "{knobs:?} {rests} {gone}");
            let mut told = Told::default();
            koi.tell(&mut told);
            assert!(told.rows.is_empty(), "one is still out");
        }
    }

    #[test]
    fn they_come_in_and_leave_over_the_upper_edge_near_the_hand() {
        for across in [60.0, 500.0, 860.0] {
            let mut koi = koi([1.0; 3]);
            let there = hand([across, 200.0], 1.0, 0.0);
            let mut seen = [false; MOST];
            for _ in 0..60 {
                koi.step(FRAME, &there);
                for (fish, seen) in koi.shoal[..6].iter().zip(&mut seen).filter(|(fish, seen)| !fish.home && !**seen) {
                    *seen = true;
                    assert!(fish.at[1] < 0.0 && (fish.at[0] - across).abs() < 130.0, "one comes in at {:?}", fish.at);
                }
            }
            assert!(seen[..6].iter().all(|seen| *seen), "one never came");
            assert!(off(&koi, [across, 200.0]) < 130.0, "one is still {} away after a second", off(&koi, [across, 200.0]));
            while koi.step(FRAME, &Hand { lit: 0.0, ..there }) {}
            assert!(koi.alone < 2.0, "it took them {} s to leave", koi.alone);
            assert!(koi.shoal[..6].iter().all(|fish| fish.at[1] < -fish.long(1.0)), "one vanished on the glass");
        }
    }

    #[test]
    fn a_cover_that_lands_has_them_out_for_a_moment() {
        let mut koi = koi([1.0; 3]);
        koi.land([130.0; 2], 100.0);
        let mut far = 0.0f32;
        let mut pictures = 0;
        while koi.step(FRAME, &hand([0.0; 2], 0.0, 0.0)) {
            (far, pictures) = (far.max(koi.shoal[0].at[0]), pictures + 1);
        }
        let seconds = pictures as f32 * FRAME;
        assert!(far > COVER[0] + COVER[2] + 20.0 && seconds < OUT + HOME + 0.2, "{far} {seconds}");
    }
}
