//! The library's pages behind Home: Liked Songs, a playlist, an album, an
//! artist, saved albums and search. Each keeps what it loaded while it is the
//! page that shows; Liked Songs is kept for the whole run, as on the Mac.

use std::time::Instant;

use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use tint_player::PlayRequest;
use tint_web::uri::{self, Kind};
use tint_web::{AlbumPage, AlbumRef, ApiError, Artist, ArtistPage, Connection, PlaylistRef, SavedAlbumsState, ShownTracks, Track, TrackEntry, TrackList, play_rows};

use super::covers::List;
use super::library::{Route, ask};
use super::{App, with};
use crate::thumbs::Size;
use crate::{AlbumData, AlbumsData, ArtistData, Card, CardKind, LoadState, PageHead, Pages, PlaylistData, SearchData, SearchState, SongsData, TrackRow};

/// What the open pages loaded.
#[derive(Default)]
pub(super) struct Open {
    /// Home's recent songs: each one's URI and where to resume it.
    pub recent: Vec<(String, Option<String>)>,
    pub songs: Option<Listing>,
    pub playlist: Option<PlaylistPage>,
    pub album: Option<(String, Result<Option<AlbumPage>, String>)>,
    pub artist: Option<ArtistView>,
}

/// A long list of songs as a page shows it: loaded a page at a time, then
/// filtered and sorted.
pub(super) struct Listing {
    pub(super) list: TrackList,
    shown: ShownTracks,
    pub(super) filter: String,
    pub(super) sort: tint_web::TrackSort,
    /// Where in `list` each row of the model is.
    pub(super) rows: Vec<usize>,
    /// A row chosen near the end of what is loaded: played once the next page is in.
    pending_play: Option<i64>,
}

impl Listing {
    fn new(list: TrackList) -> Listing {
        Listing { list, shown: ShownTracks::new(), filter: String::new(), sort: tint_web::TrackSort::Custom, rows: Vec::new(), pending_play: None }
    }
}

pub(super) struct PlaylistPage {
    pub(super) id: String,
    pub(super) playlist: Option<PlaylistRef>,
    /// Why it couldn't be opened, and whether Try Again could help.
    failed: Option<(String, bool)>,
    pub(super) listing: Listing,
}

pub(super) struct ArtistView {
    id: String,
    page: Result<Option<ArtistPage>, String>,
    shown: usize,
    loading_more: bool,
}

/// Liked Songs or the open playlist.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Which {
    Songs,
    Playlist,
}

impl Which {
    fn list(self) -> List {
        match self {
            Which::Songs => List::SongsRows,
            Which::Playlist => List::PlaylistRows,
        }
    }
}

pub(super) fn track_row(track: &Track, number: i32, liked: Option<bool>) -> TrackRow {
    let artists: Vec<crate::ArtistRef> =
        track.artists.iter().map(|artist| crate::ArtistRef { id: artist.id.clone().unwrap_or_default().into(), name: artist.name.as_str().into() }).collect();
    TrackRow {
        uri: track.uri.as_str().into(),
        number,
        title: track.name.as_str().into(),
        explicit: track.explicit,
        artists: ModelRc::new(VecModel::from(artists)),
        artist_line: track.artist_line().into(),
        album: track.album.as_ref().map(|album| album.name.as_str()).unwrap_or_default().into(),
        album_id: track.album.as_ref().filter(|_| !track.is_local).map(|album| album.id.as_str()).unwrap_or_default().into(),
        duration: tint_web::format::duration(track.duration_ms).into(),
        cover: Default::default(),
        has_cover: false,
        liked: liked.unwrap_or(false),
        saved: liked.unwrap_or(false),
        unplayable: track.is_playable == Some(false),
        local: track.is_local,
    }
}

/// A song's row with what the library knows of it: liked, and saved anywhere.
pub(super) fn song_row(track: &Track, number: i32, library: &tint_web::Library) -> TrackRow {
    let mut row = track_row(track, number, library.is_liked(&track.uri));
    row.saved = library.is_saved(&track.uri);
    row
}

pub(super) fn album_card(album: &AlbumRef) -> Card {
    Card {
        id: album.id.as_str().into(),
        uri: album.uri.as_str().into(),
        kind: CardKind::Album,
        title: album.name.as_str().into(),
        subtitle: album.artist_line().into(),
        cover: Default::default(),
        has_cover: false,
    }
}

pub(super) fn artist_card(artist: &Artist) -> Card {
    Card {
        id: artist.id.as_str().into(),
        uri: artist.uri.as_str().into(),
        kind: CardKind::Artist,
        title: artist.name.as_str().into(),
        subtitle: Default::default(),
        cover: Default::default(),
        has_cover: false,
    }
}

pub(super) fn playlist_card(playlist: &PlaylistRef) -> Card {
    Card {
        id: playlist.id.as_str().into(),
        uri: playlist.uri.as_str().into(),
        kind: CardKind::Playlist,
        title: playlist.name.as_str().into(),
        subtitle: playlist.owner.display_name.as_deref().unwrap_or(&playlist.owner.id).into(),
        cover: Default::default(),
        has_cover: false,
    }
}

