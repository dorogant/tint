//! A long list of songs as a page holds it: Liked Songs and a playlist. What
//! `SongsView` and `PlaylistView` (Sources/Floe/Views/CollectionPages.swift)
//! and `TrackSort` (Views/TrackList.swift) do that isn't drawing: loading page
//! after page, filtering, sorting, keeping Liked Songs in line after a like,
//! and saying what to play when a row is chosen.
//!
//! Nothing here blocks or keeps time. A step that needs Spotify hands out a
//! request; the app runs it off the interface thread (`Client::saved_tracks`,
//! `Client::playlist_items`) and hands the answer back.

use std::cmp::Ordering;
use std::collections::HashSet;

use crate::error::ApiError;
use crate::models::{Paging, PlaylistItem, SavedTrack, Timestamp, Track};
use crate::playback::PlaybackStart;

/// A track at a position in some list (the same track can appear twice in a
/// playlist). `id` is the row's identity for as long as the list lives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrackEntry {
    pub id: i64,
    pub track: Track,
    pub added_at: Option<Timestamp>,
}

/// The orders a list can be shown in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TrackSort {
    /// As Spotify lists it.
    #[default]
    Custom,
    Title,
    Artist,
    Album,
    /// Newest first.
    Added,
    /// Shortest first.
    Duration,
}

impl TrackSort {
    pub const ALL: [TrackSort; 6] = [TrackSort::Custom, TrackSort::Title, TrackSort::Artist, TrackSort::Album, TrackSort::Added, TrackSort::Duration];

    /// The entries' places in this order, with names compared by `compare`.
    /// Equal rows keep the order they had.
    pub fn order(self, entries: &[TrackEntry], compare: impl Fn(&str, &str) -> Ordering) -> Vec<usize> {
        let mut rows: Vec<usize> = (0..entries.len()).collect();
        match self {
            TrackSort::Custom => {}
            TrackSort::Title => rows.sort_by(|a, b| compare(&entries[*a].track.name, &entries[*b].track.name)),
            TrackSort::Artist => {
                // Made once a row, not once a comparison.
                let lines: Vec<String> = entries.iter().map(|entry| entry.track.artist_line()).collect();
                rows.sort_by(|a, b| compare(&lines[*a], &lines[*b]));
            }
            TrackSort::Album => {
                let album = |row: &usize| entries[*row].track.album.as_ref().map_or("", |album| album.name.as_str());
                rows.sort_by(|a, b| compare(album(a), album(b)));
            }
            TrackSort::Added => rows.sort_by_key(|row| std::cmp::Reverse(entries[*row].added_at)),
            TrackSort::Duration => rows.sort_by_key(|row| entries[*row].track.duration_ms),
        }
        rows
    }
}

/// Names in the order a person expects: capitals don't matter and a run of
/// digits counts as its number, so "Track 2" comes before "Track 10".
///
/// The Mac asks the system (`localizedStandardCompare`), which also knows each
/// language's alphabet. This doesn't: letters outside a to z go by their place
/// in Unicode, so é comes after z, and і after я. An app that wants the
/// system's order passes its own comparison to `TrackSort::order`.
pub fn natural_order(mut a: &str, mut b: &str) -> Ordering {
    loop {
        let (Some(x), Some(y)) = (a.chars().next(), b.chars().next()) else { return a.len().cmp(&b.len()) };
        if x.is_ascii_digit() && y.is_ascii_digit() {
            let (number_a, rest_a) = leading_number(a);
            let (number_b, rest_b) = leading_number(b);
            // Without leading zeros, the longer number is the larger.
            let order = number_a.len().cmp(&number_b.len()).then_with(|| number_a.cmp(number_b));
            if order != Ordering::Equal {
                return order;
            }
            (a, b) = (rest_a, rest_b);
        } else {
            let order = x.to_lowercase().cmp(y.to_lowercase());
            if order != Ordering::Equal {
                return order;
            }
            (a, b) = (&a[x.len_utf8()..], &b[y.len_utf8()..]);
        }
    }
}

fn leading_number(text: &str) -> (&str, &str) {
    let end = text.find(|character: char| !character.is_ascii_digit()).unwrap_or(text.len());
    (text[..end].trim_start_matches('0'), &text[end..])
}

