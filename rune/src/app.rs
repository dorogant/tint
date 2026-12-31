//! The window's state and the one way out of it.
//!
//! `Tint` is the state type of the Rune window on every platform. Views read it;
//! handlers either change what only the interface owns (the route, a scrub) or
//! `send` an `Intent` to the backend, the single owner of playback, the library
//! and everything else that outlives a click. The backend answers by changing
//! `State`, at once or in a later `poll`. No view decides that a command worked.

use crate::growth::Growth;
use crate::model::{ArtId, Artwork, Connect, ConnectSection, DeveloperApp, Engine, Library, Link, Lyrics, Palette, Play, Saved, Secret};
use crate::motion::{turns, turns_first, turns_last};
use crate::navigation::{Navigator, Route, Service, Surface};
use crate::player::{Notice, Player, advert};
use crate::player::bar::{self, BarState};
use crate::player::notice::notice;
use crate::player::progress::GoesBy;
use crate::playing::tv;
use crate::said::{self, Said};
use crate::settings::Settings;
pub use crate::pace::Refresh;
use crate::stats::Stats;
use crate::theme::{Eyes, Scale};
use crate::transport::{Command, Playback};
use rune::{
    App, AppSpec, Chrome, Color, ColorScheme, Cx, El, Key, KeyEvent, KeyPlatform, Mods, PowerEvent, QuitCleanup, Titlebar, Tx, WakeKey, Waker, col, el, row,
};
use std::any::Any;
use std::mem::{Discriminant, discriminant};
use std::ops::{Deref, DerefMut};
use std::time::Duration;

/// What the listener asked for. The interface sends these and nothing else;
/// media keys and menus send the same ones as the buttons.
#[derive(Clone, Debug, PartialEq)]
pub enum Intent {
    Transport(Command),
    /// Move within the song `generation` names. A seek let go as the next song
    /// starts carries the old number and must be dropped.
    Seek { generation: u64, position_ms: f64 },
    /// 0 to 1.
    Volume(f32),
    Play(Play),
    Search(crate::search::Action),
    SetLiked { uri: String, liked: bool },
    /// Open the album a song is on, for a song whose album's address isn't known yet.
    OpenAlbumOf(String),
    /// The page now showing. Sent whenever the library's page changes, however it
    /// was reached, so the backend can load what it lacks.
    Show { service: Service, route: Route },
    /// A press has begun on what leads to one of Spotify's pages. `Show` follows about a tenth of a
    /// second later, or never, when the press is let go somewhere else. What the page lacks can be
    /// asked for already.
    Expect(Route),
    Reconnect,
    SignIn,
    DismissNotice,
    /// Load the open Connect section again. Sent when its button opens it and
    /// when Refresh is pressed, not when it closes.
    RefreshConnect(ConnectSection),
    /// Ask for the playback scopes Queue and Devices need, then load again.
    GrantConnect,
    DisconnectAccount,
    /// Be done with Spotify on this computer: the library's sign-in, the Soloist key and
    /// Soloist's own sign-in are forgotten, and nothing plays here any more.
    LogOut,
    /// Play the upcoming song at `position`. The same URI may sit at two
    /// positions; the position is which one was pressed.
    PlayQueued { position: usize },
    /// Move playback to the device with this id.
    Transfer { device: String },
    /// Play on this computer from now on, or stop and go back to steering the
    /// device that is playing.
    PlayHere(bool),
    /// The listener's Soloist key, checked by using it; None forgets the one kept.
    SoloistKey(Option<Secret>),
    /// Sign in through another Spotify developer app; None goes back to Tint's own.
    ClientId(Option<String>),
    /// Leave an artist out of the listener's top artists on Home, or take them back.
    HideArtist { uri: String, hidden: bool },
    /// Load Home, the playlists and the saved albums again, unless they are on
    /// their way. Sent after one of them failed.
    LoadLibrary,
    /// Load Spotify's ranking over the stretch Stats is set to, unless it is
    /// there or on its way. Sent when the stretch changes, and again after one that failed.
    LoadRanking,
    /// Change what is kept in the library and where, or load what that needs.
    Library(crate::library::Action),
    /// The computer is about to sleep (true), or has woken.
    Sleep(bool),
    /// Open a page in the browser.
    Open(Link),
    /// Something asked of YouTube Music's page.
    YouTube(crate::youtube::Action),
    /// Look up the genres of a song's artists, for the look that picks itself. The interface
    /// asks by itself, and the answer goes to `State::looks`.
    Genres(crate::looks::Question),
    /// Look for the words of the song that is on once more. Sent after they couldn't be had.
    FindLyrics,
    /// Something asked about a newer Tint.
    Updates(crate::updates::Action),
}

/// The owner of everything behind the interface. One per window; never called
/// off the UI thread, and never asked to block: work that waits goes to its own
/// threads and comes back through `poll`.
pub trait Backend: Any {
    /// A command from the listener. `state.now` is the time it was given.
    fn send(&mut self, state: &mut State, intent: Intent);

    /// The start of a frame: move what arrived from other threads into `state`.
    /// True when something a view reads changed. Replies for a song, a query or
    /// an account that is no longer current are dropped here, not shown.
    fn poll(&mut self, _state: &mut State) -> bool {
        false
    }

    /// Once, before the first frame, with what other threads call when they have
    /// something for `poll`.
    fn start(&mut self, _state: &mut State, _waker: Waker) {}

    /// When this backend next needs a `poll` with nothing arriving to cause one
    /// (a load that should give up, a pause that turns into a stop), on the app
    /// clock `state.now` is read from. Asked after every poll. None asks for nothing.
    fn wake_at(&self) -> Option<f64> {
        None
    }

    /// The program is about to end: save what must be saved, and let go of what
    /// would outlive it. What comes back is run on another thread while the
    /// windows are gone and before the process is, for no longer than `LAST`;
    /// None when there is nothing to wait for.
    fn quit(&mut self, _state: &mut State) -> Option<Farewell> {
        None
    }
}

