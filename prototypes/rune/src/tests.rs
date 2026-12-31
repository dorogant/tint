//! The shared pages, clicked through over the made-up session.

use super::*;
use crate::fixture::Fixture;
use rune::{App, AppSpec, Cx, El, Env, Key, KeyEvent, Mods, PopupEntry, Runtime};
use std::cell::Cell;
use tint_ui::app::{Intent, MIN_SIZE, SIZE, State};
use tint_ui::model::{Loadable, Play};
use tint_ui::navigation::Service;
use tint_ui::stats::Period;
use tint_ui::transport::Playback;

// One file per part of the interface, so each can grow without the others.
mod advert;
mod aloud;
mod alike;
mod astray;
mod backdrop;
mod bar;
mod controls;
mod editing;
mod equalizer;
mod evening;
mod gleam;
mod hands;
mod keys;
mod library;
mod names;
mod opening;
mod pace;
mod releases;
mod search;
mod settings;
mod shed;
mod sidebar;
mod size;
mod stage;
mod stats;
mod toolbar;
mod updates;
mod welcome;
mod words;
mod site;

const FRAME: f64 = 1.0 / 60.0;

fn open(size: (f32, f32), scale: f32) -> Runtime<Tint> {
    let mut runtime = window().headless_runtime(size, Env { system_dark: true, scale });
    runtime.frame(0.0);
    runtime
}

fn tap<S>(runtime: &mut Runtime<S>, key: &str) {
    let ([x, y, w, h], _) = runtime.presented(key).unwrap_or_else(|| panic!("missing {key}"));
    runtime.pointer_down(x + w / 2.0, y + h / 2.0);
    runtime.pointer_up(x + w / 2.0, y + h / 2.0);
    runtime.frame(FRAME);
}

fn press(runtime: &mut Runtime<Tint>, key: Key, mods: Mods) {
    runtime.key(KeyEvent { key, mods });
    runtime.frame(FRAME);
}

/// The same with nothing held.
fn key(runtime: &mut Runtime<Tint>, key: Key) {
    press(runtime, key, Mods::default());
}

fn run(runtime: &mut Runtime<Tint>, seconds: f64) {
    for _ in 0..(seconds / FRAME).round() as usize {
        runtime.frame(FRAME);
    }
}

/// What the next poll brings, as another thread's answer would.
fn arrives(runtime: &mut Runtime<Tint>, news: impl FnOnce(&mut State) + 'static) {
    runtime.state.backend::<Fixture>().expect("the fixture").arrives = Some(Box::new(news));
    runtime.frame(FRAME);
}

/// A right click in the middle of the element keyed `key`.
fn right(runtime: &mut Runtime<Tint>, key: &str) {
    let [x, y, w, h] = rect(runtime, key);
    runtime.secondary_down(x + w / 2.0, y + h / 2.0);
    runtime.secondary_up(x + w / 2.0, y + h / 2.0);
    runtime.frame(FRAME);
}

/// What the open menu offers, by id. Nothing where none is open.
fn offered(runtime: &Runtime<Tint>) -> Vec<String> {
    let entries = runtime.state.browse.song_menu().or_else(|| runtime.popup_menu()).map_or(&[][..], |menu| menu.entries());
    entries.iter().filter_map(|entry| if let PopupEntry::Item(item) = entry { Some(item.id().to_owned()) } else { None }).collect()
}

/// Picks from the open menu.
fn pick(runtime: &mut Runtime<Tint>, id: &str) {
    if runtime.state.browse.song_menu().is_some() {
        tap(runtime, &format!("song-action-{id}"));
        return;
    }
    runtime.resolve_popup(Some(id)).unwrap_or_else(|_| panic!("{id} can't be picked from {:?}", offered(runtime)));
    runtime.frame(FRAME);
}

