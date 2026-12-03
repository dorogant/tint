//! A stand-in for Spotify on 127.0.0.1, so no test sends anything anywhere
//! else. Only the server is synthetic: `Tokens`, `Client` and the models are
//! the production ones, pointed at it through `Endpoints::local`.
//!
//! Every value here is made up. No Client ID, token or account name in these
//! tests has ever belonged to anybody.

#![allow(dead_code)]

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tint_web::{Client, Endpoints, Grant, MemoryGrantStore, Tokens};

/// Thirty-two hex characters that are nobody's Client ID.
pub const CLIENT_ID: &str = "0123456789abcdef0123456789abcdef";
pub const REFRESH_TOKEN: &str = "fake-refresh-token";
pub const LIBRARY_SCOPE: &str =
    "playlist-read-private playlist-read-collaborative user-library-read user-library-modify user-read-recently-played user-top-read user-follow-read";
pub const PLAYBACK_SCOPE: &str = "user-read-playback-state user-read-currently-playing user-modify-playback-state";

/// One request as the server got it.
#[derive(Clone, Debug)]
pub struct Request {
    pub method: String,
    pub path: String,
    /// In the order sent.
    pub query: Vec<(String, String)>,
    /// Names in lower case.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Request {
    pub fn param(&self, name: &str) -> Option<&str> {
        self.query.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str())
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str())
    }

    /// The token in `Authorization: Bearer …`.
    pub fn bearer(&self) -> Option<&str> {
        self.header("authorization")?.strip_prefix("Bearer ")
    }

    /// The body as a posted form.
    pub fn form(&self) -> HashMap<String, String> {
        url::form_urlencoded::parse(&self.body).into_owned().collect()
    }

    /// `GET /v1/me/tracks?limit=50&offset=0`, for comparing whole requests.
    pub fn line(&self) -> String {
        let query: Vec<String> = self.query.iter().map(|(key, value)| format!("{key}={value}")).collect();
        if query.is_empty() { format!("{} {}", self.method, self.path) } else { format!("{} {}?{}", self.method, self.path, query.join("&")) }
    }
}

/// What the server answers.
#[derive(Clone, Debug)]
pub struct Reply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Reply {
    pub fn json(body: impl Into<String>) -> Reply {
        Reply { status: 200, headers: vec![("Content-Type".into(), "application/json".into())], body: body.into() }
    }

    pub fn status(status: u16, body: impl Into<String>) -> Reply {
        Reply { status, headers: Vec::new(), body: body.into() }
    }

    /// An error as Spotify words it.
    pub fn error(status: u16, message: &str) -> Reply {
        Reply::status(status, format!(r#"{{"error":{{"status":{status},"message":"{message}"}}}}"#))
    }

    pub fn empty() -> Reply {
        Reply::status(204, "")
    }

    pub fn header(mut self, name: &str, value: &str) -> Reply {
        self.headers.push((name.into(), value.into()));
        self
    }
}

type Handler = dyn Fn(&Request) -> Reply + Send + Sync;

/// An HTTP server on a port of the system's choosing. One request a
/// connection, each on a thread of its own, so slow answers overlap as they
/// would at Spotify.
pub struct Server {
    port: u16,
    requests: Arc<Mutex<Vec<Request>>>,
    stop: Arc<AtomicBool>,
}

impl Server {
    pub fn start(handler: impl Fn(&Request) -> Reply + Send + Sync + 'static) -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a free loopback port");
        let port = listener.local_addr().unwrap().port();
        let handler: Arc<Handler> = Arc::new(handler);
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
        Server { port, requests, stop }
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn endpoints(&self) -> Endpoints {
        Endpoints::local(self.port)
    }

    /// Every request so far, in the order they arrived.
    pub fn requests(&self) -> Vec<Request> {
        self.requests.lock().unwrap().clone()
    }

    /// The requests to a path.
    pub fn to(&self, path: &str) -> Vec<Request> {
        self.requests().into_iter().filter(|request| request.path == path).collect()
    }

    /// The API requests (not the token ones) as lines, in arrival order.
    pub fn lines(&self) -> Vec<String> {
        self.requests().iter().filter(|request| request.path != "/api/token").map(Request::line).collect()
    }

    pub fn forget(&self) {
        self.requests.lock().unwrap().clear();
    }
}

impl Drop for Server {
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
    let mut headers = Vec::new();
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header).unwrap_or(0) == 0 || header == "\r\n" {
            break;
        }
        if let Some((name, value)) = header.split_once(':') {
            headers.push((name.trim().to_lowercase(), value.trim().to_owned()));
        }
    }
    let length = headers.iter().find(|(name, _)| name == "content-length").and_then(|(_, value)| value.parse().ok()).unwrap_or(0);
    let mut body = vec![0; length];
    if reader.read_exact(&mut body).is_err() {
        return;
    }
    let request = Request {
        method: method.to_owned(),
        // As sent, so a test sees what was escaped.
        path: path.to_owned(),
        query: url::form_urlencoded::parse(query.as_bytes()).into_owned().collect(),
        headers,
        body,
    };
    log.lock().unwrap().push(request.clone());
    let reply = handler(&request);
    let mut head = format!("HTTP/1.1 {} Test\r\nContent-Length: {}\r\nConnection: close\r\n", reply.status, reply.body.len());
    for (name, value) in &reply.headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    let mut stream = &stream;
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(reply.body.as_bytes());
}

/// Counts the tokens handed out: the first is `access-1`, the next `access-2`.
#[derive(Default)]
pub struct TokenDesk {
    issued: AtomicUsize,
}

impl TokenDesk {
    pub fn issued(&self) -> usize {
        self.issued.load(Ordering::SeqCst)
    }

