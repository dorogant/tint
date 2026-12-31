//! An advertisement on YouTube Music. It plays to its end: Tint neither skips one nor blocks it, and for as long the
//! site doesn't answer to Next, to Previous or to a hand on the playhead. Left as they always are, those looked
//! broken: "the next-song button doesn't work", a listener wrote, though the next song came by itself. So what waits
//! is dimmed and says why, and a capsule stands where the artists' names do.

use crate::app::{Intent, State, Tint};
use crate::navigation::Service;
use crate::theme::{Scale, WHITE};
use crate::transport::Command;
use crate::words::t;
use rune::{El, Transition, Tx, row};

/// Why nothing answers: under the pointer, for a screen reader, and over the bar after a press.
pub(crate) const WHY: &str = "YouTube plays this one to its end. The music comes next.";

/// How far a button that does nothing is dimmed, whatever keeps it from it.
pub(crate) const DIM: f32 = 0.35;

impl State {
    /// What sounds is an advertisement. Once Spotify plays the site's last word on it stands, and means nothing.
    pub fn advert(&self) -> bool {
        self.youtube.advert && self.player.service == Service::YouTubeMusic && self.player.track.is_some()
    }

    /// Whether `intent` has to wait for the advertisement to end. The sound is the listener's all the same: it stops
    /// and goes on, and is as loud as they like.
    pub(crate) fn waits(&self, intent: &Intent) -> bool {
        self.advert()
            && match intent {
                Intent::Transport(command) => !matches!(command, Command::TogglePlayPause | Command::Resume),
                Intent::Seek { .. } => true,
                Intent::SetLiked { uri, .. } => self.player.track.as_ref().is_some_and(|track| track.uri == *uri),
                _ => false,
            }
    }
}

/// `control`, which waits: dimmed, and there all the same for the pointer and the keyboard, to say why. Its handler
/// still hears a press, and what that sends is turned down (`State::steered`).
pub(crate) fn waiting(control: El) -> El {
    control.opacity(DIM).aria_disabled(true).aria_disabled_pressable(true).focusable(true).help(t(WHY))
}

/// A press on what sends nothing by itself.
pub(crate) fn say_why(app: &mut Tint, tx: &mut Tx) {
    app.now = tx.clock();
    app.mention(WHY);
}

/// The word itself in a capsule `tall` points tall, with letters of `size` points, both measured with `s`. Quiet: it
/// isn't a button, and doesn't ask for anything.
pub(crate) fn mark(key: &'static str, s: Scale, tall: f32, size: f32) -> El {
    let height = s.px(tall);
    row()
        .key(key)
        .h(height)
        .px(s.px(tall * INSET))
        .center()
        .radius(height / 2.0)
        .fill(WHITE.alpha(0.12))
        .role("note")
        .label(t(NAME))
        .help(t(WHY))
        .help_above()
        .child(s.label(t(NAME), size, WEIGHT, 0.82))
        .transition(Transition::opacity())
}

/// How wide such a one is.
pub(crate) fn width(s: Scale, tall: f32, size: f32) -> f32 {
    s.wide(t(NAME), size, WEIGHT).ceil() + s.px(tall * INSET) * 2.0
}

const NAME: &str = "Advertisement";
const WEIGHT: f32 = 600.0;
/// From the capsule's end to the word, as a share of its height.
const INSET: f32 = 0.45;
