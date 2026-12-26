//! How often the window is drawn while music moves it.
//!
//! Now Playing is there to be watched, so it is drawn as often as the display
//! refreshes. Everywhere else what the music moves is the background behind a page, the
//! playhead and a metal button, and the analyzer is heard thirty times a second anyway.
//! There the window is woken for one picture at a time and rests in between. So it is on
//! Now Playing with graphics that are too slow for more: they took all of their time over it.
//!
//! This is only for what moves by itself. A hand that scrolls, a pointer that is followed, a page
//! that opens are drawn at the display's own rate on every page, and between those pictures the
//! music has its own as if they weren't there.
//!
//! A Mac draws a window that was woken with the display's next refresh. Windows draws it at
//! once, whenever that is, and shows it with the next: there the refreshes are counted here
//! (`Refresh`), or one picture would stay for one of them and the next for two.

use rune::{El, Live, LoopSpec, Tx, WakeKey, el};
use std::cell::Cell;
use std::rc::Rc;

const WAKE: WakeKey = WakeKey::new(0x7469_6e74_0009);

/// Seconds from one picture to the next.
const BEAT: f64 = 1.0 / 30.0;

/// A picture is asked for this long after the last one. A display takes one only when it
/// refreshes: asked for just behind a refresh it would come with the next, and thirty a
/// second would come unevenly. Four milliseconds before is in time for any display.
const STEP: f64 = BEAT - 0.004;

/// Pictures a second for the music alone, on a page that is there to be watched and on any other.
/// A display may refresh 144 or 240 times a second, and nothing here is fast enough to show it.
const RATES: (f64, f64) = (60.0, 30.0);

/// How long after a refresh the picture for the next is asked for: there is most time to draw it
/// then. The system's word for when that was is good to a tenth of it.
const BEHIND: f64 = 0.001;

/// A wake may come this long before the refresh it should follow, and asks for the picture all the
/// same. Rune takes a wake that is due before the display refreshes again, seen from when the app was
/// last asked, on that refresh, by its own count of them. One that was told to wait out the rest of
/// `BEHIND` came back on the refresh after, and so did the next few: six pictures in a hundred were late.
const EARLY: f64 = 0.001;

/// How the display the window is on refreshes, on a system that draws a woken window at once.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Refresh {
    /// Seconds from one time to the next.
    pub every: f64,
    /// Seconds since the last time, where the system says when that was.
    pub since: Option<f64>,
}

/// Refreshes a second that displays are made for.
const USUAL: [u32; 13] = [24, 30, 48, 50, 60, 72, 75, 90, 100, 120, 144, 165, 240];

impl Refresh {
    /// Seconds from one refresh to the next on a display that is said to refresh `hertz` times a
    /// second, by a system that leaves out what comes after the point. Windows says 59 of a display
    /// that does it 60 times in 1.001 seconds, as televisions do. Taken at its word one picture a
    /// second would be seen for a refresh more than the others, or less.
    pub fn named(hertz: u32) -> f64 {
        let next = hertz + 1;
        if USUAL.contains(&next) { 1.001 / f64::from(next) } else { 1.0 / f64::from(hertz) }
    }

    /// How many refreshes one of `rate` pictures a second stays for. A whole number, or they would
    /// come unevenly; the smaller of two that are as near. On displays of 48 and 96 two are nearer than
    /// one, by so little that with 0.4 here one that says 47.95 was drawn twice as often behind a page.
    fn apart(self, rate: f64) -> f64 {
        (1.0 / (rate * self.every) + 0.45).floor().max(1.0)
    }
}

/// Shared with the compositor: it knows whether anything still moves, and is asked
/// whether to go on drawing without being shown the window's state.
#[derive(Clone, Default)]
pub(crate) struct Pace(Rc<Beat>);

