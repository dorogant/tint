//! The pages: what is asked for when one opens, and how its songs come in.
//!
//! A list loads as far as it is looked at. Loading all of it first took over sixty
//! requests for three thousand liked songs, and Spotify counts them. Finding and
//! sorting need the whole of a list, and ask for it.
//!
//! A page of songs and a change to their list both count places in it. For one
//! list they take turns: a change waits for the page that is on its way, and the
//! next page for the answer to a change (`go_on`).

use super::releases::{Front, Reading, first};
use super::{Loaded, Session, top};
use crate::catalog;
use crate::connect;
use std::collections::HashSet;
use std::thread;
use tint_ui::app::State;
use tint_ui::model::{Collection, CollectionKind, Entry, Kept, Library as Shown, Loadable, Play};
use tint_ui::navigation::{Route, Service};
use tint_web::uri::{self, Kind};
use tint_web::{Album, ApiError, Artist, PageRequest, Paging, PlaylistItem, PlaylistRef, PopularSongs, SavedAlbum, SavedTrack, TrackEntry, TrackList};

/// Pages kept once left, so going back shows them at once. A long playlist is
/// a few megabytes of rows; the oldest page goes when a thirteenth is opened.
const PAGES_KEPT: usize = 12;

/// Home is asked for again when it is opened this many seconds after it was
/// last loaded: what was played since belongs on it.
const HOME_KEEPS: f64 = 600.0;

/// So long Spotify isn't asked again whether another album was saved.
const ALBUMS_KEEP: f64 = 30.0;

/// So is Spotify's ranking on Stats. Spotify works it out about once a day.
const RANKING_KEEPS: f64 = 3600.0;

/// A page that was asked for as the press on it began isn't asked for again when it opens, unless
/// that press took longer than this, in seconds.
const PRESS: f64 = 2.0;

/// How much of a list that is read again has to be back before it takes the place
/// of what is on screen, in songs. All of a long list would be dozens of requests.
const REFILL: usize = 500;

/// What a page says that came without some of its songs.
const SHORT: &str = "The rest couldn't be loaded.";

/// A song picked on an artist's page is to have this many after it, about as many as
/// Spotify tells of its queue.
const COMPANY: usize = 20;

/// A list that loads a page at a time: a playlist, or Liked Songs.
pub(super) struct Listed {
    /// None for Liked Songs. Its `snapshot_id` is the version the songs here are of.
    pub(super) playlist: Option<PlaylistRef>,
    pub(super) list: TrackList,
    /// Which reading of the list this is. A page of songs asked for an earlier one
    /// would otherwise land in the middle of this one.
    serial: u64,
    /// The listener looks for something in it, or sorts it: it loads to its end.
    all: bool,
    /// The next songs were asked for while it wasn't their turn.
    wanted: bool,
    /// Spotify has it otherwise than it is here. It is read again when it is next
    /// in view and no change to it is on its way.
    pub(super) stale: bool,
    /// It is being read again: what is on screen stays until this many songs are here.
    refill: Option<usize>,
    /// Which version Spotify has is being asked.
    asking: bool,
    /// It has said so, and the songs here are of that version.
    sure: bool,
    /// Where the first of them are kept for the next run, the version they are of is noted as
    /// well. Or they have been changed here since, and none is until they are read again.
    noted: bool,
    /// The first of them are those that were kept, of a version noted long enough ago that Spotify has no
    /// songs from before it any more, and nothing was changed in them here. Only then the ones behind
    /// them are kept, and looked for before Spotify is asked (`Answers::note`).
    pub(super) settled: bool,
    /// Liked Songs may have songs at its top that aren't here, and is to be asked.
    renew: bool,
    /// It has been asked.
    renewing: bool,
}

impl Listed {
    /// Its songs are being read, or read again: a change made now would count places
    /// in a list that isn't the one on screen.
    pub(super) fn is_reading(&self) -> bool {
        self.list.is_loading() || self.refill.is_some()
    }

    /// Nobody knows yet which version its songs are of.
    pub(super) fn is_unsure(&self) -> bool {
        self.asking
    }

    /// Whether `play` starts at a song of Liked Songs with few after it and more to come.
    pub(super) fn is_near_end(&self, play: &Play) -> bool {
        let Play::InContext { context, track, index } = play else { return false };
        let same = |entry: &&TrackEntry| entry.track.uri == track.uri;
        let rows = self.list.entries();
        let row = index.and_then(|index| rows.get(index)).filter(same).or_else(|| rows.iter().find(same));
        context == Shown::SONGS && row.is_some_and(|row| self.list.near_end(row.id))
    }

    /// All of its songs are here.
    pub(super) fn is_whole(&self) -> bool {
        !self.list.has_more() && !self.is_reading() && self.list.error().is_none()
    }
}

/// An artist whose page is kept, to find more of their songs and releases by.
pub(super) struct Known {
    pub(super) artist: Artist,
    pub(super) popular: PopularSongs,
    /// Albums to go on with after the popular songs, by ID, until their songs are here.
    pub(super) albums: Vec<String>,
    /// The songs of those that were asked for. The page doesn't show them.
    pub(super) beyond: Vec<tint_web::Track>,
    /// More songs to go on with are on their way.
    pub(super) asked: bool,
    pub(super) reading: Reading,
    /// The page is only what was kept, this, and Spotify hasn't answered yet.
    pub(super) kept: Option<Box<Front>>,
}

