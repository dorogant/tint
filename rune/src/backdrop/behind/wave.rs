//! Wave: what the pointer stirs up runs along the ribs and on from each to the next, and they swing back. Every rib
//! is a string of light, held to its place.
//!
//! It is a wave on a grid, a column to a rib and its cells as high as a rib is wide, which the
//! processor works out. Rings drawn from a formula were tried first: a hand draws a whole line of
//! them, and they lay over each other like scales.

use super::{Glass, Hand, Play, Told, fours};

/// How high a glass its cells are for, in points: as high as there is one. A lower one shows as many as it has room for.
const HIGH: f32 = 301.0;

/// How fast it runs, in cells a second.
const PACE: f32 = 28.0;
/// How strongly a rib is held to its place: it would swing by itself in half a second. Without it the
/// light fills all that the wave has crossed. With it there are two wings, and calm glass between them.
const HELD: f32 = 135.0;
/// The share of its pace that it loses in a second, as the exponent of a decay. After half a second a
/// quarter of the wave is left, and it never comes further than the glass is high.
const LOST: f32 = 5.6;
/// How fast the pointer has it rise over each cell that it crosses, in heights a second, and how wide
/// a place it pushes up, in cells.
const PUSH: f32 = 17.0;
const WIDE: f32 = 1.15;
/// How fast the cover does, in the ring that it lands with, and how far that is from its edge.
const LANDS: f32 = 11.0;
const ROUND: f32 = 1.1;
/// The longest step it is worked out in, in seconds. In one that took it past the next cell it would grow.
const STEP: f32 = 1.0 / 120.0;
/// One that is lower than this changes no pixel by more than a step of the display's.
const FLAT: f32 = 0.01;

/// Both grids go column by column, with a border one cell wide that is a mirror: from the edges of
/// the glass it comes back.
#[derive(Default)]
pub(super) struct Wave {
    glass: Option<Glass>,
    columns: usize,
    rows: usize,
    /// How high it is pushed, how fast it runs and how long it lasts, 1 as designed.
    knobs: [f32; 3],
    height: Vec<f32>,
    /// How fast each cell rises.
    pace: Vec<f32>,
    runs: bool,
}

impl Wave {
    /// A place on the glass, in cells from its upper left corner.
    fn cell(&self, [x, y]: [f32; 2]) -> [f32; 2] {
        let Some(glass) = self.glass else { return [f32::NAN; 2] };
        [(x - glass.size[0] / 2.0) / glass.rib + self.columns as f32 / 2.0, y / glass.rib]
    }

    /// The cells of a column with its borders.
    fn tall(&self) -> usize {
        self.rows + 2
    }

    /// From now on it moves.
    fn wake(&mut self) {
        if !self.runs {
            self.runs = true;
            let cells = (self.columns + 2) * self.tall();
            for grid in [&mut self.height, &mut self.pace] {
                grid.clear();
                grid.resize(cells, 0.0);
            }
        }
    }

    /// The cells round this one begin to rise.
    fn push(&mut self, [x, y]: [f32; 2], much: f32) {
        let tall = self.tall();
        for column in beside(x, self.columns) {
            for row in beside(y, self.rows) {
                let away = (column as f32 + 0.5 - x).hypot(row as f32 + 0.5 - y) / WIDE;
                self.pace[(column + 1) * tall + row + 1] += much * (-0.5 * away * away).exp();
            }
        }
    }

    /// The pointer went from one place to another, both in cells.
    fn sweep(&mut self, from: [f32; 2], to: [f32; 2]) {
        let way = [to[0] - from[0], to[1] - from[1]];
        let far = way[0].hypot(way[1]);
        if !far.is_finite() || far <= 0.0 || self.columns == 0 {
            return;
        }
        self.wake();
        // One push after the other, so close that they make a ridge.
        let pushes = far.ceil().min(200.0);
        for push in 0..pushes as usize {
            let part = (push as f32 + 0.5) / pushes;
            self.push([from[0] + way[0] * part, from[1] + way[1] * part], PUSH * self.knobs[0] * far / pushes);
        }
    }

    fn mirror(&mut self) {
        let tall = self.tall();
        let last = self.columns * tall;
        self.height.copy_within(tall..2 * tall, 0);
        self.height.copy_within(last..last + tall, last + tall);
        for column in self.height.chunks_exact_mut(tall) {
            (column[0], column[tall - 1]) = (column[1], column[tall - 2]);
        }
    }
}

