//! The library in the sidebar: folded and open, narrowed down, looked through, sorted, and added to.

use super::*;
use crate::fixture::Fixture;
use tint_ui::app::State;
use tint_ui::library::Action;
use tint_ui::model::Account;
use tint_ui::settings::{Language, Shelving, Size};
use tint_ui::youtube;

/// What the list has now, from the top. A row that is far from what is in view isn't there.
fn listed(runtime: &Runtime<Tint>) -> Vec<String> {
    let own = |key: &str| (key.starts_with("playlist-") || key.starts_with("saved-")) && !key.contains("play-") && !key.ends_with("-play") && !key.ends_with("-bars");
    let mut rows: Vec<_> = runtime.elements().iter().filter_map(|element| element.key.as_deref().filter(|key| own(key)).map(|key| (element.rect[1], key.to_owned()))).collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    rows.into_iter().map(|(_, key)| key).collect()
}

fn says(runtime: &Runtime<Tint>, words: &str) -> bool {
    runtime.elements().iter().any(|element| element.text.as_ref().is_some_and(|text| text.contains(words)))
}

fn arrives(runtime: &mut Runtime<Tint>, change: impl FnOnce(&mut State) + 'static) {
    runtime.state.backend::<Fixture>().expect("the fixture").arrives = Some(Box::new(change));
    settle(runtime);
}

/// How much of the pictures of the two services there is to see, the least of them.
fn services(runtime: &Runtime<Tint>) -> f32 {
    let elements = runtime.elements();
    let of = |service: &str| {
        let own = |path: &str| path.split_once(service).is_some_and(|(_, inside)| inside.starts_with("/#0"));
        let picture = elements.iter().filter(|element| !element.exiting && own(&element.path)).map(|element| element.opacity);
        picture.reduce(f32::min).unwrap_or(0.0)
    };
    of("/service-spotify").min(of("/service-youtube"))
}

/// The left edge of the page beside it.
fn page(runtime: &Runtime<Tint>) -> f32 {
    rect(runtime, "home-greeting")[0]
}

#[test]
fn it_folds_to_a_strip_of_covers_that_stay_where_they_are() {
    let mut runtime = open(SIZE, 1.0);
    let covers = ["library-side-cover-playlist-0", "library-side-cover-playlist-2", "library-side-cover-saved-2"];
    let across = |runtime: &Runtime<Tint>| covers.map(|key| rect(runtime, key)[0]);
    let (stood, wide, from) = (across(&runtime), rect(&runtime, "sidebar")[2], page(&runtime));
    assert!(says(&runtime, "Your Library") && says(&runtime, "Playlist • Nora Lind") && says(&runtime, "Album • "));

    // Its edge goes there and doesn't jump, and the page comes along with it.
    tap(&mut runtime, "sidebar-fold");
    let mut way = Vec::new();
    for _ in 0..90 {
        way.push((page(&runtime), across(&runtime)));
        assert_eq!(services(&runtime), 1.0, "the picture of a service went and came again");
        runtime.frame(FRAME);
    }
    settle(&mut runtime);
    let narrow = rect(&runtime, "sidebar")[2];
    assert_eq!(narrow, runtime.state.scale().px(64.0));
    let (last, gone) = (page(&runtime), wide - narrow);
    assert!(close(from - last, gone), "the page went {} for {gone}", from - last);
    let between = way.iter().filter(|(at, _)| *at < from - gone * 0.1 && *at > last + gone * 0.1).count();
    assert!(between >= 5, "the page was seen on its way {between} times");
    for (at, (_, covers)) in way.iter().enumerate() {
        assert!(covers.iter().zip(stood).all(|(now, stood)| (now - stood).abs() < 0.6), "a cover went aside at {at}: {covers:?}, and stood at {stood:?}");
    }
    assert!(!says(&runtime, "Your Library") && !says(&runtime, "Nora Lind"), "there are words left in the strip");
    // A cover opens what it is of, and every one has a name for who can't see it.
    turn(&mut runtime, "playlist-2");
    assert_eq!(runtime.state.nav.current(), &Route::Playlist("2".into()));
    settle(&mut runtime);
    let ([_, row, _, tall], [_, plate, _, high]) = (rect(&runtime, "playlist-2"), rect(&runtime, "library-selection"));
    assert!(close(row, plate) && close(tall, high));
    let issues: Vec<_> = runtime.a11y_audit().into_iter().filter(|issue| rect(&runtime, issue.key.as_deref().unwrap_or("bar"))[0] < narrow).collect();
    assert!(issues.iter().all(|issue| issue.key.is_none()), "{issues:#?}");

    // It is kept, and opens again as it was.
    assert!(runtime.state.settings.sidebar_folded);
    turn(&mut runtime, "sidebar-fold");
    settle(&mut runtime);
    assert!(!runtime.state.settings.sidebar_folded && close(rect(&runtime, "sidebar")[2], wide) && says(&runtime, "Your Library"));
}