/// Presses what opens another surface and lets its page arrive: a page takes no
/// press while the last one is still leaving.
fn turn(runtime: &mut Runtime<Tint>, key: &str) {
    tap(runtime, key);
    for _ in 0..30 {
        runtime.frame(FRAME);
    }
}

/// Presses the key of the page of words. From Now Playing, which has them beside the player, only that
/// and the menu lead there.
fn to_words(runtime: &mut Runtime<Tint>) {
    runtime.key(KeyEvent { key: Key::Command('4'), mods: Mods::CMD });
    runtime.frame(FRAME);
}

/// Where the element keyed `key` is drawn now: left, top, width, height.
fn rect<S>(runtime: &Runtime<S>, key: &str) -> [f32; 4] {
    runtime.presented(key).unwrap_or_else(|| panic!("missing {key}")).0
}

/// The middle of the element keyed `key`, across.
fn centre<S>(runtime: &Runtime<S>, key: &str) -> f32 {
    let [x, _, w, _] = rect(runtime, key);
    x + w / 2.0
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.5
}

/// Frames until nothing moves any more.
fn settle<S>(runtime: &mut Runtime<S>) {
    for _ in 0..600 {
        if !runtime.frame(FRAME) {
            return;
        }
    }
    panic!("the window never came to rest");
}

thread_local! {
    /// View builds on this test's thread, of a window that counts them.
    static BUILDS: Cell<usize> = const { Cell::new(0) };
}

fn builds() -> usize {
    BUILDS.with(Cell::get)
}

fn built() {
    BUILDS.with(|builds| builds.set(builds.get() + 1));
}

/// The study's window, counting its view builds.
fn counting(size: (f32, f32)) -> Runtime<Tint> {
    fn view(app: &Tint, cx: &mut Cx<Tint>) -> El {
        built();
        app::view(app, cx)
    }
    let spec = AppSpec { poll: Some(app::poll), on_key: Some(app::on_key), ..AppSpec::new("test", size, crate::fixture::app, view) };
    let mut runtime = App::new(spec).on_key_capture(app::on_key_capture).headless_runtime(size, Env { system_dark: true, scale: 1.0 });
    // In debug builds Rune builds the view again after some live-only events, to
    // check that it would not differ. That check is not the app's cost.
    runtime.check_live_only(false);
    runtime.frame(0.0);
    runtime.frame(FRAME);
    runtime
}

fn log(runtime: &mut Runtime<Tint>) -> Vec<Intent> {
    std::mem::take(&mut runtime.state.backend::<Fixture>().expect("the fixture").log)
}

fn playing(runtime: &Runtime<Tint>) -> &str {
    runtime.state.player.track.as_ref().map_or("", |track| track.uri.as_str())
}

#[test]
fn a_song_a_surface_and_the_way_back() {
    for size in [MIN_SIZE, SIZE] {
        let mut runtime = open(size, 2.0);
        turn(&mut runtime, "tile-0");
        assert_eq!(runtime.state.nav.current(), &Route::Playlist("0".into()));
        assert_eq!(runtime.state.nav.section(), &Route::Home);
        tap(&mut runtime, "row-1-number");
        assert_eq!(playing(&runtime), "spotify:track:1");
        assert_eq!(runtime.state.player.transport.playback, Playback::Playing);
        assert_eq!(runtime.state.player.generation, 2);
        // The row of the song that is on pauses it; it does not start it again.
        tap(&mut runtime, "row-1-number");
        assert_eq!(runtime.state.player.transport.playback, Playback::Paused);
        assert_eq!(runtime.state.player.generation, 2);
        let generation = runtime.state.player.generation;
        runtime.state.send_at(0.0, Intent::Seek { generation, position_ms: 64_000.0 });
        turn(&mut runtime, "open-player");
        assert_eq!(runtime.state.nav.surface(), Surface::NowPlaying);
        tap(&mut runtime, "toggle-lyrics");
        assert!(!runtime.state.settings.split_lyrics);
        to_words(&mut runtime);
        settle(&mut runtime);
        tap(&mut runtime, "line-7");
        assert_eq!(runtime.state.player.clock.position_ms, 69_500.0);
        turn(&mut runtime, "back");
        assert_eq!(runtime.state.nav.surface(), Surface::NowPlaying);
        tap(&mut runtime, "play");
        assert_eq!(runtime.state.player.transport.playback, Playback::Playing);
        turn(&mut runtime, "back");
        assert_eq!(runtime.state.nav.surface(), Surface::Library);
        assert_eq!(runtime.state.nav.current(), &Route::Playlist("0".into()));
        tap(&mut runtime, "home-link");
        assert_eq!(runtime.state.nav.current(), &Route::Home);
        tap(&mut runtime, "back");
        assert_eq!(runtime.state.nav.current(), &Route::Playlist("0".into()));
        tap(&mut runtime, "back");
        assert!(!runtime.state.nav.can_go_back());
    }
}

