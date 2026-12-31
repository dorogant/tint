//! Everything an artist put out: the shelf on their page, and the page behind its "Show all".
//! The study's artist has eighteen albums, forty-two singles and four compilations, of which ten
//! of a kind come at a time.

use super::backdrop::{Screen, TURN};
use super::editing::edits as asked;
use super::library::{flight, near};
use super::*;
use crate::fixture::releases::{COUNTS, album, discography, release};
use rune::{Key, KeyEvent, Mods};
use std::time::Instant;
use tint_ui::library::Action;
use tint_ui::model::{Entry, Release, ReleaseKind};
use tint_ui::navigation::Route;
use tint_ui::settings::{Language, Size};

const ARTIST: &str = "spotify:artist:0";

fn page(route: Route, size: (f32, f32)) -> Runtime<Tint> {
    let mut runtime = open(size, 1.0);
    runtime.state.nav.select(route);
    run(&mut runtime, 1.0);
    runtime
}

/// The page of all of the artist's releases, with the songs of the first of them.
fn all() -> Runtime<Tint> {
    page(Route::Releases("0".into()), SIZE)
}

/// Everything the artist put out, the newest first, as nothing the interface does could change it.
fn everything() -> Vec<Release> {
    let mut all: Vec<Release> = ReleaseKind::ALL.into_iter().flat_map(|kind| (0..COUNTS[kind as usize]).map(move |place| release(0, kind, place))).collect();
    all.sort_by(|one, other| other.date.cmp(&one.date));
    all
}

/// The releases of the list that are drawn, by address, from the top.
fn heads(runtime: &Runtime<Tint>) -> Vec<String> {
    let mut heads: Vec<(f32, String)> = Vec::new();
    for element in runtime.elements() {
        let release = element.key.as_deref().and_then(|key| key.strip_prefix("release-")?.strip_suffix("-open"));
        if let Some(release) = release {
            heads.push((element.rect[1], release.to_owned()));
        }
    }
    heads.sort_by(|one, other| one.0.total_cmp(&other.0));
    heads.into_iter().map(|(_, release)| release).collect()
}

fn titles(runtime: &Runtime<Tint>) -> Vec<String> {
    let releases = everything();
    let title = |address: String| releases.iter().find(|release| release.card.uri == address).expect("one of the artist's").card.title.clone();
    heads(runtime).into_iter().map(title).collect()
}

fn says(runtime: &Runtime<Tint>, words: &str) -> bool {
    runtime.elements().iter().any(|element| element.text.as_ref().is_some_and(|text| text == words))
}

/// Turns the wheel over the page.
fn scroll(runtime: &mut Runtime<Tint>, by: f32) {
    runtime.wheel(800.0, 420.0, -by);
    run(runtime, 0.6);
}

/// Scrolls to the end and says which of `seen` there were on the way, in their order.
fn through(runtime: &mut Runtime<Tint>, seen: impl Fn(&Runtime<Tint>) -> Vec<String>) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    let mut still = 0;
    while still < 4 {
        let before = all.len();
        for one in seen(runtime) {
            if !all.contains(&one) {
                all.push(one);
            }
        }
        still = if all.len() == before { still + 1 } else { 0 };
        scroll(runtime, 420.0);
    }
    all
}

fn write(runtime: &mut Runtime<Tint>, words: &str) {
    runtime.key(KeyEvent { key: Key::Text(words.into()), mods: Mods::default() });
    runtime.frame(FRAME);
}

fn enabled(runtime: &Runtime<Tint>, key: &str) -> bool {
    runtime.elements().iter().any(|element| element.key.as_deref() == Some(key) && !element.disabled)
}

// MARK: On the artist's page

