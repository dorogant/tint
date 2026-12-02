//! What the app does once its window exists: runs Soloist, follows what it plays,
//! and keeps the interface, the live background and the listening in step with it.
//!
//! Everything here lives on the interface's thread. Soloist's events arrive on its
//! own thread and are handed over one by one.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use slint::{ComponentHandle, Timer, TimerMode};
use tint_backdrop::BackgroundConfiguration;
use tint_player::{Changes, DEFAULT_VOLUME, Player, Session};
use tint_soloist::{CoreEvent, Events, SoloistBackend, SoloistConfig};
use tokio::runtime::Runtime;

use crate::artwork::{Artwork, Cover};
use crate::backdrop::Backdrop;
use crate::sound::Sound;
use crate::vault::{Settings, Vault};
use crate::{MainWindow, Page, journal, links, presence};

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Runs `action` on the app, from the interface's thread. Nothing is done once
/// the app has closed, or from inside another `with`: every caller is an event
/// of its own, so the second case is a system dialog running the event loop
/// while it is open, and what arrives then is dropped rather than tangled.
fn with(action: impl FnOnce(&mut App)) {
    APP.with(|app| {
        if let Ok(mut app) = app.try_borrow_mut()
            && let Some(app) = app.as_mut()
        {
            action(app);
        }
    });
}

pub struct App {
    window: slint::Weak<MainWindow>,
    player: Player<SoloistBackend>,
    /// Goes up when Soloist is replaced by one from another place, so what the
    /// old one still had to say is not taken for the new one's.
    engine: u64,
    backdrop: Backdrop,
    artwork: Artwork,
    sound: Rc<Sound>,
    vault: Vault,
    settings: Settings,
    /// A key is in use: a failure can be tried again without typing it.
    has_key: bool,
    /// The window can be seen: not minimised, and not wholly under another.
    visible: bool,
    /// Fires at the player's next deadline (a reconnect after a dropped session).
    deadline: Timer,
    /// Moves the progress bar, four times a second, while a song plays in sight.
    progress: Timer,
    /// Looks once a second whether the window can still be seen, while a song plays.
    presence: Timer,
    /// `TINT_WATCH` is set: look even with nothing playing. The run on GitHub's
    /// machine, which has no Spotify account to play from, checks the looking so.
    always_looking: bool,
    /// Saves the volume a moment after the slider stops.
    saving: Timer,
    // Last, so Soloist's tasks outlive everything that talks to them.
    runtime: Runtime,
}

/// Builds the app behind `window` and starts the saved session, if there is one.
pub fn start(window: &MainWindow, vault: Vault) -> Result<(), Box<dyn std::error::Error>> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .thread_name("soloist")
        .enable_all()
        .build()
        .map_err(|error| format!("no runtime for Soloist: {error}"))?;
    let settings = vault.settings();
    let sound = Rc::new(Sound::new());
    let backdrop = Backdrop::attach(window, sound.clone())
        .map_err(|error| format!("the backdrop could not be attached: {error:?}"))?;
    let volume = settings.volume.unwrap_or(DEFAULT_VOLUME);
    let player = engine(&runtime, &settings, volume, 0);
    let covers = std::env::var_os("LOCALAPPDATA")
        .map(|local| PathBuf::from(local).join("Tint").join("covers"))
        .or_else(|| vault.path("covers"));
    let mut app = App {
        window: window.as_weak(),
        player,
        engine: 0,
        backdrop,
        artwork: Artwork::new(covers),
        sound,
        vault,
        settings,
        has_key: false,
        visible: true,
        deadline: Timer::default(),
        progress: Timer::default(),
        presence: Timer::default(),
        always_looking: std::env::var_os("TINT_WATCH").is_some(),
        saving: Timer::default(),
        runtime,
    };
    app.connect(window);
    let key = app.vault.api_key();
    app.has_key = key.is_some();
    journal::note(&format!(
        "app: soloist {}, {}",
        app.player.engine().config().find_binary().map_or("not found".into(), |path| format!("at {}", path.display())),
        if key.is_some() { "a saved key" } else { "no saved key" }
    ));
    let changes = app.player.restore_session(key.as_deref());
    app.show(Changes::ALL | changes);
    APP.set(Some(app));
    Ok(())
}

/// Stops Soloist and lets go of everything. Call when the window has closed.
pub fn close() {
    if let Some(app) = APP.take() {
        let App { player, runtime, sound, backdrop, .. } = app;
        drop(player);
        drop(backdrop);
        drop(sound);
        // Soloist is told to stop on its own thread; give that a moment. If it
        // takes longer, Windows ends Soloist with Tint anyway (they share a job).
        runtime.shutdown_timeout(Duration::from_secs(2));
    }
}

