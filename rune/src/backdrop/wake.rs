//! The wake the pointer leaves in the light on a heading's glass (`band`). Every rib of that is a
//! string of light, held to its place: what the pointer stirs up runs along it and on to the next,
//! and it swings back.
//!
//! It is a wave on a grid, a column to a rib and its cells as high as a rib is wide, which the
//! processor works out. Rings drawn from a formula were tried first: a hand draws a whole line of
//! them, and they lay over each other like scales.

/// Cells to a rib. The glass is as high as 43 of its ribs are wide, at every size of the interface.
pub(super) const ROWS: usize = 44;
/// The most ribs there are, on a page 5,000 points wide.
pub(super) const COLUMNS: usize = 720;

/// How fast it runs, in cells a second.
const PACE: f32 = 28.0;
/// How strongly a rib is held to its place: it would swing by itself in half a second. Without it the
/// light fills all that the wake has crossed. With it there are two wings, and calm glass between them.
const HELD: f32 = 135.0;
/// The share of its pace that it loses in a second, as the exponent of a decay. After half a second a
/// quarter of the wave is left, and it never comes further than the glass is high.
const LOST: f32 = 5.6;
/// How fast the pointer has it rise over each cell that it crosses, in heights a second, and how wide
/// a place it pushes up, in cells.
const PUSH: f32 = 17.0;
const WIDE: f32 = 1.15;
/// The longest step it is worked out in, in seconds. In one that took it past the next cell it would grow.
const STEP: f32 = 1.0 / 120.0;
/// One that is lower than this changes no pixel by more than a step of the display's.
const FLAT: f32 = 0.01;

/// A column with its borders.
const TALL: usize = ROWS + 2;

/// Both grids go column by column, with a border one cell wide that is a mirror: from the edges of
/// the glass it comes back.
#[derive(Default)]
pub(super) struct Wake {
    columns: usize,
    height: Vec<f32>,
    /// How fast each cell rises.
    pace: Vec<f32>,
    runs: bool,
}

impl Wake {
    /// Some of it is still to be seen, and moves.
    pub fn runs(&self) -> bool {
        self.runs
    }

    /// The glass has so many ribs from now on.
    pub fn span(&mut self, columns: usize) {
        let columns = columns.clamp(1, COLUMNS);
        if self.columns != columns {
            self.columns = columns;
            self.calm();
        }
    }

    pub fn calm(&mut self) {
        self.runs = false;
    }

    /// The pointer went from one place to another, both in cells from the upper left corner of the glass.
    pub fn stir(&mut self, from: [f32; 2], to: [f32; 2]) {
        let way = [to[0] - from[0], to[1] - from[1]];
        let far = way[0].hypot(way[1]);
        if !far.is_finite() || far <= 0.0 || self.columns == 0 {
            return;
        }
        if !self.runs {
            self.runs = true;
            for grid in [&mut self.height, &mut self.pace] {
                grid.clear();
                grid.resize((self.columns + 2) * TALL, 0.0);
            }
        }
        // One push after the other, so close that they make a ridge.
        let pushes = far.ceil().min(200.0);
        for push in 0..pushes as usize {
            let part = (push as f32 + 0.5) / pushes;
            let [x, y] = [from[0] + way[0] * part, from[1] + way[1] * part];
            for column in beside(x, self.columns) {
                for row in beside(y, ROWS) {
                    let away = (column as f32 + 0.5 - x).hypot(row as f32 + 0.5 - y) / WIDE;
                    self.pace[(column + 1) * TALL + row + 1] += PUSH * far / pushes * (-0.5 * away * away).exp();
                }
            }
        }
    }

