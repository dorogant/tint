//! Lists that load as far as they are looked at, and lists that Spotify has
//! otherwise by the time they are looked at again.

use super::here::{shown, song};
use super::*;

/// A playlist as Spotify keeps one: it makes every change it is asked for, and each
/// change makes another version of it.
#[derive(Clone)]
pub(super) struct Stored {
    name: String,
    held: Arc<Mutex<Held>>,
}

struct Held {
    /// None for an entry Spotify has no song for any more.
    songs: Vec<Option<String>>,
    /// How many changes there have been.
    version: u32,
    /// The version that is named whoever asks, though there have been changes since.
    named: Option<u32>,
    /// How every change is answered instead of being made.
    refuses: Option<u16>,
}

/// A version as Spotify writes one: the number of changes there have been, in front of twenty bytes that say nothing here.
pub(super) fn version(changes: u32) -> String {
    use base64::Engine;
    base64::prelude::BASE64_STANDARD.encode([changes.to_be_bytes().as_slice(), &[7; 20]].concat())
}

impl Stored {
    /// `songs` in their order. A song without a name is one Spotify hasn't got any more.
    pub(super) fn of(name: &str, songs: &[&str]) -> Stored {
        let songs = songs.iter().map(|song| (!song.is_empty()).then(|| (*song).to_owned())).collect();
        Stored { name: name.into(), held: Arc::new(Mutex::new(Held { songs, version: 0, named: None, refuses: None })) }
    }

    /// Song0, Song1 and so on.
    pub(super) fn long(name: &str, count: usize) -> Stored {
        let songs: Vec<String> = (0..count).map(|place| format!("Song{place}")).collect();
        Stored::of(name, &songs.iter().map(String::as_str).collect::<Vec<_>>())
    }

    pub(super) fn uri(&self) -> String {
        format!("spotify:playlist:{}", id(&self.name))
    }

    pub(super) fn path(&self) -> String {
        format!("/v1/playlists/{}", id(&self.name))
    }

    pub(super) fn items(&self) -> String {
        format!("{}/items", self.path())
    }

    /// The songs it has, by name.
    pub(super) fn songs(&self) -> Vec<String> {
        self.held.lock().unwrap().songs.iter().flatten().cloned().collect()
    }

    /// Somebody changes it on a phone.
    pub(super) fn change(&self, change: impl FnOnce(&mut Vec<Option<String>>)) {
        let mut held = self.held.lock().unwrap();
        change(&mut held.songs);
        held.version += 1;
    }

    pub(super) fn refuse(&self, status: Option<u16>) {
        self.held.lock().unwrap().refuses = status;
    }

    /// From now on it names the version it has now, whatever is changed: on 2026-12-28 Spotify did for half a minute and
    /// more after two changes of three. Its songs and the answer to a change are right at once.
    pub(super) fn trail(&self) {
        let mut held = self.held.lock().unwrap();
        held.named = Some(held.version);
    }

    /// As the account's list of playlists has it.
    fn listed(&self) -> String {
        let held = self.held.lock().unwrap();
        let mut listed: Value = serde_json::from_str(&playlist(&self.name, "me")).unwrap();
        listed["snapshot_id"] = version(held.named.unwrap_or(held.version)).into();
        listed["items"]["total"] = held.songs.len().into();
        listed.to_string()
    }