/// "1 hr 12 min" or "48 min".
fn running_time(ms: u64) -> String {
    let total = tint_web::format::total(ms);
    if total.hours > 0 { format!("{} hr {} min", total.hours, total.minutes) } else { format!("{} min", total.minutes) }
}

pub(super) fn count(number: usize, one: &str, many: &str) -> String {
    let digits = number.to_string();
    let mut grouped = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    format!("{grouped} {}", if number == 1 { one } else { many })
}

fn sort_from(order: crate::TrackSort) -> tint_web::TrackSort {
    match order {
        crate::TrackSort::Custom => tint_web::TrackSort::Custom,
        crate::TrackSort::Title => tint_web::TrackSort::Title,
        crate::TrackSort::Artist => tint_web::TrackSort::Artist,
        crate::TrackSort::Album => tint_web::TrackSort::Album,
        crate::TrackSort::Added => tint_web::TrackSort::Added,
        crate::TrackSort::Duration => tint_web::TrackSort::Duration,
    }
}

fn error_text(error: &ApiError) -> String {
    error.to_string()
}

impl App {
    pub(super) fn bind_pages(&mut self, window: &crate::MainWindow) {
        let models = &self.browser.models;
        let songs = window.global::<SongsData>();
        songs.set_rows(ModelRc::from(models.songs_rows.clone()));
        songs.on_play(|index| with(|app| app.play_row(Which::Songs, index as usize)));
        songs.on_play_all(|| with(|app| app.play_all(Which::Songs, false)));
        songs.on_shuffle_all(|| with(|app| app.play_all(Which::Songs, true)));
        songs.on_find(|text| with(|app| app.find(Which::Songs, Some(text.as_str()), None)));
        songs.on_sort_by(|order| with(|app| app.find(Which::Songs, None, Some(sort_from(order)))));
        songs.on_more(|| with(|app| app.load_more(Which::Songs)));
        songs.on_retry(|| with(|app| app.retry_listing(Which::Songs)));
        songs.on_rows_in_view(|first, last| with(|app| app.covers_in_view(List::SongsRows, first.max(0) as usize, last.max(0) as usize)));

        let playlist = window.global::<PlaylistData>();
        playlist.set_rows(ModelRc::from(models.playlist_rows.clone()));
        playlist.on_play(|index| with(|app| app.play_row(Which::Playlist, index as usize)));
        playlist.on_play_all(|| with(|app| app.play_all(Which::Playlist, false)));
        playlist.on_shuffle_all(|| with(|app| app.play_all(Which::Playlist, true)));
        playlist.on_toggle_pin(|| with(|app| {
            if let Some(id) = app.browser.open.playlist.as_ref().map(|page| page.id.clone()) {
                app.toggle_pin(&id);
            }
        }));
        playlist.on_find(|text| with(|app| app.find(Which::Playlist, Some(text.as_str()), None)));
        playlist.on_sort_by(|order| with(|app| app.find(Which::Playlist, None, Some(sort_from(order)))));
        playlist.on_more(|| with(|app| app.load_more(Which::Playlist)));
        playlist.on_retry(|| with(|app| app.retry_listing(Which::Playlist)));
        playlist.on_rows_in_view(|first, last| with(|app| app.covers_in_view(List::PlaylistRows, first.max(0) as usize, last.max(0) as usize)));

        let album = window.global::<AlbumData>();
        album.set_rows(ModelRc::from(models.album_rows.clone()));
        album.on_play(|index| with(|app| app.play_album(Some(index as usize), false)));
        album.on_play_all(|| with(|app| app.play_album(None, false)));
        album.on_shuffle_all(|| with(|app| app.play_album(None, true)));
        album.on_retry(|| with(|app| {
            if let Some((id, _)) = app.browser.open.album.take() {
                app.open_album(&id);
            }
        }));

        let artist = window.global::<ArtistData>();
        artist.set_popular(ModelRc::from(models.popular.clone()));
        artist.set_albums(ModelRc::from(models.artist_albums.clone()));
        artist.on_play(|index| with(|app| app.play_popular(index as usize)));
        artist.on_play_all(|| with(|app| {
            if let Some(view) = &app.browser.open.artist {
                let uri = uri::uri(Kind::Artist, &view.id);
                app.play_context(&uri, false);
            }
        }));
        artist.on_show_more(|| with(|app| app.show_more_popular()));
        artist.on_retry(|| with(|app| {
            if let Some(view) = app.browser.open.artist.take() {
                app.open_artist(&view.id);
            }
        }));

        let albums = window.global::<AlbumsData>();
        albums.set_albums(ModelRc::from(models.albums.clone()));
        albums.on_retry(|| with(|app| app.reload_saved_albums()));
        albums.on_rows_in_view(|first, last| with(|app| app.covers_in_view(List::Albums, first.max(0) as usize, last.max(0) as usize)));

        let search = window.global::<SearchData>();
        search.set_songs(ModelRc::from(models.search_songs.clone()));
        search.set_artists(ModelRc::from(models.search_artists.clone()));
        search.set_albums(ModelRc::from(models.search_albums.clone()));
        search.set_playlists(ModelRc::from(models.search_playlists.clone()));
        search.on_play(|index| with(|app| app.play_search_song(index as usize)));
        search.on_show_more(|| with(|app| {
            if let Some(request) = app.browser.search.load_more_songs() {
                app.show_search();
                app.run_search(request);
            }
        }));
        search.on_rows_in_view(|first, last| with(|app| app.covers_in_view(List::SearchSongs, first.max(0) as usize, last.max(0) as usize)));
    }

