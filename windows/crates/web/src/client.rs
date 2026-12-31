//! The Web API client: the port of Sources/Floe/API/WebAPI.swift and of the
//! `WebAPI` half of PlaybackAPI.swift, with the same paths, parameters, paging
//! and Development Mode workarounds.
//!
//! Every call blocks until Spotify has answered: call from `spawn_blocking`
//! (or any thread that isn't the interface's). A `Client` is `Send + Sync` and
//! cheap to clone, and any number of calls may run at once; no more than
//! six requests are on the wire at a time, the rest wait their turn.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use url::Url;

use crate::error::ApiError;
use crate::http::{Body, Method, describe, lock};
use crate::models::{Album, AlbumRef, Artist, FollowedArtists, Paging, PlayHistory, PlaylistItem, PlaylistRef, SavedAlbum, SavedTrack, SearchResults, Track, UserProfile};
use crate::playback::{ConnectDevice, PlaybackQueue, PlaybackStart};
use crate::tokens::Tokens;
use crate::tracks::TrackEntry;
use crate::wait::Wait;

/// The stretches Spotify ranks an account's top artists and songs over: about
/// the last four weeks, about the last six months, and about a year.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TopRange {
    Weeks,
    Months,
    Year,
}

impl TopRange {
    pub const ALL: [TopRange; 3] = [TopRange::Weeks, TopRange::Months, TopRange::Year];

    /// Spotify's `time_range`.
    pub const fn name(self) -> &'static str {
        match self {
            TopRange::Weeks => "short_term",
            TopRange::Months => "medium_term",
            TopRange::Year => "long_term",
        }
    }
}

/// An artist's best-known songs, gathered from search a few pages at a time.
/// Development Mode refuses an artist's top tracks (403); what search ranks
/// first for `artist:"<name>"` is the nearest thing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PopularSongs {
    tracks: Vec<Track>,
    next_offset: usize,
    has_more: bool,
    names: std::collections::HashSet<String>,
}

impl Default for PopularSongs {
    fn default() -> PopularSongs {
        PopularSongs { tracks: Vec::new(), next_offset: 0, has_more: true, names: Default::default() }
    }
}

impl PopularSongs {
    /// Development Mode's largest search page.
    pub const PAGE_SIZE: usize = 10;
    /// The list stops here: further down, search's ranking is mostly noise.
    pub const MOST: usize = 50;
    /// An artist's page shows this many at first, as Spotify does, so the
    /// albums stay on the first screen.
    pub const FIRST_SHOWN: usize = 5;

    pub fn new() -> PopularSongs {
        PopularSongs::default()
    }

    pub fn tracks(&self) -> &[Track] {
        &self.tracks
    }

    /// The search offset the next load starts at.
    pub fn next_offset(&self) -> usize {
        self.next_offset
    }

    /// False once a load brought nothing new, or the list is full.
    pub fn has_more(&self) -> bool {
        self.has_more
    }

    /// Appends what's new. The same song from an album and from its deluxe
    /// edition has two URIs, so a name counts once.
    pub fn add(&mut self, found: Vec<Track>, pages: usize) {
        let before = self.tracks.len();
        for track in found {
            if self.tracks.len() < Self::MOST && self.names.insert(track.name.to_lowercase()) {
                self.tracks.push(track);
            }
        }
        self.next_offset += pages * Self::PAGE_SIZE;
        self.has_more = self.tracks.len() > before && self.tracks.len() < Self::MOST;
    }
}

/// An album's page: the album and all of its songs, each with the album
/// attached (album tracks come without it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AlbumPage {
    pub album: Album,
    pub entries: Vec<TrackEntry>,
}

impl AlbumPage {
    /// The songs' running time together, for the header.
    pub fn total_ms(&self) -> u64 {
        self.entries.iter().map(|entry| u64::from(entry.track.duration_ms)).sum()
    }
}

/// An artist's page, whole, so Discography doesn't appear and then move down
/// to make room for the songs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArtistPage {
    pub artist: Artist,
    /// Empty when the search for them failed: the page is then header and albums.
    pub popular: PopularSongs,
    /// Albums and singles, thirty at most. Empty when they couldn't be had.
    pub albums: Vec<AlbumRef>,
}

/// One page's items, or why it couldn't be had.
type Fetched<T> = Result<Vec<T>, ApiError>;

/// Requests in flight for one list; Spotify rate-limits bursts.
const PAGES_AT_ONCE: usize = 4;
/// The library endpoints take this many URIs a call.
const URIS_AT_ONCE: usize = 40;
/// A playlist's songs are added or removed this many a call.
const ITEMS_AT_ONCE: usize = 100;
/// A wait Spotify asks for is sat through when it is this short.
const LONGEST_WAIT: f64 = 15.0;
/// How often what may be dropped looks meanwhile whether it has been.
const LOOKS_UP: Duration = Duration::from_millis(200);

