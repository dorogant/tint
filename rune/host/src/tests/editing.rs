//! Changing the library: what Spotify is asked when songs are liked, added, taken
//! out and moved, what is shown meanwhile, and what is put back when it refuses.

use super::here::{CONNECTED, Deck, chosen, finds, open_gate, song};
use super::pages::{Stored, account, rows};
use super::*;
use crate::account::Live;
use tint_ui::app::Backend;

/// The first row with this song.
fn row(host: &Host, uri: &str, name: &str) -> u64 {
    host.collection(uri).unwrap().entries.iter().find(|entry| entry.track.name == name).expect("a row with that song").id
}

/// Where a row in sight shows its song to be kept. The first time it only asks.
fn tick(host: &mut Host, name: &str) -> Option<Kept> {
    let _ = host.state.saved.get(&song_uri(name));
    host.session.poll(&mut host.state);
    host.state.saved.get(&song_uri(name))
}

/// The changes `list` was asked for, as the method and what came with it.
fn changes(host: &Host, list: &Stored) -> Vec<(String, Value)> {
    let requests = host.spotify.requests.lock().unwrap();
    requests.iter().filter(|request| request.path == list.items() && request.method != "GET").map(|request| (request.method.clone(), request.json())).collect()
}

/// `list` open on its page, with all that was asked for answered.
fn opened(list: &Stored) -> Host {
    let mut host = Host::start(account(&[list], |_| None));
    host.rest();
    host.show(Route::Playlist(list.uri().rsplit(':').next().unwrap().into()));
    host.rest();
    host
}

// MARK: Moving

#[test]
fn a_song_is_moved_by_the_places_spotify_counts_and_the_next_move_counts_on_it() {
    // Spotify's list has an entry the page doesn't.
    let list = Stored::of("Mine", &["One", "", "Two", "Three", "Four"]);
    let mut host = opened(&list);
    let uri = list.uri();
    assert_eq!(rows(&host, &uri), ["One", "Two", "Three", "Four"]);
    let id = row(&host, &uri, "Four");
    host.act(Action::Move { playlist: uri.clone(), id, gap: 1 });
    // Shown at once.
    assert_eq!(rows(&host, &uri), ["One", "Four", "Two", "Three"]);
    let id = row(&host, &uri, "One");
    host.act(Action::Move { playlist: uri.clone(), id, gap: 4 });
    assert_eq!(rows(&host, &uri), ["Four", "Two", "Three", "One"]);
    host.rest();
    assert_eq!(list.songs(), rows(&host, &uri));
    let sent = changes(&host, &list);
    assert_eq!(sent[0], ("PUT".into(), serde_json::json!({ "range_start": 4, "insert_before": 2, "range_length": 1, "snapshot_id": "v0" })));
    // Made on top of the first one, and so in the version that one made.
    assert_eq!((sent.len(), &sent[1].1["snapshot_id"]), (2, &"v1".into()));
    // Asked when the page opened and before the first of them.
    assert_eq!(host.to("GET", &list.path()).len(), 2);
    assert_eq!(host.state.saying(), None);

    // Put down where it was, it hasn't moved.
    let id = row(&host, &uri, "Two");
    host.act(Action::Move { playlist: uri.clone(), id, gap: 2 });
    host.act(Action::Move { playlist: uri, id: 9_999, gap: 0 });
    assert!(host.session.rests());
    assert_eq!(changes(&host, &list).len(), 2);
}

#[test]
fn a_move_spotify_refuses_is_put_back_with_the_ones_made_on_top_of_it() {
    let list = Stored::of("Mine", &["One", "Two", "Three", "Four"]);
    let mut host = opened(&list);
    let uri = list.uri();
    list.refuse(Some(500));
    let id = row(&host, &uri, "One");
    host.act(Action::Move { playlist: uri.clone(), id, gap: 4 });
    host.rest();
    assert_eq!(rows(&host, &uri), ["One", "Two", "Three", "Four"]);
    assert_eq!(host.state.saying(), Some("The playlist wasn't changed. Spotify returned HTTP 500. Try again."));
    // It goes back to where it was without the list being read.
    assert_eq!(host.to("GET", &list.items()).len(), 1);

    host.act(Action::Move { playlist: uri.clone(), id, gap: 2 });
    host.act(Action::Move { playlist: uri.clone(), id, gap: 4 });
    host.rest();
    // The second counted places the first never made.
    assert_eq!(changes(&host, &list).len(), 2);
    assert_eq!(rows(&host, &uri), list.songs());

    list.refuse(None);
    let id = row(&host, &uri, "One");
    host.act(Action::Move { playlist: uri.clone(), id, gap: 4 });
    host.rest();
    assert_eq!(rows(&host, &uri), ["Two", "Three", "Four", "One"]);
    assert_eq!(list.songs(), rows(&host, &uri));
}

#[test]
fn nothing_is_moved_in_a_playlist_somebody_has_changed_and_what_they_did_is_shown() {
    let list = Stored::of("Mine", &["One", "Two", "Three"]);
    let mut host = opened(&list);
    let uri = list.uri();
    list.change(|songs| songs.insert(0, Some("New".into())));
    let id = row(&host, &uri, "Three");
    host.act(Action::Move { playlist: uri.clone(), id, gap: 0 });
    assert_eq!(rows(&host, &uri), ["Three", "One", "Two"]);
    host.rest();
    assert_eq!(changes(&host, &list), []);
    assert_eq!(host.state.saying(), Some("This playlist has just been changed somewhere else. Try again."));
    assert_eq!(rows(&host, &uri), ["New", "One", "Two", "Three"]);

    let id = row(&host, &uri, "Three");
    host.act(Action::Move { playlist: uri.clone(), id, gap: 0 });
    host.rest();
    assert_eq!((rows(&host, &uri), changes(&host, &list).len()), (list.songs(), 1));
    assert_eq!(list.songs()[0], "Three");
}

// MARK: Taking out

