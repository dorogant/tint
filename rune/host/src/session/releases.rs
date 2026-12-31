//! What an artist put out: ten of a kind at a time, and the songs of those that are looked at.
//!
//! Each kind is asked for by itself. Asked for together, Spotify lists every album before the
//! first single, and what was taken of that was thirty: whoever has thirty albums had no singles
//! here. How far a kind loads is up to the page, which knows how far the listener has looked.

use super::{Loaded, Session};
use crate::catalog;
use crate::connect;
use std::cmp::Reverse;
use std::collections::HashSet;
use std::thread;
use tint_ui::app::State;
use tint_ui::model::{Discography, Loadable, Release, ReleaseKind, Releases};
use tint_web::uri::{self, Kind};
use tint_web::{AlbumPage, AlbumRef, ApiError, Artist, Client, Paging, PopularSongs};

/// A release's songs are asked for once it has been in sight this long, in seconds. A list that
/// is scrolled through passes dozens of them, and each is a request.
const STILL: f64 = 0.2;

/// How many of an artist's releases Spotify names at once in Development Mode, and `tint-web` asks for.
const TEN: usize = 10;

/// How many releases' songs are asked for at a time.
const AT_ONCE: usize = 2;

/// How many of an artist's albums go on after their popular songs. Each is a request, and
/// has as many songs as three of search's.
const ALBUMS: usize = 2;

/// Finding a release by its name and sorting by it take all of them. After so many tens of a kind
/// the page asks whether to go on. Spotify counts requests over the whole day, and a radio show with
/// a thousand episodes would be a hundred of them for one letter typed.
const TENS: usize = 30;

type Ten = Result<Paging<AlbumRef>, ApiError>;

/// An artist's page as Spotify answered for it. Only who they are has to be there: without the
/// songs or some of the releases the page shows the rest.
#[derive(Clone, PartialEq)]
pub(super) struct Front {
    pub(super) artist: Artist,
    pub(super) popular: Result<PopularSongs, ApiError>,
    /// The first ten of each kind.
    pub(super) releases: [Ten; ReleaseKind::ALL.len()],
}

impl Front {
    /// All of it at once. An artist who is `known` isn't asked for, and the songs don't wait for the answer.
    pub(super) fn ask(client: &Client, discography: &Client, id: &str, known: Option<&Artist>) -> Result<Front, ApiError> {
        thread::scope(|scope| {
            let releases = ReleaseKind::ALL.map(|kind| scope.spawn(move || ten(discography, id, kind, 0)));
            let artist = known.cloned().map_or_else(|| client.artist(id), Ok);
            let popular = artist.as_ref().map_err(Clone::clone).and_then(|artist| client.more_popular(&PopularSongs::new(), artist));
            let releases = releases.map(|asked| asked.join().unwrap_or_else(|_| Err(ApiError::Network("request failed".into()))));
            let front = Front { artist: artist?, popular, releases };
            match &front.popular {
                // Nothing came at all. For somebody who had to be asked for that is a refusal as well.
                Err(error) if known.is_some() && front.releases.iter().all(Result::is_err) => Err(error.clone()),
                _ => Ok(front),
            }
        })
    }

    /// What of it didn't come.
    pub(super) fn refusals(&self) -> impl Iterator<Item = &ApiError> {
        self.releases.iter().filter_map(|ten| ten.as_ref().err()).chain(self.popular.as_ref().err())
    }

    pub(super) fn is_whole(&self) -> bool {
        self.refusals().next().is_none()
    }
}

/// The releases of one kind that an artist put out, the newest first, from the place `from` on.
fn ten(client: &Client, artist: &str, kind: ReleaseKind, from: usize) -> Ten {
    let group = match kind {
        ReleaseKind::Album => "album",
        ReleaseKind::Single => "single",
        ReleaseKind::Compilation => "compilation",
    };
    client.artist_releases(artist, group, from)
}