/// Spotify's answers as they came, for an app that shows a page before Spotify has said a word
/// of it. What is kept, where and for how long is the app's own. An address is all of what was
/// asked, search words and playlist IDs with it, and never holds a token.
pub trait Shelf: Send + Sync {
    /// What Spotify last answered at `address`, however long ago.
    fn last(&self, address: &str) -> Option<Vec<u8>>;
    /// The same if it is as good as a new answer. Spotify isn't asked then.
    fn good(&self, address: &str) -> Option<Vec<u8>>;
    /// Called on the thread that asked, before it has its answer.
    fn keep(&self, address: &str, answer: Vec<u8>);
}

struct Inner {
    tokens: Tokens,
    base: Url,
    /// Spotify asked for a wait too long to sit through; nothing is sent until then.
    paused: Mutex<Option<Wait>>,
    sleep: Arc<dyn Fn(Duration) + Send + Sync>,
    shelf: Option<Arc<dyn Shelf>>,
    /// It answers from the shelf alone.
    recalls: bool,
}

/// Spotify's Web API, authorised by a `Tokens`.
#[derive(Clone)]
pub struct Client {
    inner: Arc<Inner>,
}

impl Client {
    pub fn new(tokens: &Tokens) -> Client {
        Client::with_sleep(tokens, std::thread::sleep)
    }

    /// As `new`, with the waiting Spotify asks for after a 429 done by
    /// `sleep`: a test passes one that returns at once, an app may pass one
    /// that gives up when the app is closing.
    pub fn with_sleep(tokens: &Tokens, sleep: impl Fn(Duration) + Send + Sync + 'static) -> Client {
        Client {
            inner: Arc::new(Inner {
                tokens: tokens.clone(),
                base: tokens.endpoints().api.clone(),
                paused: Mutex::new(None),
                sleep: Arc::new(sleep),
                shelf: None,
                recalls: false,
            }),
        }
    }

    fn beside(&self, shelf: Option<Arc<dyn Shelf>>, recalls: bool) -> Client {
        let Inner { tokens, base, sleep, .. } = &*self.inner;
        Client { inner: Arc::new(Inner { tokens: tokens.clone(), base: base.clone(), paused: Mutex::new(None), sleep: sleep.clone(), shelf, recalls }) }
    }

    /// The same with what Spotify answers put on `shelf`, and taken from there where that will do.
    pub fn keeping(&self, shelf: Arc<dyn Shelf>) -> Client {
        self.beside(Some(shelf), false)
    }

    /// Another client on this sign-in and this shelf, with a wait of its own. One that Spotify
    /// has told to wait sends nothing until then, whatever it is asked.
    pub fn apart(&self) -> Client {
        self.beside(self.inner.shelf.clone(), self.inner.recalls)
    }

    /// One that knows what is on the shelf and nothing else: it sends nothing, and what isn't
    /// there fails. For something to show until Spotify has answered. None without a shelf.
    pub fn recalling(&self) -> Option<Client> {
        self.inner.shelf.clone().map(|shelf| self.beside(Some(shelf), true))
    }

    /// The sign-in this client uses.
    pub fn tokens(&self) -> &Tokens {
        &self.inner.tokens
    }

    // MARK: Requests

    fn url(&self, path: &[&str], query: &[(&str, &str)]) -> Url {
        let mut url = self.inner.base.clone();
        // Segment by segment, so an ID with a slash or `..` in it stays one
        // segment and can't reach another endpoint.
        if let Ok(mut segments) = url.path_segments_mut() {
            segments.pop_if_empty().extend(path);
        }
        if !query.is_empty() {
            // In the order of the keys, as the Mac sends them.
            let mut query = query.to_vec();
            query.sort_by_key(|(key, _)| *key);
            url.query_pairs_mut().extend_pairs(query);
        }
        url
    }

    /// A paging object's `next`, which is only followed back to the API it
    /// came from: the request carries the token.
    fn next_url(&self, next: &str) -> Result<Url, ApiError> {
        let url = Url::parse(next).map_err(|_| ApiError::Decode("a next page that isn't an address".into()))?;
        let base = &self.inner.base;
        if url.origin() != base.origin() || !url.path().starts_with(base.path()) {
            return Err(ApiError::Decode("a next page outside the Web API".into()));
        }
        Ok(url)
    }

    fn get<T: DeserializeOwned>(&self, path: &[&str], query: &[(&str, &str)]) -> Result<T, ApiError> {
        self.get_url(&self.url(path, query))
    }

    fn get_url<T: DeserializeOwned>(&self, url: &Url) -> Result<T, ApiError> {
        self.get_while(None, url)
    }

