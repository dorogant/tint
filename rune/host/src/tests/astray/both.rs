//! Both services in one window: somebody who goes from Spotify to YouTube Music and back, in Tint, on the site's own page and
//! on a phone, while what each of them says is still on its way. In the end the one that was started last is heard, the other
//! is silent, and the bar says what is on.

use super::*;
use crate::account::Live;
use crate::lyrics::Words;
use crate::vault::tests::Folder;
use crate::youtube::{Event, Line, Page, Place, YouTube};
use serde_json::json;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use tint_ui::app::Backend;
use tint_ui::youtube::Action as Site;
use world::HERE;

const PLAYER: &str = "music.youtube.com";
const LASTS: f64 = 200.0;
/// How long a frame is here, and how long whatever is on its way gets before it is looked at what came of all.
const STEP: f64 = 0.05;
const REST: f64 = 8.0;

/// The song in the site's player.
#[derive(Clone, Copy)]
struct Disc {
    number: usize,
    seconds: f64,
    since: f64,
    runs: bool,
    ended: bool,
}

enum Told {
    Control(&'static str, f64, u64),
    /// By the web view itself, whatever the script thinks of it.
    Pause,
}

/// The site in its web view, with the script in its page (`page.js`). What it is told takes a moment to arrive, and so does
/// what it says.
struct Web {
    dice: Dice,
    now: f64,
    /// Windows' web view can't pause a page: its script does.
    windows: bool,
    line: Option<Arc<Line>>,
    says: VecDeque<(f64, Event)>,
    told: VecDeque<(f64, Told)>,
    /// The page on its way: when it comes, whose it is, and whether it plays by itself.
    coming: Option<(f64, &'static str, bool)>,
    /// When the last one came.
    came: f64,
    there: bool,
    pages: usize,
    yielded: bool,
    active: bool,
    turn: u64,
    disc: Option<Disc>,
    /// The song that is being fetched, and when it starts. Paused before that, it doesn't.
    next: Option<(f64, usize)>,
    halted: bool,
    reported: f64,
}

impl Web {
    fn new(seed: u64) -> Web {
        let mut dice = Dice::new(seed ^ 0xb07);
        let windows = dice.one_in(2);
        Web {
            windows, dice, now: 0.0, line: None, says: VecDeque::new(), told: VecDeque::new(), coming: None, came: 0.0, there: false, pages: 0,
            yielded: false, active: false, turn: 0, disc: None, next: None, halted: false, reported: 0.0,
        }
    }

    fn sounds(&self) -> bool {
        self.disc.is_some_and(|disc| disc.runs)
    }

    fn place(&self, disc: &Disc) -> f64 {
        disc.seconds + if disc.runs { self.now - disc.since } else { 0.0 }
    }

    fn soon(&mut self, from: f32, to: f32) -> f64 {
        self.now + f64::from(self.dice.between(from, to))
    }

    fn say(&mut self, event: Event) {
        let due = self.soon(0.0, 0.15);
        // It never says one thing before another that came first.
        let due = self.says.back().map_or(due, |(last, _)| due.max(*last));
        self.says.push_back((due, event));
    }

    fn said(&mut self, mut words: Value) {
        words["document"] = format!("d{}", self.pages).into();
        self.say(Event::Said(words.to_string()));
    }

    /// What the script makes of an event of the player's.
    fn report(&mut self, event: &str) {
        let Some(disc) = self.disc else { return };
        if self.yielded {
            return self.halts();
        }
        self.active |= event == "playing";
        if !self.active || (event == "timeupdate" && self.now - self.reported < 1.0) {
            return;
        }
        self.reported = self.now;
        self.said(json!({
            "turn": self.turn, "state": if disc.ended { "ended" } else if disc.runs { "playing" } else { "paused" },
            "id": format!("song{:07}", disc.number), "title": format!("Y{}", disc.number), "artist": "Singer",
            "seconds": self.place(&disc), "length": LASTS, "seeked": event == "seeked", "repeat": "NONE",
        }));
    }

    fn halts(&mut self) {
        let now = self.now;
        if let Some(disc) = self.disc.as_mut().filter(|disc| disc.runs) {
            (disc.seconds, disc.runs) = (disc.seconds + now - disc.since, false);
            self.report("pause");
        }
    }

    fn runs(&mut self) {
        let now = self.now;
        if let Some(disc) = self.disc.as_mut().filter(|disc| !disc.runs) {
            if std::mem::take(&mut disc.ended) {
                disc.seconds = 0.0;
                self.turn += 1;
            }
            (disc.since, disc.runs) = (now, true);
            self.report("playing");
        }
    }

