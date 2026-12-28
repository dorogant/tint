//! Spawns and controls Spotify's official headless client (`soloist`) over its
//! local loopback WebSocket API (`--ws 127.0.0.1:0`), translating what it says into
//! `CoreEvent`s. A port of Sources/Floe/Core/SoloistBackend.swift.
//!
//! The Swift class lives on the main actor, and every rule in it leans on that:
//! nothing changes between two lines of a method. Here one mutex around `Inner`
//! stands in for the actor. Each method and each step of a background task takes
//! it, checks that its generation is still the current one, and does its whole
//! step before letting go, so the rules read the same as in Swift.

use futures_util::{SinkExt, StreamExt};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio::process::ChildStderr;
use tokio::runtime::Handle;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio::time::{Instant, sleep, timeout};
use tokio_tungstenite::connect_async_with_config;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::handshake::client::Request;

use crate::event::{CoreEvent, RepeatMode};
use crate::paths::{self, Environment, Layout};
use crate::process::{self, ApiKey, KillOnClose, Launch};
use crate::protocol;

/// Soloist's exit code for a build past its 90 days.
pub const EXPIRED_EXIT_CODE: i32 = 10;

/// How long a start through the Web API waits for Soloist to say it is the
/// active device, as the Mac's `becomeActive`.
pub const ACTIVATION_TIMEOUT: Duration = Duration::from_secs(5);


/// Loopback either answers at once or not at all. Without a limit, a port that
/// accepts and then says nothing would hold the connection up for good.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);
const CLOSE_TIMEOUT: Duration = Duration::from_secs(1);

const MESSAGE_NO_KEY: &str = "Enter your Spotify Soloist API key to connect.";
const MESSAGE_NOT_INSTALLED: &str = "Spotify Soloist isn't installed yet. Download it from developer.spotify.com.";
const MESSAGE_NO_FOLDERS: &str = "Tint couldn't find the folder for its data.";
const MESSAGE_NO_WEBSOCKET: &str = "Spotify Soloist didn't open its local WebSocket server.";

/// Where soloist is and how patient to be with it. The defaults are the Mac
/// app's numbers and the standard Windows places.
#[derive(Clone, Debug)]
pub struct SoloistConfig {
    /// The binary, or the folder it is in. Tried before `TINT_SOLOIST_PATH`, Tint's
    /// own copy and `PATH`.
    pub binary: Option<PathBuf>,
    /// Soloist's login and settings. `log_out` deletes this folder and all in it,
    /// so it must be one only soloist uses. Default `%APPDATA%\Tint\Soloist`.
    pub data_dir: Option<PathBuf>,
    /// Soloist's downloaded audio. Default `%LOCALAPPDATA%\Tint\Cache\Soloist`.
    pub cache_dir: Option<PathBuf>,
    pub environment: Environment,
    /// How long soloist gets to open its WebSocket port.
    pub discovery_timeout: Duration,
    pub discovery_poll: Duration,
    /// The pause before connecting again when the socket drops under a soloist
    /// that is still running.
    pub reconnect_delay: Duration,
    /// How long after Spotify was asked for a start the next one waits for it to
    /// be over. That is answered in a third of a second, or hangs.
    pub older_start_timeout: Duration,
    /// How long an exit waits for the end of soloist's stderr before it is
    /// reported. Stderr normally ends with soloist; if it hasn't by now, something
    /// soloist started is holding it open, and what was read is all there will be.
    pub stderr_drain: Duration,
}

impl Default for SoloistConfig {
    fn default() -> SoloistConfig {
        SoloistConfig {
            binary: None,
            data_dir: None,
            cache_dir: None,
            environment: Environment::Process,
            discovery_timeout: Duration::from_secs(8),
            discovery_poll: Duration::from_millis(50),
            reconnect_delay: Duration::from_millis(400),
            older_start_timeout: Duration::from_secs(5),
            stderr_drain: Duration::from_millis(250),
        }
    }
}

