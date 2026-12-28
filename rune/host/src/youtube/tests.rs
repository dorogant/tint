//! What the page says and what is pressed on it, over a stand-in for the web view.
//! The script itself and the Mac's web view are tried in `tests/youtube.rs`.

use super::*;
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use tint_ui::navigation::Route;
use tint_ui::transport::Repeat;

type Told = Rc<RefCell<Vec<String>>>;

/// What a web view of one system does and another's doesn't.
#[derive(Default)]
struct Ways {
    /// It waits for its place in the window.
    waits: Cell<bool>,
    /// It removes what the site kept by itself, and has to be there for that.
    removes: Cell<bool>,
    /// Where the listener was when it was last looked after.
    showing: Cell<Option<bool>>,
}

struct Fake {
    told: Told,
    ways: Rc<Ways>,
}

impl Page for Fake {
    fn control(&self, action: &'static str, value: f64, turn: u64) {
        self.told.borrow_mut().push(format!("{action} {value:.3} {turn}"));
    }

    fn pause(&self) {
        self.told.borrow_mut().push("pause".into());
    }

    fn go(&self, address: &str) {
        self.told.borrow_mut().push(format!("go {address}"));
    }

    fn stop(&self) {
        self.told.borrow_mut().push("stop".into());
    }

    fn reload(&self) {
        self.told.borrow_mut().push("reload".into());
    }

    fn back(&self) {
        self.told.borrow_mut().push("back".into());
    }

    fn see_through(&self, on: bool) {
        self.told.borrow_mut().push(format!("see through {on}"));
    }

    fn zoom(&self, times: f64) {
        self.told.borrow_mut().push(format!("zoom {times:.3}"));
    }

    fn process(&self) -> Option<u32> {
        Some(7)
    }

    fn tend(&mut self, showing: bool) -> bool {
        self.ways.showing.set(Some(showing));
        self.ways.waits.get()
    }

    fn clear(self: Box<Self>) -> Option<Box<dyn Page>> {
        self.told.borrow_mut().push("clear".into());
        if self.ways.removes.get() { Some(self) } else { None }
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.told.borrow_mut().push("gone".into());
    }
}

struct Bench {
    youtube: YouTube,
    state: State,
    told: Told,
    line: Rc<RefCell<Option<Arc<Line>>>>,
    /// The address each page was made for.
    begun: Told,
    browsed: Told,
    ways: Rc<Ways>,
    folder: PathBuf,
    /// Another run of the app has the folder, and goes on with it.
    lent: bool,
}