/// The end of something slow to end.
pub type Farewell = Box<dyn FnOnce() + Send>;

/// How long the program stays after its windows for a `Farewell`.
pub const LAST: Duration = Duration::from_secs(4);

const BACKEND_WAKE: WakeKey = WakeKey::new(0x7469_6e74_0003);
const RIPPLE_WAKE: WakeKey = WakeKey::new(0x7469_6e74_0004);
const ANSWER_WAKE: WakeKey = WakeKey::new(0x7469_6e74_000a);

/// What is meant to be seen moving when it changes with nobody pressing anything:
/// the song, the notice, what is known of the song's words, what the library has,
/// what the queue or the devices are while they are open,
/// whether something is being said in passing, whether the song sounds, and whether it is an advertisement.
type Showing = (Option<String>, Option<Notice>, Discriminant<Lyrics>, u32, u64, bool, Playback, bool);

/// `State::cover_full_screen`.
type Curtain = fn(bool) -> bool;

/// Everything the views read. A backend may change any of it.
pub struct State {
    pub player: Player,
    pub library: Library,
    pub search: crate::search::Search,
    pub art: Artwork,
    /// Where the songs in sight are kept.
    pub saved: Saved,
    /// What the listener has set. Views change it in place; the host keeps it.
    pub settings: Settings,
    /// Playback on this computer.
    pub engine: Engine,
    /// The Spotify developer app a sign-in goes through.
    pub developer: DeveloperApp,
    /// This build's version, for Settings.
    pub version: String,
    /// The Settings sheet.
    pub preferences: crate::preferences::Preferences,
    /// The listener's own numbers.
    pub stats: Stats,
    pub nav: Navigator,
    /// The app clock at the latest poll or command, in the seconds `poll` is given.
    pub now: f64,
    /// False while the window is minimised, hidden or wholly covered. Nothing
    /// asks for a wake then.
    pub visible: bool,
    /// The window has the keyboard, as Rune last said.
    focused: bool,
    /// How often somebody has come back to the window from another.
    pub returns: u64,
    /// Tint is the program in front even so: a web page in the window has the keyboard, or
    /// a panel of the system's. The host asks the system whenever it is polled.
    pub leads: bool,
    /// The window is to go to full screen, or back, with the next poll. The key was pressed where only the host
    /// hears it, in a web page, or while the last change was still to be seen.
    pub full_screen_asked: bool,
    /// Settings are to open with the next poll, or to close: their key was pressed in a web page as well.
    pub settings_asked: bool,
    /// Until then every change is made at once: the window is on its way to full screen or back.
    lands_until: f64,
    /// Draws what is seen while the window goes to full screen and back, where the system shows nothing good.
    curtain: std::cell::Cell<Option<Curtain>>,
    /// What is scrolled goes along with the fingers and the wheel, as a Mac has it until it is told
    /// otherwise ("natural scrolling"): up is a scroll down then. The host asks the system.
    pub scrolls_along: bool,
    /// Motion is off, by the app's setting or the system's, as the latest view build found it.
    /// The compositor has no other way to ask.
    pub(crate) still: std::cell::Cell<bool>,
    /// The whole screen the window is on, in points. The host says it; until it does the window is taken to fill one.
    pub screen: Option<(f32, f32)>,
    /// How much larger than chosen everything is drawn there, as the latest view build found it.
    pub(crate) growth: Growth,
    /// How often the window is drawn while music moves it.
    pub(crate) pace: crate::pace::Pace,
    /// A shockwave across the window from the element with this key, begun at this app-clock time.
    pub(crate) ripple: Option<(String, f64)>,
    /// The button whose picture answers the press it took.
    pub(crate) answered: Option<crate::motion::Answered>,
    /// The keyboard's lights.
    pub keyboard: Keyboard,
    /// What the live backgrounds and the visualizer hear. A host that analyses its playback feeds it.
    pub hearing: crate::backdrop::Hearing,
    /// What is known of how loud the parts of the playing song are. A host that hears it writes it down.
    pub relief: crate::relief::SharedRelief,
    /// The look that picks itself for each song.
    pub looks: crate::looks::Looks,
    /// The levels the visualizer is drawn from, which the compositor moves with what is heard.
    pub(crate) meter: crate::visualizer::Meter,
    /// The dots on Stats, which the compositor moves as another period is chosen.
    pub(crate) walk: crate::stats::walk::Walk,
    /// The hour of the day where the listener is, 0 to 23, kept by the host: the greeting reads it.
    pub hour: u8,
    pub(crate) bar: BarState,
    pub toolbar: crate::toolbar::ToolbarState,
    pub connect: Connect,
    pub youtube: crate::youtube::YouTube,
    pub browse: crate::library::LibraryState,
    /// What is being said in passing over the bar. See `State::say`.
    pub(crate) said: Option<Said>,
    /// Where a thing with this address at its service is on the web, for a link
    /// to be copied. The host knows how those are written; the default has none.
    pub web_address: fn(&str) -> Option<String>,
    pub(crate) follow: crate::playing::Follow,
    /// How the cover stands on Now Playing when it is a card.
    pub(crate) sway: crate::playing::cover::Sway,
    pub(crate) deal: crate::playing::deal::Deal,
    /// How the disc turns over for another song.
    pub(crate) turn: crate::playing::turn::Turn,
    /// The drops that saved songs let go.
    pub(crate) sheds: crate::library::shed::Sheds,
    pub(crate) stands: crate::playing::cover::Stands,
    pub(crate) tv: crate::playing::tv::Tv,
    /// The first run.
    pub welcome: crate::welcome::Welcome,
    /// Whether a newer Tint is out.
    pub updates: crate::updates::Updates,
    shown: Option<(Service, Route)>,
    /// What the last poll left on screen; None before the first.
    showing: Option<Showing>,
    tidied: Tidied,
}

