//! The host against a stand-in for Spotify on 127.0.0.1: what it asks for, what
//! it shows of the answers, and what it sends when something is pressed. Only
//! the server is made up. `Tokens`, `Client`, the session and the interface's
//! state are the ones the app runs, and nothing leaves this machine.
//!
//! Every name, ID and token here is invented. No test signs in to Spotify, opens
//! a browser, plays sound or reads anybody's library.

use crate::artwork::Covers;
use crate::catalog;
use crate::engine::{Finder, Missing};
use crate::history::Keeper;
use crate::lyrics::Source;
use crate::remote::Remote;
use crate::session::{Session, Setup};
use crate::vault::Vault;
use rune::Waker;
use serde_json::Value;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use tint_artwork::{DiskCache, Fetch, FetchError};
use tint_ui::app::{Intent, State};
use tint_ui::library::Action;
use tint_ui::model::{Account, ArtId, ArtistRef, Card, Collection, CollectionKind, ConnectSection, Kept, Library, Loadable, Lyrics, Play};
use tint_ui::navigation::{Route, Service, Surface};
use tint_ui::player::Notice;
use tint_ui::transport::{Command, Playback};
use tint_web::{Client, Endpoints, Grant, MemoryGrantStore, Tokens};

mod ahead;
mod alike;
mod asleep;
mod astray;
mod covers;
mod editing;
mod following;
mod here;
mod hostile;
mod kept;
mod looks;
mod media;
mod packed;
mod pages;
mod releases;
mod search;
mod shuffle;
mod sound;
mod stats;
pub(crate) mod supply;
mod updates;
mod welcome;
mod words;

thread_local! {
    /// When the app clock of this test's window began, where it is to go faster than the real one.
    static BEGAN: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
}

/// The moment the engine is told of at `app` on the app clock.
pub(crate) fn clock(app: f64) -> Instant {
    BEGAN.get().map_or_else(Instant::now, |began| began + Duration::from_secs_f64(app))
}

// MARK: The stand-in

#[derive(Clone, Debug)]
struct Request {
    method: String,
    path: String,
    query: Vec<(String, String)>,
    /// How the answer may come packed, where the request says.
    packing: Option<String>,
    body: Vec<u8>,
}

impl Request {
    fn is(&self, method: &str, path: &str) -> bool {
        self.method == method && self.path == path
    }

    fn param(&self, name: &str) -> Option<&str> {
        self.query.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str())
    }

    fn offset(&self) -> usize {
        self.param("offset").and_then(|offset| offset.parse().ok()).unwrap_or(0)
    }

    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).expect("a JSON body")
    }

    /// `PUT /v1/me/player/pause?device_id=desk`.
    fn line(&self) -> String {
        let query: Vec<String> = self.query.iter().map(|(key, value)| format!("{key}={value}")).collect();
        if query.is_empty() { format!("{} {}", self.method, self.path) } else { format!("{} {}?{}", self.method, self.path, query.join("&")) }
    }
}

struct Reply {
    status: u16,
    body: String,
    /// The seconds it asks to be left alone for, or 0 where it names none.
    wait: u32,
}

impl Reply {
    fn json(body: impl Into<String>) -> Option<Reply> {
        Some(Reply { status: 200, body: body.into(), wait: 0 })
    }

    fn status(status: u16) -> Option<Reply> {
        Some(Reply { status, body: format!(r#"{{"error":{{"status":{status},"message":"made up"}}}}"#), wait: 0 })
    }

    /// Too many of these today.
    fn in_hours(hours: u32) -> Option<Reply> {
        Reply::status(429).map(|reply| Reply { wait: hours * 3600, ..reply })
    }

    /// Whatever became of the request, its answer never comes.
    fn lost() -> Option<Reply> {
        Some(Reply { status: 0, body: String::new(), wait: 0 })
    }

    fn empty() -> Option<Reply> {
        Some(Reply { status: 204, body: String::new(), wait: 0 })
    }
}

type Handler = dyn Fn(&Request) -> Option<Reply> + Send + Sync;

/// An HTTP server on a port of the system's choosing: one request a connection,
/// each on its own thread, so an answer held back doesn't hold the others. It
/// packs an answer for whoever says they can unpack it, as servers do.
struct Spotify {
    port: u16,
    requests: Arc<Mutex<Vec<Request>>>,
    stop: Arc<AtomicBool>,
}

impl Spotify {
    fn start(handler: Arc<Handler>) -> Spotify {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a free loopback port");
        let port = listener.local_addr().unwrap().port();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let (log, stopped) = (requests.clone(), stop.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                if stopped.load(Ordering::Acquire) {
                    break;
                }
                let Ok(stream) = stream else { continue };
                let (handler, log) = (handler.clone(), log.clone());
                std::thread::spawn(move || serve(stream, &*handler, &log));
            }
        });
        Spotify { port, requests, stop }
    }
}

impl Drop for Spotify {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        // Wakes the accept so the thread sees the flag.
        let _ = TcpStream::connect(("127.0.0.1", self.port));
    }
}

fn serve(stream: TcpStream, handler: &Handler, log: &Mutex<Vec<Request>>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut reader = BufReader::new(&stream);
    let mut line = String::new();
    if reader.read_line(&mut line).unwrap_or(0) == 0 {
        return;
    }
    let mut words = line.split_whitespace();
    let (Some(method), Some(target)) = (words.next(), words.next()) else { return };
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let (mut length, mut packing) = (0, None);
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header).unwrap_or(0) == 0 || header == "\r\n" {
            break;
        }
        let Some((name, value)) = header.split_once(':') else { continue };
        match name.trim().to_ascii_lowercase().as_str() {
            "content-length" => length = value.trim().parse().unwrap_or(0),
            "accept-encoding" => packing = Some(value.trim().to_owned()),
            _ => {}
        }
    }
    let mut body = vec![0; length];
    if reader.read_exact(&mut body).is_err() {
        return;
    }
    let query = url::form_urlencoded::parse(query.as_bytes()).into_owned().collect();
    let request = Request { method: method.to_owned(), path: path.to_owned(), query, packing, body };
    log.lock().unwrap().push(request.clone());
    let reply = handler(&request).or_else(|| anything(&request)).expect("an answer for every request");
    if reply.status == 0 {
        return;
    }
    let wait = if reply.wait > 0 { format!("Retry-After: {}\r\n", reply.wait) } else { String::new() };
    let packs = request.packing.as_deref() == Some("gzip") && !reply.body.is_empty();
    let body = if packs { gzip(reply.body.as_bytes()) } else { reply.body.into_bytes() };
    let packed = if packs { "Content-Encoding: gzip\r\n" } else { "" };
    let head = format!(
        "HTTP/1.1 {} Test\r\nContent-Length: {}\r\n{packed}{wait}Content-Type: application/json\r\nConnection: close\r\n\r\n",
        reply.status,
        body.len()
    );
    let mut stream = &stream;
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(&body);
}

/// `bytes` as a gzip file: a bare header, the packed bytes, then their sum and their length.
fn gzip(bytes: &[u8]) -> Vec<u8> {
    let header = [0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 255];
    let end = [rune_deflate::crc32(bytes).to_le_bytes(), (bytes.len() as u32).to_le_bytes()].concat();
    [&header[..], &rune_deflate::compress_raw(bytes, 6), &end].concat()
}

/// How `ask` lets the server at the address it is given pack its answer: None for not at all.
pub(crate) fn packing_of(ask: impl FnOnce(&str)) -> Option<String> {
    let server = Spotify::start(Arc::new(|_| Reply::json("{}")));
    ask(&format!("http://127.0.0.1:{}/", server.port));
    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    requests[0].packing.clone()
}

/// An answer held back until the test lets it go, to put a reply behind
/// something that happened after it was asked for.
#[derive(Clone, Default)]
struct Gate(Arc<(Mutex<bool>, Condvar)>);

impl Gate {
    fn wait(&self) {
        let (open, opened) = &*self.0;
        let guard = open.lock().unwrap();
        let _ = opened.wait_timeout_while(guard, Duration::from_secs(10), |open| !*open).unwrap();
    }

    fn open(&self) {
        *self.0.0.lock().unwrap() = true;
        self.0.1.notify_all();
    }
}

// MARK: Canned JSON, in Spotify's documented shapes

/// A 22-character ID from a short name, so the fixtures read easily.
fn id(name: &str) -> String {
    format!("{name:0>22}")
}

const IMAGES: &str = r#"[{"url":"https://covers.test/640","height":640,"width":640},{"url":"https://covers.test/300","height":300,"width":300},{"url":"https://covers.test/64","height":64,"width":64}]"#;

