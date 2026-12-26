//! What Spotify answered is there in the next run, before Spotify has said a word: what of it is
//! shown, what is asked for all the same, and what becomes of it when that has changed.

use super::pages::{Stored, account, discography, meet, rows};
use super::*;
use crate::shelf::{self, Answers};
use std::fs::{self, File};
use std::path::PathBuf;
use std::sync::atomic::Ordering::SeqCst;
use tint_ui::settings::Range;
use tint_ui::transport::{Command, Playback};

/// One computer, on which Tint is started more than once.
struct Runs {
    folder: PathBuf,
    vault: Vault,
}

impl Runs {
    fn new(name: &str) -> Runs {
        let folder = std::env::temp_dir().join(format!("tint-rune-kept-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        Runs { vault: Vault::at(folder.clone()), folder }
    }

    fn first(&self, api: impl Fn(&Request) -> Option<Reply> + Send + Sync + 'static) -> Host {
        self.start(Spotify::start(Arc::new(api)))
    }

    /// Tint is closed and opened again.
    fn next(&self, host: Host) -> Host {
        self.start(self.closed(host))
    }

    /// Tint is closed. What it asked for until then is forgotten.
    fn closed(&self, host: Host) -> Spotify {
        self.vault.flush();
        host.spotify.requests.lock().unwrap().clear();
        host.spotify
    }

    fn start(&self, spotify: Spotify) -> Host {
        Host::at(spotify, SCOPE, State::default(), Arc::new(|_, _, _| Err(Missing::Engine)), self.vault.clone())
    }

    /// So many days pass for what is kept.
    fn pass(&self, days: u64) {
        self.pass_hours(days * 24);
    }

    fn pass_hours(&self, hours: u64) {
        self.vault.flush();
        for file in fs::read_dir(self.vault.cache("Answers").unwrap()).unwrap().flatten() {
            let written = file.metadata().unwrap().modified().unwrap();
            File::options().write(true).open(file.path()).unwrap().set_modified(written - Duration::from_secs(hours * 3600)).unwrap();
        }
    }
}

impl Drop for Runs {
    fn drop(&mut self) {
        // A save still on its way would make the folder again after it is gone.
        self.vault.flush();
        let _ = fs::remove_dir_all(&self.folder);
    }
}

/// It is about the library or a page, and neither a new token nor what plays.
fn about(request: &Request) -> bool {
    request.path.starts_with("/v1/") && request.path != "/v1/me/player"
}

/// Answers that wait until the test lets them go.
#[derive(Clone, Default)]
struct Slow {
    on: Arc<AtomicBool>,
    gate: Arc<Mutex<Gate>>,
}

impl Slow {
    /// From now on they wait.
    fn hold(&self) {
        *self.gate.lock().unwrap() = Gate::default();
        self.on.store(true, SeqCst);
    }

    fn let_go(&self) {
        self.on.store(false, SeqCst);
        self.gate.lock().unwrap().open();
    }

    fn wait(&self) {
        if self.on.load(SeqCst) {
            let gate = self.gate.lock().unwrap().clone();
            gate.wait();
        }
    }
}

fn library(host: &Host) -> (Vec<&str>, Vec<&str>, Option<&str>) {
    let library = &host.state.library;
    let cards = |cards: &'static str, shown: &Loadable<Vec<Card>>| assert!(shown.ready().is_some(), "{cards} aren't there");
    cards("the playlists", &library.playlists);
    cards("the albums", &library.albums);
    (titles(library.playlists.ready().unwrap()), titles(library.albums.ready().unwrap()), library.profile.as_ref().map(|profile| profile.name.as_str()))
}

/// The same song, played after Tint was closed.
fn since(played: String) -> String {
    played.replace("2026-11-30", "2099-11-30")
}

fn bar(host: &Host) -> Option<&str> {
    host.state.player.track.as_ref().map(|track| track.name.as_str())
}

// MARK: The song on the bar

/// The run before was closed on a song that was paused on another device, 83 seconds in. What
/// Spotify says from then on.
fn closed_on_voyager(runs: &Runs, then: impl Fn(&Request) -> Option<Reply> + Send + Sync + 'static) -> Spotify {
    let closed = Arc::new(AtomicBool::new(false));
    let next = closed.clone();
    let voyager = || playing(&track("Voyager", "DaftPunk", "Discovery"), false, 83_000);
    let mut host = runs.first(move |request| match request.path.as_str() {
        _ if next.load(SeqCst) => then(request),
        "/v1/me/player" => voyager(),
        _ => None,
    });
    host.until("the song and its colours", |host| {
        let cover = host.state.player.track.as_ref().and_then(|track| track.art.as_ref());
        host.settled() && cover.is_some_and(|cover| host.state.art.palette(cover).is_some())
    });
    // Its last question would else come to Spotify after `closed`, and be laid at the next run's door.
    host.until("whether it is liked", settled_on("Voyager"));
    host.session.keep_song(&host.state, true);
    closed.store(true, SeqCst);
    runs.closed(host)
}

/// It is asked whether this song is liked, which waits until it is settled which one is on.
fn settled_on(name: &str) -> impl Fn(&Host) -> bool {
    let song = id(name);
    move |host| host.session.rests() && host.to("GET", "/v1/me/library/contains").iter().any(|asked| asked.param("uris").is_some_and(|uris| uris.contains(&song)))
}

fn place(host: &Host) -> (Option<&str>, Playback, f64) {
    let player = &host.state.player;
    (bar(host), player.transport.playback, player.position_ms(host.state.now))
}

/// The words "Pick something to play" stood there for a second, and then the song came.
#[test]
fn the_song_tint_was_closed_on_is_on_the_bar_before_spotify_has_said_a_word() {
    let runs = Runs::new("closed-on");
    let slow = Slow::default();
    let waits = slow.clone();
    slow.hold();
    let mut host = runs.start(closed_on_voyager(&runs, move |request| {
        if request.path != "/v1/me/player" {
            return None;
        }
        waits.wait();
        playing(&track("Voyager", "DaftPunk", "Discovery"), false, 91_000)
    }));
    // Not a frame has been drawn.
    assert_eq!(place(&host), (Some("Voyager"), Playback::Paused, 83_000.0));
    let cover = host.state.player.track.as_ref().unwrap().art.clone().unwrap();
    assert!(host.state.art.palette(&cover).is_some(), "the window's colours come later");
    assert!(host.state.player.volume_available && host.state.player.transport.shuffle.is_some(), "the buttons beside it come later");
    let song = host.state.player.generation;
    host.until("everything else", |host| host.state.library.home.ready().is_some() && host.session.rests());
    assert_eq!(host.to("GET", "/v1/me/library/contains").len(), 0, "what is on is asked first");
    slow.let_go();
    host.until("Spotify's word", |host| place(host).2 == 91_000.0);
    assert_eq!((place(&host), host.state.player.generation), ((Some("Voyager"), Playback::Paused, 91_000.0), song), "it is the same song, and stays as it is");
    host.until("whether it is liked", settled_on("Voyager"));
}

/// Play is pressed as soon as there is a window, and it takes Spotify a second to say which device that is for.
#[test]
fn play_pressed_before_spotify_has_said_a_word_waits_for_it() {
    use Playback::{Loading, Paused, Playing};
    for (case, plays, presses, meanwhile, sent, then) in
        [("paused", false, 1, Loading, 1, Playing), ("plays", true, 1, Loading, 0, Playing), ("twice", false, 2, Paused, 0, Paused)]
    {
        let runs = Runs::new(&format!("early-{case}"));
        let slow = Slow::default();
        let waits = slow.clone();
        slow.hold();
        let mut host = runs.start(closed_on_voyager(&runs, move |request| {
            if !request.is("GET", "/v1/me/player") {
                return None;
            }
            waits.wait();
            playing(&track("Voyager", "DaftPunk", "Discovery"), plays, 91_000)
        }));
        (0..presses).for_each(|_| host.send(Intent::Transport(Command::TogglePlayPause)));
        assert_eq!(place(&host).1, meanwhile, "{case}");
        slow.let_go();
        host.until("Spotify's word", settled_on("Voyager"));
        host.until("its answers", Host::settled);
        assert_eq!((host.to("PUT", "/v1/me/player/play").len(), host.to("PUT", "/v1/me/player/pause").len(), place(&host).1), (sent, 0, then), "{case}");
    }

    // It can't be asked: what was pressed is given up, and said to be.
    let runs = Runs::new("early-refused");
    let mut host = runs.start(closed_on_voyager(&runs, |request| if request.path == "/v1/me/player" { Reply::status(500) } else { None }));
    host.send(Intent::Transport(Command::TogglePlayPause));
    host.until("why nothing plays", |host| host.message().is_some());
    assert_eq!(place(&host), (Some("Voyager"), Paused, 83_000.0));
}

/// Hours later no device is active, and Spotify names only the songs that were played.
#[test]
fn a_song_played_elsewhere_takes_the_place_of_the_one_tint_was_closed_on() {
    for (later, then) in [(false, ("Voyager", 83_000.0)), (true, ("Tonight", 0.0))] {
        let runs = Runs::new(if later { "elsewhere" } else { "nowhere" });
        let mut host = runs.start(closed_on_voyager(&runs, move |request| match request.path.as_str() {
            "/v1/me/player/recently-played" => {
                let tonight = played(&track("Tonight", "AphexTwin", "Drukqs"), None);
                Reply::json(page(&[if later { since(tonight) } else { tonight }], 1, 0, false))
            }
            _ => None,
        }));
        assert_eq!(bar(&host), Some("Voyager"));
        host.until("the last song", settled_on(then.0));
        assert_eq!(place(&host), (Some(then.0), Playback::Paused, then.1));
    }
}

/// The bar was empty from when the engine was up until Spotify had said where the account was.
#[test]
fn the_song_tint_was_closed_on_stays_on_the_bar_as_this_computers_engine_takes_over() {
    use super::here::{CONNECTED, Deck, chosen, finds, open_gate};
    for (on, then) in [(true, ("Teardrop", 20_000.0)), (false, ("Voyager", 83_000.0))] {
        let runs = Runs::new(if on { "engine-on" } else { "engine-off" });
        let slow = Slow::default();
        let waits = slow.clone();
        slow.hold();
        let spotify = closed_on_voyager(&runs, move |request| {
            if request.path != "/v1/me/player" {
                return None;
            }
            waits.wait();
            if on { playing(&track("Teardrop", "MassiveAttack", "Mezzanine"), false, 20_000) } else { None }
        });
        let deck = Arc::new(Deck::default());
        let finder = finds(&deck, Some("a-key"), runs.vault.clone(), open_gate());
        let mut host = Host::at(spotify, SCOPE, chosen(), finder, runs.vault.clone());
        host.until("the engine is started", |_| !deck.told.lock().unwrap().is_empty());
        deck.told();
        deck.says(CONNECTED);
        host.until("the bar is the engine's", |host| {
            assert_eq!(bar(host), Some("Voyager"));
            !host.state.connect.remote
        });
        assert!(!deck.told().contains(&"transfer".to_owned()));
        assert_eq!(place(&host), (Some("Voyager"), Playback::Paused, 83_000.0));
        slow.let_go();
        host.until("where the account was", settled_on(then.0));
        assert_eq!(place(&host), (Some(then.0), Playback::Paused, then.1));
    }

    // Play was pressed while the engine started.
    let runs = Runs::new("engine-early");
    let spotify = closed_on_voyager(&runs, |_| None);
    let deck = Arc::new(Deck::default());
    let mut host = Host::at(spotify, SCOPE, chosen(), finds(&deck, Some("a-key"), runs.vault.clone(), open_gate()), runs.vault.clone());
    host.send(Intent::Transport(Command::TogglePlayPause));
    assert_eq!(place(&host).1, Playback::Loading);
    host.until("the engine is started", |_| !deck.told.lock().unwrap().is_empty());
    deck.told();
    deck.says(CONNECTED);
    host.until("the bar is the engine's", |host| !host.state.connect.remote);
    assert_eq!(deck.told(), ["transfer"]);
}

/// The engine connects with the song playing already, all in one poll, and says from then on only
/// where it is, which the bar agrees with. The next start is to go on from there, not from where
/// the last one did.
#[test]
fn the_song_tint_was_closed_on_is_noted_anew_once_it_plays_here() {
    use super::here::{CONNECTED, Deck, chosen, finds, open_gate};
    let runs = Runs::new("engine-plays");
    let slow = Slow::default();
    let waits = slow.clone();
    slow.hold();
    let spotify = closed_on_voyager(&runs, move |request| {
        if request.path == "/v1/me/player" {
            waits.wait();
        }
        None
    });
    let deck = Arc::new(Deck::default());
    let mut host = Host::at(spotify, SCOPE, chosen(), finds(&deck, Some("a-key"), runs.vault.clone(), open_gate()), runs.vault.clone());
    host.until("the engine is started", |_| !deck.told.lock().unwrap().is_empty());
    assert_eq!(place(&host), (Some("Voyager"), Playback::Paused, 83_000.0));
    deck.says(CONNECTED);
    deck.plays("Voyager");
    host.session.poll(&mut host.state);
    let (song, playback, at) = place(&host);
    assert!((song, playback) == (Some("Voyager"), Playback::Playing) && at < 1_000.0, "{song:?} {playback:?} at {at}");

    deck.says(tint_player::CoreEvent::Position { position_ms: 60.0 });
    host.session.poll(&mut host.state);
    host.session.keep_song(&host.state, true);
    runs.vault.flush();
    let noted = Answers::of(&runs.vault).unwrap().song().map(|song| song.left);
    assert!(noted.as_ref().is_some_and(|left| left.track.name == "Voyager" && left.position_ms < 1_000.0), "{noted:?}");
    slow.let_go();
}

#[test]
fn the_song_on_the_bar_is_noted_as_it_changes_and_stops_and_goes_with_the_listener() {
    let runs = Runs::new("noted");
    let (paused, song) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new("Voyager")));
    let (stops, on) = (paused.clone(), song.clone());
    let mut host = runs.first(move |request| {
        let song = track(*on.lock().unwrap(), "DaftPunk", "Discovery");
        if request.path == "/v1/me/player" { playing(&song, !stops.load(SeqCst), 12_000) } else { None }
    });
    let noted = || {
        runs.vault.flush();
        let kept = Answers::of(&runs.vault).unwrap().song();
        kept.map(|song| (song.left.track.name, song.left.position_ms, song.palette.is_some()))
    };
    let look = |host: &mut Host, sees: fn(&Host) -> bool| {
        host.state.now += 60.0;
        host.until("the next look at the player", |host| sees(host) && host.settled());
    };
    host.until("its colours", |host| {
        let cover = host.state.player.track.as_ref().and_then(|track| track.art.as_ref());
        host.settled() && cover.is_some_and(|cover| host.state.art.palette(cover).is_some())
    });
    assert_eq!(noted(), Some(("Voyager".into(), 12_000.0, true)));
    *song.lock().unwrap() = "Aerodynamic";
    look(&mut host, |host| bar(host) == Some("Aerodynamic"));
    assert_eq!(noted(), Some(("Aerodynamic".into(), 12_000.0, true)));
    // It plays on, and is noted again where it stops. Five seconds on the next look is due: its answer
    // would be on its way as the song stops, and say that it plays.
    host.state.now += 4.0;
    host.session.poll(&mut host.state);
    assert_eq!(noted().unwrap().1, 12_000.0);
    paused.store(true, SeqCst);
    look(&mut host, |host| !host.state.player.clock.running);
    assert_eq!(noted(), Some(("Aerodynamic".into(), 12_000.0, true)));
    host.send(Intent::Seek { generation: host.state.player.generation, position_ms: 40_000.0 });
    host.session.keep_song(&host.state, true);
    assert_eq!(noted().unwrap().1, 40_000.0, "where it was as Tint closed");

