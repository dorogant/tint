//! The board of dots as another period is chosen: no dot is lost. Each one that is lit walks to a place in the
//! new board, so a week is seen turning into a month.
//!
//! No view is built for it. The board is one canvas, which draws itself again when it is told to, and the
//! compositor moves it on (`Walk::step`). At rest it is `board::Grid` as it is and asks for nothing.

use super::board::Grid;
use crate::theme::Scale;
use rune::shape::Shape;
use rune::{Color, El, LiveRev, canvas_with_live};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use tint_history::Period;

/// Seconds a dot is on its way, how much later than the first one it may set out by chance, and how much later the
/// further it goes.
const TAKES: f32 = 0.5;
const STRAY: f32 = 0.1;
const FURTHER: f32 = 0.06;
const OVER: f32 = TAKES + STRAY + FURTHER;

/// How far out of its straight way it goes at the most, in Compact points, and how long a way that is for.
const BOW: f32 = 13.0;
const LONG: f32 = 90.0;

/// How much larger it is half way.
const SWELL: f32 = 0.25;

/// A dot that is lit: its left top corner in points, and what it looks like.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Spark {
    pub at: [f32; 2],
    pub ink: Color,
}

/// What the board shows, and how it says so.
#[derive(Clone)]
struct Board {
    period: Period,
    bars: Vec<i64>,
    s: Scale,
    busiest: Option<usize>,
}

/// The dots on their way.
struct Way {
    size: [f32; 2],
    scale: f32,
    grid: Grid,
    /// Where the columns of dark dots were.
    columns: Vec<f32>,
    /// From where to where, how late, and how far aside. A dot that has nowhere to go fades where it is, and one
    /// that comes from nowhere appears there.
    dots: Vec<Step>,
}

struct Step {
    from: Option<(usize, Spark)>,
    to: Option<(usize, Spark)>,
    late: f32,
    bow: f32,
}

#[derive(Default)]
struct Dial {
    shows: RefCell<Option<Board>>,
    /// The lit dots and the columns of the dark ones as they were drawn last.
    drawn: RefCell<(Vec<Spark>, Vec<f32>)>,
    /// Seconds since another period was chosen, while its dots are on their way there.
    since: Cell<Option<f32>>,
    way: RefCell<Option<Way>>,
    rev: LiveRev,
    /// The board at rest as it was drawn last, how large that was, and the hand's lamp over it: where, and how
    /// brightly it is lit.
    grid: RefCell<Option<([f32; 2], Grid)>>,
    lamp: Cell<([f32; 2], f32)>,
    lights: LiveRev,
}

/// Shared by the page, which says what is to be shown, and the compositor, which moves it there.
#[derive(Clone, Default)]
pub(crate) struct Walk(Rc<Dial>);

impl Walk {
    /// Moves on by `dt` seconds, and has the board drawn again. True while a dot is on its way. `seen` is whether anybody
    /// can see that.
    pub(crate) fn step(&self, dt: f32, seen: bool) -> bool {
        let dial = &*self.0;
        let Some(since) = dial.since.get() else { return false };
        let now = since + dt;
        let goes = seen && now < OVER;
        dial.since.set(goes.then_some(now));
        if !goes {
            dial.way.take();
        }
        dial.rev.bump();
        goes
    }

    /// The hand's lamp is there on the board, in points from its left upper corner, and lit by so much. None where no
    /// board is, or no lamp.
    pub(crate) fn lamp(&self, lamp: Option<([f32; 2], f32)>) {
        let dial = &*self.0;
        let lamp = lamp.filter(|(_, lit)| *lit > 0.004).unwrap_or_default();
        let ([x, y], lit) = dial.lamp.get();
        // Where both are dark it says nothing where that is.
        if (lamp.0[0] - x).abs().max((lamp.0[1] - y).abs()) > 0.05 && lamp.1 + lit > 0.0 || (lamp.1 - lit).abs() > 0.004 || (lamp.1 == 0.0) != (lit == 0.0) {
            dial.lamp.set(lamp);
            dial.lights.bump();
        }
    }

    /// What of the dots that lamp lights, to be laid over the board.
    pub(super) fn glow(&self) -> El {
        let dial = self.0.clone();
        canvas_with_live(&self.0.lights, move |size, _, shape| dial.glow(size, shape))
    }

