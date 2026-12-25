//! Changing the library: what is liked, what the listener's playlists hold and in
//! which order, and which of them stand in the sidebar.
//!
//! A change shows at once. Spotify is told by one thread, one change after another,
//! so what was asked for first happens first. What it refuses is put back and said.
//! A playlist somebody changed elsewhere meanwhile is read again, and nothing is
//! moved in it by places that aren't its own any more.

use super::{Known, Loaded, PREFS, RECENTS, Session};
use crate::catalog;
use crate::connect::{self, Job, apart};
use crate::remote::Remote;
use rune::Waker;
use std::collections::{HashMap, HashSet};
use std::slice;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Instant, SystemTime};
use tint_ui::app::State;
use tint_ui::library::Action;
use tint_ui::model::{ConnectSection, Kept, Library as Shown, Loadable, Place};
use tint_ui::navigation::Route;
use tint_ui::words::{fill, number, t};
use tint_web::uri::{self, Kind};
use tint_web::{ApiError, Client, LibraryChanges, LikeChange, PlaylistRef, Reorder, Timestamp, TrackListCheckpoint, new_playlist_name};

/// Playlists read at once while the sheet finds where a song is. Spotify turns
/// away bursts, and other requests go on beside these.
const READS_AT_ONCE: usize = 3;

/// For how long after Spotify named a playlist's version its songs may be the ones that were kept with
/// that version, in seconds. A playlist changed on a phone since is shown as it was, and a song that was
/// put into it there could be added again.
const NAMES_LAST: f64 = 60.0;

const NO_PERMISSION: &str = "Tint needs your permission to change playlists. Connect Spotify again in Settings, under Account.";
const CHANGED_ELSEWHERE: &str = "This playlist has just been changed somewhere else. Try again.";
const NOT_SONGS: &str = "Only links to Spotify songs can be added to a playlist.";

/// Seconds since 1970, as Spotify dates things.
pub(super) fn unix_now() -> i64 {
    tint_history::now() as i64
}

/// Why Spotify wouldn't change a playlist.
fn refusal(error: &ApiError) -> String {
    match error.status() {
        Some(403) => "Spotify didn't allow this change to the playlist.".into(),
        Some(404) => "That playlist isn't there any more.".into(),
        _ => format!("The playlist wasn't changed. {}", connect::message(error)),
    }
}

/// Shared by the changes made in one go: whether one of them was refused, for
/// then nothing is said of the others having worked.
type Together = Arc<AtomicBool>;

/// Says what went well, unless something that was done along with it didn't.
fn tell(state: &mut State, said: Option<String>, together: &Together) {
    if let Some(words) = said.filter(|_| !together.load(Ordering::Relaxed)) {
        state.say(words, false);
    }
}

/// A change to a playlist's songs that was asked for.
struct Asked {
    /// The playlist's address.
    list: String,
    what: What,
    said: Option<String>,
    together: Together,
}

enum What {
    Add(Vec<String>),
    Remove(String),
    Move { id: u64, gap: usize },
}

/// A change on its way to Spotify.
struct Edit {
    change: Change,
    /// What is said when it is done.
    said: Option<String>,
    together: Together,
}

pub(super) enum Change {
    /// With how many songs were liked before.
    Like(LikeChange, Option<u32>),
    Album { uri: String, saved: bool },
    Create { name: String, song: String },
    Songs(Songs),
}

/// A change to the songs of a playlist.
pub(super) struct Songs {
    /// The playlist's ID.
    playlist: String,
    how: How,
    /// The version of it that is on screen: a move counts its places in that one.
    version: Option<String>,
    /// Another change to it was on its way when this one was made. What that one
    /// left is known to the thread first.
    follows: bool,
    /// Its songs before this, and how many there were, to put back.
    before: Option<(TrackListCheckpoint, Option<u32>)>,
}

enum How {
    /// `unseen` songs aren't on screen: the list is read again once they are in it.
    Add { songs: Vec<String>, unseen: bool },
    /// Every copy of a song, of which so many are known here.
    Remove { song: String, copies: usize },
    Move(Reorder),
}

/// A change and what Spotify made of it.
pub(super) enum Made {
    Like(LikeChange, Option<u32>, Result<(), ApiError>),
    Album { uri: String, saved: bool, result: Result<(), ApiError> },
    /// The playlist for a song, and why the song isn't in it, if it isn't.
    Playlist(String, Result<(PlaylistRef, Option<ApiError>), ApiError>),
    Songs {
        songs: Songs,
        /// The version the change made.
        version: Result<String, ApiError>,
        /// Somebody had changed the playlist since the version on screen.
        elsewhere: bool,
    },
}

/// What the last change left a playlist as, on the thread that makes them.
struct Left {
    version: Option<String>,
    /// The places on screen aren't the playlist's: a change was refused, or somebody
    /// else had made one. Nothing is moved by them.
    astray: bool,
}