    shelf::forget(&runs.vault);
    assert_eq!(noted(), None);
}

// MARK: The library

#[test]
fn the_library_is_there_before_spotify_has_said_a_word_and_then_as_spotify_has_it() {
    let runs = Runs::new("library");
    let (slow, later) = (Slow::default(), Arc::new(AtomicBool::new(false)));
    let (waits, changed) = (slow.clone(), later.clone());
    let mut host = runs.first(move |request| {
        if about(request) {
            waits.wait();
        }
        match request.path.as_str() {
            "/v1/me/playlists" if changed.load(SeqCst) => Reply::json(page(&[playlist("Mine", "me"), playlist("New", "me"), playlist("Radar", "spotify")], 3, 0, false)),
            "/v1/me/player/recently-played" if changed.load(SeqCst) => Reply::json(page(&[since(played(&track("Tonight", "AphexTwin", "Drukqs"), None))], 1, 0, false)),
            _ => None,
        }
    });
    host.rest();
    let home = host.state.library.home.clone();
    assert!(home.ready().is_some());

    slow.hold();
    later.store(true, SeqCst);
    let mut host = runs.next(host);
    // Not a frame has been drawn.
    assert_eq!(library(&host), (vec!["Mine", "Radar"], vec!["Discovery", "Homework"], Some("Fake Listener")));
    assert_eq!(host.state.library.home, home);
    assert_eq!(host.state.library.editable, [format!("spotify:playlist:{}", id("Mine"))]);
    // No device is active, and which song was on last is Spotify's to say: it may have been played on a phone.
    // The one Tint was closed on stands there meanwhile.
    host.until("a look at the player", Host::settled);
    assert_eq!(bar(&host), Some("Aerodynamic"));
    assert_eq!(host.state.library.home, home, "Home waits for all of its answers");

    slow.let_go();
    host.rest();
    assert_eq!(library(&host).0.len(), 3);
    let recent = &host.state.library.home.ready().unwrap().shortcuts;
    assert!(titles(recent).contains(&"Drukqs"), "{:?}", titles(recent));
    assert_eq!(bar(&host), Some("Tonight"));
    // Every part was asked for once: the first page of a list is never as good as new.
    for path in ["/v1/me", "/v1/me/playlists", "/v1/me/albums", "/v1/me/player/recently-played", "/v1/me/top/artists"] {
        assert_eq!(host.to("GET", path).len(), 1, "{path}");
    }
}

/// An account with these albums, fifty to a page as Spotify lists them, and a page for each of them.
/// The page from `fails` on isn't to be had.
fn with_albums(
    listed: &Arc<Mutex<Vec<String>>>,
    fails: &Arc<Mutex<Option<usize>>>,
) -> impl Fn(&Request) -> Option<Reply> + Send + Sync + 'static {
    let (listed, fails) = (listed.clone(), fails.clone());
    move |request| {
        if request.is("GET", "/v1/me/albums") {
            if request.offset() > 0 && Some(request.offset()) == *fails.lock().unwrap() {
                return Reply::status(500);
            }
            let listed = listed.lock().unwrap();
            let album = |at: usize| album_ref(&listed[at], "DaftPunk");
            let saved = |at: usize| format!(r#"{{"added_at":"2026-11-01T10:00:00Z","album":{}}}"#, album(at));
            return slice(request, listed.len(), request.param("limit")?.parse().ok()?, saved);
        }
        let name = request.path.strip_prefix("/v1/albums/")?.trim_start_matches('0');
        let mut album: Value = serde_json::from_str(&album_ref(name, "DaftPunk")).unwrap();
        album["tracks"] = serde_json::from_str(&page(&[], 0, 0, false)).unwrap();
        Reply::json(album.to_string())
    }
}