/// How far an artist's releases have been read.
#[derive(Default)]
pub(super) struct Reading {
    /// What is looked at, and how many of it have to be listed: `usize::MAX` for all.
    of: Option<ReleaseKind>,
    upto: usize,
    /// With all of them wanted, how many tens of each kind may still be asked for.
    tens: [usize; ReleaseKind::ALL.len()],
    /// Where the next ten of each kind begin in Spotify's list, which counts what can't be shown too.
    pub(super) next: [usize; ReleaseKind::ALL.len()],
    /// The releases whose songs are here for this artist's page, by address.
    pub(super) sung: HashSet<String>,
}

/// The releases in sight on a page of them, whose songs are wanted.
#[derive(Default)]
pub(super) struct Sight {
    artist: String,
    /// By address, the upper first.
    releases: Vec<String>,
    /// When their songs are asked for.
    pub(super) due: Option<f64>,
    /// Those that are on their way.
    busy: Vec<String>,
}

/// The first ten of each kind as they came, and where the next begin.
pub(super) fn first(answers: [Ten; ReleaseKind::ALL.len()]) -> (Discography, Reading) {
    let (mut all, mut reading) = (Discography::default(), Reading::default());
    for (kind, answer) in ReleaseKind::ALL.into_iter().zip(answers) {
        if take(&mut all.kinds[kind as usize], kind, 0, answer) {
            reading.next[kind as usize] = TEN;
        }
    }
    (all, reading)
}

/// Takes ten more of a kind in, or why they didn't come. True when they did.
fn take(releases: &mut Releases, kind: ReleaseKind, from: usize, answer: Ten) -> bool {
    releases.loading = false;
    let page = match answer {
        Ok(page) => page,
        Err(error) => {
            (releases.more, releases.note) = (true, Some(connect::message(&error)));
            return false;
        }
    };
    let (total, before) = (page.total.map(|total| total as usize), releases.items.len());
    for album in &page.items {
        // One that came out since moves the others down, and the last of ten is the first of the next.
        if !releases.items.iter().any(|known| known.card.uri == album.uri) {
            releases.items.push(catalog::release(kind, album));
        }
    }
    // Ten may come as fewer, or as none: one that nobody can read is left out of them. Where nothing
    // says how many there are, ten without another are the last.
    releases.more = page.next.is_some() && total.map_or(releases.items.len() > before, |total| from + TEN < total);
    releases.total = total.unwrap_or(0).max(releases.items.len());
    releases.note = None;
    true
}

/// The newest albums of an artist, and for one without the longest of the singles, by ID.
fn to_go_on_with(all: &Discography) -> Vec<String> {
    let mut singles: Vec<&Release> = all.of(ReleaseKind::Single).items.iter().collect();
    singles.sort_by_key(|single| Reverse(single.songs));
    let releases = all.of(ReleaseKind::Album).items.iter().chain(singles).take(ALBUMS);
    releases.filter_map(|release| uri::id(&release.card.uri, Kind::Album)).map(str::to_owned).collect()
}

/// An artist's releases as they are shown, to add to them.
fn shown<'a>(state: &'a mut State, artist: &str) -> Option<&'a mut Discography> {
    match state.library.collections.get_mut(artist)? {
        Loadable::Ready(page) => Some(&mut page.releases),
        _ => None,
    }
}

impl Session {
    /// A number no other list of releases has had: what the page works out from one is kept by it.
    pub(super) fn revision(&mut self) -> u64 {
        self.serial += 1;
        self.serial
    }

    // MARK: Which releases there are

    /// The listener looks at so many of an artist's releases, of one kind or of every kind. Asking
    /// for fewer calls off what was asked for before.
    pub(super) fn read_releases(&mut self, state: &mut State, artist: &str, of: Option<ReleaseKind>, upto: usize) {
        let (Some(known), Some(all)) = (self.artists.get_mut(artist), shown(state, artist)) else { return };
        (known.reading.of, known.reading.upto, known.reading.tens) = (of, upto, [TENS; ReleaseKind::ALL.len()]);
        for releases in &mut all.kinds {
            releases.held = false;
        }
        self.read_further(state, artist, true);
    }