impl Edit {
    fn run(self, client: &Client, remote: &mut Remote, left: &mut HashMap<String, Left>) -> Loaded {
        let made = match self.change {
            Change::Like(change, total) => {
                let result = change.run(client);
                Made::Like(change, total, result)
            }
            Change::Album { uri, saved } => {
                let album = slice::from_ref(&uri);
                let result = if saved { client.save_to_library(album) } else { client.remove_from_library(album) };
                Made::Album { uri, saved, result }
            }
            Change::Create { name, song } => {
                let made = client.create_playlist(&name).map(|mut playlist| {
                    let added = client.add_to_playlist(&playlist.id, slice::from_ref(&song), None);
                    if let Ok(version) = &added {
                        (playlist.snapshot_id, playlist.item_count) = (Some(version.clone()), Some(1));
                    }
                    (playlist, added.err())
                });
                Made::Playlist(song, made)
            }
            Change::Songs(songs) => {
                let (version, elsewhere) = songs.send(client, remote, left);
                Made::Songs { songs, version, elsewhere }
            }
        };
        Loaded::Made(Box::new(made), self.said, self.together)
    }
}

impl Songs {
    /// The version it made, and whether somebody else had made another before.
    fn send(&self, client: &Client, remote: &mut Remote, left: &mut HashMap<String, Left>) -> (Result<String, ApiError>, bool) {
        let id = self.playlist.as_str();
        let (version, astray, elsewhere) = match left.remove(id).filter(|_| self.follows) {
            Some(Left { version, astray }) => (version, astray, false),
            None => {
                // A version Spotify won't tell is taken for the one that is known.
                let now = remote.version(client, id).ok();
                let elsewhere = now.is_some() && self.version.is_some() && now != self.version;
                (self.version.clone(), false, elsewhere)
            }
        };
        let astray = astray || elsewhere;
        let made = match &self.how {
            How::Move(_) if astray => Err(ApiError::Cancelled),
            How::Move(places) => client.reorder_playlist(id, places.range_start, places.insert_before, version.as_deref()),
            How::Remove { song, .. } => client.remove_from_playlist(id, slice::from_ref(song), None),
            How::Add { songs, .. } => client.add_to_playlist(id, songs, None),
        };
        let after = made.as_ref().ok().cloned().or(version);
        left.insert(id.to_owned(), Left { version: after, astray: astray || made.is_err() });
        (made, elsewhere)
    }
}

/// The versions Spotify itself named in this run when it listed the playlists.
#[derive(Default)]
struct Names {
    /// By the playlist's ID. One without a version isn't here: two of those are no more the same than
    /// any others.
    versions: HashMap<String, String>,
    /// When it was asked, on the app clock, which stands still while the computer sleeps, and in
    /// seconds since 1970. None before it has answered.
    asked: Option<(f64, f64)>,
}

impl Names {
    fn of(playlists: &[PlaylistRef], asked: (f64, f64)) -> Names {
        let versions = playlists.iter().filter_map(|playlist| Some((playlist.id.clone(), playlist.snapshot_id.clone()?)));
        Names { versions: versions.collect(), asked: Some(asked) }
    }

    /// Whether it is so lately that they will still be the ones. A clock that went back says no.
    fn are_recent(&self, now: (f64, f64)) -> bool {
        self.asked.is_some_and(|asked| [now.0 - asked.0, now.1 - asked.1].iter().all(|age| (0.0..NAMES_LAST).contains(age)))
    }
}

/// The changes on their way, and what is read to know where songs are kept.
pub(super) struct Edits {
    /// None once the program is on its way out.
    lane: Option<Sender<Edit>>,
    /// Hangs up when the thread has made the last of them.
    end: Option<Receiver<()>>,
    /// How many haven't been answered, and of those how many are to each list, by its address.
    pending: usize,
    unanswered: HashMap<String, usize>,
    /// Songs whose like or unlike hasn't been answered.
    liking: Vec<String>,
    /// Changes that wait for a page of their list, or to know its version.
    later: Vec<Asked>,
    /// Playlists whose songs are being read, and those whose songs couldn't be.
    reading: HashSet<String>,
    unreadable: HashSet<String>,
    names: Names,
    /// Spotify is asked for them again, and until it has answered no playlist is read.
    naming: bool,
    /// Playlists whose songs were changed from here in this run. Spotify may go on naming the version
    /// before for a moment, so what is kept says nothing of them, and nothing more is kept.
    touched: HashSet<String>,
    /// The version Spotify gave last when it was asked about one playlist, by the playlist's ID. The list
    /// of them can lag behind that and name the one before again.
    told: HashMap<String, String>,
}