/// 160 of them: four pages.
fn many_albums() -> Arc<Mutex<Vec<String>>> {
    Arc::new(Mutex::new((0..160).map(|number| format!("Album{number}")).collect()))
}

/// Which pages of the saved albums were asked for, by where they begin. The small question which was
/// saved last isn't one.
fn pages_asked(host: &Host) -> Vec<usize> {
    let asked = host.to("GET", "/v1/me/albums");
    let pages = asked.iter().filter(|asked| asked.param("limit") == Some("50"));
    let mut pages: Vec<usize> = pages.map(Request::offset).collect();
    pages.sort();
    pages
}

const EVERY_PAGE: [usize; 4] = [0, 50, 100, 150];

/// Fifty saved albums are some 3 MB, as each brings its songs along, and all of them were read at every start.
#[test]
fn the_saved_albums_are_read_again_only_if_the_first_page_of_them_has_changed() {
    let runs = Runs::new("albums");
    let listed = many_albums();
    let mut host = runs.first(with_albums(&listed, &Arc::default()));
    host.rest();
    assert_eq!(pages_asked(&host), EVERY_PAGE);
    let before: Vec<String> = library(&host).1.into_iter().map(str::to_owned).collect();
    assert_eq!(before, *listed.lock().unwrap());

    let mut host = runs.next(host);
    host.rest();
    assert_eq!(pages_asked(&host), [0]);
    assert_eq!(library(&host).1, before);
    // Nor when Home is opened a while later.
    host.state.now += 700.0;
    host.show(Route::Home);
    host.rest();
    assert_eq!(pages_asked(&host), [0, 0]);
    assert_eq!(library(&host).1, before);

    // One more, and not where the first page would show it.
    listed.lock().unwrap().push("Late".into());
    let mut host = runs.next(host);
    host.rest();
    assert_eq!(pages_asked(&host), EVERY_PAGE);
    assert!(library(&host).1.contains(&"Late"));
}

/// As many added as taken out on a phone, none of them on the first page: that isn't seen at once.
#[test]
fn the_saved_albums_are_read_again_after_a_day_and_when_the_listener_asks_for_it() {
    let runs = Runs::new("albums-day");
    let listed = many_albums();
    let swap = |to: &str| listed.lock().unwrap()[120] = to.into();
    let mut host = runs.first(with_albums(&listed, &Arc::default()));
    host.rest();

    swap("Swapped");
    let mut host = runs.next(host);
    host.rest();
    assert_eq!((pages_asked(&host), library(&host).1.contains(&"Swapped")), (vec![0], false));
    host.spotify.requests.lock().unwrap().clear();
    host.send(Intent::LoadLibrary);
    host.rest();
    assert_eq!((pages_asked(&host), library(&host).1.contains(&"Swapped")), (EVERY_PAGE.to_vec(), true));

    // What was served from here is no younger for it.
    swap("Again");
    let mut host = runs.next(host);
    host.rest();
    assert_eq!(pages_asked(&host), [0]);
    runs.pass(1);
    let mut host = runs.next(host);
    host.rest();
    assert_eq!((pages_asked(&host), library(&host).1.contains(&"Again")), (EVERY_PAGE.to_vec(), true));
}

/// The first page and the number of them are the same after both.
#[test]
fn the_saved_albums_are_read_again_after_a_change_made_here() {
    let runs = Runs::new("albums-here");
    let listed = many_albums();
    let mut host = runs.first(with_albums(&listed, &Arc::default()));
    host.rest();
    let mut host = runs.next(host);
    host.show(Route::Album(id("Alive")));
    host.rest();
    assert_eq!(pages_asked(&host), [0]);
    for (album, saved) in [("Alive", true), ("Album120", false)] {
        host.act(Action::Save { album: format!("spotify:album:{}", id(album)), saved });
    }
    host.rest();
    listed.lock().unwrap()[120] = "Alive".into();
    let as_changed = |host: &Host| {
        let albums = library(host).1;
        assert_eq!((albums.len(), albums.contains(&"Alive"), albums.contains(&"Album120")), (160, true, false));
    };
    as_changed(&host);

    let mut host = runs.next(host);
    host.rest();
    assert_eq!(pages_asked(&host), EVERY_PAGE);
    as_changed(&host);
    let mut host = runs.next(host);
    host.rest();
    assert_eq!(pages_asked(&host), [0]);
    as_changed(&host);
}

/// A day after Spotify sent them they are read again, also where Tint was started in between.
#[test]
fn saved_albums_that_are_served_from_here_grow_no_younger_by_it() {
    let runs = Runs::new("albums-age");
    let listed = many_albums();
    let mut host = runs.first(with_albums(&listed, &Arc::default()));
    host.rest();
    for (hours, asked) in [(20, &EVERY_PAGE[..1]), (5, &EVERY_PAGE)] {
        runs.pass_hours(hours);
        host = runs.next(host);
        host.rest();
        assert_eq!(pages_asked(&host), asked);
    }
}

