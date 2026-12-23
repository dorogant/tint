//! How much was listened to, over time: a board of small dots, lit up to each bar's value. A row
//! of dots is always a round length of time, so what is written beside it is round as well, and
//! the exact number is a hover away.

use super::dates;
use super::walk::Spark;
use crate::app::Tint;
use crate::components::swapped;
use crate::theme::{Scale, WHITE, accent, eyes, hover};
use crate::words::{fill, length, t};
use rune::shape::Shape;
use rune::{Color, El, canvas_with, col, el, row};
use tint_history::{Calendar, ListeningStats, Period, Step, labelled};

/// Rows of dots.
const ROWS: usize = 14;

const MINUTE: i64 = 60;
const HOUR: i64 = 3600;

/// What a row can stand for, in seconds, and at every how many rows that is written beside it.
/// None is more than twice the one before, so the tallest bar fills half of the board. The last
/// is for a month that was all listening.
const UNITS: [(i64, usize); 18] = [
    (15, 4),
    (30, 4),
    (MINUTE, 5),
    (2 * MINUTE, 5),
    (3 * MINUTE, 5),
    (5 * MINUTE, 6),
    (10 * MINUTE, 6),
    (15 * MINUTE, 4),
    (20 * MINUTE, 6),
    (30 * MINUTE, 4),
    (HOUR, 5),
    (2 * HOUR, 5),
    (3 * HOUR, 5),
    (5 * HOUR, 5),
    (10 * HOUR, 5),
    (20 * HOUR, 5),
    (40 * HOUR, 5),
    (60 * HOUR, 5),
];

/// From one dot to the next, and a dot, in Compact points.
const PITCH: f32 = 10.0;
const DOT: f32 = 2.6;
/// Where the lengths of time are written, left of the dots, and the dates, under them.
const SCALE: f32 = 46.0;
const DATES: f32 = 20.0;

/// A dot that is lit: in the accent where it is the most there is.
fn ink(most: bool) -> Color {
    if most { accent() } else { WHITE.alpha(0.86) }
}

/// The unit for a board whose tallest bar is `most` seconds, with the rows between two of the
/// lengths that are written.
fn unit(most: i64) -> (i64, usize) {
    *UNITS.iter().find(|(unit, _)| most <= unit * ROWS as i64).unwrap_or(&UNITS[UNITS.len() - 1])
}

/// How brightly the dot in `row` from the bottom is lit in a bar of `seconds`: the last one by what
/// is left over of the row. What was listened to at all lights one.
fn lit(seconds: i64, unit: i64, row: usize) -> f32 {
    if seconds <= 0 {
        return 0.0;
    }
    if row == 0 { 1.0 } else { (seconds as f32 / unit as f32 - row as f32).clamp(0.0, 1.0) }
}

/// A round length of time, as the scale has it: "30 min", "2 hr".
fn round(seconds: i64) -> String {
    let (hours, minutes) = (seconds / 3600, seconds % 3600 / 60);
    if minutes == 0 { fill("%lld hr", &[&hours.to_string()]) } else { length(seconds) }
}

/// The dots of some bars, each as many columns wide as it has room for. All of it on whole pixels: a
/// dot is three of them across, and half a pixel off it is a dot of another size and brightness.
pub(super) struct Grid {
    pub dot: f32,
    pub dark: Color,
    /// Where each column of dots starts, from the left, and each row, from below.
    pub columns: Vec<f32>,
    pub rows: [f32; ROWS],
    /// What every dot looks like, column by column, and whether it is lit.
    inks: Vec<(Color, bool)>,
}

impl Grid {
    /// `busiest` is the bar with the most.
    pub fn new(bars: &[i64], [width, height]: [f32; 2], s: Scale, scale: f32, busiest: Option<usize>) -> Grid {
        let snap = |points: f32| (points * scale).round() / scale;
        let (across, dot) = (snap(s.px(PITCH)), snap(s.px(DOT)));
        let dark = WHITE.alpha(if eyes().strong { 0.22 } else { 0.1 });
        let (unit, _) = unit(bars.iter().copied().max().unwrap_or_default());
        let slot = width / bars.len().max(1) as f32;
        let wide = ((slot / across) as usize).max(1);
        // Bars wide enough keep a dark column on either side of them.
        let between = if wide > 3 { 1 } else { 0 };
        let (mut columns, mut inks) = (Vec::with_capacity(bars.len() * wide), Vec::with_capacity(bars.len() * wide * ROWS));
        for (index, seconds) in bars.iter().enumerate() {
            let left = snap(slot * index as f32 + (slot - (wide - 1) as f32 * across - dot) / 2.0);
            let ink = ink(Some(index) == busiest);
            for column in 0..wide {
                let inside = (between..wide - between).contains(&column);
                columns.push(left + column as f32 * across);
                inks.extend((0..ROWS).map(|row| {
                    let strength = if inside { lit(*seconds, unit, row) } else { 0.0 };
                    (dark.mix(ink, strength), strength > 0.0)
                }));
            }
        }
        Grid { dot, dark, columns, rows: std::array::from_fn(|row| snap(height - dot - row as f32 * s.px(PITCH))), inks }
    }

