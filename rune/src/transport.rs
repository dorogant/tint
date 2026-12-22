//! Shuffle, previous, play, next and repeat (`TransportControls` on the Mac),
//! shared by the bottom bar and Now Playing. Play is a coin of liquid metal in
//! the interface's trim, and the press that starts music sends a wave across the
//! window from it.

use crate::app::{Intent, Tint};
use crate::components::coin;
use crate::fx::{self, Glow};
use crate::icons::{NEXT, PAUSE, PLAY, PREV, REPEAT, REPEAT_ONE, SHUFFLE};
use crate::motion::{BOUNCE, KICK, answers, replaces, ring};
use crate::theme::{BLACK, Scale, WHITE, accent, accent_hex, accent_hover, hover_in, hover_out, press, release};
use crate::words::t;
use rune::{El, Icon, Side, Transition, Tx, el, icon, row};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Shuffle,
    Previous,
    TogglePlayPause,
    Resume,
    Next,
    CycleRepeat,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Playback {
    /// No engine to tell: every control is off, with no action and no focus.
    Unavailable,
    Paused,
    Loading,
    Playing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Repeat {
    Off,
    Context,
    Track,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placement {
    /// The bottom bar.
    Mini,
    /// Now Playing.
    Stage,
}

impl Placement {
    /// Where the words for what a button does are shown. The bar is the last thing in the window:
    /// under a button they would lie on the bar's own second row.
    pub fn hint(self) -> Side {
        match self {
            Placement::Mini => Side::Top,
            Placement::Stage => Side::Bottom,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Transport {
    pub playback: Playback,
    /// None where the service shuffles what is queued once and keeps no state to show.
    pub shuffle: Option<bool>,
    pub repeat: Repeat,
}

/// The five controls, for the bar or for Now Playing, measured with `s`.
pub fn controls(app: &Tint, s: Scale, placement: Placement) -> El {
    let Transport { playback, shuffle, repeat } = app.player.transport;
    let (side, size, gap) = match placement {
        Placement::Mini => (s.px(44.0), 15.0, s.px(4.0)),
        Placement::Stage => (s.px(58.0), 17.0, s.px(10.0)),
    };
    let enabled = playback != Playback::Unavailable;
    let small = |key: &'static str, name: &'static str, glyph: &'static Icon, size: f32, lit: bool, command: Command| {
        let across = s.px((size * 2.1).round());
        let mark = mark(glyph, s.px(size * 1.35), lit, enabled);
        let body = match command {
            // These two lean the way they go.
            Command::Previous => face(mark, across, lit, enabled).press_scale(0.96).press_offset(-s.px(LEAN), 0.0),
            Command::Next => face(mark, across, lit, enabled).press_scale(0.96).press_offset(s.px(LEAN), 0.0),
            Command::Shuffle => {
                // Turned off it only kicks.
                face(answers(app, key, KICK, mark), across, lit, enabled).children(ring(app, key, across).filter(|_| lit))
            }
            _ => face(replaces(glyph, answers(app, key, BOUNCE, mark)), across, lit, enabled),
        };
        let body = body.key(key).role("button").label(name);
        if !enabled {
            return body.disabled(true).opacity(0.35);
        }
        body.focusable(true).help(name).help_side(placement.hint()).on_press(move |app: &mut Tint, tx: &mut Tx| {
            if matches!(command, Command::Shuffle | Command::CycleRepeat) {
                app.answer(tx, key);
            }
            app.send(tx, Intent::Transport(command));
        })
    };
    let shuffling = shuffle == Some(true);
    let shuffle_button = small("shuffle", t("Shuffle"), &SHUFFLE, size - 1.0, shuffling, Command::Shuffle);
    let shuffle_button = if let Some(on) = shuffle { shuffle_button.checked(on) } else { shuffle_button };
    let (repeat_icon, repeat_name) = match repeat {
        Repeat::Off => (&REPEAT, t("Repeat off")),
        Repeat::Context => (&REPEAT, t("Repeat all")),
        Repeat::Track => (&REPEAT_ONE, t("Repeat one")),
    };
    let repeating = repeat != Repeat::Off;
    let repeat_button = small("repeat", repeat_name, repeat_icon, size - 1.0, repeating, Command::CycleRepeat);
    row()
        .center_y()
        .gap(gap)
        .child(shuffle_button)
        .child(small("previous", t("Previous"), &PREV, size, false, Command::Previous))
        .child(play(app, s, playback, side).help_side(placement.hint()))
        .child(small("next", t("Next"), &NEXT, size, false, Command::Next))
        .child(repeat_button.checked(repeating))
}

/// The one button to press: a coin of the trim metal, `side` across.
fn play(app: &Tint, s: Scale, playback: Playback, side: f32) -> El {
    let (glyph, name) = match playback {
        Playback::Unavailable | Playback::Paused => (&PLAY, t("Play")),
        Playback::Loading => (&PAUSE, t("Pause loading track")),
        Playback::Playing => (&PAUSE, t("Pause")),
    };
    let mut button = el().key("play").size(side, side).radius(side / 2.0).role("button").label(name);
    if playback == Playback::Loading {
        // Waiting for the song: rings leave the coin, and a quiet one stays on its
        // edge, which is all there is to see with motion off.
        button = button
            .child(fx::under(fx::radar(accent_hex(), s.px(14.0), 1.6), side / 2.0))
            .child(el().absolute(-2.0, -2.0).size(side + 4.0, side + 4.0).radius(side / 2.0 + 2.0).border(1.5, accent().alpha(0.75)));
    }
    let button = button.child(coin(app, glyph, side, (side * 0.45).round()));
    if playback == Playback::Unavailable {
        return button.disabled(true).opacity(0.35);
    }
    button
        .focusable(true)
        .help(name)
        .shadow(s.px(2.0), s.px(8.0), BLACK.alpha(0.4))
        .hover_scale(1.06)
        .hover_motion(hover_in(), hover_out())
        .press_scale(0.93)
        .press_motion(press(), release())
        .on_press(toggle)
}

fn toggle(app: &mut Tint, tx: &mut Tx) {
    // Asked now, not when the coin was drawn: only the press that starts music
    // sends the wave, and playback may have changed since the build.
    let starting = app.player.transport.playback == Playback::Paused;
    app.send(tx, Intent::Transport(Command::TogglePlayPause));
    if starting {
        app.ripple(tx, "play");
    }
}

/// How far Previous and Next go with a press, in Compact points.
const LEAN: f32 = 3.0;

/// The picture on a [`face`]. `lit` is a mode that is on: it takes the accent. Under the pointer
/// it brightens, unless the button does nothing now (`live` is false).
pub(crate) fn mark(glyph: &'static Icon, size: f32, lit: bool, live: bool) -> El {
    let mark = icon(glyph, size).color(if lit { accent() } else { WHITE.alpha(0.68) });
    if live { mark.group_color(if lit { accent_hover() } else { WHITE }) } else { mark }
}

/// The face of a small round button, `side` across, with its `mark` on it: under the
/// pointer a plate fades in behind the mark, with no view build. Under a mode that
/// is on (`lit`) a lamp glows. `live` is false for a button that does nothing now,
/// which answers to nothing. The caller adds the key, the role and the handler.
pub(crate) fn face(mark: El, side: f32, lit: bool, live: bool) -> El {
    let mut button = el().size(side, side).center().radius(side / 2.0);
    if live {
        button = button.hover_group().hover_fill(WHITE.alpha(0.09)).press_scale(0.9).press_motion(press(), release());
    }
    if lit {
        let across = (side / 8.0).round();
        let (left, top) = ((side - across) / 2.0, side - across - (side / 16.0).round());
        // The light is palest along the outline it leaves, which stays under the lamp: showing
        // round it, it was a ring.
        let (inset, lit) = (across / 3.0, across / 3.0);
        // It rises into place as the mode comes on.
        let lamp = el()
            .key("lamp")
            .absolute(left, top)
            .size(across, across)
            .child(fx::glow(Glow::Soft, accent_hex(), 0.55, across).absolute(inset, inset).size(lit, lit).radius(lit / 2.0))
            .child(el().absolute(0.0, 0.0).size(across, across).radius(across / 2.0).fill(accent()))
            .transition(Transition::offset(0.0, 2.0).combined(Transition::opacity()))
            .transition_motion(release(), hover_out());
        button = button.child(lamp);
    }
    button.child(mark)
}
