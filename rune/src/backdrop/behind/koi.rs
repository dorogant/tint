//! Koi: something lives behind the glass. They come out from under the page's cover to a hand, follow it, dart off when
//! it is quick, and swim home when it leaves.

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
/// The fastest one swims to a hand, and away from it, in points a second.
const SWIMS: f32 = 420.0;
const FLEES: f32 = 560.0;
/// A hand as fast as that frightens them, and for so many seconds.
const SCARE: f32 = 1300.0;
const SCARED: f32 = 0.5;
/// How many seconds they are out for when the cover lands.
const OUT: f32 = 1.1;
/// Two nearer than that make room.
const ROOM: f32 = 36.0;
/// Seconds after which the last of them are home, however slowly they swim.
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
    /// It is under the cover and stays there.
    home: bool,
}

pub(super) struct Koi {
    glass: Option<Glass>,
    /// How many there are, how large and how quick, 1 as designed.
    knobs: [f32; 3],
    shoal: Vec<Fish>,
    /// The cover they live under: its middle, and how far its edges are from that.
    cover: [f32; 3],
    /// Seconds a hand has been there, that they are still frightened, and still out for the cover that landed.
    been: f32,
    scared: f32,
    out: f32,
    /// Seconds since anything called them out.
    alone: f32,
}

impl Default for Koi {
    fn default() -> Koi {
        let cover = [150.0, 150.0, 117.0];
        Koi { glass: None, knobs: [1.0; 3], shoal: Vec::new(), cover, been: 0.0, scared: 0.0, out: 0.0, alone: 0.0 }
    }
}

