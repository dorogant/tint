//! Strings: each rib holds a string. A hand catches it, pulls it along and lets it go, and it rings out, long and slow
//! on the left and quick on the right.
//!
//! A string is the sum of its first tones, which swing by themselves and die away, the high ones first. So it can't
//! go wrong however long a frame takes, as one worked out from place to place would.

use super::{Dice, Glass, Hand, Play, Told, halves};
use std::f32::consts::{PI, TAU};

const TONES: usize = 14;
/// In how many places it is told where a string is, from its top down.
const PLACES: usize = 64;
/// How far a hand pulls a string before that slips off, in points.
const REACH: f32 = 18.0;
/// How often a string swings in a second, the leftmost and the rightmost.
const SWINGS: [f32; 2] = [2.4, 5.6];
/// Quieter than this one is silent.
const SILENT: f32 = 0.012;
/// Past this a string that the cover plucks as it lands isn't under it any more, how fast that runs along the strings,
/// both in points, and how strongly it plucks.
const COVER: f32 = 96.0;
const RUNS: f32 = 640.0;
const LANDS: f32 = 11.0;

#[derive(Clone, Copy, Default)]
struct Str {
    /// How far each tone has swung to the side, in points, and how fast, in as many a radian.
    tones: [[f32; 2]; TONES],
    /// 0 to 1, and 0 is silent.
    loud: f32,
    /// How far down a hand holds it, 0 to 1.
    held: Option<f32>,
    /// Seconds until the landing cover plucks it, and to which side.
    late: Option<(f32, f32)>,
}

impl Str {
    /// Drawn `far` points to the side, `at` of the way down.
    fn bow(&mut self, at: f32, far: f32) {
        let at = at.clamp(0.06, 0.94);
        for (tone, [swung, pace]) in self.tones.iter_mut().enumerate() {
            let turns = (tone + 1) as f32 * PI;
            (*swung, *pace) = (2.0 * far / (turns * turns * at * (1.0 - at)) * (turns * at).sin(), 0.0);
        }
    }
}

pub(super) struct Strings {
    glass: Option<Glass>,
    /// How far they are pulled, how high they are tuned and how long they ring, 1 as designed.
    knobs: [f32; 3],
    strings: Vec<Str>,
    /// The sine and the cosine of each tone in each place.
    waves: Vec<[[f32; 2]; TONES]>,
    dice: Dice,
}

impl Default for Strings {
    fn default() -> Strings {
        let wave = |place: usize, tone: usize| <[f32; 2]>::from((PI * (tone + 1) as f32 * (place as f32 + 0.5) / PLACES as f32).sin_cos());
        let waves = (0..PLACES).map(|place| std::array::from_fn(|tone| wave(place, tone))).collect();
        Strings { glass: None, knobs: [1.0; 3], strings: Vec::new(), waves, dice: Dice::default() }
    }
}

impl Strings {
    fn reach(&self) -> f32 {
        REACH * self.knobs[0]
    }
}

/// Where the string of this number is held, from the glass's left edge.
fn middle(glass: Glass, number: usize) -> f32 {
    glass.size[0] / 2.0 + (number as f32 + 0.5 - glass.half() as f32) * glass.rib
}

impl Play for Strings {
    fn fit(&mut self, glass: Glass, knobs: [f32; 3]) {
        self.knobs = knobs;
        if self.glass != Some(glass) {
            self.glass = Some(glass);
            self.strings = vec![Str::default(); glass.ribs()];
        }
    }

    fn stir(&mut self, from: [f32; 2], hand: &Hand) {
        let (Some(glass), reach, [x, y]) = (self.glass, self.reach(), hand.at) else { return };
        if !(from[0] + from[1] + x + y).is_finite() {
            return;
        }
        let high = glass.size[1].max(1.0);
        for (number, string) in self.strings.iter_mut().enumerate() {
            let (was, is) = (from[0] - middle(glass, number), x - middle(glass, number));
            if string.held.is_none() {
                let crossed = was * is <= 0.0 && was != is;
                let down = from[1] + (y - from[1]) * (was / (was - is));
                if !crossed || !(0.0..=high).contains(&down) {
                    continue;
                }
                string.held = Some(down / high);
            }
            let at = string.held.unwrap_or(0.5);
            if is.abs() > reach || !(0.0..=high).contains(&y) {
                string.bow(at, reach * is.signum() * (0.78 + 0.22 * self.dice.roll()));
                (string.held, string.loud) = (None, 1.0);
            } else {
                string.held = Some(y / high);
                string.bow(y / high, is);
                string.loud = string.loud.max(is.abs() / reach);
            }
        }
    }

