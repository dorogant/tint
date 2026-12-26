//! What stands behind the window: who is signed in, what this computer remembers
//! of the listener's choices, the session those two open, and YouTube Music's page
//! beside it. One of the two services has the sound at a time.
//!
//! A sign-in outlives the window. It goes when the listener signs out, or when
//! Spotify no longer honours it, and at no other time: giving up on a second
//! sign-in goes back to the one that was there before.

use crate::artwork::{self, Covers};
use crate::computer::{Computer, Errands, News};
use crate::history::{Keeper, Recorder};
use crate::lamps::Lamps;
use crate::looks::{self, Looks};
use crate::lyrics::{self, Words};
use crate::media::Media;
use crate::place::Place;
use crate::relief::Reliefs;
use crate::session::{Session, Setup, forget_searches};
use crate::shelf;
use crate::sound::{Ears, Hush, Sound, Source, Wants};
use crate::updates::Updates;
use crate::vault::{Vault, Wanted};
use crate::youtube::YouTube;
use rune::{Tx, WakeKey, Waker, WindowPlacement};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};
use std::{env, fs, thread};
use tint_artwork::Fetch;
use tint_ui::app::{Backend, Farewell, Intent, Keyboard, State, Tint};
use tint_ui::library::Action;
use tint_ui::model::{Account, Connect, DeveloperApp, Library, Secret, Stage};
use tint_ui::navigation::{Route, Service};
use tint_ui::preferences::Section;
use tint_ui::settings::Settings;
use tint_ui::stats::{Calendar, Own};
use tint_ui::transport::Playback;
use tint_web::{Access, Cancel, Client, ClientId, Endpoints, GrantStore, SIGN_IN_TIMEOUT, SignInError, Tokens};

const SETTINGS: &str = "settings.json";
/// Whether the system lets Tint hear its player, once that was found out.
const HEARS: &str = "sound.json";
/// Where the window was left.
const PLACE: &str = "window.json";

/// Settings and the window's place are written this long after the last change:
/// a slider makes one every frame, and so does a window being dragged.
const KEEP_AFTER: f64 = 0.8;
const PLACED: WakeKey = WakeKey::new(0x7469_6e74_0101);

const NO_CLIENT_ID: &str = "Tint signs in through a Spotify developer app of yours. Paste its Client ID first.";

/// How long the program waits at its end for changes to the library that Spotify
/// hasn't answered. An engine that was told to end does so meanwhile.
const LAST_EDITS: Duration = Duration::from_millis(2500);

/// A release's number comes from the script that builds it.
pub const VERSION: &str = match option_env!("TINT_VERSION") {
    Some(version) => version,
    None => env!("CARGO_PKG_VERSION"),
};

/// The window's state, over what this computer keeps in `vault`.
pub fn window(vault: Vault, computer: Arc<dyn Computer>) -> Tint {
    let kept = vault.load::<Settings>(SETTINGS).unwrap_or_default().held();
    let mut settings = kept.clone();
    // A copy with no developer app built in, as every release is, goes on with the one the sign-in is
    // of. It is written down with the settings, for signing out forgets the sign-in.
    if client_id(settings.client_id.as_deref()).is_none() {
        settings.client_id = vault.client_id().as_deref().and_then(ClientId::parse).map(|id| id.as_str().to_owned());
    }
    let mut app = Tint::new(Live::new(vault.clone(), computer, kept));
    app.scrolls_along = crate::front::scrolls_along();
    app.library.account = Some(Account::SignedOut(None));
    app.developer = developer(settings.client_id.as_deref());
    app.version = VERSION.into();
    app.web_address = crate::catalog::web_address;
    app.settings = settings;
    looks::restore(&vault, &mut app);
    app.engine.stage = Stage::Off;
    app
}

/// Where the window was when it was last closed.
pub fn place(vault: &Vault) -> Option<Place> {
    vault.load(PLACE)
}

/// `App::on_placement`. Nothing a view reads, so a window being dragged isn't built again.
pub fn placed(app: &mut Tint, now: WindowPlacement, tx: &mut Tx) -> bool {
    if let Some(live) = app.backend::<Live>() {
        let due = tx.clock() + KEEP_AFTER;
        live.moved = Some((now, due));
        tx.wake_at_key(PLACED, due);
    }
    false
}

/// What finds a song's cover and its words.
pub type Company = (Covers, Words);

pub struct Live {
    vault: Vault,
    errands: Errands,
    wake: Option<Waker>,
    login: Option<Login>,
    session: Option<Session>,
    youtube: YouTube,
    /// The site's songs have covers and words with nobody signed in to Spotify, whose
    /// session looks for them otherwise.
    company: Option<Company>,
    find_company: Box<dyn Fn(&Waker) -> Company>,
    /// What hears the player here, on a computer where it can.
    sound: Option<Sound>,
    /// Where the site's page has to be quiet by itself for the equalizer.
    hush: Option<Arc<Hush>>,
    /// What the look that picks itself has to be told.
    looks: Looks,
    /// What was found out about how loud the parts of songs are.
    reliefs: Reliefs,
    /// What the system shows of the song here, and its media keys.
    media: Option<Media>,
    /// The keyboard's, on a computer that lets them be changed.
    lamps: Option<Box<dyn Lamps>>,
    /// Whether a newer Tint is out.
    updates: Updates,
    /// What was played in Tint on this computer, whoever was signed in.
    history: Keeper,
    recorder: Recorder,
    /// When the song that is on is due to count as played, on the app clock.
    counts_at: Option<f64>,
    asleep: bool,
    /// The numbers for Stats, being worked out.
    counted: Option<mpsc::Receiver<Own>>,
    /// When they are yesterday's, on the app clock, while their page is open.
    turns_at: Option<f64>,
    /// What to say once the sign-in from before a failed one is back.
    after: Option<String>,
    /// The settings as last seen, and when they are due to be written.
    seen: Settings,
    keep_at: Option<f64>,
    /// The window's place as it is kept, and where it has been moved since.
    place: Option<Place>,
    moved: Option<(WindowPlacement, f64)>,
}

/// What a helper thread brings: the account it can open, if any.
struct Arrived {
    setup: Option<(Setup, Covers)>,
    has_key: bool,
}

struct Login {
    result: mpsc::Receiver<Result<Arrived, String>>,
    /// Where the browser was sent, for a listener who closed it.
    address: Arc<Mutex<Option<String>>>,
    cancel: Arc<Mutex<Option<Cancel>>>,
    /// What it brings is not to be kept any more.
    given_up: Arc<AtomicBool>,
    /// In the browser, not from this computer.
    asked: bool,
}

impl Drop for Login {
    fn drop(&mut self) {
        if let Some(cancel) = self.cancel.lock().unwrap().take() {
            cancel.cancel();
        }
    }
}

/// Which Spotify developer app to sign in through. The ID is public (the sign-in
/// is PKCE, which has no secret), but this one is the owner's, so it is never in
/// the repository: a build takes it from its environment.
fn client_id(chosen: Option<&str>) -> Option<ClientId> {
    let told = env::var("FLOE_SPOTIFY_CLIENT_ID").ok();
    let beside = || [".spotify-client-id", "../.spotify-client-id"].into_iter().find_map(|file| fs::read_to_string(file).ok());
    let built_in = option_env!("FLOE_SPOTIFY_CLIENT_ID").map(str::to_owned);
    told.or_else(|| chosen.map(str::to_owned)).or_else(|| built_in.or_else(beside)).as_deref().and_then(ClientId::parse)
}

fn developer(chosen: Option<&str>) -> DeveloperApp {
    DeveloperApp {
        id: client_id(chosen).map(|id| id.as_str().to_owned()),
        built_in: client_id(None).is_some(),
        redirect: Endpoints::REDIRECT_URI.into(),
    }
}

