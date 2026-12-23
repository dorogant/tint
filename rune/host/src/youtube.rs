//! YouTube Music: the site itself, in a web view the system has (`YouTubePlayback`
//! on the Mac).
//!
//! The site plays its own music. This keeps its page from when the listener first
//! opens it until the window goes, hears what the page's player says through the
//! script in `youtube/page.js`, and presses the page's buttons from Tint's bar.
//! Nothing is downloaded and no browser's sign-in is read: the listener signs in on
//! Google's own page, and what the site keeps stays in a store of this app's.
//!
//! Which service has the sound is the window's to settle (`account`): it looks at
//! `sounds` after every call here, and has Spotify step aside or come back.

#[path = "youtube/address.rs"]
mod address;
#[path = "youtube/report.rs"]
mod report;
#[cfg(target_os = "macos")]
#[path = "youtube/mac.rs"]
pub mod system;
#[cfg(windows)]
#[path = "youtube/windows.rs"]
pub mod system;
#[cfg(test)]
#[path = "youtube/tests.rs"]
mod tests;

use crate::vault::Vault;
pub use report::UNNAMED;
use report::{Report, Said, Sounding};
use rune::{NativeView, Waker};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tint_ui::app::{Intent, State};
use tint_ui::model::Lyrics;
use tint_ui::navigation::{Service, Surface};
use tint_ui::player::Clock;
use tint_ui::transport::{Command, Playback, Transport};
use tint_ui::youtube::{Action, Stage};

/// The script that runs in the site's page.
/// With the sheet of Tint's look, which has no backtick and no backslash in it (a test says so).
const SCRIPT: &str = concat!("(look => {", include_str!("youtube/page.js"), "})(`", include_str!("youtube/look.css"), "`);");

const KEPT: &str = "youtube.json";
/// What the site keeps, on a system that asks where to put it.
const FOLDER: &str = "YouTube";

/// How far the page may run from Tint's clock before Tint is corrected. The page
/// reports once a second and each correction starts the progress bar's and the
/// lyrics' clocks anew, so a song playing evenly sends none.
const DRIFT_MS: f64 = 400.0;

/// How long a pause or a seek shown ahead of the page stands against what the page
/// says. Past this, the page didn't do it.
const AHEAD: f64 = 1.0;

/// A volume slider of the site's shows whole steps of five in a hundred. A place
/// within one of Tint's own level is that level read back, and not a new choice.
const SLIDER_STEP: f64 = 0.026;

/// `Event::Key` for F11, which has no letter.
const FULL_SCREEN: char = '\u{11}';

/// Between looks at a page that is waiting for its place in the window.
const TEND_EVERY: f64 = 0.05;

/// What the web view and the script in it have to say.
#[derive(Debug, PartialEq)]
pub enum Event {
    /// The script's words, as JSON.
    Said(String),
    /// A page of this host has begun to show, and the one before it is gone.
    Arrived(String),
    /// The page asked for couldn't be loaded. The one before it stays.
    Failed,
    /// The process that ran the page has ended, and the page with it.
    Died,
    CanGoBack(bool),
    /// This computer has no web view. Windows', which is a download of its own.
    #[cfg_attr(not(windows), allow(dead_code))]
    Missing,
    /// A link that leaves the site.
    Outside(String),
    /// One of the window's own keys, pressed while Windows' web view had the
    /// keyboard. On the Mac those reach the window by themselves.
    #[cfg_attr(not(windows), allow(dead_code))]
    Key(char),
    /// Everything the site kept here is gone.
    Cleared,
}

/// Where a web view leaves what it has to say, in order, until the next `poll`.
/// Every web view has one of its own, so nothing said by one that is gone is
/// taken for the next one's. A system may call in from any of its threads.
pub struct Line {
    said: Mutex<VecDeque<Event>>,
    wake: Waker,
}

impl Line {
    fn new(wake: Waker) -> Arc<Line> {
        Arc::new(Line { said: Mutex::default(), wake })
    }

    pub fn say(&self, event: Event) {
        self.said.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).push_back(event);
        (self.wake)();
    }

    fn next(&self) -> Option<Event> {
        self.said.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).pop_front()
    }
}

/// What the page is to be told of its volume while the equalizer plays its sound instead, on Windows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Order {
    /// The share of its volume it is to play at.
    pub share: f64,
    /// It says when that is so, under this number. 0 when nobody waits for it.
    pub question: u32,
}

