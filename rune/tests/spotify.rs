//! The real player crate behind the interface, with only the engine made up:
//! no Soloist, login, network or sound. What the bar shows is what the player
//! holds, and what a click asks is what the engine is told.
#![cfg(feature = "spotify")]

use rune::{App, AppSpec, Cx, El, Env, Runtime};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::mpsc::{Sender, channel};
use std::time::{Duration, Instant};
use tint_player::{CoreEvent, DEFAULT_VOLUME, Engine, PlayRequest, RepeatMode, TrackInfo};
use tint_ui::app::{self, Intent, Tint};
use tint_ui::player::{Disconnect, Notice};
use tint_ui::spotify::Spotify;
use tint_ui::transport::{Command, Playback, Repeat};

const FRAME: f64 = 1.0 / 60.0;

/// Writes down what it is told and does nothing.
#[derive(Clone, Default)]
struct Deck(Rc<RefCell<Vec<String>>>);

impl Deck {
    fn told(&self) -> Vec<String> {
        std::mem::take(&mut self.0.borrow_mut())
    }

    fn note(&self, command: impl Into<String>) {
        self.0.borrow_mut().push(command.into());
    }
}

impl Engine for Deck {
    fn start(&self, _api_key: &str, _volume: u16) {
        self.note("start");
    }
    fn log_out(&self) {}
    fn load(&self, request: &PlayRequest) -> bool {
        let start = request.start_uri.as_deref().unwrap_or("-");
        let at = request.position_ms.unwrap_or(0);
        let playing = u8::from(request.start_playing);
        self.note(format!(
            "load {} {start} {:?} {at} {playing}",
            request.context_uri.as_deref().unwrap_or("-"),
            request.start_index
        ));
        true
    }
    fn play(&self) {
        self.note("play");
    }
    fn pause(&self) {
        self.note("pause");
    }
    fn next(&self) {
        self.note("next");
    }
    fn previous(&self) {
        self.note("previous");
    }
    fn seek(&self, position_ms: u32) {
        self.note(format!("seek {position_ms}"));
    }
    fn set_shuffle(&self, _on: bool) {}
    fn set_repeat(&self, mode: RepeatMode) {
        let name = match mode {
            RepeatMode::Off => "off",
            RepeatMode::Context => "context",
            RepeatMode::Track => "one",
        };
        self.note(format!("repeat {name}"));
    }
    fn set_volume(&self, volume: u16) -> u16 {
        self.note(format!("volume {volume}"));
        volume
    }
    fn transfer_playback(&self) {
        self.note("transfer");
    }
    fn add_to_queue(&self, uri: &str) -> bool {
        self.note(format!("queue {uri}"));
        true
    }
}

