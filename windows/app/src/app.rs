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

use slint::{ComponentHandle, ModelRc, Timer, TimerMode, VecModel};
use tint_backdrop::BackgroundConfiguration;
use tint_player::{Changes, DEFAULT_VOLUME, Player, Session, WebStart};
use tint_soloist::{CoreEvent, Events, RepeatMode, SoloistBackend, SoloistConfig};
use tokio::runtime::Runtime;

use crate::artwork::{Artwork, Cover};
use crate::backdrop::Backdrop;
use crate::lyrics::{Content, Lyrics, Signature};
use crate::sound::Sound;
use crate::vault::{Settings, Vault};
use crate::{
    Account, Banner, LyricLine, LyricsState, MainWindow, Playback, Playing, Repeat, Setup, SetupStage, Shell, Surface, Surfaces, journal, links, presence,
};

mod covers;
mod keys;
mod library;
mod mix;
mod pages;
mod panels;
mod stats;
mod visuals;

use library::Browser;
pub use panels::FramePrefs;
pub use visuals::VisualPrefs;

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
    lyrics: Lyrics,
    browser: Browser,
    sound: Rc<Sound>,
    vault: Vault,
    settings: Settings,
    /// A key is in use: a failure can be tried again without typing it.
    has_key: bool,
    /// The window can be seen: not minimised, and not wholly under another.
    visible: bool,
    /// Tint's window is the one in front, as the Mac's `isActive`: the live
    /// background and the visualizer only run then.
    in_front: bool,
    /// Fires at the player's next deadline (a reconnect after a dropped session).
    deadline: Timer,
    /// Moves the progress bar and the times while a song plays in sight, waking
    /// when what they show changes (`progress_wait`).
    progress: Timer,
    /// The progress clock is wanted (`pace`), and steps finely because the
    /// window is drawn many times a second anyway.
    progress_wanted: bool,
    progress_fine: bool,
    /// Looks once a second whether the window can still be seen, while a song plays.
    presence: Timer,
    /// `TINT_WATCH` is set: look even with nothing playing. The run on GitHub's
    /// machine, which has no Spotify account to play from, checks the looking so.
    always_looking: bool,
    /// Saves the volume a moment after the slider stops.
    saving: Timer,
    /// Puts the controls away again 2.5 s after the pointer last moved, while
    /// Now Playing shows with its controls hidden.
    drowsy: Timer,
    /// TV mode (the controls put away on Now Playing or Lyrics): the pointer
    /// rule that ends it, and the full screen it brings.
    tv_pointer: keys::TvPointer,
    tv_screen: keys::TvScreen,
    visualizer: visuals::VisualizerState,
    panels: panels::Panels,
    /// The listening history and the Stats page.
    stats: stats::StatsState,
    /// The mix made to order, which goes on with its page closed.
    mix: mix::MixState,
    /// The media keys and Windows' media overlay.
    media: crate::media::Media,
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
    let backdrop = Backdrop::attach(window, sound.clone()).map_err(|error| format!("the backdrop could not be attached: {error:?}"))?;
    let volume = settings.volume.unwrap_or(DEFAULT_VOLUME);
    let browser = Browser::new(&vault);
    let player = engine(&runtime, &settings, &browser.client, volume, 0);
    let covers = std::env::var_os("LOCALAPPDATA").map(|local| PathBuf::from(local).join("Tint").join("covers")).or_else(|| vault.path("covers"));
    let mut app = App {
        window: window.as_weak(),
        player,
        engine: 0,
        backdrop,
        artwork: Artwork::new(covers),
        lyrics: Lyrics::new(),
        browser,
        sound,
        vault,
        settings,
        has_key: false,
        visible: true,
        in_front: true,
        deadline: Timer::default(),
        progress: Timer::default(),
        progress_wanted: false,
        progress_fine: false,
        presence: Timer::default(),
        always_looking: std::env::var_os("TINT_WATCH").is_some(),
        saving: Timer::default(),
        drowsy: Timer::default(),
        tv_pointer: Default::default(),
        tv_screen: Default::default(),
        visualizer: Default::default(),
        panels: Default::default(),
        stats: Default::default(),
        mix: Default::default(),
        media: Default::default(),
        runtime,
    };
    app.connect(window);
    app.bind_visuals(window);
    app.bind_library(window);
    app.bind_panels(window);
    app.bind_stats(window);
    app.bind_mix(window);
    listen_to_keys(window);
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