    /// The song before this one stops at once, and this one is there in a moment.
    fn fetches(&mut self, number: usize) {
        self.halts();
        (self.next, self.halted) = (Some((self.soon(0.2, 1.5), number)), false);
    }

    fn passes(&mut self, now: f64) {
        self.now = now;
        if let Some((_, host, plays)) = self.coming.take_if(|(due, ..)| *due <= now) {
            self.leaves();
            self.came = now;
            self.pages += 1;
            self.there = host == PLAYER;
            self.say(Event::Arrived(host.into()));
            if self.there {
                self.said(json!({ "begun": true }));
                if plays {
                    self.next = Some((self.soon(0.3, 1.5), 500 + self.pages));
                }
            }
        }
        while let Some((_, told)) = self.told.pop_front_if(|(due, _)| *due <= now) {
            self.hears(told);
        }
        if let Some((_, number)) = self.next.take_if(|(due, _)| *due <= now) {
            self.turn += 1;
            let runs = self.yielded || !std::mem::take(&mut self.halted);
            self.disc = Some(Disc { number, seconds: 0.0, since: now, runs, ended: false });
            self.report("playing");
        }
        if let Some(disc) = self.disc.filter(|disc| disc.runs) {
            if self.place(&disc) < LASTS {
                self.report("timeupdate");
            } else {
                self.disc = Some(Disc { seconds: LASTS, runs: false, ended: true, ..disc });
                self.report("ended");
                self.next = Some((self.soon(0.3, 1.0), disc.number + 1));
            }
        }
        while let Some((_, event)) = self.says.pop_front_if(|(due, _)| *due <= now) {
            if let Some(line) = &self.line {
                line.say(event);
            }
        }
    }

    /// The page goes, and all it had on with it.
    fn leaves(&mut self) {
        (self.there, self.yielded, self.active, self.halted, self.turn, self.disc, self.next) = (false, false, false, false, 0, None, None);
    }

    fn hears(&mut self, told: Told) {
        let Some(disc) = self.disc.as_mut().filter(|_| self.there) else {
            // A page with nothing on it has a script as well.
            self.yielded |= self.there && matches!(told, Told::Control("yield", ..));
            return;
        };
        match told {
            Told::Pause => self.halts(),
            Told::Control("yield", ..) => {
                (self.yielded, self.active) = (true, false);
                self.halts();
            }
            Told::Control(..) if self.yielded => {}
            Told::Control("play", ..) => {
                self.halted = false;
                self.runs();
            }
            Told::Control("pause", ..) => {
                self.halted = self.next.is_some();
                self.halts();
            }
            Told::Control("seek", seconds, turn) if turn == self.turn => {
                (disc.seconds, disc.since) = (seconds, self.now);
                self.report("seeked");
            }
            Told::Control("next", _, turn) if turn == self.turn => {
                let next = disc.number + 1;
                self.fetches(next);
            }
            Told::Control("previous", _, turn) if turn == self.turn => {
                let last = disc.number.saturating_sub(1);
                self.fetches(last);
            }
            Told::Control(..) => {}
        }
    }

    /// Somebody presses something in the page, which may play again after that.
    fn touched(&mut self) {
        self.halted = false;
        if std::mem::take(&mut self.yielded) {
            self.said(json!({ "ready": true }));
        }
    }
}

struct Sheet(Rc<RefCell<Web>>);

impl Sheet {
    fn tells(&self, what: Told) {
        let mut web = self.0.borrow_mut();
        let due = web.soon(0.0, 0.1);
        let due = web.told.back().map_or(due, |(last, _)| due.max(*last));
        web.told.push_back((due, what));
    }
}

fn host_of(address: &str) -> &'static str {
    if address.contains("accounts.google") { "accounts.google.com" } else { PLAYER }
}

impl Page for Sheet {
    fn control(&self, action: &'static str, value: f64, turn: u64) {
        self.tells(Told::Control(action, value, turn));
    }
    fn pause(&self) {
        if !self.0.borrow().windows {
            self.tells(Told::Pause);
        }
        self.tells(Told::Control("pause", 0.0, 0));
    }
    fn go(&self, address: &str) {
        let mut web = self.0.borrow_mut();
        web.coming = Some((web.soon(0.2, 2.0), host_of(address), false));
    }
    fn stop(&self) {
        self.0.borrow_mut().coming = None;
    }
    fn reload(&self) {
        let mut web = self.0.borrow_mut();
        // On a song's own page the site plays it again by itself.
        web.coming = Some((web.soon(0.2, 2.0), PLAYER, web.disc.is_some()));
    }
    fn back(&self) {}
    fn clear(self: Box<Self>) -> Option<Box<dyn Page>> {
        self.0.borrow_mut().say(Event::Cleared);
        None
    }
}

impl Drop for Sheet {
    fn drop(&mut self) {
        let mut web = self.0.borrow_mut();
        web.leaves();
        web.coming = None;
        web.told.clear();
    }
}

/// Who was started last by somebody who meant to hear it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Wanted {
    Site,
    Spotify,
    Nobody,
    /// It isn't for this walk to say.
    Whatever,
}