#[test]
fn a_song_taken_out_is_gone_at_once_in_all_its_copies_and_back_if_spotify_refuses() {
    let list = Stored::of("Mine", &["One", "Two", "One", "Three"]);
    let mut host = opened(&list);
    let uri = list.uri();
    assert_eq!(tick(&mut host, "One"), Some(Kept::Playlist));
    list.refuse(Some(403));
    host.act(Action::Remove { playlist: uri.clone(), song: song_uri("One") });
    assert_eq!(rows(&host, &uri), ["Two", "Three"]);
    host.rest();
    assert_eq!(rows(&host, &uri), list.songs());
    assert_eq!(host.state.saying(), Some("Spotify didn't allow this change to the playlist."));
    assert_eq!(tick(&mut host, "One"), Some(Kept::Playlist));

    list.refuse(None);
    host.act(Action::Remove { playlist: uri.clone(), song: song_uri("One") });
    host.rest();
    assert_eq!((rows(&host, &uri).len(), rows(&host, &uri)), (2, list.songs()));
    assert_eq!(changes(&host, &list)[1], ("DELETE".into(), serde_json::json!({ "items": [{ "uri": song_uri("One") }] })));
    assert_eq!(host.state.saying(), Some("Removed from Mine"));
    // It was in no other place that is known, and whether it is liked is asked only now.
    assert_eq!(tick(&mut host, "One"), None);
    host.state.now += 1.0;
    host.until("it is known to be nowhere", |host| host.state.saved.get(&song_uri("One")) == Some(Kept::Nowhere));
    // Nothing was read again for it, and nothing need be when the page is next opened.
    host.show(Route::Playlist(id("Mine")));
    host.rest();
    assert_eq!(host.to("GET", &list.items()).len(), 1);
}

#[test]
fn a_song_taken_out_of_a_list_that_isnt_all_here_doesnt_make_the_next_page_skip_one() {
    let list = Stored::long("Mine", 130);
    let mut host = opened(&list);
    let uri = list.uri();
    for name in ["Song3", "Song70"] {
        host.act(Action::Remove { playlist: uri.clone(), song: song_uri(name) });
    }
    // The end is in sight meanwhile. Its turn comes when Spotify has made them.
    host.act(Action::More { list: uri.clone(), all: false });
    host.rest();
    assert_eq!(rows(&host, &uri), list.songs());
    assert_eq!(host.to("GET", &list.items())[1].offset(), 98);
}

// MARK: Adding

#[test]
fn a_song_added_to_an_open_playlist_is_at_its_end_and_isnt_added_twice() {
    let list = Stored::of("Mine", &["One", "Two"]);
    let mut host = opened(&list);
    let uri = list.uri();
    // Voyager is known from what was played lately, and Stranger only by its address.
    host.act(Action::Add { playlist: uri.clone(), song: song_uri("Voyager") });
    assert_eq!(rows(&host, &uri), ["One", "Two", "Voyager"]);
    host.rest();
    assert_eq!(host.state.saying(), Some("Added to Mine"));
    assert_eq!(host.state.saved.get(&song_uri("Voyager")), Some(Kept::Playlist));
    host.act(Action::Add { playlist: uri.clone(), song: song_uri("Voyager") });
    assert_eq!(host.state.saying(), Some("Already in Mine"));
    assert_eq!(changes(&host, &list), [("POST".into(), serde_json::json!({ "uris": [song_uri("Voyager")] }))]);
    assert_eq!(host.to("GET", &list.items()).len(), 1);

    host.act(Action::Add { playlist: uri.clone(), song: song_uri("Stranger") });
    assert_eq!(rows(&host, &uri).len(), 3);
    host.rest();
    // It had to be read to know what to show.
    assert_eq!(rows(&host, &uri), ["One", "Two", "Voyager", "Stranger"]);
    assert_eq!((list.songs(), host.to("GET", &list.items()).len()), (rows(&host, &uri), 2));
    // An added song can be moved at once, by the places it left.
    let id = row(&host, &uri, "Stranger");
    host.act(Action::Move { playlist: uri.clone(), id, gap: 0 });
    host.rest();
    assert_eq!((rows(&host, &uri), list.songs()[0].as_str()), (list.songs(), "Stranger"));
}

#[test]
fn a_change_to_a_list_that_is_being_read_waits_for_the_page_and_keeps_its_turn() {
    let list = Stored::of("Mine", &["One", "Two"]);
    let gate = Gate::default();
    let held = gate.clone();
    let mut host = Host::start(account(&[&list], move |request| {
        if request.is("GET", &format!("/v1/playlists/{}/items", id("Mine"))) {
            held.wait();
        }
        None
    }));
    let uri = list.uri();
    host.rest();
    host.show(Route::Playlist(id("Mine")));
    host.act(Action::Add { playlist: uri.clone(), song: song_uri("Voyager") });
    host.act(Action::Remove { playlist: uri.clone(), song: song_uri("One") });
    host.until("the page is asked for", |host| host.to("GET", &list.items()).len() == 1);
    assert_eq!(changes(&host, &list), []);
    gate.open();
    host.rest();
    assert_eq!(changes(&host, &list).iter().map(|(method, _)| method.as_str()).collect::<Vec<_>>(), ["POST", "DELETE"]);
    assert_eq!(rows(&host, &uri), ["Two", "Voyager"]);
    assert_eq!(list.songs(), rows(&host, &uri));
}

#[test]
fn links_dropped_on_a_playlist_are_added_and_other_text_isnt() {
    let list = Stored::of("Mine", &["One"]);
    let mut host = Host::start(account(&[&list], |_| None));
    host.rest();
    let link = |name: &str| format!("https://open.spotify.com/track/{}?si=0123456789abcdef", id(name));
    host.act(Action::AddLinks { playlist: list.uri(), text: "https://example.com/track/42 and nothing else".into() });
    assert_eq!(host.state.saying(), Some("Only links to Spotify songs can be added to a playlist."));
    host.act(Action::AddLinks { playlist: list.uri(), text: format!("{}\n{}\n", link("Two"), link("Three")) });
    host.rest();
    assert_eq!(list.songs(), ["One", "Two", "Three"]);
    assert_eq!((changes(&host, &list).len(), host.state.saying()), (1, Some("Added to Mine")));
    // The one used last is the first in the sidebar.
    assert_eq!(titles(host.state.library.playlists.ready().unwrap())[0], "Mine");
}

