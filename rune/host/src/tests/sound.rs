//! The sound going from Spotify to YouTube Music and back: the window's backend over
//! an engine that plays nothing, a stand-in for Spotify, and a page that writes down
//! what it is told.

use super::here::{CONNECTED, Deck, chosen, finds, open_gate, shown, song};
use super::*;
use crate::account::Live;
use crate::computer::{Bare, Computer};
use crate::engine;
use crate::lyrics::Words;
use crate::media::Key;
use crate::media::tests::Paper;
use crate::sound;
use crate::youtube::{Event, Line, Page, Place, YouTube};
use serde_json::json;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use tint_audio::Feed;
use tint_player::CoreEvent;
use tint_ui::app::Backend;
use tint_ui::backdrop::Backdrop;
use tint_ui::model::Stage;
use tint_ui::navigation::Surface;
use tint_ui::relief::Relief;
use tint_ui::settings::Playhead;
use tint_ui::stats::Period;
use tint_ui::youtube::Action;

#[derive(Default)]
struct Site {
    told: RefCell<Vec<String>>,
    line: RefCell<Option<Arc<Line>>>,
    /// The browser behind the page. The Mac's web view doesn't name one.
    process: Cell<Option<u32>>,
}

struct Sheet(Rc<Site>);

impl Sheet {
    fn note(&self, what: String) {
        self.0.told.borrow_mut().push(what);
    }
}

impl Page for Sheet {
    fn control(&self, action: &'static str, value: f64, turn: u64) {
        self.note(format!("{action} {value:.2} {turn}"));
    }
    fn pause(&self) {
        self.note("pause".into());
    }
    fn go(&self, _: &str) {}
    fn stop(&self) {}
    fn reload(&self) {}
    fn back(&self) {}
    fn process(&self) -> Option<u32> {
        self.0.process.get()
    }
    fn clear(self: Box<Self>) -> Option<Box<dyn Page>> {
        None
    }
}

impl Drop for Sheet {
    fn drop(&mut self) {
        self.note("gone".into());
    }
}

/// A computer that writes down whose sound is listened to, and when that ends.
#[derive(Clone, Default)]
struct Ear {
    log: Arc<Mutex<Vec<String>>>,
    /// Who plays for the web view, as far as the system says, and how often that was asked.
    web: Arc<Mutex<(Option<u32>, usize)>>,
    /// The same of Spotify's own app.
    app: Arc<Mutex<(Option<u32>, usize)>>,
    /// Where the last tap's sound goes.
    feed: Arc<Mutex<Arc<Feed>>>,
}

struct Listening(Ear);

impl Ear {
    fn log(&self) -> Vec<String> {
        self.log.lock().unwrap().clone()
    }
    fn plays_for_the_web(&self, process: u32) {
        self.web.lock().unwrap().0 = Some(process);
    }
    fn looks(&self) -> usize {
        self.web.lock().unwrap().1
    }
    /// How often the analysis was started afresh.
    fn fresh(&self) -> u64 {
        self.feed.lock().unwrap().read_latest(&mut [], &mut []).1
    }
}

impl Computer for Ear {
    fn desk(&self) -> Option<Box<dyn sound::Desk>> {
        Some(Box::new(self.clone()))
    }
}

impl sound::Desk for Ear {
    fn tap(&self, process: u32, feed: &Arc<Feed>, _: Option<&Arc<sound::Ring>>) -> Result<Box<dyn sound::Tap>, sound::Refused> {
        *self.feed.lock().unwrap() = feed.clone();
        self.log.lock().unwrap().push(format!("listen {process}"));
        Ok(Box::new(Listening(self.clone())))
    }
    fn web_player(&self) -> Option<u32> {
        let mut web = self.web.lock().unwrap();
        web.1 += 1;
        web.0
    }
    fn spotify(&self) -> Option<u32> {
        let mut app = self.app.lock().unwrap();
        app.1 += 1;
        app.0
    }
}

impl sound::Tap for Listening {
    fn rate(&self) -> f64 {
        44_100.0
    }
    fn heard(&self) -> u64 {
        0
    }
}

impl Drop for Listening {
    fn drop(&mut self) {
        self.0.log.lock().unwrap().push("end".into());
    }
}

struct Window {
    spotify: Spotify,
    live: Live,
    state: State,
    woken: Receiver<()>,
    site: Rc<Site>,
    pictures: Pictures,
    vault: Vault,
    folder: PathBuf,
}