impl State {
    /// Has the cover know which way it is to go for the song that `intent` brings, and shuffle whose it is. For the window's
    /// presses `send_at` says so, and for those that come past it, as the media keys do, whoever hands them on.
    ///
    /// False where an advertisement plays to its end first: that has been said then, and `intent` is to go no further.
    pub fn steered(&mut self, intent: &Intent) -> bool {
        if self.waits(intent) {
            self.mention(advert::WHY);
            return false;
        }
        match intent {
            Intent::Transport(Command::Previous) => self.turn.pressed(true, self.now),
            Intent::Transport(Command::Next) | Intent::Play(_) => self.turn.pressed(false, self.now),
            // Turned by hand it is the listener's own, whatever page turned it on.
            Intent::Transport(Command::Shuffle) if self.player.service == Service::Spotify => self.player.shuffled = None,
            _ => {}
        }
        true
    }

    /// Whether the cover would go back for a song that began now.
    pub fn goes_back(&self) -> bool {
        self.turn.goes_back(self.now)
    }

    pub fn can_connect(&self) -> bool {
        self.connect.available && self.nav.service() == Service::Spotify && self.player.service == Service::Spotify
    }

    pub fn can_play_queued(&self, position: usize) -> bool {
        self.can_connect()
            && self.toolbar.open == Some(ConnectSection::Queue)
            && self.connect.permitted
            && !self.connect.loading
            && (self.connect.remote || self.player.transport.playback != Playback::Unavailable)
            && self.connect.queue.get(position).is_some_and(|track| track.playable)
    }

    /// What a view asks first: whether motion is off for this build, by the app's
    /// setting or the system's. The answer is kept for the compositor.
    pub fn motion_off(&self, by_the_system: bool) -> bool {
        let still = self.settings.reduce_motion || by_the_system;
        self.still.set(still);
        still
    }

    /// Tint is the program in front, or the listener said that it is looked at beside the one that is.
    /// Nothing moves with the music otherwise, though the window may be in sight: `WindowPresence` on the Mac.
    pub fn front(&self) -> bool {
        self.focused || self.leads || self.settings.second_monitor
    }

    /// Somebody is looking, and motion is allowed.
    pub(crate) fn watched(&self) -> bool {
        self.visible && self.front() && !self.still.get()
    }

    /// A song plays and what goes with it moves: the background, the playhead, the visualizer.
    pub(crate) fn flows(&self) -> bool {
        self.watched() && self.player.transport.playback == Playback::Playing
    }

    /// The music is what this page is for: Now Playing, and TV mode over any page.
    pub(crate) fn is_show(&self) -> bool {
        self.nav.surface() == Surface::NowPlaying || self.away()
    }

    /// The song's words are on the page.
    pub fn has_words(&self) -> bool {
        match self.nav.surface() {
            Surface::Lyrics => true,
            Surface::NowPlaying => self.settings.split_lyrics,
            Surface::Library => false,
        }
    }

    /// What the music has moved since it was last shown. Rune draws the window again for it.
    pub(crate) fn show_moved(&self) {
        self.meter.show();
        self.sway.show();
    }

    /// Such a page is drawn as often as the display refreshes, if the graphics can. Any other
    /// goes by `Pace`.
    pub(crate) fn hurries(&self) -> bool {
        self.is_show() && self.pace.has_every_refresh()
    }

    /// For a system that draws a window at once when it is asked to, and not with the display's
    /// next refresh: `display` says how that comes.
    pub fn watch_display(&self, display: fn() -> Refresh) {
        self.pace.watch(display);
    }

    /// `curtain` is called just before the window goes to full screen or comes back, with whether motion is off. It
    /// answers whether the window may: not while the last change is still to be seen.
    pub fn cover_full_screen(&self, curtain: Curtain) {
        self.curtain.set(Some(curtain));
    }

    /// To full screen, or back.
    fn full_screen(&mut self, tx: &mut Tx) {
        if self.curtain.get().is_some_and(|curtain| !curtain(self.still.get())) {
            // Another press meanwhile takes this one back.
            self.full_screen_asked ^= true;
            let now = tx.clock();
            return tx.wake_at_key(FULL_SCREEN, now + 0.03);
        }
        // At once: the new size comes in the same picture as the key, and with it the page glided there for a third of
        // a second. Its glass, which wants a background as large as the window, came only at the end of that.
        tx.instant();
        self.lands_until = tx.clock() + 0.6;
        tx.toggle_full_screen();
    }

    /// Whether anything in sight moves with the music, or takes its look from how it sounds, so
    /// that hearing it is worth what it costs.
    pub fn moves_with_music(&self) -> bool {
        use crate::preferences::Section;
        let open = self.preferences.open;
        let behind_the_bands = open == Some(Section::Equalizer) && self.settings.equalizer.spectrum;
        let moves = self.settings.background.now.kind.is_live() || self.settings.visualizer.shown || self.looks.listens();
        // The song's own line lives where the song is, and samples of it where it is chosen.
        let playhead = (self.nav.surface() == Surface::NowPlaying && !self.away()) || open == Some(Section::Visualizer);
        self.watched() && !self.settings.reduce_motion && (moves || playhead || behind_the_bands)
    }

    /// Whether Now Playing's line shows how loud a song was from its beginning to its end. It is worth hearing one
    /// once for that when nobody looks as well.
    pub fn remembers_songs(&self) -> bool {
        self.settings.playhead.remembers() && !crate::playing::strip(self)
    }

    /// The ruler every view measures with: the one the listener chose, as much longer as the screen is larger.
    pub fn scale(&self) -> Scale {
        self.growth.drawn(self.settings.size).scale().grown(self.growth.get())
    }

    /// The colour what is on, chosen or pressed lights up in: the playing
    /// cover's where the listener asked for that, or the one they picked.
    fn accent(&self) -> u32 {
        self.colours().filter(|_| self.settings.accent_from_cover).map_or(self.settings.accent.color(), |palette| palette.accent)
    }

