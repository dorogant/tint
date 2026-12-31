//! The account's library as an interface sees it: profile, playlists (with
//! pins), Home's shelves and which songs are liked. The port of
//! Sources/Floe/Library/LibraryModel.swift without what SwiftUI did for it.
//!
//! A `Library` is plain data with one owner. It never blocks and keeps no
//! clock: what needs Spotify is handed out as a request to run on another
//! thread (`LibraryLoad::run`, `LikedCheck::run`, `LikeChange::run`) and its
//! answer handed back, and what the Mac does in a sleeping task waits for
//! `next_liked_check`. Every call that changes something says what, so an
//! interface redraws only that.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt;
use std::ops::{BitOr, BitOrAssign};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::client::Client;
use crate::editing::{Membership, Recents};
use crate::error::{ApiError, SignInError};
use crate::models::{AlbumRef, Artist, HiddenArtist, PlayHistory, PlaylistRef, SavedAlbum, UserProfile};
use crate::uri;

/// Where the connection to the listener's library stands.
#[derive(Clone, Debug, PartialEq)]
pub enum Connection {
    /// Nobody has looked for a saved sign-in yet.
    Checking,
    Disconnected,
    /// The browser is open for consent.
    Connecting,
    Connected,
    Failed(ConnectionFailure),
}

/// Why the library isn't connected.
#[derive(Clone, Debug, PartialEq)]
pub enum ConnectionFailure {
    /// The Mac's "Spotify authorization expired. Reconnect your library."
    AuthorizationExpired,
    SignIn(SignInError),
}

/// Whether `saved_albums` is the answer yet, so an empty list isn't taken for
/// "none saved".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SavedAlbumsState {
    Loading,
    Loaded,
    Failed,
}

/// What the listener arranged on this computer and Spotify knows nothing of.
/// The app keeps it between runs (the Mac's `UserDefaults`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryPrefs {
    /// Playlist IDs, in the order they were pinned.
    #[serde(default)]
    pub pinned_playlists: Vec<String>,
    /// Artists hidden from the Top Artists shelf. Spotify can't drop an
    /// artist from its ranking, so this only filters Tint's shelf.
    #[serde(default)]
    pub hidden_top_artists: Vec<HiddenArtist>,
}

/// The parts of a `Library` a call left different.
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct LibraryChanges(u16);

impl LibraryChanges {
    pub const NONE: LibraryChanges = LibraryChanges(0);
    pub const CONNECTION: LibraryChanges = LibraryChanges(1 << 0);
    pub const PROFILE: LibraryChanges = LibraryChanges(1 << 1);
    pub const PLAYLISTS: LibraryChanges = LibraryChanges(1 << 2);
    pub const RECENT: LibraryChanges = LibraryChanges(1 << 3);
    pub const TOP_ARTISTS: LibraryChanges = LibraryChanges(1 << 4);
    /// `saved_albums` or `saved_albums_state`.
    pub const SAVED_ALBUMS: LibraryChanges = LibraryChanges(1 << 5);
    /// `load_error`.
    pub const ERROR: LibraryChanges = LibraryChanges(1 << 6);
    /// Liked Songs has a song more or less, so its page brings itself in line
    /// (`TrackList::reconcile`).
    pub const LIKED_SONGS: LibraryChanges = LibraryChanges(1 << 7);
    /// Everything, for the first time an interface is filled in.
    pub const ALL: LibraryChanges = LibraryChanges((1 << 8) - 1);

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Every part of `other` is in this set.
    pub const fn contains(self, other: LibraryChanges) -> bool {
        self.0 & other.0 == other.0
    }

    /// Some part of `other` is in this set.
    pub const fn intersects(self, other: LibraryChanges) -> bool {
        self.0 & other.0 != 0
    }
}

impl BitOr for LibraryChanges {
    type Output = LibraryChanges;

    fn bitor(self, other: LibraryChanges) -> LibraryChanges {
        LibraryChanges(self.0 | other.0)
    }
}

impl BitOrAssign for LibraryChanges {
    fn bitor_assign(&mut self, other: LibraryChanges) {
        self.0 |= other.0;
    }
}