    fn listing(&mut self, which: Which) -> Option<&mut Listing> {
        match which {
            Which::Songs => self.browser.open.songs.as_mut(),
            Which::Playlist => self.browser.open.playlist.as_mut().map(|page| &mut page.listing),
        }
    }

    // MARK: Liked Songs

    pub(super) fn open_songs(&mut self) {
        if self.browser.open.songs.is_none() {
            self.browser.open.songs = Some(Listing::new(TrackList::liked_songs()));
        }
        self.show_listing(Which::Songs, true);
        if self.browser.open.songs.as_ref().is_some_and(|songs| songs.list.entries().is_empty() && songs.list.has_more()) {
            self.load_more(Which::Songs);
        }
    }

    /// A like or an unlike changed Liked Songs: brought in line where it stands.
    pub(super) fn liked_songs_changed(&mut self) {
        if self.browser.open.songs.is_none() {
            return;
        }
        ask(self, |client| client.saved_tracks(0), |app, newest| {
            let Ok(newest) = newest else { return };
            let library = &app.browser.library;
            let Some(songs) = app.browser.open.songs.as_mut() else { return };
            if let Some(added) = songs.list.reconcile(newest, |uri| library.is_liked(uri)) {
                app.browser.library.mark_liked(added.iter().map(String::as_str));
                if app.browser.route == Route::Songs {
                    app.show_listing(Which::Songs, true);
                }
            }
        });
    }

    // MARK: A playlist

    pub(super) fn open_playlist(&mut self, id: &str) {
        let same = self.browser.open.playlist.as_ref().is_some_and(|page| page.id == id);
        if !same {
            if let Some(window) = self.window.upgrade() {
                window.global::<PlaylistData>().set_filter(SharedString::new());
            }
            let known = self.browser.library.playlists().iter().find(|playlist| playlist.id == id).cloned();
            self.browser.open.playlist = Some(PlaylistPage { id: id.to_owned(), playlist: known.clone(), failed: None, listing: Listing::new(TrackList::playlist()) });
            self.browser.models.playlist_rows.set_vec(Vec::new());
            self.cover_list(List::PlaylistRows, Vec::new());
            if known.is_none() {
                let id = id.to_owned();
                ask(self, move |client| client.playlist(&id), |app, found| {
                    let Some(page) = app.browser.open.playlist.as_mut() else { return };
                    match found {
                        Ok(playlist) if playlist.id == page.id => page.playlist = Some(playlist),
                        Ok(_) => return,
                        // Spotify answers 404 for the playlists it makes itself in Development Mode.
                        Err(error) => page.failed = Some((error_text(&error), error.status() != Some(404))),
                    }
                    let id = page.id.clone();
                    app.refresh_playlist_head(&id);
                    app.start_playlist();
                });
            }
        }
        self.refresh_playlist_head(id);
        self.show_listing(Which::Playlist, !same);
        if !same {
            self.start_playlist();
        }
    }

    fn start_playlist(&mut self) {
        let Some(page) = self.browser.open.playlist.as_mut() else { return };
        let Some(playlist) = &page.playlist else { return };
        if !self.browser.library.can_list_items(playlist) {
            page.listing.list.close();
            return;
        }
        if page.listing.list.entries().is_empty() && page.listing.list.has_more() {
            self.load_more(Which::Playlist);
        }
    }

    pub(super) fn refresh_playlist_head(&mut self, id: &str) {
        let Some(window) = self.window.upgrade() else { return };
        let Some(page) = self.browser.open.playlist.as_mut().filter(|page| page.id == id) else { return };
        if page.playlist.is_none() {
            page.playlist = self.browser.library.playlists().iter().find(|playlist| playlist.id == id).cloned();
        }
        let data = window.global::<PlaylistData>();
        data.set_retryable(page.failed.as_ref().is_none_or(|(_, retryable)| *retryable));
        let Some(playlist) = page.playlist.clone() else {
            data.set_state(if page.failed.is_some() { LoadState::Failed } else { LoadState::Loading });
            data.set_error(page.failed.as_ref().map(|(why, _)| why.as_str()).unwrap_or_default().into());
            return;
        };
        let list = &page.listing.list;
        let mut parts = vec![playlist.owner.display_name.clone().unwrap_or_else(|| playlist.owner.id.clone())];
        if let Some(items) = playlist.item_count {
            parts.push(count(items as usize, "song", "songs"));
        }
        if !list.has_more() && !list.entries().is_empty() {
            parts.push(running_time(list.total_ms()));
        }
        let previous = data.get_head();
        let head = PageHead {
            title: playlist.name.as_str().into(),
            subtitle: tint_web::format::plain_text(playlist.description.as_deref().unwrap_or_default()).into(),
            detail: parts.join(" · ").into(),
            byline: Default::default(),
            cover: if previous.title == playlist.name.as_str() { previous.cover.clone() } else { Default::default() },
            has_cover: previous.title == playlist.name.as_str() && previous.has_cover,
            mosaic: Default::default(),
            glow: slint::Color::from_argb_u8(0, 0, 0, 0),
            single: false,
            pinned: self.browser.library.is_pinned(&playlist.id),
        };
        let fresh = previous.title != head.title;
        data.set_head(head);
        data.set_can_list(self.browser.library.can_list_items(&playlist));
        data.set_editable(self.browser.library.can_list_items(&playlist));
        data.set_state(LoadState::Ready);
        if fresh {
            let url = self.browser.thumbs.pick(&playlist.images, Size::Head).map(str::to_owned);
            self.cover_list(List::PlaylistHead, vec![url]);
        }
    }