    /// Asks for ten more of what keeps so many from being listed. With all of them wanted, for ten
    /// of each kind: the order they come in is of no matter then.
    pub(super) fn read_further(&mut self, state: &mut State, artist: &str, again: bool) {
        let (Some(known), Some(all)) = (self.artists.get(artist), shown(state, artist)) else { return };
        let (of, upto, tens) = (known.reading.of, known.reading.upto, known.reading.tens);
        let missing: Vec<ReleaseKind> = if upto == usize::MAX {
            ReleaseKind::ALL.into_iter().filter(|kind| of.is_none_or(|of| of == *kind) && all.of(*kind).more).collect()
        } else {
            let (listed, waits) = all.listed(of);
            waits.filter(|_| listed.len() < upto).into_iter().collect()
        };
        for kind in missing {
            let releases = &mut all.kinds[kind as usize];
            if upto == usize::MAX && tens[kind as usize] == 0 {
                releases.held = !releases.loading;
            } else if again || releases.note.is_none() {
                // What was refused is asked for again by the listener and not by itself.
                self.next_ten(all, artist, kind);
            }
        }
    }

    fn next_ten(&self, all: &mut Discography, artist: &str, kind: ReleaseKind) {
        let releases = &mut all.kinds[kind as usize];
        let (Some(known), Some(id)) = (self.artists.get(artist), uri::id(artist, Kind::Artist)) else { return };
        if std::mem::replace(&mut releases.loading, true) {
            return;
        }
        releases.note = None;
        let from = known.reading.next[kind as usize];
        let (artist, id, discography) = (artist.to_owned(), id.to_owned(), self.discography.clone());
        self.run(move |_| {
            let answer = ten(&discography, &id, kind, from);
            Loaded::Releases(artist, kind, from, answer)
        });
    }

    /// Ten more have come, or haven't.
    pub(super) fn released(&mut self, state: &mut State, artist: &str, kind: ReleaseKind, from: usize, answer: Ten) -> bool {
        if let Err(error) = &answer {
            self.heard(error);
        }
        let revision = self.revision();
        // The page may have been let go since, and opened again: it asks for its own.
        let Some(known) = self.artists.get_mut(artist).filter(|known| known.reading.next[kind as usize] == from) else { return false };
        let Some(all) = shown(state, artist) else { return false };
        if take(&mut all.kinds[kind as usize], kind, from, answer) {
            known.reading.next[kind as usize] = from + TEN;
            known.reading.tens[kind as usize] = known.reading.tens[kind as usize].saturating_sub(1);
            all.revision = revision;
            if from == 0 {
                self.known_for(state, artist);
            }
        }
        self.read_further(state, artist, false);
        true
    }

    /// Works out what an artist is known for, and what goes on after their songs, from what is
    /// here now. Once a page has all it opens with, neither changes: they would move as they are read.
    pub(super) fn known_for(&mut self, state: &mut State, artist: &str) {
        let revision = self.revision();
        let (Some(known), Some(all)) = (self.artists.get_mut(artist), shown(state, artist)) else { return };
        all.popular = catalog::known_for(&known.artist, &known.popular, all);
        all.revision = revision;
        if known.beyond.is_empty() && !known.asked {
            known.albums = to_go_on_with(all);
        }
    }

    /// An artist's page is opened again. What was refused the last time may be there now; what is
    /// here stays as it is.
    pub(super) fn complete(&mut self, state: &mut State, artist: &str) {
        if state.library.collection(artist).ready().is_some_and(|page| page.note.is_some()) {
            self.more_popular(state, artist);
        }
        let Some(all) = shown(state, artist) else { return };
        for kind in ReleaseKind::ALL {
            if all.of(kind).note.is_some() {
                self.next_ten(all, artist, kind);
            }
        }
    }

    // MARK: Their songs