/// The site in a web view of this system's. Dropping it ends the page and its sound.
pub trait Page {
    /// Asks the script for something. It does nothing unless the site's own page
    /// is the one showing. `turn` is the song it is meant for.
    fn control(&self, action: &'static str, value: f64, turn: u64);
    fn pause(&self);
    /// The page again, or the site's first page when none has loaded yet.
    fn reload(&self);
    fn back(&self);
    /// Shows Tint's window through whatever the page leaves bare, where the system can do that.
    fn see_through(&self, _on: bool) {}
    /// The browser that runs the page, where the system says. Its sound comes from one it
    /// has started, so a listener has to take in all of those as well. The Mac's web view
    /// has helpers and doesn't say which one plays.
    fn process(&self) -> Option<u32> {
        None
    }
    /// Called at every poll. `showing`: the listener is on the site's page.
    /// True while it waits for its place in the window.
    fn tend(&mut self, _showing: bool) -> bool {
        false
    }
    /// Ends the page, removes all the site has kept, and then says `Cleared`. What
    /// it gives back has to be kept until then: Windows' web view does the removing.
    fn clear(self: Box<Self>) -> Option<Box<dyn Page>>;
}

/// What a page is made with.
pub struct Place {
    pub slot: NativeView,
    /// Its own folder, for Windows. The Mac has a place for what a site keeps.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub folder: PathBuf,
    pub line: Arc<Line>,
}

pub type Make = Box<dyn Fn(Place) -> Option<Box<dyn Page>>>;

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    /// The listener has brought the site into Tint, so its page opens with the site on it.
    opened: bool,
}

/// How loud a page has to play for Tint's volume: 60 dB from one end of the slider
/// to the other, as for Spotify.
fn amplitude(level: f32) -> f64 {
    if level <= 0.0 { 0.0 } else { (1000f64.powf(f64::from(level)) - 1.0) / 999.0 }
}

fn level(amplitude: f64) -> f32 {
    ((1.0 + 999.0 * amplitude.clamp(0.0, 1.0)).ln() / 1000f64.ln()) as f32
}

fn ours(uri: &str) -> bool {
    uri.starts_with("ytmusic:")
}

fn to_the_site(state: &mut State) {
    state.nav.show(Surface::Library);
    state.nav.show_service(Service::YouTubeMusic);
}

fn put<T: PartialEq>(place: &mut T, value: T) -> bool {
    let changed = *place != value;
    if changed {
        *place = value;
    }
    changed
}

/// A web view the listener has signed out of, until all that the site kept is gone.
struct Clearing {
    line: Arc<Line>,
    /// Where it is the page that removes it.
    _page: Option<Box<dyn Page>>,
}

struct Site {
    page: Box<dyn Page>,
    line: Arc<Line>,
    /// The loading of the page that is heard, by the name its script made up.
    document: Option<String>,
    /// The ones before it. A report of theirs may still come in after they are gone.
    past: VecDeque<String>,
    /// Another service has the sound. The page keeps quiet until the listener
    /// presses something in it, or the next video would start by itself over Spotify.
    quiet: bool,
    /// Where the site's own volume slider was at the last report.
    slider: Option<f64>,
    /// What this loading of the page was last told of Tint's look (`look`).
    look: Option<f64>,
    /// What this loading of the page was last told of its volume (`hush`).
    order: Option<Order>,
    /// The equalizer has had this page. One that Back brings out again may still be turned down.
    shaped: bool,
    /// Tint's window shows through what the page leaves bare.
    clear: bool,
}

impl Site {
    fn see_through(&mut self, on: bool) {
        if self.clear != on {
            self.clear = on;
            self.page.see_through(on);
        }
    }

    fn forget_document(&mut self) {
        self.quiet = false;
        self.slider = None;
        if let Some(document) = self.document.take() {
            self.past.push_back(document);
            // A sign-in goes through a handful of pages.
            if self.past.len() > 16 {
                self.past.pop_front();
            }
        }
    }

    /// Whether a report from this loading of the page is about the page there is.
    fn hears(&mut self, document: &str) -> bool {
        if self.document.as_deref() == Some(document) {
            return true;
        }
        if self.past.iter().any(|past| past == document) {
            return false;
        }
        let quiet = self.quiet;
        self.forget_document();
        self.quiet = quiet;
        self.document = Some(document.to_owned());
        true
    }
}

/// What Tint has shown before the page said it was so.
#[derive(Clone, Copy, PartialEq)]
enum Ahead {
    Pause,
    Seek,
}