/// By name, so a failed test says which parts differed.
impl fmt::Debug for LibraryChanges {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        const NAMES: [&str; 8] = ["CONNECTION", "PROFILE", "PLAYLISTS", "RECENT", "TOP_ARTISTS", "SAVED_ALBUMS", "ERROR", "LIKED_SONGS"];
        if self.is_empty() {
            return formatter.write_str("NONE");
        }
        let names: Vec<&str> = NAMES.iter().enumerate().filter(|(bit, _)| self.0 & (1 << bit) != 0).map(|(_, name)| *name).collect();
        formatter.write_str(&names.join(" | "))
    }
}

/// One of the four things a refresh loads. They load at once and show as
/// they arrive: Home's shelves don't wait for the last page of a long list of
/// playlists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LibraryLoad {
    part: Part,
    epoch: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Account,
    Recent,
    TopArtists,
    SavedAlbums,
}

/// What a `LibraryLoad` brought back, for `Library::apply`.
#[derive(Debug)]
pub struct LibraryLoaded {
    epoch: u64,
    answer: Answer,
}

#[derive(Debug)]
enum Answer {
    Account { profile: Result<UserProfile, ApiError>, playlists: Result<Vec<PlaylistRef>, ApiError> },
    Recent(Result<Vec<PlayHistory>, ApiError>),
    TopArtists(Result<Vec<Artist>, ApiError>),
    SavedAlbums(Result<Vec<SavedAlbum>, ApiError>),
}

impl LibraryLoad {
    /// Asks Spotify. Blocks; run it off the interface thread.
    pub fn run(&self, client: &Client) -> LibraryLoaded {
        let answer = match self.part {
            // The profile and the playlists are asked for together.
            Part::Account => std::thread::scope(|scope| {
                let playlists = std::thread::Builder::new().spawn_scoped(scope, || client.my_playlists());
                let profile = client.me();
                let playlists = match playlists {
                    Ok(thread) => thread.join().unwrap_or_else(|_| Err(ApiError::Network("request failed".into()))),
                    Err(_) => client.my_playlists(),
                };
                Answer::Account { profile, playlists }
            }),
            Part::Recent => Answer::Recent(client.recently_played()),
            Part::TopArtists => Answer::TopArtists(client.top_artists()),
            Part::SavedAlbums => Answer::SavedAlbums(client.saved_albums()),
        };
        LibraryLoaded { epoch: self.epoch, answer }
    }
}

impl LibraryLoaded {
    /// Whether Spotify answered all of it.
    pub fn is_whole(&self) -> bool {
        match &self.answer {
            Answer::Account { profile, playlists } => profile.is_ok() && playlists.is_ok(),
            Answer::Recent(recent) => recent.is_ok(),
            Answer::TopArtists(artists) => artists.is_ok(),
            Answer::SavedAlbums(albums) => albums.is_ok(),
        }
    }
}

/// A batch of songs to ask the liked state of. Made by `Library::next_liked_check`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LikedCheck {
    uris: Vec<String>,
    epoch: u64,
}

impl LikedCheck {
    /// The songs asked about, forty at most.
    pub fn uris(&self) -> &[String] {
        &self.uris
    }

    /// Asks Spotify. Blocks; run it off the interface thread.
    pub fn run(&self, client: &Client) -> Result<Vec<(String, bool)>, ApiError> {
        client.library_contains(&self.uris)
    }
}

/// A like or an unlike on its way to Spotify. Made by `Library::toggle_like`,
/// which has already shown it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LikeChange {
    uri: String,
    liked: bool,
    epoch: u64,
    /// The reading of `liked_total` this was counted onto, if it was.
    counted: Option<u64>,
}

/// A song with changes Spotify hasn't answered.
#[derive(Debug)]
struct Liking {
    pending: usize,
    /// What Spotify has, as far as it has said. Where it never has, the opposite of what was asked for first.
    agreed: bool,
    told: bool,
}

impl LikeChange {
    pub fn uri(&self) -> &str {
        &self.uri
    }

    /// The state being set.
    pub fn liked(&self) -> bool {
        self.liked
    }

    /// Tells Spotify. Blocks; run it off the interface thread.
    pub fn run(&self, client: &Client) -> Result<(), ApiError> {
        let uris = std::slice::from_ref(&self.uri);
        if self.liked { client.save_to_library(uris) } else { client.remove_from_library(uris) }
    }
}

