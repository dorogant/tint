//! The small motions a press is answered with (`PlaybackMotion`, `ShufflePressFeedback` and what
//! symbols do by themselves on the Mac). Each plays once and for the listener's own press: a song
//! skipped from a phone moves no button here. With motion off Rune leaves them all out, and what
//! takes another's place still fades.

use crate::app::Tint;
use crate::theme::{accent, snappy};
use rune::{Beat, Curve, Easing, El, Icon, Sequence, Transition, el};
use std::f32::consts::{PI, TAU};

/// A spring that isn't Rune's, for what the compositor moves: where it is and its pace, `dt` seconds further on its way
/// `to`. `answers` is the seconds it takes to get there, and `damped` 1 swings past nothing.
pub(crate) fn sprung([mut at, mut pace]: [f32; 2], to: f32, answers: f32, damped: f32, dt: f32) -> [f32; 2] {
    let pull = TAU / answers;
    for _ in 0..4 {
        pace += (pull * pull * (to - at) - 2.0 * damped * pull * pace) * dt / 4.0;
        at += pace * dt / 4.0;
    }
    [at, pace]
}

/// The button pressed last, while its picture answers and after.
pub(crate) struct Answered {
    pub key: String,
    /// The app clock at the press.
    pub at: f64,
    /// It has answered. The same button put in another page has nothing more to say.
    pub over: bool,
}

/// Every answer is over by then, in seconds.
pub(crate) const ANSWER: f64 = 0.55;

/// Swells and settles.
pub(crate) const BOUNCE: &[Beat] = &[
    Beat::new(0.0),
    Beat::new(0.1).scale(1.2).easing(Easing::EASE_OUT),
    Beat::new(0.24).scale(0.95),
    Beat::new(0.36).scale(1.02),
    Beat::new(0.46),
];

/// Shuffle's: its two arrows are pulled askew, thrown over and settle.
pub(crate) const KICK: &[Beat] = &[
    Beat::new(0.0),
    Beat::new(0.08).rotate(-24.0 * PI / 180.0).scale(0.84).easing(Easing::EASE_OUT),
    Beat::new(0.21).rotate(20.0 * PI / 180.0).scale(1.06),
    Beat::new(0.36).rotate(-4.0 * PI / 180.0),
    Beat::new(0.52),
];

/// The ring that leaves shuffle as it is turned on.
const RING: &[Beat] = &[
    Beat::new(0.0).scale(0.85).opacity(0.5),
    Beat::new(0.06).scale(0.9).opacity(0.5).easing(Easing::LINEAR),
    Beat::new(0.52).scale(1.3).opacity(0.0).easing(Easing::EASE_OUT),
];

/// The picture on the button keyed `key`, doing `beats` for the last press of it. Another key is
/// what plays them again from their start, so the pictures change places without a fade.
pub(crate) fn answers(app: &Tint, key: &str, beats: &'static [Beat], picture: El) -> El {
    let picture = picture.transition(Transition::none());
    let Some(answered) = app.answered.as_ref().filter(|answered| answered.key == key) else { return picture };
    let picture = picture.key(format!("answer-{}", answered.at.to_bits()));
    if answered.over { picture } else { picture.sequence(Sequence::new(beats).release()) }
}

/// The ring round the button keyed `key`, `side` across, as it answers a press.
pub(crate) fn ring(app: &Tint, key: &str, side: f32) -> Option<El> {
    let answered = app.answered.as_ref().filter(|answered| answered.key == key && !answered.over)?;
    let ring = el().key(format!("ring-{}", answered.at.to_bits())).absolute(0.0, 0.0).size(side, side).radius(side / 2.0);
    Some(ring.border(1.0, accent()).a11y_hidden().transition(Transition::none()).sequence(Sequence::new(RING)))
}

/// `words` about the song `uri`: another's rise into place from `rise` points below as the last
/// one's lift away. The old ones are gone before the new can be read.
pub(crate) fn names(uri: &str, rise: f32, words: El) -> El {
    let from = |y: f32| Transition::offset(0.0, y).combined(Transition::opacity());
    words
        .key(format!("song-{uri}"))
        .transition(Transition::asymmetric(from(rise), from(-rise)))
        .transition_motion(Curve::tween(0.32, Easing::cubic(0.7, 0.0, 0.2, 1.0)), Curve::tween(0.1, Easing::EASE_IN))
}

/// `part` of one of the window's pages, as it gives way to what the next one has in its place. It is gone
/// before the words of that are up: faded through each other they are two pages of text to be read at once.
pub(crate) fn turns(app: &Tint, part: El) -> El {
    fades(app, part, (WAITS, Curve::tween(ARRIVES, Easing::EASE_OUT)), Curve::tween(0.12, Easing::EASE_IN))
}

/// The bar's glass, which lies over a page that comes and goes with it, and hides the songs there only
/// while it is whole. In step with them it let them be read through the bar's own words, so it is there
/// before they are and goes last.
pub(crate) fn turns_first(app: &Tint, glass: El) -> El {
    fades(app, glass, (0.03, Curve::tween(0.1, Easing::EASE_OUT)), Curve::tween(0.16, Easing::cubic(0.9, 0.0, 1.0, 0.5)))
}

/// What is on that glass. The buttons that go from there to Now Playing and back (`moves`) cross the
/// song's name on their way: it is gone by then, and comes back when they are past it.
pub(crate) fn turns_last(app: &Tint, words: El) -> El {
    fades(app, words, (0.16, Curve::tween(0.17, Easing::EASE_OUT)), Curve::tween(0.1, Easing::LINEAR))
}