/// The song the page plays, or has paused.
struct Song {
    report: Report,
    /// There is something in `report` the player doesn't show yet.
    news: bool,
    fresh: bool,
    seeked: bool,
    /// The listener has moved the site's own volume here.
    slid: Option<f64>,
    ahead: Option<(Ahead, f64)>,
}

pub struct YouTube {
    vault: Vault,
    wake: Option<Waker>,
    make: Make,
    /// Opens an address in the listener's own browser. Called on the interface's
    /// thread, which it must not keep.
    browse: Box<dyn Fn(&str)>,
    opened: bool,
    site: Option<Site>,
    clearing: Option<Clearing>,
    /// The site has the sound as long as there is one.
    song: Option<Song>,
    /// Tint's volume as the page was last told it.
    told: Option<f32>,
    hushed: Option<(u32, bool)>,
    tend_at: Option<f64>,
}

impl YouTube {
    pub fn new(vault: Vault, browse: Box<dyn Fn(&str)>) -> YouTube {
        YouTube::with(vault, Box::new(system::make), browse)
    }

    pub fn with(vault: Vault, make: Make, browse: Box<dyn Fn(&str)>) -> YouTube {
        let opened = vault.load::<Kept>(KEPT).unwrap_or_default().opened;
        YouTube { vault, wake: None, make, browse, opened, site: None, clearing: None, song: None, told: None, hushed: None, tend_at: None }
    }

    pub fn start(&mut self, wake: Waker) {
        self.wake = Some(wake);
    }

    /// The site has the sound: a song of its plays, or was the last to play and is paused.
    pub fn sounds(&self) -> bool {
        self.song.is_some()
    }

    /// The process behind the page, for whoever listens to it (see `Page`).
    pub fn process(&self) -> Option<u32> {
        self.site.as_ref()?.page.process()
    }

    /// What sounds is an advertisement, and none of the song that the page names.
    pub fn advert(&self) -> bool {
        self.song.as_ref().is_some_and(|song| song.report.advert)
    }

    pub fn wake_at(&self) -> Option<f64> {
        self.tend_at
    }

    // MARK: The page

    fn remember(&mut self, opened: bool) {
        if self.opened != opened {
            self.opened = opened;
            self.vault.save_later(KEPT, &Kept { opened });
        }
    }

    fn open(&mut self, state: &mut State) {
        if self.site.is_some() || self.clearing.is_some() {
            return;
        }
        let (Some(wake), Some(folder)) = (self.wake.clone(), self.vault.path(FOLDER)) else {
            // A window that keeps nothing has nowhere for a sign-in.
            state.youtube.stage = Stage::Failed;
            return;
        };
        self.remember(true);
        let slot = state.youtube.slot.get_or_insert_with(NativeView::new).clone();
        let line = Line::new(wake.clone());
        let page = (self.make)(Place { slot, folder, line: line.clone() });
        state.youtube.stage = if page.is_some() { Stage::Loading } else { Stage::Failed };
        self.site = page.map(|page| Site { page, line, document: None, past: VecDeque::new(), quiet: false, slider: None, look: None, order: None, shaped: false, clear: false });
        // The page may have to be looked after from here on, and the time of the
        // next poll was settled before this was asked for.
        wake();
    }

    fn sign_out(&mut self, state: &mut State) {
        self.remember(false);
        self.song = None;
        state.youtube = Default::default();
        if let Some(site) = self.site.take() {
            state.youtube.stage = Stage::Clearing;
            self.clearing = Some(Clearing { line: site.line, _page: site.page.clear() });
        }
    }

    /// The page goes with the window, and its sound with it.
    pub fn close(&mut self, state: &mut State) {
        self.song = None;
        self.site = None;
        self.clearing = None;
        self.tend_at = None;
        state.youtube = Default::default();
    }

    /// Spotify has the sound now.
    pub fn stop(&mut self) {
        self.song = None;
        if let Some(site) = &mut self.site {
            site.quiet = true;
            site.page.control("yield", 0.0, 0);
            site.page.pause();
        }
    }

    // MARK: Hearing

    /// Takes in what the page has said since the last poll. True when a view has
    /// something new to show of the page; its song is for `show`.
    pub fn hear(&mut self, state: &mut State) -> bool {
        let mut changed = false;
        while let Some(event) = self.clearing.as_ref().and_then(|clearing| clearing.line.next()) {
            if event == Event::Cleared {
                self.clearing = None;
                state.youtube.stage = Stage::Unopened;
                changed = true;
            }
        }
        while let Some(event) = self.site.as_ref().and_then(|site| site.line.next()) {
            changed |= self.heard(state, event);
        }
        self.dress(state);
        let showing = state.visible && state.nav.web_library();
        let waiting = self.site.as_mut().is_some_and(|site| site.page.tend(showing));
        self.tend_at = (waiting && showing).then_some(state.now + TEND_EVERY);
        changed
    }

