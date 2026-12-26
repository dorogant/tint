//! Playback on this computer, over an engine that plays nothing: when it is
//! looked for, when the bar becomes its, and where a song goes meanwhile.

use super::*;
use crate::account::Live;
use crate::engine::{self, Found, Process, Starts};
use std::sync::mpsc::Sender;
use tint_player::{CoreEvent, Engine, PlayRequest, RepeatMode, TrackInfo};
use tint_soloist::RemoteStart;
use tint_ui::app::Backend;
use tint_ui::model::{Secret, Stage};
use tint_ui::search::Past;

/// The made-up engine: it writes down what it is told.
#[derive(Default)]
pub(super) struct Deck {
    pub(super) told: Mutex<Vec<String>>,
    events: Mutex<Option<Sender<CoreEvent>>>,
    pub(super) ended: AtomicBool,
}

impl Deck {
    fn note(&self, what: impl Into<String>) {
        self.told.lock().unwrap().push(what.into());
    }

    pub(super) fn told(&self) -> Vec<String> {
        std::mem::take(&mut self.told.lock().unwrap())
    }

    /// What a real engine would report, by itself or because Spotify did.
    pub(super) fn says(&self, event: CoreEvent) {
        self.events.lock().unwrap().as_ref().expect("an engine that was found").send(event).expect("someone listening");
    }

    pub(super) fn plays(&self, name: &str) {
        self.plays_by(name, Vec::new());
    }

    /// A song whose artist is known. No words are looked for without one.
    fn sings(&self, name: &str) {
        self.plays_by(name, vec![tint_player::Artist { name: "DaftPunk".into(), uri: None }]);
    }

    fn plays_by(&self, name: &str, artists: Vec<tint_player::Artist>) {
        self.says(CoreEvent::Track(TrackInfo {
            uri: song_uri(name),
            name: name.into(),
            artists,
            album: None,
            duration_ms: 200_000.0,
            explicit: false,
            cover_url: None,
        }));
        self.says(CoreEvent::Playing { position_ms: 0.0 });
    }
}

impl Engine for Deck {
    fn start(&self, key: &str, volume: u16) {
        self.note(format!("start {key} {volume}"));
    }
    fn log_out(&self) {
        self.note("log out");
    }
    fn load(&self, request: &PlayRequest) -> bool {
        let tracks = request.tracks.as_ref().map_or(0, Vec::len);
        self.note(format!(
            "load {} {tracks} {} {:?}",
            request.context_uri.as_deref().unwrap_or("-"),
            request.start_uri.as_deref().unwrap_or("-"),
            request.start_index
        ));
        true
    }
    fn play(&self) {
        self.note("play");
    }
    fn pause(&self) {
        self.note("pause");
    }
    fn next(&self) {
        self.note("next");
    }
    fn previous(&self) {
        self.note("previous");
    }
    fn seek(&self, position_ms: u32) {
        self.note(format!("seek {position_ms}"));
    }
    fn set_shuffle(&self, on: bool) {
        self.note(format!("shuffle {on}"));
    }
    fn set_repeat(&self, _: RepeatMode) {}
    fn set_volume(&self, volume: u16) -> u16 {
        self.note(format!("volume {volume}"));
        volume
    }
    fn transfer_playback(&self) {
        self.note("transfer");
    }
    fn add_to_queue(&self, uri: &str) -> bool {
        self.note(format!("queue {uri}"));
        true
    }
}

impl Process for Deck {
    fn id(&self) -> Option<u32> {
        Some(77)
    }

    fn end(&self, _: Duration) {
        self.ended.store(true, Ordering::SeqCst);
    }
}

/// Finds `deck`, for the key kept in `vault` or else the one named here.
pub(super) fn finds(deck: &Arc<Deck>, key: Option<&'static str>, vault: Vault, hold: Gate) -> Finder {
    let deck = deck.clone();
    Arc::new(move |_, _, wake| {
        hold.wait();
        let key = vault.soloist_key().or(key.map(str::to_owned)).ok_or(Missing::Key)?;
        let (sender, events) = mpsc::channel();
        *deck.events.lock().unwrap() = Some(sender);
        wake();
        Ok(Found { engine: deck.clone(), events, key })
    })
}

pub(super) fn chosen() -> State {
    let mut state = State::default();
    state.settings.plays_here = true;
    state.settings.volume = 0.5;
    state
}

pub(super) fn open_gate() -> Gate {
    let gate = Gate::default();
    gate.open();
    gate
}

pub(super) fn song(name: &str) -> tint_ui::model::Track {
    catalog::track(&serde_json::from_str::<tint_web::Track>(&track(name, "DaftPunk", "Discovery")).unwrap())
}

pub(super) fn shown(host: &Host) -> Option<&str> {
    host.state.player.track.as_ref().map(|track| track.name.as_str())
}

pub(super) const CONNECTED: CoreEvent = CoreEvent::Connected { username: String::new() };

