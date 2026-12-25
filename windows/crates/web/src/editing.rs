//! Changing the listener's playlists, and what goes with it: the order the
//! playlists were last used in, which of them hold a song, the "Add to
//! playlist" sheet's ticks before Done, and where a dragged row lands in
//! Spotify's numbering. Plain data, no requests: `Client` sends the edits and
//! the app hands the answers back here.
//!
//! The Mac app does the same things in Library/LibraryModel.swift; both follow
//! one description (Spotify's own save button and sheet, playlists by recency).

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::models::{PlayHistory, PlaylistRef};

/// Where the sheet can keep a song.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum SaveTarget {
    Liked,
    Playlist(String),
}

// MARK: Recency

/// When each playlist and album was last used, in seconds since 1970: played from
/// in Tint, added to through Tint, or played from anywhere as Spotify's recently
/// played list says. Kept in a small file of its own between runs, by Spotify's ID,
/// which no playlist shares with an album.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recents {
    #[serde(default)]
    played: HashMap<String, i64>,
}

impl Recents {
    /// Files never grow past this many of them; the oldest go first.
    pub const MOST: usize = 2000;

    pub fn latest(&self, id: &str) -> Option<i64> {
        self.played.get(id).copied()
    }

    /// Records a use. Returns whether it is newer than what was known.
    pub fn note(&mut self, id: &str, at: i64) -> bool {
        if id.is_empty() || self.latest(id).is_some_and(|known| known >= at) {
            return false;
        }
        self.played.insert(id.to_owned(), at);
        if self.played.len() > Self::MOST {
            let mut times: Vec<i64> = self.played.values().copied().collect();
            times.sort_unstable();
            let cut = times[self.played.len() - Self::MOST];
            self.played.retain(|_, at| *at >= cut);
        }
        true
    }

    /// Takes in the contexts of `me/player/recently-played`. Returns whether
    /// any playlist or album got a newer time.
    pub fn note_history(&mut self, history: &[PlayHistory]) -> bool {
        let mut changed = false;
        for item in history {
            let (Some(context), Some(at)) = (&item.context, item.played_at) else { continue };
            let kind = match context.kind.as_str() {
                "playlist" => crate::uri::Kind::Playlist,
                "album" => crate::uri::Kind::Album,
                _ => continue,
            };
            if let Some(id) = crate::uri::id(&context.uri, kind) {
                changed |= self.note(id, at.unix_seconds());
            }
        }
        changed
    }

    /// Orders playlists newest use first. Those never used keep the order
    /// they had, after the dated ones: sorting the API's order again and
    /// again keeps the API's order among them. Returns whether anything moved.
    pub fn sort(&self, playlists: &mut [PlaylistRef]) -> bool {
        let keys: Vec<String> = playlists.iter().map(|playlist| playlist.id.clone()).collect();
        // `Reverse(None)` sorts after every `Reverse(Some(_))`, and the sort is stable.
        playlists.sort_by_key(|playlist| std::cmp::Reverse(self.latest(&playlist.id)));
        playlists.iter().map(|playlist| &playlist.id).ne(keys.iter())
    }
}

// MARK: Which playlists hold a song

/// The songs of the listener's editable playlists, as far as they have been
/// loaded, each list kept under the snapshot it was read at. A playlist whose
/// snapshot has moved on since counts as unknown, so a song is never shown as
/// saved where it no longer is. Memory only.
#[derive(Clone, Debug, Default)]
pub struct Membership {
    lists: HashMap<String, Held>,
}

#[derive(Clone, Debug)]
struct Held {
    snapshot: Option<String>,
    uris: HashSet<String>,
}

impl Membership {
    /// Whether what is held for this playlist is of its present snapshot.
    pub fn is_fresh(&self, playlist: &PlaylistRef) -> bool {
        self.lists.get(&playlist.id).is_some_and(|held| held.snapshot == playlist.snapshot_id)
    }

    /// Keeps a playlist's songs as they were at `snapshot`.
    pub fn store(&mut self, id: &str, snapshot: Option<String>, uris: impl IntoIterator<Item = String>) {
        self.lists.insert(id.to_owned(), Held { snapshot, uris: uris.into_iter().collect() });
    }

    /// Whether the playlist holds the song; `None` while that isn't known.
    pub fn holds(&self, playlist: &PlaylistRef, uri: &str) -> Option<bool> {
        let held = self.lists.get(&playlist.id).filter(|held| held.snapshot == playlist.snapshot_id)?;
        Some(held.uris.contains(uri))
    }