    fn heard(&mut self, state: &mut State, event: Event) -> bool {
        let Some(site) = &mut self.site else { return false };
        let shown = &mut state.youtube;
        match event {
            Event::Said(text) => return self.said(state, &text),
            Event::Arrived(host) => {
                site.forget_document();
                self.song = None;
                (site.look, site.order) = (None, None);
                // A sign-in is Google's own page, and black on nothing can't be read.
                site.see_through(!state.settings.youtube_original && host == address::PLAYER);
                (shown.strange, shown.place, shown.advert) = (false, None, false);
                shown.host = Some(host);
                shown.stage = Stage::Ready;
            }
            Event::Failed => shown.stage = Stage::Failed,
            Event::Died => {
                site.forget_document();
                self.song = None;
                shown.host = None;
                shown.stage = Stage::Failed;
            }
            Event::CanGoBack(can) => return put(&mut shown.can_go_back, can),
            Event::Missing => {
                self.site = None;
                self.song = None;
                *shown = Default::default();
                shown.stage = Stage::NoWebView;
            }
            Event::Outside(url) => {
                (self.browse)(&url);
                return false;
            }
            // As the window's own menus answer the same keys (`tint_ui::menus`).
            Event::Key(key @ ('1' | '2')) => {
                state.nav.show(Surface::Library);
                state.nav.show_service(if key == '1' { Service::Spotify } else { Service::YouTubeMusic });
            }
            Event::Key(FULL_SCREEN) => state.full_screen_asked = true,
            Event::Key(key @ ('3' | '4')) => state.nav.show(if key == '3' { Surface::NowPlaying } else { Surface::Lyrics }),
            Event::Key(key) => {
                match key {
                    '[' => site.page.back(),
                    'f' => site.page.control("search", 0.0, 0),
                    'u' => {
                        if let Some(song) = self.song.as_ref().filter(|song| !song.report.open) {
                            site.page.control("page", 0.0, song.report.turn);
                        }
                    }
                    _ => {}
                }
                return false;
            }
            Event::Cleared => return false,
        }
        true
    }

    /// Has the page wear Tint's look or the site's own, as the settings have it now.
    fn dress(&mut self, state: &State) {
        let Some(site) = &mut self.site else { return };
        let ours = !state.settings.youtube_original;
        let look = if ours { f64::from(tint_ui::theme::accent_hex()) } else { -1.0 };
        // A listener who never asked for it has the site's page left alone.
        let bare = !ours && site.look.is_none_or(|before| before < 0.0);
        if !bare && state.youtube.host.as_deref() == Some(address::PLAYER) && site.look != Some(look) {
            if site.look.is_none_or(|before| (before < 0.0) == ours) {
                site.see_through(ours);
            }
            site.look = Some(look);
            site.page.control("look", look, 0);
        }
    }

    fn said(&mut self, state: &mut State, text: &str) -> bool {
        let Some(site) = &mut self.site else { return false };
        let report = match report::read(text) {
            Some(Said::Report(report)) => report,
            Some(Said::Ready { document }) => {
                if site.hears(&document) {
                    site.quiet = false;
                }
                return false;
            }
            Some(Said::Begun) => {
                // Told before there was a script to hear it, it hasn't heard it.
                (site.look, site.order) = (None, None);
                return false;
            }
            Some(Said::Hushed { document, question, turned }) => {
                if !site.past.contains(&document) {
                    self.hushed = Some((question, turned));
                }
                return false;
            }
            Some(Said::Look { document, on }) => {
                if site.past.contains(&document) || state.settings.youtube_original {
                    return false;
                }
                if on.is_none() {
                    site.see_through(false);
                }
                return put(&mut state.youtube.strange, on.is_none()) | put(&mut state.youtube.place, on.flatten());
            }
            None => return false,
        };
        if !site.hears(&report.document) || site.quiet {
            return false;
        }
        let before = self.song.take().filter(|song| song.report.document == report.document);
        let slid = report.slider.filter(|slider| site.slider.is_some_and(|before| before != *slider));
        site.slider = report.slider.or(site.slider);
        self.song = match before {
            // A page takes the sound by playing, not by having something it could play.
            None if report.state != Sounding::Playing => None,
            None => Some(Song { seeked: false, news: true, fresh: true, slid: None, ahead: None, report }),
            Some(song) if report.turn < song.report.turn => Some(song),
            Some(song) => Some(Song {
                news: true,
                fresh: song.fresh || report.turn > song.report.turn,
                seeked: song.seeked || report.seeked,
                slid: slid.or(song.slid),
                ahead: song.ahead.filter(|_| report.turn == song.report.turn),
                report,
            }),
        };
        false
    }