impl SoloistConfig {
    /// The soloist that `start` would launch.
    pub fn find_binary(&self) -> Option<PathBuf> {
        paths::find_binary(self.binary.as_deref(), &self.environment)
    }

    pub fn data_directory(&self) -> Option<PathBuf> {
        self.data_dir.clone().or_else(|| paths::data_directory(Layout::HOST, &self.environment))
    }

    pub fn cache_directory(&self) -> Option<PathBuf> {
        self.cache_dir.clone().or_else(|| paths::cache_directory(Layout::HOST, &self.environment))
    }
}

/// What to play.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayRequest {
    pub context_uri: Option<String>,
    pub tracks: Option<Vec<String>>,
    pub start_uri: Option<String>,
    pub start_index: Option<i64>,
    pub shuffle: bool,
    /// A `RepeatMode` number. Any other number leaves repeat as it is.
    pub repeat_mode: i64,
    pub position_ms: Option<u32>,
    pub start_playing: bool,
}

impl Default for PlayRequest {
    fn default() -> PlayRequest {
        PlayRequest {
            context_uri: None,
            tracks: None,
            start_uri: None,
            start_index: None,
            shuffle: false,
            repeat_mode: 0,
            position_ms: None,
            start_playing: true,
        }
    }
}

/// Where the backend's events come out, in the order they happened.
pub type Events = mpsc::UnboundedReceiver<CoreEvent>;

/// Starts, through Spotify's Web API on Tint's own Connect device, what
/// Soloist's one-URI `play` can't say: an album or a playlist from a chosen
/// song, and a list of songs. Played by Soloist alone, such a song is a lone
/// track and Spotify fills the queue after it with recommendations. The app
/// gives one with `set_remote_start`, as it sets `FloeCore.startRemotely` on
/// the Mac; without one every request goes to Soloist.
pub trait RemoteStart: Send + Sync {
    /// Whether `request` needs the Web API. False for what one URI says (a
    /// whole context, a single song): Soloist plays that by itself. Asked
    /// under the backend's lock, so it must not block.
    fn takes(&self, request: &PlayRequest) -> bool;

    /// Starts `request` on the Connect device called `device_name`. Blocks;
    /// it runs on a blocking thread. An error makes Soloist play the song alone,
    /// and `CoreEvent::Alone` says so.
    /// The next start waits for this one, for a while from when `wanted` was asked
    /// last: that is to be before each question to Spotify, and again and again
    /// while Spotify has it wait. Once it says no, the start is best left.
    fn start(&self, request: &PlayRequest, device_name: &str, wanted: &dyn Fn() -> bool) -> Result<(), Box<dyn std::error::Error + Send + Sync>>;
}

/// The running soloist and the socket to it. Every method returns at once; what
/// came of it arrives as a `CoreEvent`. May be used from any thread. Dropping it
/// stops soloist.
pub struct SoloistBackend {
    shared: Arc<Shared>,
}

struct Shared {
    config: SoloistConfig,
    runtime: Handle,
    inner: Mutex<Inner>,
}

struct Inner {
    events: mpsc::UnboundedSender<CoreEvent>,
    /// Goes up with every start and every stop. A task carries the number it was
    /// started under and does nothing once it differs: whatever it was waiting on
    /// belongs to a soloist that has been replaced.
    generation: u64,
    protocol: protocol::State,
    stderr_tail: String,
    /// What is written here goes out on the WebSocket, in order.
    socket: Option<mpsc::UnboundedSender<String>>,
    process_id: Option<u32>,
    running: bool,
    stop_child: Option<oneshot::Sender<()>>,
    /// The last soloist's exit, or a logout's deleting. The next soloist starts
    /// after it: two of them in one data directory would fight over its files, and
    /// Windows won't delete what the old one still holds open.
    winding_down: Option<JoinHandle<()>>,
    remote: Option<Arc<dyn RemoteStart>>,
    /// A start through the Web API under way.
    remote_start: Option<JoinHandle<()>>,
    /// Goes up with every load and every stop, so what a start through the Web
    /// API comes back with after a newer load is dropped.
    load_generation: u64,
    /// Held while Spotify is being asked for a start, whoever has stopped waiting for the answer.
    asking: Arc<tokio::sync::Mutex<()>>,
    /// When Spotify was asked for one last.
    asked: Option<Instant>,
    /// A pause arrived while the Web API was still starting the song.
    paused_while_starting: bool,
    /// Waiting in `become_active` for Soloist to say it is the active device.
    activation_waiters: Vec<oneshot::Sender<bool>>,
}