#[test]
fn a_song_asked_for_while_the_engine_starts_is_its_first_and_no_other_device_is_looked_at() {
    let (deck, gate) = (Arc::new(Deck::default()), Gate::default());
    let mut host = Host::open(|_| None, chosen(), finds(&deck, Some("a-key"), Vault::default(), gate.clone()), Vault::default());
    assert_eq!(host.state.engine.stage, Stage::Starting);
    host.until("the library", |host| host.state.library.home.ready().is_some());
    assert_eq!(host.session.wake_at(), None, "nothing to look at while this computer is about to play");

    host.send(Intent::Play(Play::Track(song("Voyager"))));
    assert_eq!((shown(&host), host.state.player.transport.playback), (Some("Voyager"), Playback::Loading));
    gate.open();
    host.until("the engine is started", |_| !deck.told.lock().unwrap().is_empty());
    assert_eq!(deck.told(), ["start a-key 32768"]);
    assert!(host.state.engine.has_key && host.state.connect.remote);

    let before = host.state.player.generation;
    assert_eq!(host.session.sound(), None, "nothing plays here yet");
    deck.says(CONNECTED);
    host.until("the bar is the engine's", |host| !host.state.connect.remote);
    assert_eq!(host.session.sound(), Some(crate::sound::Source::Process(77)));
    assert!(host.session.plays_here());
    assert_eq!(host.state.engine.stage, Stage::Ready);
    assert_eq!(deck.told().last().map(String::as_str), Some(format!("load - 1 {} None", song_uri("Voyager")).as_str()));
    assert_eq!((shown(&host), host.state.player.transport.playback), (Some("Voyager"), Playback::Loading));
    assert!(host.state.player.generation > before, "a reply about the other device must not land here");

    deck.plays("Voyager");
    host.until("it plays", |host| host.state.player.transport.playback == Playback::Playing);
    assert!(host.state.player.clock.running);
    // The song asked for and the song reported are one start.
    let generation = host.state.player.generation;
    deck.plays("Aerodynamic");
    host.until("the next one", |host| shown(host) == Some("Aerodynamic"));
    assert_eq!(host.state.player.generation, generation + 1);

    // The transport is the engine's, and Spotify was never asked what plays elsewhere.
    deck.told();
    host.send(Intent::Transport(Command::TogglePlayPause));
    host.send(Intent::Volume(0.25));
    assert_eq!(deck.told(), ["pause", "volume 16384"]);
    host.state.now += 60.0;
    host.until("a poll", |_| true);
    assert!((host.state.settings.volume - 0.25).abs() < 1e-3, "the level is kept for the next time");
    assert!(host.to("GET", "/v1/me/player").is_empty());
}

/// Tint was closed with a song paused and is opened again. The engine takes the song over and
/// says what it is called, and the rest only once it plays.
#[test]
fn a_song_taken_over_comes_with_its_artist_and_its_place() {
    let sparse = |name: &str| {
        let named = TrackInfo {
            uri: song_uri(name),
            name: name.into(),
            artists: Vec::new(),
            album: None,
            duration_ms: 0.0,
            explicit: false,
            cover_url: None,
        };
        [CoreEvent::Track(named), CoreEvent::Paused { position_ms: 0.0 }]
    };
    let voyager = || playing(&track("Voyager", "DaftPunk", "Discovery"), false, 187_000);
    let bar = |host: &Host| {
        let player = &host.state.player;
        let artist = player.track.as_ref().and_then(|track| track.artists.first()).map(|artist| artist.name.clone());
        (artist, player.position_ms(host.state.now), player.transport.playback)
    };
    // The engine names it before Spotify answers, or not at all until it plays.
    for names in [true, false] {
        let deck = Arc::new(Deck::default());
        let paused = move |request: &Request| if request.is("GET", "/v1/me/player") { voyager() } else { None };
        let mut host = Host::open(paused, chosen(), finds(&deck, Some("a-key"), Vault::default(), open_gate()), Vault::default());
        host.until("the engine is started", |_| !deck.told.lock().unwrap().is_empty());
        deck.says(CONNECTED);
        if names {
            sparse("Voyager").into_iter().for_each(|event| deck.says(event));
        }
        host.until("where the account was", |host| host.state.player.position_ms(host.state.now) > 0.0);
        assert_eq!(shown(&host), Some("Voyager"));
        assert_eq!(bar(&host), (Some("DaftPunk".into()), 187_000.0, Playback::Paused));
        assert!(host.state.player.duration_ms() > 0.0);

        // It can be moved before it has played, and the bar stays where it was put.
        deck.told();
        host.send(Intent::Seek { generation: host.state.player.generation, position_ms: 60_000.0 });
        assert_eq!((deck.told(), bar(&host).1), (vec!["seek 60000".to_owned()], 60_000.0));
        host.send(Intent::Transport(Command::Shuffle));
        assert_eq!(bar(&host).1, 60_000.0);

        // From its first note on the engine knows better.
        deck.plays("Voyager");
        deck.says(CoreEvent::Paused { position_ms: 61_500.0 });
        host.until("the engine's word", |host| host.state.player.position_ms(host.state.now) == 61_500.0);
        assert_eq!(host.to("GET", "/v1/me/player").len(), 1, "asked once");
    }

    // Another song was picked while Spotify thought about it.
    let (deck, gate) = (Arc::new(Deck::default()), Gate::default());
    let held = gate.clone();
    let slow = move |request: &Request| {
        if !request.is("GET", "/v1/me/player") {
            return None;
        }
        held.wait();
        voyager()
    };
    let mut host = Host::open(slow, chosen(), finds(&deck, Some("a-key"), Vault::default(), open_gate()), Vault::default());
    host.until("the engine is started", |_| !deck.told.lock().unwrap().is_empty());
    deck.says(CONNECTED);
    host.until("the bar is the engine's", |host| !host.state.connect.remote);
    host.send(Intent::Play(Play::Track(song("Aerodynamic"))));
    gate.open();
    // The panel's question is asked after it on the same thread, and answered after it.
    host.state.connect.available = true;
    host.state.toolbar.open = Some(tint_ui::model::ConnectSection::Devices);
    host.send(Intent::RefreshConnect(tint_ui::model::ConnectSection::Devices));
    host.until("a later answer", |host| !host.to("GET", "/v1/me/player/devices").is_empty() && !host.state.connect.loading);
    assert_eq!((shown(&host), bar(&host).1), (Some("Aerodynamic"), 0.0));
}