/// Another sign-in that was just given up lets go of the port it listened on within a few hundredths of a second.
const LETS_GO: Duration = Duration::from_millis(400);

/// Has the listener sign in in the browser, where `open` shows them the page. `cancel` is held by whoever waits
/// for it: once nobody does, it is over.
pub(crate) fn authorize(
    tokens: Tokens,
    id: &ClientId,
    cancel: &Arc<Mutex<Option<Cancel>>>,
    open: impl FnOnce(&str) -> bool,
) -> Result<Client, String> {
    // Everything at once: a song started inside a playlist, Queue and Devices,
    // and changing a playlist each need a scope, and asking for them one by one
    // would send the listener to the browser three times.
    let since = Instant::now();
    let begun = loop {
        match tokens.begin_sign_in(id, Access::Everything) {
            Err(SignInError::PortUnavailable { .. }) if since.elapsed() < LETS_GO => thread::sleep(LETS_GO / 10),
            begun => break begun,
        }
    };
    let sign_in = begun.map_err(|error| match error {
        SignInError::PortUnavailable { .. } => "The Spotify callback port is in use. Finish the other sign-in and try again.",
        _ => "Could not begin Spotify sign-in.",
    })?;
    {
        let mut handle = cancel.lock().unwrap();
        if Arc::strong_count(cancel) == 1 {
            return Err("Sign-in cancelled.".into());
        }
        *handle = Some(sign_in.cancel_handle());
    }
    if !open(sign_in.url()) {
        return Err("Could not open the system browser.".into());
    }
    sign_in.finish(SIGN_IN_TIMEOUT).map_err(|error| match error {
        SignInError::TimedOut => "Spotify sign-in timed out. Try again.",
        SignInError::Denied(_) | SignInError::Cancelled => "Spotify sign-in was cancelled.",
        _ => "Spotify sign-in failed. Check the client ID and registered redirect URI.",
    })?;
    Ok(Client::new(&tokens))
}

/// What is needed of the sound of `source`, the player on this computer. Nothing, while no song
/// plays here.
fn wants(state: &State, source: Option<Source>) -> Wants {
    let player = &state.player;
    let playing = source.is_some() && matches!(player.transport.playback, Playback::Playing | Playback::Loading);
    let sounding = player.transport.playback == Playback::Playing && player.volume > 0.0;
    // Spotify's own app says where it is over the network, late, and mostly it is on a phone.
    let ours = playing && source != Some(Source::Spotify);
    let lacks = |uri: &str| state.relief.lacks(uri, player.position_ms(state.now), player.duration_ms());
    let equalizer = &state.settings.equalizer;
    // Each output has a sound of its own, once there is one worth keeping apart. The equalizer's
    // page names the output it is set for, whether or not anything plays.
    let kept = playing && (equalizer.on || !equalizer.outputs.is_empty());
    let named = state.visible && state.preferences.open == Some(Section::Equalizer);
    Wants {
        source,
        playing,
        sounding,
        seen: state.moves_with_music(),
        song: player.generation,
        returns: state.returns,
        lacks: ours && sounding && player.track.as_ref().is_some_and(|track| lacks(&track.uri)),
        remembers: state.remembers_songs(),
        equalizer: equalizer.voice(),
        outputs: state.engine.equalizer && (kept || named),
        ..Wants::default()
    }
}

impl Login {
    fn on_a_thread(wake: Waker, asked: bool, work: impl FnOnce(&Arc<Mutex<Option<Cancel>>>) -> Result<Arrived, String> + Send + 'static) -> Login {
        let (sender, result) = mpsc::channel();
        let cancel = Arc::new(Mutex::new(None));
        let handle = cancel.clone();
        thread::spawn(move || {
            let outcome = work(&handle);
            if sender.send(outcome).is_ok() {
                wake();
            }
        });
        Login { result, address: Arc::default(), cancel, given_up: Arc::default(), asked }
    }

    /// Signs in through the browser.
    fn begin(wake: Waker, vault: Vault, history: Keeper, computer: Arc<dyn Computer>, id: ClientId) -> Login {
        let given_up = Arc::<AtomicBool>::default();
        let kept = Wanted { vault: vault.clone(), given_up: given_up.clone() };
        let address = Arc::<Mutex<Option<String>>>::default();
        let sent = address.clone();
        let mut login = Login::on_a_thread(wake.clone(), true, move |cancel| {
            let browse = |url: &str| {
                *sent.lock().unwrap() = Some(url.to_owned());
                computer.browse(url)
            };
            let client = authorize(Tokens::new(Endpoints::spotify(), kept), &id, cancel, browse)?;
            // It may be somebody else than the last time.
            shelf::forget(&vault);
            vault.flush();
            let covers = Covers::kept(&vault, wake);
            Ok(Arrived { has_key: vault.soloist_key().is_some(), setup: Some((Setup::new(client, vault, history), covers)) })
        });
        (login.given_up, login.address) = (given_up, address);
        login
    }

    /// Picks up the sign-in this computer remembers. It asks Spotify nothing:
    /// the library's first requests find out whether it still holds.
    fn restore(wake: Waker, vault: Vault, history: Keeper) -> Login {
        Login::on_a_thread(wake.clone(), false, move |_| {
            let signed_in = GrantStore::load(&vault).is_some();
            let setup = signed_in.then(|| {
                // First: they are decoded while the library is read and the window made.
                let covers = Covers::kept(&vault, wake);
                (Setup::new(Client::new(&Tokens::new(Endpoints::spotify(), vault.clone())), vault.clone(), history), covers)
            });
            Ok(Arrived { has_key: vault.soloist_key().is_some(), setup })
        })
    }
}

impl Live {
    fn new(vault: Vault, computer: Arc<dyn Computer>, settings: Settings) -> Live {
        let browser = computer.clone();
        let youtube = YouTube::new(vault.clone(), Box::new(move |url| {
            let (browser, url) = (browser.clone(), url.to_owned());
            thread::spawn(move || browser.browse(&url));
        }));
        let covers = vault.clone();
        let company = move |wake: &Waker| {
            let vault = covers.clone();
            (Covers::new(move || artwork::Source::new(&vault), wake.clone()), Words::new(lyrics::Source::lrclib(), wake.clone()))
        };
        Live {
            history: Keeper::new(vault.clone()),
            looks: Looks::new(vault.clone()),
            reliefs: Reliefs::new(vault.clone()),
            updates: Updates::new(vault.clone(), computer.clone()),
            place: place(&vault),
            vault,
            errands: Errands::new(computer),
            wake: None,
            login: None,
            session: None,
            youtube,
            company: None,
            find_company: Box::new(company),
            sound: None,
            hush: None,
            media: None,
            lamps: None,
            recorder: Recorder::default(),
            counts_at: None,
            turns_at: None,
            asleep: false,
            counted: None,
            after: None,
            seen: settings,
            keep_at: None,
            moved: None,
        }
    }

    /// With an account open already, as after a sign-in.
    #[cfg(test)]
    pub fn over(session: Session, vault: Vault, wake: Waker) -> Live {
        Live::on(Arc::new(crate::computer::Bare), session, vault, wake)
    }

    #[cfg(test)]
    pub fn on(computer: Arc<dyn Computer>, session: Session, vault: Vault, wake: Waker) -> Live {
        let media = Some(Media::new(computer.clone(), wake.clone()));
        Live { session: Some(session), wake: Some(wake), media, ..Live::new(vault, computer, Settings::default()) }
    }

    /// With a made-up page for the site, and made-up covers and words for its songs.
    #[cfg(test)]
    pub fn beside(self, youtube: YouTube, find_company: Box<dyn Fn(&Waker) -> Company>) -> Live {
        Live { youtube, find_company, ..self }
    }

