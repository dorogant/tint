//! Recoverable trouble, shown above the player without covering the library
//! (`PlaybackStatusView` on the Mac). The light at its head says which kind:
//! rings leave it while Tint is waiting for something, and it is still when the
//! next move is the listener's.

use crate::app::{Intent, Tint};
use crate::form::{chief, push};
use crate::fx;
use crate::model::Stage;
use crate::player::{Disconnect, Notice};
use crate::theme::TROUBLE;
use crate::transport::Command;
use crate::words::{fill, relay, t};
use rune::{Color, El, Transition, Tx, el, row, spacer};

const BLUE: u32 = 0x56aaff;

/// What is said of a press on Play with nothing there to play on. This computer can be that.
pub const NO_DEVICE: &str = "No Spotify device is active. Open Spotify on a phone, speaker or computer, then try again.";

/// The banner for the player's notice, or nothing. `width` is the room between the window's margins.
pub fn notice(app: &Tint, width: f32) -> Option<El> {
    let s = app.scale();
    let notice = app.player.notice.as_ref()?;
    // The page that sets playing here up says it already, and what to do about it.
    if app.welcome.here && matches!(notice, Notice::Disconnected { .. }) {
        return None;
    }
    let (words, color, waiting) = match notice {
        Notice::Disconnected { reason, .. } => match reason {
            Disconnect::Pairing { device } => (fill("Select \"%@\" in Spotify's Devices menu to pair playback.", &[device]), BLUE, true),
            Disconnect::Lost => (t("Playback connection lost. Tint will try to reconnect.").to_owned(), TROUBLE, true),
            Disconnect::Expired => (t(crate::welcome::EXPIRED).to_owned(), TROUBLE, false),
            Disconnect::Rejected { message } if message.is_empty() => {
                (t("Spotify didn't accept the saved login. Sign in again to keep playing.").to_owned(), TROUBLE, false)
            }
            Disconnect::Rejected { message } => (relay(message), TROUBLE, false),
        },
        Notice::Error(message) | Notice::Message(message) => (relay(message), TROUBLE, false),
    };
    let sends = |intent: Intent| move |app: &mut Tint, tx: &mut Tx| app.send(tx, intent.clone());
    let line = row()
        .w(width)
        .center_y()
        .gap(s.px(12.0))
        .px(s.px(12.0))
        .py(s.px(10.0))
        .child(light(app, color, waiting))
        // Two lines in a narrow window: what to do about it stands at the end.
        .child(s.label(words, 13.0, 500.0, 0.92).shrink().min_w(0.0).max_lines(2))
        .child(spacer());
    let line = match notice {
        // Neither a new connection nor a new sign-in makes it younger.
        Notice::Disconnected { reason: Disconnect::Expired, .. } => line.child(chief(app, "notice-update", "Update", true, crate::welcome::set_up)),
        Notice::Disconnected { signing_in, .. } => line
            .child(push(app, "reconnect", "Reconnect now", true, sends(Intent::Reconnect)))
            .child(push(app, "sign-in", "Sign in again", !signing_in, sends(Intent::SignIn))),
        Notice::Message(message) => {
            let here = message == NO_DEVICE && !matches!(app.engine.stage, Stage::Unsupported | Stage::Ready);
            line.children(here.then(|| chief(app, "notice-here", "Play on this computer", true, crate::welcome::set_up)))
                .child(push(app, "dismiss-message", "Dismiss", true, sends(Intent::DismissNotice)))
        }
        Notice::Error(_) => line
            .child(push(app, "skip-error", "Next song", true, |app, tx| {
                app.send(tx, Intent::Transport(Command::Next));
                app.send(tx, Intent::DismissNotice);
            }))
            .child(push(app, "dismiss-error", "Dismiss", true, sends(Intent::DismissNotice))),
    };
    // Banners round like the panels below them; their buttons sit 12 pt in, so the corners nest.
    let banner = s.panel().key("notice").w(width).role("alert").child(line);
    Some(if app.still.get() { banner } else { banner.transition(Transition::offset(0.0, -s.px(16.0)).combined(Transition::opacity())) })
}

fn light(app: &Tint, color: u32, waiting: bool) -> El {
    let s = app.scale();
    let (room, side) = (s.px(24.0), s.px(9.0));
    let mut dot = el().size(side, side).radius(side / 2.0).fill(Color::srgb(color));
    if waiting {
        dot = dot.child(fx::under(fx::radar(color, s.px(9.0), 2.0), side / 2.0));
    }
    let ring = Color::srgb(color).alpha(if waiting { 0.0 } else { 0.4 });
    el().size(room, room).center().child(el().size(side * 2.0, side * 2.0).radius(side).center().border(1.0, ring).child(dot))
}