/// The library's state. See the module's notes for how it is driven.
#[derive(Debug)]
pub struct Library {
    connection: Connection,
    profile: Option<UserProfile>,
    playlists: Vec<PlaylistRef>,
    recent: Vec<PlayHistory>,
    top_artists: Vec<Artist>,
    saved_albums: Vec<AlbumRef>,
    /// When each of them was saved, by its ID, in seconds since 1970.
    saved_at: HashMap<String, i64>,
    saved_albums_state: SavedAlbumsState,
    load_error: Option<ApiError>,
    prefs: LibraryPrefs,
    /// Goes up when the account goes away; answers for the old one are dropped.
    epoch: u64,
    /// Liked state per track URI, once known. Bounded, so days of browsing
    /// don't keep every song ever seen.
    liked: HashMap<String, bool>,
    liked_order: VecDeque<String>,
    /// Waiting for the next batch, in the order rows appeared.
    liked_queue: Vec<String>,
    /// Queued or being checked: a row that scrolls away and back meanwhile
    /// doesn't ask again.
    liked_asked: HashSet<String>,
    /// When the batches may start; `None` while nothing is waiting.
    liked_due: Option<Instant>,
    liked_checking: bool,
    /// When each playlist was last used: the order `playlists` is kept in.
    recents: Recents,
    /// Which editable playlists hold which songs, as far as loaded.
    membership: Membership,
    /// How many songs Liked Songs has, once anything has said.
    liked_total: Option<u32>,
    /// Goes up whenever Spotify tells the total: what it refuses after that isn't in it.
    liked_reading: u64,
    /// The songs with a like or an unlike on its way, by address.
    liking: HashMap<String, Liking>,
}

impl Library {
    /// The Top Artists shelf shows this many; more are fetched so hiding one
    /// leaves it full.
    pub const TOP_ARTISTS_SHOWN: usize = 12;
    /// Rows wait this long for company before their liked state is asked for.
    pub const LIKED_DELAY: Duration = Duration::from_millis(250);
    /// Songs in one `contains` call.
    pub const LIKED_BATCH: usize = 40;
    /// Rows still waiting for an answer beyond this many were flung past long
    /// ago; they ask again if they come back.
    pub const LIKED_BACKLOG: usize = 120;
    /// Liked states remembered. Past it the oldest tenth is forgotten.
    pub const LIKED_CAPACITY: usize = 4000;

    pub fn new(prefs: LibraryPrefs) -> Library {
        Library {
            connection: Connection::Checking,
            profile: None,
            playlists: Vec::new(),
            recent: Vec::new(),
            top_artists: Vec::new(),
            saved_albums: Vec::new(),
            saved_at: HashMap::new(),
            saved_albums_state: SavedAlbumsState::Loading,
            load_error: None,
            prefs,
            epoch: 0,
            liked: HashMap::new(),
            liked_order: VecDeque::new(),
            liked_queue: Vec::new(),
            liked_asked: HashSet::new(),
            liked_due: None,
            liked_checking: false,
            recents: Recents::default(),
            membership: Membership::default(),
            liked_total: None,
            liked_reading: 0,
            liking: HashMap::new(),
        }
    }

    pub fn connection(&self) -> &Connection {
        &self.connection
    }

    pub fn profile(&self) -> Option<&UserProfile> {
        self.profile.as_ref()
    }

    /// Every playlist in the account's library, most recently used first
    /// (`Recents`); those never used after, as Spotify orders them.
    pub fn playlists(&self) -> &[PlaylistRef] {
        &self.playlists
    }

    /// The last fifty songs played, newest first.
    pub fn recent(&self) -> &[PlayHistory] {
        &self.recent
    }

    /// Top artists as Spotify ranks them, hidden ones included.
    pub fn top_artists(&self) -> &[Artist] {
        &self.top_artists
    }

    /// Every saved album, the one played from or saved last first (`album_used`).
    pub fn saved_albums(&self) -> &[AlbumRef] {
        &self.saved_albums
    }

    pub fn saved_albums_state(&self) -> SavedAlbumsState {
        self.saved_albums_state
    }