    /// The board of `bars` for `period`, in the size it is laid out at. Another period's dots set out for it from where
    /// the last one's are now, on their way or not. With `still` they are there at once.
    pub(super) fn board(&self, s: Scale, period: Period, bars: &[i64], busiest: Option<usize>, still: bool) -> El {
        let dial = &*self.0;
        let shown = dial.shows.borrow().as_ref().map(|board| (board.period, board.bars == bars && board.s.factor == s.factor));
        if shown != Some((period, true)) {
            dial.way.take();
            if shown.is_some_and(|(before, _)| before != period) {
                dial.since.set((!still).then_some(0.0));
            }
            *dial.shows.borrow_mut() = Some(Board { period, bars: bars.to_vec(), s, busiest });
        }
        // The colours may have changed as well, which are not asked about.
        dial.rev.bump();
        let dial = self.0.clone();
        canvas_with_live(&self.0.rev, move |size, scale, shape| dial.draw(size, scale, shape))
    }
}

impl Dial {
    fn glow(&self, size: [f32; 2], shape: Shape) -> Shape {
        let (at, lit) = self.lamp.get();
        let (shows, grid) = (self.shows.borrow(), self.grid.borrow());
        match (shows.as_ref(), grid.as_ref()) {
            // The dots on their way are none of its.
            (Some(board), Some((drawn, grid))) if lit > 0.0 && *drawn == size && self.since.get().is_none() => grid.glow(at, lit, board.s, shape),
            _ => shape,
        }
    }

    fn draw(&self, size: [f32; 2], scale: f32, shape: Shape) -> Shape {
        let shows = self.shows.borrow();
        let Some(board) = shows.as_ref() else { return shape };
        let mut drawn = self.drawn.borrow_mut();
        let mut way = self.way.borrow_mut();
        if let Some(since) = self.since.get() {
            let same = |way: &Way| way.size == size && way.scale == scale;
            if way.is_none() {
                let grid = Grid::new(&board.bars, size, board.s, scale, board.busiest);
                *way = Some(Way::new(std::mem::take(&mut *drawn), grid, size, scale));
            }
            if let Some(way) = way.as_ref().filter(|way| same(way)) {
                let (shape, now) = way.draw(since, board.s, shape);
                *drawn = now;
                return shape;
            }
            // Another size in the middle of it: the places it went from are none of that.
        }
        let grid = Grid::new(&board.bars, size, board.s, scale, board.busiest);
        *drawn = (grid.lit(), grid.columns.clone());
        let shape = grid.draw(shape);
        *self.grid.borrow_mut() = Some((size, grid));
        shape
    }
}

/// A number from -1 to 1 that looks like chance and is the same every time.
fn chance(number: usize) -> f32 {
    let mixed = (number as u32).wrapping_mul(0x9e37_79b9) ^ 0x5bd1_e995;
    let mixed = (mixed ^ (mixed >> 15)).wrapping_mul(0x85eb_ca6b);
    ((mixed ^ (mixed >> 13)) & 0xffff) as f32 / 32767.5 - 1.0
}

/// Slowly off, fast half way and slowly there (`cubic-bezier(0.77, 0, 0.175, 1)` as near as a quartic is).
fn eased(share: f32) -> f32 {
    let share = share.clamp(0.0, 1.0);
    if share < 0.5 { 8.0 * share.powi(4) } else { 1.0 - 8.0 * (1.0 - share).powi(4) }
}

impl Way {
    fn new((mut from, columns): (Vec<Spark>, Vec<f32>), grid: Grid, size: [f32; 2], scale: f32) -> Way {
        // Both from left to right and from below, so that a week's days keep their order in the month.
        from.sort_by(|a, b| a.at[0].total_cmp(&b.at[0]).then(b.at[1].total_cmp(&a.at[1])));
        let to = grid.lit();
        let count = from.len().max(to.len());
        let of = |sparks: &[Spark], number: usize| {
            let place = number * sparks.len() / count;
            sparks.get(place).map(|spark| (place, *spark))
        };
        let dots = (0..count).map(|number| {
            let (from, to) = (of(&from, number), of(&to, number));
            let far = from.zip(to).map_or(0.0, |((_, from), (_, to))| (to.at[0] - from.at[0]).abs() / size[0].max(1.0));
            let late = (chance(number) * 0.5 + 0.5) * STRAY + far * FURTHER;
            Step { from, to, late, bow: chance(number + 7919) * BOW }
        });
        Way { size, scale, dots: dots.collect(), grid, columns }
    }