impl Edits {
    pub(super) fn new(client: Client, mut remote: Remote, answers: Sender<Loaded>, wake: Waker) -> Edits {
        let (lane, edits) = mpsc::channel::<Edit>();
        let (ending, end) = mpsc::channel::<()>();
        thread::spawn(move || {
            let mut left = HashMap::new();
            while let Ok(edit) = edits.recv() {
                // With nobody left to hear of it, the rest is made all the same.
                if answers.send(edit.run(&client, &mut remote, &mut left)).is_ok() {
                    wake();
                }
            }
            drop(ending);
        });
        Edits {
            lane: Some(lane),
            end: Some(end),
            pending: 0,
            unanswered: HashMap::new(),
            liking: Vec::new(),
            later: Vec::new(),
            reading: HashSet::new(),
            unreadable: HashSet::new(),
            names: Names::default(),
            naming: false,
            touched: HashSet::new(),
            told: HashMap::new(),
        }
    }

    pub(super) fn send(&mut self, change: Change, said: Option<String>, together: Together) {
        if let Some(lane) = &self.lane {
            self.pending += 1;
            let _ = lane.send(Edit { change, said, together });
        }
    }

    #[cfg(test)]
    pub(super) fn is_done(&self) -> bool {
        self.pending == 0 && self.later.is_empty()
    }

    /// Changes to the list at `key` are on their way.
    pub(super) fn is_busy(&self, key: &str) -> bool {
        self.unanswered.contains_key(key)
    }

    /// Spotify has listed the playlists, with the version of each, and was asked for that at `asked`.
    pub(super) fn name(&mut self, playlists: &[PlaylistRef], asked: (f64, f64)) {
        self.names = Names::of(playlists, asked);
    }

    /// Spotify was asked about this playlist alone, and has said which version it has.
    pub(super) fn tell(&mut self, playlist: &str, version: &str) {
        self.told.insert(playlist.to_owned(), version.to_owned());
    }

    /// Whether the songs of a playlist at `version` may be kept, and taken from what is kept. The disk
    /// hears of a change later than this does.
    fn may_keep(&self, playlist: &str, version: &str) -> bool {
        !self.touched.contains(playlist) && self.told.get(playlist).is_none_or(|told| told == version)
    }

    /// The songs of a playlist are changed from here.
    pub(super) fn touch(&mut self, playlist: &str) {
        self.touched.insert(playlist.to_owned());
    }

    /// Whether `song` is just being liked or unliked.
    pub(super) fn is_liking(&self, song: &str) -> bool {
        self.liking.iter().any(|known| known == song)
    }

    /// Counts a change to the list at `key`. True when another is on its way.
    fn begin(&mut self, key: &str) -> bool {
        let count = self.unanswered.entry(key.to_owned()).or_default();
        *count += 1;
        *count > 1
    }

    /// One was answered. True when none is left.
    fn finish(&mut self, key: &str) -> bool {
        let Some(count) = self.unanswered.get_mut(key) else { return true };
        *count -= 1;
        let last = *count == 0;
        if last {
            self.unanswered.remove(key);
        }
        last
    }
}

impl Session {
    pub(super) fn act(&mut self, state: &mut State, action: Action) {
        match action {
            Action::Queue { song } => self.line_up(state, song),
            Action::Pin { playlist, pinned } => self.pin(state, &playlist, pinned),
            Action::Save { album, saved } => self.save_album(state, &album, saved),
            Action::Add { playlist, song } => self.put(state, playlist, vec![song]),
            Action::AddLinks { playlist, text } => match catalog::songs_in(&text) {
                songs if songs.is_empty() => state.say(NOT_SONGS, true),
                songs => self.put(state, playlist, songs),
            },
            Action::Remove { playlist: list, song } => {
                let said = Some(fill("Removed from %@", &[self.name_of(&list)]));
                self.make(state, Asked { list, what: What::Remove(song), said, together: Together::default() });
            }
            Action::Move { playlist: list, id, gap } => {
                self.make(state, Asked { list, what: What::Move { id, gap }, said: None, together: Together::default() });
            }
            Action::Locate { song } => self.locate(state, song),
            Action::Create { name, song } => self.create(state, &name, song),
            Action::Keep { song, places } => self.keep_in(state, &song, places),
            Action::More { list, all } => self.load_more(state, &list, all),
            Action::Releases { artist, of, upto } => self.read_releases(state, &artist, of, upto),
            Action::Songs { artist, of, again } => self.look_at(state, artist, of, again),
        }
    }

    // MARK: Asking for a change

    /// A place's name, to say what was done there.
    fn name_of(&self, list: &str) -> &str {
        let kept = self.lists.get(list).and_then(|listed| listed.playlist.as_ref());
        let playlist = uri::id(list, Kind::Playlist).and_then(|id| self.library.playlist(id)).or(kept);
        playlist.map_or_else(|| t("Liked Songs"), |playlist| playlist.name.as_str())
    }

    /// Puts songs at the end of a playlist, but for those it is known to hold.
    fn put(&mut self, state: &mut State, list: String, mut songs: Vec<String>) {
        let Some(playlist) = uri::id(&list, Kind::Playlist).and_then(|id| self.library.playlist(id)) else { return };
        let membership = self.library.membership();
        songs.retain(|song| membership.holds(playlist, song) != Some(true));
        if songs.is_empty() {
            return state.say(fill("Already in %@", &[&playlist.name]), false);
        }
        let said = Some(fill("Added to %@", &[&playlist.name]));
        self.make(state, Asked { list, what: What::Add(songs), said, together: Together::default() });
    }

