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

    fn reload(&self) {
        self.told.borrow_mut().push("reload".into());
    }

    fn back(&self) {
        self.told.borrow_mut().push("back".into());
    }

    fn see_through(&self, on: bool) {
        self.told.borrow_mut().push(format!("see through {on}"));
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
    browsed: Told,
    ways: Rc<Ways>,
    folder: PathBuf,
}

impl Drop for Bench {
    fn drop(&mut self) {
        // A save still on its way would bring the folder back.
        self.youtube.vault.flush();
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

impl Bench {
    fn new(name: &str) -> Bench {
        let folder = std::env::temp_dir().join(format!("tint-rune-youtube-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        Bench::over(folder)
    }

    fn over(folder: PathBuf) -> Bench {
        let (told, browsed) = (Told::default(), Told::default());
        let line: Rc<RefCell<Option<Arc<Line>>>> = Rc::default();
        let ways: Rc<Ways> = Rc::default();
        let make = {
            let (told, line, ways) = (told.clone(), line.clone(), ways.clone());
            Box::new(move |place: Place| {
                assert!(place.folder.ends_with(FOLDER));
                *line.borrow_mut() = Some(place.line);
                Some(Box::new(Fake { told: told.clone(), ways: ways.clone() }) as Box<dyn Page>)
            })
        };
        let opened = browsed.clone();
        let mut youtube = YouTube::with(Vault::at(folder.clone()), make, Box::new(move |url| opened.borrow_mut().push(url.into())));
        youtube.start(Arc::new(|| {}));
        Bench { youtube, state: State::default(), told, line, browsed, ways, folder }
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
            "art": "", "seconds": 10.0, "length": 240.0, "seeked": false, "repeat": "NONE", "like": "INDIFFERENT", "volume": 1.0,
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
    assert_eq!(bench.state.youtube.host, None);
    bench.says(Event::Arrived("accounts.google.com".into()));
    bench.says(Event::CanGoBack(true));
    assert!(bench.poll());
    assert_eq!((bench.state.youtube.stage, bench.state.youtube.host.as_deref(), bench.state.youtube.can_go_back), (Stage::Ready, Some("accounts.google.com"), true));
    assert!(!bench.poll(), "nothing new");
    // One web view for the life of the window, wherever the listener goes meanwhile.
    let slot = bench.state.youtube.slot.clone();
    bench.send(Intent::Show { service: Service::Spotify, route: Route::Home });
    bench.send(shown());
    bench.send(Intent::YouTube(Action::Open));
    assert!(bench.state.youtube.slot == slot && bench.told().is_empty());

    bench.youtube.vault.flush();
    let mut next = Bench::over(bench.folder.clone());
    next.send(shown());
    assert_eq!(next.state.youtube.stage, Stage::Loading);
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
    assert_eq!((track.name.as_str(), track.uri.as_str()), ("Other", "ytmusic:player"));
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
        (Command::Next, "next 0.000 1"),
        (Command::Previous, "seek 0.000 1"),
        (Command::Previous, "previous 0.000 1"),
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
    // It sounds when the page says so, and not when it is asked to.
    bench.send(Intent::Transport(Command::TogglePlayPause));
    assert_eq!((bench.told(), bench.playback()), (vec!["play 0.000 1".to_owned()], Playback::Paused));
    bench.reports(json!({ "seconds": 12.5 }));
    assert!(bench.poll() && bench.playback() == Playback::Playing);
    bench.send(Intent::Transport(Command::Resume));
    assert!(bench.told().is_empty(), "it plays already");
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
    // A slider that follows what Tint sets is Tint's own level, in its coarser steps.
    bench.send(Intent::Volume(0.3));
    bench.told();
    bench.reports(json!({ "turn": 2, "volume": 0.0 }));
    assert!(!bench.poll() && bench.state.player.volume == 0.3);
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
    bench.youtube.vault.flush();
    let mut next = Bench::over(bench.folder.clone());
    next.send(shown());
    assert_eq!(next.state.youtube.stage, Stage::Unopened, "it doesn't come back by itself");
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
    bench.send(Intent::YouTube(Action::Browser));
    assert_eq!(*bench.browsed.borrow(), [address::WEBVIEW2, address::HOME]);
    bench.send(Intent::YouTube(Action::Open));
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
}

#[test]
fn asking_for_the_queue_shows_it_and_never_puts_it_away() {
    let mut bench = Bench::playing("queue");
    bench.told();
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

#[test]
fn a_place_in_the_sidebar_is_pressed_in_the_sites_menu() {
    let mut bench = Bench::open("look-go");
    bench.told();
    bench.send(Intent::YouTube(Action::Go(tint_ui::youtube::Place::Library)));
    assert_eq!(bench.told(), ["go 2.000 0"]);
    assert!(bench.state.nav.web_library());
}