    fn all(&self) -> impl Iterator<Item = ([f32; 2], Color, bool)> {
        let places = self.columns.iter().flat_map(|left| self.rows.iter().map(|top| [*left, *top]));
        places.zip(&self.inks).map(|(at, (ink, lit))| (at, *ink, *lit))
    }

    /// The dots that are lit, from left to right and from below.
    pub fn lit(&self) -> Vec<Spark> {
        self.all().filter(|(.., lit)| *lit).map(|(at, ink, _)| Spark { at, ink }).collect()
    }

    pub fn draw(&self, shape: Shape) -> Shape {
        self.all().fold(shape, |shape, ([left, top], ink, _)| shape.rounded_rect([left, top, self.dot, self.dot], self.dot * 0.3, ink))
    }
}

/// A share of the most there is, as one line of the same dots, closer together.
pub(super) fn meter(s: Scale, share: f32, width: f32, most: bool) -> El {
    let (pitch, dot, ink) = (s.px(PITCH * 0.6), s.px(DOT), ink(most));
    let line = canvas_with(move |[width, height], scale| {
        let snap = |points: f32| (points * scale).round() / scale;
        let (pitch, dot) = (snap(pitch), snap(dot));
        let dark = WHITE.alpha(if eyes().strong { 0.22 } else { 0.12 });
        let count = ((width - dot) / pitch) as usize + 1;
        let full = share * count as f32;
        (0..count).fold(Shape::with_capacity(count), |shape, index| {
            let strength = if index == 0 { 1.0 } else { (full - index as f32).clamp(0.0, 1.0) };
            shape.rounded_rect([index as f32 * pitch, snap((height - dot) / 2.0), dot, dot], dot * 0.3, dark.mix(ink, strength))
        })
    });
    line.a11y_hidden().size(width, dot + 1.0)
}

