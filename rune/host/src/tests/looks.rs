//! Looks that pick themselves, from end to end: a song starts on an engine that plays
//! nothing, the stand-in for Spotify knows its artist, and the window's look follows.

use super::here::{CONNECTED, Deck, chosen, finds, open_gate};
use super::*;
use crate::account::{self, Live};
use crate::computer::Bare;
use rune::{App, AppSpec, Env, Runtime, col};
use std::path::PathBuf;
use tint_player::CoreEvent;
use tint_ui::app::{self, Backend, Tint};
use tint_ui::backdrop::Backdrop;
use tint_ui::settings::{Playing, Preset, Tuning};

struct Nobody;

impl Backend for Nobody {
    fn send(&mut self, _: &mut State, _: Intent) {}
}

/// A window without its views, over `app`.
fn frames(app: Tint) -> Runtime<Tint> {
    let spec = AppSpec { poll: Some(app::poll), ..AppSpec::new("test", app::SIZE, || Tint::new(Nobody), |_, _| col()) };
    let mut runtime = App::new(spec).headless_runtime(app::SIZE, Env { system_dark: true, scale: 1.0 });
    runtime.state = app;
    runtime
}

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let folder = std::env::temp_dir().join(format!("tint-rune-looks-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        Folder(folder)
    }

    fn vault(&self) -> Vault {
        Vault::at(self.0.clone())
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct Window {
    spotify: Spotify,
    deck: Arc<Deck>,
    runtime: Runtime<Tint>,
    /// Once for every answer.
    woken: Receiver<()>,
}

impl Window {
    /// An account whose songs play here, the automatic look switched on, and a Spotify that
    /// answers for an artist by name as `genres` does.
    fn open(vault: Vault, genres: impl Fn(&str) -> Option<Reply> + Send + Sync + 'static) -> Window {
        let deck = Arc::new(Deck::default());
        let api = move |request: &Request| genres(request.path.strip_prefix("/v1/artists/")?.trim_start_matches('0'));
        let mut host = Host::open(api, chosen(), finds(&deck, Some("a-key"), Vault::default(), open_gate()), Vault::default());
        host.until("the engine is started", |_| !deck.told().is_empty());
        deck.says(CONNECTED);
        host.until("the bar is the engine's", |host| host.session.plays_here());
        let Host { spotify, session, state, .. } = host;
        let (wake, woken) = waker();
        let mut app = Tint::new(Live::over(session, vault.clone(), wake));
        *app = state;
        app.settings.background.automatic = true;
        crate::looks::restore(&vault, &mut app);
        Window { spotify, deck, runtime: frames(app), woken }
    }

    fn song(&mut self, name: &str, by: &str) {
        let song = catalog::track(&serde_json::from_str::<tint_web::Track>(&track(name, by, "Discovery")).unwrap());
        self.deck.says(CoreEvent::Track(tint_ui::spotify::info(&song)));
        self.deck.says(CoreEvent::Playing { position_ms: 0.0 });
        self.runtime.frame(0.016);
        assert_eq!(self.runtime.state.player.track.as_ref().map(|track| track.name.as_str()), Some(name));
    }

    fn until(&mut self, what: &str, done: impl Fn(&Window) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !done(self) {
            assert!(Instant::now() < deadline, "never happened: {what}. Asked {:?}, {:?}", self.asked(), self.look());
            std::thread::sleep(Duration::from_millis(5));
            self.runtime.frame(0.016);
        }
    }

    /// It is listened to: nobody could say by its artist.
    fn listens(&mut self, name: &str) {
        self.until(name, |window| window.runtime.state.looks.listens());
    }

    fn look(&self) -> Preset {
        self.runtime.state.settings.background.preset
    }

    /// The artists Spotify was asked about, in order.
    fn asked(&self) -> Vec<String> {
        let requests = self.spotify.requests.lock().unwrap();
        requests.iter().filter_map(|request| Some(request.path.strip_prefix("/v1/artists/")?.trim_start_matches('0').to_owned())).collect()
    }
}

fn plays(genres: &[&str]) -> Option<Reply> {
    Reply::json(format!(r#"{{"genres":{genres:?},"id":"{}","name":"made up","type":"artist","uri":"spotify:artist:1"}}"#, id("made")))
}

#[test]
fn a_song_gets_the_look_its_artists_genre_asks_for_and_an_artist_is_asked_about_once() {
    let folder = Folder::new("genre");
    let known = |name: &str| match name {
        "House" => plays(&["french house", "electro"]),
        "Band" => plays(&["alternative rock", "rock"]),
        // What a developer app in Development Mode gets.
        _ => plays(&[]),
    };
    let mut window = Window::open(folder.vault(), known);
    window.song("One", "House");
    window.until("the look for house", |window| window.look() == Preset::Club);
    window.song("Two", "Band");
    window.until("the look for a band", |window| window.look() == Preset::Rock);
    window.song("Three", "House");
    window.until("the look for house again", |window| window.look() == Preset::Club);
    window.song("Four", "Nobody");
    window.listens("Four");
    window.song("Five", "Band");
    window.until("the band again", |window| window.look() == Preset::Rock);
    window.song("Six", "Nobody");
    window.listens("Six");
    assert_eq!(window.asked(), ["House", "Band", "Nobody"]);

    // The next run knows them all.
    drop(window);
    let mut window = Window::open(folder.vault(), known);
    window.song("Seven", "Band");
    window.until("a band known from before", |window| window.look() == Preset::Rock);
    window.song("Eight", "Nobody");
    window.listens("Eight");
    assert_eq!(window.asked(), Vec::<String>::new());
}

#[test]
fn skipping_through_songs_asks_about_the_one_it_ends_on() {
    let mut window = Window::open(Vault::default(), |_| plays(&["techno"]));
    for name in ["One", "Two", "Three", "Four"] {
        window.song(name, &format!("By{name}"));
    }
    window.until("the look for the last", |window| window.look() == Preset::Club);
    assert_eq!(window.asked(), ["ByFour"]);
}

#[test]
fn an_answer_for_a_song_that_has_ended_is_dropped() {
    let gate = Gate::default();
    let held = gate.clone();
    let mut window = Window::open(Vault::default(), move |name| {
        if name == "Slow" {
            held.wait();
            return plays(&["ambient"]);
        }
        plays(&["deep house"])
    });
    window.song("One", "House");
    window.until("the look for house", |window| window.look() == Preset::Club);
    window.song("Two", "Slow");
    window.until("the question", |window| window.asked() == ["House", "Slow"]);
    window.song("Three", "House");
    while window.woken.try_recv().is_ok() {}
    gate.open();
    for song in ["Two", "Three"] {
        window.woken.recv_timeout(Duration::from_secs(10)).expect("an answer");
        window.runtime.frame(0.016);
        assert_eq!(window.look(), Preset::Club, "after the answer for {song}");
    }
    // It was worth asking all the same.
    window.song("Four", "Slow");
    window.until("the look for ambient", |window| window.look() == Preset::Chill);
    assert_eq!(window.asked(), ["House", "Slow"]);
}

/// Two songs by artists nobody has asked about, of whom Spotify only answers with `status`.
fn refused(status: u16) -> Vec<String> {
    let mut window = Window::open(Vault::default(), move |_| Reply::status(status));
    window.song("One", "Somebody");
    window.listens("One");
    window.song("Two", "Else");
    window.listens("Two");
    window.asked()
}

#[test]
fn a_refusal_ends_the_questions_for_a_while() {
    assert_eq!(refused(403), ["Somebody"]);
}

#[test]
fn a_rate_limit_ends_them_too() {
    // The account's client waits a short one out twice by itself before it gives up.
    assert_eq!(refused(429), ["Somebody"; 3]);
}

#[test]
fn a_song_that_needs_no_answer_is_not_asked_about() {
    let mut window = Window::open(Vault::default(), |_| plays(&["techno"]));
    window.runtime.state.settings.background.automatic = false;
    window.song("One", "House");
    window.runtime.state.settings.background.automatic = true;
    window.runtime.state.set_visible(false, 0.0);
    window.song("Two", "Other");
    let deadline = Instant::now() + Duration::from_millis(1_200);
    window.until("a while with nobody looking", |_| Instant::now() > deadline);
    assert_eq!((window.asked(), window.look()), (Vec::new(), Preset::Balanced));

    // With nobody signed in there is nobody to ask, and the song is listened to at once.
    let mut alone = frames(account::window(Vault::default(), Arc::new(Bare)));
    alone.state.settings.background.automatic = true;
    alone.state.player.track = Some(super::here::song("Voyager"));
    alone.frame(0.016);
    assert!(alone.state.looks.listens());
}

#[test]
fn a_look_chosen_for_a_song_is_kept_for_it_between_runs() {
    let folder = Folder::new("chosen");
    let mut window = Window::open(folder.vault(), |_| plays(&["techno"]));
    window.song("One", "House");
    window.until("the look for techno", |window| window.look() == Preset::Club);
    let mine = Playing { kind: Backdrop::Highway, tuning: Tuning { glow: 1.6, ..Tuning::default() } };
    window.runtime.state.look_by_hand(|background| background.tune(|look| *look = mine));
    assert!(!window.runtime.state.settings.background.automatic);
    window.runtime.frame(0.016);
    let choices = folder.0.join("looks.json");
    assert!(!choices.exists(), "written in the middle of a drag");
    window.runtime.frame(1.0);
    window.until("the choice is written", |_| choices.exists());
    drop(window);

    let mut window = Window::open(folder.vault(), |_| plays(&["techno"]));
    window.song("Two", "House");
    window.until("the look for techno", |window| window.look() == Preset::Club);
    window.song("One", "House");
    assert_eq!((window.look(), window.runtime.state.settings.background.now), (Preset::Custom, mine));
    assert!(window.runtime.state.settings.background.automatic, "it is that song's alone");
    window.song("Two", "House");
    window.until("the look for techno again", |window| window.look() == Preset::Club);
    assert_eq!(window.asked(), Vec::<String>::new());

    // Quitting right after a choice keeps it too, and a file from who knows where harms nothing.
    window.runtime.state.look_by_hand(|background| background.choose(Preset::Chill));
    let mut state = std::mem::take(&mut *window.runtime.state);
    window.runtime.state.backend::<Live>().unwrap().quit(&mut state);
    let kept = || serde_json::to_value(account::window(folder.vault(), Arc::new(Bare)).looks.kept()).unwrap().as_array().unwrap().len();
    assert_eq!(kept(), 2);
    std::fs::write(&choices, "not a list of looks").unwrap();
    assert_eq!(kept(), 0);
}