/// Which song the account is on takes Spotify a moment to say. The last one it played isn't
/// shown for that moment, and is once there turns out to be none.
#[test]
fn the_last_song_played_waits_for_word_of_the_one_that_is_on() {
    for (on, then) in [(true, "Voyager"), (false, "Aerodynamic")] {
        let (deck, gate) = (Arc::new(Deck::default()), Gate::default());
        let held = gate.clone();
        let slow = move |request: &Request| {
            if !request.is("GET", "/v1/me/player") {
                return None;
            }
            held.wait();
            if on { playing(&track("Voyager", "DaftPunk", "Discovery"), false, 187_000) } else { None }
        };
        let mut host = Host::open(slow, chosen(), finds(&deck, Some("a-key"), Vault::default(), open_gate()), Vault::default());
        host.until("the library", |host| host.state.library.home.ready().is_some());
        host.until("the engine is started", |_| !deck.told.lock().unwrap().is_empty());
        deck.says(CONNECTED);
        host.until("the bar is the engine's", |host| !host.state.connect.remote);
        assert_eq!(shown(&host), None);
        gate.open();
        host.until("a song", |host| host.state.player.track.is_some());
        assert_eq!(shown(&host), Some(then));
    }
}

/// What Soloist says of the whole player, at once: of its own, or of the device that is active.
fn report(deck: &Deck, status: CoreEvent, volume: u16, elsewhere: bool) {
    deck.says(status);
    deck.says(CoreEvent::Volume { volume });
    deck.says(CoreEvent::Shuffle { shuffle: false });
    if elsewhere {
        deck.says(CoreEvent::DeviceInactive);
    }
}

/// The bar shows how loud the phone is while the phone plays. The next start is as loud as
/// this computer was.
#[test]
fn another_devices_volume_is_shown_and_not_kept() {
    let deck = Arc::new(Deck::default());
    let mut host = Host::open(|_| None, chosen(), finds(&deck, Some("a-key"), Vault::default(), open_gate()), Vault::default());
    host.until("the engine is started", |_| !deck.told.lock().unwrap().is_empty());
    let levels = |host: &Host| (host.state.player.volume, host.state.settings.volume);
    let playing = CoreEvent::Playing { position_ms: 0.0 };
    deck.says(CONNECTED);
    deck.plays("Voyager");
    // The window may be drawn between two words of a report, with whose volume it is still to come.
    deck.says(CoreEvent::Volume { volume: 65_535 });
    host.until("the phone's volume", |host| levels(host) == (1.0, 0.5));
    deck.says(CoreEvent::DeviceInactive);
    deck.says(CoreEvent::Volume { volume: 0 });
    host.until("the phone is turned down", |host| levels(host) == (0.0, 0.5));
    // Paused there and turned up a while later: that is no report, though it looks like one.
    deck.says(CoreEvent::Paused { position_ms: 0.0 });
    host.until("the pause", |host| host.state.player.transport.playback == Playback::Paused);
    std::thread::sleep(std::time::Duration::from_millis(120));
    for volume in [6_554, 13_107] {
        deck.says(CoreEvent::Volume { volume });
    }
    host.until("the phone is turned up", |host| levels(host) == (0.2, 0.5));

    // The music comes over to this computer, and the phone goes on steering.
    report(&deck, playing.clone(), 32_768, false);
    host.until("this computer's own", |host| host.state.player.volume > 0.4);
    deck.says(CoreEvent::Volume { volume: 26_214 });
    host.until("it is turned down from there", |host| levels(host) == (0.4, 0.4));

    // The phone has it again, and Play brings it here. The engine only says that it plays.
    report(&deck, CoreEvent::Paused { position_ms: 0.0 }, 65_535, true);
    host.until("the phone's volume again", |host| levels(host) == (1.0, 0.4));
    host.send(Intent::Transport(Command::TogglePlayPause));
    deck.says(playing);
    host.until("it plays", |host| host.state.player.transport.playback == Playback::Playing);
    host.send(Intent::Volume(0.3));
    host.until("a poll", |_| true);
    assert_eq!(levels(&host), (0.3, 0.3));
}

#[test]
fn an_album_and_a_list_start_here_as_the_page_asked() {
    let deck = Arc::new(Deck::default());
    let mut host = Host::open(|_| None, chosen(), finds(&deck, Some("a-key"), Vault::default(), open_gate()), Vault::default());
    host.until("the engine is started", |_| !deck.told.lock().unwrap().is_empty());
    deck.says(CONNECTED);
    host.until("the bar is the engine's", |host| !host.state.connect.remote);
    deck.told();
    let album = format!("spotify:album:{}", id("Discovery"));
    host.send(Intent::Play(Play::Context { uri: album.clone(), shuffled: true }));
    assert_eq!(deck.told(), ["shuffle true".to_owned(), format!("load {album} 0 - None")]);
    host.send(Intent::Play(Play::InContext { context: album.clone(), track: song("Voyager"), index: None }));
    assert_eq!(deck.told(), [format!("load {album} 0 {} None", song_uri("Voyager"))]);
    // The picked song shows at once, and the one after it as itself.
    assert_eq!(shown(&host), Some("Voyager"));
}