#[test]
fn the_shelf_shows_what_an_artist_is_known_for_and_each_kind_by_itself() {
    let mut runtime = page(Route::Artist("0".into()), SIZE);
    runtime.update(|_, tx| tx.scroll_center("releases-popular"));
    settle(&mut runtime);
    assert!(runtime.find("releases-popular-card-0").is_some());
    // The newest says that it is, and the others what they are.
    assert!(says(&runtime, "Latest release · Single") && says(&runtime, "2025 · Album") && says(&runtime, "Popular releases"));
    assert!(!enabled(&runtime, "releases-popular-back") && enabled(&runtime, "releases-popular-on"));

    log(&mut runtime);
    tap(&mut runtime, "releases-41-2");
    run(&mut runtime, 1.0);
    assert!(runtime.find("releases-singles-card-0").is_some() && runtime.find("releases-popular-card-0").is_none());
    assert_eq!(asked(&mut runtime), [], "ten are here, and six are seen");
    // On to the last: the next ones come while the ones before them are looked at.
    for _ in 0..30 {
        if enabled(&runtime, "releases-singles-on") {
            tap(&mut runtime, "releases-singles-on");
        }
        run(&mut runtime, 0.6);
    }
    assert!(runtime.find("releases-singles-card-41").is_some() && !enabled(&runtime, "releases-singles-on"));
    let loads = asked(&mut runtime);
    let tens: Vec<usize> = loads.iter().map(|action| if let Action::Releases { of: Some(ReleaseKind::Single), upto, .. } = action { *upto } else { panic!("{action:?}") }).collect();
    assert_eq!(tens, [20, 30, 40, 50]);

    // Each kind that is chosen starts at its newest.
    for (kind, strip) in [("releases-41-1", "releases-albums"), ("releases-41-2", "releases-singles")] {
        tap(&mut runtime, kind);
        run(&mut runtime, 1.0);
        assert!(runtime.find(&format!("{strip}-card-0")).is_some() && !enabled(&runtime, &format!("{strip}-back")), "{strip}");
    }
}

/// Of some artists it turns out late that there is but one kind. The switch between the kinds goes then, and every
/// cover under it vanished and faded in again.
#[test]
fn the_shelf_stays_as_it_is_when_the_switch_over_it_goes() {
    let mut runtime = page(Route::Artist("0".into()), SIZE);
    runtime.update(|_, tx| tx.scroll_center("releases-popular"));
    settle(&mut runtime);
    tap(&mut runtime, "releases-41-1");
    run(&mut runtime, 1.0);
    let cover = |runtime: &Runtime<Tint>| {
        let elements = runtime.elements();
        elements.iter().find(|element| element.key.as_deref() == Some("releases-albums-card-0")).expect("the first album").path.clone()
    };
    let before = cover(&runtime);
    arrives(&mut runtime, |state| {
        let Some(Loadable::Ready(page)) = state.library.collections.get_mut(ARTIST) else { panic!("the artist's page") };
        page.releases.kinds[ReleaseKind::Single as usize] = Default::default();
        page.releases.kinds[ReleaseKind::Compilation as usize] = Default::default();
        page.releases.revision += 1;
    });
    assert!(runtime.find("releases-41-1").is_none());
    assert_eq!(cover(&runtime), before);
}

/// Its name is there before they are. As they came it went, and faded in again.
#[test]
fn the_artist_s_name_stays_as_the_releases_come() {
    let mut runtime = page(Route::Releases("0".into()), SIZE);
    settle(&mut runtime);
    let name = |runtime: &Runtime<Tint>| {
        let elements = runtime.elements();
        elements.iter().find(|element| element.path.contains("/releases-heading/") && element.text.is_some()).expect("the artist's name").path.clone()
    };
    let there = name(&runtime);
    let page = runtime.state.library.collections[ARTIST].clone();
    arrives(&mut runtime, |state| drop(state.library.collections.insert(ARTIST.into(), Loadable::Loading)));
    run(&mut runtime, 0.5);
    assert!(runtime.find("releases-tools").is_none());
    assert_eq!(name(&runtime), there);
    arrives(&mut runtime, move |state| drop(state.library.collections.insert(ARTIST.into(), page)));
    assert_eq!(name(&runtime), there);
}

/// A strip once started over whenever its page was come back to.
#[test]
fn a_strip_is_where_it_was_when_a_release_was_opened_from_it() {
    let mut runtime = page(Route::Artist("0".into()), SIZE);
    runtime.update(|_, tx| tx.scroll_center("releases-popular"));
    settle(&mut runtime);
    tap(&mut runtime, "releases-41-1");
    run(&mut runtime, 1.0);
    tap(&mut runtime, "releases-albums-on");
    run(&mut runtime, 1.0);
    let there = rect(&runtime, "releases-albums-card-7");
    turn(&mut runtime, "releases-albums-card-7");
    assert_eq!(runtime.state.nav.current(), &Route::Album("r0-0-7".into()));
    run(&mut runtime, 1.0);
    turn(&mut runtime, "back");
    run(&mut runtime, 1.0);
    assert!(near(rect(&runtime, "releases-albums-card-7"), there, 1.0), "{:?} and not {there:?}", rect(&runtime, "releases-albums-card-7"));
}

