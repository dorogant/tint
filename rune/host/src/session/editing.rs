//! Changing the library: what is liked, what the listener's playlists hold and in
//! which order, and which of them stand in the sidebar.
//!
//! A change shows at once. Spotify is told by one thread, one change after another,
//! so what was asked for first happens first. What it refuses is put back and said.
//! A playlist somebody changed elsewhere meanwhile is read again, and nothing is
//! moved in it by places that aren't its own any more.

use super::{Known, Loaded, PREFS, RECENTS, Session};
use crate::catalog;
use crate::connect::{self, Job};
use crate::remote::{Remote, changes};
use rune::Waker;
use std::collections::{HashMap, HashSet};
use std::slice;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Instant;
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

const NO_PERMISSION: &str = "Tint needs your permission to change playlists. Connect Spotify again in Settings, under Account.";
const CHANGED_ELSEWHERE: &str = "This playlist has just been changed somewhere else. Try again.";
const NOT_SONGS: &str = "Only links to Spotify songs can be added to a playlist.";

/// How many songs Spotify takes into a playlist in one go. More are sent a go at a time, for
/// what it has taken stays when a later one is refused.
const ADDED_AT_ONCE: usize = 100;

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
    Like(LikeChange),
    Album { uri: String, saved: bool },
    Artist { uri: String, followed: bool },
    Create { name: String, song: Option<String> },
    /// The playlist's ID, and what it is called from now on.
    Rename { id: String, name: String },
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
    Like(LikeChange, Result<(), ApiError>),
    Album { uri: String, saved: bool, result: Result<(), ApiError> },
    Artist { uri: String, followed: bool, result: Result<(), ApiError> },
    /// The playlist for a song, and why the song isn't in it, if it isn't.
    Playlist(Option<String>, Result<(PlaylistRef, Option<ApiError>), ApiError>),
    Renamed { id: String, name: String, result: Result<(), ApiError> },
    Songs {
        songs: Songs,
        /// The version the change made.
        version: Result<String, ApiError>,
        /// Refused after so many of the songs were in, and the version with those.
        part: Option<(usize, String)>,
        /// Somebody had changed the playlist since the version on screen.
        elsewhere: bool,
        /// Or may have, for all anybody knows.
        doubted: bool,
    },
}

/// What the last change left a playlist as, on the thread that makes them.
struct Left {
    version: Option<String>,
    /// The places on screen aren't the playlist's: a change was refused, or somebody
    /// else had made one. Nothing is moved by them.
    astray: bool,
    /// It was somebody else, which the listener has to be told where nothing is moved.
    elsewhere: bool,
}

fn keep(client: &Client, uri: &String, kept: bool) -> Result<(), ApiError> {
    let uris = slice::from_ref(uri);
    if kept { client.save_to_library(uris) } else { client.remove_from_library(uris) }
}

/// `keep` for a song or an album. Where nobody knows whether that was done, Spotify is asked at once: no later look at
/// them does.
fn keep_surely(client: &Client, uri: &String, kept: bool) -> Result<(), ApiError> {
    let made = keep(client, uri, kept);
    let done = || client.library_contains(slice::from_ref(uri)).is_ok_and(|now| now.iter().any(|(_, now)| *now == kept));
    if made.as_ref().is_err_and(is_open) && done() { Ok(()) } else { made }
}

impl Edit {
    fn run(self, client: &Client, remote: &mut Remote, left: &mut HashMap<String, Left>) -> Loaded {
        let made = match self.change {
            Change::Like(change) => {
                let result = keep_surely(client, &change.uri().to_owned(), change.liked());
                Made::Like(change, result)
            }
            Change::Album { uri, saved } => Made::Album { result: keep_surely(client, &uri, saved), uri, saved },
            // Spotify has them in the library as it has the albums. One whose answer was lost is asked about at the
            // next look at them (`doubt_of`).
            Change::Artist { uri, followed } => Made::Artist { result: keep(client, &uri, followed), uri, followed },
            Change::Create { name, song } => {
                let made = client.create_playlist(&name).map(|mut playlist| {
                    let Some(song) = &song else { return (playlist, None) };
                    let added = client.add_to_playlist(&playlist.id, slice::from_ref(song), None);
                    if let Ok(version) = &added {
                        (playlist.snapshot_id, playlist.item_count) = (Some(version.clone()), Some(1));
                    }
                    (playlist, added.err())
                });
                Made::Playlist(song, made)
            }
            Change::Rename { id, name } => Made::Renamed { result: client.rename_playlist(&id, &name), id, name },
            Change::Songs(songs) => songs.send(client, remote, left),
        };
        Loaded::Made(Box::new(made), self.said, self.together)
    }
}