thread_local! {
    /// What `init`, a plain function, hands the window: this test's engine and event channel.
    static WIRING: Cell<Option<(Deck, std::sync::mpsc::Receiver<CoreEvent>, Instant)>> = const { Cell::new(None) };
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

fn init() -> Tint {
    let (deck, events, origin) = WIRING.take().expect("wired by open()");
    let mut player = tint_player::Player::new(deck, DEFAULT_VOLUME, origin);
    // A key was saved by an earlier launch, so a dropped session is tried again.
    player.restore_session(Some("a saved key"));
    // The test's clock: the app clock's seconds after one fixed instant.
    Tint::new(Spotify::new(player, events, move |seconds| origin + Duration::from_secs_f64(seconds)))
}

struct Bench {
    runtime: Runtime<Tint>,
    deck: Deck,
    events: Sender<CoreEvent>,
    origin: Instant,
}

fn open() -> Bench {
    let (deck, origin) = (Deck::default(), Instant::now());
    let (events, arriving) = channel();
    WIRING.set(Some((deck.clone(), arriving, origin)));
    let spec = AppSpec { poll: Some(app::poll), on_key: Some(app::on_key), ..AppSpec::new("test", app::SIZE, init, view) };
    let mut runtime = App::new(spec).on_key_capture(app::on_key_capture).headless_runtime(app::SIZE, Env { system_dark: true, scale: 1.0 });
    runtime.frame(0.0);
    assert_eq!(deck.told(), ["start"]);
    Bench { runtime, deck, events, origin }
}

impl Bench {
    fn hear(&mut self, events: impl IntoIterator<Item = CoreEvent>) {
        for event in events {
            self.events.send(event).unwrap();
        }
        self.runtime.frame(FRAME);
    }

    fn run(&mut self, seconds: f64) {
        for _ in 0..(seconds / FRAME).round() as usize {
            self.runtime.frame(FRAME);
        }
    }

    fn tap(&mut self, key: &str) {
        let ([x, y, w, h], _) = self.runtime.presented(key).unwrap_or_else(|| panic!("missing {key}"));
        self.runtime.pointer_down(x + w / 2.0, y + h / 2.0);
        self.runtime.pointer_up(x + w / 2.0, y + h / 2.0);
        self.runtime.frame(FRAME);
    }

    /// The engine says where the song is, `off` milliseconds from where the bar would have it by then.
    fn places(&mut self, off: f64) {
        let at = self.runtime.state.now + FRAME;
        self.hear([CoreEvent::Position { position_ms: self.shown().position_ms(at) + off }]);
    }

    /// How far the bar is from where the player crate has the song.
    fn off(&mut self) -> f64 {
        let held = self.held();
        (self.shown().position_ms(self.runtime.state.now) - held).abs()
    }

    fn shown(&self) -> &tint_ui::player::Player {
        &self.runtime.state.player
    }

    /// Where the player crate itself says the song is, at the window's time.
    fn held(&mut self) -> f64 {
        let at = self.origin + Duration::from_secs_f64(self.runtime.state.now);
        self.runtime.state.backend::<Spotify<Deck>>().expect("the player").player().position_ms(at)
    }
}

fn song(name: &str) -> TrackInfo {
    TrackInfo {
        uri: format!("spotify:track:{name}"),
        name: name.to_owned(),
        artists: Vec::new(),
        album: Some("An album".into()),
        duration_ms: 200_000.0,
        explicit: false,
        cover_url: Some(format!("https://covers.invalid/{name}")),
    }
}

fn connected() -> CoreEvent {
    CoreEvent::Connected { username: "listener".into() }
}

#[test]
fn the_bar_shows_what_the_player_holds() {
    let mut bench = open();
    assert!(bench.runtime.find("tool-queue").is_none());
    assert!(bench.runtime.find("tool-devices").is_none());
    assert_eq!(bench.shown().transport.playback, Playback::Unavailable);
    assert_eq!(bench.shown().notice, None, "before the first connection there is nothing to recover");

    bench.hear([connected(), CoreEvent::Track(song("a")), CoreEvent::Playing { position_ms: 1_000.0 }]);
    let first = bench.shown().generation;
    assert_eq!(bench.shown().transport.playback, Playback::Playing);
    assert_eq!(bench.shown().track.as_ref().map(|track| track.uri.as_str()), Some("spotify:track:a"));
    assert!(first > 0);

    // Two seconds on, the snapshot's clock and the player's agree without another word from the engine.
    bench.run(2.0);
    let (shown, held) = (bench.shown().position_ms(bench.runtime.state.now), bench.held());
    assert!((shown - held).abs() < 1.0 && (shown - 3_000.0).abs() < 60.0, "shown {shown}, held {held}");

    bench.tap("play");
    assert_eq!(bench.deck.told(), ["pause"]);
    bench.hear([CoreEvent::Paused { position_ms: 3_000.0 }]);
    assert_eq!(bench.shown().transport.playback, Playback::Paused);
    assert!(!bench.shown().clock.running);
    assert_eq!(bench.shown().position_ms(bench.runtime.state.now), 3_000.0);

    // Next, then the same song once more: each start is a new generation.
    bench.tap("next");
    assert_eq!(bench.deck.told(), ["next"]);
    bench.hear([CoreEvent::Track(song("b")), CoreEvent::Playing { position_ms: 0.0 }]);
    let second = bench.shown().generation;
    assert!(second > first);
    assert_eq!(bench.shown().track.as_ref().map(|track| track.name.as_str()), Some("b"));
    bench.hear([CoreEvent::Track(song("b")), CoreEvent::Playing { position_ms: 0.0 }]);
    let third = bench.shown().generation;
    assert!(third > second, "the same song again is another start");

    // A seek aimed at the song before is dropped; one for this song reaches the engine.
    let now = bench.runtime.state.now;
    bench.runtime.state.send_at(now, Intent::Seek { generation: second, position_ms: 90_000.0 });
    assert!(bench.deck.told().is_empty());
    bench.runtime.state.send_at(now, Intent::Seek { generation: third, position_ms: 90_000.0 });
    assert_eq!(bench.deck.told(), ["seek 90000"]);
}

#[test]
fn volume_goes_out_in_the_engine_units_and_comes_back() {
    let mut bench = open();
    bench.hear([connected()]);
    let now = bench.runtime.state.now;
    bench.runtime.state.send_at(now, Intent::Volume(0.25));
    let told = bench.deck.told();
    let [command] = &told[..] else { panic!("told {told:?}") };
    let sent: f64 = command.strip_prefix("volume ").expect("a volume").parse().unwrap();
    assert!((sent / 65_535.0 - 0.25).abs() < 0.01, "sent {sent}");
    assert!((bench.shown().volume - 0.25).abs() < 0.01);
    // The listener turns it down in the Spotify app.
    bench.hear([CoreEvent::Volume { volume: 6_554 }]);
    assert!((bench.shown().volume - 0.1).abs() < 0.01, "volume {}", bench.shown().volume);
}

#[test]
fn a_row_starts_its_own_place_in_its_list() {
    let mut bench = open();
    bench.hear([connected()]);
    let picked = tint_ui::spotify::track(&song("c"));
    let play = tint_ui::model::Play::InContext { context: "spotify:playlist:p".into(), track: picked, index: Some(4) };
    let now = bench.runtime.state.now;
    bench.runtime.state.send_at(now, Intent::Play(play));
    assert_eq!(bench.deck.told(), ["load spotify:playlist:p spotify:track:c Some(4) 0 1"]);
    // The picked song shows at once; the engine naming it confirms the pick and is not a second start.
    let picked = bench.shown().generation;
    assert_eq!(bench.shown().track.as_ref().map(|track| track.uri.as_str()), Some("spotify:track:c"));
    bench.hear([CoreEvent::Track(song("c")), CoreEvent::Playing { position_ms: 0.0 }]);
    assert_eq!(bench.shown().generation, picked);
    assert_eq!(bench.shown().transport.playback, Playback::Playing);
}

#[test]
fn a_lost_connection_is_said_and_the_buttons_go_quiet() {
    let mut bench = open();
    bench.hear([connected(), CoreEvent::Track(song("a")), CoreEvent::Paused { position_ms: 0.0 }]);
    bench.hear([CoreEvent::Disconnected]);
    assert_eq!(bench.shown().transport.playback, Playback::Unavailable);
    assert!(
        matches!(bench.shown().notice, Some(Notice::Disconnected { reason: Disconnect::Lost, .. })),
        "{:?}",
        bench.shown().notice
    );
    bench.deck.told();
    bench.tap("play");
    bench.tap("next");
    assert!(bench.deck.told().is_empty());
    assert!(bench.runtime.find("reconnect").is_some());
}

#[test]
fn a_click_shows_nothing_the_engine_has_not_said() {
    let mut bench = open();
    bench.hear([connected(), CoreEvent::Track(song("a")), CoreEvent::Paused { position_ms: 5_000.0 }]);
    // Soloist has a song but isn't the device that is playing: the first Play asks for the sound, as on the Mac.
    bench.tap("play");
    assert_eq!(bench.deck.told(), ["transfer"]);
    assert_eq!(bench.shown().transport.playback, Playback::Paused);
    bench.hear([CoreEvent::Playing { position_ms: 5_000.0 }, CoreEvent::Paused { position_ms: 5_000.0 }]);
    bench.tap("play");
    assert_eq!(bench.deck.told(), ["play"]);
    // Asked, not answered: the bar still says paused and the playhead stands.
    assert_eq!(bench.shown().transport.playback, Playback::Paused);
    assert!(!bench.shown().clock.running);
    bench.hear([CoreEvent::Playing { position_ms: 5_000.0 }]);
    assert_eq!(bench.shown().transport.playback, Playback::Playing);
    assert!(bench.shown().clock.running);
    let now = bench.runtime.state.now;
    bench.runtime.state.send_at(now, Intent::Transport(Command::Resume));
    assert_eq!(bench.deck.told(), ["play"], "Play on Tint must never pause the song");
}

#[test]
fn a_picked_song_loads_before_it_plays() {
    let mut bench = open();
    bench.hear([connected(), CoreEvent::Track(song("a")), CoreEvent::Playing { position_ms: 0.0 }]);
    let picked = tint_ui::spotify::track(&song("c"));
    let now = bench.runtime.state.now;
    bench.runtime.state.send_at(now, Intent::Play(tint_ui::model::Play::Track(picked)));
    bench.runtime.frame(FRAME);
    bench.deck.told();
    assert_eq!(bench.shown().transport.playback, Playback::Loading);
    // A loading song can't be scrubbed: there is nowhere to seek yet.
    let ([x, y, w, h], _) = bench.runtime.presented("progress").expect("the track");
    bench.runtime.pointer_down(x + w / 2.0, y + h / 2.0);
    bench.runtime.pointer_up(x + w / 2.0, y + h / 2.0);
    bench.runtime.frame(FRAME);
    assert!(bench.deck.told().is_empty());
    bench.hear([CoreEvent::Track(song("c")), CoreEvent::Playing { position_ms: 0.0 }]);
    assert_eq!(bench.shown().transport.playback, Playback::Playing);
}

#[test]
fn a_dropped_session_is_tried_again_with_nobody_at_the_window() {
    let mut bench = open();
    bench.hear([connected(), CoreEvent::Track(song("a")), CoreEvent::Paused { position_ms: 0.0 }]);
    bench.hear([CoreEvent::Disconnected]);
    bench.deck.told();
    // Nothing arrives and nothing is clicked. The player's own deadline, passed on
    // as one wake, is all that brings the next poll.
    assert!(bench.runtime.wake_deadline().is_some(), "the retry was not asked for");
    bench.run(2.5);
    assert_eq!(bench.deck.told(), ["start"]);
}

fn start(name: &str, position_ms: f64) -> [CoreEvent; 3] {
    [connected(), CoreEvent::Track(song(name)), CoreEvent::Playing { position_ms }]
}

#[test]
fn a_paused_result_finishes_loading_without_starting_the_clock() {
    let mut bench = open();
    bench.hear(start("a", 500.0));
    bench.tap("next");
    bench.runtime.pointer_move(0.0, 0.0);
    bench.hear([CoreEvent::Loading { position_ms: 0.0 }]);
    assert_eq!(bench.shown().transport.playback, Playback::Loading);
    assert!(!bench.shown().clock.running);
    bench.hear([CoreEvent::Track(song("b")), CoreEvent::Paused { position_ms: 400.0 }]);
    assert_eq!(bench.shown().transport.playback, Playback::Paused);
    assert_eq!(bench.shown().position_ms(bench.runtime.state.now), 400.0);
    assert_eq!(bench.runtime.wake_deadline(), None);
    assert_eq!(bench.deck.told(), ["next"]);
}

/// Next does not start the next song by itself. A following `Track` of the same
/// URI is the next queue row (a duplicate), so the earlier "nothing before this"
/// boundary must not restart it.
#[test]
fn a_late_track_after_next_drops_the_old_songs_boundary() {
    let mut bench = open();
    bench.hear(start("a", 800.0));
    bench.hear([CoreEvent::Navigation { uri: "spotify:track:a".into(), has_previous: false }]);
    let started = bench.shown().generation;
    bench.tap("previous");
    assert_eq!(bench.deck.told(), ["seek 0"], "the first copy restarts");

    bench.hear([CoreEvent::Playing { position_ms: 800.0 }]);
    bench.tap("next");
    assert_eq!(bench.deck.told(), ["next"]);
    assert_eq!(bench.shown().generation, started, "Next alone is not a new song");
    assert_eq!(bench.shown().track.as_ref().map(|track| track.name.as_str()), Some("a"));
    assert_eq!(bench.shown().transport.playback, Playback::Playing);

    bench.hear([CoreEvent::Track(song("a")), CoreEvent::Playing { position_ms: 800.0 }]);
    assert!(bench.shown().generation > started, "the engine naming the song again is another start");
    assert_eq!(bench.shown().track.as_ref().map(|track| track.name.as_str()), Some("a"));
    bench.tap("previous");
    assert_eq!(bench.deck.told(), ["previous"], "the old copy's boundary must not restart this one");
    assert_eq!(bench.shown().transport.playback, Playback::Playing);
}

#[test]
fn repeat_one_follows_the_engine_and_the_button() {
    let mut bench = open();
    bench.hear(start("a", 0.0));
    bench.tap("repeat");
    assert_eq!(bench.deck.told(), ["repeat context"]);
    assert_eq!(bench.shown().transport.repeat, Repeat::Context);
    bench.tap("repeat");
    assert_eq!(bench.deck.told(), ["repeat one"]);
    assert_eq!(bench.shown().transport.repeat, Repeat::Track);
    // Another device turns it off.
    bench.hear([CoreEvent::RepeatMode { mode: RepeatMode::Off }]);
    assert_eq!(bench.shown().transport.repeat, Repeat::Off);
}

/// Past three seconds Previous restarts; before that, and once a song is known
/// to precede this one, it goes back. The bar waits for the engine either way.
#[test]
fn previous_restarts_after_three_seconds_and_goes_back_before() {
    let mut bench = open();
    bench.hear(start("a", 5_000.0));
    bench.tap("previous");
    assert_eq!(bench.deck.told(), ["seek 0"]);
    assert_eq!(bench.shown().transport.playback, Playback::Playing);
    assert_eq!(bench.shown().track.as_ref().map(|track| track.name.as_str()), Some("a"));
    assert!(bench.shown().position_ms(bench.runtime.state.now) < 50.0);

    bench.hear([
        CoreEvent::Playing { position_ms: 800.0 },
        CoreEvent::Navigation { uri: "spotify:track:a".into(), has_previous: true },
    ]);
    bench.tap("previous");
    assert_eq!(bench.deck.told(), ["previous"]);
    assert_eq!(bench.shown().transport.playback, Playback::Playing, "going back is not a restart");
    assert_eq!(bench.shown().track.as_ref().map(|track| track.name.as_str()), Some("a"));
    bench.hear([CoreEvent::Loading { position_ms: 0.0 }, CoreEvent::Track(song("b")), CoreEvent::Playing { position_ms: 250.0 }]);
    assert_eq!(bench.shown().transport.playback, Playback::Playing);
    assert_eq!(bench.shown().track.as_ref().map(|track| track.name.as_str()), Some("b"));
    assert!((bench.shown().position_ms(bench.runtime.state.now) - 250.0).abs() < 50.0);
}

#[test]
fn a_refused_login_stops_and_a_failed_one_is_tried_again() {
    let mut bench = open();
    bench.hear(start("a", 0.0));
    bench.hear([CoreEvent::Disconnected]);
    assert!(bench.runtime.wake_deadline().is_some(), "a drop is tried again");
    bench.hear([CoreEvent::LoginFailed { message: "refused by Spotify".into(), refused: true }]);
    assert_eq!(
        bench.shown().notice,
        Some(Notice::Disconnected { reason: Disconnect::Rejected { message: "refused by Spotify".into() } })
    );
    assert_eq!(bench.shown().transport.playback, Playback::Unavailable);
    assert_eq!(bench.runtime.wake_deadline(), None, "no retry or playhead wake remains");
    bench.deck.told();
    bench.run(2.5);
    assert!(bench.deck.told().is_empty(), "a refused key is not started again");

    let mut bench = open();
    bench.hear(start("a", 0.0));
    bench.hear([CoreEvent::Disconnected, CoreEvent::LoginFailed { message: "still offline".into(), refused: false }]);
    assert!(
        matches!(bench.shown().notice, Some(Notice::Disconnected { reason: Disconnect::Lost, .. })),
        "{:?}",
        bench.shown().notice
    );
    assert!(bench.runtime.wake_deadline().is_some());
    bench.deck.told();
    // The drop had already scheduled a try at 2 s. This failure is the next step
    // of that back-off, 4 s, not a new 2 s wait.
    bench.run(3.9);
    assert!(bench.deck.told().is_empty(), "the first retry should have been replaced");
    bench.run(0.2);
    assert_eq!(bench.deck.told(), ["start"]);
}

/// Next that the engine answers by stopping this song is the end of the queue.
/// Another device taking the sound over is a stop too, and must not reload it.
#[test]
fn the_queue_ending_and_another_device_taking_over_both_stop() {
    let mut bench = open();
    bench.hear(start("a", 12_000.0));
    bench.tap("next");
    assert_eq!(bench.deck.told(), ["next"]);
    assert_eq!(bench.shown().transport.playback, Playback::Playing, "Next waits for the engine");
    bench.hear([CoreEvent::Stopped { uri: Some("spotify:track:a".into()) }]);
    assert_eq!(bench.shown().transport.playback, Playback::Paused);
    assert!(!bench.shown().clock.running);
    assert_eq!(bench.shown().track.as_ref().map(|track| track.name.as_str()), Some("a"));
    assert!(bench.deck.told().is_empty(), "the end of the queue is not a reload");

    let mut bench = open();
    bench.hear(start("a", 800.0));
    bench.tap("previous");
    assert_eq!(bench.deck.told(), ["previous"]);
    bench.hear([CoreEvent::DeviceInactive, CoreEvent::Stopped { uri: Some("spotify:track:a".into()) }]);
    assert_eq!(bench.shown().transport.playback, Playback::Paused);
    assert!(bench.deck.told().is_empty(), "a device that lost the sound must not restart it");
    assert_eq!(bench.shown().track.as_ref().map(|track| track.name.as_str()), Some("a"));
}

#[test]
fn a_session_that_drops_while_a_song_loads_starts_it_again() {
    let mut bench = open();
    bench.hear([connected()]);
    let picked = tint_ui::spotify::track(&song("c"));
    let now = bench.runtime.state.now;
    bench.runtime.state.send_at(now, Intent::Play(tint_ui::model::Play::Track(picked)));
    bench.runtime.frame(FRAME);
    bench.deck.told();
    assert_eq!(bench.shown().transport.playback, Playback::Loading);
    assert_eq!(bench.shown().track.as_ref().map(|track| track.uri.as_str()), Some("spotify:track:c"));

    bench.hear([CoreEvent::Disconnected]);
    assert_eq!(bench.shown().transport.playback, Playback::Unavailable);
    assert!(matches!(bench.shown().notice, Some(Notice::Disconnected { reason: Disconnect::Lost, .. })));
    assert_eq!(bench.shown().track.as_ref().map(|track| track.uri.as_str()), Some("spotify:track:c"), "the song stays up");
    assert!(bench.runtime.wake_deadline().is_some());

    bench.hear([connected()]);
    let told = bench.deck.told();
    assert_eq!(told, ["load - spotify:track:c None 0 1"], "it comes back playing, {told:?}");
    assert_eq!(bench.shown().transport.playback, Playback::Loading);
}

#[test]
fn an_expired_soloist_is_not_a_refused_login_and_is_not_tried_again() {
    let mut bench = open();
    bench.hear([CoreEvent::SoloistExpired]);
    assert_eq!((&bench.shown().notice, bench.runtime.wake_deadline()), (&None, None), "the host has it renewed");

    let mut bench = open();
    bench.hear(start("a", 0.0));
    bench.hear([CoreEvent::Disconnected]);
    assert!(bench.runtime.wake_deadline().is_some());
    bench.hear([CoreEvent::SoloistExpired]);
    assert_eq!(bench.shown().notice, Some(Notice::Disconnected { reason: Disconnect::Lost }));
    assert_eq!(bench.shown().transport.playback, Playback::Unavailable);
    assert_eq!(bench.runtime.wake_deadline(), None);
    bench.deck.told();
    bench.run(2.5);
    assert!(bench.deck.told().is_empty(), "the same build will not start later either");
}

/// Soloist says where the song is about once a second, and a playing song is to cost no view build.
#[test]
fn a_position_that_agrees_with_the_bar_builds_no_view() {
    let mut bench = open();
    bench.hear(start("a", 1_000.0));
    let began = bench.runtime.state.now;
    bench.run(1.0);
    let before = builds();
    for off in [0.0, 60.0, -60.0, 25.0, -40.0, 60.0, 60.0, -60.0, 10.0, -5.0] {
        let truth = 1_000.0 + (bench.runtime.state.now + FRAME - began) * 1_000.0;
        bench.hear([CoreEvent::Position { position_ms: truth + off }]);
        assert!(bench.off() < 61.0, "{} ms off after a word {off} ms off", bench.off());
        bench.run(1.0);
    }
    assert_eq!(builds() - before, 0, "views built for ten positions that agree");
    assert!(bench.shown().clock.running && bench.runtime.wake_deadline().is_some(), "the bar goes on by itself");
}

/// The next song of a list that Spotify wouldn't start is queued just before this one ends. When that is moves with every
/// word of where the song is, and nothing of it is to be seen.
#[test]
fn going_on_in_a_list_that_spotify_would_not_start_builds_no_view() {
    let mut bench = open();
    bench.hear([connected()]);
    let songs = ["a", "b"].map(|name| song(name).uri).to_vec();
    let play = tint_ui::model::Play::Among { page: "spotify:playlist:p".into(), songs, at: 0, track: tint_ui::spotify::track(&song("a")) };
    let now = bench.runtime.state.now;
    bench.runtime.state.send_at(now, Intent::Play(play));
    let begins = [CoreEvent::Alone { uri: song("a").uri }, CoreEvent::Track(song("a")), CoreEvent::Playing { position_ms: 175_000.0 }];
    bench.hear(begins);
    bench.run(0.5);
    let (before, _) = (builds(), bench.deck.told());
    for off in [30.0, -30.0, 30.0, -30.0, 30.0, -30.0] {
        bench.places(off);
        bench.run(1.0);
    }
    assert_eq!((bench.deck.told(), builds() - before), (vec![format!("queue {}", song("b").uri)], 0));
}

/// Each is near the one before it. What counts is how far the bar is, so that small steps never add up.
#[test]
fn positions_that_drift_away_bit_by_bit_are_followed() {
    let mut bench = open();
    bench.hear(start("a", 1_000.0));
    let began = bench.runtime.state.now;
    let before = builds();
    for step in 1..=20 {
        bench.run(1.0);
        let truth = 1_000.0 + (bench.runtime.state.now + FRAME - began) * 1_000.0 + 60.0 * f64::from(step);
        bench.hear([CoreEvent::Position { position_ms: truth }]);
        assert!((bench.held() - truth).abs() < 1.0, "the player takes in every word");
        assert!(bench.off() <= 100.0, "{} ms off at step {step}", bench.off());
    }
    assert!(builds() > before, "a second and more was made up for without a picture of it");
}

#[test]
fn what_is_more_than_a_position_that_agrees_shows_at_once_and_exactly() {
    let playing = || {
        let mut bench = open();
        bench.hear(start("a", 20_000.0));
        bench.run(1.0);
        bench
    };
    // Moved from a phone, on or back.
    for off in [5_000.0, -5_000.0] {
        let mut bench = playing();
        let before = builds();
        bench.places(off);
        assert!(bench.off() < 1.0 && builds() > before, "{} ms off", bench.off());
    }

    // A pause says where it is to the millisecond, and so does a position while the song stands.
    let mut bench = playing();
    let place = bench.shown().position_ms(bench.runtime.state.now + FRAME) + 60.0;
    bench.hear([CoreEvent::Paused { position_ms: place }]);
    assert_eq!(bench.shown().position_ms(bench.runtime.state.now), place);
    bench.hear([CoreEvent::Position { position_ms: place + 60.0 }]);
    assert_eq!(bench.shown().position_ms(bench.runtime.state.now), place + 60.0);

    // Whatever comes with it brings it along.
    let mut bench = playing();
    let place = bench.shown().position_ms(bench.runtime.state.now + FRAME) + 60.0;
    bench.hear([CoreEvent::Position { position_ms: place }, CoreEvent::Volume { volume: 6_554 }]);
    assert!((bench.shown().volume - 0.1).abs() < 0.01, "volume {}", bench.shown().volume);
    assert!(bench.off() < 1.0, "{} ms off", bench.off());
}