impl Known {
    /// The songs on their page.
    pub(super) fn songs(&self) -> &[tint_web::Track] {
        self.popular.tracks()
    }
}

/// A question for Spotify: which version of a playlist it has.
pub(super) struct Version {
    key: String,
    playlist: String,
    serial: u64,
    /// The songs were here before it was asked, and may be of another version.
    again: bool,
}

impl Session {
    /// A press has begun on the way to a page. What isn't here of it is asked for now, before it
    /// shows. If it never does, it is one more page that is kept.
    pub(super) fn expect(&mut self, state: &mut State, route: &Route) {
        let Some(key) = route.source(Service::Spotify) else { return };
        // The rest is seen to when it opens: what is here may have changed since.
        if !matches!(state.library.collection(&key), Loadable::Idle) {
            return;
        }
        let showing = self.showing.take();
        match route {
            Route::Songs => self.open_songs(state),
            Route::Playlist(id) => self.open_playlist(state, id),
            Route::Album(id) => self.open_album(state, id),
            Route::Artist(id) | Route::Releases(id) => self.open_artist(state, id),
            _ => {}
        }
        self.showing = None;
        // The one that shows is still the last to go.
        if let Some(showing) = showing {
            self.keep(state, &showing);
        }
        self.expected = Some((key, state.now));
    }

    /// Whether the list `key`, which opens now, was asked for as the press on it began: nothing can
    /// have changed in it since.
    fn is_expected(&mut self, state: &State, key: &str) -> bool {
        self.expected.take().is_some_and(|(expected, since)| expected == key && state.now - since < PRESS)
    }

    pub(super) fn show(&mut self, state: &mut State, route: &Route) {
        self.showing = None;
        let artist = if let Route::Artist(id) | Route::Releases(id) = route { Some(uri::uri(Kind::Artist, id)) } else { None };
        self.look_away(artist.as_deref());
        match route {
            Route::Home => {
                state.hour = super::hour();
                // What is up then is from another day, or only what this computer remembers.
                let (awake, dated) = self.refreshed;
                let age = (state.now - awake).max(tint_history::now() - dated);
                // Told to wait, the account isn't asked before then, and the parts that did answer would be
                // asked for again at every visit.
                let failed = match &self.failed {
                    Some(ApiError::RateLimited { retry_after }) => age >= *retry_after,
                    failed => failed.is_some(),
                };
                if failed || age > HOME_KEEPS {
                    self.reload(state);
                }
            }
            Route::Songs => self.open_songs(state),
            Route::Playlist(id) => self.open_playlist(state, id),
            Route::Album(id) => {
                self.used(state, id);
                self.open_album(state, id);
            }
            Route::Artist(id) | Route::Releases(id) => self.open_artist(state, id),
            Route::Stats => self.rank(state),
            Route::Albums if matches!(state.library.albums, Loadable::Failed(_)) => self.reload(state),
            Route::Albums => self.look_at_albums(state),
            Route::Search => {}
        }
    }

    /// Asks which album was saved last: one saved on a phone is looked for here at once, and all of
    /// them are a request for each fifty.
    fn look_at_albums(&mut self, state: &State) {
        if self.parts > 0 || state.now - self.albums_seen.0 < ALBUMS_KEEP || state.library.albums.ready().is_none() {
            return;
        }
        self.albums_seen.0 = state.now;
        self.run(|client| Loaded::NewestAlbum(client.newest_saved_album()));
    }

    /// Asks for the list where it isn't the one that is shown.
    pub(super) fn compare_albums(&mut self, state: &mut State, newest: Result<Paging<SavedAlbum>, ApiError>) {
        let newest = match newest {
            Ok(newest) => newest,
            // The list that is shown is as good as it was.
            Err(error) => return self.heard(&error),
        };
        let Some(shown) = state.library.albums.ready() else { return };
        let new = newest.items.first().is_some_and(|saved| shown.iter().all(|card| card.uri != saved.album.uri));
        // Spotify may count some it doesn't list. Asked for once, they aren't looked for again.
        let counted = newest.total.map(|total| (total, shown.len())).filter(|(total, shown)| *total as usize != *shown);
        if new || counted.is_some() && counted != self.albums_seen.1 {
            self.albums_seen.1 = counted;
            self.doubt_albums();
            self.reload(state);
        }
    }

    /// Asks for Spotify's ranking over the stretch Stats is set to. An old one is
    /// shown while the new one loads.
    pub(super) fn rank(&mut self, state: &mut State) {
        let range = state.settings.stats_range;
        let known = &mut self.rankings[range as usize];
        if known.loading || known.loaded.is_some_and(|loaded| state.now - loaded <= RANKING_KEEPS) {
            return;
        }
        known.loading = true;
        let shown = &mut state.stats.rankings[range as usize];
        if shown.ready().is_none() {
            *shown = Loadable::Loading;
        }
        self.run_both(move |client, _| {
            let artists = client.top_artists_over(top(range), 50);
            Loaded::Ranking(range, artists.and_then(|artists| Ok((artists, client.top_tracks_over(top(range), 50)?))))
        });
    }