    /// What the sheet's Done sends: a song into some places and out of others.
    fn keep_in(&mut self, state: &mut State, song: &str, places: Vec<(String, bool)>) {
        let (count, together) = (places.len(), Together::default());
        for (at, (list, kept)) in places.into_iter().enumerate() {
            // Said once, when the last of them is done.
            let said = (at + 1 == count).then(|| match (count, kept) {
                (1, true) => fill("Added to %@", &[self.name_of(&list)]),
                (1, false) => fill("Removed from %@", &[self.name_of(&list)]),
                _ => fill("Saved %@ changes", &[&number(count as i64)]),
            });
            if list == Shown::SONGS {
                self.like(state, song, kept, said, together.clone());
            } else {
                let what = if kept { What::Add(vec![song.to_owned()]) } else { What::Remove(song.to_owned()) };
                self.make(state, Asked { list, what, said, together: together.clone() });
            }
        }
    }

    pub(super) fn set_liked(&mut self, state: &mut State, song: &str, liked: bool) {
        self.like(state, song, liked, None, Together::default());
    }

    fn like(&mut self, state: &mut State, song: &str, liked: bool, said: Option<String>, together: Together) {
        let total = self.library.liked_total();
        let Some(change) = self.library.set_like(song, liked) else { return tell(state, said, &together) };
        self.edits.liking.push(song.to_owned());
        self.checking.retain(|asked| asked != song);
        self.show_kept(state, song);
        self.edits.send(Change::Like(change, total), said, together);
    }

    /// Makes a playlist with a song in it, at once and not on Done, as Spotify does.
    fn create(&mut self, state: &mut State, name: &str, song: String) {
        if !self.client.has_editing_permission() {
            return state.say(NO_PERMISSION, true);
        }
        if std::mem::replace(&mut state.library.places.making, true) {
            return;
        }
        let name = new_playlist_name(name, self.library.playlists().iter().map(|playlist| playlist.name.as_str()));
        self.edits.send(Change::Create { name, song }, None, Together::default());
    }

    /// Changes a playlist: here at once, at Spotify in its turn.
    fn make(&mut self, state: &mut State, asked: Asked) {
        let listed = self.lists.get(&asked.list);
        let waits = listed.is_some_and(|listed| listed.is_reading() || (listed.is_unsure() && matches!(asked.what, What::Move { .. })));
        if waits || self.edits.later.iter().any(|other| other.list == asked.list) {
            self.edits.later.push(asked);
            return;
        }
        if !self.client.has_editing_permission() {
            return state.say(NO_PERMISSION, true);
        }
        let Asked { list: key, what, said, together } = asked;
        let Some(id) = uri::id(&key, Kind::Playlist).map(str::to_owned) else { return };
        let before = listed.map(|listed| (listed.list.checkpoint(), listed.playlist.as_ref().and_then(|playlist| playlist.item_count)));
        let how = match what {
            What::Add(songs) => {
                let unseen = !self.append(state, &key, &songs);
                self.count(&key, songs.len() as i64);
                How::Add { songs, unseen }
            }
            What::Remove(song) => {
                let copies = self.lists.get_mut(&key).map_or(1, |listed| listed.list.remove_uri(&song));
                if let Some(Loadable::Ready(page)) = state.library.collections.get_mut(&key) {
                    page.entries.retain(|entry| entry.track.uri != song);
                }
                self.count(&key, -(copies as i64));
                How::Remove { song, copies }
            }
            What::Move { id, gap } => {
                // A row that isn't there any more, or was put down where it was.
                let Some(listed) = self.lists.get_mut(&key) else { return };
                let Some(from) = listed.list.entries().iter().position(|entry| entry.id as u64 == id) else { return };
                let Some(places) = listed.list.move_entry(from, gap) else { return };
                if let Some(Loadable::Ready(page)) = state.library.collections.get_mut(&key) {
                    let entry = page.entries.remove(from);
                    page.entries.insert(Reorder::row_after(from, gap), entry);
                }
                How::Move(places)
            }
        };
        self.progress(state, &key);
        let listed = self.lists.get(&key).and_then(|listed| listed.playlist.as_ref());
        let version = listed.or_else(|| self.library.playlist(&id)).and_then(|playlist| playlist.snapshot_id.clone());
        self.outdate(&key, &id);
        let follows = self.edits.begin(&key);
        self.edits.send(Change::Songs(Songs { playlist: id, how, version, follows, before }), said, together);
    }

