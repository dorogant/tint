//! The pages of the library, clicked through over the made-up session.

use super::*;
use tint_ui::library::Action;
use tint_ui::model::{Account, ArtId, Card, Collection, CollectionKind, Consent, Entry, Library};
use tint_ui::settings::{Language, Size};
use tint_ui::transport::Command;

const PAGE: &str = "spotify:playlist:1";

/// How much of the element keyed `key` is seen, 0 to 1. Nothing where it isn't.
fn seen(runtime: &Runtime<Tint>, key: &str) -> f32 {
    runtime.presented(key).map_or(0.0, |(_, opacity)| opacity)
}

/// Gives the listener `count` playlists, none of them the study's own.
pub(super) fn many_playlists(runtime: &mut Runtime<Tint>, count: usize) {
    let playlist = |index: usize| Card { uri: format!("spotify:playlist:many{index}"), title: format!("Playlist {index}"), subtitle: None, art: None };
    arrives(runtime, move |state| (state.library.playlists, state.library.albums) = (Loadable::Ready((0..count).map(playlist).collect()), Loadable::Ready(Vec::new())));
    settle(runtime);
}

/// Presses `key` and follows the element keyed `cover` for a second and a half.
pub(super) fn flight(runtime: &mut Runtime<Tint>, key: &str, cover: &str) -> Vec<[f32; 4]> {
    tap(runtime, key);
    let way = |_| {
        let at = rect(runtime, cover);
        runtime.frame(FRAME);
        at
    };
    (0..90).map(way).collect()
}

/// Whether two places are within `reach` points of each other, sizes too.
pub(super) fn near(a: [f32; 4], b: [f32; 4], reach: f32) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() <= reach)
}

/// Puts `data` where the page of the second playlist is looked for, before anything opens it.
fn hold(runtime: &mut Runtime<Tint>, data: Loadable<Collection>) {
    runtime.state.library.collections.insert(PAGE.into(), data);
}

fn refusal() -> String {
    "Spotify returned HTTP 500. Try again.".into()
}

#[test]
fn a_cover_flies_from_its_tile_to_the_page_and_back() {
    let mut runtime = open(SIZE, 1.0);
    let tile = rect(&runtime, "library-tile-cover-1");
    let there = flight(&mut runtime, "tile-1", "library-cover");
    let page = there[89];
    assert!(near(there[0], tile, 40.0), "it set out from {:?}, the tile's is at {tile:?}", there[0]);
    assert!(page[2] > tile[2] * 3.0, "it arrived {} wide", page[2]);
    assert!(there.windows(2).all(|pair| pair[1][2] >= pair[0][2] - 0.5), "it shrank on the way: {there:?}");
    let back = flight(&mut runtime, "back", "library-tile-cover-1");
    assert!(near(back[0], page, 40.0), "it set out from {:?}, the page's is at {page:?}", back[0]);
    assert!(near(back[89], tile, 0.5), "it came back to {:?} and not to {tile:?}", back[89]);
}

/// The top artists are on Home and on Stats, in strips that are alike down to their keys. Their
/// covers once slid from the one to the other, over all that was between them.
#[test]
fn a_cover_flies_only_to_the_page_it_opens() {
    let mut runtime = open(SIZE, 1.0);
    let mut flown = |key: &str| {
        tap(&mut runtime, key);
        let flown = runtime.matched_handovers().len();
        run(&mut runtime, 1.0);
        flown
    };
    for link in ["stats-link", "home-link", "albums-link", "home-link", "songs-link", "stats-link", "back"] {
        assert_eq!(flown(link), 0, "{link}");
    }
    assert_eq!([flown("home-link"), flown("tile-1"), flown("back")], [0, 1, 1]);
    runtime.update(|_, tx| tx.scroll_center("shelf-0"));
    run(&mut runtime, 1.0);
    let artist = rect(&runtime, "shelf-0-card-0-cover");
    let there = flight(&mut runtime, "shelf-0-card-0", "library-cover");
    assert!(near(there[0], artist, 40.0), "it set out from {:?}, the card's is at {artist:?}", there[0]);
    let back = flight(&mut runtime, "back", "shelf-0-card-0-cover");
    assert!(near(back[0], there[89], 40.0) && near(back[89], artist, 0.5), "it came back from {:?} to {:?}", back[0], back[89]);
}

#[test]
fn a_sidebar_row_has_a_cover_while_its_own_is_on_the_page() {
    let mut runtime = open(SIZE, 1.0);
    let row = rect(&runtime, "library-side-cover-playlist-2");
    tap(&mut runtime, "playlist-2");
    // At once, or the row would be seen without one.
    assert!(near(rect(&runtime, "library-side-twin-playlist-2"), row, 1.0) && seen(&runtime, "library-side-twin-playlist-2") > 0.99);
    assert!(near(rect(&runtime, "library-cover"), row, 40.0));
    run(&mut runtime, 1.5);
    let page = rect(&runtime, "library-cover");
    // The next playlist's cover flies out as this one's goes home.
    tap(&mut runtime, "playlist-4");
    assert!(near(rect(&runtime, "library-side-cover-playlist-2"), page, 40.0));
    assert!(runtime.find("library-side-twin-playlist-4").is_some());
    run(&mut runtime, 1.5);
    assert!(near(rect(&runtime, "library-side-cover-playlist-2"), row, 0.5) && near(rect(&runtime, "library-cover"), page, 0.5));
}

#[test]
fn one_plate_travels_between_what_is_chosen_in_the_sidebar() {
    let mut runtime = open(SIZE, 1.0);
    let (from, to) = (rect(&runtime, "home-link"), rect(&runtime, "playlist-3"));
    assert!(near(rect(&runtime, "library-selection"), from, 0.5));
    let way = flight(&mut runtime, "playlist-3", "library-selection");
    let between = way.iter().filter(|at| at[1] > from[1] + 20.0 && at[1] < to[1] - 20.0).count();
    assert!(between > 3, "it was seen on the way {between} times: {way:?}");
    assert!(near(way[89], to, 0.5), "it rests at {:?} and not at {to:?}", way[89]);
}

/// The Mac's "Show all" chooses Saved Albums as a press in the sidebar does.
#[test]
fn show_all_is_the_albums_own_place_in_the_sidebar() {
    let mut runtime = open(SIZE, 1.0);
    runtime.update(|_, tx| tx.scroll_center("shelf-1-all"));
    settle(&mut runtime);
    turn(&mut runtime, "shelf-1-all");
    assert_eq!(runtime.state.nav.current(), &Route::Albums);
    assert_eq!(runtime.state.nav.section(), &Route::Albums, "the sidebar says the listener is elsewhere");
    turn(&mut runtime, "back");
    assert_eq!(runtime.state.nav.current(), &Route::Home);
}

#[test]
fn with_motion_off_a_page_is_simply_there() {
    let mut runtime = open(SIZE, 1.0);
    runtime.state.settings.reduce_motion = true;
    runtime.frame(FRAME);
    let way = flight(&mut runtime, "tile-1", "library-cover");
    assert!(way.iter().all(|at| near(*at, way[89], 0.5)), "it moved: {way:?}");
    let way = flight(&mut runtime, "playlist-3", "library-selection");
    assert!(near(way[1], way[89], 0.5), "the plate travelled: {way:?}");
}