    /// Notes that `key` is the page showing and lets the page shown longest ago go.
    fn keep(&mut self, state: &mut State, key: &str) {
        self.showing = Some(key.to_owned());
        self.kept.retain(|known| known != key);
        self.kept.push(key.to_owned());
        while self.kept.len() > PAGES_KEPT {
            let old = self.kept.remove(0);
            self.lists.remove(&old);
            self.let_go(state, &old);
            // What waited for a page of it can be sent as it is.
            self.release(state, &old);
        }
    }

    fn open_album(&mut self, state: &mut State, id: &str) {
        let (key, id) = (uri::uri(Kind::Album, id), id.to_owned());
        if self.open_page(state, &key) {
            self.run(move |client| Loaded::Album(key, client.album_page(&id)));
        }
    }

    /// True when the page has to be asked for.
    fn open_page(&mut self, state: &mut State, key: &str) -> bool {
        self.keep(state, key);
        match state.library.collection(key) {
            Loadable::Loading => return false,
            // One that says it isn't whole is asked for again from the start.
            Loadable::Ready(page) if page.note.is_none() => return false,
            _ => {}
        }
        state.library.collections.insert(key.to_owned(), Loadable::Loading);
        true
    }

    /// An album's or an artist's page has come, or hasn't.
    pub(super) fn paged(&mut self, state: &mut State, key: String, page: Result<Collection, &ApiError>) -> bool {
        // A page that was let go while it loaded isn't brought back.
        if !self.kept.contains(&key) {
            return false;
        }
        let page = match page {
            Ok(page) => Loadable::Ready(page),
            Err(error) => {
                self.heard(error);
                Loadable::Failed(connect::message(error))
            }
        };
        state.library.collections.insert(key, page);
        true
    }

    /// The page of an artist's songs, and that of everything they put out: one page is made from the other.
    fn open_artist(&mut self, state: &mut State, id: &str) {
        let key = uri::uri(Kind::Artist, id);
        self.keep(state, &key);
        match state.library.collection(&key) {
            Loadable::Loading => {}
            Loadable::Ready(_) => self.complete(state, &key),
            Loadable::Idle | Loadable::Failed(_) => {
                state.library.collections.insert(key.clone(), Loadable::Loading);
                // Looked for once: what was kept and what Spotify answers are compared, and have to be of the same artist.
                let (id, known) = (id.to_owned(), self.ranked(id));
                self.run_both(move |client, discography| {
                    Loaded::Artist(key.clone(), Front::ask(client, discography, &id, known.as_ref()).map(Box::new))
                });
            }
        }
    }

    /// One of Home's top artists. Spotify says the same of them there as by themselves, and they are
    /// kept for the next run as their page is. What a search found isn't: an artist who was only taken
    /// from there would have no page then until Spotify answers. By their ID, as others have the same name.
    fn ranked(&self, id: &str) -> Option<Artist> {
        self.library.top_artists().iter().find(|artist| artist.id == id).cloned()
    }

    pub(super) fn artist(&mut self, state: &mut State, key: String, front: Result<Box<Front>, ApiError>) -> bool {
        match &front {
            Ok(front) => front.refusals().for_each(|error| self.heard(error)),
            Err(error) => self.heard(error),
        }
        if state.library.collection(&key).ready().is_none() {
            return match front {
                Ok(front) => self.introduce(state, key, *front, false),
                Err(error) => self.paged(state, key, Err(&error)),
            };
        }
        // One that was only kept stays for as long as Spotify has nothing else to say. Or it was
        // let go and opened again, and asked for twice: the one that is here may have more by now.
        let Some(kept) = self.artists.get_mut(&key).and_then(|known| known.kept.take()) else { return false };
        match front {
            Ok(front) if front.is_whole() && front != kept => self.introduce(state, key, *front, false),
            _ => false,
        }
    }

    /// Puts an artist's page up: as Spotify has it, or as it was `kept`.
    fn introduce(&mut self, state: &mut State, key: String, front: Front, kept: bool) -> bool {
        let kept = kept.then(|| Box::new(front.clone()));
        let note = front.popular.is_err().then(|| SHORT.to_owned());
        let (artist, popular) = (front.artist, front.popular.unwrap_or_default());
        let (releases, reading) = first(front.releases);
        let revision = state.library.collection(&key).ready().map_or(0, |page| page.revision + 1);
        let page = Collection { note, revision, ..catalog::artist(&artist, &popular, releases) };
        if !self.paged(state, key.clone(), Ok(page)) {
            return false;
        }
        match self.artists.get_mut(&key) {
            // How far the listener has looked stays, and what is on its way for the page.
            Some(known) => (known.artist, known.popular, known.reading.next, known.kept) = (artist, popular, reading.next, kept),
            None => _ = self.artists.insert(key.clone(), Known { artist, popular, albums: Vec::new(), beyond: Vec::new(), asked: false, reading, kept }),
        }
        self.known_for(state, &key);
        self.read_further(state, &key, false);
        true
    }

    /// Shows what was kept of an answer that Spotify is still asked for, where nothing is up yet.
    pub(super) fn recalled(&mut self, state: &mut State, kept: Loaded) -> bool {
        match kept {
            Loaded::Artist(key, Ok(front)) if state.library.collection(&key).ready().is_none() => self.introduce(state, key, *front, true),
            Loaded::Ranking(range, Ok((artists, songs))) if state.stats.rankings[range as usize].ready().is_none() => {
                state.stats.rankings[range as usize] = Loadable::Ready(catalog::ranking(&artists, &songs));
                true
            }
            _ => false,
        }
    }