struct Beat {
    /// The last picture had something in it that the music moves.
    moving: Cell<bool>,
    /// When the last one for the music was drawn, on the app's clock. The next is counted from here and
    /// not from when this one was asked for, or a wake's lateness would add up from picture to picture.
    drawn: Cell<f64>,
    /// The next has been asked for and isn't drawn yet.
    due: Cell<bool>,
    /// A wake is set that asks for it.
    armed: Cell<bool>,
    /// The graphics here are slow ones (`is_slow` in `fx`).
    slow: Cell<bool>,
    /// The page is there to be watched (`State::is_show`).
    show: Cell<bool>,
    /// Where a woken window is drawn at once: asks how its display refreshes.
    display: Cell<Option<fn() -> Refresh>>,
    /// The time from one to the next, as it said last.
    every: Cell<Option<f64>>,
    /// When the last picture was to be asked for. It is drawn as late as the wake came.
    asked: Cell<f64>,
    /// What asks for it: a bound value that is set has the window drawn as it is. A `poll`
    /// that says something changed would have every view built again, thirty times a second.
    pulse: Live<f32>,
    /// The next comes as soon as the display takes one, whoever asks.
    hurried: Cell<bool>,
}

impl Default for Beat {
    fn default() -> Beat {
        Beat {
            moving: Cell::default(),
            drawn: Cell::default(),
            due: Cell::default(),
            armed: Cell::default(),
            slow: Cell::default(),
            show: Cell::default(),
            display: Cell::default(),
            every: Cell::default(),
            asked: Cell::default(),
            pulse: Live::new(0.0),
            hurried: Cell::default(),
        }
    }
}

impl Beat {
    fn rate(&self) -> f64 {
        if self.show.get() && !self.slow.get() { RATES.0 } else { RATES.1 }
    }

    /// When the picture after the last one is to be asked for, how long that one stays, and how long
    /// before its time a wake asks for it all the same.
    fn next(&self, now: f64) -> (f64, f64, f64) {
        let drawn = self.drawn.get();
        let Some(display) = self.display.get() else { return (drawn + STEP, BEAT, 0.0) };
        let refresh = display();
        self.every.set(Some(refresh.every));
        let stays = refresh.apart(self.rate()) * refresh.every;
        let (from, early) = match refresh.since {
            // From the refresh it was drawn after, and not from when, or a wake's lateness would
            // add up from picture to picture.
            Some(since) => {
                let last = now - since;
                (last + ((drawn + EARLY - last) / refresh.every).floor() * refresh.every + BEHIND, BEHIND + EARLY)
            }
            // Nor would it here. The pictures come evenly, but some may just miss a refresh. The next
            // wake is a refresh away as well, so the one that is nearer to the time asks.
            None => {
                let asked = self.asked.get();
                (if (0.0..refresh.every).contains(&(drawn - asked)) { asked } else { drawn }, refresh.every / 2.0)
            }
        };
        (from + stays, stays, early)
    }
}

impl Pace {
    /// Run from `poll`: asks for the next picture when it is time, and to be woken then. True
    /// when it has asked.
    pub(crate) fn tick(&self, now: f64, visible: bool, tx: &mut Tx) -> bool {
        let beat = &*self.0;
        if !visible || !beat.moving.get() {
            beat.moving.set(false);
            beat.due.set(false);
            if beat.armed.replace(false) {
                tx.cancel_wake(WAKE);
            }
            return false;
        }
        let (mut next, stays, early) = beat.next(now);
        let due = now >= next - early;
        if due {
            beat.due.set(true);
            beat.asked.set(next);
            // It counts as set although it is what it was. One that changes has Rune look for what is bound to it.
            beat.pulse.set_with_velocity(0.0, 0.0);
            // It is drawn with the refresh this was in time for. When it comes later the wake
            // finds that out, and sets another.
            next += stays;
            if next <= now {
                next = now + stays;
            }
        }
        beat.armed.set(true);
        tx.wake_at_key(WAKE, next);
        due
    }