    /// It plucks them one after the other, away from itself.
    fn land(&mut self, [x, _]: [f32; 2], half: f32) {
        let Some(glass) = self.glass.filter(|_| (x + half).is_finite()) else { return };
        for (number, string) in self.strings.iter_mut().enumerate() {
            let away = middle(glass, number) - x;
            string.late = (away.abs() > COVER.max(half * 0.96)).then(|| ((away.abs() - COVER) / RUNS, away.signum()));
        }
    }

    fn step(&mut self, dt: f32, hand: &Hand) -> bool {
        let (count, reach, [_, tune, lasts]) = (self.strings.len().max(1) as f32, self.reach(), self.knobs);
        let mut moves = false;
        for (number, string) in self.strings.iter_mut().enumerate() {
            if let Some((waits, side)) = &mut string.late {
                *waits -= dt;
                let (waits, side) = (*waits, *side);
                moves = true;
                if waits <= 0.0 {
                    string.bow(0.34, LANDS * side * reach / REACH);
                    (string.late, string.loud) = (None, 0.8);
                }
            }
            if hand.lit < 0.35 {
                string.held = None;
            }
            if string.held.is_some() || string.loud == 0.0 || dt <= 0.0 {
                continue;
            }
            let share = number as f32 / count;
            let turns = TAU * (SWINGS[0] + (SWINGS[1] - SWINGS[0]) * share) * tune * dt;
            let mut left = 0.0;
            for (tone, [swung, pace]) in string.tones.iter_mut().enumerate() {
                let (sin, cos) = (turns * (tone + 1) as f32).sin_cos();
                let kept = (-(1.25 + 0.7 * share + 0.42 * (tone * tone) as f32) * dt / lasts).exp();
                (*swung, *pace) = ((*swung * cos + *pace * sin) * kept, (*pace * cos - *swung * sin) * kept);
                left += swung.hypot(*pace);
            }
            string.loud = string.loud.min(left / reach);
            if string.loud < SILENT {
                (string.loud, string.tones) = (0.0, Default::default());
            }
            moves = true;
        }
        moves
    }

    fn calm(&mut self) {
        self.strings.fill(Str::default());
    }

    fn field(&self) -> [u32; 2] {
        [PLACES as u32, self.strings.len() as u32]
    }

