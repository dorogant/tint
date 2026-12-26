//! Search as the toolbar's field drives it: the port of
//! Sources/Floe/Library/SearchModel.swift.
//!
//! The results belong to the text they were asked for: every change of text
//! starts over, and an answer for an earlier text (including a late "Show
//! more") is dropped, so songs from two queries never mix. Typing is waited
//! out for 300 ms before Spotify is asked.

use std::time::{Duration, Instant};

use crate::client::Client;
use crate::error::ApiError;
use crate::models::{SearchResults, Track};

/// One request for results. Made by `Search::poll` and `Search::load_more_songs`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchRequest {
    query: String,
    offset: usize,
    revision: u64,
}

impl SearchRequest {
    /// The text asked for, trimmed.
    pub fn query(&self) -> &str {
        &self.query
    }

    /// Asks Spotify. Blocks; run it off the interface thread.
    pub fn run(&self, client: &Client) -> Result<SearchResults, ApiError> {
        client.search(&self.query, self.offset)
    }
}

/// The search field's text and what was found for it.
///
/// ```no_run
/// # use std::time::Instant;
/// # use tint_web::{Client, Search};
/// # fn example(client: &Client, search: &mut Search) {
/// search.set_text("daft", Instant::now());
/// // …set the app's timer to search.deadline(); when it fires:
/// if let Some(request) = search.poll(Instant::now()) {
///     let found = request.run(client); // on a blocking thread
///     search.finish(&request, found);
/// }
/// # }
/// ```
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Search {
    text: String,
    results: Option<SearchResults>,
    songs: Vec<Track>,
    /// How many places of Spotify's list have been asked for. An entry that
    /// can't be used takes one and leaves no song.
    places: usize,
    can_load_more_songs: bool,
    is_searching: bool,
    is_loading_more: bool,
    error: Option<ApiError>,
    revision: u64,
    due: Option<Instant>,
}

impl Search {
    /// How long typing is waited out.
    pub const DELAY: Duration = Duration::from_millis(300);

    pub fn new() -> Search {
        Search::default()
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// Artists, albums and playlists for the text (and the first songs);
    /// `None` until an answer is in.
    pub fn results(&self) -> Option<&SearchResults> {
        self.results.as_ref()
    }

    /// The songs found so far, "Show more" included.
    pub fn songs(&self) -> &[Track] {
        &self.songs
    }

    pub fn can_load_more_songs(&self) -> bool {
        self.can_load_more_songs
    }

    /// True from the keystroke until its answer, the wait included.
    pub fn is_searching(&self) -> bool {
        self.is_searching
    }

    pub fn is_loading_more(&self) -> bool {
        self.is_loading_more
    }

    pub fn error(&self) -> Option<&ApiError> {
        self.error.as_ref()
    }

    fn query(&self) -> &str {
        self.text.trim()
    }

    /// The field's text changed. Returns false when it is the same text.
    pub fn set_text(&mut self, text: &str, now: Instant) -> bool {
        if text == self.text {
            return false;
        }
        self.text = text.to_owned();
        self.revision += 1;
        self.results = None;
        self.songs.clear();
        self.error = None;
        self.can_load_more_songs = false;
        self.is_loading_more = false;
        self.is_searching = !self.query().is_empty();
        self.due = self.is_searching.then(|| now + Self::DELAY);
        true
    }

    /// When `poll` will have a request: set the app's timer to it.
    pub fn deadline(&self) -> Option<Instant> {
        self.due
    }

    /// The request for the current text, once typing has paused for `DELAY`.
    pub fn poll(&mut self, now: Instant) -> Option<SearchRequest> {
        if self.due.is_none_or(|due| now < due) {
            return None;
        }
        self.due = None;
        Some(SearchRequest { query: self.query().to_owned(), offset: 0, revision: self.revision })
    }

    /// "Show more" under Songs: the request for the next ten, or `None` when
    /// there are no more or a request is already out.
    pub fn load_more_songs(&mut self) -> Option<SearchRequest> {
        if !self.can_load_more_songs || self.is_loading_more || self.is_searching {
            return None;
        }
        self.is_loading_more = true;
        Some(SearchRequest { query: self.query().to_owned(), offset: self.places, revision: self.revision })
    }

    /// Takes in an answer. Returns false when it was for an earlier text and
    /// changed nothing.
    pub fn finish(&mut self, request: &SearchRequest, found: Result<SearchResults, ApiError>) -> bool {
        if request.revision != self.revision {
            return false;
        }
        let more = request.offset > 0;
        if more {
            self.is_loading_more = false;
        } else {
            self.is_searching = false;
        }
        match found {
            Ok(mut found) => {
                let tracks = found.tracks.take();
                self.can_load_more_songs = tracks.as_ref().is_some_and(|page| page.next.is_some());
                let songs = tracks.map(|page| page.items).unwrap_or_default();
                self.places = request.offset + Client::SEARCH_PAGE;
                if more {
                    self.songs.extend(songs);
                } else {
                    self.songs = songs;
                    self.results = Some(found);
                    self.error = None;
                }
            }
            Err(error) => self.error = Some(error),
        }
        true
    }
}