#[test]
fn with_motion_off_it_is_simply_folded() {
    let mut runtime = open(SIZE, 1.0);
    runtime.update(|app, _| app.settings.reduce_motion = true);
    settle(&mut runtime);
    tap(&mut runtime, "sidebar-fold");
    let at = page(&runtime);
    settle(&mut runtime);
    assert!(close(at, page(&runtime)), "the page was at {at} and is at {}", page(&runtime));
}

/// Six sizes, two languages, folded and open, in the smallest window and the usual one: nothing is cut off or without a name.
#[test]
fn it_fits_at_every_size_folded_and_open() {
    let check = |interface: Size, window: (f32, f32)| {
        let mut runtime = open(window, 1.0);
        for (language, folded) in [(Language::English, false), (Language::Ukrainian, false), (Language::Ukrainian, true)] {
            runtime.update(move |app, tx| {
                (app.settings.size, app.settings.language, app.settings.sidebar_folded) = (interface, language, folded);
                app.library.pinned = vec!["spotify:playlist:4".into()];
                app.settings.reduce_motion = true;
                tx.instant();
            });
            settle(&mut runtime);
            let case = format!("{interface:?} {language:?} in {window:?}, folded: {folded}");
            let edge = rect(&runtime, "sidebar")[0] + rect(&runtime, "sidebar")[2];
            for key in ["sidebar-fold", "library-title", "home-link", "playlist-0", "service-spotify"].into_iter().chain((!folded).then_some(["library-new", "library-sort", "library-search", "library-albums"]).into_iter().flatten()) {
                let [x, _, w, _] = rect(&runtime, key);
                assert!(x >= 0.0 && x + w <= edge + 0.5, "{case}: {key} runs from {x} to {}, past {edge}", x + w);
            }
            if !folded {
                let ([x, _, w, _], [from, ..]) = (rect(&runtime, "library-albums"), rect(&runtime, "library-search"));
                assert!(x + w <= from, "{case}: the filters end at {}, and the glass begins at {from}", x + w);
            }
            let ours = |key: &str| key.starts_with("library-") || key.starts_with("sidebar") || key.starts_with("playlist-") || key.starts_with("saved-");
            let issues: Vec<_> = runtime.a11y_audit().into_iter().filter(|issue| issue.key.as_deref().is_some_and(ours)).collect();
            assert!(issues.is_empty(), "{case}: {issues:#?}");
        }
    };
    std::thread::scope(|scope| {
        for window in [MIN_SIZE, SIZE] {
            Size::ALL.iter().for_each(|&interface| _ = scope.spawn(move || check(interface, window)));
        }
    });
}