    fn get_while<T: DeserializeOwned>(&self, wanted: Option<&dyn Fn() -> bool>, url: &Url) -> Result<T, ApiError> {
        let Inner { shelf, recalls, .. } = &*self.inner;
        if let Some(shelf) = shelf {
            let kept = if *recalls { shelf.last(url.as_str()) } else { shelf.good(url.as_str()) };
            // One that can't be read, as another version may have kept it, counts as none.
            if let Some(answer) = kept.and_then(|kept| serde_json::from_slice(&kept).ok()) {
                return Ok(answer);
            }
        }
        if *recalls {
            return Err(ApiError::Network("nothing kept".into()));
        }
        let bytes = self.send_while(wanted, Method::Get, url, Body::Empty)?;
        let answer = serde_json::from_slice(&bytes).map_err(|error| ApiError::Decode(error.to_string()))?;
        if let Some(shelf) = shelf {
            shelf.keep(url.as_str(), bytes);
        }
        Ok(answer)
    }

    /// One request, authorised, tried again where trying again helps:
    /// - a 401 gets one more go with a fresh token, and a second 401 means the
    ///   sign-in is over;
    /// - a 429 is waited out twice when Spotify asks for 15 s or less (2 s when
    ///   it doesn't say), and reported at once when it asks for more.
    fn send(&self, method: Method, url: &Url, body: Body<'_>) -> Result<Vec<u8>, ApiError> {
        self.send_while(None, method, url, body)
    }

    /// `send` for what may be dropped meanwhile, as `wanted` says: Spotify isn't asked for it any more then.
    fn send_while(&self, wanted: Option<&dyn Fn() -> bool>, method: Method, url: &Url, body: Body<'_>) -> Result<Vec<u8>, ApiError> {
        let dropped = || wanted.is_some_and(|wanted| !wanted());
        let tokens = &self.inner.tokens;
        let (mut refreshed, mut waits) = (false, 0);
        loop {
            if dropped() {
                return Err(ApiError::Cancelled);
            }
            self.wait_out_pause()?;
            let token = tokens.access_token()?;
            let reply = tokens.http().call(method, url.as_str(), &token, body).map_err(|error| ApiError::Network(describe(&error)))?;
            match reply.status {
                200..=299 => return Ok(reply.body),
                401 if !refreshed => {
                    refreshed = true;
                    tokens.invalidate(&token);
                }
                401 => {
                    tokens.report_authorization_expired();
                    return Err(ApiError::NotAuthorized);
                }
                429 if waits < 2 => {
                    let retry_after = reply.retry_after.unwrap_or(2.0);
                    if retry_after > LONGEST_WAIT {
                        *lock(&self.inner.paused) = Some(Wait::new(Duration::from_secs_f64(retry_after.min(86_400.0))));
                        return Err(ApiError::RateLimited { retry_after });
                    }
                    // The path only: a search's words are in the query.
                    log::info!("429 on {}; retrying in {retry_after} s", url.path());
                    let mut left = Duration::from_secs_f64(retry_after);
                    let step = if wanted.is_some() { LOOKS_UP } else { left };
                    while !left.is_zero() && !dropped() {
                        (self.inner.sleep)(step.min(left));
                        left = left.saturating_sub(step);
                    }
                    waits += 1;
                }
                429 => return Err(ApiError::RateLimited { retry_after: 0.0 }),
                status => return Err(ApiError::Http { status, message: message(&reply.body) }),
            }
        }
    }

    /// While Spotify has asked for a long wait, a call fails without being
    /// sent: every request sent in that time would only be refused again.
    fn wait_out_pause(&self) -> Result<(), ApiError> {
        match lock(&self.inner.paused).and_then(|wait| wait.left()) {
            Some(left) => Err(ApiError::RateLimited { retry_after: left.as_secs_f64() }),
            None => Ok(()),
        }
    }

    /// Every page, or pages until `most` items. The first page's `total` says
    /// which offsets remain, so those are asked for together (a few at a
    /// time): 300 playlists cost two round trips instead of six.
    fn all<T: DeserializeOwned + Send>(&self, path: &[&str], query: &[(&str, &str)], most: usize) -> Result<Vec<T>, ApiError> {
        let first: Paging<T> = self.get(path, query)?;
        if first.next.is_none() || first.items.len() >= most {
            return Ok(first.items);
        }
        let limit = query.iter().find(|(key, _)| *key == "limit").and_then(|(_, limit)| limit.parse::<usize>().ok()).filter(|limit| *limit > 0);
        let (Some(limit), Some(total)) = (limit, first.total) else { return self.following(first, most) };
        let offsets: Vec<usize> = (limit..(total as usize).min(most)).step_by(limit).collect();
        let pages = self.pages::<T>(path, query, &offsets)?;
        let mut items = first.items;
        items.extend(pages.into_iter().flatten());
        Ok(items)
    }