    /// Why the account or a like couldn't be had, until the next refresh.
    pub fn load_error(&self) -> Option<&ApiError> {
        self.load_error.as_ref()
    }

    /// What to keep between runs. Save it after `toggle_pin`, `hide` and `unhide`.
    pub fn prefs(&self) -> &LibraryPrefs {
        &self.prefs
    }

    // MARK: Connection

    /// The first step after launch: `authorized` is `Tokens::is_authorized()`.
    /// Returns what to load when there is a sign-in. Does nothing a second time.
    pub fn start(&mut self, authorized: bool) -> Vec<LibraryLoad> {
        if self.connection != Connection::Checking {
            return Vec::new();
        }
        self.connection = if authorized { Connection::Connected } else { Connection::Disconnected };
        if authorized { self.refresh() } else { Vec::new() }
    }

    /// The browser is being opened for consent.
    pub fn begin_connect(&mut self) {
        self.connection = Connection::Connecting;
    }

    /// How `SignIn::finish` ended. Returns what to load when it went well.
    pub fn finish_connect(&mut self, result: Result<(), SignInError>) -> Vec<LibraryLoad> {
        match result {
            Ok(()) => {
                self.connection = Connection::Connected;
                self.refresh()
            }
            Err(SignInError::Cancelled) => {
                self.connection = Connection::Disconnected;
                Vec::new()
            }
            Err(error) => {
                self.connection = Connection::Failed(ConnectionFailure::SignIn(error));
                Vec::new()
            }
        }
    }

    /// Spotify stopped honouring the sign-in (`Tokens::on_authorization_expired`).
    pub fn authorization_expired(&mut self) -> LibraryChanges {
        self.connection = Connection::Failed(ConnectionFailure::AuthorizationExpired);
        LibraryChanges::CONNECTION
    }

    /// Forgets the account. The app signs out of `Tokens` as well. Pins and
    /// hidden artists stay: they are this computer's, and the same person
    /// most likely connects again.
    pub fn disconnect(&mut self) {
        self.epoch += 1;
        self.connection = Connection::Disconnected;
        self.profile = None;
        self.playlists.clear();
        self.recent.clear();
        self.top_artists.clear();
        self.saved_albums.clear();
        self.saved_at.clear();
        self.saved_albums_state = SavedAlbumsState::Loading;
        self.liked.clear();
        self.liked_order.clear();
        self.liked_queue.clear();
        self.liked_asked.clear();
        self.liked_due = None;
        self.liked_checking = false;
        self.membership.clear();
        self.liked_total = None;
        self.liking.clear();
    }

    // MARK: Loading

    /// What to load, all of it at once. Run each on a blocking thread and
    /// hand its answer to `apply`.
    pub fn refresh(&mut self) -> Vec<LibraryLoad> {
        self.load_error = None;
        [Part::Account, Part::Recent, Part::TopArtists, Part::SavedAlbums].into_iter().map(|part| LibraryLoad { part, epoch: self.epoch }).collect()
    }

    /// Fills in what was kept of an earlier run, to be shown until Spotify has answered.
    /// `kept` is `Client::recalling`. It reads files: not for the interface's thread. Returns
    /// what there was. The library's connection and its error are left to Spotify's own answers.
    pub fn recall(&mut self, kept: &Client) -> LibraryChanges {
        let loads = self.refresh();
        let loaded = std::thread::scope(|scope| {
            // A part whose thread can't be had comes from Spotify like the ones that weren't kept.
            let asked: Vec<_> = loads.iter().filter_map(|load| std::thread::Builder::new().spawn_scoped(scope, move || load.run(kept)).ok()).collect();
            asked.into_iter().filter_map(|asked| asked.join().ok()).filter(LibraryLoaded::is_whole).collect::<Vec<_>>()
        });
        loaded.into_iter().fold(LibraryChanges::NONE, |changes, loaded| changes | self.apply(loaded))
    }