    // MARK: Lists

    fn list(&mut self, key: &str, playlist: Option<PlaylistRef>, list: TrackList) {
        self.serial += 1;
        let serial = self.serial;
        let listed = Listed {
            playlist,
            list,
            serial,
            all: false,
            wanted: false,
            stale: false,
            refill: None,
            asking: false,
            sure: false,
            noted: false,
            settled: false,
            renew: false,
            renewing: false,
        };
        self.lists.insert(key.to_owned(), listed);
    }

    fn open_songs(&mut self, state: &mut State) {
        let key = Shown::SONGS;
        self.keep(state, key);
        let expected = self.is_expected(state, key);
        match self.lists.get(key).map(|listed| listed.stale || listed.list.error().is_some()) {
            Some(true) => self.reread(state, key),
            Some(false) if expected => self.go_on(state, key),
            // Songs may have been liked or unliked on a phone since.
            Some(false) => self.renew(true),
            None => {
                state.library.collections.insert(key.into(), Loadable::Loading);
                self.list(key, None, TrackList::liked_songs());
                self.begin_list(key);
            }
        }
    }

    fn open_playlist(&mut self, state: &mut State, id: &str) {
        let key = uri::uri(Kind::Playlist, id);
        self.keep(state, &key);
        let expected = self.is_expected(state, &key);
        match self.lists.get(&key).map(|listed| listed.stale || listed.list.error().is_some()) {
            Some(true) => return self.reread(state, &key),
            Some(false) => {
                if !expected {
                    self.ask_version(&key, true);
                }
                return self.go_on(state, &key);
            }
            // Which playlist it is, is still being looked up.
            None if expected => return,
            None => {}
        }
        state.library.collections.insert(key.clone(), Loadable::Loading);
        match self.library.playlist(id).cloned() {
            Some(playlist) => self.open_listing(&key, playlist),
            None => {
                let id = id.to_owned();
                self.run(move |client| Loaded::Playlist(key, client.playlist(&id)));
            }
        }
    }

    fn open_listing(&mut self, key: &str, playlist: PlaylistRef) {
        self.list(key, Some(playlist), TrackList::playlist());
        self.begin_list(key);
    }

    /// Asks for the first songs of a list that was just opened. Those that were kept are looked
    /// for before Spotify is asked: with them here, only what has changed since is of interest.
    fn begin_list(&mut self, key: &str) {
        let Some(listed) = self.lists.get_mut(key) else { return };
        let Some(first) = listed.list.begin_page() else { return };
        let (serial, playlist) = (listed.serial, listed.playlist.as_ref().map(|playlist| playlist.id.clone()));
        let Some(answers) = self.answers.clone() else { return self.ask_first(key, first) };
        match playlist {
            Some(id) => {
                let key = key.to_owned();
                self.run(move |client| {
                    let note = answers.note(&id).zip(client.recalling());
                    let songs = note.and_then(|((version, settled), kept)| {
                        let songs = kept.playlist_items(&id, first.offset).ok()?;
                        Some((version, settled, songs))
                    });
                    Loaded::KeptItems(key, serial, first, songs)
                });
            }
            None => self.run(move |client| Loaded::KeptSaved(serial, first, client.recalling().and_then(|kept| kept.saved_tracks(first.offset).ok()))),
        }
    }

    /// Asks Spotify for the first songs of a list, and for the version they are of.
    fn ask_first(&mut self, key: &str, first: PageRequest) {
        self.ask_version(key, false);
        self.ask_page(key, first);
    }

    fn ask_page(&self, key: &str, page: PageRequest) {
        let Some(listed) = self.lists.get(key) else { return };
        let (list, serial) = (key.to_owned(), listed.serial);
        match listed.playlist.as_ref().map(|playlist| playlist.id.clone()) {
            Some(id) => {
                // The version as it is now, see `Answers::keeping`.
                let version = listed.playlist.as_ref().and_then(|playlist| playlist.snapshot_id.clone());
                let (answers, settled) = (self.answers.clone(), listed.settled);
                self.run(move |client| {
                    let ask = || client.playlist_items(&id, page.offset);
                    let songs = match (answers, version) {
                        (Some(answers), _) if page.offset == 0 => answers.keeping_first(ask),
                        (Some(answers), Some(version)) if settled => {
                            let kept = answers.page(&id, page.offset, &version);
                            kept.map_or_else(|| answers.keeping(&id, page.offset, version, ask), Ok)
                        }
                        _ => ask(),
                    };
                    Loaded::Items(list, serial, page, songs)
                });
            }
            None => self.run(move |client| Loaded::Saved(serial, page, client.saved_tracks(page.offset))),
        }
    }

    /// The first songs of a playlist as they were kept, and the version they are of, or that none were.
    pub(super) fn recalled_items(
        &mut self,
        state: &mut State,
        key: String,
        serial: u64,
        first: PageRequest,
        kept: Option<(String, bool, Paging<PlaylistItem>)>,
    ) -> bool {
        let Some(listed) = self.awaited(&key, serial) else { return false };
        let Some((version, settled, songs)) = kept else {
            self.ask_first(&key, first);
            return false;
        };
        if let Some(playlist) = &mut listed.playlist {
            playlist.snapshot_id = Some(version);
        }
        // Noted is noted: written again, the note would be as new as this run, and never long enough ago.
        (listed.noted, listed.settled) = (true, settled);
        let added = listed.list.finish_playlist(first, Ok(songs));
        self.ask_version(&key, true);
        self.landed(state, &key, added);
        true
    }