    /// The pages at `offsets`, in that order, `PAGES_AT_ONCE` on the wire.
    /// The calling thread fetches too, so one page more costs no thread.
    fn pages<T: DeserializeOwned + Send>(&self, path: &[&str], query: &[(&str, &str)], offsets: &[usize]) -> Result<Vec<Vec<T>>, ApiError> {
        let slots: Vec<Mutex<Option<Fetched<T>>>> = offsets.iter().map(|_| Mutex::new(None)).collect();
        let (next, failed) = (AtomicUsize::new(0), AtomicBool::new(false));
        let work = || {
            while !failed.load(Ordering::Acquire) {
                let index = next.fetch_add(1, Ordering::AcqRel);
                let Some(offset) = offsets.get(index) else { break };
                let offset = offset.to_string();
                let mut query = query.to_vec();
                query.retain(|(key, _)| *key != "offset");
                query.push(("offset", &offset));
                let page = self.get::<Paging<T>>(path, &query).map(|page| page.items);
                if page.is_err() {
                    failed.store(true, Ordering::Release);
                }
                *lock(&slots[index]) = Some(page);
            }
        };
        std::thread::scope(|scope| {
            for _ in 1..offsets.len().min(PAGES_AT_ONCE) {
                // A thread that can't be had is only a slower list.
                let _ = std::thread::Builder::new().name("tint-web-pages".into()).spawn_scoped(scope, work);
            }
            work();
        });
        let mut pages = Vec::with_capacity(slots.len());
        let mut failure = None;
        for slot in slots {
            match slot.into_inner().unwrap_or_else(std::sync::PoisonError::into_inner) {
                Some(Ok(page)) => pages.push(page),
                Some(Err(error)) => failure = failure.or(Some(error)),
                // Not asked for, because another page had failed by then.
                None => {}
            }
        }
        match failure {
            Some(error) => Err(error),
            None => Ok(pages),
        }
    }

    /// Follows `next` links one by one, for lists that don't say their size.
    fn following<T: DeserializeOwned>(&self, mut page: Paging<T>, most: usize) -> Result<Vec<T>, ApiError> {
        let mut items = Vec::new();
        loop {
            let next = page.next.as_deref().map(|next| self.next_url(next)).transpose()?;
            let ends = page.next_offset().is_none();
            items.append(&mut page.items);
            let Some(next) = next.filter(|_| !ends && items.len() < most) else { return Ok(items) };
            page = self.get_url(&next)?;
        }
    }

    // MARK: Endpoints

    /// The account. `GET me`
    pub fn me(&self) -> Result<UserProfile, ApiError> {
        self.get(&["me"], &[])
    }

    /// Every playlist in the account's library. `GET me/playlists?limit=50`, all pages
    pub fn my_playlists(&self) -> Result<Vec<PlaylistRef>, ApiError> {
        self.all(&["me", "playlists"], &[("limit", "50")], usize::MAX)
    }

    /// A playlist's header. Spotify-made playlists answer 404 to Development
    /// Mode apps. `GET playlists/{id}?fields=…`
    pub fn playlist(&self, id: &str) -> Result<PlaylistRef, ApiError> {
        let fields = "id,uri,name,description,images,owner(id,display_name),collaborative,items(total),tracks(total)";
        self.get(&["playlists", id], &[("fields", fields)])
    }

    /// One page of a playlist's songs, a hundred at most. Development Mode
    /// only returns these for playlists the account owns or collaborates on.
    /// `GET playlists/{id}/items?limit=100&offset=…&additional_types=track`
    pub fn playlist_items(&self, id: &str, offset: usize) -> Result<Paging<PlaylistItem>, ApiError> {
        self.get(&["playlists", id, "items"], &[("limit", "100"), ("offset", &offset.to_string()), ("additional_types", "track")])
    }

    /// One page of Liked Songs, fifty at most, newest first. `GET me/tracks?limit=50&offset=…`
    pub fn saved_tracks(&self, offset: usize) -> Result<Paging<SavedTrack>, ApiError> {
        self.get(&["me", "tracks"], &[("limit", "50"), ("offset", &offset.to_string())])
    }

    /// Every saved album, newest first; an album is about 1 KB here.
    /// `GET me/albums?limit=50`, all pages
    pub fn saved_albums(&self) -> Result<Vec<SavedAlbum>, ApiError> {
        self.all(&["me", "albums"], &[("limit", "50")], usize::MAX)
    }

    /// The album saved last and how many there are, by which a list that has changed is told
    /// without asking for all of it. `GET me/albums?limit=1`
    pub fn newest_saved_album(&self) -> Result<Paging<SavedAlbum>, ApiError> {
        self.get(&["me", "albums"], &[("limit", "1")])
    }

    /// The last fifty songs played, newest first. `GET me/player/recently-played?limit=50`
    pub fn recently_played(&self) -> Result<Vec<PlayHistory>, ApiError> {
        let page: Paging<PlayHistory> = self.get(&["me", "player", "recently-played"], &[("limit", "50")])?;
        Ok(page.items)
    }

    /// Home's top artists: more than the shelf shows, so it stays full when
    /// the listener hides some. `GET me/top/artists?limit=30&time_range=short_term`
    pub fn top_artists(&self) -> Result<Vec<Artist>, ApiError> {
        self.top_artists_over(TopRange::Weeks, 30)
    }