#[test]
fn songs_land_under_a_heading_that_is_there_before_them() {
    let mut runtime = open(SIZE, 1.0);
    hold(&mut runtime, Loadable::Loading);
    turn(&mut runtime, "playlist-1");
    settle(&mut runtime);
    assert!(runtime.find("page-loading").is_some() && runtime.find("tracks").is_none());
    // A playlist starts by its address, so it needn't wait for its songs.
    log(&mut runtime);
    assert!(runtime.find("collection-play").is_some());
    let cover = rect(&runtime, "library-cover");
    arrives(&mut runtime, |state| {
        state.library.collections.insert(PAGE.into(), Loadable::Ready(crate::fixture::playlist(1)));
    });
    // What was there stays as it was, and the songs are seen coming.
    assert!(near(rect(&runtime, "library-cover"), cover, 0.5) && seen(&runtime, "library-cover") > 0.99);
    assert!(seen(&runtime, "tracks") < 0.5, "the songs were simply there");
    settle(&mut runtime);
    assert!(near(rect(&runtime, "library-cover"), cover, 0.5));
    assert!(runtime.find("page-loading").is_none() && seen(&runtime, "row-100") > 0.99);
}

/// The smallest window with the largest text: the cover, and then what the playlist's maker
/// wrote about it, give way to the songs.
#[test]
fn a_low_window_shows_a_song_under_the_heading() {
    let page = |size, text| {
        let mut runtime = open(size, 1.0);
        runtime.update(move |app, _| app.settings.size = text);
        turn(&mut runtime, "tile-0");
        settle(&mut runtime);
        let (cover, row) = (rect(&runtime, "library-cover"), rect(&runtime, "row-0"));
        (runtime.find("collection-about").is_some(), cover, rect(&runtime, "bar")[1] - row[1])
    };
    let (written, cover, song) = page(MIN_SIZE, Size::Large);
    assert!(!written && cover[3] == cover[2] && cover[3] < 190.0, "the cover is {cover:?}");
    assert!(song > 40.0, "{song} points of the first song show");
    // Nothing gives way where there is room for all of it. Windows' Large is smaller than the Mac's.
    let whole = Size::Large.scale().px(200.0);
    let (written, cover, song) = page(SIZE, Size::Large);
    assert!(written && cover[3] == whole && song > 250.0, "the cover is {cover:?}, {song} points of songs show");
}

/// Cut off where its column ends, it ran right into the first letter of the album.
#[test]
fn a_long_title_leaves_air_before_the_album_beside_it() {
    let mut runtime = open(SIZE, 1.0);
    let mut list = crate::fixture::playlist(1);
    list.entries[0].track.name = "Longer than any window is wide, ".repeat(8);
    hold(&mut runtime, Loadable::Ready(list));
    turn(&mut runtime, "playlist-1");
    settle(&mut runtime);
    let ([x, _, w, _], [album, ..]) = (rect(&runtime, "row-100-song"), rect(&runtime, "row-100-album"));
    assert!(album - (x + w) >= 12.0, "the song ends at {}, the album begins at {album}", x + w);
}

#[test]
fn a_page_stands_in_the_light_of_its_cover_once_that_is_here() {
    let mut runtime = open(SIZE, 1.0);
    hold(&mut runtime, Loadable::Ready(Collection { art: Some("late".into()), ..crate::fixture::playlist(1) }));
    turn(&mut runtime, "playlist-1");
    settle(&mut runtime);
    assert!(runtime.find("library-cover").is_some() && runtime.find("collection-band").is_none());
    // It comes from another thread, and is seen coming.
    arrives(&mut runtime, |state| state.art.insert("late".into(), rune::Pixels::from_rgba(2, 2, vec![90; 16])));
    assert!(seen(&runtime, "collection-band") < 0.5, "the light was simply there");
    settle(&mut runtime);
    assert!(seen(&runtime, "collection-band") > 0.99);
    // As wide as the page and a little more, and under the heading, which can still be pressed.
    let ([x, _, w, h], [title, _, wide, tall]) = (rect(&runtime, "collection-band"), rect(&runtime, "collection-heading"));
    assert!(x < title && x + w > title + wide && h > tall);
    log(&mut runtime);
    tap(&mut runtime, "collection-play");
    assert_eq!(log(&mut runtime).len(), 1);
    // What has no picture stands in the light of its own gradient, at once.
    turn(&mut runtime, "playlist-9");
    assert!(seen(&runtime, "collection-band") > 0.99);
}

#[test]
fn home_keeps_its_greeting_through_whatever_comes() {
    let mut runtime = open(SIZE, 1.0);
    let whole = runtime.state.library.home.clone();
    for (data, shows) in [(Loadable::Loading, "page-loading"), (Loadable::Failed(refusal()), "page-remark"), (whole, "home-tiles")] {
        arrives(&mut runtime, move |state| state.library.home = data);
        assert!(seen(&runtime, "home-greeting") > 0.99, "the greeting went when {shows} came");
        settle(&mut runtime);
        assert!(runtime.find(shows).is_some(), "{shows} isn't there");
    }
}

#[test]
fn what_failed_can_be_asked_for_again_where_it_failed() {
    let mut runtime = open(SIZE, 1.0);
    let ask = |runtime: &mut Runtime<Tint>, key: &str| {
        log(runtime);
        tap(runtime, key);
        log(runtime)
    };
    let show = |route| Intent::Show { service: Service::Spotify, route };
    // A page the sidebar knows keeps its heading, and can still be played.
    hold(&mut runtime, Loadable::Failed(refusal()));
    turn(&mut runtime, "playlist-1");
    assert!(runtime.find("collection-heading").is_some() && runtime.find("page-failed").is_none());
    assert_eq!(ask(&mut runtime, "page-again"), [show(Route::Playlist("1".into()))]);
    assert_eq!(ask(&mut runtime, "collection-play"), [Intent::Play(Play::Context { uri: PAGE.into(), shuffled: false })]);
    // One that nothing is known of is all trouble.
    runtime.state.nav.select(Route::Album("99".into()));
    run(&mut runtime, 0.5);
    assert!(runtime.find("page-failed").is_some() && runtime.find("collection-heading").is_none());
    assert_eq!(ask(&mut runtime, "page-again"), [show(Route::Album("99".into()))]);
    // Home, the saved albums and the playlists come together.
    runtime.state.library.albums = Loadable::Failed(refusal());
    turn(&mut runtime, "albums-link");
    assert_eq!(ask(&mut runtime, "page-again"), [Intent::LoadLibrary]);
    arrives(&mut runtime, |state| state.library.playlists = Loadable::Failed(refusal()));
    assert_eq!(ask(&mut runtime, "playlists-again"), [Intent::LoadLibrary]);
    // One way to ask is enough where Home has it.
    arrives(&mut runtime, |state| state.library.home = Loadable::Failed(refusal()));
    turn(&mut runtime, "home-link");
    assert!(runtime.find("playlists-again").is_none());
    assert_eq!(ask(&mut runtime, "page-again"), [Intent::LoadLibrary]);
}

