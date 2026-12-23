//! The player bar against a backend that only writes down what it is asked:
//! what a click sends, and that a playing song costs the app nothing.

use rune::{App, AppSpec, Cx, El, Env, Key, KeyEvent, Mods, Runtime};
use std::cell::Cell;
use tint_ui::app::{self, Backend, Intent, State, Tint};
use tint_ui::model::{Kept, Lyrics, Track};
use tint_ui::player::{Clock, Disconnect, Notice};
use tint_ui::settings::Size;
use tint_ui::transport::{Command, Playback};

const FRAME: f64 = 1.0 / 60.0;

#[derive(Default)]
struct Recorder {
    log: Vec<Intent>,
    /// Something arrived from outside, to report at the next poll as a real backend does.
    changed: bool,
}

impl Backend for Recorder {
    fn send(&mut self, state: &mut State, intent: Intent) {
        match &intent {
            Intent::Volume(level) => state.player.volume = *level,
            Intent::Seek { generation, position_ms } if *generation == state.player.generation => {
                state.player.clock = Clock { position_ms: *position_ms, at: state.now, ..state.player.clock };
            }
            _ => {}
        }
        self.log.push(intent);
    }

    fn poll(&mut self, _state: &mut State) -> bool {
        std::mem::take(&mut self.changed)
    }
}

/// Changes the state the way a backend does: between frames, saying so at the next poll.
fn arrive(runtime: &mut Runtime<Tint>, change: impl FnOnce(&mut State)) {
    change(&mut runtime.state);
    runtime.state.backend::<Recorder>().expect("the recorder").changed = true;
    runtime.frame(FRAME);
}

/// Frames until nothing moves any more.
fn settle(runtime: &mut Runtime<Tint>) {
    for _ in 0..600 {
        if !runtime.frame(FRAME) {
            return;
        }
    }
    panic!("the window never came to rest");
}

thread_local! {
    /// View builds on this test's thread.
    static BUILDS: Cell<usize> = const { Cell::new(0) };
}

fn view(app: &Tint, cx: &mut Cx<Tint>) -> El {
    BUILDS.with(|builds| builds.set(builds.get() + 1));
    app::view(app, cx)
}

fn builds() -> usize {
    BUILDS.with(Cell::get)
}

/// A song of 3:20, playing from its start.
fn playing() -> Tint {
    let mut app = Tint::new(Recorder::default());
    // The distances measured below are Compact's.
    app.settings.size = Size::Compact;
    let player = &mut app.player;
    player.track = Some(Track {
        uri: "spotify:track:a".into(),
        name: "A song".into(),
        artists: Vec::new(),
        album: None,
        duration_ms: 200_000.0,
        explicit: false,
        art: None,
        playable: true,
    });
    player.generation = 1;
    player.transport.playback = Playback::Playing;
    player.clock = Clock { position_ms: 0.0, at: 0.0, running: true };
    app.saved.set("spotify:track:a", Kept::Nowhere);
    app
}

fn paused() -> Tint {
    let mut app = playing();
    app.player.transport.playback = Playback::Paused;
    app.player.clock = Clock { position_ms: 50_000.0, at: 0.0, running: false };
    app
}

fn runtime(init: fn() -> Tint) -> Runtime<Tint> {
    let spec = AppSpec { poll: Some(app::poll), on_key: Some(app::on_key), ..AppSpec::new("test", app::SIZE, init, view) };
    let mut runtime = App::new(spec).on_visibility(app::on_visibility).on_key_capture(app::on_key_capture).headless_runtime(app::SIZE, Env { system_dark: true, scale: 1.0 });
    runtime.frame(0.0);
    runtime.frame(FRAME);
    runtime
}

fn rect(runtime: &Runtime<Tint>, key: &str) -> [f32; 4] {
    runtime.presented(key).unwrap_or_else(|| panic!("missing {key}")).0
}

fn tap(runtime: &mut Runtime<Tint>, key: &str) {
    let [x, y, w, h] = rect(runtime, key);
    runtime.pointer_down(x + w / 2.0, y + h / 2.0);
    runtime.pointer_up(x + w / 2.0, y + h / 2.0);
    runtime.frame(FRAME);
}