fn artist_ref(name: &str) -> String {
    format!(r#"{{"id":"{0}","name":"{name}","type":"artist","uri":"spotify:artist:{0}"}}"#, id(name))
}

fn album_ref(name: &str, artist: &str) -> String {
    let artist = artist_ref(artist);
    format!(r#"{{"album_type":"album","id":"{0}","images":{IMAGES},"name":"{name}","type":"album","uri":"spotify:album:{0}","artists":[{artist}]}}"#, id(name))
}

fn track(name: &str, artist: &str, album: &str) -> String {
    let (album, artist) = (album_ref(album, artist), artist_ref(artist));
    format!(
        r#"{{"album":{album},"artists":[{artist}],"duration_ms":215000,"explicit":false,"id":"{0}","is_local":false,"name":"{name}","type":"track","uri":"spotify:track:{0}"}}"#,
        id(name)
    )
}

/// Any song at all, at this address.
pub(crate) fn tune(uri: &str) -> tint_ui::model::Track {
    tint_ui::model::Track {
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

fn song_uri(name: &str) -> String {
    format!("spotify:track:{}", id(name))
}

/// A song as an album's own list carries it: without the album.
fn album_track(name: &str, artist: &str) -> String {
    let artist = artist_ref(artist);
    format!(r#"{{"artists":[{artist}],"duration_ms":180000,"explicit":true,"id":"{0}","is_local":false,"name":"{name}","type":"track","uri":"spotify:track:{0}"}}"#, id(name))
}

fn artist(name: &str) -> String {
    format!(r#"{{"genres":[],"id":"{0}","images":{IMAGES},"name":"{name}","type":"artist","uri":"spotify:artist:{0}"}}"#, id(name))
}

fn playlist(name: &str, owner: &str) -> String {
    format!(
        r#"{{"collaborative":false,"id":"{0}","images":{IMAGES},"name":"{name}","owner":{{"display_name":"{owner}","id":"{owner}"}},"snapshot_id":"s","items":{{"total":3}},"type":"playlist","uri":"spotify:playlist:{0}"}}"#,
        id(name)
    )
}

fn played(song: &str, context: Option<(&str, String)>) -> String {
    let context = match context {
        Some((kind, uri)) => format!(r#"{{"type":"{kind}","uri":"{uri}"}}"#),
        None => "null".into(),
    };
    format!(r#"{{"track":{song},"played_at":"2026-11-30T20:15:00.000Z","context":{context}}}"#)
}

fn page(items: &[String], total: usize, offset: usize, next: bool) -> String {
    let next = if next { format!(r#""https://api.spotify.com/v1/next?offset={}""#, offset + items.len()) } else { "null".into() };
    format!(r#"{{"items":[{}],"limit":50,"next":{next},"offset":{offset},"total":{total}}}"#, items.join(","))
}

/// `limit` items of a list of `total` from the request's offset, as a paged endpoint answers.
fn slice(request: &Request, total: usize, limit: usize, item: impl Fn(usize) -> String) -> Option<Reply> {
    let from = request.offset();
    let items: Vec<String> = (from..total.min(from + limit)).map(item).collect();
    Reply::json(page(&items, total, from, from + limit < total))
}

fn device(name: &str, active: bool, restricted: bool) -> String {
    format!(r#"{{"id":"{name}","name":"{name}","type":"Computer","is_active":{active},"is_restricted":{restricted},"volume_percent":40,"supports_volume":true}}"#)
}

fn devices(listed: &[String]) -> Option<Reply> {
    Reply::json(format!(r#"{{"devices":[{}]}}"#, listed.join(",")))
}

/// What `GET me/player` answers while `song` is on the device called desk.
fn playing(song: &str, is_playing: bool, progress_ms: u32) -> Option<Reply> {
    let device = device("desk", true, false);
    Reply::json(format!(r#"{{"device":{device},"is_playing":{is_playing},"shuffle_state":false,"repeat_state":"off","progress_ms":{progress_ms},"item":{song}}}"#))
}

/// The same device, which shuffles as it is told to (`on`).
fn shuffling(on: Arc<AtomicBool>) -> impl Fn(&Request) -> Option<Reply> + Send + Sync + 'static {
    move |request| {
        if request.is("PUT", "/v1/me/player/shuffle") {
            on.store(request.param("state") == Some("true"), Ordering::SeqCst);
        }
        let reply = playing(&track("Voyager", "DaftPunk", "Discovery"), true, 12_000).filter(|_| request.is("GET", "/v1/me/player"))?;
        let state = format!(r#""shuffle_state":{}"#, on.load(Ordering::SeqCst));
        Some(Reply { body: reply.body.replace(r#""shuffle_state":false"#, &state), ..reply })
    }
}

/// What `GET me/player/queue` answers while the song called `on` plays, by Daft Punk like the rest.
fn queue(on: &str, next: &[&str]) -> Option<Reply> {
    let song = |name: &str| track(name, "DaftPunk", "Discovery");
    let next: Vec<String> = next.iter().map(|name| song(name)).collect();
    Reply::json(format!(r#"{{"currently_playing":{},"queue":[{}]}}"#, song(on), next.join(",")))
}

/// A small account, for whatever a test doesn't answer itself: two playlists
/// (one the account's own, one Spotify's), two saved albums, a little history,
/// two top artists, and nothing playing anywhere.
fn anything(request: &Request) -> Option<Reply> {
    if matches!(request.path.as_str(), "/api/get" | "/api/search") {
        return Reply::status(404);
    }
    if [alike::WIKIDATA, alike::MUSICBRAINZ].contains(&request.path.as_str()) {
        return Reply::status(404);
    }
    if request.path == "/api/token" {
        return Reply::json(r#"{"access_token":"access-1","token_type":"Bearer","expires_in":3600}"#);
    }
    if request.method != "GET" {
        return Reply::empty();
    }
    let path = request.path.strip_prefix("/v1/").expect("every call is under /v1/");
    let parts: Vec<&str> = path.split('/').collect();
    match parts.as_slice() {
        ["me"] => Reply::json(format!(r#"{{"display_name":"Fake Listener","id":"me","images":{IMAGES},"type":"user","uri":"spotify:user:me"}}"#)),
        ["me", "playlists"] => Reply::json(page(&[playlist("Mine", "me"), playlist("Radar", "spotify")], 2, 0, false)),
        ["me", "albums"] => {
            let saved = |name: &str| format!(r#"{{"added_at":"2026-11-01T10:00:00Z","album":{}}}"#, album_ref(name, "DaftPunk"));
            Reply::json(page(&[saved("Discovery"), saved("Homework")], 2, 0, false))
        }
        ["me", "player", "recently-played"] => Reply::json(page(
            &[
                played(&track("Aerodynamic", "DaftPunk", "Discovery"), Some(("playlist", format!("spotify:playlist:{}", id("Mine"))))),
                played(&track("Voyager", "DaftPunk", "Discovery"), Some(("album", format!("spotify:album:{}", id("Discovery"))))),
                played(&track("Teardrop", "MassiveAttack", "Mezzanine"), None),
                played(&track("Windowlicker", "AphexTwin", "WindowlickerEP"), Some(("artist", format!("spotify:artist:{}", id("AphexTwin"))))),
            ],
            4,
            0,
            false,
        )),
        ["me", "top", "artists"] => Reply::json(page(&[artist("DaftPunk"), artist("MassiveAttack")], 2, 0, false)),
        ["me", "player"] => Reply::empty(),
        ["me", "player", "devices"] => devices(&[]),
        ["me", "player", "queue"] => Reply::json(r#"{"currently_playing":null,"queue":[]}"#),
        ["me", "following"] => Reply::json(r#"{"artists":{"items":[],"next":null,"cursors":{"after":null},"total":0,"limit":50}}"#),
        ["me", "library", "contains"] => Reply::json("[false]"),
        _ => Reply::json(page(&[], 0, 0, false)),
    }
}

// MARK: The host under test

fn waker() -> (Waker, Receiver<()>) {
    let (wakes, woken) = mpsc::channel();
    let wake: Waker = Arc::new(move || {
        let _ = wakes.send(());
    });
    (wake, woken)
}

/// An eight-pixel PNG, half red and half blue.
pub(crate) const PICTURE: [u8; 79] = [
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 8, 0, 0, 0, 8, 8, 2, 0, 0, 0, 75, 109, 41, 220, 0, 0, 0, 22, 73, 68, 65, 84, 120, 218, 99,
    120, 102, 163, 1, 71, 114, 1, 119, 224, 136, 97, 104, 73, 0, 0, 60, 168, 82, 129, 182, 187, 242, 194, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

/// Where covers come from in a test: the same picture for every address,
/// nothing for one with "broken" in it, and one with "slow" in it only once
/// `hold` is opened. It writes down what it was asked for.
#[derive(Clone, Default)]
struct Pictures {
    asked: Arc<Mutex<Vec<String>>>,
    hold: Gate,
}

impl Pictures {
    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }
}

impl Fetch for Pictures {
    fn fetch(&self, url: &str) -> Result<Vec<u8>, FetchError> {
        self.asked.lock().unwrap().push(url.to_owned());
        if url.contains("slow") {
            self.hold.wait();
        }
        if url.contains("broken") { Err(FetchError::Status(404)) } else { Ok(PICTURE.to_vec()) }
    }
}

/// What a sign-in asked for before artists could be followed.
const SCOPE: &str = "user-library-read user-library-modify user-read-playback-state user-read-currently-playing user-modify-playback-state \
    playlist-read-private playlist-modify-private playlist-modify-public";

/// Somebody who is signed in at `spotify` already, with a sign-in that covers `scope`.
fn client(spotify: &Spotify, scope: &str) -> Client {
    let grant = Grant { client_id: "0123456789abcdef0123456789abcdef".into(), refresh_token: "made-up-refresh-token".into(), scope: Some(scope.into()) };
    Client::new(&Tokens::new(Endpoints::local(spotify.port), MemoryGrantStore::holding(grant)))
}

struct Host {
    spotify: Spotify,
    session: Session,
    state: State,
    woken: Receiver<()>,
}

impl Host {
    /// A session for a sign-in that already holds its grant, as after the browser
    /// came back, on a computer without Soloist.
    fn start(api: impl Fn(&Request) -> Option<Reply> + Send + Sync + 'static) -> Host {
        Host::open(api, State::default(), Arc::new(|_, _, _| Err(Missing::Key)), Vault::default())
    }

    fn open(api: impl Fn(&Request) -> Option<Reply> + Send + Sync + 'static, state: State, finder: Finder, vault: Vault) -> Host {
        Host::allowed(SCOPE, api, state, finder, vault)
    }

    /// The same for a sign-in that covers `scope`.
    fn allowed(
        scope: &str,
        api: impl Fn(&Request) -> Option<Reply> + Send + Sync + 'static,
        state: State,
        finder: Finder,
        vault: Vault,
    ) -> Host {
        Host::at(Spotify::start(Arc::new(api)), scope, state, finder, vault)
    }

    /// The same at a Spotify that is there already.
    fn at(spotify: Spotify, scope: &str, state: State, finder: Finder, vault: Vault) -> Host {
        Host::covered(Pictures::default(), spotify, scope, state, finder, vault)
    }

    /// The same with its covers from `source`.
    fn covered(source: impl Fetch, spotify: Spotify, scope: &str, mut state: State, finder: Finder, vault: Vault) -> Host {
        let (wake, woken) = waker();
        let history = Keeper::new(vault.clone());
        let setup = Setup::among(client(&spotify, scope), Remote::local(spotify.port), Source::local(spotify.port), crate::alike::Source::local(spotify.port), finder, vault, history);
        let covers = Covers::new(|| source, wake.clone());
        let session = Session::open(setup, covers, &mut state, wake);
        Host { spotify, session, state, woken }
    }

    fn send(&mut self, intent: Intent) {
        if self.state.steered(&intent) {
            self.session.send(&mut self.state, intent);
        }
    }

    fn show(&mut self, route: Route) {
        self.send(Intent::Show { service: Service::Spotify, route });
    }

    fn act(&mut self, action: Action) {
        self.send(Intent::Library(action));
    }

    /// Waits until every page and every change that was asked for is answered.
    fn rest(&mut self) {
        self.until("everything is answered", |host| host.session.rests());
    }

    /// Polls as the window does at each frame until `done`, waiting for the
    /// other threads in between. What decides is the condition, never a sleep.
    fn until(&mut self, what: &str, done: impl Fn(&Host) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            self.session.poll(&mut self.state);
            if done(self) {
                return;
            }
            let left = deadline.checked_duration_since(Instant::now()).unwrap_or_else(|| panic!("never happened: {what}\nasked: {:#?}", self.lines()));
            let _ = self.woken.recv_timeout(left.min(Duration::from_millis(20)));
        }
    }

    /// The first look at the player has been answered and nothing is on its way.
    fn settled(&self) -> bool {
        // What comes next may be asked for later than now while a look is still on its way.
        !self.session.is_reading() && self.session.wake_at().is_some_and(|due| due > self.state.now)
    }

    fn to(&self, method: &str, path: &str) -> Vec<Request> {
        self.spotify.requests.lock().unwrap().iter().filter(|request| request.is(method, path)).cloned().collect()
    }

    /// The API requests so far, as lines, in the order they arrived. Who is like an artist isn't asked of Spotify.
    fn lines(&self) -> Vec<String> {
        let apart = ["/api/token", alike::WIKIDATA, alike::MUSICBRAINZ, alike::LISTENBRAINZ];
        self.spotify.requests.lock().unwrap().iter().filter(|request| !apart.contains(&request.path.as_str())).map(Request::line).collect()
    }

    fn collection(&self, uri: &str) -> Option<&Collection> {
        self.state.library.collection(uri).ready()
    }

    fn message(&self) -> Option<&str> {
        match &self.state.player.notice {
            Some(Notice::Message(words)) => Some(words),
            _ => None,
        }
    }
}

fn titles(cards: &[Card]) -> Vec<&str> {
    cards.iter().map(|card| card.title.as_str()).collect()
}

const DESK: &str = "device_id=desk";

// MARK: The library

#[test]
fn the_library_fills_home_the_sidebar_and_the_albums() {
    let mut host = Host::start(|_| None);
    assert_eq!(host.state.library.home, Loadable::Loading);
    host.until("Home is whole", |host| host.state.library.home.ready().is_some());

    let library = &host.state.library;
    assert_eq!(library.account, Some(Account::Connected));
    assert_eq!(library.profile.as_ref().map(|profile| profile.name.as_str()), Some("Fake Listener"));
    // The playlist the history was played from comes first, as on the Mac.
    assert_eq!(titles(library.playlists.ready().unwrap()), ["Mine", "Radar"]);
    assert_eq!(titles(library.albums.ready().unwrap()), ["Discovery", "Homework"]);

    let home = library.home.ready().unwrap();
    // Played from most recently, then the playlists that are left.
    assert_eq!(titles(&home.shortcuts), ["Mine", "Discovery", "Mezzanine", "Radar"]);
    // A song whose album is a tile already would only repeat its cover.
    assert_eq!(home.recent.len(), 1);
    assert_eq!(home.recent[0].track.name, "Windowlicker");
    assert_eq!(home.recent[0].context, Some(format!("spotify:artist:{}", id("AphexTwin"))));
    assert_eq!(home.shelves.len(), 2);
    assert_eq!((home.shelves[0].title.as_str(), titles(&home.shelves[0].cards)), ("Your top artists", vec!["DaftPunk", "MassiveAttack"]));
    assert_eq!((home.shelves[1].title.as_str(), titles(&home.shelves[1].cards)), ("Saved albums", vec!["Homework"]));
    assert_eq!(home.shelves[1].more, Some(Route::Albums));

    // A card's picture is every size Spotify offers; the place it is drawn in picks one.
    let cover = home.shelves[1].cards[0].art.as_ref().unwrap();
    assert_eq!(catalog::source(cover, 312), Some("https://covers.test/640"));
    assert_eq!(catalog::source(cover, 80), Some("https://covers.test/300"));

    assert!(host.state.connect.available && host.state.connect.remote);
    assert!(!host.session.expired());
}

#[test]
fn an_artist_hidden_from_home_stays_hidden_until_they_are_taken_back() {
    let folder = std::env::temp_dir().join(format!("tint-rune-hidden-{}", std::process::id()));
    let vault = Vault::at(folder.clone());
    let nobody = || -> Finder { Arc::new(|_, _, _| Err(Missing::Key)) };
    let ranked = |host: &Host| -> Vec<String> {
        let home = host.state.library.home.ready().expect("Home");
        let shelf = home.shelves.iter().find(|shelf| shelf.title == "Your top artists");
        shelf.map_or(Vec::new(), |shelf| shelf.cards.iter().map(|card| card.title.clone()).collect())
    };
    let uri = format!("spotify:artist:{}", id("DaftPunk"));
    let mut host = Host::open(|_| None, State::default(), nobody(), vault.clone());
    host.until("Home is whole", |host| host.state.library.home.ready().is_some());
    host.send(Intent::HideArtist { uri: uri.clone(), hidden: true });
    assert_eq!(ranked(&host), ["MassiveAttack"]);
    assert_eq!(host.state.library.hidden.iter().map(|artist| artist.name.as_str()).collect::<Vec<_>>(), ["DaftPunk"]);
    // An artist nobody ranked can't be hidden, having no name to show in Settings.
    host.send(Intent::HideArtist { uri: "spotify:artist:nobody".into(), hidden: true });
    assert_eq!(host.state.library.hidden.len(), 1);
    // Told nothing of it, Spotify still ranks them; the next run remembers all the same.
    assert_eq!(host.to("PUT", "/v1/me/library").len(), 0);
    drop(host);
    vault.flush();
    let mut host = Host::open(|_| None, State::default(), nobody(), vault.clone());
    host.until("Home is whole", |host| host.state.library.home.ready().is_some());
    assert_eq!((ranked(&host), host.state.library.hidden.len()), (vec!["MassiveAttack".into()], 1));
    host.send(Intent::HideArtist { uri, hidden: false });
    assert_eq!((ranked(&host).len(), host.state.library.hidden.len()), (2, 0));
    // A save still on its way would make the folder again after it is gone.
    vault.flush();
    drop(host);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_library_spotify_refuses_says_so_on_home() {
    let mut host = Host::start(|request| if request.path == "/v1/me" { Reply::status(500) } else { None });
    host.until("Home has given up", |host| matches!(host.state.library.home, Loadable::Failed(_)));
    assert_eq!(host.state.library.home, Loadable::Failed("Spotify returned HTTP 500. Try again.".into()));
    assert!(matches!(host.state.library.playlists, Loadable::Failed(_)));
    // The albums answered and are shown all the same.
    assert_eq!(titles(host.state.library.albums.ready().unwrap()), ["Discovery", "Homework"]);
}

/// A folder of this computer's own with four plays of three songs in it.
fn remembering(name: &str) -> (std::path::PathBuf, Vault) {
    let folder = std::env::temp_dir().join(format!("tint-rune-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let vault = Vault::at(folder.clone());
    let history = Keeper::new(vault.clone());
    let play = |uri: String, ago: f64| tint_history::Play {
        uri,
        name: format!("Played {ago} seconds ago"),
        artists: vec!["DaftPunk".into(), "Somebody".into()],
        artist_uris: vec![format!("spotify:artist:{}", id("DaftPunk"))],
        album: Some("Discovery".into()),
        cover: Some("https://covers.test/640".into()),
        duration_ms: 200_000,
        played_at: tint_history::now() - ago,
        listened_seconds: 100,
    };
    history.keep(play(song_uri("Aerodynamic"), 900.0));
    history.keep(play(song_uri("Voyager"), 600.0));
    // Only the page of YouTube Music can play this one.
    history.keep(play("youtube:made-up".into(), 300.0));
    history.keep(play(song_uri("Aerodynamic"), 60.0));
    history.flush();
    (folder, vault)
}

/// The songs Home has under "Recently played", by the names their IDs were made of.
fn lately(host: &Host) -> Vec<&'static str> {
    let named = |uri: &str| ["Aerodynamic", "Voyager", "Windowlicker"].into_iter().find(|name| uri.ends_with(&id(name))).unwrap_or("?");
    host.state.library.home.ready().map_or(Vec::new(), |home| home.recent.iter().map(|recent| named(&recent.track.uri)).collect())
}

/// An account that has asked too much is refused for hours. What was played on this
/// computer needs no asking: Home shows that, with the reason, and Spotify's own once it answers.
#[test]
fn a_home_spotify_refuses_has_the_songs_this_computer_played() {
    let (folder, vault) = remembering("refused");
    let up = Arc::new(AtomicBool::new(false));
    let serves = up.clone();
    let api = move |_: &Request| if serves.load(Ordering::SeqCst) { None } else { Reply::status(500) };
    let mut host = Host::open(api, State::default(), Arc::new(|_, _, _| Err(Missing::Key)), vault);
    let refused = Some("Spotify returned HTTP 500. Try again.");
    host.until("the songs played here", |host| host.state.library.home.ready().is_some());
    let home = host.state.library.home.ready().unwrap();
    assert_eq!((home.note.as_deref(), lately(&host)), (refused, vec!["Aerodynamic", "Voyager"]));
    let last = &home.recent[0];
    assert_eq!((last.track.name.as_str(), last.track.duration_ms, &last.context), ("Played 60 seconds ago", 200_000.0, &None));
    let artist = |name: &str, uri: Option<String>| ArtistRef { name: name.into(), uri };
    assert_eq!(last.track.artists, [artist("DaftPunk", Some(format!("spotify:artist:{}", id("DaftPunk")))), artist("Somebody", None)]);
    assert_eq!(catalog::source(last.track.art.as_ref().unwrap(), 80), Some("https://covers.test/640"));
    assert_eq!((home.shortcuts.len(), home.shelves.len()), (0, 0));
    assert!(matches!(host.state.library.playlists, Loadable::Failed(_)));

    // Asked once more, they stay up through the answer.
    host.send(Intent::LoadLibrary);
    assert_eq!(lately(&host).len(), 2);
    assert!(matches!(host.state.library.playlists, Loadable::Loading));
    host.until("the second refusal", |host| matches!(host.state.library.playlists, Loadable::Failed(_)));
    assert_eq!((lately(&host).len(), host.state.library.home.ready().unwrap().note.as_deref()), (2, refused));

    // Opened again it is asked for again, and this time Spotify answers.
    up.store(true, Ordering::SeqCst);
    host.show(Route::Home);
    host.until("Home as Spotify has it", |host| host.state.library.home.ready().is_some_and(|home| home.note.is_none()));
    assert_eq!((lately(&host), host.state.library.home.ready().unwrap().shelves.len()), (vec!["Windowlicker"], 2));
    drop(host);
    let _ = std::fs::remove_dir_all(&folder);
}

/// The songs played last can be refused by themselves. The library doesn't say so: it has none.
#[test]
fn songs_spotify_wont_name_are_the_ones_this_computer_played_or_those_that_were_up() {
    let (folder, vault) = remembering("unnamed");
    let up = Arc::new(AtomicBool::new(false));
    let serves = up.clone();
    let api = move |request: &Request| if request.path == "/v1/me/player/recently-played" && !serves.load(Ordering::SeqCst) { Reply::status(500) } else { None };
    let mut host = Host::open(api, State::default(), Arc::new(|_, _, _| Err(Missing::Key)), vault);
    let whole = |host: &Host| host.state.library.home.ready().is_some_and(|home| home.note.is_none() && home.shelves.len() == 2);
    host.until("Home is whole", whole);
    assert_eq!(lately(&host), ["Aerodynamic", "Voyager"]);
    up.store(true, Ordering::SeqCst);
    host.send(Intent::LoadLibrary);
    host.until("the songs Spotify names", |host| lately(host) == ["Windowlicker"]);
    up.store(false, Ordering::SeqCst);
    host.send(Intent::LoadLibrary);
    host.rest();
    assert_eq!((lately(&host), whole(&host)), (vec!["Windowlicker"], true));
    drop(host);
    let _ = std::fs::remove_dir_all(&folder);
}

/// Whoever signs in again because of this has done it for nothing.
#[test]
fn a_sign_in_service_that_is_down_is_not_a_sign_in_that_expired() {
    let mut host = Host::start(|request| if request.path == "/api/token" { Reply::status(503) } else { None });
    host.until("the refusal", |host| matches!(host.state.library.home, Loadable::Failed(_)));
    assert_eq!(host.state.library.home, Loadable::Failed("Spotify returned HTTP 503. Try again.".into()));
    assert!(!host.session.expired());
}

#[test]
fn a_library_that_failed_is_asked_for_again_and_says_so_while_it_loads() {
    let (up, asked) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicUsize::new(0)));
    let (serves, count) = (up.clone(), asked.clone());
    let mut host = Host::start(move |request| {
        if request.path == "/v1/me" {
            count.fetch_add(1, Ordering::SeqCst);
        }
        let fails = matches!(request.path.as_str(), "/v1/me" | "/v1/me/albums") && !serves.load(Ordering::SeqCst);
        if fails { Reply::status(500) } else { None }
    });
    let gave_up = |host: &Host| {
        let library = &host.state.library;
        matches!((&library.home, &library.playlists, &library.albums), (Loadable::Failed(_), Loadable::Failed(_), Loadable::Failed(_)))
    };
    host.until("the library has given up", gave_up);
    host.send(Intent::LoadLibrary);
    let library = &host.state.library;
    assert!(matches!((&library.home, &library.playlists, &library.albums), (Loadable::Loading, Loadable::Loading, Loadable::Loading)));
    // Pressed again while it loads, it isn't asked for twice.
    host.send(Intent::LoadLibrary);
    // Failing once more, albums included, it says so instead of loading for good.
    host.until("it has given up again", gave_up);
    assert_eq!(asked.load(Ordering::SeqCst), 2);
    // Opening Home again is asking again.
    up.store(true, Ordering::SeqCst);
    host.show(Route::Home);
    assert!(matches!(host.state.library.home, Loadable::Loading));
    host.until("the library", |host| host.state.library.home.ready().is_some());
    let library = &host.state.library;
    assert_eq!(titles(library.playlists.ready().unwrap()), ["Mine", "Radar"]);
    assert_eq!(titles(library.albums.ready().unwrap()), ["Discovery", "Homework"]);
}

/// Each visit to Home sent the three parts that Spotify does answer once more, and it counts them.
#[test]
fn an_account_refused_for_hours_doesnt_make_every_visit_to_home_ask_for_the_rest() {
    let mut host = Host::start(|request| if request.path == "/v1/me" { Reply::in_hours(10) } else { None });
    host.rest();
    let asked = |host: &Host| host.to("GET", "/v1/me/top/artists").len();
    for _ in 0..3 {
        host.show(Route::Home);
        host.rest();
    }
    let visited = asked(&host);
    // What did answer grows old all the same.
    host.state.now += 601.0;
    host.show(Route::Home);
    host.rest();
    assert_eq!((visited, asked(&host)), (1, 2));
}

#[test]
fn home_asks_for_a_refused_account_again_once_the_wait_is_over() {
    let in_a_minute = || Reply::status(429).map(|reply| Reply { wait: 60, ..reply });
    let mut host = Host::start(move |request| if request.path == "/v1/me" { in_a_minute() } else { None });
    host.rest();
    let asked = |host: &Host| host.to("GET", "/v1/me/top/artists").len();
    host.state.now += 50.0;
    host.show(Route::Home);
    host.rest();
    let early = asked(&host);
    host.state.now += 11.0;
    host.show(Route::Home);
    host.rest();
    assert_eq!((early, asked(&host)), (1, 2));
}

/// The library notes both in one place, and Home is no older for a like that failed.
#[test]
fn a_like_spotify_refuses_doesnt_make_home_ask_for_the_library_again() {
    let mut host = Host::start(|request| if request.method == "PUT" { Reply::status(500) } else { None });
    host.rest();
    host.send(Intent::SetLiked { uri: song_uri("One"), liked: true });
    host.rest();
    assert_eq!(host.to("PUT", "/v1/me/library").len(), 1);
    host.show(Route::Home);
    host.rest();
    assert_eq!(host.to("GET", "/v1/me/top/artists").len(), 1);
}

#[test]
fn playlists_that_fail_alone_are_not_waited_for_and_home_is_still_built() {
    let up = Arc::new(AtomicBool::new(false));
    let serves = up.clone();
    let mut host = Host::start(move |request| if request.path == "/v1/me/playlists" && !serves.load(Ordering::SeqCst) { Reply::status(500) } else { None });
    host.until("Home is whole", |host| host.state.library.home.ready().is_some());
    assert!(matches!(host.state.library.playlists, Loadable::Failed(_)));
    up.store(true, Ordering::SeqCst);
    host.send(Intent::LoadLibrary);
    // What is there stays up while the rest is asked for again.
    assert!(host.state.library.home.ready().is_some());
    assert!(matches!(host.state.library.playlists, Loadable::Loading));
    host.until("the playlists", |host| host.state.library.playlists.ready().is_some());
    assert_eq!(titles(host.state.library.playlists.ready().unwrap()), ["Mine", "Radar"]);
}

#[test]
fn a_sign_in_spotify_no_longer_honours_is_reported() {
    let mut host = Host::start(|request| if request.path == "/api/token" { Some(Reply { status: 400, body: r#"{"error":"invalid_grant"}"#.into(), wait: 0 }) } else { None });
    host.until("the session knows", |host| host.session.expired());
    // Nothing was asked of the API without a token.
    assert_eq!(host.lines(), Vec::<String>::new());
}

// MARK: Pages

fn mine() -> (String, String) {
    (format!("/v1/playlists/{}/items", id("Mine")), format!("spotify:playlist:{}", id("Mine")))
}

/// 150 entries: the one at 3 was removed by Spotify, and the one at 120 is the first song again.
fn long_playlist(request: &Request) -> Option<Reply> {
    slice(request, 150, 100, |place| match place {
        3 => r#"{"added_at":null,"item":null}"#.into(),
        120 => format!(r#"{{"added_at":"2026-01-01T00:00:00Z","item":{}}}"#, track("Song0", "DaftPunk", "Discovery")),
        _ => format!(r#"{{"added_at":"2026-01-01T00:00:00Z","item":{}}}"#, track(&format!("Song{place}"), "DaftPunk", "Discovery")),
    })
}

#[test]
fn a_playlist_loads_page_after_page_and_its_second_copy_of_a_song_starts_where_it_stands() {
    let (items, uri) = mine();
    let path = items.clone();
    let mut host = Host::start(move |request| match request.path.as_str() {
        "/v1/me/player/devices" => devices(&[device("desk", true, false)]),
        asked if asked == path => long_playlist(request),
        _ => None,
    });
    host.until("the library", |host| host.state.library.home.ready().is_some());
    host.show(Route::Playlist(id("Mine")));
    assert_eq!(host.state.library.collection(&uri), &Loadable::Loading);
    host.until("the first page", |host| host.collection(&uri).is_some());
    let asked = |host: &Host| host.to("GET", &items).iter().map(Request::offset).collect::<Vec<_>>();
    // No more than that until the listener comes near its end.
    let page = host.collection(&uri).unwrap();
    assert_eq!((page.entries.len(), page.more, page.loading), (99, true, false));
    assert_eq!(asked(&host), [0]);
    host.send(Intent::Library(Action::More { list: uri.clone(), all: false }));
    assert!(host.collection(&uri).unwrap().loading);
    host.until("the second page", |host| host.collection(&uri).is_some_and(|page| page.entries.len() == 149));
    assert_eq!(asked(&host), [0, 100]);
    let page = host.collection(&uri).unwrap();
    assert_eq!((page.more, page.loading), (false, false));
    assert_eq!((page.kind, page.title.as_str(), page.byline.as_str(), &page.note), (CollectionKind::Playlist, "Mine", "me", &None));
    // Two rows of one song are two rows.
    let ids: std::collections::HashSet<u64> = page.entries.iter().map(|entry| entry.id).collect();
    assert_eq!(ids.len(), 149);
    assert_eq!(page.entries[119].track.uri, page.entries[0].track.uri);

    // The second copy is row 119 of the page and entry 120 of Spotify's list.
    let copy = page.entries[119].track.clone();
    host.send(Intent::Play(Play::InContext { context: uri.clone(), track: copy.clone(), index: Some(119) }));
    // The pick shows at once, loading, as a new song.
    assert_eq!(host.state.player.track.as_ref().map(|track| &track.uri), Some(&copy.uri));
    assert_eq!(host.state.player.transport.playback, Playback::Loading);
    host.until("the start is sent", |host| host.to("PUT", "/v1/me/player/play").len() == 1);
    let start = &host.to("PUT", "/v1/me/player/play")[0];
    assert_eq!(start.line(), format!("PUT /v1/me/player/play?{DESK}"));
    assert_eq!(start.json(), serde_json::json!({ "context_uri": uri, "offset": { "position": 120 } }));
}

#[test]
fn a_playlist_spotify_wont_list_says_so_and_still_plays() {
    let mut host = Host::start(|request| match request.path.as_str() {
        "/v1/me/player/devices" => devices(&[device("desk", true, false)]),
        path if path == format!("/v1/playlists/{}/items", id("Radar")) => Reply::status(404),
        _ => None,
    });
    host.until("the library", |host| host.state.library.home.ready().is_some());
    let uri = format!("spotify:playlist:{}", id("Radar"));
    host.show(Route::Playlist(id("Radar")));

    host.rest();
    let page = host.collection(&uri).expect("a page after Spotify refuses the tracks");
    assert!(page.entries.is_empty());
    assert_eq!(page.note.as_deref(), Some(catalog::UNLISTED));
    assert_eq!(page.byline, "spotify");

    host.send(Intent::Play(Play::Context { uri: uri.clone(), shuffled: true }));
    host.until("the start is sent", |host| host.to("PUT", "/v1/me/player/play").len() == 1);
    let lines = host.lines();
    assert_eq!(host.to("GET", &format!("/v1/playlists/{}/items", id("Radar"))).len(), 1);
    // Shuffle is set on the device before the list starts.
    let shuffle = lines.iter().position(|line| line == &format!("PUT /v1/me/player/shuffle?{DESK}&state=true")).expect("shuffle");
    let play = lines.iter().position(|line| line == &format!("PUT /v1/me/player/play?{DESK}")).expect("play");
    assert!(shuffle < play);
    assert_eq!(host.to("PUT", "/v1/me/player/play")[0].json(), serde_json::json!({ "context_uri": uri }));
}

fn liked(request: &Request) -> Option<Reply> {
    slice(request, 120, 50, |place| format!(r#"{{"added_at":"2026-01-01T00:00:00Z","track":{}}}"#, track(&format!("Liked{place}"), "DaftPunk", "Discovery")))
}

#[test]
fn liked_songs_start_as_the_rows_around_the_song_and_as_a_list_when_the_collection_is_refused() {
    let mut host = Host::start(|request| match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/v1/me/player/devices") => devices(&[device("desk", true, false)]),
        ("GET", "/v1/me/tracks") => liked(request),
        // This stand-in takes no collection as a context.
        ("PUT", "/v1/me/player/play") if request.json().get("context_uri").is_some() => Reply::status(400),
        _ => None,
    });
    host.until("the library", |host| host.state.library.home.ready().is_some());
    host.show(Route::Songs);
    // Looking for a song in it needs all of it.
    host.send(Intent::Library(Action::More { list: Library::SONGS.into(), all: true }));
    host.until("three pages", |host| host.collection(Library::SONGS).is_some_and(|page| page.entries.len() == 120));
    assert_eq!(host.to("GET", "/v1/me/tracks").iter().map(Request::offset).collect::<Vec<_>>(), [0, 50, 100]);
    let page = host.collection(Library::SONGS).unwrap();
    assert_eq!((page.kind, page.title.as_str(), page.byline.as_str()), (CollectionKind::Songs, "Liked Songs", "Fake Listener"));

    let song = page.entries[60].track.clone();
    host.send(Intent::Play(Play::InContext { context: Library::SONGS.into(), track: song, index: Some(60) }));
    host.until("the rows are sent", |host| host.to("PUT", "/v1/me/player/play").len() == 1);
    let body = host.to("PUT", "/v1/me/player/play")[0].json();
    assert_eq!(body["uris"].as_array().map(Vec::len), Some(120));
    assert_eq!(body["uris"][60], song_uri("Liked60"));
    assert_eq!(body["offset"], serde_json::json!({ "position": 60 }));
    assert!(body.get("context_uri").is_none());

    // Play on the page: the account's collection, and when that is refused the songs loaded.
    host.send(Intent::Play(Play::Context { uri: Library::SONGS.into(), shuffled: false }));
    host.until("both starts are sent", |host| host.to("PUT", "/v1/me/player/play").len() == 3);
    let starts = host.to("PUT", "/v1/me/player/play");
    assert_eq!(starts[1].json(), serde_json::json!({ "context_uri": "spotify:user:me:collection" }));
    assert_eq!(starts[2].json()["uris"].as_array().map(Vec::len), Some(120));
    assert_eq!(starts[2].json()["offset"], serde_json::json!({ "position": 0 }));
    host.until("the command is answered", Host::settled);
    assert_eq!(host.message(), None);
}

/// Its button started the list from the top while a song of it played, instead of pausing it.
#[test]
fn liked_songs_know_that_it_is_they_that_play() {
    let on = Arc::new(Mutex::new(("Liked3", serde_json::json!({ "type": "collection", "uri": "spotify:user:me:collection" }))));
    let now = on.clone();
    let mut host = Host::start(move |request| match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/v1/me/player") => {
            let (song, context) = now.lock().unwrap().clone();
            let mut body: Value = serde_json::from_str(&playing(&track(song, "DaftPunk", "Discovery"), true, 1_000).unwrap().body).unwrap();
            body["context"] = context;
            Reply::json(body.to_string())
        }
        ("GET", "/v1/me/tracks") => liked(request),
        _ => None,
    });
    // Started somewhere else.
    host.until("the song", |host| host.state.player.track.is_some() && host.settled());
    assert_eq!(host.state.player.plays_from(Library::SONGS), Some(true));

    // Started here at one of its rows, which go as a list. Spotify says nothing of where that is from.
    *on.lock().unwrap() = ("Liked5", Value::Null);
    host.show(Route::Songs);
    host.until("the rows", |host| host.collection(Library::SONGS).is_some());
    let row = host.collection(Library::SONGS).unwrap().entries[5].track.clone();
    host.send(Intent::Play(Play::InContext { context: Library::SONGS.into(), track: row, index: Some(5) }));
    host.until("the start is answered", |host| host.to("PUT", "/v1/me/player/play").len() == 1 && host.settled());
    host.state.now += 1.0;
    host.until("it plays", |host| host.state.player.transport.playback == Playback::Playing && host.settled());
    assert_eq!(host.state.player.plays_from(Library::SONGS), Some(true));
    // The next of them is one as well, and another song isn't.
    for (song, expected) in [("Liked6", Some(true)), ("Voyager", None)] {
        *on.lock().unwrap() = (song, Value::Null);
        host.state.now += 30.0;
        host.until("the next look", |host| host.state.player.track.as_ref().is_some_and(|track| track.name == song));
        assert_eq!(host.state.player.plays_from(Library::SONGS), expected, "{song}");
    }
}

#[test]
fn an_album_starts_at_the_pressed_track_and_an_artists_songs_go_as_a_list() {
    let mut host = Host::start(|request| {
        let songs = ["One", "Two", "Three"];
        match request.path.strip_prefix("/v1/")?.split('/').collect::<Vec<_>>().as_slice() {
            ["me", "player", "devices"] => devices(&[device("desk", true, false)]),
            ["albums", _] => {
                let tracks: Vec<String> = songs.iter().map(|name| album_track(name, "DaftPunk")).collect();
                let about = album_ref("Discovery", "DaftPunk");
                Reply::json(format!(r#"{{{},"tracks":{}}}"#, &about[1..about.len() - 1], page(&tracks, 3, 0, false)))
            }
            ["artists", _] => Reply::json(artist("DaftPunk")),
            ["search"] if request.offset() == 0 => {
                let found: Vec<String> = songs.iter().map(|name| track(name, "DaftPunk", "Discovery")).collect();
                Reply::json(format!(r#"{{"tracks":{}}}"#, page(&found, 3, 0, false)))
            }
            ["search"] => Reply::json(format!(r#"{{"tracks":{}}}"#, page(&[], 3, 10, false))),
            _ => None,
        }
    });
    let album = format!("spotify:album:{}", id("Discovery"));
    host.show(Route::Album(id("Discovery")));
    host.until("the album", |host| host.collection(&album).is_some());
    let page = host.collection(&album).unwrap();
    assert_eq!((page.kind, page.title.as_str(), page.entries.len()), (CollectionKind::Album, "Discovery", 3));
    // Who made it is a page to open, and not just a line of words.
    assert_eq!(page.artists, [ArtistRef { name: "DaftPunk".into(), uri: Some(format!("spotify:artist:{}", id("DaftPunk"))) }]);
    // An album's own list comes without the album; the rows carry it for the bar and the menus.
    assert_eq!(page.entries[1].track.album.as_ref().map(|album| album.name.as_str()), Some("Discovery"));
    host.send(Intent::Play(Play::InContext { context: album.clone(), track: page.entries[1].track.clone(), index: Some(1) }));
    host.until("the album start", |host| host.to("PUT", "/v1/me/player/play").len() == 1);
    assert_eq!(host.to("PUT", "/v1/me/player/play")[0].json(), serde_json::json!({ "context_uri": album, "offset": { "uri": song_uri("Two") } }));

    let artist = format!("spotify:artist:{}", id("DaftPunk"));
    host.show(Route::Artist(id("DaftPunk")));
    host.until("the artist", |host| host.collection(&artist).is_some());
    let page = host.collection(&artist).unwrap();
    assert_eq!((page.kind, page.title.as_str(), page.entries.len()), (CollectionKind::Artist, "DaftPunk", 3));
    host.send(Intent::Play(Play::InContext { context: artist, track: page.entries[2].track.clone(), index: Some(2) }));
    host.until("the artist start", |host| host.to("PUT", "/v1/me/player/play").len() == 2);
    // Spotify takes no place to start at in an artist: the page's songs go instead.
    let uris: Vec<String> = songs_of(&["One", "Two", "Three"]);
    assert_eq!(host.to("PUT", "/v1/me/player/play")[1].json(), serde_json::json!({ "uris": uris, "offset": { "position": 2 } }));
}

fn songs_of(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| song_uri(name)).collect()
}

#[test]
fn the_thirteenth_page_lets_the_first_go() {
    let gate = Gate::default();
    let held = gate.clone();
    let mut host = Host::start(move |request| {
        let name = request.path.strip_prefix("/v1/albums/")?.trim_start_matches('0').to_owned();
        // The first album answers late, after it has been let go.
        if name == "Album0" {
            held.wait();
        }
        let about = album_ref(&name, "DaftPunk");
        Reply::json(format!(r#"{{{},"tracks":{}}}"#, &about[1..about.len() - 1], page(&[album_track("Only", "DaftPunk")], 1, 0, false)))
    });
    let uri = |number: usize| format!("spotify:album:{}", id(&format!("Album{number}")));
    for number in 0..13 {
        host.show(Route::Album(id(&format!("Album{number}"))));
    }
    // The library is waited for as well, so the held answer is the only one still to come.
    host.until("the twelve kept", |host| host.state.library.home.ready().is_some() && (1..13).all(|number| host.collection(&uri(number)).is_some()));
    assert_eq!(host.state.library.collection(&uri(0)), &Loadable::Idle);

    // Its answer comes for a page that isn't kept any more, and isn't brought back.
    let taken = host.session.taken();
    gate.open();
    host.until("the late answer", |host| host.session.taken() > taken);
    assert_eq!(host.state.library.collection(&uri(0)), &Loadable::Idle);
    assert_eq!(host.state.library.collections.len(), 12);

    // Opened again it is asked for again, and the page shown longest ago goes.
    host.show(Route::Album(id("Album0")));
    let first = format!("/v1/albums/{}", id("Album0"));
    host.until("the first again", |host| host.collection(&uri(0)).is_some());
    assert_eq!(host.to("GET", &first).len(), 2);
    assert_eq!(host.state.library.collection(&uri(1)), &Loadable::Idle);
}

// MARK: Playback on the listener's device

#[test]
fn the_bar_follows_the_active_device_and_pause_goes_to_it() {
    let paused = Arc::new(AtomicBool::new(false));
    let flag = paused.clone();
    let mut host = Host::start(move |request| match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/v1/me/player") => playing(&track("Voyager", "DaftPunk", "Discovery"), !flag.load(Ordering::SeqCst), 30_000),
        ("GET", "/v1/me/player/queue") => queue("Voyager", &[]),
        ("GET", "/v1/me/library/contains") => Reply::json("[true]"),
        ("PUT", "/v1/me/player/pause") => {
            flag.store(true, Ordering::SeqCst);
            None
        }
        _ => None,
    });
    let kept = |host: &Host| host.state.saved.get(&song_uri("Voyager"));
    host.until("the song, its liked state and lyrics", |host| kept(host).is_some() && host.state.player.lyrics == Lyrics::Missing);

    let player = &host.state.player;
    let song = player.track.as_ref().unwrap();
    assert_eq!((song.name.as_str(), song.artist_line().as_str(), song.duration_ms), ("Voyager", "DaftPunk", 215_000.0));
    assert_eq!(player.generation, 1);
    assert_eq!(player.transport.playback, Playback::Playing);
    assert!(player.clock.running);
    assert_eq!(player.position_ms(host.state.now + 2.0), 32_000.0);
    assert_eq!((player.volume, player.volume_available), (0.4, true));
    assert_eq!(kept(&host), Some(Kept::Liked));
    assert_eq!(host.to("GET", "/v1/me/library/contains")[0].param("uris"), Some(song_uri("Voyager").as_str()));
    assert_eq!(host.to("GET", "/api/get").len(), 1);
    assert_eq!(host.to("GET", "/api/search").len(), 1);
    // What comes after it is asked for a moment into the song. The next look is five seconds on,
    // on the app clock, and only then.
    assert_eq!(host.session.wake_at(), Some(1.5));
    host.state.now = 1.5;
    host.until("what comes next", |host| host.to("GET", "/v1/me/player/queue").len() == 1 && host.session.wake_at() == Some(5.0));

    host.send(Intent::Transport(Command::TogglePlayPause));
    // Shown at once; nothing is looked at while the command is out.
    assert_eq!(host.state.player.transport.playback, Playback::Paused);
    assert!(!host.state.player.clock.running);
    assert_eq!(host.session.wake_at(), None);
    host.until("the pause is answered", Host::settled);
    assert_eq!(host.to("PUT", "/v1/me/player/pause")[0].line(), format!("PUT /v1/me/player/pause?{DESK}"));
    assert_eq!(host.to("GET", "/v1/me/player").len(), 1);

    // A moment later Spotify is looked at again, and agrees.
    host.state.now = 2.5;
    host.until("the second look", |host| host.to("GET", "/v1/me/player").len() == 2 && host.settled());
    assert_eq!(host.state.player.transport.playback, Playback::Paused);
    assert_eq!(host.state.player.generation, 1);
    // Once more soon after, for a device slower than the first look.
    assert_eq!(host.session.wake_at(), Some(5.0));
}

#[test]
fn lyrics_search_can_upgrade_plain_words_and_the_clock_already_knows_the_line() {
    let mut host = Host::start(|request| match request.path.as_str() {
        "/v1/me/player" => playing(&track("Orbit", "River", "Night"), true, 30_000),
        "/api/get" => Reply::json(r#"{"duration":215,"plainLyrics":"Untimed"}"#),
        "/api/search" => Reply::json(r#"[{"trackName":"Orbit","artistName":"River","duration":216,"syncedLyrics":"[00:02]Start\n[00:29]Here"}]"#),
        _ => None,
    });
    host.until("synced lyrics", |host| matches!(host.state.player.lyrics, Lyrics::Synced(_)));
    assert_eq!(host.to("GET", "/api/get")[0].line(), "GET /api/get?track_name=Orbit&artist_name=River&album_name=Night&duration=215");
    assert_eq!(host.to("GET", "/api/search")[0].line(), "GET /api/search?track_name=Orbit&artist_name=River");
    let player = &host.state.player;
    assert_eq!(player.lyrics.active(player.position_ms(host.state.now)), Some(1));
    host.state.now = 5.0;
    host.until("same song again", |host| host.to("GET", "/v1/me/player").len() == 2 && host.settled());
    assert_eq!(host.to("GET", "/api/get").len(), 1);
}

#[test]
fn lyrics_follow_late_album_metadata_and_keep_plain_words_when_search_fails() {
    let full = Arc::new(AtomicBool::new(false));
    let changed = full.clone();
    let mut host = Host::start(move |request| match request.path.as_str() {
        "/v1/me/player" if changed.load(Ordering::Acquire) => playing(&track("Orbit", "River", "Night"), true, 30_000),
        "/v1/me/player" => playing(&album_track("Orbit", "River"), true, 30_000),
        "/api/get" if request.param("album_name").is_some() => Reply::json(r#"{"syncedLyrics":"[00:02]","plainLyrics":" First\r\n\r\nLast "}"#),
        "/api/get" => Reply::json(r#"{"instrumental":true}"#),
        "/api/search" => Reply::status(500),
        _ => None,
    });
    host.until("the first recording", |host| host.state.player.lyrics == Lyrics::Instrumental);
    assert!(host.to("GET", "/api/search").is_empty());
    full.store(true, Ordering::Release);
    host.state.now = 5.0;
    host.until("the full metadata", |host| matches!(host.state.player.lyrics, Lyrics::Plain(_)));
    assert_eq!(host.state.player.generation, 1);
    assert_eq!(host.to("GET", "/api/get").len(), 2);
    assert_eq!(host.state.player.lyrics, Lyrics::Plain(vec!["First".into(), "".into(), "Last".into()]));
}

#[test]
fn lyrics_for_a_skipped_song_do_not_win_when_it_comes_back() {
    let gate = Gate::default();
    let hold = gate.clone();
    let first = AtomicBool::new(true);
    let on = Arc::new(Mutex::new("Orbit"));
    let playing_now = on.clone();
    let mut host = Host::start(move |request| match request.path.as_str() {
        "/v1/me/player" => playing(&track(*playing_now.lock().unwrap(), "River", "Night"), true, 30_000),
        "/api/get" if first.swap(false, Ordering::SeqCst) => {
            hold.wait();
            Reply::json(r#"{"syncedLyrics":"[00:02]Stale"}"#)
        }
        "/api/get" => Reply::json(r#"{"syncedLyrics":"[00:02]New"}"#),
        _ => None,
    });
    host.until("the first lyrics request", |host| !host.to("GET", "/api/get").is_empty());
    for (generation, song) in [(2, "Comet"), (3, "Orbit")] {
        *on.lock().unwrap() = song;
        host.state.now += 5.0;
        host.until("the next song", |host| host.state.player.generation == generation);
        assert_eq!(host.state.player.lyrics, Lyrics::Loading);
    }
    gate.open();
    host.until("the latest lyrics", |host| matches!(host.state.player.lyrics, Lyrics::Synced(_)));
    assert!(matches!(&host.state.player.lyrics, Lyrics::Synced(lines) if lines[0].text == "New"));
    let requests = host.to("GET", "/api/get");
    assert_eq!(requests.len(), 2);
    assert!(requests.iter().all(|request| request.param("track_name") == Some("Orbit")));
}

#[test]
fn lyrics_service_errors_are_not_misses_and_backoff_allows_cache_hits() {
    let on = Arc::new(Mutex::new("Orbit"));
    let playing_now = on.clone();
    let mut host = Host::start(move |request| match request.path.as_str() {
        "/v1/me/player" => playing(&track(*playing_now.lock().unwrap(), "River", "Night"), true, 30_000),
        "/api/get" => match request.param("track_name") {
            Some("Orbit") => Reply::json(r#"{"instrumental":true}"#),
            Some("Broken") => Reply::json("malformed"),
            _ => Reply::status(429),
        },
        _ => None,
    });
    host.until("a cacheable answer", |host| host.state.player.lyrics == Lyrics::Instrumental);
    for (generation, song) in [(2, "Broken"), (3, "Comet"), (4, "Dust"), (5, "Orbit")] {
        *on.lock().unwrap() = song;
        host.state.now += 5.0;
        host.until("the next answer", |host| host.state.player.generation == generation && host.state.player.lyrics != Lyrics::Loading);
        match song {
            "Orbit" => assert_eq!(host.state.player.lyrics, Lyrics::Instrumental),
            "Broken" => assert!(matches!(&host.state.player.lyrics, Lyrics::Failed(words) if words.contains("Couldn't"))),
            _ => assert!(matches!(&host.state.player.lyrics, Lyrics::Failed(words) if words.contains("busy"))),
        }
    }
    assert_eq!(host.to("GET", "/api/get").len(), 3);
    assert!(host.to("GET", "/api/search").is_empty());
    assert!(!host.session.expired());
}

#[test]
fn lyrics_that_failed_are_looked_for_again_when_asked_and_no_others_are() {
    let broken = Arc::new(AtomicBool::new(true));
    let trouble = broken.clone();
    let mut host = Host::start(move |request| match request.path.as_str() {
        "/v1/me/player" => playing(&track("Orbit", "River", "Night"), true, 30_000),
        "/api/get" if trouble.load(Ordering::SeqCst) => Reply::json("malformed"),
        "/api/get" => Reply::json(r#"{"syncedLyrics":"[00:02]Found"}"#),
        _ => None,
    });
    host.until("the first answer", |host| matches!(host.state.player.lyrics, Lyrics::Failed(_)));
    broken.store(false, Ordering::SeqCst);
    host.send(Intent::FindLyrics);
    assert_eq!(host.state.player.lyrics, Lyrics::Loading, "the page says at once that it is looking");
    // Pressed twice, it is one question.
    host.send(Intent::FindLyrics);
    host.until("the words", |host| matches!(host.state.player.lyrics, Lyrics::Synced(_)));
    host.send(Intent::FindLyrics);
    assert!(matches!(host.state.player.lyrics, Lyrics::Synced(_)));
    assert_eq!(host.to("GET", "/api/get").len(), 2);
}

#[test]
fn a_window_out_of_view_asks_spotify_nothing() {
    let mut host = Host::start(|_| None);
    host.until("the first look", Host::settled);
    host.state.visible = false;
    host.state.now = 60.0;
    host.session.poll(&mut host.state);
    assert_eq!(host.session.wake_at(), None);
    // The devices are asked for behind whatever that poll sent: once they are
    // back, a look would have reached Spotify before them.
    host.state.toolbar.open = Some(ConnectSection::Devices);
    host.send(Intent::RefreshConnect(ConnectSection::Devices));
    host.until("the devices", |host| !host.state.connect.loading);
    assert_eq!(host.to("GET", "/v1/me/player").len(), 1);

    // Back in view, the look that was due goes out at once.
    host.state.visible = true;
    host.until("the look on return", |host| host.to("GET", "/v1/me/player").len() == 2);
}

#[test]
fn a_picked_song_stays_on_the_bar_until_spotify_has_it_and_not_for_ever() {
    let on = Arc::new(Mutex::new("Voyager"));
    let now_on = on.clone();
    let mut host = Host::start(move |request| match request.path.as_str() {
        "/v1/me/player" if request.method == "GET" => playing(&track(*now_on.lock().unwrap(), "DaftPunk", "Discovery"), true, 1_000),
        "/v1/me/player/devices" => devices(&[device("desk", true, false)]),
        _ => None,
    });
    let pick = |name: &str| Intent::Play(Play::Track(here::song(name)));
    let shown = |host: &Host| host.state.player.track.as_ref().map(|track| track.name.clone());
    host.until("the song", |host| host.state.player.track.is_some() && host.settled());
    assert_eq!((shown(&host).as_deref(), host.state.player.generation), (Some("Voyager"), 1));

    host.send(pick("Aerodynamic"));
    assert_eq!((shown(&host).as_deref(), host.state.player.generation), (Some("Aerodynamic"), 2));
    host.until("the start is answered", Host::settled);

    // Spotify answers the next look with the song before: the pick stays, and it looks again soon.
    host.state.now = 1.0;
    host.until("a look too early", |host| host.to("GET", "/v1/me/player").len() == 2 && host.settled());
    assert_eq!((shown(&host).as_deref(), host.state.player.generation), (Some("Aerodynamic"), 2));
    assert_eq!(host.state.player.transport.playback, Playback::Loading);
    assert_eq!(host.session.wake_at(), Some(1.8));

    // Then it has it: the same song goes on, playing, and is not counted as another.
    *on.lock().unwrap() = "Aerodynamic";
    host.state.now = 2.0;
    host.until("the look that has it", |host| host.to("GET", "/v1/me/player").len() == 3 && host.settled());
    assert_eq!((shown(&host).as_deref(), host.state.player.generation), (Some("Aerodynamic"), 2));
    assert_eq!(host.state.player.transport.playback, Playback::Playing);
    assert!(host.state.player.clock.running);

    // A pick Spotify never takes up is shown for six seconds and no longer.
    host.send(pick("Teardrop"));
    assert_eq!((shown(&host).as_deref(), host.state.player.generation), (Some("Teardrop"), 3));
    host.until("the second start is answered", Host::settled);
    host.state.now = 9.0;
    host.until("the look after the wait", |host| host.to("GET", "/v1/me/player").len() == 4 && host.settled());
    assert_eq!((shown(&host).as_deref(), host.state.player.generation), (Some("Aerodynamic"), 4));
    assert_eq!(host.state.player.transport.playback, Playback::Playing);
}

/// Spotify names no song while an advert or a podcast plays, nor for a moment between two.
#[test]
fn a_device_that_plays_what_has_no_name_is_looked_at_as_often_as_one_with_a_song() {
    let mut host = Host::start(|request| match request.path.as_str() {
        "/v1/me/player" => playing("null", true, 1_000),
        _ => None,
    });
    host.until("the first look", Host::settled);
    assert_eq!((host.state.player.transport.playback, &host.state.player.track), (Playback::Playing, &None));
    assert_eq!(host.session.wake_at(), Some(5.0));
}

/// Home may stay open for days, and nobody goes to another page and back to have it read.
#[test]
fn a_home_that_was_left_open_is_read_again_when_the_window_is_back_in_view() {
    let mut host = Host::start(|_| None);
    host.until("the library", |host| matches!(host.state.library.home, Loadable::Ready(_)) && host.settled());
    for (away, times) in [(300.0, 1), (301.0, 2), (300.0, 2)] {
        host.state.visible = false;
        host.session.poll(&mut host.state);
        host.state.now += away;
        host.state.visible = true;
        host.until("the window back in view", |host| libraries(host) == times && host.settled());
        assert!(matches!(host.state.library.home, Loadable::Ready(_)), "what was there stays until then");
    }
}

/// How often the library was asked for: Home's history is one of its requests, and no other page's.
fn libraries(host: &Host) -> usize {
    host.to("GET", "/v1/me/player/recently-played").len()
}

/// A few frames of the window, long enough for a request that was started to arrive.
fn frames(host: &mut Host) {
    for _ in 0..3 {
        host.session.poll(&mut host.state);
        host.rest();
    }
}

/// The window is out of view for a little longer than Home keeps, and comes back.
fn away(host: &mut Host) {
    host.state.visible = false;
    host.session.poll(&mut host.state);
    host.state.now += 601.0;
    host.state.visible = true;
    frames(host);
}

/// The library is a request for each fifty albums, and under the player nobody sees it.
#[test]
fn a_home_under_the_player_is_read_again_once_it_is_seen() {
    for over in [Surface::NowPlaying, Surface::Lyrics] {
        let mut host = Host::start(|_| None);
        host.until("the library", |host| matches!(host.state.library.home, Loadable::Ready(_)) && host.settled());
        host.state.nav.show(over);
        away(&mut host);
        away(&mut host);
        assert_eq!(libraries(&host), 1, "read under {over:?}");
        // Two returns are owed one reading, and it is asked for once.
        host.state.nav.back();
        frames(&mut host);
        assert_eq!(libraries(&host), 2, "{over:?} was closed");
        frames(&mut host);
        assert_eq!(libraries(&host), 2, "{over:?} was closed a while ago");
        // Only a return of the window asks: a player opened and closed is no reason, however old Home is.
        host.state.now += 601.0;
        host.state.nav.show(over);
        frames(&mut host);
        host.state.nav.back();
        frames(&mut host);
        assert_eq!(libraries(&host), 2, "{over:?} was opened and closed in view");
    }
}

/// YouTube Music's pages have a Home of their own, which is where that service always is.
#[test]
fn a_home_behind_youtube_music_is_read_again_once_it_is_seen() {
    let mut host = Host::start(|_| None);
    host.until("the library", |host| matches!(host.state.library.home, Loadable::Ready(_)) && host.settled());
    host.state.nav.show_service(Service::YouTubeMusic);
    host.send(Intent::Show { service: Service::YouTubeMusic, route: Route::Home });
    away(&mut host);
    away(&mut host);
    assert_eq!(libraries(&host), 1);
    host.state.nav.show_service(Service::Spotify);
    frames(&mut host);
    assert_eq!(libraries(&host), 2);
    // The window says which page it shows after the same frame's poll.
    host.show(Route::Home);
    frames(&mut host);
    assert_eq!(libraries(&host), 2);
}

#[test]
fn a_home_under_the_player_is_read_again_after_a_sleep_once_it_is_seen() {
    let mut host = Host::start(|_| None);
    host.until("the library", |host| matches!(host.state.library.home, Loadable::Ready(_)) && host.settled());
    let sleep = |host: &mut Host| {
        host.send(Intent::Sleep(true));
        host.state.now += 601.0;
        host.send(Intent::Sleep(false));
        frames(host);
    };
    host.state.nav.show(Surface::NowPlaying);
    sleep(&mut host);
    assert_eq!(libraries(&host), 1);
    host.state.nav.back();
    frames(&mut host);
    assert_eq!(libraries(&host), 2);
    // In view it is read at once, as before.
    sleep(&mut host);
    assert_eq!(libraries(&host), 3);
}

/// Another page over the one that was owed: Home is read when it is gone to, as an old one always is.
#[test]
fn a_home_left_under_the_player_for_another_page_is_read_again_once() {
    let mut host = Host::start(|_| None);
    host.until("the library", |host| matches!(host.state.library.home, Loadable::Ready(_)) && host.settled());
    host.state.nav.show(Surface::NowPlaying);
    away(&mut host);
    let list = Route::Playlist(id("Mine"));
    host.state.nav.push(list.clone());
    host.session.poll(&mut host.state);
    host.show(list);
    frames(&mut host);
    assert_eq!(libraries(&host), 1);
    host.state.nav.back();
    host.session.poll(&mut host.state);
    host.show(Route::Home);
    frames(&mut host);
    assert_eq!(libraries(&host), 2);
}

/// An account that has played nothing, so that there is no last song to offer.
fn no_history(request: &Request) -> Option<Reply> {
    if request.path == "/v1/me/player/recently-played" { Reply::json(page(&[], 0, 0, false)) } else { None }
}

#[test]
fn with_no_device_and_no_history_the_transport_is_off_and_a_start_says_why() {
    let mut host = Host::start(no_history);
    host.until("the first look", Host::settled);
    assert_eq!(host.state.player.transport.playback, Playback::Unavailable);
    assert_eq!(host.state.player.track, None);
    // Ten seconds between looks while nothing plays.
    assert_eq!(host.session.wake_at(), Some(10.0));

    // Nothing to send a pause to.
    host.send(Intent::Transport(Command::TogglePlayPause));
    assert_eq!(host.session.wake_at(), Some(10.0));

    host.send(Intent::Play(Play::Track(here::song("Voyager"))));
    assert_eq!(host.state.player.transport.playback, Playback::Loading);
    host.until("the refusal", |host| host.message().is_some());
    assert!(host.message().unwrap().starts_with("No Spotify device is active."), "{:?}", host.message());
    assert!(host.to("PUT", "/v1/me/player/play").is_empty());
    // The pick is taken back: Spotify is asked what is on, and nothing is.
    host.until("the pick is gone", |host| host.state.player.track.is_none());
    assert_eq!(host.state.player.transport.playback, Playback::Unavailable);

    host.send(Intent::DismissNotice);
    assert_eq!(host.state.player.notice, None);
}

#[test]
fn a_start_goes_to_the_only_device_when_none_is_active() {
    let mut host = Host::start(|request| if request.path == "/v1/me/player/devices" { devices(&[device("kitchen", false, false), device("car", false, true)]) } else { None });
    host.until("the first look", Host::settled);
    host.send(Intent::Play(Play::Track(here::song("Voyager"))));
    host.until("the start is sent", |host| host.to("PUT", "/v1/me/player/play").len() == 1);
    let start = &host.to("PUT", "/v1/me/player/play")[0];
    assert_eq!(start.line(), "PUT /v1/me/player/play?device_id=kitchen");
    assert_eq!(start.json(), serde_json::json!({ "uris": [song_uri("Voyager")] }));
}

/// Everything the player was told or asked, but for the looks at what is playing and what comes next.
fn to_player(host: &Host) -> Vec<String> {
    let looks = ["GET /v1/me/player", "GET /v1/me/player/queue"];
    host.lines().into_iter().filter(|line| line.contains("/v1/me/player") && !line.contains("recently-played") && !looks.contains(&line.as_str())).collect()
}

/// Which device is active Spotify knows: a question first would only keep the listener waiting.
#[test]
fn a_start_goes_to_the_active_device_at_once_and_shuffle_only_when_it_changes() {
    let mut host = Host::start(|request| {
        if request.is("GET", "/v1/me/player") { playing(&track("Voyager", "DaftPunk", "Discovery"), true, 30_000) } else { None }
    });
    host.until("the song", |host| host.state.player.track.is_some() && host.settled());
    let list = |shuffled| Play::Context { uri: format!("spotify:album:{}", id("Discovery")), shuffled };
    let (play, shuffle) = ("PUT /v1/me/player/play", "PUT /v1/me/player/shuffle?state=");
    let mut before = 0;
    // The device plays in order, says the look. What a press makes of it is known before the next one.
    for (pressed, expected) in [
        (Play::Track(here::song("Aerodynamic")), vec![play.to_owned()]),
        (list(false), vec![play.to_owned()]),
        (list(true), vec![format!("{shuffle}true"), play.to_owned()]),
        (list(true), vec![play.to_owned()]),
        (list(false), vec![format!("{shuffle}false"), play.to_owned()]),
        // A page's Shuffle is for its own list. The next one goes in order again.
        (list(true), vec![format!("{shuffle}true"), play.to_owned()]),
        (Play::Track(here::song("Aerodynamic")), vec![format!("{shuffle}false"), play.to_owned()]),
    ] {
        host.send(Intent::Play(pressed.clone()));
        host.until("the start is answered", |host| to_player(host).len() >= before + expected.len() && host.settled());
        assert_eq!(to_player(&host)[before..], expected, "{pressed:?}");
        assert_eq!(host.message(), None);
        before += expected.len();
    }
    assert_eq!(host.to("PUT", "/v1/me/player/play")[0].json(), serde_json::json!({ "uris": [song_uri("Aerodynamic")] }));
}

/// Spotify may refuse to end a page's shuffle along with the start that ends it. The next one ends it then.
#[test]
fn a_page_whose_shuffle_could_not_be_ended_is_remembered() {
    let (shuffled, refuses) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    let (device, refused) = (shuffling(shuffled.clone()), refuses.clone());
    let mut host = Host::start(move |request| if request.method == "PUT" && refused.load(Ordering::SeqCst) { Reply::status(500) } else { device(request) });
    host.until("the song", |host| host.state.player.track.is_some() && host.settled());
    let start = |host: &mut Host, play: Play| {
        let before = host.to("PUT", "/v1/me/player/play").len();
        host.send(Intent::Play(play));
        host.until("the start is answered", |host| host.to("PUT", "/v1/me/player/play").len() > before && host.settled());
        shuffled.load(Ordering::SeqCst)
    };
    assert!(start(&mut host, Play::Context { uri: format!("spotify:album:{}", id("Discovery")), shuffled: true }));
    refuses.store(true, Ordering::SeqCst);
    assert!(start(&mut host, Play::Track(here::song("Aerodynamic"))));
    refuses.store(false, Ordering::SeqCst);
    assert!(!start(&mut host, Play::Track(here::song("Aerodynamic"))));
}

/// A phone that was put away since the last look is woken for it, and told how to shuffle anew.
#[test]
fn a_start_finds_a_device_when_the_active_one_has_gone() {
    let mut host = Host::start(|request| match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/v1/me/player") => playing(&track("Voyager", "DaftPunk", "Discovery"), true, 30_000),
        ("GET", "/v1/me/player/devices") => devices(&[device("kitchen", false, false), device("desk", false, false)]),
        ("PUT", _) if request.param("device_id").is_none() => Reply::status(404),
        _ => None,
    });
    host.until("the song", |host| host.state.player.track.is_some() && host.settled());
    let uri = format!("spotify:album:{}", id("Discovery"));
    host.send(Intent::Play(Play::Context { uri: uri.clone(), shuffled: false }));
    host.until("the start is answered", |host| to_player(host).len() >= 4 && host.settled());
    let asked = "GET /v1/me/player/devices".to_owned();
    assert_eq!(to_player(&host), ["PUT /v1/me/player/play".to_owned(), asked, format!("PUT /v1/me/player/shuffle?{DESK}&state=false"), format!("PUT /v1/me/player/play?{DESK}")]);
    assert!(host.to("PUT", "/v1/me/player/play").iter().all(|start| start.json() == serde_json::json!({ "context_uri": uri })));
    assert_eq!(host.message(), None);

    // With shuffle to change it hears of it a request sooner.
    host.send(Intent::Play(Play::Context { uri, shuffled: true }));
    host.until("the second start is answered", |host| to_player(host).len() >= 8 && host.settled());
    let shuffled = format!("PUT /v1/me/player/shuffle?{DESK}&state=true");
    assert_eq!(to_player(&host)[4..], ["PUT /v1/me/player/shuffle?state=true".to_owned(), "GET /v1/me/player/devices".into(), shuffled, format!("PUT /v1/me/player/play?{DESK}")]);
}

/// Spotify wants to be looked at less, and takes a song all the same.
#[test]
fn a_start_goes_out_while_the_looks_have_to_wait() {
    let looks = AtomicUsize::new(0);
    let mut host = Host::start(move |request| match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/v1/me/player") if looks.fetch_add(1, Ordering::SeqCst) == 0 => playing(&track("Voyager", "DaftPunk", "Discovery"), true, 30_000),
        ("GET", "/v1/me/player") => Reply::in_hours(10),
        ("GET", "/v1/me/player/devices") => devices(&[device("desk", true, false)]),
        _ => None,
    });
    host.until("the song", |host| host.state.player.track.is_some() && host.settled());
    host.state.now = 6.0;
    host.until("a look too many", |host| host.to("GET", "/v1/me/player").len() == 2 && host.settled());
    host.send(Intent::Play(Play::Track(here::song("Aerodynamic"))));
    host.until("the start is sent", |host| host.to("PUT", "/v1/me/player/play").len() == 1);
    assert_eq!(to_player(&host), ["GET /v1/me/player/devices".to_owned(), format!("PUT /v1/me/player/play?{DESK}")]);
}

#[test]
fn a_look_asked_before_a_command_doesnt_undo_what_the_command_showed() {
    let (gate, looks) = (Gate::default(), Arc::new(AtomicUsize::new(0)));
    let (held, counted) = (gate.clone(), looks.clone());
    let mut host = Host::start(move |request| {
        if !request.is("GET", "/v1/me/player") {
            return None;
        }
        // The second look is held back, and says what was true when it was asked.
        if counted.fetch_add(1, Ordering::SeqCst) == 1 {
            held.wait();
        }
        playing(&track("Voyager", "DaftPunk", "Discovery"), true, 30_000)
    });
    host.until("the song", |host| host.state.player.track.is_some() && host.settled());
    host.state.now = 6.0;
    host.until("the second look is asked", |_| looks.load(Ordering::SeqCst) == 2);

    host.send(Intent::Transport(Command::TogglePlayPause));
    assert_eq!(host.state.player.transport.playback, Playback::Paused);
    gate.open();
    host.until("the pause is answered", |host| host.to("PUT", "/v1/me/player/pause").len() == 1 && host.settled());
    // The held answer said "playing"; it was for the moment before the pause.
    assert_eq!(host.state.player.transport.playback, Playback::Paused);
    assert!(!host.state.player.clock.running);
}

/// The first look after the computer slept can hang for as long as a request may take.
#[test]
fn a_command_doesnt_wait_for_a_question_that_hangs() {
    // The second look, and the only question about what is liked.
    for (path, hangs) in [("/v1/me/player", 1), ("/v1/me/library/contains", 0)] {
        let (gate, asked, let_go) = (Gate::default(), Arc::new(AtomicUsize::new(0)), Arc::new(AtomicBool::new(false)));
        let (held, counted, late) = (gate.clone(), asked.clone(), let_go.clone());
        let mut host = Host::start(move |request| {
            if request.is("GET", path) && counted.fetch_add(1, Ordering::SeqCst) == hangs {
                held.wait();
                late.store(true, Ordering::SeqCst);
            }
            if request.is("GET", "/v1/me/player") { playing(&track("Voyager", "DaftPunk", "Discovery"), true, 30_000) } else { None }
        });
        host.until("the song", |host| host.state.player.track.is_some());
        host.state.now = 6.0;
        host.until("the question that hangs", |_| asked.load(Ordering::SeqCst) == hangs + 1);

        host.send(Intent::Transport(Command::TogglePlayPause));
        host.until("the pause", |host| host.to("PUT", "/v1/me/player/pause").len() == 1);
        assert!(!let_go.load(Ordering::SeqCst), "the pause waited for {path}");
        gate.open();
        host.until("all of it is answered", Host::settled);
        assert_eq!(host.state.player.transport.playback, Playback::Paused);
    }
}

/// Spotify counts a look and a command together, and one it turned away keeps both back.
#[test]
fn a_rest_spotify_asks_for_is_kept_by_looks_and_commands_alike() {
    let looks = AtomicUsize::new(0);
    let mut host = Host::start(move |request| {
        if !request.is("GET", "/v1/me/player") {
            return None;
        }
        if looks.fetch_add(1, Ordering::SeqCst) == 0 { playing(&track("Voyager", "DaftPunk", "Discovery"), true, 30_000) } else { Reply::status(429) }
    });
    host.until("the song", |host| host.state.player.track.is_some() && host.settled());
    host.state.now = 6.0;
    host.until("a look too many", |host| host.to("GET", "/v1/me/player").len() == 2 && host.settled());
    assert_eq!(host.session.wake_at(), Some(37.0));
    host.send(Intent::Transport(Command::TogglePlayPause));
    host.until("why it wasn't sent", |host| host.message().is_some());
    assert!(host.message().unwrap().starts_with("Spotify's request limit was reached."), "{:?}", host.message());
    host.until("the look after it", Host::settled);
    assert!(host.to("PUT", "/v1/me/player/pause").is_empty());
    assert_eq!(host.to("GET", "/v1/me/player").len(), 2);
}

/// Spotify plays a song that isn't offered here from another of its addresses, and says that one.
#[test]
fn a_picked_song_that_plays_under_another_address_is_still_the_one_picked() {
    let on = Arc::new(Mutex::new(track("Voyager", "DaftPunk", "Discovery")));
    let now_on = on.clone();
    let mut host = Host::start(move |request| match request.path.as_str() {
        "/v1/me/player" if request.method == "GET" => playing(&now_on.lock().unwrap(), true, 1_000),
        "/v1/me/player/devices" => devices(&[device("desk", true, false)]),
        _ => None,
    });
    host.until("the song", |host| host.state.player.track.is_some() && host.settled());
    host.send(Intent::Play(Play::Track(here::song("Aerodynamic"))));
    host.until("the start is answered", Host::settled);
    *on.lock().unwrap() = track("Aerodynamic", "DaftPunk", "Discovery").replace(&id("Aerodynamic"), &id("AerodynamicAgain"));
    host.state.now = 1.0;
    host.until("the look that has it", |host| host.to("GET", "/v1/me/player").len() == 2 && host.settled());
    assert_eq!((host.state.player.transport.playback, host.state.player.generation), (Playback::Playing, 2));
    assert_eq!(host.state.player.track.as_ref().map(|track| track.uri.clone()), Some(song_uri("AerodynamicAgain")));
}

/// The network is gone, and with it the look that would say what plays. The music goes on.
#[test]
fn a_song_picked_and_a_pause_pressed_offline_leave_the_bar_as_it_was() {
    let gone = Arc::new(AtomicBool::new(false));
    let offline = gone.clone();
    let mut host = Host::start(move |request| match request.path.as_str() {
        _ if offline.load(Ordering::SeqCst) => Reply::status(502),
        "/v1/me/player" if request.method == "GET" => playing(&track("Voyager", "DaftPunk", "Discovery"), true, 30_000),
        "/v1/me/player/devices" => devices(&[device("desk", true, false)]),
        _ => None,
    });
    host.until("the song", |host| host.state.player.track.is_some() && host.settled());
    gone.store(true, Ordering::SeqCst);
    let bar = |host: &Host| {
        let player = &host.state.player;
        (player.track.as_ref().map(|track| track.name.clone()), player.transport.playback, player.position_ms(4.0))
    };
    host.state.now = 4.0;
    let before = bar(&host);
    assert_eq!(before, (Some("Voyager".into()), Playback::Playing, 34_000.0));
    for (intent, ahead) in [
        (Intent::Play(Play::Track(here::song("Aerodynamic"))), Playback::Loading),
        (Intent::Transport(Command::TogglePlayPause), Playback::Paused),
        (Intent::Play(Play::Context { uri: format!("spotify:album:{}", id("Discovery")), shuffled: false }), Playback::Loading),
    ] {
        let generation = host.state.player.generation;
        host.send(intent.clone());
        assert_eq!(bar(&host).1, ahead);
        host.until("the refusal", |host| host.message().is_some() && host.settled());
        assert_eq!(bar(&host), before, "{intent:?}");
        // What was found for the picked song is not this one's.
        assert_eq!(host.state.player.generation > generation, matches!(intent, Intent::Play(Play::Track(_))));
        host.send(Intent::DismissNotice);
    }
}

#[test]
fn a_refusal_of_the_song_before_says_nothing_of_the_one_picked_after_it() {
    let gate = Gate::default();
    let held = gate.clone();
    let mut host = Host::start(move |request| match request.path.as_str() {
        "/v1/me/player" if request.method == "GET" => playing(&track("Voyager", "DaftPunk", "Discovery"), true, 30_000),
        "/v1/me/player/devices" => devices(&[device("desk", true, false)]),
        "/v1/me/player/play" if request.json()["uris"][0] == song_uri("Broken") => {
            held.wait();
            Reply::status(403)
        }
        _ => None,
    });
    host.until("the song", |host| host.state.player.track.is_some() && host.settled());
    host.send(Intent::Play(Play::Track(here::song("Broken"))));
    host.until("the first is asked for", |host| host.to("PUT", "/v1/me/player/play").len() == 1);
    host.send(Intent::Play(Play::Track(here::song("Aerodynamic"))));
    gate.open();
    host.until("both are answered", |host| host.to("PUT", "/v1/me/player/play").len() == 2 && host.settled());
    let player = &host.state.player;
    assert_eq!((player.track.as_ref().map(|track| track.name.as_str()), player.transport.playback), (Some("Aerodynamic"), Playback::Loading));
    assert_eq!(host.message(), None);
}

/// Paused on the phone a moment ago, it can't be paused again: Spotify refuses that with
/// the status it has for an account that may not steer at all.
#[test]
fn a_pause_that_came_too_late_blames_nobody_and_a_real_refusal_does() {
    let mut host = Host::start(|request| match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/v1/me/player") => playing(&track("Voyager", "DaftPunk", "Discovery"), true, 30_000),
        ("PUT", "/v1/me/player/pause") => {
            Some(Reply { status: 403, body: r#"{"error":{"status":403,"message":"Player command failed: Restriction violated","reason":"UNKNOWN"}}"#.into(), wait: 0 })
        }
        ("POST", "/v1/me/player/next") => {
            Some(Reply { status: 403, body: r#"{"error":{"status":403,"message":"Player command failed: Premium required","reason":"PREMIUM_REQUIRED"}}"#.into(), wait: 0 })
        }
        _ => None,
    });
    host.until("the song", |host| host.state.player.track.is_some() && host.settled());
    host.send(Intent::Transport(Command::TogglePlayPause));
    host.until("the pause is answered", |host| host.to("PUT", "/v1/me/player/pause").len() == 1 && host.settled());
    assert_eq!(host.message(), None);
    // The next look says how it is.
    host.state.now = 1.0;
    host.until("the look after it", |host| host.to("GET", "/v1/me/player").len() == 2 && host.settled());
    assert_eq!(host.state.player.transport.playback, Playback::Playing);
    host.send(Intent::Transport(Command::Next));
    host.until("the refusal", |host| host.message().is_some());
    assert!(host.message().unwrap().contains("Premium"), "{:?}", host.message());
}

#[test]
fn a_volume_drag_sends_one_request_at_a_time_and_ends_on_the_last_level() {
    let gate = Gate::default();
    let held = gate.clone();
    let mut host = Host::start(move |request| match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/v1/me/player") => playing(&track("Voyager", "DaftPunk", "Discovery"), true, 30_000),
        ("PUT", "/v1/me/player/volume") => {
            held.wait();
            None
        }
        _ => None,
    });
    host.until("the device", |host| host.state.player.volume_available && host.settled());

    host.send(Intent::Volume(0.3));
    host.until("the first level is on its way", |host| host.to("PUT", "/v1/me/player/volume").len() == 1);
    for level in [0.5, 0.65, 0.8] {
        host.send(Intent::Volume(level));
    }
    // The slider is where the finger is, whatever is still on the wire.
    assert_eq!(host.state.player.volume, 0.8);
    gate.open();
    host.until("the drag is answered", Host::settled);
    let levels: Vec<String> = host.to("PUT", "/v1/me/player/volume").iter().filter_map(|request| request.param("volume_percent").map(str::to_owned)).collect();
    assert_eq!(levels, ["30", "80"]);
    assert_eq!(host.state.player.volume, 0.8);
}

// MARK: Liked

#[test]
fn a_like_spotify_refuses_goes_back_and_says_so() {
    let mut host = Host::start(|request| match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/v1/me/player") => playing(&track("Voyager", "DaftPunk", "Discovery"), true, 30_000),
        ("PUT", "/v1/me/library") => Reply::status(500),
        _ => None,
    });
    let kept = |host: &Host| host.state.saved.get(&song_uri("Voyager"));
    host.until("whether it is liked", |host| kept(host).is_some());
    assert_eq!(kept(&host), Some(Kept::Nowhere));

    host.send(Intent::SetLiked { uri: song_uri("Voyager"), liked: true });
    assert_eq!(kept(&host), Some(Kept::Liked));
    host.until("the refusal", |host| host.state.saying().is_some());
    assert_eq!(kept(&host), Some(Kept::Nowhere));
    assert_eq!(host.state.saying(), Some("Liked Songs wasn't changed. Spotify returned HTTP 500. Try again."));
    assert_eq!(host.to("PUT", "/v1/me/library")[0].param("uris"), Some(song_uri("Voyager").as_str()));
}

#[test]
fn a_like_outlives_an_answer_from_before_it() {
    let (gate, asked) = (Gate::default(), AtomicUsize::new(0));
    let held = gate.clone();
    let mut host = Host::start(move |request| match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/v1/me/player") => playing(&track("Voyager", "DaftPunk", "Discovery"), true, 30_000),
        ("GET", "/v1/me/library/contains") => {
            if asked.fetch_add(1, Ordering::SeqCst) == 0 {
                held.wait();
            }
            Reply::json("[false]")
        }
        _ => None,
    });
    let kept = |host: &Host, name: &str| host.state.saved.get(&song_uri(name));
    host.until("whether it is liked is asked", |host| host.to("GET", "/v1/me/library/contains").len() == 1);
    host.send(Intent::SetLiked { uri: song_uri("Voyager"), liked: true });
    host.until("Spotify has the like", |host| host.to("PUT", "/v1/me/library").len() == 1 && host.session.rests());
    // Another song is asked about behind the first, and says when that was answered. The session takes
    // the wish now: a look that finds the answer first would leave it for a moment that never comes here,
    // where the clock stands still.
    assert_eq!(kept(&host, "Teardrop"), None);
    host.session.poll(&mut host.state);
    gate.open();
    host.until("the next answer", |host| {
        host.state.saved.get(&song_uri("Teardrop")).is_some()
    });
    assert_eq!((kept(&host, "Voyager"), kept(&host, "Teardrop")), (Some(Kept::Liked), Some(Kept::Nowhere)));
}

#[test]
fn a_like_brings_the_open_page_of_liked_songs_in_line() {
    let saved = Arc::new(AtomicBool::new(false));
    let flag = saved.clone();
    let mut host = Host::start(move |request| match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/v1/me/player") => playing(&track("Voyager", "DaftPunk", "Discovery"), true, 30_000),
        ("GET", "/v1/me/tracks") => {
            let mut names = vec!["Aerodynamic", "Teardrop", "Windowlicker"];
            if flag.load(Ordering::SeqCst) {
                names.insert(0, "Voyager");
            }
            let items: Vec<String> = names.iter().map(|name| format!(r#"{{"added_at":"2026-01-01T00:00:00Z","track":{}}}"#, track(name, "DaftPunk", "Discovery"))).collect();
            Reply::json(page(&items, items.len(), 0, false))
        }
        ("PUT", "/v1/me/library") => {
            flag.store(true, Ordering::SeqCst);
            None
        }
        _ => None,
    });
    host.show(Route::Songs);
    let kept = |host: &Host| host.state.saved.get(&song_uri("Voyager"));
    host.until("the page and the song", |host| host.collection(Library::SONGS).is_some() && kept(host).is_some());
    assert_eq!(host.collection(Library::SONGS).unwrap().entries.len(), 3);

    host.send(Intent::SetLiked { uri: song_uri("Voyager"), liked: true });
    host.until("the page has it", |host| host.collection(Library::SONGS).is_some_and(|page| page.entries.len() == 4));
    let page = host.collection(Library::SONGS).unwrap();
    assert_eq!(page.entries[0].track.name, "Voyager");
    let mut ids: Vec<u64> = page.entries.iter().map(|entry| entry.id).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), 4);
    assert_eq!(kept(&host), Some(Kept::Liked));
    // The tick says it. Nothing else does.
    assert_eq!((host.message(), host.state.saying()), (None, None));
}

// MARK: Queue and Devices

#[test]
fn devices_are_listed_and_only_one_that_takes_commands_can_be_moved_to() {
    let mut host = Host::start(|request| match request.path.as_str() {
        "/v1/me/player" if request.method == "GET" => playing(&track("Voyager", "DaftPunk", "Discovery"), true, 30_000),
        "/v1/me/player/devices" => {
            let nameless = r#"{"id":null,"name":"Unnamed","type":"Speaker","is_active":false,"is_restricted":false}"#.to_owned();
            devices(&[device("desk", true, false), device("phone", false, false), device("car", false, true), nameless])
        }
        _ => None,
    });
    host.until("the device", |host| host.state.player.track.is_some() && host.settled());
    host.state.toolbar.open = Some(ConnectSection::Devices);
    host.send(Intent::RefreshConnect(ConnectSection::Devices));
    assert!(host.state.connect.loading);
    host.until("the devices", |host| !host.state.connect.loading);
    let listed: Vec<(&str, bool, bool)> = host.state.connect.devices.iter().map(|device| (device.id.as_str(), device.active, device.restricted)).collect();
    assert_eq!(listed, [("desk", true, false), ("phone", false, false), ("car", false, true)]);
    assert!(host.state.connect.permitted);

    host.send(Intent::Transfer { device: "car".into() });
    host.send(Intent::Transfer { device: "desk".into() });
    assert_eq!(host.state.connect.transferring, None);
    host.send(Intent::Transfer { device: "phone".into() });
    assert_eq!(host.state.connect.transferring.as_deref(), Some("phone"));
    host.until("the move is answered", |host| host.to("PUT", "/v1/me/player").len() == 1 && host.settled());
    // The rows stay, and the move is under way until the list says that it is there.
    assert_eq!((host.state.connect.devices.len(), host.state.connect.transferring.as_deref()), (3, Some("phone")));
    let moves = host.to("PUT", "/v1/me/player");
    assert_eq!(moves.len(), 1);
    assert_eq!(moves[0].json(), serde_json::json!({ "device_ids": ["phone"], "play": false }));
}

#[test]
fn a_queue_answered_after_its_panel_closed_isnt_shown_and_a_queued_song_starts_the_list_at_itself() {
    let gate = Gate::default();
    let held = gate.clone();
    let mut host = Host::start(move |request| match request.path.as_str() {
        "/v1/me/player" if request.method == "GET" => playing(&track("Voyager", "DaftPunk", "Discovery"), true, 30_000),
        "/v1/me/player/devices" => devices(&[device("desk", true, false)]),
        "/v1/me/player/queue" => {
            held.wait();
            queue("Voyager", &["Aerodynamic", "Teardrop"])
        }
        _ => None,
    });
    host.until("the device", |host| host.state.player.track.is_some() && host.settled());
    host.state.toolbar.open = Some(ConnectSection::Queue);
    host.send(Intent::RefreshConnect(ConnectSection::Queue));
    host.until("the queue is asked", |host| host.to("GET", "/v1/me/player/queue").len() == 1);

    // Closed before the answer. A look at the player goes out behind it, to know when it has come.
    host.state.toolbar.open = None;
    host.session.poll(&mut host.state);
    host.state.now = 6.0;
    gate.open();
    host.until("the answer and the look after it", |host| host.to("GET", "/v1/me/player").len() == 2 && host.settled());
    assert!(host.state.connect.queue.is_empty());
    assert_eq!(host.state.connect.current, None);
    assert!(!host.state.connect.loading);

    // Opened again, it is asked for again.
    host.state.toolbar.open = Some(ConnectSection::Queue);
    host.until("the queue", |host| !host.state.connect.queue.is_empty());
    let names: Vec<&str> = host.state.connect.queue.iter().map(|track| track.name.as_str()).collect();
    assert_eq!(names, ["Aerodynamic", "Teardrop"]);
    assert_eq!(host.state.connect.current.as_ref().map(|track| track.name.as_str()), Some("Voyager"));

    host.send(Intent::PlayQueued { position: 1 });
    host.until("the start is sent", |host| host.to("PUT", "/v1/me/player/play").len() == 1);
    let start = &host.to("PUT", "/v1/me/player/play")[0];
    assert_eq!(start.json(), serde_json::json!({ "uris": songs_of(&["Aerodynamic", "Teardrop"]), "offset": { "position": 1 } }));

    // Opened once more with the same song on, the queue is there at once. With another on, that
    // queue is over, and the panel waits for the one there is now.
    host.until("the start and the queue are answered", |host| !host.state.connect.loading && host.settled());
    for (another, known) in [(false, 2), (true, 0)] {
        host.state.toolbar.open = None;
        host.session.poll(&mut host.state);
        host.state.player.generation += u64::from(another);
        host.state.toolbar.open = Some(ConnectSection::Queue);
        host.session.poll(&mut host.state);
        assert_eq!((host.state.connect.loading, host.state.connect.queue.len()), (true, known), "another song: {another}");
        host.until("the queue again", |host| !host.state.connect.loading && host.state.connect.queue.len() == 2);
    }
}

/// Pressed, and the panel was closed before Spotify had answered: nobody was told that it came to nothing.
#[test]
fn a_song_or_a_device_that_is_refused_after_its_panel_was_closed_is_told_of() {
    let presses = [
        (ConnectSection::Queue, Intent::PlayQueued { position: 1 }, "Spotify returned HTTP 500. Try again."),
        (ConnectSection::Devices, Intent::Transfer { device: "phone".into() }, UNREACHED),
    ];
    for (section, press, words) in presses {
        let gate = Gate::default();
        let held = gate.clone();
        let mut host = Host::start(move |request| match (request.method.as_str(), request.path.as_str()) {
            ("GET", "/v1/me/player") => playing(&track("Voyager", "DaftPunk", "Discovery"), true, 30_000),
            ("GET", "/v1/me/player/devices") => devices(&[device("desk", true, false), device("phone", false, false)]),
            ("GET", "/v1/me/player/queue") => queue("Voyager", &["Aerodynamic", "Teardrop"]),
            ("PUT", _) => {
                held.wait();
                Reply::status(500)
            }
            _ => None,
        });
        host.until("the device", |host| host.state.player.track.is_some() && host.settled());
        host.state.toolbar.open = Some(section);
        host.until("the panel", |host| !host.state.connect.loading && host.state.connect.queue.len() + host.state.connect.devices.len() == 2);
        host.send(press);
        host.until("it is sent", |host| host.lines().iter().any(|line| line.starts_with("PUT ")));
        host.state.toolbar.open = None;
        host.session.poll(&mut host.state);
        gate.open();
        host.until("the answer", |host| host.settled());
        assert_eq!(host.message(), Some(words), "{section:?}");
    }
}

const UNREACHED: &str = "Couldn't switch to that device. Check that it is on and try again.";

/// Spotify answered 500 for a computer that was on. In place of the list there was "Spotify returned HTTP 500", with a
/// button that had nothing to do with it.
#[test]
fn a_device_that_cant_be_reached_is_told_of_over_the_list_and_another_can_be_picked() {
    let mut host = Host::start(|request| match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/v1/me/player") => playing(&track("Voyager", "DaftPunk", "Discovery"), true, 30_000),
        ("GET", "/v1/me/player/devices") => devices(&[device("desk", true, false), device("laptop", false, false), device("phone", false, false)]),
        ("PUT", "/v1/me/player") if request.json()["device_ids"][0] == "laptop" => Reply::status(500),
        _ => None,
    });
    host.until("the device", |host| host.state.player.track.is_some() && host.settled());
    host.state.toolbar.open = Some(ConnectSection::Devices);
    host.until("the list", |host| host.state.connect.devices.len() == 3 && !host.state.connect.loading);
    host.send(Intent::Transfer { device: "laptop".into() });
    host.until("the answer", |host| host.state.connect.transferring.is_none() && host.settled());
    assert_eq!((host.state.connect.error.as_deref(), host.state.connect.devices.len(), host.message()), (Some(UNREACHED), 3, None));

    host.send(Intent::Transfer { device: "phone".into() });
    assert_eq!((host.state.connect.error.as_deref(), host.state.connect.transferring.as_deref()), (None, Some("phone")));
    host.until("the move", |host| host.to("PUT", "/v1/me/player").len() == 2 && !host.state.connect.loading && host.settled());
    assert_eq!(host.state.connect.error, None);
}

/// Spotify's own state follows a command a moment later, so a panel asked for right
/// behind the command shows how it was before.
#[test]
fn an_open_panel_is_asked_for_again_once_spotify_has_done_what_it_was_told() {
    let now = Arc::new(Mutex::new(("Voyager", "desk")));
    let told = now.clone();
    let mut host = Host::start(move |request| {
        let (song, active) = *told.lock().unwrap();
        match request.path.as_str() {
            "/v1/me/player" if request.method == "GET" => {
                let reply = playing(&track(song, "DaftPunk", "Discovery"), true, 1_000)?;
                Some(Reply { body: reply.body.replace("desk", active), ..reply })
            }
            "/v1/me/player/devices" => devices(&[device("desk", active == "desk", false), device("phone", active == "phone", false)]),
            "/v1/me/player/queue" => queue(song, &[if song == "Voyager" { "Aerodynamic" } else { "Windowlicker" }]),
            _ => None,
        }
    });
    let queue = |host: &Host| host.state.connect.queue.iter().map(|track| track.name.clone()).collect::<Vec<_>>();
    host.until("the device", |host| host.state.player.track.is_some() && host.settled());
    host.state.toolbar.open = Some(ConnectSection::Queue);
    host.until("the queue", |host| queue(host) == ["Aerodynamic"]);
    host.send(Intent::Play(Play::Track(here::song("Teardrop"))));
    host.until("the start and the queue are answered", |host| host.to("GET", "/v1/me/player/queue").len() == 2 && !host.state.connect.loading && host.settled());
    assert_eq!(queue(&host), ["Aerodynamic"], "Spotify is still at the song before");
    now.lock().unwrap().0 = "Teardrop";
    host.state.now = 1.0;
    host.until("the queue of the song that was picked", |host| queue(host) == ["Windowlicker"]);

    let active = |host: &Host| host.state.connect.devices.iter().find(|device| device.active).map(|device| device.id.clone());
    host.state.toolbar.open = Some(ConnectSection::Devices);
    host.until("the devices", |host| active(host).as_deref() == Some("desk"));
    host.send(Intent::Transfer { device: "phone".into() });
    host.until("the move is answered", |host| host.to("PUT", "/v1/me/player").len() == 1 && host.settled());
    assert_eq!(active(&host).as_deref(), Some("desk"), "the music is still on its way");
    now.lock().unwrap().1 = "phone";
    host.state.now = 2.0;
    host.until("the device it moved to", |host| active(host).as_deref() == Some("phone"));
}

// MARK: Covers

/// Covers that come from `Pictures`, and a window that has none yet.
fn covering() -> (Covers, Pictures, Receiver<()>, State) {
    let (wake, woken) = waker();
    let pictures = Pictures::default();
    let source = pictures.clone();
    (Covers::new(move || source.clone(), wake), pictures, woken, State::default())
}

fn until(woken: &Receiver<()>, what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done() {
        let left = deadline.checked_duration_since(Instant::now()).unwrap_or_else(|| panic!("never happened: {what}"));
        let _ = woken.recv_timeout(left.min(Duration::from_millis(20)));
    }
}

#[test]
fn a_missed_cover_is_fetched_at_the_size_it_is_drawn_and_a_broken_one_is_left_alone_for_a_while() {
    let (mut covers, pictures, woken, mut state) = covering();
    state.art.set_density(2.0);
    let images: Vec<tint_web::Image> = serde_json::from_str(IMAGES).unwrap();
    let cover = catalog::art(&images).unwrap();

    // A 40-point row on a 2x display is 80 pixels: the 300 covers it, the 64 doesn't.
    assert!(state.art.get(&cover, 40.0).is_none());
    until(&woken, "the row cover", || {
        covers.poll(&mut state);
        state.art.get(&cover, 40.0).is_some()
    });
    assert_eq!(pictures.asked(), ["https://covers.test/300"]);
    // Drawn again at that size, nothing more is asked for.
    covers.poll(&mut state);
    assert!(state.art.get(&cover, 40.0).is_some());
    covers.poll(&mut state);
    assert_eq!(pictures.asked().len(), 1);

    // Drawn larger, the small one stands in while the larger is fetched.
    assert!(state.art.get(&cover, 300.0).is_some());
    until(&woken, "the large cover", || {
        covers.poll(&mut state);
        // A draw at that size that misses nothing: the large one is in.
        state.art.get(&cover, 300.0).is_some() && state.art.take_wanted().is_empty()
    });
    assert_eq!(pictures.asked(), ["https://covers.test/300", "https://covers.test/640"]);

    // The playing song's cover is also read for the backdrop's colours.
    state.player.track = Some(here::song("Voyager"));
    until(&woken, "the colours", || {
        covers.poll(&mut state);
        state.art.palette(&cover).is_some()
    });

    // One that can't be had is asked for once, then not again until half a minute has gone.
    let broken = ArtId::from("https://covers.test/broken");
    let asked = |pictures: &Pictures| pictures.asked().iter().filter(|url| url.contains("broken")).count();
    assert!(state.art.get(&broken, 40.0).is_none());
    until(&woken, "the refusal", || {
        covers.poll(&mut state);
        asked(&pictures) == 1
    });
    for _ in 0..5 {
        let _ = woken.recv_timeout(Duration::from_millis(20));
        assert!(state.art.get(&broken, 40.0).is_none());
        covers.poll(&mut state);
    }
    assert_eq!(asked(&pictures), 1);
    state.now = 31.0;
    until(&woken, "the second try", || {
        assert!(state.art.get(&broken, 40.0).is_none());
        covers.poll(&mut state);
        asked(&pictures) == 2
    });
}

#[test]
fn a_cover_scrolled_past_before_it_arrived_is_no_longer_waited_for() {
    let (mut covers, pictures, woken, mut state) = covering();
    let (shown, passed) = (ArtId::from("https://covers.test/shown"), ArtId::from("https://covers.test/slow"));
    assert!(state.art.get(&shown, 40.0).is_none());
    until(&woken, "the cover that stays", || {
        covers.poll(&mut state);
        state.art.get(&shown, 40.0).is_some()
    });

    // A view build draws both; the slow one is asked for, and its bytes are on their way.
    assert!(state.art.get(&passed, 40.0).is_none());
    covers.poll(&mut state);
    assert_eq!(covers.waiting(), 1);
    let begun = |pictures: &Pictures| pictures.asked().iter().filter(|url| url.contains("slow")).count();
    until(&woken, "its fetch has begun", || begun(&pictures) == 1);
    // Polls with no view build between them change nothing: nobody has scrolled.
    for _ in 0..4 {
        covers.poll(&mut state);
    }
    assert_eq!(covers.waiting(), 1);
    // Two builds without it, and it is let go.
    assert!(state.art.get(&shown, 40.0).is_some());
    covers.poll(&mut state);
    assert_eq!(covers.waiting(), 1);
    assert!(state.art.get(&shown, 40.0).is_some());
    covers.poll(&mut state);
    assert_eq!(covers.waiting(), 0);

    // Its bytes arriving after that put nothing in the store.
    pictures.hold.open();
    let later = ArtId::from("https://covers.test/later");
    assert!(state.art.get(&later, 40.0).is_none());
    until(&woken, "a cover asked for afterwards", || {
        covers.poll(&mut state);
        state.art.get(&later, 40.0).is_some()
    });
    covers.poll(&mut state);
    assert_eq!(covers.waiting(), 0);
    assert_eq!(begun(&pictures), 1);
    assert!(state.art.get(&passed, 40.0).is_none());
}

/// Each view is of the whole page.
#[test]
fn covers_that_come_one_after_another_share_a_view() {
    let (mut covers, pictures, woken, mut state) = covering();
    let of = |name: &str| ArtId::from(format!("https://covers.test/{name}").as_str());
    let (first, second, third, slow) = (of("first"), of("second"), of("third"), of("slow"));
    // A page with four covers, one of which takes its time.
    let page = |state: &State| [&first, &second, &third, &slow].map(|id| state.art.get(id, 40.0).is_some());
    page(&state);
    let mut views = 0;
    until(&woken, "three of them", || {
        views += usize::from(covers.poll(&mut state));
        [&first, &second, &third].iter().all(|id| state.art.side(id).is_some())
    });
    assert_eq!((views, covers.wake_at()), (0, Some(0.05)), "nobody has been asked to draw them yet");
    state.now = 0.05;
    assert!(covers.poll(&mut state));
    assert_eq!((covers.poll(&mut state), covers.wake_at()), (false, None), "they are drawn once");
    assert_eq!(page(&state), [true, true, true, false]);

    // A view that is built meanwhile, as when a list is scrolled on, draws what has come by itself.
    let fourth = of("fourth");
    let further = |state: &State| state.art.get(&fourth, 40.0).is_some() | page(state)[3];
    assert!(!further(&state));
    until(&woken, "a fourth", || {
        assert!(!covers.poll(&mut state));
        state.art.side(&fourth).is_some()
    });
    assert!(covers.wake_at().is_some() && further(&state));
    assert_eq!((covers.poll(&mut state), covers.wake_at()), (false, None));

    // After the last there is nothing to wait for.
    pictures.hold.open();
    until(&woken, "the slow one", || covers.poll(&mut state));
    assert_eq!((page(&state), covers.wake_at()), ([true; 4], None));

    // One that a list has asked for ahead of itself has no place yet.
    let next = of("next");
    page(&state);
    state.art.ready(&next, 40.0);
    until(&woken, "the next one", || {
        assert!(!covers.poll(&mut state));
        state.art.side(&next).is_some()
    });
    assert_eq!((covers.poll(&mut state), covers.wake_at()), (false, None));
}

/// As Now Playing's is in a large window: a view that got a smaller one than it asked for would ask
/// again, and be built again for the answer, for as long as it was open.
#[test]
fn a_cover_drawn_larger_than_any_is_decoded_is_asked_for_once() {
    let (mut covers, _, woken, mut state) = covering();
    state.art.set_density(2.0);
    let cover = ArtId::from("https://covers.test/large");
    until(&woken, "the cover", || {
        covers.poll(&mut state);
        state.art.get(&cover, 800.0).is_some()
    });
    covers.poll(&mut state);
    for _ in 0..3 {
        assert!(state.art.get(&cover, 800.0).is_some());
        assert_eq!((covers.poll(&mut state), covers.waiting()), (false, 0));
    }
}

/// Nothing on the screen asks for it yet.
#[test]
fn the_next_songs_cover_is_ready_as_large_as_the_one_that_is_on_and_its_colours_with_it() {
    let (mut covers, pictures, woken, mut state) = covering();
    let cover = |name: &str| ArtId::from(format!("https://covers.test/{name}").as_str());
    let (on, next, slow) = (cover("on"), cover("next"), cover("slow"));
    state.player.track = Some(tint_ui::model::Track { art: Some(on.clone()), ..here::song("Voyager") });
    covers.expect(Some(next.clone()));
    // On the bar first, and then the whole of Now Playing.
    for side in [48, 400] {
        state.art.get(&on, side as f32);
        until(&woken, "both covers", || {
            covers.poll(&mut state);
            [&on, &next].iter().all(|id| state.art.side(id) == Some(side))
        });
    }
    until(&woken, "the colours of both", || {
        covers.poll(&mut state);
        [&on, &next].iter().all(|id| state.art.palette(id).is_some())
    });
    let asked = pictures.asked().len();
    covers.poll(&mut state);
    assert_eq!((covers.waiting(), pictures.asked().len()), (0, asked), "it is there");

    // It isn't let go as one that was scrolled past, until another song is to come.
    let mut builds = |covers: &mut Covers| {
        for _ in 0..4 {
            assert!(state.art.get(&on, 400.0).is_some());
            covers.poll(&mut state);
        }
        covers.waiting()
    };
    covers.expect(Some(slow));
    assert_eq!(builds(&mut covers), 1);
    covers.expect(None);
    assert_eq!(builds(&mut covers), 0);
    pictures.hold.open();
}

/// They come while the window is made.
#[test]
fn covers_that_were_got_ready_are_in_the_first_picture_and_the_ones_it_has_no_use_for_are_let_go() {
    let (mut covers, pictures, woken, mut state) = covering();
    let cover = |name: &str| ArtId::from(format!("https://covers.test/{name}").as_str());
    let (tile, row, slow) = (cover("tile"), cover("row"), cover("slow"));
    covers.prepare(vec![(tile.clone(), 300), (row.clone(), 80), (slow.clone(), 80)]);
    until(&woken, "both covers, and the third asked for", || {
        covers.poll(&mut state);
        state.art.side(&tile).is_some() && state.art.side(&row).is_some() && pictures.asked().len() == 3
    });
    assert_eq!(covers.waiting(), 1);

    for build in 1..=2 {
        assert!(state.art.get(&tile, 300.0).is_some() && state.art.get(&row, 80.0).is_some());
        covers.poll(&mut state);
        assert_eq!(covers.waiting(), usize::from(build == 1), "after {build} view builds");
    }
    assert_eq!(pictures.asked().len(), 3, "nothing is asked for twice");
    pictures.hold.open();
}

/// Both are read from the one address the engine names, and both are asked for in the same poll.
#[test]
fn the_playing_songs_cover_and_its_colours_come_of_one_download() {
    let folder = std::env::temp_dir().join(format!("tint-rune-one-download-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let (wake, woken) = waker();
    let pictures = Pictures::default();
    // Kept on the disk, as the app keeps them.
    let (source, kept) = (pictures.clone(), folder.clone());
    let mut covers = Covers::new(move || DiskCache::new(source.clone(), kept.clone()), wake);
    let mut state = State::default();
    let cover = ArtId::from("https://covers.test/slow");
    state.player.track = Some(tint_ui::model::Track { art: Some(cover.clone()), ..here::song("Voyager") });
    assert!(state.art.get(&cover, 48.0).is_none());
    covers.poll(&mut state);
    until(&woken, "the download has begun", || !pictures.asked().is_empty());
    // Time for a second one to begin as well.
    std::thread::sleep(Duration::from_millis(200));
    pictures.hold.open();
    until(&woken, "the cover and its colours", || {
        covers.poll(&mut state);
        state.art.side(&cover) == Some(48) && state.art.palette(&cover).is_some()
    });
    assert_eq!(pictures.asked(), ["https://covers.test/slow"]);
    let _ = std::fs::remove_dir_all(&folder);
}

/// The cover and the colours wait for one download, and neither may be left waiting for it.
#[test]
fn a_download_that_fails_or_panics_leaves_neither_the_cover_nor_its_colours_waiting() {
    struct Bad(Pictures);
    impl Fetch for Bad {
        fn fetch(&self, url: &str) -> Result<Vec<u8>, FetchError> {
            let came = self.0.fetch(url);
            // The first two come to nothing, so whether both shared a download or had one each.
            if self.0.asked().len() > 2 {
                return Ok(PICTURE.to_vec());
            }
            if url.contains("panics") { panic!("made up") } else { came }
        }
    }
    for name in ["slow-broken", "slow-panics"] {
        let (wake, woken) = waker();
        let pictures = Pictures::default();
        let source = pictures.clone();
        let mut covers = Covers::new(move || Bad(source), wake);
        let mut state = State::default();
        let cover = ArtId::from(format!("https://covers.test/{name}").as_str());
        state.player.track = Some(tint_ui::model::Track { art: Some(cover.clone()), ..here::song("Voyager") });
        assert!(state.art.get(&cover, 48.0).is_none());
        covers.poll(&mut state);
        until(&woken, "the download has begun", || !pictures.asked().is_empty());
        pictures.hold.open();
        // Both are told, and after the pause both are tried again.
        until(&woken, "the cover and its colours", || {
            state.now += 31.0;
            let _ = state.art.get(&cover, 48.0);
            covers.poll(&mut state);
            state.art.side(&cover) == Some(48) && state.art.palette(&cover).is_some()
        });
    }
}

/// A dropped connection says nothing about the colours a cover has.
#[test]
fn the_colours_of_a_cover_that_didnt_load_are_looked_for_again() {
    struct Dropped(Arc<AtomicUsize>);
    impl Fetch for Dropped {
        fn fetch(&self, _: &str) -> Result<Vec<u8>, FetchError> {
            if self.0.fetch_add(1, Ordering::SeqCst) == 0 { Err(FetchError::Failed("made up".into())) } else { Ok(PICTURE.to_vec()) }
        }
    }
    let (wake, woken) = waker();
    let tries = Arc::new(AtomicUsize::new(0));
    let source = tries.clone();
    let mut covers = Covers::new(move || Dropped(source.clone()), wake);
    let mut state = State::default();
    state.player.track = Some(here::song("Voyager"));
    let cover = state.player.track.as_ref().unwrap().art.clone().unwrap();
    until(&woken, "the first try", || {
        covers.poll(&mut state);
        tries.load(Ordering::SeqCst) == 1
    });
    for _ in 0..5 {
        let _ = woken.recv_timeout(Duration::from_millis(20));
        covers.poll(&mut state);
    }
    assert_eq!(tries.load(Ordering::SeqCst), 1, "not at every frame");
    state.now = 31.0;
    until(&woken, "the colours", || {
        covers.poll(&mut state);
        state.art.palette(&cover).is_some()
    });
}