/// Whose library it is can take a while to hear, or not be heard at all while Spotify refuses.
#[test]
fn the_sidebar_says_nobody_is_signed_in_only_when_nobody_is() {
    let mut runtime = open(SIZE, 1.0);
    let name = runtime.state.library.profile.clone();
    let cases = [
        (Account::Connected, name.clone(), "Alex"),
        (Account::Connected, None, "Connected"),
        (Account::Restoring, None, "\u{a0}"),
        (Account::SignedOut(None), None, "Not signed in"),
    ];
    for (account, profile, says) in cases {
        arrives(&mut runtime, move |state| (state.library.account, state.library.profile) = (Some(account), profile));
        run(&mut runtime, 0.5);
        let [left, top, width, height] = rect(&runtime, "service-spotify");
        let inside = |[x, y, _, _]: [f32; 4]| x >= left && x < left + width && y >= top && y < top + height;
        let words: Vec<String> = runtime.elements().iter().filter(|element| inside(element.rect)).filter_map(|element| element.text.as_ref().map(|text| text.to_string())).collect();
        assert!(words.iter().any(|word| word == says), "{says:?} isn't among {words:?}");
    }
}

#[test]
fn a_list_says_why_it_is_short_and_offers_only_what_helps() {
    let page = |entries: bool, note: Option<&str>| {
        let whole = crate::fixture::playlist(1);
        Collection { entries: if entries { whole.entries.clone() } else { Vec::new() }, note: note.map(str::to_owned), ..whole }
    };
    // Spotify lists it to nobody but its owner; it stopped partway; there is nothing in it.
    for (entries, note, again, plays) in [(false, Some("Closed."), false, true), (true, Some("The rest couldn't be loaded."), true, true), (false, None, false, false)] {
        let mut runtime = open(SIZE, 1.0);
        hold(&mut runtime, Loadable::Ready(page(entries, note)));
        turn(&mut runtime, "playlist-1");
        let case = format!("songs {entries}, note {note:?}");
        assert!(runtime.find("collection-note").is_some(), "{case}");
        assert_eq!(runtime.find("tracks").is_some(), entries, "{case}");
        assert_eq!(runtime.find("page-again").is_some(), again, "{case}");
        log(&mut runtime);
        tap(&mut runtime, "collection-play");
        assert_eq!(log(&mut runtime).len(), usize::from(plays), "{case}");
    }
}

/// Spotify tells of its own playlists neither the name nor the songs.
#[test]
fn a_playlist_without_a_name_is_headed_as_one_and_plays() {
    let mut runtime = open(SIZE, 1.0);
    let uri = "spotify:playlist:theirs";
    let nameless = Collection::new(uri, CollectionKind::Playlist, "");
    runtime.state.library.collections.insert(uri.into(), Loadable::Ready(Collection { note: Some("Closed.".into()), ..nameless }));
    runtime.state.nav.select_uri(uri);
    run(&mut runtime, 1.0);
    log(&mut runtime);
    assert!(runtime.find("collection-note").is_some() && runtime.find("page-again").is_none());
    let tree = runtime.accessibility_tree();
    assert!(tree.nodes.iter().any(|(_, node)| [node.label(), node.value()].contains(&Some("Playlist"))), "nothing says what it is");
    tap(&mut runtime, "collection-play");
    assert_eq!(log(&mut runtime), [Intent::Play(Play::Context { uri: uri.into(), shuffled: false })]);
}

/// Windows, Linux and Android read a text out as it is written, whatever name it was given besides.
#[test]
fn a_text_has_no_name_but_its_words_and_a_song_is_told_to_be_explicit() {
    let mut runtime = open(SIZE, 1.0);
    turn(&mut runtime, "playlist-1");
    let (mut told, mut named) = (0, Vec::new());
    for (_, node) in &runtime.accessibility_tree().nodes {
        let text = format!("{:?}", node.role()) == "Label";
        if text && node.label().is_some_and(|name| Some(name) != node.value()) {
            named.push(format!("{:?} is called {:?}", node.value(), node.label()));
        }
        told += usize::from(!text && node.label() == Some("Explicit"));
    }
    assert!(named.is_empty(), "{named:?}");
    assert!(told > 0, "nothing says that a song is explicit");
}

/// Their albums came and their songs didn't.
#[test]
fn an_artist_without_songs_can_be_asked_for_again() {
    let mut runtime = open(SIZE, 1.0);
    runtime.state.nav.select_uri("spotify:artist:1");
    runtime.frame(FRAME);
    let Some(Loadable::Ready(page)) = runtime.state.library.collections.get_mut("spotify:artist:1") else { panic!("no page") };
    (page.entries, page.more, page.note) = (Vec::new(), true, Some("The rest couldn't be loaded.".into()));
    runtime.update(|_, _| {});
    run(&mut runtime, 1.0);
    assert!(runtime.find("collection-releases").is_some());
    log(&mut runtime);
    tap(&mut runtime, "page-again");
    assert_eq!(log(&mut runtime), [Intent::Show { service: Service::Spotify, route: Route::Artist("1".into()) }]);
}

#[test]
fn play_comes_up_under_the_pointer_and_leaves_the_page_alone() {
    let mut runtime = open(SIZE, 1.0);
    log(&mut runtime);
    assert_eq!(seen(&runtime, "tile-play-1"), 0.0);
    let [x, y, w, h] = rect(&runtime, "tile-1");
    runtime.pointer_move(x + w / 2.0, y + h / 2.0);
    run(&mut runtime, 0.5);
    assert!(seen(&runtime, "tile-play-1") > 0.99 && seen(&runtime, "tile-play-2") == 0.0);
    tap(&mut runtime, "tile-play-1");
    assert_eq!(log(&mut runtime), [Intent::Play(Play::Context { uri: PAGE.into(), shuffled: false })]);
    assert_eq!(runtime.state.nav.current(), &Route::Home);
    // A song played lately goes on in the list it was played from.
    tap(&mut runtime, "recent-2");
    let sent = log(&mut runtime);
    let [Intent::Play(Play::InContext { context, track, index: None })] = &sent[..] else { panic!("sent {sent:?}") };
    assert_eq!((context.as_str(), track.uri.as_str()), ("spotify:playlist:0", "spotify:track:2"));
}

#[test]
fn a_playlist_that_heads_the_list_is_seen_going_there() {
    let mut runtime = open(SIZE, 1.0);
    let place = |runtime: &Runtime<Tint>, index: usize| rect(runtime, &format!("library-playlist:spotify:playlist:{index}"));
    let (first, fifth) = (place(&runtime, 0), place(&runtime, 4));
    let tile = |runtime: &Runtime<Tint>| rect(runtime, "library-tile:spotify:playlist:4");
    let (before, head) = (tile(&runtime), rect(&runtime, "library-tile:spotify:playlist:0"));
    arrives(&mut runtime, |state| {
        let Loadable::Ready(playlists) = &mut state.library.playlists else { return };
        playlists[..5].rotate_right(1);
        state.library.used = playlists.iter().map(|card| card.uri.clone()).zip((0..100).rev()).collect();
        let Loadable::Ready(home) = &mut state.library.home else { return };
        home.shortcuts[..5].rotate_right(1);
        home.recent.rotate_right(1);
    });
    assert!(near(place(&runtime, 4), fifth, 30.0) && near(tile(&runtime), before, 40.0), "it jumped");
    // They were all empty plates for a tenth of a second, and their covers and names came again.
    for (cover, name) in [("library-tile-cover", "tile"), ("library-side-cover-playlist", "row"), ("library-recent-cover", "song")] {
        for index in 1..5 {
            assert!(seen(&runtime, &format!("{cover}-{index}")) > 0.99, "{name} {index} lost its cover on the way");
        }
    }
    settle(&mut runtime);
    assert!(near(place(&runtime, 4), first, 0.5) && near(tile(&runtime), head, 0.5));
}