    /// Writes the page's song on the player. True when a view has something new to read.
    pub fn show(&mut self, state: &mut State) -> bool {
        let Some(song) = self.song.as_mut().filter(|song| song.news) else { return false };
        let now = state.now;
        let report = &song.report;
        let player = &mut state.player;
        song.news = false;
        let fresh = std::mem::take(&mut song.fresh);
        let seeked = std::mem::take(&mut song.seeked);
        let mut changed = fresh | put(&mut state.youtube.advert, report.advert);
        if fresh {
            player.generation += 1;
            player.lyrics = Lyrics::None;
            if player.service != Service::YouTubeMusic {
                player.service = Service::YouTubeMusic;
                player.notice = None;
                // The one before may have been another device's.
                player.volume = state.settings.volume;
                player.volume_available = true;
            }
            // The site sets a level of its own for every song.
            self.told = None;
        }
        changed |= player.track.as_ref() != Some(&report.track);
        player.track = Some(report.track.clone());
        changed |= put(&mut player.liked, report.liked);
        let playback = match report.state {
            Sounding::Playing => Playback::Playing,
            Sounding::Waiting => Playback::Loading,
            Sounding::Paused | Sounding::Ended => Playback::Paused,
        };
        // A pause and a seek are shown before the page has done them, and a report
        // from before may be on its way. It doesn't undo them.
        song.ahead = song.ahead.filter(|(what, until)| now < *until && match what {
            Ahead::Pause => playback != Playback::Paused,
            Ahead::Seek => !seeked,
        });
        let ahead = song.ahead.map(|(what, _)| what);
        let playback = if ahead == Some(Ahead::Pause) { player.transport.playback } else { playback };
        let shown = player.position_ms(now);
        let position_ms = if ahead == Some(Ahead::Seek) { shown } else { report.position_ms };
        // The site shuffles what is queued; it has no shuffle that stays on.
        changed |= put(&mut player.transport, Transport { playback, shuffle: None, repeat: report.repeat });
        let running = playback == Playback::Playing;
        if fresh || seeked || (shown - position_ms).abs() > DRIFT_MS || player.clock.running != running {
            player.clock = Clock { position_ms, at: now, running };
            changed = true;
        }
        // Moved on the site's own page, its volume is a choice like one made on Tint's bar.
        if let Some(slider) = song.slid.take().filter(|slider| (slider - amplitude(player.volume)).abs() > SLIDER_STEP) {
            player.volume = level(slider);
            state.settings.volume = player.volume;
            self.told = Some(player.volume);
            changed = true;
        }
        self.match_volume(state);
        changed
    }

    /// There is one volume, whoever plays: the page is told when it has moved.
    pub fn match_volume(&mut self, state: &State) {
        let volume = state.player.volume;
        if self.song.is_some() && self.told != Some(volume) {
            self.told = Some(volume);
            self.press("volume", amplitude(volume));
        }
    }

    /// Has the page play at a share of the volume it shows: next to nothing while the equalizer
    /// plays its sound instead, on Windows.
    pub fn hush(&mut self, order: Order) {
        let Some(site) = self.site.as_mut().filter(|site| site.order != Some(order)) else { return };
        site.order = Some(order);
        // Until the equalizer is first used the page is left alone.
        site.shaped |= order.share != 1.0;
        if site.shaped {
            site.page.control("hush", order.share, order.question.into());
        }
    }

    /// The last question the page has answered since this was called, and whether it had to be turned down.
    pub fn hushed(&mut self) -> Option<(u32, bool)> {
        self.hushed.take()
    }

    // MARK: The listener