    /// Everything `since` seconds after they set out. As many parts in every picture, or Rune goes over the page for it.
    fn draw(&self, since: f32, s: Scale, mut shape: Shape) -> (Shape, (Vec<Spark>, Vec<f32>)) {
        let (dot, dark) = (self.grid.dot, self.grid.dark);
        let mix = |from: f32, to: f32, share: f32| from + (to - from) * share;
        // The bars of another period are as many columns wide as there is room for, so the dark dots are elsewhere: they
        // shift along their rows.
        let most = self.columns.len().max(self.grid.columns.len());
        let share = eased(since / TAKES);
        let columns: Vec<f32> = (0..if self.columns.is_empty() { 0 } else { most })
            .map(|at| mix(self.columns[at * self.columns.len() / most], self.grid.columns[at * self.grid.columns.len() / most], share))
            .collect();
        let mut before = f32::NEG_INFINITY;
        for left in &columns {
            // Two that start from one place, or end there, are one while they are.
            let twice = (left - before).abs() < 0.01;
            before = *left;
            for top in &self.grid.rows {
                shape = if twice { shape.hidden() } else { shape.rounded_rect([*left, *top, dot, dot], dot * 0.3, dark) };
            }
        }
        let mut lit = Vec::with_capacity(self.dots.len());
        let (mut left_behind, mut arrived) = (None, None);
        for Step { from, to, late, bow } in &self.dots {
            let share = eased((since - late) / TAKES);
            let place = if share <= 0.0 { from.map(|(place, _)| (&mut left_behind, place)) } else if share >= 1.0 { to.map(|(place, _)| (&mut arrived, place)) } else { None };
            if place.is_some_and(|(last, place)| last.replace(place) == Some(place)) {
                shape = shape.hidden();
                continue;
            }
            let spark = match (from, to) {
                (Some((_, from)), Some((_, to))) => {
                    let way = [to.at[0] - from.at[0], to.at[1] - from.at[1]];
                    let long = way[0].hypot(way[1]);
                    let hop = (std::f32::consts::PI * share).sin();
                    let aside = s.px(*bow) * (long / s.px(LONG)).min(1.0) * hop / long.max(0.01);
                    let at = [from.at[0] + way[0] * share - way[1] * aside, from.at[1] + way[1] * share + way[0] * aside];
                    Some((Spark { at, ink: from.ink.mix(to.ink, ((share - 0.35) / 0.3).clamp(0.0, 1.0)) }, 1.0 + SWELL * hop * (long / s.px(PITCHED)).min(1.0)))
                }
                (Some((_, from)), None) if share < 1.0 => Some((Spark { ink: dark.mix(from.ink, 1.0 - share), ..*from }, 1.0)),
                (None, Some((_, to))) if share > 0.0 => Some((Spark { ink: dark.mix(to.ink, share), ..*to }, 1.0)),
                _ => None,
            };
            let Some((spark, large)) = spark else {
                shape = shape.hidden();
                continue;
            };
            lit.push(spark);
            let (wide, more) = (dot * large, dot * (large - 1.0) / 2.0);
            shape = shape.rounded_rect([spark.at[0] - more, spark.at[1] - more, wide, wide], wide * 0.3, upon(spark.ink, dark));
        }
        (shape, (lit, columns))
    }
}

/// One dot from the next: a dot that goes no further doesn't swell for it in full.
const PITCHED: f32 = 10.0;