#[test]
fn a_notice_comes_and_goes_without_losing_the_place_on_the_page() {
    let mut runtime = open(SIZE, 1.0);
    let [x, y, w, h] = rect(&runtime, "recent-0");
    runtime.wheel(x + w / 2.0, y + h / 2.0, -240.0);
    settle(&mut runtime);
    // Against the sidebar, which moves down for the notice as the page does.
    let place = |runtime: &Runtime<Tint>| rect(runtime, "recent-0")[1] - rect(runtime, "home-link")[1];
    let before = place(&runtime);
    assert!(before < y - 200.0, "the page didn't scroll");
    arrives(&mut runtime, |state| state.player.notice = Some(Notice::Message(refusal())));
    settle(&mut runtime);
    assert!(runtime.find("notice").is_some() && close(place(&runtime), before));
    tap(&mut runtime, "dismiss-message");
    settle(&mut runtime);
    assert!(runtime.find("notice").is_none() && close(place(&runtime), before));
}

/// Rune forgets how far down a page was once it is gone.
#[test]
fn a_page_gone_back_to_is_where_it_was_left_and_one_opened_anew_at_its_top() {
    let mut runtime = open(SIZE, 1.0);
    let scroll = |runtime: &mut Runtime<Tint>, key: &str, by: f32| {
        let [x, y, w, h] = rect(runtime, key);
        runtime.wheel(x + w / 2.0, y + h / 2.0, by);
        settle(runtime);
    };
    let place = |runtime: &Runtime<Tint>, key: &str| rect(runtime, key)[1];
    let top = place(&runtime, "recent-0");
    scroll(&mut runtime, "recent-0", -240.0);
    let left = place(&runtime, "recent-0");
    assert!(left < top - 200.0, "the page didn't scroll");
    turn(&mut runtime, "albums-link");
    tap(&mut runtime, "back");
    assert!(close(place(&runtime, "recent-0"), left), "it comes from {} to {left}", place(&runtime, "recent-0"));
    settle(&mut runtime);
    assert!(close(place(&runtime, "recent-0"), left));
    // From Now Playing the same.
    turn(&mut runtime, "open-player");
    turn(&mut runtime, "back");
    settle(&mut runtime);
    assert!(close(place(&runtime, "recent-0"), left));
    // Chosen in the sidebar it is a page begun again.
    turn(&mut runtime, "albums-link");
    turn(&mut runtime, "home-link");
    settle(&mut runtime);
    assert!(close(place(&runtime, "recent-0"), top), "it is at {}, its top at {top}", place(&runtime, "recent-0"));

    // A list whose rows are only built as they come into view.
    let at = runtime.state.library.home.ready().unwrap().shortcuts.iter().position(|card| card.uri == Library::SONGS).expect("the study's Home has them");
    turn(&mut runtime, &format!("tile-{at}"));
    settle(&mut runtime);
    scroll(&mut runtime, "row-5000", -6_000.0);
    let row = (5000..5400).find(|index| runtime.find(&format!("row-{index}")).is_some_and(|_| place(&runtime, &format!("row-{index}")) > 300.0));
    let row = format!("row-{}", row.expect("a row in view"));
    let left = place(&runtime, &row);
    turn(&mut runtime, "albums-link");
    turn(&mut runtime, "back");
    settle(&mut runtime);
    assert!(close(place(&runtime, &row), left), "{row} is at {}, and was at {left}", place(&runtime, &row));
}

#[test]
fn a_page_of_a_thousand_albums_builds_the_ones_in_view() {
    let mut runtime = open(SIZE, 1.0);
    let album = |index: usize| Card { uri: format!("spotify:album:{index}"), title: format!("Album {index}"), subtitle: None, art: None };
    runtime.state.library.albums = Loadable::Ready((0..1000).map(album).collect());
    turn(&mut runtime, "albums-link");
    let built = |runtime: &Runtime<Tint>| (0..1000).filter(|index| runtime.find(&format!("album-{index}")).is_some()).collect::<Vec<_>>();
    let first = built(&runtime);
    assert!(first[0] == 0 && first.len() < 80, "{} are built", first.len());
    let [x, y, w, h] = rect(&runtime, "album-0");
    runtime.wheel(x + w / 2.0, y + h / 2.0, -20_000.0);
    settle(&mut runtime);
    let later = built(&runtime);
    assert!(later[0] > 100 && later.len() < 80, "{} are built from {}", later.len(), later[0]);
}

/// They are part of every picture, whatever page stands beside them.
#[test]
fn the_sidebar_builds_the_playlists_near_the_ones_in_view_and_is_where_it_was_left() {
    let mut runtime = open(SIZE, 1.0);
    many_playlists(&mut runtime, 300);
    let built = |runtime: &Runtime<Tint>| (0..300).filter(|index| runtime.find(&format!("playlist-{index}")).is_some()).collect::<Vec<_>>();
    let place = |runtime: &Runtime<Tint>, index: usize| rect(runtime, &format!("playlist-{index}"))[1];
    let first = built(&runtime);
    assert!(first[0] == 0 && first.len() < 40, "{} are built", first.len());
    let (top, step) = (place(&runtime, 0), place(&runtime, 1) - place(&runtime, 0));
    let foot = |runtime: &Runtime<Tint>| rect(runtime, "sidebar")[1] + rect(runtime, "sidebar")[3];
    // By a little at a time no row that comes into view is missing, and by a lot each is where it belongs.
    let [x, _, w, _] = rect(&runtime, "playlist-2");
    let mut down = 0.0;
    for by in [30.0; 40].into_iter().chain([5_000.0, -700.0]) {
        runtime.wheel(x + w / 2.0, 400.0, -by);
        settle(&mut runtime);
        down += by;
        let built = built(&runtime);
        assert!(built.len() < 40, "{} are built", built.len());
        built.iter().for_each(|index| assert!(close(place(&runtime, *index), top - down + *index as f32 * step), "{index} at {down}"));
        let (upper, lower) = (built[0], built[built.len() - 1]);
        assert!(upper == 0 || place(&runtime, upper) < 0.0, "{upper} is the first at {down}");
        assert!(place(&runtime, lower) > foot(&runtime), "{lower} is the last at {down}");
    }

    let chosen = built(&runtime)[built(&runtime).len() / 2];
    let left = place(&runtime, chosen);
    turn(&mut runtime, &format!("playlist-{chosen}"));
    turn(&mut runtime, "open-player");
    assert!(runtime.find("sidebar").is_none());
    turn(&mut runtime, "back");
    assert!(close(place(&runtime, chosen), left), "it was at {left} and is at {}", place(&runtime, chosen));
    settle(&mut runtime);
    assert!(close(place(&runtime, chosen), left) && close(rect(&runtime, "library-selection")[1], left));

    // Played, it goes to the top, which is out of sight, and is seen to leave.
    let row = format!("library-playlist:spotify:playlist:many{chosen}");
    let before = rect(&runtime, &row);
    arrives(&mut runtime, move |state| {
        state.player.context = Some(format!("spotify:playlist:many{chosen}"));
        state.library.used = [(format!("spotify:playlist:many{chosen}"), 1_000)].into_iter().collect();
    });
    assert!(near(rect(&runtime, &row), before, step * 20.0), "it jumped to {:?}", rect(&runtime, &row));
    settle(&mut runtime);
    assert!(close(rect(&runtime, &row)[1], top - down));
}