    // MARK: Both long lists

    /// Asks for the next page of the list, if there is one and none is on its way.
    fn load_more(&mut self, which: Which) {
        let playlist_id = self.browser.open.playlist.as_ref().map(|page| page.id.clone());
        let Some(listing) = self.listing(which) else { return };
        let Some(request) = listing.list.begin_page() else { return };
        self.show_listing_state(which);
        match which {
            Which::Songs => ask(self, move |client| client.saved_tracks(request.offset), move |app, page| {
                let Some(songs) = app.browser.open.songs.as_mut() else { return };
                let uris: Vec<String> = page.as_ref().map(|page| page.items.iter().map(|saved| saved.track.uri.clone()).collect()).unwrap_or_default();
                songs.list.finish_saved(request, page);
                app.browser.library.mark_liked(uris.iter().map(String::as_str));
                app.page_arrived(Which::Songs);
            }),
            Which::Playlist => {
                let Some(id) = playlist_id else { return };
                ask(self, move |client| client.playlist_items(&id, request.offset), move |app, page| {
                    let Some(open) = app.browser.open.playlist.as_mut() else { return };
                    open.listing.list.finish_playlist(request, page);
                    app.page_arrived(Which::Playlist);
                    if let Some(id) = app.browser.open.playlist.as_ref().map(|page| page.id.clone()) {
                        app.refresh_playlist_head(&id);
                    }
                });
            }
        }
    }

    fn page_arrived(&mut self, which: Which) {
        if which == Which::Playlist {
            self.remember_open_playlist();
        }
        let showing = match which {
            Which::Songs => self.browser.route == Route::Songs,
            Which::Playlist => matches!(self.browser.route, Route::Playlist(_)),
        };
        if showing {
            self.show_listing(which, false);
        }
        let Some(listing) = self.listing(which) else { return };
        // A filter or an order other than Spotify's needs every song.
        let wants_more = listing.list.wants_every_page(listing.sort, &listing.filter);
        if let Some(entry) = listing.pending_play.take() {
            if listing.list.near_end(entry) && listing.list.has_more() {
                listing.pending_play = Some(entry);
                self.load_more(which);
            } else if let Some(row) = listing.rows.iter().position(|row| listing.list.entries()[*row].id == entry) {
                self.play_row(which, row);
            }
        } else if wants_more {
            self.load_more(which);
        }
    }

    /// A playlist loaded to its end says which songs it holds: their buttons
    /// show saved without the sheet having to read it again.
    fn remember_open_playlist(&mut self) {
        let Some(page) = &self.browser.open.playlist else { return };
        let Some(playlist) = &page.playlist else { return };
        let list = &page.listing.list;
        let library = &self.browser.library;
        if list.has_more() || list.error().is_some() || !library.can_list_items(playlist) || library.membership().is_fresh(playlist) {
            return;
        }
        // The library's copy has the snapshot later edits are made against.
        let snapshot = library.playlist(&playlist.id).map_or(playlist.snapshot_id.clone(), |known| known.snapshot_id.clone());
        let uris: Vec<String> = list.entries().iter().map(|entry| entry.track.uri.clone()).collect();
        let id = playlist.id.clone();
        self.browser.library.membership_mut().store(&id, snapshot, uris);
        self.show_saved_everywhere();
    }

    /// The open playlist's rows written again from its list, after an edit.
    pub(super) fn show_open_playlist(&mut self) {
        self.show_listing(Which::Playlist, true);
        if let Some(id) = self.browser.open.playlist.as_ref().map(|page| page.id.clone()) {
            self.refresh_playlist_head(&id);
        }
    }

    fn retry_listing(&mut self, which: Which) {
        let Some(listing) = self.listing(which) else { return };
        listing.list.reset();
        listing.rows.clear();
        match which {
            Which::Songs => self.browser.models.songs_rows.set_vec(Vec::new()),
            Which::Playlist => self.browser.models.playlist_rows.set_vec(Vec::new()),
        }
        if which == Which::Playlist && let Some(page) = self.browser.open.playlist.as_mut() {
            page.failed = None;
            let id = page.id.clone();
            self.refresh_playlist_head(&id);
        }
        self.load_more(which);
    }

    fn find(&mut self, which: Which, filter: Option<&str>, sort: Option<tint_web::TrackSort>) {
        let Some(listing) = self.listing(which) else { return };
        if let Some(filter) = filter {
            listing.filter = filter.to_owned();
        }
        if let Some(sort) = sort {
            listing.sort = sort;
        }
        let wants_more = listing.list.wants_every_page(listing.sort, &listing.filter);
        self.show_listing(which, true);
        if wants_more {
            self.load_more(which);
        }
    }

