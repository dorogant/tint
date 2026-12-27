//! Search against a made-up Spotify on this computer.

use super::*;
use crate::search::{FRESH, KEPT};
use rune::{Env, Ime, Key, KeyEvent, Mods, Runtime, TextEdit};
use tint_ui::app::{self, Backend, Tint};
use tint_ui::navigation::Surface;
use tint_ui::search::{Action, Past};

fn edit(host: &mut Host, text: &str) {
    host.state.search.field = TextEdit::new(text);
    host.send(Intent::Search(Action::Changed));
}

fn found(name: &str, more: bool) -> Option<Reply> {
    let tracks = page(&[track(name, "Duo", "Days")], 2, 0, more);
    Reply::json(format!(r#"{{"tracks":{tracks}}}"#))
}

#[test]
fn search_debounces_and_drops_late_first_and_later_pages_even_when_the_text_returns() {
    let first = Gate::default();
    let more = Gate::default();
    let held = (first.clone(), more.clone());
    let calls = AtomicUsize::new(0);
    let mut host = Host::start(move |request| {
        if !request.is("GET", "/v1/search") { return None; }
        match calls.fetch_add(1, Ordering::SeqCst) {
            0 => { held.0.wait(); found("Old", false) }
            1 => found("Middle", true),
            2 => { held.1.wait(); found("Late", false) }
            _ => found("Last", false),
        }
    });
    host.until("home", |host| host.state.library.home.ready().is_some() && host.settled());
    edit(&mut host, "  ");
    assert!(matches!(host.state.search.results, Loadable::Idle));
    edit(&mut host, "unfinished");
    host.state.now = 0.1;
    edit(&mut host, "  風 & sea  ");
    assert_eq!(host.session.wake_at(), Some(0.4));
    host.state.now = 0.399;
    host.session.poll(&mut host.state);
    assert_eq!(host.session.wake_at(), Some(0.4));
    host.state.now = 0.4;
    host.until("first search", |host| !host.to("GET", "/v1/search").is_empty());
    let requests = host.to("GET", "/v1/search");
    let request = &requests[0];
    assert_eq!(request.param("q"), Some("風 & sea"));
    assert_eq!(request.param("limit"), Some("10"));
    assert_eq!(request.param("type"), Some("track,artist,album,playlist"));
    for (index, expected) in ["Middle", "Last"].iter().enumerate() {
        // Long enough for nothing that was found before to be good any more.
        host.state.now += FRESH + 1.0;
        let revision = host.state.search.revision;
        edit(&mut host, "other");
        edit(&mut host, "  風 & sea  ");
        // The first time there is nothing to show meanwhile. After that what was found
        // last stays until there is an answer, and is replaced as a whole.
        match &host.state.search.results {
            Loadable::Loading => assert!(index == 0 && !host.state.search.looking),
            Loadable::Ready(last) => assert!(index == 1 && host.state.search.looking && last.songs[0].track.name == "Middle"),
            _ => panic!("nothing says that it is being looked for"),
        }
        assert_eq!(host.state.search.revision, revision);
        host.state.now += 0.3;
        host.until("fresh result", |host| !host.state.search.looking && host.state.search.results.ready().is_some());
        assert_eq!(host.state.search.revision, revision + 1);
        assert_eq!(host.state.search.results.ready().unwrap().songs[0].track.name, *expected);
        if index == 0 {
            host.send(Intent::Search(Action::More));
            host.send(Intent::Search(Action::More));
            host.until("show more", |host| host.to("GET", "/v1/search").len() == 3);
            assert_eq!(host.to("GET", "/v1/search")[2].offset(), 10, "after the ten places, not after the one song");
        }
    }
    let taken = host.session.taken();
    more.open();
    first.open();
    host.until("stale answers delivered", |host| host.session.taken() >= taken + 2 && host.session.rests());
    let results = host.state.search.results.ready().unwrap();
    assert_eq!(results.songs.len(), 1);
    assert_eq!(results.songs[0].track.name, "Last");
    assert!(!results.can_load_more && !results.loading_more);
    assert_eq!(host.to("GET", "/v1/search").len(), 4);
}

/// Return says that no more is typed, so nothing is waited for. And words that are gone back to,
/// a letter taken away again, find what they found a moment ago, without asking.
#[test]
fn whole_words_are_asked_for_at_once_and_words_gone_back_to_find_the_same_again() {
    let late = Gate::default();
    let held = late.clone();
    let mut host = Host::start(move |request| {
        if !request.is("GET", "/v1/search") { return None; }
        if request.offset() == 0 { return found(request.param("q").unwrap(), true); }
        held.wait();
        found("Late", false)
    });
    let asked = |host: &Host| host.to("GET", "/v1/search").len();
    let shown = |host: &Host| {
        let results = host.state.search.results.ready().filter(|_| !host.state.search.looking)?;
        Some(results.songs.iter().map(|entry| entry.track.name.clone()).collect::<Vec<_>>())
    };
    host.until("home", |host| host.state.library.home.ready().is_some() && host.settled());
    edit(&mut host, "wave");
    host.session.poll(&mut host.state);
    host.rest();
    assert_eq!(asked(&host), 0, "more may be typed");
    for _ in 0..2 {
        host.send(Intent::Search(Action::Whole));
    }
    host.until("the first words", |host| shown(host).is_some());
    host.send(Intent::Search(Action::Whole));
    host.rest();
    assert_eq!((shown(&host).unwrap(), asked(&host)), (vec!["wave".to_owned()], 1));
    edit(&mut host, "waves");
    host.send(Intent::Search(Action::Whole));
    host.until("the longer ones", |host| shown(host).is_some_and(|names| names == ["waves"]));

    // Back to the first, on to more of what they find, away and back before that comes.
    edit(&mut host, "wave ");
    assert_eq!((shown(&host).unwrap(), asked(&host)), (vec!["wave".to_owned()], 2));
    host.send(Intent::Search(Action::More));
    host.until("more of them", |host| asked(host) == 3);
    edit(&mut host, "waves");
    edit(&mut host, "wave");
    late.open();
    host.rest();
    let results = host.state.search.results.ready().unwrap();
    assert!(results.can_load_more && !results.loading_more);
    assert_eq!((shown(&host).unwrap(), asked(&host)), (vec!["wave".to_owned()], 3));
    host.send(Intent::Search(Action::More));
    host.until("more of them after all", |host| shown(host).is_some_and(|names| names == ["wave", "Late"]));

    // What was found first is forgotten first, and in time all of it is.
    for index in 0..KEPT - 1 {
        edit(&mut host, &format!("{index}"));
        host.send(Intent::Search(Action::Whole));
        host.until("another search", |host| shown(host).is_some_and(|names| names == [format!("{index}")]));
    }
    edit(&mut host, "waves");
    assert_eq!(shown(&host).unwrap(), ["waves"]);
    edit(&mut host, "wave");
    assert_eq!(shown(&host), None);
    host.state.now += FRESH + 1.0;
    edit(&mut host, "waves");
    assert_eq!(shown(&host), None);
}

#[test]
fn search_retries_without_losing_previous_rows_or_exposing_error_bodies() {
    let calls = AtomicUsize::new(0);
    let mut host = Host::start(move |request| {
        if !request.is("GET", "/v1/search") { return None; }
        match calls.fetch_add(1, Ordering::SeqCst) {
            0 | 2 => Reply::status(403),
            1 => found("First", true),
            _ => found("Next", false),
        }
    });
    edit(&mut host, "Days");
    host.state.now = 0.3;
    host.until("failed", |host| matches!(host.state.search.results, Loadable::Failed(_)));
    let Loadable::Failed(message) = &host.state.search.results else { unreachable!() };
    assert!(message.contains("refused") && !message.contains("made up"));
    host.send(Intent::Search(Action::Retry));
    host.state.now = 0.6;
    host.until("first", |host| host.state.search.results.ready().is_some());
    host.send(Intent::Search(Action::More));
    host.until("retry available", |host| host.state.search.results.ready().unwrap().error.is_some());
    host.send(Intent::Search(Action::More));
    host.until("more", |host| !host.state.search.results.ready().unwrap().loading_more);
    let results = host.state.search.results.ready().unwrap();
    assert_eq!(results.songs.iter().map(|entry| entry.track.name.as_str()).collect::<Vec<_>>(), ["First", "Next"]);
    assert!(results.error.is_none());
}

/// From Statistics an artist without an address is searched for by name, which may be the one that just failed.
#[test]
fn words_that_failed_are_searched_for_again_when_they_are_looked_up() {
    let calls = AtomicUsize::new(0);
    let mut host = Host::start(move |request| {
        if !request.is("GET", "/v1/search") { return None; }
        if calls.fetch_add(1, Ordering::SeqCst) == 0 { Reply::status(500) } else { found("First", false) }
    });
    edit(&mut host, "Days");
    host.send(Intent::Search(Action::Whole));
    host.until("failed", |host| matches!(host.state.search.results, Loadable::Failed(_)));
    host.send(Intent::Search(Action::Whole));
    host.until("found", |host| host.state.search.results.ready().is_some());
}

/// Rows of what was typed before are up while the next search runs. One that fails takes
/// their place: under the new words they would be a wrong answer.
#[test]
fn a_search_that_fails_after_another_shows_no_old_rows_and_an_emptied_field_shows_none_either() {
    let calls = AtomicUsize::new(0);
    let mut host = Host::start(move |request| {
        if !request.is("GET", "/v1/search") { return None; }
        if calls.fetch_add(1, Ordering::SeqCst) == 1 { Reply::status(403) } else { found("First", true) }
    });
    edit(&mut host, "Days");
    host.state.now = 0.3;
    host.until("first", |host| host.state.search.results.ready().is_some());
    edit(&mut host, "Days a");
    assert!(host.state.search.looking && host.state.search.results.ready().is_some());
    host.state.now = 0.6;
    host.until("failed", |host| matches!(host.state.search.results, Loadable::Failed(_)));
    assert!(!host.state.search.looking);
    host.send(Intent::Search(Action::Retry));
    assert!(matches!(host.state.search.results, Loadable::Loading));
    host.state.now = 0.9;
    host.until("again", |host| host.state.search.results.ready().is_some());
    edit(&mut host, "Days b");
    edit(&mut host, "");
    assert!(matches!(host.state.search.results, Loadable::Idle) && !host.state.search.looking);
    // And nobody is asked about what was typed on the way there.
    host.state.now = 1.5;
    host.session.poll(&mut host.state);
    host.rest();
    assert_eq!(host.to("GET", "/v1/search").len(), 3);
    assert!(matches!(host.state.search.results, Loadable::Idle));
}

impl Backend for Host {
    fn send(&mut self, state: &mut State, intent: Intent) {
        self.session.send(state, intent);
    }

    fn poll(&mut self, state: &mut State) -> bool {
        self.session.poll(state)
    }

    fn wake_at(&self) -> Option<f64> {
        self.session.wake_at()
    }
}

fn offline() -> Tint {
    let mut host = Host::start(|request| {
        if request.is("GET", "/v1/me/player/devices") {
            return devices(&[device("desk", true, false)]);
        }
        if !request.is("GET", "/v1/search") { return None; }
        if request.offset() > 0 { return found("One", false); }
        let tracks = page(&[track("One", "Duo", "Days"), track("Two", "Duo", "Days")], 3, 0, true);
        let artists = page(&[artist("Duo")], 1, 0, false);
        let albums = page(&[album_ref("Days", "Duo")], 1, 0, false);
        let playlists = page(&[playlist("Late", "Listener")], 1, 0, false);
        Reply::json(format!(r#"{{"tracks":{tracks},"artists":{artists},"albums":{albums},"playlists":{playlists}}}"#))
    });
    let state = std::mem::take(&mut host.state);
    let mut app = Tint::new(host);
    *app = state;
    app
}

fn tap(runtime: &mut Runtime<Tint>, key: &str) {
    let ([left, top, width, height], _) = runtime.presented(key).unwrap_or_else(|| panic!("missing {key}"));
    runtime.pointer_down(left + width / 2.0, top + height / 2.0);
    runtime.pointer_up(left + width / 2.0, top + height / 2.0);
    runtime.frame(0.016);
}

fn wait(runtime: &mut Runtime<Tint>, done: impl Fn(&Tint) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !done(&runtime.state) {
        assert!(Instant::now() < deadline, "timed out waiting for the offline account");
        let _ = runtime.state.backend::<Host>().unwrap().woken.recv_timeout(Duration::from_millis(10));
        runtime.frame(0.016);
    }
}

#[test]
fn search_field_ime_shortcuts_paging_playback_cards_and_back() {
    let mut runtime = app::window("Offline", offline, &[]).headless_runtime(app::SIZE, Env { system_dark: true, scale: 1.0 });
    runtime.frame(0.0);
    tap(&mut runtime, "bar-open");
    let find = || KeyEvent { key: Key::Command('f'), mods: Mods { cmd: true, ..Mods::default() } };
    runtime.key(find());
    runtime.frame(0.016);
    assert_eq!(runtime.state.nav.surface(), Surface::Library);
    assert!(runtime.state.search.field.focused);
    runtime.ime(Ime::Preedit("海".into(), None, Vec::new()));
    runtime.frame(0.32);
    assert!(matches!(runtime.state.search.results, Loadable::Idle));
    runtime.ime(Ime::Commit("海".into()));
    runtime.key(KeyEvent { key: Key::Text(" ".into()), mods: Mods::default() });
    runtime.frame(0.016);
    assert_eq!(runtime.state.search.field.text, "海 ");
    runtime.key(find());
    runtime.frame(0.016);
    assert_eq!(runtime.state.search.field.selected(), "海 ");
    runtime.key(KeyEvent { key: Key::Text("Days".into()), mods: Mods::default() });
    runtime.frame(0.31);
    // What was found for the first word stays in sight until there is an answer for this one.
    wait(&mut runtime, |app| !app.search.looking && app.search.results.ready().is_some());
    assert_eq!(runtime.state.search.field.text, "Days");
    let shelves = &runtime.state.search.results.ready().unwrap().shelves;
    assert_eq!(shelves[0].cards[0].title, "Duo");
    assert_eq!(shelves[1].cards[0].subtitle.as_deref(), Some("Duo"));
    assert_eq!(shelves[2].cards[0].subtitle.as_deref(), Some("Listener"));
    tap(&mut runtime, "search-more");
    wait(&mut runtime, |app| app.search.results.ready().unwrap().songs.len() == 3);
    tap(&mut runtime, "row-2-number");
    assert_eq!(runtime.state.player.track.as_ref().unwrap().name, "One");
    tap(&mut runtime, "shelf-0-play-0");
    let host = runtime.state.backend::<Host>().unwrap();
    until(&host.woken, "both play commands", || host.to("PUT", "/v1/me/player/play").len() == 2);
    let starts = host.to("PUT", "/v1/me/player/play");
    assert_eq!(starts[0].json(), serde_json::json!({"uris":songs_of(&["One", "Two", "One"]),"offset":{"position":2}}));
    assert_eq!(starts[1].json(), serde_json::json!({"context_uri":format!("spotify:artist:{}", id("Duo"))}));
    tap(&mut runtime, "shelf-0-card-0");
    assert_eq!(runtime.state.nav.current(), &Route::Artist(id("Duo")));
    assert!(!runtime.state.search.field.focused);
    tap(&mut runtime, "back");
    assert_eq!(runtime.state.nav.current(), &Route::Search);
    assert!(!runtime.state.search.field.focused);
    assert_eq!(runtime.state.search.results.ready().unwrap().songs.len(), 3);
    runtime.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    runtime.frame(0.016);
    assert_eq!(runtime.state.nav.current(), &Route::Home);
    assert!(runtime.state.search.field.text.is_empty());
}

/// What was searched for, by name.
fn before(state: &State) -> Vec<String> {
    let name = |past: &Past| match past {
        Past::Words(words) => format!("\"{words}\""),
        Past::Card(card) => card.title.clone(),
        Past::Song(track) => track.name.clone(),
    };
    state.search.history.past().iter().map(name).collect()
}

fn type_in(runtime: &mut Runtime<Tint>, text: &str) {
    runtime.key(KeyEvent { key: Key::Command('f'), mods: Mods { cmd: true, ..Mods::default() } });
    runtime.frame(0.016);
    runtime.key(KeyEvent { key: Key::Text(text.into()), mods: Mods::default() });
    runtime.frame(0.31);
    wait(runtime, |app| !app.search.looking && app.search.results.ready().is_some());
}

/// What was picked is kept by its name and cover, on this computer, and Spotify is told nothing of it.
#[test]
fn what_was_searched_for_is_kept_for_the_next_run_with_its_covers() {
    let folder = std::env::temp_dir().join(format!("tint-rune-searches-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let vault = Vault::at(folder.clone());
    // One an other build wrote, which this one can't read, takes nothing with it.
    vault.save_later("searches.json", &serde_json::json!([{ "words": "rain" }, { "podcast": 1 }]));
    vault.flush();
    let nobody = || -> Finder { Arc::new(|_, _, _| Err(Missing::Engine)) };
    let mut host = Host::open(|request| request.is("GET", "/v1/search").then(|| found("One", false)).flatten(), State::default(), nobody(), vault.clone());
    assert_eq!(before(&host.state), ["\"rain\""]);
    // Words that find something and are left.
    edit(&mut host, "days");
    host.state.now = 0.3;
    host.until("found", |host| host.state.search.results.ready().is_some());
    edit(&mut host, "");
    host.session.poll(&mut host.state);
    assert_eq!(before(&host.state), ["\"days\"", "\"rain\""]);
    drop(host);
    vault.flush();
    let host = Host::open(|_| None, State::default(), nobody(), vault.clone());
    assert_eq!(before(&host.state), ["\"days\"", "\"rain\""]);
    drop(host);
    crate::session::forget_searches(&vault);
    vault.flush();
    assert!(crate::session::searches(&vault).is_empty());
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_search_that_fails_can_be_made_again_later_and_one_that_finds_nothing_is_no_loss() {
    let calls = AtomicUsize::new(0);
    let mut host = Host::start(move |request| {
        if !request.is("GET", "/v1/search") { return None; }
        if calls.fetch_add(1, Ordering::SeqCst) == 0 { Reply::status(403) } else { Reply::json(format!(r#"{{"tracks":{}}}"#, page(&[], 0, 0, false))) }
    });
    edit(&mut host, "days");
    host.state.now = 0.3;
    host.until("refused", |host| matches!(host.state.search.results, Loadable::Failed(_)));
    edit(&mut host, "");
    edit(&mut host, "xyz");
    host.state.now = 0.6;
    host.until("nothing", |host| host.state.search.results.ready().is_some());
    edit(&mut host, "");
    assert_eq!(before(&host.state), ["\"days\""]);
}

/// A song that was found, a card that was opened and one that was only played: each is what was looked for.
#[test]
fn what_is_picked_from_the_results_is_what_was_searched_for() {
    let mut runtime = app::window("Offline", offline, &[]).headless_runtime(app::SIZE, Env { system_dark: true, scale: 1.0 });
    runtime.frame(0.0);
    type_in(&mut runtime, "da");
    tap(&mut runtime, "row-0-number");
    tap(&mut runtime, "shelf-1-play-0");
    assert_eq!(before(&runtime.state), ["Days", "One"]);
    tap(&mut runtime, "shelf-0-card-0");
    assert_eq!(runtime.state.nav.current(), &Route::Artist(id("Duo")));
    assert_eq!(before(&runtime.state), ["Duo", "Days", "One"]);
    let Past::Card(days) = &runtime.state.search.history.past()[1] else { panic!("an album") };
    assert_eq!((days.uri.as_str(), days.subtitle.as_deref()), (format!("spotify:album:{}", id("Days")).as_str(), Some("Duo")));
    // From there the song goes on with its album, where Spotify knows what comes next.
    tap(&mut runtime, "back");
    type_in(&mut runtime, "x");
    tap(&mut runtime, "search-clear");
    runtime.frame(0.3);
    runtime.frame(0.3);
    let song = runtime.state.search.history.past().iter().find_map(|past| if let Past::Song(track) = past { Some(track.clone()) } else { None }).expect("the song");
    // The one in the player would be paused or gone on with. By now that is a song of the playlist's.
    runtime.state.player.track = None;
    tap(&mut runtime, &format!("search-past:{}", song.uri));
    let host = runtime.state.backend::<Host>().unwrap();
    until(&host.woken, "the third start", || host.to("PUT", "/v1/me/player/play").len() == 3);
    assert_eq!(host.to("PUT", "/v1/me/player/play")[2].json(), serde_json::json!({ "context_uri": song.album.unwrap().uri.unwrap(), "offset": { "uri": song.uri } }));
}