/// The songs to come after one that was picked on an artist's page are asked for first, and the
/// song before it goes on until then. The bar is about the one that was picked all the same.
#[test]
fn a_song_of_an_artists_starts_here_with_more_of_theirs_and_is_one_song() {
    let (deck, gate) = (Arc::new(Deck::default()), Gate::default());
    let held = gate.clone();
    let api = move |request: &Request| {
        if request.path.starts_with("/v1/albums/") {
            held.wait();
        }
        pages::discography(request, 20)
    };
    let mut host = Host::open(api, chosen(), finds(&deck, Some("a-key"), Vault::default(), open_gate()), Vault::default());
    host.until("the engine is started", |_| !deck.told.lock().unwrap().is_empty());
    deck.says(CONNECTED);
    host.until("the bar is the engine's", |host| !host.state.connect.remote);
    deck.plays("Voyager");
    host.until("a song", |host| host.state.player.clock.running);
    let uri = pages::meet(&mut host);
    deck.told();

    pages::pick(&mut host, &uri, 9);
    let bar = |host: &Host| (shown(host).map(str::to_owned), host.state.player.transport.playback, host.state.player.generation);
    let picked = bar(&host);
    assert_eq!((picked.0.as_deref(), picked.1), (Some("Hit9"), Playback::Loading));
    deck.says(CoreEvent::Playing { position_ms: 90_000.0 });
    host.until("the albums are asked for", |host| host.lines().iter().filter(|line| line.contains("/v1/albums/")).count() == 2);
    host.until("a poll", |_| true);
    assert_eq!((bar(&host), deck.told()), (picked.clone(), Vec::new()));

    gate.open();
    host.until("the start", |_| !deck.told.lock().unwrap().is_empty());
    assert_eq!(deck.told(), [format!("load - 23 {} Some(9)", song_uri("Hit9"))]);
    assert_eq!(bar(&host), picked);
    deck.plays("Hit9");
    host.until("it plays", |host| host.state.player.clock.running);
    assert_eq!((shown(&host), host.state.player.generation), (Some("Hit9"), picked.2));
    // It can be moved, which only the song that is on can.
    host.send(Intent::Seek { generation: picked.2, position_ms: 60_000.0 });
    assert_eq!(deck.told(), ["seek 60000"]);
    deck.plays("Hit10");
    host.until("the next one", |host| shown(host) == Some("Hit10"));
    assert_eq!(host.state.player.generation, picked.2 + 1);

    // One that was to wait, and another picked meanwhile that needn't.
    pages::pick(&mut host, &uri, 19);
    assert_eq!(shown(&host), Some("Hit19"));
    let before = host.state.player.generation;
    host.send(Intent::Play(Play::Track(song("Hit10"))));
    assert_eq!((shown(&host), deck.told()), (Some("Hit10"), vec![format!("load - 1 {} None", song_uri("Hit10"))]));
    assert_eq!(host.state.player.generation, before + 1);
    host.rest();
    assert_eq!(deck.told(), Vec::<String>::new());

    // A pause is for the song that is shown, and that one starts for it.
    pages::pick(&mut host, &uri, 19);
    host.send(Intent::Transport(Command::TogglePlayPause));
    assert_eq!(deck.told(), [format!("load - 23 {} Some(19)", song_uri("Hit19")), "pause".to_owned()]);
    deck.plays("Hit19");
    deck.says(CoreEvent::Paused { position_ms: 0.0 });
    host.until("it is stopped", |host| host.state.player.transport.playback == Playback::Paused);
    assert_eq!((shown(&host), host.state.player.clock.running), (Some("Hit19"), false));
}

/// The listener's other device takes the song when this computer can't.
fn goes_elsewhere(mut host: Host, stage: Stage) {
    host.send(Intent::Play(Play::Track(song("Voyager"))));
    host.until("the other device is asked", |host| host.to("PUT", "/v1/me/player/play").len() == 1);
    assert_eq!(host.to("PUT", "/v1/me/player/play")[0].line(), "PUT /v1/me/player/play?device_id=kitchen");
    assert_eq!(host.state.engine.stage, stage);
    assert!(host.state.connect.remote);
    host.until("the looks go on", Host::settled);
}

fn kitchen(request: &Request) -> Option<Reply> {
    if request.path == "/v1/me/player/devices" { devices(&[device("kitchen", false, false)]) } else { None }
}

#[test]
fn without_soloist_or_a_key_a_song_goes_to_the_other_device() {
    let none = Arc::new(|_: &Client, _: Option<std::path::PathBuf>, _: Waker| Err(Missing::Engine));
    goes_elsewhere(Host::open(kitchen, chosen(), none, Vault::default()), Stage::NoEngine);
    let deck = Arc::new(Deck::default());
    goes_elsewhere(Host::open(kitchen, chosen(), finds(&deck, None, Vault::default(), open_gate()), Vault::default()), Stage::NoKey);
    assert!(deck.told().is_empty());
}

