//! Spotify at its worst: each way through the app past every answer that may come in place of the one that is due.

use super::kept::Runs;
use super::*;
use std::fs;
use std::sync::atomic::Ordering::SeqCst;
use tint_ui::model::Entry;

/// What comes instead of an answer.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Trouble {
    /// So often, and then the answer that is due.
    Once(u16),
    Status(u16),
    /// 429, with the seconds to wait, or 0 where it names none.
    Busy(u32),
    /// This body with this status.
    Says(u16, &'static str),
    /// The one that is due, but for its second half.
    Cut,
    Lost,
}

use Trouble::*;

/// Which requests are met with it.
type Hits = fn(&Request) -> bool;

const TROUBLES: [Trouble; 19] = [
    Once(401),
    Status(401),
    Status(403),
    Status(404),
    Busy(1),
    Busy(0),
    Busy(36_000),
    Status(500),
    Says(502, "<html><body><h1>502 Bad Gateway</h1></body></html>"),
    Says(204, ""),
    Says(200, ""),
    Says(200, "null"),
    Says(200, "{}"),
    Says(200, "[]"),
    Says(200, "\"what?\""),
    Says(200, r#"{"items":null,"tracks":null,"artists":null,"total":null,"next":null}"#),
    Says(
        200,
        r#"{"items":[null,{},[],7],"total":"many","next":4,"tracks":{"items":[null]},"artists":{"items":[null]},
            "devices":[null],"queue":[null]}"#,
    ),
    Cut,
    Lost,
];

/// A Spotify that answers as `api` does until it is made to answer otherwise.
#[derive(Clone, Default)]
struct Mood(Arc<Mutex<Option<(Trouble, Hits)>>>);

impl Mood {
    fn turns(&self, trouble: Trouble, hits: Hits) {
        *self.0.lock().unwrap() = Some((trouble, hits));
    }

    fn passes(&self) {
        *self.0.lock().unwrap() = None;
    }

    fn answer(&self, request: &Request, api: &dyn Fn(&Request) -> Option<Reply>) -> Option<Reply> {
        let mut mood = self.0.lock().unwrap();
        let due = || api(request).or_else(|| anything(request));
        let Some((trouble, _)) = mood.filter(|(_, hits)| hits(request)) else { return due() };
        match trouble {
            Once(status) => {
                *mood = None;
                Reply::status(status)
            }
            Status(status) => Reply::status(status),
            Busy(wait) => Reply::status(429).map(|reply| Reply { wait, ..reply }),
            Says(status, body) => Some(Reply { status, body: body.into(), wait: 0 }),
            Cut => due().map(|reply| {
                let half = reply.body.chars().count() / 2;
                Reply { body: reply.body.chars().take(half).collect(), ..reply }
            }),
            Lost => Reply::lost(),
        }
    }
}

/// Every sign-in's permissions, with those for artists.
fn all_of() -> String {
    format!("{SCOPE} user-follow-read user-follow-modify")
}

