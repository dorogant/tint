//! TV mode: Now Playing or Lyrics with the controls put away (⇧⌘H, and Up on Now
//! Playing), to look at from across a room. Escape, Down and ⇧⌘H bring them back, and
//! so does the pointer when it goes down to where they normally are; while it moves at all,
//! a button in the corner says so (`TVMode` and `HiddenControlsChrome` on the Mac).

use crate::app::{State, Tint};
use crate::components::pill;
use crate::controls::{PRESSED, sheen};
use crate::fx::On;
use crate::icons::SCREEN;
use crate::motion::turns;
use crate::navigation::Surface;
use crate::theme::smooth;
use crate::words::t;
use rune::{Cursor, El, Key, KeyEvent, Mods, PointerEvent, Tx, WakeKey};

const WAKE: WakeKey = WakeKey::new(0x7469_6e74_0005);

/// How long the pointer rests before the button in the corner goes again, in seconds.
const PATIENCE: f64 = 2.5;

/// The share of the window's height, from the bottom, that brings the controls back.
const FOOT: f32 = 0.25;

#[derive(Default)]
pub(crate) struct Tv {
    away: bool,
    /// Until when the way back shows, on the app clock. None once the pointer has rested.
    awake: Option<f64>,
    /// The pointer has been seen above the window's foot since the controls went.
    /// One that already rested there, or that a resize slid under it, must leave first.
    armed: bool,
    /// The window's height when the pointer last moved.
    height: f32,
}

impl State {
    /// The controls are put away.
    pub fn away(&self) -> bool {
        self.tv.away
    }

    /// They are, and the pointer has rested: it is out of sight, and lights nothing under it.
    pub(crate) fn rested(&self) -> bool {
        self.tv.away && self.tv.awake.is_none()
    }
}

impl Tint {
    pub(crate) fn put_away(&mut self, away: bool, tx: &mut Tx) {
        let away = away && self.nav.surface() != Surface::Library;
        let now = tx.clock();
        self.toolbar.close();
        // The pointer is on the button that was just pressed, or wherever it was.
        self.tv = Tv { away, awake: away.then_some(now + PATIENCE), ..Tv::default() };
        if away { tx.wake_at_key(WAKE, now + PATIENCE) } else { tx.cancel_wake(WAKE) }
        tx.set_cursor(None);
        tx.motion(smooth());
    }

    /// Now Playing with the controls away and the pointer at rest. For pictures.
    #[doc(hidden)]
    pub fn pose_tv(&mut self) {
        self.nav.show(Surface::NowPlaying);
        self.tv = Tv { away: true, ..Tv::default() };
    }
}

/// Run from `poll`. True when the mode ended with its page, or the pointer has rested.
pub(crate) fn tick(state: &mut State, now: f64, tx: &mut Tx) -> bool {
    if !state.tv.away {
        return false;
    }
    if state.nav.surface() == Surface::Library {
        state.tv = Tv::default();
        tx.set_cursor(None);
        return true;
    }
    if state.tv.awake.is_none_or(|until| now < until) {
        return false;
    }
    state.tv.awake = None;
    tx.set_cursor(Some(Cursor::Hidden));
    tx.animated();
    true
}

/// The keys of Now Playing and Lyrics. Up goes from the library to Now Playing and on to TV mode,
/// and Down the same way back, a step at a press.
pub(crate) fn on_key(app: &mut Tint, event: &KeyEvent, tx: &mut Tx) -> bool {
    let surface = app.nav.surface();
    if surface == Surface::Library {
        return on_key_in_the_library(app, event, tx);
    }
    // A held key's repeats are taken and do nothing more.
    if event.is_command('h') && event.mods.shift {
        if !tx.key_repeat() {
            app.put_away(!app.away(), tx);
        }
        return true;
    }
    if event.is_command('l') && event.mods.shift && surface == Surface::NowPlaying {
        app.settings.split_lyrics ^= !tx.key_repeat();
        return true;
    }
    if !matches!(event.key, Key::Escape | Key::Down | Key::Up) || event.mods != Mods::NONE || tx.text_focused() {
        return false;
    }
    if covered(app, tx) {
        return false;
    }
    // The arrows are Now Playing's only: on Lyrics the list may want them.
    if !app.away() && event.key != Key::Escape && surface == Surface::Lyrics {
        return false;
    }
    if tx.key_repeat() {
        return true;
    }
    match (event.key == Key::Up, app.away()) {
        (true, true) => {}
        (true, false) => app.put_away(true, tx),
        (false, true) => app.put_away(false, tx),
        (false, false) => app.go_back(tx),
    }
    true
}

/// Up brings Now Playing up over the page. A list with the keyboard, a slider and a field have
/// taken theirs before this hears of one, and the site's page scrolls with it.
fn on_key_in_the_library(app: &mut Tint, event: &KeyEvent, tx: &mut Tx) -> bool {
    let up = event.key == Key::Up && event.mods == Mods::NONE && !tx.text_focused();
    if !up || covered(app, tx) || crate::youtube::has_the_keyboard(tx) {
        return false;
    }
    if !tx.key_repeat() {
        app.open_player(tx);
    }
    true
}

/// What is open over the page has the keyboard. Its own Escape closes it before `on_key` hears of
/// one, and an arrow would change the page under it.
fn covered(app: &Tint, tx: &Tx) -> bool {
    app.toolbar.is_open() || tx.focus_within("save-sheet")
}

/// Watches the pointer over the whole `window` while the controls are away.
pub(crate) fn watched(window: El) -> El {
    window
        .on_pointer_move_local(|app: &mut Tint, at: PointerEvent, tx: &mut Tx| {
            let now = tx.clock();
            let tv = &mut app.tv;
            if tv.height != at.h {
                (tv.height, tv.armed) = (at.h, false);
            }
            let low = at.y >= at.h * (1.0 - FOOT);
            if low && tv.armed {
                return app.put_away(false, tx);
            }
            tv.armed |= !low;
            tx.wake_at_key(WAKE, now + PATIENCE);
            if tv.awake.replace(now + PATIENCE).is_some() {
                tx.live_only();
            } else {
                tx.set_cursor(None);
            }
        })
        // It comes back from outside the foot, wherever it comes back.
        .on_hover_change(|app: &mut Tint, inside, tx: &mut Tx| {
            app.tv.armed |= !inside;
            tx.live_only();
        })
}

/// The button that brings the controls back, for as long as the pointer moves.
pub(crate) fn way_back(app: &Tint) -> Option<El> {
    app.tv.awake.map(|_| shown(app))
}

pub(super) fn shown(app: &Tint) -> El {
    let s = app.scale();
    let tall = s.px(34.0);
    let button = pill(On::BACKGROUND, tall)
        .key("show-controls")
        .px(s.px(14.0))
        .gap(s.px(8.0))
        .role("button")
        .label(t("Show controls"))
        .focusable(true)
        .hover_group_pointer()
        .press_scale(PRESSED)
        .on_press(|app: &mut Tint, tx: &mut Tx| app.put_away(false, tx))
        .child(sheen(tall / 2.0))
        .child(s.symbol(&SCREEN, 15.0, 0.85))
        .child(s.label(t("Show controls"), 12.5, 600.0, 0.95));
    let inset = s.margin * 3.0;
    // It lies where the toolbar's tools were.
    turns(app, button.pin(None, Some(inset), Some(inset), None))
}