#[test]
fn a_computer_waiting_to_be_paired_leaves_the_bar_with_the_other_device() {
    let deck = Arc::new(Deck::default());
    let mut host = Host::open(kitchen, chosen(), finds(&deck, Some("a-key"), Vault::default(), open_gate()), Vault::default());
    host.until("the engine is started", |_| !deck.told.lock().unwrap().is_empty());
    deck.says(CoreEvent::AwaitingPairing { device_name: "Tint".into() });
    host.until("it says what to pick", |host| host.state.engine.stage == Stage::Pairing("Tint".into()));
    assert_eq!(host.state.player.notice, None);
    goes_elsewhere(host, Stage::Pairing("Tint".into()));
}

/// A song was pressed while none of two devices is active, and the list of them asks where it goes.
/// This computer is in that list as well.
#[test]
fn a_song_that_waits_for_a_device_to_be_chosen_plays_on_this_computer_when_that_is_the_choice() {
    let two = |request: &Request| match request.path.as_str() {
        "/v1/me/player/devices" => devices(&[device("kitchen", false, false), device("phone", false, false)]),
        "/v1/me/player" => Reply::empty(),
        _ => None,
    };
    let deck = Arc::new(Deck::default());
    let mut host = Host::open(two, State::default(), finds(&deck, Some("a-key"), Vault::default(), open_gate()), Vault::default());
    host.send(Intent::Play(Play::Track(song("Voyager"))));
    host.until("the list of devices", |host| host.state.connect.choosing && host.settled());
    assert_eq!((host.state.toolbar.open, deck.told()), (Some(ConnectSection::Devices), vec![]));

    host.send(Intent::PlayHere(true));
    // The list stays open for what the computer may have to be told: its key, or to pair it.
    assert_eq!((host.state.toolbar.open, host.state.connect.choosing), (Some(ConnectSection::Devices), false));
    assert_eq!((shown(&host), host.state.player.transport.playback), (Some("Voyager"), Playback::Loading));
    host.until("the engine is started", |_| !deck.told.lock().unwrap().is_empty());
    deck.says(CONNECTED);
    host.until("the bar is the engine's", |host| !host.state.connect.remote);
    assert_eq!(deck.told().last(), Some(&format!("load - 1 {} None", song_uri("Voyager"))));
    assert!(host.to("PUT", "/v1/me/player/play").is_empty());
}

#[test]
fn a_refused_key_says_so_and_trying_again_leaves_the_bar_alone() {
    let deck = Arc::new(Deck::default());
    let mut host = Host::open(|_| None, chosen(), finds(&deck, Some("a-key"), Vault::default(), open_gate()), Vault::default());
    host.until("the engine is started", |_| !deck.told.lock().unwrap().is_empty());
    deck.told();
    deck.says(CoreEvent::LoginFailed { message: "Not this key.".into(), refused: true });
    host.until("the refusal", |host| host.state.engine.stage == Stage::Failed("Not this key.".into()));
    host.until("the looks go on", Host::settled);
    let generation = host.state.player.generation;
    host.send(Intent::SignIn);
    assert_eq!(deck.told(), ["start a-key 32768"]);
    assert_eq!((host.state.engine.stage.clone(), host.state.player.generation), (Stage::Starting, generation));
    assert_eq!(host.state.player.notice, None, "the panel says it; the bar is another device's");
}

/// Spotify gives a player 90 days, and the next one is another program in another folder. The engine that ran the old
/// one was asked to try again, which it did with the old one, for ever.
#[test]
fn after_a_player_that_is_past_its_days_the_newer_one_is_started() {
    let (old, new) = (Arc::new(Deck::default()), Arc::new(Deck::default()));
    let finders = [&old, &new].map(|deck| finds(deck, Some("a-key"), Vault::default(), open_gate()));
    let looks = AtomicUsize::new(0);
    let finder: Finder = Arc::new(move |client, named, wake| finders[looks.fetch_add(1, Ordering::Relaxed).min(1)](client, named, wake));
    let mut host = Host::open(|_| None, chosen(), finder, Vault::default());
    host.until("the old one is started", |_| !old.told().is_empty());
    old.says(CoreEvent::SoloistExpired);
    host.until("its days are over", |host| host.state.engine.stage == Stage::Expired);
    host.session.send(&mut host.state, Intent::Reconnect);
    assert_eq!(host.state.engine.stage, Stage::Starting);
    host.until("the newer one is started", |_| !new.told().is_empty());
    assert!(old.told().iter().all(|told| !told.starts_with("start")), "the old one is left alone");
    new.says(CONNECTED);
    host.until("songs play here", |host| host.session.plays_here() && host.state.engine.stage == Stage::Ready);
}

#[test]
fn stopping_here_ends_the_engine_and_steers_the_other_device_again() {
    let deck = Arc::new(Deck::default());
    let mut host = Host::open(
        |request| if request.is("GET", "/v1/me/player") { playing(&track("Teardrop", "MassiveAttack", "Mezzanine"), true, 5_000) } else { None },
        chosen(),
        finds(&deck, Some("a-key"), Vault::default(), open_gate()),
        Vault::default(),
    );
    host.until("the engine is started", |_| !deck.told.lock().unwrap().is_empty());
    deck.says(CONNECTED);
    deck.plays("Voyager");
    host.until("it plays here", |host| shown(host) == Some("Voyager"));
    let generation = host.state.player.generation;

    host.send(Intent::PlayHere(false));
    assert_eq!(host.session.sound(), None, "another device's songs make no sound here");
    assert_eq!(host.state.engine.stage, Stage::Off);
    assert!(!host.state.settings.plays_here && host.state.connect.remote);
    assert_eq!(shown(&host), None);
    host.until("what the other device plays", |host| shown(host) == Some("Teardrop"));
    assert!(host.state.player.generation > generation, "{} after {generation}", host.state.player.generation);
    engine::see_out();
    assert!(deck.ended.load(Ordering::SeqCst));
}