#[test]
fn stats_period_survives_back_and_surface_changes() {
    for (size, scale) in [(MIN_SIZE, 1.0), (SIZE, 2.0)] {
        let mut runtime = open(size, scale);
        let stats = |runtime: &Runtime<Tint>| {
            let period = runtime.state.settings.stats_period;
            (period, runtime.state.stats.own.as_ref().unwrap().numbers(period).plays)
        };
        turn(&mut runtime, "stats-link");
        assert_eq!(runtime.state.nav.current(), &Route::Stats);
        assert_eq!(stats(&runtime).1, 14);
        for (period, plays) in [(Period::Today, 3), (Period::Week, 14), (Period::Month, 15), (Period::All, 16)] {
            tap(&mut runtime, &format!("period-{}", period.key()));
            assert_eq!(stats(&runtime), (period, plays));
        }
        tap(&mut runtime, "bar-lyrics");
        tap(&mut runtime, "back");
        assert_eq!(runtime.state.nav.current(), &Route::Stats);
        tap(&mut runtime, "back");
        assert_eq!(runtime.state.nav.current(), &Route::Home);
        tap(&mut runtime, "stats-link");
        assert_eq!(stats(&runtime).0, Period::All);
    }
}

#[test]
fn a_page_is_announced_once_and_loads() {
    let mut runtime = open(SIZE, 1.0);
    assert_eq!(log(&mut runtime), [Intent::Show { service: Service::Spotify, route: Route::Home }]);
    let uri = "spotify:playlist:2";
    assert!(matches!(runtime.state.library.collection(uri), Loadable::Idle));
    tap(&mut runtime, "playlist-2");
    runtime.frame(FRAME);
    let opened = Intent::Show { service: Service::Spotify, route: Route::Playlist("2".into()) };
    assert_eq!(log(&mut runtime), [Intent::Expect(Route::Playlist("2".into())), opened]);
    assert!(runtime.state.library.collection(uri).ready().is_some());
    assert!(runtime.find("collection").is_some());
    // A page the service doesn't have says so and stays usable.
    runtime.state.nav.select(Route::Playlist("99".into()));
    runtime.frame(FRAME);
    assert!(runtime.find("page-failed").is_some());
    // YouTube Music's side offers its site until that has been opened.
    tap(&mut runtime, "service-youtube");
    assert!(runtime.find("youtube-card").is_some());
}