/// A player over a fresh Soloist, whose events come back as number `generation`.
fn engine(runtime: &Runtime, settings: &Settings, volume: f64, generation: u64) -> Player<SoloistBackend> {
    let config = SoloistConfig { binary: settings.soloist.clone(), ..SoloistConfig::default() };
    let (backend, events) = SoloistBackend::with_runtime(config, runtime.handle().clone());
    runtime.spawn(forward(events, generation));
    Player::new(backend, volume, Instant::now())
}

async fn forward(mut events: Events, generation: u64) {
    while let Some(event) = events.recv().await {
        let handed = slint::invoke_from_event_loop(move || with(|app| app.receive(event, generation)));
        if handed.is_err() {
            // The interface has gone; so has everyone who could care.
            return;
        }
    }
}

impl App {
    /// Wires what the listener does in the window to the player.
    fn connect(&self, window: &MainWindow) {
        window.on_connect(|key| {
            with(|app| {
                let key = key.trim();
                app.vault.set_api_key(Some(key));
                app.has_key = !key.is_empty();
                let changes = app.player.connect_soloist(key, Instant::now());
                app.show(changes | Changes::SESSION);
            });
        });
        window.on_retry(|| with(|app| app.change(|player| player.log_in(Instant::now()))));
        window.on_sign_out(|| {
            with(|app| {
                app.vault.set_api_key(None);
                app.has_key = false;
                app.change(|player| player.log_out());
            });
        });
        window.on_choose_soloist(|| {
            // The dialog runs the event loop while it is open, so it must not be
            // opened from inside `with`.
            let chosen = rfd::FileDialog::new().set_title("Choose soloist.exe").add_filter("Soloist", &["exe"]).pick_file();
            if let Some(path) = chosen {
                with(|app| app.use_soloist(path));
            }
        });
        window.on_open_downloads(|| links::open(links::SOLOIST_DOWNLOADS));
        window.on_open_dashboard(|| links::open(links::SPOTIFY_DASHBOARD));
        window.on_toggle(|| with(|app| app.change(|player| player.toggle_play_pause(Instant::now()))));
        window.on_next(|| with(|app| app.change(|player| player.next())));
        window.on_previous(|| with(|app| app.change(|player| player.previous(Instant::now()))));
        window.on_seek(|part| {
            with(|app| {
                let Some(length) = app.player.state().display_track().map(|track| track.duration_ms) else { return };
                app.change(|player| player.seek(f64::from(part.clamp(0.0, 1.0)) * length, Instant::now()));
            });
        });
        window.on_set_volume(|volume| with(|app| app.change(|player| player.set_volume(f64::from(volume)))));
    }

    fn change(&mut self, action: impl FnOnce(&mut Player<SoloistBackend>) -> Changes) {
        let changes = action(&mut self.player);
        self.show(changes);
    }

    fn receive(&mut self, event: CoreEvent, generation: u64) {
        if generation == self.engine {
            self.change(|player| player.apply(event, Instant::now()));
        }
    }

    /// Soloist is at `path` from now on. Whatever was running is stopped: this is
    /// only offered while nothing is connected.
    fn use_soloist(&mut self, path: PathBuf) {
        journal::note(&format!("app: soloist chosen at {}", path.display()));
        self.settings.soloist = Some(path);
        self.vault.save(&self.settings);
        self.engine += 1;
        self.player = engine(&self.runtime, &self.settings, self.player.state().volume, self.engine);
        let key = self.vault.api_key();
        let changes = self.player.restore_session(key.as_deref());
        self.show(Changes::ALL | changes);
    }