    /// Shows songs at the end of an open list, where they will be. False when that
    /// can't be done from what is known here, and it has to be read again for them.
    fn append(&mut self, state: &mut State, key: &str, songs: &[String]) -> bool {
        // They come with the last page of a list that isn't all here.
        let Some(listed) = self.lists.get(key).filter(|listed| listed.is_whole()) else { return true };
        // A list that ends in a podcast has more places than rows, and the next one isn't the next row's.
        let end = listed.list.positions().last().map_or(0, |last| last + 1);
        let ends = listed.playlist.as_ref().and_then(|playlist| playlist.item_count).is_none_or(|count| count as usize == end);
        let tracks: Option<Vec<_>> = songs.iter().map(|song| self.known(song).cloned()).collect();
        let (Some(tracks), true) = (tracks, ends) else { return false };
        let Some(listed) = self.lists.get_mut(key) else { return true };
        let here = listed.list.entries().len();
        for track in tracks {
            listed.list.append(track, Some(Timestamp::from_unix_seconds(unix_now())));
        }
        if let Some(Loadable::Ready(page)) = state.library.collections.get_mut(key) {
            page.entries.extend(listed.list.entries()[here..].iter().map(catalog::entry));
        }
        true
    }

    /// A song as Spotify described it on one of the pages.
    pub(super) fn known(&self, song: &str) -> Option<&tint_web::Track> {
        let listed = self.lists.values().flat_map(|listed| listed.list.entries()).map(|entry| &entry.track);
        let popular = self.artists.values().flat_map(Known::songs);
        let recent = self.library.recent().iter().map(|played| &played.track);
        listed.chain(popular).chain(self.queries.songs()).chain(recent).find(|track| track.uri == song)
    }

    /// An open playlist has so many songs more, or fewer.
    fn count(&mut self, key: &str, change: i64) {
        let playlist = self.lists.get_mut(key).and_then(|listed| listed.playlist.as_mut());
        if let Some(count) = playlist.and_then(|playlist| playlist.item_count.as_mut()) {
            *count = (i64::from(*count) + change).max(0) as u32;
        }
    }

    /// Makes the changes that waited for the list at `key`, in their order.
    pub(super) fn release(&mut self, state: &mut State, key: &str) {
        let waited: Vec<Asked> = self.edits.later.extract_if(.., |asked| asked.list == key).collect();
        for asked in waited {
            self.make(state, asked);
        }
    }

    // MARK: Spotify's answers

    pub(super) fn made(&mut self, state: &mut State, made: Made, said: Option<String>, together: &Together) {
        self.edits.pending -= 1;
        match made {
            Made::Like(change, total, result) => self.liked(state, change, total, result, said, together),
            Made::Album { uri, saved, result } => self.album_saved(state, &uri, saved, result, said),
            Made::Playlist(song, made) => self.created(state, &song, made),
            Made::Songs { songs, version, elsewhere } => self.edited(state, songs, version, elsewhere, said, together),
        }
    }

    fn liked(&mut self, state: &mut State, change: LikeChange, total: Option<u32>, result: Result<(), ApiError>, said: Option<String>, together: &Together) {
        let song = change.uri().to_owned();
        if let Some(at) = self.edits.liking.iter().position(|known| *known == song) {
            self.edits.liking.remove(at);
        }
        let refused = result.as_ref().err().cloned();
        self.library.finish_like(change, result);
        match refused {
            Some(error) => {
                together.store(true, Ordering::Relaxed);
                self.library.set_liked_total(total);
                self.heard(&error);
                state.say(format!("Liked Songs wasn't changed. {}", connect::message(&error)), true);
            }
            None => {
                self.renew(false);
                tell(state, said, together);
            }
        }
        self.show_kept(state, &song);
    }

    fn edited(&mut self, state: &mut State, songs: Songs, version: Result<String, ApiError>, elsewhere: bool, said: Option<String>, together: &Together) {
        let Songs { playlist: id, how, before, .. } = songs;
        let key = uri::uri(Kind::Playlist, &id);
        let last = self.edits.finish(&key);
        match version {
            Ok(version) => {
                let (added, removed, count): (&[String], &[String], i64) = match &how {
                    How::Add { songs, .. } => (songs, &[], songs.len() as i64),
                    How::Remove { song, copies } => (&[], slice::from_ref(song), -(*copies as i64)),
                    How::Move(_) => (&[], &[], 0),
                };
                let changes = self.library.playlist_edited(&id, &version, added, removed, count);
                if elsewhere {
                    // It holds what somebody else put there as well.
                    self.library.membership_mut().forget(&id);
                }
                if let Some(listed) = self.lists.get_mut(&key) {
                    listed.stale |= elsewhere || matches!(how, How::Add { unseen: true, .. });
                    if let Some(playlist) = &mut listed.playlist {
                        playlist.snapshot_id = Some(version);
                    }
                }
                self.publish(state, changes);
                if !added.is_empty() {
                    self.used(state, &id);
                }
                for song in added.iter().chain(removed) {
                    self.show_kept(state, song);
                }
                tell(state, said, together);
            }
            Err(error) => {
                together.store(true, Ordering::Relaxed);
                self.heard(&error);
                self.undo(state, &key, before.filter(|_| last && !elsewhere));
                match &error {
                    ApiError::Cancelled if elsewhere => state.say(CHANGED_ELSEWHERE, true),
                    // It was made on top of one that was refused, and that has been said.
                    ApiError::Cancelled => {}
                    error => state.say(refusal(error), true),
                }
                if error.status() == Some(404) {
                    self.reload(state);
                }
            }
        }
        self.go_on(state, &key);
    }