    /// The account's top artists over a stretch, as Spotify ranks them; fifty
    /// is the most a call gives. `GET me/top/artists?limit=…&time_range=…`
    pub fn top_artists_over(&self, range: TopRange, limit: usize) -> Result<Vec<Artist>, ApiError> {
        let page: Paging<Artist> = self.get(&["me", "top", "artists"], &[("limit", &limit.to_string()), ("time_range", range.name())])?;
        Ok(page.items)
    }

    /// The account's top songs over a stretch. `GET me/top/tracks?limit=…&time_range=…`
    pub fn top_tracks_over(&self, range: TopRange, limit: usize) -> Result<Vec<Track>, ApiError> {
        let page: Paging<Track> = self.get(&["me", "top", "tracks"], &[("limit", &limit.to_string()), ("time_range", range.name())])?;
        Ok(page.items)
    }

    /// How many of each kind a search asks for: Development Mode caps `limit` at 10.
    pub(crate) const SEARCH_PAGE: usize = 10;

    /// Songs, artists, albums and playlists for a query, `SEARCH_PAGE` of each at most.
    /// `GET search?q=…&type=track,artist,album,playlist&limit=10&offset=…`
    pub fn search(&self, text: &str, offset: usize) -> Result<SearchResults, ApiError> {
        self.get(&["search"], &[("q", text), ("type", "track,artist,album,playlist"), ("limit", &Client::SEARCH_PAGE.to_string()), ("offset", &offset.to_string())])
    }

    /// An album with the first fifty of its songs. `GET albums/{id}`
    pub fn album(&self, id: &str) -> Result<Album, ApiError> {
        self.get(&["albums", id], &[])
    }

    /// A further page of an album's songs. `GET albums/{id}/tracks?limit=50&offset=…`
    pub fn album_tracks(&self, id: &str, offset: usize) -> Result<Paging<Track>, ApiError> {
        self.get(&["albums", id, "tracks"], &[("limit", "50"), ("offset", &offset.to_string())])
    }

    /// One song, with its album. `GET tracks/{id}`
    pub fn track(&self, id: &str) -> Result<Track, ApiError> {
        self.get(&["tracks", id], &[])
    }

    /// An artist's name, portrait and genres. `GET artists/{id}`
    pub fn artist(&self, id: &str) -> Result<Artist, ApiError> {
        self.get(&["artists", id], &[])
    }

    /// These artists by ID, fifty at most, in the order asked. One that Spotify has no longer is
    /// left out. Development Mode refused this from February 2026 until it became the Personal
    /// tier that December. `GET artists?ids=…`
    pub fn artists(&self, ids: &[String]) -> Result<Vec<Artist>, ApiError> {
        #[derive(Deserialize)]
        struct Found {
            #[serde(deserialize_with = "crate::models::lenient_list")]
            artists: Vec<Artist>,
        }
        Ok(self.get::<Found>(&["artists"], &[("ids", &ids.join(","))])?.artists)
    }

    /// An artist's songs as search ranks them, which is roughly by popularity.
    /// Asked for ten, search answers with about five of them, and its `next`
    /// and `total` claim there's nothing further when there is (checked
    /// 2026-11-27), so `PopularSongs` pages by offset until nothing new comes.
    /// Songs by namesakes are dropped.
    /// `GET search?q=artist:"<name>"&type=track&limit=10&offset=…`
    pub fn songs_by(&self, artist: &Artist, offset: usize) -> Result<Vec<Track>, ApiError> {
        let query = format!("artist:\"{}\"", artist.name.replace('"', " "));
        let limit = PopularSongs::PAGE_SIZE.to_string();
        let found: SearchResults = self.get(&["search"], &[("q", &query), ("type", "track"), ("limit", &limit), ("offset", &offset.to_string())])?;
        let mut tracks = found.tracks.map(|page| page.items).unwrap_or_default();
        tracks.retain(|track| track.artists.iter().any(|credit| credit.id.as_deref() == Some(&artist.id) || (credit.id.is_none() && credit.name == artist.name)));
        Ok(tracks)
    }

    /// The next songs for an artist's Popular list: two pages asked for
    /// together. Both must answer, or the list stays as it was.
    pub fn more_popular(&self, songs: &PopularSongs, artist: &Artist) -> Result<PopularSongs, ApiError> {
        let offset = songs.next_offset();
        let (first, second) = std::thread::scope(|scope| {
            let second = std::thread::Builder::new().spawn_scoped(scope, || self.songs_by(artist, offset + PopularSongs::PAGE_SIZE));
            let first = self.songs_by(artist, offset);
            let second = match second {
                Ok(thread) => thread.join().unwrap_or_else(|_| Err(ApiError::Network("request failed".into()))),
                Err(_) => self.songs_by(artist, offset + PopularSongs::PAGE_SIZE),
            };
            (first, second)
        });
        let mut found = first?;
        found.extend(second?);
        let mut songs = songs.clone();
        songs.add(found, 2);
        Ok(songs)
    }