    /// Gives the sound to the service last started, as the Mac does: the other one
    /// stops, and the bar shows what the one that has it plays.
    fn settle(&mut self, state: &mut State) -> bool {
        let (shown, sounds) = (state.player.service == Service::YouTubeMusic, self.youtube.sounds());
        if shown && !sounds {
            state.player.clear();
            if let Some(session) = &mut self.session {
                session.come_back(state);
            }
            return true;
        }
        if sounds && !shown && let Some(session) = &mut self.session {
            session.step_aside(state);
        }
        self.youtube.show(state)
    }

    fn accompany(&mut self, state: &mut State) -> bool {
        let Some(wake) = self.wake.as_ref().filter(|_| self.youtube.sounds()) else { return false };
        let (covers, words) = self.company.get_or_insert_with(|| (self.find_company)(wake));
        // As in the session: nobody reads the words behind a hidden window.
        let read = state.visible || state.has_words();
        (read && words.poll(&mut state.player)) | covers.poll(state)
    }

    fn clear(&mut self, state: &mut State, error: Option<String>) {
        if let Some(login) = self.login.take() {
            login.given_up.store(true, Ordering::Release);
        }
        self.session = None;
        self.after = None;
        // YouTube Music's page and its song have nothing to do with who is signed in here.
        let (service, surface) = (state.nav.service(), state.nav.surface());
        state.nav = Default::default();
        state.nav.show_service(service);
        if state.player.service == Service::YouTubeMusic {
            state.nav.show(surface);
        } else {
            state.player.clear();
        }
        state.toolbar.open = None;
        state.connect = Connect::default();
        state.search = Default::default();
        state.engine.stage = Stage::Off;
        state.stats.forget_account();
        state.art.clear();
        state.saved.clear();
        state.browse.clear();
        state.library = Library { account: Some(Account::SignedOut(error)), ..Library::default() };
    }

    /// Ends the library's sign-in, and one that is only kept with it.
    fn forget(&mut self, state: &mut State) {
        if let Some(session) = &self.session {
            session.sign_out();
        }
        self.clear(state, None);
        forget_searches(&self.vault);
        shelf::forget(&self.vault);
        GrantStore::clear(&self.vault);
    }

    fn restore(&mut self, state: &mut State, after: Option<String>) {
        let Some(wake) = self.wake.clone().filter(|_| self.vault.is_open()) else { return };
        state.library.account = Some(Account::Restoring);
        self.after = after;
        self.login = Some(Login::restore(wake, self.vault.clone(), self.history.clone()));
    }

    fn look_for_soloist(&mut self, state: &mut State) {
        if let Some(wake) = &self.wake {
            self.errands.look(state.settings.soloist.clone().map(Into::into), &mut state.engine, wake);
        }
    }

    /// A Soloist that wasn't there, or was past its days, can be started once
    /// one is.
    fn heard(&mut self, state: &mut State, news: News) {
        if news == News::Installed {
            self.look_for_soloist(state);
        }
        let ready = match state.engine.stage {
            Stage::NoEngine => news == News::Looked && state.engine.found.is_some(),
            Stage::Expired => news == News::Installed,
            _ => false,
        };
        if ready && state.settings.plays_here && let Some(session) = &mut self.session {
            session.send(state, Intent::Reconnect);
        }
    }

    /// What can be got ready before there is an account to play for.
    fn prepare(&mut self, state: &mut State, intent: Intent) {
        match intent {
            Intent::PlayHere(on) => state.settings.plays_here = on,
            Intent::SoloistKey(key) => {
                (state.settings.plays_here, state.engine.has_key) = (key.is_some(), key.is_some());
                self.vault.set_soloist_key_later(key.map(|Secret(key)| key));
            }
            _ => {}
        }
    }

    /// Works out the listener's own numbers again, as of `now`, a time of day like `record`'s.
    /// `clock` is the same moment on the app clock.
    fn count(&mut self, clock: f64, now: f64) {
        if let Some(wake) = &self.wake {
            self.counted = Some(self.history.count(now, wake));
        }
        let days = Calendar::local();
        self.turns_at = Some(clock + days.midnight(days.day(now) + 1) - now);
    }

    /// What the bar shows plays on this computer: the site always does, whoever is
    /// signed in, and Spotify may play on a speaker or a phone.
    fn plays_here(&self) -> bool {
        self.youtube.sounds() || self.session.as_ref().is_some_and(Session::plays_here)
    }

    /// Where the window has the cover of the song on the bar from, the site's too: `catch_up` leaves it to
    /// the session while there is one. Asked for anew each time, for a sign-in brings another.
    fn cover_source(&self) -> Option<Arc<dyn Fetch>> {
        let beside = || self.company.as_ref().map(|(covers, _)| covers.source());
        self.session.as_ref().map(Session::cover_source).or_else(beside)
    }

    /// Follows what plays on this computer into its listening history. What another
    /// device plays is Spotify's to count. `now` is the time of day, in seconds since 1970.
    pub fn record(&mut self, state: &State, now: f64) {
        let song = state.player.track.as_ref().filter(|_| self.plays_here());
        // The clock on the wall goes on while the computer sleeps, and the song doesn't.
        let playing = state.player.transport.playback == Playback::Playing && !self.asleep;
        if let Some(play) = self.recorder.follow(song, playing, now) {
            self.history.keep(play);
            if state.nav.current() == &Route::Stats {
                self.count(state.now, now);
            }
        }
        self.counts_at = self.recorder.wait(now).map(|left| state.now + left);
    }

    /// Whose sound there is to listen to: the site's while it plays, Soloist's while the bar is
    /// its, and otherwise that of Spotify's own app, which may be the other device that plays.
    pub fn source(&self) -> Option<Source> {
        if self.youtube.sounds() {
            // A page that doesn't say who plays it is the Mac's, and the sound's own thread looks.
            return Some(self.youtube.process().map_or(Source::WebView, Source::Process));
        }
        let session = self.session.as_ref()?;
        session.sound().or_else(|| session.steers().then_some(Source::Spotify))
    }

    /// Tells the sound's thread what is wanted of it.
    fn listen(&mut self, state: &mut State) -> bool {
        let source = self.source();
        if let Some(hush) = &self.hush {
            if let Some((question, turned)) = self.youtube.hushed() {
                hush.answer(question, turned);
            }
            self.youtube.hush(hush.order(self.youtube.process()));
        }
        let Some(sound) = &mut self.sound else { return false };
        let (jumps, spot) = sound.follow(&state.player, state.now);
        let moved = sound.moved();
        let elsewhere = moved.is_some();
        if let Some(output) = moved {
            state.settings.equalizer.go_to(&output.id);
            state.engine.output = Some(output.name);
        }
        let wants = wants(state, source);
        sound.want(Wants { jumps, spot, lacks: wants.lacks && !self.youtube.advert(), ..wants });
        // Only a Mac asks its owner first. Elsewhere a player that isn't heard is a quiet one.
        let now = (sound.standing(), cfg!(target_os = "macos") && sound.is_deaf());
        let before = (state.engine.shaping, state.engine.unheard);
        (state.engine.shaping, state.engine.unheard) = now;
        now != before || elsewhere
    }

    /// Does what was asked for with the media keys, as if it had been pressed in the window.
    fn keys(&mut self, state: &mut State) -> bool {
        let mut pressed = false;
        while let Some(intent) = self.media.as_mut().and_then(|media| media.pressed(state)) {
            if state.steered(&intent) {
                self.send(state, intent);
            }
            pressed = true;
        }
        pressed
    }