/// Whether a song's title, artists or album hold `filter`, whatever the case.
/// An empty filter (or one of spaces) lets everything through.
pub fn matches_filter(track: &Track, filter: &str) -> bool {
    let query = filter.trim_matches([' ', '\t']).to_lowercase();
    query.is_empty() || holds(track, &query)
}

fn holds(track: &Track, query: &str) -> bool {
    let has = |text: &str| text.to_lowercase().contains(query);
    has(&track.name) || has(&track.artist_line()) || track.album.as_ref().is_some_and(|album| has(&album.name))
}

/// The rows a long list shows, filtered and sorted. Worked out again only
/// when the tracks, the filter or the order change, not on every redraw:
/// sorting 5,000 liked songs by title takes milliseconds, and a page redraws
/// for each page that arrives while sorting loads them all.
#[derive(Debug, Default)]
pub struct ShownTracks {
    key: Option<(u64, String, TrackSort)>,
    rows: Vec<usize>,
}

impl ShownTracks {
    pub fn new() -> ShownTracks {
        ShownTracks::default()
    }

    /// Where in `entries` each row to show is. `revision` must change
    /// whenever `entries` do (`TrackList::revision`).
    pub fn rows(&mut self, entries: &[TrackEntry], revision: u64, filter: &str, sort: TrackSort) -> &[usize] {
        let fresh = self.key.as_ref().is_some_and(|(seen, text, order)| *seen == revision && text == filter && *order == sort);
        if !fresh {
            let query = filter.trim_matches([' ', '\t']).to_lowercase();
            let mut rows = sort.order(entries, natural_order);
            if !query.is_empty() {
                rows.retain(|row| holds(&entries[*row].track, &query));
            }
            self.rows = rows;
            self.key = Some((revision, filter.to_owned(), sort));
        }
        &self.rows
    }
}

/// What to hand the player when a row is chosen: the row, then the rows after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowsPlayback {
    /// `None` when the list is filtered or sorted: the context doesn't know
    /// that order, and the songs a filter hid would come up next.
    pub context_uri: Option<String>,
    /// The songs on screen around the chosen one, two hundred at most. They
    /// go along even with a context, because Spotify Soloist can start an
    /// album or a playlist at a chosen song but not Liked Songs. Empty when
    /// the chosen row isn't a song Spotify can play in a list.
    pub tracks: Vec<String>,
    pub start_uri: String,
    /// Where in `tracks` the chosen song is.
    pub start_index: Option<usize>,
}

/// The Mac's `PlayRequest.rows(_:from:context:rearranged:)`. `rows` are the
/// rows as shown; `rearranged` says a filter or a sort is on.
pub fn play_rows<'a>(rows: impl IntoIterator<Item = &'a TrackEntry>, from: &TrackEntry, context: &str, rearranged: bool) -> RowsPlayback {
    let songs: Vec<&TrackEntry> = rows.into_iter().filter(|entry| entry.track.is_catalog_track()).collect();
    let start_uri = from.track.uri.clone();
    let Some(index) = songs.iter().position(|entry| entry.id == from.id) else {
        return RowsPlayback { context_uri: Some(context.to_owned()), tracks: Vec::new(), start_uri, start_index: None };
    };
    let (window, position) = PlaybackStart::window(&songs, index);
    RowsPlayback {
        context_uri: (!rearranged).then(|| context.to_owned()),
        tracks: window.iter().map(|entry| entry.track.uri.clone()).collect(),
        start_uri,
        start_index: Some(position),
    }
}

/// A page as the list takes it in: the songs with when they were added,
/// whether more follow, and the list's size when the page says it.
type Rows = (Vec<(Track, Option<Timestamp>)>, bool, Option<u32>);

/// Which page of a list to fetch. Made by `TrackList::begin_page`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageRequest {
    pub offset: usize,
    epoch: u64,
}