    /// Answers what is asked of YouTube Music, and gives back what isn't.
    pub fn send(&mut self, state: &mut State, intent: Intent) -> Option<Intent> {
        let sounds = self.sounds();
        match intent {
            Intent::YouTube(action) => self.act(state, action),
            Intent::Show { service: Service::YouTubeMusic, .. } => {
                if self.opened {
                    self.open(state);
                }
                return Some(intent);
            }
            // The site's songs have no page of Tint's: the site is the page.
            Intent::OpenAlbumOf(song) if ours(&song) => to_the_site(state),
            Intent::SetLiked { uri, liked } if ours(&uri) => {
                let playing = state.player.track.as_ref().is_some_and(|track| track.uri == uri);
                // The page has one button that goes both ways, and says what came of it.
                if playing && state.player.liked == Some(!liked) {
                    self.press("like", 0.0);
                }
            }
            Intent::Transport(command) if sounds => self.transport(state, command),
            Intent::Seek { generation, position_ms } if sounds => {
                if generation == state.player.generation && position_ms.is_finite() {
                    self.seek(state, position_ms);
                }
            }
            Intent::Volume(level) if sounds => {
                if level.is_finite() {
                    state.player.volume = level.clamp(0.0, 1.0);
                    state.settings.volume = state.player.volume;
                    self.match_volume(state);
                }
            }
            Intent::DismissNotice if sounds => state.player.notice = None,
            other => return Some(other),
        }
        None
    }

    fn act(&mut self, state: &mut State, action: Action) {
        match (action, &self.site) {
            (Action::Open, _) | (Action::Reload, None) => self.open(state),
            (Action::Reload, Some(site)) => {
                site.page.reload();
                state.youtube.stage = Stage::Loading;
            }
            (Action::Back, Some(site)) => site.page.back(),
            (Action::Search, Some(site)) => site.page.control("search", 0.0, 0),
            (Action::Go(place), Some(site)) => {
                to_the_site(state);
                site.page.control("go", place as u8 as f64, 0);
            }
            (Action::Back | Action::Search | Action::Go(_), None) => {}
            (Action::Queue, _) => {
                // In Tint's look the site's bar isn't there to put the page away with.
                let away = tint_ui::youtube::dressed(state) && tint_ui::youtube::in_view(state) && self.song.as_ref().is_some_and(|song| song.report.open);
                to_the_site(state);
                if away {
                    return self.press("page", 0.0);
                }
                // The site's button shows the song's page and puts it away. One that was left
                // open behind another page of Tint's is there already.
                if self.song.as_ref().is_some_and(|song| !song.report.open) {
                    self.press("page", 0.0);
                }
            }
            (Action::Browser, _) => (self.browse)(address::HOME),
            (Action::GetWebView, _) => (self.browse)(address::WEBVIEW2),
            (Action::SignOut, _) => self.sign_out(state),
        }
    }

    /// Presses something for the song that is on.
    fn press(&self, action: &'static str, value: f64) {
        if let (Some(site), Some(song)) = (&self.site, &self.song) {
            site.page.control(action, value, song.report.turn);
        }
    }

    fn transport(&mut self, state: &mut State, command: Command) {
        let position_ms = state.player.position_ms(state.now);
        let sounding = matches!(state.player.transport.playback, Playback::Playing | Playback::Loading);
        match command {
            // A pause shows at once. A start shows when the page says there is sound.
            Command::TogglePlayPause if sounding => {
                state.player.clock = Clock { position_ms, at: state.now, running: false };
                state.player.transport.playback = Playback::Paused;
                self.go_ahead(Ahead::Pause, state.now);
                if let Some(site) = &self.site {
                    site.page.pause();
                }
            }
            Command::Resume if sounding => {}
            Command::TogglePlayPause | Command::Resume => self.press("play", 0.0),
            Command::Next => self.press("next", 0.0),
            Command::Previous if position_ms > 3000.0 => self.seek(state, 0.0),
            Command::Previous => self.press("previous", 0.0),
            Command::Shuffle => self.press("shuffle", 0.0),
            // One step: the site's button goes off, all, one, as Tint's does.
            Command::CycleRepeat => self.press("repeat", 1.0),
        }
    }

    fn seek(&mut self, state: &mut State, position_ms: f64) {
        let length = state.player.duration_ms();
        if length <= 0.0 {
            return;
        }
        let position_ms = position_ms.clamp(0.0, length);
        state.player.clock = Clock { position_ms, at: state.now, running: state.player.clock.running };
        self.go_ahead(Ahead::Seek, state.now);
        self.press("seek", position_ms / 1000.0);
    }

    fn go_ahead(&mut self, what: Ahead, now: f64) {
        if let Some(song) = &mut self.song {
            song.ahead = Some((what, now + AHEAD));
        }
    }
}