/// Spotify takes a hundred at a time. What it took stays, is said and isn't sent again.
#[test]
fn songs_that_were_added_before_the_rest_was_refused_are_there() {
    for open in [true, false] {
        let list = Stored::of("Mine", &["One"]);
        let (items, posts) = (list.items(), AtomicUsize::new(0));
        let mut host = Host::start(account(&[&list], move |request| {
            (request.is("POST", &items) && posts.fetch_add(1, Ordering::SeqCst) == 1).then(|| Reply::status(502)).flatten()
        }));
        host.rest();
        if open {
            host.show(Route::Playlist(id("Mine")));
            host.rest();
        }
        let links: Vec<String> = (1..=150).map(|number| song_uri(&format!("Song{number}"))).collect();
        let drop = |host: &mut Host| {
            host.act(Action::AddLinks { playlist: list.uri(), text: links.join("\n") });
            host.rest();
        };
        drop(&mut host);
        assert_eq!(list.songs().len(), 101);
        assert_eq!(host.state.saying(), Some("Only 100 of 150 songs were added. Spotify returned HTTP 502. Try again."));
        if open {
            assert_eq!(rows(&host, &list.uri()).len(), 100, "read again, a page of it");
            assert_eq!(host.collection(&list.uri()).unwrap().total, Some(101));
        }

        drop(&mut host);
        assert_eq!((list.songs().len(), host.state.saying()), (151, Some("Added to Mine")), "each is in it once");
    }
}

#[test]
fn a_sign_in_from_before_playlists_could_be_changed_is_told_what_to_do() {
    let list = Stored::of("Mine", &["One"]);
    let scope = "user-library-read user-library-modify user-read-playback-state user-modify-playback-state playlist-read-private";
    let nobody: Finder = Arc::new(|_, _, _| Err(Missing::Engine));
    let mut host = Host::allowed(scope, account(&[&list], |_| None), State::default(), nobody, Vault::default());
    host.rest();
    let advice = "Tint needs your permission to change playlists. Connect Spotify again in Settings, under Account.";
    host.act(Action::Add { playlist: list.uri(), song: song_uri("Voyager") });
    assert_eq!(host.state.saying(), Some(advice));
    host.state.say("", false);
    host.act(Action::Create { name: "New".into(), song: Some(song_uri("Voyager")) });
    assert_eq!((host.state.saying(), host.state.library.places.making), (Some(advice), false));
    assert!(host.session.rests());
    assert_eq!(changes(&host, &list), []);
}

// MARK: The sheet

/// The sheet's rows, as each says whether the song is there.
fn places(host: &Host) -> Vec<(&str, Option<bool>)> {
    host.state.library.places.list.iter().map(|place| (place.title.as_str(), place.holds)).collect()
}