    /// The first of Liked Songs as they were kept, or that none were. Any of them may have been
    /// taken out on a phone since: they are only shown as liked until Spotify has said so.
    pub(super) fn recalled_songs(&mut self, state: &mut State, serial: u64, first: PageRequest, kept: Option<Paging<SavedTrack>>) -> bool {
        let key = Shown::SONGS;
        let Some(listed) = self.awaited(key, serial) else { return false };
        let Some(songs) = kept else {
            self.ask_page(key, first);
            return false;
        };
        let added = listed.list.finish_saved(first, Ok(songs));
        for entry in listed.list.entries() {
            state.saved.set(&entry.track.uri, Kept::Liked);
        }
        self.landed(state, key, added);
        self.renew(true);
        true
    }

    /// Notes which version of a playlist its first songs are of, where they are kept for the next
    /// run, once they are here and Spotify has named it.
    fn note_version(&mut self, key: &str) {
        let Some(answers) = &self.answers else { return };
        let Some(listed) = self.lists.get_mut(key).filter(|listed| listed.sure && !listed.noted && !listed.list.entries().is_empty()) else { return };
        let Some(playlist) = &listed.playlist else { return };
        answers.set_version(&playlist.id, playlist.snapshot_id.as_deref());
        listed.noted = true;
    }

    /// The songs of a playlist are changed from here. Those that were kept aren't its first any more.
    pub(super) fn outdate(&mut self, key: &str, playlist: &str) {
        if let Some(answers) = &self.answers {
            answers.set_version(playlist, None);
        }
        if let Some(listed) = self.lists.get_mut(key) {
            (listed.noted, listed.settled) = (true, false);
        }
    }

    /// The playlist behind an address that isn't in the library.
    pub(super) fn looked_up(&mut self, state: &mut State, key: String, playlist: Result<PlaylistRef, ApiError>) -> bool {
        if !self.kept.contains(&key) || self.lists.contains_key(&key) {
            return false;
        }
        match playlist {
            Ok(playlist) => self.open_listing(&key, playlist),
            // Spotify's own playlists aren't told of at all. They play all the same.
            Err(error) if error.status() == Some(404) => {
                let nameless = Collection::new(key.clone(), CollectionKind::Playlist, "");
                state.library.collections.insert(key, Loadable::Ready(Collection { note: Some(catalog::UNLISTED.into()), ..nameless }));
            }
            Err(error) => {
                self.heard(&error);
                state.library.collections.insert(key, Loadable::Failed(connect::message(&error)));
            }
        }
        true
    }

    /// Reads a list again from its top. What is on screen stays there until as much
    /// of it is back, so the page neither empties nor jumps.
    fn reread(&mut self, state: &mut State, key: &str) {
        let busy = self.edits.is_busy(key);
        let Some(listed) = self.lists.get_mut(key) else { return };
        if busy {
            // Its answer comes back to this.
            listed.stale = true;
            return;
        }
        self.serial += 1;
        let shown = listed.list.entries().len().max(listed.refill.unwrap_or(0)).min(REFILL);
        listed.list.reset();
        let mut playlist = listed.playlist.take();
        if let Some(playlist) = &mut playlist {
            // It says how many of them there are for as long as they aren't all here.
            if let Some(now) = self.library.playlist(&playlist.id) {
                playlist.item_count = now.item_count;
            }
            // Those that come now are kept in the place of the ones it was noted for.
            if let Some(answers) = &self.answers {
                answers.set_version(&playlist.id, None);
            }
        }
        *listed = Listed {
            playlist,
            list: std::mem::replace(&mut listed.list, TrackList::playlist()),
            serial: self.serial,
            all: listed.all,
            wanted: false,
            stale: false,
            refill: (shown > 0).then_some(shown),
            asking: false,
            sure: false,
            noted: false,
            settled: false,
            renew: false,
            renewing: false,
        };
        match state.library.collections.get_mut(key) {
            Some(Loadable::Ready(page)) if shown > 0 => {
                // The listener asked for the rest again: it is on its way.
                if page.note.take().is_some() {
                    (page.more, page.loading) = (true, true);
                }
            }
            _ => drop(state.library.collections.insert(key.to_owned(), Loadable::Loading)),
        }
        self.ask_version(key, false);
        self.more(state, key);
    }

    /// Asks which version of a playlist Spotify has now. A move counts places in the
    /// version its songs were read at, and moves another song in any other.
    fn ask_version(&mut self, key: &str, again: bool) {
        let Some(listed) = self.lists.get_mut(key) else { return };
        let Some(playlist) = &listed.playlist else { return };
        listed.asking = true;
        let asked = Version { key: key.to_owned(), playlist: playlist.id.clone(), serial: listed.serial, again };
        let mut remote = self.remote.clone();
        self.run(move |client| {
            let answer = remote.version(client, &asked.playlist);
            Loaded::Version(asked, answer)
        });
    }