/// What has to lie on `under` to look like `ink` does by itself: at rest a lit dot has no dark one under it.
pub(super) fn upon(ink: Color, under: Color) -> Color {
    if under.a > 0.999 {
        return ink;
    }
    let alpha = (ink.a - under.a) / (1.0 - under.a);
    if alpha <= 0.0 {
        return ink.alpha(0.0);
    }
    let channel = |ink_of: f32, under_of: f32| ((ink_of * ink.a - under_of * under.a * (1.0 - alpha)) / alpha).clamp(0.0, 1.0);
    Color { r: channel(ink.r, under.r), g: channel(ink.g, under.g), b: channel(ink.b, under.b), a: alpha }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Size;
    use rune::shape::Op;

    const SIZE: [f32; 2] = [700.0, 132.6];
    const FRAME: f32 = 1.0 / 60.0;
    const WEEK: [i64; 7] = [2520, 700, 5040, 2100, 0, 3600, 2880];

    fn month() -> Vec<i64> {
        (0..30).map(|day| (day * 1733) % 9000).collect()
    }

    struct Page(Walk);

    impl Page {
        fn turn(&self, period: Period, bars: &[i64], still: bool) {
            _ = self.0.board(Size::Compact.scale(), period, bars, Some(2), still);
        }

        fn picture(&self) -> Vec<Op> {
            self.0.0.draw(SIZE, 2.0, Shape::new()).ops
        }

        fn sparks(&self) -> Vec<Spark> {
            self.0.0.drawn.borrow().0.clone()
        }
    }

    fn open(bars: &[i64]) -> Page {
        let page = Page(Walk::default());
        page.turn(Period::Week, bars, false);
        page.picture();
        page
    }

    fn rests(bars: &[i64]) -> Vec<Op> {
        open(bars).picture()
    }

    #[test]
    fn every_dot_walks_to_the_new_board_in_as_many_parts_and_then_rests() {
        let (page, month) = (open(&WEEK), month());
        assert!(!page.0.step(FRAME, true), "the first board is simply there");
        page.turn(Period::Month, &month, false);
        let (parts, mut frames) = (page.picture().len(), 0);
        while page.0.step(FRAME, true) {
            frames += 1;
            assert_eq!(page.picture().len(), parts, "at frame {frames}");
            for Spark { at: [x, y], .. } in page.sparks() {
                assert!((-1.0..SIZE[0]).contains(&x) && (-BOW..SIZE[1] + BOW).contains(&y), "a dot leaves the board at {x}, {y}");
            }
        }
        assert!((36..41).contains(&frames), "{frames} frames");
        assert_eq!(page.picture(), rests(&month));
        assert!(!page.0.step(FRAME, true), "it is never done");
        // The same period with a song more in it is counted without a step.
        page.turn(Period::Month, &WEEK, false);
        assert!(!page.0.step(FRAME, true));
    }

    #[test]
    fn a_press_in_the_middle_of_it_sends_them_on_from_where_they_are() {
        let page = open(&WEEK);
        page.turn(Period::Month, &month(), false);
        for _ in 0..18 {
            page.0.step(FRAME, true);
            page.picture();
        }
        let mut there = page.sparks();
        page.turn(Period::Week, &WEEK, false);
        page.0.step(FRAME, true);
        page.picture();
        let mut here = page.sparks();
        here.retain(|spark| !there.iter().any(|other| (other.at[0] - spark.at[0]).hypot(other.at[1] - spark.at[1]) < 1.0));
        assert!(here.is_empty(), "{} dots jump", here.len());
        there.clear();
        while page.0.step(FRAME, true) {
            page.picture();
        }
        assert_eq!(page.picture(), rests(&WEEK));
    }

    #[test]
    fn with_motion_off_or_nobody_looking_the_new_board_is_there_at_once() {
        for seen in [true, false] {
            let page = open(&WEEK);
            page.turn(Period::Month, &month(), seen);
            assert!(!page.0.step(FRAME, seen));
            assert_eq!(page.picture(), rests(&month()));
        }
    }

    #[test]
    fn a_board_with_nothing_on_it_fills_and_empties() {
        let page = open(&[0; 7]);
        for (period, bars) in [(Period::Month, month()), (Period::Today, vec![0; 24])] {
            page.turn(period, &bars, false);
            while page.0.step(FRAME, true) {
                page.picture();
            }
            assert_eq!(page.picture(), rests(&bars));
        }
    }

    #[test]
    fn a_lit_dot_on_a_dark_one_looks_like_one_by_itself() {
        let dark = Color::WHITE.alpha(0.1);
        for ink in [Color::WHITE.alpha(0.86), Color::srgb(0x56aaff), dark.mix(Color::srgb(0x56aaff), 0.4), dark] {
            let over = upon(ink, dark);
            let alpha = over.a + dark.a * (1.0 - over.a);
            let red = over.r * over.a + dark.r * dark.a * (1.0 - over.a);
            assert!((alpha - ink.a).abs() < 0.001 && (red - ink.r * ink.a).abs() < 0.001, "{ink:?} is {alpha}, {red}");
        }
    }
}