/// Scrolls the page, or what else is `across`, both ways by so many points a picture, its covers each coming so many
/// pictures `late` after they were asked for. `shown` is the cover, and the song, of what an element with this key is;
/// each has to be there when that is built.
fn has_ready(runtime: &mut Runtime<Tint>, across: f32, by: f32, late: usize, shown: impl Fn(&str) -> Option<(ArtId, Option<String>)>) {
    const BEFORE: usize = 60;
    let there = (250.0 * 14.0 / by) as usize;
    let mut coming = std::collections::VecDeque::from(vec![vec![]; late]);
    for at in 0..BEFORE + there * 8 / 5 {
        if at >= BEFORE {
            runtime.wheel(across, 420.0, if at < BEFORE + there { -by } else { by });
        }
        runtime.frame(FRAME);
        let built: Vec<_> = runtime.elements().iter().filter_map(|element| shown(element.key.as_deref()?)).collect();
        assert!(built.len() > 5, "{} are built", built.len());
        for (art, song) in built.into_iter().filter(|_| at >= BEFORE) {
            assert!(runtime.state.art.side(&art).is_some(), "{} at {at}", art.0);
            assert!(song.is_none_or(|song| runtime.state.saved.get(&song).is_some()), "the tick of {} at {at}", art.0);
        }
        coming.push_back(runtime.state.art.take_wanted());
        for (art, side) in coming.pop_front().unwrap_or_default() {
            // Asked for once more while it was on its way.
            if runtime.state.art.side(&art) == Some(side) {
                continue;
            }
            let news = runtime.state.art.insert_sized(art, rune::Pixels::from_rgba(1, 1, vec![90; 4]), side);
            // One that comes after the list was turned round has lost its place, and may cost a build.
            assert!(at < BEFORE || late > 1 || !news, "a view is built for it at {at}");
        }
    }
}

/// Each that came after its row was built was a build of the whole page: 190 of 600 pictures of a playlist
/// scrolled by 12 points each had one, and 117 have.
#[test]
fn a_page_that_is_scrolled_has_the_covers_and_ticks_ready_that_come_next() {
    let art = |index: usize| ArtId::from(format!("made-{index}"));
    let song = |index: usize| format!("spotify:track:made{index}");
    let mut runtime = open(SIZE, 1.0);
    let mut list = crate::fixture::playlist(1);
    let known: Vec<_> = list.entries.iter().map(|entry| entry.track.clone()).collect();
    let entry = |index: usize| Entry::new(index as u64, tint_ui::model::Track { uri: song(index), art: Some(art(index)), ..known[index % known.len()].clone() });
    (list.entries, list.revision) = ((0..300).map(entry).collect(), 77);
    hold(&mut runtime, Loadable::Ready(list));
    runtime.update(|app, _| app.nav.select(Route::Playlist("1".into())));
    has_ready(&mut runtime, 800.0, 14.0, 1, |key| {
        let index = key.strip_prefix("row-")?.parse().ok()?;
        Some((art(index), Some(song(index))))
    });

    let mut runtime = open(SIZE, 1.0);
    let album = move |index: usize| Card { uri: format!("spotify:album:made{index}"), title: format!("Album {index}"), subtitle: None, art: Some(art(index)) };
    arrives(&mut runtime, move |state| state.library.albums = Loadable::Ready((0..300).map(album).collect()));
    runtime.update(|app, _| app.nav.select(Route::Albums));
    has_ready(&mut runtime, 800.0, 14.0, 1, |key| Some((art(key.strip_prefix("album-")?.parse().ok()?), None)));
}

/// On Windows not one cover was whole for half a second when eighty playlists were flung through: each had begun to
/// come as its row did, and the row was gone before it was there.
#[test]
fn a_sidebar_that_is_flung_has_the_covers_of_what_comes_ready() {
    let art = |index: usize| ArtId::from(format!("made-{index}"));
    let mut runtime = open(SIZE, 1.0);
    let playlist = move |index: usize| Card { uri: format!("spotify:playlist:many{index}"), title: format!("Playlist {index}"), subtitle: None, art: Some(art(index)) };
    arrives(&mut runtime, move |state| (state.library.playlists, state.library.albums) = (Loadable::Ready((0..300).map(playlist).collect()), Loadable::Ready(Vec::new())));
    settle(&mut runtime);
    has_ready(&mut runtime, 100.0, 85.0, 4, |key| Some((art(key.strip_prefix("playlist-")?.parse().ok()?), None)));
}

/// The strip on Home has every album that was saved, which may be hundreds.

#[test]
fn a_long_strip_builds_the_cards_near_the_ones_in_view_and_a_cover_finds_its_way_back_to_it() {
    let mut runtime = open(SIZE, 1.0);
    let Loadable::Ready(home) = &mut runtime.state.library.home else { panic!("no Home") };
    let known = home.shelves[1].cards.clone();
    home.shelves[1].cards = known.iter().cycle().take(300).cloned().collect();
    runtime.update(|_, tx| tx.scroll_center("shelf-1"));
    settle(&mut runtime);
    let built = |runtime: &Runtime<Tint>| (0..300).filter(|index| runtime.find(&format!("shelf-1-card-{index}")).is_some()).collect::<Vec<_>>();
    let first = built(&runtime);
    assert!(first[0] == 0 && first.len() < 25, "{} are built", first.len());
    for _ in 0..8 {
        tap(&mut runtime, "shelf-1-on");
        settle(&mut runtime);
    }
    let later = built(&runtime);
    assert!(later[0] > 10 && later.len() < 30, "{} are built from {}", later.len(), later[0]);

    let [left, _, width, _] = rect(&runtime, "shelf-1");
    let card = later.into_iter().find(|index| rect(&runtime, &format!("shelf-1-card-{index}"))[0] > left + width / 2.0);
    let card = format!("shelf-1-card-{}", card.expect("a card in the right half"));
    let cover = format!("{card}-cover");
    let place = rect(&runtime, &cover);
    let there = flight(&mut runtime, &card, "library-cover");
    assert!(near(there[0], place, 40.0), "it set out from {:?}, the card's is at {place:?}", there[0]);
    let back = flight(&mut runtime, "back", &cover);
    assert!(near(back[0], there[89], 40.0), "it set out from {:?}, the page's is at {:?}", back[0], there[89]);
    assert!(near(back[89], place, 0.5), "it came back to {:?} and not to {place:?}", back[89]);
}

