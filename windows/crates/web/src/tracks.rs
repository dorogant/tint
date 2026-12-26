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

/// A page as the list takes it in: the songs with when they were added and
/// their places in Spotify's list, whether more follow, and the list's size
/// when the page says it.
type Rows = (Vec<(Track, Option<Timestamp>, usize)>, bool, Option<u32>);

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
    /// Each entry's place in Spotify's list, ascending. A playlist's entries
    /// that aren't songs are left out of `entries` but keep their places,
    /// which a move or a removal has to name.
    positions: Vec<usize>,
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
        TrackList { entries: Vec::new(), positions: Vec::new(), revision: 0, total: None, next_offset: Some(0), loading: false, error: None, page_size, epoch: 0, next_id: 0, added_id: 0 }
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
        self.positions.clear();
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
            let start = page.offset.map_or(request.offset, |offset| offset as usize);
            let rows = page.items.into_iter().enumerate().map(|(index, saved)| (saved.track, saved.added_at, start + index)).collect();
            (rows, page.next.is_some(), page.total)
        }))
    }

    /// Takes in a page of a playlist. Entries that aren't songs are left out.
    /// Returns how many rows it added.
    pub fn finish_playlist(&mut self, request: PageRequest, page: Result<Paging<PlaylistItem>, ApiError>) -> usize {
        self.finish(request, page.map(|page| {
            let start = page.offset.map_or(request.offset, |offset| offset as usize);
            let rows = page.items.into_iter().enumerate().filter_map(|(index, item)| Some((item.track?, item.added_at, start + index))).collect();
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
                for (track, added_at, position) in rows {
                    self.entries.push(TrackEntry { id: self.next_id, track, added_at });
                    self.positions.push(position);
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
        // A song that left lets the next one up onto the end of the page. It isn't new: it comes with the
        // page after this one, so what the list lacks is only new above the last song it has.
        let new = match newest.items.iter().rposition(|saved| known.contains(saved.track.uri.as_str())) {
            Some(last) if self.next_offset.is_some() => last,
            _ => newest.items.len(),
        };
        // Spotify's list can trail an unlike by a moment; don't bring that song back.
        let fresh: Vec<SavedTrack> = newest.items.into_iter().take(new).filter(|saved| !known.contains(saved.track.uri.as_str()) && is_liked(&saved.track.uri) != Some(false)).collect();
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
        // Liked Songs is never edited by place: plain numbering does.
        self.positions = (0..self.entries.len()).collect();
        self.revision += 1;
        Some(uris)
    }

    // MARK: Edits (a playlist the listener owns or collaborates on)

    /// Each entry's place in Spotify's list.
    pub fn positions(&self) -> &[usize] {
        &self.positions
    }

    /// The list as it is, to put back if an edit made on it is refused.
    pub fn checkpoint(&self) -> TrackListCheckpoint {
        TrackListCheckpoint { entries: self.entries.clone(), positions: self.positions.clone(), next_offset: self.next_offset, epoch: self.epoch }
    }

    /// Puts back what `checkpoint` kept, unless the list was emptied since.
    pub fn restore(&mut self, checkpoint: TrackListCheckpoint) {
        if checkpoint.epoch != self.epoch {
            return;
        }
        self.entries = checkpoint.entries;
        self.positions = checkpoint.positions;
        self.next_offset = checkpoint.next_offset;
        self.revision += 1;
    }

    /// Moves the entry at `from` into the gap before entry `gap` (the entry
    /// count for the end), as a drag drops it. Returns the move in Spotify's
    /// terms, or `None` when the entry stays where it was.
    pub fn move_entry(&mut self, from: usize, gap: usize) -> Option<crate::editing::Reorder> {
        let reorder = crate::editing::Reorder::of_rows(&self.positions, from, gap)?;
        let to = crate::editing::Reorder::row_after(from, gap);
        let entry = self.entries.remove(from);
        self.entries.insert(to, entry);
        self.positions.remove(from);
        self.positions.insert(to, reorder.range_start);
        for position in &mut self.positions {
            *position = reorder.shifted(*position);
        }
        self.revision += 1;
        Some(reorder)
    }

    /// Takes every entry of this song out, as Spotify's removal by URI does.
    /// Returns how many there were.
    pub fn remove_uri(&mut self, uri: &str) -> usize {
        let mut removed = 0;
        let mut kept_entries = Vec::with_capacity(self.entries.len());
        let mut kept_positions = Vec::with_capacity(self.positions.len());
        for (entry, position) in self.entries.drain(..).zip(self.positions.drain(..)) {
            if entry.track.uri == uri {
                removed += 1;
            } else {
                kept_entries.push(entry);
                kept_positions.push(position - removed);
            }
        }
        self.entries = kept_entries;
        self.positions = kept_positions;
        if removed > 0 {
            // Pages not loaded yet moved up by as many places.
            if let Some(offset) = self.next_offset {
                self.next_offset = Some(offset.saturating_sub(removed));
            }
            self.revision += 1;
        }
        removed
    }

    /// A song added at the end through Tint. Only taken while the whole list
    /// is loaded; otherwise it arrives with the last page.
    pub fn append(&mut self, track: Track, added_at: Option<Timestamp>) -> bool {
        if self.next_offset.is_some() || self.loading {
            return false;
        }
        let position = self.positions.last().map_or(0, |last| last + 1);
        self.entries.push(TrackEntry { id: self.next_id, track, added_at });
        self.positions.push(position);
        self.next_id += 1;
        self.revision += 1;
        true
    }
}

/// What `TrackList::checkpoint` keeps.
#[derive(Clone, Debug)]
pub struct TrackListCheckpoint {
    entries: Vec<TrackEntry>,
    positions: Vec<usize>,
    next_offset: Option<usize>,
    epoch: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(name: &str) -> Track {
        Track {
            id: Some(name.into()),
            uri: format!("spotify:track:{name}"),
            name: name.into(),
            duration_ms: 1000,
            explicit: false,
            artists: Vec::new(),
            album: None,
            track_number: None,
            disc_number: None,
            is_local: false,
            is_playable: None,
        }
    }

    fn loaded(names: &[Option<&str>]) -> TrackList {
        let mut list = TrackList::playlist();
        let request = list.begin_page().unwrap();
        let items = names.iter().map(|name| PlaylistItem { added_at: None, track: name.map(song) }).collect();
        list.finish_playlist(request, Ok(Paging { items, next: None, total: Some(names.len() as u32), offset: Some(0) }));
        list
    }

    fn names(list: &TrackList) -> Vec<&str> {
        list.entries().iter().map(|entry| entry.track.name.as_str()).collect()
    }

    #[test]
    fn entries_keep_their_places_past_what_the_list_leaves_out() {
        let list = loaded(&[Some("a"), None, Some("b"), Some("c"), None, Some("d")]);
        assert_eq!(names(&list), ["a", "b", "c", "d"]);
        assert_eq!(list.positions(), [0, 2, 3, 5]);
    }

    #[test]
    fn a_move_is_made_here_and_told_in_spotifys_places() {
        let mut list = loaded(&[Some("a"), None, Some("b"), Some("c"), Some("d")]);
        let revision = list.revision();
        // d before b: Spotify moves place 4 before place 2.
        assert_eq!(list.move_entry(3, 1), Some(crate::editing::Reorder { range_start: 4, insert_before: 2 }));
        assert_eq!(names(&list), ["a", "d", "b", "c"]);
        assert_eq!(list.positions(), [0, 2, 3, 4], "the removed entry at 1 stays put");
        assert!(list.revision() > revision);
        // a to the end.
        assert_eq!(list.move_entry(0, 4), Some(crate::editing::Reorder { range_start: 0, insert_before: 5 }));
        assert_eq!(names(&list), ["d", "b", "c", "a"]);
        assert_eq!(list.positions(), [1, 2, 3, 4]);
        assert_eq!(list.move_entry(1, 2), None);
        let mut positions = list.positions().to_vec();
        positions.sort_unstable();
        assert_eq!(positions, list.positions(), "always ascending");
    }

    #[test]
    fn a_removal_takes_every_copy_and_can_be_put_back() {
        let mut list = loaded(&[Some("a"), Some("b"), Some("a"), Some("c")]);
        let before = list.checkpoint();
        assert_eq!(list.remove_uri("spotify:track:a"), 2);
        assert_eq!(names(&list), ["b", "c"]);
        assert_eq!(list.positions(), [0, 1]);
        assert_eq!(list.remove_uri("spotify:track:zz"), 0);
        list.restore(before);
        assert_eq!(names(&list), ["a", "b", "a", "c"]);
        assert_eq!(list.positions(), [0, 1, 2, 3]);
        // Emptied for another playlist since: nothing is put back.
        let stale = list.checkpoint();
        list.reset();
        list.restore(stale);
        assert!(list.entries().is_empty());
    }

    #[test]
    fn a_song_is_appended_only_to_a_whole_list() {
        let mut list = loaded(&[Some("a"), None]);
        assert!(list.append(song("b"), None));
        assert_eq!(list.positions(), [0, 1], "after the last song Tint shows");
        let mut partial = TrackList::playlist();
        assert!(!partial.append(song("b"), None));
    }

    #[test]
    fn a_song_that_moves_up_as_another_leaves_is_not_a_new_one() {
        let page = |songs: std::ops::Range<usize>, without: &str| {
            let items = songs.map(|place| song(&place.to_string())).filter(|track| track.name != without).take(50);
            Paging { items: items.map(|track| SavedTrack { added_at: None, track }).collect(), next: Some("more".into()), total: None, offset: None }
        };
        let mut list = TrackList::liked_songs();
        let request = list.begin_page().unwrap();
        list.finish_saved(request, Ok(page(0..120, "")));

        // The fourth is unliked, and Spotify's first page ends with the one that was 51st.
        let is_liked = |uri: &str| (uri == "spotify:track:3").then_some(false);
        assert_eq!(list.reconcile(page(0..120, "3"), is_liked), Some(Vec::new()));
        assert_eq!((names(&list).len(), &names(&list)[..4]), (49, &["0", "1", "2", "4"][..]));

        // It comes in its place, with the next page.
        let request = list.begin_page().unwrap();
        assert_eq!(request.offset, 49);
        list.finish_saved(request, Ok(page(50..120, "")));
        assert_eq!(names(&list)[48..51], ["49", "50", "51"]);
    }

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