struct Two {
    live: Live,
    state: State,
    world: Shared,
    web: Rc<RefCell<Web>>,
    dice: Dice,
    wanted: Wanted,
    /// When something was last done on a phone.
    called: f64,
    on_the_page: bool,
    /// For how long both have been heard on this computer, now and at the worst.
    together: (f64, f64),
    /// Outlives the walk, or its requests would have nowhere to go.
    _spotify: Spotify,
    /// What the site's side keeps, gone when the walk is.
    _folder: Folder,
}

impl Two {
    fn new(seed: u64) -> Two {
        let world = Arc::new(Mutex::new(World::new(seed)));
        let mut dice = Dice::new(seed);
        let mut state = State::default();
        state.settings.plays_here = !dice.one_in(4);
        if dice.one_in(3) {
            world.lock().unwrap().trouble = 0;
        }
        let web = Rc::new(RefCell::new(Web::new(seed)));
        note(format!("plays here {}, {} of 100 come to nothing, Windows {}", state.settings.plays_here, world.lock().unwrap().trouble, web.borrow().windows));
        let finder: Finder = if state.settings.plays_here { soloist(world.clone()) } else { Arc::new(|_, _, _| Err(Missing::Engine)) };
        let Host { spotify, session, state, .. } = Host::allowed(SCOPE, over(world.clone()), state, finder, Vault::default());
        let page = web.clone();
        let make = move |place: Place| {
            let mut web = page.borrow_mut();
            (web.line, web.says) = (Some(place.line), VecDeque::new());
            web.coming = Some((web.soon(0.2, 2.0), host_of(&place.address), false));
            Some(Box::new(Sheet(page.clone())) as Box<dyn Page>)
        };
        let folder = Folder::new(&format!("both-{seed}"));
        let youtube = YouTube::with(folder.vault(), Box::new(make), Box::new(|_| {}));
        let port = spotify.port;
        let company = move |wake: &Waker| (Covers::new(Pictures::default, wake.clone()), Words::new(Source::local(port), wake.clone()));
        let live = Live::over(session, Vault::default(), waker().0).beside(youtube, Box::new(company));
        let (wanted, together) = (Wanted::Whatever, (0.0, 0.0));
        let mut two = Two { live, state, world, web, dice, wanted, called: 0.0, on_the_page: false, together, _spotify: spotify, _folder: folder };
        two.live.start(&mut two.state, Arc::new(|| {}));
        two
    }