#[test]
fn what_was_used_last_heads_the_library_whatever_it_is() {
    let mut runtime = open(SIZE, 1.0);
    assert_eq!(listed(&runtime)[..5], ["playlist-0", "playlist-1", "saved-2", "playlist-2", "playlist-3"]);
    arrives(&mut runtime, |state| {
        let at = |uri: &str| state.library.used.at(uri).map(|at| (uri.to_owned(), at));
        let known: Vec<_> = (0..6).filter_map(|index| at(&format!("spotify:playlist:{index}"))).collect();
        state.library.used = known.into_iter().chain([("spotify:album:7".to_owned(), 5_000)]).collect();
    });
    assert_eq!(listed(&runtime)[..3], ["saved-7", "playlist-0", "playlist-1"]);
    // An album opens as a playlist does, with the plate behind it.
    turn(&mut runtime, "saved-7");
    settle(&mut runtime);
    assert_eq!(runtime.state.nav.current(), &Route::Album("7".into()));
    assert!(close(rect(&runtime, "saved-7")[1], rect(&runtime, "library-selection")[1]));
}

#[test]
fn it_shows_only_the_playlists_or_only_the_albums() {
    let mut runtime = open(SIZE, 1.0);
    turn(&mut runtime, "library-albums");
    settle(&mut runtime);
    assert!(listed(&runtime).len() > 5 && listed(&runtime).iter().all(|key| key.starts_with("saved-")), "{:?}", listed(&runtime));
    // The other in its place, and the same once more for all of it.
    turn(&mut runtime, "library-playlists");
    assert!(listed(&runtime).iter().all(|key| key.starts_with("playlist-")));
    // Folded, nothing says that something is left out, so nothing is.
    turn(&mut runtime, "sidebar-fold");
    assert!(listed(&runtime).contains(&"saved-2".into()));
    turn(&mut runtime, "sidebar-fold");
    assert!(!listed(&runtime).contains(&"saved-2".into()));
    turn(&mut runtime, "library-playlists");
    assert!(listed(&runtime).contains(&"saved-2".into()));
    // With one kind only there is nothing to choose.
    arrives(&mut runtime, |state| state.library.albums = Loadable::Ready(Vec::new()));
    assert!(runtime.find("library-playlists").is_none() && runtime.find("library-albums").is_none());
}

#[test]
fn what_is_typed_is_looked_for_in_names_and_in_whose_they_are() {
    let mut runtime = open(SIZE, 1.0);
    let whole = listed(&runtime);
    turn(&mut runtime, "library-search");
    key(&mut runtime, Key::Text("night".into()));
    settle(&mut runtime);
    assert!(says(&runtime, "Night Drive") && listed(&runtime).len() < 4 && !listed(&runtime).is_empty(), "{:?}", listed(&runtime));
    assert!(runtime.state.nav.current() == &Route::Home, "it opened something");
    key(&mut runtime, Key::Text("zzz".into()));
    settle(&mut runtime);
    assert!(listed(&runtime).is_empty() && says(&runtime, "Nothing found"));
    // Escape takes the words back, and puts the field away once it has none.
    key(&mut runtime, Key::Escape);
    settle(&mut runtime);
    assert!(runtime.find("library-find").is_some());
    assert_eq!(listed(&runtime), whole);
    key(&mut runtime, Key::Escape);
    settle(&mut runtime);
    assert!(runtime.find("library-find").is_none());
    turn(&mut runtime, "library-search");
    key(&mut runtime, Key::Text("alex".into()));
    settle(&mut runtime);
    assert!(listed(&runtime).iter().all(|key| ["playlist-3", "playlist-5", "playlist-8", "playlist-9"].contains(&key.as_str())), "{:?}", listed(&runtime));
    // The cross does both at once.
    turn(&mut runtime, "library-close");
    settle(&mut runtime);
    assert!(runtime.find("library-find").is_none());
    assert_eq!(listed(&runtime), whole);
}

