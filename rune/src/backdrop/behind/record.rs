//! Record: it is still in its sleeve. It slides out behind the glass as a hand comes, and the hand can spin it.

use super::spring::Spring;
use super::{Glass, Hand, Play, Told, halves};
use std::f32::consts::TAU;
use tint_song::beat::BeatDetector;

/// How far it comes out and how large it is, as shares of half the cover's side.
const OUT: f32 = 1.2;
const BIG: f32 = 0.95;
/// How fast it turns as it comes out, and at the most, in radians a second, and how fast it slows.
const COMES: f32 = 5.2;
const FASTEST: f32 = 16.0;
const SLOWS: f32 = 0.85;
/// Slower than that it stands.
const STILL: f32 = 0.06;
/// How many seconds it stays out for when the cover lands.
const LANDS: f32 = 1.5;

pub(super) struct Record {
    glass: Option<Glass>,
    /// How far it comes out, how easily it spins and how it shines, 1 as designed.
    knobs: [f32; 3],
    cover: [f32; 3],
    out: Spring,
    wanted: f32,
    /// How far it has turned, and how fast it does.
    turned: f32,
    pace: f32,
    landed: f32,
}

impl Default for Record {
    fn default() -> Record {
        let (out, cover) = (Spring::default(), [150.0, 150.0, 117.0]);
        Record { glass: None, knobs: [1.0; 3], cover, out, wanted: 0.0, turned: 0.0, pace: 0.0, landed: 0.0 }
    }
}

impl Record {
    fn middle(&self) -> [f32; 2] {
        let [x, y, half] = self.cover;
        [x + self.out.at * OUT * half, y]
    }

    fn is_in(&self) -> bool {
        self.out.at.abs() < 0.004 && self.wanted == 0.0
    }
}

impl Play for Record {
    fn fit(&mut self, glass: Glass, knobs: [f32; 3]) {
        (self.glass, self.knobs) = (Some(glass), knobs);
    }

    fn land(&mut self, _at: [f32; 2], _half: f32) {
        self.landed = LANDS;
    }

    fn step(&mut self, dt: f32, hand: &Hand) -> bool {
        let Some(glass) = self.glass.filter(|_| dt > 0.0) else { return false };
        if let Some(cover) = hand.cover.filter(|cover| cover.iter().all(|part| part.is_finite())) {
            self.cover = cover;
        }
        let there = hand.lit > 0.3 && hand.at.iter().chain(&hand.pace).all(|part| part.is_finite());
        self.landed = (self.landed - dt).max(0.0);
        let ([x, y, half], [far, spins, _]) = (self.cover, self.knobs);
        // The further away the hand is, the less of it looks out.
        let wide = (glass.size[0] - x - 3.0 * half).max(1.0);
        let wanted = match () {
            () if there => far * (1.0 - 0.28 * BeatDetector::smoothstep(0.0, 1.0, (hand.at[0] - x - 3.0 * half) / wide)),
            () if self.landed > 0.0 => far * 0.8,
            () => 0.0,
        };
        if self.wanted == 0.0 && wanted > 0.0 {
            self.pace += COMES * spins;
        } else if self.wanted > 0.0 && wanted == 0.0 {
            self.pace -= 0.8 * COMES * spins;
        }
        self.wanted = wanted;
        let slides = self.out.step(wanted, 0.62, 0.16, dt);
        let middle = self.middle();
        let from = [hand.at[0] - middle[0], hand.at[1] - middle[1]];
        let (off, over) = (from[0].hypot(from[1]), (hand.at[0] - x).abs().max((hand.at[1] - y).abs()) < half);
        if there && !over && off < BIG * half && off > 0.1 * half && hand.speed() > 20.0 {
            // It is dragged along under the hand.
            let by = (from[0] * hand.pace[1] - from[1] * hand.pace[0]) / (off * off) * spins;
            self.pace += (by - self.pace) * (1.0 - (-10.0 * dt).exp());
        }
        self.pace = self.pace.clamp(-FASTEST, FASTEST) * (-SLOWS * dt).exp();
        if self.pace.abs() < STILL || self.is_in() {
            self.pace = 0.0;
        }
        self.turned = (self.turned + self.pace * dt) % TAU;
        slides || self.pace != 0.0 || self.landed > 0.0
    }