    /// Takes in what a load brought. An answer for an account that has since
    /// been disconnected changes nothing.
    pub fn apply(&mut self, loaded: LibraryLoaded) -> LibraryChanges {
        if loaded.epoch != self.epoch {
            return LibraryChanges::NONE;
        }
        match loaded.answer {
            Answer::Account { profile, playlists } => {
                // As on the Mac: the playlists are only taken once the profile is in.
                let mut changes = LibraryChanges::NONE;
                let failure = match profile {
                    Ok(profile) => {
                        self.profile = Some(profile);
                        changes |= LibraryChanges::PROFILE;
                        match playlists {
                            Ok(playlists) => {
                                self.playlists = playlists;
                                self.recents.sort(&mut self.playlists);
                                changes |= LibraryChanges::PLAYLISTS;
                                None
                            }
                            Err(error) => Some(error),
                        }
                    }
                    Err(error) => Some(error),
                };
                match failure {
                    Some(ApiError::NotAuthorized) => {
                        self.connection = Connection::Disconnected;
                        changes |= LibraryChanges::CONNECTION;
                    }
                    Some(error) => {
                        self.load_error = Some(error);
                        changes |= LibraryChanges::ERROR;
                    }
                    None => {}
                }
                changes
            }
            // Home's shelves are optional: show what loads, and what loaded before.
            Answer::Recent(recent) => {
                if let Ok(recent) = recent {
                    self.recent = recent;
                }
                // Where the listener played from elsewhere counts toward the order too.
                let moved = if self.recents.note_history(&self.recent) { self.sort() } else { LibraryChanges::NONE };
                LibraryChanges::RECENT | moved
            }
            Answer::TopArtists(artists) => {
                // Those that are shown stay, as the albums do: the ranking is about the same.
                if let Ok(artists) = artists {
                    self.top_artists = artists;
                }
                LibraryChanges::TOP_ARTISTS
            }
            Answer::SavedAlbums(Ok(albums)) => {
                let when = |saved: &SavedAlbum| Some((saved.album.id.clone(), saved.added_at?.unix_seconds()));
                self.saved_at = albums.iter().filter_map(when).collect();
                self.saved_albums = albums.into_iter().map(|saved| saved.album).collect();
                self.sort_albums();
                self.saved_albums_state = SavedAlbumsState::Loaded;
                LibraryChanges::SAVED_ALBUMS
            }
            // A refresh that fails keeps the albums already shown; with them
            // on screen there is nothing to report.
            Answer::SavedAlbums(Err(error)) => {
                log::warn!("saved albums failed: {error}");
                if self.saved_albums.is_empty() && self.saved_albums_state != SavedAlbumsState::Failed {
                    self.saved_albums_state = SavedAlbumsState::Failed;
                    return LibraryChanges::SAVED_ALBUMS;
                }
                LibraryChanges::NONE
            }
        }
    }

    /// Development Mode lists songs only for playlists the account owns or
    /// collaborates on.
    pub fn can_list_items(&self, playlist: &PlaylistRef) -> bool {
        self.profile.as_ref().is_some_and(|profile| profile.id == playlist.owner.id) || playlist.collaborative == Some(true)
    }

    /// What the listener may change: their own playlists and the ones they
    /// collaborate on, newest use first. The same ones Development Mode lists.
    pub fn editable_playlists(&self) -> Vec<&PlaylistRef> {
        self.playlists.iter().filter(|playlist| self.can_list_items(playlist)).collect()
    }

    pub fn playlist(&self, id: &str) -> Option<&PlaylistRef> {
        self.playlists.iter().find(|playlist| playlist.id == id)
    }

    // MARK: Recency

    /// When each playlist and album was last used. Save it after `note_used` says so.
    pub fn recents(&self) -> &Recents {
        &self.recents
    }

    /// What was saved in an earlier run, before the playlists arrive.
    pub fn set_recents(&mut self, recents: Recents) {
        self.recents = recents;
        self.sort();
    }

    /// When an album was last played from or saved, whichever is later: one that was
    /// just saved is as much to hand as one that was just played.
    pub fn album_used(&self, id: &str) -> Option<i64> {
        self.saved_at.get(id).copied().max(self.recents.latest(id))
    }

    /// The saved albums, the one used last first. Those of the same time, or of none, keep
    /// the order they had, which began as Spotify's. Returns whether anything moved.
    fn sort_albums(&mut self) -> bool {
        let mut albums = std::mem::take(&mut self.saved_albums);
        let used: Vec<_> = albums.iter().map(|album| self.album_used(&album.id)).collect();
        let moved = !used.is_sorted_by(|one, next| one >= next);
        if moved {
            albums.sort_by_cached_key(|album| std::cmp::Reverse(self.album_used(&album.id)));
        }
        self.saved_albums = albums;
        moved
    }