    /// Puts an open list back as it was `before` a change that was refused. With
    /// others made on top of it, or by somebody else, it is read again instead.
    fn undo(&mut self, state: &mut State, key: &str, before: Option<(TrackListCheckpoint, Option<u32>)>) {
        let Some(listed) = self.lists.get_mut(key) else { return };
        let Some((songs, count)) = before.filter(|_| !listed.stale) else {
            listed.stale = true;
            return;
        };
        listed.list.restore(songs);
        if let Some(playlist) = &mut listed.playlist {
            playlist.item_count = count;
        }
        self.show_list(state, key);
        self.learn(state, key);
    }

    fn created(&mut self, state: &mut State, song: &str, made: Result<(PlaylistRef, Option<ApiError>), ApiError>) {
        let places = &mut state.library.places;
        // The sheet may be open for another song by now.
        places.making &= places.song != song;
        let refused = match made {
            Ok((playlist, refused)) => {
                let (id, name, version) = (playlist.id.clone(), playlist.name.clone(), playlist.snapshot_id.clone());
                self.library.membership_mut().store(&id, version, refused.is_none().then(|| song.to_owned()));
                let changes = self.library.add_playlist(playlist, unix_now());
                self.vault.save_later(RECENTS, self.library.recents());
                self.publish(state, changes);
                self.show_kept(state, song);
                if refused.is_none() {
                    state.say(fill("Added to %@", &[&name]), false);
                }
                refused
            }
            Err(error) => Some(error),
        };
        if let Some(error) = refused {
            self.heard(&error);
            state.say(refusal(&error), true);
        }
    }

    // MARK: Where a song is kept

    fn kept(&self, song: &str) -> Option<Kept> {
        match self.library.is_liked(song) {
            Some(true) => Some(Kept::Liked),
            _ if self.library.is_saved(song) => Some(Kept::Playlist),
            liked => liked.map(|_| Kept::Nowhere),
        }
    }

    /// Shows where a song is kept, wherever it is listed. True when that is news.
    pub(super) fn show_kept(&self, state: &mut State, song: &str) -> bool {
        let shown = match self.kept(song) {
            Some(kept) => state.saved.set(song, kept),
            None => state.saved.forget(song),
        };
        let listed = state.library.places.song == song && self.place(state);
        shown || listed
    }

    /// Which songs a playlist holds is known, or known anew.
    pub(super) fn review(&self, state: &mut State, id: &str) -> bool {
        let Some(playlist) = self.library.playlist(id) else { return false };
        let membership = self.library.membership();
        state.saved.review(|song, known| match known {
            Kept::Liked => Some(Kept::Liked),
            _ if membership.holds(playlist, song) == Some(true) => Some(Kept::Playlist),
            Kept::Nowhere => Some(Kept::Nowhere),
            Kept::Playlist => self.kept(song),
        })
    }

    /// The playlists themselves are others than they were.
    pub(super) fn review_all(&self, state: &mut State) -> bool {
        state.saved.review(|song, known| if known == Kept::Playlist { self.kept(song) } else { Some(known) })
    }

    /// The sheet has opened for a song: says where it is, and finds out what isn't known.
    fn locate(&mut self, state: &mut State, song: String) {
        if self.library.is_liked(&song).is_none() {
            self.library.request_liked_state(&song, Instant::now());
            self.check_liked();
        }
        if self.library.liked_total().is_none() {
            self.run(|client| Loaded::LikedCount(client.liked_count()));
        }
        state.library.places.song = song;
        // What couldn't be read for the last song is tried again.
        self.edits.unreadable.clear();
        self.ask_names(state);
        self.place(state);
        self.read_on(state);
    }

    /// The playlists the open sheet can't say anything of yet, and that aren't being read.
    fn unread(&self) -> impl Iterator<Item = &PlaylistRef> {
        let (membership, edits) = (self.library.membership(), &self.edits);
        self.library.editable_playlists().into_iter().filter(move |playlist| {
            !membership.is_fresh(playlist) && !edits.reading.contains(&playlist.id) && !edits.unreadable.contains(&playlist.id)
        })
    }