#[test]
fn there_is_no_choice_where_an_artist_has_put_out_one_kind() {
    let mut runtime = open(SIZE, 1.0);
    let mut artist = crate::fixture::artist(0);
    let singles = discography(0, [0, 6, 0]).kinds[ReleaseKind::Single as usize].clone();
    artist.releases.kinds = Default::default();
    artist.releases.kinds[ReleaseKind::Single as usize] = tint_ui::model::Releases { more: false, total: 6, ..singles };
    runtime.state.library.collections.insert(ARTIST.into(), Loadable::Ready(artist));
    runtime.state.nav.select(Route::Artist("0".into()));
    run(&mut runtime, 1.0);
    runtime.update(|_, tx| tx.scroll_center("releases-singles"));
    settle(&mut runtime);
    assert!(runtime.find("releases-singles-card-5").is_some() && runtime.find("releases-41-0").is_none());
    turn(&mut runtime, "releases-all");
    run(&mut runtime, 1.0);
    assert!(runtime.find("releases-42-0").is_none() && says(&runtime, "6 releases"));
}

// MARK: All of them

/// What this is for: a single that was hard to find, or wasn't there.
#[test]
fn every_release_is_on_the_page_of_all_of_them_with_its_songs() {
    let mut runtime = page(Route::Artist("0".into()), SIZE);
    runtime.update(|_, tx| tx.scroll_center("releases-popular"));
    settle(&mut runtime);
    turn(&mut runtime, "releases-all");
    assert_eq!(runtime.state.nav.current(), &Route::Releases("0".into()));
    run(&mut runtime, 1.0);
    assert!(says(&runtime, "64 releases"));
    let seen = through(&mut runtime, heads);
    let all: Vec<String> = everything().into_iter().map(|release| release.card.uri).collect();
    assert_eq!(seen.len(), all.len());
    assert_eq!(seen, all);
    for release in everything() {
        let songs = runtime.state.entries(&release.card.uri).map(<[_]>::len);
        assert_eq!(songs, Some(release.songs), "{}", release.card.title);
    }
    assert!(runtime.find("release-next").is_none());
}

#[test]
fn albums_can_be_looked_through_without_the_singles_between_them() {
    let mut runtime = all();
    tap(&mut runtime, "releases-42-1");
    run(&mut runtime, 1.0);
    assert!(says(&runtime, "18 releases"));
    let seen = through(&mut runtime, heads);
    assert_eq!(seen, (0..COUNTS[0]).map(|place| release(0, ReleaseKind::Album, place).card.uri).collect::<Vec<_>>());
}

/// From the artist's page the page opens as its shelf was: whoever looks at singles there goes on with singles.
#[test]
fn show_all_goes_on_with_the_kind_that_was_looked_at() {
    let mut runtime = page(Route::Artist("0".into()), SIZE);
    runtime.update(|_, tx| tx.scroll_center("releases-popular"));
    settle(&mut runtime);
    tap(&mut runtime, "releases-41-3");
    run(&mut runtime, 0.6);
    turn(&mut runtime, "releases-all");
    run(&mut runtime, 1.0);
    assert!(says(&runtime, "4 releases"));
    assert!(titles(&runtime).iter().all(|title| title.starts_with("The Best of")));
    // Back it is the shelf that was left, and not another.
    turn(&mut runtime, "back");
    run(&mut runtime, 1.0);
    assert!(runtime.find("releases-compilations-card-0").is_some());
}

#[test]
fn a_release_and_each_of_its_songs_play_from_the_page() {
    let mut runtime = all();
    let release = everything()[1].clone();
    let key = format!("release-{}", release.card.uri);
    log(&mut runtime);
    tap(&mut runtime, &format!("{key}-play"));
    let whole = |shuffled| Intent::Play(Play::Context { uri: release.card.uri.clone(), shuffled });
    assert_eq!(log(&mut runtime), [whole(false)]);
    // Shuffle starts it anew, and pressed again is off.
    for sent in [whole(true), Intent::Transport(Command::Shuffle), whole(true)] {
        tap(&mut runtime, &format!("{key}-shuffle"));
        assert_eq!(log(&mut runtime), [sent]);
    }
    let song = runtime.state.entries(&release.card.uri).unwrap()[2].track.clone();
    let [x, y, _, h] = rect(&runtime, &format!("{key}-2"));
    runtime.pointer_down(x + 18.0, y + h / 2.0);
    runtime.pointer_up(x + 18.0, y + h / 2.0);
    runtime.frame(FRAME);
    assert_eq!(log(&mut runtime), [Intent::Play(Play::InContext { context: release.card.uri.clone(), track: song, index: Some(2) })]);
}