    /// Both lists by when each was last used, and which of them changed by that.
    fn sort(&mut self) -> LibraryChanges {
        let playlists = if self.recents.sort(&mut self.playlists) { LibraryChanges::PLAYLISTS } else { LibraryChanges::NONE };
        playlists | if self.sort_albums() { LibraryChanges::SAVED_ALBUMS } else { LibraryChanges::NONE }
    }

    /// The listener played from a playlist or an album, or added to a playlist, at `at`
    /// (seconds since 1970). Returns `PLAYLISTS` or `SAVED_ALBUMS` when the order of those
    /// changed, and whether the time is new (and worth saving).
    pub fn note_used(&mut self, id: &str, at: i64) -> (LibraryChanges, bool) {
        if !self.recents.note(id, at) {
            return (LibraryChanges::NONE, false);
        }
        (self.sort(), true)
    }

    // MARK: Editing

    /// Which playlists hold which songs, as far as loaded.
    pub fn membership(&self) -> &Membership {
        &self.membership
    }

    pub fn membership_mut(&mut self) -> &mut Membership {
        &mut self.membership
    }

    /// Whether the song's button shows saved: in Liked Songs, or in an
    /// editable playlist whose songs are known. Never asks Spotify.
    pub fn is_saved(&self, uri: &str) -> bool {
        self.is_liked(uri) == Some(true) || self.membership.saved_anywhere(uri, self.playlists.iter().filter(|playlist| self.can_list_items(playlist)))
    }

    /// How many songs Liked Songs has, once known.
    pub fn liked_total(&self) -> Option<u32> {
        self.liked_total
    }

    /// Takes in what Spotify says of it.
    pub fn set_liked_total(&mut self, total: Option<u32>) {
        if total.is_some() {
            self.liked_total = total;
            self.liked_reading += 1;
        }
    }

    /// An edit went through: the playlist's new snapshot and song count, and
    /// what is known of its songs carried forward. Returns `PLAYLISTS`.
    pub fn playlist_edited(&mut self, id: &str, snapshot: &str, added: &[String], removed: &[String], count_change: i64) -> LibraryChanges {
        let Some(playlist) = self.playlists.iter_mut().find(|playlist| playlist.id == id) else { return LibraryChanges::NONE };
        let before = playlist.snapshot_id.replace(snapshot.to_owned());
        if let Some(count) = playlist.item_count.as_mut() {
            *count = (i64::from(*count) + count_change).max(0) as u32;
        }
        self.membership.edited(id, before.as_deref(), snapshot, added, removed);
        LibraryChanges::PLAYLISTS
    }

    /// A playlist has another name. Returns `PLAYLISTS`, or `NONE` where it isn't here or is called that already.
    pub fn rename_playlist(&mut self, id: &str, name: &str) -> LibraryChanges {
        let Some(playlist) = self.playlists.iter_mut().find(|playlist| playlist.id == id && playlist.name != name) else { return LibraryChanges::NONE };
        name.clone_into(&mut playlist.name);
        LibraryChanges::PLAYLISTS
    }

    /// A playlist made in Tint joins the library at the top. Spotify's answer to the making names its
    /// owner by ID alone.
    pub fn add_playlist(&mut self, mut playlist: PlaylistRef, at: i64) -> LibraryChanges {
        if playlist.owner.display_name.is_none() {
            playlist.owner.display_name = self.profile.as_ref().and_then(|me| me.display_name.clone());
        }
        self.recents.note(&playlist.id, at);
        self.playlists.retain(|known| known.id != playlist.id);
        self.playlists.insert(0, playlist);
        self.recents.sort(&mut self.playlists);
        LibraryChanges::PLAYLISTS
    }

    /// Likes or unlikes, from the sheet's Done: `None` when the song is
    /// already so. Shown at once; run the change and hand its outcome to
    /// `finish_like`.
    pub fn set_like(&mut self, uri: &str, liked: bool) -> Option<LikeChange> {
        if self.is_liked(uri) == Some(liked) {
            return None;
        }
        let counted = self.liked_total.map(|_| self.liked_reading);
        self.count_like(liked);
        Some(LikeChange { counted, ..self.change_like(uri, liked) })
    }