impl SoloistBackend {
    /// Must be called on a Tokio runtime, which then runs the backend's tasks.
    pub fn new(config: SoloistConfig) -> (SoloistBackend, Events) {
        SoloistBackend::with_runtime(config, Handle::current())
    }

    pub fn with_runtime(config: SoloistConfig, runtime: Handle) -> (SoloistBackend, Events) {
        let (events, receiver) = mpsc::unbounded_channel();
        let inner = Inner {
            events,
            generation: 0,
            protocol: protocol::State::default(),
            stderr_tail: String::new(),
            socket: None,
            process_id: None,
            running: false,
            stop_child: None,
            winding_down: None,
            remote: None,
            remote_start: None,
            load_generation: 0,
            asking: Arc::default(),
            asked: None,
            paused_while_starting: false,
            activation_waiters: Vec::new(),
        };
        (SoloistBackend { shared: Arc::new(Shared { config, runtime, inner: Mutex::new(inner) }) }, receiver)
    }

    pub fn config(&self) -> &SoloistConfig {
        &self.shared.config
    }

    // MARK: - Lifecycle

    /// Starts soloist afresh, stopping the one that was running. `volume` is
    /// Spotify's 0…65535.
    pub fn start(&self, api_key: &str, volume: u16) {
        let shared = &self.shared;
        let mut inner = shared.lock();
        inner.stop();
        let key = api_key.trim();
        if key.is_empty() {
            inner.emit(login_failed(MESSAGE_NO_KEY, true));
            return;
        }
        let Some(binary) = shared.config.find_binary() else {
            inner.emit(login_failed(MESSAGE_NOT_INSTALLED, true));
            return;
        };

        inner.generation += 1;
        let generation = inner.generation;
        inner.protocol = protocol::State::default();
        inner.stderr_tail.clear();
        inner.emit(CoreEvent::Connecting);

        let (Some(data_dir), Some(cache_dir)) = (shared.config.data_directory(), shared.config.cache_directory()) else {
            inner.emit(login_failed(MESSAGE_NO_FOLDERS, true));
            return;
        };
        let launch = Launch {
            binary,
            data_dir,
            cache_dir,
            api_key: Arc::new(ApiKey::new(key)),
            initial_volume: protocol::percent(volume),
        };
        let (stop_child, stopped) = oneshot::channel();
        inner.stop_child = Some(stop_child);
        let previous = inner.winding_down.take();
        inner.winding_down = Some(shared.runtime.spawn(session(shared.clone(), generation, launch, previous, stopped)));
    }

    /// Ends soloist. Nothing is reported for it: whoever stops it knows.
    pub fn stop(&self) {
        self.shared.lock().stop();
    }

    /// Stops soloist and forgets the Spotify Connect session it had stored.
    pub fn log_out(&self) {
        let mut inner = self.shared.lock();
        inner.stop();
        let previous = inner.winding_down.take();
        let data_dir = self.shared.config.data_directory();
        inner.winding_down = Some(self.shared.runtime.spawn(async move {
            if let Some(previous) = previous {
                let _ = previous.await;
            }
            if let Some(data_dir) = data_dir {
                let _ = tokio::task::spawn_blocking(move || remove_directory(&data_dir)).await;
            }
        }));
        // Said now, not when the folder is gone, so it can't arrive after the
        // `Connecting` of a start that follows straight away.
        inner.emit(CoreEvent::LoggedOut);
    }