/// The dots walk from one period's board to the next's (`walk`). What is written round them gives way
/// whole: with the bars and the dates of one taken for the other's, they set out across the lists
/// below for the places of what they had become.
pub(super) fn board(app: &Tint, numbers: &ListeningStats, period: Period, calendar: &Calendar, width: f32) -> El {
    let s = app.scale();
    let count = numbers.bars.len();
    let bars: Vec<i64> = numbers.bars.iter().map(|bar| bar.seconds).collect();
    let most = bars.iter().copied().max().unwrap_or_default();
    let busiest = bars.iter().position(|seconds| most > 0 && *seconds == most);
    let date = |index: usize, full: bool| dates::bar(numbers.bars[index].start, numbers.step, full, count, calendar);
    let title = t(match numbers.step {
        Step::Hour => "Listening by the hour",
        Step::Day => "Listening by the day",
        Step::Week => "Listening by the week",
        Step::Month => "Listening by the month",
    });
    let mut header = super::page::list_header(s, title);
    if let Some(index) = busiest {
        // The dot is the colour of the bar it speaks of.
        let key = el().size(s.px(6.0), s.px(6.0)).radius(s.px(3.0)).fill(accent());
        let note = s.label(fill("Most: %@, %@", &[&date(index, true), &length(most)]), 12.0, 400.0, 0.54);
        header = header.child(row().center_y().gap(s.px(8.0)).child(key).child(note));
    }
    let (gutter, tall) = (s.px(SCALE), s.px(PITCH) * (ROWS - 1) as f32 + s.px(DOT));
    let long = (width - gutter).max(0.0);
    let mut names = el().size(width, tall + s.px(DATES)).absolute(0.0, 0.0);
    // What a row stands for, level with its dots.
    let (unit, every) = unit(most);
    for level in (every..=ROWS).step_by(every) {
        let middle = tall - s.px(DOT) / 2.0 - s.px(PITCH) * (level - 1) as f32;
        let said = s.digits(round(unit * level as i64), 10.5, 500.0, 0.45);
        names = names.child(row().h(s.px(14.0)).center_y().child(said).absolute(0.0, middle - s.px(7.0)));
    }
    let slot = long / count.max(1) as f32;
    for (index, seconds) in bars.iter().enumerate() {
        let left = gutter + slot * index as f32;
        let detail = format!("{}: {}", date(index, true), length(*seconds));
        // The plate under the pointer holds the bar with its date, and what it says comes under both.
        let (over, corner) = (s.px(6.0), s.px(6.0).min(slot / 3.0));
        names = names.child(
            el().size(slot, over + tall + s.px(DATES))
                .radius(corner)
                .hover_fill(hover())
                .label(detail.clone())
                .help(detail)
                .absolute(left, -over),
        );
        if labelled(index, count, numbers.step) {
            let (wide, high) = (s.px(50.0), s.px(14.0));
            let place = (left + (slot - wide) / 2.0).clamp(gutter, (width - wide).max(gutter));
            let short = s.label(date(index, false), 10.5, 500.0, 0.53);
            names = names.child(el().size(wide, high).center().child(short).absolute(place, tall + s.px(6.0)));
        }
    }
    let lights = app.walk.board(s, period, &bars, busiest, app.still.get()).a11y_hidden().size(long, tall).absolute(gutter, 0.0);
    // The plates under the pointer lie on the dots, as faint as they are.
    let chart = el().size(width, tall + s.px(DATES)).child(lights).child(swapped(app, names.key(format!("listening-{}", period.key()))));
    let header = col().w(width).child(swapped(app, header.key(format!("listening-title-{}", period.key()))));
    col().key("listening-chart").w(width).gap(s.px(18.0)).mount_whole().child(header).child(chart)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_of_dots_is_a_round_length_of_time_and_the_tallest_bar_fills_half_of_them() {
        for pair in UNITS.windows(2) {
            assert!(pair[0].0 < pair[1].0 && pair[1].0 <= pair[0].0 * 2, "{pair:?}");
        }
        // From the shortest play that counts to a month of nothing else.
        for most in [30, 110, 211, 14 * MINUTE, 14 * MINUTE + 1, HOUR, 5 * HOUR, 24 * HOUR, 7 * 24 * HOUR, 31 * 24 * HOUR] {
            let (unit, every) = unit(most);
            let rows = (0..ROWS).filter(|row| lit(most, unit, *row) > 0.0).count();
            assert!(most <= unit * ROWS as i64, "{most} s is higher than the board");
            assert!(most < 105 || rows >= ROWS / 2, "{most} s lights {rows} rows of {ROWS}");
            // What is written is whole minutes, and from an hour on whole half hours.
            let written = unit * every as i64;
            assert!(every * 2 <= ROWS && written % if written < HOUR { MINUTE } else { HOUR / 2 } == 0, "{most}: every {written} s");
        }
    }

    #[test]
    fn a_bar_is_lit_as_far_as_it_goes_and_the_last_dot_by_what_is_left() {
        let bar = |seconds: i64| (0..5).map(|row| lit(seconds, 60, row)).collect::<Vec<f32>>();
        assert_eq!(bar(0), [0.0; 5]);
        assert_eq!(bar(1), [1.0, 0.0, 0.0, 0.0, 0.0]);
        assert_eq!(bar(150), [1.0, 1.0, 0.5, 0.0, 0.0]);
        assert_eq!(bar(300), [1.0; 5]);
    }

    #[test]
    fn every_dot_is_on_whole_pixels_and_inside_the_board() {
        for (count, width, scale) in [(24, 994.0, 1.0), (7, 994.0, 2.0), (30, 561.0, 1.25), (52, 640.0, 1.5)] {
            let s = crate::settings::Size::Compact.scale();
            let bars: Vec<i64> = (0..count).map(|index| index * 97).collect();
            let tall = s.px(PITCH) * (ROWS - 1) as f32 + s.px(DOT);
            let shape = Grid::new(&bars, [width, tall], s, scale, None).draw(Shape::new());
            assert!(!shape.ops.is_empty());
            for op in &shape.ops {
                let rune::shape::Op::Rect { rect, .. } = op else { panic!("not a dot") };
                let whole = |points: &f32| ((points * scale).round() - points * scale).abs() < 0.01;
                assert!(rect.iter().all(whole), "{rect:?} at {scale}");
                // To within the pixel it was moved by.
                let inside = |from: f32, long: f32, room: f32| from >= -1.0 / scale && from + long <= room + 1.0 / scale;
                assert!(inside(rect[0], rect[2], width) && inside(rect[1], rect[3], tall), "{rect:?} at {scale}");
            }
        }
    }
}