    /// The window was drawn at `now`, and `moving` is whether another picture should follow. `hurried` is
    /// whether one does with the next refresh.
    ///
    /// One that nobody asked for here is a hand's, and the next isn't counted from it. Under a pointer that
    /// moves there is one of those with every refresh, and each put the music's off again: the wave and the
    /// visualizer stood still for as long as the pointer moved over them.
    ///
    /// Where this pace takes over from the display's, the next is counted from the background's last picture, `since`
    /// seconds ago. Counted from this one, the background stood still for up to twice as long as usual just then.
    pub(crate) fn drawn(&self, now: f64, moving: bool, hurried: bool, since: f64) {
        let beat = &*self.0;
        beat.hurried.set(hurried);
        let (asked, went_on) = (beat.due.replace(false), beat.moving.replace(moving));
        if asked {
            beat.drawn.set(now);
        } else if !went_on {
            beat.drawn.set(now - since.clamp(0.0, BEAT));
        }
    }

    /// Whether the picture that is being drawn was asked for here. None where the pictures don't go by this pace.
    pub(crate) fn asked(&self) -> Option<bool> {
        self.0.moving.get().then(|| self.0.due.get())
    }

    /// Whether a page that is there to be watched is drawn with every refresh. Otherwise it goes by
    /// this pace as well: the graphics are slow, or the display refreshes faster than is any use.
    pub(crate) fn has_every_refresh(&self) -> bool {
        !self.0.slow.get() && self.0.display.get().is_none_or(|display| display().apart(RATES.0) <= 1.0)
    }

    /// What the next pictures are of, and on what they are drawn.
    pub(crate) fn draws(&self, show: bool, slow: bool) {
        self.0.show.set(show);
        self.0.slow.set(slow);
    }

    /// A woken window is drawn at once here, and `display` says how it is shown.
    pub(crate) fn watch(&self, display: fn() -> Refresh) {
        self.0.display.set(Some(display));
    }

    /// Seconds from one refresh to the next, where a woken window is drawn at once.
    pub(crate) fn refresh(&self) -> Option<f32> {
        self.0.every.get().map(|every| every as f32)
    }

    /// Something in sight moves with the music, and the window is drawn for it at this pace.
    pub(crate) fn moving(&self) -> bool {
        self.0.moving.get()
    }

    /// Every refresh brings a picture for now.
    pub(crate) fn hurried(&self) -> bool {
        self.0.hurried.get()
    }

    /// Whether to go on drawing: a picture is due, or nothing is set yet that would ask for it.
    pub(crate) fn wants_more(&self) -> bool {
        self.0.moving.get() && (self.0.due.get() || !self.0.armed.get())
    }

    /// Belongs in the window on every page, and shows nothing.
    ///
    /// It is bound to the one thing of an element that isn't painted, a number for a screen reader, and this
    /// one is hidden from those. Bound to its opacity, as it was, it had Rune walk the whole page for every
    /// picture, though nothing on it had changed but what the compositor draws: on an M3 that was 15 % of the
    /// instructions Home took with a song playing.
    pub(crate) fn pulse(&self) -> El {
        el().key("pulse").absolute(0.0, 0.0).size(0.0, 0.0).inert().live_range_value(&self.0.pulse).a11y_hidden()
    }
}