    fn count_like(&mut self, liked: bool) {
        if let Some(total) = self.liked_total.as_mut() {
            *total = if liked { *total + 1 } else { total.saturating_sub(1) };
        }
    }

    /// Shows a like or an unlike, and remembers what Spotify had before it.
    fn change_like(&mut self, uri: &str, liked: bool) -> LikeChange {
        let known = self.is_liked(uri);
        let before = Liking { pending: 0, agreed: known.unwrap_or(!liked), told: known.is_some() };
        self.liking.entry(uri.to_owned()).or_insert(before).pending += 1;
        self.set_liked(uri, liked);
        LikeChange { uri: uri.to_owned(), liked, epoch: self.epoch, counted: None }
    }

    // MARK: Pins

    /// The pinned playlists that are (still) in the library, in pin order.
    pub fn pinned_playlists(&self) -> Vec<&PlaylistRef> {
        self.prefs.pinned_playlists.iter().filter_map(|id| self.playlists.iter().find(|playlist| playlist.id == *id)).collect()
    }

    pub fn is_pinned(&self, id: &str) -> bool {
        self.prefs.pinned_playlists.iter().any(|pinned| pinned == id)
    }

    /// Pins a playlist to the sidebar, or unpins it. Save `prefs()` after.
    pub fn toggle_pin(&mut self, id: &str) {
        match self.prefs.pinned_playlists.iter().position(|pinned| pinned == id) {
            Some(index) => drop(self.prefs.pinned_playlists.remove(index)),
            None => self.prefs.pinned_playlists.push(id.to_owned()),
        }
    }

    // MARK: Hidden top artists

    /// The Top Artists shelf: Spotify's ranking without the hidden artists.
    pub fn shown_top_artists(&self) -> Vec<&Artist> {
        let hidden: HashSet<&str> = self.prefs.hidden_top_artists.iter().map(|artist| artist.uri.as_str()).collect();
        self.top_artists.iter().filter(|artist| !hidden.contains(artist.uri.as_str())).take(Self::TOP_ARTISTS_SHOWN).collect()
    }

    /// Takes an artist off the shelf. Save `prefs()` after.
    pub fn hide(&mut self, artist: &Artist) {
        if !self.prefs.hidden_top_artists.iter().any(|hidden| hidden.uri == artist.uri) {
            self.prefs.hidden_top_artists.push(HiddenArtist { uri: artist.uri.clone(), name: artist.name.clone() });
        }
    }

    /// Puts an artist back. Save `prefs()` after.
    pub fn unhide(&mut self, uri: &str) {
        self.prefs.hidden_top_artists.retain(|hidden| hidden.uri != uri);
    }

    // MARK: Liked songs

    /// `None` until checked; rows call `request_liked_state` when they appear.
    pub fn is_liked(&self, uri: &str) -> Option<bool> {
        self.liked.get(uri).copied()
    }