    fn tell(&mut self, told: &mut Told) {
        let Some(glass) = self.glass else { return };
        // A string may be a little further out than it was pulled, and is as wide as its blur.
        let past = ((self.reach() + 3.0) / glass.rib + 0.5).ceil().min(16.0);
        told.own = [glass.half() as f32, past, self.strings.len() as f32, 0.0];
        let rings = |string: &Str| string.loud > 0.0;
        let Some(first) = self.strings.iter().position(rings) else { return };
        told.rows = first..self.strings.iter().rposition(rings).unwrap_or(first) + 1;
        let high = glass.size[1].max(1.0);
        let mut row = [[0.0f32; 4]; PLACES];
        for number in told.rows.clone() {
            let string = &self.strings[number];
            row.fill([0.0; 4]);
            if rings(string) {
                let share = number as f32 / self.strings.len() as f32;
                let turns = if string.held.is_some() { 0.0 } else { TAU * (SWINGS[0] + (SWINGS[1] - SWINGS[0]) * share) * self.knobs[1] };
                let lit = 0.66 * string.loud.powf(0.8);
                for (cell, waves) in row.iter_mut().zip(&self.waves) {
                    let [mut to, mut pace, mut slope] = [0.0; 3];
                    for (tone, ([swung, swings], [sin, cos])) in string.tones.iter().zip(waves).enumerate() {
                        let higher = (tone + 1) as f32;
                        to += swung * sin;
                        pace += swings * sin * higher;
                        slope += swung * cos * higher;
                    }
                    // The first tone is loudest in the middle.
                    *cell = [to, (pace * turns / 260.0).abs().min(1.1), lit * (0.25 + 0.75 * waves[0][0]), slope * PI / high];
                }
            }
            halves(row.as_flattened(), &mut told.cells);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: f32 = 1.0 / 60.0;
    const GLASS: Glass = Glass { size: [700.0, 280.0], rib: 7.0 };
    const GONE: Hand = Hand { at: [0.0; 2], lit: 0.0, pace: [0.0; 2], cover: None };

    fn strung(knobs: [f32; 3]) -> Strings {
        let mut strings = Strings::default();
        strings.fit(GLASS, knobs);
        strings
    }

    fn hand(x: f32) -> Hand {
        Hand { at: [x, 140.0], lit: 1.0, pace: [0.0; 2], cover: None }
    }

    impl Strings {
        /// How far a string is to the side `down` of the way, 0 to 1.
        fn swung(&self, number: usize, down: f32) -> f32 {
            self.strings[number].tones.iter().enumerate().map(|(tone, [swung, _])| swung * (PI * (tone + 1) as f32 * down).sin()).sum()
        }
    }

    #[test]
    fn a_hand_catches_a_string_pulls_it_along_and_lets_it_go() {
        let mut strings = strung([1.0; 3]);
        // The one of the 50th rib is held at 353.5.
        strings.stir([345.0, 140.0], &hand(349.0));
        assert!(strings.strings[50].held.is_none() && strings.strings[49].held.is_some());
        strings.stir([349.0, 140.0], &hand(365.0));
        let pulled = strings.swung(50, 0.5);
        assert!((pulled - 11.5).abs() < 1.2, "it is {pulled} to the side for a hand 11.5 away");
        (0..30).for_each(|_| _ = strings.step(FRAME, &hand(365.0)));
        assert_eq!(strings.swung(50, 0.5), pulled, "what a hand holds moves by itself");
        strings.stir([365.0, 140.0], &hand(374.0));
        assert!(strings.strings[50].held.is_none(), "it doesn't slip off");
        let (mut turns, mut was) = (0, strings.swung(50, 0.5));
        for _ in 0..60 {
            assert!(strings.step(FRAME, &hand(374.0)));
            let is = strings.swung(50, 0.5);
            turns += usize::from(is * was < 0.0);
            was = is;
        }
        // Four swings in a second, there and back.
        assert!((7..=9).contains(&turns), "it crossed its place {turns} times in a second");
    }

    #[test]
    fn it_rings_out_sooner_on_the_right_and_as_long_as_it_is_set_to() {
        let rings = |number: usize, knobs: [f32; 3]| {
            let mut strings = strung(knobs);
            let x = middle(GLASS, number);
            strings.stir([x - 1.0, 100.0], &Hand { at: [x + 60.0, 100.0], ..hand(0.0) });
            assert!(strings.strings[number].loud == 1.0);
            let mut seconds = 0.0;
            while strings.strings[number].loud > 0.0 && seconds < 60.0 {
                strings.step(FRAME, &GONE);
                seconds += FRAME;
            }
            seconds
        };
        let (left, right, long, short) = (rings(4, [1.0; 3]), rings(90, [1.0; 3]), rings(4, [1.0, 1.0, 3.0]), rings(4, [1.0, 1.0, 0.3]));
        println!("{left} s on the left, {right} s on the right, {long} s at the most and {short} s at the least");
        assert!((2.0..5.0).contains(&left) && right < left && long > 2.5 * left && short < 0.4 * left);
    }

    #[test]
    fn a_hand_that_flies_past_plucks_all_it_crossed_and_one_past_the_glass_none() {
        let mut strings = strung([1.0; 3]);
        strings.stir([100.0, 100.0], &Hand { at: [600.0, 100.0], ..hand(0.0) });
        let ring = strings.strings.iter().filter(|string| string.loud == 1.0 && string.held.is_none()).count();
        assert!((67..=70).contains(&ring), "{ring} of the 71 it crossed");
        let mut told = Told::default();
        strings.step(FRAME, &GONE);
        strings.tell(&mut told);
        assert!((13..=15).contains(&told.rows.start) && (84..=87).contains(&told.rows.end), "{:?}", told.rows);
        strings.calm();
        strings.stir([100.0, 300.0], &Hand { at: [600.0, 300.0], ..hand(0.0) });
        assert!(!strings.step(FRAME, &GONE));
    }

    #[test]
    fn it_is_the_same_however_often_it_is_drawn() {
        let after = |frames: usize| {
            let mut strings = strung([1.0; 3]);
            strings.stir([345.0, 90.0], &Hand { at: [420.0, 90.0], ..hand(0.0) });
            (0..frames).for_each(|_| _ = strings.step(0.5 / frames as f32, &GONE));
            strings.swung(50, 0.3)
        };
        assert!((after(15) - after(120)).abs() < 0.01, "{} and {}", after(15), after(120));
    }

    #[test]
    fn the_cover_plucks_them_from_itself_outward() {
        let mut strings = strung([1.0; 3]);
        strings.land([130.0, 130.0], 100.0);
        let mut first = [None; 2];
        for frame in 0..60 {
            strings.step(FRAME, &GONE);
            for (first, number) in first.iter_mut().zip([40, 90]) {
                if first.is_none() && strings.strings[number].loud > 0.0 {
                    *first = Some(frame);
                }
            }
        }
        let [near, far] = first.map(|frame| frame.expect("it is plucked"));
        assert!(near < far, "{near} and {far}");
        assert!(strings.strings[18].loud == 0.0, "the ones under the cover");
    }
}
