//! The Search page, over what the study finds in its own library.

use super::*;
use rune::{Key, KeyEvent, Mods};
use tint_ui::model::Loadable;
use tint_ui::navigation::{Route, Service};
use tint_ui::search::{History, Past};

fn write(runtime: &mut Runtime<Tint>, text: &str) {
    for letter in text.chars() {
        runtime.key(KeyEvent { key: Key::Text(letter.to_string()), mods: Mods::default() });
        runtime.frame(FRAME);
    }
}

fn run(runtime: &mut Runtime<Tint>, seconds: f64) {
    for _ in 0..(seconds / FRAME).ceil() as usize {
        runtime.frame(FRAME);
    }
}

fn searching() -> Runtime<Tint> {
    let mut runtime = open(SIZE, 1.0);
    turn(&mut runtime, "playlist-3");
    tap(&mut runtime, "search-focus");
    runtime.frame(FRAME);
    assert!(runtime.state.search.field.focused);
    runtime
}

fn names(runtime: &Runtime<Tint>) -> Vec<String> {
    runtime.state.search.results.ready().map(|results| results.songs.iter().map(|entry| entry.track.name.clone()).collect()).unwrap_or_default()
}

fn there(runtime: &Runtime<Tint>, key: &str) -> bool {
    runtime.presented(key).is_some()
}

#[test]
fn what_was_found_stays_in_sight_while_the_next_is_looked_for() {
    let mut runtime = searching();
    run(&mut runtime, 0.4);
    assert!(there(&runtime, "search-idle"));
    write(&mut runtime, "in");
    run(&mut runtime, 0.2);
    assert!(there(&runtime, "page-loading") && !there(&runtime, "search-idle"), "nothing says that it is being looked for");
    run(&mut runtime, 0.6);
    assert!(there(&runtime, "search-songs") && !there(&runtime, "page-loading"));
    let first = names(&runtime);
    assert_eq!(first, ["Radio Silence", "Everything in Waves", "After the Rain", "In Orbit", "Another Morning"]);
    // Another letter: the rows stay, dimmed, and can still be played.
    let seen = |runtime: &Runtime<Tint>| runtime.presented("search-songs").map_or(0.0, |(_, seen)| seen);
    write(&mut runtime, " ");
    assert!(seen(&runtime) > 0.9, "they went dark at a stroke");
    write(&mut runtime, "o");
    run(&mut runtime, 0.2);
    assert!(seen(&runtime) < 0.7, "nothing says that these are the last ones");
    assert_eq!(names(&runtime), first);
    assert!(runtime.state.search.looking && there(&runtime, "search-songs") && !there(&runtime, "page-loading"));
    run(&mut runtime, 0.8);
    assert_eq!(names(&runtime), ["In Orbit"]);
    assert!(!runtime.state.search.looking);
}

#[test]
fn a_search_that_finds_nothing_says_so_and_leaving_it_goes_back_to_the_page_it_was_over() {
    let mut runtime = searching();
    write(&mut runtime, "xy");
    run(&mut runtime, 1.0);
    assert!(there(&runtime, "search-nothing"));
    // Emptied by hand it waits for something else.
    for _ in 0..2 {
        runtime.key(KeyEvent { key: Key::Backspace, mods: Mods::default() });
        runtime.frame(FRAME);
    }
    run(&mut runtime, 0.4);
    assert!(there(&runtime, "search-idle") && matches!(runtime.state.search.results, Loadable::Idle));
    write(&mut runtime, "in");
    run(&mut runtime, 1.0);
    // The cross makes room for something else to be typed, and Escape is the way back.
    tap(&mut runtime, "search-clear");
    run(&mut runtime, 0.4);
    assert_eq!((runtime.state.nav.current(), before(&runtime)), (&Route::Search, vec!["\"in\"".to_owned()]));
    assert!(runtime.state.search.field.text.is_empty() && runtime.state.search.field.focused && there(&runtime, "search-recent"));
    write(&mut runtime, "in");
    run(&mut runtime, 1.0);
    key(&mut runtime, Key::Escape);
    run(&mut runtime, 0.4);
    assert_eq!(runtime.state.nav.current(), &Route::Playlist("3".into()));
    assert!(runtime.state.search.field.text.is_empty() && !runtime.state.search.field.focused);
}