    pub(super) fn answer(&self, request: &Request) -> Option<Reply> {
        if request.is("GET", &self.path()) {
            if request.param("fields") == Some("snapshot_id") {
                let held = self.held.lock().unwrap();
                return named(held.named.unwrap_or(held.version));
            }
            // By its address: everything about it but its version, which isn't asked for.
            let mut about: Value = serde_json::from_str(&self.listed()).unwrap();
            about.as_object_mut().unwrap().remove("snapshot_id");
            return Reply::json(about.to_string());
        }
        if request.path != self.items() {
            return None;
        }
        let mut held = self.held.lock().unwrap();
        if request.method == "GET" {
            return slice(request, held.songs.len(), 100, |place| match &held.songs[place] {
                Some(song) => format!(r#"{{"added_at":"2026-01-01T00:00:00Z","item":{}}}"#, track(song, "DaftPunk", "Discovery")),
                None => r#"{"added_at":null,"item":null}"#.into(),
            });
        }
        if let Some(status) = held.refuses {
            return Reply::status(status);
        }
        let body = request.json();
        let song = |uri: &Value| uri.as_str().and_then(|uri| uri.strip_prefix("spotify:track:")).unwrap().trim_start_matches('0').to_owned();
        match request.method.as_str() {
            "POST" => held.songs.extend(body["uris"].as_array().unwrap().iter().map(|uri| Some(song(uri)))),
            "DELETE" => {
                let out: Vec<String> = body["items"].as_array().unwrap().iter().map(|item| song(&item["uri"])).collect();
                held.songs.retain(|song| song.as_ref().is_none_or(|song| !out.contains(song)));
            }
            _ => {
                // The places are those of the songs it has now, whatever version comes with them.
                let place = |name: &str| body[name].as_u64().unwrap() as usize;
                let (from, to) = (place("range_start"), place("insert_before"));
                let song = held.songs.remove(from);
                held.songs.insert(if to > from { to - 1 } else { to }, song);
            }
        }
        held.version += 1;
        named(held.version)
    }
}

fn named(changes: u32) -> Option<Reply> {
    Reply::json(format!(r#"{{"snapshot_id":"{}"}}"#, version(changes)))
}

/// An account with these playlists and one of Spotify's, that answers the rest as `also` says.
pub(super) fn account(lists: &[&Stored], also: impl Fn(&Request) -> Option<Reply> + Send + Sync + 'static) -> impl Fn(&Request) -> Option<Reply> + Send + Sync + 'static {
    let lists: Vec<Stored> = lists.iter().map(|list| (*list).clone()).collect();
    move |request| {
        if let Some(reply) = also(request).or_else(|| lists.iter().find_map(|list| list.answer(request))) {
            return Some(reply);
        }
        if request.is("GET", "/v1/me/playlists") {
            let mut all: Vec<String> = lists.iter().map(Stored::listed).collect();
            all.push(playlist("Radar", "spotify"));
            return Reply::json(page(&all, all.len(), 0, false));
        }
        None
    }
}

/// The songs a page shows, by name.
pub(super) fn rows(host: &Host, uri: &str) -> Vec<String> {
    host.collection(uri).map_or(Vec::new(), |page| page.entries.iter().map(|entry| entry.track.name.clone()).collect())
}

fn offsets(host: &Host, path: &str) -> Vec<usize> {
    host.to("GET", path).iter().map(Request::offset).collect()
}

fn more(host: &mut Host, uri: &str, all: bool) {
    host.act(Action::More { list: uri.into(), all });
}

// MARK: What Spotify refuses

/// Spotify refuses some questions for hours and answers the others.
#[test]
fn a_question_that_is_refused_for_hours_takes_no_other_with_it() {
    let list = Stored::of("Mine", &["Voyager"]);
    let mut host = Host::start(account(&[&list], |request| match request.path.as_str() {
        "/v1/me/player/recently-played" | "/v1/search" | "/v1/me/player/queue" => Reply::in_hours(10),
        "/v1/me/player/devices" => devices(&[device("desk", true, false)]),
        _ => None,
    }));
    host.rest();
    let home = host.state.library.home.ready().expect("Home without the songs played last");
    assert!(home.recent.is_empty() && home.shelves.len() == 2);
    host.state.search.field = rune::TextEdit::new("Voyager");
    host.send(Intent::Search(tint_ui::search::Action::Changed));
    host.state.now = host.session.wake_at().expect("the search is due").max(host.state.now + 1.0);
    host.until("the search is refused", |host| host.to("GET", "/v1/search").len() == 1);
    host.state.toolbar.open = Some(ConnectSection::Queue);
    host.send(Intent::RefreshConnect(ConnectSection::Queue));
    host.until("the queue is refused", |host| host.state.connect.error.is_some());
    host.rest();
    host.state.toolbar.open = Some(ConnectSection::Devices);
    host.send(Intent::RefreshConnect(ConnectSection::Devices));
    host.until("the devices all the same", |host| host.state.connect.devices.len() == 1);
    assert_eq!(host.state.connect.error, None);

    host.show(Route::Playlist(id("Mine")));
    host.rest();
    assert_eq!(rows(&host, &list.uri()), ["Voyager"]);
    host.send(Intent::Play(Play::Track(song("Voyager"))));
    host.until("the start", |host| host.to("PUT", "/v1/me/player/play").len() == 1);
    host.rest();
    assert_eq!(host.message(), None);

    // What was refused is not asked for again until then.
    host.send(Intent::LoadLibrary);
    host.rest();
    assert_eq!((host.to("GET", "/v1/me/player/recently-played").len(), host.to("GET", "/v1/me/playlists").len()), (1, 2));
}

/// Which version of a playlist Spotify has is asked when its page is opened and before it is changed. Being
/// refused that for hours says nothing of what plays on another device, which is looked at and paused as before.
fn the_other_device_stays_in_reach(asks: impl Fn(&mut Host, &Stored)) {
    let list = Stored::of("Mine", &["One"]);
    let address = list.path();
    let mut host = Host::start(account(&[&list], move |request| match request.path.as_str() {
        "/v1/me/player" if request.method == "GET" => playing(&track("Voyager", "DaftPunk", "Discovery"), true, 30_000),
        path if path == address => Reply::in_hours(10),
        _ => None,
    }));
    host.until("the song", |host| host.state.player.track.is_some() && host.settled());
    host.rest();
    asks(&mut host, &list);
    assert_eq!((host.to("GET", &list.path()).len(), host.to("GET", "/v1/me/player").len()), (1, 1));

    host.state.now = 6.0;
    host.until("the next look is answered", Host::settled);
    let looks = host.to("GET", "/v1/me/player").len();
    host.send(Intent::Transport(Command::TogglePlayPause));
    host.until("the pause is answered", Host::settled);
    let pauses = host.to("PUT", "/v1/me/player/pause").len();
    assert_eq!((looks, pauses, host.message()), (2, 1, None), "looks, pauses and what is said");

    // Pages and changes keep to the one refusal: it isn't asked for again until then.
    adds(&mut host, &list, "Two");
    opens(&mut host, &list);
    assert_eq!(host.to("GET", &list.path()).len(), 1);
}

fn adds(host: &mut Host, list: &Stored, name: &str) {
    host.act(Action::Add { playlist: list.uri(), song: song_uri(name) });
    host.rest();
    assert_eq!(list.songs().last().unwrap(), name);
}

fn opens(host: &mut Host, list: &Stored) {
    host.show(Route::Playlist(list.uri().rsplit(':').next().unwrap().into()));
    host.rest();
    assert_eq!(rows(host, &list.uri()), list.songs());
}

#[test]
fn a_playlist_opened_while_its_version_is_refused_for_hours_leaves_the_other_device_in_reach() {
    the_other_device_stays_in_reach(opens);
}

#[test]
fn a_playlist_changed_while_its_version_is_refused_for_hours_leaves_the_other_device_in_reach() {
    the_other_device_stays_in_reach(|host, list| adds(host, list, "Three"));
}

// MARK: As far as it is looked at

#[test]
fn a_list_loads_a_page_at_a_time_and_to_its_end_only_while_it_is_looked_through() {
    let list = Stored::long("Mine", 450);
    let (uri, items) = (list.uri(), list.items());
    let mut host = Host::start(account(&[&list], |_| None));
    host.rest();
    host.show(Route::Playlist(id("Mine")));
    host.rest();
    let page = host.collection(&uri).unwrap();
    assert_eq!((page.entries.len(), page.total, page.more, page.loading), (100, Some(450), true, false));

    // A row near the end asks at every build, and one page is on its way at a time.
    more(&mut host, &uri, false);
    more(&mut host, &uri, false);
    assert!(host.collection(&uri).unwrap().loading);
    host.rest();
    assert_eq!((rows(&host, &uri).len(), offsets(&host, &items)), (200, vec![0, 100]));

    // Its field was typed in, and emptied again before the next page was here.
    more(&mut host, &uri, true);
    more(&mut host, &uri, false);
    host.rest();
    assert_eq!(rows(&host, &uri).len(), 300);
    // Typed in again, and the page is left.
    more(&mut host, &uri, true);
    host.show(Route::Home);
    host.rest();
    assert_eq!((rows(&host, &uri).len(), offsets(&host, &items)), (400, vec![0, 100, 200, 300]));
    // Back on it, the search goes on.
    host.show(Route::Playlist(id("Mine")));
    host.rest();
    let page = host.collection(&uri).unwrap();
    assert_eq!((page.entries.len(), page.more, page.loading), (450, false, false));
    assert_eq!(offsets(&host, &items), [0, 100, 200, 300, 400]);
    // Rows are told apart by their ids, whichever page they came with.
    let ids: std::collections::HashSet<u64> = page.entries.iter().map(|entry| entry.id).collect();
    assert_eq!(ids.len(), 450);
}

#[test]
fn a_song_picked_among_the_last_of_liked_songs_that_are_here_waits_for_the_next() {
    let (gate, fails) = (Gate::default(), Arc::new(AtomicBool::new(false)));
    let (held, broken) = (gate.clone(), fails.clone());
    let mut host = Host::start(move |request| match request.path.as_str() {
        "/v1/me/player/devices" => devices(&[device("desk", true, false)]),
        "/v1/me/tracks" if request.offset() == 100 && broken.load(Ordering::SeqCst) => Reply::status(500),
        "/v1/me/tracks" => {
            if request.offset() > 0 {
                held.wait();
            }
            liked(request)
        }
        _ => None,
    });
    host.show(Route::Songs);
    host.until("the first rows", |host| host.collection(Library::SONGS).is_some());
    pick(&mut host, Library::SONGS, 45);
    // It is on the bar at once. The music would run out after five songs, so the next come first.
    assert_eq!((shown(&host), host.state.player.transport.playback), (Some("Liked45"), Playback::Loading));
    host.until("the next are asked for", |host| host.to("GET", "/v1/me/tracks").len() == 2);
    assert!(starts(&host).is_empty());
    gate.open();
    host.until("the start", |host| starts(host).len() == 1);
    assert_eq!((starts(&host)[0].0.len(), starts(&host)[0].1), (100, 45));
    host.until("its answer", |host| host.session.rests() && host.settled());

    // Should they not come, it plays with what is here.
    fails.store(true, Ordering::SeqCst);
    pick(&mut host, Library::SONGS, 95);
    host.until("the second start", |host| starts(host).len() == 2);
    assert_eq!((starts(&host)[1].0.len(), starts(&host)[1].1), (100, 95));
    // With nothing more to come nothing is waited for.
    host.until("its answer", |host| host.session.rests() && host.settled());
    pick(&mut host, Library::SONGS, 99);
    host.until("the third start", |host| starts(host).len() == 3);
    assert_eq!(host.to("GET", "/v1/me/tracks").len(), 3);
}

/// Of a song played from Liked Songs Spotify names a list with another address than Tint's own. Pressed on
/// Home it played alone, and then the music stopped. The page need not have been opened in this run.
#[test]
fn a_song_on_home_that_was_played_from_liked_songs_goes_on_with_them() {
    let refuses = Arc::new(AtomicBool::new(false));
    let away = refuses.clone();
    let account = move |request: &Request| match request.path.as_str() {
        "/v1/me/player/devices" => devices(&[device("desk", true, false)]),
        "/v1/me/player/recently-played" => {
            let from = || Some(("collection", "spotify:user:me:collection".to_owned()));
            let last = [("Liked3", "Discovery"), ("Voyager", "Homework")].map(|(name, album)| played(&track(name, "DaftPunk", album), from()));
            Reply::json(page(&last, 2, 0, false))
        }
        "/v1/me/tracks" if away.load(Ordering::SeqCst) => Reply::status(500),
        "/v1/me/tracks" => liked(request),
        _ => None,
    };
    let resume = |host: &mut Host, name: &str| {
        let recent = host.state.library.home.ready().unwrap().recent.iter().find(|recent| recent.track.name == name).expect("it is on Home").clone();
        let context = recent.context.expect("where it was played from");
        host.send(Intent::Play(Play::InContext { context, track: recent.track, index: None }));
        // It is on the bar at once, whatever has to be asked first.
        assert_eq!((shown(host), host.state.player.transport.playback), (Some(name), Playback::Loading));
        let before = starts(host).len();
        host.until("the start", |host| starts(host).len() > before);
        starts(host).pop().unwrap()
    };
    let mut host = Host::start(account.clone());
    host.until("the library", |host| host.state.library.home.ready().is_some());
    let (songs, at) = resume(&mut host, "Liked3");
    assert_eq!((songs.len(), at, &songs[3]), (50, 3, &song_uri("Liked3")));
    assert_eq!(host.to("GET", "/v1/me/tracks").len(), 1);
    // One that isn't among those that are here goes before them.
    let (songs, at) = resume(&mut host, "Voyager");
    assert_eq!((songs.len(), at, &songs[..2]), (51, 0, &songs_of(&["Voyager", "Liked0"])[..]));
    assert_eq!(host.to("GET", "/v1/me/tracks").len(), 1);

    // Should they not come, it plays all the same.
    refuses.store(true, Ordering::SeqCst);
    let mut host = Host::start(account);
    host.until("the library", |host| host.state.library.home.ready().is_some());
    assert_eq!(resume(&mut host, "Liked3"), (songs_of(&["Liked3"]), 0));
}

/// Spotify takes no place to start at in an artist, and the page that knows their songs hasn't been opened.
#[test]
fn a_song_on_home_that_was_played_from_an_artist_goes_on_with_its_album() {
    let mut host = Host::start(|request| if request.path == "/v1/me/player/devices" { devices(&[device("desk", true, false)]) } else { None });
    host.until("the library", |host| host.state.library.home.ready().is_some());
    let recent = host.state.library.home.ready().unwrap().recent[0].clone();
    assert_eq!(recent.context, Some(format!("spotify:artist:{}", id("AphexTwin"))));
    host.send(Intent::Play(Play::InContext { context: recent.context.unwrap(), track: recent.track, index: None }));
    host.until("the start", |host| host.to("PUT", "/v1/me/player/play").len() == 1);
    let album = format!("spotify:album:{}", id("WindowlickerEP"));
    assert_eq!(host.to("PUT", "/v1/me/player/play")[0].json(), serde_json::json!({ "context_uri": album, "offset": { "uri": song_uri("Windowlicker") } }));
}

/// The page shows the songs a search finds, and the artist plays in an order of Spotify's own. One that isn't on the page
/// played alone.
#[test]
fn a_song_of_an_artist_that_is_not_on_their_page_goes_on_with_its_album_too() {
    let mut host = Host::start(|request| match request.path.as_str() {
        "/v1/me/player/devices" => devices(&[device("desk", true, false)]),
        path if path == format!("/v1/artists/{}", id("AphexTwin")) => Reply::json(artist("AphexTwin")),
        "/v1/search" => Reply::json(format!(r#"{{"tracks":{}}}"#, page(&["Xtal", "Film"].map(|name| track(name, "AphexTwin", "Selected")), 2, 0, false))),
        _ => None,
    });
    let uri = format!("spotify:artist:{}", id("AphexTwin"));
    host.show(Route::Artist(id("AphexTwin")));
    host.rest();
    assert_eq!(rows(&host, &uri), ["Xtal", "Film"]);
    let recent = host.state.library.home.ready().unwrap().recent[0].clone();
    host.send(Intent::Play(Play::InContext { context: uri, track: recent.track, index: None }));
    host.until("the start", |host| host.to("PUT", "/v1/me/player/play").len() == 1);
    let album = format!("spotify:album:{}", id("WindowlickerEP"));
    assert_eq!(host.to("PUT", "/v1/me/player/play")[0].json(), serde_json::json!({ "context_uri": album, "offset": { "uri": song_uri("Windowlicker") } }));
}

/// A playlist is changed on a phone while its page is open here, or a song is taken out of it here and Spotify has yet to
/// do so. By its place in the list of before, the song that was pressed made way for the one beside it.
#[test]
fn a_song_pressed_in_a_playlist_that_has_changed_since_is_the_one_that_starts() {
    let list = Stored::of("Mine", &["Voyager", "Aerodynamic", "Teardrop", "Angel"]);
    let mut host = Host::start(account(&[&list], |request| if request.path == "/v1/me/player/devices" { devices(&[device("desk", true, false)]) } else { None }));
    host.show(Route::Playlist(id("Mine")));
    host.rest();
    list.change(|songs| drop(songs.remove(0)));
    let page = host.collection(&list.uri()).unwrap().entries.clone();
    for (index, row) in page.iter().enumerate().skip(1) {
        let before = host.to("PUT", "/v1/me/player/play").len();
        host.send(Intent::Play(Play::InContext { context: list.uri(), track: row.track.clone(), index: Some(index) }));
        host.until("the start", |host| host.to("PUT", "/v1/me/player/play").len() > before && host.settled());
        let start = host.to("PUT", "/v1/me/player/play")[before].json();
        assert_eq!(start["context_uri"], list.uri());
        let there = |place: u64| list.songs().get(place as usize).map(|name| song_uri(name));
        let plays = start["offset"]["uri"].as_str().map(str::to_owned).or_else(|| there(start["offset"]["position"].as_u64()?));
        assert_eq!(plays.as_ref(), Some(&row.track.uri), "row {index}: {start}");
    }
}

#[test]
fn a_list_in_an_order_of_its_own_starts_as_those_songs() {
    let mut host = Host::start(|request| match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/v1/me/player/devices") => devices(&[device("desk", true, false)]),
        ("GET", "/v1/me/player") => playing(&track("Two", "DaftPunk", "Discovery"), true, 1_000),
        _ => None,
    });
    host.rest();
    let songs = songs_of(&["One", "Two", "Three"]);
    let page = format!("spotify:playlist:{}", id("Mine"));
    host.send(Intent::Play(Play::Among { page: page.clone(), songs: songs.clone(), at: 1, track: song("Two") }));
    host.until("the start", |host| host.to("PUT", "/v1/me/player/play").len() == 1 && host.settled());
    // The page they are from is lit all the same: its button pauses them.
    host.state.now += 1.0;
    host.until("it plays", |host| host.state.player.transport.playback == Playback::Playing && host.settled());
    assert_eq!((shown(&host), host.state.player.plays_from(&page)), (Some("Two"), Some(true)));
    // One that has changed since the row was pressed no longer says where the song is.
    host.send(Intent::Play(Play::Among { page, songs: songs.clone(), at: 0, track: song("Two") }));
    host.until("the second start", |host| host.to("PUT", "/v1/me/player/play").len() == 2);
    let starts: Vec<Value> = host.to("PUT", "/v1/me/player/play").iter().map(Request::json).collect();
    assert_eq!(starts[0], serde_json::json!({ "uris": songs, "offset": { "position": 1 } }));
    assert_eq!(starts[1], serde_json::json!({ "uris": [song_uri("Two")] }));
}

#[test]
fn more_of_an_artists_songs_come_when_they_are_asked_for_until_there_are_no_others() {
    let fails = Arc::new(AtomicBool::new(false));
    let broken = fails.clone();
    let mut host = Host::start(move |request| {
        if request.path == format!("/v1/artists/{}", id("DaftPunk")) {
            return Reply::json(artist("DaftPunk"));
        }
        if request.path != "/v1/search" {
            return None;
        }
        if broken.load(Ordering::SeqCst) {
            return Reply::status(500);
        }
        // Five an answer, and four answers with any.
        let from = request.offset() / 2;
        let found: Vec<String> = (from..(from + 5).min(20)).map(|place| track(&format!("Hit{place}"), "DaftPunk", "Discovery")).collect();
        Reply::json(format!(r#"{{"tracks":{}}}"#, page(&found, 20, request.offset(), false)))
    });
    let uri = format!("spotify:artist:{}", id("DaftPunk"));
    host.show(Route::Artist(id("DaftPunk")));
    host.rest();
    let page = |host: &Host| {
        let page = host.collection(&uri).unwrap();
        (page.entries.len(), page.more, page.loading)
    };
    assert_eq!(page(&host), (10, true, false));

    fails.store(true, Ordering::SeqCst);
    more(&mut host, &uri, false);
    assert_eq!(page(&host), (10, true, true));
    host.rest();
    assert_eq!((page(&host), host.state.saying()), ((10, true, false), Some("Spotify returned HTTP 500. Try again.")));

    fails.store(false, Ordering::SeqCst);
    let revision = host.collection(&uri).unwrap().revision;
    more(&mut host, &uri, false);
    more(&mut host, &uri, false);
    host.rest();
    assert_eq!(page(&host), (20, true, false));
    let entries = &host.collection(&uri).unwrap().entries;
    assert_eq!((entries[0].track.name.as_str(), entries[19].track.name.as_str()), ("Hit0", "Hit19"));
    assert_ne!(entries[0].id, entries[19].id);
    // What the page worked out from its songs is worked out anew.
    assert_ne!(host.collection(&uri).unwrap().revision, revision);
    // The end is where nothing new is found.
    more(&mut host, &uri, false);
    host.rest();
    assert_eq!(page(&host), (20, false, false));
    let asked = host.to("GET", "/v1/search").len();
    more(&mut host, &uri, false);
    assert!(host.session.rests());
    assert_eq!(host.to("GET", "/v1/search").len(), asked);
}

/// An artist of whom search knows so many songs, five an answer, with two albums and a single
/// between them. An album has a popular song on it, one that is on the other as well, one of
/// its own, and one that can't be played.
pub(super) fn discography(request: &Request, popular: usize) -> Option<Reply> {
    let path = request.path.strip_prefix("/v1/")?.replace(['0'], "");
    let album = |name: &str, kind: &str, songs: u32| {
        album_ref(name, "DaftPunk").replacen(r#""album_type":"album""#, &format!(r#""album_type":"{kind}","total_tracks":{songs}"#), 1)
    };
    match path.split('/').collect::<Vec<_>>().as_slice() {
        ["me", "player", "devices"] => devices(&[device("desk", true, false)]),
        ["artists", "DaftPunk"] => Reply::json(artist("DaftPunk")),
        ["artists", "DaftPunk", "albums"] => {
            let all = match request.param("include_groups") {
                Some("album") => vec![album("Homework", "album", 4), album("Discovery", "album", 4)],
                Some("single") => vec![album("Around", "single", 2)],
                _ => Vec::new(),
            };
            Reply::json(page(&all, all.len(), 0, false))
        }
        ["search"] => {
            let from = request.offset() / 2;
            let found: Vec<String> = (from..(from + 5).min(popular)).map(|place| track(&format!("Hit{place}"), "DaftPunk", "Discovery")).collect();
            Reply::json(format!(r#"{{"tracks":{}}}"#, page(&found, popular, request.offset(), false)))
        }
        ["albums", name] => {
            let gone = album_track("Gone", "DaftPunk").replacen('{', r#"{"is_playable":false,"#, 1);
            let songs = [album_track("Hit3", "DaftPunk"), album_track("Both", "DaftPunk"), album_track(&format!("Only{name}"), "DaftPunk"), gone];
            let about = album_ref(name, "DaftPunk");
            Reply::json(format!(r#"{{{},"tracks":{}}}"#, &about[1..about.len() - 1], page(&songs, 4, 0, false)))
        }
        _ => None,
    }
}

pub(super) fn hits(count: usize) -> Vec<String> {
    (0..count).map(|place| song_uri(&format!("Hit{place}"))).collect()
}

/// Opens the artist's page and waits until it is here.
pub(super) fn meet(host: &mut Host) -> String {
    host.show(Route::Artist(id("DaftPunk")));
    host.rest();
    format!("spotify:artist:{}", id("DaftPunk"))
}

/// Presses the song at a place of a page.
pub(super) fn pick(host: &mut Host, uri: &str, index: usize) {
    let track = host.collection(uri).unwrap().entries[index].track.clone();
    host.send(Intent::Play(Play::InContext { context: uri.into(), track, index: Some(index) }));
}

/// The lists that were started, and where in them.
fn starts(host: &Host) -> Vec<(Vec<String>, usize)> {
    let bodies = host.to("PUT", "/v1/me/player/play").into_iter().map(|request| request.json());
    bodies.map(|body| (serde_json::from_value(body["uris"].clone()).unwrap(), body["offset"]["position"].as_u64().unwrap_or(0) as usize)).collect()
}

/// The last of the ten songs an artist's page has at first was the last to play, or was
/// followed by the first again.
#[test]
fn after_the_songs_on_an_artists_page_come_more_of_theirs() {
    let mut host = Host::start(|request| discography(request, 20));
    let uri = meet(&mut host);
    assert_eq!(rows(&host, &uri).len(), 10);
    assert_eq!((host.to("GET", "/v1/search").len(), host.to("GET", &format!("/v1/albums/{}", id("Homework"))).len()), (2, 0));

    pick(&mut host, &uri, 9);
    // It is on the bar at once, and is counted as one song when it starts.
    assert_eq!((shown(&host), host.state.player.transport.playback), (Some("Hit9"), Playback::Loading));
    let generation = host.state.player.generation;
    host.until("the start", |host| starts(host).len() == 1);
    assert_eq!((shown(&host), host.state.player.generation), (Some("Hit9"), generation));
    // The next popular ones first, then what only the two albums have, the albums in their order.
    let all = [hits(20), songs_of(&["Both", "OnlyHomework", "OnlyDiscovery"])].concat();
    assert_eq!(starts(&host), [(all.clone(), 9)]);
    // The page has the popular ones too, for when it is asked to show more, and not the others.
    assert_eq!(rows(&host, &uri).len(), 20);
    let page = host.collection(&uri).unwrap();
    assert_eq!((page.more, page.loading), (true, false));

    // The next song that is picked has enough after it: nothing is waited or asked for.
    host.until("its answer", |host| host.session.rests() && host.settled());
    let asked = host.to("GET", "/v1/search").len();
    assert_eq!(asked, 4);
    pick(&mut host, &uri, 2);
    host.until("the second start", |host| starts(host).len() == 2);
    assert_eq!(starts(&host)[1], (all.clone(), 2));
    assert_eq!(host.to("GET", "/v1/search").len(), asked);

    // Few come after the last. That search has no others takes one more question to know.
    host.until("its answer", |host| host.session.rests() && host.settled());
    pick(&mut host, &uri, 19);
    host.until("the third start", |host| starts(host).len() == 3);
    pick(&mut host, &uri, 18);
    host.until("the fourth start", |host| starts(host).len() == 4);
    assert_eq!(starts(&host)[2..], [(all.clone(), 19), (all, 18)]);
    assert_eq!(host.to("GET", "/v1/search").len(), asked + 2);
    for album in ["Homework", "Discovery"] {
        assert_eq!(host.to("GET", &format!("/v1/albums/{}", id(album))).len(), 1);
    }
    assert!(host.to("GET", &format!("/v1/albums/{}", id("Around"))).is_empty(), "there are albums");
}

#[test]
fn a_song_of_an_artists_plays_with_what_is_here_when_more_wont_come() {
    let fails = Arc::new(AtomicBool::new(false));
    let broken = fails.clone();
    let mut host = Host::start(move |request| {
        let further = request.path.starts_with("/v1/albums/") || (request.path == "/v1/search" && request.offset() >= 20);
        if further && broken.load(Ordering::SeqCst) { Reply::status(500) } else { discography(request, 20) }
    });
    let uri = meet(&mut host);
    fails.store(true, Ordering::SeqCst);
    pick(&mut host, &uri, 9);
    host.until("the start", |host| starts(host).len() == 1);
    assert_eq!(starts(&host), [(hits(10), 9)]);
    host.until("its answer", |host| host.session.rests() && host.settled());
    // It plays, so there is nothing to tell, and the page can still be asked for more.
    assert_eq!((host.state.saying(), host.message()), (None, None));
    let page = host.collection(&uri).unwrap();
    assert_eq!((page.entries.len(), page.more, page.loading), (10, true, false));

    // The next one asks again.
    fails.store(false, Ordering::SeqCst);
    pick(&mut host, &uri, 8);
    host.until("the second start", |host| starts(host).len() == 2);
    assert_eq!(starts(&host)[1], ([hits(20), songs_of(&["Both", "OnlyHomework", "OnlyDiscovery"])].concat(), 8));
}

#[test]
fn a_song_of_an_artists_doesnt_wait_long_for_more_and_not_at_all_once_another_is_picked() {
    let gate = Gate::default();
    let held = gate.clone();
    let mut host = Host::start(move |request| {
        if request.path.starts_with("/v1/albums/") {
            held.wait();
        }
        discography(request, 20)
    });
    let uri = meet(&mut host);
    pick(&mut host, &uri, 9);
    host.until("the first look", |host| !host.to("GET", "/v1/me/player").is_empty());
    host.until("the albums are asked for", |host| host.lines().iter().filter(|line| line.contains("/v1/albums/")).count() == 2);
    // The window is woken for it.
    assert!(host.session.wake_at().is_some_and(|due| due <= 2.0));
    host.state.now = 1.9;
    host.until("a poll", |_| true);
    assert!(starts(&host).is_empty());
    host.state.now = 2.0;
    host.until("the start", |host| starts(host).len() == 1);
    assert_eq!(starts(&host), [(hits(10), 9)]);

    // One more, and before there is an answer a song from somewhere else.
    pick(&mut host, &uri, 5);
    assert_eq!(shown(&host), Some("Hit5"));
    host.send(Intent::Play(Play::Track(song("Teardrop"))));
    host.until("the second start", |host| starts(host).len() == 2);
    gate.open();
    host.until("the late answer", |host| host.session.rests() && host.settled());
    assert_eq!(starts(&host)[1], (songs_of(&["Teardrop"]), 0));
    assert_eq!((starts(&host).len(), shown(&host)), (2, Some("Teardrop")));

    // What came late is there for the next one.
    pick(&mut host, &uri, 9);
    host.until("the third start", |host| starts(host).len() == 3);
    assert_eq!(starts(&host)[2].0.len(), 23);
}

/// The bar shows the song that was picked, so a pause is for that one, though it hasn't started.
#[test]
fn a_pause_reaches_a_song_of_an_artists_that_waits_for_more() {
    let gate = Gate::default();
    let held = gate.clone();
    let mut host = Host::start(move |request| {
        if request.path.starts_with("/v1/albums/") {
            held.wait();
        }
        if request.is("GET", "/v1/me/player") {
            return playing(&track("Voyager", "DaftPunk", "Discovery"), true, 1_000);
        }
        discography(request, 20)
    });
    let uri = meet(&mut host);
    host.until("a song is on", |host| shown(host) == Some("Voyager") && host.settled());
    pick(&mut host, &uri, 9);
    host.send(Intent::Transport(Command::TogglePlayPause));
    assert_eq!((shown(&host), host.state.player.transport.playback), (Some("Hit9"), Playback::Paused));
    gate.open();
    host.until("both are answered", |host| host.session.rests() && host.settled());
    let told: Vec<String> = host.lines().into_iter().filter(|line| line.starts_with("PUT")).collect();
    assert_eq!(told, ["PUT /v1/me/player/play", "PUT /v1/me/player/pause?device_id=desk"]);
    assert_eq!(starts(&host), [(hits(10), 9)]);
}

/// Whoever has made singles only: the longest of them are what is most worth asking for.
#[test]
fn an_artist_without_an_album_goes_on_with_the_longest_singles() {
    let mut host = Host::start(|request| {
        let single = |name: &str, songs: u32| {
            album_ref(name, "DaftPunk").replacen(r#""album_type":"album""#, &format!(r#""album_type":"single","total_tracks":{songs}"#), 1)
        };
        match request.path.strip_suffix("/albums") {
            Some(_) if request.param("include_groups") == Some("single") => Reply::json(page(&[single("New", 1), single("Long", 6), single("Old", 2)], 3, 0, false)),
            Some(_) if request.path.contains("artists") => Reply::json(page(&[], 0, 0, false)),
            _ => discography(request, 10),
        }
    });
    let uri = meet(&mut host);
    pick(&mut host, &uri, 9);
    host.until("the start", |host| starts(host).len() == 1);
    assert_eq!(starts(&host), [([hits(10), songs_of(&["Both", "OnlyLong", "OnlyOld"])].concat(), 9)]);
    host.until("its answer", |host| host.session.rests() && host.settled());
    // That is all there is. It isn't asked for again, though few songs come after this one too.
    let asked = host.lines().iter().filter(|line| line.contains("/v1/albums/") || line.contains("/v1/search")).count();
    pick(&mut host, &uri, 8);
    host.until("the second start", |host| starts(host).len() == 2);
    assert_eq!(host.lines().iter().filter(|line| line.contains("/v1/albums/") || line.contains("/v1/search")).count(), asked);
}

/// The button on the page and a song that is picked may want the next songs at the same time.
#[test]
fn an_artists_next_songs_are_asked_for_once_by_the_button_and_a_picked_song() {
    let gate = Gate::default();
    let held = gate.clone();
    let mut host = Host::start(move |request| {
        if request.path == "/v1/search" && request.offset() >= 20 {
            held.wait();
        }
        discography(request, 40)
    });
    let uri = meet(&mut host);
    more(&mut host, &uri, false);
    pick(&mut host, &uri, 9);
    more(&mut host, &uri, false);
    // The albums are here first, and enough comes after the song with them.
    host.until("the start", |host| starts(host).len() == 1);
    gate.open();
    host.rest();
    assert_eq!((rows(&host, &uri).len(), host.to("GET", "/v1/search").len()), (20, 4));
    assert_eq!(starts(&host), [([hits(10), songs_of(&["Both", "OnlyHomework", "OnlyDiscovery"])].concat(), 9)]);
    // And the other way round: the page says that they are on their way.
    pick(&mut host, &uri, 19);
    assert!(host.collection(&uri).unwrap().loading);
    more(&mut host, &uri, false);
    host.rest();
    assert_eq!((rows(&host, &uri).len(), host.to("GET", "/v1/search").len()), (30, 6));
}

/// Spotify was too busy for the releases of one and for the songs of the other. What is asked for
/// again is what wasn't there, and what was stays up.
#[test]
fn an_artists_page_that_came_in_part_is_asked_for_the_rest() {
    let busy = Arc::new(AtomicBool::new(true));
    let fails = busy.clone();
    let mut host = Host::start(move |request| {
        let name = request.path.strip_prefix("/v1/artists/").unwrap_or_default().trim_start_matches('0');
        let bad = fails.load(Ordering::SeqCst);
        match name.split_once('/').map_or(name, |(name, _)| name) {
            "DaftPunk" | "AphexTwin" if !name.contains('/') => Reply::json(artist(name)),
            "DaftPunk" if bad => Reply::status(500),
            who @ ("DaftPunk" | "AphexTwin") if request.param("include_groups") == Some("album") => Reply::json(page(&[album_ref("Discovery", who)], 1, 0, false)),
            _ if request.path != "/v1/search" => None,
            _ if bad && request.param("q").is_some_and(|words| words.contains("AphexTwin")) => Reply::status(500),
            _ => {
                let by = if request.param("q").is_some_and(|words| words.contains("AphexTwin")) { "AphexTwin" } else { "DaftPunk" };
                Reply::json(format!(r#"{{"tracks":{}}}"#, page(&[track("Hit", by, "Homework")], 1, request.offset(), false)))
            }
        }
    });
    let [bare, songless] = ["DaftPunk", "AphexTwin"].map(|name| (Route::Artist(id(name)), format!("spotify:artist:{}", id(name))));
    // The songs, what they are known for, the albums, and what is said to be missing.
    let page = |host: &Host, uri: &str| {
        let page = host.collection(uri)?;
        let known: Vec<String> = page.releases.popular.iter().map(|release| release.card.title.clone()).collect();
        let refused = page.releases.kinds.iter().filter(|kind| kind.note.is_some() && kind.more).count();
        Some((page.entries.len(), known.join(" "), page.releases.kinds[0].items.len(), refused, page.note.is_some()))
    };
    for (route, _) in [&bare, &songless] {
        host.show(route.clone());
        host.rest();
    }
    assert_eq!(page(&host, &bare.1), Some((1, "Homework".into(), 0, 3, false)));
    assert_eq!(page(&host, &songless.1), Some((0, "Discovery".into(), 1, 0, true)));

    // Asked again in vain, what is there stays.
    let asked = host.lines().len();
    host.show(bare.0.clone());
    assert_eq!(page(&host, &bare.1).unwrap().1, "Homework", "the page emptied");
    host.rest();
    host.show(songless.0.clone());
    // The button that asks can't be pressed twice.
    assert!(host.collection(&songless.1).unwrap().loading);
    host.rest();
    assert!(!host.collection(&songless.1).unwrap().loading);
    assert_eq!((page(&host, &bare.1).unwrap().3, page(&host, &songless.1).unwrap().4), (3, true));
    // The page says it, and it isn't said over it as well.
    assert_eq!(host.state.saying(), None);
    let again: Vec<String> = host.lines().split_off(asked).into_iter().map(|line| line.split('?').next().unwrap_or_default().to_owned()).collect();
    let releases = format!("GET /v1/artists/{}/albums", id("DaftPunk"));
    assert_eq!(again, [vec![releases; 3], vec!["GET /v1/search".into(); 2]].concat());

    busy.store(false, Ordering::SeqCst);
    for (route, _) in [&bare, &songless] {
        host.show(route.clone());
        host.rest();
    }
    // What came late counts for what they are known for: the newest, then what their songs are on.
    assert_eq!(page(&host, &bare.1), Some((1, "Discovery Homework".into(), 1, 0, false)));
    assert_eq!(page(&host, &songless.1), Some((1, "Discovery Homework".into(), 1, 0, false)));
    // And that is all there is to ask for.
    let asked = host.lines().len();
    host.show(bare.0.clone());
    assert!(host.session.rests());
    assert_eq!(host.lines().len(), asked);
}

/// Home's top artists come with what Spotify says of them by themselves. It was asked for all the same.
#[test]
fn a_top_artist_is_not_asked_for_on_their_page() {
    let itself = || format!("/v1/artists/{}", id("DaftPunk"));
    let open = |ranked: bool| {
        let who = |name: &str| artist(name).replacen(r#""genres":[]"#, r#""genres":["house"]"#, 1);
        let mut host = Host::start(move |request| match request.path.as_str() {
            // Somebody else has the same name.
            "/v1/me/top/artists" if !ranked => Reply::json(page(&[who("DaftPunk").replace(&id("DaftPunk"), &id("Namesake"))], 1, 0, false)),
            "/v1/me/top/artists" => Reply::json(page(&[who("MassiveAttack"), who("DaftPunk")], 2, 0, false)),
            path if path == itself() => Reply::json(who("DaftPunk")),
            _ => discography(request, 20),
        });
        host.until("home", |host| host.state.library.home.ready().is_some() && host.settled());
        let before = host.lines().len();
        let uri = meet(&mut host);
        let asked = host.lines().split_off(before).into_iter().filter(|line| line.contains("/v1/artists/") || line.contains("/v1/search")).count();
        (asked, host.to("GET", &itself()).len(), host.collection(&uri).unwrap().clone())
    };
    let (asked, alone, stranger) = open(false);
    assert_eq!((asked, alone, stranger.genres.len(), stranger.entries.len()), (6, 1, 1, 10));
    let (asked, alone, shown) = open(true);
    assert_eq!((asked, alone), (5, 0));
    assert_eq!(shown, stranger);
}

/// Their songs were asked for only once Spotify had said who they are.
#[test]
fn the_page_of_a_top_artist_waits_for_no_word_of_them() {
    let gate = Gate::default();
    let held = gate.clone();
    let mut host = Host::start(move |request| {
        if request.path == format!("/v1/artists/{}", id("DaftPunk")) {
            held.wait();
        }
        discography(request, 20)
    });
    host.until("home", |host| host.state.library.home.ready().is_some() && host.settled());
    host.show(Route::Artist(id("DaftPunk")));
    let uri = format!("spotify:artist:{}", id("DaftPunk"));
    host.until("the page", |host| host.collection(&uri).is_some_and(|page| page.entries.len() == 10));
    gate.open();
}

/// Who they are is known without an answer. That none came is said all the same, and not an empty page shown.
#[test]
fn a_top_artist_has_no_page_while_spotify_refuses_all_of_it() {
    let refuses = Arc::new(AtomicUsize::new(2));
    let refusing = refuses.clone();
    let mut host = Host::start(move |request| {
        let (songs, releases) = (request.path == "/v1/search", request.path.contains("/v1/artists/"));
        match refusing.load(Ordering::SeqCst) {
            2 if songs || releases => Reply::status(500),
            1 if songs => Reply::status(500),
            _ => discography(request, 20),
        }
    });
    host.until("home", |host| host.state.library.home.ready().is_some() && host.settled());
    let uri = meet(&mut host);
    assert_eq!(host.state.library.collection(&uri), &Loadable::Failed("Spotify returned HTTP 500. Try again.".into()));
    // Opened again it is asked for again, and what comes of it is shown.
    refuses.store(1, Ordering::SeqCst);
    meet(&mut host);
    let page = host.collection(&uri).unwrap();
    assert_eq!((page.title.as_str(), page.entries.len(), page.note.is_some(), page.releases.kinds[0].items.len()), ("DaftPunk", 0, true, 2));
}

/// A playlist Spotify makes is hidden from developer apps, its name with it. It plays all the same.
#[test]
fn a_playlist_spotify_wont_tell_of_can_still_be_played() {
    let mut host = Host::start(|request| match request.path.as_str() {
        path if path == format!("/v1/playlists/{}", id("Daily")) => Reply::status(404),
        "/v1/me/player/devices" => devices(&[device("desk", true, false)]),
        _ => None,
    });
    host.show(Route::Playlist(id("Daily")));
    host.rest();
    let uri = format!("spotify:playlist:{}", id("Daily"));
    let page = host.collection(&uri).expect("a page");
    assert_eq!((page.entries.len(), page.note.as_deref(), page.editable), (0, Some(catalog::UNLISTED), false));
    host.send(Intent::Play(Play::Context { uri: uri.clone(), shuffled: false }));
    host.until("the start", |host| host.to("PUT", "/v1/me/player/play").len() == 1);
    assert_eq!(host.to("PUT", "/v1/me/player/play")[0].json(), serde_json::json!({ "context_uri": uri }));
}

#[test]
fn a_page_of_a_list_that_fails_leaves_the_rest_in_place_and_can_be_asked_for_again() {
    let list = Stored::long("Mine", 250);
    let fails = Arc::new(AtomicBool::new(true));
    let broken = fails.clone();
    let mut host = Host::start(account(&[&list], move |request| {
        let bad = broken.load(Ordering::SeqCst) && request.path.ends_with("/items") && request.offset() == 100;
        if bad { Reply::status(500) } else { None }
    }));
    let uri = list.uri();
    host.rest();
    host.show(Route::Playlist(id("Mine")));
    host.rest();
    more(&mut host, &uri, false);
    host.rest();
    let page = host.collection(&uri).unwrap();
    assert_eq!((page.entries.len(), page.more, page.loading), (100, false, false));
    assert_eq!(page.note.as_deref(), Some("The rest couldn't be loaded. Spotify returned HTTP 500. Try again."));

    // "Try again" is opening it again.
    fails.store(false, Ordering::SeqCst);
    host.show(Route::Playlist(id("Mine")));
    let page = host.collection(&uri).unwrap();
    assert_eq!((page.entries.len(), page.loading, &page.note), (100, true, &None));
    host.until("the songs again", |host| {
        assert_eq!(rows(host, &uri).len(), 100, "the page emptied");
        host.session.rests()
    });
    more(&mut host, &uri, true);
    host.rest();
    assert_eq!(rows(&host, &uri), list.songs());
}

/// Spotify lists what is no song any more as well, a hundred entries at a time.
#[test]
fn a_playlist_whose_first_hundred_songs_are_gone_is_not_an_empty_one() {
    let list = Stored::long("Mine", 230);
    list.change(|songs| songs[..200].fill(None));
    let mut host = Host::start(account(&[&list], |_| None));
    host.rest();
    host.show(Route::Playlist(id("Mine")));
    host.until("its songs", |host| {
        assert!(host.collection(&list.uri()).is_none_or(|page| !page.entries.is_empty()), "the page says that the playlist is empty");
        host.session.rests()
    });
    assert_eq!(rows(&host, &list.uri()), list.songs());
}

// MARK: Changed meanwhile

#[test]
fn a_playlist_changed_on_a_phone_is_read_again_when_it_is_opened_and_its_page_never_empties() {
    let (list, long) = (Stored::of("Mine", &["One", "Two", "Three"]), Stored::long("Long", 650));
    let mut host = Host::start(account(&[&list, &long], |_| None));
    let uri = list.uri();
    host.rest();
    host.show(Route::Playlist(id("Mine")));
    host.rest();
    assert_eq!(rows(&host, &uri), ["One", "Two", "Three"]);

    // Nothing has changed: the version is asked, and the songs aren't.
    host.show(Route::Home);
    host.show(Route::Playlist(id("Mine")));
    host.rest();
    assert_eq!((host.to("GET", &list.path()).len(), host.to("GET", &list.items()).len()), (2, 1));

    list.change(|songs| songs.insert(0, Some("New".into())));
    host.show(Route::Home);
    host.show(Route::Playlist(id("Mine")));
    // What was here is here at once, and stays until all of it is.
    host.until("the new song", |host| {
        let shown = rows(host, &uri);
        assert!(shown == ["One", "Two", "Three"] || shown == ["New", "One", "Two", "Three"], "{shown:?}");
        host.session.rests()
    });
    assert_eq!((rows(&host, &uri), host.collection(&uri).unwrap().count()), (list.songs(), 4));

    // Of a long one as much is back as was here.
    let uri = long.uri();
    host.show(Route::Playlist(id("Long")));
    host.rest();
    more(&mut host, &uri, false);
    host.rest();
    more(&mut host, &uri, false);
    host.rest();
    long.change(|songs| drop(songs.remove(0)));
    host.show(Route::Home);
    host.show(Route::Playlist(id("Long")));
    host.until("the songs again", |host| {
        assert_eq!(rows(host, &uri).len(), 300, "the page shrank");
        host.session.rests()
    });
    assert_eq!(rows(&host, &uri), long.songs()[..300]);
}

#[test]
fn a_playlist_the_library_finds_changed_is_read_again_while_it_is_open() {
    let list = Stored::of("Mine", &["One", "Two"]);
    let mut host = Host::start(account(&[&list], |_| None));
    let uri = list.uri();
    host.rest();
    host.show(Route::Playlist(id("Mine")));
    host.rest();
    list.change(|songs| songs.push(Some("Three".into())));
    host.send(Intent::LoadLibrary);
    host.rest();
    assert_eq!(rows(&host, &uri), ["One", "Two", "Three"]);
    // Out of sight it waits until it is looked at.
    host.show(Route::Home);
    list.change(|songs| songs.push(Some("Four".into())));
    host.send(Intent::LoadLibrary);
    host.rest();
    assert_eq!(rows(&host, &uri).len(), 3);
    host.show(Route::Playlist(id("Mine")));
    host.rest();
    assert_eq!(rows(&host, &uri), list.songs());
}

#[test]
fn liked_songs_opened_again_have_what_was_liked_and_unliked_on_a_phone() {
    let songs: Vec<String> = (0..120).map(|place| format!("Liked{place}")).collect();
    let liked = Arc::new(Mutex::new(songs));
    let kept = liked.clone();
    let mut host = Host::start(move |request| {
        let kept = kept.lock().unwrap();
        let saved = |place: usize| format!(r#"{{"added_at":"2026-01-01T00:00:00Z","track":{}}}"#, track(&kept[place], "DaftPunk", "Discovery"));
        if request.is("GET", "/v1/me/tracks") { slice(request, kept.len(), 50, saved) } else { None }
    });
    host.show(Route::Songs);
    host.rest();
    assert_eq!(rows(&host, Library::SONGS).len(), 50);

    liked.lock().unwrap().insert(0, "New".into());
    host.show(Route::Home);
    host.show(Route::Songs);
    host.rest();
    let page = host.collection(Library::SONGS).unwrap();
    assert_eq!((page.entries[0].track.name.as_str(), page.entries.len(), page.total), ("New", 51, Some(121)));
    assert_eq!(host.state.saved.get(&song_uri("New")), Some(Kept::Liked));
    assert_eq!(offsets(&host, "/v1/me/tracks"), [0, 0]);

    // One further down is gone: only its number says so, and the list is read again.
    liked.lock().unwrap().remove(30);
    host.show(Route::Home);
    host.show(Route::Songs);
    host.until("the list again", |host| {
        assert!(rows(host, Library::SONGS).len() >= 51, "the page shrank");
        host.session.rests()
    });
    assert_eq!(rows(&host, Library::SONGS), liked.lock().unwrap()[..100]);
}

/// Only their number says that one further down is gone. It was held against the last number heard, and not against the
/// one the songs on the page were read at: a like here in between, or the next songs of the list, and it stayed for good.
#[test]
fn a_song_unliked_on_a_phone_leaves_whatever_is_liked_or_read_here_in_between() {
    for liking in [true, false] {
        let liked = Arc::new(Mutex::new((0..120).map(|place| format!("Liked{place}")).collect::<Vec<String>>()));
        let kept = liked.clone();
        let mut host = Host::start(move |request| {
            let mut kept = kept.lock().unwrap();
            match (request.method.as_str(), request.path.as_str()) {
                ("GET", "/v1/me/tracks") => slice(request, kept.len(), 50, |place| format!(r#"{{"added_at":"2026-01-01T00:00:00Z","track":{}}}"#, track(&kept[place], "DaftPunk", "Discovery"))),
                ("PUT", "/v1/me/library") => {
                    kept.insert(0, "New".into());
                    None
                }
                _ => None,
            }
        });
        host.show(Route::Songs);
        host.rest();
        liked.lock().unwrap().remove(30);
        if liking {
            host.send(Intent::SetLiked { uri: song_uri("New"), liked: true });
        } else {
            more(&mut host, Library::SONGS, false);
        }
        host.rest();
        host.show(Route::Home);
        host.show(Route::Songs);
        host.rest();
        let shown = rows(&host, Library::SONGS);
        assert!(shown.len() >= 50, "{} songs are here", shown.len());
        assert_eq!(shown, liked.lock().unwrap()[..shown.len()], "with one liked here in between: {liking}");
        // Nothing has changed since, and it isn't read again at every visit.
        let asked = host.to("GET", "/v1/me/tracks").len();
        host.show(Route::Home);
        host.show(Route::Songs);
        host.rest();
        assert_eq!(host.to("GET", "/v1/me/tracks").len(), asked + 1);
    }
}

#[test]
fn an_unliked_song_leaves_and_the_next_page_goes_on_where_the_list_ends() {
    let liked = Arc::new(Mutex::new((0..120).map(|place| format!("Liked{place}")).collect::<Vec<String>>()));
    let kept = liked.clone();
    let mut host = Host::start(move |request| {
        let mut kept = kept.lock().unwrap();
        match (request.method.as_str(), request.path.as_str()) {
            ("GET", "/v1/me/tracks") => slice(request, kept.len(), 50, |place| format!(r#"{{"added_at":"2026-01-01T00:00:00Z","track":{}}}"#, track(&kept[place], "DaftPunk", "Discovery"))),
            ("DELETE", "/v1/me/library") => {
                kept.retain(|name| name != "Liked3");
                None
            }
            _ => None,
        }
    });
    host.show(Route::Songs);
    host.rest();
    host.send(Intent::SetLiked { uri: song_uri("Liked3"), liked: false });
    host.rest();
    assert_eq!(rows(&host, Library::SONGS), liked.lock().unwrap()[..49]);

    more(&mut host, Library::SONGS, false);
    host.rest();
    assert_eq!(rows(&host, Library::SONGS), liked.lock().unwrap()[..99]);
    assert_eq!(offsets(&host, "/v1/me/tracks"), [0, 0, 49]);
}

// MARK: Before it is open

/// Every album has one song.
fn one_song(request: &Request) -> Option<Reply> {
    let about = album_ref(request.path.strip_prefix("/v1/albums/")?.trim_start_matches('0'), "DaftPunk");
    Reply::json(format!(r#"{{{},"tracks":{}}}"#, &about[1..about.len() - 1], page(&[album_track("Only", "DaftPunk")], 1, 0, false)))
}

/// A page is asked for as the press on it begins, and only once: when the press has ended, it is on its way or here.
#[test]
fn a_page_is_asked_for_as_the_press_that_opens_it_begins() {
    const LIKED: &str = "/v1/me/tracks";
    let (list, found) = (Stored::of("Mine", &["One", "Two"]), Stored::of("Found", &["Three"]));
    let elsewhere = found.clone();
    let answers = move |request: &Request| match request.path.as_str() {
        LIKED => slice(request, 3, 50, |place| format!(r#"{{"added_at":"2026-01-01T00:00:00Z","track":{}}}"#, track(&format!("Liked{place}"), "DaftPunk", "Discovery"))),
        _ => one_song(request).or_else(|| elsewhere.answer(request)),
    };
    let mut host = Host::start(account(&[&list], answers.clone()));
    host.rest();
    let album = format!("/v1/albums/{}", id("Homework"));
    let asked = |host: &Host| {
        [&album, &list.items(), &list.path(), LIKED, &found.path(), &found.items()].map(|path| host.to("GET", path).len())
    };
    let pages = [
        (Route::Album(id("Homework")), [1, 0, 0, 0, 0, 0]),
        (Route::Playlist(id("Mine")), [1, 1, 1, 0, 0, 0]),
        (Route::Songs, [1, 1, 1, 1, 0, 0]),
        // One that isn't in the library is looked up first, and its version asked for after that.
        (Route::Playlist(id("Found")), [1, 1, 1, 1, 2, 1]),
    ];
    for (route, asks) in pages {
        let uri = route.source(Service::Spotify).unwrap();
        host.send(Intent::Expect(route.clone()));
        host.show(route.clone());
        host.rest();
        assert_eq!(asked(&host), asks, "{route:?}, on its way");
        assert!(!rows(&host, &uri).is_empty(), "{route:?} isn't here");
    }
    // An answer that is here before the press ends isn't asked for again either.
    let mut host = Host::start(account(&[&list], answers));
    host.rest();
    for route in [Route::Playlist(id("Mine")), Route::Songs] {
        host.send(Intent::Expect(route.clone()));
        host.rest();
        host.state.now += 0.1;
        host.show(route);
        host.rest();
    }
    assert_eq!(asked(&host), [0, 1, 1, 1, 0, 0]);
    // Opened again later, both are compared with what Spotify has by then.
    host.state.now += 60.0;
    for route in [Route::Playlist(id("Mine")), Route::Songs] {
        host.send(Intent::Expect(route.clone()));
        host.show(route);
        host.rest();
    }
    assert_eq!(asked(&host), [0, 1, 2, 2, 0, 0]);
}

/// A press that is let go beside what it began on has opened nothing.
#[test]
fn a_press_that_ends_elsewhere_leaves_the_open_page_alone() {
    let list = Stored::of("Mine", &["One", "Two"]);
    let mut host = Host::start(account(&[&list], one_song));
    host.rest();
    let uri = list.uri();
    host.show(Route::Playlist(id("Mine")));
    host.rest();
    // Fifteen of them, and twelve pages are kept.
    for number in 0..15 {
        host.send(Intent::Expect(Route::Album(id(&format!("Album{number}")))));
        host.rest();
        assert_eq!(rows(&host, &uri), ["One", "Two"], "after {number}");
    }
    // It is still the one that is showing: what changes in it is read at once.
    list.change(|songs| songs.push(Some("Three".into())));
    host.send(Intent::LoadLibrary);
    host.rest();
    assert_eq!(rows(&host, &uri), ["One", "Two", "Three"]);
    // One that is opened long after a press on it is looked at again, as any other.
    let versions = |host: &Host| host.to("GET", &list.path()).len();
    let before = versions(&host);
    host.show(Route::Home);
    host.state.now += 60.0;
    host.show(Route::Playlist(id("Mine")));
    host.rest();
    assert_eq!(versions(&host), before + 1);
}

// MARK: Whose it is

#[test]
fn a_followed_playlist_loads_every_page_without_becoming_editable() {
    let list = Stored::long("Theirs", 168);
    let mut host = Host::start(account(&[&list], |request| {
        if request.path == "/v1/me/playlists" {
            return Reply::json(page(&[playlist("Theirs", "friend")], 1, 0, false));
        }
        None
    }));
    host.rest();
    host.show(Route::Playlist(id("Theirs")));
    host.rest();
    assert_eq!(offsets(&host, &list.items()), [0]);
    more(&mut host, &list.uri(), true);
    host.rest();
    assert_eq!(offsets(&host, &list.items()), [0, 100]);
    assert_eq!(rows(&host, &list.uri()), list.songs());
    let shown = host.collection(&list.uri()).unwrap();
    assert!(!shown.editable && shown.note.is_none());
    host.show(Route::Home);
    list.change(|songs| songs.clear());
    host.show(Route::Playlist(id("Theirs")));
    host.rest();
    let empty = host.collection(&list.uri()).unwrap();
    assert!(empty.entries.is_empty() && empty.note.is_none() && !empty.editable);
}

#[test]
fn saved_albums_and_their_tracks_open_without_a_player() {
    let mut host = Host::start(one_song);
    host.rest();
    host.show(Route::Albums);
    assert_eq!(titles(host.state.library.albums.ready().unwrap()), ["Discovery", "Homework"]);
    host.show(Route::Album(id("Homework")));
    host.rest();
    assert_eq!(rows(&host, &format!("spotify:album:{}", id("Homework"))), ["Only"]);
    assert!(host.to("PUT", "/v1/me/player/play").is_empty());
}

#[test]
fn a_playlist_opened_before_the_account_is_known_is_asked_for_before_it_is_called_closed() {
    let (gate, list) = (Gate::default(), Stored::of("Mine", &["One", "Two"]));
    let held = gate.clone();
    let mut host = Host::start(account(&[&list], move |request| {
        if request.path == "/v1/me" {
            held.wait();
        }
        if request.path == format!("/v1/playlists/{}", id("Theirs")) {
            return Reply::json(playlist("Theirs", "friend"));
        }
        if request.path == format!("/v1/playlists/{}/items", id("Theirs")) { Reply::status(403) } else { None }
    }));
    let theirs = format!("spotify:playlist:{}", id("Theirs"));
    host.show(Route::Playlist(id("Theirs")));
    host.until("the answer", |host| host.collection(&theirs).is_some());
    let page = host.collection(&theirs).unwrap();
    assert_eq!((page.title.as_str(), page.entries.len(), page.note.as_deref()), ("Theirs", 0, Some(catalog::UNLISTED)));

    // The listener's own lists its songs, and can be changed once it is known to be theirs.
    host.show(Route::Playlist(id("Mine")));
    host.until("its songs", |host| rows(host, &list.uri()).len() == 2);
    assert!(!host.collection(&list.uri()).unwrap().editable);
    gate.open();
    host.rest();
    assert!(host.collection(&list.uri()).unwrap().editable);
    assert!(!host.collection(&theirs).unwrap().editable);
}

#[test]
fn the_album_of_a_song_opens_unless_the_listener_has_gone_on() {
    let gate = Gate::default();
    let held = gate.clone();
    let mut host = Host::start(move |request| {
        let song = request.path.strip_prefix("/v1/tracks/")?.trim_start_matches('0').to_owned();
        match song.as_str() {
            "Slow" => held.wait(),
            "Broken" => return Reply::status(500),
            _ => {}
        }
        Reply::json(track(&song, "DaftPunk", "Homework"))
    });
    host.rest();
    host.send(Intent::OpenAlbumOf(song_uri("Slow")));
    host.state.nav.push(Route::Albums);
    gate.open();
    host.rest();
    assert_eq!(host.state.nav.current(), &Route::Albums);

    host.send(Intent::OpenAlbumOf(song_uri("Broken")));
    host.rest();
    assert_eq!((host.state.nav.current(), host.state.saying()), (&Route::Albums, Some("Spotify returned HTTP 500. Try again.")));

    host.send(Intent::OpenAlbumOf(song_uri("Orbit")));
    host.rest();
    assert_eq!(host.state.nav.current(), &Route::Album(id("Homework")));
}

/// Songs that were read with a list, whose album came with them.
#[test]
fn the_album_of_a_song_that_was_listed_opens_without_a_question() {
    let gate = Gate::default();
    let held = gate.clone();
    let mut host = Host::start(move |request| {
        if request.path == format!("/v1/tracks/{}", id("Slow")) {
            held.wait();
            return Reply::json(track("Slow", "DaftPunk", "Homework"));
        }
        if request.path == format!("/v1/tracks/{}", id("Only")) {
            return Reply::json(track("Only", "DaftPunk", "Discovery"));
        }
        one_song(request)
    });
    host.rest();
    let asked = |host: &Host, song: &str| host.to("GET", &format!("/v1/tracks/{}", id(song))).len();
    let home = host.state.nav.current().clone();

    // The answer about the one pressed before it comes late, and is no longer wanted.
    host.send(Intent::OpenAlbumOf(song_uri("Slow")));
    host.send(Intent::OpenAlbumOf(song_uri("Teardrop")));
    let opened = host.state.nav.current().clone();
    host.state.nav.back();
    gate.open();
    host.rest();
    assert_eq!((opened, asked(&host, "Teardrop")), (Route::Album(id("Mezzanine")), 0));
    assert_eq!((host.state.nav.current(), asked(&host, "Slow")), (&home, 1));

    // An album's own songs come without it.
    host.show(Route::Album(id("Homework")));
    host.rest();
    host.send(Intent::OpenAlbumOf(song_uri("Only")));
    host.rest();
    assert_eq!((host.state.nav.current(), asked(&host, "Only")), (&Route::Album(id("Discovery")), 1));

    // Nobody is taken out of YouTube Music's pages.
    host.state.nav.show_service(Service::YouTubeMusic);
    let site = host.state.nav.current().clone();
    host.send(Intent::OpenAlbumOf(song_uri("Teardrop")));
    host.rest();
    assert_eq!((host.state.nav.service(), host.state.nav.current()), (Service::YouTubeMusic, &site));
}

/// Spotify named one more page behind each, and nothing was on them.
#[test]
fn a_list_that_always_names_another_page_ends_where_its_songs_do() {
    let list = Stored::of("Mine", &[]);
    for (route, path, uri, named) in [(Route::Playlist(id("Mine")), list.items(), list.uri(), "item"), (Route::Songs, "/v1/me/tracks".to_owned(), tint_ui::model::Library::SONGS.to_owned(), "track")] {
        let asked = path.clone();
        let mut host = Host::start(move |request| {
            let song = |place: usize| format!(r#"{{"added_at":null,"{named}":{}}}"#, track(&format!("Song{place}"), "DaftPunk", "Discovery"));
            let songs = (request.offset()..3).map(song).collect::<Vec<_>>();
            (request.path == asked).then(|| Reply::json(page(&songs, 3, request.offset(), true))).flatten()
        });
        host.rest();
        host.show(route);
        host.rest();
        more(&mut host, &uri, true);
        host.until("the end of it", |host| host.session.rests() || offsets(host, &path).len() > 50);
        assert!(offsets(&host, &path).len() < 5, "{path}: {:?}", offsets(&host, &path).len());
        assert_eq!((rows(&host, &uri).len(), host.collection(&uri).unwrap().more), (3, false), "{path}");
    }
}

/// Their songs were on the page, and Play said each time that the library was still loading.
#[test]
fn liked_songs_play_though_spotify_wont_say_whose_they_are() {
    let mut host = Host::start(|request| match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/v1/me") => Reply::status(500),
        ("GET", "/v1/me/player") => playing(&track("Voyager", "DaftPunk", "Discovery"), true, 1_000),
        ("GET", "/v1/me/tracks") => slice(request, 3, 50, |place| format!(r#"{{"added_at":null,"track":{}}}"#, track(&format!("Song{place}"), "DaftPunk", "Discovery"))),
        _ => None,
    });
    host.rest();
    host.show(Route::Songs);
    host.rest();
    host.until("the device", |host| host.state.player.track.is_some() && host.settled());
    host.send(Intent::Play(Play::Context { uri: tint_ui::model::Library::SONGS.into(), shuffled: false }));
    host.until("the answer", |host| host.settled());
    assert_eq!(host.message(), None);
    let starts: Vec<Value> = host.to("PUT", "/v1/me/player/play").iter().map(Request::json).collect();
    assert_eq!(starts, [serde_json::json!({ "uris": songs_of(&["Song0", "Song1", "Song2"]), "offset": { "position": 0 } })]);
}