    /// Soloist's process id while it runs. The audio tap listens to this process.
    pub fn process_id(&self) -> Option<u32> {
        self.shared.lock().process_id
    }

    // MARK: - Commands

    /// Logged in, so commands are heard.
    pub fn is_ready(&self) -> bool {
        self.shared.lock().is_ready()
    }

    /// Where requests Soloist's one-URI `play` can't say are started from now
    /// on; `None` leaves every request to Soloist.
    pub fn set_remote_start(&self, remote: Option<Arc<dyn RemoteStart>>) {
        self.shared.lock().remote = remote;
    }

    /// Plays `request`: through the `RemoteStart` when it takes it, once Tint
    /// is the active device, and otherwise, or if Spotify refuses, with
    /// Soloist's `play`, which takes one URI: the song to start if the request
    /// names one, else its context. Queueing the rest of a list here would leave
    /// it ahead of every context played later. `FloeCore.loadSoloist` on the
    /// Mac. False when nothing was sent.
    pub fn load(&self, request: &PlayRequest) -> bool {
        let shared = &self.shared;
        let mut inner = shared.lock();
        if let Some(task) = inner.remote_start.take() {
            task.abort();
        }
        inner.load_generation += 1;
        inner.paused_while_starting = false;
        if !inner.is_ready() {
            return false;
        }
        let remote = inner.remote.clone().filter(|remote| remote.takes(request));
        if remote.is_some() {
            inner.prepare(request);
        } else if inner.asking.try_lock().is_ok() {
            return inner.load(request);
        }
        let task = remote_start(shared.clone(), inner.load_generation, request.clone(), remote);
        inner.remote_start = Some(shared.runtime.spawn(task));
        true
    }

    /// Asks Soloist to become the active device and waits, up to `wait`, for it
    /// to say so. True at once when it already is, false when no session is up.
    pub async fn become_active(&self, wait: Duration) -> bool {
        Shared::become_active(&self.shared, wait).await
    }

    pub fn play(&self) {
        let mut inner = self.shared.lock();
        inner.paused_while_starting = false;
        inner.send(protocol::play(None));
    }

    pub fn pause(&self) {
        let mut inner = self.shared.lock();
        if inner.remote_start.is_some() {
            inner.paused_while_starting = true;
        }
        inner.send(protocol::pause());
    }

    pub fn next(&self) {
        self.send(protocol::skip_next());
    }

    pub fn previous(&self) {
        self.send(protocol::skip_prev());
    }

    pub fn seek(&self, position_ms: u32) {
        self.send(protocol::seek(position_ms));
    }

    pub fn set_shuffle(&self, on: bool) {
        self.send(protocol::set_shuffle(on));
    }

    pub fn set_repeat(&self, mode: RepeatMode) {
        let inner = self.shared.lock();
        for command in protocol::set_repeat_commands(mode) {
            inner.send(command);
        }
    }

    /// Spotify's 0…65535.
    pub fn set_volume(&self, volume: u16) {
        self.send(protocol::set_volume(volume));
    }

    /// Makes Tint the device that plays, and plays (`protocol::take_over`).
    pub fn transfer_playback(&self) {
        let mut inner = self.shared.lock();
        let command = protocol::take_over(&mut inner.protocol, protocol::now_ms());
        inner.send(command);
    }

    /// False when soloist isn't there to take it.
    pub fn add_to_queue(&self, uri: &str) -> bool {
        let inner = self.shared.lock();
        if !inner.is_ready() {
            return false;
        }
        inner.send(protocol::add_to_queue(uri));
        true
    }

    fn send(&self, text: String) {
        self.shared.lock().send(text);
    }
}

impl Drop for SoloistBackend {
    fn drop(&mut self) {
        self.stop();
    }
}

fn login_failed(message: impl Into<String>, refused: bool) -> CoreEvent {
    CoreEvent::LoginFailed { message: message.into(), refused }
}

impl Inner {
    fn emit(&self, event: CoreEvent) {
        // Nobody listening any more is not this side's concern.
        let _ = self.events.send(event);
    }