#[test]
fn browsing_motion_keeps_show_more_in_place_until_the_next_songs_arrive() {
    for keys in [false, true] {
        let mut runtime = searching();
        write(&mut runtime, "a");
        run(&mut runtime, 1.0);
        let before = rect(&runtime, "search-more");
        let both = |runtime: &Runtime<Tint>| there(runtime, "search-next") && there(runtime, "search-loading-more");
        if keys {
            runtime.update(|_, tx| tx.focus("search-more", true));
            runtime.frame(FRAME);
            key(&mut runtime, Key::Enter);
        } else {
            tap(&mut runtime, "search-more");
        }
        run(&mut runtime, 0.04);
        assert!(runtime.state.search.results.ready().unwrap().loading_more);
        assert_eq!(both(&runtime), !keys);
        run(&mut runtime, 0.2);
        assert_eq!(rect(&runtime, "search-more"), before);
        assert_eq!(names(&runtime).len(), 5);
        tap(&mut runtime, "search-more");
        run(&mut runtime, 0.24);
        assert_eq!(names(&runtime).len(), 10);
        assert_eq!(both(&runtime), !keys);
        run(&mut runtime, 0.2);
        assert_eq!(rect(&runtime, "search-more"), before);
        assert!(!there(&runtime, "search-loading-more"));
    }
}

#[test]
fn a_song_that_was_found_is_played_among_the_others_and_more_of_them_can_be_asked_for() {
    let mut runtime = searching();
    write(&mut runtime, "in");
    run(&mut runtime, 1.0);
    assert_eq!(names(&runtime).len(), 5);
    tap(&mut runtime, "search-more");
    run(&mut runtime, 0.8);
    assert!(names(&runtime).len() > 5 && !there(&runtime, "search-more"));
    let (name, id) = runtime.state.search.results.ready().map(|results| (results.songs[2].track.name.clone(), results.songs[2].id)).expect("songs");
    tap(&mut runtime, &format!("row-{id}-number"));
    assert_eq!(runtime.state.player.track.as_ref().map(|track| &track.name), Some(&name));
}

/// The field keeps the keyboard while a song's menu is opened with the mouse, and got it back when the menu went:
/// with that Search was open again, over the page that had been picked.
#[test]
fn the_menu_of_a_song_that_was_found_leads_to_its_album_and_its_artist() {
    for id in ["album", "artist-0"] {
        let mut runtime = searching();
        write(&mut runtime, "in orbit");
        run(&mut runtime, 1.0);
        assert!(runtime.state.search.field.focused);
        let song = runtime.state.search.results.ready().expect("songs").songs[0].clone();
        let (album, artist) = (song.track.album.and_then(|album| album.uri), song.track.artists[0].uri.clone());
        right(&mut runtime, &format!("row-{}", song.id));
        pick(&mut runtime, id);
        run(&mut runtime, 0.6);
        assert_eq!(runtime.state.nav.current().uri(Service::Spotify), if id == "album" { album } else { artist }, "{id}");
    }
}

/// What stands in the list of what was searched for, from its top.
fn before(runtime: &Runtime<Tint>) -> Vec<String> {
    let name = |past: &Past| match past {
        Past::Words(words) => format!("\"{words}\""),
        Past::Card(card) => card.title.clone(),
        Past::Song(track) => track.name.clone(),
    };
    runtime.state.search.history.past().iter().map(name).collect()
}

/// The Search page with some of everything on it from before.
fn remembering() -> Runtime<Tint> {
    let mut runtime = open(SIZE, 1.0);
    runtime.state.search.history = History::of(crate::fixture::search::past());
    tap(&mut runtime, "search-focus");
    run(&mut runtime, 0.6);
    runtime
}