    /// Writes the list's rows into its model: only the new ones when a page
    /// arrived at the end of a list in Spotify's order, all of them otherwise.
    fn show_listing(&mut self, which: Which, whole: bool) {
        let library = &self.browser.library;
        let thumbs = &self.browser.thumbs;
        let listing = match which {
            Which::Songs => self.browser.open.songs.as_mut(),
            Which::Playlist => self.browser.open.playlist.as_mut().map(|page| &mut page.listing),
        };
        let Some(listing) = listing else { return };
        let entries = listing.list.entries();
        let rows = listing.shown.rows(entries, listing.list.revision(), &listing.filter, listing.sort).to_vec();
        let appended = !whole && rows.len() >= listing.rows.len() && rows[..listing.rows.len()] == listing.rows[..];
        let from = if appended { listing.rows.len() } else { 0 };
        let made: Vec<TrackRow> = rows[from..].iter().map(|row| song_row(&entries[*row].track, 0, library)).collect();
        let urls: Vec<Option<String>> =
            rows[from..].iter().map(|row| entries[*row].track.album.as_ref().and_then(|album| thumbs.pick(&album.images, Size::Row)).map(str::to_owned)).collect();
        let uris: Vec<String> = rows[from..].iter().take(400).map(|row| entries[*row].track.uri.clone()).collect();
        listing.rows = rows;
        let model = match which {
            Which::Songs => self.browser.models.songs_rows.clone(),
            Which::Playlist => self.browser.models.playlist_rows.clone(),
        };
        if appended {
            for row in made {
                model.push(row);
            }
            self.extend_covers(which.list(), urls);
        } else {
            model.set_vec(made);
            self.cover_list(which.list(), urls);
        }
        if which == Which::Playlist {
            // Liked Songs knows its own rows are liked.
            self.want_liked(uris.iter().map(String::as_str));
        }
        self.show_listing_state(which);
    }

    fn show_listing_state(&mut self, which: Which) {
        let Some(window) = self.window.upgrade() else { return };
        let Some(listing) = self.listing(which) else { return };
        let list = &listing.list;
        let error: SharedString = list.error().map(error_text).unwrap_or_default().into();
        let has_songs = !list.entries().is_empty();
        let (has_more, loading, sort) = (list.has_more(), list.is_loading(), listing.sort);
        let total = list.total();
        let order = match sort {
            tint_web::TrackSort::Custom => crate::TrackSort::Custom,
            tint_web::TrackSort::Title => crate::TrackSort::Title,
            tint_web::TrackSort::Artist => crate::TrackSort::Artist,
            tint_web::TrackSort::Album => crate::TrackSort::Album,
            tint_web::TrackSort::Added => crate::TrackSort::Added,
            tint_web::TrackSort::Duration => crate::TrackSort::Duration,
        };
        match which {
            Which::Songs => {
                self.browser.library.set_liked_total(total);
                let data = window.global::<SongsData>();
                data.set_detail(total.map(|total| count(total as usize, "song", "songs")).unwrap_or_default().into());
                data.set_error(error);
                data.set_has_songs(has_songs);
                data.set_has_more(has_more);
                data.set_loading_more(loading);
                data.set_sort(order);
            }
            Which::Playlist => {
                let data = window.global::<PlaylistData>();
                if !error.is_empty() && !has_songs {
                    data.set_state(LoadState::Failed);
                }
                data.set_error(error);
                data.set_has_songs(has_songs);
                data.set_has_more(has_more);
                data.set_loading_more(loading);
                data.set_sort(order);
            }
        }
    }

    fn play_row(&mut self, which: Which, index: usize) {
        let user = self.browser.library.profile().map(|profile| profile.id.clone());
        let playlist_uri = self.browser.open.playlist.as_ref().and_then(|page| page.playlist.as_ref()).map(|playlist| playlist.uri.clone());
        let Some(listing) = self.listing(which) else { return };
        let Some(&row) = listing.rows.get(index) else { return };
        let entry = listing.list.entries()[row].clone();
        // Spotify Soloist plays Liked Songs as the rows loaded so far: a song this
        // near the end waits for the next page, or the music runs out soon after.
        if which == Which::Songs && listing.list.near_end(entry.id) {
            listing.pending_play = Some(entry.id);
            self.load_more(which);
            return;
        }
        let context = match which {
            Which::Songs => user.map(|user| uri::liked_songs(&user)),
            Which::Playlist => playlist_uri,
        };
        let Some(context) = context else { return };
        let rearranged = listing.sort != tint_web::TrackSort::Custom || !listing.filter.is_empty();
        let shown: Vec<&TrackEntry> = listing.rows.iter().map(|row| &listing.list.entries()[*row]).collect();
        let playback = play_rows(shown, &entry, &context, rearranged);
        self.play_rows(playback);
    }

    fn play_rows(&mut self, playback: tint_web::RowsPlayback) {
        let request = PlayRequest {
            context_uri: playback.context_uri,
            tracks: (!playback.tracks.is_empty()).then_some(playback.tracks),
            start_uri: Some(playback.start_uri),
            start_index: playback.start_index.map(|index| index as i64),
            ..Default::default()
        };
        self.change(|player| player.play(request, None, Instant::now()));
    }