fn log(runtime: &mut Runtime<Tint>) -> Vec<Intent> {
    std::mem::take(&mut runtime.state.backend::<Recorder>().expect("the recorder").log)
}

/// How long the played part of the bar's playhead is drawn. The shape it is in goes all the way.
fn played(runtime: &Runtime<Tint>) -> f32 {
    let [left, top, width, height] = rect(runtime, "progress-fill");
    let part = |[x, y, w, h]: &[f32; 4]| (x - left).abs() < 0.6 && (y - top).abs() < 0.6 && (h - height).abs() < 0.6 && *w < width - 1.0;
    runtime.instances().iter().map(|instance| instance.rect).find(part).map_or(0.0, |[_, _, long, _]| long)
}

/// Everything sent except the page announcements every window makes.
fn commands(runtime: &mut Runtime<Tint>) -> Vec<Intent> {
    log(runtime).into_iter().filter(|intent| !matches!(intent, Intent::Show { .. })).collect()
}

#[test]
fn plain_lyrics_scroll_without_seeking_and_a_new_song_starts_at_the_top() {
    let mut runtime = runtime(paused);
    tap(&mut runtime, "bar-lyrics");
    arrive(&mut runtime, |state| state.player.lyrics = Lyrics::Plain(vec!["One more line".into(); 80]));
    settle(&mut runtime);
    let [left, top, width, height] = rect(&runtime, "plain-lyrics-1");
    let first = rect(&runtime, "plain-words");
    assert!(first[3] > height);
    runtime.wheel(left + width / 2.0, top + height / 2.0, -180.0);
    runtime.frame(FRAME);
    assert!(rect(&runtime, "plain-words")[1] < first[1]);
    assert!(commands(&mut runtime).is_empty());
    arrive(&mut runtime, |state| state.player.generation += 1);
    settle(&mut runtime);
    assert_eq!(rect(&runtime, "plain-words")[1], first[1]);
}

#[test]
fn a_playing_song_moves_the_bar_without_building_the_view() {
    let mut runtime = runtime(playing);
    let before = builds();
    let narrow = played(&runtime);
    for _ in 0..240 {
        runtime.frame(FRAME);
    }
    // Four seconds of a playing song: the fill grew and the times moved on, and
    // the view was not built once.
    assert_eq!(builds(), before);
    let track = rect(&runtime, "progress")[2];
    let fill = played(&runtime);
    assert!(fill > narrow, "the fill stood still at {fill}");
    let expected = track * 4.0 / 200.0;
    assert!((fill - expected).abs() < track * 0.002, "fill {fill}, expected {expected}");
    assert_eq!(runtime.state.progress_times(), ("0:04".to_owned(), "\u{2212}3:16".to_owned()));
    assert!(runtime.wake_deadline().is_some(), "a playing song asks for its next second");
    assert!(commands(&mut runtime).is_empty());
}

#[test]
fn a_paused_song_and_a_hidden_window_ask_for_nothing() {
    let mut runtime = runtime(paused);
    assert!(!runtime.frame(FRAME), "a paused window is at rest");
    assert_eq!(runtime.wake_deadline(), None);
    assert_eq!(runtime.state.progress_times(), ("0:50".to_owned(), "\u{2212}2:30".to_owned()));

    let mut runtime = self::runtime(playing);
    let now = runtime.state.now;
    runtime.state.set_visible(false, now);
    for _ in 0..90 {
        runtime.frame(FRAME);
    }
    assert_eq!(runtime.wake_deadline(), None, "nothing is asked for while nobody can see it");
    // Back on screen the bar is where the song is, not where it was left.
    let now = runtime.state.now;
    runtime.state.set_visible(true, now);
    for _ in 0..3 {
        runtime.frame(FRAME);
    }
    let (track, fill) = (rect(&runtime, "progress")[2], played(&runtime));
    let expected = track * (runtime.state.now as f32) / 200.0;
    assert!((fill - expected).abs() < track * 0.002, "fill {fill}, expected {expected}");
}