impl Drop for Window {
    fn drop(&mut self) {
        // A save still on its way would bring the folder back.
        self.vault.flush();
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

impl Window {
    fn over(name: &str, host: Host) -> Window {
        Window::on(Arc::new(Bare), name, host)
    }

    /// `host`'s session, and the site beside it with its page loaded and silent.
    fn on(computer: Arc<dyn Computer>, name: &str, host: Host) -> Window {
        let folder = std::env::temp_dir().join(format!("tint-rune-sound-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let Host { spotify, session, state, woken } = host;
        let (site, pictures) = (Rc::new(Site::default()), Pictures::default());
        let page = site.clone();
        let make = move |place: Place| {
            *page.line.borrow_mut() = Some(place.line);
            Some(Box::new(Sheet(page.clone())) as Box<dyn Page>)
        };
        let (port, covers) = (spotify.port, pictures.clone());
        let company = move |wake: &Waker| (Covers::new(|| covers.clone(), wake.clone()), Words::new(Source::local(port), wake.clone()));
        let vault = Vault::at(folder.clone());
        let youtube = YouTube::with(vault.clone(), Box::new(make), Box::new(|_| {}));
        let live = Live::on(computer, session, Vault::default(), waker().0).beside(youtube, Box::new(company));
        let mut window = Window { spotify, live, state, woken, site, pictures, vault, folder };
        window.live.start(&mut window.state, Arc::new(|| {}));
        window.send(Intent::YouTube(Action::Open));
        window.says(Event::Arrived("music.youtube.com".into()));
        window.poll();
        window
    }

    fn send(&mut self, intent: Intent) {
        self.live.send(&mut self.state, intent);
    }

    fn poll(&mut self) {
        self.live.poll(&mut self.state);
    }

    fn at(&mut self, now: f64) {
        self.state.now = now;
        self.poll();
    }

    fn until(&mut self, what: &str, done: impl Fn(&Window) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            self.poll();
            if done(self) {
                return;
            }
            assert!(Instant::now() < deadline, "never happened: {what}");
            let _ = self.woken.recv_timeout(Duration::from_millis(20));
        }
    }

    fn says(&self, event: Event) {
        self.site.line.borrow().as_ref().expect("a web view").say(event);
    }

    /// The page says its song plays, but for what `change` says.
    fn reports(&self, change: Value) {
        let mut report = json!({
            "document": "a1", "turn": 1, "state": "playing", "id": "01234abc-_Z", "title": "Song", "artist": "Singer", "album": "Album",
            "art": "https://lh3.googleusercontent.com/a", "seconds": 10.0, "length": 240.0, "seeked": false, "repeat": "NONE", "like": "INDIFFERENT", "volume": 1.0,
        });
        for (key, value) in change.as_object().unwrap() {
            report[key] = value.clone();
        }
        self.says(Event::Said(report.to_string()));
    }

    /// Somebody presses something in the page, which may sound from then on.
    fn pressed(&self, document: &str) {
        self.says(Event::Said(json!({ "document": document, "ready": true }).to_string()));
    }

    /// The site's song starts, as somebody asks for it there.
    fn site_plays(&mut self) {
        self.pressed("a1");
        self.reports(json!({}));
        self.poll();
    }

    fn told(&self) -> Vec<String> {
        std::mem::take(&mut *self.site.told.borrow_mut())
    }

    /// All of the song that is on was heard here some other time.
    fn knows_the_song(&self) {
        let song = self.state.player.track.as_ref().expect("a song");
        self.state.relief.add(&song.uri, |relief| {
            *relief = Relief::of(|_| Some([-20.0; 3]));
            true
        });
    }

    fn bar(&self) -> (Service, Option<&str>, Playback) {
        let player = &self.state.player;
        (player.service, player.track.as_ref().map(|track| track.name.as_str()), player.transport.playback)
    }

    fn asked(&self, method: &str, path: &str) -> Vec<String> {
        self.spotify.requests.lock().unwrap().iter().filter(|request| request.is(method, path)).map(Request::line).collect()
    }
}

const SITES: (Service, Option<&str>, Playback) = (Service::YouTubeMusic, Some("Song"), Playback::Playing);
/// What a page is told that has to be quiet from here on.
const QUIET: [&str; 2] = ["yield 0.00 0", "pause"];

/// A window whose engine plays Voyager.
fn plays_here(name: &str, api: impl Fn(&Request) -> Option<Reply> + Send + Sync + 'static) -> (Arc<Deck>, Window) {
    plays_on(Arc::new(Bare), name, api)
}

fn plays_on(
    computer: Arc<dyn Computer>,
    name: &str,
    api: impl Fn(&Request) -> Option<Reply> + Send + Sync + 'static,
) -> (Arc<Deck>, Window) {
    let deck = Arc::new(Deck::default());
    let mut host = Host::open(api, chosen(), finds(&deck, Some("a-key"), Vault::default(), open_gate()), Vault::default());
    host.until("the engine is started", |_| !deck.told.lock().unwrap().is_empty());
    deck.says(CONNECTED);
    deck.plays("Voyager");
    host.until("it plays here", |host| shown(host) == Some("Voyager"));
    deck.told();
    (deck, Window::on(computer, name, host))
}

fn load(name: &str) -> String {
    format!("load - 1 {} None", song_uri(name))
}

#[test]
fn the_service_last_started_has_the_sound_and_the_other_stops() {
    let (deck, mut window) = plays_here("last", |_| None);
    window.until("where the account was", |window| window.asked("GET", "/v1/me/player").len() == 1);
    assert_eq!(window.bar(), (Service::Spotify, Some("Voyager"), Playback::Playing));
    let soloist = Some(sound::Source::Process(77));
    assert_eq!(window.live.source(), soloist);
    window.site_plays();
    assert_eq!((window.bar(), deck.told()), (SITES, vec!["pause".to_owned()]));
    assert_eq!(window.live.source(), Some(sound::Source::WebView), "a tap on Soloist would hear nothing while a song plays");

    // What the engine says of its own song is nothing for the bar.
    let generation = window.state.player.generation;
    deck.says(CoreEvent::Paused { position_ms: 5_000.0 });
    deck.says(CoreEvent::Shuffle { shuffle: true });
    window.poll();
    assert_eq!((window.bar(), window.state.player.generation, window.state.player.transport.shuffle), (SITES, generation, None));
    window.told();
    window.send(Intent::Transport(Command::TogglePlayPause));
    window.send(Intent::Transport(Command::Next));
    assert_eq!((window.told(), deck.told()), (vec!["pause".to_owned(), "next 0.00 1".to_owned()], vec![]));

    // A song picked on one of Spotify's pages.
    window.send(Intent::Play(Play::Track(song("Aerodynamic"))));
    assert_eq!((window.told(), deck.told()), (QUIET.map(str::to_owned).to_vec(), vec!["volume 32768".to_owned(), load("Aerodynamic")]));
    assert_eq!((window.bar(), window.live.source()), ((Service::Spotify, Some("Aerodynamic"), Playback::Loading), soloist));
    deck.plays("Aerodynamic");
    window.poll();
    // The site's next video, which starts by itself, has no part in it.
    window.reports(json!({ "turn": 2 }));
    window.poll();
    assert_eq!((window.bar(), deck.told()), ((Service::Spotify, Some("Aerodynamic"), Playback::Playing), vec![]));
    // A press on the site's own page does.
    window.pressed("a1");
    window.reports(json!({ "turn": 2 }));
    window.poll();
    assert_eq!((window.bar(), deck.told()), (SITES, vec!["pause".to_owned()]));
    // Spotify was asked where the account was as the engine took over, and never again; nor was it
    // asked about the site's song.
    assert_eq!(window.asked("GET", "/v1/me/player").len(), 1);
    assert!(!window.spotify.requests.lock().unwrap().iter().any(|request| request.line().contains("ytmusic")));
}

/// A song pressed on the site is fetched for a second or two before it says that it plays. Somebody who started something
/// in Spotify in that time had it stopped by the one they had left.
#[test]
fn a_song_still_on_its_way_on_the_site_gives_way_to_what_is_started_in_spotify_after_it() {
    let own = |window: &mut Window, deck: &Deck| {
        deck.says(CoreEvent::Paused { position_ms: 5_000.0 });
        window.until("it is paused", |window| window.bar().2 == Playback::Paused);
        Intent::Transport(Command::TogglePlayPause)
    };
    let picked = |_: &mut Window, _: &Deck| Intent::Play(Play::Track(song("Aerodynamic")));
    for (name, starts) in [("way-own", &own as &dyn Fn(&mut Window, &Deck) -> Intent), ("way-picked", &picked)] {
        let (deck, mut window) = plays_here(name, |_| None);
        window.told();
        let intent = starts(&mut window, &deck);
        window.send(intent);
        assert_eq!(window.told(), QUIET, "{name}");
        // It is there after all, or was about to say so.
        window.reports(json!({}));
        window.poll();
        assert_eq!(window.bar().0, Service::Spotify, "{name}");
        // Nothing that only steers what plays makes the site any quieter, nor does a second start.
        window.send(Intent::Transport(Command::Next));
        window.send(Intent::Play(Play::Track(song("Voyager"))));
        assert_eq!(window.told(), [""; 0], "{name}");
    }
}

/// As on the Mac: what moves with the music goes by whoever has the sound.
#[test]
fn the_service_that_has_the_sound_is_the_one_listened_to() {
    let ear = Ear::default();
    let (_deck, mut window) = plays_on(Arc::new(ear.clone()), "heard", |_| None);
    window.state.settings.background.now.kind = Backdrop::Fluid;
    let mut told: Vec<&str> = Vec::new();
    let mut hears = |window: &mut Window, more: &[&'static str]| {
        told.extend(more);
        window.until(&format!("{told:?}"), |_| ear.log() == told);
    };
    hears(&mut window, &["listen 77"]);
    // The page says it plays before the system knows of any sound of its.
    window.site_plays();
    hears(&mut window, &["end"]);
    ear.plays_for_the_web(40);
    hears(&mut window, &["listen 40"]);
    // The next look is a second on, when all that comes with a new tap is over.
    let looks = ear.looks();
    window.until("another look", |_| ear.looks() > looks);
    let fresh = ear.fresh();
    window.send(Intent::Seek { generation: window.state.player.generation, position_ms: 120_000.0 });
    window.until("the analysis starts afresh", |_| ear.fresh() == fresh + 1);
    window.send(Intent::Transport(Command::TogglePlayPause));
    hears(&mut window, &["end"]);
    window.site_plays();
    // The pause shown ahead of the page stands for a second against what the page says.
    window.at(window.state.now + 2.0);
    window.site_plays();
    hears(&mut window, &["listen 40"]);
    // Windows' web view names the browser behind it.
    window.site.process.set(Some(9));
    hears(&mut window, &["end", "listen 9"]);
    window.send(Intent::Play(Play::Track(song("Aerodynamic"))));
    hears(&mut window, &["end", "listen 77"]);
    // Nobody sees anything move.
    window.state.visible = false;
    hears(&mut window, &["end"]);
}

/// Two of the playhead's designs show what was heard of a song, so one with a part that never was is listened to
/// with nobody looking. That ends once all that comes is known. An advertisement in the site's song is none of it.
#[test]
fn a_song_nobody_heard_yet_is_listened_to_with_nobody_looking() {
    let ear = Ear::default();
    let (deck, mut window) = plays_on(Arc::new(ear.clone()), "unseen", |_| None);
    let mut told: Vec<&str> = Vec::new();
    let mut hears = |window: &mut Window, more: &[&'static str]| {
        told.extend(more);
        window.until(&format!("{told:?}"), |_| ear.log() == told);
    };
    // Seen, it is listened to whatever the playhead is.
    hears(&mut window, &["listen 77"]);
    window.state.visible = false;
    hears(&mut window, &["end"]);
    for _ in 0..10 {
        window.poll();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(ear.log().len(), 2, "none of the others needs it");
    window.state.settings.playhead = Playhead::Ridge;
    hears(&mut window, &["listen 77"]);
    deck.says(CoreEvent::Paused { position_ms: 5_000.0 });
    hears(&mut window, &["end"]);
    window.knows_the_song();
    deck.says(CoreEvent::Playing { position_ms: 5_000.0 });
    window.until("it goes on", |window| window.bar().2 == Playback::Playing);
    ear.plays_for_the_web(40);
    window.reports(json!({ "advert": true }));
    window.until("the site's song", |window| window.bar() == SITES);
    assert!(window.state.relief.lacks("ytmusic:track:01234abc-_Z", 10_000.0, 240_000.0), "it was never heard");
    // Both the song that is known and the advertisement have been passed over by the time this one is heard.
    window.site_plays();
    hears(&mut window, &["listen 40"]);
    window.knows_the_song();
    hears(&mut window, &["end"]);
}

/// Somebody who has just got Tint has heard nothing with it. A song that starts from its beginning, with Tint's window out
/// of sight the whole time, is on Ridge from its beginning to where it is.
#[test]
fn a_first_listening_from_the_beginning_is_on_ridge_with_nobody_looking() {
    let ear = Ear::default();
    let (_deck, mut window) = plays_on(Arc::new(ear.clone()), "first", |_| None);
    (window.state.visible, window.state.settings.playhead) = (false, Playhead::Ridge);
    ear.plays_for_the_web(40);
    // A step of it is a tenth of a second.
    const LONG: f64 = 64_000.0;
    window.reports(json!({ "seconds": 0.0, "length": LONG / 1_000.0 }));
    window.until("the site's song", |window| window.bar() == SITES);
    // The tap hands over a note, as much of it as has sounded by then.
    let (began, frames) = (Instant::now(), Cell::new(0));
    let sounds = || {
        let now = (began.elapsed().as_secs_f64() * 44_100.0) as usize;
        let note: Vec<f32> = (frames.replace(now)..now).flat_map(|frame| [0.3 * (frame as f32 * 0.047).sin(); 2]).collect();
        ear.feed.lock().unwrap().capture_interleaved(&note);
    };
    // How many steps of it there are without a hole from its beginning on, and how many in all.
    let drawn = |window: &Window| {
        let mut drawn = (0, 0);
        window.state.relief.add("ytmusic:track:01234abc-_Z", |relief| {
            let shape = relief.shape(tint_song::relief::bridged(LONG));
            let there = || shape.iter().map(|step| step[3] > 0.0);
            drawn = (there().take_while(|there| *there).count(), there().filter(|there| *there).count());
            false
        });
        drawn
    };
    window.until("two seconds of it", |window| {
        sounds();
        drawn(window).0 >= 20
    });
    let (from_the_beginning, all) = drawn(&window);
    let gone = (window.state.player.position_ms(window.state.now) + began.elapsed().as_secs_f64() * 1_000.0) / 100.0;
    assert_eq!(from_the_beginning, all, "there is a hole in it, or more than was heard");
    assert!(all as f64 <= gone + 1.0, "{all} steps of it are known after {gone}");
}

/// On a computer without a player of Tint's own, Spotify's app is the other device that plays.
#[test]
fn spotifys_own_app_is_listened_to_until_a_player_of_tints_takes_its_place() {
    let (ear, deck) = (Ear::default(), Arc::new(Deck::default()));
    let api = |request: &Request| if request.is("GET", "/v1/me/player") { playing(&track("Teardrop", "MassiveAttack", "Mezzanine"), true, 5_000) } else { None };
    let mut host = Host::open(api, State::default(), finds(&deck, Some("a-key"), Vault::default(), open_gate()), Vault::default());
    host.until("what plays elsewhere", |host| shown(host) == Some("Teardrop"));
    let mut window = Window::on(Arc::new(ear.clone()), "app", host);
    window.state.settings.background.now.kind = Backdrop::Fluid;
    let mut told: Vec<&str> = Vec::new();
    let mut hears = |window: &mut Window, more: &[&'static str]| {
        told.extend(more);
        window.until(&format!("{told:?}"), |_| ear.log() == told);
    };
    // It is on a phone so far.
    window.until("a few looks", |_| ear.app.lock().unwrap().1 > 2);
    hears(&mut window, &[]);
    ear.app.lock().unwrap().0 = Some(50);
    hears(&mut window, &["listen 50"]);
    assert_eq!((window.live.source(), window.bar()), (Some(sound::Source::Spotify), (Service::Spotify, Some("Teardrop"), Playback::Playing)));
    // The site takes over, and is over.
    window.site_plays();
    hears(&mut window, &["end"]);
    window.says(Event::Died);
    // The other device was told to pause for the site, and is looked at again some time after that.
    let deadline = Instant::now() + Duration::from_secs(10);
    while window.bar().1 != Some("Teardrop") && Instant::now() < deadline {
        window.at(window.state.now + 1.0);
        std::thread::sleep(Duration::from_millis(5));
    }
    hears(&mut window, &["listen 50"]);
    // Soloist starts, and the app's sound is nobody's concern from then on.
    window.state.settings.plays_here = true;
    window.send(Intent::PlayHere(true));
    window.until("the engine is started", |_| !deck.told.lock().unwrap().is_empty());
    deck.says(CONNECTED);
    deck.plays("Voyager");
    hears(&mut window, &["end", "listen 77"]);
    let looks = ear.app.lock().unwrap().1;
    window.until("another look at Soloist", |window| window.bar() == (Service::Spotify, Some("Voyager"), Playback::Playing));
    assert_eq!((window.live.source(), ear.app.lock().unwrap().1), (Some(sound::Source::Process(77)), looks));
}

#[test]
fn a_start_that_was_on_its_way_is_stopped_and_a_later_one_takes_the_sound_back() {
    let (deck, mut window) = plays_here("late", |_| None);
    window.send(Intent::Play(Play::Track(song("Aerodynamic"))));
    assert_eq!((window.bar().2, deck.told()), (Playback::Loading, vec![load("Aerodynamic")]));
    window.at(100.0);
    window.site_plays();
    assert_eq!(deck.told(), ["pause"]);
    deck.plays("Aerodynamic");
    window.at(102.0);
    window.until("it is stopped", |_| !deck.told.lock().unwrap().is_empty());
    assert_eq!((window.bar(), deck.told()), (SITES, vec!["pause".to_owned()]));
    window.at(110.0);
    assert!(deck.told().is_empty());
    window.told();
    // From a phone.
    deck.plays("Voyager");
    window.at(110.5);
    let due = window.live.wake_at().expect("another look, once it is known whose sound it is");
    assert!((110.5..=110.6).contains(&due), "at {due}");
    window.until("the later one", |window| window.bar() == (Service::Spotify, Some("Voyager"), Playback::Playing));
    assert_eq!(window.told(), QUIET);
}

/// The page a list was started from stayed lit while the site played, and its button paused the site's song.
#[test]
fn a_list_started_in_spotify_is_dark_while_the_site_plays() {
    let (deck, mut window) = plays_here("lit", |_| None);
    let list = format!("spotify:playlist:{}", id("Mine"));
    window.at(100.0);
    window.send(Intent::Play(Play::Context { uri: list.clone(), shuffled: false }));
    deck.plays("Teardrop");
    window.until("the list plays", |window| window.state.player.plays_from(&list) == Some(true));
    window.site_plays();
    assert_eq!((window.bar(), window.state.player.plays_from(&list)), (SITES, None));
    // The sound is Spotify's again, and so is the list.
    window.send(Intent::Play(Play::Context { uri: list.clone(), shuffled: false }));
    window.until("the list plays again", |window| window.state.player.service == Service::Spotify && window.state.player.plays_from(&list).is_some());
}

/// Soloist tells of the player of whichever device is active, and says last that it is another one.
#[test]
fn a_song_that_starts_on_a_phone_and_stays_there_leaves_the_site_alone() {
    let (deck, mut window) = plays_here("elsewhere", |_| None);
    window.at(100.0);
    window.site_plays();
    window.told();
    deck.told();
    for (now, name) in [(101.0, "Teardrop"), (110.0, "Angel")] {
        window.state.now = now;
        deck.plays(name);
        // The window may look between two words of it.
        window.poll();
        for event in [CoreEvent::Volume { volume: 65_535 }, CoreEvent::Shuffle { shuffle: false }, CoreEvent::DeviceInactive] {
            deck.says(event);
            window.poll();
        }
        std::thread::sleep(Duration::from_millis(150));
        window.poll();
        assert_eq!((window.told(), deck.told(), window.bar()), (vec![], vec![], SITES), "{name}");
    }
    // It comes over to this computer.
    for event in [CoreEvent::Playing { position_ms: 0.0 }, CoreEvent::Volume { volume: 32_768 }, CoreEvent::Shuffle { shuffle: false }] {
        deck.says(event);
    }
    window.until("the sound is Spotify's", |window| window.bar() == (Service::Spotify, Some("Angel"), Playback::Playing));
    assert_eq!(window.told(), QUIET);
}

/// Soloist says so in a word, and needn't tell of the whole player again. Both were heard until then.
#[test]
fn a_song_that_a_phone_hands_over_takes_the_sound_from_the_site() {
    let (deck, mut window) = plays_here("handed", |_| None);
    window.at(100.0);
    window.site_plays();
    window.told();
    deck.plays("Teardrop");
    for event in [CoreEvent::Volume { volume: 65_535 }, CoreEvent::Shuffle { shuffle: false }, CoreEvent::DeviceInactive] {
        deck.says(event);
    }
    window.at(110.0);
    std::thread::sleep(Duration::from_millis(150));
    window.poll();
    assert_eq!((window.told(), window.bar()), (vec![], SITES), "it plays on the phone");
    deck.says(CoreEvent::DeviceActive);
    window.until("the sound is Spotify's", |window| window.bar() == (Service::Spotify, Some("Teardrop"), Playback::Playing));
    assert_eq!(window.told(), QUIET);
}

#[test]
fn an_engine_lost_while_it_played_comes_back_silent() {
    let (deck, mut window) = plays_here("lost", |_| None);
    window.at(100.0);
    deck.says(CoreEvent::Disconnected);
    window.at(100.1);
    assert!(matches!(window.state.player.notice, Some(Notice::Disconnected { .. })));
    window.at(100.2);
    window.site_plays();
    assert_eq!((window.bar(), &window.state.player.notice), (SITES, &None));
    deck.told();
    // It takes up the song it was at, long after the site's began.
    deck.says(CONNECTED);
    window.at(130.0);
    assert_eq!(deck.told(), [load("Voyager"), "pause".to_owned()]);
    deck.plays("Voyager");
    window.at(131.0);
    window.until("it is stopped", |_| !deck.told.lock().unwrap().is_empty());
    assert_eq!((window.bar(), deck.told()), (SITES, vec!["pause".to_owned()]));
    // The site's page ends, and the bar is Spotify's again as it stands.
    window.says(Event::Died);
    window.at(140.0);
    assert_eq!(window.bar(), (Service::Spotify, Some("Voyager"), Playback::Paused));
}

#[test]
fn there_is_one_volume_for_both() {
    let (deck, mut window) = plays_here("volume", |_| None);
    window.site_plays();
    window.told();
    deck.told();
    let before = window.state.settings.volume;
    // The phone is the one that plays, and as loud as it is: that is nobody else's volume.
    for event in [CoreEvent::Paused { position_ms: 0.0 }, CoreEvent::Volume { volume: 65_535 }, CoreEvent::DeviceInactive] {
        deck.says(event);
    }
    deck.says(CoreEvent::Volume { volume: 52_428 });
    window.poll();
    assert_eq!((window.state.settings.volume, window.told()), (before, vec![]));
    for event in [CoreEvent::Paused { position_ms: 0.0 }, CoreEvent::Volume { volume: 32_768 }, CoreEvent::Shuffle { shuffle: false }] {
        deck.says(event);
    }
    // Set from a phone, which steers the engine.
    deck.says(CoreEvent::Volume { volume: 16_384 });
    window.poll();
    assert!((window.state.settings.volume - 0.25).abs() < 1e-3 && window.state.player.volume == window.state.settings.volume);
    assert_eq!(window.told(), ["volume 0.00 1"], "0.25 is 45 dB down");
    window.send(Intent::Volume(0.8));
    assert_eq!((window.told(), deck.told()), (vec!["volume 0.25 1".to_owned()], vec![]));
    window.send(Intent::Play(Play::Track(song("Aerodynamic"))));
    assert_eq!(deck.told()[0], "volume 52428");
    assert_eq!(window.state.settings.volume, 0.8);
}

#[test]
fn an_engine_found_while_the_site_plays_leaves_the_bar_alone() {
    let (deck, gate) = (Arc::new(Deck::default()), Gate::default());
    let host = Host::open(|_| None, chosen(), finds(&deck, Some("a-key"), Vault::default(), gate.clone()), Vault::default());
    let mut window = Window::over("found", host);
    window.send(Intent::Play(Play::Track(song("Voyager"))));
    assert_eq!(window.bar(), (Service::Spotify, Some("Voyager"), Playback::Loading));
    window.site_plays();
    gate.open();
    window.until("the engine is started", |_| !deck.told.lock().unwrap().is_empty());
    deck.says(CONNECTED);
    window.until("it is ready", |window| window.state.engine.stage == Stage::Ready);
    assert_eq!((window.bar(), deck.told()), (SITES, vec!["start a-key 32768".to_owned()]));
    assert!(!window.state.connect.remote);
    window.says(Event::Died);
    window.poll();
    assert_eq!((window.bar().0, deck.told()), (Service::Spotify, vec!["volume 32768".to_owned()]), "the song asked for before isn't wanted any more");

    // And stopped under the site's song.
    window.pressed("b2");
    window.reports(json!({ "document": "b2" }));
    window.poll();
    window.send(Intent::PlayHere(false));
    assert_eq!((window.bar(), window.state.engine.stage.clone(), window.state.connect.remote), (SITES, Stage::Off, true));
}

#[test]
fn a_session_opened_while_the_site_plays_leaves_the_bar_alone() {
    let deck = Arc::new(Deck::default());
    let mut state = chosen();
    state.player.service = Service::YouTubeMusic;
    let generation = state.player.generation;
    let mut host = Host::open(|_| None, state, finds(&deck, Some("a-key"), Vault::default(), open_gate()), Vault::default());
    host.until("the engine is started", |_| !deck.told.lock().unwrap().is_empty());
    deck.says(CONNECTED);
    host.until("it is ready", |host| host.state.engine.stage == Stage::Ready);
    assert_eq!((shown(&host), host.state.player.generation), (None, generation));
    host.state.now += 10.0;
    deck.plays("Voyager");
    host.until("it is played from a phone", |host| host.session.called());
    assert_eq!(shown(&host), None, "the window has to stop the site first");
}

#[test]
fn a_song_on_another_device_is_paused_and_not_looked_at_until_the_sound_is_spotifys_again() {
    let mut host = Host::start(|request| match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/v1/me/player") => playing(&track("Teardrop", "MassiveAttack", "Mezzanine"), true, 5_000),
        // What was asked for the site's sake is nothing to complain of on its bar.
        ("PUT", "/v1/me/player/pause") => Reply::status(403),
        _ => None,
    });
    host.until("what plays elsewhere", |host| shown(host) == Some("Teardrop"));
    let mut window = Window::over("elsewhere", host);
    window.site_plays();
    window.until("the pause", |window| !window.asked("PUT", "/v1/me/player/pause").is_empty());
    assert_eq!(window.asked("PUT", "/v1/me/player/pause"), ["PUT /v1/me/player/pause?device_id=desk"]);
    let looks = window.asked("GET", "/v1/me/player").len();
    for minute in 1..=5 {
        window.at(f64::from(minute) * 60.0);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!((window.bar().0, window.bar().1, &window.state.player.notice), (Service::YouTubeMusic, Some("Song"), &None));
    // While it plays the window is woken once, for the song to count.
    window.reports(json!({ "state": "paused" }));
    window.poll();
    assert_eq!((window.live.wake_at(), window.asked("GET", "/v1/me/player").len()), (None, looks));

    window.send(Intent::YouTube(Action::SignOut));
    assert_eq!(window.bar(), (Service::Spotify, None, Playback::Unavailable));
    window.until("what plays elsewhere", |window| window.bar() == (Service::Spotify, Some("Teardrop"), Playback::Playing));
}

/// Media keys, and those pressed in the site's page, come past the window, which turns down what has to wait. Previous
/// put Tint's clock back to the start while the advertisement went on.
#[test]
fn in_an_advertisement_keys_from_outside_the_window_wait_as_well() {
    let paper = Paper::default();
    let mut window = Window::on(Arc::new(paper.clone()), "advert", Host::start(|_| None));
    window.reports(json!({ "advert": true }));
    window.poll();
    window.told();
    let position = |window: &Window| window.state.player.position_ms(window.state.now).round();
    assert_eq!(position(&window), 10_000.0);
    for key in [Key::Previous, Key::Next, Key::Seek(61_000.0)] {
        paper.press(key);
        window.poll();
        assert_eq!((window.told(), position(&window), window.bar()), (Vec::new(), 10_000.0, SITES), "{key:?}");
        assert!(window.state.saying().is_some(), "nobody was told why {key:?} does nothing");
    }
    for key in ["previous", "next"] {
        window.says(Event::Said(json!({ "document": "a1", "key": key }).to_string()));
        window.poll();
        assert_eq!((window.told(), position(&window)), (Vec::new(), 10_000.0), "{key} in the page");
    }
    // The sound is theirs all the same.
    paper.press(Key::Pause);
    window.poll();
    assert_eq!((window.told(), window.bar().2), (vec!["pause".to_owned()], Playback::Paused));
    // And after it everything is.
    window.reports(json!({ "advert": false }));
    window.poll();
    paper.press(Key::Previous);
    window.poll();
    assert_eq!((window.told(), position(&window)), (vec!["seek 0.00 1".to_owned()], 0.0));
}

/// As on the Mac. What Spotify plays on another device isn't Tint's to count.
#[test]
fn the_sites_songs_count_as_played_here_whoever_is_signed_in() {
    let mut host = Host::start(|request| if request.is("GET", "/v1/me/player") { playing(&track("Teardrop", "MassiveAttack", "Mezzanine"), true, 5_000) } else { None });
    host.until("what plays elsewhere", |host| shown(host) == Some("Teardrop") && host.state.player.transport.playback == Playback::Playing);
    let mut window = Window::over("counted", host);
    let later = |window: &mut Window| window.live.record(&window.state, tint_history::now() + 35.0);
    later(&mut window);
    window.site_plays();
    later(&mut window);
    window.send(Intent::DisconnectAccount);
    window.reports(json!({ "turn": 2, "id": "98765xyz-_A", "title": "Another" }));
    window.poll();
    later(&mut window);
    window.send(Intent::Show { service: Service::Spotify, route: Route::Stats });
    window.until("the count", |window| window.state.stats.own.is_some());
    let songs = window.state.stats.own.as_ref().unwrap().songs(Period::All);
    let mut counted: Vec<_> = songs.iter().map(|entry| (entry.track.uri.as_str(), entry.track.name.as_str())).collect();
    counted.sort();
    assert_eq!(counted, [("ytmusic:track:01234abc-_Z", "Song"), ("ytmusic:track:98765xyz-_A", "Another")]);
}

/// While one plays the page names the song that comes next, the one it is in the middle of, or the advertisement.
#[test]
fn an_advertisement_is_no_play_and_the_song_it_interrupts_stays_one() {
    let mut window = Window::over("advert-counted", Host::start(|_| None));
    let other = json!({ "advert": true, "turn": 2, "id": "", "title": "Buy this", "artist": "Shop" });
    // Each of these for thirty-five seconds.
    for report in [json!({ "advert": true }), json!({}), other, json!({ "turn": 3 })] {
        window.reports(report);
        window.poll();
        window.live.record(&window.state, tint_history::now() + 35.0);
    }
    window.send(Intent::Show { service: Service::Spotify, route: Route::Stats });
    window.until("the count", |window| window.state.stats.own.is_some());
    let own = window.state.stats.own.as_ref().unwrap();
    let plays: Vec<_> = own.numbers(Period::All).top_songs.iter().map(|song| (song.name.as_str(), song.plays, song.seconds)).collect();
    assert_eq!(plays, [("Song", 1, 35)], "what it plays after the second one is written when it ends");
}

/// As on the Mac. The panel shows what this computer plays, and the site always is.
#[test]
fn the_system_shows_the_sites_song_and_its_keys_press_the_page() {
    let paper = Paper::default();
    let mut host = Host::start(|request| if request.is("GET", "/v1/me/player") { playing(&track("Teardrop", "MassiveAttack", "Mezzanine"), true, 5_000) } else { None });
    host.until("what plays elsewhere", |host| shown(host) == Some("Teardrop"));
    let mut window = Window::on(Arc::new(paper.clone()), "panel", host);
    window.poll();
    assert_eq!(paper.told(), Vec::<String>::new());
    window.site_plays();
    // Its picture comes whenever it does, and may be the quicker of the two.
    let told: Vec<String> = paper.told().into_iter().filter(|line| !line.starts_with("the picture")).collect();
    assert_eq!(told[..2], ["Song by Singer on Album, https://lh3.googleusercontent.com/a", "plays at 10000"]);
    window.told();
    for key in [Key::Pause, Key::Play, Key::Next, Key::Seek(61_000.0)] {
        paper.press(key);
        window.poll();
    }
    assert_eq!(window.told(), ["pause", "play 0.00 1", "next 0.00 1", "seek 61.00 1"]);
    window.says(Event::Died);
    window.poll();
    assert_eq!(paper.told().last().map(String::as_str), Some("nothing"));
}

/// Its cover comes from the session's source while somebody is signed in, and from the one beside it
/// otherwise. The panel has it from the same one.
#[test]
fn the_panels_cover_of_the_sites_song_comes_of_the_windows_download() {
    let mut downloads = Vec::new();
    for signed_in in [true, false] {
        let (paper, sessions) = (Paper::default(), Pictures::default());
        let finder: engine::Finder = Arc::new(|_, _, _| Err(engine::Missing::Engine));
        let spotify = Spotify::start(Arc::new(|_: &Request| None));
        let host = Host::covered(sessions.clone(), spotify, SCOPE, State::default(), finder, Vault::default());
        let mut window = Window::on(Arc::new(paper.clone()), "panel-cover", host);
        if !signed_in {
            window.send(Intent::DisconnectAccount);
        }
        let art = "https://lh3.googleusercontent.com/slow";
        window.reports(json!({ "art": art }));
        window.poll();
        // Time for a second download to begin as well.
        std::thread::sleep(Duration::from_millis(200));
        window.pictures.hold.open();
        sessions.hold.open();
        let told = RefCell::new(Vec::new());
        window.until("the panel's cover and its colours", |window| {
            told.borrow_mut().append(&mut paper.told());
            let shown = told.borrow().iter().any(|line: &String| line.starts_with("the picture"));
            shown && window.state.art.palette(&ArtId::from(art)).is_some()
        });
        let asked = [sessions.asked(), window.pictures.asked()].concat();
        downloads.push(asked.iter().filter(|address| *address == art).count());
    }
    assert_eq!(downloads, [1, 1], "downloads with somebody signed in, and with nobody");
}

#[test]
fn a_song_that_is_paused_elsewhere_is_left_so_and_shown_again_as_soon_as_the_site_ends() {
    let mut host = Host::start(|request| if request.is("GET", "/v1/me/player") { playing(&track("Teardrop", "MassiveAttack", "Mezzanine"), false, 5_000) } else { None });
    host.until("what is paused elsewhere", |host| shown(host) == Some("Teardrop"));
    let mut window = Window::over("paused", host);
    window.site_plays();
    assert_eq!(window.bar(), SITES);
    window.says(Event::Died);
    window.poll();
    // The clock stands still here, and the last look asked for the next one ten seconds on.
    window.until("another look", |window| window.bar() == (Service::Spotify, Some("Teardrop"), Playback::Paused));
    assert!(window.asked("PUT", "/v1/me/player/pause").is_empty());
}

#[test]
fn a_look_on_its_way_is_not_shown_on_the_sites_bar() {
    let (gate, answered) = (Gate::default(), Arc::new(AtomicBool::new(false)));
    let (hold, done) = (gate.clone(), answered.clone());
    let mut host = Host::start(move |request| {
        if !request.is("GET", "/v1/me/player") {
            return None;
        }
        hold.wait();
        done.store(true, Ordering::SeqCst);
        playing(&track("Teardrop", "MassiveAttack", "Mezzanine"), true, 5_000)
    });
    host.until("a look", |host| !host.to("GET", "/v1/me/player").is_empty());
    let mut window = Window::over("look", host);
    window.site_plays();
    gate.open();
    window.until("its answer", |_| answered.load(Ordering::SeqCst));
    // It leaves no trace, so there is nothing to wait for but the time it takes to come in.
    let deadline = Instant::now() + Duration::from_millis(100);
    while Instant::now() < deadline {
        window.poll();
        assert_eq!(window.bar(), SITES);
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn leaving_spotify_leaves_the_sites_song_on_with_a_cover_and_words() {
    let (deck, mut window) = plays_here("leaving", |request| match request.path.as_str() {
        "/api/get" if request.param("track_name") == Some("Song") => Reply::json(r#"{"instrumental":true}"#),
        _ => None,
    });
    window.state.nav.show_service(Service::YouTubeMusic);
    window.state.nav.show(Surface::NowPlaying);
    window.site_plays();
    window.send(Intent::DisconnectAccount);
    assert_eq!(window.state.library.account, Some(Account::SignedOut(None)));
    assert_eq!((window.bar(), window.state.nav.service(), window.state.nav.surface()), (SITES, Service::YouTubeMusic, Surface::NowPlaying));
    engine::see_out();
    assert!(deck.ended.load(Ordering::SeqCst));
    let art = window.state.player.track.as_ref().and_then(|track| track.art.clone()).expect("a cover");
    window.until("a cover and words", |window| window.state.art.get(&art, 40.0).is_some() && window.state.player.lyrics == Lyrics::Instrumental);
    assert!(window.pictures.asked().iter().all(|url| url.starts_with("https://lh3.googleusercontent.com/a")));
    // With nobody signed in, what the site paused on is all there is to go on with.
    window.send(Intent::Play(Play::Track(song("Voyager"))));
    assert_eq!(window.bar(), SITES);
}

/// While somebody is signed in the session finds the words of the site's songs as well. Asked to look again, the app
/// looked where it finds them with nobody signed in, and the button did nothing.
#[test]
fn the_words_of_the_sites_song_are_looked_for_again_when_asked() {
    for signed_in in [true, false] {
        let broken = Arc::new(AtomicBool::new(true));
        let trouble = broken.clone();
        let (_deck, mut window) = plays_here("again", move |request| match request.path.as_str() {
            "/api/get" if trouble.load(Ordering::SeqCst) => Reply::json("malformed"),
            "/api/get" => Reply::json(r#"{"syncedLyrics":"[00:02]Found"}"#),
            _ => None,
        });
        if !signed_in {
            window.send(Intent::DisconnectAccount);
        }
        window.site_plays();
        window.until("the first answer", |window| matches!(window.state.player.lyrics, Lyrics::Failed(_)));
        broken.store(false, Ordering::SeqCst);
        window.send(Intent::FindLyrics);
        assert_eq!(window.state.player.lyrics, Lyrics::Loading, "signed in: {signed_in}");
        window.until("the words", |window| matches!(window.state.player.lyrics, Lyrics::Synced(_)));
    }
}

/// With nobody signed in the words come from elsewhere than the session, and are nobody's to read all the same.
#[test]
fn the_sites_songs_have_no_words_looked_up_behind_a_hidden_window_with_nobody_signed_in() {
    let (_deck, mut window) = plays_here("unread", |request| match request.path.as_str() {
        "/api/get" => Reply::json(format!(r#"{{"syncedLyrics":"[00:02]{}"}}"#, request.param("track_name").unwrap())),
        _ => None,
    });
    window.send(Intent::DisconnectAccount);
    assert_eq!((&window.state.library.account, window.state.nav.surface()), (&Some(Account::SignedOut(None)), Surface::Library));
    // Until what was asked about its words, if anything, is answered. A question shows at once as `Loading`.
    let plays = |window: &mut Window, turn: u64, title: &str| {
        window.reports(json!({ "turn": turn, "id": format!("01234abc-_{turn}"), "title": title }));
        window.until(title, |window| window.bar().1 == Some(title) && window.state.player.lyrics != Lyrics::Loading);
    };
    let looked_up = |window: &Window| -> Vec<String> {
        let requests = window.spotify.requests.lock().unwrap();
        requests.iter().filter(|request| request.path == "/api/get").map(|request| request.param("track_name").unwrap().to_owned()).collect()
    };
    plays(&mut window, 1, "One");
    assert_eq!(looked_up(&window), ["One"]);
    window.state.visible = false;
    for (turn, title) in [(2, "Two"), (3, "Three"), (4, "Four")] {
        plays(&mut window, turn, title);
    }
    assert_eq!(looked_up(&window), ["One"], "nobody reads the others");
    window.state.visible = true;
    window.until("the words of the last one", |window| {
        matches!(&window.state.player.lyrics, Lyrics::Synced(lines) if lines.first().is_some_and(|line| line.text == "Four"))
    });
    assert_eq!(looked_up(&window), ["One", "Four"]);
}

#[test]
fn the_site_ends_with_the_program() {
    let (deck, mut window) = plays_here("ends", |_| None);
    window.site_plays();
    window.told();
    let last = window.live.quit(&mut window.state);
    assert_eq!((window.told(), window.state.youtube.slot.is_none()), (vec!["gone".to_owned()], true));
    // With none to see out it has ended already.
    if let Some(see_out) = last {
        see_out();
    }
    assert!(deck.ended.load(Ordering::SeqCst));
}