#[test]
fn liked_songs_open_from_their_tile_as_their_own_page() {
    let mut runtime = open(SIZE, 1.0);
    let at = runtime.state.library.home.ready().unwrap().shortcuts.iter().position(|card| card.uri == Library::SONGS).expect("the study's Home has them");
    turn(&mut runtime, &format!("tile-{at}"));
    assert_eq!(runtime.state.nav.current(), &Route::Songs);
    // They are in no playlist a device could be told to play, so the songs themselves are sent.
    log(&mut runtime);
    tap(&mut runtime, "row-5001-number");
    let sent = log(&mut runtime);
    assert!(matches!(&sent[..], [Intent::Play(Play::InContext { context, index: Some(1), .. })] if context == Library::SONGS), "sent {sent:?}");
}

/// A right click offers a card's own way out of a shelf or into the sidebar, and
/// neither where it would change nothing.
#[test]
fn a_card_offers_only_what_can_be_done_with_it() {
    let mut runtime = open(SIZE, 1.0);
    // A playlist from a search that isn't among the listener's own has no row to stand at the top.
    let menu = |runtime: &mut Runtime<Tint>, uri: &str| {
        let uri = uri.to_owned();
        arrives(runtime, move |state| {
            let Loadable::Ready(home) = &mut state.library.home else { return };
            home.shortcuts[0].uri = uri;
        });
        settle(runtime);
        right(runtime, "tile-0");
        let menu = offered(runtime);
        runtime.resolve_popup(None).expect("a menu is open");
        runtime.frame(FRAME);
        menu
    };
    assert_eq!(menu(&mut runtime, "spotify:playlist:1"), ["play", "shuffle", "pin"]);
    assert_eq!(menu(&mut runtime, "spotify:playlist:elsewhere"), ["play", "shuffle"]);
    // One that was pinned while it was listed can still be let go.
    arrives(&mut runtime, |state| state.library.pinned.push("spotify:playlist:elsewhere".into()));
    assert_eq!(menu(&mut runtime, "spotify:playlist:elsewhere"), ["play", "shuffle", "pin"]);
    // An artist can be hidden from the shelf they are on, and from no other place.
    assert_eq!(menu(&mut runtime, "spotify:artist:0"), ["play", "shuffle", "hide"]);
    assert_eq!(menu(&mut runtime, "spotify:artist:elsewhere"), ["play", "shuffle"]);
}

/// What opens a page asks for it while the button is still down, and opens it when that comes up.
#[test]
fn a_press_asks_for_its_page_before_it_opens_it() {
    let ways = [
        ("home-link", "tile-1"),
        ("home-link", "tile-6"),
        ("home-link", "shelf-0-card-0"),
        ("home-link", "playlist-2"),
        ("home-link", "songs-link"),
        ("home-link", "bar-artist-0"),
        ("albums-link", "album-3"),
        ("playlist-1", "spotify:album:2"),
        ("playlist-1", "spotify:artist:2"),
    ];
    for (page, key) in ways {
        let mut runtime = open(SIZE, 1.0);
        turn(&mut runtime, page);
        log(&mut runtime);
        let place = runtime.elements().iter().find(|element| element.key.as_deref() == Some(key)).map(|element| element.rect);
        let [x, y, w, h] = place.unwrap_or_else(|| panic!("no {key} on {page}"));
        runtime.pointer_down(x + w / 2.0, y + h / 2.0);
        runtime.frame(FRAME);
        let asked = log(&mut runtime);
        runtime.pointer_up(x + w / 2.0, y + h / 2.0);
        runtime.frame(FRAME);
        let opened = log(&mut runtime);
        let [Intent::Show { service: Service::Spotify, route }] = &opened[..] else { panic!("{key} opened {opened:?}") };
        assert_eq!(asked, [Intent::Expect(route.clone())], "{key}");
    }
}

/// Wherever what plays can be started from it can be paused, and goes on from there. Until the pointer
/// comes, bars stand there that say it plays.
#[test]
fn what_plays_is_paused_where_it_was_started_and_shows_bars_there() {
    let mut runtime = open(SIZE, 1.0);
    let over = |runtime: &mut Runtime<Tint>, key: &str| {
        let [x, y, w, h] = rect(runtime, key);
        runtime.pointer_move(x + w / 2.0, y + h / 2.0);
        run(runtime, 0.5);
    };
    let pressed = |runtime: &mut Runtime<Tint>, key: &str| {
        log(runtime);
        tap(runtime, key);
        run(runtime, 0.5);
        log(runtime)
    };
    let toggle = [Intent::Transport(Command::TogglePlayPause)];
    for (place, play) in [("shelf-0-card-1", "shelf-0-play-1"), ("tile-1", "tile-play-1")] {
        let bars = format!("{play}-bars");
        // The wheel over the page: down to the shelf, and back up to the tiles.
        runtime.wheel(800.0, 420.0, if play.starts_with("shelf") { -400.0 } else { 1_000.0 });
        run(&mut runtime, 0.6);
        over(&mut runtime, "home-link");
        assert!(runtime.find(&bars).is_none(), "{play} has bars before it plays");
        over(&mut runtime, place);
        let started = pressed(&mut runtime, play);
        assert!(matches!(&started[..], [Intent::Play(Play::Context { .. })]), "{play} sent {started:?}");
        // The pointer is still there: Pause, and no bars.
        assert!(seen(&runtime, play) > 0.99 && seen(&runtime, &bars) < 0.01, "{play} under the pointer");
        over(&mut runtime, "home-link");
        assert!(seen(&runtime, play) < 0.01 && seen(&runtime, &bars) > 0.99, "{play} with the pointer elsewhere");
        assert_eq!(pressed(&mut runtime, play), toggle);
        assert_eq!(runtime.state.player.transport.playback, Playback::Paused);
        assert!(runtime.find(&bars).is_none(), "{play} has bars while it is paused");
        assert_eq!(pressed(&mut runtime, play), toggle);
        assert_eq!(runtime.state.player.transport.playback, Playback::Playing);
    }
    // Its row in the sidebar, where the others have no such button.
    assert!(runtime.find("playlist-2-play").is_none());
    over(&mut runtime, "home-link");
    assert!(seen(&runtime, "playlist-1-play-bars") > 0.99 && seen(&runtime, "playlist-1-play") < 0.01);
    over(&mut runtime, "playlist-1");
    assert!(seen(&runtime, "playlist-1-play-bars") < 0.01 && seen(&runtime, "playlist-1-play") > 0.99);
    assert_eq!(pressed(&mut runtime, "playlist-1-play"), toggle);
    assert_eq!((runtime.state.player.transport.playback, runtime.state.nav.current()), (Playback::Paused, &Route::Home));
    // And a song played lately.
    assert!(matches!(&pressed(&mut runtime, "recent-2")[..], [Intent::Play(Play::InContext { .. })]));
    assert_eq!(pressed(&mut runtime, "recent-2"), toggle);
    assert_eq!(pressed(&mut runtime, "recent-2"), toggle);
}