/// The songs of Liked Songs or of a playlist, loaded a page at a time.
///
/// ```no_run
/// # use tint_web::{Client, TrackList};
/// # fn example(client: &Client, list: &mut TrackList) {
/// // The last row came on screen:
/// if let Some(request) = list.begin_page() {
///     // …on a blocking thread:
///     let page = client.saved_tracks(request.offset);
///     // …back with the list's owner:
///     let added = list.finish_saved(request, page);
/// }
/// # }
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct TrackList {
    entries: Vec<TrackEntry>,
    revision: u64,
    total: Option<u32>,
    next_offset: Option<usize>,
    loading: bool,
    error: Option<ApiError>,
    page_size: usize,
    /// Goes up with every `reset`; a page asked for before it is dropped.
    epoch: u64,
    /// Rows take a number as they arrive; songs added at the top later count
    /// down from zero instead.
    next_id: i64,
    added_id: i64,
}

impl TrackList {
    /// Liked Songs: fifty a page.
    pub fn liked_songs() -> TrackList {
        TrackList::with_page_size(50)
    }

    /// A playlist: a hundred a page.
    pub fn playlist() -> TrackList {
        TrackList::with_page_size(100)
    }

    fn with_page_size(page_size: usize) -> TrackList {
        TrackList { entries: Vec::new(), revision: 0, total: None, next_offset: Some(0), loading: false, error: None, page_size, epoch: 0, next_id: 0, added_id: 0 }
    }

    pub fn entries(&self) -> &[TrackEntry] {
        &self.entries
    }

    /// Changes whenever `entries` do; the key for `ShownTracks`.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// How many songs Spotify says the list has (Liked Songs only).
    pub fn total(&self) -> Option<u32> {
        self.total
    }

    /// True while a page is on its way.
    pub fn is_loading(&self) -> bool {
        self.loading
    }

    /// Why the last page failed. Loading stops there until `reset`.
    pub fn error(&self) -> Option<&ApiError> {
        self.error.as_ref()
    }

    /// Whether there are pages left to fetch.
    pub fn has_more(&self) -> bool {
        self.next_offset.is_some() && self.error.is_none()
    }

    /// The running time of what is loaded, for a playlist's header once
    /// `has_more()` is false.
    pub fn total_ms(&self) -> u64 {
        self.entries.iter().map(|entry| u64::from(entry.track.duration_ms)).sum()
    }

    /// Empties the list to load it from the top, for another playlist or a
    /// "Try Again". A page already asked for is dropped when it arrives.
    pub fn reset(&mut self) {
        self.entries.clear();
        self.revision += 1;
        self.total = None;
        self.next_offset = Some(0);
        self.loading = false;
        self.error = None;
        self.epoch += 1;
    }

    /// Marks a list as having no songs to fetch: a playlist whose songs
    /// Development Mode won't list.
    pub fn close(&mut self) {
        self.next_offset = None;
    }

    /// The next page to ask for, when the last row comes on screen. `None`
    /// while one is on its way or when there is no more.
    pub fn begin_page(&mut self) -> Option<PageRequest> {
        let offset = self.next_offset.filter(|_| !self.loading)?;
        self.loading = true;
        Some(PageRequest { offset, epoch: self.epoch })
    }

    /// Takes in a page of Liked Songs. Returns how many rows it added, at the
    /// end of `entries`; all of them are liked (`Library::mark_liked`).
    pub fn finish_saved(&mut self, request: PageRequest, page: Result<Paging<SavedTrack>, ApiError>) -> usize {
        self.finish(request, page.map(|page| {
            let rows = page.items.into_iter().map(|saved| (saved.track, saved.added_at)).collect();
            (rows, page.next.is_some(), page.total)
        }))
    }

    /// Takes in a page of a playlist. Entries that aren't songs are left out.
    /// Returns how many rows it added.
    pub fn finish_playlist(&mut self, request: PageRequest, page: Result<Paging<PlaylistItem>, ApiError>) -> usize {
        self.finish(request, page.map(|page| {
            let rows = page.items.into_iter().filter_map(|item| Some((item.track?, item.added_at))).collect();
            (rows, page.next.is_some(), None)
        }))
    }