#[test]
fn a_scrub_seeks_once_when_it_is_let_go() {
    let mut runtime = runtime(paused);
    let [x, y, w, h] = rect(&runtime, "progress");
    let before = builds();
    runtime.pointer_down(x + w * 0.25, y + h / 2.0);
    runtime.frame(FRAME);
    let pressed = builds();
    for step in 1..=10 {
        runtime.pointer_move(x + w * (0.25 + 0.05 * step as f32), y + h / 2.0);
        runtime.frame(FRAME);
    }
    // The hand moved the playhead and the time; nothing was sent and no view was built for it.
    assert_eq!(builds(), pressed, "dragging built the view");
    assert!(pressed <= before + 1);
    assert_eq!(runtime.state.progress_times().0, "2:30");
    assert!(commands(&mut runtime).is_empty());
    runtime.pointer_up(x + w * 0.75, y + h / 2.0);
    runtime.frame(FRAME);
    let sent = commands(&mut runtime);
    let [Intent::Seek { generation: 1, position_ms }] = sent[..] else { panic!("sent {sent:?}") };
    assert!((position_ms - 150_000.0).abs() < 1_500.0, "seek to {position_ms}");
}

#[test]
fn the_time_under_the_pointer_follows_it_without_a_view_build() {
    let mut runtime = runtime(paused);
    let [x, y, w, h] = rect(&runtime, "progress");
    let before = builds();
    runtime.pointer_move(x + w * 0.25, y + h / 2.0);
    runtime.frame(FRAME);
    assert_eq!(builds(), before, "hovering the track built the view");
    let ([left, top, _, height], opacity) = runtime.presented("scrub-readout").expect("the bubble");
    assert!(opacity > 0.5, "the bubble stayed hidden ({opacity})");
    // Clear of the grabbed thumb, by as much as this size of the interface makes of it.
    let clearance = runtime.state.scale().px(13.0);
    assert!((y + h / 2.0 - top - height - clearance).abs() < 1.0, "{} from the track, not {clearance}", y + h / 2.0 - top - height);
    assert_eq!(runtime.state.scrub_readout(), "0:50");
    runtime.pointer_move(x + w * 0.5, y + h / 2.0);
    runtime.frame(FRAME);
    assert_eq!(builds(), before);
    let ([moved, _, _, _], _) = runtime.presented("scrub-readout").expect("the bubble");
    assert!(moved > left, "the bubble stayed at {moved}");
    assert_eq!(runtime.state.scrub_readout(), "1:40");
    runtime.pointer_move(0.0, 0.0);
    runtime.frame(FRAME);
    assert_eq!(builds(), before);
    let (_, gone) = runtime.presented("scrub-readout").expect("the bubble");
    assert!(gone < 0.05, "leaving the track left the bubble up ({gone})");
}

#[test]
fn a_scrub_let_go_on_another_song_is_dropped() {
    let mut runtime = runtime(paused);
    let [x, y, w, h] = rect(&runtime, "progress");
    runtime.pointer_down(x + w * 0.5, y + h / 2.0);
    runtime.frame(FRAME);
    arrive(&mut runtime, |state| {
        state.player.generation += 1;
        state.player.track.as_mut().unwrap().duration_ms = 80_000.0;
    });
    assert!(runtime.presented("scrub-readout").unwrap().1 < 0.05, "the old song's preview is still up");
    runtime.pointer_up(x + w * 0.5, y + h / 2.0);
    runtime.frame(FRAME);
    assert!(commands(&mut runtime).is_empty());
}

#[test]
fn a_scrub_released_outside_or_cancelled_hides_the_readout() {
    for cancelled in [false, true] {
        let mut runtime = runtime(paused);
        let [left, top, width, height] = rect(&runtime, "progress");
        let middle = left + width * 0.5;
        runtime.pointer_move(middle, top + height / 2.0);
        runtime.frame(FRAME);
        runtime.pointer_down(middle, top + height / 2.0);
        runtime.frame(FRAME);
        runtime.pointer_move(left + width + 15.0, top - 20.0);
        runtime.frame(FRAME);
        assert!(runtime.presented("scrub-readout").unwrap().1 > 0.5);
        assert_eq!(runtime.state.scrub_readout(), "3:20");
        if cancelled {
            runtime.cancel_pointer();
        } else {
            runtime.pointer_up(left + width + 15.0, top - 20.0);
        }
        runtime.frame(FRAME);
        assert!(runtime.presented("scrub-readout").unwrap().1 < 0.05);
        assert_eq!(commands(&mut runtime).len(), usize::from(!cancelled));
    }
}