    /// Goes on by `dt` seconds.
    pub fn step(&mut self, dt: f32) {
        if !self.runs || dt <= 0.0 {
            return;
        }
        let steps = (dt / STEP - 0.01).ceil().max(1.0);
        let long = dt / steps;
        let (slows, held, pull) = ((-LOST * long).exp(), HELD * long, PACE * PACE * long / 6.0);
        let mut most = 0.0f32;
        for _ in 0..steps as usize {
            self.mirror();
            for column in 1..=self.columns {
                let at = column * TALL;
                let [left, here, right] = [at - TALL, at, at + TALL].map(|from| &self.height[from..from + TALL]);
                for (row, pace) in self.pace[at + 1..=at + ROWS].iter_mut().enumerate() {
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
    }

    fn mirror(&mut self) {
        let last = self.columns * TALL;
        self.height.copy_within(TALL..2 * TALL, 0);
        self.height.copy_within(last..last + TALL, last + TALL);
        for column in self.height.as_chunks_mut::<TALL>().0 {
            (column[0], column[TALL - 1]) = (column[1], column[TALL - 2]);
        }
    }

    /// The first of the ribs that it is on, and how high it stands on each from there to the last, cell by
    /// cell from the top down, as the shader is told: 128 is flat, and 255 is 1. It is never told that high,
    /// however fast the pointer went: what is higher is drawn in, and nothing glares.
    pub fn told(&self) -> (usize, Vec<u8>) {
        let level = |height: &f32| (height / (1.0 + height * height).sqrt() * 127.0 + 128.0).round() as u8;
        let cells = |column: usize| &self.height[(column + 1) * TALL + 1..=(column + 1) * TALL + ROWS];
        let is_on = |column: &usize| cells(*column).iter().any(|height| level(height) != 128);
        let mut columns = if self.runs { 0..self.columns } else { 0..0 };
        let Some(first) = columns.find(is_on) else { return (0, Vec::new()) };
        let last = columns.rfind(is_on).unwrap_or(first);
        (first, (first..=last).flat_map(|column| cells(column).iter().map(level)).collect())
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

    const FRAME: f32 = 1.0 / 60.0;

    impl Wake {
        fn at(&self, column: usize, row: usize) -> f32 {
            self.height[(column + 1) * TALL + row + 1]
        }

        /// The highest it stands at `away` cells from a place or further.
        fn past(&self, from: [f32; 2], away: f32) -> f32 {
            let cells = (0..self.columns).flat_map(|column| (0..ROWS).map(move |row| (column, row)));
            let far = cells.filter(|(column, row)| (*column as f32 + 0.5 - from[0]).hypot(*row as f32 + 0.5 - from[1]) >= away);
            far.map(|(column, row)| self.at(column, row).abs()).fold(0.0, f32::max)
        }
    }

    fn stirred(from: [f32; 2], to: [f32; 2]) -> Wake {
        let mut wake = Wake::default();
        wake.span(120);
        wake.stir(from, to);
        wake
    }

    #[test]
    fn it_runs_out_from_the_pointer_and_has_gone_after_a_second_or_so() {
        let middle = [60.0, 20.0];
        let mut wake = stirred([57.0, 20.0], [63.0, 20.0]);
        let (mut seconds, mut highest, mut near, mut far) = (0.0, 0.0f32, 0.0f32, 0.0f32);
        while wake.runs() {
            wake.step(FRAME);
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
        assert_eq!(wake.told(), (0, Vec::new()));
    }

    #[test]
    fn a_ring_is_round() {
        let mut wake = Wake::default();
        wake.span(ROWS);
        for way in [[0.5, 0.0], [-0.5, 0.0], [0.0, 0.5], [0.0, -0.5]] {
            wake.stir([22.0, 22.0], [22.0 + way[0], 22.0 + way[1]]);
        }
        (0..15).for_each(|_| wake.step(FRAME));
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
        (0..12).for_each(|_| often.step(1.0 / 120.0));
        (0..3).for_each(|_| seldom.step(1.0 / 30.0));
        let ((first, often), (other, seldom)) = (often.told(), seldom.told());
        assert_eq!((first, often.len()), (other, seldom.len()));
        assert!(often.iter().zip(&seldom).all(|(a, b)| a.abs_diff(*b) <= 1), "they are apart");
        assert!(often.iter().any(|height| height.abs_diff(128) > 10), "there is nothing to compare");
    }

    #[test]
    fn nothing_the_pointer_does_makes_it_grow_without_end() {
        let (mut wake, mut most) = (Wake::default(), 0.0f32);
        wake.span(156);
        for frame in 0..900 {
            // Round and round over one spot, now and then right across the glass and past its edges.
            let turn = frame as f32 * 0.9;
            let far = if frame % 50 == 0 { 400.0 } else { 4.0 };
            wake.stir([80.0, 20.0], [80.0 + far * turn.cos(), 20.0 + far * turn.sin()]);
            wake.step(if frame % 7 == 0 { 0.1 } else { FRAME });
            most = most.max(wake.past([80.0, 20.0], 0.0));
        }
        println!("{most} high");
        assert!(most < 6.0, "{most} high");
        for nowhere in [f32::NAN, f32::INFINITY] {
            wake.stir([nowhere, 0.0], [1.0, 1.0]);
        }
        (0..150).for_each(|_| wake.step(FRAME));
        assert!(!wake.runs());
    }

    #[test]
    fn only_the_ribs_it_is_on_are_told() {
        let mut wake = stirred([50.0, 0.0], [50.0, 10.0]);
        assert_eq!(wake.told(), (0, Vec::new()));
        wake.step(FRAME);
        let (first, cells) = wake.told();
        assert!((46..50).contains(&first) && (3..10).contains(&(cells.len() / ROWS)), "{} from {first}", cells.len() / ROWS);
        assert!((cells.len() as u64).is_multiple_of(ROWS as u64));
        let down = 50 - first;
        let height = wake.at(50, 4);
        assert_eq!(f32::from(cells[down * ROWS + 4]), (height / height.hypot(1.0) * 127.0 + 128.0).round());
        assert!(cells[down * ROWS + 40] == 128 && cells[down * ROWS + 4] > 148);
    }

    #[test]
    fn a_glass_of_another_width_is_at_rest() {
        let mut wake = stirred([10.0, 10.0], [20.0, 10.0]);
        wake.span(120);
        assert!(wake.runs());
        wake.span(121);
        assert!(!wake.runs() && wake.told().1.is_empty());
        wake.span(10_000);
        wake.stir([700.0, 10.0], [9_000.0, 10.0]);
        wake.step(FRAME);
        let (first, cells) = wake.told();
        assert_eq!(first + cells.len() / ROWS, COLUMNS);
    }
}
