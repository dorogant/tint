//! The Search page, over what the study finds in its own library.

use super::*;
use rune::{Key, KeyEvent, Mods};
use tint_ui::model::Loadable;
use tint_ui::navigation::Route;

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
    write(&mut runtime, " ");
    write(&mut runtime, "o");
    run(&mut runtime, 0.2);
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
    tap(&mut runtime, "search-clear");
    run(&mut runtime, 0.4);
    assert_eq!(runtime.state.nav.current(), &Route::Playlist("3".into()));
    assert!(runtime.state.search.field.text.is_empty() && !runtime.state.search.field.focused);
}

#[test]
fn a_song_that_was_found_is_played_among_the_others_and_more_of_them_can_be_asked_for() {
    let mut runtime = searching();
    write(&mut runtime, "in");
    run(&mut runtime, 1.0);
    assert_eq!(names(&runtime).len(), 5);
    tap(&mut runtime, "search-more");
    run(&mut runtime, 0.4);
    assert!(names(&runtime).len() > 5 && !there(&runtime, "search-more"));
    let (name, id) = runtime.state.search.results.ready().map(|results| (results.songs[2].track.name.clone(), results.songs[2].id)).expect("songs");
    tap(&mut runtime, &format!("row-{id}-number"));
    assert_eq!(runtime.state.player.track.as_ref().map(|track| &track.name), Some(&name));
}