/// The native window exists (its first frame): what needs one joins it.
pub fn window_made(window: &slint::Window) {
    with(|app| {
        app.media.attach(window, |command| {
            // Windows calls from a thread of its own.
            let _ = slint::invoke_from_event_loop(move || with(|app| app.media_command(command)));
        });
    });
}

/// The window is on screen and has its real scale: the interface size can be laid over it.
pub fn shown() {
    with(|app| app.apply_interface_size());
}

/// The window drew at a scale that isn't the one laid on it: its first frame,
/// or Windows' scale changed under it (another screen, a new display scale).
pub fn rescale() {
    with(|app| app.apply_interface_size());
}

/// The live background can't draw `kind` on this PC: Fluid is chosen in its
/// place, and saved, so the next start doesn't try again.
pub fn background_failed(kind: tint_backdrop::BackgroundKind) {
    with(|app| app.background_failed(kind));
}

/// Stops Soloist and lets go of everything. Call when the window has closed.
pub fn close() {
    if let Some(mut app) = APP.take() {
        app.browser.cancel_login();
        let App { player, runtime, sound, backdrop, lyrics, .. } = app;
        lyrics.suspend();
        drop(player);
        drop(backdrop);
        drop(sound);
        // Soloist is told to stop on its own thread; give that a moment. If it
        // takes longer, Windows ends Soloist with Tint anyway (they share a job).
        runtime.shutdown_timeout(Duration::from_secs(2));
    }
}

/// Space, Down and Escape, taken from winit before Slint sees them (keys.rs says
/// why). A key the window takes is kept from Slint on its release too.
fn listen_to_keys(window: &MainWindow) {
    use slint::winit_030::winit::event::{ElementState, WindowEvent};
    use slint::winit_030::winit::keyboard::{Key as Pressed, NamedKey};
    use slint::winit_030::{EventResult, WinitWindowAccessor};

    let mut modified = false;
    let mut taken: Option<keys::Key> = None;
    window.window().on_winit_window_event(move |_, event| match event {
        WindowEvent::ModifiersChanged(modifiers) => {
            let state = modifiers.state();
            modified = state.control_key() || state.alt_key() || state.shift_key() || state.super_key();
            EventResult::Propagate
        }
        // Keys let go of in another window are never heard of.
        WindowEvent::Focused(false) => {
            modified = false;
            taken = None;
            EventResult::Propagate
        }
        // Synthetic presses are keys already held when the window came to the front.
        WindowEvent::KeyboardInput { event, is_synthetic: false, .. } => {
            let key = match event.logical_key {
                Pressed::Named(NamedKey::Space) => keys::Key::Space,
                Pressed::Named(NamedKey::ArrowDown) => keys::Key::Down,
                Pressed::Named(NamedKey::Escape) => keys::Key::Escape,
                _ => return EventResult::Propagate,
            };
            if event.state == ElementState::Released {
                if taken == Some(key) {
                    taken = None;
                    return EventResult::PreventDefault;
                }
                return EventResult::Propagate;
            }
            let mut took = false;
            with(|app| took = app.press(key, modified, event.repeat));
            if took {
                taken = Some(key);
                EventResult::PreventDefault
            } else {
                EventResult::Propagate
            }
        }
        _ => EventResult::Propagate,
    });
}