/// `part` comes after so many seconds and in so many, and leaves at once.
fn fades(app: &Tint, part: El, (waits, arrives): (f32, Curve), leaves: Curve) -> El {
    if app.still.get() { part } else { part.transition(Transition::opacity()).transition_motion(arrives, leaves).enter_delay(waits) }
}

/// `control` of the player, which the bar and Now Playing both have: as the one opens into the other it
/// goes from its place there to its place here, as the cover does, and is never seen twice.
pub(crate) fn moves(app: &Tint, key: &str, control: El) -> El {
    crate::library::flying(app, control, format!("player-{key}"))
}

/// How long the page that comes waits for the one that goes, and how long it takes to be there, in seconds.
const WAITS: f32 = 0.07;
const ARRIVES: f32 = 0.26;

/// `picture` of `glyph`, on a button that shows another at other times: the one that goes shrinks
/// away and the one that comes grows in its place.
pub(crate) fn replaces(glyph: &Icon, picture: El) -> El {
    let turn = Transition::scale(0.5).allow_small_scale().combined(Transition::opacity());
    el().key(glyph.name).transition(turn).transition_motion(snappy(), Curve::tween(0.1, Easing::EASE_IN)).child(picture)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{self, Backend, Intent, State};
    use crate::navigation::Surface;
    use crate::transport::{Command, Playback, Repeat, Transport};
    use rune::{Env, Runtime};

    /// Does what the buttons ask of it.
    struct Deck;

    impl Backend for Deck {
        fn send(&mut self, state: &mut State, intent: Intent) {
            let transport = &mut state.player.transport;
            match intent {
                Intent::Transport(Command::CycleRepeat) if transport.repeat == Repeat::Off => transport.repeat = Repeat::Context,
                Intent::Transport(Command::CycleRepeat) => transport.repeat = Repeat::Off,
                Intent::Transport(Command::Shuffle) => transport.shuffle = transport.shuffle.map(|on| !on),
                _ => {}
            }
        }
    }

    const FRAME: f64 = 1.0 / 60.0;

    fn open() -> Runtime<Tint> {
        let window = app::window("test", || Tint::new(Deck), &[]);
        let mut runtime = window.headless_runtime(app::SIZE, Env { system_dark: true, scale: 1.0 });
        runtime.frame(0.0);
        runtime.update(|app, _| {
            app.player.transport = Transport { playback: Playback::Paused, shuffle: Some(false), repeat: Repeat::Off };
        });
        // What is still arriving takes no press.
        film(&mut runtime, "repeat", 40);
        runtime
    }

    fn press(runtime: &mut Runtime<Tint>, key: &str) {
        let ([x, y, w, h], _) = runtime.presented(key).unwrap_or_else(|| panic!("missing {key}"));
        runtime.pointer_down(x + w / 2.0, y + h / 2.0);
        runtime.pointer_up(x + w / 2.0, y + h / 2.0);
        runtime.frame(FRAME);
    }

    /// How far the picture on the button `key` is from its rest in each of the next `pictures`,
    /// as one figure: 1 there, more or less where it swells or turns.
    fn film(runtime: &mut Runtime<Tint>, key: &str, pictures: usize) -> Vec<f32> {
        let part = match (key, runtime.state.answered.as_ref().filter(|answered| answered.key == key)) {
            ("repeat", Some(answered)) => format!("repeat/REPEAT/answer-{}", answered.at.to_bits()),
            (_, Some(answered)) => format!("{key}/answer-{}", answered.at.to_bits()),
            ("repeat", None) => "repeat/REPEAT".to_owned(),
            (_, None) => key.to_owned(),
        };
        (0..pictures)
            .map(|_| {
                runtime.frame(FRAME);
                let pose = runtime.presented_pose(&part).unwrap_or_else(|| panic!("missing {part}"));
                pose.scale + pose.rotation().abs()
            })
            .collect()
    }

    fn at_rest(poses: &[f32]) -> bool {
        poses.iter().all(|pose| (pose - 1.0).abs() < 0.001)
    }

    #[test]
    fn a_picture_answers_the_press_its_button_took_and_nothing_else() {
        let mut window = open();
        press(&mut window, "repeat");
        let poses = film(&mut window, "repeat", 45);
        assert!(poses.iter().any(|pose| *pose > 1.15), "it swells: {poses:?}");
        assert!(at_rest(&poses[32..]), "and settles: {poses:?}");

        // The same button on another page is put there with nothing to answer.
        window.update(|app, _| app.nav.show(Surface::NowPlaying));
        let poses = film(&mut window, "repeat", 45);
        assert!(at_rest(&poses), "{poses:?}");

        // Repeat was turned on a phone.
        window.update(|app, _| app.player.transport.repeat = Repeat::Context);
        let poses = film(&mut window, "repeat", 45);
        assert!(at_rest(&poses), "{poses:?}");
    }

    #[test]
    fn with_motion_off_a_press_moves_nothing() {
        let mut window = open();
        window.update(|app, _| app.settings.reduce_motion = true);
        for key in ["repeat", "shuffle"] {
            press(&mut window, key);
            let poses = film(&mut window, key, 45);
            assert!(at_rest(&poses), "{key}: {poses:?}");
        }
    }

    #[test]
    fn shuffle_sends_out_a_ring_as_it_is_turned_on_and_none_as_it_is_turned_off() {
        let mut window = open();
        for on in [true, false] {
            press(&mut window, "shuffle");
            let at = window.state.answered.as_ref().map(|answered| answered.at.to_bits()).expect("it answers");
            let ring = format!("shuffle/ring-{at}");
            assert_eq!(window.presented(&ring).is_some_and(|(_, shown)| shown > 0.3), on);
            film(&mut window, "shuffle", 40);
            assert!(window.presented(&ring).is_none_or(|(_, shown)| shown == 0.0), "it is gone in the end");
        }
    }
}