    fn send(&self, text: String) {
        let Some(socket) = &self.socket else { return };
        if socket.send(text).is_err() {
            log::warn!("Soloist send failed: the socket has closed");
        }
    }

    fn is_ready(&self) -> bool {
        self.socket.is_some() && self.protocol.is_logged_in
    }

    /// A question that hangs keeps the lock it has, and every later start would wait for it again: they go by a new one.
    fn leave_behind(&mut self) -> tokio::sync::OwnedMutexGuard<()> {
        self.asking = Arc::default();
        self.asking.clone().try_lock_owned().expect("nobody else has it yet")
    }

    fn stop(&mut self) {
        self.generation += 1;
        if let Some(task) = self.remote_start.take() {
            task.abort();
        }
        self.load_generation += 1;
        self.resume_activation_waiters(false);
        // Dropping the sender is what closes the socket.
        self.socket = None;
        if let Some(stop_child) = self.stop_child.take() {
            let _ = stop_child.send(());
        }
        self.running = false;
        self.process_id = None;
        self.protocol = protocol::State::default();
    }

    fn resume_activation_waiters(&mut self, active: bool) {
        for waiter in self.activation_waiters.drain(..) {
            let _ = waiter.send(active);
        }
    }

    fn prepare(&self, request: &PlayRequest) {
        self.send(protocol::set_shuffle(request.shuffle));
        if let Some(mode) = RepeatMode::from_raw(request.repeat_mode) {
            for command in protocol::set_repeat_commands(mode) {
                self.send(command);
            }
        }
    }