    pub(super) fn versioned(&mut self, state: &mut State, asked: Version, answer: Result<String, ApiError>) -> bool {
        let Version { key, playlist: id, serial, again } = asked;
        let Some(listed) = self.lists.get_mut(&key).filter(|listed| listed.serial == serial) else { return false };
        listed.asking = false;
        let known = listed.playlist.as_mut().map(|playlist| &mut playlist.snapshot_id);
        match (answer, known) {
            // Changed elsewhere since its songs were read. A change made here since it
            // was asked would explain it too, and reading the list again harms nothing.
            (Ok(version), Some(known)) if (again || self.edits.is_busy(&key)) && known.as_ref() != Some(&version) => listed.stale = true,
            (Ok(version), Some(known)) => {
                // Its songs were asked for in the same moment, and are of this version.
                *known = Some(version.clone());
                listed.sure = true;
                if self.library.playlist(&id).is_some_and(|playlist| playlist.snapshot_id.as_ref() != Some(&version)) {
                    self.library.playlist_edited(&id, &version, &[], &[], 0);
                    self.library.membership_mut().forget(&id);
                }
                self.note_version(&key);
                self.learn(state, &key);
            }
            // What is known of it stands.
            (Err(error), _) => self.heard(&error),
            (Ok(_), None) => {}
        }
        self.go_on(state, &key);
        true
    }

    /// The listener has come near the end of what has loaded, or needs all of it.
    /// `all` false also calls that off.
    pub(super) fn load_more(&mut self, state: &mut State, key: &str, all: bool) {
        match self.lists.get_mut(key) {
            Some(listed) => {
                listed.all = all;
                self.more(state, key);
            }
            None => self.more_popular(state, key),
        }
    }

    /// Asks for the list's next page, if it has one and it is its turn.
    fn more(&mut self, state: &mut State, key: &str) {
        let busy = self.edits.is_busy(key);
        let Some(listed) = self.lists.get_mut(key) else { return };
        if busy || listed.renewing {
            listed.wanted = listed.list.has_more();
            return;
        }
        listed.wanted = false;
        let Some(page) = listed.list.begin_page() else { return };
        self.ask_page(key, page);
        self.progress(state, key);
    }

    /// The list whose page has come, if it is still the same reading of it.
    pub(super) fn awaited(&mut self, key: &str, serial: u64) -> Option<&mut Listed> {
        self.lists.get_mut(key).filter(|listed| listed.serial == serial)
    }

    /// Spotify has listed `added` more of Liked Songs. All of them are liked, but for what is just
    /// being taken out.
    pub(super) fn liked_more(&mut self, state: &mut State, added: usize) {
        let Some(listed) = self.lists.get(Shown::SONGS) else { return };
        let rows = listed.list.entries();
        let liked = rows[rows.len() - added..].iter().map(|entry| entry.track.uri.as_str()).filter(|song| !self.edits.is_liking(song));
        for song in liked.clone() {
            state.saved.set(song, Kept::Liked);
        }
        self.library.mark_liked(liked);
        self.library.set_liked_total(listed.list.total());
        self.landed(state, Shown::SONGS, added);
    }

    /// A page of songs was taken in by the list `key`: `added` of them, at its end.
    pub(super) fn landed(&mut self, state: &mut State, key: &str, added: usize) {
        self.note_version(key);
        let Some(listed) = self.lists.get(key) else { return };
        if let Some(error) = listed.list.error() {
            self.heard(error);
        }
        let Some(listed) = self.lists.get_mut(key) else { return };
        if listed.refill.is_some_and(|enough| listed.list.has_more() && listed.list.entries().len() < enough) {
            return self.more(state, key);
        }
        let again = listed.refill.take().is_some();
        let rows = listed.list.entries();
        match (listed.list.error(), state.library.collections.get_mut(key)) {
            // The songs are added to the ones showing: a long list isn't built again for every page.
            (None, Some(Loadable::Ready(page))) if !again => {
                page.entries.extend(rows[rows.len() - added..].iter().map(catalog::entry));
                self.progress(state, key);
            }
            _ => self.show_list(state, key),
        }
        self.learn(state, key);
        self.go_on(state, key);
        self.follow_on(state, key);
    }

    /// What waited for its turn at the list `key`: changes to it first, for they
    /// count places in what is on screen, then what brings it up to date, then the
    /// next songs.
    pub(super) fn go_on(&mut self, state: &mut State, key: &str) {
        if self.lists.get(key).is_some_and(Listed::is_reading) {
            return;
        }
        self.release(state, key);
        if self.edits.is_busy(key) {
            return;
        }
        let shown = self.showing.as_deref() == Some(key);
        let Some(listed) = self.lists.get(key) else { return };
        if listed.stale && shown {
            self.reread(state, key);
        } else if listed.renew {
            self.renew(false);
        } else if listed.wanted || (listed.all && shown) {
            self.more(state, key);
        }
    }

    /// Shows how far a list has loaded.
    pub(super) fn progress(&self, state: &mut State, key: &str) {
        let Some(listed) = self.lists.get(key).filter(|listed| listed.refill.is_none()) else { return };
        if let Some(Loadable::Ready(page)) = state.library.collections.get_mut(key) {
            catalog::progress(page, listed.serial, &listed.list, self.total(listed));
        }
    }

    /// How many songs Spotify says a list has.
    fn total(&self, listed: &Listed) -> Option<u32> {
        match &listed.playlist {
            Some(playlist) => playlist.item_count,
            None => listed.list.total().or_else(|| self.library.liked_total()),
        }
    }

