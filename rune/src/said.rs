//! A line said in passing over the bar: what a change to the library came to
//! (`LibraryNoticeView` on the Mac). It asks for nothing and goes by itself, so
//! it is never the only way to learn that something is wrong.

use crate::app::{State, Tint};
use crate::fx::{self, On};
use crate::icons::{ALERT, CHECK};
use crate::theme::{TROUBLE, accent, eyes};
use crate::words::relay;
use rune::{Color, El, LiveRegion, Transition, Tx, WakeKey, icon, row};

const WAKE: WakeKey = WakeKey::new(0x7469_6e74_0006);

/// How long good news stays, and how long trouble does: it has more words and
/// is not expected, so it takes longer to read.
const STAYS: (f64, f64) = (2.5, 6.0);

pub(crate) struct Said {
    words: String,
    trouble: bool,
    /// On the app clock.
    until: f64,
    /// A screen reader has been given it.
    told: bool,
}

impl State {
    /// Says `words` over the bar for a moment, in place of what was said last.
    /// `trouble` marks what didn't work.
    pub fn say(&mut self, words: impl Into<String>, trouble: bool) {
        let stays = if trouble { STAYS.1 } else { STAYS.0 };
        self.said = Some(Said { words: words.into(), trouble, until: self.now + stays, told: false });
    }

    /// What is being said, for a test.
    pub fn saying(&self) -> Option<&str> {
        self.said.as_ref().map(|said| said.words.as_str())
    }
}

/// Takes the line away when it has been up long enough. True when it did.
pub(crate) fn tick(state: &mut State, now: f64, tx: &mut Tx) -> bool {
    match &mut state.said {
        Some(said) if now >= said.until => {
            state.said = None;
            true
        }
        Some(said) => {
            if !std::mem::replace(&mut said.told, true) {
                tx.announce(relay(&said.words), if said.trouble { LiveRegion::Assertive } else { LiveRegion::Polite });
            }
            tx.wake_at_key(WAKE, said.until);
            false
        }
        None => false,
    }
}

/// The line, no wider than `width`. None while nothing is being said.
pub(crate) fn line(app: &Tint, width: f32) -> Option<El> {
    let s = app.scale();
    let said = app.said.as_ref()?;
    let height = s.px(HEIGHT);
    let (glyph, color) = if said.trouble { (&ALERT, Color::srgb(TROUBLE)) } else { (&CHECK, accent()) };
    // It looks past the page. On its way in it can't see the page, and what it saw of it once
    // it had landed changed its shade: 52 of 255 to 38 over a violet cover, 22 to 28 over Chladni.
    // A plate has nothing to show, and needs an edge to be told from the rows it lies on.
    let glass = if eyes().solid { fx::quiet(On::BACKGROUND, 0.2) } else { fx::sheet(On::BACKGROUND, 0.5) };
    let line = row()
        .key("said")
        .h(height)
        .max_w(width)
        .px(s.px(14.0))
        .gap(s.px(8.0))
        .center_y()
        .radius(height / 2.0)
        .child(fx::under(glass, height / 2.0))
        .child(icon(glyph, s.px(15.0)).color(color))
        .child(s.label(relay(&said.words), 12.5, 600.0, 0.95).shrink().min_w(0.0).truncate());
    let motion = if app.still.get() { Transition::opacity() } else { Transition::offset(0.0, s.px(10.0)).combined(Transition::opacity()) };
    Some(line.transition(motion))
}

/// The line's height in Compact points.
pub(crate) const HEIGHT: f32 = 34.0;