    /// A token answer as Spotify's, good for an hour.
    pub fn issue(&self) -> Reply {
        let number = self.issued.fetch_add(1, Ordering::SeqCst) + 1;
        Reply::json(format!(r#"{{"access_token":"access-{number}","token_type":"Bearer","expires_in":3600}}"#))
    }
}

/// The stand-in with a working token endpoint; `api` answers everything else.
pub fn spotify(api: impl Fn(&Request) -> Reply + Send + Sync + 'static) -> (Server, Arc<TokenDesk>) {
    let desk = Arc::new(TokenDesk::default());
    let tokens = desk.clone();
    let server = Server::start(move |request| if request.path == "/api/token" { tokens.issue() } else { api(request) });
    (server, desk)
}

pub fn grant() -> Grant {
    Grant { client_id: CLIENT_ID.into(), refresh_token: REFRESH_TOKEN.into(), scope: Some(LIBRARY_SCOPE.into()) }
}

/// A sign-in restored from an earlier run, as the app has it at launch.
pub fn restored(server: &Server) -> (Tokens, Arc<MemoryGrantStore>) {
    let store = Arc::new(MemoryGrantStore::holding(grant()));
    (Tokens::new(server.endpoints(), store.clone()), store)
}

/// The waits a client was asked to sit through, instead of sitting.
pub type Sleeps = Arc<Mutex<Vec<Duration>>>;

/// A signed-in client whose waits return at once and are written down.
pub fn client(server: &Server) -> (Client, Tokens, Sleeps) {
    let (tokens, _) = restored(server);
    let sleeps = Sleeps::default();
    let record = sleeps.clone();
    (Client::with_sleep(&tokens, move |wait| record.lock().unwrap().push(wait)), tokens, sleeps)
}

/// A browser for the redirect: one request, the whole answer.
pub fn browse(port: u16, target: &str) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("the redirect listener");
    stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    write!(stream, "GET {target} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUser-Agent: test\r\nAccept: text/html\r\n\r\n").unwrap();
    let mut answer = String::new();
    let _ = stream.read_to_string(&mut answer);
    answer
}

// MARK: Canned JSON, written from Spotify's documented shapes

/// A 22-character ID from a short name, so fixtures read easily.
pub fn id(name: &str) -> String {
    format!("{name:0>22}")
}

pub fn images() -> &'static str {
    r#"[{"url":"https://i.scdn.co/image/large","height":640,"width":640},{"url":"https://i.scdn.co/image/medium","height":300,"width":300},{"url":"https://i.scdn.co/image/small","height":64,"width":64}]"#
}

pub fn artist_ref(name: &str) -> String {
    let id = id(name);
    format!(
        r#"{{"external_urls":{{"spotify":"https://open.spotify.com/artist/{id}"}},"href":"https://api.spotify.com/v1/artists/{id}","id":"{id}","name":"{name}","type":"artist","uri":"spotify:artist:{id}"}}"#
    )
}

pub fn album_ref(name: &str, artist: &str) -> String {
    let id = id(name);
    format!(
        r#"{{"album_type":"album","total_tracks":12,"external_urls":{{"spotify":"https://open.spotify.com/album/{id}"}},"href":"https://api.spotify.com/v1/albums/{id}","id":"{id}","images":{},"name":"{name}","release_date":"2019-05-31","release_date_precision":"day","type":"album","uri":"spotify:album:{id}","artists":[{}]}}"#,
        images(),
        artist_ref(artist)
    )
}

/// A song as a list carries it, album and all.
pub fn track(name: &str, artist: &str, album: &str) -> String {
    let id = id(name);
    format!(
        r#"{{"album":{},"artists":[{}],"disc_number":1,"duration_ms":215000,"explicit":false,"external_ids":{{"isrc":"XX0000000000"}},"external_urls":{{"spotify":"https://open.spotify.com/track/{id}"}},"href":"https://api.spotify.com/v1/tracks/{id}","id":"{id}","is_local":false,"name":"{name}","track_number":3,"type":"track","uri":"spotify:track:{id}"}}"#,
        album_ref(album, artist),
        artist_ref(artist)
    )
}

/// A song as an album's own list carries it: without the album.
pub fn album_track(name: &str, artist: &str, number: u32) -> String {
    let id = id(name);
    format!(
        r#"{{"artists":[{}],"disc_number":1,"duration_ms":180000,"explicit":true,"id":"{id}","is_local":false,"name":"{name}","track_number":{number},"type":"track","uri":"spotify:track:{id}"}}"#,
        artist_ref(artist)
    )
}

pub fn artist(name: &str) -> String {
    let id = id(name);
    format!(r#"{{"genres":["french house","electro"],"href":"https://api.spotify.com/v1/artists/{id}","id":"{id}","images":{},"name":"{name}","type":"artist","uri":"spotify:artist:{id}"}}"#, images())
}

pub fn playlist(name: &str, owner: &str, count: u32) -> String {
    let id = id(name);
    format!(
        r#"{{"collaborative":false,"description":"Songs for <a href=\"spotify:user:{owner}\">{owner}</a> &amp; friends","href":"https://api.spotify.com/v1/playlists/{id}","id":"{id}","images":{},"name":"{name}","owner":{{"display_name":"{owner}","id":"{owner}","type":"user","uri":"spotify:user:{owner}"}},"public":false,"snapshot_id":"snapshot","items":{{"href":"https://api.spotify.com/v1/playlists/{id}/items","total":{count}}},"type":"playlist","uri":"spotify:playlist:{id}"}}"#,
        images()
    )
}

pub fn saved_track(name: &str, artist: &str, album: &str, added: &str) -> String {
    format!(r#"{{"added_at":"{added}","track":{}}}"#, track(name, artist, album))
}

pub fn played(name: &str, artist: &str, album: &str, context: Option<(&str, &str)>) -> String {
    let context = match context {
        Some((kind, uri)) => format!(r#"{{"type":"{kind}","href":"https://api.spotify.com/v1/x","external_urls":{{}},"uri":"{uri}"}}"#),
        None => "null".into(),
    };
    format!(r#"{{"track":{},"played_at":"2026-11-30T20:15:00.000Z","context":{context}}}"#, track(name, artist, album))
}

/// A paging object. `next` is only ever looked at for being there or not,
/// except where a test says otherwise.
pub fn page(items: &[String], total: usize, offset: usize, next: bool) -> String {
    let next = if next { r#""https://api.spotify.com/v1/next""# } else { "null" };
    format!(r#"{{"href":"https://api.spotify.com/v1/x","items":[{}],"limit":50,"next":{next},"offset":{offset},"previous":null,"total":{total}}}"#, items.join(","))
}

pub fn profile(id: &str, name: &str) -> String {
    format!(r#"{{"display_name":"{name}","href":"https://api.spotify.com/v1/users/{id}","id":"{id}","images":{},"type":"user","uri":"spotify:user:{id}"}}"#, images())
}

/// `offset` from a request, which every paged endpoint is asked with.
pub fn offset(request: &Request) -> usize {
    request.param("offset").and_then(|offset| offset.parse().ok()).unwrap_or(0)
}

/// Whether more than `limit` of something ran at once, for the handlers that
/// check how many requests are on the wire.
#[derive(Default)]
pub struct Meter {
    now: AtomicUsize,
    most: AtomicUsize,
}

impl Meter {
    /// Counts a request in for as long as it takes.
    pub fn hold(&self, time: Duration) {
        self.most.fetch_max(self.now.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
        std::thread::sleep(time);
        self.now.fetch_sub(1, Ordering::SeqCst);
    }

    pub fn most(&self) -> usize {
        self.most.load(Ordering::SeqCst)
    }
}

/// An album as `GET albums/{id}` answers: with a page of its songs.
pub fn album(name: &str, artist: &str, tracks: &[String], total: usize, next: bool) -> String {
    let id = id(name);
    format!(
        r#"{{"album_type":"album","total_tracks":{total},"href":"https://api.spotify.com/v1/albums/{id}","id":"{id}","images":{},"name":"{name}","release_date":"2013-05-17","release_date_precision":"day","type":"album","uri":"spotify:album:{id}","artists":[{}],"tracks":{},"copyrights":[{{"text":"(P) A Label","type":"P"}}],"label":"A Label"}}"#,
        images(),
        artist_ref(artist),
        page(tracks, total, 0, next)
    )
}

/// `count` items of a list of `total`, starting at the request's offset, as
/// a paged endpoint answers.
pub fn slice(request: &Request, total: usize, limit: usize, item: impl Fn(usize) -> String) -> Reply {
    let from = offset(request);
    let items: Vec<String> = (from..total.min(from + limit)).map(item).collect();
    Reply::json(page(&items, total, from, from + limit < total))
}