impl Play for Wave {
    fn fit(&mut self, glass: Glass, knobs: [f32; 3]) {
        self.knobs = knobs;
        if self.glass != Some(glass) {
            self.glass = Some(glass);
            (self.columns, self.rows) = (glass.ribs(), (HIGH / glass.rib).ceil() as usize + 1);
            self.calm();
        }
    }

    fn stir(&mut self, from: [f32; 2], hand: &Hand) {
        self.sweep(self.cell(from), self.cell(hand.at));
    }

    /// A ring runs out from under the cover's edge.
    fn land(&mut self, at: [f32; 2], half: f32) {
        let ([x, y], Some(glass)) = (self.cell(at), self.glass) else { return };
        let far = half / glass.rib + ROUND;
        if !(x + y + far).is_finite() {
            return;
        }
        self.wake();
        let pushes = (far * 5.0).ceil().min(400.0);
        for push in 0..pushes as usize {
            let (sin, cos) = (push as f32 / pushes * std::f32::consts::TAU).sin_cos();
            self.push([x + cos * far, y + sin * far], LANDS * self.knobs[0]);
        }
    }

    fn step(&mut self, dt: f32, _hand: &Hand) -> bool {
        if !self.runs || dt <= 0.0 {
            return self.runs;
        }
        let ([_, speed, lasts], tall) = (self.knobs, self.tall());
        let steps = (dt / STEP - 0.01).ceil().max(1.0);
        let long = dt / steps;
        let (slows, held, pull) = ((-LOST / lasts * long).exp(), HELD * long, (PACE * speed) * (PACE * speed) * long / 6.0);
        let mut most = 0.0f32;
        for _ in 0..steps as usize {
            self.mirror();
            for column in 1..=self.columns {
                let at = column * tall;
                let [left, here, right] = [at - tall, at, at + tall].map(|from| &self.height[from..from + tall]);
                for (row, pace) in self.pace[at + 1..at + tall - 1].iter_mut().enumerate() {
                    // All eight cells round it have a part in it, or a ring would have corners.
                    let next = left[row + 1] + right[row + 1] + here[row] + here[row + 2];
                    let corners = left[row] + left[row + 2] + right[row] + right[row + 2];
                    *pace = (*pace + pull * (4.0 * next + corners - 20.0 * here[row + 1]) - held * here[row + 1]) * slows;
                }
            }
            most = 0.0;
            for (height, pace) in self.height.iter_mut().zip(&self.pace) {
                *height += pace * long;
                most = most.max(height.abs());
            }
        }
        self.runs = most >= FLAT;
        self.runs
    }

    fn calm(&mut self) {
        self.runs = false;
    }

    fn field(&self) -> [u32; 2] {
        [self.rows as u32 + 1, self.columns as u32]
    }

    /// How high it stands on each of the ribs that it is on, cell by cell from the top down: 128 is flat, and 255
    /// is 1. It is never told that high, however fast the pointer went: what is higher is drawn in, and nothing glares.
    fn tell(&mut self, told: &mut Told) {
        let tall = self.tall();
        let level = |height: &f32| (height / (1.0 + height * height).sqrt() * 127.0 + 128.0).round() as u8;
        let cells = |column: usize| &self.height[(column + 1) * tall + 1..(column + 2) * tall - 1];
        let is_on = |column: &usize| cells(*column).iter().any(|height| level(height) != 128);
        let mut columns = if self.runs { 0..self.columns } else { 0..0 };
        let [across, down] = self.field();
        told.own = [across as f32 - 1.0, down as f32 - 1.0, self.columns as f32 / 2.0, 0.0];
        let Some(first) = columns.find(is_on) else { return };
        told.rows = first..columns.rfind(is_on).unwrap_or(first) + 1;
        for column in told.rows.clone() {
            let levels: Vec<u8> = cells(column).iter().map(level).collect();
            told.cells.extend(fours(&levels).flatten());
        }
    }
}