    /// Shows a list as it stands, all of its page built again.
    pub(super) fn show_list(&self, state: &mut State, key: &str) {
        let Some(listed) = self.lists.get(key) else { return };
        let rows = listed.list.entries();
        let note = match listed.list.error() {
            None => None,
            Some(error) if !rows.is_empty() => Some(format!("{SHORT} {}", connect::message(error))),
            Some(error) if matches!(error.status(), Some(403 | 404)) && listed.playlist.as_ref().is_some_and(|playlist| !self.library.can_list_items(playlist)) => {
                Some(catalog::UNLISTED.into())
            }
            Some(error) => {
                state.library.collections.insert(key.to_owned(), Loadable::Failed(connect::message(error)));
                return;
            }
        };
        let mut page = match &listed.playlist {
            Some(playlist) => catalog::playlist(playlist, rows, self.library.can_list_items(playlist), note),
            None => {
                let owner = self.library.profile().map(|profile| catalog::profile(profile).name);
                catalog::liked_songs(&owner.unwrap_or_default(), rows, note)
            }
        };
        catalog::progress(&mut page, listed.serial, &listed.list, self.total(listed));
        state.library.collections.insert(key.to_owned(), Loadable::Ready(page));
    }

    /// With all of a playlist here, which songs it holds is known without asking.
    pub(super) fn learn(&mut self, state: &mut State, key: &str) {
        let Some(listed) = self.lists.get(key).filter(|listed| listed.is_whole()) else { return };
        let Some(playlist) = listed.playlist.as_ref().filter(|playlist| self.library.can_list_items(playlist)) else { return };
        let songs: Vec<String> = listed.list.entries().iter().map(|entry| entry.track.uri.clone()).collect();
        let (id, version) = (playlist.id.clone(), playlist.snapshot_id.clone());
        self.library.membership_mut().store(&id, version, songs);
        self.review(state, &id);
    }

    /// The library was loaded again: a page kept from before has its new name and
    /// picture, and the one in view its new songs if they changed.
    pub(super) fn renamed(&mut self, state: &mut State) {
        let mut changed = None;
        for (key, listed) in &mut self.lists {
            let Some(mine) = &mut listed.playlist else { continue };
            let Some(now) = self.library.playlist(&mine.id) else { continue };
            if self.showing.as_ref() == Some(key) && now.snapshot_id != mine.snapshot_id && !listed.asking {
                changed = Some(key.clone());
            }
            // Its version and its count are those of the songs that are here.
            *mine = PlaylistRef { snapshot_id: mine.snapshot_id.take(), item_count: mine.item_count, ..now.clone() };
            if let Some(Loadable::Ready(page)) = state.library.collections.get_mut(key) {
                catalog::heading(page, mine);
                page.editable = self.library.can_list_items(mine);
            }
        }
        if let Some(key) = changed {
            // The library's answer may be older than a change made here since.
            self.ask_version(&key, true);
        }
    }

    // MARK: Liked Songs

    /// Compares the top of the open Liked Songs with what Spotify lists now: songs
    /// come and go there without the page emptying. `reopened` is a page that was
    /// left for a while, and not one a song has just been added to or taken from.
    pub(super) fn renew(&mut self, reopened: bool) {
        let Some(listed) = self.lists.get_mut(Shown::SONGS) else { return };
        listed.renew = true;
        if listed.is_reading() || listed.renewing {
            return;
        }
        (listed.renew, listed.renewing) = (false, true);
        let serial = listed.serial;
        self.run(move |client| Loaded::Newest(serial, reopened, client.saved_tracks(0)));
    }

    pub(super) fn renewed(&mut self, state: &mut State, serial: u64, reopened: bool, newest: Result<Paging<SavedTrack>, ApiError>) -> bool {
        let library = &self.library;
        let Some(listed) = self.lists.get_mut(Shown::SONGS).filter(|listed| listed.serial == serial) else { return false };
        listed.renewing = false;
        let (before, had) = (listed.list.total(), listed.list.entries().len());
        let added = match newest {
            Ok(newest) => {
                let liked: Vec<String> = newest.items.iter().map(|saved| saved.track.uri.clone()).filter(|song| library.is_liked(song).is_none()).collect();
                let added = listed.list.reconcile(newest, |song| library.is_liked(song));
                self.library.mark_liked(liked.iter().map(String::as_str));
                // Of those that were kept from another day, the ones further down may still be.
                for entry in listed.list.entries().iter().filter(|entry| self.library.is_liked(&entry.track.uri).is_none()) {
                    state.saved.forget(&entry.track.uri);
                }
                added
            }
            Err(error) => {
                self.heard(&error);
                self.go_on(state, Shown::SONGS);
                return false;
            }
        };
        let come = added.as_ref().map_or(0, Vec::len);
        let gone = had + come - listed.list.entries().len();
        // Fewer or more than that explains: songs have come or gone further down. Not
        // asked right after a like, whose count Spotify's own can trail by a moment.
        let explained = before.zip(listed.list.total()).is_none_or(|(before, now)| i64::from(now) == i64::from(before) + come as i64 - gone as i64);
        listed.stale |= reopened && !explained;
        self.library.set_liked_total(listed.list.total());
        if let Some(added) = &added {
            self.library.mark_liked(added.iter().map(String::as_str));
            for song in added {
                state.saved.set(song, Kept::Liked);
            }
            self.show_list(state, Shown::SONGS);
        }
        self.go_on(state, Shown::SONGS);
        added.is_some()
    }