    fn calm(&mut self) {
        *self = Record { glass: self.glass, knobs: self.knobs, cover: self.cover, ..Record::default() };
    }

    fn field(&self) -> [u32; 2] {
        [1, 1]
    }

    fn tell(&mut self, told: &mut Told) {
        if self.is_in() {
            return;
        }
        let [x, y] = self.middle();
        told.own = [x, y, self.turned, BIG * self.cover[2]];
        told.rows = 0..1;
        // Under the cover's edge nothing of it is to be seen, whatever its corners are.
        halves(&[self.knobs[2], self.out.at.clamp(0.0, 1.0), 0.0, 0.0], &mut told.cells);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: f32 = 1.0 / 60.0;
    const COVER: [f32; 3] = [130.0, 130.0, 100.0];

    fn record() -> Record {
        let mut record = Record::default();
        record.fit(Glass { size: [900.0, 300.0], rib: 7.0 }, [1.0; 3]);
        record
    }

    fn hand(at: [f32; 2], lit: f32, pace: [f32; 2]) -> Hand {
        Hand { at, lit, pace, cover: Some(COVER) }
    }

    fn is_told(record: &mut Record) -> bool {
        let mut told = Told::default();
        record.tell(&mut told);
        !told.rows.is_empty()
    }

    #[test]
    fn it_comes_out_to_a_hand_and_goes_back_in() {
        let mut record = record();
        assert!(!is_told(&mut record));
        let there = hand([500.0, 120.0], 1.0, [0.0; 2]);
        let rests = (0..900).position(|_| !record.step(FRAME, &there)).expect("it never stands") as f32 * FRAME;
        let [x, y] = record.middle();
        assert!(is_told(&mut record) && (230.0..255.0).contains(&x) && y == 130.0 && record.turned != 0.0, "{x} {y}");
        let gone = (0..900).position(|_| !record.step(FRAME, &hand([500.0, 120.0], 0.0, [0.0; 2]))).expect("it stays out") as f32 * FRAME;
        assert!(!is_told(&mut record) && rests < 6.5 && gone < 3.0, "{rests} {gone}");
    }

    #[test]
    fn a_hand_spins_it_its_own_way_and_only_where_it_is_seen() {
        let (beside, over) = ([300.0, 130.0], [245.0, 70.0]);
        for (at, pace, way) in [(beside, [0.0, 600.0], 1.0), (beside, [0.0, -600.0], -1.0), (over, [600.0, 0.0], 1.0)] {
            let mut record = record();
            while record.step(FRAME, &hand([600.0, 130.0], 1.0, [0.0; 2])) {}
            (0..12).for_each(|_| _ = record.step(FRAME, &hand(at, 1.0, pace)));
            assert!(record.pace * way > 2.0, "{} for a hand at {at:?} that goes {pace:?}", record.pace);
            assert!(record.pace.abs() <= FASTEST);
        }
        let mut record = record();
        while record.step(FRAME, &hand([600.0, 130.0], 1.0, [0.0; 2])) {}
        (0..12).for_each(|_| _ = record.step(FRAME, &hand([200.0, 170.0], 1.0, [0.0, 600.0])));
        assert_eq!(record.pace, 0.0, "it is spun through the cover");
    }

    #[test]
    fn it_looks_out_for_a_moment_when_the_cover_lands() {
        let mut record = record();
        record.land([130.0; 2], 100.0);
        let mut most = 0.0f32;
        while record.step(FRAME, &hand([0.0; 2], 0.0, [0.0; 2])) {
            most = most.max(record.out.at);
        }
        assert!((0.75..0.95).contains(&most) && !is_told(&mut record), "{most}");
    }
}
