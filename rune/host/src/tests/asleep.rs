//! No device is active. Spotify says so of one that was paused ten minutes ago, though its
//! app is open and has the song, and of everything when Tint has just been opened. Space
//! goes on with the music all the same.

use super::ahead::look;
use super::*;

/// A computer called desk on which Voyager was paused, as Spotify remembers it: it is active
/// or not, it has the song or another, and it is there or it was closed. A phone that isn't
/// active may be listed beside it.
struct Desk {
    phone: AtomicBool,
    active: AtomicBool,
    plays: AtomicBool,
    on: Mutex<String>,
    closed: AtomicBool,
    /// It is listed, and Spotify can't reach it.
    fails: AtomicBool,
}

impl Desk {
    fn paused() -> Arc<Desk> {
        let on = Mutex::new(track("Voyager", "DaftPunk", "Discovery"));
        let [phone, plays, closed, fails] = [false; 4].map(AtomicBool::new);
        Arc::new(Desk { phone, active: AtomicBool::new(true), plays, on, closed, fails })
    }

    fn answer(&self, request: &Request) -> Option<Reply> {
        let (yes, closed) = (Ordering::SeqCst, self.closed.load(Ordering::SeqCst));
        match (request.method.as_str(), request.path.as_str()) {
            ("GET", "/v1/me/player") if !self.active.load(yes) => Reply::empty(),
            ("GET", "/v1/me/player") => {
                let mut now: Value = serde_json::from_str(&playing(&self.on.lock().unwrap(), self.plays.load(yes), 187_000).unwrap().body).unwrap();
                now["context"] = serde_json::json!({ "type": "playlist", "uri": mine() });
                Reply::json(now.to_string())
            }
            ("GET", "/v1/me/player/devices") => {
                let phone = self.phone.load(yes).then(|| device("phone", false, false));
                devices(&phone.into_iter().chain([device(if closed { "kitchen" } else { "desk" }, self.active.load(yes), false)]).collect::<Vec<_>>())
            }
            // Of a device that isn't active it says that nothing is lined up.
            ("GET", "/v1/me/player/queue") if self.active.load(yes) => {
                let next = [track("Aerodynamic", "DaftPunk", "Discovery"), track("Teardrop", "MassiveAttack", "Mezzanine")];
                Reply::json(format!(r#"{{"currently_playing":{},"queue":[{}]}}"#, self.on.lock().unwrap(), next.join(",")))
            }
            ("PUT", "/v1/me/player") if closed && request.json()["device_ids"][0] == "desk" => Reply::status(404),
            ("PUT", "/v1/me/player") if self.fails.load(yes) && request.json()["device_ids"][0] == "desk" => Reply::status(500),
            ("PUT", "/v1/me/player") => {
                self.active.store(true, yes);
                None
            }
            // It hears nothing while it isn't the active one.
            ("PUT" | "POST", path) if path.starts_with("/v1/me/player/") && !self.active.load(yes) => Reply::status(404),
            ("PUT", "/v1/me/player/play") => {
                self.plays.store(true, yes);
                None
            }
            ("PUT", "/v1/me/player/pause") => {
                self.plays.store(false, yes);
                None
            }
            _ => None,
        }
    }

    fn host(self: &Arc<Desk>) -> Host {
        let desk = self.clone();
        Host::start(move |request| desk.answer(request))
    }
}

fn mine() -> String {
    format!("spotify:playlist:{}", id("Mine"))
}

fn bar(host: &Host) -> (Option<&str>, Playback, f64) {
    let player = &host.state.player;
    (player.track.as_ref().map(|track| track.name.as_str()), player.transport.playback, player.position_ms(host.state.now))
}

/// The commands Spotify got, in the order they were given.
fn told(host: &Host) -> Vec<String> {
    host.lines().into_iter().filter(|line| line.starts_with("PUT /v1/me/player") || line.starts_with("POST /v1/me/player")).collect()
}

/// The device was forgotten between two looks, and the song is still on the bar.
fn forgotten(desk: &Arc<Desk>) -> Host {
    let mut host = desk.host();
    host.until("the paused song", |host| host.state.player.track.is_some() && host.settled());
    let before = (host.state.player.generation, host.state.player.context.clone());
    desk.active.store(false, Ordering::SeqCst);
    look(&mut host);
    assert_eq!(bar(&host), (Some("Voyager"), Playback::Paused, 187_000.0));
    assert_eq!((host.state.player.generation, host.state.player.context.clone()), before, "it is the same song, not one more");
    // Nothing plays anywhere, so there is no volume to set.
    assert!(!host.state.player.volume_available);
    // And the looks go on, at rest, with nothing to draw again for.
    let due = host.session.wake_at().unwrap();
    assert_eq!(due, host.state.now + 10.0);
    host
}

#[test]
fn a_device_spotify_forgot_keeps_its_song_and_play_goes_on_with_it_there() {
    let desk = Desk::paused();
    let mut host = forgotten(&desk);
    host.send(Intent::Transport(Command::TogglePlayPause));
    // It takes a moment to wake, and the button says so.
    assert_eq!(bar(&host), (Some("Voyager"), Playback::Loading, 187_000.0));
    host.until("it is told to play", |host| told(host).len() == 2 && host.settled());
    assert_eq!(told(&host), ["PUT /v1/me/player".to_owned(), format!("PUT /v1/me/player/play?{DESK}")]);
    assert_eq!(host.to("PUT", "/v1/me/player")[0].json(), serde_json::json!({ "device_ids": ["desk"], "play": false }));
    // What is on there goes on: nothing is started anew, and what was queued stays queued.
    assert!(host.to("PUT", "/v1/me/player/play")[0].body.is_empty());
    look(&mut host);
    assert_eq!(bar(&host), (Some("Voyager"), Playback::Playing, 187_000.0));
    assert_eq!((host.message(), host.state.player.generation, host.state.player.volume_available), (None, 1, true));
    // From here on it is a device like any other.
    host.send(Intent::Transport(Command::TogglePlayPause));
    host.until("the pause", |host| told(host).len() == 3 && host.settled());
    assert_eq!(told(&host)[2], format!("PUT /v1/me/player/pause?{DESK}"));
}

#[test]
fn every_other_command_wakes_the_device_as_well() {
    let desk = Desk::paused();
    for (intent, line) in [
        (Intent::Transport(Command::Next), "POST /v1/me/player/next?device_id=desk"),
        (Intent::Transport(Command::Shuffle), "PUT /v1/me/player/shuffle?device_id=desk&state=true"),
        (Intent::Seek { generation: 1, position_ms: 60_000.0 }, "PUT /v1/me/player/seek?device_id=desk&position_ms=60000"),
        (Intent::Library(Action::Queue { song: "spotify:track:a".into() }), "POST /v1/me/player/queue?device_id=desk&uri=spotify:track:a"),
    ] {
        desk.active.store(true, Ordering::SeqCst);
        let mut host = forgotten(&desk);
        host.send(intent);
        host.until("the command", |host| told(host).len() == 2 && host.settled());
        assert_eq!(told(&host), ["PUT /v1/me/player", line]);
        assert_eq!((host.message(), desk.plays.load(Ordering::SeqCst)), (None, false), "{line}");
    }
}

/// Somebody played something else on it since, or its app was closed and opened.
#[test]
fn a_device_that_has_another_song_by_now_is_told_which_to_play_and_from_where() {
    let desk = Desk::paused();
    let mut host = forgotten(&desk);
    *desk.on.lock().unwrap() = track("Teardrop", "MassiveAttack", "Mezzanine");
    host.send(Intent::Transport(Command::TogglePlayPause));
    host.until("the start", |host| host.to("PUT", "/v1/me/player/play").len() == 1 && host.settled());
    let start = &host.to("PUT", "/v1/me/player/play")[0];
    assert_eq!(start.line(), format!("PUT /v1/me/player/play?{DESK}"));
    assert_eq!(start.json(), serde_json::json!({ "context_uri": mine(), "offset": { "uri": song_uri("Voyager") }, "position_ms": 187_000 }));
}

#[test]
fn a_device_that_has_gone_leaves_the_song_to_the_only_one_there_is() {
    let desk = Desk::paused();
    let mut host = forgotten(&desk);
    desk.closed.store(true, Ordering::SeqCst);
    host.send(Intent::Transport(Command::TogglePlayPause));
    host.until("the start", |host| host.to("PUT", "/v1/me/player/play").len() == 1 && host.settled());
    let moved: Vec<Value> = host.to("PUT", "/v1/me/player").iter().map(|request| request.json()["device_ids"][0].clone()).collect();
    assert_eq!(moved, ["desk", "kitchen"]);
    let start = &host.to("PUT", "/v1/me/player/play")[0];
    assert_eq!((start.param("device_id"), &start.json()["position_ms"]), (Some("kitchen"), &serde_json::json!(187_000)));
    assert_eq!(host.message(), None);
}

/// A song picked on a page goes where music played last, as Play does, whatever else is listed;
/// and once that has gone, to the only one there is.
#[test]
fn a_song_picked_while_no_device_is_active_goes_where_music_played_last() {
    for (closed, phone, goes) in [(false, true, "desk"), (true, false, "kitchen")] {
        let desk = Desk::paused();
        let mut host = forgotten(&desk);
        desk.closed.store(closed, Ordering::SeqCst);
        desk.phone.store(phone, Ordering::SeqCst);
        host.send(Intent::Play(Play::Track(here::song("Aerodynamic"))));
        host.until("an answer", |host| (desk.plays.load(Ordering::SeqCst) || host.message().is_some()) && host.settled());
        // It heard nothing before it was woken.
        let start = format!("PUT /v1/me/player/play?device_id={goes}");
        assert_eq!((told(&host), host.message()), (vec![start.clone(), "PUT /v1/me/player".into(), start], None));
        assert_eq!(host.to("PUT", "/v1/me/player")[0].json()["device_ids"][0], goes);
        assert_eq!(host.to("PUT", "/v1/me/player/play")[1].json(), serde_json::json!({ "uris": [song_uri("Aerodynamic")] }));
        assert_eq!((bar(&host).0, bar(&host).1), (Some("Aerodynamic"), Playback::Loading), "until the next look says that it plays");
    }
}

/// The device that played last has gone, and two others are there.
fn between_two(desk: &Arc<Desk>) -> Host {
    let host = forgotten(desk);
    desk.closed.store(true, Ordering::SeqCst);
    desk.phone.store(true, Ordering::SeqCst);
    host
}

fn asked_where(host: &mut Host) {
    host.until("the list of devices", |host| host.state.connect.choosing && host.state.connect.devices.len() == 2 && host.settled());
    assert_eq!((host.state.toolbar.open, host.message()), (Some(ConnectSection::Devices), None));
    assert_eq!(bar(host), (Some("Voyager"), Playback::Paused, 187_000.0), "nothing plays yet");
}

/// "No Spotify device is active" was all it said, with both of them in the list.
#[test]
fn of_several_devices_the_listener_chooses_and_the_song_that_was_picked_plays_there() {
    let desk = Desk::paused();
    let mut host = between_two(&desk);
    host.send(Intent::Play(Play::Track(here::song("Aerodynamic"))));
    asked_where(&mut host);
    assert_eq!(told(&host), Vec::<String>::new());

    host.send(Intent::Transfer { device: "kitchen".into() });
    assert_eq!((host.state.toolbar.open, host.state.connect.choosing), (None, false));
    assert_eq!((bar(&host).0, bar(&host).1), (Some("Aerodynamic"), Playback::Loading));
    host.until("the start", |host| desk.plays.load(Ordering::SeqCst) && host.settled());
    let start = "PUT /v1/me/player/play?device_id=kitchen".to_owned();
    assert_eq!((told(&host), host.message()), (vec![start.clone(), "PUT /v1/me/player".into(), start], None));
    assert_eq!(host.to("PUT", "/v1/me/player/play")[1].json(), serde_json::json!({ "uris": [song_uri("Aerodynamic")] }));

    // It is known from then on.
    desk.active.store(false, Ordering::SeqCst);
    desk.plays.store(false, Ordering::SeqCst);
    look(&mut host);
    host.send(Intent::Play(Play::Track(here::song("Teardrop"))));
    host.until("the next one", |host| desk.plays.load(Ordering::SeqCst) && host.settled());
    assert!(!host.state.connect.choosing);
}

#[test]
fn play_asks_where_as_well_and_closing_the_list_calls_it_off() {
    let desk = Desk::paused();
    let mut host = between_two(&desk);
    let play = Intent::Transport(Command::TogglePlayPause);
    host.send(play.clone());
    asked_where(&mut host);
    // Closed again, a device chosen later is only chosen.
    host.state.toolbar.open = None;
    host.session.poll(&mut host.state);
    assert!(!host.state.connect.choosing);

    host.send(play);
    asked_where(&mut host);
    host.send(Intent::Transfer { device: "phone".into() });
    host.until("the song goes on", |host| desk.plays.load(Ordering::SeqCst) && host.settled());
    let start = &host.to("PUT", "/v1/me/player/play")[0];
    assert_eq!((start.param("device_id"), &start.json()["position_ms"]), (Some("phone"), &serde_json::json!(187_000)));
}

/// Spotify answered 500 for a computer in its list. "Spotify returned HTTP 500. Try again." was all that came of Play then,
/// with a phone there to play on.
#[test]
fn play_asks_where_when_the_device_that_was_last_is_listed_and_cant_be_reached() {
    let desk = Desk::paused();
    let mut host = forgotten(&desk);
    desk.fails.store(true, Ordering::SeqCst);
    desk.phone.store(true, Ordering::SeqCst);
    host.send(Intent::Transport(Command::TogglePlayPause));
    asked_where(&mut host);
    host.send(Intent::Transfer { device: "phone".into() });
    host.until("the song goes on", |host| desk.plays.load(Ordering::SeqCst) && host.settled());
    assert_eq!(host.to("PUT", "/v1/me/player/play")[0].param("device_id"), Some("phone"));
}

/// Nothing plays, so Spotify calls none of them the active one, whatever was chosen.
#[test]
fn a_device_that_was_chosen_is_said_to_be_while_none_is_active() {
    let desk = Desk::paused();
    let mut host = between_two(&desk);
    host.state.toolbar.open = Some(ConnectSection::Devices);
    host.until("the list", |host| host.state.connect.devices.len() == 2 && host.settled());
    host.send(Intent::Transfer { device: "phone".into() });
    host.until("the move", |host| host.to("PUT", "/v1/me/player").len() == 1 && !host.state.connect.loading && host.settled());
    assert_eq!(host.state.connect.chosen.as_deref(), Some("phone"));
}

/// The queue has been open since before the device was forgotten.
#[test]
fn a_song_pressed_in_the_queue_of_a_sleeping_device_wakes_it() {
    let desk = Desk::paused();
    desk.phone.store(true, Ordering::SeqCst);
    let mut host = desk.host();
    host.until("the paused song", |host| host.state.player.track.is_some() && host.settled());
    host.state.toolbar.open = Some(tint_ui::model::ConnectSection::Queue);
    host.until("the queue", |host| host.state.connect.queue.len() == 2 && !host.state.connect.loading);
    desk.active.store(false, Ordering::SeqCst);
    host.send(Intent::PlayQueued { position: 1 });
    host.until("an answer", |host| told(host).len() == 4 && !host.state.connect.loading && host.settled());
    let play = format!("PUT /v1/me/player/play?{DESK}");
    // The songs of the queue alone are for a list that can't be started, and not for a device that sleeps.
    assert_eq!((told(&host), host.state.connect.error.as_deref()), (vec!["PUT /v1/me/player/play".to_owned(), play.clone(), "PUT /v1/me/player".to_owned(), play], None));
    for start in host.to("PUT", "/v1/me/player/play") {
        assert_eq!(start.json(), serde_json::json!({ "context_uri": mine(), "offset": { "uri": song_uri("Teardrop") } }));
    }
}

/// A window that nobody sees looks at nothing, and media keys work all the same.
#[test]
fn a_device_forgotten_since_the_last_look_is_woken_as_well() {
    let desk = Desk::paused();
    let mut host = desk.host();
    host.until("the paused song", |host| host.state.player.track.is_some() && host.settled());
    desk.active.store(false, Ordering::SeqCst);
    host.send(Intent::Transport(Command::Resume));
    host.until("it plays", |host| told(host).len() == 3 && host.settled());
    let play = format!("PUT /v1/me/player/play?{DESK}");
    assert_eq!(told(&host), [play.clone(), "PUT /v1/me/player".into(), play]);
    assert_eq!((host.message(), bar(&host).1), (None, Playback::Playing));
}

#[test]
fn a_tint_just_opened_offers_the_last_song_and_play_starts_it_where_music_played_last() {
    let folder = std::env::temp_dir().join(format!("tint-rune-asleep-{}", std::process::id()));
    let nobody = || -> Finder { Arc::new(|_, _, _| Err(Missing::Key)) };
    let desk = Desk::paused();
    // The run before saw where it played.
    let (vault, there) = (Vault::at(folder.clone()), desk.clone());
    let mut host = Host::open(move |request| there.answer(request), State::default(), nobody(), vault.clone());
    host.until("the paused song", |host| host.state.player.track.is_some() && host.settled());
    drop(host);
    // Which song it was wasn't noted.
    crate::shelf::forget(&vault);
    vault.flush();

    desk.active.store(false, Ordering::SeqCst);
    let there = desk.clone();
    // By now there is a second device that isn't active either, so it takes knowing which.
    let both = move |request: &Request| match request.path.as_str() {
        "/v1/me/player/devices" => devices(&[device("phone", false, false), device("desk", false, false)]),
        _ => there.answer(request),
    };
    let mut host = Host::open(both, State::default(), nobody(), Vault::at(folder.clone()));
    host.until("the song that was played last", |host| host.state.player.track.is_some() && host.settled());
    assert_eq!(bar(&host), (Some("Aerodynamic"), Playback::Paused, 0.0));
    assert_eq!(host.state.player.context, Some(mine()));
    host.send(Intent::Transport(Command::TogglePlayPause));
    host.until("the start", |host| host.to("PUT", "/v1/me/player/play").len() == 1 && host.settled());
    let start = &host.to("PUT", "/v1/me/player/play")[0];
    assert_eq!(start.line(), format!("PUT /v1/me/player/play?{DESK}"));
    assert_eq!(start.json(), serde_json::json!({ "context_uri": mine(), "offset": { "uri": song_uri("Aerodynamic") } }));
    let _ = std::fs::remove_dir_all(&folder);
}

/// On a day Spotify refuses the library, the songs played last with it, the bar was empty beside
/// a Home full of songs. It has the last one this computer remembers, whoever is to play it.
#[test]
fn with_the_library_refused_a_tint_just_opened_offers_the_song_this_computer_remembers() {
    use here::{CONNECTED, Deck, chosen, finds};
    let desk = Desk::paused();
    desk.active.store(false, Ordering::SeqCst);
    let refuses = |desk: &Arc<Desk>| {
        let there = desk.clone();
        move |request: &Request| match request.path.as_str() {
            "/v1/me/player/recently-played" => Reply::status(500),
            path if path.starts_with("/v1/me/player") || path == "/api/token" => there.answer(request),
            _ => Reply::status(500),
        }
    };
    let (folder, vault) = remembering("offers");
    let mut host = Host::open(refuses(&desk), State::default(), Arc::new(|_, _, _| Err(Missing::Key)), vault.clone());
    host.until("the song that was played here last", |host| host.state.player.track.is_some() && host.settled());
    assert_eq!(bar(&host), (Some("Played 60 seconds ago"), Playback::Paused, 0.0));
    host.send(Intent::Transport(Command::TogglePlayPause));
    host.until("the start", |host| host.to("PUT", "/v1/me/player/play").len() == 1 && host.settled());
    let start = &host.to("PUT", "/v1/me/player/play")[0];
    assert_eq!((start.line(), start.json()), (format!("PUT /v1/me/player/play?{DESK}"), serde_json::json!({ "uris": [song_uri("Aerodynamic")] })));
    drop(host);

    // The engine of this computer may be up before Spotify has refused, or after.
    desk.active.store(false, Ordering::SeqCst);
    for engine_first in [true, false] {
        let (deck, engine) = (Arc::new(Deck::default()), Gate::default());
        let mut host = Host::open(refuses(&desk), chosen(), finds(&deck, Some("a-key"), vault.clone(), engine.clone()), vault.clone());
        if !engine_first {
            host.until("the songs this computer remembers", |host| host.state.library.home.ready().is_some());
        }
        engine.open();
        host.until("the engine is started", |_| !deck.told.lock().unwrap().is_empty());
        deck.says(CONNECTED);
        host.until("the song on the engine's bar", |host| !host.state.connect.remote && host.state.player.track.is_some());
        assert_eq!(bar(&host), (Some("Played 60 seconds ago"), Playback::Paused, 0.0));
    }
    let _ = std::fs::remove_dir_all(&folder);
}

/// It was at a podcast or an advert, which comes without a song. Every look says so once more.
#[test]
fn a_sleeping_device_that_names_no_song_leaves_the_last_one_as_it_is() {
    let nothing = |request: &Request| {
        let desk = device("desk", false, false);
        let body = format!(r#"{{"device":{desk},"is_playing":false,"item":null,"progress_ms":0,"shuffle_state":false,"repeat_state":"off"}}"#);
        if request.is("GET", "/v1/me/player") { Reply::json(body) } else { None }
    };
    let mut host = Host::start(nothing);
    host.until("the last song", |host| host.state.player.track.is_some() && host.settled());
    let before = host.state.player.generation;
    for _ in 0..3 {
        look(&mut host);
        assert_eq!((bar(&host), host.state.player.generation), ((Some("Aerodynamic"), Playback::Paused, 0.0), before));
    }
}

#[test]
fn with_nothing_to_play_it_on_play_says_so_and_leaves_the_song_on_offer() {
    let mut host = Host::start(|_| None);
    host.until("the last song", |host| host.state.player.track.is_some() && host.settled());
    let before = (host.state.player.generation, Some("Aerodynamic"), Playback::Paused, 0.0);
    for _ in 0..2 {
        host.send(Intent::Transport(Command::TogglePlayPause));
        host.until("the refusal", |host| host.message().is_some() && host.settled());
        assert!(host.message().unwrap().starts_with("No Spotify device is active."), "{:?}", host.message());
        let (name, playback, position) = bar(&host);
        assert_eq!((host.state.player.generation, name, playback, position), before);
        host.send(Intent::DismissNotice);
    }
    assert!(told(&host).is_empty());
}

/// It plays in a moment, and the button says Pause.
#[test]
fn a_press_while_a_picked_song_loads_stops_it() {
    let desk = Desk::paused();
    let mut host = desk.host();
    host.until("the paused song", |host| host.state.player.track.is_some() && host.settled());
    host.send(Intent::Play(Play::Track(here::song("Aerodynamic"))));
    assert_eq!(bar(&host), (Some("Aerodynamic"), Playback::Loading, 0.0));
    host.send(Intent::Transport(Command::TogglePlayPause));
    assert_eq!(bar(&host), (Some("Aerodynamic"), Playback::Paused, 0.0));
    host.until("both are answered", |host| told(host).len() == 2 && host.settled());
    assert_eq!(told(&host), ["PUT /v1/me/player/play".to_owned(), format!("PUT /v1/me/player/pause?{DESK}")]);
    assert!(!desk.plays.load(Ordering::SeqCst));
}

/// A device that is still opening what the song plays from may forget the pause. Spotify says
/// yes to it all the same, and the song begins.
#[test]
fn a_press_the_device_was_not_ready_for_is_sent_again_once_the_song_plays() {
    let (desk, opening) = (Desk::paused(), AtomicBool::new(true));
    let there = desk.clone();
    let mut host = Host::start(move |request| {
        if request.is("PUT", "/v1/me/player/play") && !request.body.is_empty() {
            *there.on.lock().unwrap() = track("Aerodynamic", "DaftPunk", "Discovery");
        }
        // Answered as if it had been done.
        if request.is("PUT", "/v1/me/player/pause") && opening.swap(false, Ordering::SeqCst) {
            return None;
        }
        there.answer(request)
    });
    host.until("the paused song", |host| host.state.player.track.is_some() && host.settled());
    host.send(Intent::Play(Play::Track(here::song("Aerodynamic"))));
    host.send(Intent::Transport(Command::TogglePlayPause));
    host.until("both are answered", |host| told(host).len() == 2 && host.settled());
    assert!(desk.plays.load(Ordering::SeqCst));

    host.state.now = host.session.wake_at().expect("a next look");
    host.until("it is told again", |host| {
        assert_eq!((bar(host).0, bar(host).1, host.message()), (Some("Aerodynamic"), Playback::Paused, None), "the bar shows what was asked for all the while");
        told(host).len() == 3 && host.settled()
    });
    assert_eq!(told(&host)[2], format!("PUT /v1/me/player/pause?{DESK}"));
    assert!(!desk.plays.load(Ordering::SeqCst));

    // The next press starts it, and nothing takes that back.
    host.send(Intent::Transport(Command::TogglePlayPause));
    host.until("it is told to play", |host| told(host).len() == 4 && host.settled());
    look(&mut host);
    assert_eq!((told(&host).len(), bar(&host).1), (4, Playback::Playing));
}

/// The same on this computer, whose engine has no song of its own until it is told to play.
#[test]
fn this_computer_offers_the_last_song_too_and_play_takes_over_what_spotify_has_of_it() {
    use here::{CONNECTED, Deck, chosen, finds};
    // The engine may be up before the history is here, or after.
    for engine_first in [true, false] {
        let (deck, history, engine) = (Arc::new(Deck::default()), Gate::default(), Gate::default());
        let held = history.clone();
        let late = move |request: &Request| {
            if request.path == "/v1/me/player/recently-played" {
                held.wait();
            }
            None
        };
        let mut host = Host::open(late, chosen(), finds(&deck, Some("a-key"), Vault::default(), engine.clone()), Vault::default());
        let connects = |host: &mut Host| {
            engine.open();
            host.until("the engine is started", |_| !deck.told.lock().unwrap().is_empty());
            deck.says(CONNECTED);
            host.until("the bar is the engine's", |host| !host.state.connect.remote);
        };
        if engine_first {
            connects(&mut host);
            assert_eq!(bar(&host).0, None);
            history.open();
        } else {
            history.open();
            host.until("the library", |host| host.state.library.home.ready().is_some());
            connects(&mut host);
        }
        host.until("the last song", |host| host.state.player.track.is_some());
        assert_eq!(bar(&host), (Some("Aerodynamic"), Playback::Paused, 0.0));
        assert_eq!(host.state.player.context, Some(mine()));
        deck.told();
        host.send(Intent::Transport(Command::TogglePlayPause));
        assert_eq!(deck.told(), ["transfer"]);
        // What the engine says is on is what the bar shows from then on.
        deck.plays("Voyager");
        host.until("it plays", |host| host.state.player.transport.playback == Playback::Playing);
        assert_eq!((bar(&host).0, host.state.player.context.clone()), (Some("Voyager"), None));
    }
}