#[test]
fn a_key_typed_in_is_kept_and_tried_and_forgotten_when_asked() {
    let folder = std::env::temp_dir().join(format!("tint-rune-key-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let vault = Vault::at(folder.clone());
    let deck = Arc::new(Deck::default());
    let mut state = chosen();
    state.settings.plays_here = false;
    let mut host = Host::open(|_| None, state, finds(&deck, None, vault.clone(), open_gate()), vault.clone());
    assert_eq!(host.state.engine.stage, Stage::Off, "nothing is started that wasn't chosen");
    host.send(Intent::SoloistKey(Some(Secret("typed-key".into()))));
    host.until("the engine is started", |_| !deck.told.lock().unwrap().is_empty());
    assert_eq!(deck.told(), ["start typed-key 32768"]);
    assert_eq!(vault.soloist_key().as_deref(), Some("typed-key"));
    assert!(host.state.engine.has_key && host.state.settings.plays_here);

    host.send(Intent::SoloistKey(None));
    assert!(!host.state.engine.has_key && !host.state.settings.plays_here);
    host.until("the key is gone", |_| vault.soloist_key().is_none());
    engine::see_out();
    assert!(deck.ended.load(Ordering::SeqCst));
    vault.flush();
    let _ = std::fs::remove_dir_all(&folder);
}

/// Log out pressed again while the player is still ending. The two waited for each other for as long as the end of the
/// program waits for both, and the login was still there.
#[test]
fn a_login_forgotten_twice_at_once_is_gone_before_the_program_is() {
    let folder = std::env::temp_dir().join(format!("tint-rune-twice-{}", std::process::id()));
    let vault = Vault::at(folder.clone());
    let data = folder.join("Soloist/data");
    for _ in 0..3 {
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("login"), "made up").unwrap();
        engine::forget(None, &vault);
        engine::forget(None, &vault);
        engine::see_out();
        assert!(!data.exists());
    }
    vault.flush();
    let _ = std::fs::remove_dir_all(&folder);
}

/// The next one at this computer finds neither the key nor a player that is still signed in as
/// the last.
#[test]
fn logging_out_forgets_the_key_and_whose_player_it_was_and_disconnecting_the_library_neither() {
    let folder = std::env::temp_dir().join(format!("tint-rune-out-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let vault = Vault::at(folder.clone());
    let (login, audio) = (folder.join("Soloist/data/login"), folder.join("Soloist/cache/audio"));
    let fill = || {
        for file in [&login, &audio] {
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, "made up").unwrap();
        }
    };
    for (intent, forgets) in [(Intent::DisconnectAccount, false), (Intent::LogOut, true)] {
        fill();
        vault.set_soloist_key(Some("a-key"));
        vault.save_later("searches.json", &[Past::Words("rain".into())]);
        vault.flush();
        let deck = Arc::new(Deck::default());
        let mut host = Host::open(|_| None, chosen(), finds(&deck, None, vault.clone(), open_gate()), vault.clone());
        host.until("the engine is started", |_| !deck.told.lock().unwrap().is_empty());
        deck.says(CONNECTED);
        host.until("the bar is the engine's", |host| host.session.plays_here());
        let Host { spotify: _spotify, session, mut state, .. } = host;
        assert_eq!(state.search.history.past(), [Past::Words("rain".into())]);
        let mut live = Live::over(session, vault.clone(), waker().0);
        live.send(&mut state, intent);
        assert_eq!(state.library.account, Some(Account::SignedOut(None)));
        // What was searched for is not for whoever signs in next.
        vault.flush();
        assert!(state.search.history.past().is_empty() && crate::session::searches(&vault).is_empty());
        assert_eq!((state.settings.plays_here, state.engine.has_key), (!forgets, !forgets));
        engine::see_out();
        vault.flush();
        assert!(deck.ended.load(Ordering::SeqCst));
        assert_eq!((vault.soloist_key().is_none(), !login.exists(), audio.exists()), (forgets, forgets, true));
        if forgets {
            // With no player running and nobody signed in, there may still be one's things.
            fill();
            live.send(&mut state, Intent::LogOut);
            engine::see_out();
            assert!(!login.exists() && audio.exists());
        }
        vault.flush();
        drop(live);
    }
    vault.flush();
    let _ = std::fs::remove_dir_all(&folder);
}

/// Soloist says about once a second where the song is. A poll that reports a change has the whole view built.
#[test]
fn a_position_that_agrees_with_the_bar_is_no_change() {
    let deck = Arc::new(Deck::default());
    let mut host = Host::open(|_| None, chosen(), finds(&deck, Some("a-key"), Vault::default(), open_gate()), Vault::default());
    host.until("the engine is started", |_| !deck.told.lock().unwrap().is_empty());
    deck.says(CONNECTED);
    deck.plays("Voyager");
    // Whether it is liked is asked after everything else that a song brings with it.
    host.until("it plays, and all about it is known", |host| {
        host.state.player.clock.running && host.session.rests() && host.state.saved.get(&song_uri("Voyager")).is_some()
    });
    // The app clock stands still here, and the song on the bar with it.
    let bar = host.state.player.position_ms(host.state.now);
    let mut says = |position_ms: f64| {
        deck.says(CoreEvent::Position { position_ms });
        host.session.poll(&mut host.state)
    };
    let changes = [0.0, 60.0, 30.0, 90.0, 10.0].map(|off| says(bar + off));
    assert_eq!(changes, [false; 5]);
    assert!(says(bar + 5_000.0));
    // The engine's clock is the real one, and has gone on since it was heard.
    assert!((5_000.0..6_000.0).contains(&(host.state.player.position_ms(host.state.now) - bar)));
}

/// Music goes on for hours behind a hidden window, and nobody sees there whether a song is liked.
/// Back in view, the one that plays by then is asked about, and none that came and went.
#[test]
fn songs_that_come_and_go_behind_a_hidden_window_are_not_asked_about() {
    let deck = Arc::new(Deck::default());
    let mut host = Host::open(|_| None, chosen(), finds(&deck, Some("a-key"), Vault::default(), open_gate()), Vault::default());
    host.until("the engine is started", |_| !deck.told.lock().unwrap().is_empty());
    deck.says(CONNECTED);
    // The devices are asked for on the same thread, behind whatever the song had asked: once they are back, so is that.
    let plays = |host: &mut Host, name: &str| {
        deck.plays(name);
        host.until("the song", |host| shown(host) == Some(name));
        behind(host);
    };
    let asked = |host: &Host| -> Vec<String> {
        host.to("GET", "/v1/me/library/contains").iter().map(|request| request.param("uris").unwrap().to_owned()).collect()
    };
    plays(&mut host, "Voyager");
    host.until("whether it is liked", |host| host.state.saved.get(&song_uri("Voyager")).is_some());
    assert_eq!(asked(&host), [song_uri("Voyager")]);

    host.state.visible = false;
    for name in ["Aerodynamic", "Teardrop", "Angel"] {
        plays(&mut host, name);
    }
    assert_eq!(asked(&host).len(), 1, "nobody sees whether they are liked: {:?}", asked(&host));
    assert_eq!(host.session.wake_at(), None, "nor is anything put off that would wake the window");

    host.state.visible = true;
    host.until("whether the last one is liked", |host| host.state.saved.get(&song_uri("Angel")).is_some());
    behind(&mut host);
    assert_eq!(asked(&host), [song_uri("Voyager"), song_uri("Angel")]);
}

/// Until all that was sent to Spotify's player thread before now has been answered.
fn behind(host: &mut Host) {
    host.state.connect.available = true;
    host.state.toolbar.open = Some(tint_ui::model::ConnectSection::Devices);
    host.send(Intent::RefreshConnect(tint_ui::model::ConnectSection::Devices));
    host.until("the devices", |host| !host.state.connect.loading);
}

/// An engine that plays at a window in front, and LRCLIB, which knows words for every song. It answers once `hold` is open.
fn sung(hold: Gate) -> (Arc<Deck>, Host) {
    let deck = Arc::new(Deck::default());
    let words = move |request: &Request| {
        if request.path != "/api/get" {
            return None;
        }
        hold.wait();
        Reply::json(format!(r#"{{"syncedLyrics":"[00:02]{}"}}"#, request.param("track_name").unwrap()))
    };
    let mut host = Host::open(words, chosen(), finds(&deck, Some("a-key"), Vault::default(), open_gate()), Vault::default());
    host.until("the engine is started", |_| !deck.told.lock().unwrap().is_empty());
    deck.says(CONNECTED);
    (deck, host)
}

/// `name` comes on, and what was asked about its words is answered. A question shows at once as `Loading`.
fn sing(deck: &Deck, host: &mut Host, name: &str) {
    deck.sings(name);
    host.until("the song", |host| shown(host) == Some(name));
    host.until("its words, if they were asked for", |host| host.state.player.lyrics != Lyrics::Loading);
}

fn words(host: &Host) -> Option<&str> {
    match &host.state.player.lyrics {
        Lyrics::Synced(lines) => lines.first().map(|line| line.text.as_str()),
        _ => None,
    }
}

/// The songs whose words were asked for.
fn looked_up(host: &Host) -> Vec<String> {
    host.to("GET", "/api/get").iter().map(|request| request.param("track_name").unwrap().to_owned()).collect()
}

/// Music goes on for hours behind a hidden window, and nobody reads the words there. Back in view, those of the
/// song that plays by then are looked up, and of none that came and went.
#[test]
fn no_words_are_looked_up_behind_a_hidden_window_whose_page_has_none() {
    for surface in [Surface::Library, Surface::NowPlaying] {
        let (deck, mut host) = sung(open_gate());
        host.state.settings.split_lyrics = false;
        host.state.nav.show(surface);
        sing(&deck, &mut host, "Voyager");
        assert_eq!((words(&host), looked_up(&host)), (Some("Voyager"), vec!["Voyager".to_owned()]));

        host.state.visible = false;
        for name in ["Aerodynamic", "Teardrop", "Angel"] {
            sing(&deck, &mut host, name);
        }
        assert_eq!(looked_up(&host), ["Voyager"], "nobody reads the others, on {surface:?}");

        host.state.visible = true;
        host.session.poll(&mut host.state);
        assert_eq!(host.state.player.lyrics, Lyrics::Loading, "the words of the first song are not those of the last");
        host.until("the words of the last one", |host| words(host) == Some("Angel"));
        assert_eq!(looked_up(&host), ["Voyager", "Angel"]);
    }
}

/// A page with the words on it has them there when it comes back.
#[test]
fn a_hidden_page_with_the_words_on_it_looks_each_of_them_up() {
    for surface in [Surface::Lyrics, Surface::NowPlaying] {
        let (deck, mut host) = sung(open_gate());
        host.state.nav.show(surface);
        host.state.visible = false;
        let songs = ["Voyager", "Aerodynamic", "Teardrop", "Angel"];
        for name in songs {
            sing(&deck, &mut host, name);
            assert_eq!(words(&host), Some(name), "on {surface:?}");
        }
        assert_eq!(looked_up(&host), songs);
    }
}

#[test]
fn words_that_come_while_the_window_is_hidden_are_there_on_return() {
    let gate = Gate::default();
    let (deck, mut host) = sung(gate.clone());
    deck.sings("Voyager");
    host.until("the question", |host| looked_up(host) == ["Voyager"]);
    host.until("whether it is liked", |host| host.state.saved.get(&song_uri("Voyager")).is_some());
    host.state.visible = false;
    behind(&mut host);
    host.rest();
    while host.woken.try_recv().is_ok() {}
    gate.open();
    host.woken.recv_timeout(Duration::from_secs(10)).expect("the answer wakes the window");
    host.session.poll(&mut host.state);

    host.state.visible = true;
    host.until("the words", |host| words(host) == Some("Voyager"));
    assert_eq!(looked_up(&host), ["Voyager"]);
}

#[test]
fn the_engine_goes_with_the_session() {
    let deck = Arc::new(Deck::default());
    let mut host = Host::open(|_| None, chosen(), finds(&deck, Some("a-key"), Vault::default(), open_gate()), Vault::default());
    host.until("the engine is started", |_| !deck.told.lock().unwrap().is_empty());
    drop(host);
    engine::see_out();
    assert!(deck.ended.load(Ordering::SeqCst));
}

/// The account has Tint on two computers, by the same name. The address of the one a start is for is
/// kept, so the first start of a run asks for no list.
#[test]
fn a_start_through_spotify_knows_this_computer_from_the_run_before() {
    let folder = std::env::temp_dir().join(format!("tint-rune-starts-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let vault = Vault::at(folder.clone());
    // Which of the two plays, and what Spotify calls this one.
    let there = Arc::new(Mutex::new((false, "desk")));
    let known = there.clone();
    let spotify = Spotify::start(Arc::new(move |request| {
        let (plays, desk) = *known.lock().unwrap();
        let named = |id, active| device(id, active, false).replacen(&format!(r#""name":"{id}""#), r#""name":"Tint""#, 1);
        match request.path.as_str() {
            "/v1/me/player/devices" => devices(&[device("phone", false, false), named("laptop", !plays), named(desk, plays)]),
            "/v1/me/player/play" if ![desk, "laptop"].contains(&request.param("device_id").unwrap()) => Reply::status(404),
            _ => None,
        }
    }));
    let client = client(&spotify, SCOPE);
    // What Soloist says of itself, and what is asked of Spotify for a song further down an album.
    let run = |active: bool| Starts::new(client.clone(), vault.clone(), move || active);
    let ask = |starts: &Starts| {
        let request = PlayRequest { context_uri: Some("spotify:album:a".into()), start_uri: Some(song_uri("Voyager")), ..PlayRequest::default() };
        assert!(starts.takes(&request));
        starts.start(&request, "Tint").expect("a start");
        vault.flush();
        let asked = std::mem::take(&mut *spotify.requests.lock().unwrap());
        asked.iter().filter(|request| request.path != "/api/token").map(Request::line).collect::<Vec<_>>()
    };
    let (list, start) = ("GET /v1/me/player/devices".to_owned(), |id: &str| format!("PUT /v1/me/player/play?device_id={id}"));
    let kept = || {
        vault.flush();
        vault.load::<Option<String>>(engine::ADDRESS).flatten()
    };

    // Soloist isn't active, so of the two it is the one that isn't. That is nothing to go by the next time.
    assert_eq!(ask(&run(false)), [list.clone(), start("desk")]);
    assert_eq!(kept(), None);
    there.lock().unwrap().0 = true;
    let starts = run(true);
    assert_eq!((ask(&starts), ask(&starts)), (vec![list.clone(), start("desk")], vec![start("desk")]));

    // The next run, and one after Spotify gave the computer another address.
    assert_eq!(ask(&run(false)), [start("desk")]);
    there.lock().unwrap().1 = "desk-2";
    let starts = run(true);
    assert_eq!(ask(&starts), [start("desk"), list.clone(), start("desk-2")]);
    assert_eq!((ask(&starts), ask(&run(true))), (vec![start("desk-2")], vec![start("desk-2")]));

    // Spotify was late to say which of the two is active, so the song went to the other, which takes over.
    there.lock().unwrap().0 = false;
    engine::forget(None, &vault);
    vault.flush();
    let starts = run(true);
    assert_eq!(ask(&starts), [list.clone(), start("laptop")]);
    starts.overtaken();
    there.lock().unwrap().0 = true;
    assert_eq!((ask(&starts), kept().as_deref()), (vec![list, start("desk-2")], Some("desk-2")));
    // One that takes over in a run that started nothing has nothing to do with the address.
    run(true).overtaken();
    assert_eq!(kept().as_deref(), Some("desk-2"));

    // It goes with the login it belongs to.
    engine::forget(None, &vault);
    engine::see_out();
    assert_eq!(kept(), None);
    let _ = std::fs::remove_dir_all(&folder);
}