/// As on Spotify: on the page of what plays the large button pauses it and goes on, and on another's it starts that.
#[test]
fn the_large_button_of_a_page_that_plays_pauses_it_and_goes_on() {
    let mut runtime = open(SIZE, 1.0);
    let pressed = |runtime: &mut Runtime<Tint>| {
        log(runtime);
        tap(runtime, "collection-play");
        run(runtime, 0.4);
        log(runtime)
    };
    let says = |runtime: &Runtime<Tint>| runtime.accessibility_tree().nodes.iter().filter(|(_, node)| node.label() == Some("Pause")).count();
    let toggle = [Intent::Transport(Command::TogglePlayPause)];
    turn(&mut runtime, "playlist-1");
    assert_eq!(pressed(&mut runtime), [Intent::Play(Play::Context { uri: PAGE.into(), shuffled: false })]);
    // The bar's and this one.
    assert_eq!(says(&runtime), 2);
    assert_eq!(pressed(&mut runtime), toggle);
    assert_eq!((runtime.state.player.transport.playback, says(&runtime)), (Playback::Paused, 0));
    assert_eq!(pressed(&mut runtime), toggle);
    assert_eq!(runtime.state.player.transport.playback, Playback::Playing);
    turn(&mut runtime, "playlist-3");
    assert_eq!(says(&runtime), 1);
    assert!(matches!(&pressed(&mut runtime)[..], [Intent::Play(Play::Context { .. })]));
}

/// An album was shuffled on its page, which said nothing of it and had no way back, and every list was from then on.
#[test]
fn shuffle_is_lit_on_the_page_whose_list_it_is_for_and_goes_off_there_or_with_the_list() {
    let mut runtime = open(SIZE, 1.0);
    let pressed = |runtime: &mut Runtime<Tint>, key: &str| {
        log(runtime);
        tap(runtime, key);
        run(runtime, 0.4);
        log(runtime)
    };
    // How many of the two say that they are on: the bar's and the page's.
    let lit = |runtime: &Runtime<Tint>| {
        let on = Some(rune::a11y::Toggled::True);
        runtime.accessibility_tree().nodes.iter().filter(|(_, node)| node.label() == Some("Shuffle") && node.toggled() == on).count()
    };
    let whole = [Intent::Play(Play::Context { uri: PAGE.into(), shuffled: true })];
    let off = [Intent::Transport(Command::Shuffle)];
    turn(&mut runtime, "playlist-1");
    assert_eq!((pressed(&mut runtime, "collection-shuffle"), lit(&runtime)), (whole.to_vec(), 2));
    // The song goes on, and the next ones come in order.
    let song = runtime.state.player.track.clone();
    assert_eq!((pressed(&mut runtime, "collection-shuffle"), lit(&runtime)), (off.to_vec(), 0));
    assert_eq!(runtime.state.player.track, song);
    assert_eq!((pressed(&mut runtime, "collection-shuffle"), lit(&runtime)), (whole.to_vec(), 2));
    // On another page it is that page's to press, and a song there is the end of it.
    turn(&mut runtime, "playlist-3");
    assert_eq!(lit(&runtime), 1);
    let sent = pressed(&mut runtime, "row-302-number");
    assert!(matches!(&sent[..], [Intent::Play(Play::InContext { index: Some(2), .. })]), "sent {sent:?}");
    assert_eq!(lit(&runtime), 0);
    // Turned on at the bar it stays, and each page that plays says so.
    pressed(&mut runtime, "shuffle");
    assert_eq!(lit(&runtime), 2);
    turn(&mut runtime, "playlist-1");
    pressed(&mut runtime, "row-102-number");
    assert_eq!(lit(&runtime), 2);
}

#[test]
fn library_motion_marks_following_without_scaling_the_words_or_waiting_on_keys() {
    let mut runtime = open(SIZE, 1.0);
    runtime.update(|app, _| _ = app.nav.open("spotify:artist:3"));
    settle(&mut runtime);
    tap(&mut runtime, "collection-follow");
    runtime.frame(0.04);
    let (mark, strength) = runtime.presented("follow-check").unwrap();
    assert!(strength > 0.0 && strength < 0.7);
    assert!(seen(&runtime, "Follow") > 0.0 && seen(&runtime, "Following") > 0.0);
    settle(&mut runtime);
    assert!(mark[2] < rect(&runtime, "follow-check")[2]);
    runtime.update(|_, tx| tx.focus("collection-follow", true));
    runtime.frame(FRAME);
    key(&mut runtime, Key::Enter);
    assert_eq!(seen(&runtime, "Follow"), 1.0);
    assert_eq!(seen(&runtime, "follow-check"), 0.0);
}

/// Those the listener follows, by name, and whether they do on each one's own page.
#[test]
fn an_artist_let_go_or_followed_on_their_page_is_gone_from_the_others_or_among_them() {
    let mut runtime = open(SIZE, 1.0);
    let names = |runtime: &Runtime<Tint>| -> Vec<String> { runtime.state.library.artists.ready().unwrap().iter().map(|card| card.title.clone()).collect() };
    let says = |runtime: &Runtime<Tint>, name: &str| {
        let tree = runtime.accessibility_tree();
        tree.nodes.iter().any(|(_, node)| [node.label(), node.value()].contains(&Some(name)))
    };
    turn(&mut runtime, "artists-link");
    assert_eq!((runtime.state.nav.current(), runtime.state.nav.section()), (&Route::Artists, &Route::Artists));
    assert_eq!(names(&runtime), ["City Lights", "Juniper", "Low Season", "Mira Vale", "Neon Choir", "Northline", "The Hours"]);
    assert!(says(&runtime, "7 artists"));
    // The first one there, and their page has their portrait.
    turn(&mut runtime, "followed-0");
    assert_eq!(runtime.state.nav.current(), &Route::Artist("7".into()));
    assert!(says(&runtime, "Following"));
    turn(&mut runtime, "collection-follow");
    assert!(says(&runtime, "Follow") && !says(&runtime, "Following"));
    turn(&mut runtime, "back");
    assert!(names(&runtime).len() == 6 && says(&runtime, "6 artists") && !says(&runtime, "City Lights"));
    // One nobody followed takes their place by name.
    runtime.update(|app, _| _ = app.nav.open("spotify:artist:3"));
    settle(&mut runtime);
    turn(&mut runtime, "collection-follow");
    assert_eq!(names(&runtime)[..2], ["Iris Bloom", "Juniper"]);
    // Only an artist is followed, and nobody while it isn't known.
    runtime.update(|app, _| app.library.following.clear());
    settle(&mut runtime);
    assert!(runtime.find("collection-follow").is_none());
    turn(&mut runtime, "playlist-1");
    assert!(runtime.find("collection-follow").is_none());
}

#[test]
fn the_page_of_artists_says_what_it_waits_for_and_how_to_ask_again() {
    let mut runtime = open(SIZE, 1.0);
    turn(&mut runtime, "artists-link");
    arrives(&mut runtime, |state| state.library.artists = Loadable::Loading);
    assert!(runtime.find("page-loading").is_some());
    arrives(&mut runtime, |state| state.library.artists = Loadable::Failed(refusal()));
    settle(&mut runtime);
    log(&mut runtime);
    tap(&mut runtime, "page-again");
    assert_eq!(log(&mut runtime), [Intent::Library(Action::Artists)]);
    arrives(&mut runtime, |state| state.library.artists = Loadable::Ready(Vec::new()));
    settle(&mut runtime);
    assert!(runtime.find("artists-empty").is_some());
}