    /// The colour the keyboard is to light up in, where the listener asked for that: the cover's
    /// accent, and white for a cover without a colour. None with no song.
    pub fn lamp(&self) -> Option<u32> {
        let palette = self.colours().filter(|_| self.settings.light_keyboard)?;
        Some(if palette.neutral { 0xff_ff_ff } else { vivid(palette.accent) })
    }

    /// The cover the player shows: the playing song's as soon as it is decoded, and the last one's
    /// until then. None for a song that has none.
    pub(crate) fn cover(&self) -> Option<&ArtId> {
        let playing = self.player.track.as_ref()?.art.as_ref()?;
        let held = |art: &&ArtId| self.art.held(art).is_some();
        Some(playing).filter(held).or(self.stands.cover.as_ref().filter(held)).or(Some(playing))
    }

    /// What everything lit by the playing cover takes its colours from, in the same way.
    pub(crate) fn colours(&self) -> Option<&Palette> {
        let playing = self.player.track.as_ref()?.art.as_ref()?;
        self.art.palette(playing).or_else(|| self.art.palette(self.stands.colours.as_ref()?))
    }
}

/// What the host knows of the keyboard's lights.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Keyboard {
    /// This system has no way to them.
    #[default]
    Dark,
    /// Nobody has looked for a keyboard yet.
    Unknown,
    /// None that Windows can light, and OpenRGB doesn't run or doesn't listen.
    Missing,
    /// OpenRGB listens, and knows no keyboard.
    UnknownToOpenRgb,
    /// Lit by Windows, while Tint is in front.
    Windows,
    /// Lit through OpenRGB, whoever is in front.
    OpenRgb,
}

/// A colour for lamps. An accent is light, to be read on dark glass, and lamps show a light colour
/// as white: most of the white in it is taken out, and it is as bright as it can be.
fn vivid(color: u32) -> u32 {
    let parts = [16, 8, 0].map(|shift| ((color >> shift) & 0xff) as f32);
    let (low, high) = parts.iter().fold((f32::MAX, 0.0_f32), |(low, high), part| (low.min(*part), high.max(*part)));
    if high <= low {
        return 0xff_ff_ff;
    }
    let white = low * 0.85;
    parts.iter().fold(0, |color, part| color << 8 | ((part - white) / (high - white) * 255.0).round() as u32)
}

impl Default for State {
    fn default() -> State {
        State {
            player: Player::default(),
            library: Library::default(),
            search: Default::default(),
            art: Artwork::default(),
            saved: Saved::default(),
            settings: Settings::default(),
            engine: Engine::default(),
            developer: DeveloperApp::default(),
            version: String::new(),
            preferences: Default::default(),
            stats: Stats::default(),
            nav: Navigator::default(),
            now: 0.0,
            visible: true,
            focused: true,
            returns: 0,
            full_screen_asked: false,
            settings_asked: false,
            lands_until: 0.0,
            curtain: std::cell::Cell::new(None),
            leads: false,
            scrolls_along: false,
            still: Default::default(),
            screen: None,
            growth: Default::default(),
            pace: Default::default(),
            ripple: None,
            answered: None,
            keyboard: Default::default(),
            hearing: Default::default(),
            relief: Default::default(),
            looks: Default::default(),
            meter: Default::default(),
            walk: Default::default(),
            hour: 20,
            bar: BarState::default(),
            toolbar: Default::default(),
            connect: Connect::default(),
            youtube: Default::default(),
            browse: Default::default(),
            said: None,
            web_address: |_| None,
            follow: Default::default(),
            sway: Default::default(),
            deal: Default::default(),
            turn: Default::default(),
            sheds: Default::default(),
            stands: Default::default(),
            tv: Default::default(),
            welcome: Default::default(),
            updates: Default::default(),
            shown: None,
            showing: None,
            tidied: Default::default(),
        }
    }
}

pub struct Tint {
    state: State,
    backend: Box<dyn Backend>,
    /// What the backend left to be waited for when the program began to end.
    farewell: Option<Farewell>,
}

impl Deref for Tint {
    type Target = State;
    fn deref(&self) -> &State {
        &self.state
    }
}

impl DerefMut for Tint {
    fn deref_mut(&mut self) -> &mut State {
        &mut self.state
    }
}

impl Tint {
    pub fn new(backend: impl Backend) -> Tint {
        crate::faces::load();
        Tint { state: State::default(), backend: Box::new(backend), farewell: None }
    }

    /// Hands `intent` to the backend, stamped with the event's time. Every
    /// handler that sends takes the `Tx`: the clock a view last saw can be
    /// minutes old in a window that was resting.
    pub fn send(&mut self, tx: &Tx, intent: Intent) {
        self.send_at(tx.clock(), intent);
    }

    pub fn send_at(&mut self, now: f64, intent: Intent) {
        self.state.now = now;
        if let Intent::Play(play) = &intent {
            crate::search::started(&mut self.state, play);
        }
        if self.state.steered(&intent) {
            self.backend.send(&mut self.state, intent);
        }
    }

    /// The backend, as the type it was made with: for a host's own hooks and for tests.
    pub fn backend<B: Backend>(&mut self) -> Option<&mut B> {
        (self.backend.as_mut() as &mut dyn Any).downcast_mut()
    }

    /// The progress bar's two times as they read now, which no view build holds:
    /// they change once a second without one.
    pub fn progress_times(&self) -> (String, String) {
        self.state.bar.progress.times()
    }

    /// How much of the song the playhead shows as played, 0 to 1. No view build holds that either.
    pub fn progress_played(&self) -> f32 {
        self.state.bar.progress.played()
    }

    /// The time in the bubble over the progress track, as it reads now.
    pub fn scrub_readout(&self) -> String {
        self.state.bar.progress.readout()
    }

    fn start(&mut self, waker: Waker) {
        self.state.art.set_waker(waker.clone());
        self.state.saved.set_waker(waker.clone());
        self.state.hearing.set_waker(waker.clone());
        self.backend.start(&mut self.state, waker);
        if self.state.updates.on {
            crate::menus::offer_updates();
        }
    }