    /// Songs known to be liked without asking: a page of Liked Songs. Returns
    /// the ones whose star has to be redrawn.
    pub fn mark_liked<'a>(&mut self, uris: impl IntoIterator<Item = &'a str>) -> Vec<String> {
        uris.into_iter().filter(|uri| self.set_liked(uri, true)).map(str::to_owned).collect()
    }

    /// A row came on screen. Rows are gathered into `contains` calls of forty;
    /// ask `liked_deadline` when to call `next_liked_check`.
    pub fn request_liked_state(&mut self, uri: &str, now: Instant) {
        let wanted = uri::is_catalog_track(uri) && !self.liked.contains_key(uri) && self.connection == Connection::Connected;
        if !wanted || !self.liked_asked.insert(uri.to_owned()) {
            return;
        }
        self.liked_queue.push(uri.to_owned());
        if self.liked_due.is_none() {
            self.liked_due = Some(now + Self::LIKED_DELAY);
        }
    }

    /// When `next_liked_check` has something to hand out: set the app's timer
    /// to it. `None` while nothing waits or a check is on its way (its answer
    /// is the next moment to ask).
    pub fn liked_deadline(&self) -> Option<Instant> {
        self.liked_due.filter(|_| !self.liked_checking && !self.liked_queue.is_empty())
    }

    /// The next batch to ask Spotify about, once `liked_deadline` has passed.
    /// One call at a time until the queue is empty, the rows that appeared
    /// last first: those are the ones on screen. A long scroll can't start a
    /// batch every 250 ms and run into Spotify's rate limit.
    pub fn next_liked_check(&mut self, now: Instant) -> Option<LikedCheck> {
        if self.liked_checking || self.liked_due.is_none_or(|due| now < due) {
            return None;
        }
        if self.liked_queue.len() > Self::LIKED_BACKLOG {
            let stale = self.liked_queue.len() - Self::LIKED_BACKLOG;
            for uri in self.liked_queue.drain(..stale) {
                self.liked_asked.remove(&uri);
            }
        }
        let from = self.liked_queue.len().saturating_sub(Self::LIKED_BATCH);
        let uris = self.liked_queue.split_off(from);
        if uris.is_empty() {
            self.liked_due = None;
            return None;
        }
        self.liked_checking = true;
        Some(LikedCheck { uris, epoch: self.epoch })
    }

    /// Takes in a check's answer and returns the songs whose star has to be
    /// redrawn: an answer that confirms what's shown redraws nothing. Ask
    /// `liked_deadline` again after; more rows may be waiting.
    pub fn finish_liked_check(&mut self, check: LikedCheck, answer: Result<Vec<(String, bool)>, ApiError>) -> Vec<String> {
        if check.epoch != self.epoch {
            return Vec::new();
        }
        self.liked_checking = false;
        for uri in &check.uris {
            self.liked_asked.remove(uri);
        }
        if self.liked_queue.is_empty() {
            // The next row to appear waits for company again.
            self.liked_due = None;
        }
        match answer {
            Ok(flags) => flags.into_iter().filter(|(uri, liked)| self.set_liked(uri, *liked)).map(|(uri, _)| uri).collect(),
            Err(error) => {
                log::warn!("liked check failed: {error}");
                Vec::new()
            }
        }
    }

    /// Likes or unlikes at once, on the assumption Spotify will agree. Run
    /// the change and hand its outcome to `finish_like`.
    pub fn toggle_like(&mut self, uri: &str) -> LikeChange {
        let liked = !self.is_liked(uri).unwrap_or(false);
        self.change_like(uri, liked)
    }

    /// How a like went. Refused, `load_error` says why; after the last of
    /// several changes of a song its star shows what Spotify has.
    pub fn finish_like(&mut self, change: LikeChange, result: Result<(), ApiError>) -> LibraryChanges {
        if change.epoch != self.epoch {
            return LibraryChanges::NONE;
        }
        if let Some(liking) = self.liking.get_mut(&change.uri) {
            liking.pending -= 1;
            if result.is_ok() {
                (liking.agreed, liking.told) = (change.liked, true);
            }
            if liking.pending == 0 {
                let Liking { agreed, told, .. } = *liking;
                self.liking.remove(&change.uri);
                if self.set_liked(&change.uri, agreed) && change.counted == Some(self.liked_reading) {
                    self.count_like(agreed);
                }
                if !told {
                    // Whoever shows the song asks.
                    self.liked.remove(&change.uri);
                    self.liked_order.retain(|known| *known != change.uri);
                }
            }
        }
        match result {
            Ok(()) => LibraryChanges::LIKED_SONGS,
            Err(error) => {
                self.load_error = Some(error);
                LibraryChanges::ERROR
            }
        }
    }

    /// Returns whether the value is new.
    fn set_liked(&mut self, uri: &str, liked: bool) -> bool {
        match self.liked.get_mut(uri) {
            Some(known) => std::mem::replace(known, liked) != liked,
            None => {
                self.liked.insert(uri.to_owned(), liked);
                self.liked_order.push_back(uri.to_owned());
                if self.liked.len() > Self::LIKED_CAPACITY {
                    for evicted in self.liked_order.drain(..Self::LIKED_CAPACITY / 10) {
                        self.liked.remove(&evicted);
                    }
                }
                true
            }
        }
    }
}