/// Whether Spotify may have done what it was asked, though it didn't say so.
fn is_open(error: &ApiError) -> bool {
    matches!(error, ApiError::Network(_) | ApiError::Decode(_) | ApiError::Http { status: 500.., .. })
}

impl Songs {
    fn send(self, client: &Client, remote: &mut Remote, left: &mut HashMap<String, Left>) -> Made {
        let id = self.playlist.as_str();
        let (version, astray, mut elsewhere, mut now) = match left.remove(id).filter(|_| self.follows) {
            Some(Left { version, astray, elsewhere }) => (version.clone(), astray, elsewhere, version.filter(|_| !astray)),
            None => {
                // Where Spotify won't tell the version, the change is made all the same.
                let now = remote.version(client, id, self.version.as_deref()).ok();
                let elsewhere = now.is_some() && self.version.is_some() && now != self.version;
                (self.version.clone(), false, elsewhere, now)
            }
        };
        let astray = astray || elsewhere;
        // The connection may break once a change is made. Another version than before says that it was:
        // told that it wasn't, the listener would put the song in once more. The list is read again then.
        let mut doubted = false;
        let mut settle = |made: Result<String, ApiError>| {
            let made = match made {
                Err(error) if is_open(&error) && now.is_some() => match remote.version(client, id, now.as_deref()) {
                    Ok(then) if now.as_ref() != Some(&then) => {
                        doubted = true;
                        Ok(then)
                    }
                    _ => Err(error),
                },
                made => made,
            };
            if let Ok(made) = &made {
                // It may have come on top of somebody else's, which Spotify hadn't named: then it isn't the next one.
                let before = now.as_deref().or(version.as_deref()).and_then(changes);
                match before.zip(changes(made)) {
                    Some((before, made)) => elsewhere |= made > before + 1,
                    None => doubted |= now.is_none(),
                }
                now = Some(made.clone());
            }
            made
        };
        let mut part = None;
        let made = match &self.how {
            How::Move(_) if astray => Err(ApiError::Cancelled),
            How::Move(places) => settle(client.reorder_playlist(id, places.range_start, places.insert_before, version.as_deref())),
            How::Remove { song, .. } => settle(client.remove_from_playlist(id, slice::from_ref(song), None)),
            How::Add { songs, .. } => songs.chunks(ADDED_AT_ONCE).try_fold(String::new(), |_, some| {
                let version = settle(client.add_to_playlist(id, some, None))?;
                let before = part.take().map_or(0, |(count, _)| count);
                part = Some((before + some.len(), version.clone()));
                Ok(version)
            }),
        };
        part.take_if(|_| made.is_ok());
        let after = made.as_ref().ok().or(part.as_ref().map(|(_, version)| version)).cloned().or(version);
        let astray = astray || elsewhere || doubted || made.is_err();
        left.insert(id.to_owned(), Left { version: after, astray, elsewhere: elsewhere || doubted });
        Made::Songs { songs: self, version: made, part, elsewhere, doubted }
    }
}

/// A playlist that was given another name.
struct Named {
    name: String,
    /// What Spotify calls it, as far as it has answered.
    there: String,
    /// How many of its names are on their way.
    pending: usize,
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
    /// Songs whose like or unlike hasn't been answered, and those whose was while a page of Liked Songs was on its
    /// way: that page may be from before it.
    liking: Vec<String>,
    overtook: Vec<String>,
    /// Songs that Spotify may have liked or unliked though it wasn't heard of. They are shown as they were before.
    doubted: Vec<String>,
    /// Changes that wait for a page of their list, or to know its version.
    later: Vec<Asked>,
    /// What a playlist took of songs whose rest was refused: they are likely to be sent again.
    taken: HashMap<String, Vec<String>>,
    /// Playlists whose songs are being read, and those whose songs couldn't be.
    reading: HashSet<String>,
    unreadable: HashSet<String>,
    /// By the playlist's ID, those whose name is on its way, or was while the library was being read.
    named: HashMap<String, Named>,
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
            overtook: Vec::new(),
            doubted: Vec::new(),
            later: Vec::new(),
            taken: HashMap::new(),
            reading: HashSet::new(),
            unreadable: HashSet::new(),
            named: HashMap::new(),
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