impl Drop for Bench {
    fn drop(&mut self) {
        // A save still on its way would bring the folder back.
        self.youtube.vault.flush();
        if !self.lent {
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }
}

impl Bench {
    fn new(name: &str) -> Bench {
        let folder = std::env::temp_dir().join(format!("tint-rune-youtube-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        Bench::over(folder)
    }

    fn over(folder: PathBuf) -> Bench {
        let (told, begun, browsed) = (Told::default(), Told::default(), Told::default());
        let line: Rc<RefCell<Option<Arc<Line>>>> = Rc::default();
        let ways: Rc<Ways> = Rc::default();
        let make = {
            let (told, begun, line, ways) = (told.clone(), begun.clone(), line.clone(), ways.clone());
            Box::new(move |place: Place| {
                assert!(place.folder.ends_with(FOLDER));
                begun.borrow_mut().push(place.address);
                *line.borrow_mut() = Some(place.line);
                Some(Box::new(Fake { told: told.clone(), ways: ways.clone() }) as Box<dyn Page>)
            })
        };
        let opened = browsed.clone();
        let mut youtube = YouTube::with(Vault::at(folder.clone()), make, Box::new(move |url| opened.borrow_mut().push(url.into())));
        youtube.start(Arc::new(|| {}));
        Bench { youtube, state: State::default(), told, line, begun, browsed, ways, folder, lent: false }
    }

    /// The site open, its page loaded and heard as `a1`.
    fn open(name: &str) -> Bench {
        let mut bench = Bench::new(name);
        bench.send(Intent::YouTube(Action::Open));
        bench.says(Event::Arrived("music.youtube.com".into()));
        bench.poll();
        bench
    }

    /// And playing the first of its songs.
    fn playing(name: &str) -> Bench {
        let mut bench = Bench::open(name);
        bench.reports(json!({}));
        assert!(bench.poll());
        bench.told();
        bench
    }

    fn send(&mut self, intent: Intent) -> Option<Intent> {
        self.youtube.send(&mut self.state, intent)
    }

    fn says(&self, event: Event) {
        self.line.borrow().as_ref().expect("a web view").say(event);
    }

    /// A report from the page `a1`, playing its first song at ten seconds but for what `change` says.
    fn reports(&self, change: Value) {
        let mut report = json!({
            "document": "a1", "turn": 1, "state": "playing", "id": "01234abc-_Z", "title": "Song", "artist": "Singer", "album": "Album",
            "art": "", "seconds": 10.0, "length": 240.0, "seeked": false, "repeat": "NONE", "like": "INDIFFERENT", "volume": null,
        });
        for (key, value) in change.as_object().unwrap() {
            report[key] = value.clone();
        }
        self.says(Event::Said(report.to_string()));
    }

    fn poll(&mut self) -> bool {
        let heard = self.youtube.hear(&mut self.state);
        self.youtube.show(&mut self.state) | heard
    }

    fn at(&mut self, now: f64) -> bool {
        self.state.now = now;
        self.poll()
    }

    fn told(&self) -> Vec<String> {
        std::mem::take(&mut *self.told.borrow_mut())
    }

    /// The app started again over what this one has kept, on the site's page.
    fn next(&mut self) -> Bench {
        self.youtube.vault.flush();
        let mut next = Bench::over(self.folder.clone());
        next.lent = true;
        next.send(shown());
        next
    }

    fn position(&self) -> f64 {
        self.state.player.position_ms(self.state.now)
    }

    fn playback(&self) -> Playback {
        self.state.player.transport.playback
    }
}

fn shown() -> Intent {
    Intent::Show { service: Service::YouTubeMusic, route: Route::Home }
}

#[test]
fn the_site_opens_when_it_is_asked_for_and_by_itself_from_then_on() {
    let mut bench = Bench::new("opens");
    assert_eq!(bench.send(shown()), Some(shown()), "the session has to know which page shows");
    assert!(bench.line.borrow().is_none() && bench.state.youtube.stage == Stage::Unopened, "looking at the page isn't asking for the site");
    bench.send(Intent::YouTube(Action::Open));
    assert_eq!((bench.state.youtube.stage, bench.state.youtube.slot.is_some()), (Stage::Loading, true));
    assert_eq!((bench.state.youtube.host.as_ref(), &*bench.begun.borrow()), (None, &vec![address::HOME.to_owned()]));
    // Google's form about cookies comes first, and nobody is signing in by that.
    bench.says(Event::Arrived("consent.youtube.com".into()));
    bench.says(Event::CanGoBack(true));
    assert!(bench.poll());
    assert_eq!((bench.state.youtube.stage, bench.state.youtube.host.as_deref(), bench.state.youtube.can_go_back), (Stage::Ready, Some("consent.youtube.com"), true));
    assert!(!bench.poll(), "nothing new");
    assert_eq!(bench.next().state.youtube.stage, Stage::Unopened, "the site has yet to come for the first time");
    bench.says(Event::Arrived(address::PLAYER.into()));
    assert!(bench.poll() && !bench.state.youtube.signing_in && !bench.state.youtube.came_in);
    // One web view for the life of the window, wherever the listener goes meanwhile.
    let slot = bench.state.youtube.slot.clone();
    bench.send(Intent::Show { service: Service::Spotify, route: Route::Home });
    bench.send(shown());
    bench.send(Intent::YouTube(Action::Open));
    assert!(bench.state.youtube.slot == slot && bench.told().is_empty());
    let next = bench.next();
    assert_eq!((next.state.youtube.stage, &*next.begun.borrow()), (Stage::Loading, &vec![address::HOME.to_owned()]));
}

/// From wherever the listener was: one press, Google's page, the site.
#[test]
fn signing_in_begins_at_googles_page_and_ends_at_the_site() {
    let mut bench = Bench::new("signs-in");
    bench.state.nav.show(Surface::Lyrics);
    bench.send(Intent::YouTube(Action::SignIn));
    assert_eq!((bench.state.nav.surface(), bench.state.nav.service()), (Surface::Library, Service::YouTubeMusic));
    assert_eq!(*bench.begun.borrow(), [address::sign_in(false)]);
    let shown = &bench.state.youtube;
    assert_eq!((shown.stage, shown.host.as_ref(), shown.signing_in), (Stage::Loading, None, true));
    for host in ["accounts.google.com", "gds.google.com", "consent.youtube.com"] {
        bench.says(Event::Arrived(host.into()));
        assert!(bench.poll() && bench.state.youtube.signing_in && !bench.state.youtube.came_in, "{host}");
    }
    bench.says(Event::Arrived(address::PLAYER.into()));
    assert!(bench.poll());
    assert_eq!((bench.state.youtube.stage, bench.state.youtube.signing_in, bench.state.youtube.came_in), (Stage::Ready, false, true));
    assert!(bench.told().is_empty(), "nothing else was asked of the page");
    // Somebody is signed in: the site is there, and asking again doesn't stop what it plays.
    bench.state.youtube.signed_in = Some(true);
    bench.state.nav.show_service(Service::Spotify);
    bench.send(Intent::YouTube(Action::SignIn));
    assert!(bench.state.nav.service() == Service::YouTubeMusic && bench.told().is_empty());
}

#[test]
fn who_turns_back_at_googles_page_finds_the_offer_again_and_so_does_who_only_quits_there() {
    let mut bench = Bench::new("turns-back");
    bench.send(Intent::YouTube(Action::SignIn));
    bench.says(Event::Arrived("accounts.google.com".into()));
    bench.says(Event::Passkey(true));
    assert!(bench.poll() && bench.state.youtube.passkey);
    assert_eq!(bench.next().state.youtube.stage, Stage::Unopened);
    bench.send(Intent::YouTube(Action::Leave));
    assert_eq!(bench.told(), ["gone"]);
    let shown = &bench.state.youtube;
    assert_eq!((shown.stage, shown.slot.is_none(), shown.host.as_ref(), shown.signing_in, shown.passkey), (Stage::Unopened, true, None, false, false));
    assert_eq!(bench.next().state.youtube.stage, Stage::Unopened, "it was never opened");
    // Without an account after all: the site, and not the page that was turned away from.
    bench.send(Intent::YouTube(Action::Open));
    assert_eq!((bench.begun.borrow().last().unwrap().as_str(), bench.state.youtube.signing_in), (address::HOME, false));
    bench.says(Event::Arrived(address::PLAYER.into()));
    bench.poll();
    // The next time it comes by itself, and sends the listener to Google before it has shown itself: the way
    // back leads to the card once more, on every run after this one too.
    let mut next = bench.next();
    assert_eq!(next.state.youtube.stage, Stage::Loading);
    next.says(Event::Arrived("accounts.google.com".into()));
    next.poll();
    next.send(Intent::YouTube(Action::Leave));
    assert_eq!((next.state.youtube.stage, next.next().state.youtube.stage), (Stage::Unopened, Stage::Unopened));
}

#[test]
fn a_listener_who_was_at_the_site_already_comes_back_to_it_from_googles_page() {
    let mut bench = Bench::open("comes-back");
    bench.state.youtube.signed_in = Some(false);
    bench.send(Intent::YouTube(Action::SignIn));
    assert_eq!(bench.told(), [format!("go {}", address::sign_in(false))]);
    // Seen at once, though the site is still what the web view has.
    assert_eq!((bench.state.youtube.stage, bench.state.youtube.host.as_ref(), bench.state.youtube.signing_in), (Stage::Loading, None, true));
    bench.says(Event::Arrived("accounts.google.com".into()));
    bench.poll();
    bench.send(Intent::YouTube(Action::Leave));
    assert_eq!((bench.told(), bench.state.youtube.signing_in), (vec![format!("go {}", address::HOME)], false));
    bench.says(Event::Arrived(address::PLAYER.into()));
    assert!(bench.poll() && !bench.state.youtube.came_in, "nobody has signed in");
    // By the site's own button it is the same way, and it counts as one.
    bench.state.youtube.signed_in = Some(false);
    bench.says(Event::Arrived("accounts.google.com".into()));
    bench.says(Event::Arrived(address::PLAYER.into()));
    assert!(bench.poll() && bench.state.youtube.came_in);
    assert_eq!(bench.state.youtube.signed_in, None, "the site has to say it anew");
}

/// The site is still there then, and what it plays with it.
#[test]
fn turning_back_before_googles_page_has_come_leaves_the_site_and_its_song_alone() {
    for signed_in in [None, Some(false)] {
        let mut bench = Bench::playing(&format!("too-soon-{signed_in:?}"));
        bench.state.youtube.signed_in = signed_in;
        // Pressed twice, with the page not having come the first time either.
        for _ in 0..2 {
            bench.send(Intent::YouTube(Action::SignIn));
            assert_eq!(bench.told(), [format!("go {}", address::sign_in(false))]);
            bench.says(Event::Failed);
            bench.poll();
        }
        bench.send(Intent::YouTube(Action::Leave));
        assert_eq!(bench.told(), ["stop"]);
        let shown = &bench.state.youtube;
        assert_eq!((shown.stage, shown.host.as_deref(), shown.signed_in, shown.signing_in), (Stage::Ready, Some(address::PLAYER), signed_in, false));
        bench.reports(json!({ "seconds": 11.0 }));
        bench.poll();
        assert!(bench.youtube.sounds() && bench.playback() == Playback::Playing);
        // Loaded again, it is the site and not what was given up.
        bench.send(Intent::YouTube(Action::Reload));
        assert_eq!(bench.told(), ["reload"]);
        // One that has come is left by the way there was.
        bench.send(Intent::YouTube(Action::SignIn));
        bench.says(Event::Arrived("accounts.google.com".into()));
        bench.poll();
        bench.told();
        bench.send(Intent::YouTube(Action::Leave));
        assert_eq!(bench.told(), [format!("go {}", address::HOME)]);
    }
    // Nor does a page whose process ended come back by it.
    let mut bench = Bench::playing("too-soon-died");
    bench.send(Intent::YouTube(Action::SignIn));
    bench.says(Event::Died);
    bench.poll();
    bench.told();
    bench.send(Intent::YouTube(Action::Leave));
    assert_eq!(bench.told(), [format!("go {}", address::HOME)]);
}

/// Once somebody has signed in, Google's pages stand before the site's first one: back to them the song would end.
#[test]
fn back_is_asked_for_only_where_there_is_a_page_to_go_back_to() {
    let mut bench = Bench::playing("back");
    for _ in 0..2 {
        bench.send(Intent::YouTube(Action::Back));
        bench.says(Event::Key('['));
        bench.poll();
    }
    assert!(bench.told().is_empty());
    // Windows' script says it of the site's pages, the Mac's web view of all.
    bench.says(Event::Said(json!({ "document": "a1", "back": true }).to_string()));
    assert!(bench.poll() && bench.state.youtube.can_go_back);
    bench.send(Intent::YouTube(Action::Back));
    assert_eq!(bench.told(), ["back"]);
    bench.says(Event::CanGoBack(false));
    assert!(bench.poll() && !bench.state.youtube.can_go_back);
    bench.says(Event::Arrived(address::PLAYER.into()));
    bench.says(Event::Said(json!({ "document": "a1", "back": true }).to_string()));
    bench.poll();
    assert!(!bench.state.youtube.can_go_back, "from a page that is gone");
}

#[test]
fn trying_again_asks_for_the_page_that_never_came() {
    let mut bench = Bench::new("never-came");
    bench.send(Intent::YouTube(Action::SignIn));
    let page = format!("go {}", address::sign_in(false));
    for _ in 0..2 {
        bench.says(Event::Failed);
        bench.poll();
        assert_eq!((bench.state.youtube.stage, bench.state.youtube.signing_in), (Stage::Failed, true));
        bench.send(Intent::YouTube(Action::Reload));
        assert_eq!((bench.told(), bench.state.youtube.stage), (vec![page.clone()], Stage::Loading));
    }
    // Once it is there it is loaded again like any other.
    bench.says(Event::Arrived("accounts.google.com".into()));
    bench.says(Event::Failed);
    bench.poll();
    bench.send(Intent::YouTube(Action::Reload));
    assert_eq!(bench.told(), ["reload"]);
    // No web view on this computer, and then there is one: the same page once more.
    let mut bench = Bench::new("missing");
    bench.send(Intent::YouTube(Action::SignIn));
    bench.says(Event::Missing);
    bench.poll();
    assert_eq!((bench.state.youtube.stage, bench.state.youtube.signing_in), (Stage::NoWebView, false));
    bench.send(Intent::YouTube(Action::Reload));
    assert_eq!((bench.state.youtube.stage, bench.state.youtube.signing_in), (Stage::Loading, true));
    assert_eq!(*bench.begun.borrow(), [address::sign_in(false), address::sign_in(false)]);
}

#[test]
fn a_window_that_keeps_nothing_makes_no_web_view() {
    let made = Rc::new(RefCell::new(0));
    let count = made.clone();
    let mut youtube = YouTube::with(Vault::default(), Box::new(move |_| { *count.borrow_mut() += 1; None }), Box::new(|_| {}));
    youtube.start(Arc::new(|| {}));
    let mut state = State::default();
    youtube.send(&mut state, Intent::YouTube(Action::Open));
    assert_eq!((state.youtube.stage, *made.borrow()), (Stage::Failed, 0));
}

#[test]
fn a_page_takes_the_sound_by_playing_and_by_nothing_else() {
    let mut bench = Bench::open("takes");
    for state in ["paused", "waiting", "ended"] {
        bench.reports(json!({ "state": state }));
        assert!(!bench.poll() && !bench.youtube.sounds(), "{state}");
    }
    assert_eq!(bench.state.player.service, Service::Spotify);
    let generation = bench.state.player.generation;
    bench.reports(json!({ "like": "LIKE", "repeat": "ALL", "art": "https://lh3.googleusercontent.com/a" }));
    assert!(bench.poll() && bench.youtube.sounds());
    let player = &bench.state.player;
    let track = player.track.as_ref().unwrap();
    assert_eq!((player.service, player.generation), (Service::YouTubeMusic, generation + 1));
    assert_eq!((track.uri.as_str(), track.name.as_str(), track.artist_line().as_str(), track.duration_ms), ("ytmusic:track:01234abc-_Z", "Song", "Singer", 240_000.0));
    assert_eq!(player.transport, Transport { playback: Playback::Playing, shuffle: None, repeat: Repeat::Context });
    assert_eq!((player.liked, bench.position(), player.clock.running), (Some(true), 10_000.0, true));
    assert_eq!(bench.youtube.process(), Some(7));
}

#[test]
fn a_report_from_a_page_that_is_gone_says_nothing_about_the_next_one() {
    let mut bench = Bench::playing("gone");
    bench.says(Event::Arrived("music.youtube.com".into()));
    bench.reports(json!({}));
    assert!(bench.poll() && !bench.youtube.sounds(), "a page's song ends with the page");
    bench.reports(json!({ "document": "b2", "turn": 1, "title": "Other", "id": "" }));
    bench.reports(json!({ "turn": 9, "title": "Late" }));
    assert!(bench.poll() && bench.youtube.sounds());
    let track = bench.state.player.track.as_ref().unwrap();
    assert!(track.name == "Other" && track.uri.starts_with("ytmusic:player:"), "{track:?}");
}

#[test]
fn every_start_counts_as_one_and_what_is_said_of_the_last_song_is_dropped() {
    let mut bench = Bench::playing("starts");
    let generation = bench.state.player.generation;
    bench.state.player.lyrics = Lyrics::Instrumental;
    // More of the same song: its details arrive a moment after it does.
    bench.reports(json!({ "album": "Later" }));
    assert!(bench.poll());
    assert_eq!((bench.state.player.generation, &bench.state.player.lyrics), (generation, &Lyrics::Instrumental));
    // The same one again.
    bench.reports(json!({ "turn": 2, "seconds": 0.0 }));
    assert!(bench.poll());
    assert_eq!((bench.state.player.generation, &bench.state.player.lyrics, bench.position()), (generation + 1, &Lyrics::None, 0.0));
    bench.reports(json!({ "turn": 1, "title": "Late", "seconds": 200.0 }));
    assert!(!bench.poll());
    assert_eq!(bench.state.player.track.as_ref().unwrap().name, "Song");
    // A scrub let go as the next song starts is for the one before.
    bench.send(Intent::Seek { generation, position_ms: 90_000.0 });
    assert_eq!(bench.position(), 0.0);
    assert!(bench.told().iter().all(|told| !told.starts_with("seek")));
}

#[test]
fn an_even_song_corrects_nothing_and_a_seek_or_a_drift_does_once() {
    let mut bench = Bench::playing("even");
    for second in 1..=30 {
        // The page's reports land up to 0.3 s off the second.
        let off = if second % 2 == 0 { 0.3 } else { -0.3 };
        bench.reports(json!({ "seconds": 10.0 + f64::from(second) + off }));
        assert!(!bench.at(f64::from(second)), "an evenly playing song corrected Tint at {second} s");
    }
    bench.reports(json!({ "seconds": 43.0 }));
    assert!(bench.at(31.0), "a page two seconds ahead corrects Tint");
    assert_eq!(bench.position(), 43_000.0);
    bench.reports(json!({ "seconds": 44.0 }));
    assert!(!bench.at(32.0), "and the correction holds");
    bench.reports(json!({ "seconds": 44.1, "seeked": true }));
    assert!(bench.at(32.1), "a seek always reports");
    bench.reports(json!({ "seconds": 50.0, "state": "paused" }));
    assert!(bench.at(38.0));
    assert_eq!((bench.playback(), bench.position()), (Playback::Paused, 50_000.0));
    bench.reports(json!({ "seconds": 50.0, "state": "paused" }));
    assert!(!bench.at(60.0), "a paused song doesn't drift");
    // Out of sound to play, it stands where it is.
    bench.reports(json!({ "seconds": 50.0, "state": "waiting" }));
    assert!(bench.at(61.0) && bench.playback() == Playback::Loading);
    bench.state.now = 70.0;
    assert_eq!(bench.position(), 50_000.0);
}

#[test]
fn the_bars_controls_are_the_pages() {
    let mut bench = Bench::playing("controls");
    let generation = bench.state.player.generation;
    for (command, told) in [
        (Command::Previous, "seek 0.000 1"),
        (Command::Shuffle, "shuffle 0.000 1"),
        (Command::CycleRepeat, "repeat 1.000 1"),
    ] {
        assert_eq!(bench.send(Intent::Transport(command)), None);
        assert_eq!(bench.told(), [told], "{command:?}");
    }
    assert_eq!(bench.send(Intent::Seek { generation, position_ms: 12_500.0 }), None);
    assert_eq!((bench.told(), bench.position()), (vec!["seek 12.500 1".to_owned()], 12_500.0));
    bench.send(Intent::Transport(Command::TogglePlayPause));
    assert_eq!((bench.told(), bench.playback()), (vec!["pause".to_owned()], Playback::Paused));
    bench.reports(json!({ "state": "paused", "seconds": 12.5 }));
    bench.poll();
    bench.send(Intent::Transport(Command::TogglePlayPause));
    assert_eq!((bench.told(), bench.playback()), (vec!["play 0.000 1".to_owned()], Playback::Playing));
    bench.send(Intent::Transport(Command::Resume));
    assert!(bench.told().is_empty(), "it plays already");
}

/// The page takes a moment to start. Nobody who pressed Play is to wonder in it whether they did.
#[test]
fn a_start_shows_at_once_and_is_taken_back_where_the_page_never_plays() {
    let mut bench = Bench::playing("start");
    bench.reports(json!({ "state": "paused", "seconds": 12.5 }));
    bench.at(1.0);
    bench.send(Intent::Transport(Command::Resume));
    assert_eq!((bench.playback(), bench.position()), (Playback::Playing, 12_500.0));
    // Said before the page heard of it.
    bench.reports(json!({ "state": "paused", "seconds": 12.5 }));
    bench.at(1.1);
    assert_eq!((bench.playback(), bench.position().round()), (Playback::Playing, 12_600.0));
    bench.reports(json!({ "seconds": 12.6 }));
    assert!(!bench.at(1.2), "as it was shown");
    assert_eq!(bench.youtube.wake_at(), None, "and nothing is waited for");
    bench.reports(json!({ "state": "paused", "seconds": 13.0 }));
    assert!(bench.at(1.6) && bench.playback() == Playback::Paused, "a pause after that is one");

    // A page with nothing to play yet says so.
    bench.send(Intent::Transport(Command::TogglePlayPause));
    bench.reports(json!({ "state": "waiting", "seconds": 13.0 }));
    assert!(bench.at(1.7) && bench.playback() == Playback::Loading);
    bench.reports(json!({ "state": "paused", "seconds": 13.0 }));
    assert!(bench.at(1.8) && bench.playback() == Playback::Paused);

    // One that can't play says nothing at all.
    bench.send(Intent::Transport(Command::TogglePlayPause));
    let end = bench.youtube.wake_at().expect("a time to look again");
    assert!(!bench.at(end - 0.01) && bench.playback() == Playback::Playing);
    assert!(bench.at(end));
    assert_eq!((bench.playback(), bench.position(), bench.youtube.wake_at()), (Playback::Paused, 13_000.0, None));
}

/// The real site is silent for most of a second between two songs, and calls that a pause.
#[test]
fn a_skip_stands_as_a_song_that_loads_until_the_next_one_is_there() {
    let mut bench = Bench::playing("skip");
    let generation = bench.state.player.generation;
    bench.send(Intent::Transport(Command::Next));
    assert_eq!((bench.told(), bench.playback()), (vec!["next 0.000 1".to_owned()], Playback::Loading));
    bench.reports(json!({ "state": "paused", "seconds": 10.1 }));
    assert!(!bench.at(0.1));
    bench.state.now = 0.9;
    assert_eq!((bench.playback(), bench.position()), (Playback::Loading, 10_000.0), "no going back to a play button and no song running on");
    bench.reports(json!({ "turn": 2, "title": "Next", "id": "11234abc-_Z", "seconds": 0.0 }));
    assert!(bench.at(1.0));
    assert_eq!((bench.playback(), bench.position(), bench.state.player.generation), (Playback::Playing, 0.0, generation + 1));

    // Before the first song there is none: the site begins it anew.
    bench.told();
    bench.send(Intent::Transport(Command::Previous));
    assert_eq!((bench.told(), bench.playback()), (vec!["previous 0.000 2".to_owned()], Playback::Loading));
    bench.reports(json!({ "turn": 2, "title": "Next", "id": "11234abc-_Z", "seconds": 0.0, "seeked": true }));
    assert!(bench.at(1.2) && bench.playback() == Playback::Playing);

    // After the last there is none either, and the last goes on.
    bench.send(Intent::Transport(Command::Next));
    bench.reports(json!({ "turn": 2, "title": "Next", "id": "11234abc-_Z", "seconds": 0.1 }));
    assert!(!bench.at(1.3) && bench.playback() == Playback::Loading, "said before it was pressed");
    bench.reports(json!({ "turn": 2, "title": "Next", "id": "11234abc-_Z", "seconds": 1.1 }));
    assert!(bench.at(2.3));
    assert_eq!((bench.playback(), bench.position()), (Playback::Playing, 1_100.0));

    // A page that has stopped talking is believed in the end.
    bench.send(Intent::Transport(Command::Next));
    let end = bench.youtube.wake_at().expect("a time to look again");
    assert!(bench.at(end));
    assert_eq!((bench.playback(), bench.position().round()), (Playback::Playing, 1_100.0 + ((end - 2.3) * 1000.0).round()));
}

#[test]
fn an_advertisement_cant_be_skipped_and_doesnt_look_as_if_it_was() {
    let mut bench = Bench::playing("advert");
    bench.reports(json!({ "advert": true, "seconds": 2.0 }));
    bench.at(0.1);
    for command in [Command::Next, Command::Previous] {
        bench.send(Intent::Transport(command));
        assert!(bench.told().is_empty() && bench.playback() == Playback::Playing, "{command:?}");
    }
}

/// The arrows walked from tile to tile in there.
#[test]
fn the_windows_keys_pressed_in_the_page_are_handed_on() {
    let mut bench = Bench::open("pressed");
    let says = |bench: &Bench, document: &str, key: &str| bench.says(Event::Said(json!({ "document": document, "key": key }).to_string()));
    says(&bench, "a1", "next");
    says(&bench, "a1", "previous");
    says(&bench, "a1", "volume");
    bench.poll();
    assert_eq!(bench.youtube.pressed(), Some(Intent::Transport(Command::Next)));
    assert_eq!(bench.youtube.pressed(), Some(Intent::Transport(Command::Previous)));
    assert_eq!(bench.youtube.pressed(), None);
    bench.reports(json!({}));
    bench.says(Event::Arrived("music.youtube.com".into()));
    says(&bench, "a1", "next");
    bench.poll();
    assert_eq!(bench.youtube.pressed(), None, "from a page that is gone");
}

#[test]
fn the_site_says_whether_somebody_is_signed_in() {
    let mut bench = Bench::open("signed");
    let says = |bench: &Bench, signed: bool| bench.says(Event::Said(json!({ "document": "a1", "signed": signed }).to_string()));
    assert_eq!(bench.state.youtube.signed_in, None);
    says(&bench, false);
    assert!(bench.poll() && bench.state.youtube.signed_in == Some(false));
    says(&bench, false);
    assert!(!bench.poll());
    bench.says(Event::Arrived("accounts.google.com".into()));
    bench.poll();
    assert_eq!(bench.state.youtube.signed_in, None, "not known on Google's page");
    bench.says(Event::Arrived("music.youtube.com".into()));
    bench.says(Event::Said(json!({ "document": "b2", "signed": true }).to_string()));
    assert!(bench.poll() && bench.state.youtube.signed_in == Some(true));
    bench.send(Intent::YouTube(Action::SignOut));
    assert_eq!(bench.state.youtube.signed_in, None);
}

/// The site's player says that it has ended before the site brings the next song, and says no more where there is none.
#[test]
fn a_song_that_is_over_has_the_next_one_on_its_way_for_as_long_as_the_site_takes_to_bring_it() {
    let mut bench = Bench::playing("over");
    let over = |bench: &Bench, turn: u64| bench.reports(json!({ "turn": turn, "state": "ended", "seconds": 240.0 }));
    over(&bench, 1);
    assert!(bench.at(230.0));
    assert_eq!((bench.playback(), bench.position()), (Playback::Loading, 240_000.0));
    let end = bench.youtube.wake_at();
    over(&bench, 1);
    assert!(!bench.at(230.9) && bench.youtube.wake_at() == end, "said twice, it has ended once");
    bench.reports(json!({ "turn": 2, "state": "waiting", "title": "Next", "seconds": 0.0 }));
    assert!(bench.at(231.0) && bench.playback() == Playback::Loading);
    assert_eq!(bench.youtube.wake_at(), None, "nothing more is waited for");

    // The last one of the queue.
    bench.reports(json!({ "turn": 2, "seconds": 0.0 }));
    assert!(bench.at(231.5) && bench.playback() == Playback::Playing);
    over(&bench, 2);
    assert!(bench.at(471.5));
    let end = bench.youtube.wake_at().expect("a time to look again");
    assert!(!bench.at(end - 0.01) && bench.playback() == Playback::Loading);
    assert!(bench.at(end));
    assert_eq!((bench.playback(), bench.position(), bench.youtube.wake_at()), (Playback::Paused, 240_000.0, None));
    over(&bench, 2);
    assert!(!bench.at(end + 1.0) && bench.playback() == Playback::Paused);
    // With an advertisement after it that one is there again, and has ended for the second time.
    bench.reports(json!({ "turn": 3, "advert": true, "seconds": 19.0 }));
    assert!(bench.at(490.0) && bench.playback() == Playback::Playing);
    bench.reports(json!({ "turn": 3, "advert": true, "state": "ended", "seconds": 20.0 }));
    assert!(bench.at(491.0) && bench.playback() == Playback::Loading);
    bench.reports(json!({ "turn": 4, "state": "ended", "seconds": 0.0 }));
    assert!(bench.at(491.1) && bench.playback() == Playback::Loading);
    assert!(bench.at(bench.youtube.wake_at().expect("a time to look again")) && bench.playback() == Playback::Paused);

    // What is pressed in that moment is a pause, and a song that was paused stays so when it is moved to its end.
    bench.reports(json!({ "turn": 5, "seconds": 230.0 }));
    assert!(bench.at(500.0) && bench.playback() == Playback::Playing);
    over(&bench, 5);
    bench.at(510.0);
    bench.told();
    bench.send(Intent::Transport(Command::TogglePlayPause));
    assert_eq!((bench.told(), bench.playback()), (vec!["pause".to_owned()], Playback::Paused));
    bench.reports(json!({ "turn": 5, "state": "paused", "seconds": 240.0 }));
    bench.at(510.1);
    over(&bench, 5);
    bench.at(510.2);
    assert_eq!((bench.playback(), bench.youtube.wake_at()), (Playback::Paused, None));
}

#[test]
fn what_was_on_its_way_doesnt_undo_a_pause_or_a_seek() {
    let mut bench = Bench::playing("ahead");
    let generation = bench.state.player.generation;
    bench.send(Intent::Transport(Command::TogglePlayPause));
    bench.reports(json!({ "seconds": 10.1 }));
    bench.at(0.01);
    assert_eq!(bench.playback(), Playback::Paused);
    bench.reports(json!({ "state": "paused", "seconds": 10.1 }));
    bench.at(0.05);
    // Done, and then played again on the site's own page.
    bench.reports(json!({ "seconds": 10.1 }));
    assert!(bench.at(0.2) && bench.playback() == Playback::Playing);

    bench.send(Intent::Seek { generation, position_ms: 100_000.0 });
    bench.reports(json!({ "seconds": 10.2 }));
    bench.at(0.3);
    assert!(bench.position() >= 100_000.0);
    // Where it is waits for the page. Whether it plays doesn't.
    bench.reports(json!({ "seconds": 10.2, "state": "waiting" }));
    assert!(bench.at(0.4) && bench.playback() == Playback::Loading && bench.position() >= 100_000.0);
    bench.reports(json!({ "seconds": 100.0, "seeked": true }));
    assert!(bench.at(0.5) && bench.playback() == Playback::Playing);
    // An advertisement can't be moved in: what Tint had shown is put right.
    bench.send(Intent::Seek { generation, position_ms: 200_000.0 });
    bench.reports(json!({ "seconds": 101.6 }));
    assert!(bench.at(2.1));
    assert_eq!(bench.position(), 101_600.0);
}

#[test]
fn a_like_is_pressed_on_the_page_and_shown_when_the_page_says_so() {
    let mut bench = Bench::playing("like");
    let uri = "ytmusic:track:01234abc-_Z".to_owned();
    for (uri, liked) in [(uri.clone(), false), ("ytmusic:track:zzzzzzzzzzz".to_owned(), true)] {
        bench.send(Intent::SetLiked { uri, liked });
        assert!(bench.told().is_empty(), "it is so already, or is about a song that has gone");
    }
    bench.send(Intent::SetLiked { uri: uri.clone(), liked: true });
    assert_eq!((bench.told(), bench.state.player.liked), (vec!["like 0.000 1".to_owned()], Some(false)));
    bench.reports(json!({ "like": "LIKE" }));
    assert!(bench.poll() && bench.state.player.liked == Some(true));
    bench.reports(json!({ "like": "" }));
    assert!(bench.poll() && bench.state.player.liked.is_none());
    // Spotify's own songs are Spotify's to like, whoever plays.
    let theirs = Intent::SetLiked { uri: "spotify:track:one".into(), liked: true };
    assert_eq!(bench.send(theirs.clone()), Some(theirs));
}

#[test]
fn there_is_one_volume_whoever_plays() {
    let mut bench = Bench::open("volume");
    // The device Spotify was steering had a level of its own.
    bench.state.settings.volume = 0.5;
    bench.state.player.volume = 0.9;
    bench.reports(json!({}));
    bench.poll();
    let half = format!("volume {:.3} 1", amplitude(0.5));
    assert_eq!((bench.state.player.volume, bench.told()), (0.5, vec![half.clone()]));
    bench.reports(json!({ "seconds": 11.0 }));
    bench.at(1.0);
    assert!(bench.told().is_empty());
    // The site sets a level of its own for the next song.
    bench.reports(json!({ "turn": 2 }));
    bench.at(2.0);
    assert_eq!(bench.told(), [half.replace(" 1", " 2")]);
    bench.send(Intent::Volume(0.25));
    assert_eq!((bench.told(), bench.state.settings.volume), (vec![format!("volume {:.3} 2", amplitude(0.25))], 0.25));
    // The site's own slider, moved on its page: heard already, so not sent back.
    bench.reports(json!({ "turn": 2, "volume": 0.5 }));
    assert!(bench.poll() && bench.told().is_empty());
    assert!((bench.state.player.volume - level(0.5)).abs() < 1e-6 && bench.state.settings.volume == bench.state.player.volume);
    // Muted there, with a report after it that has nothing new to say of it.
    bench.reports(json!({ "turn": 2, "volume": 0.0 }));
    bench.reports(json!({ "turn": 2 }));
    assert!(bench.poll() && bench.told().is_empty());
    assert_eq!((bench.state.player.volume, bench.state.settings.volume), (0.0, 0.0));
    // Set from a phone, by way of the Spotify that waits underneath.
    bench.state.player.volume = 0.8;
    bench.youtube.match_volume(&bench.state);
    assert_eq!(bench.told(), [format!("volume {:.3} 2", amplitude(0.8))]);
    assert_eq!((amplitude(0.0), amplitude(1.0), level(1.0), level(0.0)), (0.0, 1.0, 1.0, 0.0));
}

/// On Windows the page itself makes way for the equalizer. A page loaded anew hasn't heard of it.
#[test]
fn a_page_is_turned_down_for_the_equalizer_once_and_again_after_it_was_loaded_anew() {
    let mut bench = Bench::playing("hush");
    let (up, down) = (Order { share: 1.0, question: 0 }, |question| Order { share: 0.001, question });
    bench.youtube.hush(up);
    assert!(bench.told().is_empty(), "nobody uses the equalizer, and the page is left alone");
    bench.youtube.hush(down(3));
    bench.youtube.hush(down(3));
    assert_eq!(bench.told(), ["hush 0.001 3"]);
    bench.poll();
    assert_eq!(bench.youtube.hushed(), None, "told, and not done yet");
    bench.says(Event::Said(json!({ "document": "a1", "hushed": 3, "turned": true }).to_string()));
    bench.poll();
    assert_eq!((bench.youtube.hushed(), bench.youtube.hushed()), (Some((3, true)), None));
    // Asked again, it is told again.
    bench.youtube.hush(down(4));
    assert_eq!(bench.told(), ["hush 0.001 4"]);
    bench.says(Event::Arrived("music.youtube.com".into()));
    bench.poll();
    bench.told();
    bench.says(Event::Said(json!({ "document": "a1", "hushed": 4 }).to_string()));
    bench.poll();
    assert_eq!(bench.youtube.hushed(), None, "from the page before");
    bench.youtube.hush(down(4));
    assert_eq!(bench.told(), ["hush 0.001 4"]);
    // Its script came only after that.
    bench.says(Event::Said(json!({ "document": "b2", "begun": true }).to_string()));
    bench.poll();
    bench.told();
    bench.youtube.hush(down(4));
    assert_eq!(bench.told(), ["hush 0.001 4"]);
    bench.youtube.hush(up);
    assert_eq!(bench.told(), ["hush 1.000 0"]);
    // Back may bring out a page that was turned down.
    bench.says(Event::Arrived("music.youtube.com".into()));
    bench.poll();
    bench.told();
    bench.youtube.hush(up);
    assert_eq!(bench.told(), ["hush 1.000 0"]);
}

#[test]
fn told_to_be_quiet_a_page_stays_so_until_the_listener_presses_something_in_it() {
    let mut bench = Bench::playing("quiet");
    bench.youtube.stop();
    assert_eq!(bench.told(), ["yield 0.000 0", "pause"]);
    assert!(!bench.youtube.sounds());
    bench.reports(json!({ "turn": 2 }));
    assert!(!bench.poll() && !bench.youtube.sounds(), "the next video starts by itself");
    let toggle = Intent::Transport(Command::TogglePlayPause);
    assert_eq!(bench.send(toggle.clone()), Some(toggle), "the bar is Spotify's");
    bench.says(Event::Said(json!({ "document": "a1", "ready": true }).to_string()));
    bench.reports(json!({ "turn": 2 }));
    assert!(bench.poll() && bench.youtube.sounds());
}

/// The page was being loaded again as a song was picked in Spotify. The new one had never heard that it is to be
/// quiet, went on where the last one was, and took the sound back.
#[test]
fn told_to_be_quiet_while_it_loads_a_page_is_told_again_once_it_is_there() {
    let mut bench = Bench::playing("reload");
    bench.youtube.stop();
    bench.told();
    bench.says(Event::Arrived("music.youtube.com".into()));
    bench.says(Event::Said(json!({ "document": "b2", "begun": true }).to_string()));
    bench.poll();
    assert!(bench.told().contains(&"yield 0.000 0".to_owned()), "a page can only be asked to be quiet once its script runs");
    bench.reports(json!({ "document": "b2" }));
    assert!(!bench.poll() && !bench.youtube.sounds(), "it has taken the sound");
    // Pressed in, it has it like any other.
    bench.says(Event::Said(json!({ "document": "b2", "ready": true }).to_string()));
    bench.reports(json!({ "document": "b2" }));
    assert!(bench.poll() && bench.youtube.sounds());
    // And one that nobody asked to be quiet isn't.
    bench.told();
    bench.says(Event::Arrived("music.youtube.com".into()));
    bench.says(Event::Said(json!({ "document": "c3", "begun": true }).to_string()));
    bench.poll();
    assert!(!bench.told().iter().any(|told| told.starts_with("yield")));
}

#[test]
fn signing_out_ends_the_page_and_waits_for_what_it_kept_to_go() {
    let mut bench = Bench::playing("out");
    bench.send(Intent::YouTube(Action::SignOut));
    assert_eq!(bench.told(), ["clear", "gone"]);
    assert_eq!((bench.state.youtube.stage, bench.state.youtube.slot.is_none(), bench.youtube.sounds()), (Stage::Clearing, true, false));
    let old = bench.line.borrow().clone().unwrap();
    bench.send(Intent::YouTube(Action::Open));
    assert_eq!(bench.state.youtube.stage, Stage::Clearing, "a new page would write what is being removed");
    old.say(Event::Said("{}".into()));
    old.say(Event::Cleared);
    assert!(bench.poll());
    assert_eq!(bench.state.youtube.stage, Stage::Unopened);
    assert_eq!(bench.next().state.youtube.stage, Stage::Unopened, "it doesn't come back by itself");
}

#[test]
fn a_web_view_that_does_the_removing_is_kept_until_it_is_done() {
    let mut bench = Bench::playing("removes");
    bench.ways.removes.set(true);
    bench.send(Intent::YouTube(Action::SignOut));
    // On its way to an empty page it goes on talking.
    bench.says(Event::Arrived("".into()));
    assert!(!bench.poll());
    assert_eq!((bench.told(), bench.state.youtube.stage, bench.state.youtube.host.is_none()), (vec!["clear".to_owned()], Stage::Clearing, true));
    bench.says(Event::Cleared);
    assert!(bench.poll());
    assert_eq!((bench.told(), bench.state.youtube.stage), (vec!["gone".to_owned()], Stage::Unopened));

    bench.send(Intent::YouTube(Action::Open));
    bench.send(Intent::YouTube(Action::SignOut));
    bench.youtube.close(&mut bench.state);
    assert_eq!(bench.told(), ["clear", "gone"], "it doesn't outlive the window");
}

#[test]
fn a_page_that_couldnt_load_or_ended_is_tried_again_and_a_missing_web_view_is_told_apart() {
    let mut bench = Bench::playing("fails");
    // One that couldn't be loaded leaves the last one there, and its song.
    bench.says(Event::Failed);
    assert!(bench.poll());
    assert_eq!((bench.state.youtube.stage, bench.state.youtube.host.is_some(), bench.youtube.sounds()), (Stage::Failed, true, true));
    bench.send(Intent::YouTube(Action::Reload));
    assert_eq!((bench.told(), bench.state.youtube.stage), (vec!["reload".to_owned()], Stage::Loading));
    bench.says(Event::Died);
    bench.poll();
    assert_eq!((bench.state.youtube.stage, bench.state.youtube.host.is_none(), bench.youtube.sounds()), (Stage::Failed, true, false));

    bench.says(Event::Missing);
    bench.poll();
    assert_eq!((bench.state.youtube.stage, bench.state.youtube.slot.is_none(), bench.told()), (Stage::NoWebView, true, vec!["gone".to_owned()]));
    bench.send(Intent::YouTube(Action::GetWebView));
    assert_eq!(*bench.browsed.borrow(), [address::WEBVIEW2]);
    bench.send(Intent::YouTube(Action::Reload));
    assert_eq!(bench.state.youtube.stage, Stage::Loading);
}

#[test]
fn links_keys_and_albums_go_where_they_belong() {
    let mut bench = Bench::playing("keys");
    bench.says(Event::Outside("https://example.com/".into()));
    assert!(!bench.poll());
    assert_eq!(*bench.browsed.borrow(), ["https://example.com/"]);
    bench.send(Intent::OpenAlbumOf("ytmusic:track:01234abc-_Z".into()));
    assert!(bench.state.nav.web_library());
    bench.state.nav.show(Surface::Lyrics);
    bench.says(Event::Key('1'));
    assert!(bench.poll());
    assert_eq!((bench.state.nav.surface(), bench.state.nav.service()), (Surface::Library, Service::Spotify));
    bench.says(Event::Key('2'));
    bench.says(Event::Key('f'));
    bench.says(Event::CanGoBack(true));
    bench.says(Event::Key('['));
    assert!(bench.poll() && bench.state.nav.web_library());
    assert_eq!(bench.told(), ["search 0.000 0", "back"]);
    for (key, surface) in [('3', Surface::NowPlaying), ('4', Surface::Lyrics)] {
        bench.says(Event::Key(key));
        assert!(bench.poll());
        assert_eq!(bench.state.nav.surface(), surface);
    }
    // The site's page of the song, which lists what comes next. Pressed again it stays.
    bench.says(Event::Key('u'));
    bench.poll();
    assert_eq!(bench.told(), ["page 0.000 1"]);
    bench.reports(json!({ "page": true }));
    bench.says(Event::Key('u'));
    bench.poll();
    assert!(bench.told().is_empty());
    // Whoever plays is shuffled, and that is Spotify where its song is the one on the bar.
    bench.says(Event::Key('s'));
    bench.says(Event::Key('r'));
    bench.poll();
    assert_eq!([(); 3].map(|()| bench.youtube.pressed()), [Some(Intent::Transport(Command::Shuffle)), Some(Intent::Transport(Command::CycleRepeat)), None]);
    assert!(!bench.state.settings_asked);
    bench.says(Event::Key(','));
    assert!(bench.poll() && bench.state.settings_asked);
}

#[test]
fn asking_for_the_queue_shows_it_and_never_puts_it_away() {
    let mut bench = Bench::playing("queue");
    bench.send(Intent::YouTube(Action::Queue));
    assert!(bench.state.nav.web_library());
    assert_eq!(bench.told(), ["page 0.000 1"]);
    // Left open behind another page, it is there as soon as the site is.
    bench.reports(json!({ "page": true }));
    bench.poll();
    bench.state.nav.show(Surface::Lyrics);
    bench.send(Intent::YouTube(Action::Queue));
    assert!(bench.state.nav.web_library() && bench.told().is_empty());
}

#[test]
fn a_page_waiting_for_its_place_is_looked_after_only_where_it_shows() {
    let mut bench = Bench::open("waits");
    bench.ways.waits.set(true);
    bench.at(1.0);
    assert_eq!((bench.youtube.wake_at(), bench.ways.showing.get()), (None, Some(false)), "Spotify's page is showing");
    bench.state.nav.show_service(Service::YouTubeMusic);
    bench.at(2.0);
    assert_eq!((bench.youtube.wake_at(), bench.ways.showing.get()), (Some(2.0 + TEND_EVERY), Some(true)));
    bench.ways.waits.set(false);
    bench.at(3.0);
    assert_eq!(bench.youtube.wake_at(), None);
    // Nor is it seen on another surface, or in a window that is out of sight.
    bench.state.nav.show(Surface::Lyrics);
    bench.at(4.0);
    assert_eq!(bench.ways.showing.get(), Some(false));
    bench.state.nav.show(Surface::Library);
    bench.state.visible = false;
    bench.at(5.0);
    assert_eq!(bench.ways.showing.get(), Some(false));
}

#[test]
fn the_page_ends_with_the_window() {
    let mut bench = Bench::playing("ends");
    bench.youtube.close(&mut bench.state);
    assert_eq!(bench.told(), ["gone"]);
    assert!(bench.state.youtube.slot.is_none() && !bench.youtube.sounds() && bench.youtube.process().is_none());
}

// MARK: Tint's look

fn looks(told: &[String]) -> Vec<&str> {
    told.iter().map(String::as_str).filter(|told| told.starts_with("look") || told.starts_with("see")).collect()
}

#[test]
fn the_sheet_can_be_handed_in_with_the_script() {
    let sheet = include_str!("look.css");
    assert!(!sheet.contains(['`', '\\']) && !sheet.contains("${"));
    // One rule without the mark would change a site that is to stand as it is.
    let bare = sheet.split('}').filter_map(|rule| rule.split('{').next()).map(|names| names.split("*/").last().unwrap_or_default().trim());
    for names in bare.filter(|names| !names.is_empty()) {
        assert!(names.starts_with("html[tint-look"), "{names}");
    }
    // What must never be taken away.
    for kept in ["ytmusic-logo", "sign-in", "ytp-ad", "ytp-skip", "ad-slot"] {
        assert!(!sheet.split("*/").any(|part| part.split("/*").next().is_some_and(|rules| rules.contains(kept))), "{kept}");
    }
}

#[test]
fn whatever_opens_over_the_page_has_a_ground_in_the_sheet() {
    let sheet: String = include_str!("look.css").split("*/").map(|part| part.split("/*").next().unwrap_or_default()).collect();
    let rules: Vec<(&str, &str)> = sheet.split('}').filter_map(|rule| rule.split_once('{')).map(|(names, sets)| (names.trim(), sets)).collect();
    let page = rules.iter().find(|rule| rule.0 == "html[tint-look]").expect("the page's own rule").1;
    // The plate lets nothing through: a web view can't blur the window behind it.
    let plate = page.split(';').find_map(|set| set.trim().strip_prefix("--tint-plate:")).expect("a plate");
    assert!(!plate.contains("transparent") && !plate.contains("rgba"), "{plate}");
    let grounded: Vec<&str> = rules.iter().filter(|rule| rule.1.contains(" background: var(--tint-plate)")).map(|rule| rule.0).collect();
    for opens in [
        "#suggestion-list", "#contentWrapper > *", ".dropdown-content", "tp-yt-paper-dialog", "ytmusic-dialog", "ytmusic-multi-select-menu-bar",
        "tp-yt-paper-toast",
    ] {
        assert!(grounded.iter().any(|names| names.contains(opens)), "{opens} has no ground");
    }
    // The page's own colours are clear, and parts of what opens wear them too: in there each is the plate's.
    let inside = rules.iter().find(|rule| rule.0.contains("(ytmusic-popup-container, ytmusic-dialog")).expect("a rule for what opens").1;
    for colour in page.split(';').filter(|set| set.contains("transparent")).filter_map(|set| set.split(':').next()) {
        assert!(inside.contains(&format!("{}: var(--tint-plate)", colour.trim())), "{} is clear in what opens", colour.trim());
    }
    // The site shows both its kinds of hint at nine tenths, with the page's words in them.
    assert!(page.contains("--paper-tooltip-opacity: 1 !important"), "{page}");
    let hint = rules.iter().find(|rule| rule.0.contains(".ytTooltipContainerDefaultTooltipContent")).expect("a rule for a hint").1;
    assert!(hint.contains(" opacity: 1 !important"), "{hint}");
    // What the site opens pale has black words on it, and they would be black on the plate.
    let light = rules.iter().find(|rule| rule.0.contains("ytmusic-drop-files-dialog")).expect("a rule for what the site opens pale");
    assert!(light.1.contains(" color: var(--ytmusic-text-primary) !important"), "{}", light.1);
    for pale in ["ytmusic-modal-with-title-and-button-renderer", "yt-notification-action-renderer :is(#text", "yt-tooltip-renderer"] {
        assert!(light.0.contains(pale), "{pale} has black words on the plate");
    }
    // A browser leaves a pseudo-element inside ':is()' out without a word.
    for part in rules.iter().flat_map(|rule| rule.0.split('(').skip(1)) {
        assert!(!part.split(')').next().is_some_and(|inside| inside.contains("::")), "{part}");
    }
    // The bar's parts have names other things have as well: one rule for them without the bar's own name cut every suggestion short.
    for name in rules.iter().flat_map(|rule| rule.0.split([' ', ','])) {
        let part = ["left", "center", "right"].iter().any(|side| name.contains(&format!(".{side}-content")));
        assert!(!part || name.contains(".ytmusic-nav-bar"), "{name}");
    }
}

#[test]
fn the_site_stands_as_it_is_until_the_listener_asks_for_tints_look() {
    let mut bench = Bench::open("look-off");
    assert!(looks(&bench.told()).is_empty(), "the page is left alone");
    assert!(!tint_ui::youtube::dressed(&bench.state));
    bench.state.settings.youtube_original = false;
    bench.poll();
    let accent = format!("look {:.3} 0", f64::from(tint_ui::theme::accent_hex()));
    assert_eq!(looks(&bench.told()), ["see through true", accent.as_str()]);
    assert!(tint_ui::youtube::dressed(&bench.state));
    // Once is enough.
    bench.poll();
    assert!(looks(&bench.told()).is_empty());
    bench.state.settings.youtube_original = true;
    bench.poll();
    assert_eq!(looks(&bench.told()), ["see through false", "look -1.000 0"]);
}

#[test]
fn a_page_that_has_just_begun_is_told_again_and_a_sign_in_never() {
    let mut bench = Bench::new("look-again");
    bench.state.settings.youtube_original = false;
    bench.send(Intent::YouTube(Action::Open));
    bench.says(Event::Arrived("accounts.google.com".into()));
    bench.poll();
    assert!(looks(&bench.told()).is_empty());
    assert!(!tint_ui::youtube::dressed(&bench.state));
    bench.says(Event::Arrived("music.youtube.com".into()));
    bench.poll();
    assert_eq!(looks(&bench.told()).len(), 2);
    bench.says(Event::Said(json!({"document": "a1", "begun": true}).to_string()));
    bench.poll();
    assert!(looks(&bench.told()).iter().any(|told| told.starts_with("look")));
}

/// The site is a second old before Tint's look can go on it, and shows nothing until then.
#[test]
fn a_page_is_on_its_way_until_it_wears_tints_look() {
    for original in [false, true] {
        let mut bench = Bench::new(&format!("look-comes-{original}"));
        bench.state.settings.youtube_original = original;
        bench.send(Intent::YouTube(Action::Open));
        bench.says(Event::Arrived("accounts.google.com".into()));
        bench.poll();
        assert!(!bench.state.youtube.bare, "Google's page is never redrawn");
        for look in [json!({"document": "a1", "look": true, "place": 0}), json!({"document": "a2", "look": false})] {
            bench.says(Event::Arrived("music.youtube.com".into()));
            bench.poll();
            assert_eq!(bench.state.youtube.bare, !original);
            bench.says(Event::Said(look.to_string()));
            assert_eq!(bench.poll(), !original, "a view has something new to read");
            assert!(!bench.state.youtube.bare);
        }
    }
}

/// On a Mac the page from before is still there, and plays on under the strip that says so. Tint's bar isn't there then.
#[test]
fn a_page_left_there_by_a_reload_that_failed_has_its_own_bar() {
    let mut bench = Bench::playing("look-fails");
    bench.state.settings.youtube_original = false;
    to_the_site(&mut bench.state);
    bench.poll();
    bench.send(Intent::YouTube(Action::Reload));
    bench.told();
    bench.says(Event::Failed);
    assert!(bench.poll() && bench.youtube.sounds() && !tint_ui::youtube::dressed(&bench.state));
    assert_eq!(looks(&bench.told()), ["see through false", "look -1.000 0"]);
    bench.send(Intent::YouTube(Action::Reload));
    bench.poll();
    assert!(looks(&bench.told()).len() == 2 && tint_ui::youtube::dressed(&bench.state));
}

#[test]
fn a_site_that_has_changed_gets_its_own_look_and_its_own_bar_back() {
    let mut bench = Bench::playing("look-strange");
    bench.state.settings.youtube_original = false;
    to_the_site(&mut bench.state);
    bench.poll();
    bench.told();
    bench.says(Event::Said(json!({"document": "a1", "look": true, "place": 1}).to_string()));
    assert!(bench.poll());
    assert_eq!(bench.state.youtube.place, Some(tint_ui::youtube::Place::Explore));
    bench.says(Event::Said(json!({"document": "a1", "look": true, "place": -1}).to_string()));
    assert!(bench.poll());
    assert_eq!(bench.state.youtube.place, None);
    bench.says(Event::Said(json!({"document": "a1", "look": false}).to_string()));
    assert!(bench.poll());
    assert!(bench.state.youtube.strange && !tint_ui::youtube::dressed(&bench.state));
    assert_eq!(looks(&bench.told()), ["see through false"]);
    bench.says(Event::Said(json!({"document": "a1", "look": true, "place": 1}).to_string()));
    assert!(bench.poll());
    assert!(tint_ui::youtube::dressed(&bench.state));
    assert_eq!(looks(&bench.told()), ["see through true"]);
    bench.says(Event::Said(json!({"document": "a1", "look": false}).to_string()));
    assert!(bench.poll());
    // The next loading of it may be the site as it was.
    bench.says(Event::Arrived("music.youtube.com".into()));
    bench.poll();
    assert!(!bench.state.youtube.strange);
}

#[test]
fn the_queue_button_puts_the_songs_page_away_only_where_the_sites_bar_is_gone() {
    for (original, pressed) in [(true, 0), (false, 1)] {
        let mut bench = Bench::playing(&format!("look-queue-{original}"));
        bench.state.settings.youtube_original = original;
        to_the_site(&mut bench.state);
        bench.reports(json!({"page": true}));
        bench.poll();
        bench.told();
        bench.send(Intent::YouTube(Action::Queue));
        assert_eq!(bench.told().iter().filter(|told| told.starts_with("page")).count(), pressed);
    }
}

/// Everything round it grows on a large screen, and with the size the listener chose.
#[test]
fn the_page_is_as_large_as_the_interface_round_it() {
    use tint_ui::settings::Size;
    let mut bench = Bench::open("zoom");
    let zooms = |bench: &Bench| bench.told().into_iter().filter(|told| told.starts_with("zoom")).collect::<Vec<_>>();
    assert!(zooms(&bench).is_empty(), "in Standard it is as the site has it");
    bench.state.settings.size = Size::Large;
    bench.poll();
    bench.poll();
    let larger = Size::Large.scale().factor / Size::Standard.scale().factor;
    assert_eq!(zooms(&bench), [format!("zoom {larger:.3}")], "once");
    bench.state.settings.size = Size::Compact;
    bench.poll();
    assert_eq!(zooms(&bench), ["zoom 1.000"]);
}

#[test]
fn a_place_in_the_sidebar_is_pressed_in_the_sites_menu() {
    let mut bench = Bench::open("look-go");
    bench.send(Intent::YouTube(Action::Go(tint_ui::youtube::Place::Library)));
    assert_eq!(bench.told(), ["go 2.000 0"]);
    assert!(bench.state.nav.web_library());
}