/// The names of half of them would say of a single that it isn't there.
#[test]
fn a_release_is_found_by_its_name_among_all_of_them() {
    let mut runtime = all();
    tap(&mut runtime, "releases-find");
    asked(&mut runtime);
    write(&mut runtime, "glass");
    let all = Action::Releases { artist: ARTIST.into(), of: None, upto: usize::MAX };
    let releases: Vec<Action> = asked(&mut runtime).into_iter().filter(|action| matches!(action, Action::Releases { .. })).collect();
    assert_eq!(releases, [all]);
    // While they come it says so, and shows those that match already.
    run(&mut runtime, 0.2);
    assert!(runtime.find("releases-reading").is_some() && says(&runtime, "24 of 64"));
    assert!(titles(&runtime).iter().all(|title| title.contains("Glass")) && !titles(&runtime).is_empty());
    run(&mut runtime, 3.0);
    assert!(runtime.find("releases-reading").is_none() && runtime.find("releases-artist").is_some());
    let seen = through(&mut runtime, titles);
    let named: Vec<String> = everything().into_iter().map(|release| release.card.title).filter(|title| title.contains("Glass")).collect();
    // Two of them may have one name.
    assert!(named.iter().all(|title| seen.contains(title)) && seen.iter().all(|title| named.contains(title)), "{seen:?} and not {named:?}");

    write(&mut runtime, "zz");
    run(&mut runtime, 0.5);
    assert!(says(&runtime, "No releases match “glasszz”.") && heads(&runtime).is_empty());
}

/// As long as the field takes, and with nowhere to break, what was looked for ran on out of the window. In a playlist, too.
#[test]
fn what_nothing_matches_is_said_on_the_page() {
    let looks = [(Route::Releases("0".into()), "releases-find"), (Route::Playlist("1".into()), "collection-find")];
    for (route, field) in looks {
        let mut runtime = page(route, MIN_SIZE);
        tap(&mut runtime, field);
        write(&mut runtime, &"x".repeat(128));
        run(&mut runtime, 3.0);
        assert!(runtime.find("releases-nothing").or_else(|| runtime.find("collection-nothing")).is_some(), "{field}");
        let mut over = runtime.overflow_warnings();
        over.retain(|warning| format!("{warning:?}").contains("-nothing"));
        assert!(over.is_empty(), "{field}: {over:?}");
    }
}

#[test]
fn releases_are_sorted_by_name_once_all_of_them_are_here() {
    let mut runtime = all();
    tap(&mut runtime, "releases-sort");
    assert_eq!(offered(&runtime), ["Release date", "Title"]);
    pick(&mut runtime, "Title");
    run(&mut runtime, 3.0);
    let seen = through(&mut runtime, titles);
    let mut named: Vec<String> = everything().into_iter().map(|release| release.card.title).collect();
    named.sort_by_key(|title| title.to_lowercase());
    named.dedup();
    assert_eq!(seen, named);
    scroll(&mut runtime, -100_000.0);
    asked(&mut runtime);
    tap(&mut runtime, "releases-sort");
    pick(&mut runtime, "Release date");
    run(&mut runtime, 1.0);
    assert_eq!(heads(&runtime)[0], everything()[0].card.uri);
}

#[test]
fn browsing_motion_moves_only_the_view_selection_and_skips_travel_for_keys() {
    let mut runtime = all();
    let list = rect(&runtime, "releases-list");
    let covers = rect(&runtime, "releases-covers");
    let plate = "releases-selection";
    assert_eq!(rect(&runtime, plate), list);
    tap(&mut runtime, "releases-covers");
    run(&mut runtime, 0.05);
    let left = rect(&runtime, plate)[0];
    assert!(left > list[0] && left < covers[0]);
    assert!(runtime.find("release-cover-0").is_some());
    run(&mut runtime, 0.5);
    assert_eq!(rect(&runtime, plate), covers);
    runtime.update(|_, tx| tx.focus("releases-list", true));
    runtime.frame(FRAME);
    key(&mut runtime, Key::Enter);
    assert_eq!(rect(&runtime, plate), list);
    runtime.update(|app, _| app.settings.reduce_motion = true);
    run(&mut runtime, 0.4);
    tap(&mut runtime, "releases-covers");
    run(&mut runtime, 0.04);
    let (at, opacity) = runtime.presented(plate).unwrap();
    assert_eq!(at, covers);
    assert!(opacity > 0.0 && opacity < 1.0);
}