    /// The releases that are in sight now, on the page of the artist at `artist`. None of them is
    /// asked for until they have stayed there. One that was refused is asked for once more when it
    /// comes back into sight, or when the listener says so (`again`), and not for as long as it stays.
    pub(super) fn look_at(&mut self, state: &mut State, artist: String, of: Vec<String>, again: bool) {
        let sight = &mut self.sight;
        let before = if sight.artist == artist { std::mem::take(&mut sight.releases) } else { Vec::new() };
        for release in of.iter().filter(|release| again || !before.contains(release)) {
            if matches!(state.library.collection(release), Loadable::Failed(_)) {
                state.library.collections.remove(release);
            }
        }
        sight.artist = artist;
        sight.releases = of;
        if again {
            // It is one of those in sight, which are wanted as well.
            let others = before.into_iter().filter(|release| !sight.releases.contains(release)).collect::<Vec<_>>();
            sight.releases.extend(others);
        }
        let any = sight.releases.iter().any(|release| matches!(state.library.collection(release), Loadable::Idle));
        sight.due = any.then_some(if again { state.now } else { state.now + STILL });
    }

    /// The page showing is that of the artist at `artist`, or of none. What was wanted for another
    /// isn't any more, and comes back with its page.
    pub(super) fn look_away(&mut self, artist: Option<&str>) {
        for (_, known) in self.artists.iter_mut().filter(|(key, _)| Some(key.as_str()) != artist) {
            known.reading.upto = 0;
        }
        if artist != Some(self.sight.artist.as_str()) {
            (self.sight.releases, self.sight.due) = (Vec::new(), None);
        }
    }

    /// Asks for the songs of the releases in sight that have none, a few at a time.
    pub(super) fn sing(&mut self, state: &mut State) {
        self.sight.due = None;
        while self.sight.busy.len() < AT_ONCE {
            let artist = self.sight.artist.clone();
            let Some(known) = self.artists.get_mut(&artist) else { return };
            let next = self.sight.releases.iter().find_map(|release| {
                let id = uri::id(release, Kind::Album)?;
                matches!(state.library.collection(release), Loadable::Idle).then(|| (release.clone(), id.to_owned()))
            });
            let Some((release, id)) = next else { return };
            known.reading.sung.insert(release.clone());
            state.library.collections.insert(release.clone(), Loadable::Loading);
            self.sight.busy.push(release.clone());
            let discography = self.discography.clone();
            self.run(move |_| {
                let page = discography.album_page(&id);
                Loaded::Release(artist, release, page)
            });
        }
    }

    /// The songs of a release have come, or haven't.
    pub(super) fn sung(&mut self, state: &mut State, artist: &str, release: String, page: Result<AlbumPage, ApiError>) -> bool {
        self.sight.busy.retain(|known| *known != release);
        if let Err(error) = &page {
            self.heard(error);
        }
        // Its artist's page was let go meanwhile, unless the release was opened by itself.
        let wanted = self.artists.get(artist).is_some_and(|known| known.reading.sung.contains(&release)) || self.kept.contains(&release);
        if wanted {
            let page = page.map_or_else(|error| Loadable::Failed(connect::message(&error)), |page| Loadable::Ready(catalog::album(&page)));
            state.library.collections.insert(release, page);
        }
        // Others may have come into sight, and wait to have stayed there.
        if self.sight.due.is_none() {
            self.sing(state);
        }
        wanted
    }

    /// Lets go of a page's songs, unless the page is that of a release which an artist's page shows.
    pub(super) fn let_go(&mut self, state: &mut State, page: &str) {
        let sung = self.artists.remove(page).map(|known| known.reading.sung).unwrap_or_default();
        for old in sung.iter().map(String::as_str).chain([page]) {
            if !self.kept.iter().any(|kept| kept == old) && !self.artists.values().any(|known| known.reading.sung.contains(old)) {
                state.library.collections.remove(old);
                state.library.alike.remove(old);
            }
        }
    }
}