    /// Whether any of these playlists is known to hold the song. Unknown ones
    /// count as not: a row's button never waits for a request.
    pub fn saved_anywhere<'a>(&self, uri: &str, playlists: impl IntoIterator<Item = &'a PlaylistRef>) -> bool {
        playlists.into_iter().any(|playlist| self.holds(playlist, uri) == Some(true))
    }

    /// An edit Tint made went through: what was held at `before` is brought
    /// forward to `after`. Held at another snapshot, it is dropped instead,
    /// since the edit can't be laid over a version it wasn't made on.
    pub fn edited(&mut self, id: &str, before: Option<&str>, after: &str, added: &[String], removed: &[String]) {
        let Some(held) = self.lists.get_mut(id) else { return };
        if held.snapshot.as_deref() != before {
            self.lists.remove(id);
            return;
        }
        for uri in removed {
            held.uris.remove(uri);
        }
        held.uris.extend(added.iter().cloned());
        held.snapshot = Some(after.to_owned());
    }

    pub fn forget(&mut self, id: &str) {
        self.lists.remove(id);
    }

    pub fn clear(&mut self) {
        self.lists.clear();
    }
}

// MARK: The sheet

/// The "Add to playlist" sheet for one song: where the song was when the
/// sheet opened, and what the listener has ticked or unticked since. Nothing
/// is sent until Done, which sends `changes()`.
#[derive(Clone, Debug)]
pub struct SaveSheet {
    uri: String,
    /// Where the song is, as far as known; a playlist still loading is absent.
    initial: HashMap<SaveTarget, bool>,
    /// What differs from `initial`, in the order it was ticked.
    staged: Vec<(SaveTarget, bool)>,
}

impl SaveSheet {
    pub fn new(uri: &str, liked: bool) -> SaveSheet {
        SaveSheet { uri: uri.to_owned(), initial: HashMap::from([(SaveTarget::Liked, liked)]), staged: Vec::new() }
    }

    pub fn uri(&self) -> &str {
        &self.uri
    }

    /// Where the song is, once a playlist's songs have loaded. A tick the
    /// listener made meanwhile stays (it can't be made while loading, but an
    /// answer may come twice).
    pub fn know(&mut self, target: SaveTarget, held: bool) {
        self.initial.insert(target.clone(), held);
        self.staged.retain(|(staged, ticked)| *staged != target || *ticked != held);
    }

    /// Whether the song was there when it became known: what puts a row
    /// under "Saved in". Ticking doesn't move rows.
    pub fn was_in(&self, target: &SaveTarget) -> Option<bool> {
        self.initial.get(target).copied()
    }

    /// The tick a row shows; `None` while its playlist is loading.
    pub fn is_ticked(&self, target: &SaveTarget) -> Option<bool> {
        let initial = self.was_in(target)?;
        Some(self.staged.iter().find(|(staged, _)| staged == target).map_or(initial, |(_, ticked)| *ticked))
    }

    /// Ticks or unticks a row. A row still loading can't be: returns false.
    pub fn toggle(&mut self, target: &SaveTarget) -> bool {
        let (Some(initial), Some(ticked)) = (self.was_in(target), self.is_ticked(target)) else { return false };
        self.staged.retain(|(staged, _)| staged != target);
        if !ticked != initial {
            self.staged.push((target.clone(), !ticked));
        }
        true
    }

    /// A playlist made from the sheet already holds the song: it shows ticked
    /// and isn't sent again.
    pub fn created(&mut self, id: &str) {
        self.know(SaveTarget::Playlist(id.to_owned()), true);
    }

    /// Whether Done has anything to send: what the footer shows Done for.
    pub fn is_changed(&self) -> bool {
        !self.staged.is_empty()
    }

    /// What Done sends: each target with whether the song should be there.
    pub fn changes(&self) -> &[(SaveTarget, bool)] {
        &self.staged
    }

    /// The sheet's two lists. "Saved in": Liked Songs first, then the
    /// playlists that held the song. "Recently updated": the other editable
    /// playlists in the order given (newest use first), loading ones among
    /// them. A filter keeps the names that contain it, any case.
    pub fn sections<'a>(&self, editable: impl IntoIterator<Item = &'a PlaylistRef>, filter: &str) -> (Vec<SaveTarget>, Vec<SaveTarget>) {
        let query = filter.trim().to_lowercase();
        let wanted = |name: &str| query.is_empty() || name.to_lowercase().contains(&query);
        let mut saved = Vec::new();
        let mut others = Vec::new();
        if wanted("Liked Songs") {
            saved.push(SaveTarget::Liked);
        }
        for playlist in editable {
            if !wanted(&playlist.name) {
                continue;
            }
            let target = SaveTarget::Playlist(playlist.id.clone());
            if self.was_in(&target) == Some(true) { saved.push(target) } else { others.push(target) }
        }
        (saved, others)
    }
}