#[test]
fn an_unknown_duration_has_no_preview_or_seek() {
    for length in [0.0, f64::INFINITY, f64::NAN, -1.0, f64::MAX] {
        let mut runtime = runtime(playing);
        arrive(&mut runtime, |state| state.player.track.as_mut().unwrap().duration_ms = length);
        assert_eq!(runtime.state.player.duration_ms(), 0.0);
        let [left, top, width, height] = rect(&runtime, "progress");
        runtime.pointer_move(left + width / 2.0, top + height / 2.0);
        runtime.frame(FRAME);
        assert!(runtime.presented("scrub-readout").unwrap().1 < 0.05);
        tap(&mut runtime, "progress");
        assert!(commands(&mut runtime).is_empty());
    }
}

#[test]
fn the_volume_follows_the_hand_and_mute_remembers() {
    let mut runtime = runtime(paused);
    let [x, y, w, h] = rect(&runtime, "volume");
    runtime.pointer_down(x + w * 0.5, y + h / 2.0);
    runtime.pointer_move(x + w * 0.25, y + h / 2.0);
    runtime.pointer_up(x + w * 0.25, y + h / 2.0);
    runtime.frame(FRAME);
    let sent = commands(&mut runtime);
    assert!(!sent.is_empty() && sent.iter().all(|intent| matches!(intent, Intent::Volume(_))), "sent {sent:?}");
    let level = runtime.state.player.volume;
    assert!((level - 0.25).abs() < 0.06, "volume {level}");
    tap(&mut runtime, "mute");
    assert_eq!(commands(&mut runtime), [Intent::Volume(0.0)]);
    tap(&mut runtime, "mute");
    assert_eq!(commands(&mut runtime), [Intent::Volume(level)]);
}

#[test]
fn buttons_and_keys_send_the_same_commands() {
    let mut runtime = runtime(paused);
    for (key, command) in [
        ("play", Command::TogglePlayPause),
        ("next", Command::Next),
        ("previous", Command::Previous),
        ("shuffle", Command::Shuffle),
        ("repeat", Command::CycleRepeat),
    ] {
        tap(&mut runtime, key);
        assert_eq!(commands(&mut runtime), [Intent::Transport(command)], "{key}");
    }
    runtime.key(KeyEvent { key: Key::Text(" ".into()), mods: Mods::default() });
    runtime.frame(FRAME);
    // The click on Repeat left the keyboard where it was, so Space still means play or pause.
    assert_eq!(commands(&mut runtime), [Intent::Transport(Command::TogglePlayPause)]);
    tap(&mut runtime, "like");
    assert_eq!(commands(&mut runtime), [Intent::SetLiked { uri: "spotify:track:a".into(), liked: true }]);
}

#[test]
fn nothing_is_sent_while_playback_is_unavailable() {
    let mut runtime = runtime(paused);
    arrive(&mut runtime, |state| {
        state.player.transport.playback = Playback::Unavailable;
        state.saved.clear();
    });
    for key in ["play", "next", "previous", "like"] {
        tap(&mut runtime, key);
    }
    let [x, y, w, h] = rect(&runtime, "progress");
    runtime.pointer_down(x + w * 0.5, y + h / 2.0);
    runtime.pointer_up(x + w * 0.5, y + h / 2.0);
    runtime.frame(FRAME);
    assert!(commands(&mut runtime).is_empty());
}

#[test]
fn a_notice_offers_its_way_out() {
    let mut runtime = runtime(paused);
    assert!(runtime.find("notice").is_none());
    arrive(&mut runtime, |state| {
        state.player.notice = Some(Notice::Disconnected { reason: Disconnect::Lost, signing_in: true });
    });
    tap(&mut runtime, "reconnect");
    // A sign-in already under way is not started twice.
    tap(&mut runtime, "sign-in");
    assert_eq!(commands(&mut runtime), [Intent::Reconnect]);
    arrive(&mut runtime, |state| state.player.notice = Some(Notice::Error("This song can't be played.".into())));
    tap(&mut runtime, "skip-error");
    assert_eq!(commands(&mut runtime), [Intent::Transport(Command::Next), Intent::DismissNotice]);
    tap(&mut runtime, "dismiss-error");
    assert_eq!(commands(&mut runtime), [Intent::DismissNotice]);
}