/// As covers alone they are ten to a request, and none for their songs.
#[test]
fn covers_alone_ask_for_no_songs() {
    let mut runtime = all();
    asked(&mut runtime);
    tap(&mut runtime, "releases-covers");
    run(&mut runtime, 0.6);
    assert!(runtime.find("release-cover-0").is_some() && heads(&runtime).is_empty());
    let none = Action::Songs { artist: ARTIST.into(), of: Vec::new(), again: false };
    assert_eq!(asked(&mut runtime).iter().filter(|action| matches!(action, Action::Songs { .. })).collect::<Vec<_>>(), [&none]);
    let covers = |runtime: &Runtime<Tint>| {
        let places = (0..80).filter(|place| runtime.find(&format!("release-cover-{place}")).is_some());
        places.map(|place| place.to_string()).collect()
    };
    let seen = through(&mut runtime, covers);
    assert_eq!(seen.len(), 64);
    assert!(asked(&mut runtime).iter().all(|action| matches!(action, Action::Releases { .. })));
    // It stays so, for another artist too, until the songs are wanted again.
    assert!(runtime.state.settings.releases_as_covers);
    scroll(&mut runtime, -100_000.0);
    tap(&mut runtime, "releases-list");
    run(&mut runtime, 1.0);
    assert!(!heads(&runtime).is_empty() && asked(&mut runtime).iter().any(|action| matches!(action, Action::Songs { of, .. } if !of.is_empty())));
}

/// Scrolled past, a release costs nothing. Looked at, it costs a request.
#[test]
fn only_the_releases_in_sight_are_asked_for_their_songs() {
    let mut runtime = all();
    asked(&mut runtime);
    scroll(&mut runtime, 900.0);
    let songs = |action| if let Action::Songs { of, .. } = action { Some(of) } else { None };
    let wanted = asked(&mut runtime).into_iter().rev().find_map(songs).expect("the songs of what is in sight");
    let (top, bottom) = (rect(&runtime, "releases-page")[1].max(52.0), rect(&runtime, "bar")[1]);
    for (place, release) in everything().iter().enumerate() {
        let seen = runtime.presented(&format!("release-{}", release.card.uri)).is_some_and(|([_, y, _, h], _)| y + h > top && y < bottom);
        assert!(!seen || wanted.contains(&release.card.uri), "{place} is in sight");
    }
    assert!(wanted.len() < 6, "{wanted:?}");
}

#[test]
fn a_page_of_releases_is_where_it_was_left_and_so_is_the_artists() {
    let mut runtime = page(Route::Artist("0".into()), SIZE);
    runtime.update(|_, tx| tx.scroll_center("releases-popular"));
    settle(&mut runtime);
    let shelf = rect(&runtime, "releases-all");
    turn(&mut runtime, "releases-all");
    run(&mut runtime, 1.0);
    for _ in 0..6 {
        scroll(&mut runtime, 500.0);
    }
    let bottom = rect(&runtime, "bar")[1];
    let whole = |runtime: &Runtime<Tint>| {
        let mut heads = heads(runtime).into_iter();
        heads.find(|release| {
            let [_, y, _, h] = rect(runtime, &format!("release-{release}-open"));
            y > 60.0 && y + h < bottom
        })
    };
    while whole(&runtime).is_none() {
        scroll(&mut runtime, 100.0);
    }
    run(&mut runtime, 1.0);
    let release = whole(&runtime);
    let key = format!("release-{}-open", release.expect("a whole cover in sight"));
    let there = rect(&runtime, &key);
    turn(&mut runtime, &key);
    assert!(matches!(runtime.state.nav.current(), Route::Album(_)));
    run(&mut runtime, 1.0);
    turn(&mut runtime, "back");
    run(&mut runtime, 1.5);
    assert!(near(rect(&runtime, &key), there, 1.0), "{:?} and not {there:?}", rect(&runtime, &key));
    turn(&mut runtime, "back");
    run(&mut runtime, 1.0);
    assert_eq!(runtime.state.nav.current(), &Route::Artist("0".into()));
    assert!(near(rect(&runtime, "releases-all"), shelf, 1.0));
}

// MARK: Motion

#[test]
fn a_releases_cover_flies_to_its_page_and_the_portrait_to_the_artists() {
    let mut runtime = page(Route::Artist("0".into()), (1360.0, 1200.0));
    let page = rect(&runtime, "library-cover");
    let there = flight(&mut runtime, "releases-all", "releases-portrait");
    assert!(near(there[0], page, 40.0), "it set out from {:?}, the page's is at {page:?}", there[0]);
    assert!(there[89][2] < page[2] / 2.0 && there.windows(2).all(|pair| pair[1][2] <= pair[0][2] + 0.5), "{there:?}");
    let back = flight(&mut runtime, "releases-artist", "library-cover");
    assert!(near(back[0], there[89], 40.0) && near(back[89], page, 0.5), "{:?} {:?}", back[0], back[89]);

    turn(&mut runtime, "releases-all");
    run(&mut runtime, 1.5);
    let release = everything()[0].card.uri.clone();
    let (open, cover) = (format!("release-{release}-open"), format!("release-{release}-cover"));
    let small = rect(&runtime, &open);
    let there = flight(&mut runtime, &open, "library-cover");
    assert!(near(there[0], small, 40.0) && there[89][2] > small[2] * 1.3, "{:?} {:?}", there[0], there[89]);
    let back = flight(&mut runtime, "back", &cover);
    assert!(near(back[0], there[89], 40.0) && near(back[89], small, 0.5), "{:?} {:?}", back[0], back[89]);
}