/// As with the albums, and two hundred portraits are fewer lines of them.
#[test]
fn a_page_of_a_thousand_artists_builds_the_ones_in_view() {
    let mut runtime = open(SIZE, 1.0);
    let artist = |index: usize| Card { uri: format!("spotify:artist:many{index}"), title: format!("Artist {index}"), subtitle: None, art: None };
    runtime.state.library.artists = Loadable::Ready((0..1000).map(artist).collect());
    turn(&mut runtime, "artists-link");
    let built = |runtime: &Runtime<Tint>| (0..1000).filter(|index| runtime.find(&format!("followed-{index}")).is_some()).collect::<Vec<_>>();
    let first = built(&runtime);
    assert!(first[0] == 0 && first.len() < 120, "{} are built", first.len());
    let [x, y, w, h] = rect(&runtime, "followed-0");
    assert!(close(w, 128.0) && h > w, "a portrait is {w} by {h}");
    runtime.wheel(x + w / 2.0, y + h / 2.0, -10_000.0);
    settle(&mut runtime);
    let later = built(&runtime);
    assert!(later[0] > 100 && later.len() < 120, "{} are built from {}", later.len(), later[0]);
}

/// A sign-in from before Tint could follow anybody: one press asks Spotify, and one leaves it.
#[test]
fn a_page_that_needs_spotifys_word_offers_to_ask_for_it() {
    let mut runtime = open(SIZE, 1.0);
    let artist = "spotify:artist:3";
    runtime.update(move |app, _| {
        app.nav.open(artist);
        app.library.consent = Some(Consent { artist: artist.into(), followed: true, asking: false });
    });
    settle(&mut runtime);
    log(&mut runtime);
    tap(&mut runtime, "consent-allow");
    assert_eq!(log(&mut runtime), [Intent::Library(Action::Allow(true))]);
    settle(&mut runtime);
    // The browser has it now, and can be sent there once more.
    assert!(runtime.state.library.consent.as_ref().is_some_and(|consent| consent.asking));
    tap(&mut runtime, "consent-allow");
    tap(&mut runtime, "consent-back");
    assert_eq!(log(&mut runtime), [Intent::Library(Action::Allow(true)), Intent::Library(Action::Allow(false))]);
    settle(&mut runtime);
    assert!(runtime.find("consent-allow").is_none());
    // On that artist's page and no other.
    runtime.update(move |app, _| {
        app.library.consent = Some(Consent { artist: artist.into(), followed: true, asking: true });
        app.nav.open("spotify:artist:0");
    });
    settle(&mut runtime);
    assert!(runtime.find("consent-allow").is_none());
}

/// Whether they are followed can be known before who they are: from the list of an earlier look, or a quick answer
/// on a slow line. A press would do nothing then, so there is nothing to press.
#[test]
fn an_artist_nobody_knows_by_name_yet_has_no_follow_button() {
    let mut runtime = open(SIZE, 1.0);
    let artist = "spotify:artist:somebody";
    runtime.update(|app, _| _ = app.nav.open("spotify:artist:0"));
    settle(&mut runtime);
    let page = runtime.state.library.collection("spotify:artist:0").ready().cloned().expect("a page");
    runtime.update(move |app, _| {
        app.library.following.insert(artist.into(), false);
        app.library.collections.insert(artist.into(), Loadable::Loading);
        app.nav.open(artist);
    });
    settle(&mut runtime);
    assert!(runtime.find("collection-play").is_some() && runtime.find("collection-follow").is_none());
    runtime.update(move |app, _| {
        app.library.collections.insert(artist.into(), Loadable::Ready(Collection { title: "Somebody".into(), ..page }));
    });
    settle(&mut runtime);
    log(&mut runtime);
    tap(&mut runtime, "collection-follow");
    assert_eq!(log(&mut runtime), [Intent::Library(Action::Follow { artist: artist.into(), followed: true })]);
}

/// Follow says so in words, in both languages, in the narrowest window, at every size and beside a name of any
/// length, and so does what asks for Spotify's permission. Nothing beside it moves with a press.
#[test]
fn follow_is_written_out_and_fits_wherever_it_stands() {
    for (language, words) in [(Language::English, ["Follow", "Following"]), (Language::Ukrainian, ["Стежити", "Ви стежите"])] {
        for &size in Size::ALL {
            let mut runtime = open(MIN_SIZE, 1.0);
            runtime.update(move |app, _| {
                (app.settings.language, app.settings.size) = (language, size);
                app.nav.open("spotify:artist:3");
            });
            settle(&mut runtime);
            runtime.update(|app, _| {
                let Some(Loadable::Ready(page)) = app.library.collections.get_mut("spotify:artist:3") else { panic!("no page") };
                page.title = "The Orchestra of a Small Town and Everybody Who Ever Played in It for a Winter or Two".into();
            });
            settle(&mut runtime);
            let mut before = None;
            for word in words {
                let [x, y, w, h] = rect(&runtime, "collection-follow");
                let text = runtime.elements().into_iter().find(|element| element.text.as_deref() == Some(word)).unwrap_or_else(|| panic!("no {word}"));
                let [left, _, wide, _] = text.rect;
                assert!(!text.text_cut && left > x && left + wide < x + w && x + w < MIN_SIZE.0, "{word} at {size:?}");
                let there = (rect(&runtime, "collection-shuffle"), x, y, w, h);
                assert!(*before.get_or_insert(there) == there, "something moved for {word} at {size:?}");
                turn(&mut runtime, "collection-follow");
            }
            for asking in [false, true] {
                runtime.update(move |app, _| app.library.consent = Some(Consent { artist: "spotify:artist:3".into(), followed: true, asking }));
                settle(&mut runtime);
                let [left, top, wide, high] = rect(&runtime, "consent-remark");
                assert!(left + wide < MIN_SIZE.0, "the note leaves the window at {size:?}");
                for key in ["consent-allow", "consent-back"] {
                    let [x, y, w, h] = rect(&runtime, key);
                    assert!(x >= left && x + w <= left + wide && y >= top && y + h <= top + high, "{key} leaves its note at {size:?}");
                }
                let inside = |rect: [f32; 4]| rect[0] >= left && rect[0] < left + wide && rect[1] >= top && rect[1] < top + high;
                let cut: Vec<_> = runtime.elements().into_iter().filter(|element| element.text_cut && inside(element.rect)).map(|element| element.text).collect();
                assert!(cut.is_empty(), "{cut:?} at {size:?}");
                // The words have room to be read in: a note is no column of single words.
                assert!(high < runtime.state.scale().px(100.0), "the note is {high} tall at {size:?}, {language:?}");
            }
        }
    }
}

/// Covers ran on to the page's edge, a little further than the bar does, and one that scrolled down there
/// showed beside the bar as a sliver, cut off at the bar's foot.
#[test]
fn a_row_of_covers_ends_before_the_bar_does() {
    for &size in Size::ALL {
        let mut runtime = open(SIZE, 1.0);
        runtime.update(|app, _| app.settings.size = size);
        settle(&mut runtime);
        let end = |key: &str| {
            let [left, _, wide, _] = rect(&runtime, key);
            left + wide
        };
        let (bar, line) = (end("bar"), end("shelf-1-on"));
        for row in ["shelf-0", "shelf-1"] {
            assert!(end(row) < bar, "{size:?}: {row} ends at {}, the bar at {bar}", end(row));
            assert!(end(row) > line, "{size:?}: a cover on the page's line is cut");
        }
    }
}
