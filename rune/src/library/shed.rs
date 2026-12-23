//! A song is saved: its plus lets go a drop of the cover's colour, which runs to Songs in the sidebar. The row reaches
//! out for it and swallows it, and its star gives a jump. So it is seen where the song went.
//!
//! The view only has a slot for it while one is under way. The compositor finds the two ends, moves the drop on and
//! draws it (`backdrop::shed`), and with no such row in sight there is nothing to be seen.

use crate::app::Tint;
use crate::model::Track;
use crate::theme::accent_hex;
use rune::{El, Live, Tx, WakeKey};
use std::cell::{Cell, RefCell};
use std::f32::consts::TAU;

/// Seconds until it is at the row, and until nothing of it is left there.
pub(crate) const RUNS: f32 = 0.46;
const LIVES: f32 = 1.42;
/// A little before that the star is hit.
const HITS: f32 = 0.44;
const KICK: f32 = 7.5;
const ANSWERS: f32 = 0.42;
const DAMPED: f32 = 0.48;

/// So many at a time: a listener who saves one song after another sees each of them off.
pub(crate) const MOST: usize = 3;
const OVER: WakeKey = WakeKey::new(0x7469_6e74_000e);

/// One on its way.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Drop {
    /// The key of what lets go of it, and where the middle of that was then, in points. The row it is in may be gone by
    /// the next picture.
    from: String,
    pub at: Option<[f32; 2]>,
    /// 0xRRGGBB.
    pub ink: u32,
    /// Seconds since.
    pub age: f32,
}

#[derive(Default)]
pub(crate) struct Sheds {
    drops: RefCell<Vec<Drop>>,
    /// The window has a slot for them.
    slot: Cell<bool>,
    /// How large the star of Songs is, and how fast that changes.
    star: Star,
    pace: Cell<f32>,
}

struct Star(Live<f32>);

impl Default for Star {
    fn default() -> Star {
        Star(Live::new(1.0))
    }
}

impl Sheds {
    /// Whether the window has to have a slot for them.
    pub(crate) fn is_empty(&self) -> bool {
        self.drops.borrow().is_empty()
    }

    fn add(&self, drop: Drop) {
        let mut drops = self.drops.borrow_mut();
        if drops.len() == MOST {
            drops.remove(0);
        }
        drops.push(drop);
        self.slot.set(true);
    }

    /// True once when the last one is gone: the window has a slot for nothing.
    pub(crate) fn are_over(&self) -> bool {
        self.is_empty() && self.slot.take()
    }

    /// Moves on by `dt` seconds. `place` finds the middle of what a key names. True while anything moves; the star's row
    /// has to be in sight (`seen`) for that.
    pub(crate) fn step(&self, dt: f32, seen: bool, place: impl Fn(&str) -> Option<[f32; 2]>) -> bool {
        let mut hit = false;
        let mut drops = self.drops.borrow_mut();
        for drop in drops.iter_mut() {
            if drop.at.is_none() {
                drop.at = place(&drop.from);
            } else {
                let before = drop.age;
                drop.age += dt;
                hit |= before < HITS && drop.age >= HITS;
            }
        }
        // Gone at once where they can't be seen.
        drops.retain(|drop| seen && drop.at.is_some() && drop.age < LIVES);
        let (mut size, mut pace) = (self.star.0.get(), self.pace.get() + if hit && seen { KICK } else { 0.0 });
        let pull = TAU / ANSWERS;
        for _ in 0..4 {
            pace += (pull * pull * (1.0 - size) - 2.0 * DAMPED * pull * pace) * dt / 4.0;
            size += pace * dt / 4.0;
        }
        if !seen || ((size - 1.0).abs() < 0.002 && pace.abs() < 0.02) {
            (size, pace) = (1.0, 0.0);
        }
        self.pace.set(pace);
        if self.star.0.get() != size {
            self.star.0.set(size);
        }
        size != 1.0 || !drops.is_empty()
    }

    /// Those that can be drawn.
    pub(crate) fn drops(&self) -> Vec<Drop> {
        self.drops.borrow().iter().filter(|drop| drop.at.is_some()).cloned().collect()
    }

    /// `star`, which gives a jump as a drop hits it.
    pub(super) fn jumping(&self, star: El) -> El {
        star.live_scale(&self.star.0)
    }
}

/// `track` was saved to Liked Songs from what is keyed `from`.
pub(super) fn shed(app: &mut Tint, tx: &mut Tx, track: &Track, from: &str) {
    if app.still.get() {
        return;
    }
    let ink = track.art.as_ref().and_then(|art| app.art.palette(art)).map_or_else(accent_hex, |palette| palette.accent);
    app.sheds.add(Drop { from: from.to_owned(), at: None, ink, age: 0.0 });
    tx.wake_at_key(OVER, tx.clock() + f64::from(LIVES) + 0.1);
}

#[cfg(test)]
impl Drop {
    pub(crate) fn testing(at: [f32; 2], ink: u32, age: f32) -> Drop {
        Drop { from: String::new(), at: Some(at), ink, age }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: f32 = 1.0 / 60.0;

    fn drop(ink: u32) -> Drop {
        Drop { from: "plus".into(), at: None, ink, age: 0.0 }
    }

    #[test]
    fn it_is_let_go_of_hits_the_star_once_and_is_gone() {
        let sheds = Sheds::default();
        assert!(!sheds.step(FRAME, true, |_| None));
        sheds.add(drop(1));
        // It starts where the plus was when it was pressed, wherever that is later.
        assert!(sheds.step(FRAME, true, |_| Some([900.0, 300.0])) && sheds.drops()[0].age == 0.0);
        let (mut frames, mut largest, mut hit) = (0, 1.0f32, 0.0);
        while sheds.step(FRAME, true, |_| Some([0.0; 2])) {
            frames += 1;
            assert!(sheds.drops().iter().all(|drop| drop.at == Some([900.0, 300.0])));
            let size = sheds.star.0.get();
            if hit == 0.0 && size != 1.0 {
                hit = frames as f32 * FRAME;
            }
            largest = largest.max(size);
        }
        assert!((HITS..HITS + 0.04).contains(&hit) && (1.15..1.5).contains(&largest), "hit at {hit} s, as large as {largest}");
        assert!((LIVES - 0.02..LIVES + 0.5).contains(&(frames as f32 * FRAME)) && sheds.is_empty() && sheds.star.0.get() == 1.0);
    }

    #[test]
    fn with_no_row_in_sight_or_nothing_to_let_go_of_it_there_is_none() {
        for (seen, at) in [(false, Some([1.0; 2])), (true, None)] {
            let sheds = Sheds::default();
            sheds.add(drop(1));
            assert!(!sheds.step(FRAME, seen, |_| at) && sheds.is_empty());
        }
    }

    #[test]
    fn a_fourth_takes_the_place_of_the_first() {
        let sheds = Sheds::default();
        (0..4).for_each(|ink| sheds.add(drop(ink)));
        sheds.step(FRAME, true, |_| Some([1.0; 2]));
        assert_eq!(sheds.drops().iter().map(|drop| drop.ink).collect::<Vec<_>>(), [1, 2, 3]);
    }
}