#[test]
fn with_motion_off_releases_are_simply_there() {
    let mut runtime = page(Route::Artist("0".into()), (1360.0, 1200.0));
    runtime.state.settings.reduce_motion = true;
    runtime.frame(FRAME);
    let there = flight(&mut runtime, "releases-all", "releases-portrait");
    assert!(there.iter().all(|at| near(*at, there[89], 0.5)), "it flew: {there:?}");
    run(&mut runtime, 1.0);
    tap(&mut runtime, "releases-42-2");
    let plate = rect(&runtime, "releases-42-2");
    runtime.frame(FRAME);
    assert!(near(rect(&runtime, "releases-42-2"), plate, 0.5));
}

/// The one under the pointer grew by a fiftieth and took the ones around it along, until each had a place of its own.
#[test]
fn songs_that_come_push_nothing_that_is_read() {
    let mut runtime = all();
    for _ in 0..4 {
        scroll(&mut runtime, 500.0);
    }
    run(&mut runtime, 1.0);
    let release = heads(&runtime).into_iter().find(|release| rect(&runtime, &format!("release-{release}-open"))[1] > 120.0).expect("a release in sight");
    let key = format!("release-{release}-open");
    let there = rect(&runtime, &key);
    // Two that have been scrolled past turn out to have fewer songs than was said. The one before it still has some in sight.
    let over: Vec<String> = everything().into_iter().map(|release| release.card.uri).take_while(|uri| *uri != release).collect();
    assert!(over.len() > 3);
    runtime.state.backend::<Fixture>().expect("the fixture").arrives = Some(Box::new(move |state| {
        for uri in over.iter().rev().skip(1).take(2) {
            let Some(Loadable::Ready(album)) = state.library.collections.get_mut(uri) else { panic!("{uri} isn't here") };
            album.entries.pop();
        }
    }));
    run(&mut runtime, 0.5);
    assert!(near(rect(&runtime, &key), there, 1.0), "{:?} and not {there:?}", rect(&runtime, &key));
}

// MARK: Refusals

#[test]
fn a_refusal_is_said_where_the_list_ends_and_asked_about_again_by_a_press() {
    let mut runtime = open(SIZE, 1.0);
    let (_, failed) = crate::SCENES.iter().find(|(scene, _)| *scene == "releases-failed").expect("the scene");
    failed(&mut runtime.state);
    run(&mut runtime, 1.0);
    assert_eq!(heads(&runtime).len(), 1);
    scroll(&mut runtime, 300.0);
    // The wheel asks for nothing: it would be refused again and again.
    assert!(asked(&mut runtime).iter().all(|action| !matches!(action, Action::Releases { .. })));
    scroll(&mut runtime, -1000.0);
    assert!(says(&runtime, "Couldn't reach Spotify. Check the connection and try again.") && runtime.find("release-next").is_none());
    tap(&mut runtime, "page-again");
    assert_eq!(asked(&mut runtime), [Action::Releases { artist: ARTIST.into(), of: None, upto: 11 }]);
    run(&mut runtime, 2.0);
    assert!(heads(&runtime).len() > 1 && runtime.find("page-again").is_none());

    // The same on the artist's own page, of the one kind that is missing.
    let mut runtime = open(SIZE, 1.0);
    failed(&mut runtime.state);
    runtime.state.nav.select(Route::Artist("0".into()));
    run(&mut runtime, 1.0);
    runtime.update(|_, tx| tx.scroll_center("releases-popular"));
    settle(&mut runtime);
    tap(&mut runtime, "releases-41-2");
    run(&mut runtime, 0.6);
    assert!(runtime.find("releases-singles-card-0").is_some());
    asked(&mut runtime);
    // Half of it was still under the bar.
    runtime.update(|_, tx| tx.scroll_center("releases-again"));
    settle(&mut runtime);
    tap(&mut runtime, "releases-again");
    assert_eq!(asked(&mut runtime), [Action::Releases { artist: ARTIST.into(), of: Some(ReleaseKind::Single), upto: 11 }]);
}