/// A player over a fresh Soloist, whose events come back as number `generation`.
/// A song chosen in an album, a playlist or a list starts through the Web API
/// with `client`, so the songs after it follow it rather than recommendations.
fn engine(runtime: &Runtime, settings: &Settings, client: &tint_web::Client, volume: f64, generation: u64) -> Player<SoloistBackend> {
    let config = SoloistConfig { binary: settings.soloist.clone(), ..SoloistConfig::default() };
    let (backend, events) = SoloistBackend::with_runtime(config, runtime.handle().clone());
    backend.set_remote_start(Some(Arc::new(WebStart::new(client.clone()))));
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
        let setup = window.global::<Setup>();
        setup.on_connect(|key| {
            with(|app| {
                let key = key.trim();
                app.vault.set_api_key(Some(key));
                app.has_key = !key.is_empty();
                let changes = app.player.connect_soloist(key, Instant::now());
                app.show(changes | Changes::SESSION);
            });
        });
        setup.on_retry(|| with(|app| app.change(|player| player.log_in(Instant::now()))));
        setup.on_cancel(|| with(|app| app.log_out()));
        setup.on_choose_soloist(|| {
            // The dialog runs the event loop while it is open, so it must not be
            // opened from inside `with`.
            let chosen = rfd::FileDialog::new().set_title("Choose soloist.exe").add_filter("Soloist", &["exe"]).pick_file();
            if let Some(path) = chosen {
                with(|app| app.use_soloist(path));
            }
        });
        setup.on_open_downloads(|| links::open(links::SOLOIST_DOWNLOADS));
        setup.on_get_key(|| links::open(links::SPOTIFY_DASHBOARD));
        window.global::<Account>().on_log_out(|| with(|app| app.log_out()));

        let playback = window.global::<Playback>();
        playback.on_toggle(|| with(|app| app.change(|player| player.toggle_play_pause(Instant::now()))));
        playback.on_next(|| with(|app| app.change(|player| player.next())));
        playback.on_previous(|| with(|app| app.change(|player| player.previous(Instant::now()))));
        playback.on_seek(|part| {
            with(|app| {
                let Some(length) = app.player.state().display_track().map(|track| track.duration_ms) else { return };
                app.change(|player| player.seek(f64::from(part.clamp(0.0, 1.0)) * length, Instant::now()));
            });
        });
        playback.on_set_volume(|volume| with(|app| app.change(|player| player.set_volume(f64::from(volume)))));
        playback.on_toggle_shuffle(|| with(|app| app.change(|player| player.toggle_shuffle())));
        playback.on_cycle_repeat(|| with(|app| app.change(|player| player.cycle_repeat())));
        playback.on_toggle_liked(|| with(|app| app.toggle_playing_liked()));
        playback.on_open_artist(|| with(|app| app.open_playing(false)));
        playback.on_open_album(|| with(|app| app.open_playing(true)));

        let surfaces = window.global::<Surfaces>();
        surfaces.on_show(|surface| with(|app| app.show_surface(surface)));
        surfaces.on_go_back(|| with(|app| app.go_back()));

        let shell = window.global::<Shell>();
        shell.on_reconnect(|| with(|app| app.change(|player| player.reconnect_playback(Instant::now()))));
        shell.on_sign_in_again(|| with(|app| app.change(|player| player.log_in(Instant::now()))));
        shell.on_skip_unplayable(|| with(|app| {
            app.change(|player| player.next());
            app.change(|player| player.dismiss_error());
        }));
        shell.on_dismiss_banner(|| with(|app| app.change(|player| player.dismiss_error())));
        shell.on_copy_song_link(|| with(|app| {
            if let Some(track) = app.player.state().display_track() {
                library::copy_song_link(&track.uri);
            }
        }));
        shell.on_pointer_stirred(|at| with(|app| app.stir(at)));

        let playing = window.global::<Playing>();
        playing.on_seek_to_line(|index| with(|app| {
            // The Mac seeks 50 ms into the line, so it is the one that lights.
            if let Some(&(ms, _)) = app.lyrics.lines().get(index.max(0) as usize) {
                app.change(|player| player.seek(ms as f64 + 50.0, Instant::now()));
            }
        }));
        playing.on_retry_lyrics(|| with(|app| {
            app.lyrics.retry();
            app.sync_lyrics();
        }));
    }

    fn log_out(&mut self) {
        self.vault.set_api_key(None);
        self.has_key = false;
        self.change(|player| player.log_out());
    }

    fn change(&mut self, action: impl FnOnce(&mut Player<SoloistBackend>) -> Changes) {
        let changes = action(&mut self.player);
        self.show(changes);
    }

    /// A media key, or the overlay's buttons or seek bar.
    fn media_command(&mut self, command: crate::media::Command) {
        use crate::media::Command;
        let now = Instant::now();
        self.change(|player| match command {
            Command::Play => player.resume(),
            Command::Pause => player.pause(now),
            Command::Next => player.next(),
            Command::Previous => player.previous(now),
            Command::Seek(ms) => player.seek(ms, now),
        });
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
        self.player = engine(&self.runtime, &self.settings, &self.browser.client, self.player.state().volume, self.engine);
        let key = self.vault.api_key();
        let changes = self.player.restore_session(key.as_deref());
        self.show(Changes::ALL | changes);
    }

    /// Shows the Library, Now Playing or Lyrics.
    fn show_surface(&mut self, surface: Surface) {
        let Some(window) = self.window.upgrade() else { return };
        let surfaces = window.global::<Surfaces>();
        if surfaces.get_surface() == surface {
            return;
        }
        surfaces.set_surface(surface);
        surfaces.set_can_go_back(surface != Surface::Library || !self.browser.history.is_empty());
        // The controls stay put away under the Library, but TV mode is only theirs there.
        self.follow_tv();
        self.sync_artwork();
        self.sync_lyrics();
        self.pace();
        self.show_position();
    }

    fn surface(&self) -> Surface {
        self.window.upgrade().map_or(Surface::Library, |window| window.global::<Surfaces>().get_surface())
    }

    /// The artist or album line of what is playing was clicked. Soloist names
    /// the song only, so the Web API is asked for its artist and album first.
    fn open_playing(&mut self, album: bool) {
        let Some(track) = self.player.state().display_track() else { return };
        let Some(id) = tint_web::uri::id(&track.uri, tint_web::uri::Kind::Track).map(str::to_owned) else { return };
        if !album && let Some(artist) = track.artists.first().and_then(|artist| artist.uri.as_deref()).and_then(|uri| tint_web::uri::id(uri, tint_web::uri::Kind::Artist)) {
            let route = library::Route::Artist(artist.to_owned());
            self.go(route);
            return;
        }
        library::ask(self, move |client| client.track(&id), move |app, found| {
            let Ok(found) = found else { return };
            let route = if album {
                found.album.map(|album| library::Route::Album(album.id))
            } else {
                found.artists.into_iter().find_map(|artist| artist.id).map(library::Route::Artist)
            };
            if let Some(route) = route {
                app.go(route);
            }
        });
    }

    /// Brings the window, the background and the listening up to date with what
    /// changed in the player.
    fn show(&mut self, changes: Changes) {
        let Some(window) = self.window.upgrade() else { return };
        let state = self.player.state();
        let playback = window.global::<Playback>();
        // Asked once `state` is let go: asking needs the app mutably.
        let mut liked_wanted = None;
        if changes.contains(Changes::SESSION) {
            journal::note(&format!("app: session {}", describe(&state.session)));
            let config = self.player.engine().config();
            let found = config.find_binary();
            let setup = window.global::<Setup>();
            setup.set_soloist_found(found.is_some());
            setup.set_soloist_path(found.map(|path| path.display().to_string()).unwrap_or_default().into());
            setup.set_soloist_expired(state.session == Session::SoloistExpired);
            let (stage, notice) = match &state.session {
                Session::LoggedOut | Session::SoloistExpired => (SetupStage::Setup, String::new()),
                Session::Failed(why) if !state.has_connected => (SetupStage::Setup, why.clone()),
                // A session that dropped is being brought back: the window stays up,
                // with the banner saying so.
                Session::Failed(_) | Session::Connecting if state.has_connected => (SetupStage::Ready, String::new()),
                Session::Connecting => (SetupStage::Connecting, String::new()),
                Session::AwaitingPairing { device_name } => {
                    setup.set_device_name(device_name.as_str().into());
                    (SetupStage::Pairing, String::new())
                }
                Session::Connected { .. } => (self.after_playback(), String::new()),
                Session::Failed(why) => (SetupStage::Setup, why.clone()),
            };
            setup.set_stage(stage);
            setup.set_notice(notice.into());
            setup.set_can_retry(self.has_key && matches!(state.session, Session::Failed(_)));
            window.global::<Account>().set_connected(state.is_connected());
            // Soloist is another process each time it starts.
            self.sound.set_source(self.player.engine().process_id());
        }
        if changes.intersects(Changes::SESSION | Changes::ERROR) {
            let shell = window.global::<Shell>();
            let (banner, text) = match (&state.session, state.last_error) {
                (Session::Connecting, _) if state.has_connected => (Banner::Lost, String::new()),
                (Session::Failed(why), _) if state.has_connected => (Banner::Failed, why.clone()),
                (Session::AwaitingPairing { device_name }, _) if state.has_connected => (Banner::Pairing, device_name.clone()),
                (_, Some(tint_player::PlayerError::CouldntStartPlayback)) => (Banner::Error, "Couldn't start playback. Is Tint connected?".into()),
                (_, Some(tint_player::PlayerError::CouldntAddToQueue)) => (Banner::Error, "Couldn't add this song to the queue.".into()),
                _ => (Banner::None, String::new()),
            };
            shell.set_banner(banner);
            shell.set_banner_text(text.into());
        }
        if changes.contains(Changes::TRACK) {
            let track = state.display_track();
            playback.set_has_track(track.is_some());
            playback.set_title(track.map(|track| track.name.as_str()).unwrap_or_default().into());
            playback.set_artists(track.map(|track| track.artist_line()).unwrap_or_default().into());
            playback.set_album(track.and_then(|track| track.album.as_deref()).unwrap_or_default().into());
            playback.set_explicit(track.is_some_and(|track| track.explicit));
            playback.set_length(Duration::from_millis(track.map_or(0.0, |track| track.duration_ms) as u64).as_millis() as i64);
            let uri = track.map(|track| track.uri.clone()).unwrap_or_default();
            window.global::<Playing>().set_song(uri.as_str().into());
            playback.set_liked(self.browser.library.is_liked(&uri).unwrap_or(false));
            if !uri.is_empty() {
                liked_wanted = Some(uri.clone());
            }
            let url = track.and_then(|track| track.cover_url.as_deref()).filter(|url| !url.is_empty());
            if self.artwork.select(url) {
                playback.set_has_cover(false);
                playback.set_cover(slint::Image::default());
                let playing = window.global::<Playing>();
                playing.set_has_cover_reflection(false);
                playing.set_cover_reflection(slint::Image::default());
                if url.is_none() {
                    self.backdrop.set_palette(BackgroundConfiguration::default(), self.visible && state.is_playing);
                }
            }
        }
        if changes.contains(Changes::VOLUME) {
            playback.set_volume(state.volume as f32);
            self.settings.volume = Some(state.volume);
            // Once the slider has been still for a second, not at each step of a drag.
            self.saving.start(TimerMode::SingleShot, Duration::from_secs(1), || {
                with(|app| app.vault.save(&app.settings));
            });
        }
        if changes.contains(Changes::PLAYING) {
            playback.set_playing(state.is_playing);
        }
        if changes.contains(Changes::LOADING) {
            playback.set_loading(state.is_loading);
        }
        if changes.contains(Changes::SHUFFLE) {
            playback.set_shuffle(state.shuffle);
        }
        if changes.contains(Changes::REPEAT) {
            playback.set_repeat(match state.repeat_mode {
                RepeatMode::Off => Repeat::Off,
                RepeatMode::Context => Repeat::All,
                RepeatMode::Track => Repeat::One,
            });
        }
        if changes.intersects(Changes::TRACK | Changes::CONTEXT | Changes::PLAYING) {
            self.show_playing_marks();
            self.show_sidebar_playing();
        }
        if changes.intersects(Changes::PLAYING | Changes::SESSION) {
            self.pace();
        }
        if changes.intersects(Changes::TRACK | Changes::PLAYING | Changes::SESSION) {
            self.track_listening();
        }
        if changes.intersects(Changes::TRACK | Changes::PLAYING) {
            self.mix_follow();
        }
        if changes.contains(Changes::TRACK) {
            self.sync_artwork();
            self.song_changed_for_connect();
        }
        if let Some(uri) = liked_wanted {
            self.want_liked([uri.as_str()]);
        }
        if changes.intersects(Changes::TRACK | Changes::SESSION) {
            self.sync_lyrics();
        }
        if changes.intersects(Changes::POSITION | Changes::TRACK | Changes::PLAYING) {
            self.show_position();
        }
        if changes.contains(Changes::TRACK) {
            let state = self.player.state();
            let song = state.display_track().map(|track| crate::media::Song {
                title: track.name.clone(),
                artists: track.artist_line(),
                album: track.album.clone().unwrap_or_default(),
                cover: track.cover_url.clone().filter(|url| !url.is_empty()),
                length_ms: track.duration_ms,
            });
            self.media.show_song(song);
        }
        if changes.intersects(Changes::POSITION | Changes::TRACK | Changes::PLAYING) {
            let state = self.player.state();
            self.media.show_state(state.is_playing, state.position_ms(Instant::now()));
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

    fn show_position(&mut self) {
        let Some(window) = self.window.upgrade() else { return };
        let state = self.player.state();
        let position = state.position_ms(Instant::now());
        let length = state.display_track().map_or(0.0, |track| track.duration_ms);
        let playback = window.global::<Playback>();
        playback.set_progress(if length > 0.0 { (position / length).clamp(0.0, 1.0) as f32 } else { 0.0 });
        playback.set_elapsed(clock(position).into());
        // Whole seconds on both sides, as the Mac does (MiniPlayer.swift): the two
        // times add up to the length and change at the same moment, once a second.
        let remaining = ((length / 1000.0).floor() - (position.max(0.0) / 1000.0).floor()).max(0.0) * 1000.0;
        playback.set_remaining(format!("-{}", clock(remaining)).into());
        self.show_lyric_line(position);
        if self.progress_wanted {
            let cue = if self.visible && self.lyrics_shown() { self.lyrics.next_cue_ms(position) } else { None };
            let wait = progress_wait(position, cue, self.progress_fine);
            self.progress.start(TimerMode::SingleShot, wait, || with(|app| app.show_position()));
        }
    }

    /// Whether the lyrics can be seen: the Lyrics surface, or the column beside
    /// the cover in Now Playing.
    fn lyrics_shown(&self) -> bool {
        let Some(window) = self.window.upgrade() else { return false };
        match self.surface() {
            Surface::Lyrics => true,
            Surface::NowPlaying => window.global::<Playing>().get_lyrics_beside(),
            Surface::Library => false,
        }
    }

    fn sync_lyrics(&mut self) {
        let Some(window) = self.window.upgrade() else { return };
        let shown = self.lyrics_shown();
        let state = self.player.state();
        let track = if state.is_connected() && state.pending_track.is_none() { state.track.as_ref() } else { None };
        let now = Instant::now();
        let changed = self.lyrics.select(track.and_then(Signature::from_track), now);
        if !shown || !self.visible || window.window().is_minimized() {
            self.lyrics.suspend();
            if !changed {
                return;
            }
        } else if let Some(job) = self.lyrics.begin(now) {
            self.runtime.spawn_blocking(move || {
                let done = job.run();
                let _ = slint::invoke_from_event_loop(move || with(|app| {
                    app.lyrics.complete(done, Instant::now());
                    app.sync_lyrics();
                    // The progress clock learns the new lines' cues.
                    app.show_position();
                }));
            });
        }
        let playing = window.global::<Playing>();
        let (status, failure, lines): (LyricsState, &str, Vec<LyricLine>) = match self.lyrics.loaded() {
            Some(Ok(Content::Synced { .. })) => (LyricsState::Synced, "", Vec::new()),
            Some(Ok(Content::Plain(full))) => {
                (LyricsState::Plain, "", full.lines().map(|line| LyricLine { text: line.trim().into(), seconds: 0 }).collect())
            }
            Some(Ok(Content::Instrumental)) => (LyricsState::Instrumental, "", Vec::new()),
            Some(Ok(Content::Missing)) => (LyricsState::Missing, "", Vec::new()),
            Some(Err(failure)) => (LyricsState::Failed, failure.message(), Vec::new()),
            None if self.lyrics.is_selected() || state.pending_track.is_some() => (LyricsState::Loading, "", Vec::new()),
            None if state.display_track().is_some() && state.is_connected() => (LyricsState::Missing, "", Vec::new()),
            None => (LyricsState::Idle, "", Vec::new()),
        };
        let lines = if status == LyricsState::Synced {
            self.lyrics.lines().into_iter().map(|(ms, text)| LyricLine { text: text.into(), seconds: (ms / 1000) as i32 }).collect()
        } else {
            lines
        };
        if playing.get_lyrics_state() != status || changed || status == LyricsState::Synced {
            playing.set_lyrics_lines(ModelRc::new(VecModel::from(lines)));
            playing.set_current_line(-1);
        }
        playing.set_lyrics_state(status);
        playing.set_lyrics_failure(failure.into());
        self.show_lyric_line(state.position_ms(now));
    }

    fn show_lyric_line(&mut self, position: f64) {
        if !self.visible || !self.lyrics_shown() {
            return;
        }
        let Some(window) = self.window.upgrade() else { return };
        if let Some(index) = self.lyrics.line_change(position) {
            window.global::<Playing>().set_current_line(index.map_or(-1, |index| index as i32));
        }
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
        let playback = window.global::<Playback>();
        let playing = window.global::<Playing>();
        self.cover_accent(cover.as_ref().map(|cover| cover.accent.clone()));
        self.cover_backdrop(cover.clone());
        let palette = if let Some(cover) = cover {
            playback.set_cover(slint::Image::from_rgba8_premultiplied(cover.pixels.clone()));
            playback.set_has_cover(true);
            playing.set_cover_reflection(slint::Image::from_rgba8_premultiplied(cover.reflection.clone()));
            playing.set_has_cover_reflection(true);
            cover.palette.clone()
        } else {
            BackgroundConfiguration::default()
        };
        let state = self.player.state();
        self.backdrop.set_palette(palette, state.is_playing && state.is_connected());
    }

    /// Runs what costs something exactly while it is of use: the listening, the
    /// moving background and the visualizer while a song plays in a window that
    /// is in front and can be seen (the Mac's rule), the progress bar while a
    /// song plays in sight, and the look at the window only while a song plays.
    fn pace(&mut self) {
        let state = self.player.state();
        let playing = state.is_playing && state.is_connected();
        let shown = playing && self.visible;
        let animated = !self.reduced_motion();
        let live = shown && self.in_front && animated;
        // The card's sway steps only under the same gate (cover.slint).
        if let Some(window) = self.window.upgrade() {
            window.global::<Playing>().set_in_motion(live);
        }
        self.backdrop.set_motion_enabled(animated);
        self.backdrop.set_visible(self.visible);
        self.backdrop.set_playing(playing && self.in_front);
        self.sound.set_running(live && (self.settings.live_background() || self.visualizer_shown()));
        self.pace_visualizer(live);
        // The whole window is drawn again for a changed time, about 7% of a core and
        // 14% of an Intel UHD 620 at four times a second with the live background
        // off (measured on the owner's laptop). Waking only when a time or a lyric
        // line changes is once a second; with the window drawn many times a second
        // anyway, the bar may as well move finely.
        let fine = live && (self.settings.live_background() || self.visualizer_shown());
        let was = (self.progress_wanted, self.progress_fine);
        self.progress_wanted = shown;
        self.progress_fine = fine;
        if !shown {
            self.progress.stop();
        } else if !self.progress.running() || was != (shown, fine) {
            self.show_position();
        }
        let waiting_for_lyrics = !self.visible && self.lyrics.is_selected();
        if !playing && !self.always_looking && !waiting_for_lyrics {
            self.presence.stop();
        } else if !self.presence.running() {
            self.presence.start(TimerMode::Repeated, Duration::from_secs(1), || with(|app| app.look()));
        }
    }

    /// Notices the window going out of sight (minimised, or under a game),
    /// another window coming to the front, and both coming back.
    fn look(&mut self) {
        let Some(window) = self.window.upgrade() else { return };
        let visible = presence::in_sight(window.window());
        let in_front = presence::in_front(window.window());
        // Windows sets its own scale again when the window moves to another screen.
        self.apply_interface_size();
        if in_front != self.in_front {
            self.in_front = in_front;
            self.pace();
        }
        if visible != self.visible {
            journal::note(if visible { "app: the window is back in sight" } else { "app: the window is out of sight" });
            self.visible = visible;
            self.pace();
            self.sync_artwork();
            self.sync_lyrics();
            if visible {
                self.show_position();
            } else {
                self.browser.thumbs.trim();
            }
        } else {
            self.pace();
        }
    }

    /// The background chosen in the settings can't be drawn on this PC: the
    /// settings say Fluid from now on, as the window already does.
    fn background_failed(&mut self, kind: tint_backdrop::BackgroundKind) {
        let mut chosen = BackgroundConfiguration::default();
        self.settings.visuals.configure(&mut chosen);
        if chosen.kind != kind {
            return;
        }
        let prefs = &mut self.settings.visuals;
        prefs.look.kind = visuals::Kind::Fluid;
        prefs.preset = "custom".into();
        self.vault.save(&self.settings);
        self.show_visuals();
    }

    /// One of the window's own keys was pressed: true when the window took it.
    /// A held key's repeats are taken but do nothing, so holding Escape doesn't
    /// close a panel, leave TV mode and then Now Playing in one go.
    fn press(&mut self, key: keys::Key, modified: bool, repeat: bool) -> bool {
        let Some(window) = self.window.upgrade() else { return false };
        let shell = window.global::<Shell>();
        let context = keys::Context {
            typing: window.get_typing(),
            modified,
            ready: window.global::<Setup>().get_stage() == SetupStage::Ready,
            shown: match window.global::<Surfaces>().get_surface() {
                Surface::Library => keys::Shown::Library,
                Surface::NowPlaying => keys::Shown::NowPlaying,
                Surface::Lyrics => keys::Shown::Lyrics,
            },
            controls_hidden: window.global::<Playing>().get_controls_hidden(),
            panel_open: shell.get_panel() != crate::Panel::None,
        };
        let Some(action) = keys::route(key, &context) else { return false };
        if repeat {
            return true;
        }
        match action {
            keys::Action::TogglePlay => self.change(|player| player.toggle_play_pause(Instant::now())),
            keys::Action::ClosePanel => shell.set_panel(crate::Panel::None),
            keys::Action::LeaveTv => self.toggle_tv(),
            keys::Action::GoBack => self.go_back(),
        }
        true
    }

    /// The controls put away or brought back: "Hide controls", "Show controls",
    /// Escape or Down, or the pointer moving into the bottom of the window.
    fn toggle_tv(&mut self) {
        let Some(window) = self.window.upgrade() else { return };
        let playing = window.global::<Playing>();
        playing.set_controls_hidden(!playing.get_controls_hidden());
        playing.set_controls_awake(false);
        window.global::<Shell>().set_controls_awake(false);
        self.drowsy.stop();
        self.follow_tv();
    }

    /// TV mode is the controls put away on Now Playing or Lyrics. While it is on
    /// the window covers its screen, title bar and taskbar too, as the Mac's
    /// full screen does; leaving it puts the window back as it was.
    fn follow_tv(&mut self) {
        let Some(window) = self.window.upgrade() else { return };
        let tv = window.global::<Playing>().get_controls_hidden() && window.global::<Surfaces>().get_surface() != Surface::Library;
        if tv && !self.tv_screen.is_on() {
            self.tv_pointer.began();
        }
        let Some(full) = self.tv_screen.follow(tv, window.window().is_fullscreen()) else { return };
        journal::note(if full { "app: TV mode, full screen" } else { "app: TV mode left, the window as it was" });
        // Going full screen resizes the window at once, and Windows sends its
        // messages from inside the call; they are let in once this event is done.
        let weak = self.window.clone();
        Timer::single_shot(Duration::ZERO, move || {
            if let Some(window) = weak.upgrade() {
                window.window().set_fullscreen(full);
            }
        });
    }

    /// The pointer moved over the window, `at` its height in it (0 top, 1
    /// bottom). With the controls put away, they show again for 2.5 s, as on
    /// the Mac; a move into the bottom, where they sit, brings them back.
    fn stir(&mut self, at: f32) {
        let Some(window) = self.window.upgrade() else { return };
        if !window.global::<Playing>().get_controls_hidden() {
            return;
        }
        if window.global::<Shell>().get_panel() == crate::Panel::None && self.tv_pointer.moved(at) {
            self.toggle_tv();
            return;
        }
        window.global::<Shell>().set_controls_awake(true);
        window.global::<Playing>().set_controls_awake(true);
        self.drowsy.start(TimerMode::SingleShot, Duration::from_millis(2500), || with(|app| {
            if let Some(window) = app.window.upgrade() {
                window.global::<Shell>().set_controls_awake(false);
                window.global::<Playing>().set_controls_awake(false);
            }
        }));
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
/// How long the progress clock sleeps from `position` (ms into the song): until
/// the shown second changes or the next lyric line's cue, whichever is first,
/// and no more than a quarter second when `fine`. A few milliseconds past the
/// change, so the clock lands after it rather than just before.
fn progress_wait(position: f64, cue: Option<f64>, fine: bool) -> Duration {
    let to_second = 1000.0 - position.max(0.0).rem_euclid(1000.0);
    let mut wait = cue.filter(|cue| *cue > position).map_or(to_second, |cue| (cue - position).min(to_second));
    if fine {
        wait = wait.min(250.0);
    }
    Duration::from_millis(wait.max(0.0) as u64 + 4)
}

fn clock(ms: f64) -> String {
    let seconds = (ms.max(0.0) / 1000.0) as u64;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_progress_clock_wakes_when_the_shown_time_or_line_changes() {
        let ms = |wait: Duration| wait.as_millis();
        // Just past the next second, which both times change at.
        assert_eq!(ms(progress_wait(12_300.0, None, false)), 704);
        assert_eq!(ms(progress_wait(12_000.0, None, false)), 1004);
        // A lyric line due sooner wins; one behind is ignored.
        assert_eq!(ms(progress_wait(12_300.0, Some(12_500.0), false)), 204);
        assert_eq!(ms(progress_wait(12_300.0, Some(11_000.0), false)), 704);
        // While the window is drawn anyway the bar steps finely.
        assert_eq!(ms(progress_wait(12_300.0, None, true)), 254);
    }
}
