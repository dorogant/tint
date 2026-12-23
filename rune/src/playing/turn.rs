//! Another song on Now Playing: the disc is a coin, as Play is. It turns over once, and the next cover is struck on
//! its other side. Next turns it one way and Previous the other.
//!
//! No view is built for the turn. This says how far round the coin is and which cover is on which side; the compositor
//! moves it on and draws it (`backdrop::flip`) in the place of the disc, which is out of sight for as long.

use crate::model::ArtId;
use rune::Live;
use std::cell::{Cell, RefCell};
use std::f32::consts::{PI, TAU};

/// The spring that turns it: how many seconds it takes to answer, and how much of it is left to swing past.
const ANSWERS: f32 = 0.6;
const DAMPED: f32 = 0.84;

/// Seconds from the press until the coin comes down and the ring round it leaps.
const LANDS: f32 = 0.3;

/// Seconds in which the coin gives way to the disc once it lies all but flat. The disc's picture is Rune's own and a
/// little sharper than the coin's, which showed as a step.
const GIVES_WAY: f32 = 0.12;

/// How long a press on Previous is what another song came of, in seconds.
const MEANT: f64 = 4.0;

/// The coin as it stands for one picture of the window.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Side {
    /// How far round it is, in radians, from facing the listener with the first of `faces`.
    pub round: f32,
    pub faces: [ArtId; 2],
    /// How much of it is left over the disc, 1 until it has come to rest.
    pub left: f32,
}

pub(crate) struct Turn {
    /// How far round, in halves of a turn, how fast, and where it is to rest.
    at: Cell<f32>,
    pace: Cell<f32>,
    rests: Cell<f32>,
    /// What is on the side that faces the listener after an even number of halves, and after an odd one. None while
    /// nothing turns.
    faces: RefCell<Option<[ArtId; 2]>>,
    /// Seconds since it was last flipped.
    since: Cell<f32>,
    left: Cell<f32>,
    /// How much of the disc itself is seen.
    pub disc: Live<f32>,
    /// The compositor can draw it.
    able: Cell<bool>,
    /// When Previous was last pressed, on the app clock, with no Next since.
    back: Cell<Option<f64>>,
}

impl Default for Turn {
    fn default() -> Turn {
        let still = || Cell::new(0.0);
        Turn {
            at: still(),
            pace: still(),
            rests: still(),
            faces: RefCell::default(),
            since: still(),
            left: Cell::new(1.0),
            disc: Live::new(1.0),
            able: Cell::default(),
            back: Cell::default(),
        }
    }
}

impl Turn {
    pub(crate) fn is_able(&self) -> bool {
        self.able.get()
    }

    pub(crate) fn can(&self, able: bool) {
        self.able.set(able);
    }

    /// Previous was pressed at `now`, or something that goes on to another song was.
    pub(crate) fn pressed(&self, back: bool, now: f64) {
        self.back.set(back.then_some(now));
    }

    /// Whether Previous is what the song that begins now came of. Asked once for each.
    pub(super) fn is_back(&self, now: f64) -> bool {
        let back = self.goes_back(now);
        self.back.set(None);
        back
    }

    pub(crate) fn goes_back(&self, now: f64) -> bool {
        self.back.get().is_some_and(|pressed| now - pressed < MEANT)
    }

    /// Turns the side with `next` to the listener, who sees `last`. One that is still turning goes on from where it is,
    /// and `next` comes on the side that nobody sees.
    pub(crate) fn flip(&self, last: &ArtId, next: &ArtId, now: f64) {
        let way = if self.is_back(now) { -1.0 } else { 1.0 };
        let mut faces = self.faces.borrow_mut();
        if faces.is_none() {
            self.at.set(0.0);
            self.pace.set(0.0);
        }
        let seen = self.at.get().round();
        let faces = faces.get_or_insert_with(|| [last.clone(), last.clone()]);
        faces[1 - side(seen)] = next.clone();
        self.rests.set(seen + way);
        // One that is in the disc's place already goes straight on.
        self.since.set(if self.disc.get() == 0.0 { f32::MIN_POSITIVE } else { 0.0 });
        self.left.set(1.0);
    }