#[test]
fn songs_that_couldnt_be_had_say_so_under_their_release() {
    let mut runtime = open(SIZE, 1.0);
    let first = everything()[0].card.uri.clone();
    runtime.state.library.collections.insert(first.clone(), Loadable::Failed("Spotify returned HTTP 500. Try again.".into()));
    runtime.state.nav.select(Route::Releases("0".into()));
    // Before the songs in sight are asked for.
    runtime.frame(FRAME);
    runtime.frame(FRAME);
    let key = format!("release-{first}");
    assert!(runtime.find(&format!("{key}-refused")).is_some() && says(&runtime, "Spotify returned HTTP 500. Try again."));
    // It can be played all the same: that goes by its address.
    assert!(runtime.find(&format!("{key}-play")).is_some());
    asked(&mut runtime);
    run(&mut runtime, 0.2);
    tap(&mut runtime, &format!("{key}-again"));
    assert_eq!(asked(&mut runtime).last(), Some(&Action::Songs { artist: ARTIST.into(), of: vec![first.clone()], again: true }));
    run(&mut runtime, 1.0);
    assert!(runtime.find(&format!("{key}-refused")).is_none() && runtime.find(&format!("{key}-0")).is_some());
}

// MARK: Sizes

/// In every size and both languages, in the smallest window and the usual one: what the releases
/// are looked through by stands in its row, on the page, and over nothing else of it.
#[test]
fn what_the_releases_are_looked_through_by_has_room() {
    for size in [MIN_SIZE, SIZE] {
        for (language, text) in [Language::English, Language::Ukrainian].into_iter().flat_map(|language| Size::ALL.iter().map(move |size| (language, *size))) {
            let mut runtime = open(size, 1.0);
            runtime.state.settings.language = language;
            runtime.state.settings.size = text;
            runtime.state.nav.select(Route::Releases("0".into()));
            run(&mut runtime, 0.8);
            let case = format!("{size:?} {language:?} {text:?}");
            let [left, _, width, _] = rect(&runtime, "releases-tools");
            let keys = ["releases-42-0", "releases-42-3", "releases-find", "releases-sort", "releases-list", "releases-covers", "releases-artist"];
            let parts = keys.map(|key| (key, rect(&runtime, key)));
            for (key, [x, _, w, _]) in parts {
                assert!(x >= left - 6.0 && x + w <= left + width + 6.0, "{case}: {key} is off the page");
            }
            for (at, (one, [x, y, w, h])) in parts.iter().enumerate() {
                for (other, [x2, y2, w2, h2]) in &parts[at + 1..] {
                    let apart = x + w <= *x2 + 0.5 || x2 + w2 <= *x + 0.5 || y + h <= *y2 + 0.5 || y2 + h2 <= *y + 0.5;
                    assert!(apart, "{case}: {one} lies over {other}");
                }
            }
            let first = everything()[0].card.uri.clone();
            let list = rect(&runtime, &format!("release-{first}-open"));
            let play = rect(&runtime, &format!("release-{first}-play"));
            assert!((play[1] + play[3] - list[1] - list[3]).abs() < 1.0, "{case}: Play stands on the cover's lower edge, {play:?} and {list:?}");
            assert!(parts.iter().all(|(_, [_, y, _, h])| y + h < list[1]), "{case}: the list begins under what it is looked through by");

            // Why a release has no songs stands clear of its buttons, and of the next release.
            let refusal = "Couldn't reach Spotify. Check the connection and try again.";
            runtime.state.library.collections.insert(first.clone(), Loadable::Failed(refusal.into()));
            runtime.update(|_, tx| tx.scroll_center(format!("release-{first}-play")));
            run(&mut runtime, 0.8);
            let [play, note, again] = ["play", "remark", "again"].map(|part| rect(&runtime, &format!("release-{first}-{part}")));
            let next = rect(&runtime, &format!("release-{}-open", everything()[1].card.uri));
            assert!(note[1] >= play[1] + play[3] + 6.0 && note[1] + note[3] + 30.0 <= next[1], "{case}: {note:?} under {play:?} and over {next:?}");
            assert!(again[0] + again[2] <= note[0] + note[2] && note[0] + note[2] <= left + width + 1.0, "{case}: the way to ask again is on the note, and the note on the page");
        }
    }
}

// MARK: What it costs