    /// An artist's albums and singles, thirty at most; Development Mode gives
    /// ten a request. `GET artists/{id}/albums?include_groups=album,single&limit=10`, three pages
    pub fn artist_albums(&self, id: &str) -> Result<Vec<AlbumRef>, ApiError> {
        self.all(&["artists", id, "albums"], &[("include_groups", "album,single"), ("limit", "10")], 30)
    }

    /// Ten releases of one kind that an artist put out, the newest first, from the place
    /// `offset` on. `group` is Spotify's `album`, `single` or `compilation`: asked for together,
    /// every album comes before the first single.
    /// `GET artists/{id}/albums?include_groups=…&limit=10&offset=…`
    pub fn artist_releases(&self, id: &str, group: &str, offset: usize) -> Result<Paging<AlbumRef>, ApiError> {
        self.get(&["artists", id, "albums"], &[("include_groups", group), ("limit", "10"), ("offset", &offset.to_string())])
    }

    /// One page of the artists the account follows, fifty at most, from the one after the artist
    /// whose ID is `after` on. Spotify pages these by artist and not by offset, so a page can't be
    /// asked for before the one in front of it has come.
    /// `GET me/following?after=…&limit=50&type=artist`
    pub fn followed_artists(&self, after: Option<&str>) -> Result<FollowedArtists, ApiError> {
        let mut query = vec![("type", "artist"), ("limit", "50")];
        query.extend(after.map(|after| ("after", after)));
        self.get(&["me", "following"], &query)
    }

    /// Whether the sign-in may follow artists. Without it `save_to_library` and
    /// `remove_from_library` answer 403 to an artist; sign in again with `Access::Everything`.
    pub fn has_following_permission(&self) -> bool {
        self.inner.tokens.has_following()
    }

    /// Which of these URIs are in the library, in the order asked.
    /// `GET me/library/contains?uris=…`, forty a call
    pub fn library_contains(&self, uris: &[String]) -> Result<Vec<(String, bool)>, ApiError> {
        let mut result = Vec::with_capacity(uris.len());
        for chunk in uris.chunks(URIS_AT_ONCE) {
            let flags: Vec<bool> = self.get(&["me", "library", "contains"], &[("uris", &chunk.join(","))])?;
            result.extend(chunk.iter().cloned().zip(flags));
        }
        Ok(result)
    }

    /// Likes songs (or saves albums, or follows artists). `PUT me/library?uris=…`
    pub fn save_to_library(&self, uris: &[String]) -> Result<(), ApiError> {
        self.send(Method::Put, &self.url(&["me", "library"], &[("uris", &uris.join(","))]), Body::Empty).map(drop)
    }

    /// Takes them out again. `DELETE me/library?uris=…`
    pub fn remove_from_library(&self, uris: &[String]) -> Result<(), ApiError> {
        self.send(Method::Delete, &self.url(&["me", "library"], &[("uris", &uris.join(","))]), Body::Empty).map(drop)
    }

    // MARK: Editing playlists

    /// Whether the sign-in may change playlists. Without it the calls below
    /// answer 403; sign in again with `Access::LibraryAndEditing`.
    pub fn has_editing_permission(&self) -> bool {
        self.inner.tokens.has_playlist_editing()
    }

    /// Every song URI in a playlist, in order, for knowing which playlists
    /// hold a song. Development Mode lists only the account's own and
    /// collaborative playlists. `GET playlists/{id}/items`, all pages
    pub fn playlist_uris(&self, id: &str) -> Result<Vec<String>, ApiError> {
        // Spotify's own `next` links are followed: they carry whatever page
        // size it settled on, and count the null entries `items` leaves out.
        let first = self.playlist_items(id, 0)?;
        let items = self.following(first, usize::MAX)?;
        Ok(items.into_iter().filter_map(|item| item.track).map(|track| track.uri).collect())
    }

    /// How many songs Liked Songs has. `GET me/tracks?limit=1`
    pub fn liked_count(&self) -> Result<Option<u32>, ApiError> {
        let page: Paging<SavedTrack> = self.get(&["me", "tracks"], &[("limit", "1")])?;
        Ok(page.total)
    }

    /// Adds songs to a playlist, at its end or at `position`, a hundred a
    /// call. Returns the playlist's new snapshot. `POST playlists/{id}/items`
    pub fn add_to_playlist(&self, id: &str, uris: &[String], position: Option<usize>) -> Result<String, ApiError> {
        let mut snapshot = String::new();
        for (index, chunk) in uris.chunks(ITEMS_AT_ONCE).enumerate() {
            let mut body = serde_json::json!({ "uris": chunk });
            if let Some(position) = position {
                body["position"] = serde_json::json!(position + index * ITEMS_AT_ONCE);
            }
            snapshot = self.edit(Method::Post, id, &body)?;
        }
        Ok(snapshot)
    }