    /// Moves on by `dt` seconds and says how it stands now, or None when nothing turns. `seen` is whether there is a disc
    /// that somebody sees.
    pub(crate) fn step(&self, dt: f32, seen: bool) -> Option<Side> {
        let faces = self.faces.borrow().clone()?;
        if !seen || self.left.get() <= 0.0 {
            self.faces.take();
            self.disc.set(1.0);
            return None;
        }
        let side = |halves: f32| Side { round: halves * PI, faces: faces.clone(), left: self.left.get() };
        // The first picture has the coin over the disc, where it lies as the disc did. From the next on that is gone.
        if self.since.get() == 0.0 {
            self.since.set(f32::MIN_POSITIVE);
            self.disc.set(0.0);
            return Some(side(self.at.get()));
        }
        self.since.set(self.since.get() + dt);
        let frame = dt;
        const STEPS: usize = 4;
        let (pull, dt) = (TAU / ANSWERS, dt / STEPS as f32);
        for _ in 0..STEPS {
            let push = pull * pull * (self.rests.get() - self.at.get()) - 2.0 * DAMPED * pull * self.pace.get();
            self.pace.set(self.pace.get() + push * dt);
            self.at.set(self.at.get() + self.pace.get() * dt);
        }
        if (self.rests.get() - self.at.get()).abs() < 0.008 && self.pace.get().abs() < 0.08 {
            // Whole over the disc for one picture more, which is seen again from the next one on.
            if self.disc.get() == 1.0 {
                self.left.set(self.left.get() - frame / GIVES_WAY);
            }
            self.disc.set(1.0);
        }
        Some(side(self.at.get()))
    }

    /// The coin came down in the last `dt` seconds.
    pub(crate) fn lands(&self, dt: f32) -> bool {
        let since = self.since.get();
        self.faces.borrow().is_some() && since >= LANDS && since - dt < LANDS
    }
}

/// Which of the two sides faces the listener after so many halves of a turn.
fn side(halves: f32) -> usize {
    (halves as i32).rem_euclid(2) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: f32 = 1.0 / 60.0;

    fn covers() -> [ArtId; 4] {
        ["a", "b", "c", "d"].map(ArtId::from)
    }

    /// What the listener sees, from the angle it is at.
    fn seen(coin: &Side) -> &ArtId {
        &coin.faces[usize::from(coin.round.cos() < 0.0)]
    }

    #[test]
    fn it_turns_once_shows_the_next_cover_and_gives_the_disc_back() {
        let ([a, b, ..], turn) = (covers(), Turn::default());
        assert!(turn.step(FRAME, true).is_none());
        turn.flip(&a, &b, 10.0);
        let first = turn.step(FRAME, true).unwrap();
        assert!(first.round == 0.0 && seen(&first) == &a && turn.disc.get() == 0.0, "it jumps off");
        let (mut last, mut frames, mut landed) = (first, 0, 0);
        while let Some(now) = turn.step(FRAME, true) {
            assert!((now.round - last.round).abs() < 0.6, "it jumps from {} to {}", last.round, now.round);
            landed += usize::from(turn.lands(FRAME));
            (last, frames) = (now, frames + 1);
        }
        assert!((35..70).contains(&frames) && landed == 1, "{frames} frames, came down {landed} times");
        assert!((last.round - PI).abs() < 0.03 && last.left < 0.2 && seen(&last) == &b && turn.disc.get() == 1.0);
        assert!(turn.step(FRAME, true).is_none());
    }

    #[test]
    fn previous_turns_it_the_other_way_and_only_when_it_was_just_pressed() {
        let [a, b, ..] = covers();
        for (back, later, way) in [(true, 0.2, -1.0), (true, 60.0, 1.0), (false, 0.2, 1.0)] {
            let turn = Turn::default();
            turn.pressed(back, 10.0);
            turn.flip(&a, &b, 10.0 + later);
            (0..12).for_each(|_| _ = turn.step(FRAME, true));
            assert!(turn.at.get() * way > 0.2, "{back} {later}");
        }
    }

    /// Next, Next, Next, Previous within a second: what faces the listener never becomes another picture there.
    #[test]
    fn presses_in_a_row_never_change_the_side_that_is_seen() {
        for gap in [1, 5, 9, 14, 20, 33] {
            let ([a, b, c, d], turn) = (covers(), Turn::default());
            let mut last: Option<Side> = None;
            let mut frames = |count: usize| {
                for _ in 0..count {
                    let Some(now) = turn.step(FRAME, true) else { return };
                    if let Some(last) = &last {
                        assert!((now.round - last.round).abs() < 1.0);
                        let edge = now.round.cos() * last.round.cos() < 0.0;
                        assert!(edge || seen(&now) == seen(last), "a picture changes {} round, {gap} frames apart", now.round);
                    }
                    last = Some(now);
                }
            };
            for (from, to, back) in [(&a, &b, false), (&b, &c, false), (&c, &d, false), (&d, &c, true)] {
                turn.pressed(back, 1.0);
                turn.flip(from, to, 1.0);
                frames(gap);
            }
            frames(400);
            assert!(turn.step(FRAME, true).is_none(), "it never rests");
            assert_eq!(last.as_ref().map(seen), Some(&c), "{gap} frames apart");
        }
    }

    #[test]
    fn with_nobody_looking_the_disc_is_simply_there() {
        let ([a, b, ..], turn) = (covers(), Turn::default());
        turn.flip(&a, &b, 1.0);
        turn.step(FRAME, true);
        assert!(turn.step(FRAME, false).is_none() && turn.disc.get() == 1.0);
    }
}