/// What a picture costs while the wheel goes down the page of an artist's releases, against a playlist of a thousand
/// songs: the processor's share, with the rows that come into sight, and the chip's. Then with nine hundred releases,
/// which is as many as are looked through for a name before Tint asks whether to go on.
///
/// `cargo test --release --offline -p tint-rune-study --features rune/tooling what_the_long_page_costs -- --ignored --nocapture`
#[test]
#[ignore = "a measurement, not a check"]
fn what_the_long_page_costs() {
    let _turn = TURN.lock().unwrap_or_else(|gone| gone.into_inner());
    let releases = Route::Releases("0".into());
    for (what, route, copies, covers) in [
        ("a playlist", Route::Playlist("0".into()), 0, false),
        ("64 releases", releases.clone(), 1, false),
        ("900 releases", releases.clone(), 14, false),
        ("64 as covers", releases.clone(), 1, true),
        ("900 as covers", releases, 14, true),
    ] {
        let mut runtime = open(SIZE, 2.0);
        runtime.update(|app, _| {
            app.settings.releases_as_covers = covers;
            app.nav.select(route);
        });
        run(&mut runtime, 1.0);
        runtime.update(|app, _| if copies > 0 { whole(app, copies) } else { long(app, "spotify:playlist:0") });
        run(&mut runtime, 1.0);
        let Some(mut screen) = Screen::over(runtime, SIZE, 2.0) else { return };
        screen.run(1.0);
        screen.made_ahead();

        // Building the whole page again, as an answer from Spotify or a key pressed in the finder makes it do.
        let mut built: Vec<f64> = (0..60)
            .map(|_| {
                let began = Instant::now();
                screen.runtime.update(|app, _| app.library.collections.reserve(1));
                screen.runtime.frame(FRAME);
                began.elapsed().as_secs_f64() * 1000.0
            })
            .collect();
        built.sort_by(f64::total_cmp);

        // Twenty-four points a picture: a page and a half a second.
        let mut told: Vec<f64> = (0..240)
            .map(|_| {
                screen.runtime.wheel(800.0, 420.0, -24.0);
                let began = Instant::now();
                screen.runtime.frame(FRAME);
                began.elapsed().as_secs_f64() * 1000.0
            })
            .collect();
        told.sort_by(f64::total_cmp);
        let mean = told.iter().sum::<f64>() / told.len() as f64;
        let (chip, all) = screen.chip_time_as(FRAME, |runtime| runtime.wheel(800.0, 420.0, -24.0));
        println!(
            "{what:>14}: laid out in {mean:5.2} ms a picture, 95th {:5.2}, worst {:5.2}; built again in {:5.2}; {chip:5.2} ms for the chip, told in {all:5.2}",
            told[told.len() * 95 / 100], told[told.len() - 1], built[built.len() / 2],
        );
    }
}

/// The playlist's songs over and over, a thousand of them.
fn long(app: &mut Tint, playlist: &str) {
    let Some(Loadable::Ready(page)) = app.library.collections.get_mut(playlist) else { panic!("{playlist} isn't here") };
    let songs = page.entries.clone();
    page.entries = (0..1000).map(|id| Entry { id, ..songs[id as usize % songs.len()].clone() }).collect();
    (page.total, page.revision) = (Some(1000), page.revision + 1);
}

/// Everything the artist put out is here, with its songs, `copies` times over.
fn whole(app: &mut Tint, copies: usize) {
    let mut all = discography(0, COUNTS);
    for releases in &mut all.kinds {
        let own = releases.items.clone();
        releases.items = (0..copies).flat_map(|copy| own.iter().map(move |release| {
            let mut release = release.clone();
            if copy > 0 {
                release.card.uri = format!("{}-copy{copy}", release.card.uri);
            }
            release
        })).collect();
        releases.items.sort_by(|one, other| other.date.cmp(&one.date));
        releases.total = releases.items.len();
        for release in &releases.items {
            let id = release.card.uri.rsplit(':').next().unwrap_or_default();
            let own = id.splitn(4, '-').take(3).collect::<Vec<_>>().join("-");
            app.library.collections.insert(release.card.uri.clone(), Loadable::Ready(album(&own).expect("one of the study's")));
        }
    }
    all.revision += 1;
    if let Some(Loadable::Ready(page)) = app.library.collections.get_mut(ARTIST) {
        page.releases = all;
    }
}

#[test]
fn a_release_is_called_on_its_own_page_what_the_list_calls_it() {
    let mut wrong = Vec::new();
    for kind in ReleaseKind::ALL {
        let release = release(0, kind, 0);
        let runtime = page(Route::Album(format!("r0-{}-0", kind as usize)), SIZE);
        assert!(says(&runtime, &release.card.title), "{kind:?} isn't open");
        if !says(&runtime, &release.noun().to_uppercase()) {
            wrong.push(release.noun());
        }
    }
    assert!(wrong.is_empty(), "their pages call these something else: {wrong:?}");
}