    /// Takes songs out of a playlist: every place each one stands, as
    /// Spotify does it by URI. Returns the new snapshot.
    /// `DELETE playlists/{id}/items` with `{ items: [{ uri }], snapshot_id }`
    pub fn remove_from_playlist(&self, id: &str, uris: &[String], snapshot: Option<&str>) -> Result<String, ApiError> {
        let mut snapshot = snapshot.map(str::to_owned);
        for chunk in uris.chunks(ITEMS_AT_ONCE) {
            let items: Vec<serde_json::Value> = chunk.iter().map(|uri| serde_json::json!({ "uri": uri })).collect();
            let mut body = serde_json::json!({ "items": items });
            if let Some(snapshot) = &snapshot {
                body["snapshot_id"] = serde_json::json!(snapshot);
            }
            snapshot = Some(self.edit(Method::Delete, id, &body)?);
        }
        Ok(snapshot.unwrap_or_default())
    }

    /// Moves one song: the one at `range_start` goes before the one that is at
    /// `insert_before` now (the list's length for its end). Returns the new
    /// snapshot. `PUT playlists/{id}/items` with `{ range_start, insert_before, range_length: 1, snapshot_id }`
    pub fn reorder_playlist(&self, id: &str, range_start: usize, insert_before: usize, snapshot: Option<&str>) -> Result<String, ApiError> {
        let mut body = serde_json::json!({ "range_start": range_start, "insert_before": insert_before, "range_length": 1 });
        if let Some(snapshot) = snapshot {
            body["snapshot_id"] = serde_json::json!(snapshot);
        }
        self.edit(Method::Put, id, &body)
    }

    /// Makes a playlist in the account. `POST me/playlists` with `{ name, description }`. Told of no
    /// description, Spotify writes "null" under the playlist's name.
    pub fn create_playlist(&self, name: &str) -> Result<PlaylistRef, ApiError> {
        let body = serde_json::json!({ "name": name, "description": "" }).to_string();
        let bytes = self.send(Method::Post, &self.url(&["me", "playlists"], &[]), Body::Json(body.as_bytes()))?;
        serde_json::from_slice(&bytes).map_err(|error| ApiError::Decode(error.to_string()))
    }

    /// Gives a playlist of the account's own another name. `PUT playlists/{id}` with `{ name }`: what isn't
    /// named stays as it is.
    pub fn rename_playlist(&self, id: &str, name: &str) -> Result<(), ApiError> {
        let body = serde_json::json!({ "name": name }).to_string();
        self.send(Method::Put, &self.url(&["playlists", id], &[]), Body::Json(body.as_bytes())).map(drop)
    }

    pub fn upload_playlist_cover(&self, id: &str, jpeg: &[u8]) -> Result<(), ApiError> {
        let body = STANDARD.encode(jpeg);
        self.send(Method::Put, &self.url(&["playlists", id, "images"], &[]), Body::Jpeg(body.as_bytes())).map(drop)
    }

    /// One change to a playlist's songs; Spotify answers with the new snapshot.
    fn edit(&self, method: Method, id: &str, body: &serde_json::Value) -> Result<String, ApiError> {
        #[derive(Deserialize)]
        struct Snapshot {
            snapshot_id: String,
        }
        let body = body.to_string();
        let bytes = self.send(method, &self.url(&["playlists", id, "items"], &[]), Body::Json(body.as_bytes()))?;
        serde_json::from_slice::<Snapshot>(&bytes).map(|answer| answer.snapshot_id).map_err(|error| ApiError::Decode(error.to_string()))
    }

    // MARK: Queue and devices (the Mac's `PlaybackAPI`)

    /// Whether the sign-in covers the queue and the devices. Without it the
    /// four calls below answer 401 or 403; sign in again with
    /// `Access::LibraryAndPlayback`.
    pub fn has_playback_permission(&self) -> bool {
        self.inner.tokens.has_playback_controls()
    }

    /// What is playing and what comes next, on whichever device. `GET me/player/queue`
    pub fn playback_queue(&self) -> Result<PlaybackQueue, ApiError> {
        self.get(&["me", "player", "queue"], &[])
    }

    /// The account's Connect devices. `GET me/player/devices`
    pub fn playback_devices(&self) -> Result<Vec<ConnectDevice>, ApiError> {
        self.playback_devices_while(&|| true)
    }

    /// The same for a start that a newer one may take the place of while Spotify has it wait.
    pub fn playback_devices_while(&self, wanted: &dyn Fn() -> bool) -> Result<Vec<ConnectDevice>, ApiError> {
        #[derive(Deserialize)]
        struct Devices {
            #[serde(deserialize_with = "crate::models::lossy_list")]
            devices: Vec<ConnectDevice>,
        }
        Ok(self.get_while::<Devices>(Some(wanted), &self.url(&["me", "player", "devices"], &[]))?.devices)
    }