/// The name for a playlist made from the sheet: the song's title, as Spotify
/// names one made from a song, or "My Playlist #n" when there is no title.
pub fn new_playlist_name<'a>(title: &str, existing: impl IntoIterator<Item = &'a str>) -> String {
    let title = title.trim();
    if !title.is_empty() {
        return title.to_owned();
    }
    let taken: HashSet<&str> = existing.into_iter().collect();
    let number = (1..).find(|number| !taken.contains(format!("My Playlist #{number}").as_str())).unwrap_or(1);
    format!("My Playlist #{number}")
}

// MARK: Moving a row

/// A move in Spotify's terms: the song at `range_start` goes before the one
/// now at `insert_before` (the list's length for its end). Both count the
/// list as it is before the move, entries Tint can't show included.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reorder {
    pub range_start: usize,
    pub insert_before: usize,
}

impl Reorder {
    /// The row at `from` dropped into the gap before row `gap` (`rows` for
    /// after the last). `positions` are the rows' places in Spotify's list,
    /// ascending; they skip entries the list leaves out. `None` for a drop
    /// that leaves the row where it was.
    pub fn of_rows(positions: &[usize], from: usize, gap: usize) -> Option<Reorder> {
        let rows = positions.len();
        if from >= rows || gap > rows || gap == from || gap == from + 1 {
            return None;
        }
        let insert_before = if gap == rows { positions[rows - 1] + 1 } else { positions[gap] };
        Some(Reorder { range_start: positions[from], insert_before })
    }

    /// Where the moved row ends up among the rows.
    pub fn row_after(from: usize, gap: usize) -> usize {
        if gap > from { gap - 1 } else { gap }
    }

