//! Albums kept among the saved ones, or taken out of them.
//!
//! A change shows at once and is told to Spotify on the thread that makes the other
//! changes. The list of saved albums is long and costs a request for each fifty, so it
//! isn't read again for one: what was changed here lies over what Spotify last listed,
//! until it is listed anew.

use super::Session;
use super::editing::{Change, unix_now};
use crate::connect;
use std::collections::HashSet;
use tint_ui::app::State;
use tint_ui::model::{Card, Used};
use tint_ui::words::{fill, t};
use tint_web::uri::{self, Kind};
use tint_web::{ApiError, LibraryChanges};

/// An album that was saved or taken out here.
struct Changed {
    card: Card,
    saved: bool,
    /// When that was, in seconds since 1970.
    at: i64,
    /// What Spotify agreed to last. None while that is only what it listed.
    agreed: Option<bool>,
    /// Changes to it that haven't been answered.
    pending: usize,
    /// The list was asked for after all of them were made, and has the last word.
    listed: bool,
}

/// The one changed last at the end.
#[derive(Default)]
pub(super) struct Albums(Vec<Changed>);

impl Albums {
    fn change(&mut self, card: Card, saved: bool, at: i64) {
        let before = self.0.iter().position(|known| known.card.uri == card.uri).map(|at| self.0.remove(at));
        let (agreed, pending) = before.map_or((None, 0), |before| (before.agreed, before.pending));
        self.0.push(Changed { card, saved, at, agreed, pending: pending + 1, listed: false });
    }

    /// Spotify took the change of `album`, or refused it. After the last of several it is
    /// shown as Spotify has it.
    fn answered(&mut self, album: &str, saved: bool, taken: bool) {
        let Some(at) = self.0.iter().position(|known| known.card.uri == album) else { return };
        let known = &mut self.0[at];
        known.pending -= 1;
        if taken {
            known.agreed = Some(saved);
        }
        if known.pending > 0 {
            return;
        }
        match known.agreed {
            Some(saved) => known.saved = saved,
            None => drop(self.0.remove(at)),
        }
    }

    /// The list is being asked for.
    pub(super) fn asked(&mut self) {
        for known in &mut self.0 {
            known.listed = known.pending == 0;
        }
    }

    /// The list has come.
    pub(super) fn arrived(&mut self) {
        self.0.retain(|known| !known.listed);
    }

    /// The list has all that was changed here.
    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The saved albums, of which the library has `cards`: the one saved or `used` last first, as there.
    pub(super) fn over(&self, mut cards: Vec<Card>, used: impl Fn(&str) -> Option<i64>) -> Vec<Card> {
        for known in &self.0 {
            let at = cards.iter().position(|card| card.uri == known.card.uri);
            match (at, known.saved) {
                (None, true) => {
                    let last = used(&known.card.uri).max(Some(known.at));
                    let before = cards.iter().position(|card| used(&card.uri) <= last).unwrap_or(cards.len());
                    cards.insert(before, known.card.clone());
                }
                (Some(at), false) => drop(cards.remove(at)),
                _ => {}
            }
        }
        cards
    }
}

impl Session {
    /// When each playlist and saved album was used last, with the albums that were saved here a moment ago.
    pub(super) fn uses(&self) -> Used {
        let playlists = self.library.playlists().iter().filter_map(|playlist| Some((playlist.uri.clone(), self.library.recents().latest(&playlist.id)?)));
        let albums = self.library.saved_albums().iter().filter_map(|album| Some((album.uri.clone(), self.library.album_used(&album.id)?)));
        let here = self.albums.0.iter().filter(|known| known.saved).map(|known| {
            let used = uri::id(&known.card.uri, Kind::Album).and_then(|id| self.library.album_used(id));
            (known.card.uri.clone(), used.unwrap_or_default().max(known.at))
        });
        playlists.chain(albums).chain(here).collect()
    }

    /// The next time all of the list is read, and not only its first page. True if the rest of it
    /// was taken from this computer until now.
    pub(super) fn doubt_albums(&self) -> bool {
        self.answers.as_ref().is_some_and(|answers| answers.doubt_albums())
    }

    /// The list has come. Its pages are kept as one list only if they are: not if it may be from before
    /// a change made here, and not if one was saved elsewhere while they were read. All behind that one
    /// moves on by a place, so that an album comes twice, at the end of one page and on top of the next,
    /// and the last of all may not come at all.
    pub(super) fn judge_albums(&self) {
        let Some(answers) = &self.answers else { return };
        let mut met = HashSet::new();
        if self.albums.is_empty() && self.library.saved_albums().iter().all(|album| met.insert(&album.id)) {
            answers.albums_are_whole();
        } else {
            answers.doubt_albums();
        }
    }

    pub(super) fn save_album(&mut self, state: &mut State, album: &str, saved: bool) {
        // Pressed twice before the first was drawn, or in a window that is behind.
        let shown = state.library.albums.ready().map(|albums| albums.iter().any(|card| card.uri == album));
        if shown != Some(!saved) {
            return;
        }
        let Some(card) = tint_ui::library::listed(state, album) else { return };
        self.albums.change(card, saved, unix_now());
        self.publish(state, LibraryChanges::SAVED_ALBUMS);
        self.doubt_albums();
        let said = fill(if saved { "Added to %@" } else { "Removed from %@" }, &[t("Albums")]);
        self.edits.send(Change::Album { uri: album.to_owned(), saved }, Some(said), Default::default());
    }

    /// What Spotify made of it. `said` is for when it went well.
    pub(super) fn album_saved(&mut self, state: &mut State, album: &str, saved: bool, result: Result<(), ApiError>, said: Option<String>) {
        self.albums.answered(album, saved, result.is_ok());
        self.publish(state, LibraryChanges::SAVED_ALBUMS);
        match result {
            Ok(()) => state.say(said.unwrap_or_default(), false),
            Err(error) => {
                self.heard(&error);
                state.say(format!("Your albums weren't changed. {}", connect::message(&error)), true);
            }
        }
    }
}
