//! Only the engine is synthetic, as in Tests/PlaybackTransportTestSupport.swift:
//! the `Player` and its events are the production ones. No Soloist, login,
//! network or audio, and no clock: a test's time is `now`, moved by `advance`.

#![allow(dead_code)]

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

use tint_player::{Changes, CoreEvent, DEFAULT_VOLUME, Engine, PlayRequest, Player, RepeatMode, TrackInfo, soloist_echo};

/// The transport commands, as the Swift fake records them. Loads, starts and
/// the settings are kept apart, so a test can say exactly which of these went out.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Previous,
    Next,
    Seek(u32),
    Play,
    Pause,
    Transfer,
}

pub struct FakeEngine {
    pub commands: RefCell<Vec<Command>>,
    pub loads: RefCell<Vec<PlayRequest>>,
    /// Key and volume of every start.
    pub starts: RefCell<Vec<(String, u16)>>,
    pub logouts: Cell<usize>,
    pub shuffles: RefCell<Vec<bool>>,
    pub repeats: RefCell<Vec<RepeatMode>>,
    pub volumes: RefCell<Vec<u16>>,
    pub queued: RefCell<Vec<String>>,
    /// False stands for an engine with no session: it takes no load and no queueing.
    pub ready: Cell<bool>,
    /// Report volumes back in whole percents, as Soloist does.
    pub whole_percents: Cell<bool>,
}

impl Default for FakeEngine {
    fn default() -> FakeEngine {
        FakeEngine {
            commands: RefCell::default(),
            loads: RefCell::default(),
            starts: RefCell::default(),
            logouts: Cell::new(0),
            shuffles: RefCell::default(),
            repeats: RefCell::default(),
            volumes: RefCell::default(),
            queued: RefCell::default(),
            ready: Cell::new(true),
            whole_percents: Cell::new(false),
        }
    }
}

impl Engine for FakeEngine {
    fn start(&self, api_key: &str, volume: u16) {
        self.starts.borrow_mut().push((api_key.to_owned(), volume));
    }

    fn log_out(&self) {
        self.logouts.set(self.logouts.get() + 1);
    }

    fn load(&self, request: &PlayRequest) -> bool {
        if self.ready.get() {
            self.loads.borrow_mut().push(request.clone());
        }
        self.ready.get()
    }

    fn play(&self) {
        self.commands.borrow_mut().push(Command::Play);
    }

    fn pause(&self) {
        self.commands.borrow_mut().push(Command::Pause);
    }

    fn next(&self) {
        self.commands.borrow_mut().push(Command::Next);
    }

    fn previous(&self) {
        self.commands.borrow_mut().push(Command::Previous);
    }

    fn seek(&self, position_ms: u32) {
        self.commands.borrow_mut().push(Command::Seek(position_ms));
    }

    fn set_shuffle(&self, on: bool) {
        self.shuffles.borrow_mut().push(on);
    }

    fn set_repeat(&self, mode: RepeatMode) {
        self.repeats.borrow_mut().push(mode);
    }

    fn set_volume(&self, volume: u16) -> u16 {
        self.volumes.borrow_mut().push(volume);
        if self.whole_percents.get() { soloist_echo(volume) } else { volume }
    }

    fn transfer_playback(&self) {
        self.commands.borrow_mut().push(Command::Transfer);
    }

    fn add_to_queue(&self, uri: &str) -> bool {
        if self.ready.get() {
            self.queued.borrow_mut().push(uri.to_owned());
        }
        self.ready.get()
    }
}

/// A `Player` over the fake engine, and the time of day.
pub struct Scene {
    pub player: Player<FakeEngine>,
    pub now: Instant,
}

impl Scene {
    /// Nobody signed in.
    pub fn new() -> Scene {
        let now = Instant::now();
        Scene { player: Player::new(FakeEngine::default(), DEFAULT_VOLUME, now), now }
    }

    /// Signed in with a key (so a dropped session is tried again) and connected.
    pub fn connected() -> Scene {
        let mut scene = Scene::new();
        scene.player.connect_soloist("synthetic-key", scene.now);
        scene.deliver(CoreEvent::Connecting);
        scene.deliver(connected());
        scene
    }

    /// `playing(_:at:)` of the Swift tests: a session, `track` loaded and playing
    /// from `position`. Like there, nobody entered a key.
    pub fn playing(track: &TrackInfo, position: f64) -> Scene {
        let mut scene = Scene::new();
        scene.deliver(connected());
        scene.deliver(CoreEvent::Track(track.clone()));
        scene.deliver(CoreEvent::Playing { position_ms: position });
        scene
    }

    pub fn deliver(&mut self, event: CoreEvent) -> Changes {
        self.player.apply(event, self.now)
    }

    pub fn advance(&mut self, milliseconds: u64) {
        self.now += Duration::from_millis(milliseconds);
    }

    /// Where the song is now.
    pub fn position(&self) -> f64 {
        self.player.position_ms(self.now)
    }

    /// Where the song will be `milliseconds` from now.
    pub fn position_in(&self, milliseconds: u64) -> f64 {
        self.player.position_ms(self.now + Duration::from_millis(milliseconds))
    }

    pub fn commands(&self) -> Vec<Command> {
        self.player.engine().commands.borrow().clone()
    }

    pub fn loads(&self) -> Vec<PlayRequest> {
        self.player.engine().loads.borrow().clone()
    }

    pub fn starts(&self) -> Vec<(String, u16)> {
        self.player.engine().starts.borrow().clone()
    }

    pub fn is_playing(&self) -> bool {
        self.player.state().is_playing
    }

    pub fn is_loading(&self) -> bool {
        self.player.state().is_loading
    }

    pub fn display_track(&self) -> Option<&TrackInfo> {
        self.player.state().display_track()
    }
}

pub fn connected() -> CoreEvent {
    CoreEvent::Connected { username: "Synthetic listener".into() }
}

pub fn track(id: &str) -> TrackInfo {
    TrackInfo {
        uri: format!("spotify:track:{id}"),
        name: format!("Synthetic {id}"),
        artists: Vec::new(),
        album: Some("Synthetic album".into()),
        duration_ms: 180000.0,
        explicit: false,
        cover_url: None,
    }
}

pub fn navigation(track: &TrackInfo, has_previous: bool) -> CoreEvent {
    CoreEvent::Navigation { uri: track.uri.clone(), has_previous }
}

pub fn stopped(track: &TrackInfo) -> CoreEvent {
    CoreEvent::Stopped { uri: Some(track.uri.clone()) }
}

pub fn playing(position_ms: f64) -> CoreEvent {
    CoreEvent::Playing { position_ms }
}

pub fn paused(position_ms: f64) -> CoreEvent {
    CoreEvent::Paused { position_ms }
}

pub fn loading(position_ms: f64) -> CoreEvent {
    CoreEvent::Loading { position_ms }
}

pub fn position(position_ms: f64) -> CoreEvent {
    CoreEvent::Position { position_ms }
}

pub fn context(uri: &str) -> PlayRequest {
    PlayRequest { context_uri: Some(uri.into()), ..PlayRequest::default() }
}