/// The press was lost, and what was served from here before it stayed up until the next load.
#[test]
fn a_library_reloaded_while_it_loads_is_read_again_after_that() {
    let runs = Runs::new("albums-press");
    let (listed, slow, renamed) = (many_albums(), Slow::default(), Arc::new(AtomicBool::new(false)));
    let (api, waits, other) = (with_albums(&listed, &Arc::default()), slow.clone(), renamed.clone());
    let mut host = runs.first(move |request| {
        if request.path == "/v1/me/top/artists" {
            waits.wait();
        }
        let reply = api(request)?;
        // By this name it is seen that the list has come. The album is the same one.
        let body = if other.load(SeqCst) { reply.body.replace(r#""name":"Album0""#, r#""name":"Fresh""#) } else { reply.body };
        Reply::json(body)
    });
    host.rest();
    listed.lock().unwrap()[120] = "Swapped".into();
    renamed.store(true, SeqCst);
    slow.hold();
    let mut host = runs.next(host);
    host.until("the list", |host| library(host).1.contains(&"Fresh"));
    assert_eq!((pages_asked(&host), library(&host).1.contains(&"Swapped")), (vec![0], false));
    // Pressed more than once, it is still read once.
    host.send(Intent::LoadLibrary);
    host.send(Intent::LoadLibrary);
    slow.let_go();
    host.rest();
    assert_eq!((pages_asked(&host), library(&host).1.contains(&"Swapped")), (vec![0, 0, 50, 100, 150], true));
}

/// One was saved on a phone after the first page had been read: all behind it moved by one, so the last
/// of that page came twice and the last of all not at all. Then it was taken out again.
#[test]
fn saved_albums_that_moved_while_they_were_read_are_all_read_in_the_next_run() {
    let runs = Runs::new("albums-moved");
    let (listed, moves) = (many_albums(), Arc::new(AtomicBool::new(true)));
    listed.lock().unwrap().truncate(150);
    let before = listed.lock().unwrap().clone();
    let longer = Arc::new(Mutex::new([vec!["Phone".to_owned()], before.clone()].concat()));
    let (api, moved, now) = (with_albums(&listed, &Arc::default()), with_albums(&longer, &Arc::default()), moves.clone());
    let mut host = runs.first(move |request| if request.offset() > 0 && now.load(SeqCst) { moved(request) } else { api(request) });
    host.rest();
    let shown = library(&host).1;
    assert_eq!((shown.iter().filter(|title| **title == "Album49").count(), shown.contains(&"Album149")), (2, false));

    moves.store(false, SeqCst);
    let mut host = runs.next(host);
    host.rest();
    assert_eq!(pages_asked(&host), [0, 50, 100]);
    assert_eq!(library(&host).1, before);
}

/// The list was on its way, and is from before the change. Spotify lists that a moment later, and not on
/// the first page.
#[test]
fn a_list_from_before_a_change_made_here_isnt_kept_as_the_whole_of_the_saved_albums() {
    let runs = Runs::new("albums-crossed");
    let (listed, slow) = (many_albums(), Slow::default());
    let (api, waits) = (with_albums(&listed, &Arc::default()), slow.clone());
    let mut host = runs.first(move |request| {
        if request.path == "/v1/me/albums" {
            waits.wait();
        }
        api(request)
    });
    host.rest();
    slow.hold();
    let mut host = runs.next(host);
    host.show(Route::Album(id("Alive")));
    host.until("the page of an album", |host| host.collection(&format!("spotify:album:{}", id("Alive"))).is_some());
    for (album, saved) in [("Alive", true), ("Album120", false)] {
        host.act(Action::Save { album: format!("spotify:album:{}", id(album)), saved });
    }
    slow.let_go();
    host.rest();
    listed.lock().unwrap()[120] = "Alive".into();

    let mut host = runs.next(host);
    host.rest();
    assert_eq!(pages_asked(&host), EVERY_PAGE);
    let albums = library(&host).1;
    assert_eq!((albums.len(), albums.contains(&"Alive"), albums.contains(&"Album120")), (160, true, false));
}

/// The small question says that there is another one, and the first page doesn't show it.
#[test]
fn all_saved_albums_are_read_when_their_number_says_that_one_is_missing() {
    let runs = Runs::new("albums-counted");
    let (listed, more) = (many_albums(), Arc::new(AtomicBool::new(false)));
    let (api, counts) = (with_albums(&listed, &Arc::default()), more.clone());
    let mut host = runs.first(move |request| {
        let reply = api(request)?;
        let small = request.param("limit") == Some("1") && counts.load(SeqCst);
        Reply::json(if small { reply.body.replace(r#""total":160"#, r#""total":161"#) } else { reply.body })
    });
    host.rest();
    listed.lock().unwrap()[120] = "Swapped".into();
    more.store(true, SeqCst);
    let mut host = runs.next(host);
    host.rest();
    assert_eq!(pages_asked(&host), [0]);
    host.state.now += 60.0;
    host.state.nav.select(Route::Albums);
    host.show(Route::Albums);
    host.rest();
    assert_eq!((pages_asked(&host), library(&host).1.contains(&"Swapped")), (vec![0, 0, 50, 100, 150], true));
}

/// Of three new pages two came. The first is then as it was before, and what is kept behind it isn't.
#[test]
fn saved_albums_that_came_in_part_are_all_read_in_the_next_run_and_home_is_there_at_once() {
    let runs = Runs::new("albums-part");
    let (listed, fails, slow) = (many_albums(), Arc::<Mutex<Option<usize>>>::default(), Slow::default());
    let (api, waits) = (with_albums(&listed, &fails), slow.clone());
    let mut host = runs.first(move |request| {
        if about(request) {
            waits.wait();
        }
        api(request)
    });
    host.rest();

    let before = listed.lock().unwrap().clone();
    listed.lock().unwrap().rotate_right(1);
    *fails.lock().unwrap() = Some(100);
    let mut host = runs.next(host);
    host.rest();
    assert!(pages_asked(&host).contains(&100));

    *listed.lock().unwrap() = before.clone();
    *fails.lock().unwrap() = None;
    slow.hold();
    let mut host = runs.next(host);
    // Not a frame has been drawn.
    assert!(host.state.library.home.ready().is_some());
    assert_eq!(library(&host).1.len(), 160);
    slow.let_go();
    host.rest();
    assert_eq!(pages_asked(&host), EVERY_PAGE);
    assert_eq!(library(&host).1, before);
}

/// Sixty saved albums, listed as Spotify does: each with its first fifty songs. All have two, but for Long
/// with 120 and Bare, which is listed without them.
fn with_songs(request: &Request) -> Option<Reply> {
    let count = |album: &str| if album == "Long" { 120 } else { 2 };
    let song = |album: &str, at: usize| album_track(&format!("{album}Song{at}"), "DaftPunk");
    let whole = |album: &str| {
        let (about, count) = (album_ref(album, "DaftPunk"), count(album));
        let songs: Vec<String> = (0..count.min(50)).map(|at| song(album, at)).collect();
        format!(r#"{{{},"tracks":{}}}"#, &about[1..about.len() - 1], page(&songs, count, 0, count > 50))
    };
    if request.is("GET", "/v1/me/albums") {
        return slice(request, 60, request.param("limit")?.parse().ok()?, |at| {
            let album = match at {
                1 => whole("Long"),
                2 => album_ref("Bare", "DaftPunk"),
                _ => whole(&format!("Album{at}")),
            };
            format!(r#"{{"added_at":"2026-11-01T10:00:00Z","album":{album}}}"#)
        });
    }
    let asked = request.path.strip_prefix("/v1/albums/")?;
    let name = asked.trim_end_matches("/tracks").trim_start_matches('0');
    if asked.ends_with("/tracks") { slice(request, count(name), 50, |at| song(name, at)) } else { Reply::json(whole(name)) }
}

/// Opens an album's page: how often the album was asked for, where the further pages of its songs that were
/// asked for begin, and how many songs there are in the end.
fn opened(host: &mut Host, album: &str) -> (usize, Vec<usize>, usize) {
    host.show(Route::Album(id(album)));
    host.rest();
    let path = format!("/v1/albums/{}", id(album));
    let further = host.to("GET", &format!("{path}/tracks")).iter().map(Request::offset).collect();
    let songs = rows(host, &format!("spotify:album:{}", id(album)));
    assert!(songs.iter().enumerate().all(|(at, song)| *song == format!("{album}Song{at}")), "{songs:?}");
    (host.to("GET", &path).len(), further, songs.len())
}

/// The list of the saved albums brings their songs along, and each was asked for again when it was opened.
#[test]
fn a_saved_album_that_was_never_opened_is_there_on_a_day_spotify_refuses_everything() {
    let runs = Runs::new("album-saved");
    let refuses = Arc::new(AtomicBool::new(false));
    let silent = refuses.clone();
    let mut host = runs.first(move |request| {
        if silent.load(SeqCst) && about(request) { Reply::status(500) } else { with_songs(request) }
    });
    host.rest();
    refuses.store(true, SeqCst);
    let mut host = runs.next(host);
    host.rest();
    // One of the first page of the list and one of the second.
    assert_eq!(["Album0", "Album55"].map(|album| opened(&mut host, album)), [(0, vec![], 2), (0, vec![], 2)]);
    let page = host.collection(&format!("spotify:album:{}", id("Album0"))).unwrap();
    assert!(page.note.is_none() && page.art.is_some() && page.title == "Album0");
}

#[test]
fn of_a_saved_album_only_what_its_list_didnt_bring_is_asked_for() {
    let runs = Runs::new("album-rest");
    let refuses = Arc::new(AtomicBool::new(false));
    let silent = refuses.clone();
    let mut host = runs.first(move |request| {
        if silent.load(SeqCst) && request.path == "/v1/me/albums" { Reply::status(500) } else { with_songs(request) }
    });
    host.rest();
    let mut host = runs.next(host);
    host.rest();
    assert_eq!(opened(&mut host, "Long"), (0, vec![50, 100], 120));
    assert_eq!(opened(&mut host, "Bare"), (1, vec![], 2), "an album without songs was shown");
    assert_eq!(opened(&mut host, "Unsaved"), (1, vec![], 2));

    // The list is as old as an album may be, and there is no new one.
    refuses.store(true, SeqCst);
    runs.pass(15);
    let mut host = runs.next(host);
    host.rest();
    assert_eq!(opened(&mut host, "Album0"), (1, vec![], 2));
}

/// Other songs in a playlist make it another picture, and in the sidebar the place of the one before
/// stood empty until that had come.
#[test]
fn a_playlist_has_its_picture_until_there_is_another() {
    let runs = Runs::new("picture");
    let (slow, later) = (Slow::default(), Arc::new(AtomicBool::new(false)));
    let (waits, changed) = (slow.clone(), later.clone());
    let mut host = runs.first(move |request| {
        waits.wait();
        let mine = playlist("Mine", "me");
        let mine = if changed.load(SeqCst) { mine.replace("https://covers.test/", "https://covers.test/new/") } else { mine };
        if request.path == "/v1/me/playlists" { Reply::json(page(&[mine], 1, 0, false)) } else { None }
    });
    host.rest();
    slow.hold();
    later.store(true, SeqCst);
    let mut host = runs.next(host);
    let picture = |host: &Host| host.state.library.playlists.ready().unwrap()[0].art.clone().unwrap();
    let before = picture(&host);
    let there = |host: &Host| host.state.art.get(&picture(host), 40.0).is_some();
    host.until("the picture that is kept", there);
    slow.let_go();
    host.until("another one", |host| {
        assert!(there(host), "its place is empty");
        picture(host) != before
    });
}

/// Spotify refuses an account everything for hours, as it once did the owner's.
#[test]
fn on_a_day_spotify_refuses_everything_there_is_what_was_there_the_day_before() {
    let runs = Runs::new("refused");
    let refuses = Arc::new(AtomicBool::new(false));
    let silent = refuses.clone();
    let mut host = runs.first(move |request| {
        if silent.load(SeqCst) && about(request) { Reply::in_hours(10) } else { discography(request, 12) }
    });
    host.show(Route::Album(id("Discovery")));
    host.rest();
    let (home, album) = (host.state.library.home.clone(), host.state.library.collection(&format!("spotify:album:{}", id("Discovery"))).clone());
    assert!(home.ready().is_some() && album.ready().is_some());

    refuses.store(true, SeqCst);
    let mut host = runs.next(host);
    host.until("a look at the player", Host::settled);
    host.rest();
    assert_eq!(host.state.library.home, home);
    assert_eq!(library(&host).0, ["Mine", "Radar"]);
    // The last of all songs, and not the first of those that Home has room for.
    assert_eq!(bar(&host), Some("Aerodynamic"));
    // An album doesn't change: nobody is asked.
    host.show(Route::Album(id("Discovery")));
    host.rest();
    assert_eq!(host.state.library.collection(&format!("spotify:album:{}", id("Discovery"))), &album);
    assert_eq!(host.to("GET", &format!("/v1/albums/{}", id("Discovery"))).len(), 0);

    // What is up is from the day before. Home asks again when it is opened, once Spotify may be asked.
    refuses.store(false, SeqCst);
    let mut host = runs.next(host);
    host.rest();
    let asked = host.to("GET", "/v1/me/top/artists").len();
    host.show(Route::Home);
    host.rest();
    assert_eq!((asked, host.to("GET", "/v1/me/top/artists").len()), (1, 1), "it was asked a moment ago");
}

#[test]
fn a_library_that_failed_to_load_is_asked_for_again_when_home_is_opened() {
    let runs = Runs::new("again");
    let refuses = Arc::new(AtomicBool::new(false));
    let silent = refuses.clone();
    let mut host = runs.first(move |request| if silent.load(SeqCst) && about(request) { Reply::status(500) } else { None });
    host.rest();
    refuses.store(true, SeqCst);
    let mut host = runs.next(host);
    host.rest();
    assert!(host.state.library.home.ready().is_some_and(|home| home.note.is_none()));
    refuses.store(false, SeqCst);
    host.show(Route::Album(id("Discovery")));
    host.show(Route::Home);
    host.rest();
    assert_eq!(host.to("GET", "/v1/me/top/artists").len(), 2);
}

/// Home is shown whole or not at all: what is missing of it would move the rest when it comes.
#[test]
fn home_waits_for_spotify_when_a_part_of_it_wasnt_kept() {
    let runs = Runs::new("part");
    let (slow, refuses) = (Slow::default(), Arc::new(AtomicBool::new(true)));
    let (waits, silent) = (slow.clone(), refuses.clone());
    let mut host = runs.first(move |request| {
        waits.wait();
        if request.path == "/v1/me/top/artists" && silent.load(SeqCst) { Reply::status(500) } else { None }
    });
    host.rest();
    refuses.store(false, SeqCst);
    slow.hold();
    let mut host = runs.next(host);
    assert_eq!(library(&host).0, ["Mine", "Radar"], "the sidebar is whole");
    assert_eq!(host.state.library.home, Loadable::Loading);
    slow.let_go();
    host.rest();
    assert_eq!(titles(&host.state.library.home.ready().unwrap().shelves[0].cards), ["DaftPunk", "MassiveAttack"]);
}

/// The covers of Home are decoded before there is a window: which they are, and how large, is noted as it is drawn.
#[test]
fn the_covers_home_was_drawn_with_are_noted_for_the_next_start_and_forgotten_with_the_listener() {
    let runs = Runs::new("first-page");
    let mut host = runs.first(|_| None);
    host.rest();
    // The stand-in has one cover for everything. A shortcut has it small and an album large.
    let cover = host.state.library.home.ready().unwrap().shortcuts[0].art.clone().unwrap();
    let draw = |host: &mut Host| {
        for side in [56.0, 160.0] {
            host.state.art.get(&cover, side);
        }
        host.session.poll(&mut host.state);
    };
    let noted = || {
        runs.vault.flush();
        shelf::first_page(&runs.vault)
    };
    draw(&mut host);
    draw(&mut host);
    host.until("the cover", |host| host.session.covers_waiting() == 0);
    assert_eq!(noted(), [], "no view has been built with it yet");
    draw(&mut host);
    assert_eq!(noted(), [(cover.clone(), 160)]);

    // What another page is drawn with says nothing of this one.
    host.state.nav.select(Route::Albums);
    for _ in 0..3 {
        host.state.art.get(&cover, 48.0);
        host.session.poll(&mut host.state);
    }
    assert_eq!(noted(), [(cover.clone(), 160)]);

    shelf::forget(&runs.vault);
    assert_eq!(noted(), []);
}

// MARK: Pages

#[test]
fn an_artists_page_is_there_at_once_and_has_what_came_out_since() {
    let runs = Runs::new("artist");
    let (slow, more) = (Slow::default(), Arc::new(AtomicBool::new(false)));
    let (waits, out) = (slow.clone(), more.clone());
    let mut host = runs.first(move |request| {
        let asks = request.path == "/v1/search" || request.path.contains("/artists/");
        if asks {
            waits.wait();
        }
        if out.load(SeqCst) && request.param("include_groups") == Some("album") {
            let albums = ["Tomorrow", "Homework", "Discovery"].map(|name| album_ref(name, "DaftPunk"));
            return Reply::json(page(&albums, 3, 0, false));
        }
        discography(request, 40)
    });
    let uri = meet(&mut host);
    let page = host.collection(&uri).unwrap().clone();
    let albums = |host: &Host| -> Vec<String> { host.collection(&uri).unwrap().releases.kinds[0].items.iter().map(|release| release.card.title.clone()).collect() };
    assert_eq!((page.entries.len(), albums(&host)), (10, vec!["Homework".to_owned(), "Discovery".into()]));

    // Within the hour nobody is asked.
    let mut host = runs.next(host);
    host.rest();
    meet(&mut host);
    assert!(!host.lines().iter().any(|line| line.contains("/v1/artists/") || line.contains("/v1/search")), "{:#?}", host.lines());
    assert_eq!(host.collection(&uri).unwrap(), &page);

    // Two days later the page is up while Spotify thinks, and stays as it is if there is nothing new.
    runs.pass(2);
    let mut host = runs.next(host);
    host.rest();
    slow.hold();
    host.show(Route::Artist(id("DaftPunk")));
    host.until("the page as it was", |host| host.collection(&uri).is_some());
    assert_eq!(host.collection(&uri).unwrap(), &page);
    // Its songs can be played meanwhile, and there are more of them to be had.
    assert!(!host.session.rests());
    slow.let_go();
    host.rest();
    assert_eq!(host.collection(&uri).unwrap(), &page, "the same page isn't built again");
    assert_eq!(host.to("GET", &format!("/v1/artists/{}/albums", id("DaftPunk"))).len(), 3);
    assert_eq!(host.to("GET", &format!("/v1/artists/{}", id("DaftPunk"))).len(), 0, "a name lasts two weeks");

    runs.pass(2);
    more.store(true, SeqCst);
    let mut host = runs.next(host);
    host.rest();
    slow.hold();
    host.show(Route::Artist(id("DaftPunk")));
    host.until("the page as it was", |host| host.collection(&uri).is_some());
    // The listener has asked for more songs by the time Spotify answers.
    host.act(Action::More { list: uri.clone(), all: false });
    slow.let_go();
    host.rest();
    assert_eq!(albums(&host), ["Tomorrow", "Homework", "Discovery"]);
    let now = host.collection(&uri).unwrap();
    assert!(now.revision > page.revision && !now.loading && now.entries.len() >= 10, "{} {} {}", now.revision, now.loading, now.entries.len());
}

/// What was kept of a page is no answer to why it can't be had now.
#[test]
fn an_artists_page_that_was_kept_stays_when_spotify_wont_answer() {
    let runs = Runs::new("artist-refused");
    let refuses = Arc::new(AtomicBool::new(false));
    let silent = refuses.clone();
    let mut host = runs.first(move |request| if silent.load(SeqCst) && about(request) { Reply::status(500) } else { discography(request, 12) });
    let uri = meet(&mut host);
    let page = host.collection(&uri).unwrap().clone();
    runs.pass(20);
    refuses.store(true, SeqCst);
    let mut host = runs.next(host);
    meet(&mut host);
    assert_eq!(host.collection(&uri), Some(&page));
    // One that was never open says why it isn't there.
    host.show(Route::Artist(id("AphexTwin")));
    host.rest();
    assert!(matches!(host.state.library.collection(&format!("spotify:artist:{}", id("AphexTwin"))), Loadable::Failed(_)));
}

/// An artist is opened, from Home's top artists (`ranked`) or from what a search found, and again in
/// the next run, on a day on which Spotify refuses everything and nothing has been searched for.
fn opened_in_both_runs(name: &str, ranked: bool) {
    let runs = Runs::new(name);
    let (slow, refuses) = (Slow::default(), Arc::new(AtomicBool::new(false)));
    let (waits, silent) = (slow.clone(), refuses.clone());
    let mut host = runs.first(move |request| {
        waits.wait();
        match request.path.as_str() {
            _ if silent.load(SeqCst) && about(request) => Reply::status(500),
            "/v1/me/top/artists" => Reply::json(page(&[artist(if ranked { "DaftPunk" } else { "MassiveAttack" })], 1, 0, false)),
            "/v1/search" if request.param("type") != Some("track") => Reply::json(format!(r#"{{"artists":{}}}"#, page(&[artist("DaftPunk")], 1, 0, false))),
            _ => discography(request, 12),
        }
    });
    host.until("home", |host| host.state.library.home.ready().is_some() && host.settled());
    if !ranked {
        host.state.search.field = rune::TextEdit::new("daft");
        host.send(Intent::Search(tint_ui::search::Action::Whole));
        host.until("what was found", |host| host.state.search.results.ready().is_some());
    }
    let uri = meet(&mut host);
    let page = host.collection(&uri).unwrap().clone();
    assert_eq!(page.entries.len(), 10);

    // Long enough for the songs and the releases to be asked for again.
    runs.pass(2);
    refuses.store(true, SeqCst);
    let mut host = runs.next(host);
    host.rest();
    slow.hold();
    host.show(Route::Artist(id("DaftPunk")));
    host.until("the page as it was", |host| host.collection(&uri).is_some());
    assert_eq!(host.collection(&uri), Some(&page));
    slow.let_go();
    host.rest();
    assert_eq!(host.collection(&uri), Some(&page), "a refusal says nothing of what is on it");
}

/// What was searched for isn't kept, so who they are has to be kept with their page.
#[test]
fn an_artist_opened_from_search_is_there_at_once_in_the_next_run() {
    opened_in_both_runs("artist-found", false);
}

/// Who they are is kept with the top artists.
#[test]
fn a_top_artist_opened_once_is_there_at_once_in_the_next_run() {
    opened_in_both_runs("artist-ranked", true);
}

#[test]
fn spotifys_ranking_is_there_at_once() {
    let runs = Runs::new("ranking");
    let slow = Slow::default();
    let waits = slow.clone();
    let mut host = runs.first(move |request| {
        if request.path == "/v1/me/top/tracks" {
            waits.wait();
            return Reply::json(page(&[track("Voyager", "DaftPunk", "Discovery")], 1, 0, false));
        }
        None
    });
    host.show(Route::Stats);
    host.rest();
    let ranking = host.state.stats.ranking(Range::Weeks).clone();
    assert!(ranking.ready().is_some());
    slow.hold();
    let mut host = runs.next(host);
    host.show(Route::Stats);
    host.until("the ranking of the last run", |host| host.state.stats.ranking(Range::Weeks).ready().is_some());
    assert_eq!(host.state.stats.ranking(Range::Weeks), &ranking);
    slow.let_go();
    host.rest();
    assert_eq!(host.to("GET", "/v1/me/top/tracks").len(), 1);
}

// MARK: Lists

/// The songs of a playlist go with its version. Where that is still the same, they aren't asked for.
#[test]
fn a_playlist_is_there_at_once_and_is_read_again_only_if_it_has_changed() {
    let runs = Runs::new("playlist");
    let (list, slow) = (Stored::of("Mine", &["One", "Two", "Three"]), Slow::default());
    let (waits, path) = (slow.clone(), list.path());
    let open = |host: &mut Host| host.show(Route::Playlist(id("Mine")));
    let uri = list.uri();
    let asked = |host: &Host| (host.to("GET", &list.path()).len(), host.to("GET", &list.items()).len());
    let mut host = runs.first(account(&[&list], move |request| {
        if request.path.starts_with(&path) {
            waits.wait();
        }
        None
    }));
    host.rest();
    open(&mut host);
    host.rest();
    assert_eq!((rows(&host, &uri), asked(&host)), (list.songs(), (1, 1)));

    slow.hold();
    let mut host = runs.next(host);
    host.rest();
    open(&mut host);
    host.until("the songs of the last run", |host| rows(host, &uri).len() == 3);
    let page = host.collection(&uri).unwrap();
    assert_eq!((page.count(), page.more, page.loading, page.editable), (3, false, false, true));
    slow.let_go();
    host.rest();
    assert_eq!((rows(&host, &uri), asked(&host)), (list.songs(), (1, 0)));

    // On a phone a song is put in.
    list.change(|songs| songs.insert(0, Some("New".into())));
    slow.hold();
    let mut host = runs.next(host);
    host.until("the library", |host| host.state.library.home.ready().is_some());
    open(&mut host);
    host.until("the songs of the last run", |host| rows(host, &uri) == ["One", "Two", "Three"]);
    slow.let_go();
    host.until("the new song", |host| {
        assert!(rows(host, &uri).len() >= 3, "the page emptied");
        host.session.rests()
    });
    assert_eq!((rows(&host, &uri), asked(&host).1), (list.songs(), 1));

    // It is those that the next run has, with nothing to ask for.
    let mut host = runs.next(host);
    host.rest();
    open(&mut host);
    host.rest();
    assert_eq!((rows(&host, &uri), asked(&host)), (list.songs(), (1, 0)));

    // Changed from here, what was kept of it isn't it any more.
    host.act(Action::Remove { playlist: uri.clone(), song: song_uri("Two") });
    host.rest();
    assert_eq!(rows(&host, &uri), ["New", "One", "Three"]);
    slow.hold();
    let mut host = runs.next(host);
    host.until("the library", |host| host.state.library.home.ready().is_some());
    open(&mut host);
    host.until("a question for its songs", |host| asked(host).1 == 1);
    assert_eq!(rows(&host, &uri), Vec::<String>::new());
    slow.let_go();
    host.rest();
    assert_eq!((rows(&host, &uri), list.songs()), (list.songs(), vec!["New".to_owned(), "One".into(), "Three".into()]));
}

/// A long one has its first screen at once, and the next hundred after it from Spotify.
#[test]
fn a_long_playlist_goes_on_from_what_was_kept() {
    let runs = Runs::new("long");
    let list = Stored::long("Long", 250);
    let uri = list.uri();
    let mut host = runs.first(account(&[&list], |_| None));
    host.rest();
    host.show(Route::Playlist(id("Long")));
    host.rest();
    host.act(Action::More { list: uri.clone(), all: false });
    host.rest();
    assert_eq!(rows(&host, &uri).len(), 200);
    let mut host = runs.next(host);
    host.rest();
    host.show(Route::Playlist(id("Long")));
    // Whoever sorts it wants all of it, and doesn't wait for what the page says first.
    host.act(Action::More { list: uri.clone(), all: true });
    host.rest();
    assert_eq!(rows(&host, &uri), list.songs());
    let offsets: Vec<usize> = host.to("GET", &list.items()).iter().map(Request::offset).collect();
    assert_eq!(offsets, [100, 200]);
}

// MARK: The later songs of a playlist

/// Opens the playlist called Long and sorts it, which takes all of it.
fn sort(host: &mut Host, list: &Stored) {
    host.show(Route::Playlist(id("Long")));
    host.act(Action::More { list: list.uri(), all: true });
}

/// The same in a run that has its library, to the end.
fn sorted(host: &mut Host, list: &Stored) {
    host.rest();
    sort(host, list);
    host.rest();
}

/// Only opens it, which takes its first hundred.
fn looked_at(host: &mut Host, list: &Stored) {
    host.rest();
    host.show(Route::Playlist(list.uri().rsplit(':').next().unwrap().into()));
    host.rest();
}

/// From where on its songs were asked for, in order.
fn asked_from(host: &Host, list: &Stored) -> Vec<usize> {
    let mut offsets: Vec<usize> = host.to("GET", &list.items()).iter().map(Request::offset).collect();
    offsets.sort_unstable();
    offsets
}

/// It is asked which version of the playlist Spotify has.
fn for_version(request: &Request, list: &Stored) -> bool {
    request.is("GET", &list.path()) && request.param("fields") == Some("snapshot_id")
}

fn put_in_front(list: &Stored, song: &str) {
    list.change(|songs| songs.insert(0, Some(song.into())));
}

impl Runs {
    /// Tint is opened again an hour later. Until then Spotify has got over every change.
    fn later(&self, host: Host) -> Host {
        let spotify = self.closed(host);
        self.pass_hours(1);
        self.start(spotify)
    }
}

/// The first run notes its version, the next one is sure of that and keeps the songs behind the first.
#[test]
fn a_long_playlist_that_hasnt_changed_is_sorted_without_asking_for_a_song() {
    let runs = Runs::new("sorted");
    let list = Stored::long("Long", 1000);
    let mut host = runs.first(account(&[&list], |_| None));
    sorted(&mut host, &list);
    let before = rows(&host, &list.uri());
    assert_eq!((&before, asked_from(&host, &list).len()), (&list.songs(), 10));
    // Kept for fourteen days, and not a moment longer for having been read.
    for (hours, asked) in [(1, 9), (0, 0), (13 * 24, 0), (24, 9), (0, 0)] {
        let spotify = runs.closed(host);
        runs.pass_hours(hours);
        host = runs.start(spotify);
        sorted(&mut host, &list);
        assert_eq!(rows(&host, &list.uri()), before);
        let questions = (asked_from(&host, &list).len(), host.to("GET", &list.path()).len());
        assert_eq!(questions, (asked, 1), "after {hours} hours more");
    }
}

/// Only the top of it is looked at after it has changed, so the songs behind that are still those of before.
#[test]
fn the_later_songs_of_a_playlist_arent_taken_for_those_of_another_version() {
    let runs = Runs::new("versions");
    let list = Stored::long("Long", 250);
    let mut host = runs.first(account(&[&list], |_| None));
    sorted(&mut host, &list);
    let mut host = runs.later(host);
    sorted(&mut host, &list);
    put_in_front(&list, "New");
    let mut host = runs.next(host);
    looked_at(&mut host, &list);
    assert_eq!(asked_from(&host, &list), [0]);
    let mut host = runs.later(host);
    sorted(&mut host, &list);
    assert_eq!((rows(&host, &list.uri()), asked_from(&host, &list)), (list.songs(), vec![100, 200]));
}

/// Spotify can go on naming the version before for up to a minute after a change.
#[test]
fn a_song_put_in_on_a_phone_is_there_once_spotify_names_the_new_version() {
    for whole in [true, false] {
        let runs = Runs::new(&format!("behind-{whole}"));
        let list = Stored::long("Long", 250);
        let (behind, asked) = (Arc::new(AtomicBool::new(false)), list.clone());
        let late = behind.clone();
        let mut host = runs.first(account(&[&list], move |request| {
            (late.load(SeqCst) && for_version(request, &asked)).then(|| Reply::json(r#"{"snapshot_id":"v0"}"#)).flatten()
        }));
        looked_at(&mut host, &list);
        let mut host = runs.later(host);
        looked_at(&mut host, &list);
        host.act(Action::More { list: list.uri(), all: whole });
        host.rest();
        let before = list.songs();
        put_in_front(&list, "New");
        behind.store(true, SeqCst);
        let mut host = runs.next(host);
        sorted(&mut host, &list);
        if whole {
            // All of it is as it was, and nothing of it as it is now.
            assert_eq!((rows(&host, &list.uri()), asked_from(&host, &list)), (before, vec![]));
        } else {
            // The last are Spotify's of now, and all that is known is the version of before.
            assert_eq!(asked_from(&host, &list), [200]);
        }
        behind.store(false, SeqCst);
        let mut host = runs.next(host);
        sorted(&mut host, &list);
        let now = (rows(&host, &list.uri()), asked_from(&host, &list));
        assert_eq!(now, (list.songs(), vec![0, 100, 200]), "whole: {whole}");
    }
}

/// How a playlist comes to have a version that is new here.
#[derive(Clone, Copy, Debug, PartialEq)]
enum New {
    /// Changed on a phone, and known here from the run before.
    Elsewhere,
    /// Changed on a phone, and never opened here.
    Unseen,
    /// Changed from here, while it is open or not.
    Open,
    Closed,
}

/// For a moment after a change Spotify may name the new version and still have the songs of the one before.
/// Kept under that version they would stay, also where Tint is closed and opened again in that moment.
#[test]
fn songs_from_before_a_change_arent_kept_under_the_new_version() {
    for how in [New::Elsewhere, New::Unseen, New::Open, New::Closed] {
        let runs = Runs::new(&format!("new-{how:?}"));
        let (list, before) = (Stored::long("Long", 250), Stored::long("Long", 250));
        let (behind, items) = (Arc::new(AtomicBool::new(false)), list.items());
        let late = behind.clone();
        let mut host = runs.first(account(&[&list], move |request| {
            let old = late.load(SeqCst) && request.is("GET", &items) && request.offset() > 0;
            if old { before.answer(request) } else { None }
        }));
        host.rest();
        if how != New::Unseen {
            sorted(&mut host, &list);
            host = runs.later(host);
            sorted(&mut host, &list);
            host = runs.next(host);
            host.rest();
        }
        if how == New::Open {
            sorted(&mut host, &list);
        }
        behind.store(true, SeqCst);
        match how {
            New::Elsewhere | New::Unseen => list.change(|songs| _ = songs.remove(5)),
            // Nobody here knows the song, so an open list is read again for it.
            New::Open | New::Closed => host.act(Action::Add { playlist: list.uri(), song: song_uri("New") }),
        }
        for _ in 0..3 {
            looked_at(&mut host, &list);
            sorted(&mut host, &list);
            assert_ne!(rows(&host, &list.uri()), list.songs(), "{how:?}: nothing says yet that these are old");
            host = runs.next(host);
        }
        behind.store(false, SeqCst);
        host = runs.later(host);
        for asked in [vec![100, 200], vec![]] {
            sorted(&mut host, &list);
            let now = (rows(&host, &list.uri()), asked_from(&host, &list));
            assert_eq!(now, (list.songs(), asked), "{how:?}");
            host = runs.next(host);
        }
    }
}

/// The clock was put back, and nobody can say how long ago the version was noted.
#[test]
fn a_version_noted_in_the_future_has_no_later_songs() {
    let runs = Runs::new("future");
    let list = Stored::long("Long", 250);
    let mut host = runs.first(account(&[&list], |_| None));
    sorted(&mut host, &list);
    let mut host = runs.later(host);
    sorted(&mut host, &list);
    let spotify = runs.closed(host);
    for file in fs::read_dir(runs.vault.cache("Answers").unwrap()).unwrap().flatten() {
        let ahead = std::time::SystemTime::now() + Duration::from_secs(24 * 3600);
        File::options().write(true).open(file.path()).unwrap().set_modified(ahead).unwrap();
    }
    let mut host = runs.start(spotify);
    for _ in 0..2 {
        sorted(&mut host, &list);
        assert_eq!((rows(&host, &list.uri()), asked_from(&host, &list)), (list.songs(), vec![100, 200]));
        host = runs.next(host);
    }
}

/// A move counts places, in the version it names.
#[test]
fn a_song_is_moved_in_a_playlist_that_was_kept_by_the_places_spotify_counts() {
    let runs = Runs::new("moved");
    let list = Stored::long("Long", 350);
    let mut host = runs.first(account(&[&list], |_| None));
    looked_at(&mut host, &list);
    let mut host = runs.later(host);
    looked_at(&mut host, &list);
    host.act(Action::More { list: list.uri(), all: false });
    host.rest();
    let mut host = runs.next(host);
    // The first two hundred are from here, and the rest from Spotify.
    sorted(&mut host, &list);
    assert_eq!(asked_from(&host, &list), [200, 300]);
    let moves = [("Song150", 3, 150, 3), ("Song320", 120, 320, 120)];
    for (nth, (song, gap, from, to)) in moves.into_iter().enumerate() {
        let id = host.collection(&list.uri()).unwrap().entries.iter().find(|entry| entry.track.name == song).unwrap().id;
        host.act(Action::Move { playlist: list.uri(), id, gap });
        host.rest();
        let sent = host.to("PUT", &list.items())[nth].json();
        let (places, version) = ((&sent["range_start"], &sent["insert_before"]), format!("v{nth}"));
        assert_eq!((places, &sent["snapshot_id"]), ((&from.into(), &to.into()), &version.into()));
        assert_eq!(rows(&host, &list.uri()), list.songs());
        assert_eq!(list.songs()[gap], song);
    }
}

/// With nobody to say that it has changed, all of it is as it was, and not a part.
#[test]
fn a_playlist_whose_version_is_refused_for_hours_is_all_from_the_run_before() {
    let runs = Runs::new("version-refused");
    let list = Stored::long("Long", 250);
    let (refuses, asked) = (Arc::new(AtomicBool::new(false)), list.clone());
    let refused = refuses.clone();
    let mut host = runs.first(account(&[&list], move |request| {
        (refused.load(SeqCst) && for_version(request, &asked)).then(|| Reply::in_hours(10)).flatten()
    }));
    sorted(&mut host, &list);
    let mut host = runs.later(host);
    sorted(&mut host, &list);
    let before = list.songs();
    put_in_front(&list, "New");
    refuses.store(true, SeqCst);
    let mut host = runs.next(host);
    sorted(&mut host, &list);
    assert_eq!((rows(&host, &list.uri()), asked_from(&host, &list)), (before, vec![]));
    refuses.store(false, SeqCst);
    let mut host = runs.next(host);
    sorted(&mut host, &list);
    assert_eq!(rows(&host, &list.uri()), list.songs());
}

/// A page is refused behind some that were kept. Read again from the top, none of the list is from before.
#[test]
fn a_kept_playlist_that_broke_off_is_read_again_from_spotify_alone() {
    let runs = Runs::new("halfway");
    let list = Stored::long("Long", 350);
    let (refuses, slow, asked) = (Arc::new(AtomicBool::new(false)), Slow::default(), list.clone());
    let (refused, waits) = (refuses.clone(), slow.clone());
    let mut host = runs.first(account(&[&list], move |request| {
        if for_version(request, &asked) {
            waits.wait();
        }
        (refused.load(SeqCst) && request.is("GET", &asked.items())).then(|| Reply::status(500)).flatten()
    }));
    looked_at(&mut host, &list);
    let mut host = runs.later(host);
    looked_at(&mut host, &list);
    host.act(Action::More { list: list.uri(), all: false });
    host.rest();
    refuses.store(true, SeqCst);
    let mut host = runs.next(host);
    sorted(&mut host, &list);
    assert_eq!((rows(&host, &list.uri()), asked_from(&host, &list)), (list.songs()[..200].to_vec(), vec![200]));
    assert!(host.collection(&list.uri()).unwrap().note.is_some());

    put_in_front(&list, "New");
    refuses.store(false, SeqCst);
    host.show(Route::Home);
    // Which version it is of now is said last.
    slow.hold();
    sort(&mut host, &list);
    host.until("all of it", |host| rows(host, &list.uri()).len() == 351);
    assert_eq!((rows(&host, &list.uri()), asked_from(&host, &list)), (list.songs(), vec![0, 100, 200, 200, 300]));
    slow.let_go();
    host.rest();
    assert_eq!(rows(&host, &list.uri()), list.songs());
}

/// The version of a playlist that is read again is still the old one until Spotify has named the new one.
#[test]
fn a_playlist_that_is_read_again_takes_none_of_its_songs_from_before() {
    let runs = Runs::new("read-again");
    let list = Stored::long("Long", 250);
    let (slow, asked, count) = (Slow::default(), list.clone(), Arc::new(Mutex::new(0)));
    let (waits, counts) = (slow.clone(), count.clone());
    let mut host = runs.first(account(&[&list], move |request| {
        if for_version(request, &asked) {
            let nth = {
                let mut count = counts.lock().unwrap();
                *count += 1;
                *count
            };
            // The one that is asked for as the songs are read again.
            if nth == 2 {
                waits.wait();
            }
        }
        None
    }));
    sorted(&mut host, &list);
    let mut host = runs.later(host);
    sorted(&mut host, &list);
    put_in_front(&list, "New");
    let mut host = runs.next(host);
    *count.lock().unwrap() = 0;
    slow.hold();
    host.rest();
    sort(&mut host, &list);
    host.until("the songs as they are now", |host| rows(host, &list.uri()).len() == 251);
    assert_eq!(asked_from(&host, &list), [0, 100, 200]);
    slow.let_go();
    host.rest();
    assert_eq!(rows(&host, &list.uri()), list.songs());
}

#[test]
fn a_playlist_changed_from_here_is_read_from_spotify_in_the_next_run_and_kept_again() {
    let runs = Runs::new("edited");
    let list = Stored::long("Long", 250);
    let mut host = runs.first(account(&[&list], |_| None));
    sorted(&mut host, &list);
    let mut host = runs.later(host);
    sorted(&mut host, &list);
    let mut host = runs.next(host);
    sorted(&mut host, &list);
    assert!(asked_from(&host, &list).is_empty());
    host.act(Action::Remove { playlist: list.uri(), song: song_uri("Song5") });
    host.rest();
    assert_eq!((rows(&host, &list.uri()), list.songs().len()), (list.songs(), 249));
    let mut host = runs.next(host);
    // The run after it, another one at once, and two an hour later.
    for (hours, asked) in [(0, vec![0, 100, 200]), (1, vec![100, 200]), (0, vec![100, 200]), (0, vec![])] {
        sorted(&mut host, &list);
        assert_eq!((rows(&host, &list.uri()), asked_from(&host, &list)), (list.songs(), asked));
        let spotify = runs.closed(host);
        runs.pass_hours(hours);
        host = runs.start(spotify);
    }
}

/// Spotify makes a change and the word of it gets lost, so here it counts as refused and the version stays.
#[test]
fn a_playlist_changed_from_here_takes_none_of_its_songs_from_before_even_if_that_seems_refused() {
    let runs = Runs::new("lost");
    let list = Stored::long("Long", 250);
    let asked = list.clone();
    let mut host = runs.first(account(&[&list], move |request| {
        if request.is("POST", &asked.items()) {
            asked.answer(request);
            return Reply::status(500);
        }
        None
    }));
    sorted(&mut host, &list);
    let mut host = runs.later(host);
    sorted(&mut host, &list);
    let mut host = runs.next(host);
    looked_at(&mut host, &list);
    host.act(Action::Add { playlist: list.uri(), song: song_uri("New") });
    host.rest();
    // The page stays open: opened anew, it would ask for the version again.
    host.act(Action::More { list: list.uri(), all: true });
    host.rest();
    assert_eq!((rows(&host, &list.uri()), asked_from(&host, &list)), (list.songs(), vec![100, 200]));
    assert_eq!(list.songs().last().unwrap(), "New");
}

/// A song is put into a playlist, which is opened before the disk has heard that its version doesn't count
/// any more. The version that change makes is new all the same.
#[test]
fn a_playlist_opened_while_it_is_changed_keeps_no_songs_under_the_version_that_makes() {
    let runs = Runs::new("opened-meanwhile");
    let (list, before) = (Stored::long("Long", 250), Stored::long("Long", 250));
    let (behind, change, version) = (Arc::new(AtomicBool::new(false)), Slow::default(), Slow::default());
    let (late, waits, asked) = (behind.clone(), (change.clone(), version.clone()), list.clone());
    let mut host = runs.first(account(&[&list], move |request| {
        if request.is("POST", &asked.items()) {
            waits.0.wait();
        } else if for_version(request, &asked) {
            waits.1.wait();
        }
        let old = late.load(SeqCst) && request.is("GET", &asked.items()) && request.offset() > 0;
        if old { before.answer(request) } else { None }
    }));
    looked_at(&mut host, &list);
    let mut host = runs.later(host);
    host.rest();
    let disk = Gate::default();
    let busy = disk.clone();
    runs.vault.later(move || busy.wait());
    behind.store(true, SeqCst);
    change.hold();
    host.act(Action::Add { playlist: list.uri(), song: song_uri("New") });
    host.until("the change", |host| host.to("POST", &list.items()).len() == 1);
    version.hold();
    host.show(Route::Playlist(id("Long")));
    host.until("the first songs", |host| rows(host, &list.uri()).len() == 100);
    change.let_go();
    host.until("word of the change", |host| host.state.saying().is_some());
    version.let_go();
    sorted(&mut host, &list);
    assert_eq!(asked_from(&host, &list), [100, 200]);
    disk.open();
    behind.store(false, SeqCst);
    let mut host = runs.next(host);
    looked_at(&mut host, &list);
    let mut host = runs.later(host);
    sorted(&mut host, &list);
    assert_eq!((rows(&host, &list.uri()), asked_from(&host, &list)), (list.songs(), vec![100, 200]));
}

/// What `list` answers, with the address of the next page in it, which the sheet follows: the very one
/// that page is asked for at. The program at `port` is this Spotify.
fn with_next(list: &Stored, port: &Mutex<u16>, request: &Request) -> Option<Reply> {
    let (port, items, offset) = (port.lock().unwrap(), list.items(), request.offset() + 100);
    let next = format!("http://127.0.0.1:{port}{items}?additional_types=track&limit=100&offset={offset}");
    let reply = list.answer(request)?;
    Some(Reply { body: reply.body.replace("https://api.spotify.com/v1/next", &next), ..reply })
}

/// The sheet's first page would stand before later ones of the version that was noted for another.
#[test]
fn add_to_playlist_puts_no_new_songs_before_kept_ones() {
    let runs = Runs::new("sheet-first");
    let list = Stored::long("Long", 250);
    let (behind, port, asked) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(0)), list.clone());
    let (late, there) = (behind.clone(), port.clone());
    let mut host = runs.first(account(&[&list], move |request| {
        if late.load(SeqCst) && for_version(request, &asked) {
            return Reply::json(r#"{"snapshot_id":"v0"}"#);
        }
        if request.is("GET", &asked.items()) { with_next(&asked, &there, request) } else { None }
    }));
    *port.lock().unwrap() = host.spotify.port;
    sorted(&mut host, &list);
    let mut host = runs.later(host);
    sorted(&mut host, &list);
    let before = list.songs();
    put_in_front(&list, "New");
    behind.store(true, SeqCst);
    let mut host = runs.next(host);
    host.rest();
    host.act(Action::Locate { song: song_uri("Song5") });
    host.rest();
    assert_eq!(asked_from(&host, &list), [0, 100, 200]);
    let mut host = runs.next(host);
    sorted(&mut host, &list);
    assert_eq!((rows(&host, &list.uri()), asked_from(&host, &list)), (before, vec![]));
    behind.store(false, SeqCst);
    let mut host = runs.next(host);
    sorted(&mut host, &list);
    assert_eq!(rows(&host, &list.uri()), list.songs());
}

/// The sheet reads every playlist to its end to say where a song is. Kept, that would be all of them.
#[test]
fn add_to_playlist_keeps_none_of_the_songs_it_reads() {
    let runs = Runs::new("sheet-none");
    let (list, other) = (Stored::long("Long", 250), Stored::of("Other", &["Elsewhere"]));
    let (broken, port, asked) = (Arc::new(AtomicBool::new(true)), Arc::new(Mutex::new(0)), list.clone());
    let (fails, there) = (broken.clone(), port.clone());
    let mut host = runs.first(account(&[&list, &other], move |request| {
        if !request.is("GET", &asked.items()) {
            return None;
        }
        if request.offset() > 0 && fails.load(SeqCst) {
            return Reply::status(500);
        }
        with_next(&asked, &there, request)
    }));
    *port.lock().unwrap() = host.spotify.port;
    looked_at(&mut host, &list);
    let mut host = runs.later(host);
    // The page asks for the next hundred, and they don't come.
    sorted(&mut host, &list);
    assert_eq!(asked_from(&host, &list), [100]);
    broken.store(false, SeqCst);
    host.act(Action::Locate { song: song_uri("Song5") });
    host.rest();
    assert_eq!(asked_from(&host, &list), [0, 100, 100, 200]);
    let holds = host.state.library.places.list.iter().find(|place| place.uri == list.uri()).and_then(|place| place.holds);
    assert_eq!(holds, Some(true));
    runs.vault.flush();
    // A song as a page has it, with its name.
    let kept = |song: &str| {
        let files = fs::read_dir(runs.vault.cache("Answers").unwrap()).unwrap().flatten();
        let name = format!(r#""name":"{song}""#);
        files.filter(|file| String::from_utf8_lossy(&fs::read(file.path()).unwrap()).contains(&name)).count()
    };
    // The first are kept, as the page asked for them too. Nobody has opened the other playlist.
    assert_eq!((kept("Song50"), kept("Song150"), kept("Song249")), (1, 0, 0));
    assert_eq!((asked_from(&host, &other), kept("Elsewhere")), (vec![0], 0));
    let mut host = runs.next(host);
    sorted(&mut host, &list);
    assert_eq!((rows(&host, &list.uri()), asked_from(&host, &list)), (list.songs(), vec![100, 200]));
}

#[test]
fn liked_songs_are_there_at_once_and_only_what_spotify_lists_counts_as_liked() {
    let runs = Runs::new("liked");
    let liked = Arc::new(Mutex::new((0..60).map(|place| format!("Liked{place}")).collect::<Vec<_>>()));
    let (slow, there) = (Slow::default(), liked.clone());
    let waits = slow.clone();
    let mut host = runs.first(move |request| {
        if request.is("GET", "/v1/me/tracks") {
            waits.wait();
            let there = there.lock().unwrap();
            return slice(request, there.len(), 50, |place| format!(r#"{{"added_at":"2026-01-01T00:00:00Z","track":{}}}"#, track(&there[place], "DaftPunk", "Discovery")));
        }
        None
    });
    let shown = |host: &Host| rows(host, Library::SONGS);
    host.show(Route::Songs);
    host.rest();
    assert_eq!(shown(&host).len(), 50);

    // On a phone one is taken out and another put in: as many as before.
    let mut now = liked.lock().unwrap();
    now.remove(3);
    now.insert(0, "New".into());
    drop(now);
    slow.hold();
    let mut host = runs.next(host);
    host.until("the library", |host| host.state.library.home.ready().is_some());
    host.show(Route::Songs);
    host.until("the songs of the last run", |host| shown(host).len() == 50);
    assert_eq!((shown(&host)[3].as_str(), host.state.saved.get(&song_uri("Liked3"))), ("Liked3", Some(Kept::Liked)));
    slow.let_go();
    host.until("the list as it is", |host| {
        assert!(shown(host).len() >= 50, "the page emptied");
        host.session.rests()
    });
    assert_eq!(shown(&host), liked.lock().unwrap()[..shown(&host).len()]);
    assert_eq!(host.state.saved.get(&song_uri("New")), Some(Kept::Liked));
    // Nobody says any more that it is.
    assert_ne!(host.state.saved.get(&song_uri("Liked3")), Some(Kept::Liked));

    // Nothing has changed since: one question, and the page stays as it is.
    let mut host = runs.next(host);
    host.rest();
    host.show(Route::Songs);
    host.rest();
    assert_eq!((shown(&host).len(), host.to("GET", "/v1/me/tracks").len()), (50, 1));
    assert!(liked.lock().unwrap()[..50].iter().all(|song| host.state.saved.get(&song_uri(song)) == Some(Kept::Liked)));
}

// MARK: Whose it is

/// The account is signed out of while answers are on their way: they aren't there for the next one.
#[test]
fn a_session_that_ended_keeps_nothing_that_comes_late() {
    let runs = Runs::new("late");
    let slow = Slow::default();
    let waits = slow.clone();
    slow.hold();
    let mut host = runs.first(move |request| {
        if about(request) {
            waits.wait();
        }
        None
    });
    host.until("the questions", |host| host.lines().len() >= 5);
    host.session.sign_out();
    crate::shelf::forget(&runs.vault);
    slow.let_go();
    host.rest();
    runs.vault.flush();
    assert!(!runs.vault.cache("Answers").unwrap().exists());
}