    /// Keeps the listener's settings, and where they put the window, a moment after
    /// they last changed them.
    fn keep(&mut self, state: &State) {
        if self.seen != state.settings {
            self.seen = state.settings.clone();
            self.keep_at = Some(state.now + KEEP_AFTER);
        }
        if self.keep_at.is_some_and(|due| state.now >= due) {
            self.keep_at = None;
            self.vault.save_later(SETTINGS, &self.seen);
        }
        if self.moved.as_ref().is_some_and(|(_, due)| state.now >= *due) {
            self.keep_place();
        }
    }

    fn keep_place(&mut self) {
        let Some((now, _)) = self.moved.take() else { return };
        let place = Place::after(self.place, now);
        if place != self.place {
            self.place = place;
            self.vault.save_later(PLACE, &place);
        }
    }
}

impl Backend for Live {
    fn start(&mut self, state: &mut State, wake: Waker) {
        self.youtube.start(wake.clone());
        if let Some(desk) = self.errands.computer.desk() {
            state.engine.equalizer = desk.takes_over();
            self.hush = desk.hush().inspect(|hush| hush.wakes(wake.clone()));
            let (hearing, vault) = (state.hearing.clone(), self.vault.clone());
            self.sound = Some(Sound::new(desk, Ears {
                hear: Box::new(move |frame| hearing.hear(frame)),
                relief: state.relief.clone(),
                known: self.vault.load(HEARS).unwrap_or(false),
                remember: Box::new(move |known| vault.save_later(HEARS, &known)),
                wake: wake.clone(),
            }));
        }
        self.media = Some(Media::new(self.errands.computer.clone(), wake.clone()));
        self.lamps = self.errands.computer.lamps(wake.clone());
        state.keyboard = if self.lamps.is_some() { Keyboard::Unknown } else { Keyboard::Dark };
        self.updates.start(state, wake.clone());
        self.wake = Some(wake);
        self.restore(state, None);
    }

    fn send(&mut self, state: &mut State, intent: Intent) {
        let Some(intent) = self.youtube.send(state, intent) else {
            self.settle(state);
            return;
        };
        if matches!(intent, Intent::Play(_)) && self.session.is_some() && self.youtube.sounds() {
            self.youtube.stop();
            self.settle(state);
        }
        // Counted whoever is signed in: the page shows it to nobody's account.
        if let Intent::Show { route, .. } = &intent {
            self.turns_at = None;
            if *route == Route::Stats {
                self.count(state.now, tint_history::now());
            }
        }
        match intent {
            Intent::Sleep(asleep) => {
                self.asleep = asleep;
                self.record(state, tint_history::now());
                // The app clock may have stood still meanwhile, and another day begun.
                if !asleep && self.turns_at.is_some() {
                    self.count(state.now, tint_history::now());
                }
                if let Some(session) = &mut self.session {
                    session.send(state, Intent::Sleep(asleep));
                }
            }
            Intent::GrantConnect => {
                let Some(wake) = self.wake.clone() else { return };
                if let Some(login) = &self.login {
                    // The browser was closed, or is behind something: the same page once more.
                    if let Some(address) = login.address.lock().unwrap().clone() {
                        let computer = self.errands.computer.clone();
                        thread::spawn(move || computer.browse(&address));
                    }
                    return;
                }
                let Some(id) = client_id(state.settings.client_id.as_deref()) else {
                    self.clear(state, Some(NO_CLIENT_ID.into()));
                    return;
                };
                let section = state.toolbar.open;
                self.clear(state, None);
                state.nav.show_service(Service::Spotify);
                state.nav.select(Route::Home);
                state.library.account = Some(Account::Authorizing);
                state.connect.available = true;
                state.connect.loading = true;
                state.toolbar.open = section;
                self.login = Some(Login::begin(wake, self.vault.clone(), self.history.clone(), self.errands.computer.clone(), id));
            }
            Intent::DisconnectAccount => {
                let gave_up = self.login.as_ref().is_some_and(|login| login.asked);
                if let Some(session) = &self.session {
                    session.sign_out();
                }
                self.clear(state, None);
                if gave_up {
                    self.restore(state, None);
                } else {
                    forget_searches(&self.vault);
                    shelf::forget(&self.vault);
                }
            }
            Intent::ClientId(id) => {
                state.settings.client_id = id.as_deref().and_then(ClientId::parse).map(|id| id.as_str().to_owned());
                let used = developer(state.settings.client_id.as_deref());
                if used.id != state.developer.id {
                    // A sign-in belongs to the app that gave it, and so does the one from
                    // before that is kept while another waits for the browser.
                    self.forget(state);
                }
                state.developer = used;
            }
            Intent::LogOut => {
                (state.settings.plays_here, state.engine.has_key) = (false, false);
                self.vault.set_soloist_key_later(None);
                crate::engine::forget(self.session.as_mut().and_then(Session::part), &self.vault);
                self.forget(state);
            }
            Intent::FindEngine => self.look_for_soloist(state),
            Intent::InstallEngine => {
                if let Some(wake) = &self.wake {
                    self.errands.install(&mut state.engine, wake);
                }
            }
            Intent::Open(link) => self.errands.open(link),
            // The site's songs have their words from beside the session.
            Intent::FindLyrics if self.youtube.sounds() => {
                if let Some((_, words)) = &mut self.company {
                    words.again(&mut state.player);
                }
            }
            Intent::Genres(question) => self.looks.ask(state, question, self.session.as_ref().map(Session::client), self.wake.as_ref()),
            Intent::Updates(action) => self.updates.send(state, action, tint_history::now()),
            Intent::Library(Action::Allow(on)) => {
                let computer = self.errands.computer.clone();
                if let Some(session) = &mut self.session {
                    session.allow(state, on, move |address| computer.browse(address));
                }
            }
            other => match &mut self.session {
                Some(session) => session.send(state, other),
                None => self.prepare(state, other),
            },
        }
    }

    fn poll(&mut self, state: &mut State) -> bool {
        let now = tint_history::now();
        state.leads = crate::front::leads();
        state.screen = crate::place::screen();
        let changed = self.keys(state) | self.catch_up(state) | self.updates.poll(state, now);
        // Last, so that all three are told of a song that has just started.
        self.record(state, now);
        let (here, covers) = (self.plays_here(), self.cover_source());
        if let Some(media) = &mut self.media {
            media.follow_from(state, here, covers);
        }
        let changed = changed | self.light(state);
        self.looks.poll(state);
        self.reliefs.follow(state, self.wake.as_ref());
        self.listen(state) | changed
    }

    fn wake_at(&self) -> Option<f64> {
        let session = self.session.as_ref().and_then(Session::wake_at);
        let moved = self.moved.as_ref().map(|(_, due)| *due);
        let covers = self.company.as_ref().and_then(|(covers, _)| covers.wake_at());
        [session, covers, self.keep_at, self.counts_at, self.turns_at, moved, self.youtube.wake_at(), self.looks.wake_at()].into_iter().flatten().reduce(f64::min)
    }

    fn quit(&mut self, state: &mut State) -> Option<Farewell> {
        self.login = None;
        // A download has until the end to take its folder with it.
        self.updates.cancel(state);
        // Before the player ends: it gets its voice back first.
        self.sound = None;
        self.reliefs.close();
        self.media = None;
        self.lamps = None;
        self.youtube.close(state);
        if self.keep_at.take().is_some() || self.seen != state.settings {
            self.vault.save_later(SETTINGS, &state.settings);
        }
        self.keep_place();
        self.looks.keep(state);
        if let Some(session) = &mut self.session {
            session.keep_searches(state);
            session.keep_song(state, true);
        }
        self.vault.flush();
        // The song that is on ends with the program.
        if let Some(play) = self.recorder.follow(None, false, tint_history::now()) {
            self.history.keep(play);
        }
        self.history.flush();
        if let Some(session) = &mut self.session {
            session.silence();
        }
        self.updates.quit();
        // An engine doesn't outlive the program that runs it, and a playlist changed a
        // moment ago is changed at Spotify too.
        let edits = self.session.as_mut().and_then(Session::unfinished);
        (edits.is_some() || crate::engine::leaving()).then(|| {
            Box::new(move || {
                if let Some(edits) = edits {
                    let _ = edits.recv_timeout(LAST_EDITS);
                }
                crate::engine::see_out();
            }) as Farewell
        })
    }
}

