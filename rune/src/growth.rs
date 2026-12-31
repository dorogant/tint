//! How much larger than the listener chose everything is drawn on a large screen.
//!
//! The sizes there are to choose from are measured on a laptop. A monitor has more points and no larger ones, so a window
//! that filled one of them was the same small controls with a lot of night round them, whichever size was
//! chosen. The ruler grows with the screen instead, so that such a window is composed as it is on a laptop, and never
//! by more than the window has room for: a small one on a large screen stays as it was.

use crate::settings::Size;
use std::cell::Cell;

/// The largest screen on which nothing grows, in points: a laptop's.
const LAPTOP: (f32, f32) = (1728.0, 1080.0);

/// What every page has at least where anything has grown, in Compact points at the Standard size. Reckoned at the
/// size that was chosen, a window with no room to spare took back what somebody had just made larger.
const ROOM: (f32, f32) = (1150.0, 720.0);

/// The least that every page is laid out for, in Compact points: the smallest window at `Size::Large`.
const LEAST: (f32, f32) = (752.0, 480.0);

/// However large a screen is, it is looked at from so far away and no farther.
const MOST: f32 = 2.2;

/// It grows by so much at a time: a window that is being resized is laid out anew a few times on its way
/// and not with every point.
const STEP: f32 = 0.05;

/// How far a window has to go past a step for it to count, so that a hand that rests there doesn't have
/// everything jump to and fro.
const SLACK: f32 = 0.015;

/// How many times as large everything may be on a screen of this size, in points.
pub fn on_a_screen(screen: (f32, f32)) -> f32 {
    stepped((screen.0 / LAPTOP.0).min(screen.1 / LAPTOP.1)).clamp(1.0, MOST)
}

/// How many times as large everything is in a `window` that has come to such a screen, both in points.
pub fn in_a_window(screen: (f32, f32), window: (f32, f32)) -> f32 {
    let growth = Growth::default();
    growth.follow(screen, window);
    growth.get()
}

/// The last step that `growth` has reached.
fn stepped(growth: f32) -> f32 {
    // A thousandth more: a screen twice as large as a laptop's is not one step short of it.
    (growth / STEP + 0.001).floor() * STEP
}

/// What everything is drawn at now, kept from one view build to the next.
pub(crate) struct Growth {
    now: Cell<f32>,
    /// What it would be in a window as large as the screen.
    most: Cell<f32>,
    /// How many times a Compact point the ruler may be in the window as it is.
    fits: Cell<f32>,
}

impl Default for Growth {
    fn default() -> Growth {
        Growth { now: Cell::new(1.0), most: Cell::new(1.0), fits: Cell::new(f32::MAX) }
    }
}

impl Growth {
    pub fn get(&self) -> f32 {
        self.now.get()
    }

    /// Whether the window is on a screen where everything grows with it.
    pub fn can(&self) -> bool {
        self.most.get() > 1.0
    }

    /// What `chosen` is drawn at: the two largest sizes need a window with room for them, and are the largest it has
    /// room for in one without.
    pub fn drawn(&self, chosen: Size) -> Size {
        let fits = |size: &Size| *size == Size::Large || size.scale().factor * self.now.get() <= self.fits.get();
        let smaller = Size::ALL.iter().rev().copied().skip_while(|size| *size != chosen);
        if chosen.scale().factor <= Size::Large.scale().factor { chosen } else { smaller.into_iter().find(fits).unwrap_or(chosen) }
    }