    fn finish(&mut self, request: PageRequest, page: Result<Rows, ApiError>) -> usize {
        if request.epoch != self.epoch {
            return 0;
        }
        self.loading = false;
        match page {
            Ok((rows, more, total)) => {
                if total.is_some() {
                    self.total = total;
                }
                let added = rows.len();
                for (track, added_at) in rows {
                    self.entries.push(TrackEntry { id: self.next_id, track, added_at });
                    self.next_id += 1;
                }
                self.revision += 1;
                self.next_offset = more.then_some(request.offset + self.page_size);
                added
            }
            Err(error) => {
                self.error = Some(error);
                self.next_offset = None;
                0
            }
        }
    }

    /// Sorting and filtering need every page: whether to keep calling
    /// `begin_page` until `has_more()` is false.
    pub fn wants_every_page(&self, sort: TrackSort, filter: &str) -> bool {
        self.has_more() && (sort != TrackSort::Custom || !filter.is_empty())
    }

    /// Whether the row is among the last twenty loaded with more to come.
    /// Spotify Soloist plays Liked Songs as the rows loaded so far
    /// (`play_rows`), so a song this near the end waits for the next page:
    /// otherwise the music runs out a few songs later.
    pub fn near_end(&self, entry_id: i64) -> bool {
        let index = self.entries.iter().position(|entry| entry.id == entry_id);
        self.has_more() && index.is_some_and(|index| self.entries.len() - index <= 20)
    }

    /// A song was liked or unliked while Liked Songs is up. Loading it all
    /// again would empty the page and throw the scroll back to the top, so
    /// the list is brought in line where it stands: unliked songs leave, and
    /// songs the newest page has that the list doesn't are added at the top.
    ///
    /// `newest` is `Client::saved_tracks(0)`, fetched just now; `is_liked` is
    /// `Library::is_liked`. Returns the URIs added, which are liked
    /// (`Library::mark_liked`), or `None` when the list was already right.
    pub fn reconcile(&mut self, newest: Paging<SavedTrack>, is_liked: impl Fn(&str) -> Option<bool>) -> Option<Vec<String>> {
        self.total = newest.total;
        let before = self.entries.len();
        let known: HashSet<&str> = self.entries.iter().map(|entry| entry.track.uri.as_str()).filter(|uri| is_liked(uri) != Some(false)).collect();
        // Spotify's list can trail an unlike by a moment; don't bring that song back.
        let fresh: Vec<SavedTrack> = newest.items.into_iter().filter(|saved| !known.contains(saved.track.uri.as_str()) && is_liked(&saved.track.uri) != Some(false)).collect();
        let removed = before - self.entries.iter().filter(|entry| is_liked(&entry.track.uri) != Some(false)).count();
        if removed == 0 && fresh.is_empty() {
            return None;
        }
        // Later pages moved by as many places as the list grew or shrank.
        if let Some(offset) = self.next_offset {
            self.next_offset = Some((offset + fresh.len()).saturating_sub(removed));
        }
        let uris: Vec<String> = fresh.iter().map(|saved| saved.track.uri.clone()).collect();
        let mut entries = Vec::with_capacity(before + fresh.len() - removed);
        for saved in fresh {
            self.added_id -= 1;
            entries.push(TrackEntry { id: self.added_id, track: saved.track, added_at: saved.added_at });
        }
        entries.extend(self.entries.drain(..).filter(|entry| is_liked(&entry.track.uri) != Some(false)));
        self.entries = entries;
        self.revision += 1;
        Some(uris)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_sort_as_a_person_reads_them() {
        let mut names = ["track 10", "Track 2", "alpha", "Beta", "track 1", "Track 02b", "Ünder", "zebra", ""];
        names.sort_by(|a, b| natural_order(a, b));
        assert_eq!(names, ["", "alpha", "Beta", "track 1", "Track 2", "Track 02b", "track 10", "zebra", "Ünder"]);
        assert_eq!(natural_order("Song", "song"), Ordering::Equal);
        assert_eq!(natural_order("a", "ab"), Ordering::Less);
        assert_eq!(natural_order("007", "7"), Ordering::Equal);
        assert_eq!(natural_order("99999999999999999999999", "100000000000000000000000"), Ordering::Less, "longer than any integer type");
        assert_eq!(natural_order("Алла", "борис"), Ordering::Less);
    }
}