    /// Whether `song` is just being liked or unliked, or was since the page of Liked Songs was asked for that has come.
    pub(super) fn is_liking(&self, song: &str) -> bool {
        self.liking.iter().chain(&self.overtook).any(|known| known == song)
    }

    /// No page of Liked Songs is on its way any more.
    pub(super) fn caught_up(&mut self) {
        self.overtook.clear();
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
            Action::ChooseCover { playlist, file } => self.choose_cover(state, playlist, file),
            Action::CancelCover => self.cancel_cover(state),
            Action::Save { album, saved } => self.save_album(state, &album, saved),
            Action::Follow { artist, followed } => self.follow_artist(state, &artist, followed),
            Action::Artists => self.open_artists(state, true),
            // The browser is the window's (`Live`).
            Action::Allow(_) | Action::SaveCover => {}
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
            Action::Rename { playlist, name } => self.rename(state, &playlist, name),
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
        let taken = self.edits.taken.get(&list).map_or(&[][..], Vec::as_slice);
        songs.retain(|song| !membership.holds(playlist, song).unwrap_or_else(|| taken.contains(song)));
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
        let Some(change) = self.library.set_like(song, liked) else { return tell(state, said, &together) };
        self.edits.liking.push(song.to_owned());
        self.checking.retain(|asked| asked != song);
        self.show_kept(state, song);
        self.edits.send(Change::Like(change), said, together);
    }

    /// Makes a playlist with a song in it, at once and not on Done, as Spotify does.
    fn create(&mut self, state: &mut State, name: &str, song: Option<String>) {
        if !self.client.has_editing_permission() {
            return state.say(NO_PERMISSION, true);
        }
        // The sheet's button can be pressed twice. The sidebar's field is gone with its name.
        if song.is_some() && std::mem::replace(&mut state.library.places.making, true) {
            return;
        }
        let name = new_playlist_name(name, self.library.playlists().iter().map(|playlist| playlist.name.as_str()));
        self.edits.send(Change::Create { name, song }, None, Together::default());
    }

    /// Only its owner may, whoever else puts songs in it.
    fn rename(&mut self, state: &mut State, list: &str, name: String) {
        let me = self.library.profile().map(|me| me.id.as_str());
        let playlist = uri::id(list, Kind::Playlist).and_then(|id| self.library.playlist(id));
        let Some(playlist) = playlist.filter(|playlist| me == Some(&playlist.owner.id) && playlist.name != name) else { return };
        if !self.client.has_editing_permission() {
            return state.say(NO_PERMISSION, true);
        }
        let (id, there) = (playlist.id.clone(), playlist.name.clone());
        let named = self.edits.named.entry(id.clone()).or_insert(Named { name: String::new(), there, pending: 0 });
        named.name.clone_from(&name);
        named.pending += 1;
        self.call(state, &id, &name);
        self.edits.send(Change::Rename { id, name }, None, Together::default());
    }

    /// Shows a playlist's name wherever it stands.
    fn call(&mut self, state: &mut State, id: &str, name: &str) {
        let changes = self.library.rename_playlist(id, name);
        self.publish(state, changes);
        self.renamed(state);
        self.place(state);
    }

    /// The library was read, and may have names from before the ones that were given here.
    pub(super) fn call_again(&mut self) {
        for (id, named) in &self.edits.named {
            self.library.rename_playlist(id, &named.name);
        }
    }