#[test]
fn the_second_copy_of_a_song_starts_where_it_is() {
    let mut runtime = open(SIZE, 1.0);
    // "On Repeat" holds its first song again as its fifth.
    turn(&mut runtime, "playlist-3");
    log(&mut runtime);
    assert!(runtime.find("row-300").is_some());
    tap(&mut runtime, "row-304-number");
    let sent = log(&mut runtime);
    let [Intent::Play(Play::InContext { context, track, index: Some(4) })] = &sent[..] else { panic!("sent {sent:?}") };
    assert_eq!((context.as_str(), track.uri.as_str()), ("spotify:playlist:3", "spotify:track:3"));
    assert_eq!(playing(&runtime), "spotify:track:3");
    // It is what plays now, so the large button pauses it and doesn't start it over.
    tap(&mut runtime, "collection-play");
    assert_eq!(log(&mut runtime), [Intent::Transport(Command::TogglePlayPause)]);
    assert_eq!(playing(&runtime), "spotify:track:3");
    tap(&mut runtime, "collection-shuffle");
    assert_eq!(runtime.state.player.transport.shuffle, Some(true));
}

#[test]
fn a_song_that_ends_gives_way_to_the_next() {
    let mut runtime = open(SIZE, 1.0);
    tap(&mut runtime, "play");
    assert_eq!(runtime.state.player.transport.playback, Playback::Playing);
    let (generation, now) = (runtime.state.player.generation, runtime.state.now);
    let end = runtime.state.player.duration_ms();
    runtime.state.send_at(now, Intent::Seek { generation, position_ms: end - 50.0 });
    for _ in 0..12 {
        runtime.frame(FRAME);
    }
    assert_eq!(playing(&runtime), "spotify:track:1");
    assert_eq!(runtime.state.player.generation, generation + 1);
    assert_eq!(runtime.state.progress_times().0, "0:00");
}

/// In the bar and on Now Playing: the last song's names lift away, and are hardly there any more
/// when the next one's come up from below. Two names over each other are read as neither.
#[test]
fn another_songs_names_rise_into_place_as_the_last_ones_lift_away() {
    for page in [None, Some("open-player")] {
        let mut runtime = open(SIZE, 1.0);
        for _ in 0..30 {
            runtime.frame(FRAME);
        }
        if let Some(page) = page {
            turn(&mut runtime, page);
        }
        let last = format!("song-{}", playing(&runtime));
        let place = rect(&runtime, &last)[1];
        tap(&mut runtime, "next");
        let next = format!("song-{}", playing(&runtime));
        assert_ne!(last, next);
        for _ in 0..24 {
            let (leaving, coming) = (runtime.presented(&last), runtime.presented(&next).expect("the next song's names"));
            if let Some((leaving, shown)) = leaving {
                assert!(leaving[1] <= place && place <= coming.0[1], "{page:?}: one goes up and the other comes from below");
                assert!(shown.min(coming.1) < 0.3, "{page:?}: both can be read, {shown} and {}", coming.1);
            }
            runtime.frame(FRAME);
        }
        assert!(runtime.presented(&last).is_none());
        let (coming, shown) = runtime.presented(&next).expect("the next song's names");
        assert!(close(coming[1], place) && shown > 0.99, "{page:?}: {coming:?} {shown}");
    }
}

#[test]
fn the_lyrics_follow_a_playing_song() {
    let mut runtime = open(SIZE, 1.0);
    turn(&mut runtime, "bar-lyrics");
    let top = |runtime: &Runtime<Tint>, line: usize| runtime.presented(&format!("line-{line}")).expect("the line").0[1];
    // Paused at 1:04, on the seventh line. Nothing moves and nothing is asked for.
    let (sung, next) = (top(&runtime, 6), top(&runtime, 7));
    for _ in 0..30 {
        runtime.frame(FRAME);
    }
    assert_eq!(runtime.wake_deadline(), None);
    assert_eq!(top(&runtime, 6), sung);
    // The eighth line starts at 1:09.5, five and a half seconds into playing.
    tap(&mut runtime, "play");
    for _ in 0..300 {
        runtime.frame(FRAME);
    }
    assert_eq!(top(&runtime, 6), sung, "the line moved before the next began");
    for _ in 0..60 {
        runtime.frame(FRAME);
    }
    assert_eq!(top(&runtime, 7), sung, "the next line took the sung line's place");
    assert!(next > sung);
}