/// The cells of a row or a column of so many that a push at `at` reaches.
fn beside(at: f32, cells: usize) -> std::ops::Range<usize> {
    let [from, to] = [at - 4.0, at + 5.0].map(|end| end.clamp(0.0, cells as f32) as usize);
    from..to
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ops::Range;

    const FRAME: f32 = 1.0 / 60.0;
    const RIB: f32 = 7.0;
    const HAND: Hand = Hand { at: [0.0; 2], lit: 1.0, pace: [0.0; 2], cover: None };

    impl Wave {
        fn at(&self, column: usize, row: usize) -> f32 {
            self.height[(column + 1) * self.tall() + row + 1]
        }

        /// The highest it stands at `away` cells from a place or further.
        fn past(&self, from: [f32; 2], away: f32) -> f32 {
            let rows = self.rows;
            let cells = (0..self.columns).flat_map(|column| (0..rows).map(move |row| (column, row)));
            let far = cells.filter(|(column, row)| (*column as f32 + 0.5 - from[0]).hypot(*row as f32 + 0.5 - from[1]) >= away);
            far.map(|(column, row)| self.at(column, row).abs()).fold(0.0, f32::max)
        }
    }

    /// A glass so many ribs wide.
    fn glass(ribs: usize) -> Glass {
        Glass { size: [ribs as f32 * RIB, 300.0], rib: RIB }
    }

    fn calm(ribs: usize) -> Wave {
        let mut wave = Wave::default();
        wave.fit(glass(ribs), [1.0; 3]);
        wave
    }

    fn stirred(from: [f32; 2], to: [f32; 2]) -> Wave {
        let mut wave = calm(120);
        wave.sweep(from, to);
        wave
    }

    fn told(wave: &mut Wave) -> (Range<usize>, Vec<[u8; 4]>) {
        let mut told = Told::default();
        wave.tell(&mut told);
        (told.rows, told.cells.as_chunks().0.to_vec())
    }

    #[test]
    fn it_runs_out_from_the_pointer_and_has_gone_after_a_second_or_so() {
        let middle = [60.0, 20.0];
        let mut wake = stirred([57.0, 20.0], [63.0, 20.0]);
        let (mut seconds, mut highest, mut near, mut far) = (0.0, 0.0f32, 0.0f32, 0.0f32);
        while wake.runs {
            wake.step(FRAME, &HAND);
            seconds += FRAME;
            highest = highest.max(wake.past(middle, 0.0));
            (near, far) = (near.max(wake.past(middle, 12.0)), far.max(wake.past(middle, 40.0)));
            assert!(seconds > 0.2 || near < 0.001, "it is there before it can have come");
            assert!(seconds < 2.5, "it is still there after {seconds} s");
        }
        println!("{highest} high, {near} beside, {far} far away, {seconds} s");
        assert!((0.5..2.0).contains(&highest), "{highest} high");
        assert!(near > 5.0 * FLAT && seconds > 0.4, "it stays where the pointer was: {near} high, for {seconds} s");
        assert!(far < 2.0 * FLAT, "it is all over the glass: {far} high");
        assert_eq!(told(&mut wake), (0..0, Vec::new()));
    }

    #[test]
    fn a_ring_is_round() {
        let mut wake = calm(44);
        for way in [[0.5, 0.0], [-0.5, 0.0], [0.0, 0.5], [0.0, -0.5]] {
            wake.sweep([22.0, 22.0], [22.0 + way[0], 22.0 + way[1]]);
        }
        (0..15).for_each(|_| _ = wake.step(FRAME, &HAND));
        let straight = wake.at(29, 21);
        for (column, row) in [(14, 21), (21, 14), (21, 29)] {
            assert!((wake.at(column, row) - straight).abs() < 0.002, "another way: {} for {straight}", wake.at(column, row));
        }
        // Aslant as far as it is that way: between the cells five and six from the middle.
        let aslant = (wake.at(27, 27) + wake.at(26, 26)) / 2.0;
        assert!((aslant - straight).abs() < 0.25 * straight.abs(), "{aslant} aslant, {straight} straight");
    }

    #[test]
    fn it_is_the_same_however_often_it_is_drawn() {
        let (mut often, mut seldom) = (stirred([40.0, 20.0], [70.0, 20.0]), stirred([40.0, 20.0], [70.0, 20.0]));
        (0..12).for_each(|_| _ = often.step(1.0 / 120.0, &HAND));
        (0..3).for_each(|_| _ = seldom.step(1.0 / 30.0, &HAND));
        let ((ribs, often), (others, seldom)) = (told(&mut often), told(&mut seldom));
        assert_eq!(ribs, others);
        let pairs = || often.as_flattened().iter().zip(seldom.as_flattened());
        assert!(pairs().all(|(a, b)| a.abs_diff(*b) <= 1), "they are apart");
        assert!(pairs().any(|(height, _)| height.abs_diff(128) > 10), "there is nothing to compare");
    }

    #[test]
    fn nothing_the_pointer_does_makes_it_grow_without_end() {
        let (mut wake, mut most) = (calm(156), 0.0f32);
        for frame in 0..900 {
            // Round and round over one spot, now and then right across the glass and past its edges.
            let turn = frame as f32 * 0.9;
            let far = if frame % 50 == 0 { 400.0 } else { 4.0 };
            wake.sweep([80.0, 20.0], [80.0 + far * turn.cos(), 20.0 + far * turn.sin()]);
            wake.step(if frame % 7 == 0 { 0.1 } else { FRAME }, &HAND);
            most = most.max(wake.past([80.0, 20.0], 0.0));
        }
        println!("{most} high");
        assert!(most < 6.0, "{most} high");
        for nowhere in [f32::NAN, f32::INFINITY] {
            wake.sweep([nowhere, 0.0], [1.0, 1.0]);
        }
        (0..150).for_each(|_| _ = wake.step(FRAME, &HAND));
        assert!(!wake.runs);
    }

    #[test]
    fn only_the_ribs_it_is_on_are_told() {
        let mut wake = stirred([50.0, 0.0], [50.0, 10.0]);
        assert_eq!(told(&mut wake), (0..0, Vec::new()));
        wake.step(FRAME, &HAND);
        let (ribs, cells) = told(&mut wake);
        assert!((46..50).contains(&ribs.start) && (3..10).contains(&ribs.len()), "{ribs:?}");
        let across = wake.field()[0] as usize;
        assert_eq!((across, cells.len()), (45, ribs.len() * across));
        let height = wake.at(50, 4);
        // The third of the four cells round a place is the one that begins there.
        let on = |row: usize| cells[(50 - ribs.start) * across + row][2];
        assert_eq!(f32::from(on(4)), (height / height.hypot(1.0) * 127.0 + 128.0).round());
        assert!(on(40) == 128 && on(4) > 148);
    }

    #[test]
    fn a_glass_of_another_width_is_at_rest_and_one_set_otherwise_goes_on() {
        let mut wake = stirred([10.0, 10.0], [20.0, 10.0]);
        wake.fit(glass(120), [2.0; 3]);
        assert!(wake.runs);
        wake.fit(glass(122), [2.0; 3]);
        assert!(!wake.runs && told(&mut wake).1.is_empty());
        wake.fit(glass(10_000), [1.0; 3]);
        wake.sweep([1190.0, 10.0], [1390.0, 10.0]);
        wake.step(FRAME, &HAND);
        assert_eq!(told(&mut wake).0.end, wake.columns);
    }

    #[test]
    fn the_knobs_make_it_higher_faster_and_longer() {
        let run = |knobs: [f32; 3]| {
            let mut wake = calm(120);
            wake.fit(glass(120), knobs);
            wake.sweep([57.0, 20.0], [63.0, 20.0]);
            let (mut seconds, mut highest, mut far) = (0.0, 0.0f32, 0.0f32);
            while wake.step(FRAME, &HAND) && seconds < 9.0 {
                seconds += FRAME;
                highest = highest.max(wake.past([60.0, 20.0], 0.0));
                far = far.max(wake.past([60.0, 20.0], 18.0));
            }
            (highest, far, seconds)
        };
        let ((high, far, long), least, most) = (run([1.0; 3]), run([0.3, 0.5, 0.4]), run([2.0, 1.6, 2.5]));
        println!("{high} high, {far} far away, {long} s; at the least {least:?}, at the most {most:?}");
        assert!(run([2.0, 1.0, 1.0]).0 > 1.8 * high && run([1.0, 1.6, 1.0]).1 > 1.5 * far && run([1.0, 1.0, 2.5]).2 > 1.6 * long);
        assert!(least.0 > FLAT && least.2 > 0.1 && most.0 < 6.0 && most.2 < 5.0);
    }

    #[test]
    fn a_cover_that_lands_sends_a_ring_out_from_its_edge() {
        let mut wake = calm(120);
        // Its middle twenty ribs and two thirds from the left, and it is as wide as thirty.
        wake.land([145.0, 105.0], 105.0);
        let mut far = 0.0f32;
        while wake.step(FRAME, &HAND) {
            far = far.max(wake.past([145.0 / RIB, 15.0], 22.0));
        }
        assert!(far > 5.0 * FLAT, "{far} high beside it");
        wake.land([f32::NAN, 0.0], 100.0);
        assert!(!wake.runs);
    }
}
