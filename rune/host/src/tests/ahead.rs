//! The song that comes next: known before it does, on the bar as soon as it is asked for, and its
//! words there already.

use super::here::{CONNECTED, Deck, chosen, finds, open_gate, words};
use super::*;

/// A device called desk with a song on, which plays `next` one after the other. Its answers may
/// be behind what it was told, as Spotify's are.
#[derive(Clone)]
struct Desk {
    on: Arc<Mutex<&'static str>>,
    queued: Arc<Mutex<Vec<&'static str>>>,
    /// Holds back the words of this song.
    slow: Option<(&'static str, Gate)>,
}

impl Desk {
    fn playing(on: &'static str, next: &[&'static str]) -> Desk {
        Desk { on: Arc::new(Mutex::new(on)), queued: Arc::new(Mutex::new(next.to_vec())), slow: None }
    }

    fn turns_to(&self, song: &'static str) {
        *self.on.lock().unwrap() = song;
        let mut queued = self.queued.lock().unwrap();
        if let Some(place) = queued.iter().position(|next| *next == song) {
            queued.drain(..=place);
        }
    }

    fn host(&self) -> Host {
        let desk = self.clone();
        let mut host = Host::start(move |request| match (request.method.as_str(), request.path.as_str()) {
            ("GET", "/v1/me/player") => playing(&track(*desk.on.lock().unwrap(), "DaftPunk", "Discovery"), true, 1_000),
            ("GET", "/v1/me/player/queue") => queue(*desk.on.lock().unwrap(), &desk.queued.lock().unwrap()),
            ("GET", "/api/get") => {
                let song = request.param("track_name").unwrap();
                if let Some((_, gate)) = desk.slow.as_ref().filter(|(slow, _)| *slow == song) {
                    gate.wait();
                }
                Reply::json(format!(r#"{{"syncedLyrics":"[00:02]{song}"}}"#))
            }
            ("POST", "/v1/me/player/next") if desk.queued.lock().unwrap().is_empty() => Reply::status(403),
            _ => None,
        });
        host.until("the song and its words", |host| words(host).is_some() && host.settled());
        host
    }
}

fn shown(host: &Host) -> (&str, Playback) {
    let player = &host.state.player;
    (player.track.as_ref().map_or("", |track| track.name.as_str()), player.transport.playback)
}

fn looked_for(host: &Host) -> Vec<String> {
    let mut songs: Vec<String> = host.to("GET", "/api/get").iter().map(|request| request.param("track_name").unwrap().to_owned()).collect();
    songs.sort();
    songs
}

fn asked(host: &Host) -> usize {
    host.to("GET", "/v1/me/player/queue").len()
}

/// Looks again once that is due, and at nothing before.
pub(super) fn look(host: &mut Host) {
    let looks = host.to("GET", "/v1/me/player").len();
    while host.to("GET", "/v1/me/player").len() == looks {
        host.state.now = host.session.wake_at().expect("a next look");
        host.until("the next look", |host| host.settled());
    }
}

const NEXT: Intent = Intent::Transport(Command::Next);
const PREVIOUS: Intent = Intent::Transport(Command::Previous);

#[test]
fn a_press_on_next_shows_the_next_song_with_its_words_before_spotify_has_it() {
    let desk = Desk::playing("Voyager", &["Aerodynamic", "Teardrop", "Nightvision"]);
    let mut host = desk.host();
    host.state.now = 1.5;
    host.until("the words of the next song", |host| looked_for(host) == ["Aerodynamic", "Voyager"] && words(host) == Some("Voyager"));
    let generation = host.state.player.generation;

    host.send(NEXT);
    assert_eq!(shown(&host), ("Aerodynamic", Playback::Loading));
    host.until("its words", |host| words(host) == Some("Aerodynamic"));
    host.until("it is told", |host| host.to("POST", "/v1/me/player/next").len() == 1 && host.settled());
    // Spotify's player hasn't followed yet.
    look(&mut host);
    assert_eq!(shown(&host), ("Aerodynamic", Playback::Loading));
    desk.turns_to("Aerodynamic");
    look(&mut host);
    assert_eq!(shown(&host), ("Aerodynamic", Playback::Playing));
    assert_eq!(host.state.player.generation, generation + 1, "it is one song and not two");

    // Back to the one before, and twice onward: it is the last that stays, though Spotify still
    // tells of one of those that were passed.
    host.send(PREVIOUS);
    assert_eq!((shown(&host).0, words(&host)), ("Voyager", None));
    host.until("words that are known", |host| words(host) == Some("Voyager"));
    host.send(NEXT);
    host.send(NEXT);
    assert_eq!(shown(&host), ("Teardrop", Playback::Loading));
    host.until("all is told", |host| host.to("POST", "/v1/me/player/next").len() == 3 && host.settled());
    look(&mut host);
    assert_eq!(shown(&host), ("Teardrop", Playback::Loading));
    desk.turns_to("Teardrop");
    look(&mut host);
    assert_eq!((shown(&host), words(&host)), (("Teardrop", Playback::Playing), Some("Teardrop")));
    assert_eq!(looked_for(&host).iter().filter(|song| *song == "Teardrop").count(), 1);
    assert_eq!(asked(&host), 1, "it was all in the first answer");
}

/// The app's own clock stands still while the computer sleeps. A question that Spotify had refused for hours in the
/// evening was left unasked for as many hours of the next day.
#[test]
fn what_comes_next_is_asked_again_once_the_computer_has_slept() {
    let refuses = Arc::new(AtomicBool::new(true));
    let busy = refuses.clone();
    let mut host = Host::start(move |request| match request.path.as_str() {
        "/v1/me/player" => playing(&track("Voyager", "DaftPunk", "Discovery"), true, 1_000),
        "/v1/me/player/queue" if busy.load(Ordering::SeqCst) => Reply::status(500),
        "/v1/me/player/queue" => queue("Voyager", &["Aerodynamic"]),
        _ => None,
    });
    host.until("the song", |host| shown(host).0 == "Voyager" && host.settled());
    host.state.now = 1.5;
    host.until("it is refused", |host| asked(host) == 1 && host.session.asks_at().is_some());
    refuses.store(false, Ordering::SeqCst);
    host.send(Intent::Sleep(true));
    host.send(Intent::Sleep(false));
    host.until("what comes next", |host| looked_for(host).contains(&"Aerodynamic".into()));
}

/// Somebody queued a song on the phone since Spotify was asked.
#[test]
fn a_wrong_guess_goes_as_soon_as_spotify_says_so_and_a_refused_one_with_the_refusal() {
    let desk = Desk::playing("Voyager", &["Aerodynamic", "Teardrop"]);
    let mut host = desk.host();
    host.state.now = 1.5;
    host.until("what comes next", |host| looked_for(host).contains(&"Aerodynamic".into()));
    host.send(NEXT);
    assert_eq!(shown(&host).0, "Aerodynamic");
    host.until("it is told", |host| host.to("POST", "/v1/me/player/next").len() == 1 && host.settled());
    desk.turns_to("Windowlicker");
    look(&mut host);
    assert_eq!(shown(&host), ("Windowlicker", Playback::Playing));
    // Nothing that was known holds any more.
    while asked(&host) == 1 {
        look(&mut host);
    }
    host.until("what comes after that", |host| host.session.asks_at().is_none() && host.settled());

    desk.queued.lock().unwrap().clear();
    host.send(NEXT);
    assert_eq!(shown(&host).0, "Aerodynamic");
    host.until("the refusal", |host| host.message().is_some() && host.settled());
    assert_eq!(shown(&host), ("Windowlicker", Playback::Playing));
}

#[test]
fn words_that_are_on_their_way_as_the_song_comes_are_not_asked_for_twice() {
    let gate = Gate::default();
    let desk = Desk { slow: Some(("Aerodynamic", gate.clone())), ..Desk::playing("Voyager", &["Aerodynamic", "Teardrop", "Nightvision"]) };
    let mut host = desk.host();
    host.state.now = 1.5;
    host.until("the question", |host| looked_for(host).contains(&"Aerodynamic".into()));
    host.send(NEXT);
    // Those of the one after it are looked for meanwhile.
    host.until("the next question", |host| looked_for(host).contains(&"Teardrop".into()));
    assert_eq!(host.state.player.lyrics, Lyrics::Loading);
    gate.open();
    host.until("the words", |host| words(host) == Some("Aerodynamic"));
    assert_eq!(looked_for(&host), ["Aerodynamic", "Teardrop", "Voyager"]);
}

#[test]
fn nobody_looking_and_nothing_playing_ask_for_nothing() {
    let desk = Desk::playing("Voyager", &["Aerodynamic"]);
    let mut host = desk.host();
    host.state.visible = false;
    for now in [1.5, 30.0, 300.0] {
        host.state.now = now;
        host.until("a poll", |_| true);
        assert_eq!(host.session.asks_at(), None);
    }
    host.state.visible = true;
    host.send(Intent::Transport(Command::TogglePlayPause));
    host.until("the pause is answered", Host::settled);
    host.until("a poll", |_| true);
    assert_eq!((shown(&host), host.session.asks_at()), (("Voyager", Playback::Paused), None));
    assert_eq!((asked(&host), looked_for(&host).len()), (0, 1));
    // The device says it plays on.
    look(&mut host);
    while asked(&host) == 0 {
        look(&mut host);
    }
    assert_eq!(shown(&host), ("Voyager", Playback::Playing));
}

/// The queue is another one with a song put into it, or in another order.
#[test]
fn what_changes_the_queue_has_it_asked_for_again() {
    let desk = Desk::playing("Voyager", &["Aerodynamic", "Teardrop", "Nightvision"]);
    let mut host = desk.host();
    let mut now = 1.5;
    host.state.now = now;
    host.until("what comes next", |host| asked(host) == 1 && host.session.asks_at().is_none());
    for (change, times) in [(Intent::Transport(Command::Shuffle), 2), (Intent::Library(Action::Queue { song: song_uri("Orbit") }), 3)] {
        host.send(change.clone());
        host.until("it is told", |host| host.settled());
        now += 1.6;
        host.state.now = now;
        host.until("what comes next now", |host| asked(host) == times && host.session.asks_at().is_none());
    }
}

/// Soloist names the album of its song without an address, and Spotify's queue has that.
#[test]
fn the_album_of_the_song_that_plays_here_opens_at_once() {
    let deck = Arc::new(Deck::default());
    let api = |request: &Request| match request.path.as_str() {
        "/v1/me/player/queue" => queue("Nightvision", &["Aerodynamic", "Teardrop"]),
        _ => None,
    };
    let mut host = Host::open(api, chosen(), finds(&deck, Some("key"), Vault::default(), open_gate()), Vault::default());
    host.until("the engine", |_| !deck.told().is_empty());
    deck.says(CONNECTED);
    deck.plays("Nightvision");
    host.until("the song", |host| shown(host) == ("Nightvision", Playback::Playing));
    host.state.now = 1.5;
    host.until("what comes next", |host| looked_for(host).contains(&"Aerodynamic".into()));
    assert_eq!(host.state.player.track.as_ref().and_then(|track| track.album.as_ref()?.uri.as_deref()), None);

    host.send(Intent::OpenAlbumOf(song_uri("Nightvision")));
    let opened = host.state.nav.current().clone();
    host.rest();
    let questions = host.to("GET", &format!("/v1/tracks/{}", id("Nightvision"))).len();
    assert_eq!((opened, questions), (Route::Album(id("Discovery")), 0));
}

/// It is played from another of its addresses than the queue names, which may be on another album.
#[test]
fn the_album_of_a_song_of_the_same_name_is_asked_for() {
    let moved = |name: &str| track(name, "DaftPunk", "Homework").replace(&id(name), &id("Moved"));
    let mut host = Host::start(move |request| match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/v1/me/player") => playing(&moved("Nightvision"), true, 1_000),
        ("GET", "/v1/me/player/queue") => queue("Nightvision", &["Aerodynamic", "Teardrop"]),
        ("GET", path) if path == format!("/v1/tracks/{}", id("Moved")) => Reply::json(moved("Nightvision")),
        _ => None,
    });
    host.until("the song", |host| shown(host).0 == "Nightvision" && host.settled());
    host.state.now = 1.5;
    host.until("what comes next", |host| looked_for(host).contains(&"Aerodynamic".into()));
    host.send(Intent::OpenAlbumOf(song_uri("Moved")));
    host.rest();
    let questions = host.to("GET", &format!("/v1/tracks/{}", id("Moved"))).len();
    assert_eq!((host.state.nav.current(), questions), (&Route::Album(id("Homework")), 1));
}