impl Koi {
    fn stock(&mut self) {
        let mut dice = Dice::default();
        let [x, y, half] = self.cover;
        self.shoal = (0..MOST).map(|number| {
            let seat = number as f32 * TAU * 0.381_966 + dice.roll() * 0.4;
            let at = [x + seat.cos() * 0.3 * half, y + seat.sin() * 0.3 * half];
            Fish {
                at,
                points: seat,
                pace: 0.0,
                beat: dice.roll() * TAU,
                big: 0.78 + 0.44 * dice.roll(),
                seat,
                far: 46.0 + 44.0 * dice.roll(),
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

    fn land(&mut self, _at: [f32; 2], _half: f32) {
        self.out = OUT;
    }

    fn step(&mut self, dt: f32, hand: &Hand) -> bool {
        let Some(glass) = self.glass.filter(|_| dt > 0.0) else { return false };
        let dt = dt.min(0.05);
        if let Some(cover) = hand.cover.filter(|cover| cover.iter().all(|part| part.is_finite() && part.abs() < 1e5)) {
            // The page was scrolled or laid out anew: those that are home go along.
            if cover != self.cover {
                let by = [cover[0] - self.cover[0], cover[1] - self.cover[1]];
                for fish in self.shoal.iter_mut().filter(|fish| fish.home) {
                    for place in fish.joints.iter_mut().chain([&mut fish.at]) {
                        *place = [place[0] + by[0], place[1] + by[1]];
                    }
                }
                self.cover = cover;
            }
        }
        let there = hand.lit > 0.3 && hand.at.iter().all(|side| side.is_finite() && side.abs() < 1e5);
        self.been = if there { self.been + dt } else { 0.0 };
        self.scared = if there && hand.speed() > SCARE { SCARED } else { (self.scared - dt).max(0.0) };
        self.out = (self.out - dt).max(0.0);
        self.alone = if there || self.out > 0.0 { 0.0 } else { self.alone + dt };
        let ([left, top, half], [_, size, quick]) = (self.cover, self.knobs);
        let count = self.count();
        let heads: Vec<[f32; 2]> = self.shoal.iter().take(count).map(|fish| fish.at).collect();
        let mut moves = self.out > 0.0;
        for (number, fish) in self.shoal.iter_mut().enumerate().take(count) {
            let (sin, cos) = fish.seat.sin_cos();
            let comes = there && self.been > number as f32 * 0.07;
            let goal = if comes {
                let lowest = (glass.size[1] - 60.0).max(15.0);
                [hand.at[0] + cos * fish.far * 1.25, (hand.at[1] + sin * fish.far * 0.8).clamp(14.0, lowest)]
            } else if self.out > 0.0 {
                let down = half * (0.9 * (number % 2) as f32 - 0.6) + 12.0 * number as f32;
                [left + half + 100.0 + 130.0 * (number % 3) as f32, top + down]
            } else {
                [left + cos * half * 0.3, top + sin * half * 0.3]
            };
            let [mut x, mut y] = [goal[0] - fish.at[0], goal[1] - fish.at[1]];
            let far = x.hypot(y);
            if !comes && self.out <= 0.0 {
                // Nobody sees them there.
                fish.home |= far < half * 0.35 || self.alone > HOME;
                if fish.home {
                    if self.alone > HOME && far > half * 0.35 {
                        fish.at = goal;
                        fish.joints = [goal; JOINTS];
                    }
                    fish.pace = 0.0;
                    continue;
                }
            }
            fish.home = false;
            let mut wanted = if far < 5.0 { 0.0 } else { (far * 3.4).min(SWIMS) };
            if self.scared > 0.0 && comes {
                ([x, y], wanted) = ([fish.at[0] - hand.at[0], fish.at[1] - hand.at[1]], FLEES);
            }
            // Those that are nearly there hold their place, or two whose places are close would push each other for good.
            for (other, head) in heads.iter().enumerate().filter(|(other, _)| *other != number && far > ROOM) {
                let (beside, below) = (fish.at[0] - head[0], fish.at[1] - head[1]);
                let off = beside.hypot(below);
                if off < ROOM && off > 0.1 && wanted > 0.0 {
                    let by = (ROOM - off) * 2.0 / off * if other < number { 1.0 } else { 0.6 };
                    (x, y) = (x + beside * by, y + below * by);
                }
            }
            wanted *= quick;
            let mut turn = y.atan2(x) - fish.points;
            turn -= (turn / TAU).round() * TAU;
            let nimble = (3.4 + fish.pace / 38.0) * dt * quick;
            if wanted > 2.0 {
                fish.points += turn.clamp(-nimble, nimble);
            }
            let keeps = if wanted > fish.pace { 6.5 } else { 3.2 };
            fish.pace += (wanted * (0.35 + 0.65 * turn.cos().max(0.0)) - fish.pace) * (1.0 - (-dt * keeps).exp());
            if wanted < 1.0 && fish.pace < 0.8 {
                fish.pace = 0.0;
            }
            if fish.pace > 0.0 {
                fish.beat = (fish.beat + dt * (fish.pace * 0.062 + 1.4)) % (TAU * 64.0);
            }
            let wag = fish.beat.sin() * (fish.pace / 60.0).min(1.0) * 0.42;
            let (sin, cos) = (fish.points + wag * 0.35).sin_cos();
            let lowest = (glass.size[1] - 30.0).max(9.0);
            fish.at = [fish.at[0] + cos * fish.pace * dt, (fish.at[1] + sin * fish.pace * dt).clamp(8.0, lowest)];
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
        (self.been, self.scared, self.out, self.alone) = (0.0, 0.0, 0.0, 0.0);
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
            let reach = LONG * (JOINTS - 2) as f32 + TAIL + 40.0;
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

    #[test]
    fn they_come_to_a_hand_stay_there_and_swim_home() {
        for knobs in [[1.0; 3], [0.4, 0.6, 0.5], [2.0, 1.6, 1.8]] {
            let mut koi = koi(knobs);
            let mut told = Told::default();
            koi.tell(&mut told);
            assert!(told.rows.is_empty(), "they are seen before anybody comes");
            let comes = hand([500.0, 120.0], 1.0, 0.0);
            let rests = (0..900).position(|_| !koi.step(FRAME, &comes)).expect("they never stay") as f32 * FRAME;
            assert!(off(&koi, [500.0, 120.0]) < 130.0, "{knobs:?}: one stays away, {}", off(&koi, [500.0, 120.0]));
            let leaves = hand([500.0, 120.0], 0.0, 0.0);
            let gone = (0..900).position(|_| !koi.step(FRAME, &leaves)).expect("they never get home") as f32 * FRAME;
            assert!(rests < 9.0 && gone < HOME + 0.2, "{knobs:?} {rests} {gone}");
            assert!(off(&koi, [COVER[0], COVER[1]]) < COVER[2] * 0.7, "{knobs:?}: one isn't home");
            let mut told = Told::default();
            koi.tell(&mut told);
            assert!(told.rows.is_empty(), "one is still out");
        }
    }

    #[test]
    fn a_quick_hand_frightens_them() {
        let mut koi = koi([1.0; 3]);
        (0..240).for_each(|_| _ = koi.step(FRAME, &hand([500.0, 120.0], 1.0, 0.0)));
        let near = off(&koi, [500.0, 120.0]);
        koi.step(FRAME, &hand([500.0, 120.0], 1.0, 2000.0));
        (0..30).for_each(|_| _ = koi.step(FRAME, &hand([500.0, 120.0], 1.0, 0.0)));
        assert!(off(&koi, [500.0, 120.0]) > near + 60.0, "{near}, then {}", off(&koi, [500.0, 120.0]));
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