    /// Moves playback to a device without starting it. `PUT me/player`
    pub fn transfer(&self, device_id: &str) -> Result<(), ApiError> {
        let body = serde_json::json!({ "device_ids": [device_id], "play": false }).to_string();
        self.send(Method::Put, &self.url(&["me", "player"], &[]), Body::Json(body.as_bytes())).map(drop)
    }

    /// Starts a context or a list of songs on a device. `PUT me/player/play?device_id=…`
    pub fn start_playback(&self, playback: &PlaybackStart, device_id: &str) -> Result<(), ApiError> {
        self.start_playback_while(&|| true, playback, device_id)
    }

    /// The same for a start that a newer one may take the place of while Spotify has it wait.
    pub fn start_playback_while(&self, wanted: &dyn Fn() -> bool, playback: &PlaybackStart, device_id: &str) -> Result<(), ApiError> {
        let body = serde_json::to_vec(playback).map_err(|error| ApiError::Decode(error.to_string()))?;
        let url = self.url(&["me", "player", "play"], &[("device_id", device_id)]);
        self.send_while(Some(wanted), Method::Put, &url, Body::Json(&body)).map(drop)
    }

    // MARK: Whole pages

    /// Everything an album's page shows (`AlbumView.load` on the Mac): the
    /// album, then the rest of its songs when it has more than fifty.
    pub fn album_page(&self, id: &str) -> Result<AlbumPage, ApiError> {
        let mut album = self.album(id)?;
        let mut tracks = std::mem::take(&mut album.tracks.items);
        let mut next = album.tracks.next_offset();
        while let Some(offset) = next {
            let page = self.album_tracks(id, offset)?;
            next = page.next_offset();
            tracks.extend(page.items);
        }
        let about = album.as_ref();
        let entries = tracks.into_iter().enumerate().map(|(index, track)| TrackEntry { id: index as i64, track: track.with_album(about.clone()), added_at: None }).collect();
        Ok(AlbumPage { album, entries })
    }

    /// Everything an artist's page shows (`ArtistView.load` on the Mac),
    /// asked for together. Only the artist itself has to answer: without the
    /// songs or the albums the page shows the rest.
    pub fn artist_page(&self, id: &str) -> Result<ArtistPage, ApiError> {
        std::thread::scope(|scope| {
            let albums = std::thread::Builder::new().spawn_scoped(scope, || self.artist_albums(id));
            let artist = self.artist(id);
            let popular = artist.as_ref().ok().and_then(|artist| self.more_popular(&PopularSongs::new(), artist).ok());
            let albums = match albums {
                Ok(thread) => thread.join().ok().and_then(Result::ok),
                Err(_) => self.artist_albums(id).ok(),
            };
            Ok(ArtistPage { artist: artist?, popular: popular.unwrap_or_default(), albums: albums.unwrap_or_default() })
        })
    }
}

/// Spotify's own words for an error, or the start of whatever it sent.
fn message(body: &[u8]) -> String {
    #[derive(Deserialize)]
    struct Body {
        error: Option<Detail>,
    }
    #[derive(Deserialize)]
    struct Detail {
        message: Option<String>,
    }
    serde_json::from_slice::<Body>(body)
        .ok()
        .and_then(|body| body.error?.message)
        .unwrap_or_else(|| String::from_utf8_lossy(&body[..body.len().min(200)]).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::song;

    #[test]
    fn popular_songs_count_a_name_once_and_stop_when_nothing_new_comes() {
        let mut songs = PopularSongs::new();
        assert!(songs.has_more() && songs.next_offset() == 0);
        songs.add(vec![song("One"), song("Two"), song("ONE")], 2);
        assert_eq!(songs.tracks().iter().map(|track| track.name.as_str()).collect::<Vec<_>>(), ["One", "Two"]);
        assert_eq!(songs.next_offset(), 20);
        assert!(songs.has_more());
        songs.add(vec![song("two"), song("one")], 2);
        assert_eq!(songs.tracks().len(), 2);
        assert_eq!(songs.next_offset(), 40);
        assert!(!songs.has_more(), "a load that brought nothing new ends the list");
    }

    #[test]
    fn popular_songs_stop_at_fifty() {
        let mut songs = PopularSongs::new();
        songs.add((0..49).map(|index| song(&format!("Song {index}"))).collect(), 2);
        assert!(songs.has_more());
        songs.add((49..60).map(|index| song(&format!("Song {index}"))).collect(), 2);
        assert_eq!(songs.tracks().len(), PopularSongs::MOST);
        assert_eq!(songs.tracks()[49].name, "Song 49");
        assert!(!songs.has_more());
    }

    #[test]
    fn an_error_is_told_in_spotifys_words_when_it_has_any() {
        assert_eq!(message(br#"{"error":{"status":404,"message":"Resource not found"}}"#), "Resource not found");
        assert_eq!(message(b"Bad gateway"), "Bad gateway");
        assert_eq!(message(br#"{"error":"invalid_request"}"#), r#"{"error":"invalid_request"}"#);
        assert_eq!(message(&[b'x'; 500]).len(), 200);
    }
}