    /// Brings the window, the background and the listening up to date with what
    /// changed in the player.
    fn show(&mut self, changes: Changes) {
        let Some(window) = self.window.upgrade() else { return };
        let state = self.player.state();
        if changes.contains(Changes::SESSION) {
            journal::note(&format!("app: session {}", describe(&state.session)));
            let config = self.player.engine().config();
            let found = config.find_binary();
            window.set_soloist_found(found.is_some());
            window.set_soloist_path(found.map(|path| path.display().to_string()).unwrap_or_default().into());
            window.set_soloist_expired(state.session == Session::SoloistExpired);
            let (page, notice) = match &state.session {
                Session::LoggedOut | Session::SoloistExpired => (Page::Setup, String::new()),
                Session::Failed(why) => (Page::Setup, why.clone()),
                // A session that dropped is being brought back: the player stays up.
                Session::Connecting if state.has_connected => (Page::Player, String::new()),
                Session::Connecting => (Page::Connecting, String::new()),
                Session::AwaitingPairing { device_name } => {
                    window.set_device_name(device_name.as_str().into());
                    (Page::Pairing, String::new())
                }
                Session::Connected { .. } => (Page::Player, String::new()),
            };
            window.set_page(page);
            window.set_notice(notice.into());
            window.set_can_retry(self.has_key && matches!(state.session, Session::Failed(_)));
            // Soloist is another process each time it starts.
            self.sound.set_source(self.player.engine().process_id());
        }
        if changes.contains(Changes::TRACK) {
            let track = state.display_track();
            window.set_track_title(track.map(|track| track.name.as_str()).unwrap_or_default().into());
            window.set_track_artists(track.map(|track| track.artist_line()).unwrap_or_default().into());
            window.set_duration(clock(track.map_or(0.0, |track| track.duration_ms)).into());
            let url = track.and_then(|track| track.cover_url.as_deref()).filter(|url| !url.is_empty());
            if self.artwork.select(url) {
                window.set_has_cover(false);
                window.set_cover(slint::Image::default());
                if url.is_none() {
                    self.backdrop.set_palette(BackgroundConfiguration::default(), self.visible && state.is_playing);
                }
            }
        }
        if changes.contains(Changes::VOLUME) {
            window.set_volume(state.volume as f32);
            self.settings.volume = Some(state.volume);
            // Once the slider has been still for a second, not at each step of a drag.
            self.saving.start(TimerMode::SingleShot, Duration::from_secs(1), || {
                with(|app| app.vault.save(&app.settings));
            });
        }
        if changes.contains(Changes::PLAYING) {
            window.set_playing(state.is_playing);
        }
        if changes.intersects(Changes::PLAYING | Changes::SESSION) {
            self.pace();
        }
        if changes.contains(Changes::TRACK) {
            self.sync_artwork();
        }
        if changes.intersects(Changes::POSITION | Changes::TRACK | Changes::PLAYING) {
            self.show_position();
        }
        if changes.contains(Changes::DEADLINE) {
            match self.player.next_deadline() {
                Some(due) => {
                    let wait = due.saturating_duration_since(Instant::now());
                    self.deadline.start(TimerMode::SingleShot, wait, || {
                        with(|app| app.change(|player| player.tick(Instant::now())));
                    });
                }
                None => self.deadline.stop(),
            }
        }
    }

    fn show_position(&self) {
        let Some(window) = self.window.upgrade() else { return };
        let state = self.player.state();
        let position = state.position_ms(Instant::now());
        let length = state.display_track().map_or(0.0, |track| track.duration_ms);
        window.set_progress(if length > 0.0 { (position / length) as f32 } else { 0.0 });
        window.set_elapsed(clock(position).into());
    }

    fn sync_artwork(&mut self) {
        if self.visible {
            self.artwork.load(|generation, cover| {
                let _ = slint::invoke_from_event_loop(move || with(|app| app.show_cover(generation, cover)));
            });
        } else {
            self.artwork.suspend();
        }
    }

    fn show_cover(&mut self, generation: u64, cover: Option<Arc<Cover>>) {
        if !self.artwork.accept(generation) {
            return;
        }
        let Some(window) = self.window.upgrade() else { return };
        let palette = if let Some(cover) = cover {
            window.set_cover(slint::Image::from_rgba8_premultiplied(cover.pixels.clone()));
            window.set_has_cover(true);
            cover.palette.clone()
        } else {
            BackgroundConfiguration::default()
        };
        let state = self.player.state();
        self.backdrop.set_palette(palette, state.is_playing && state.is_connected());
    }

    /// Runs what costs something exactly while it is of use: the listening and the
    /// moving background while a song plays in a window that can be seen, the
    /// progress bar likewise, and the look at the window only while a song plays.
    fn pace(&mut self) {
        let playing = self.player.state().is_playing && self.player.state().is_connected();
        let shown = playing && self.visible;
        self.backdrop.set_playing(playing);
        self.backdrop.set_visible(self.visible);
        self.sound.set_running(shown);
        if !shown {
            self.progress.stop();
        } else if !self.progress.running() {
            self.progress.start(TimerMode::Repeated, Duration::from_millis(250), || with(|app| app.show_position()));
        }
        if !playing && !self.always_looking {
            self.presence.stop();
        } else if !self.presence.running() {
            self.presence.start(TimerMode::Repeated, Duration::from_secs(1), || with(|app| app.look()));
        }
    }

    /// Notices the window going out of sight (minimised, or under a game) and coming back.
    fn look(&mut self) {
        let Some(window) = self.window.upgrade() else { return };
        let visible = presence::in_sight(window.window());
        if visible != self.visible {
            journal::note(if visible { "app: the window is back in sight" } else { "app: the window is out of sight" });
            self.visible = visible;
            self.pace();
            self.sync_artwork();
            if visible {
                self.show_position();
            }
        }
    }
}

fn describe(session: &Session) -> String {
    match session {
        Session::LoggedOut => "logged out".into(),
        Session::Connecting => "connecting".into(),
        Session::AwaitingPairing { device_name } => format!("waiting to be chosen as {device_name}"),
        // Not the name: the log may be sent to someone.
        Session::Connected { .. } => "connected".into(),
        Session::Failed(why) => format!("failed: {why}"),
        Session::SoloistExpired => "this soloist has expired".into(),
    }
}

/// `m:ss`, as a player shows time.
fn clock(ms: f64) -> String {
    let seconds = (ms.max(0.0) / 1000.0) as u64;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}