    fn poll(&mut self, now: f64, tx: &mut Tx) -> bool {
        self.state.now = now;
        self.state.tidied = if self.state.tidied == Tidied::Yes { Tidied::MadeUp } else { Tidied::No };
        let mut changed = self.backend.poll(&mut self.state);
        changed |= self.state.relief.came();
        changed |= crate::looks::follow(self, tx);
        crate::youtube::hand_over(&mut self.state, tx);
        if self.state.toolbar.open.is_some() && !self.state.can_connect() {
            self.state.toolbar.open = None;
            changed = true;
        }
        // A panel whose button has gone would be there unseen, and take the next click.
        if self.state.toolbar.cover && self.state.nav.surface() != Surface::NowPlaying {
            self.state.toolbar.cover = false;
            changed = true;
        }
        changed |= tv::tick(&mut self.state, now, tx);
        changed |= said::tick(&mut self.state, now, tx);
        changed |= crate::welcome::follow(self, now, tx);
        if self.preferences.copied_until.is_some_and(|until| now >= until) {
            self.preferences.copied_until = None;
            tx.animated();
            changed = true;
        }
        crate::updates::follow(&mut self.state, tx);
        // A backend with nothing due must not leave an earlier wake armed: a
        // refused login and an expired Soloist both cancel a retry that a drop
        // had already asked for.
        match self.backend.wake_at() {
            Some(due) => tx.wake_at_key(BACKEND_WAKE, due),
            None => tx.cancel_wake(BACKEND_WAKE),
        }
        // A ripple that has crossed takes its slot away with it.
        if self.state.ripple.as_ref().is_some_and(|(_, began)| now - began >= crate::fx::RIPPLE_LIFE) {
            self.state.ripple = None;
            changed = true;
        }
        changed |= self.state.sheds.are_over();
        changed |= bar::tick(&mut self.state, now, tx);
        // Nothing to build again: it has come to rest where it is.
        if let Some(answered) = self.state.answered.as_mut().filter(|answered| now - answered.at >= crate::motion::ANSWER) {
            answered.over = true;
        }
        let showing = (self.state.nav.service(), self.state.nav.current().clone());
        if self.state.shown.as_ref() != Some(&showing) {
            let before = self.state.shown.replace(showing.clone());
            crate::search::turned(&mut self.state, before.as_ref());
            if let Some(before) = &before {
                crate::library::turned_from(&mut self.state, before, tx);
            }
            let (service, route) = showing;
            self.backend.send(&mut self.state, Intent::Show { service, route });
            changed = true;
        } else {
            crate::library::note_the_keyboard(&mut self.state, tx);
        }
        // After the page has turned: that takes the keyboard to the top of the new one, and Search has it in its field.
        changed |= crate::search::sync(&mut self.state, tx);
        let state = &mut self.state;
        // Rune lands at once whatever nobody pressed for. A song that ends, words
        // and lists that arrive, a notice that comes and goes are meant to be seen
        // moving all the same; what the window opens with is simply there.
        let (song, words) = (state.player.track.as_ref().map(|track| track.uri.as_str()), discriminant(&state.player.lyrics));
        let (library, saying) = (crate::library::standing(state), state.said.is_some());
        let (listed, playback, advert) = (crate::connect::outline(state), state.player.transport.playback, state.advert());
        let rest = (words, library, listed, saying, playback, advert);
        let same = state.showing.as_ref().is_some_and(|(before, notice, words, library, listed, saying, playback, advert)| {
            before.as_deref() == song && *notice == state.player.notice && (*words, *library, *listed, *saying, *playback, *advert) == rest
        });
        let shown = (song.map(str::to_owned), state.player.notice.clone(), words, library, listed, saying, playback, advert);
        if !same && state.showing.replace(shown).is_some() {
            tx.animated();
        }
        changed |= crate::playing::cover::follow(state, now, tx);
        let asked = state.pace.tick(now, state.visible, tx);
        if asked {
            state.show_moved();
        }
        let goes = if state.pace.moving() {
            GoesBy::Pictures(asked)
        } else if state.pace.hurried() {
            GoesBy::Display
        } else {
            GoesBy::Times
        };
        changed |= state.bar.progress.tick(&state.player, now, state.visible, goes, tx);
        // An advertisement has a time of its own, which the song's words don't go by.
        let lyrics = state.visible && state.has_words() && !advert;
        changed | state.follow.tick(&state.player, now, lyrics, tx)
    }

    /// Sends a shockwave across the window from the element keyed `from`: the
    /// answer to a press that starts something (Play, a song picked). One at a
    /// time; a new one replaces the last. Nothing happens with motion off.
    pub fn ripple(&mut self, tx: &mut Tx, from: &str) {
        if self.state.settings.reduce_motion || self.state.still.get() {
            return;
        }
        let now = tx.clock();
        self.state.ripple = Some((from.to_owned(), now));
        tx.wake_at_key(RIPPLE_WAKE, now + crate::fx::RIPPLE_LIFE);
    }

    /// Has the picture on the button keyed `key` answer the press it just took ([`crate::motion::answers`]).
    pub(crate) fn answer(&mut self, tx: &mut Tx, key: &str) {
        let at = tx.clock();
        self.state.answered = Some(crate::motion::Answered { key: key.to_owned(), at, over: false });
        tx.wake_at_key(ANSWER_WAKE, at + crate::motion::ANSWER);
    }

    /// The window went away or came back.
    pub fn set_visible(&mut self, visible: bool, now: f64) {
        self.state.now = now;
        self.state.visible = visible;
    }
}

/// The smallest window the pages are laid out for, and the size a new one opens at.
pub const MIN_SIZE: (f32, f32) = (940.0, 600.0);
pub const SIZE: (f32, f32) = (1360.0, 860.0);

/// What Rune is asked to make ahead, once the window rests: what draws a layer that leans, as the cover on a
/// list's page and the card on Now Playing do. The first picture that leaned held the window for 43 ms on an
/// M3 with no shader kept from before, and takes 9 ms with this.
pub const AHEAD: rune::PrewarmEffects = rune::PrewarmEffects::AFFINE;