    /// Where a song at `position` stands once the move is made.
    pub fn shifted(self, position: usize) -> usize {
        let Reorder { range_start: start, insert_before: before } = self;
        if position == start {
            if before > start { before - 1 } else { before }
        } else if start < before && position > start && position < before {
            position - 1
        } else if before < start && position >= before && position < start {
            position + 1
        } else {
            position
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{PlayContext, PlaylistOwner, Timestamp, Track};

    fn playlist(id: &str, snapshot: &str) -> PlaylistRef {
        PlaylistRef {
            id: id.into(),
            uri: format!("spotify:playlist:{id}"),
            name: format!("Mix {id}"),
            description: None,
            images: Vec::new(),
            owner: PlaylistOwner { id: "me".into(), display_name: None },
            collaborative: None,
            item_count: Some(3),
            snapshot_id: Some(snapshot.into()),
        }
    }

    fn played(context: Option<(&str, &str)>, at: i64) -> PlayHistory {
        PlayHistory {
            track: Track {
                id: Some("t".into()),
                uri: "spotify:track:t".into(),
                name: "An Invented Song".into(),
                duration_ms: 1000,
                explicit: false,
                artists: Vec::new(),
                album: None,
                track_number: None,
                disc_number: None,
                is_local: false,
                is_playable: None,
            },
            context: context.map(|(kind, uri)| PlayContext { kind: kind.into(), uri: uri.into() }),
            played_at: Some(Timestamp::from_unix_seconds(at)),
        }
    }

    #[test]
    fn playlists_go_newest_use_first_and_the_undated_keep_the_apis_order() {
        let mut recents = Recents::default();
        let mut list: Vec<PlaylistRef> = ["a", "b", "c", "d", "e"].iter().map(|id| playlist(id, "s")).collect();
        assert!(!recents.sort(&mut list), "nothing dated: the API's order stands");
        assert!(recents.note("d", 100));
        assert!(recents.note("b", 300));
        assert!(!recents.note("b", 200), "an older use changes nothing");
        assert!(recents.sort(&mut list));
        assert_eq!(list.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["b", "d", "a", "c", "e"]);
        // Sorting again from the sorted list keeps a, c, e in the API's order.
        assert!(recents.note("e", 400));
        recents.sort(&mut list);
        assert_eq!(list.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["e", "b", "d", "a", "c"]);
        assert!(!recents.sort(&mut list));
    }

    #[test]
    fn recently_played_dates_playlist_and_album_contexts() {
        let mut recents = Recents::default();
        let history = [
            played(Some(("playlist", "spotify:playlist:p1")), 50),
            played(Some(("album", "spotify:album:x")), 60),
            played(Some(("artist", "spotify:artist:y")), 65),
            played(None, 70),
            played(Some(("playlist", "spotify:playlist:p1")), 40),
            played(Some(("playlist", "spotify:playlist:p2")), 30),
        ];
        assert!(recents.note_history(&history));
        assert_eq!(recents.latest("p1"), Some(50));
        assert_eq!(recents.latest("p2"), Some(30));
        assert_eq!((recents.latest("x"), recents.latest("y")), (Some(60), None));
        assert!(!recents.note_history(&history), "the same answer again is nothing new");
        let saved = serde_json::to_string(&recents).unwrap();
        assert_eq!(serde_json::from_str::<Recents>(&saved).unwrap(), recents);
        assert_eq!(serde_json::from_str::<Recents>("{}").unwrap(), Recents::default());
    }

    #[test]
    fn the_file_keeps_the_newest_uses_only() {
        let mut recents = Recents::default();
        for index in 0..(Recents::MOST as i64 + 10) {
            recents.note(&format!("p{index}"), index);
        }
        assert!(recents.played.len() <= Recents::MOST);
        assert_eq!(recents.latest("p0"), None);
        assert_eq!(recents.latest(&format!("p{}", Recents::MOST + 9)), Some(Recents::MOST as i64 + 9));
    }

    #[test]
    fn membership_counts_only_what_is_known_at_the_present_snapshot() {
        let mut held = Membership::default();
        let mut mix = playlist("m", "s1");
        let song = "spotify:track:one".to_owned();
        assert_eq!(held.holds(&mix, &song), None);
        held.store("m", Some("s1".into()), [song.clone()]);
        assert!(held.is_fresh(&mix));
        assert_eq!(held.holds(&mix, &song), Some(true));
        assert_eq!(held.holds(&mix, "spotify:track:two"), Some(false));
        assert!(held.saved_anywhere(&song, [&mix]));
        // Edited elsewhere: the snapshot moved on and nothing is claimed.
        mix.snapshot_id = Some("s2".into());
        assert!(!held.is_fresh(&mix));
        assert_eq!(held.holds(&mix, &song), None);
        assert!(!held.saved_anywhere(&song, [&mix]));
    }

    #[test]
    fn an_edit_is_carried_forward_only_from_the_snapshot_it_was_made_on() {
        let mut held = Membership::default();
        let (one, two) = ("spotify:track:one".to_owned(), "spotify:track:two".to_owned());
        held.store("m", Some("s1".into()), [one.clone()]);
        held.edited("m", Some("s1"), "s2", std::slice::from_ref(&two), std::slice::from_ref(&one));
        let mix = playlist("m", "s2");
        assert_eq!((held.holds(&mix, &one), held.holds(&mix, &two)), (Some(false), Some(true)));
        // Made against a version that isn't the one held: the list is dropped.
        held.edited("m", Some("s9"), "s3", &[], &[]);
        assert_eq!(held.holds(&playlist("m", "s3"), &two), None);
        assert_eq!(held.holds(&mix, &two), None);
    }

    #[test]
    fn the_sheet_stages_ticks_and_done_sends_only_what_changed() {
        let mut sheet = SaveSheet::new("spotify:track:one", true);
        let (a, b) = (SaveTarget::Playlist("a".into()), SaveTarget::Playlist("b".into()));
        assert!(!sheet.is_changed());
        assert_eq!(sheet.is_ticked(&a), None, "loading");
        assert!(!sheet.toggle(&a), "a loading row can't be ticked");
        sheet.know(a.clone(), true);
        sheet.know(b.clone(), false);
        assert!(sheet.toggle(&SaveTarget::Liked));
        assert!(sheet.toggle(&b));
        assert_eq!(sheet.is_ticked(&SaveTarget::Liked), Some(false));
        assert_eq!(sheet.changes(), [(SaveTarget::Liked, false), (b.clone(), true)]);
        // Ticked back, a row is no change at all.
        assert!(sheet.toggle(&SaveTarget::Liked));
        assert_eq!(sheet.changes(), [(b.clone(), true)]);
        assert!(sheet.toggle(&b));
        assert!(!sheet.is_changed());
        assert!(sheet.toggle(&a));
        assert_eq!(sheet.changes(), [(a.clone(), false)]);
        // A playlist made from the sheet holds the song already.
        sheet.created("new");
        assert_eq!(sheet.is_ticked(&SaveTarget::Playlist("new".into())), Some(true));
        assert_eq!(sheet.changes(), [(a, false)]);
    }

    #[test]
    fn the_sheet_lists_liked_songs_and_holders_first_and_filters_by_name() {
        let mut sheet = SaveSheet::new("spotify:track:one", false);
        let lists: Vec<PlaylistRef> = ["a", "b", "c"].iter().map(|id| playlist(id, "s")).collect();
        sheet.know(SaveTarget::Playlist("b".into()), true);
        sheet.know(SaveTarget::Playlist("a".into()), false);
        let (saved, others) = sheet.sections(&lists, "");
        assert_eq!(saved, [SaveTarget::Liked, SaveTarget::Playlist("b".into())]);
        assert_eq!(others, [SaveTarget::Playlist("a".into()), SaveTarget::Playlist("c".into())], "c is loading and listed anyway");
        // Ticking doesn't move a row between the lists.
        sheet.toggle(&SaveTarget::Playlist("a".into()));
        assert_eq!(sheet.sections(&lists, "").1[0], SaveTarget::Playlist("a".into()));
        let (saved, others) = sheet.sections(&lists, "  mix C ");
        assert!(saved.is_empty());
        assert_eq!(others, [SaveTarget::Playlist("c".into())]);
        assert_eq!(sheet.sections(&lists, "liked").0, [SaveTarget::Liked]);
    }

    #[test]
    fn a_new_playlist_is_named_after_the_song() {
        assert_eq!(new_playlist_name("  Paper Lanterns ", ["x"]), "Paper Lanterns");
        assert_eq!(new_playlist_name("", ["My Playlist #1", "Other", "My Playlist #2"]), "My Playlist #3");
        assert_eq!(new_playlist_name(" ", Vec::<&str>::new()), "My Playlist #1");
    }

    #[test]
    fn a_dropped_row_is_told_in_spotifys_positions() {
        // Five rows with nothing left out: Spotify's own examples.
        let plain = [0, 1, 2, 3, 4];
        assert_eq!(Reorder::of_rows(&plain, 0, 5), Some(Reorder { range_start: 0, insert_before: 5 }), "first to the end");
        assert_eq!(Reorder::of_rows(&plain, 4, 0), Some(Reorder { range_start: 4, insert_before: 0 }), "last to the start");
        assert_eq!(Reorder::of_rows(&plain, 1, 3), Some(Reorder { range_start: 1, insert_before: 3 }));
        assert_eq!(Reorder::of_rows(&plain, 2, 2), None, "dropped where it was");
        assert_eq!(Reorder::of_rows(&plain, 2, 3), None, "dropped just after itself");
        assert_eq!(Reorder::of_rows(&plain, 5, 0), None);
        assert_eq!(Reorder::of_rows(&plain, 0, 6), None);
        // Entries the list leaves out (removed songs) still count in Spotify's list.
        let gaps = [0, 1, 4, 5, 9];
        assert_eq!(Reorder::of_rows(&gaps, 1, 3), Some(Reorder { range_start: 1, insert_before: 5 }));
        assert_eq!(Reorder::of_rows(&gaps, 3, 5), Some(Reorder { range_start: 5, insert_before: 10 }));
        assert_eq!(Reorder::row_after(1, 3), 2);
        assert_eq!(Reorder::row_after(3, 1), 1);
    }

    #[test]
    fn every_position_moves_as_spotify_moves_it() {
        // Apply a move to a list and compare with `shifted` for every place.
        fn moved(len: usize, reorder: Reorder) -> Vec<usize> {
            let mut list: Vec<usize> = (0..len).collect();
            let item = list.remove(reorder.range_start);
            let at = if reorder.insert_before > reorder.range_start { reorder.insert_before - 1 } else { reorder.insert_before };
            list.insert(at, item);
            // Where each original position ended up.
            let mut after = vec![0; len];
            for (place, original) in list.into_iter().enumerate() {
                after[original] = place;
            }
            after
        }
        for len in 1..7 {
            for start in 0..len {
                for before in 0..=len {
                    let reorder = Reorder { range_start: start, insert_before: before };
                    let expected = moved(len, reorder);
                    let shifted: Vec<usize> = (0..len).map(|position| reorder.shifted(position)).collect();
                    assert_eq!(shifted, expected, "{reorder:?} over {len}");
                }
            }
        }
    }
}