#[test]
fn it_is_sorted_as_the_listener_says_and_stays_so() {
    let mut runtime = open(SIZE, 1.0);
    let names = |runtime: &Runtime<Tint>| -> Vec<String> {
        let library = &runtime.state.library;
        let card = |key: &String| match key.split_once('-').expect("a row") {
            ("playlist", at) => &library.playlists.ready().unwrap()[at.parse::<usize>().unwrap()],
            (_, at) => &library.albums.ready().unwrap()[at.parse::<usize>().unwrap()],
        };
        listed(runtime).iter().map(|key| card(key).title.to_lowercase()).collect()
    };
    tap(&mut runtime, "library-sort");
    assert_eq!(offered(&runtime), Shelving::ALL.iter().map(|by| by.label()).collect::<Vec<_>>());
    pick(&mut runtime, "Alphabetical");
    settle(&mut runtime);
    assert!(names(&runtime).is_sorted() && names(&runtime).len() > 5, "{:?}", names(&runtime));
    assert_eq!(runtime.state.settings.shelving, Shelving::Name);
    // What is pinned stands before that all the same.
    arrives(&mut runtime, |state| state.library.pinned = vec!["spotify:playlist:4".into(), "spotify:playlist:1".into()]);
    assert_eq!(listed(&runtime)[..2], ["playlist-4", "playlist-1"]);
}

#[test]
fn a_playlist_is_made_right_there() {
    let mut runtime = open(SIZE, 1.0);
    log(&mut runtime);
    turn(&mut runtime, "library-new");
    key(&mut runtime, Key::Text("  Rainy days ".into()));
    key(&mut runtime, Key::Enter);
    settle(&mut runtime);
    assert_eq!(log(&mut runtime), [Intent::Library(Action::Create { name: "Rainy days".into(), song: None })]);
    assert!(runtime.find("library-name").is_none() && says(&runtime, "Rainy days"));
    assert_eq!(listed(&runtime)[0], "playlist-0");
    assert_eq!(runtime.state.library.playlists.ready().unwrap()[0].title, "Rainy days");
    // Thought better of, nothing is made.
    turn(&mut runtime, "library-new");
    key(&mut runtime, Key::Text("Never".into()));
    turn(&mut runtime, "library-close");
    assert_eq!(log(&mut runtime), []);
    assert!(runtime.find("library-name").is_none());
}

/// The strip has no line of its own to say so in.
#[test]
fn folded_it_shows_what_plays_on_the_cover() {
    let mut runtime = open(SIZE, 1.0);
    runtime.update(|app, _| {
        app.settings.sidebar_folded = true;
        app.player.context = Some("spotify:playlist:2".into());
        app.player.transport.playback = Playback::Playing;
    });
    for _ in 0..60 {
        runtime.frame(FRAME);
    }
    let ([x, y, w, _], [left, top, wide, _]) = (rect(&runtime, "playlist-2-play-bars"), rect(&runtime, "library-side-cover-playlist-2"));
    assert!(close(x, left) && close(y, top) && close(w, wide));
    assert!(runtime.find("playlist-1-play-bars").is_none());
}

/// Dropped where it always was, folded or not.
#[test]
fn a_song_is_kept_by_dropping_it_on_the_strip() {
    let mut runtime = open(SIZE, 1.0);
    runtime.update(|app, _| app.settings.sidebar_folded = true);
    turn(&mut runtime, "playlist-0");
    settle(&mut runtime);
    log(&mut runtime);
    let ([x, y, _, h], [to, down, wide, tall]) = (rect(&runtime, "row-3"), rect(&runtime, "playlist-3"));
    let (from, to) = ((x + 20.0, y + h / 2.0), (to + wide / 2.0, down + tall / 2.0));
    runtime.pointer_down(from.0, from.1);
    for step in 1..=8 {
        let part = step as f32 / 8.0;
        runtime.pointer_move(from.0 + (to.0 - from.0) * part, from.1 + (to.1 - from.1) * part);
        runtime.frame(FRAME);
    }
    runtime.pointer_up(to.0, to.1);
    runtime.frame(FRAME);
    let sent = log(&mut runtime);
    assert!(matches!(&sent[..], [Intent::Library(Action::Add { playlist, .. })] if playlist == "spotify:playlist:3"), "{sent:?}");
}