    fn play_all(&mut self, which: Which, shuffled: bool) {
        let context = match which {
            Which::Songs => self.browser.library.profile().map(|profile| uri::liked_songs(&profile.id)),
            Which::Playlist => self.browser.open.playlist.as_ref().and_then(|page| page.playlist.as_ref()).map(|playlist| playlist.uri.clone()),
        };
        if let Some(context) = context {
            self.play_context(&context, shuffled);
        }
    }

    // MARK: An album

    pub(super) fn open_album(&mut self, id: &str) {
        if self.browser.open.album.as_ref().is_some_and(|(open, _)| open == id) {
            self.show_album();
            return;
        }
        self.browser.open.album = Some((id.to_owned(), Ok(None)));
        self.browser.models.album_rows.set_vec(Vec::new());
        self.show_album();
        let id = id.to_owned();
        let asked = id.clone();
        ask(self, move |client| client.album_page(&asked), move |app, page| {
            if app.browser.open.album.as_ref().is_none_or(|(open, _)| *open != id) {
                return;
            }
            app.browser.open.album = Some((id, page.map(Some).map_err(|error| error_text(&error))));
            app.show_album();
        });
    }

    fn show_album(&mut self) {
        let Some(window) = self.window.upgrade() else { return };
        let data = window.global::<AlbumData>();
        let Some((_, page)) = &self.browser.open.album else { return };
        match page {
            Err(why) => {
                data.set_state(LoadState::Failed);
                data.set_error(why.as_str().into());
            }
            Ok(None) => data.set_state(LoadState::Loading),
            Ok(Some(page)) => {
                let album = &page.album;
                let mut parts = Vec::new();
                if let Some(year) = album.release_date.as_deref().and_then(|date| date.get(..4)) {
                    parts.push(year.to_owned());
                }
                parts.push(count(album.total_tracks.map_or(page.entries.len(), |total| total as usize), "song", "songs"));
                parts.push(running_time(page.total_ms()));
                let byline: Vec<crate::ArtistRef> =
                    album.artists.iter().map(|artist| crate::ArtistRef { id: artist.id.clone().unwrap_or_default().into(), name: artist.name.as_str().into() }).collect();
                data.set_head(PageHead {
                    title: album.name.as_str().into(),
                    subtitle: Default::default(),
                    detail: parts.join(" · ").into(),
                    byline: ModelRc::new(VecModel::from(byline)),
                    cover: Default::default(),
                    has_cover: false,
                    mosaic: Default::default(),
                    glow: slint::Color::from_argb_u8(0, 0, 0, 0),
                    single: album.album_type.as_deref() == Some("single"),
                    pinned: false,
                });
                let library = &self.browser.library;
                let rows: Vec<TrackRow> = page
                    .entries
                    .iter()
                    .map(|entry| {
                        let mut row = song_row(&entry.track, entry.track.track_number.unwrap_or(0) as i32, library);
                        // An album's rows carry their numbers and no cover.
                        row.has_cover = false;
                        row
                    })
                    .collect();
                let uris: Vec<String> = page.entries.iter().map(|entry| entry.track.uri.clone()).collect();
                let url = self.browser.thumbs.pick(&album.images, Size::Head).map(str::to_owned);
                self.browser.models.album_rows.set_vec(rows);
                data.set_state(LoadState::Ready);
                data.set_error(SharedString::new());
                self.cover_list(List::AlbumHead, vec![url]);
                self.want_liked(uris.iter().map(String::as_str));
            }
        }
    }

    fn play_album(&mut self, index: Option<usize>, shuffled: bool) {
        let Some((_, Ok(Some(page)))) = &self.browser.open.album else { return };
        let context = page.album.uri.clone();
        match index.and_then(|index| page.entries.get(index)) {
            Some(entry) => {
                let playback = play_rows(&page.entries, entry, &context, false);
                self.play_rows(playback);
            }
            None => self.play_context(&context, shuffled),
        }
    }

    // MARK: An artist

    pub(super) fn open_artist(&mut self, id: &str) {
        if self.browser.open.artist.as_ref().is_some_and(|view| view.id == id) {
            self.show_artist();
            return;
        }
        self.browser.open.artist = Some(ArtistView { id: id.to_owned(), page: Ok(None), shown: tint_web::PopularSongs::FIRST_SHOWN, loading_more: false });
        self.browser.models.popular.set_vec(Vec::new());
        self.browser.models.artist_albums.set_vec(Vec::new());
        self.show_artist();
        let id = id.to_owned();
        let asked = id.clone();
        ask(self, move |client| client.artist_page(&asked), move |app, page| {
            let Some(view) = app.browser.open.artist.as_mut().filter(|view| view.id == id) else { return };
            view.page = page.map(Some).map_err(|error| error_text(&error));
            app.show_artist();
        });
    }