/// An account with something behind every address.
fn everything(request: &Request) -> Option<Reply> {
    let path = request.path.strip_prefix("/v1/")?;
    let song = |place: usize| track(&format!("Song{place}"), "DaftPunk", "Discovery");
    match path.split('/').collect::<Vec<_>>().as_slice() {
        ["playlists", _] if request.param("fields") == Some("snapshot_id") => Reply::json(r#"{"snapshot_id":"s"}"#),
        ["playlists", list] => Reply::json(playlist(list.trim_start_matches('0'), "me")),
        ["playlists", list, "items"] if request.method == "GET" => {
            let total = if list.ends_with("Long") { 250 } else { 3 };
            slice(request, total, 100, |place| format!(r#"{{"added_at":null,"item":{}}}"#, song(place)))
        }
        ["playlists", _, "items"] => Reply::json(r#"{"snapshot_id":"t"}"#),
        ["me", "tracks"] => slice(request, 70, 50, |place| format!(r#"{{"added_at":null,"track":{}}}"#, song(place))),
        ["me", "top", "tracks"] => slice(request, 3, 50, song),
        ["artists", name] => Reply::json(artist(name.trim_start_matches('0'))),
        ["artists", _, "albums"] => {
            let kind = request.param("include_groups")?;
            slice(request, 25, 10, |place| album_ref(&format!("{kind}{place}"), "DaftPunk"))
        }
        ["search"] => {
            let songs = page(&[track(&format!("Hit{}", request.offset()), "DaftPunk", "Discovery")], 90, 0, true);
            Reply::json(format!(r#"{{"tracks":{songs},"artists":{}}}"#, page(&[artist("DaftPunk")], 1, 0, false)))
        }
        ["albums", album] => {
            let about = album_ref(album.trim_start_matches('0'), "DaftPunk");
            let songs = page(&[album_track("One", "DaftPunk"), album_track("Two", "DaftPunk")], 2, 0, false);
            Reply::json(format!(r#"{{{},"tracks":{songs}}}"#, &about[1..about.len() - 1]))
        }
        ["me", "following"] => {
            let followed = artist("ABBA");
            let list = format!(r#"{{"items":[{followed}],"next":null,"cursors":{{"after":null}},"total":1,"limit":50}}"#);
            Reply::json(format!(r#"{{"artists":{list}}}"#))
        }
        ["me", "player"] if request.method == "GET" => playing(&track("Voyager", "DaftPunk", "Discovery"), true, 1_000),
        ["me", "player", "devices"] => devices(&[device("desk", true, false), device("phone", false, false)]),
        ["me", "player", "queue"] if request.method == "GET" => queue("Voyager", &["Aerodynamic", "Teardrop"]),
        ["me", "playlists"] if request.method == "POST" => Reply::json(playlist("Fresh", "me")),
        ["me", "library", "contains"] => {
            let kept = |uri: &str| ["Song", "Discovery", "Homework"].iter().any(|name| uri.contains(name)).to_string();
            Reply::json(format!("[{}]", request.param("uris")?.split(',').map(kept).collect::<Vec<_>>().join(",")))
        }
        _ => None,
    }
}

/// How something that was asked for stands.
#[derive(Clone, Debug, PartialEq)]
enum Stands {
    Unasked,
    Waits,
    Here,
    Failed(String),
}

fn stands<T>(shown: &Loadable<T>) -> Stands {
    match shown {
        Loadable::Idle => Stands::Unasked,
        Loadable::Loading => Stands::Waits,
        Loadable::Ready(_) => Stands::Here,
        Loadable::Failed(words) => Stands::Failed(words.clone()),
    }
}

/// One way through the app: what it asks, how it is gone, what shows how it ended, and how it is tried again.
struct Way {
    name: &'static str,
    hits: Hits,
    go: fn(&mut Host),
    shows: fn(&Host) -> Stands,
    again: fn(&mut Host),
}

fn ends(request: &Request, tail: &str) -> bool {
    request.method == "GET" && request.path.ends_with(tail)
}

fn opens(host: &mut Host, route: Route) {
    host.state.nav.push(route.clone());
    host.show(route);
}

fn page_of(host: &Host, uri: String) -> Stands {
    stands(host.state.library.collection(&uri))
}

fn searches(host: &mut Host) {
    host.state.search.field = rune::TextEdit::new("Voyager");
    host.send(Intent::Search(tint_ui::search::Action::Whole));
}

fn opens_panel(host: &mut Host, section: ConnectSection) {
    host.state.toolbar.open = Some(section);
    host.send(Intent::RefreshConnect(section));
}

fn panel(host: &Host) -> Stands {
    match &host.state.connect {
        connect if connect.loading => Stands::Waits,
        connect => connect.error.clone().map_or(Stands::Here, Stands::Failed),
    }
}

const PAGES: [Way; 14] = [
    Way {
        name: "Home",
        hits: |request| ends(request, "/v1/me"),
        go: |host| host.send(Intent::LoadLibrary),
        shows: |host| stands(&host.state.library.home),
        again: |host| host.send(Intent::LoadLibrary),
    },
    Way {
        name: "the playlists",
        hits: |request| ends(request, "/v1/me/playlists"),
        go: |host| host.send(Intent::LoadLibrary),
        shows: |host| stands(&host.state.library.playlists),
        again: |host| host.send(Intent::LoadLibrary),
    },
    Way {
        name: "the albums",
        hits: |request| ends(request, "/v1/me/albums"),
        go: |host| host.send(Intent::LoadLibrary),
        shows: |host| stands(&host.state.library.albums),
        again: |host| host.send(Intent::LoadLibrary),
    },
    Way {
        name: "a playlist",
        hits: |request| ends(request, "/items"),
        go: |host| opens(host, Route::Playlist(id("Mine"))),
        shows: |host| page_of(host, mine()),
        again: |host| host.show(Route::Playlist(id("Mine"))),
    },
    Way {
        name: "a playlist from elsewhere",
        hits: |request| {
            let about = request.path.starts_with("/v1/playlists/") && !request.path.ends_with("/items");
            about && request.param("fields") != Some("snapshot_id")
        },
        go: |host| opens(host, Route::Playlist(id("Elsewhere"))),
        shows: |host| page_of(host, format!("spotify:playlist:{}", id("Elsewhere"))),
        again: |host| host.show(Route::Playlist(id("Elsewhere"))),
    },
    Way {
        name: "Liked Songs",
        hits: |request| ends(request, "/v1/me/tracks"),
        go: |host| opens(host, Route::Songs),
        shows: |host| page_of(host, Library::SONGS.into()),
        again: |host| host.show(Route::Songs),
    },
    Way {
        name: "an album",
        hits: |request| request.path.starts_with("/v1/albums/"),
        go: |host| opens(host, Route::Album(id("Homework"))),
        shows: |host| page_of(host, format!("spotify:album:{}", id("Homework"))),
        again: |host| host.show(Route::Album(id("Homework"))),
    },
    Way {
        name: "an artist",
        hits: |request| request.path.starts_with("/v1/artists/") && !request.path.ends_with("/albums"),
        go: |host| opens(host, Route::Artist(id("Air"))),
        shows: |host| page_of(host, format!("spotify:artist:{}", id("Air"))),
        again: |host| host.show(Route::Artist(id("Air"))),
    },
    Way {
        name: "all of an artist",
        hits: |request| request.path.starts_with("/v1/artists/") || request.path == "/v1/search",
        go: |host| opens(host, Route::Releases(id("Air"))),
        shows: |host| page_of(host, format!("spotify:artist:{}", id("Air"))),
        again: |host| host.show(Route::Releases(id("Air"))),
    },
    Way {
        name: "the artists",
        hits: |request| ends(request, "/v1/me/following"),
        go: |host| opens(host, Route::Artists),
        shows: |host| stands(&host.state.library.artists),
        again: |host| host.act(Action::Artists),
    },
    Way {
        name: "Stats",
        hits: |request| request.path.starts_with("/v1/me/top/") && request.param("limit") == Some("50"),
        go: |host| opens(host, Route::Stats),
        shows: |host| stands(&host.state.stats.rankings[host.state.settings.stats_range as usize]),
        again: |host| host.send(Intent::LoadRanking),
    },
    Way {
        name: "a search",
        hits: |request| ends(request, "/v1/search"),
        go: searches,
        shows: |host| if host.state.search.looking { Stands::Waits } else { stands(&host.state.search.results) },
        again: searches,
    },
    Way {
        name: "the devices",
        hits: |request| ends(request, "/devices"),
        go: |host| opens_panel(host, ConnectSection::Devices),
        shows: panel,
        again: |host| host.send(Intent::RefreshConnect(ConnectSection::Devices)),
    },
    Way {
        name: "the queue",
        hits: |request| ends(request, "/queue"),
        go: |host| opens_panel(host, ConnectSection::Queue),
        shows: panel,
        again: |host| host.send(Intent::RefreshConnect(ConnectSection::Queue)),
    },
];

/// A host over `everything` with its start behind it, and what makes it answer otherwise.
fn host_in(mood: &Mood) -> Host {
    let own = mood.clone();
    let mut host = Host::allowed(
        &all_of(),
        move |request| own.answer(request, &everything),
        State::default(),
        Arc::new(|_, _, _| Err(Missing::Engine)),
        Vault::default(),
    );
    host.until("the start", |host| host.session.rests() && host.settled() && host.state.library.home.ready().is_some());
    host
}

fn for_words(line: &str) -> bool {
    line.starts_with("GET /api/get?") || line.starts_with("GET /api/search?")
}

/// What was asked so far, but for the words of songs: nobody here waits for the threads that look those up, and when they ask is chance.
fn but_words(host: &Host) -> Vec<String> {
    host.lines().into_iter().filter(|line| !for_words(line)).collect()
}

/// Does `work` for each of `count` cases, a few at a time, and gives back what those that failed panicked with.
fn each(count: usize, work: impl Fn(usize) + Sync) -> Vec<String> {
    let (next, failed) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
    let work = std::panic::AssertUnwindSafe(work);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                loop {
                    let case = next.fetch_add(1, SeqCst);
                    if case >= count {
                        return;
                    }
                    let work = &work;
                    if let Err(words) = std::panic::catch_unwind(move || work(case)) {
                        let plain = || words.downcast_ref::<&str>().map(|words| (*words).to_owned());
                        let words = words.downcast_ref::<String>().cloned().or_else(plain);
                        failed.lock().unwrap().push(words.unwrap_or_default());
                    }
                }
            });
        }
    });
    failed.into_inner().unwrap()
}

#[test]
fn no_page_loads_for_ever_and_a_second_try_works() {
    let failed = each(PAGES.len() * TROUBLES.len(), |case| {
        let (way, trouble) = (&PAGES[case / TROUBLES.len()], TROUBLES[case % TROUBLES.len()]);
        let about = format!("{}: {trouble:?}", way.name);
        let mood = Mood::default();
        let mut host = host_in(&mood);
        mood.turns(trouble, way.hits);
        let before = host.lines().len();
        (way.go)(&mut host);
        host.until(&about, |host| host.session.rests() && host.settled() && (way.shows)(host) != Stands::Waits);
        let (stood, asked) = ((way.shows)(&host), host.lines().len() - before);
        assert!(!matches!(stood, Stands::Waits | Stands::Unasked), "{about}: {stood:?}");
        assert!(asked < 30, "{about}: {asked} requests");
        assert_eq!(host.session.expired(), trouble == Status(401), "{about}: expired");
        if trouble == Status(401) || trouble == Busy(36_000) {
            return;
        }
        mood.passes();
        (way.again)(&mut host);
        host.until(&about, |host| host.session.rests() && host.settled() && (way.shows)(host) != Stands::Waits);
        let stood = (way.shows)(&host);
        assert_eq!(stood, Stands::Here, "{about}: the second try");
    });
    assert!(failed.is_empty(), "{} failed:\n{}", failed.len(), failed.join("\n"));
}

/// Something that is changed at Spotify: what it asks, how it is pressed, and what shows whether it is so.
struct Change {
    name: &'static str,
    hits: Hits,
    before: fn(&mut Host),
    press: fn(&mut Host),
    shows: fn(&Host) -> String,
}

fn stays(_: &mut Host) {}

fn bar(host: &Host) -> String {
    let player = &host.state.player;
    let transport = player.transport;
    let on = player.track.as_ref().map_or("nothing", |track| track.name.as_str());
    let tens = player.position_ms(host.state.now) as u32 / 10_000;
    format!("{on} {:?} {:?} {:?} {:.2} {tens}", transport.playback, transport.shuffle, transport.repeat, player.volume)
}

fn put_to(request: &Request, tail: &str) -> bool {
    request.method != "GET" && request.path.ends_with(tail)
}

const COMMANDS: [Change; 8] = [
    Change {
        name: "pause",
        hits: |request| put_to(request, "/pause"),
        before: stays,
        press: |host| host.send(Intent::Transport(Command::TogglePlayPause)),
        shows: bar,
    },
    Change {
        name: "next",
        hits: |request| put_to(request, "/next"),
        before: stays,
        press: |host| host.send(Intent::Transport(Command::Next)),
        shows: bar,
    },
    Change {
        name: "previous",
        hits: |request| put_to(request, "/previous"),
        before: stays,
        press: |host| host.send(Intent::Transport(Command::Previous)),
        shows: bar,
    },
    Change {
        name: "seek",
        hits: |request| put_to(request, "/seek"),
        before: stays,
        press: |host| {
            let generation = host.state.player.generation;
            host.send(Intent::Seek { generation, position_ms: 150_000.0 });
        },
        shows: bar,
    },
    Change {
        name: "volume",
        hits: |request| put_to(request, "/volume"),
        before: stays,
        press: |host| host.send(Intent::Volume(0.9)),
        shows: bar,
    },
    Change {
        name: "shuffle",
        hits: |request| put_to(request, "/shuffle"),
        before: stays,
        press: |host| host.send(Intent::Transport(Command::Shuffle)),
        shows: bar,
    },
    Change {
        name: "repeat",
        hits: |request| put_to(request, "/repeat"),
        before: stays,
        press: |host| host.send(Intent::Transport(Command::CycleRepeat)),
        shows: bar,
    },
    Change {
        name: "a song",
        hits: |request| put_to(request, "/play"),
        before: stays,
        press: |host| host.send(Intent::Play(Play::Track(super::here::song("Teardrop")))),
        shows: bar,
    },
];

#[test]
fn a_refused_command_is_told_of_put_back_and_never_sent_twice() {
    let failed = each(COMMANDS.len() * TROUBLES.len(), |case| {
        let (command, trouble) = (&COMMANDS[case / TROUBLES.len()], TROUBLES[case % TROUBLES.len()]);
        let about = format!("{}: {trouble:?}", command.name);
        let mood = Mood::default();
        let mut host = host_in(&mood);
        let was = (command.shows)(&host);
        mood.turns(trouble, command.hits);
        (command.press)(&mut host);
        host.until(&about, |host| host.settled());
        let sent = host.spotify.requests.lock().unwrap().iter().filter(|request| (command.hits)(request)).count();
        let (told, shows) = (host.message().map(str::to_owned), (command.shows)(&host));
        let taken = matches!(trouble, Once(_) | Says(200..=299, _) | Cut);
        assert_eq!(told.is_none(), taken, "{about}: told {told:?}");
        if !taken {
            assert_eq!(shows, was, "{about}: is put back");
        }
        let most = match trouble {
            Once(401) | Status(401 | 404) => 2,
            // What looks were told of waiting isn't for songs: they are sent once more by a client with a wait of its own.
            Busy(_) if command.name == "a song" => 4,
            _ => 1,
        };
        assert!(sent <= most, "{about}: sent {sent} times");
    });
    assert!(failed.is_empty(), "{} failed:\n{}", failed.len(), failed.join("\n"));
}

fn kept_as(host: &Host, song: &str) -> String {
    format!("{:?}", host.state.saved.get(&song_uri(song)))
}

fn mine() -> String {
    format!("spotify:playlist:{}", id("Mine"))
}

fn open_mine(host: &mut Host) {
    opens(host, Route::Playlist(id("Mine")));
    host.rest();
}

fn list_of(host: &Host) -> String {
    let page = host.collection(&mine()).expect("the playlist");
    let songs: Vec<&str> = page.entries.iter().map(|entry| entry.track.name.as_str()).collect();
    let counts: Vec<_> = host.state.library.playlists.ready().unwrap().iter().map(|card| card.subtitle.as_deref()).collect();
    format!("{songs:?} of {:?}, {counts:?}", page.total)
}

const EDITS: [Change; 9] = [
    Change {
        name: "a like",
        hits: |request| put_to(request, "/v1/me/library"),
        before: |host| {
            kept_as(host, "Teardrop");
            host.session.poll(&mut host.state);
            host.state.now += 1.0;
            host.until("where it is kept", |host| host.state.saved.get(&song_uri("Teardrop")).is_some());
        },
        press: |host| host.send(Intent::SetLiked { uri: song_uri("Teardrop"), liked: true }),
        shows: |host| kept_as(host, "Teardrop"),
    },
    Change {
        name: "an unlike on Liked Songs",
        hits: |request| put_to(request, "/v1/me/library"),
        before: |host| {
            opens(host, Route::Songs);
            host.rest();
        },
        press: |host| host.send(Intent::SetLiked { uri: song_uri("Song1"), liked: false }),
        shows: |host| kept_as(host, "Song1"),
    },
    Change {
        name: "an album saved",
        hits: |request| put_to(request, "/v1/me/library"),
        before: |host| {
            opens(host, Route::Album(id("Alive")));
            host.rest();
        },
        press: |host| host.act(Action::Save { album: format!("spotify:album:{}", id("Alive")), saved: true }),
        shows: |host| format!("{:?}", titles(host.state.library.albums.ready().unwrap())),
    },
    Change {
        name: "an album taken out",
        hits: |request| put_to(request, "/v1/me/library"),
        before: stays,
        press: |host| host.act(Action::Save { album: format!("spotify:album:{}", id("Homework")), saved: false }),
        shows: |host| format!("{:?}", titles(host.state.library.albums.ready().unwrap())),
    },
    Change {
        name: "an artist followed",
        hits: |request| put_to(request, "/v1/me/library"),
        before: |host| {
            opens(host, Route::Artist(id("Air")));
            host.rest();
        },
        press: |host| host.act(Action::Follow { artist: format!("spotify:artist:{}", id("Air")), followed: true }),
        shows: |host| format!("{:?}", host.state.library.following.get(&format!("spotify:artist:{}", id("Air")))),
    },
    Change {
        name: "a song added",
        hits: |request| put_to(request, "/items"),
        before: open_mine,
        press: |host| host.act(Action::Add { playlist: mine(), song: song_uri("Windowlicker") }),
        shows: list_of,
    },
    Change {
        name: "a song taken out",
        hits: |request| put_to(request, "/items"),
        before: open_mine,
        press: |host| host.act(Action::Remove { playlist: mine(), song: song_uri("Song1") }),
        shows: list_of,
    },
    Change {
        name: "a song moved",
        hits: |request| put_to(request, "/items"),
        before: open_mine,
        press: |host| {
            let row = host.collection(&mine()).unwrap().entries[2].id;
            host.act(Action::Move { playlist: mine(), id: row, gap: 0 });
        },
        shows: list_of,
    },
    Change {
        name: "a new playlist",
        hits: |request| put_to(request, "/v1/me/playlists"),
        before: stays,
        press: |host| host.act(Action::Create { name: "Fresh".into(), song: None }),
        shows: |host| format!("{:?}", titles(host.state.library.playlists.ready().unwrap())),
    },
];

#[test]
fn a_refused_change_is_told_of_and_put_back_and_the_next_try_works() {
    let failed = each(EDITS.len() * TROUBLES.len(), |case| {
        let (edit, trouble) = (&EDITS[case / TROUBLES.len()], TROUBLES[case % TROUBLES.len()]);
        let about = format!("{}: {trouble:?}", edit.name);
        let mood = Mood::default();
        let mut host = host_in(&mood);
        (edit.before)(&mut host);
        let was = (edit.shows)(&host);
        mood.turns(trouble, edit.hits);
        (edit.press)(&mut host);
        host.until(&about, |host| host.session.rests() && host.settled());
        let sent = host.spotify.requests.lock().unwrap().iter().filter(|request| (edit.hits)(request)).count();
        let (told, shows) = (host.state.saying().map(str::to_owned), (edit.shows)(&host));
        // Whether songs, albums and artists are kept Spotify says by its status alone.
        let by_status = host.lines().iter().any(|line| !line.starts_with("GET") && line.contains("/v1/me/library?"));
        let taken = matches!(trouble, Once(_)) || matches!(trouble, Says(200..=299, _) | Cut) && by_status;
        if taken {
            assert_ne!(shows, was, "{about}: is done");
            return;
        }
        assert!(told.is_some(), "{about}: nothing is said");
        assert_eq!(shows, was, "{about}: is put back");
        let most = match trouble {
            Status(401) => 2,
            Busy(0 | 1) => 3,
            _ => 1,
        };
        assert_eq!(sent, most, "{about}: sent {sent} times");
        if matches!(trouble, Status(401) | Busy(36_000)) {
            return;
        }
        mood.passes();
        (edit.press)(&mut host);
        host.until(&about, |host| host.session.rests() && host.settled());
        assert_ne!((edit.shows)(&host), was, "{about}: the second try, told {:?}", host.state.saying());
    });
    assert!(failed.is_empty(), "{} failed:\n{}", failed.len(), failed.join("\n"));
}

/// The connection broke once Spotify had made the change: it was said that it hadn't, and what was shown was put back.
#[test]
fn a_change_to_the_library_whose_answer_was_lost_is_looked_up() {
    for edit in EDITS.iter().filter(|edit| ["a like", "an unlike", "an album"].iter().any(|kind| edit.name.starts_with(kind))) {
        let made = Mutex::new(None);
        let api = move |request: &Request| {
            let mut made = made.lock().unwrap();
            match (request.method.as_str(), request.path.as_str(), *made) {
                ("GET", "/v1/me/library/contains", Some(kept)) => Reply::json(format!("[{kept}]")),
                ("PUT" | "DELETE", "/v1/me/library", _) => {
                    *made = Some(request.method == "PUT");
                    Reply::lost()
                }
                _ => everything(request),
            }
        };
        let mut host = Host::allowed(&all_of(), api, State::default(), Arc::new(|_, _, _| Err(Missing::Engine)), Vault::default());
        host.until("the start", |host| host.session.rests() && host.settled() && host.state.library.home.ready().is_some());
        (edit.before)(&mut host);
        let was = (edit.shows)(&host);
        (edit.press)(&mut host);
        host.until("the answers", |host| host.session.rests() && host.settled());
        assert_ne!((edit.shows)(&host), was, "{}: told {:?}", edit.name, host.state.saying());
    }
}

/// So many seconds go by, with a picture of the window whenever the session wants one and twice a second. Every row of
/// the page in front is drawn in each.
fn passes(host: &mut Host, seconds: f64) {
    let end = host.state.now + seconds;
    while host.state.now < end {
        let due = host.session.wake_at().unwrap_or(end).max(host.state.now + 0.05);
        host.state.now = due.min(host.state.now + 0.5).min(end);
        let page = host.state.nav.current().source(Service::Spotify);
        let shown = page.iter().filter(|_| host.state.visible).filter_map(|uri| host.collection(uri));
        for entry in shown.flat_map(|page| &page.entries) {
            let _ = host.state.saved.get(&entry.track.uri);
        }
        host.session.poll(&mut host.state);
        host.until("the answers", |host| host.session.rests() && !host.session.is_reading());
    }
}

/// How often a page is asked about while it fails, over ten minutes in which the window is left and looked at again
/// each minute.
#[test]
fn a_page_that_fails_is_not_asked_about_for_ever() {
    let troubles = [Status(403), Status(500), Busy(36_000), Says(200, "{}"), Lost];
    let failed = each(PAGES.len() * troubles.len(), |case| {
        let (way, trouble) = (&PAGES[case / troubles.len()], troubles[case % troubles.len()]);
        let about = format!("{}: {trouble:?}", way.name);
        let mood = Mood::default();
        let mut host = host_in(&mood);
        mood.turns(trouble, way.hits);
        (way.go)(&mut host);
        host.until(&about, |host| host.session.rests() && host.settled() && (way.shows)(host) != Stands::Waits);
        let asked = |host: &Host| host.spotify.requests.lock().unwrap().iter().filter(|request| (way.hits)(request)).count();
        let (first, all) = (asked(&host), but_words(&host).len());
        passes(&mut host, 60.0);
        let (stays, stood) = (asked(&host) - first, but_words(&host).split_off(all));
        for _ in 0..10 {
            host.state.visible = false;
            passes(&mut host, 59.0);
            host.state.visible = true;
            passes(&mut host, 1.0);
        }
        // The player is looked at twelve times a minute. Its queue also says what comes after the song that is on, which
        // is tried three times.
        let most = if way.name == "the queue" { 3 } else { 0 };
        assert!(stays <= most && stood.len() < 17, "{about}: {stays} more in a minute, {} in all: {stood:?}", stood.len());
        let returns = asked(&host) - first - stays;
        assert!(returns <= if trouble == Busy(36_000) { 0 } else { 10 }, "{about}: {returns} more in ten returns");
    });
    assert!(failed.is_empty(), "{} failed:\n{}", failed.len(), failed.join("\n"));
}

/// Whatever is open, a window nobody sees asks for nothing.
#[test]
fn a_hidden_window_asks_for_nothing() {
    let failed = each(PAGES.len(), |case| {
        let way = &PAGES[case];
        let mut host = host_in(&Mood::default());
        (way.go)(&mut host);
        host.until(way.name, |host| host.session.rests() && host.settled() && (way.shows)(host) != Stands::Waits);
        passes(&mut host, 30.0);
        host.state.visible = false;
        // The rows that came into sight last are asked about together, a moment after.
        passes(&mut host, 1.0);
        let before = but_words(&host).len();
        passes(&mut host, 7_200.0);
        assert_eq!(but_words(&host).split_off(before), Vec::<String>::new(), "{}", way.name);
    });
    assert!(failed.is_empty(), "{} failed:\n{}", failed.len(), failed.join("\n"));
}

/// Spotify is in trouble from the first question on.
#[test]
fn a_start_into_trouble_ends_in_words_and_a_second_try_works() {
    let hits: [(&str, Hits); 7] = [
        ("everything", |request| request.path.starts_with("/v1/")),
        ("the account", |request| ends(request, "/v1/me")),
        ("the playlists", |request| ends(request, "/v1/me/playlists")),
        ("the albums", |request| ends(request, "/v1/me/albums")),
        ("what was played", |request| ends(request, "/recently-played")),
        ("the artists", |request| ends(request, "/top/artists")),
        ("the player", |request| ends(request, "/v1/me/player")),
    ];
    let failed = each(hits.len() * TROUBLES.len(), |case| {
        let ((part, hits), trouble) = (hits[case / TROUBLES.len()], TROUBLES[case % TROUBLES.len()]);
        let about = format!("{part}: {trouble:?}");
        let mood = Mood::default();
        mood.turns(trouble, hits);
        let own = mood.clone();
        let mut host = Host::start(move |request| own.answer(request, &everything));
        host.until(&about, |host| host.session.rests() && host.settled());
        let shown = |host: &Host| {
            let library = &host.state.library;
            [stands(&library.home), stands(&library.playlists), stands(&library.albums)]
        };
        let (stood, asked) = (shown(&host), host.lines().len());
        assert!(asked < 30, "{about}: {asked} requests");
        assert_eq!(host.session.expired(), trouble == Status(401), "{about}: expired");
        if trouble == Status(401) {
            return;
        }
        assert!(!stood.iter().any(|stands| matches!(stands, Stands::Waits | Stands::Unasked)), "{about}: {stood:?}");
        if trouble == Busy(36_000) {
            return;
        }
        mood.passes();
        host.send(Intent::LoadLibrary);
        host.until(&about, |host| host.session.rests() && host.settled());
        assert_eq!(shown(&host), [Stands::Here, Stands::Here, Stands::Here], "{about}: the second try");
    });
    assert!(failed.is_empty(), "{} failed:\n{}", failed.len(), failed.join("\n"));
}

/// What a list may hold.
fn odd() -> Vec<String> {
    let plain = |name: &str| track(name, "DaftPunk", "Discovery");
    let but = |name: &str, what: &str, with: Value| {
        let mut song: Value = serde_json::from_str(&plain(name)).unwrap();
        song[what] = with;
        song.to_string()
    };
    let tape = r#"{"album":{"album_type":null,"id":null,"images":[],"name":"Mine","uri":null,"artists":[]},
        "artists":[{"id":null,"name":"Me","uri":null}],"duration_ms":1000,"explicit":false,"id":null,"is_local":true,
        "name":"Tape","type":"track","uri":"spotify:local:Me:Mine:Tape:1"}"#;
    let talk = r#"{"type":"episode","id":"0000000000000000000007","uri":"spotify:episode:0000000000000000000007",
        "name":"Talk","duration_ms":1000,"explicit":false,"images":[],"show":{"name":"Show"}}"#;
    let uri = format!("spotify:album:{}", id("Bare"));
    let bare = serde_json::json!({ "id": id("Bare"), "name": null, "images": null, "uri": uri, "artists": null });
    vec![
        "null".into(),
        plain("First"),
        tape.into(),
        talk.into(),
        plain("Second"),
        plain("First"),
        but("Albumless", "album", Value::Null),
        but("Bare", "album", bare),
        but("Nobodys", "artists", Value::Null),
        but("Everybodys", "artists", serde_json::json!([])),
        but("Gone", "is_playable", false.into()),
        but("Endless", "duration_ms", u32::MAX.into()),
        but("Timeless", "duration_ms", Value::Null),
        but("Hebrew", "name", "שיר השירים".into()),
        but("Arabic", "name", "أغنية".into()),
        but("Emoji", "name", "👩\u{200d}👩\u{200d}👧\u{200d}👦🎵".into()),
        but("Long", "name", "Ж".repeat(500).into()),
        but("Nameless", "name", "".into()),
        "7".into(),
        "{}".into(),
        r#"{"track":"what?"}"#.into(),
        plain("Last"),
    ]
}

/// Songs of every kind that Spotify's lists hold, on each page that lists songs. A press on a row starts that row.
#[test]
fn whatever_a_list_holds_each_of_its_rows_starts_itself() {
    let songs = odd();
    // An album has nothing in it that can't be shown.
    let shown = |song: &&String| serde_json::from_str::<tint_web::Track>(song).is_ok_and(|song| song.is_catalog_track());
    let album: Vec<String> = songs.iter().filter(shown).cloned().collect();
    let (whole, listed) = (album.clone(), songs.clone());
    let api = move |request: &Request| {
        let wrapped = |name: &str, place: usize| format!(r#"{{"added_at":null,"{name}":{}}}"#, songs[place]);
        match (request.method.as_str(), request.path.as_str()) {
            ("GET", path) if path.ends_with("/items") => slice(request, songs.len(), 100, |place| wrapped("item", place)),
            ("GET", "/v1/me/tracks") => slice(request, songs.len(), 50, |place| wrapped("track", place)),
            ("GET", "/v1/search") => Reply::json(format!(r#"{{"tracks":{}}}"#, page(&songs, songs.len(), 0, false))),
            ("GET", path) if path.starts_with("/v1/albums/") => {
                let about = album_ref("Discovery", "DaftPunk");
                let songs = page(&whole, whole.len(), 0, false);
                Reply::json(format!(r#"{{{},"tracks":{songs}}}"#, &about[1..about.len() - 1]))
            }
            _ => everything(request),
        }
    };
    let pages = [
        (Route::Playlist(id("Mine")), mine()),
        (Route::Songs, Library::SONGS.to_owned()),
        (Route::Album(id("Discovery")), format!("spotify:album:{}", id("Discovery"))),
        (Route::Artist(id("DaftPunk")), format!("spotify:artist:{}", id("DaftPunk"))),
    ];
    for (route, uri) in pages {
        let mut host = Host::start(api.clone());
        host.until("the start", |host| host.session.rests() && host.settled());
        opens(&mut host, route);
        host.rest();
        let page = host.collection(&uri).unwrap_or_else(|| panic!("{uri}: {:?}", page_of(&host, uri.clone())));
        let rows: Vec<Entry> = page.entries.clone();
        for (index, row) in rows.iter().enumerate().filter(|(_, row)| row.track.playable) {
            let before = host.to("PUT", "/v1/me/player/play").len();
            host.send(Intent::Play(Play::InContext { context: uri.clone(), track: row.track.clone(), index: Some(index) }));
            host.until("the start", |host| host.to("PUT", "/v1/me/player/play").len() > before && host.settled());
            let start = host.to("PUT", "/v1/me/player/play")[before].json();
            let place = start["offset"]["position"].as_u64().map(|place| place as usize);
            let whole = if uri.contains(":album:") { &album } else { &listed };
            let started = match (start["uris"].as_array(), place) {
                (Some(songs), place) => songs[place.unwrap_or(0)].clone(),
                (None, Some(place)) => serde_json::from_str::<Value>(&whole[place]).unwrap()["uri"].clone(),
                (None, None) => start["offset"]["uri"].clone(),
            };
            assert_eq!(started, row.track.uri, "{uri}, row {index}: {start}");
        }
    }
}

/// Whatever is on its way as the account is signed out of, every thread ends, and none goes on asking.
#[test]
fn nothing_goes_on_once_the_session_has_ended() {
    let failed = each(PAGES.len() + COMMANDS.len() + EDITS.len(), |case| {
        let (gate, shut) = (Gate::default(), Arc::new(AtomicBool::new(false)));
        let (held, holds) = (gate.clone(), shut.clone());
        let (wake, woken) = waker();
        let spotify = Spotify::start(Arc::new(move |request| {
            if holds.load(SeqCst) && request.path != "/api/token" {
                held.wait();
            }
            everything(request).or_else(|| anything(request))
        }));
        let (mut state, port, vault) = (State::default(), spotify.port, Vault::default());
        let (remote, lyrics, alike) = (Remote::local(port), Source::local(port), crate::alike::Source::local(port));
        let finder: Finder = Arc::new(|_, _, _| Err(Missing::Engine));
        let (client, history) = (client(&spotify, &all_of()), Keeper::new(vault.clone()));
        let setup = Setup::among(client, remote, lyrics, alike, finder, vault, history);
        let session = Session::open(setup, Covers::new(Pictures::default, wake.clone()), &mut state, wake.clone());
        let mut host = Host { spotify, session, state, woken };
        host.until("the start", |host| host.session.rests() && host.settled() && host.state.library.home.ready().is_some());
        let (name, before, go) = match PAGES.get(case) {
            Some(way) => (way.name, stays as fn(&mut Host), way.go),
            None => {
                let change = COMMANDS.iter().chain(&EDITS).nth(case - PAGES.len()).unwrap();
                (change.name, change.before, change.press)
            }
        };
        before(&mut host);
        host.until("what it takes", |host| host.session.rests() && host.settled());
        shut.store(true, SeqCst);
        let asked = but_words(&host).len();
        go(&mut host);
        host.until("it is asked", |host| but_words(host).len() > asked);
        let Host { spotify, session, state: _state, .. } = host;
        session.sign_out();
        drop(session);
        let at = spotify.requests.lock().unwrap().len();
        gate.open();
        let deadline = Instant::now() + Duration::from_secs(5);
        while Arc::strong_count(&wake) > 1 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(2));
        }
        let asked: Vec<String> = spotify.requests.lock().unwrap()[at..].iter().map(Request::line).filter(|line| !for_words(line)).collect();
        assert_eq!(Arc::strong_count(&wake), 1, "{name}: threads that go on, {asked:?}");
        assert!(asked.len() < 6, "{name}: {asked:?}");
    });
    assert!(failed.is_empty(), "{} failed:\n{}", failed.len(), failed.join("\n"));
}

/// More of what is here in part: what it asks, how it is asked for, how much is here and whether more is on its way.
struct More {
    name: &'static str,
    hits: Hits,
    before: fn(&mut Host),
    press: fn(&mut Host),
    shows: fn(&Host) -> (usize, bool),
    again: fn(&mut Host),
}

fn long() -> String {
    format!("spotify:playlist:{}", id("Long"))
}

fn daft_punk() -> String {
    format!("spotify:artist:{}", id("DaftPunk"))
}

fn rows_of(host: &Host, uri: &str) -> (usize, bool) {
    let page = host.collection(uri).unwrap();
    (page.entries.len(), page.loading)
}

const MORE: [More; 5] = [
    More {
        name: "a playlist",
        hits: |request| ends(request, "/items"),
        before: |host| opens(host, Route::Playlist(id("Long"))),
        press: |host| host.act(Action::More { list: long(), all: true }),
        shows: |host| rows_of(host, &long()),
        again: |host| host.show(Route::Playlist(id("Long"))),
    },
    More {
        name: "Liked Songs",
        hits: |request| ends(request, "/v1/me/tracks"),
        before: |host| opens(host, Route::Songs),
        press: |host| host.act(Action::More { list: Library::SONGS.into(), all: true }),
        shows: |host| rows_of(host, Library::SONGS),
        again: |host| host.show(Route::Songs),
    },
    More {
        name: "an artist's songs",
        hits: |request| ends(request, "/v1/search"),
        before: |host| opens(host, Route::Artist(id("DaftPunk"))),
        press: |host| host.act(Action::More { list: daft_punk(), all: false }),
        shows: |host| rows_of(host, &daft_punk()),
        again: stays,
    },
    More {
        name: "an artist's releases",
        hits: |request| ends(request, "/albums"),
        before: |host| opens(host, Route::Releases(id("DaftPunk"))),
        press: |host| host.act(Action::Releases { artist: daft_punk(), of: None, upto: 60 }),
        shows: |host| {
            let all = &host.collection(&daft_punk()).unwrap().releases;
            (all.listed(None).0.len(), all.kinds.iter().any(|kind| kind.loading))
        },
        again: stays,
    },
    More {
        name: "a search",
        hits: |request| ends(request, "/v1/search"),
        before: searches,
        press: |host| host.send(Intent::Search(tint_ui::search::Action::More)),
        shows: |host| host.state.search.results.ready().map(|found| (found.songs.len(), found.loading_more)).unwrap(),
        again: stays,
    },
];

/// What is here stays when more of it fails, and more can be had once Spotify is well again.
#[test]
fn a_list_keeps_what_it_has_when_more_of_it_fails_and_goes_on_later() {
    let failed = each(MORE.len() * TROUBLES.len(), |case| {
        let (more, trouble) = (&MORE[case / TROUBLES.len()], TROUBLES[case % TROUBLES.len()]);
        let about = format!("{}: {trouble:?}", more.name);
        let mood = Mood::default();
        let mut host = host_in(&mood);
        (more.before)(&mut host);
        let at_rest = |host: &Host| host.session.rests() && host.settled() && !host.state.search.looking;
        host.until(&about, at_rest);
        let (here, _) = (more.shows)(&host);
        mood.turns(trouble, more.hits);
        let asked = host.lines().len();
        (more.press)(&mut host);
        host.until(&about, at_rest);
        let ((then, waits), asked) = ((more.shows)(&host), host.lines().len() - asked);
        assert!(then >= here && !waits, "{about}: {here}, then {then}, waits {waits}");
        assert!(asked < 20, "{about}: {asked} requests");
        if trouble == Once(401) {
            assert!(then > here, "{about}: {here} still");
        }
        // One with nothing in it says that this was all.
        if matches!(trouble, Status(401) | Busy(36_000)) || matches!(trouble, Says(200, body) if body.starts_with(['{', '['])) {
            return;
        }
        mood.passes();
        (more.again)(&mut host);
        host.until(&about, at_rest);
        (more.press)(&mut host);
        host.until(&about, at_rest);
        assert!((more.shows)(&host).0 > here, "{about}: {here} for good");
    });
    assert!(failed.is_empty(), "{} failed:\n{}", failed.len(), failed.join("\n"));
}

/// Every file that was kept is damaged while Tint is closed: all there is shows all the same.
#[test]
fn damaged_files_do_no_harm() {
    // Out of the address at the top of a file, where it has one, and the rest of it.
    type Damage = fn(&[u8], &[u8]) -> Vec<u8>;
    let damages: [(&str, Damage); 8] = [
        ("empty", |_, _| Vec::new()),
        ("zeros", |top, rest| vec![0; top.len() + rest.len()]),
        ("cut", |top, rest| [top, &rest[..rest.len() / 2]].concat()),
        ("no text", |top, _| [top, &[0xff, 0xfe, 0]].concat()),
        ("null", |top, _| [top, b"null"].concat()),
        ("an object", |top, _| [top, b"{}"].concat()),
        ("a list", |top, _| [top, b"[]"].concat()),
        ("others", |top, _| [top, &br#"{"items":[null,{},7],"total":-1,"next":4}"#[..]].concat()),
    ];
    let failed = each(damages.len(), |case| {
        let (about, damage) = damages[case];
        let runs = Runs::new(&format!("damaged-{case}"));
        let mut host = runs.first_with(&all_of(), everything);
        let visit = |host: &mut Host| {
            for way in &PAGES {
                (way.go)(host);
                host.until(way.name, |host| host.session.rests() && host.settled() && (way.shows)(host) != Stands::Waits);
                assert_eq!((way.shows)(host), Stands::Here, "{about}: {}", way.name);
            }
        };
        visit(&mut host);
        let spotify = runs.closed(host);
        let answers = runs.vault.cache("Answers").unwrap();
        let files = |folder| fs::read_dir(folder).unwrap().flatten().map(|file| file.path()).filter(|path| path.is_file());
        let kept: Vec<_> = files(answers.as_path()).chain(files(runs.vault.folder().unwrap())).collect();
        assert!(kept.len() > 15, "{about}: {kept:?}");
        for path in kept {
            let file = fs::read(&path).unwrap();
            let top = if path.starts_with(&answers) { file.iter().position(|byte| *byte == b'\n').unwrap() + 1 } else { 0 };
            fs::write(&path, damage(&file[..top], &file[top..])).unwrap();
        }
        visit(&mut runs.start_with(&all_of(), spotify));
    });
    assert!(failed.is_empty(), "{} failed:\n{}", failed.len(), failed.join("\n"));
}
