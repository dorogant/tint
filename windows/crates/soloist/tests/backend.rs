//! The backend against a fake: this file plays soloist's WebSocket server, and
//! `soloist-stub` (stub/main.rs) plays its process. No test here can reach the real
//! soloist: the binary is always the stub, and the environment given to the lookup
//! is empty.

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tint_soloist::{CoreEvent, Environment, Events, PlayRequest, RepeatMode, SoloistBackend, SoloistConfig};
use tokio::io::AsyncReadExt;
use tokio::net::{TcpListener, TcpStream};
use tokio::time::{sleep, timeout};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{WebSocketStream, accept_async};

/// Made up. The tests look for it wherever it must not turn up.
const KEY: &str = "made-up-soloist-key-7f3a91";
/// Long enough for a loaded CI machine; a passing test never waits it out.
const PATIENCE: Duration = Duration::from_secs(15);
/// How long nothing must happen for it to count as nothing happening.
const QUIET: Duration = Duration::from_millis(400);

const LOGGED_OUT: &str = r#"{"type":"auth_state","logged_in":false,"is_active":false,"device_name":"Tint"}"#;
const LOGGED_IN: &str = r#"{"type":"auth_state","logged_in":true,"is_active":true,"device_name":"Tint"}"#;

/// One backend with its stub's folders and the two listeners the stub is pointed at.
struct Rig {
    dir: PathBuf,
    backend: SoloistBackend,
    events: Events,
    server: TcpListener,
    alive: TcpListener,
}

impl Rig {
    /// `plan` is the stub's; `{ws}` and `{hold}` in it become this rig's addresses.
    async fn new(plan: &str) -> Rig {
        Rig::with(plan, |_| {}).await
    }