#[test]
fn the_sheet_reads_three_playlists_at_a_time_and_none_once_it_is_closed() {
    let lists: Vec<Stored> = ["Ann", "Ben", "Cat", "Dan", "Eve"].iter().map(|name| Stored::of(name, &["One", name])).collect();
    let (gate, reading, most) = (Arc::new(Mutex::new(Gate::default())), Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let (held, now, seen) = (gate.clone(), reading.clone(), most.clone());
    let all: Vec<&Stored> = lists.iter().collect();
    let mut host = Host::start(account(&all, move |request| {
        if !request.path.ends_with("/items") {
            return None;
        }
        seen.fetch_max(now.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
        let gate = held.lock().unwrap().clone();
        gate.wait();
        now.fetch_sub(1, Ordering::SeqCst);
        // One of them can't be read today.
        if request.path.contains("Dan") { Reply::status(500) } else { None }
    }));
    host.rest();
    let asked = |host: &Host| host.lines().iter().filter(|line| line.contains("/items")).count();
    host.act(Action::Locate { song: song_uri("Cat") });
    let titles = ["Liked Songs", "Ann", "Ben", "Cat", "Dan", "Eve"];
    assert_eq!(places(&host).iter().map(|(title, _)| *title).collect::<Vec<_>>(), titles);
    assert!(host.state.library.places.list[1..].iter().all(|place| place.holds.is_none()));
    host.until("three are asked for", |host| asked(host) == 3);

    // Closed: those on their way come in, and no others are asked for.
    host.state.library.places = Default::default();
    gate.lock().unwrap().open();
    host.rest();
    assert_eq!((asked(&host), places(&host).len()), (3, 0));

    // Open again, it knows what it has read.
    *gate.lock().unwrap() = Gate::default();
    host.act(Action::Locate { song: song_uri("Cat") });
    let known: Vec<Option<bool>> = places(&host)[1..].iter().map(|(_, holds)| *holds).collect();
    assert_eq!(known, [Some(false), Some(false), Some(true), None, None]);
    gate.lock().unwrap().open();
    host.rest();
    // What couldn't be read says no: putting the song there works all the same.
    let found = [("Liked Songs", Some(false)), ("Ann", Some(false)), ("Ben", Some(false)), ("Cat", Some(true)), ("Dan", Some(false)), ("Eve", Some(false))];
    assert_eq!(places(&host), found);
    assert_eq!((most.load(Ordering::SeqCst), asked(&host)), (3, 5));
}

#[test]
fn done_puts_a_song_where_it_was_ticked_and_says_so_once() {
    let (one, two) = (Stored::of("One", &["A"]), Stored::of("Two", &["A", "Voyager"]));
    let mut host = Host::start(account(&[&one, &two], |request| {
        // A last song on offer would be asked about before this one.
        if request.is("GET", "/v1/me/tracks") { Reply::json(page(&[], 7, 0, false)) } else { no_history(request) }
    }));
    host.rest();
    host.act(Action::Locate { song: song_uri("Voyager") });
    host.rest();
    let counts: Vec<Option<u32>> = host.state.library.places.list.iter().map(|place| place.count).collect();
    assert_eq!((places(&host), counts), (vec![("Liked Songs", Some(false)), ("One", Some(false)), ("Two", Some(true))], vec![Some(7), Some(1), Some(2)]));

    let song = song_uri("Voyager");
    let everywhere = |kept: bool| vec![(Library::SONGS.to_owned(), kept), (one.uri(), kept), (two.uri(), !kept)];
    host.state.library.places = Default::default();
    host.act(Action::Keep { song: song.clone(), places: everywhere(true) });
    assert_eq!(host.state.saved.get(&song), Some(Kept::Liked));
    host.rest();
    assert_eq!((one.songs(), two.songs()), (vec!["A".into(), "Voyager".into()], vec!["A".into()]));
    assert_eq!(host.to("PUT", "/v1/me/library")[0].param("uris"), Some(song.as_str()));
    assert_eq!(host.state.saying(), Some("Saved 3 changes"));

    // One of them refused is what there is to say, whichever came last.
    two.refuse(Some(500));
    host.act(Action::Keep { song: song.clone(), places: vec![(two.uri(), true), (one.uri(), false)] });
    host.rest();
    assert_eq!((one.songs().len(), two.songs().len()), (1, 1));
    assert_eq!(host.state.saying(), Some("The playlist wasn't changed. Spotify returned HTTP 500. Try again."));
    // A single one is named.
    host.act(Action::Keep { song, places: vec![(Library::SONGS.into(), false)] });
    host.rest();
    assert_eq!(host.state.saying(), Some("Removed from Liked Songs"));
}

#[test]
fn a_playlist_is_made_with_the_song_in_it_and_stands_under_liked_songs() {
    let list = Stored::of("Mine", &["One"]);
    let refuses = Arc::new(Mutex::new(Some("/v1/me/playlists".to_owned())));
    let bad = refuses.clone();
    let mut host = Host::start(account(&[&list], move |request| {
        if request.method != "POST" {
            return None;
        }
        if bad.lock().unwrap().as_deref() == Some(request.path.as_str()) {
            return Reply::status(500);
        }
        match request.path.as_str() {
            "/v1/me/playlists" => Reply::json(playlist(request.json()["name"].as_str().unwrap().trim_start_matches("My ").split(' ').next().unwrap(), "me")),
            path if path.ends_with("/items") => Reply::json(r#"{"snapshot_id":"made"}"#),
            _ => None,
        }
    }));
    host.rest();
    let song = song_uri("Voyager");
    host.act(Action::Locate { song: song.clone() });
    host.rest();
    host.act(Action::Create { name: "Fresh".into(), song: Some(song.clone()) });
    // Pressed twice it is made once.
    host.act(Action::Create { name: "Fresh".into(), song: Some(song.clone()) });
    assert!(host.state.library.places.making);
    host.rest();
    assert_eq!(host.to("POST", "/v1/me/playlists").len(), 1);
    assert_eq!((host.state.library.places.making, places(&host).len()), (false, 2));
    assert_eq!(host.state.saying(), Some("The playlist wasn't changed. Spotify returned HTTP 500. Try again."));

    *refuses.lock().unwrap() = None;
    host.act(Action::Create { name: "Fresh".into(), song: Some(song.clone()) });
    host.rest();
    assert_eq!(host.to("POST", "/v1/me/playlists")[1].json(), serde_json::json!({ "name": "Fresh" }));
    assert_eq!(host.to("POST", &format!("/v1/playlists/{}/items", id("Fresh")))[0].json(), serde_json::json!({ "uris": [song] }));
    assert_eq!(places(&host), [("Liked Songs", Some(false)), ("Fresh", Some(true)), ("Mine", Some(false))]);
    assert_eq!(host.state.library.places.list[1].count, Some(1));
    assert_eq!(titles(host.state.library.playlists.ready().unwrap())[0], "Fresh");
    assert_eq!((host.state.saying(), host.state.saved.get(&song)), (Some("Added to Fresh"), Some(Kept::Playlist)));

    // One that was made but didn't take the song is there without it.
    *refuses.lock().unwrap() = Some(format!("/v1/playlists/{}/items", id("Playlist")));
    host.act(Action::Create { name: "  ".into(), song: Some(song) });
    host.rest();
    assert_eq!(host.to("POST", "/v1/me/playlists")[2].json(), serde_json::json!({ "name": "My Playlist #1" }));
    assert_eq!(places(&host)[1], ("Playlist", Some(false)));
    assert_eq!(host.state.saying(), Some("The playlist wasn't changed. Spotify returned HTTP 500. Try again."));
}

/// From the sidebar there is no song to put in it, and no sheet that waits for it.
#[test]
fn a_playlist_is_made_without_a_song_and_heads_the_library() {
    let list = Stored::of("Mine", &["One"]);
    let mut host = Host::start(account(&[&list], |request| {
        (request.method == "POST" && request.path == "/v1/me/playlists").then(|| Reply::json(playlist("Fresh", "me"))).flatten()
    }));
    host.rest();
    host.act(Action::Create { name: "Fresh".into(), song: None });
    host.rest();
    assert_eq!(host.to("POST", "/v1/me/playlists")[0].json(), serde_json::json!({ "name": "Fresh" }));
    assert!(host.to("POST", &format!("/v1/playlists/{}/items", id("Fresh"))).is_empty(), "something was put in it");
    assert_eq!((host.state.saying(), host.state.library.places.making), (Some("“Fresh” is in your library"), false));
    assert_eq!(titles(host.state.library.playlists.ready().unwrap())[0], "Fresh");
    assert_eq!(host.state.library.used.last(), Some(format!("spotify:playlist:{}", id("Fresh")).as_str()));
}

#[test]
fn a_second_playlist_is_made_while_the_first_is_on_its_way() {
    let mut host = Host::start(account(&[], |request| {
        (request.method == "POST" && request.path == "/v1/me/playlists").then(|| Reply::json(playlist(request.json()["name"].as_str().unwrap(), "me"))).flatten()
    }));
    host.rest();
    for name in ["Fresh", "Later"] {
        host.act(Action::Create { name: name.into(), song: None });
    }
    host.rest();
    assert_eq!(host.to("POST", "/v1/me/playlists").len(), 2);
    assert_eq!(titles(host.state.library.playlists.ready().unwrap())[..2], ["Later", "Fresh"]);
}

// MARK: Ticks

#[test]
fn the_songs_in_sight_are_asked_about_together_and_left_alone_a_while_after_a_refusal() {
    let up = Arc::new(AtomicBool::new(false));
    let serves = up.clone();
    let mut host = Host::start(move |request| {
        if request.path != "/v1/me/library/contains" {
            return no_history(request);
        }
        if !serves.load(Ordering::SeqCst) {
            return Reply::status(500);
        }
        let flags: Vec<&str> = request.param("uris")?.split(',').map(|uri| if uri.ends_with("Two") { "true" } else { "false" }).collect();
        Reply::json(format!("[{}]", flags.join(",")))
    });
    host.until("the library", |host| host.session.rests() && host.settled());
    let songs = songs_of(&["One", "Two", "Three"]);
    let draw = |host: &mut Host| -> Vec<Option<Kept>> {
        let seen = songs.iter().map(|song| host.state.saved.get(song)).collect();
        host.session.poll(&mut host.state);
        seen
    };
    let asked = |host: &Host| -> Vec<String> { host.to("GET", "/v1/me/library/contains").iter().map(|request| request.param("uris").unwrap().to_owned()).collect() };
    assert_eq!(draw(&mut host), [None; 3]);
    // More rows may come into sight in the next moment.
    let due = host.session.wake_at().expect("a time to ask");
    assert!(due > host.state.now && due <= host.state.now + 0.5, "{due}");
    assert!(asked(&host).is_empty());
    host.state.now = due;
    host.until("the first answer", |host| asked(host).len() == 1);
    assert_eq!(asked(&host), [songs.join(",")]);

    // They are drawn again and again meanwhile.
    up.store(true, Ordering::SeqCst);
    host.until("the refusal is heard", |host| host.session.wake_at().is_some_and(|at| at > due));
    for _ in 0..5 {
        host.state.now += 1.0;
        draw(&mut host);
    }
    assert_eq!(asked(&host).len(), 1);
    host.state.now = due + 11.0;
    draw(&mut host);
    host.state.now += 0.5;
    host.until("the ticks", |host| host.state.saved.get(&songs[0]).is_some());
    assert_eq!(draw(&mut host), [Some(Kept::Nowhere), Some(Kept::Liked), Some(Kept::Nowhere)]);
    assert_eq!(asked(&host).len(), 2);
}

#[test]
fn a_refused_like_of_a_song_nobody_had_asked_about_leaves_no_tick_behind() {
    let mut host = Host::start(|request| if request.is("PUT", "/v1/me/library") { Reply::status(500) } else { None });
    host.until("the library", |host| host.session.rests() && host.settled());
    host.send(Intent::SetLiked { uri: song_uri("One"), liked: true });
    assert_eq!(host.state.saved.get(&song_uri("One")), Some(Kept::Liked));
    host.rest();
    assert!(host.state.saying().is_some_and(|words| words.starts_with("Liked Songs wasn't changed.")));
    assert_eq!(tick(&mut host, "One"), Some(Kept::Nowhere));
}

#[test]
fn a_refused_like_leaves_the_count_with_the_like_made_after_it() {
    let calls = AtomicUsize::new(0);
    let mut host = Host::start(account(&[], move |request| {
        if request.is("GET", "/v1/me/tracks") {
            return Reply::json(page(&[], 10, 0, false));
        }
        (request.is("PUT", "/v1/me/library") && calls.fetch_add(1, Ordering::SeqCst) == 0).then(|| Reply::status(500)).flatten()
    }));
    host.rest();
    let count = |host: &mut Host| {
        host.act(Action::Locate { song: song_uri("Other") });
        host.rest();
        host.state.library.places.list[0].count
    };
    assert_eq!(count(&mut host), Some(10));
    for name in ["One", "Two"] {
        host.send(Intent::SetLiked { uri: song_uri(name), liked: true });
    }
    host.rest();
    assert_eq!(count(&mut host), Some(11));
    assert_eq!([host.state.saved.get(&song_uri("One")), host.state.saved.get(&song_uri("Two"))], [Some(Kept::Nowhere), Some(Kept::Liked)]);
}

// MARK: Saved albums

fn album_uri(name: &str) -> String {
    format!("spotify:album:{}", id(name))
}

/// An account with a page for every album, `refused` telling whether it may be changed.
fn shop(refused: Arc<AtomicBool>, listed: Arc<Mutex<Vec<&'static str>>>) -> impl Fn(&Request) -> Option<Reply> + Send + Sync + 'static {
    move |request| {
        if request.path == "/v1/me/library" {
            return if refused.load(Ordering::SeqCst) { Reply::status(500) } else { None };
        }
        if request.is("GET", "/v1/me/albums") {
            let saved = |name: &&str| format!(r#"{{"added_at":"2026-11-01T10:00:00Z","album":{}}}"#, album_ref(name, "DaftPunk"));
            let albums: Vec<String> = listed.lock().unwrap().iter().map(saved).collect();
            return Reply::json(page(&albums, albums.len(), 0, false));
        }
        let name = request.path.strip_prefix("/v1/albums/")?.trim_start_matches('0').to_owned();
        let mut album: Value = serde_json::from_str(&album_ref(&name, "DaftPunk")).unwrap();
        album["tracks"] = serde_json::from_str(&page(&[album_track("Song", "DaftPunk")], 1, 0, false)).unwrap();
        Reply::json(album.to_string())
    }
}

fn saved(host: &Host) -> Vec<&str> {
    titles(host.state.library.albums.ready().unwrap())
}

/// `shop` with the page of Alive open, which isn't saved.
fn at_alive(refused: &Arc<AtomicBool>, listed: &Arc<Mutex<Vec<&'static str>>>) -> Host {
    let mut host = Host::start(shop(refused.clone(), listed.clone()));
    host.until("Home", |host| host.state.library.home.ready().is_some());
    host.show(Route::Album(id("Alive")));
    host.rest();
    assert!(host.collection(&album_uri("Alive")).is_some());
    host
}

#[test]
fn an_album_is_saved_and_taken_out_at_once_on_its_page_the_list_and_home() {
    let (refused, listed) = (Arc::default(), Arc::new(Mutex::new(vec!["Discovery", "Homework"])));
    let mut host = at_alive(&refused, &listed);
    let alive = album_uri("Alive");
    host.act(Action::Save { album: alive.clone(), saved: true });
    // Before Spotify has answered, the newest first as it lists them, and with whose it is.
    assert_eq!(saved(&host), ["Alive", "Discovery", "Homework"]);
    assert_eq!(host.state.library.albums.ready().unwrap()[0].subtitle.as_deref(), Some("DaftPunk"));
    assert_eq!(titles(&host.state.library.home.ready().unwrap().shelves[1].cards), ["Alive", "Homework"]);
    // Pressed again before it was drawn.
    host.act(Action::Save { album: alive.clone(), saved: true });
    host.rest();
    let sent = host.to("PUT", "/v1/me/library");
    assert_eq!((sent.len(), sent[0].param("uris")), (1, Some(alive.as_str())));
    assert_eq!(host.state.saying(), Some("Added to Albums"));
    assert_eq!(saved(&host), ["Alive", "Discovery", "Homework"]);

    for album in ["Alive", "Homework", "Discovery"] {
        host.act(Action::Save { album: album_uri(album), saved: false });
    }
    assert!(saved(&host).is_empty());
    // With none left Home has the playlists there, those that are no tiles.
    assert_eq!(host.state.library.home.ready().unwrap().shelves[1].title, "Playlists");
    host.rest();
    assert_eq!(host.to("DELETE", "/v1/me/library").len(), 3);
    assert_eq!(host.state.saying(), Some("Removed from Albums"));
    // Liked Songs has nothing to do with it, and the long list wasn't read again for any of this.
    assert_eq!(host.to("GET", "/v1/me/albums").len(), 1);
}

#[test]
fn an_album_spotify_refuses_goes_back_to_where_it_was() {
    let (refused, listed) = (Arc::new(AtomicBool::new(true)), Arc::new(Mutex::new(vec!["Discovery", "Homework"])));
    let mut host = at_alive(&refused, &listed);
    host.act(Action::Save { album: album_uri("Alive"), saved: true });
    assert_eq!(saved(&host).len(), 3);
    host.rest();
    assert_eq!(saved(&host), ["Discovery", "Homework"]);
    assert_eq!(host.state.saying(), Some("Your albums weren't changed. Spotify returned HTTP 500. Try again."));
    // In its own place, and not on top as if it had been saved anew.
    host.act(Action::Save { album: album_uri("Homework"), saved: false });
    assert_eq!(saved(&host), ["Discovery"]);
    host.rest();
    assert_eq!(saved(&host), ["Discovery", "Homework"]);
    // Back and forth with none of it taken, it is as Spotify listed it.
    host.act(Action::Save { album: album_uri("Alive"), saved: true });
    host.act(Action::Save { album: album_uri("Alive"), saved: false });
    host.rest();
    assert_eq!(saved(&host), ["Discovery", "Homework"]);
}

#[test]
fn a_new_list_has_the_last_word_but_not_one_asked_for_before_the_change() {
    let (refused, listed) = (Arc::default(), Arc::new(Mutex::new(vec!["Discovery"])));
    let mut host = at_alive(&refused, &listed);
    // The list is on its way as the album is saved, and doesn't have it.
    host.send(Intent::LoadLibrary);
    host.act(Action::Save { album: album_uri("Alive"), saved: true });
    host.until("the list again", |host| host.to("GET", "/v1/me/albums").len() == 2 && host.session.rests() && host.settled());
    assert_eq!(saved(&host), ["Alive", "Discovery"]);
    // It was taken out on a phone since.
    host.send(Intent::LoadLibrary);
    host.until("the list once more", |host| host.to("GET", "/v1/me/albums").len() == 3 && host.session.rests() && host.settled());
    assert_eq!(saved(&host), ["Discovery"]);
}

/// The songs played last came before the list did and put the albums in another order, and that was
/// taken for the list: the album that was just saved was gone until it came.
#[test]
fn a_saved_album_stays_while_the_list_is_on_its_way_and_the_songs_played_last_are_here() {
    let listed = Arc::new(Mutex::new(vec!["Discovery", "Homework"]));
    let (held, gate) = (Arc::new(AtomicBool::new(false)), Gate::default());
    let (shop, holds, waits) = (shop(Arc::default(), listed.clone()), held.clone(), gate.clone());
    let mut host = Host::start(move |request| {
        if holds.load(Ordering::SeqCst) {
            match request.path.as_str() {
                "/v1/me/albums" => waits.wait(),
                "/v1/me/player/recently-played" => {
                    let fresh = played(&track("Fresh", "DaftPunk", "Homework"), Some(("album", album_uri("Homework"))));
                    return Reply::json(page(&[fresh.replace("2026-11-30", "2099-11-30")], 1, 0, false));
                }
                _ => {}
            }
        }
        shop(request)
    });
    host.show(Route::Album(id("Alive")));
    host.rest();
    host.act(Action::Save { album: album_uri("Alive"), saved: true });
    host.rest();
    listed.lock().unwrap().insert(0, "Alive");
    held.store(true, Ordering::SeqCst);
    host.send(Intent::LoadLibrary);
    host.until("the songs played last", |host| saved(host)[0] == "Homework");
    assert_eq!(saved(&host), ["Homework", "Alive", "Discovery"]);
    gate.open();
    host.rest();
    assert!(saved(&host).contains(&"Alive"));
}

#[test]
fn an_album_that_is_opened_goes_first_and_is_there_in_the_next_run() {
    let folder = std::env::temp_dir().join(format!("tint-rune-albums-{}", std::process::id()));
    let nobody = || -> Finder { Arc::new(|_, _, _| Err(Missing::Engine)) };
    let api = || shop(Arc::default(), Arc::new(Mutex::new(vec!["Discovery", "Homework", "Alive"])));
    let vault = Vault::at(folder.clone());
    let mut host = Host::open(api(), State::default(), nobody(), vault.clone());
    host.until("Home", |host| host.state.library.home.ready().is_some());
    assert_eq!(saved(&host), ["Discovery", "Homework", "Alive"]);
    host.state.nav.select(Route::Albums);
    host.show(Route::Albums);
    host.state.nav.push(Route::Album(id("Alive")));
    host.show(Route::Album(id("Alive")));
    host.rest();
    assert_eq!(saved(&host), ["Alive", "Discovery", "Homework"]);
    vault.flush();
    drop(host);

    let vault = Vault::at(folder.clone());
    let mut host = Host::open(api(), State::default(), nobody(), vault.clone());
    host.rest();
    assert_eq!(saved(&host), ["Alive", "Discovery", "Homework"]);
    vault.flush();
    drop(host);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn an_album_played_from_the_list_stays_under_the_pointer_until_the_list_is_left() {
    let shop = shop(Arc::default(), Arc::new(Mutex::new(vec!["Discovery", "Homework"])));
    let plays = Arc::new(AtomicBool::new(false));
    let plays_now = plays.clone();
    let mut host = Host::start(move |request| {
        if !request.is("GET", "/v1/me/player") {
            return shop(request);
        }
        if !plays_now.load(Ordering::SeqCst) {
            return Reply::empty();
        }
        let mut now: Value = serde_json::from_str(&playing(&track("Fresh", "DaftPunk", "Homework"), true, 1_000).unwrap().body).unwrap();
        now["context"] = serde_json::json!({ "type": "album", "uri": album_uri("Homework") });
        Reply::json(now.to_string())
    });
    host.state.nav.select(Route::Albums);
    host.until("the library", |host| host.session.rests() && host.settled() && host.state.library.home.ready().is_some());
    plays.store(true, Ordering::SeqCst);
    host.state.now += 60.0;
    host.until("what plays", |host| host.state.player.track.as_ref().is_some_and(|track| track.name == "Fresh") && host.settled());
    assert_eq!(saved(&host), ["Discovery", "Homework"]);
    host.state.nav.select(Route::Stats);
    assert!(host.session.poll(&mut host.state), "it isn't drawn");
    assert_eq!(saved(&host), ["Homework", "Discovery"]);
}

#[test]
fn an_album_saved_on_a_phone_is_there_when_the_list_is_opened_and_goes_first() {
    let listed = Arc::new(Mutex::new(vec!["Discovery", "Homework"]));
    let mut host = Host::start(shop(Arc::default(), listed.clone()));
    host.rest();
    let asked = |host: &Host| host.to("GET", "/v1/me/albums").len();
    host.state.nav.select(Route::Albums);
    host.show(Route::Albums);
    host.rest();
    assert_eq!(asked(&host), 1, "it has only just been asked for");
    // One small question where nothing has changed.
    host.state.now += 60.0;
    host.show(Route::Albums);
    host.rest();
    assert_eq!((asked(&host), host.to("GET", "/v1/me/albums")[1].param("limit")), (2, Some("1")));
    // Wherever Spotify lists it.
    listed.lock().unwrap().push("Alive");
    host.state.now += 60.0;
    host.show(Route::Albums);
    host.rest();
    assert_eq!((asked(&host), saved(&host).len()), (4, 3));
    assert!(saved(&host).contains(&"Alive"));
    // Taken out again there.
    listed.lock().unwrap().retain(|name| *name != "Homework");
    host.state.now += 60.0;
    host.show(Route::Albums);
    host.rest();
    assert_eq!((asked(&host), saved(&host)), (6, vec!["Discovery", "Alive"]));
}

// MARK: The sidebar

#[test]
fn a_playlist_made_somewhere_else_goes_on_top() {
    let made = Arc::new(AtomicBool::new(false));
    let there = made.clone();
    let mut host = Host::start(move |request| {
        if !request.is("GET", "/v1/me/playlists") {
            return None;
        }
        let mut lists = vec![playlist("Mine", "me"), playlist("Radar", "spotify")];
        if there.load(Ordering::SeqCst) {
            lists.push(playlist("Phone", "me"));
        }
        Reply::json(page(&lists, lists.len(), 0, false))
    });
    host.rest();
    assert_eq!(titles(host.state.library.playlists.ready().unwrap()), ["Mine", "Radar"]);
    made.store(true, Ordering::SeqCst);
    host.send(Intent::LoadLibrary);
    host.rest();
    assert_eq!(titles(host.state.library.playlists.ready().unwrap()), ["Phone", "Mine", "Radar"]);
}

#[test]
fn a_pin_and_when_a_playlist_was_last_played_from_are_there_in_the_next_run() {
    let folder = std::env::temp_dir().join(format!("tint-rune-pins-{}", std::process::id()));
    let nobody = || -> Finder { Arc::new(|_, _, _| Err(Missing::Engine)) };
    let radar = format!("spotify:playlist:{}", id("Radar"));
    let list = |host: &Host| -> Vec<String> { titles(host.state.library.playlists.ready().unwrap()).into_iter().map(str::to_owned).collect() };
    let on = |playing_from: String| {
        move |request: &Request| {
            if !request.is("GET", "/v1/me/player") {
                return None;
            }
            let mut now: Value = serde_json::from_str(&playing(&track("Voyager", "DaftPunk", "Discovery"), true, 1_000).unwrap().body).unwrap();
            now["context"] = serde_json::json!({ "type": "playlist", "uri": playing_from });
            Reply::json(now.to_string())
        }
    };
    let vault = Vault::at(folder.clone());
    let mut host = Host::open(on(radar.clone()), State::default(), nobody(), vault.clone());
    // Spotify's own history has it that Mine was used last.
    host.until("the library and what plays", |host| host.session.rests() && host.state.player.track.is_some());
    assert_eq!(list(&host), ["Radar", "Mine"]);
    host.act(Action::Pin { playlist: radar.clone(), pinned: true });
    assert_eq!(host.state.library.pinned, std::slice::from_ref(&radar));
    vault.flush();
    drop(host);

    let vault = Vault::at(folder.clone());
    let mut host = Host::open(|_| None, State::default(), nobody(), vault.clone());
    assert_eq!(host.state.library.pinned, std::slice::from_ref(&radar));
    host.rest();
    assert_eq!(list(&host), ["Radar", "Mine"]);
    host.act(Action::Pin { playlist: radar, pinned: false });
    assert!(host.state.library.pinned.is_empty());
    vault.flush();
    drop(host);
    let _ = std::fs::remove_dir_all(&folder);
}

// MARK: What plays next

#[test]
fn a_song_is_put_after_the_one_that_plays_wherever_that_is() {
    let refuses = Arc::new(AtomicBool::new(false));
    let bad = refuses.clone();
    let mut host = Host::start(move |request| match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/v1/me/player") => playing(&track("Voyager", "DaftPunk", "Discovery"), true, 30_000),
        ("POST", "/v1/me/player/queue") if bad.load(Ordering::SeqCst) => Reply::status(500),
        _ => None,
    });
    host.until("the device", |host| host.state.player.track.is_some() && host.settled());
    host.state.toolbar.open = Some(ConnectSection::Queue);
    host.until("the queue", |host| host.to("GET", "/v1/me/player/queue").len() == 1 && !host.state.connect.loading);
    host.act(Action::Queue { song: song_uri("Teardrop") });
    host.until("the answer", |host| host.state.saying().is_some());
    assert_eq!(host.state.saying(), Some("Added to the queue"));
    assert_eq!(host.to("POST", "/v1/me/player/queue")[0].line(), format!("POST /v1/me/player/queue?{DESK}&uri={}", song_uri("Teardrop")));
    // The list that is open is asked for again.
    host.until("the queue again", |host| host.to("GET", "/v1/me/player/queue").len() == 2);
    refuses.store(true, Ordering::SeqCst);
    host.act(Action::Queue { song: song_uri("Teardrop") });
    host.until("the refusal", |host| host.state.saying() != Some("Added to the queue"));
    assert!(host.state.saying().unwrap().contains("500"), "{:?}", host.state.saying());

    // Nowhere to put it.
    let mut host = Host::start(|_| None);
    host.until("the first look", Host::settled);
    host.act(Action::Queue { song: song_uri("Teardrop") });
    host.until("the refusal", |host| host.state.saying().is_some());
    assert!(host.state.saying().unwrap().starts_with("No Spotify device is active."), "{:?}", host.state.saying());

    // On this computer.
    let deck = Arc::new(Deck::default());
    let mut host = Host::open(|_| None, chosen(), finds(&deck, Some("key"), Vault::default(), open_gate()), Vault::default());
    host.until("the engine", |host| host.state.engine.stage == tint_ui::model::Stage::Starting && !deck.told.lock().unwrap().is_empty());
    deck.says(CONNECTED);
    host.until("this computer", |host| host.session.plays_here());
    host.send(Intent::Play(Play::Track(song("Voyager"))));
    deck.plays("Voyager");
    host.until("the song", |host| host.state.player.transport.playback == Playback::Playing);
    deck.told();
    host.act(Action::Queue { song: song_uri("Teardrop") });
    assert_eq!((deck.told(), host.state.saying()), (vec![format!("queue {}", song_uri("Teardrop"))], Some("Added to the queue")));
}

// MARK: The end

#[test]
fn a_change_on_its_way_when_the_program_ends_is_waited_for() {
    let list = Stored::of("Mine", &["One"]);
    let gate = Gate::default();
    let held = gate.clone();
    let mut host = Host::start(account(&[&list], move |request| {
        if request.path.ends_with("/items") {
            held.wait();
        }
        None
    }));
    host.rest();
    // The page is still being read when a song is added to it, and one that isn't there taken out.
    host.show(Route::Playlist(id("Mine")));
    host.act(Action::Add { playlist: list.uri(), song: song_uri("Voyager") });
    host.act(Action::Remove { playlist: list.uri(), song: song_uri("One") });
    let end = host.session.unfinished().expect("something to wait for");
    assert_eq!(end.recv_timeout(Duration::from_millis(50)), Err(mpsc::RecvTimeoutError::Timeout));
    gate.open();
    assert_eq!(end.recv_timeout(Duration::from_secs(10)), Err(mpsc::RecvTimeoutError::Disconnected));
    assert_eq!(list.songs(), ["Voyager"]);

    let mut host = opened(&list);
    assert!(host.session.unfinished().is_none());
}

#[test]
fn signing_out_forgets_what_was_known_of_the_songs_and_what_was_typed() {
    let list = Stored::of("Mine", &["One", "Two"]);
    let mut host = opened(&list);
    assert_eq!(tick(&mut host, "One"), Some(Kept::Playlist));
    let Host { spotify: _spotify, session, mut state, .. } = host;
    let mut live = Live::over(session, Vault::default(), waker().0);
    live.send(&mut state, Intent::DisconnectAccount);
    assert_eq!(state.saved.get(&song_uri("One")), None);
    assert!(state.library.collections.is_empty() && state.library.places.list.is_empty());
}