    /// Asks which versions the playlists have, where it is a while ago that Spotify said so: that is
    /// one question for each fifty of them, and those that haven't changed needn't be read. A few are
    /// read as quickly, and where the library is on its way its answer says it.
    fn ask_names(&mut self, state: &State) {
        let recent = self.edits.names.are_recent((state.now, tint_history::now()));
        let comes = self.edits.naming || self.parts > 0;
        if recent || comes || self.answers.is_none() || self.unread().count() <= READS_AT_ONCE {
            return;
        }
        self.edits.naming = true;
        let asked = (state.now, tint_history::now());
        // Whoever asks for the account: Spotify can refuse the list for hours and give the songs of each
        // playlist all the same, and one that has been told to wait asks for nothing else either.
        let client = self.askers.first().cloned().unwrap_or_else(|| apart(&self.client));
        self.run(move |_| Loaded::Named(asked, client.my_playlists()));
    }

    /// Spotify has said so, or won't: then they are read from there.
    pub(super) fn named(
        &mut self,
        state: &mut State,
        asked: (f64, f64),
        playlists: Result<Vec<PlaylistRef>, ApiError>,
    ) -> bool {
        self.edits.naming = false;
        match playlists {
            // The library was asked for since, and has answered.
            Ok(_) if self.edits.names.asked.is_some_and(|newer| newer.0 > asked.0) => {}
            Ok(playlists) => {
                for playlist in &playlists {
                    let Some(version) = &playlist.snapshot_id else { continue };
                    let known = self.library.playlist(&playlist.id);
                    let changed = known.is_some_and(|known| known.snapshot_id.as_ref() != Some(version));
                    // This may be from before a change that was made here.
                    if changed && !self.edits.touched.contains(&playlist.id) {
                        self.library.playlist_edited(&playlist.id, version, &[], &[], 0);
                        self.library.membership_mut().forget(&playlist.id);
                    }
                }
                self.edits.name(&playlists, asked);
            }
            Err(error) => self.heard(&error),
        }
        self.read_on(state);
        self.place(state)
    }

    /// Fills in what the open sheet lists. A row keeps its place from when it came
    /// up, so it isn't gone from under the pointer; a playlist made meanwhile goes
    /// under Liked Songs. True when anything changed.
    pub(super) fn place(&self, state: &mut State) -> bool {
        let places = &mut state.library.places;
        if places.song.is_empty() {
            return false;
        }
        let membership = self.library.membership();
        let liked = Place { uri: Shown::SONGS.into(), title: "Liked Songs".into(), art: None, count: self.library.liked_total(), holds: self.library.is_liked(&places.song) };
        let mut list = vec![liked];
        list.extend(self.library.editable_playlists().into_iter().map(|playlist| {
            // Nothing says that a song isn't where it couldn't be looked for, and putting it there works.
            let unread = self.edits.unreadable.contains(&playlist.id).then_some(false);
            Place {
                uri: playlist.uri.clone(),
                title: playlist.name.clone(),
                art: catalog::art(&playlist.images),
                count: playlist.item_count,
                holds: membership.holds(playlist, &places.song).or(unread),
            }
        }));
        let stood: HashMap<&str, usize> = places.list.iter().enumerate().map(|(at, place)| (place.uri.as_str(), at)).collect();
        list.sort_by_key(|place| stood.get(place.uri.as_str()).copied().unwrap_or(0));
        let changed = places.list != list;
        places.list = list;
        changed
    }

    /// Reads the playlists the open sheet can't say anything of yet, a few at a time. Those that are
    /// still of the version they were kept with aren't asked for.
    pub(super) fn read_on(&mut self, state: &State) {
        if state.library.places.song.is_empty() || self.edits.naming {
            return;
        }
        let free = READS_AT_ONCE.saturating_sub(self.edits.reading.len());
        let next = self.unread().take(free).map(|playlist| (playlist.id.clone(), playlist.snapshot_id.clone()));
        let next: Vec<_> = next.collect();
        let recent = self.edits.names.are_recent((state.now, tint_history::now()));
        for (id, version) in next {
            self.edits.reading.insert(id.clone());
            // A song shown unticked where it is would be added a second time.
            let (names, edits) = (&self.edits.names.versions, &self.edits);
            let trusted = |version: &String| recent && names.get(&id) == Some(version) && edits.may_keep(&id, version);
            let named = version.clone().filter(trusted);
            let kept = self.answers.clone().zip(named);
            self.run(move |client| match kept.and_then(|(answers, version)| answers.songs(&id, &version)) {
                Some(songs) => Loaded::Songs(id, version, Ok(songs), None),
                None => {
                    // Before the first page: they can take long to come, and that one is no younger for it.
                    let asked = SystemTime::now();
                    Loaded::Songs(id.clone(), version, client.playlist_uris(&id), Some(asked))
                }
            });
        }
    }

    /// Keeps the songs of a playlist for the next run, unless they may be of another version by now.
    fn keep_songs(&self, id: &str, version: Option<&str>, songs: &[String], asked: SystemTime) {
        let (Some(answers), Some(version)) = (&self.answers, version) else { return };
        let known = self.library.playlist(id).and_then(|playlist| playlist.snapshot_id.as_deref());
        if known == Some(version) && self.edits.may_keep(id, version) {
            answers.set_songs(id, version, songs, asked);
        }
    }