    async fn with(plan: &str, adjust: impl FnOnce(&mut SoloistConfig)) -> Rig {
        // A program just built is slow the first time it runs, while the system
        // checks it. That wait is taken here, once, so it isn't taken inside a
        // test that gives soloist a short while to do something.
        static WARM: std::sync::Once = std::sync::Once::new();
        WARM.call_once(|| {
            std::process::Command::new(env!("CARGO_BIN_EXE_soloist-stub")).arg("--version").output().unwrap();
        });
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir()
            .join(format!("tint-soloist-test-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed)));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("data")).unwrap();

        let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let alive = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let plan = plan
            .replace("{ws}", &server.local_addr().unwrap().to_string())
            .replace("{hold}", &alive.local_addr().unwrap().to_string());
        std::fs::write(dir.join("data").join("stub.plan"), plan).unwrap();

        let mut config = SoloistConfig {
            binary: Some(PathBuf::from(env!("CARGO_BIN_EXE_soloist-stub"))),
            data_dir: Some(dir.join("data")),
            cache_dir: Some(dir.join("cache")),
            environment: Environment::fixed::<&str, &str>([]),
            reconnect_delay: Duration::from_millis(50),
            ..SoloistConfig::default()
        };
        adjust(&mut config);
        let (backend, events) = SoloistBackend::new(config);
        Rig { dir, backend, events, server, alive }
    }

    fn data(&self, name: &str) -> PathBuf {
        self.dir.join("data").join(name)
    }

    async fn event(&mut self) -> CoreEvent {
        timeout(PATIENCE, self.events.recv()).await.expect("an event in time").expect("the backend is alive")
    }

    async fn quiet(&mut self) {
        self.quiet_for(QUIET).await;
    }

    async fn quiet_for(&mut self, time: Duration) {
        if let Ok(event) = timeout(time, self.events.recv()).await {
            panic!("nothing should have been reported, but {event:?} was");
        }
    }

    /// The backend's next WebSocket connection.
    async fn peer(&self) -> Peer {
        let (stream, _) = timeout(PATIENCE, self.server.accept()).await.expect("a connection in time").unwrap();
        Peer(accept_async(stream).await.unwrap())
    }

    /// The connection the stub holds for as long as it lives.
    async fn child(&self) -> TcpStream {
        timeout(PATIENCE, self.alive.accept()).await.expect("the stub in time").unwrap().0
    }

    /// Starts, pairs and logs in, leaving the three events and the three commands
    /// of that behind.
    async fn logged_in(&mut self) -> Peer {
        self.backend.start(KEY, 32768);
        assert_eq!(self.event().await, CoreEvent::Connecting);
        let mut peer = self.peer().await;
        assert_eq!(peer.command().await, json!({"type": "command", "command": "get_auth_state"}));
        peer.say(LOGGED_IN).await;
        assert_eq!(self.event().await, CoreEvent::Connected { username: "Tint".into() });
        assert_eq!(peer.command().await, json!({"type": "command", "command": "get_state"}));
        assert_eq!(peer.command().await, json!({"type": "command", "command": "get_queue", "limit": 10}));
        peer
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.backend.stop();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The fake soloist's end of one connection.
struct Peer(WebSocketStream<TcpStream>);

impl Peer {
    /// The next command the backend sent.
    async fn command(&mut self) -> Value {
        loop {
            match timeout(PATIENCE, self.0.next()).await.expect("a command in time") {
                Some(Ok(Message::Text(text))) => return serde_json::from_str(&text).unwrap(),
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
                other => panic!("expected a command, got {other:?}"),
            }
        }
    }

    async fn commands(&mut self, count: usize) -> Vec<Value> {
        let mut commands = Vec::new();
        for _ in 0..count {
            commands.push(self.command().await);
        }
        commands
    }

    async fn say(&mut self, json: &str) {
        self.0.send(Message::text(json)).await.unwrap();
    }

    /// Waits for the backend to close its end.
    async fn closed(&mut self) {
        loop {
            match timeout(PATIENCE, self.0.next()).await.expect("the socket to close in time") {
                None | Some(Err(_)) | Some(Ok(Message::Close(_))) => return,
                Some(Ok(_)) => {}
            }
        }
    }
}

/// Waits for the stub behind this connection to be gone.
async fn gone(mut child: TcpStream) {
    let mut byte = [0u8; 1];
    match timeout(PATIENCE, child.read(&mut byte)).await.expect("the stub to be gone in time") {
        Ok(0) | Err(_) => {}
        Ok(_) => panic!("the stub never writes"),
    }
}

async fn file(path: &Path) -> String {
    for _ in 0..1500 {
        if let Ok(text) = std::fs::read_to_string(path) {
            return text;
        }
        sleep(Duration::from_millis(10)).await;
    }
    panic!("{} never appeared", path.display());
}

fn command(name: &str) -> Value {
    json!({"type": "command", "command": name})
}

fn with(name: &str, fields: Value) -> Value {
    let mut command = command(name);
    command.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
    command
}

#[test]
fn the_handle_can_be_sent_and_shared() {
    fn sendable<T: Send + Sync>() {}
    sendable::<SoloistBackend>();
    sendable::<Events>();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn starts_soloist_with_the_mac_apps_flags_and_follows_it_through_pairing() {
    let mut rig = Rig::new("hold={hold}\nws={ws}\n").await;
    // What a soloist that ran before left behind. Taken for this one's, the
    // backend would connect to a port nobody listens on.
    std::fs::write(rig.data("ws.addr"), "127.0.0.1").unwrap();
    std::fs::write(rig.data("ws.port"), "9").unwrap();
    assert_eq!(rig.backend.process_id(), None);

    rig.backend.start(&format!("  {KEY}\n"), 32768);
    assert_eq!(rig.event().await, CoreEvent::Connecting);
    let mut peer = rig.peer().await;
    assert_eq!(peer.command().await, command("get_auth_state"));

    peer.say(LOGGED_OUT).await;
    assert_eq!(rig.event().await, CoreEvent::AwaitingPairing { device_name: "Tint".into() });
    assert!(!rig.backend.is_ready());
    assert!(!rig.backend.load(&PlayRequest { start_uri: Some("spotify:track:abc".into()), ..PlayRequest::default() }));
    assert!(!rig.backend.add_to_queue("spotify:track:abc"));

    peer.say(LOGGED_IN).await;
    assert_eq!(rig.event().await, CoreEvent::Connected { username: "Tint".into() });
    assert_eq!(peer.commands(2).await, [command("get_state"), with("get_queue", json!({"limit": 10}))]);
    assert!(rig.backend.is_ready());

    peer.say(
        r#"{
          "type": "playback_state", "status": "paused",
          "item": { "uri": "spotify:track:abc", "decorations": { "identity": { "name": "Starlight" } } },
          "position": { "position_ms": 10000, "timestamp_ms": 1000000, "speed": 0 },
          "volume": 50, "is_active": true, "options": { "shuffle": true, "repeat": "context" }
        }"#,
    )
    .await;
    assert!(matches!(rig.event().await, CoreEvent::Track(track) if track.uri == "spotify:track:abc" && track.name == "Starlight"));
    assert_eq!(rig.event().await, CoreEvent::Paused { position_ms: 10000.0 });
    assert_eq!(rig.event().await, CoreEvent::Volume { volume: 32768 });
    assert_eq!(rig.event().await, CoreEvent::Shuffle { shuffle: true });
    assert_eq!(rig.event().await, CoreEvent::RepeatMode { mode: RepeatMode::Context });
    assert_eq!(rig.event().await, CoreEvent::DeviceActive);

    // An error is for the log, and a binary frame is read like a text one.
    peer.say(r#"{"type":"error","message":"no such command"}"#).await;
    peer.0.send(Message::binary(br#"{"type":"queue_changed","previous":[{"uid":"1"}]}"#.to_vec())).await.unwrap();
    assert_eq!(rig.event().await, CoreEvent::Navigation { uri: "spotify:track:abc".into(), has_previous: true });
    rig.quiet().await;

    let pid = file(&rig.data("stub.pid")).await;
    assert_eq!(rig.backend.process_id().map(|pid| pid.to_string()), Some(pid));
    assert_eq!(file(&rig.data("stub.stale")).await, "no", "the last soloist's port files must go before the next starts");
    let arguments = file(&rig.data("stub.args")).await;
    assert_eq!(
        arguments.lines().collect::<Vec<_>>(),
        [
            "--device-name",
            "Tint",
            "--api-key",
            KEY,
            "--data-dir",
            &rig.dir.join("data").display().to_string(),
            "--cache-dir",
            &rig.dir.join("cache").display().to_string(),
            "--cache-size",
            "1024",
            "--initial-volume",
            "50",
            "--ws",
            "127.0.0.1:0",
        ]
    );
    assert!(rig.dir.join("cache").is_dir());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_command_reaches_soloist_in_order() {
    let mut rig = Rig::new("ws={ws}\n").await;
    let mut peer = rig.logged_in().await;
    let backend = &rig.backend;

    backend.play();
    backend.pause();
    backend.next();
    backend.previous();
    backend.seek(1234);
    backend.set_shuffle(true);
    backend.set_repeat(RepeatMode::Track);
    backend.set_volume(65535);
    backend.transfer_playback();
    assert!(backend.add_to_queue("spotify:track:queued"));
    assert_eq!(
        peer.commands(11).await,
        [
            command("play"),
            command("pause"),
            command("skip_next"),
            command("skip_prev"),
            with("seek", json!({"position_ms": 1234})),
            with("set_shuffle", json!({"enabled": true})),
            with("set_repeat_context", json!({"enabled": false})),
            with("set_repeat_track", json!({"enabled": true})),
            with("set_volume", json!({"volume": 100})),
            // Logged in as the active device, a takeover is a plain play.
            command("play"),
            with("add_to_queue", json!({"uri": "spotify:track:queued"})),
        ]
    );

    // Another device has the session: the play waits until Soloist has taken over.
    peer.say(r#"{"type":"device_changed","is_active":false}"#).await;
    assert_eq!(rig.event().await, CoreEvent::DeviceInactive);
    rig.backend.transfer_playback();
    assert_eq!(peer.command().await, command("activate"));
    peer.say(r#"{"type":"device_changed","is_active":true}"#).await;
    assert_eq!(peer.command().await, command("play"));
    let backend = &rig.backend;

    // A named song wins over its context, and the request's settings go first.
    assert!(backend.load(&PlayRequest {
        context_uri: Some("spotify:playlist:list".into()),
        tracks: Some(vec!["spotify:track:other".into()]),
        start_uri: Some("spotify:track:start".into()),
        shuffle: true,
        repeat_mode: 1,
        position_ms: Some(5000),
        start_playing: false,
        ..PlayRequest::default()
    }));
    assert_eq!(
        peer.commands(6).await,
        [
            with("set_shuffle", json!({"enabled": true})),
            with("set_repeat_track", json!({"enabled": false})),
            with("set_repeat_context", json!({"enabled": true})),
            with("play", json!({"uri": "spotify:track:start"})),
            with("seek", json!({"position_ms": 5000})),
            command("pause"),
        ]
    );

    assert!(backend.load(&PlayRequest {
        context_uri: Some("spotify:playlist:list".into()),
        start_uri: Some(String::new()),
        position_ms: Some(0),
        ..PlayRequest::default()
    }));
    assert_eq!(
        peer.commands(4).await,
        [
            with("set_shuffle", json!({"enabled": false})),
            with("set_repeat_track", json!({"enabled": false})),
            with("set_repeat_context", json!({"enabled": false})),
            with("play", json!({"uri": "spotify:playlist:list"})),
        ]
    );

    // Only a list: the song at the index, held inside the list. A repeat number
    // that names no mode leaves repeat alone.
    let list = Some(vec!["spotify:track:one".to_owned(), "spotify:track:two".to_owned()]);
    assert!(backend.load(&PlayRequest { tracks: list.clone(), start_index: Some(9), repeat_mode: 7, ..PlayRequest::default() }));
    assert!(backend.load(&PlayRequest { tracks: list, start_index: Some(-3), repeat_mode: 7, ..PlayRequest::default() }));
    assert_eq!(
        peer.commands(4).await,
        [
            with("set_shuffle", json!({"enabled": false})),
            with("play", json!({"uri": "spotify:track:two"})),
            with("set_shuffle", json!({"enabled": false})),
            with("play", json!({"uri": "spotify:track:one"})),
        ]
    );

    // Nothing to play sends nothing: the next command to arrive is the one after.
    assert!(!backend.load(&PlayRequest::default()));
    assert!(!backend.load(&PlayRequest { tracks: Some(vec![]), context_uri: Some(String::new()), ..PlayRequest::default() }));
    backend.pause();
    assert_eq!(peer.command().await, command("pause"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn without_a_key_or_a_binary_nothing_is_started() {
    let mut rig = Rig::new("hold={hold}\n").await;
    rig.backend.start(" \n\t", 65535);
    assert_eq!(
        rig.event().await,
        CoreEvent::LoginFailed { message: "Enter your Spotify Soloist API key to connect.".into(), refused: true }
    );
    rig.quiet().await;
    assert_eq!(rig.backend.process_id(), None);

    let mut rig = Rig::with("hold={hold}\n", |config| config.binary = Some(PathBuf::from("no-such-folder").join("soloist"))).await;
    assert_eq!(rig.backend.config().find_binary(), None);
    rig.backend.start(KEY, 65535);
    assert_eq!(
        rig.event().await,
        CoreEvent::LoginFailed {
            message: "Spotify Soloist isn't installed yet. Download it from developer.spotify.com.".into(),
            refused: true
        }
    );
    rig.quiet().await;
    assert!(timeout(QUIET, rig.alive.accept()).await.is_err(), "no process may have been started");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_binary_or_a_folder_that_cant_be_used_is_reported_as_refused() {
    let rig = Rig::new("").await;

    // Neither a Windows program nor a script any interpreter exists for.
    let broken = rig.dir.join(if cfg!(windows) { "broken.exe" } else { "broken" });
    std::fs::write(&broken, "#!/no/such/interpreter\n").unwrap();
    #[cfg(unix)]
    std::fs::set_permissions(&broken, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let (backend, mut events) = SoloistBackend::new(SoloistConfig { binary: Some(broken), ..rig.backend.config().clone() });
    backend.start(KEY, 0);
    assert_eq!(events.recv().await, Some(CoreEvent::Connecting));
    let failed = timeout(PATIENCE, events.recv()).await.unwrap().unwrap();
    assert!(
        matches!(&failed, CoreEvent::LoginFailed { message, refused: true }
            if message.starts_with("Couldn't start Spotify Soloist: ") && !message.contains(KEY)),
        "{failed:?}"
    );
    assert_eq!(backend.process_id(), None);

    // A data folder that can't be made: its parent is a file.
    let blocked = rig.data("stub.plan").join("data");
    let (backend, mut events) = SoloistBackend::new(SoloistConfig { data_dir: Some(blocked), ..rig.backend.config().clone() });
    backend.start(KEY, 0);
    assert_eq!(events.recv().await, Some(CoreEvent::Connecting));
    let failed = timeout(PATIENCE, events.recv()).await.unwrap().unwrap();
    assert!(matches!(&failed, CoreEvent::LoginFailed { refused: true, .. }), "{failed:?}");
    assert_eq!(backend.process_id(), None);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_expired_build_is_its_own_event() {
    let mut rig = Rig::with("exit=10\n", |config| config.discovery_timeout = Duration::from_millis(700)).await;
    rig.backend.start(KEY, 0);
    assert_eq!(rig.event().await, CoreEvent::Connecting);
    assert_eq!(rig.event().await, CoreEvent::SoloistExpired);
    // Not followed, once the wait for the port has run out, by a second failure,
    // as it is on the Mac.
    rig.quiet_for(Duration::from_millis(1100)).await;
    assert_eq!(rig.backend.process_id(), None);
    assert!(!rig.backend.is_ready());
}

async fn start_and_fail(plan: &str) -> CoreEvent {
    let mut rig = Rig::new(plan).await;
    rig.backend.start(KEY, 0);
    assert_eq!(rig.event().await, CoreEvent::Connecting);
    let failed = rig.event().await;
    rig.quiet().await;
    assert_eq!(rig.backend.process_id(), None);
    failed
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn quitting_before_login_reports_soloists_last_words() {
    assert_eq!(
        start_and_fail("stderr=starting up\nstderr=  Error: Invalid API key  \nstderr=\nexit=1\n").await,
        CoreEvent::LoginFailed { message: "Error: Invalid API key".into(), refused: true }
    );
    assert_eq!(
        start_and_fail("stderr=401 Unauthorized\nexit=1\n").await,
        CoreEvent::LoginFailed { message: "401 Unauthorized".into(), refused: true }
    );
    assert_eq!(
        start_and_fail("stderr=no audio output device\nexit=2\n").await,
        CoreEvent::LoginFailed { message: "no audio output device".into(), refused: false },
        "a reason that isn't about the key may pass, so it is worth trying again"
    );
    assert_eq!(
        start_and_fail("exit=3\n").await,
        CoreEvent::LoginFailed { message: "Spotify Soloist exited (code 3). Check your Soloist API key.".into(), refused: true }
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_exit_is_reported_as_one_even_while_its_stderr_stays_open() {
    // Something soloist started holds its stderr open after it, so the end of its
    // last words is waited for in vain, and the wait for its port runs out during
    // that. The exit must still be what is reported, with what it did say.
    async fn exit(plan: &str) -> CoreEvent {
        let mut rig = Rig::with(plan, |config| {
            config.discovery_timeout = Duration::from_millis(700);
            config.stderr_drain = Duration::from_millis(1500);
        })
        .await;
        rig.backend.start(KEY, 0);
        assert_eq!(rig.event().await, CoreEvent::Connecting);
        let reported = rig.event().await;
        rig.quiet().await;
        reported
    }
    let (refused, expired) =
        tokio::join!(exit("stderr=Error: Invalid API key\norphan=3000\nexit=1\n"), exit("orphan=3000\nexit=10\n"));
    assert_eq!(refused, CoreEvent::LoginFailed { message: "Error: Invalid API key".into(), refused: true });
    assert_eq!(expired, CoreEvent::SoloistExpired);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_port_may_take_a_while_to_open() {
    let mut rig = Rig::new("sleep=400\nws={ws}\n").await;
    let _peer = rig.logged_in().await;
    rig.quiet().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_key_is_kept_out_of_what_is_reported() {
    let failed = start_and_fail("echo_key=\nexit=1\n").await;
    assert_eq!(failed, CoreEvent::LoginFailed { message: "error: api key [redacted] was refused".into(), refused: true });
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn quitting_after_login_is_a_disconnect() {
    let mut rig = Rig::new("hold={hold}\nstderr=Invalid API key, said earlier\nws={ws}\n").await;
    let mut peer = rig.logged_in().await;
    let child = rig.child().await;

    std::fs::write(rig.data("stub.exit"), "1").unwrap();
    gone(child).await;
    assert_eq!(rig.event().await, CoreEvent::Disconnected);
    peer.closed().await;
    rig.quiet().await;
    assert_eq!(rig.backend.process_id(), None);
    assert!(!rig.backend.is_ready());
    rig.backend.play();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_soloist_that_opens_no_port_is_reported_and_ended() {
    let adjust = |config: &mut SoloistConfig| config.discovery_timeout = Duration::from_millis(800);

    let mut rig = Rig::with("stderr=waiting for the network\nhold={hold}\n", adjust).await;
    rig.backend.start(KEY, 0);
    assert_eq!(rig.event().await, CoreEvent::Connecting);
    let child = rig.child().await;
    assert_eq!(rig.event().await, CoreEvent::LoginFailed { message: "waiting for the network".into(), refused: false });
    gone(child).await;
    rig.quiet().await;
    assert_eq!(rig.backend.process_id(), None);

    let mut rig = Rig::with("hold={hold}\n", adjust).await;
    rig.backend.start(KEY, 0);
    assert_eq!(rig.event().await, CoreEvent::Connecting);
    let child = rig.child().await;
    assert_eq!(
        rig.event().await,
        CoreEvent::LoginFailed { message: "Spotify Soloist didn't open its local WebSocket server.".into(), refused: false }
    );
    gone(child).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stop_ends_soloist_and_reports_nothing() {
    let mut rig = Rig::new("hold={hold}\nws={ws}\n").await;
    let mut peer = rig.logged_in().await;
    let child = rig.child().await;
    assert!(rig.backend.process_id().is_some());

    rig.backend.stop();
    assert_eq!(rig.backend.process_id(), None);
    assert!(!rig.backend.is_ready());
    gone(child).await;
    peer.closed().await;
    rig.quiet().await;

    // Commands after a stop go nowhere, and say so where they can.
    rig.backend.play();
    assert!(!rig.backend.add_to_queue("spotify:track:abc"));
    assert!(!rig.backend.load(&PlayRequest { start_uri: Some("spotify:track:abc".into()), ..PlayRequest::default() }));
    rig.backend.stop();
    rig.quiet().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_soloist_says_after_a_stop_is_not_reported() {
    let mut rig = Rig::new("ws={ws}\n").await;
    // The stop lands while messages are still coming in, and whether the one
    // being read at that instant gets through is a matter of timing, so it is
    // tried several times over.
    for _ in 0..6 {
        let mut peer = rig.logged_in().await;
        for volume in 0..3000 {
            peer.0.feed(Message::text(format!(r#"{{"type":"volume_changed","volume":{}}}"#, volume % 101))).await.unwrap();
        }
        peer.0.flush().await.unwrap();
        assert!(matches!(rig.event().await, CoreEvent::Volume { .. }));

        // A start without a key stops soloist and reports that there is no key,
        // which marks the place of the stop among the events.
        rig.backend.start("", 0);
        loop {
            match rig.event().await {
                CoreEvent::Volume { .. } => {}
                CoreEvent::LoginFailed { .. } => break,
                other => panic!("{other:?}"),
            }
        }
        rig.quiet_for(Duration::from_millis(150)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dropping_the_handle_ends_soloist() {
    let mut rig = Rig::new("hold={hold}\nws={ws}\n").await;
    let _peer = rig.logged_in().await;
    let child = rig.child().await;
    let (replacement, _events) = SoloistBackend::new(rig.backend.config().clone());
    drop(std::mem::replace(&mut rig.backend, replacement));
    gone(child).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_dropped_socket_is_connected_again_while_soloist_runs() {
    let mut rig = Rig::new("hold={hold}\nws={ws}\n").await;
    let mut peer = rig.logged_in().await;
    let _child = rig.child().await;

    peer.0.close(None).await.unwrap();
    drop(peer);
    let mut peer = rig.peer().await;
    assert_eq!(peer.command().await, command("get_auth_state"));
    peer.say(LOGGED_IN).await;
    assert_eq!(rig.event().await, CoreEvent::Connected { username: "Tint".into() });
    // It never logged out, so the state isn't asked for again: the next command
    // to arrive is the one sent now.
    rig.backend.pause();
    assert_eq!(peer.command().await, command("pause"));
    assert!(rig.backend.is_ready());

    // Dropped without a goodbye this time.
    drop(peer);
    let mut peer = rig.peer().await;
    assert_eq!(peer.command().await, command("get_auth_state"));
    rig.quiet().await;
    assert!(rig.backend.process_id().is_some());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn between_a_drop_and_the_next_connection_nothing_is_taken_for_sent() {
    let mut rig = Rig::with("ws={ws}\n", |config| config.reconnect_delay = Duration::from_millis(1200)).await;
    let peer = rig.logged_in().await;
    assert!(rig.backend.is_ready());
    drop(peer);

    let request = PlayRequest { start_uri: Some("spotify:track:abc".into()), ..PlayRequest::default() };
    for _ in 0..1000 {
        if !rig.backend.is_ready() {
            break;
        }
        sleep(Duration::from_millis(1)).await;
    }
    assert!(!rig.backend.is_ready(), "with no socket there is nothing to be ready on");
    assert!(!rig.backend.load(&request), "a load that can't be sent must say so");
    assert!(!rig.backend.add_to_queue("spotify:track:abc"));

    let mut peer = rig.peer().await;
    assert_eq!(peer.command().await, command("get_auth_state"));
    assert!(rig.backend.load(&request));
    assert_eq!(peer.commands(4).await.last(), Some(&with("play", json!({"uri": "spotify:track:abc"}))));
    rig.quiet().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn starting_again_replaces_the_soloist_and_everything_it_was_saying() {
    let mut rig = Rig::new("hold={hold}\nws={ws}\n").await;
    let mut old_peer = rig.logged_in().await;
    let old_child = rig.child().await;
    let old_pid = rig.backend.process_id();

    rig.backend.start(KEY, 0);
    assert_eq!(rig.event().await, CoreEvent::Connecting);
    assert!(!rig.backend.is_ready(), "the old login is no login for the new soloist");
    gone(old_child).await;
    old_peer.closed().await;

    let _child = rig.child().await;
    let mut peer = rig.peer().await;
    assert_eq!(peer.command().await, command("get_auth_state"));
    peer.say(LOGGED_IN).await;
    assert_eq!(rig.event().await, CoreEvent::Connected { username: "Tint".into() });
    assert_eq!(peer.commands(2).await, [command("get_state"), with("get_queue", json!({"limit": 10}))]);
    rig.quiet().await;
    let pid = rig.backend.process_id();
    assert!(pid.is_some() && pid != old_pid);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn several_starts_in_a_row_leave_one_soloist() {
    let mut rig = Rig::new("hold={hold}\nws={ws}\n").await;
    for _ in 0..4 {
        rig.backend.start(KEY, 0);
    }
    for _ in 0..4 {
        assert_eq!(rig.event().await, CoreEvent::Connecting);
    }
    let mut peer = rig.peer().await;
    assert_eq!(peer.command().await, command("get_auth_state"));
    let child = rig.child().await;
    assert!(timeout(QUIET, rig.alive.accept()).await.is_err(), "the replaced starts must not have launched anything");
    rig.quiet().await;
    rig.backend.stop();
    gone(child).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn logging_out_clears_soloists_data_before_the_next_start() {
    let mut rig = Rig::new("hold={hold}\nws={ws}\n").await;
    let mut peer = rig.logged_in().await;
    let child = rig.child().await;
    std::fs::write(rig.data("session.json"), "{}").unwrap();

    rig.backend.log_out();
    rig.backend.start(KEY, 0);
    assert_eq!(rig.event().await, CoreEvent::LoggedOut);
    assert_eq!(rig.event().await, CoreEvent::Connecting);
    gone(child).await;
    peer.closed().await;

    // The new soloist's files are there, so the folder was cleared before it
    // started and not under it; the plan went with the rest, so it just idles.
    file(&rig.data("stub.pid")).await;
    sleep(QUIET).await;
    assert!(rig.data("stub.pid").exists());
    assert!(!rig.data("session.json").exists(), "the stored session must be gone");
    assert!(!rig.data("stub.plan").exists());

    rig.backend.log_out();
    assert_eq!(rig.event().await, CoreEvent::LoggedOut);
    for _ in 0..1500 {
        if !rig.dir.join("data").exists() {
            return;
        }
        sleep(Duration::from_millis(10)).await;
    }
    panic!("the data folder is still there");
}

/// Windows can't delete what soloist still holds open, so a logout has to wait
/// for it to be gone. Only a soloist slow to leave shows the order, and only Unix
/// has a polite request that can be ignored; on Windows the kill is immediate.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_soloist_that_wont_quit_is_killed_and_its_data_cleared_only_then() {
    let mut rig = Rig::new("deaf=\nhold={hold}\nws={ws}\n").await;
    let _peer = rig.logged_in().await;
    let child = rig.child().await;
    std::fs::write(rig.data("session.json"), "{}").unwrap();

    let asked = std::time::Instant::now();
    rig.backend.log_out();
    assert_eq!(rig.event().await, CoreEvent::LoggedOut);
    sleep(QUIET).await;
    assert!(rig.data("session.json").exists(), "nothing is deleted under a soloist that is still running");

    gone(child).await;
    assert!(asked.elapsed() < Duration::from_secs(5), "two seconds to leave by itself, then it is killed");
    for _ in 0..1500 {
        if !rig.dir.join("data").exists() {
            return;
        }
        sleep(Duration::from_millis(10)).await;
    }
    panic!("the data folder is still there");
}

// MARK: Starting through the Web API

/// What the fake Web API does with a start.
#[derive(Clone, Copy, PartialEq)]
enum Answer {
    Accept,
    Refuse,
}

/// Stands in for the app's `WebStart`. It takes a request that names both a
/// context and a song; the real rule is `tint_player::playback_start`'s,
/// pinned in tint-player's tests/web_start.rs.
struct FakeRemote {
    answer: Answer,
    started: std::sync::Mutex<Vec<(PlayRequest, String)>>,
    /// Told when a start arrives, before it is answered.
    arrived: tokio::sync::mpsc::UnboundedSender<()>,
    /// While set, a start waits for a word on it before answering.
    gate: std::sync::Mutex<Option<std::sync::mpsc::Receiver<()>>>,
    /// Spotify has every start wait, which leaves once it isn't wanted.
    busy: std::sync::atomic::AtomicBool,
}

impl FakeRemote {
    fn new(answer: Answer) -> (std::sync::Arc<FakeRemote>, tokio::sync::mpsc::UnboundedReceiver<()>) {
        let (arrived, arrivals) = tokio::sync::mpsc::unbounded_channel();
        let remote = FakeRemote { answer, started: Default::default(), arrived, gate: Default::default(), busy: Default::default() };
        (std::sync::Arc::new(remote), arrivals)
    }

    /// Holds starts until the sender says go.
    fn hold(&self) -> std::sync::mpsc::Sender<()> {
        let (go, gate) = std::sync::mpsc::channel();
        *self.gate.lock().unwrap() = Some(gate);
        go
    }

    fn started(&self) -> Vec<(PlayRequest, String)> {
        self.started.lock().unwrap().clone()
    }
}

impl tint_soloist::RemoteStart for FakeRemote {
    fn takes(&self, request: &PlayRequest) -> bool {
        request.context_uri.is_some() && request.start_uri.is_some()
    }

    fn start(&self, request: &PlayRequest, device_name: &str, wanted: &dyn Fn() -> bool) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.started.lock().unwrap().push((request.clone(), device_name.to_owned()));
        let _ = self.arrived.send(());
        let began = std::time::Instant::now();
        while wanted() && self.busy.load(Ordering::Relaxed) && began.elapsed() < PATIENCE {
            std::thread::sleep(Duration::from_millis(5));
        }
        if !wanted() {
            return Err("it is no longer wanted".into());
        }
        // Taken out first: a start that hangs would keep the next one at the lock.
        let gate = self.gate.lock().unwrap().take();
        if let Some(gate) = gate {
            gate.recv().unwrap();
        }
        match self.answer {
            Answer::Accept => Ok(()),
            Answer::Refuse => Err("the sign-in doesn't cover playback".into()),
        }
    }
}

async fn arrival(arrivals: &mut tokio::sync::mpsc::UnboundedReceiver<()>) {
    timeout(PATIENCE, arrivals.recv()).await.expect("a start in time").unwrap();
}

/// A playlist at a chosen song, as the playlist page asks for it.
fn song_in_playlist() -> PlayRequest {
    PlayRequest { context_uri: Some("spotify:playlist:made-up-list".into()), start_uri: Some("spotify:track:chosen".into()), ..PlayRequest::default() }
}

/// What every load sends first: shuffle and repeat as the request has them.
fn settings() -> [Value; 3] {
    [with("set_shuffle", json!({"enabled": false})), with("set_repeat_track", json!({"enabled": false})), with("set_repeat_context", json!({"enabled": false}))]
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_song_chosen_in_a_playlist_starts_through_the_web_api_once_tint_is_active() {
    let mut rig = Rig::new("ws={ws}\n").await;
    let mut peer = rig.logged_in().await;
    peer.say(r#"{"type":"device_changed","is_active":false}"#).await;
    assert_eq!(rig.event().await, CoreEvent::DeviceInactive);
    let (remote, mut arrivals) = FakeRemote::new(Answer::Accept);
    rig.backend.set_remote_start(Some(remote.clone()));

    // Another device has the session: Tint takes it over before the start, or
    // the other device's pause would be laid over the song.
    assert!(rig.backend.load(&song_in_playlist()));
    let mut expected = settings().to_vec();
    expected.push(command("activate"));
    assert_eq!(peer.commands(4).await, expected);
    sleep(QUIET).await;
    assert!(remote.started().is_empty(), "nothing is started before Soloist says it is active");
    peer.say(r#"{"type":"device_changed","is_active":true}"#).await;
    arrival(&mut arrivals).await;
    assert_eq!(remote.started(), [(song_in_playlist(), "Tint".to_owned())]);

    // Soloist plays nothing of its own, and holds no pause: the next command
    // to reach it is the one after.
    sleep(QUIET).await;
    rig.backend.next();
    assert_eq!(peer.command().await, command("skip_next"));

    // Already the active device: the start goes out at once.
    assert!(rig.backend.load(&song_in_playlist()));
    assert_eq!(peer.commands(3).await, settings());
    arrival(&mut arrivals).await;
    assert_eq!(remote.started().len(), 2);
    sleep(QUIET).await;
    rig.backend.next();
    assert_eq!(peer.command().await, command("skip_next"), "no activate when Tint already plays");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_lone_context_goes_straight_to_soloist() {
    let mut rig = Rig::new("ws={ws}\n").await;
    let mut peer = rig.logged_in().await;
    let (remote, _arrivals) = FakeRemote::new(Answer::Accept);
    rig.backend.set_remote_start(Some(remote.clone()));

    assert!(rig.backend.load(&PlayRequest { context_uri: Some("spotify:playlist:made-up-list".into()), ..PlayRequest::default() }));
    let mut expected = settings().to_vec();
    expected.push(with("play", json!({"uri": "spotify:playlist:made-up-list"})));
    assert_eq!(peer.commands(4).await, expected);
    assert!(remote.started().is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_refused_start_plays_the_chosen_song_alone() {
    let mut rig = Rig::new("ws={ws}\n").await;
    let mut peer = rig.logged_in().await;
    let (remote, mut arrivals) = FakeRemote::new(Answer::Refuse);
    rig.backend.set_remote_start(Some(remote.clone()));

    assert!(rig.backend.load(&song_in_playlist()));
    assert_eq!(peer.commands(3).await, settings());
    arrival(&mut arrivals).await;
    let mut expected = settings().to_vec();
    expected.push(with("play", json!({"uri": "spotify:track:chosen"})));
    assert_eq!(peer.commands(4).await, expected, "as on the Mac, Soloist then plays the song by itself");
    assert_eq!(rig.event().await, CoreEvent::Alone { uri: "spotify:track:chosen".into() }, "and nobody else knows that the list doesn't");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_pause_while_the_web_api_starts_the_song_keeps_it_paused() {
    let mut rig = Rig::new("ws={ws}\n").await;
    let mut peer = rig.logged_in().await;
    let (remote, mut arrivals) = FakeRemote::new(Answer::Accept);
    rig.backend.set_remote_start(Some(remote.clone()));

    let go = remote.hold();
    assert!(rig.backend.load(&song_in_playlist()));
    assert_eq!(peer.commands(3).await, settings());
    arrival(&mut arrivals).await;
    rig.backend.pause();
    assert_eq!(peer.command().await, command("pause"));
    go.send(()).unwrap();
    // The song Spotify starts after the pause is paused again.
    assert_eq!(peer.command().await, command("pause"));

    // A Play in between lets it play.
    let go = remote.hold();
    assert!(rig.backend.load(&song_in_playlist()));
    assert_eq!(peer.commands(3).await, settings());
    arrival(&mut arrivals).await;
    rig.backend.pause();
    rig.backend.play();
    assert_eq!(peer.commands(2).await, [command("pause"), command("play")]);
    go.send(()).unwrap();
    sleep(QUIET).await;
    rig.backend.next();
    assert_eq!(peer.command().await, command("skip_next"));

    // Refused while paused: the song alone, paused.
    let (remote, mut arrivals) = FakeRemote::new(Answer::Refuse);
    rig.backend.set_remote_start(Some(remote.clone()));
    let go = remote.hold();
    assert!(rig.backend.load(&song_in_playlist()));
    assert_eq!(peer.commands(3).await, settings());
    arrival(&mut arrivals).await;
    rig.backend.pause();
    assert_eq!(peer.command().await, command("pause"));
    go.send(()).unwrap();
    let mut expected = settings().to_vec();
    expected.extend([with("play", json!({"uri": "spotify:track:chosen"})), command("pause")]);
    assert_eq!(peer.commands(5).await, expected);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_newer_load_drops_the_start_still_waiting_for_tint_to_be_active() {
    let mut rig = Rig::new("ws={ws}\n").await;
    let mut peer = rig.logged_in().await;
    peer.say(r#"{"type":"device_changed","is_active":false}"#).await;
    assert_eq!(rig.event().await, CoreEvent::DeviceInactive);
    let (remote, _arrivals) = FakeRemote::new(Answer::Accept);
    rig.backend.set_remote_start(Some(remote.clone()));

    assert!(rig.backend.load(&song_in_playlist()));
    assert_eq!(peer.commands(4).await.last(), Some(&command("activate")));
    assert!(rig.backend.load(&PlayRequest { context_uri: Some("spotify:album:made-up-album".into()), ..PlayRequest::default() }));
    assert_eq!(peer.commands(4).await.last(), Some(&with("play", json!({"uri": "spotify:album:made-up-album"}))));
    peer.say(r#"{"type":"device_changed","is_active":true}"#).await;
    sleep(QUIET).await;
    assert!(remote.started().is_empty(), "the playlist was replaced before it could start");
}

/// What Spotify has been asked to start can't be called back. It came after what was picked next, and played over it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_is_picked_while_a_start_is_on_its_way_comes_after_it() {
    let mut rig = Rig::new("ws={ws}\n").await;
    let mut peer = rig.logged_in().await;
    let (remote, mut arrivals) = FakeRemote::new(Answer::Accept);
    rig.backend.set_remote_start(Some(remote.clone()));
    let another = PlayRequest { start_uri: Some("spotify:track:another".into()), ..song_in_playlist() };
    let album = PlayRequest { context_uri: Some("spotify:album:made-up-album".into()), ..PlayRequest::default() };

    // One that is asked of Spotify too.
    let go = remote.hold();
    assert!(rig.backend.load(&song_in_playlist()));
    arrival(&mut arrivals).await;
    assert!(rig.backend.load(&another));
    assert_eq!(peer.commands(6).await, [settings(), settings()].concat());
    sleep(QUIET).await;
    assert_eq!(remote.started().len(), 1, "both are on their way, and nobody knows which is heard last");
    go.send(()).unwrap();
    arrival(&mut arrivals).await;
    assert_eq!(remote.started()[1].0, another);

    // One that Soloist starts by itself.
    let go = remote.hold();
    assert!(rig.backend.load(&song_in_playlist()));
    assert_eq!(peer.commands(3).await, settings());
    arrival(&mut arrivals).await;
    assert!(rig.backend.load(&album));
    assert!(timeout(QUIET, peer.command()).await.is_err(), "it is told before the older start is over");
    go.send(()).unwrap();
    assert_eq!(peer.commands(4).await.last(), Some(&with("play", json!({"uri": "spotify:album:made-up-album"}))));

    // Paused before it is its turn.
    let go = remote.hold();
    assert!(rig.backend.load(&song_in_playlist()));
    assert_eq!(peer.commands(3).await, settings());
    arrival(&mut arrivals).await;
    assert!(rig.backend.load(&album));
    rig.backend.pause();
    assert_eq!(peer.command().await, command("pause"));
    go.send(()).unwrap();
    assert_eq!(peer.commands(5).await.last(), Some(&command("pause")));
}

/// Spotify can have a start wait for up to 15 s before it is asked again. What was picked next was silent for five of
/// them, and then the older one came after all and played over it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_start_that_spotify_has_wait_makes_way_for_the_next() {
    let mut rig = Rig::new("ws={ws}\n").await;
    let _peer = rig.logged_in().await;
    let (remote, mut arrivals) = FakeRemote::new(Answer::Accept);
    rig.backend.set_remote_start(Some(remote.clone()));
    remote.busy.store(true, Ordering::Relaxed);
    assert!(rig.backend.load(&song_in_playlist()));
    arrival(&mut arrivals).await;
    let another = PlayRequest { start_uri: Some("spotify:track:another".into()), ..song_in_playlist() };
    assert!(rig.backend.load(&another));
    timeout(Duration::from_secs(3), arrivals.recv()).await.expect("the next one's turn").unwrap();
    assert_eq!(remote.started()[1].0, another);
}

/// How long an older start is waited for goes by when Spotify was asked last. Counted from the press, one that Spotify
/// had wait longer than that was still on its way when the next went out beside it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_start_that_goes_out_after_a_long_wait_is_waited_for_too() {
    let mut rig = Rig::with("ws={ws}\n", |config| config.older_start_timeout = Duration::from_secs(1)).await;
    let _peer = rig.logged_in().await;
    let (remote, mut arrivals) = FakeRemote::new(Answer::Accept);
    rig.backend.set_remote_start(Some(remote.clone()));
    remote.busy.store(true, Ordering::Relaxed);
    assert!(rig.backend.load(&song_in_playlist()));
    arrival(&mut arrivals).await;
    sleep(Duration::from_millis(1200)).await;
    let go = remote.hold();
    remote.busy.store(false, Ordering::Relaxed);
    sleep(Duration::from_millis(50)).await;
    assert!(rig.backend.load(&song_in_playlist()));
    sleep(QUIET).await;
    assert_eq!(remote.started().len(), 1, "both are on their way, and nobody knows which is heard last");
    go.send(()).unwrap();
    arrival(&mut arrivals).await;
}

/// A request that hangs is left behind after a while. That was counted from the last press: each one more made the
/// silence longer.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_start_that_hangs_is_waited_for_once_however_often_something_is_picked() {
    let mut rig = Rig::with("ws={ws}\n", |config| config.older_start_timeout = Duration::from_secs(2)).await;
    let _peer = rig.logged_in().await;
    let (remote, mut arrivals) = FakeRemote::new(Answer::Accept);
    rig.backend.set_remote_start(Some(remote.clone()));
    let _go = remote.hold();
    assert!(rig.backend.load(&song_in_playlist()));
    arrival(&mut arrivals).await;
    let began = std::time::Instant::now();
    assert!(rig.backend.load(&song_in_playlist()));
    sleep(Duration::from_millis(1600)).await;
    assert!(rig.backend.load(&song_in_playlist()));
    arrival(&mut arrivals).await;
    let waited = began.elapsed();
    assert!((Duration::from_millis(1700)..Duration::from_millis(3000)).contains(&waited), "after {waited:?}");
    // What was asked for past it is over, and what hangs has had its time.
    sleep(Duration::from_millis(50)).await;
    assert!(rig.backend.load(&song_in_playlist()));
    timeout(Duration::from_millis(500), arrivals.recv()).await.expect("no second wait for it").unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn becoming_active_waits_for_soloist_to_say_so() {
    let mut rig = Rig::new("ws={ws}\n").await;
    assert!(!rig.backend.become_active(PATIENCE).await, "no session, nothing to become");
    let mut peer = rig.logged_in().await;
    assert!(rig.backend.become_active(PATIENCE).await, "logged in as the active device");

    peer.say(r#"{"type":"device_changed","is_active":false}"#).await;
    assert_eq!(rig.event().await, CoreEvent::DeviceInactive);
    let (active, ()) = tokio::join!(rig.backend.become_active(PATIENCE), async {
        assert_eq!(peer.command().await, command("activate"));
        peer.say(r#"{"type":"device_changed","is_active":true}"#).await;
    });
    assert!(active);
    assert_eq!(rig.event().await, CoreEvent::DeviceActive);

    peer.say(r#"{"type":"device_changed","is_active":false}"#).await;
    assert_eq!(rig.event().await, CoreEvent::DeviceInactive);
    assert!(!rig.backend.become_active(Duration::from_millis(200)).await, "Soloist never said so");
    assert_eq!(peer.command().await, command("activate"));

    // A stop answers whoever waits.
    let (active, ()) = tokio::join!(rig.backend.become_active(PATIENCE), async {
        assert_eq!(peer.command().await, command("activate"));
        rig.backend.stop();
    });
    assert!(!active);
}