/// How long after its last picture Rune is to tidy a window up on Windows: longer than one is open. Its own
/// two seconds put some 7 MB more on the graphics chip of a laptop with every rest, up to 114 with a mouse that
/// passed now and then, and then all of it was let go of at once, and so on. Without them it is 69 to 73 MB,
/// and nothing is drawn two seconds after every touch to make up for it.
const NEVER: Duration = Duration::from_secs(24 * 60 * 60);

/// What Rune has tidied away since the window was last built.
///
/// Rune gives back the covers' room on the graphics chip that isn't needed: with the first picture that comes
/// thirty seconds after the last time, a second after a picture while the system is short of memory, and on a
/// Mac ten seconds after any picture that no other followed. One that is only drawn again after that, and not
/// built again, has none of the covers there. Seen as one more notch of the wheel at the end of a list that was
/// scrolled through on Windows, and on a Mac as a key pressed after the window had stood still twice: every cover in
/// the window went, and came back with the next thing that was touched. So the window is built again after each tidying.
#[derive(Clone, Copy, Default, PartialEq)]
enum Tidied {
    #[default]
    No,
    /// The next picture is the one that makes up for it.
    Yes,
    /// That one was the last so far.
    MadeUp,
}

/// A named state the window can be photographed in from the command line (`--scene`).
pub type Scene = (&'static str, fn(&mut Tint));

/// The window, with every hook below wired in. Hosts open this and nothing else:
/// a window missing `poll` never hears its backend, and one missing
/// `on_visibility` keeps a stale playhead after it comes back.
pub fn window(title: &'static str, init: fn() -> Tint, scenes: &'static [Scene]) -> App<Tint> {
    window_with(view, title, init, scenes)
}

/// The same with something of the caller's own around [`view`].
pub fn window_with(
    view: fn(&Tint, &mut Cx<Tint>) -> El,
    title: &'static str,
    init: fn() -> Tint,
    scenes: &'static [Scene],
) -> App<Tint> {
    let app = App::new(AppSpec {
        min_size: Some(MIN_SIZE),
        setup: Some(setup),
        poll: Some(poll),
        on_key: Some(on_key),
        scenes,
        ..AppSpec::new(title, SIZE, init, view)
    })
    .on_visibility(on_visibility)
    .on_key_capture(on_key_capture)
    .on_focus(on_focus)
    .on_power(on_power)
    .on_quit(on_quit)
    .on_quit_cleanup(LAST, on_quit_cleanup)
    // The toolbar is the window's title bar, with the window's own buttons on it.
    .titlebar(Titlebar::new(TOOLBAR))
    // Dark whatever the system is set to, as the Mac app is: on a light Windows
    // those buttons would be black on Tint's dark ground.
    .color_scheme(ColorScheme::Dark)
    .compositor(crate::fx::Gfx::default())
    .prewarm_effects(AHEAD)
    .on_rest(on_rest)
    .on_active_trim(on_active_trim);
    // A display may refresh 120 times a second, and nothing that moves by itself here is fast enough
    // to show it: a Mac draws with every second refresh then. Windows would draw 14 ms after the
    // last, whenever that is, and `Pace` counts the refreshes there.
    let app = if cfg!(windows) { app.rest_after(NEVER) } else { app.ambient_fps(70.0) };
    crate::menus::attach(app)
}

/// `AppSpec::setup`.
pub fn setup(app: &mut Tint, waker: Waker) {
    app.start(waker);
}

/// `AppSpec::poll`.
pub fn poll(app: &mut Tint, now: f64, tx: &mut Tx) -> bool {
    let changed = app.poll(now, tx);
    if std::mem::take(&mut app.state.full_screen_asked) {
        app.full_screen(tx);
    }
    if std::mem::take(&mut app.state.settings_asked) {
        app.toggle_settings(tx);
    }
    // The new size comes some pictures after the key, and in one with whatever happens then: the key let go is enough.
    if now < app.state.lands_until {
        tx.instant();
    }
    changed
}

/// `App::on_focus`.
pub fn on_focus(app: &mut Tint, focused: bool, tx: &mut Tx) {
    app.state.focused = focused;
    if focused {
        app.state.returns += 1;
        crate::welcome::came_back(app, tx);
    } else {
        crate::library::song::dismiss(app);
    }
}

/// `App::on_visibility`.
pub fn on_visibility(app: &mut Tint, visible: bool, tx: &mut Tx) {
    app.set_visible(visible, tx.clock());
}

/// `App::on_rest`: `Tidied`.
pub fn on_rest(app: &mut Tint, _: &mut Tx) -> bool {
    // The picture asked for here ends in a rest too. If it was the only one since, nothing has to be made up for.
    let again = app.state.tidied != Tidied::MadeUp;
    if again {
        app.state.tidied = Tidied::Yes;
    }
    again
}

/// `App::on_active_trim`: `Tidied`.
pub fn on_active_trim(_: &mut Tint, _: &mut Tx) -> bool {
    true
}

/// `App::on_power`.
pub fn on_power(app: &mut Tint, event: PowerEvent, tx: &mut Tx) {
    match event {
        PowerEvent::WillSleep => app.send(tx, Intent::Sleep(true)),
        PowerEvent::DidWake { .. } => app.send(tx, Intent::Sleep(false)),
        _ => {}
    }
}

/// `App::on_quit`: once, before the windows go. Also what a log-out allows time for.
pub fn on_quit(app: &mut Tint, _: &mut Tx) {
    app.farewell = app.backend.quit(&mut app.state);
}

/// `App::on_quit_cleanup`: the windows are gone and the process is not. Dropping
/// `cleanup` is what lets it end.
pub fn on_quit_cleanup(app: &mut Tint, cleanup: QuitCleanup, _: &mut Tx) {
    if let Some(farewell) = app.farewell.take() {
        std::thread::spawn(move || {
            farewell();
            cleanup.finish();
        });
    }
}

/// `AppSpec::on_key`: keys nothing with focus took.
pub fn on_key(app: &mut Tint, event: &KeyEvent, tx: &mut Tx) -> bool {
    if app.browse.song_menu().is_some() || app.library.cover_edit.is_some() {
        return true;
    }
    if crate::preferences::on_key(app, event, tx) || crate::search::on_key(app, event, tx) || crate::youtube::on_key(event, tx) {
        return true;
    }
    if tv::on_key(app, event, tx) {
        return true;
    }
    if crate::menus::on_key(app, event, tx) {
        return true;
    }
    // A control that Tab reached and that does nothing with Space leaves it to the music.
    is_space(event) && !tx.text_focused() && play_or_pause(app, tx)
}

/// `App::on_key_capture`: before whatever has the keyboard. Space is the music's wherever one is,
/// unless one types or walks through the controls with Tab. A panel opened with the mouse hands the
/// keyboard to its first button and shows nothing of it: with Visuals open Space opened Settings,
/// and with Queue open it asked for the queue again, where the music was meant.
pub fn on_key_capture(app: &mut Tint, event: &KeyEvent, tx: &mut Tx) -> bool {
    if app.browse.song_menu().is_some() || app.library.cover_edit.is_some() {
        return false;
    }
    if crate::search::still_held(app, tx) {
        return true;
    }
    if is_full_screen_key(event) && tx.key_platform() != KeyPlatform::Mac {
        // Held down it asks once. A window that fills the screen has no buttons, and this is its way back too.
        if !tx.key_repeat() {
            app.full_screen(tx);
        }
        return true;
    }
    let theirs = tx.text_focused() || tx.focus_visible() || crate::youtube::has_the_keyboard(tx);
    is_space(event) && !theirs && play_or_pause(app, tx)
}

/// Looks whether the window may change by now.
const FULL_SCREEN: WakeKey = WakeKey::new(0x7469_6e74_0011);

/// Windows' key for it, wherever the keyboard is. A Mac has its own, in the menu View.
fn is_full_screen_key(event: &KeyEvent) -> bool {
    event.key == Key::Function(11) && event.mods == Mods::NONE
}

/// With Command it is the system's, and with Alt it opens the window's own menu on Windows.
pub(crate) fn is_space(event: &KeyEvent) -> bool {
    let Mods { cmd, alt, ctrl, logo, .. } = event.mods;
    matches!(&event.key, Key::Text(text) if text == " ") && !(cmd || alt || ctrl || logo)
}

/// Held down, Space says it once.
pub(crate) fn play_or_pause(app: &mut Tint, tx: &mut Tx) -> bool {
    if !tx.key_repeat() {
        app.send(tx, Intent::Transport(Command::TogglePlayPause));
    }
    true
}

/// The toolbar's height. The system's own buttons for the window stand on it.
pub const TOOLBAR: f32 = 52.0;

/// The strip with a Mac's buttons as far in from the window's edge as they are over the list on a laptop.
/// They are as small as ever where everything else has grown, and would stand in the corner by themselves.
fn lit(strip: Titlebar, growth: f32) -> Titlebar {
    if growth == 1.0 {
        return strip;
    }
    strip.traffic_lights((16.0 * growth).round(), ((strip.height() - Chrome::TRAFFIC_LIGHT) / 2.0).round())
}

/// How far the bar stands in from the edges of the panels it floats over.
pub(crate) const STAND: f32 = 10.0;

/// How tall the bar at the foot of YouTube Music's own page is, in points, where the site is as large as by itself.
/// Nothing lies on that bar: an advertisement has its marks and its links there.
const SITES_BAR: f32 = 72.0;

/// `AppSpec::view`: the whole window.
pub fn view(app: &Tint, cx: &mut Cx<Tint>) -> El {
    let (width, height) = cx.window_size();
    app.growth.follow(app.screen.unwrap_or((width, height)), (width, height));
    let s = app.scale();
    // A click presses a button without giving it the keyboard, as on the Mac.
    // Otherwise Space after a click on Next would press Next again, not pause.
    cx.keyboard_focus_only();
    // On a button that has it, Return is a press, as Space is.
    cx.press_on_return();
    let eyes = Eyes::new(cx.system_reduced_transparency(), cx.system_increased_contrast());
    crate::theme::wear(app.accent(), app.settings.glass, eyes);
    if crate::words::speak(app.settings.language, cx.system_languages()) {
        crate::menus::speak();
    }
    app.art.set_density(cx.env().scale);
    let still = app.motion_off(cx.is_reduced_motion());
    // Tint's own switch stops what Rune moves by itself as well: a list that glides, a page that fades.
    cx.reduced_motion(still);
    // The Mac has its own, in a little window that can lie over the site's page too.
    if !cfg!(target_os = "macos") {
        cx.help_look(s.hint());
    }
    let inside = width - s.margin * 2.0;
    // What it says is about Spotify's playback, which has no part in the site's page.
    let banner = notice(app, inside).filter(|_| app.nav.service() == Service::Spotify);
    let away = app.away();
    // The window's own buttons go with the controls.
    cx.set_titlebar(lit(Titlebar::new(s.px(TOOLBAR)).controls(!away), app.growth.get()));
    // With the controls away Now Playing has the toolbar's room too. Lyrics keep
    // their place: words that move while they are read are lost.
    let top = if away && app.nav.surface() == Surface::NowPlaying { s.margin } else { s.px(TOOLBAR) };
    // Under the toolbar: the banner if there is one, the surface, and (except on
    // Now Playing, which has its own controls) the bar.
    let mut room = height - top - s.margin;
    let mut body = col().w_full().px(s.margin).gap(s.margin);
    if let Some(banner) = banner {
        room -= s.px(48.0) + s.margin;
        body = body.child(banner.h(s.px(48.0)));
    }
    // The bar floats: it stands in from the panels' edges, the library runs on
    // beneath it and scrolls through its glass.
    let stand = s.px(STAND);
    // The site's page has a bar of its own.
    let sites_bar = crate::youtube::has_the_bar(app);
    let under = if sites_bar { 0.0 } else { s.px(bar::HEIGHT) + stand + s.margin };
    let (page, ground) = match app.nav.surface() {
        Surface::Library => (crate::library::library(app, inside, room, under), None),
        Surface::NowPlaying => (crate::playing::stage(app, inside, room, still), crate::playing::ground(app, inside, room)),
        Surface::Lyrics => (crate::playing::lyrics_page(app, inside, room - under), crate::playing::ground(app, inside, room - under)),
    };
    let ground = ground.map(|ground| turns(app, ground.absolute(0.0, 0.0)));
    body = body.child(el().key("surface").size(inside, room).children(ground).child(turns(app, page)));
    // Painted before the toolbar, though it comes after it for the keyboard: the shadow of the
    // toolbar's glass falls on the page.
    body = body.paint_order(-1);
    // Behind everything, the background the listener chose, in the playing cover's
    // colours, and dim enough for text to sit on: the glass above has something to
    // bend. Keyed by kind: a change fades one into the other.
    let kind = app.settings.background.now.kind;
    let dusk = if app.nav.surface() == Surface::NowPlaying && !away { crate::theme::dusk() } else { 0.0 };
    let backdrop = crate::fx::behind(kind, dusk).key(format!("backdrop-{}", kind.name())).absolute(0.0, 0.0).size(width, height).paint_order(-2);
    let mut window = col()
        .w_full()
        .h_full()
        .fill(Color::srgb(crate::backdrop::GROUND))
        .child(backdrop)
        .child(if away { el().h(top) } else { crate::toolbar::toolbar(app, width, cx.chrome_insets()) }.window_drag())
        .child(body)
        .child(app.pace.pulse())
        .children(crate::library::gleam::lamps(app));
    if app.nav.surface() != Surface::NowPlaying && !away && !sites_bar {
        let top = height - s.margin - stand - s.px(bar::HEIGHT);
        // It comes and goes with the pages that have it: two rows of controls lay over each other.
        let (left, wide) = (s.margin + stand, inside - stand * 2.0);
        window = window.child(turns_first(app, bar::glass(app, wide)).absolute(left, top));
        window = window.child(turns_last(app, bar::bar(app, wide, still)).absolute(left, top));
    }
    if away {
        window = tv::watched(window);
        if let Some(back) = tv::way_back(app) {
            window = window.child(back);
        }
    }
    window = window.children(crate::playing::deal::flying(app));
    window = window.children(bar::resting(app));
    if let Some(open) = crate::toolbar::overlay(app) {
        window = window.child(open);
    }
    if let Some(menu) = crate::library::song::panel(app, width) {
        window = window.child(menu);
    }
    if let Some(sheet) = crate::library::sheet::sheet(app, width, height) {
        window = window.child(sheet);
    }
    if let Some(editor) = crate::library::cover_edit::editor(app, width, height) {
        window = window.child(editor);
    }
    // Over the bar where there is one, and where it would be where there isn't.
    if let Some(said) = said::line(app, s.px(560.0).min(inside)) {
        let controls = match app.nav.surface() {
            Surface::NowPlaying => crate::playing::foot(app, inside, room),
            _ if sites_bar => SITES_BAR * crate::youtube::zoom(app) + s.margin,
            _ => under,
        };
        let foot = s.margin + if away { 0.0 } else { controls.max(s.px(12.0)) };
        let place = row().key("said-place").pin(Some(0.0), None, Some(0.0), Some(foot)).h(s.px(said::HEIGHT)).justify_center();
        window = window.child(place.child(said).inert());
    }
    if let Some(section) = app.preferences.open {
        window = window.child(crate::preferences::sheet(app, section, width, height));
    }
    // A ripple crosses the whole window, so its slot goes over everything, and
    // only while one is under way: the slot copies the frame behind it. The site
    // would be cut away under it.
    if app.ripple.is_some() && !still && !crate::youtube::in_view(app) {
        window = window.child(crate::fx::ripple_slot().key("ripple").absolute(0.0, 0.0).size(width, height));
    }
    if !app.sheds.is_empty() && !still && app.preferences.open.is_none() {
        window = window.child(crate::fx::shed().key("shed").absolute(0.0, 0.0).size(width, height).inert());
    }
    if cfg!(windows) && app.player.transport.playback == Playback::Playing {
        window = window.child(crate::pace::lookout());
    }
    window
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use rune::Env;

    /// Answers nothing, for every test in this crate that needs somebody behind the window.
    pub(crate) struct Nobody;

    impl Backend for Nobody {
        fn send(&mut self, _: &mut State, _: Intent) {}
    }

    /// Built again after a rest, and then left alone: a window that asked for a picture after every one of its
    /// rests would never have any.
    #[test]
    fn a_rest_is_made_up_for_once() {
        let mut window = window("test", || Tint::new(Nobody), &[]).headless_runtime(SIZE, Env { system_dark: true, scale: 1.0 });
        let mut rest = |pictures: usize| {
            for _ in 0..pictures {
                window.frame(1.0 / 60.0);
            }
            window.update_if(on_rest)
        };
        assert!(rest(3), "the pictures before it may have used what it gives back");
        assert!(!rest(1), "only the picture it asked for came since");
        assert!(rest(2), "somebody has been at the window again");
        assert!(!rest(1));
    }

    /// A Mac's buttons can't grow. Rune stands them in the strip's middle and always as near the edge.
    #[test]
    fn a_macs_own_buttons_stand_in_from_the_edge_as_the_rest_does() {
        let strip = Titlebar::new(58.0);
        assert_eq!(lit(strip, 1.0), strip, "on a laptop they are where they were");
        assert_eq!(lit(Titlebar::new(116.0), 2.0).traffic_lights_origin(), Some((32.0, 51.0)));
        assert!(!lit(Titlebar::new(116.0).controls(false), 2.0).has_controls(), "they still go with the controls");
    }
}