    fn show_artist(&mut self) {
        let Some(window) = self.window.upgrade() else { return };
        let data = window.global::<ArtistData>();
        let Some(view) = &self.browser.open.artist else { return };
        data.set_loading_more(view.loading_more);
        match &view.page {
            Err(why) => {
                data.set_state(LoadState::Failed);
                data.set_error(why.as_str().into());
            }
            Ok(None) => data.set_state(LoadState::Loading),
            Ok(Some(page)) => {
                let artist = &page.artist;
                let genres: Vec<String> = artist.genres.iter().take(3).map(|genre| capitalised(genre)).collect();
                let head = data.get_head();
                let fresh = head.title != artist.name.as_str();
                data.set_head(PageHead {
                    title: artist.name.as_str().into(),
                    subtitle: Default::default(),
                    detail: genres.join(" · ").into(),
                    byline: Default::default(),
                    cover: if fresh { Default::default() } else { head.cover.clone() },
                    has_cover: !fresh && head.has_cover,
                    mosaic: Default::default(),
                    glow: slint::Color::from_argb_u8(0, 0, 0, 0),
                    single: false,
                    pinned: false,
                });
                let library = &self.browser.library;
                let thumbs = &self.browser.thumbs;
                let tracks = page.popular.tracks();
                let shown = &tracks[..view.shown.min(tracks.len())];
                let rows: Vec<TrackRow> = shown.iter().map(|track| song_row(track, 0, library)).collect();
                let row_urls = shown.iter().map(|track| track.album.as_ref().and_then(|album| thumbs.pick(&album.images, Size::Row)).map(str::to_owned)).collect();
                let cards: Vec<Card> = page.albums.iter().map(album_card).collect();
                let card_urls = page.albums.iter().map(|album| thumbs.pick(&album.images, Size::Card).map(str::to_owned)).collect();
                let uris: Vec<String> = shown.iter().map(|track| track.uri.clone()).collect();
                data.set_can_show_more(view.shown < tracks.len() || page.popular.has_more());
                let head_url = thumbs.pick(&artist.images, Size::Head).map(str::to_owned);
                self.browser.models.popular.set_vec(rows);
                self.browser.models.artist_albums.set_vec(cards);
                data.set_state(LoadState::Ready);
                data.set_error(SharedString::new());
                self.cover_list(List::Popular, row_urls);
                self.cover_list(List::ArtistAlbums, card_urls);
                if fresh {
                    self.cover_list(List::ArtistHead, vec![head_url]);
                }
                self.want_liked(uris.iter().map(String::as_str));
            }
        }
    }

    /// The first press shows the songs that came with the page; later ones ask for more.
    fn show_more_popular(&mut self) {
        let Some(view) = self.browser.open.artist.as_mut() else { return };
        let Ok(Some(page)) = &view.page else { return };
        if view.loading_more {
            return;
        }
        if view.shown >= page.popular.tracks().len() && page.popular.has_more() {
            view.loading_more = true;
            let (popular, artist, id) = (page.popular.clone(), page.artist.clone(), view.id.clone());
            ask(self, move |client| client.more_popular(&popular, &artist), move |app, more| {
                let Some(view) = app.browser.open.artist.as_mut().filter(|view| view.id == id) else { return };
                view.loading_more = false;
                if let (Ok(more), Ok(Some(page))) = (more, &mut view.page) {
                    page.popular = more;
                }
                if let Ok(Some(page)) = &view.page {
                    view.shown = page.popular.tracks().len();
                }
                app.show_artist();
            });
            self.show_artist();
            return;
        }
        view.shown = page.popular.tracks().len();
        self.show_artist();
    }

    fn play_popular(&mut self, index: usize) {
        let Some(ArtistView { page: Ok(Some(page)), shown, .. }) = &self.browser.open.artist else { return };
        let tracks = &page.popular.tracks()[..(*shown).min(page.popular.tracks().len())];
        let Some(track) = tracks.get(index) else { return };
        let uris: Vec<String> = tracks.iter().filter(|track| track.is_catalog_track()).map(|track| track.uri.clone()).collect();
        let start_index = uris.iter().position(|uri| *uri == track.uri);
        self.play_rows(tint_web::RowsPlayback { context_uri: None, tracks: uris, start_uri: track.uri.clone(), start_index });
    }

    // MARK: Saved albums

    pub(super) fn show_albums(&mut self) {
        let Some(window) = self.window.upgrade() else { return };
        let data = window.global::<AlbumsData>();
        let library = &self.browser.library;
        data.set_state(match library.saved_albums_state() {
            SavedAlbumsState::Loading => LoadState::Loading,
            SavedAlbumsState::Loaded => LoadState::Ready,
            SavedAlbumsState::Failed => LoadState::Failed,
        });
        let albums = library.saved_albums();
        data.set_count(count(albums.len(), "album", "albums").into());
        if self.browser.models.albums.row_count() == albums.len()
            && self.browser.models.albums.iter().zip(albums).all(|(card, album)| card.id.as_str() == album.id)
        {
            return;
        }
        let urls = albums.iter().map(|album| self.browser.thumbs.pick(&album.images, Size::Card).map(str::to_owned)).collect();
        self.browser.models.albums.set_vec(albums.iter().map(album_card).collect::<Vec<_>>());
        self.cover_list(List::Albums, urls);
    }

    fn reload_saved_albums(&mut self) {
        if self.browser.library.connection() == &Connection::Connected {
            let loads = self.browser.library.refresh();
            for load in loads {
                ask(self, move |client| load.run(client), |app, loaded| {
                    let changes = app.browser.library.apply(loaded);
                    app.show_library(changes);
                });
            }
        }
    }

    // MARK: Search