    fn passes(&mut self, seconds: f64) {
        let end = self.state.now + seconds;
        while self.state.now < end {
            self.state.now += STEP;
            self.world.lock().unwrap().passes(self.state.now);
            self.web.borrow_mut().passes(self.state.now);
            self.live.poll(&mut self.state);
            let both = self.web.borrow().sounds() && self.here().is_some();
            self.together.0 = if both { self.together.0 + STEP } else { 0.0 };
            self.together.1 = self.together.0.max(self.together.1);
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// The song Spotify plays on this computer.
    fn here(&self) -> Option<usize> {
        self.world.lock().unwrap().on().filter(|(_, runs, _, device)| *runs && *device == HERE).map(|(song, ..)| song)
    }

    fn send(&mut self, intent: Intent) {
        note(format!("{:.1}: {intent:?}", self.state.now).replace("0000", ""));
        self.live.send(&mut self.state, intent);
    }

    /// Whether what is pressed in the page now is the last word. Not in one that goes at once, or came just now and may have
    /// to be told that Spotify has the sound; and what a phone starts takes a moment to be heard of.
    fn counts(&self) -> bool {
        let web = self.web.borrow();
        web.coming.is_none() && web.now - web.came > 0.5 && web.now - self.called > 1.0
    }

    /// Something the listener does, or the phone, or the page by itself.
    fn act(&mut self) {
        let what = self.dice.below(26);
        let on_the_page = matches!(what, 13..=20);
        if std::mem::replace(&mut self.on_the_page, on_the_page) != on_the_page {
            // From Tint's bar into the page and back takes a hand longer than it takes either to hear of the other.
            self.passes(0.2);
        }
        let on = self.world.lock().unwrap().on();
        let (service, sounding) = (self.state.player.service, matches!(self.state.player.transport.playback, Playback::Playing | Playback::Loading));
        let (site, here) = (self.web.borrow().sounds(), self.here().is_some());
        // What the bar says and what is heard may differ for a moment, and a press goes by the bar.
        let agrees = sounding == if service == Service::YouTubeMusic { site } else { on.is_some_and(|(_, runs, ..)| runs) };
        // Spotify has a player to play on that takes commands.
        let able = if self.state.settings.plays_here {
            self.live.at_rest()
        } else {
            on.is_some_and(|(.., device)| device != "tv") && self.world.lock().unwrap().trouble == 0
        };
        // The song that was played last is shown with nothing left at Spotify to go on with.
        let paused = on.is_some() && self.state.player.transport.playback == Playback::Paused;
        let sure = |wanted, so| if so { wanted } else { Wanted::Whatever };
        let number = self.dice.below(200);
        self.wanted = match what {
            0..3 => {
                let context = format!("spotify:album:{}", id(&format!("L{}", self.dice.below(8))));
                self.send(Intent::Play(Play::Context { uri: context, shuffled: false }));
                sure(Wanted::Spotify, able)
            }
            3 => {
                self.send(Intent::Play(Play::Track(tune(&song_at(number)))));
                sure(Wanted::Spotify, able)
            }
            4..9 => {
                let starts = if service == Service::YouTubeMusic { Wanted::Site } else { sure(Wanted::Spotify, able && paused) };
                self.send(Intent::Transport(Command::TogglePlayPause));
                // Spotify paused while the site fetches a song: that one was asked for. And a page that comes plays by itself.
                let comes = self.web.borrow().coming.is_some() || service == Service::Spotify && sounding && self.web.borrow().next.is_some();
                let heard = self.state.now - self.called > 1.0;
                sure(if sounding { Wanted::Nobody } else { starts }, agrees && !(site && here) && !comes && heard)
            }
            9 | 10 => {
                let command = self.dice.of(&[Command::Next, Command::Previous]);
                self.send(Intent::Transport(command));
                Wanted::Whatever
            }
            11 => {
                let generation = self.state.player.generation;
                let position_ms = f64::from(self.dice.between(0.0, 199_000.0));
                self.send(Intent::Seek { generation, position_ms });
                // From near its end it may be over before this is looked at.
                sure(self.wanted, position_ms < 150_000.0)
            }
            12 => {
                let level = self.dice.between(0.1, 1.0);
                self.send(Intent::Volume(level));
                self.wanted
            }
            13..18 if self.web.borrow().there => {
                note(format!("{:.1}: Y{number} is pressed on the site", self.state.now));
                let mut web = self.web.borrow_mut();
                web.touched();
                web.fetches(number);
                drop(web);
                sure(Wanted::Site, self.counts())
            }
            18 | 19 if self.web.borrow().disc.is_some() => {
                note(format!("{:.1}: the site's own button is pressed", self.state.now));
                let mut web = self.web.borrow_mut();
                web.touched();
                if site { web.halts() } else { web.runs() }
                let fetches = web.next.is_some();
                drop(web);
                sure(if site { Wanted::Nobody } else { Wanted::Site }, !(site && here) && !fetches && self.counts())
            }
            20 => {
                note(format!("{:.1}: the page is touched", self.state.now));
                let mut web = self.web.borrow_mut();
                web.touched();
                // One that is loading a song by itself may play it after that.
                sure(self.wanted, web.next.is_none() && web.coming.is_none())
            }
            21 => {
                let what = self.world.lock().unwrap().elsewhere();
                self.called = self.state.now;
                note(format!("{:.1}: {what}", self.state.now));
                Wanted::Whatever
            }
            22 if self.state.settings.plays_here => {
                self.passes(4.0);
                let what = self.world.lock().unwrap().comes_here();
                self.called = self.state.now;
                note(format!("{:.1}: {what}", self.state.now));
                // A start within three seconds of the site's is taken for one that was on its way before that.
                let late = self.web.borrow().disc.is_some_and(|disc| disc.runs && self.state.now - disc.since < 3.2);
                sure(Wanted::Spotify, able && !late)
            }
            23 if self.web.borrow().there => {
                self.send(Intent::YouTube(Site::Reload));
                Wanted::Whatever
            }
            24 if self.dice.one_in(3) => {
                note(format!("{:.1}: the page dies", self.state.now));
                let mut web = self.web.borrow_mut();
                web.leaves();
                web.say(Event::Died);
                Wanted::Whatever
            }
            25 if self.dice.one_in(3) => {
                let action = self.dice.of(&[Site::SignIn, Site::Leave, Site::SignOut]);
                self.send(Intent::YouTube(action));
                Wanted::Whatever
            }
            _ => {
                if self.state.youtube.stage != tint_ui::youtube::Stage::Ready {
                    self.send(Intent::YouTube(Site::Open));
                }
                self.wanted
            }
        };
    }

    /// Nothing is on its way any more, wherever it was going.
    fn settles(&mut self) {
        // Spotify is well for as long, and whoever was asked to wait has waited.
        let (trouble, busy) = {
            let mut world = self.world.lock().unwrap();
            (std::mem::take(&mut world.trouble), world.busy)
        };
        std::thread::sleep(busy.saturating_duration_since(Instant::now()));
        // A look that came to nothing is followed by another.
        let until = self.state.now + if trouble > 0 { REST + 15.0 } else { REST };
        let (mut still, deadline) = (0.0, Instant::now() + Duration::from_secs(60));
        // What plays elsewhere is looked at every few seconds, so it never rests for much longer than this.
        while still < 4.0 || self.state.now < until {
            self.passes(STEP);
            still = if self.live.at_rest() { still + STEP } else { 0.0 };
            assert!(Instant::now() < deadline, "never settled");
        }
        self.world.lock().unwrap().trouble = trouble;
    }

    /// What is heard and shown now, where that isn't as it should be.
    fn odd(&self) -> Vec<String> {
        let (web, world, player) = (self.web.borrow(), self.world.lock().unwrap(), &self.state.player);
        let (site, on) = (web.sounds(), world.on());
        let here = on.is_some_and(|(_, runs, _, device)| runs && device == HERE);
        let mut odd = Vec::new();
        if site && here {
            odd.push("both are heard".to_owned());
        }
        match self.wanted {
            Wanted::Site if !site => odd.push("the site was started last, and is silent".into()),
            Wanted::Spotify if !on.is_some_and(|(_, runs, ..)| runs) => odd.push("Spotify was started last, and is silent".into()),
            Wanted::Spotify if site => odd.push("Spotify was started last, and the site is heard".into()),
            Wanted::Nobody if site || here => odd.push(format!("it was paused, and {} is heard", if site { "the site" } else { "Spotify" })),
            _ => {}
        }
        let shown = player.track.as_ref().map(|track| track.name.clone());
        let playing = player.transport.playback == Playback::Playing;
        if site {
            let disc = web.disc.unwrap();
            let (at, is) = (player.position_ms(self.state.now) / 1000.0, web.place(&disc));
            if player.service != Service::YouTubeMusic || shown != Some(format!("Y{}", disc.number)) || !playing || (at - is).abs() > 1.5 {
                odd.push(format!("the site plays Y{} at {is:.1}, and the bar has {shown:?} of {:?}, {:?} at {at:.1}", disc.number, player.service, player.transport.playback));
            }
        } else if player.service == Service::YouTubeMusic {
            if player.transport.playback != Playback::Paused {
                odd.push(format!("the site is silent, and the bar has {shown:?}, {:?}", player.transport.playback));
            }
        } else {
            odd.extend(bar(&self.state, &world));
        }
        odd
    }
}

fn walk(seed: u64, steps: usize) {
    BEGAN.set(Some(Instant::now()));
    let mut two = Two::new(seed);
    two.settles();
    two.send(Intent::YouTube(Site::Open));
    for step in 1..=steps {
        two.act();
        let moment = two.dice.of(&[0.0, 0.05, 0.3, 1.0, 3.0]);
        two.passes(moment);
        if step % 5 == 0 {
            note(format!("{:.1}: it settles, {:?}", two.state.now, two.wanted));
            two.settles();
            let odd = two.odd();
            assert!(odd.is_empty(), "{odd:#?}");
            assert!(two.together.1 < 1.5, "both were heard for {:.1} seconds", two.together.1);
        }
    }
}

#[test]
fn whichever_was_started_last_is_heard_and_the_other_is_silent() {
    through(0..4, 40, walk);
}