impl Live {
    /// Has the keyboard lit in the cover's colour, where there is a way to it.
    fn light(&mut self, state: &mut State) -> bool {
        let Some(lamps) = &mut self.lamps else { return false };
        let known = lamps.show(state.lamp(), state.leads);
        std::mem::replace(&mut state.keyboard, known) != known
    }

    /// Takes in what other threads brought.
    fn catch_up(&mut self, state: &mut State) -> bool {
        self.keep(state);
        // A page of today's numbers left open past midnight.
        if self.turns_at.is_some_and(|turns| state.now >= turns) {
            self.count(state.now, tint_history::now());
        }
        let mut heard = self.youtube.hear(state);
        // The window's own keys, pressed while the site's page had the keyboard. They are for whoever plays.
        while let Some(intent) = self.youtube.pressed() {
            if state.steered(&intent) {
                self.send(state, intent);
            }
            heard = true;
        }
        let mut changed = self.settle(state) | heard;
        if let Some(own) = self.counted.as_ref().and_then(|counted| counted.try_recv().ok()) {
            self.counted = None;
            state.stats.own = Some(own);
            changed = true;
        }
        while let Some(news) = self.errands.poll(&mut state.engine) {
            self.heard(state, news);
            changed = true;
        }
        if let Some(login) = &self.login {
            let outcome = match login.result.try_recv() {
                Ok(result) => result,
                Err(mpsc::TryRecvError::Empty) => return self.accompany(state) | changed,
                Err(mpsc::TryRecvError::Disconnected) => Err("Spotify sign-in stopped. Try again.".into()),
            };
            let asked = login.asked;
            self.login = None;
            match outcome {
                Ok(Arrived { setup, has_key }) => {
                    state.engine.has_key = has_key;
                    let after = self.after.take();
                    match setup {
                        Some((setup, covers)) => {
                            self.company = None;
                            let session = self.session.insert(Session::open(setup, covers, state, self.wake.clone().expect("a login needs one")));
                            state.player.notice = after.map(tint_ui::player::Notice::Message);
                            // With the covers that are there already: the window's first picture is next.
                            session.poll(state);
                        }
                        None => self.clear(state, after),
                    }
                }
                Err(message) => {
                    self.clear(state, Some(message.clone()));
                    if asked {
                        self.restore(state, Some(message));
                    }
                }
            }
            return true;
        }
        let Some(session) = &mut self.session else { return self.accompany(state) | changed };
        if session.expired() {
            self.clear(state, Some("Spotify authorization expired. Connect again to continue.".into()));
            return true;
        }
        changed |= session.poll(state);
        // There is no library to open, and what to do about that is said where they signed in. The sign-in
        // is kept: once they are let in, the next start opens it.
        if let Some(why) = session.shut_out() {
            self.clear(state, Some(why.into()));
            return true;
        }
        if self.youtube.sounds() && session.called() {
            self.youtube.stop();
            changed |= self.settle(state);
        }
        self.youtube.match_volume(state);
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::computer::Bare;
    use crate::session::searches;
    use std::time::Instant;
    use tint_ui::model::Track;
    use tint_ui::search::Past;
    use tint_web::Grant;

    struct Folder(std::path::PathBuf);

    impl Folder {
        fn new(name: &str) -> Folder {
            let folder = env::temp_dir().join(format!("tint-rune-account-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&folder);
            Folder(folder)
        }

        fn vault(&self) -> Vault {
            Vault::at(self.0.join("Rune"))
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// The window's backend, polled as its frames would.
    struct Bench {
        live: Live,
        state: State,
        woken: mpsc::Receiver<()>,
    }

    impl Bench {
        fn open(vault: Vault) -> Bench {
            Bench::on(vault, Arc::new(Bare))
        }

        fn on(vault: Vault, computer: Arc<dyn Computer>) -> Bench {
            let app = window(vault.clone(), computer.clone());
            let mut state = State::default();
            state.settings = app.settings.clone();
            state.library.account = app.library.account.clone();
            let (sender, woken) = mpsc::channel();
            let sender = Mutex::new(sender);
            let mut live = Live::new(vault, computer, app.settings.clone());
            live.start(&mut state, Arc::new(move || {
                let _ = sender.lock().unwrap().send(());
            }));
            Bench { live, state, woken }
        }

        fn at(&mut self, now: f64) {
            self.state.now = now;
            self.live.poll(&mut self.state);
        }

        fn wait(&mut self, what: &str, done: impl Fn(&Bench) -> bool) {
            let deadline = Instant::now() + Duration::from_secs(5);
            while !done(self) {
                assert!(Instant::now() < deadline, "never happened: {what}. {:?}, {:?}", self.state.library.account, self.state.engine);
                let _ = self.woken.recv_timeout(Duration::from_millis(20));
                self.at(self.state.now);
            }
        }

        fn until(&mut self, account: &Account) {
            self.wait("the account", |bench| bench.state.library.account.as_ref() == Some(account));
        }

        fn send(&mut self, intent: Intent) {
            self.live.send(&mut self.state, intent);
        }
    }

    /// A computer Homebrew can put a Soloist on, or can't. It runs nothing.
    #[derive(Default)]
    struct Shelf {
        soloist: Mutex<Option<String>>,
        refuses: Option<&'static str>,
        asked: Mutex<Vec<String>>,
    }

    impl Computer for Shelf {
        fn soloist(&self, named: Option<std::path::PathBuf>) -> Option<String> {
            named.map(|path| path.display().to_string()).or_else(|| self.soloist.lock().unwrap().clone())
        }

        fn homebrew(&self) -> bool {
            true
        }

        fn install(&self, upgrade: bool) -> Result<(), String> {
            self.asked.lock().unwrap().push(if upgrade { "upgrade" } else { "install" }.into());
            if let Some(why) = self.refuses {
                return Err(why.into());
            }
            *self.soloist.lock().unwrap() = Some(if upgrade { "2.0 (made up)" } else { "1.0 (made up)" }.into());
            Ok(())
        }

        fn browse(&self, address: &str) -> bool {
            self.asked.lock().unwrap().push(address.into());
            true
        }
    }

    /// The listener gives another developer app's ID while a sign-in waits for the browser. The
    /// account from before went with its app, and isn't there again at the next start.
    #[test]
    fn a_sign_in_goes_with_its_developer_app_even_behind_the_browser() {
        let folder = Folder::new("app");
        let mut bench = Bench::open(folder.vault());
        bench.until(&Account::SignedOut(None));
        let grant = Grant { client_id: "0123456789abcdef0123456789abcdef".into(), refresh_token: "made-up".into(), scope: None };
        folder.vault().save(&grant);
        let (answer, browser) = mpsc::channel::<()>();
        let login = Login::on_a_thread(Arc::new(|| {}), true, move |_| {
            let _ = browser.recv();
            Err("the browser".into())
        });
        let given_up = login.given_up.clone();
        bench.live.login = Some(login);
        bench.send(Intent::ClientId(Some("fedcba9876543210fedcba9876543210".into())));
        assert_eq!(bench.state.library.account, Some(Account::SignedOut(None)));
        assert!(given_up.load(Ordering::Acquire), "what the browser brings would still be kept");
        assert_eq!(GrantStore::load(&folder.vault()), None);
        drop(answer);
    }

    /// The account's playlists and its covers are nobody else's to see.
    #[test]
    fn signing_out_takes_what_was_kept_of_the_account_along() {
        let ways = [Intent::DisconnectAccount, Intent::LogOut, Intent::ClientId(Some("fedcba9876543210fedcba9876543210".into()))];
        for (number, way) in ways.into_iter().enumerate() {
            let folder = Folder::new(&format!("sign-out-{number}"));
            let mut bench = Bench::open(folder.vault());
            bench.until(&Account::SignedOut(None));
            let kept = ["Answers", shelf::COVERS].map(|name| bench.live.vault.cache(name).unwrap());
            for folder in &kept {
                fs::create_dir_all(folder).unwrap();
                fs::write(folder.join("one"), b"made up").unwrap();
            }
            bench.send(way);
            bench.live.vault.flush();
            assert!(kept.iter().all(|folder| !folder.exists()), "the way that is number {number}");
        }
    }

    #[test]
    fn a_window_with_no_sign_in_kept_offers_to_connect() {
        let folder = Folder::new("none");
        let mut bench = Bench::open(folder.vault());
        assert_eq!(bench.state.library.account, Some(Account::Restoring));
        bench.until(&Account::SignedOut(None));
        // And one with nowhere to look doesn't look.
        assert_eq!(Bench::open(Vault::default()).state.library.account, Some(Account::SignedOut(None)));
    }

    #[test]
    fn a_retired_page_opens_at_home_without_resetting_other_choices() {
        let folder = Folder::new("retired-page");
        let vault = folder.vault();
        vault.save_later(SETTINGS, &serde_json::json!({"last_page": "Mix", "mix": {"mood": "happy"}, "glass": 0.49}));
        vault.flush();
        let app = window(vault, Arc::new(Bare));
        assert_eq!(app.nav.current(), &Route::Home);
        assert_eq!(app.settings.glass, 0.49);
        assert!(serde_json::to_value(&app.settings).unwrap().get("mix").is_none());
    }

    #[test]
    fn what_the_listener_set_is_there_the_next_time_and_written_once_a_change_is_over() {
        let folder = Folder::new("settings");
        let mut bench = Bench::open(folder.vault());
        bench.until(&Account::SignedOut(None));
        for step in 0..20u8 {
            bench.state.settings.glass = 0.3 + f32::from(step) * 0.01;
            bench.at(1.0 + f64::from(step) * 0.05);
        }
        let due = bench.live.wake_at().expect("a change to write");
        bench.live.vault.flush();
        assert!(!folder.0.join("Rune").join(SETTINGS).exists(), "a drag isn't twenty files");
        bench.at(due);
        assert_eq!(bench.live.wake_at(), None);
        bench.live.vault.flush();
        assert!((window(folder.vault(), Arc::new(Bare)).settings.glass - 0.49).abs() < 1e-6);
        // Quitting doesn't wait for a change to be over.
        bench.state.settings.plays_here = true;
        bench.live.quit(&mut bench.state);
        assert!(window(folder.vault(), Arc::new(Bare)).settings.plays_here);
    }

    #[test]
    fn the_window_opens_where_it_was_left() {
        let folder = Folder::new("place");
        let mut app = window(folder.vault(), Arc::new(Bare));
        let mut tx = Tx::default();
        let mut at = WindowPlacement { content_size: (2720, 1720), scale: 2.0, ..WindowPlacement::default() };
        for step in 0..20 {
            at.position = (step * 10, 80);
            assert!(!placed(&mut app, at, &mut tx), "a window being dragged isn't built again");
        }
        let kept = || place(&folder.vault()).map(WindowPlacement::from);
        let live = app.backend::<Live>().unwrap();
        let mut state = State::default();
        state.now = 0.1;
        live.poll(&mut state);
        live.vault.flush();
        assert_eq!(kept(), None, "it is still being dragged");
        state.now = live.wake_at().expect("a place to write");
        live.poll(&mut state);
        live.vault.flush();
        assert_eq!(kept().map(|place| (place.position, place.content_size)), Some(((190, 80), (2720, 1720))));
        assert_eq!(live.wake_at(), None);
        // Closing the program right after a move doesn't lose it.
        at.position = (5, 6);
        placed(&mut app, at, &mut tx);
        app.backend::<Live>().unwrap().quit(&mut state);
        assert_eq!(kept().map(|place| place.position), Some((5, 6)));
    }

    /// The owner's own build has an ID built in, and the release that takes its place has none.
    #[test]
    fn a_copy_with_no_developer_app_goes_on_with_the_sign_in_s_even_after_signing_out() {
        let folder = Folder::new("release");
        let vault = folder.vault();
        let id = "0123456789abcdef0123456789abcdef";
        vault.save(&Grant { client_id: id.into(), refresh_token: "made-up".into(), scope: None });
        // Where the tests themselves are built with one, that is it.
        let known = client_id(None).map_or(id.to_owned(), |built_in| built_in.as_str().to_owned());
        let mut app = window(vault.clone(), Arc::new(Bare));
        assert_eq!(app.developer.id.as_ref(), Some(&known));
        assert!(GrantStore::load(&vault).is_some(), "the sign-in is still there to go on with");
        // Never started: it would ask the real Spotify.
        let mut state = State::default();
        state.settings = app.settings.clone();
        app.backend::<Live>().unwrap().quit(&mut state);
        GrantStore::clear(&vault);
        assert_eq!(window(vault, Arc::new(Bare)).developer.id, Some(known));
    }

    #[test]
    fn giving_up_a_sign_in_goes_back_to_the_one_that_was_kept() {
        let folder = Folder::new("back");
        let vault = folder.vault();
        let kept = Grant { client_id: "0123456789abcdef0123456789abcdef".into(), refresh_token: "made-up".into(), scope: None };
        let mut bench = Bench::open(vault.clone());
        bench.until(&Account::SignedOut(None));
        vault.save(&kept);
        let searched = [Past::Words("rain".into())];
        vault.save_later("searches.json", &searched);
        // A browser sign-in under way, as `GrantConnect` leaves it.
        let (_sender, result) = mpsc::channel();
        bench.live.login = Some(Login { result, address: Arc::default(), cancel: Default::default(), given_up: Arc::default(), asked: true });
        bench.state.library.account = Some(Account::Authorizing);
        bench.live.send(&mut bench.state, Intent::DisconnectAccount);
        assert_eq!(bench.state.library.account, Some(Account::Restoring));
        assert_eq!(GrantStore::load(&vault), Some(kept), "only signing out forgets it");
        vault.flush();
        assert_eq!(searches(&vault), searched);
        // The one coming back is not opened here: its session would ask the real Spotify.
        bench.live.login = None;
    }

    #[test]
    fn a_browser_that_was_closed_is_sent_to_the_same_sign_in_again() {
        let shelf = Arc::new(Shelf::default());
        let mut bench = Bench::on(Vault::default(), shelf.clone());
        let (_sender, result) = mpsc::channel();
        let address = Arc::new(Mutex::new(Some("https://accounts.made.up/sign-in".to_owned())));
        bench.live.login = Some(Login { result, address, cancel: Default::default(), given_up: Arc::default(), asked: true });
        bench.state.library.account = Some(Account::Authorizing);
        bench.send(Intent::GrantConnect);
        bench.wait("the browser", |_| !shelf.asked.lock().unwrap().is_empty());
        assert_eq!(*shelf.asked.lock().unwrap(), ["https://accounts.made.up/sign-in"]);
        assert!(bench.live.login.is_some() && bench.state.library.account == Some(Account::Authorizing), "the sign-in was begun anew");
    }

    #[test]
    fn a_soloist_is_found_installed_and_brought_up_to_date() {
        let shelf = Arc::new(Shelf::default());
        let mut bench = Bench::on(Vault::default(), shelf.clone());
        bench.send(Intent::FindEngine);
        // Until it has looked, nothing may say that there is none.
        assert!(bench.state.engine.looking);
        bench.wait("a look at the computer", |bench| bench.state.engine.homebrew);
        assert_eq!((bench.state.engine.found.as_ref(), bench.state.engine.looking), (None, false));
        for (asked, version) in [("install", "1.0 (made up)"), ("upgrade", "2.0 (made up)")] {
            bench.send(Intent::InstallEngine);
            assert!(bench.state.engine.installing);
            // A second press while it works asks for nothing.
            bench.send(Intent::InstallEngine);
            bench.wait(version, |bench| bench.state.engine.found.as_deref() == Some(version));
            assert_eq!((bench.state.engine.installing, &bench.state.engine.trouble), (false, &None));
            assert_eq!(std::mem::take(&mut *shelf.asked.lock().unwrap()), [asked]);
        }
        // One pointed at is looked for where it is.
        bench.state.settings.soloist = Some("/made/up/soloist".into());
        bench.send(Intent::FindEngine);
        bench.wait("the one chosen", |bench| bench.state.engine.found.as_deref() == Some("/made/up/soloist"));
        bench.send(Intent::Open(tint_ui::model::Link::AboutLyrics));
        bench.wait("the browser", |_| *shelf.asked.lock().unwrap() == ["https://lrclib.net"]);
        bench.send(Intent::Open(tint_ui::model::Link::Hearing));
        bench.wait("System Settings", |_| shelf.asked.lock().unwrap().last().is_some_and(|page| page.ends_with("?Privacy_AudioCapture")));
    }

    #[test]
    fn an_install_that_fails_says_why() {
        let shelf = Shelf { refuses: Some("No room left (made up)"), ..Shelf::default() };
        let mut bench = Bench::on(Vault::default(), Arc::new(shelf));
        bench.send(Intent::InstallEngine);
        bench.wait("the reason", |bench| bench.state.engine.trouble.is_some());
        assert_eq!(bench.state.engine.trouble.as_deref(), Some("No room left (made up)"));
        assert_eq!((bench.state.engine.installing, &bench.state.engine.found), (false, &None));
        // The next try starts clean.
        bench.send(Intent::InstallEngine);
        assert_eq!((bench.state.engine.installing, &bench.state.engine.trouble), (true, &None));
    }

    /// Each look at the sound costs something, so it is taken only for a song
    /// that plays here while something in sight moves with it.
    #[test]
    fn the_sound_is_needed_for_a_song_that_plays_here_and_is_seen_to() {
        use tint_ui::backdrop::Backdrop;
        let here = Some(Source::Process(77));
        let mut state = State::default();
        state.settings.background.now.kind = Backdrop::Fluid;
        state.player.generation = 5;
        state.player.transport.playback = Playback::Playing;
        let asked = wants(&state, here);
        assert_eq!((asked.source, asked.playing, asked.seen, asked.song), (here, true, true, 5));
        // A song on another device makes no sound here.
        assert!(!wants(&state, None).playing);
        state.player.transport.playback = Playback::Loading;
        assert!(wants(&state, here).playing, "the tap should be there when the song starts");
        for idle in [Playback::Paused, Playback::Unavailable] {
            state.player.transport.playback = idle;
            assert!(!wants(&state, here).playing);
        }
        state.settings.equalizer.on = true;
        assert!(wants(&state, here).equalizer.on);
        state.visible = false;
        assert!(!wants(&state, here).seen, "a covered window");
        state.visible = true;
        state.settings.reduce_motion = true;
        assert!(!wants(&state, here).seen, "motion turned off");
        state.settings.reduce_motion = false;
        state.settings.background.now.kind = Backdrop::Gradient;
        state.settings.visualizer.shown = false;
        assert!(!wants(&state, here).seen, "a still background");
        state.settings.visualizer.shown = true;
        assert!(wants(&state, here).seen);
    }

    /// A playhead that shows how loud a song was has it heard once, whoever looks. No other does, and neither
    /// does one that isn't there, because the visualizer's strip is in its place.
    #[test]
    fn a_song_is_heard_for_its_own_sake_only_for_a_playhead_that_shows_how_loud_it_was() {
        use tint_ui::settings::{CoverShape, Playhead, Style};
        let mut state = State::default();
        let remembers = |state: &State| wants(state, None).remembers;
        assert!(!remembers(&state), "what Tint opens with");
        for &design in Playhead::ALL {
            state.settings.playhead = design;
            assert_eq!(remembers(&state), matches!(design, Playhead::Sand | Playhead::Ridge), "{design:?}");
        }
        state.settings.playhead = Playhead::Ridge;
        state.settings.visualizer.style = Style::Normal;
        assert!(!remembers(&state), "the strip along the page's foot");
        state.settings.visualizer.shown = false;
        assert!(remembers(&state));
        (state.settings.visualizer.shown, state.settings.visualizer.style, state.settings.cover) = (true, Style::Circular, CoverShape::Card);
        assert!(!remembers(&state), "the one under the card");
    }

    #[test]
    fn what_nobody_heard_yet_of_a_song_that_plays_here_is_known() {
        use tint_ui::relief::{Relief, STEPS};
        let here = Some(Source::Process(77));
        let mut state = State::default();
        state.visible = false;
        state.player.track = Some(song("a"));
        state.player.transport.playback = Playback::Playing;
        assert!(!wants(&state, here).lacks, "nobody has looked yet what is known of it");
        // Its first half was heard some other time.
        let half = || Relief::of(|step| (step < STEPS / 2).then_some([-20.0; 3]));
        state.relief.open(Some("a".into()), half());
        assert!(wants(&state, here).lacks && !wants(&state, here).seen);
        assert!(wants(&state, Some(Source::WebView)).lacks);
        // Where Spotify's own app is in it comes late, and over the network.
        assert!(!wants(&state, Some(Source::Spotify)).lacks && !wants(&state, None).lacks);
        for silent in [Playback::Loading, Playback::Paused] {
            state.player.transport.playback = silent;
            assert!(!wants(&state, here).lacks, "{silent:?}");
        }
        state.player.transport.playback = Playback::Playing;
        state.player.volume = 0.0;
        assert!(!wants(&state, here).lacks, "turned down to nothing");
        state.player.volume = 0.5;
        // The other half is what is known.
        state.relief.open(Some("a".into()), Relief::of(|step| (step >= STEPS / 2).then_some([-20.0; 3])));
        assert!(wants(&state, here).lacks);
        state.player.clock.position_ms = 150_000.0;
        assert!(!wants(&state, here).lacks, "all that comes yet is known");
        state.player.track = Some(song("b"));
        assert!(!wants(&state, here).lacks, "what is known is another song's");
    }

    fn song(uri: &str) -> Track {
        Track {
            uri: uri.into(),
            name: "Song".into(),
            artists: Vec::new(),
            album: None,
            duration_ms: 200_000.0,
            explicit: false,
            art: None,
            playable: true,
        }
    }

    /// What was heard of a song is there when it plays again, in another run as well.
    #[test]
    fn how_loud_a_song_is_is_kept_with_the_program() {
        use tint_ui::relief::{Relief, STEPS};
        let folder = Folder::new("relief");
        let ahead = |bench: &Bench| bench.state.relief.lacks("a", 0.0, 200_000.0);
        // Nobody is signed in, and until that is known the bar is emptied once more.
        let open = || {
            let mut bench = Bench::open(folder.vault());
            bench.until(&Account::SignedOut(None));
            bench
        };
        let mut bench = open();
        bench.state.player.track = Some(song("a"));
        bench.wait("a look at what is known of it", ahead);
        bench.state.relief.add("a", |relief| {
            *relief = Relief::of(|_| Some([-20.0; 3]));
            (0..STEPS).all(|step| !relief.lacks(step, 3))
        });
        bench.live.quit(&mut bench.state);
        let mut bench = open();
        bench.state.player.track = Some(song("b"));
        bench.wait("another song", |bench| bench.state.relief.lacks("b", 0.0, 200_000.0));
        bench.state.player.track = Some(song("a"));
        // The word of it is a poll later than the thread's.
        bench.wait("the first one", |bench| !bench.state.relief.lacks("b", 0.0, 200_000.0));
        assert!(!ahead(&bench), "it has to be heard again");
    }

    /// A made-up desk: it can take the sound over, and nothing ever asks it to here.
    struct Quiet;

    impl crate::sound::Desk for Quiet {
        fn tap(&self, _: u32, _: &Arc<tint_audio::Feed>, _: Option<&Arc<crate::sound::Ring>>) -> Result<Box<dyn crate::sound::Tap>, crate::sound::Refused> {
            panic!("no song plays")
        }

        fn takes_over(&self) -> bool {
            true
        }
    }

    impl Computer for Quiet {
        fn desk(&self) -> Option<Box<dyn crate::sound::Desk>> {
            Some(Box::new(Quiet))
        }
    }

    #[test]
    fn a_computer_that_can_shape_the_sound_is_said_to() {
        assert!(!Bench::open(Vault::default()).state.engine.equalizer, "one that can't doesn't show the control");
        let mut bench = Bench::on(Vault::default(), Arc::new(Quiet));
        assert!(bench.state.engine.equalizer);
        bench.state.settings.equalizer.on = true;
        bench.state.player.transport.playback = Playback::Playing;
        bench.at(1.0);
        assert_eq!(bench.state.engine.shaping, tint_ui::model::Shaping::Idle, "there is no player here to hear");
        bench.live.quit(&mut bench.state);
        assert!(bench.live.sound.is_none(), "the player has its voice back before it ends");
    }

    /// Which output is in use costs a look a second, so it is asked for only where the equalizer
    /// has a sound to keep for it, or a page that names it.
    #[test]
    fn the_output_is_asked_for_where_the_equalizer_needs_it() {
        let here = Some(Source::Process(77));
        let mut state = State::default();
        state.engine.equalizer = true;
        state.player.transport.playback = Playback::Playing;
        assert!(!wants(&state, here).outputs, "nothing was ever set");
        state.settings.equalizer.on = true;
        assert!(wants(&state, here).outputs);
        assert!(!wants(&state, None).outputs, "nothing plays here");
        // Off on these headphones, it may be on for the speakers.
        state.settings.equalizer.go_to("speakers");
        state.settings.equalizer.go_to("headphones");
        state.settings.equalizer.on = false;
        assert!(wants(&state, here).outputs);
        state.preferences.open = Some(Section::Equalizer);
        assert!(wants(&state, None).outputs, "its page says which it is set for");
        state.visible = false;
        assert!(!wants(&state, None).outputs);
        state.visible = true;
        state.engine.equalizer = false;
        assert!(!wants(&state, here).outputs, "a computer without the equalizer");
    }

    /// Headphones and speakers seldom want the same, and each is given back what was set for it.
    #[test]
    fn another_output_brings_back_the_sound_that_was_set_for_it() {
        use tint_ui::settings::{Curve, Effect};
        #[derive(Clone)]
        struct Ports(Arc<Mutex<&'static str>>);
        impl crate::sound::Desk for Ports {
            fn tap(&self, _: u32, _: &Arc<tint_audio::Feed>, _: Option<&Arc<crate::sound::Ring>>) -> Result<Box<dyn crate::sound::Tap>, crate::sound::Refused> {
                panic!("no song plays")
            }
            fn takes_over(&self) -> bool {
                true
            }
            fn output(&self) -> Option<crate::sound::Output> {
                let name = *self.0.lock().unwrap();
                Some(crate::sound::Output { id: name.to_lowercase(), name: name.into() })
            }
        }
        impl Computer for Ports {
            fn desk(&self) -> Option<Box<dyn crate::sound::Desk>> {
                Some(Box::new(self.clone()))
            }
        }
        let folder = Folder::new("outputs");
        let ports = Ports(Arc::new(Mutex::new("Speakers")));
        let mut bench = Bench::on(folder.vault(), Arc::new(ports.clone()));
        assert_eq!(bench.state.engine.output, None);
        let named = |bench: &mut Bench, name: &'static str| {
            *ports.0.lock().unwrap() = name;
            bench.wait(name, |bench| bench.state.engine.output.as_deref() == Some(name));
        };
        bench.state.preferences.open = Some(Section::Equalizer);
        named(&mut bench, "Speakers");
        (bench.state.settings.equalizer.on, bench.state.settings.equalizer.tone) = (true, Curve::Rock.tone(false));
        named(&mut bench, "Headphones");
        assert_eq!(bench.state.settings.equalizer.curve(), Some(Curve::Rock), "new ones begin with what was set");
        (bench.state.settings.equalizer.on, bench.state.settings.equalizer.effect) = (false, Effect::Echo);
        named(&mut bench, "Speakers");
        let equalizer = &bench.state.settings.equalizer;
        assert_eq!((equalizer.on, equalizer.curve(), equalizer.effect), (true, Some(Curve::Rock), Effect::None));
        // Both are there after a restart.
        bench.at(10.0);
        bench.at(20.0);
        bench.live.quit(&mut bench.state);
        let mut kept = Bench::on(folder.vault(), Arc::new(ports.clone())).state.settings.equalizer;
        assert_eq!((kept.output.as_deref(), kept.on), (Some("speakers"), true));
        kept.go_to("headphones");
        assert_eq!((kept.on, kept.effect), (false, Effect::Echo));
    }

    #[test]
    fn a_key_and_this_computer_can_be_chosen_before_there_is_an_account() {
        let folder = Folder::new("ahead");
        let vault = folder.vault();
        let mut bench = Bench::open(vault.clone());
        bench.until(&Account::SignedOut(None));
        bench.send(Intent::PlayHere(true));
        assert!(bench.state.settings.plays_here);
        bench.send(Intent::PlayHere(false));
        bench.send(Intent::SoloistKey(Some(Secret("made-up-key".into()))));
        // A key is only given to play here with it.
        assert!(bench.state.engine.has_key && bench.state.settings.plays_here);
        bench.wait("the key is kept", |_| vault.soloist_key().as_deref() == Some("made-up-key"));
        bench.send(Intent::SoloistKey(None));
        assert!(!bench.state.engine.has_key && !bench.state.settings.plays_here);
        bench.wait("the key is forgotten", |_| vault.soloist_key().is_none());
    }

    #[test]
    fn another_developer_app_ends_the_sign_in_the_last_one_gave() {
        let mut bench = Bench::open(Vault::default());
        bench.state.developer = developer(None);
        let other = "FEDCBA9876543210fedcba9876543210";
        bench.live.send(&mut bench.state, Intent::ClientId(Some(format!(" {other}\n"))));
        assert_eq!(bench.state.settings.client_id.as_deref(), Some("fedcba9876543210fedcba9876543210"));
        bench.live.send(&mut bench.state, Intent::ClientId(Some("not an ID".into())));
        assert_eq!(bench.state.settings.client_id, None);
    }
}