    /// For a `window` on a `screen`, both in points.
    pub fn follow(&self, screen: (f32, f32), window: (f32, f32)) {
        let room = (window.0 / ROOM.0).min(window.1 / ROOM.1) / Size::Standard.scale().factor;
        let fits = self.now.get().clamp(stepped(room - SLACK), stepped(room + SLACK));
        self.fits.set((window.0 / LEAST.0).min(window.1 / LEAST.1));
        self.most.set(on_a_screen(screen));
        self.now.set(fits.clamp(1.0, self.most.get()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a window comes to that opens at this size, a tenth of a hundredth being no difference.
    fn opened(screen: (f32, f32), window: (f32, f32)) -> f32 {
        (in_a_window(screen, window) * 1000.0).round() / 1000.0
    }

    #[test]
    fn nothing_grows_on_a_laptop() {
        for screen in [(1280.0, 720.0), (1366.0, 768.0), (1440.0, 900.0), (1512.0, 982.0), (1728.0, 1117.0), (1800.0, 1169.0), (1920.0, 1080.0)] {
            assert_eq!((on_a_screen(screen), opened(screen, screen)), (1.0, 1.0), "{screen:?}");
        }
    }

    #[test]
    fn a_window_that_fills_a_large_screen_grows_with_it() {
        let screens = [((2560.0, 1440.0), 1.3), ((3440.0, 1440.0), 1.3), ((5120.0, 1440.0), 1.3), ((3840.0, 2160.0), 2.0), ((7680.0, 4320.0), 2.2)];
        for (screen, growth) in screens {
            assert_eq!(opened(screen, screen), growth, "{screen:?}");
        }
        // Stood on its end a screen has the width of a laptop's and no more.
        assert_eq!(opened((1440.0, 2560.0), (1440.0, 2560.0)), 1.0);
        assert_eq!(opened((2160.0, 3840.0), (2160.0, 3840.0)), 1.25);
    }

    #[test]
    fn a_window_is_never_given_more_than_it_has_room_for() {
        let (screen, size) = ((3840.0, 2160.0), Size::Standard.scale().factor);
        assert_eq!(opened(screen, (940.0, 600.0)), 1.0, "the smallest window");
        for step in 0..=60 {
            let window = (940.0 + step as f32 * 48.3, 600.0 + step as f32 * 26.0);
            let growth = opened(screen, window);
            let left = (window.0 / (growth * size), window.1 / (growth * size));
            assert!(growth == 1.0 || (left.0 >= ROOM.0 && left.1 >= ROOM.1), "{window:?} grows {growth} times and has {left:?}");
        }
    }

    #[test]
    fn the_largest_sizes_are_drawn_where_there_is_room_and_no_other_is_touched() {
        let drawn = |screen, window| {
            let growth = Growth::default();
            growth.follow(screen, window);
            Size::ALL.iter().map(|size| growth.drawn(*size)).collect::<Vec<_>>()
        };
        for (screen, window) in [((1728.0, 1080.0), (1360.0, 860.0)), ((1512.0, 982.0), (1512.0, 900.0)), ((3840.0, 2160.0), (3840.0, 2160.0))] {
            assert_eq!(drawn(screen, window), Size::ALL, "in {window:?}");
        }
        let small = drawn((1728.0, 1080.0), (940.0, 600.0));
        assert_eq!(small[..4], Size::ALL[..4]);
        assert!(small[4..].iter().all(|size| size.scale().factor <= 1.25), "{small:?}");
    }

    #[test]
    fn a_hand_that_rests_on_a_step_has_nothing_jump() {
        let growth = Growth::default();
        let at = |room: f32| {
            growth.follow((3840.0, 2160.0), (ROOM.0 * room * Size::Standard.scale().factor, 2160.0));
            (growth.get() * 100.0).round() as u32
        };
        assert_eq!(at(1.5), 145, "it has only just got there");
        assert_eq!(at(1.52), 150);
        for shake in [1.505, 1.495, 1.5, 1.49, 1.51] {
            assert_eq!(at(shake), 150, "it jumps at {shake}");
        }
        assert_eq!(at(1.48), 145);
        for shake in [1.495, 1.505, 1.49] {
            assert_eq!(at(shake), 145, "it jumps at {shake}");
        }
        // Drawn out at once it is where it would be by steps, and put on a laptop's screen as it was chosen.
        assert_eq!(at(1.93), 190);
        growth.follow((1512.0, 982.0), (1500.0, 900.0));
        assert_eq!(growth.get(), 1.0);
    }
}