    /// A playlist was read for the sheet. If Spotify was `asked` for it, it is kept: what was kept already
    /// is no younger for being read.
    pub(super) fn read(
        &mut self,
        state: &mut State,
        id: String,
        version: Option<String>,
        songs: Result<Vec<String>, ApiError>,
        asked: Option<SystemTime>,
    ) -> bool {
        self.edits.reading.remove(&id);
        let reviewed = match songs {
            Ok(songs) => {
                if let Some(asked) = asked {
                    self.keep_songs(&id, version.as_deref(), &songs, asked);
                }
                self.library.membership_mut().store(&id, version, songs);
                self.review(state, &id)
            }
            Err(error) => {
                self.heard(&error);
                self.edits.unreadable.insert(id);
                false
            }
        };
        self.read_on(state);
        self.place(state) || reviewed
    }

    // MARK: The sidebar and what plays next

    fn pin(&mut self, state: &mut State, playlist: &str, pinned: bool) {
        let Some(id) = uri::id(playlist, Kind::Playlist).filter(|id| self.library.is_pinned(id) != pinned) else { return };
        self.library.toggle_pin(id);
        self.vault.save_later(PREFS, self.library.prefs());
        state.library.pinned = catalog::pinned(&self.library);
    }

    /// A playlist was played from or added to, or an album played from or opened: it is the one
    /// used last.
    pub(super) fn used(&mut self, state: &mut State, id: &str) {
        let (changes, fresh) = self.library.note_used(id, unix_now());
        if fresh {
            self.vault.save_later(RECENTS, self.library.recents());
        }
        let on = state.nav.current();
        if changes == LibraryChanges::SAVED_ALBUMS && matches!(on, Route::Home | Route::Albums) {
            self.albums_moved = Some(on.clone());
            return;
        }
        self.publish(state, changes);
    }

    /// Puts a song after the one that plays, wherever that is.
    fn line_up(&mut self, state: &mut State, song: String) {
        let idle = self.aside.is_none() && !self.playing_here;
        if idle {
            // Its answer says how that went.
            if let Some(device) = self.device.clone() {
                self.commanded();
                self.worker.send(Job::LineUp(device, song));
                return;
            }
            if self.asleep {
                self.wake_for(state, crate::remote::Control::Queue(song));
                return;
            }
        }
        let taken = if let Some(here) = self.here.as_mut().filter(|_| self.aside.is_none() && self.playing_here) {
            self.ahead.grown(state.now);
            here.queue(state, &song)
        } else {
            false
        };
        self.lined_up(state, match taken {
            true => Ok(()),
            false if idle => Err(connect::player_message(&ApiError::Http { status: 404, message: String::new() })),
            false => Err(t("Couldn't add this song to the queue.").into()),
        });
    }

    pub(super) fn lined_up(&mut self, state: &mut State, result: Result<(), String>) {
        match result {
            Ok(()) => {
                state.say(t("Added to the queue"), false);
                if state.toolbar.open == Some(ConnectSection::Queue) {
                    self.panel.refresh(state, &self.worker);
                }
            }
            Err(words) => state.say(words, true),
        }
    }

    /// Changes Spotify hasn't been told of yet. The program is ending: what is
    /// handed back hangs up when the last of them is made.
    pub fn unfinished(&mut self) -> Option<Receiver<()>> {
        let waited = std::mem::take(&mut self.edits.later);
        let any = !waited.is_empty();
        for Asked { list, what, said, together } in waited {
            let how = match what {
                What::Add(songs) => How::Add { songs, unseen: true },
                What::Remove(song) => How::Remove { song, copies: 0 },
                // Whether its places are the playlist's isn't known, and it might move another song.
                What::Move { .. } => continue,
            };
            if let Some(playlist) = uri::id(&list, Kind::Playlist).map(str::to_owned) {
                // These don't pass through `outdate`.
                if let Some(answers) = &self.answers {
                    answers.forget_songs(&playlist);
                }
                self.edits.send(Change::Songs(Songs { playlist, how, version: None, follows: false, before: None }), said, together);
            }
        }
        if any {
            // The program may be gone before the disk has heard of it.
            self.vault.flush();
        }
        self.edits.lane = None;
        self.edits.end.take().filter(|_| self.edits.pending > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_versions_spotify_named_count_for_a_minute_on_both_clocks() {
        assert!(!Names::default().are_recent((0.0, 0.0)), "it hasn't named any");
        let names = Names::of(&[], (100.0, 5_000.0));
        // Awake all the time, asleep for most of it, and with a clock that was put back.
        let (lately, long_ago) = ([(100.0, 5_000.0), (159.0, 5_059.0)], [(160.0, 5_060.0), (110.0, 9_000.0), (110.0, 4_000.0)]);
        for (now, recent) in lately.map(|now| (now, true)).into_iter().chain(long_ago.map(|now| (now, false))) {
            assert_eq!(names.are_recent(now), recent, "{now:?}");
        }
    }
}