    // MARK: An artist's songs

    pub(super) fn more_popular(&mut self, state: &mut State, key: &str) {
        let Some(known) = self.artists.get(key).filter(|known| known.popular.has_more()) else { return };
        let Some(Loadable::Ready(page)) = state.library.collections.get_mut(key) else { return };
        if std::mem::replace(&mut page.loading, true) {
            return;
        }
        let (key, artist, popular) = (key.to_owned(), known.artist.clone(), known.popular.clone());
        self.run(move |client| Loaded::Popular(key, client.more_popular(&popular, &artist)));
    }

    pub(super) fn popular(&mut self, state: &mut State, key: &str, found: Result<PopularSongs, ApiError>) -> bool {
        let shown = match self.take_in(state, key, found) {
            Ok(shown) => shown,
            Err(error) => {
                // A page that has none of the songs says so itself.
                if state.library.collection(key).ready().is_none_or(|page| page.note.is_none()) {
                    state.say(connect::message(&error), true);
                }
                true
            }
        };
        self.follow_on(state, key);
        shown
    }

    /// Takes more popular songs in, or that there are none to be had. False when the page was let go.
    fn take_in(&mut self, state: &mut State, key: &str, found: Result<PopularSongs, ApiError>) -> Result<bool, ApiError> {
        let Some(Loadable::Ready(page)) = state.library.collections.get_mut(key) else { return Ok(false) };
        page.loading = false;
        let popular = found.inspect_err(|error| self.heard(error))?;
        let here = page.entries.len();
        page.entries.extend(popular.tracks().iter().enumerate().skip(here).map(catalog::popular_song));
        page.more = popular.has_more();
        page.revision += 1;
        let late = page.note.take().is_some();
        if let Some(known) = self.artists.get_mut(key) {
            known.popular = popular;
        }
        if late {
            self.known_for(state, key);
        }
        Ok(true)
    }

    /// The artist on whose page `play` starts a song that has few to come after it, when
    /// more of theirs can be had. Spotify stops after the last of a list, or begins it again.
    pub(super) fn runs_out(&self, state: &State, play: &Play) -> Option<String> {
        let Play::InContext { context, track, .. } = play else { return None };
        self.artists.get(context).filter(|known| known.asked || known.popular.has_more() || !known.albums.is_empty())?;
        let rows = state.entries(context)?;
        let place = rows.iter().position(|entry| entry.track.uri == track.uri)?;
        let after = rows.len() - place - 1 + self.beyond(context, rows).count();
        (after < COMPANY).then(|| context.clone())
    }

    /// Asks for what is to come after a song picked on an artist's page: the next of the
    /// popular ones, and the songs of two albums. All at once, as the music waits for it.
    pub(super) fn find_company(&mut self, state: &mut State, key: &str) {
        let (Some(Loadable::Ready(page)), Some(known)) = (state.library.collections.get_mut(key), self.artists.get_mut(key)) else { return };
        if std::mem::replace(&mut known.asked, true) {
            return;
        }
        // The page's own button may have asked for the next popular ones already.
        let popular = (known.popular.has_more() && !std::mem::replace(&mut page.loading, true)).then(|| known.popular.clone());
        let (key, artist, albums) = (key.to_owned(), known.artist.clone(), std::mem::take(&mut known.albums));
        self.run(move |client| {
            thread::scope(|scope| {
                let albums: Vec<_> = albums.into_iter().map(|id| scope.spawn(move || (client.album(&id), id))).collect();
                let popular = popular.map(|popular| client.more_popular(&popular, &artist));
                let albums = albums.into_iter().filter_map(|album| album.join().ok()).map(|(album, id)| (id, album)).collect();
                Loaded::Company(key, popular, albums)
            })
        });
    }

    /// What is to come after a picked song has come, or some of it, or none.
    pub(super) fn joined(&mut self, state: &mut State, key: &str, popular: Option<Result<PopularSongs, ApiError>>, albums: Vec<(String, Result<Album, ApiError>)>) -> bool {
        // Nobody is told of what failed: the song that was picked plays, and the next that is picked asks again.
        let changed = popular.is_some_and(|popular| self.take_in(state, key, popular).unwrap_or(true));
        for (id, album) in albums {
            if let Err(error) = &album {
                self.heard(error);
            }
            let Some(known) = self.artists.get_mut(key) else { continue };
            match album {
                Ok(album) => known.beyond.extend(album.tracks.items),
                Err(_) => known.albums.push(id),
            }
        }
        if let Some(known) = self.artists.get_mut(key) {
            known.asked = false;
        }
        self.follow_on(state, key);
        changed
    }

    /// The songs that come after the last on an artist's page: those of their albums that aren't
    /// on it. The same song from an album and from its deluxe edition has two addresses, so a
    /// name counts once, as it does among the popular ones.
    pub(super) fn beyond<'a>(&'a self, context: &str, rows: &[Entry]) -> impl Iterator<Item = &'a str> + use<'a> {
        let songs = self.artists.get(context).map_or(&[][..], |known| &known.beyond);
        let mut names: HashSet<String> = if songs.is_empty() { HashSet::new() } else { rows.iter().map(|entry| entry.track.name.to_lowercase()).collect() };
        songs.iter().filter(|song| catalog::track(song).playable).filter(move |song| names.insert(song.name.to_lowercase())).map(|song| song.uri.as_str())
    }
}