#[test]
fn what_was_searched_for_is_there_when_nothing_is_typed_and_a_press_goes_back_to_it() {
    let mut runtime = searching();
    // Words nothing was picked from, taken back a letter at a time.
    write(&mut runtime, "in orb");
    run(&mut runtime, 1.0);
    for _ in 0..6 {
        key(&mut runtime, Key::Backspace);
        run(&mut runtime, 0.6);
    }
    assert_eq!(before(&runtime), ["\"in orb\""]);
    assert!(there(&runtime, "search-recent") && !there(&runtime, "search-idle"));
    // An artist found by half a name.
    write(&mut runtime, "mira");
    run(&mut runtime, 1.0);
    tap(&mut runtime, "shelf-0-card-0");
    run(&mut runtime, 0.6);
    assert_eq!(runtime.state.nav.current(), &Route::Artist("0".into()));
    assert_eq!(before(&runtime), ["Mira Vale", "\"in orb\""]);
    // The words again.
    tap(&mut runtime, "search-focus");
    run(&mut runtime, 0.6);
    tap(&mut runtime, "search-clear");
    run(&mut runtime, 0.6);
    tap(&mut runtime, "search-past:words:in orb");
    run(&mut runtime, 1.0);
    assert_eq!((runtime.state.search.field.text.as_str(), names(&runtime)), ("in orb", vec!["In Orbit".to_owned()]));
    assert_eq!(before(&runtime), ["\"in orb\"", "Mira Vale"]);
    // A song among them says what the words did.
    let id = runtime.state.search.results.ready().expect("songs").songs[0].id;
    tap(&mut runtime, &format!("row-{id}-number"));
    assert_eq!(before(&runtime), ["In Orbit", "Mira Vale"]);
    tap(&mut runtime, "search-clear");
    run(&mut runtime, 0.6);
    // The artist's page straight away, with the cover on its way there and back.
    tap(&mut runtime, "search-past:spotify:artist:0");
    run(&mut runtime, 0.6);
    assert_eq!(runtime.state.nav.current(), &Route::Artist("0".into()));
    tap(&mut runtime, "back");
    run(&mut runtime, 0.6);
    assert_eq!((runtime.state.nav.current(), before(&runtime)), (&Route::Search, vec!["Mira Vale".to_owned(), "In Orbit".into()]));
}

#[test]
fn a_song_from_before_plays_and_stays_in_its_place_under_a_second_press() {
    let mut runtime = remembering();
    let listed = before(&runtime);
    let song = crate::fixture::track(4);
    for _ in 0..2 {
        tap(&mut runtime, &format!("search-past:{}", song.uri));
        assert_eq!(runtime.state.player.track.as_ref().map(|track| &track.name), Some(&song.name));
    }
    let sent = log(&mut runtime);
    // The rest of its album comes after it.
    let start = Intent::Play(Play::InContext { context: "spotify:album:4".into(), track: song, index: None });
    // The second press is for the song that plays by then, and pauses it.
    assert_eq!(sent.iter().filter(|intent| **intent == start).count(), 1);
    assert_eq!(sent.last(), Some(&Intent::Transport(Command::TogglePlayPause)));
    assert_eq!(before(&runtime), listed);
}

#[test]
fn what_was_searched_for_can_be_taken_out_one_at_a_time_and_all_at_once() {
    let mut runtime = remembering();
    let listed = before(&runtime);
    // The next one takes the place of the one that went, and so does its cross.
    let cross = rect(&runtime, "search-forget:spotify:artist:0");
    tap(&mut runtime, "search-forget:spotify:artist:0");
    run(&mut runtime, 1.0);
    assert_eq!(before(&runtime), listed[1..]);
    let next = rect(&runtime, "search-forget:spotify:track:0");
    assert!(cross.iter().zip(next).all(|(before, now)| (before - now).abs() < 0.5), "{cross:?} {next:?}");
    assert_eq!(runtime.state.nav.current(), &Route::Search);
    tap(&mut runtime, "search-past-clear");
    run(&mut runtime, 0.6);
    assert!(before(&runtime).is_empty() && there(&runtime, "search-idle") && !there(&runtime, "search-recent"));
}