    /// All of it was: the next that is read is from after them.
    pub(super) fn forget_names(&mut self) {
        self.edits.named.retain(|_, named| named.pending > 0);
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
                let Some(listed) = self.lists.get_mut(&key) else { return };
                // The list was read again while this waited for it, and its rows have other numbers.
                let from = listed.list.entries().iter().position(|entry| entry.id as u64 == id);
                let Some(from) = from else { return state.say(CHANGED_ELSEWHERE, true) };
                // It was put down where it was.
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
            Made::Like(change, result) => self.liked(state, change, result, said, together),
            Made::Album { uri, saved, result } => self.album_saved(state, &uri, saved, result, said),
            Made::Artist { uri, followed, result } => self.artist_followed(state, &uri, followed, result, said),
            Made::Playlist(song, made) => self.created(state, song.as_deref(), made),
            Made::Renamed { id, name, result } => self.name_answered(state, &id, name, result),
            Made::Songs { songs, version, part, elsewhere, doubted } => self.edited(state, songs, (version, part), (elsewhere, doubted), said, together),
        }
    }

    fn liked(&mut self, state: &mut State, change: LikeChange, result: Result<(), ApiError>, said: Option<String>, together: &Together) {
        let song = change.uri().to_owned();
        if let Some(at) = self.edits.liking.iter().position(|known| *known == song) {
            self.edits.liking.remove(at);
        }
        if self.lists.get(Shown::SONGS).is_some_and(|listed| listed.is_reading()) {
            self.edits.overtook.push(song.clone());
        }
        let refused = result.as_ref().err().cloned();
        self.library.finish_like(change, result);
        self.edits.doubted.retain(|known| *known != song);
        match refused {
            Some(error) => {
                if is_open(&error) {
                    self.edits.doubted.push(song.clone());
                }
                together.store(true, Ordering::Relaxed);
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

    /// Asks how the likes came out whose answers were lost.
    pub(super) fn settle_likes(&self) {
        let songs = self.edits.doubted.clone();
        if !songs.is_empty() {
            self.run(move |client| Loaded::Likes(client.library_contains(&songs)));
        }
    }

    pub(super) fn likes_settled(&mut self, state: &mut State, answer: Result<Vec<(String, bool)>, ApiError>) {
        let flags = answer.unwrap_or_else(|error| {
            self.heard(&error);
            Vec::new()
        });
        for (song, liked) in flags {
            // One that was pressed again since is as that comes out.
            let doubted = self.edits.doubted.iter().position(|known| *known == song).filter(|_| !self.edits.is_liking(&song));
            let Some(at) = doubted else { continue };
            self.edits.doubted.remove(at);
            if let Some(change) = self.library.set_like(&song, liked) {
                self.library.finish_like(change, Ok(()));
                self.show_kept(state, &song);
            }
        }
    }

    fn edited(&mut self, state: &mut State, songs: Songs, made: (Result<String, ApiError>, Option<(usize, String)>), others: (bool, bool), said: Option<String>, together: &Together) {
        let ((version, part), (elsewhere, doubted)) = (made, others);
        let unsure = elsewhere || doubted;
        let Songs { playlist: id, how, before, .. } = songs;
        let key = uri::uri(Kind::Playlist, &id);
        let last = self.edits.finish(&key);
        let whole = part.is_none();
        let (error, version) = match version {
            Ok(version) => (None, Some(version)),
            Err(error) => (Some(error), part.as_ref().map(|(_, version)| version.clone())),
        };
        if let Some(version) = version {
            let (added, removed, count): (&[String], &[String], i64) = match &how {
                How::Add { songs, .. } => {
                    let count = part.as_ref().map_or(songs.len(), |(count, _)| *count);
                    (&songs[..count], &[], count as i64)
                }
                How::Remove { song, copies } => (&[], slice::from_ref(song), -(*copies as i64)),
                How::Move(_) => (&[], &[], 0),
            };
            let changes = self.library.playlist_edited(&id, &version, added, removed, count);
            if unsure {
                // It holds what somebody else put there as well.
                self.library.membership_mut().forget(&id);
            }
            if let Some(listed) = self.lists.get_mut(&key) {
                listed.stale |= unsure || matches!(how, How::Add { unseen: true, .. });
                if let Some(playlist) = &mut listed.playlist {
                    playlist.snapshot_id = Some(version);
                }
            }
            self.publish(state, changes);
            if !added.is_empty() {
                self.used(state, &id);
            }
            self.edits.taken.remove(&key);
            if !whole {
                self.edits.taken.insert(key.clone(), added.to_vec());
            }
            for song in added.iter().chain(removed) {
                self.show_kept(state, song);
            }
        }
        match error {
            // Its places were those of the songs there are by now, and it may have moved another one.
            None if elsewhere && matches!(how, How::Move(_)) => state.say(CHANGED_ELSEWHERE, true),
            None => tell(state, said, together),
            Some(error) => {
                together.store(true, Ordering::Relaxed);
                self.heard(&error);
                self.undo(state, &key, before.filter(|_| last && !unsure && whole));
                match (&error, &how, part) {
                    (ApiError::Cancelled, ..) if elsewhere => state.say(CHANGED_ELSEWHERE, true),
                    // It was made on top of one that was refused, and that has been said.
                    (ApiError::Cancelled, ..) => {}
                    (error, How::Add { songs, .. }, Some((count, _))) => {
                        self.count(&key, count as i64 - songs.len() as i64);
                        state.say(format!("Only {count} of {} songs were added. {}", songs.len(), connect::message(error)), true);
                    }
                    (error, ..) => state.say(refusal(error), true),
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

    fn created(&mut self, state: &mut State, song: Option<&str>, made: Result<(PlaylistRef, Option<ApiError>), ApiError>) {
        let places = &mut state.library.places;
        // The sheet may be open for another song by now, and has no part in a playlist without one.
        places.making &= song.is_none_or(|song| places.song != song);
        let refused = match made {
            Ok((playlist, refused)) => {
                let (id, name, version) = (playlist.id.clone(), playlist.name.clone(), playlist.snapshot_id.clone());
                self.library.membership_mut().store(&id, version, song.filter(|_| refused.is_none()).map(str::to_owned));
                let changes = self.library.add_playlist(playlist, unix_now());
                if self.parts > 0 {
                    self.made.push(id);
                }
                self.vault.save_later(RECENTS, self.library.recents());
                self.publish(state, changes);
                match song {
                    Some(song) => {
                        self.show_kept(state, song);
                        if refused.is_none() {
                            state.say(fill("Added to %@", &[&name]), false);
                        }
                    }
                    None => state.say(fill("Created “%@”", &[&name]), false),
                }
                refused
            }
            Err(error) => {
                // It may be there all the same, and would be made once more.
                if is_open(&error) {
                    self.reload(state);
                }
                Some(error)
            }
        };
        if let Some(error) = refused {
            self.heard(&error);
            state.say(refusal(&error), true);
        }
    }

    fn name_answered(&mut self, state: &mut State, id: &str, name: String, result: Result<(), ApiError>) {
        let Some(named) = self.edits.named.get_mut(id) else { return };
        named.pending -= 1;
        let last = named.pending == 0;
        let Err(error) = result else {
            named.there = name;
            if last && self.parts == 0 {
                self.edits.named.remove(id);
            }
            return;
        };
        // One that was typed since stays, until that is answered.
        if last && let Some(named) = self.edits.named.remove(id) {
            self.call(state, id, &named.there);
        }
        self.heard(&error);
        state.say(refusal(&error), true);
        // It may be called that all the same, or be gone.
        if is_open(&error) || error.status() == Some(404) {
            self.reload(state);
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
        self.place(state);
        self.read_on(state);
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

    /// Reads the playlists the open sheet can't say anything of yet, a few at a time.
    pub(super) fn read_on(&mut self, state: &State) {
        if state.library.places.song.is_empty() {
            return;
        }
        let (membership, edits) = (self.library.membership(), &self.edits);
        let unread = |playlist: &&PlaylistRef| !membership.is_fresh(playlist) && !edits.reading.contains(&playlist.id) && !edits.unreadable.contains(&playlist.id);
        let free = READS_AT_ONCE.saturating_sub(edits.reading.len());
        let next: Vec<_> = self.library.editable_playlists().into_iter().filter(unread).take(free).map(|playlist| (playlist.id.clone(), playlist.snapshot_id.clone())).collect();
        for (id, version) in next {
            self.edits.reading.insert(id.clone());
            self.run(move |client| {
                let songs = client.playlist_uris(&id);
                Loaded::Songs(id, version, songs)
            });
        }
    }

    /// A playlist was read for the sheet.
    pub(super) fn read(&mut self, state: &mut State, id: String, version: Option<String>, songs: Result<Vec<String>, ApiError>) -> bool {
        self.edits.reading.remove(&id);
        let reviewed = match songs {
            Ok(songs) => {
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
            state.library.used = self.uses();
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
        self.mixing.queued.insert(song.clone());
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
        for Asked { list, what, said, together } in std::mem::take(&mut self.edits.later) {
            let how = match what {
                What::Add(songs) => How::Add { songs, unseen: true },
                What::Remove(song) => How::Remove { song, copies: 0 },
                // Whether its places are the playlist's isn't known, and it might move another song.
                What::Move { .. } => continue,
            };
            if let Some(playlist) = uri::id(&list, Kind::Playlist).map(str::to_owned) {
                self.edits.send(Change::Songs(Songs { playlist, how, version: None, follows: false, before: None }), said, together);
            }
        }
        self.edits.lane = None;
        self.edits.end.take().filter(|_| self.edits.pending > 0)
    }
}