/// Has Rune look whether a covered window is in sight again. Shows nothing.
///
/// Windows doesn't say when the last window over this one goes. Rune looks once a second, without
/// drawing, but only while something in the window moves without end, as a spinner does: that would
/// have stood still meanwhile. What the music moves is no such thing to it, so a window that had been
/// covered whole stood still with its song until the pointer crossed it. This is one, in name.
/// Nothing of it can be seen, so Rune neither wakes nor paints for it.
pub(crate) fn lookout() -> El {
    let turn = LoopSpec::slide(1.0, [0.0; 2], [0.0; 2]).essential(true);
    el().key("lookout").absolute(0.0, 0.0).size(1.0, 1.0).inert().opacity(0.0).looping(turn)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Cx, Env, Runtime, col};

    /// Asks for `count` pictures of a window that is drawn at once, on a display of `hertz`, and says
    /// for how many refreshes each was seen. A wake is late by up to a millisecond and a half, the
    /// picture takes `takes` seconds to draw, and `told` is whether the system says when it refreshed.
    fn seen(hertz: f64, show: bool, told: bool, takes: f64, count: usize) -> Vec<i64> {
        thread_local! {
            static NOW: Cell<(f64, f64, bool)> = const { Cell::new((0.0, 0.0, false)) };
        }
        fn display() -> Refresh {
            let (now, every, told) = NOW.get();
            // It is a tenth of a millisecond out, now this way and now that.
            let since = (now % every) + 0.0001 * (now * 7919.0).sin();
            Refresh { every, since: told.then_some(since) }
        }
        let beat = Beat { show: Cell::new(show), display: Cell::new(Some(display)), ..Beat::default() };
        let (mut now, mut shown, mut random) = (5.0, Vec::new(), 1_u32);
        beat.drawn.set(now);
        for _ in 0..count {
            NOW.set((now, 1.0 / hertz, told));
            let (next, ..) = beat.next(now);
            beat.asked.set(next);
            random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            now = next + 0.0015 * f64::from(random >> 16) / 65_536.0;
            beat.drawn.set(now);
            shown.push(((now + takes) * hertz).ceil() as i64);
        }
        shown.windows(2).map(|pair| pair[1] - pair[0]).collect()
    }

    #[test]
    fn pictures_a_window_draws_at_once_are_each_seen_for_as_long() {
        let displays = [
            (47.95, 1, 2), (48.0, 1, 2), (59.94, 1, 2), (60.0, 1, 2), (75.0, 1, 2), (90.0, 1, 3), (95.9, 2, 3), (96.0, 2, 3),
            (100.0, 2, 3), (120.0, 2, 4), (144.0, 2, 5), (165.0, 3, 5), (240.0, 4, 8),
        ];
        for (hertz, watched, usual) in displays {
            for (show, stays) in [(true, watched), (false, usual)] {
                for takes in [0.1 / hertz, 0.35 / hertz] {
                    let seen = seen(hertz, show, true, takes, 400);
                    assert!(seen.iter().all(|&refreshes| refreshes == stays), "{hertz} Hz, watched: {show}, {takes} s to draw: {seen:?}");
                }
                // Without the system's word for when, as many of them as there should be.
                let seen = seen(hertz, show, false, 0.002, 400);
                let mean = seen.iter().sum::<i64>() as f64 / seen.len() as f64;
                assert!((mean - stays as f64).abs() < 0.02, "{hertz} Hz, watched: {show}: {mean} refreshes each");
            }
        }
    }

    #[test]
    fn a_display_named_in_whole_numbers_is_taken_for_what_it_is() {
        for (hertz, really) in [(59, 59.94), (60, 60.0), (119, 119.88), (143, 143.856), (144, 144.0), (74, 74.925), (75, 75.0), (23, 23.976), (85, 85.0)] {
            assert!((1.0 / Refresh::named(hertz) - really).abs() < 0.001, "{hertz}");
        }
    }

    /// Rune looks for as long as `loops_shown`, and a window with this in it rests like one without.
    #[test]
    fn a_covered_window_is_looked_for_and_one_in_sight_is_not_drawn_for_it() {
        fn view(playing: &bool, _: &mut Cx<bool>) -> El {
            let window = col().w_full().h_full();
            if *playing { window.child(lookout()) } else { window }
        }
        for still in [false, true] {
            let mut runtime = Runtime::new(true, view, (400.0, 300.0), Env { system_dark: true, scale: 1.25 });
            runtime.set_system_reduced_motion(still);
            for _ in 0..3 {
                runtime.frame(1.0 / 60.0);
            }
            assert!(runtime.loops_shown(), "nothing for Rune to look for, with motion reduced: {still}");
            assert!(!runtime.animating(), "the window is drawn for it, with motion reduced: {still}");
            assert_eq!(runtime.next_wake(), None, "the window wakes for it, with motion reduced: {still}");
            runtime.update(|playing, _| *playing = false);
            for _ in 0..60 {
                runtime.frame(1.0 / 60.0);
            }
            assert!(!runtime.loops_shown(), "Rune goes on looking for a window nothing moves in, with motion reduced: {still}");
        }
    }
}