/// Without a library there is nothing under its name, and the sidebar folds all the same.
#[test]
fn signed_out_it_has_no_library_and_folds() {
    let mut runtime = open(SIZE, 1.0);
    arrives(&mut runtime, |state| (state.library.playlists, state.library.albums) = (Loadable::Idle, Loadable::Idle));
    assert!(!says(&runtime, "Your Library") && runtime.find("library-new").is_none() && runtime.find("library-tools").is_none());
    turn(&mut runtime, "sidebar-fold");
    assert!(runtime.state.settings.sidebar_folded && runtime.find("home-link").is_some());
    // What failed can be asked for again from the strip.
    arrives(&mut runtime, |state| state.library.playlists = Loadable::Failed("Spotify returned HTTP 500. Try again.".into()));
    log(&mut runtime);
    tap(&mut runtime, "playlists-again");
    assert_eq!(log(&mut runtime), [Intent::LoadLibrary]);
}

/// By its place among what is in the picture it was another thing at each step of the picture's coming, and blinked.
#[test]
fn the_light_at_the_account_s_picture_stays_as_that_comes() {
    let mut runtime = open(SIZE, 1.0);
    arrives(&mut runtime, |state| state.library.profile.as_mut().expect("the listener").art = Some("late".into()));
    let light = |runtime: &Runtime<Tint>| runtime.presented("account-light").expect("the light");
    let stood = light(&runtime);
    assert_eq!(stood.1, 1.0);
    runtime.state.backend::<Fixture>().expect("the fixture").arrives =
        Some(Box::new(|state| state.art.insert("late".into(), rune::Pixels::from_rgba(2, 2, vec![90; 16]))));
    for frame in 0..30 {
        runtime.frame(FRAME);
        assert_eq!(light(&runtime), stood, "at {frame}");
    }
}

/// The line one types the name in goes once it is done with. Left to itself the keyboard went on to some row below it,
/// with a ring round it, and the next Return opened that.
#[test]
fn a_playlist_that_is_made_leaves_the_keyboard_on_no_other() {
    let mut wrong = Vec::new();
    let ways = [("by Return", None), ("by the button", Some("library-make")), ("not at all", Some("library-close")), ("by nobody", Some("Escape"))];
    for (name, close) in ways {
        for lit in [true, false] {
            let mut runtime = open(SIZE, 1.0);
            settle(&mut runtime);
            if lit {
                runtime.update(|_, tx| tx.focus("library-new", true));
                settle(&mut runtime);
                key(&mut runtime, Key::Enter);
            } else {
                turn(&mut runtime, "library-new");
            }
            key(&mut runtime, Key::Text("Rainy days".into()));
            match close {
                None => key(&mut runtime, Key::Enter),
                Some("Escape") => key(&mut runtime, Key::Escape),
                Some(button) if lit => {
                    runtime.update(move |_, tx| tx.focus(button, true));
                    settle(&mut runtime);
                    key(&mut runtime, Key::Enter);
                }
                Some(button) => turn(&mut runtime, button),
            }
            settle(&mut runtime);
            assert!(runtime.find("library-name").is_none(), "made {name}, it is still open");
            let mut there = (None, false);
            runtime.update(|_, tx| there = (tx.focused().map(str::to_owned), tx.focus_visible()));
            if there.1 && there.0.as_deref() != Some("library-new") {
                wrong.push(format!("made {name}, with the {}: it is on {there:?}", if lit { "keyboard" } else { "mouse" }));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Each has a menu once it has been opened, or signed in to. What the menu's button stood in came with that, and the
/// service that had just been pressed went and faded in anew.
#[test]
fn a_service_stays_as_it_is_as_its_menu_comes_and_goes() {
    let mut runtime = open(SIZE, 1.0);
    settle(&mut runtime);
    for (site, account) in [(youtube::Stage::Unopened, Account::Restoring), (youtube::Stage::Loading, Account::Connected)] {
        runtime.update(move |app, tx| {
            (app.youtube.stage, app.library.account) = (site, Some(account));
            tx.animated();
        });
        runtime.frame(FRAME);
        assert_eq!(services(&runtime), 1.0, "{:?}", runtime.state.library.account);
    }
}