    pub(super) fn show_search(&mut self) {
        let Some(window) = self.window.upgrade() else { return };
        let data = window.global::<SearchData>();
        let search = &self.browser.search;
        data.set_state(if search.text().trim().is_empty() {
            SearchState::Idle
        } else if search.results().is_none() {
            SearchState::Searching
        } else {
            SearchState::Results
        });
        data.set_error(search.error().map(error_text).unwrap_or_default().into());
        data.set_can_show_more(search.can_load_more_songs());
        data.set_loading_more(search.is_loading_more());
        let library = &self.browser.library;
        let thumbs = &self.browser.thumbs;
        let songs = search.songs();
        let models = &self.browser.models;
        let known = models.search_songs.row_count();
        let appended = known > 0 && songs.len() >= known && models.search_songs.iter().zip(songs).all(|(row, track)| row.uri.as_str() == track.uri);
        let from = if appended { known } else { 0 };
        let rows: Vec<TrackRow> = songs[from..].iter().map(|track| song_row(track, 0, library)).collect();
        let row_urls: Vec<Option<String>> = songs[from..].iter().map(|track| track.album.as_ref().and_then(|album| thumbs.pick(&album.images, Size::Row)).map(str::to_owned)).collect();
        let uris: Vec<String> = songs[from..].iter().map(|track| track.uri.clone()).collect();
        let results = search.results();
        let artists: Vec<&Artist> = results.and_then(|found| found.artists.as_ref()).map(|page| page.items.iter().collect()).unwrap_or_default();
        let albums: Vec<&AlbumRef> = results.and_then(|found| found.albums.as_ref()).map(|page| page.items.iter().collect()).unwrap_or_default();
        let playlists: Vec<&PlaylistRef> = results.and_then(|found| found.playlists.as_ref()).map(|page| page.items.iter().collect()).unwrap_or_default();
        let same_cards = models.search_artists.row_count() == artists.len()
            && models.search_artists.iter().zip(&artists).all(|(card, artist)| card.id.as_str() == artist.id)
            && models.search_albums.row_count() == albums.len()
            && models.search_albums.iter().zip(&albums).all(|(card, album)| card.id.as_str() == album.id)
            && models.search_playlists.row_count() == playlists.len()
            && models.search_playlists.iter().zip(&playlists).all(|(card, playlist)| card.id.as_str() == playlist.id);
        let card_urls = |images: &dyn Fn(usize) -> Option<String>, count: usize| (0..count).map(images).collect::<Vec<_>>();
        let artist_urls = card_urls(&|index| thumbs.pick(&artists[index].images, Size::Card).map(str::to_owned), artists.len());
        let album_urls = card_urls(&|index| thumbs.pick(&albums[index].images, Size::Card).map(str::to_owned), albums.len());
        let playlist_urls = card_urls(&|index| thumbs.pick(&playlists[index].images, Size::Card).map(str::to_owned), playlists.len());
        let artist_cards: Vec<Card> = artists.iter().map(|artist| artist_card(artist)).collect();
        let album_cards: Vec<Card> = albums.iter().map(|album| album_card(album)).collect();
        let playlist_cards: Vec<Card> = playlists.iter().map(|playlist| playlist_card(playlist)).collect();
        let models = &self.browser.models;
        if appended {
            for row in rows {
                models.search_songs.push(row);
            }
            self.extend_covers(List::SearchSongs, row_urls);
        } else {
            models.search_songs.set_vec(rows);
            self.cover_list(List::SearchSongs, row_urls);
        }
        if !same_cards {
            let models = &self.browser.models;
            models.search_artists.set_vec(artist_cards);
            models.search_albums.set_vec(album_cards);
            models.search_playlists.set_vec(playlist_cards);
            self.cover_list(List::SearchArtists, artist_urls);
            self.cover_list(List::SearchAlbums, album_urls);
            self.cover_list(List::SearchPlaylists, playlist_urls);
        }
        self.want_liked(uris.iter().map(String::as_str));
    }

    fn play_search_song(&mut self, index: usize) {
        let songs = self.browser.search.songs();
        let Some(track) = songs.get(index) else { return };
        let uris: Vec<String> = songs.iter().filter(|track| track.is_catalog_track()).map(|track| track.uri.clone()).collect();
        let start_index = uris.iter().position(|uri| *uri == track.uri);
        self.play_rows(tint_web::RowsPlayback { context_uri: None, tracks: uris, start_uri: track.uri.clone(), start_index });
    }

    // MARK: What is playing

    /// The playing row and the playing shortcut take the accent.
    pub(super) fn show_playing_marks(&self) {
        let Some(window) = self.window.upgrade() else { return };
        let state = self.player.state();
        let pages = window.global::<Pages>();
        pages.set_playing_uri(state.display_track().map(|track| track.uri.as_str()).unwrap_or_default().into());
        pages.set_playing_context(state.context_uri.as_deref().unwrap_or_default().into());
        // The bar's and Now Playing's button: saved anywhere, as on the song's row.
        if let Some(track) = state.display_track() {
            window.global::<crate::Playback>().set_liked(self.browser.library.is_saved(&track.uri));
        }
    }
}

fn capitalised(genre: &str) -> String {
    genre
        .split(' ')
        .map(|word| {
            let mut letters = word.chars();
            letters.next().map(|first| first.to_uppercase().chain(letters).collect::<String>()).unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}