    fn load(&self, request: &PlayRequest) -> bool {
        if !self.is_ready() {
            return false;
        }
        let named = |uri: &Option<String>| uri.clone().filter(|uri| !uri.is_empty());
        let target = if let Some(start) = named(&request.start_uri) {
            start
        } else if let Some(context) = named(&request.context_uri) {
            context
        } else if let Some(tracks) = request.tracks.as_deref().filter(|tracks| !tracks.is_empty()) {
            let index = request.start_index.unwrap_or(0).clamp(0, tracks.len() as i64 - 1);
            tracks[index as usize].clone()
        } else {
            return false;
        };
        self.prepare(request);
        self.send(protocol::play(Some(&target)));
        if let Some(position) = request.position_ms.filter(|&position| position > 0) {
            self.send(protocol::seek(position));
        }
        if !request.start_playing {
            self.send(protocol::pause());
        }
        true
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        // A panic elsewhere leaves `Inner` whole: every step finishes what it
        // changes before anything in it can fail.
        self.inner.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn is_current(&self, generation: u64) -> bool {
        self.lock().generation == generation
    }

    /// Still this generation, and its soloist hasn't quit.
    fn is_serving(&self, generation: u64) -> bool {
        let inner = self.lock();
        inner.generation == generation && inner.running
    }

    fn fail(&self, generation: u64, message: String, refused: bool) {
        let inner = self.lock();
        if inner.generation == generation {
            inner.emit(login_failed(message, refused));
        }
    }

    /// One message from soloist. False once it is nobody's to hear.
    fn receive(&self, generation: u64, json: &[u8], key: &ApiKey) -> bool {
        let mut inner = self.lock();
        if inner.generation != generation {
            return false;
        }
        let decoded = protocol::decode(json, &mut inner.protocol, protocol::now_ms());
        if let Some(error) = &decoded.error_message {
            log::warn!("Soloist error: {}", key.redact(error));
        }
        for event in decoded.events {
            inner.emit(event);
        }
        if decoded.should_fetch_state {
            inner.send(protocol::get_state());
            inner.send(protocol::get_queue(10));
        }
        if decoded.should_play {
            inner.send(protocol::play(None));
        }
        if inner.protocol.is_active {
            inner.resume_activation_waiters(true);
        }
        true
    }

    async fn become_active(&self, wait: Duration) -> bool {
        let answer = {
            let mut inner = self.lock();
            if inner.protocol.is_active {
                return true;
            }
            if !inner.is_ready() {
                return false;
            }
            inner.send(protocol::activate());
            let (waiter, answer) = oneshot::channel();
            inner.activation_waiters.push(waiter);
            answer
        };
        // A stop drops the waiter, which reads as not active.
        matches!(timeout(wait, answer).await, Ok(Ok(true)))
    }

    /// Soloist quit by itself. Recorded the moment it happens, apart from the
    /// report: the report waits for soloist's last words, and in that wait nothing
    /// may still take soloist for running. The wait for its port would otherwise
    /// run out there and report a port that never opened instead of the exit.
    fn exited(&self, generation: u64) {
        let mut inner = self.lock();
        if inner.generation != generation {
            return;
        }
        inner.running = false;
        inner.process_id = None;
        inner.socket = None;
        inner.stop_child = None;
    }

    fn handle_termination(&self, generation: u64, status: i32) {
        let inner = self.lock();
        if inner.generation != generation {
            return;
        }

        if status == EXPIRED_EXIT_CODE {
            inner.emit(CoreEvent::SoloistExpired);
            return;
        }
        if inner.protocol.is_logged_in {
            inner.emit(CoreEvent::Disconnected);
        } else {
            let hint = process::stderr_hint(&inner.stderr_tail)
                .unwrap_or_else(|| format!("Spotify Soloist exited (code {status}). Check your Soloist API key."));
            let lower = hint.to_lowercase();
            let refused = lower.contains("api key") || lower.contains("unauthorized") || lower.contains("invalid");
            inner.emit(login_failed(hint, refused));
        }
    }
}

// MARK: - Starting through the Web API

/// The rest of a `load` that the `RemoteStart` takes. Started on an inactive
/// device, the Mac's song played for about 130 ms and then the other device's
/// pause was laid over it (the owner's log, 2026-12-04), so Tint is made the
/// active device first. Whatever the Web API answers after a newer load or a
/// stop is dropped.
///
/// What it has been asked for before can't be called back, and would play over
/// this when it comes: it is waited for, also by a load that is Soloist's own.
async fn remote_start(shared: Arc<Shared>, load_generation: u64, request: PlayRequest, remote: Option<Arc<dyn RemoteStart>>) {
    // Counted from when that was asked for, or each further press would wait as long again.
    let (asking, since) = {
        let inner = shared.lock();
        (inner.asking.clone(), inner.asked.map_or(Duration::ZERO, |asked| asked.elapsed()))
    };
    let turn = match timeout(shared.config.older_start_timeout.saturating_sub(since), asking.lock_owned()).await {
        Ok(turn) => turn,
        Err(_) => shared.lock().leave_behind(),
    };
    let current = move |inner: &Inner| inner.load_generation == load_generation;
    let Some(remote) = remote else {
        let mut inner = shared.lock();
        if current(&inner) {
            inner.remote_start = None;
            let start_playing = request.start_playing && !inner.paused_while_starting;
            inner.load(&PlayRequest { start_playing, ..request });
        }
        return;
    };
    let active = shared.become_active(ACTIVATION_TIMEOUT).await;
    log::info!("Web API start: Tint active {active}");
    if !current(&shared.lock()) {
        return;
    }
    let (wanted, asking) = (request.clone(), shared.clone());
    let answer = tokio::task::spawn_blocking(move || {
        let _turn = turn;
        let still = || {
            let mut inner = asking.lock();
            let still = current(&inner);
            if still {
                inner.asked = Some(Instant::now());
            }
            still
        };
        remote.start(&wanted, process::DEVICE_NAME, &still).map_err(|error| error.to_string())
    }).await;
    let mut inner = shared.lock();
    if !current(&inner) {
        return;
    }
    match answer.unwrap_or_else(|error| Err(error.to_string())) {
        Ok(()) => {
            log::info!("Web API start accepted");
            if !request.start_playing || inner.paused_while_starting {
                inner.send(protocol::pause());
            }
        }
        Err(error) => {
            log::info!("Web API start failed ({error}); playing the song alone");
            let mut alone = request;
            if inner.paused_while_starting {
                alone.start_playing = false;
            }
            inner.load(&alone);
            if let Some(uri) = alone.start_uri {
                inner.emit(CoreEvent::Alone { uri });
            }
        }
    }
    inner.remote_start = None;
}

// MARK: - One soloist, from launch to exit

async fn session(
    shared: Arc<Shared>,
    generation: u64,
    launch: Launch,
    previous: Option<JoinHandle<()>>,
    mut stopped: oneshot::Receiver<()>,
) {
    if let Some(previous) = previous {
        let _ = previous.await;
    }
    if !shared.is_current(generation) {
        return;
    }

    if let Err(error) = launch.prepare_directories() {
        shared.fail(generation, error.to_string(), true);
        return;
    }
    // Remove stale runtime discovery files before spawning a fresh daemon, or the
    // last soloist's port would be taken for this one's.
    let _ = std::fs::remove_file(launch.data_dir.join("ws.addr"));
    let _ = std::fs::remove_file(launch.data_dir.join("ws.port"));

    log::debug!("Starting {}", launch.describe());
    let mut child = match launch.command().spawn() {
        Ok(child) => child,
        Err(error) => {
            shared.fail(generation, format!("Couldn't start Spotify Soloist: {error}"), true);
            return;
        }
    };
    let job = match KillOnClose::adopt(&child) {
        Ok(job) => Some(job),
        Err(error) => {
            // Soloist plays all the same; it only loses the guard against
            // outliving a Tint that crashes.
            log::warn!("Couldn't put soloist in a job: {error}");
            None
        }
    };
    {
        let mut inner = shared.lock();
        // A stop in the meantime has already left its word in `stopped`, which the
        // select below hears first.
        if inner.generation == generation {
            inner.process_id = child.id();
            inner.running = true;
        }
    }
    log::info!("Started soloist pid {}", child.id().unwrap_or(0));

    let stderr = child.stderr.take().map(|pipe| tokio::spawn(read_stderr(shared.clone(), generation, pipe, launch.api_key.clone())));
    tokio::spawn(connection(shared.clone(), generation, launch.data_dir.clone(), launch.api_key.clone()));

    tokio::select! {
        biased;
        _ = &mut stopped => process::end(child, job).await,
        status = child.wait() => {
            shared.exited(generation);
            // Its last words first: they are the reason it gives for leaving.
            if let Some(stderr) = stderr {
                let _ = timeout(shared.config.stderr_drain, stderr).await;
            }
            shared.handle_termination(generation, status.map_or(-1, process::exit_code));
        }
    }
}

/// Keeps the end of what soloist writes to stderr. It reads until the pipe closes
/// even when nobody wants the text any more: a full pipe would stop soloist.
async fn read_stderr(shared: Arc<Shared>, generation: u64, mut pipe: ChildStderr, key: Arc<ApiKey>) {
    let mut buffer = [0u8; 4096];
    loop {
        let count = match pipe.read(&mut buffer).await {
            Ok(0) | Err(_) => return,
            Ok(count) => count,
        };
        let chunk = String::from_utf8_lossy(&buffer[..count]);
        let mut inner = shared.lock();
        if inner.generation == generation {
            process::append_tail(&mut inner.stderr_tail, &chunk, &key);
        }
    }
}

// MARK: - WebSocket loop

/// Finds soloist's port, connects, and connects again whenever the socket drops
/// while soloist is still running.
async fn connection(shared: Arc<Shared>, generation: u64, data_dir: PathBuf, key: Arc<ApiKey>) {
    loop {
        let Some(request) = discover(&shared, generation, &data_dir).await else { return };
        let Some(reason) = socket(&shared, generation, request, &key).await else { return };
        {
            let mut inner = shared.lock();
            if inner.generation != generation {
                return;
            }
            log::info!("Soloist WebSocket closed: {reason}");
            if !inner.running {
                return;
            }
            // Until the next connection there is nothing to send on, and a `load`
            // must say so instead of losing its commands.
            inner.socket = None;
        }
        // Transient local socket drop while the daemon is alive: reconnect.
        sleep(shared.config.reconnect_delay).await;
    }
}

/// Waits for soloist to bind its local WebSocket port and write `ws.addr` and
/// `ws.port`. `None` when this generation is over, or when soloist never did, in
/// which case it has been reported and stopped.
async fn discover(shared: &Shared, generation: u64, data_dir: &Path) -> Option<Request> {
    let deadline = Instant::now() + shared.config.discovery_timeout;
    loop {
        if !shared.is_serving(generation) {
            return None;
        }
        if let Some(request) = endpoint(data_dir) {
            return Some(request);
        }
        if Instant::now() >= deadline {
            break;
        }
        sleep(shared.config.discovery_poll).await;
    }
    let mut inner = shared.lock();
    if inner.generation == generation && inner.running {
        let detail = process::stderr_hint(&inner.stderr_tail).unwrap_or_else(|| MESSAGE_NO_WEBSOCKET.to_owned());
        inner.emit(login_failed(detail, false));
        inner.stop();
    }
    None
}

fn endpoint(data_dir: &Path) -> Option<Request> {
    let read = |name: &str| {
        let text = std::fs::read_to_string(data_dir.join(name)).ok()?;
        let text = text.trim();
        (!text.is_empty()).then(|| text.to_owned())
    };
    let (addr, port) = (read("ws.addr")?, read("ws.port")?);
    format!("ws://{addr}:{port}").into_client_request().ok()
}

/// One connection, until it ends. `Some` with the reason when it dropped, `None`
/// when it was closed on purpose.
async fn socket(shared: &Shared, generation: u64, request: Request, key: &ApiKey) -> Option<String> {
    let (outgoing, mut queued) = mpsc::unbounded_channel::<String>();
    {
        // The socket is there to be written to from now on, as a URLSession task
        // is before it has connected: what is sent meanwhile goes out once it has.
        let mut inner = shared.lock();
        if inner.generation != generation || !inner.running {
            return None;
        }
        inner.socket = Some(outgoing);
        inner.send(protocol::get_auth_state());
    }

    // Commands are a few bytes each and wanted at once, so no waiting to batch them.
    let mut stream = match timeout(HANDSHAKE_TIMEOUT, connect_async_with_config(request, None, true)).await {
        Ok(Ok((stream, _))) => stream,
        Ok(Err(error)) => return Some(error.to_string()),
        Err(_) => return Some("the handshake timed out".to_owned()),
    };

    loop {
        tokio::select! {
            incoming = stream.next() => {
                let heard = match incoming {
                    Some(Ok(Message::Text(text))) => shared.receive(generation, text.as_bytes(), key),
                    Some(Ok(Message::Binary(data))) => shared.receive(generation, &data, key),
                    Some(Ok(Message::Close(_))) | None => return Some("soloist closed it".to_owned()),
                    Some(Ok(_)) => true,
                    Some(Err(error)) => return Some(error.to_string()),
                };
                if !heard {
                    break;
                }
            }
            text = queued.recv() => match text {
                Some(text) if shared.is_current(generation) => {
                    if let Err(error) = stream.send(Message::text(text)).await {
                        return Some(error.to_string());
                    }
                }
                // The sender was dropped: a stop, or soloist quit.
                _ => break,
            },
        }
    }
    let _ = timeout(CLOSE_TIMEOUT, stream.close(None)).await;
    None
}

/// Windows deletes nothing that is open, and a virus scanner or the indexer may
/// hold a file for a moment after soloist has gone, so a refusal is tried again.
fn remove_directory(directory: &Path) {
    for attempt in 0..5 {
        match std::fs::remove_dir_all(directory) {
            Ok(()) => return,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
            Err(error) if attempt == 4 => log::warn!("Couldn't clear soloist's data: {error}"),
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    }
}
