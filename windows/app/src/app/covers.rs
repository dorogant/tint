//! Which cover goes where. Every list of the library is filled in two steps:
//! the text at once, the covers as they arrive. A list's covers are only
//! loaded for the rows near the view (`in_view`), and those that scroll far
//! away are let go again, so a long playlist holds a screenful of covers and
//! not two thousand.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use slint::{ComponentHandle, Model, VecModel};
use tint_artwork::Request;

use super::{App, with};
use crate::thumbs::{self, Pixels, Size};

/// A list of covers in the interface, or a single one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum List {
    SidebarPinned,
    SidebarAll,
    Avatar,
    Shortcuts,
    Recent,
    TopArtists,
    HomeShelf,
    PlaylistHead,
    PlaylistRows,
    SongsRows,
    AlbumHead,
    ArtistHead,
    Popular,
    ArtistAlbums,
    Albums,
    SearchSongs,
    SearchArtists,
    SearchAlbums,
    SearchPlaylists,
    Queue,
    QueueCurrent,
}

impl List {
    pub(super) fn size(self) -> Size {
        match self {
            List::SidebarPinned | List::SidebarAll | List::Avatar => Size::Sidebar,
            List::Recent | List::PlaylistRows | List::SongsRows | List::Popular | List::SearchSongs | List::Queue | List::QueueCurrent => Size::Row,
            List::Shortcuts => Size::Tile,
            List::PlaylistHead | List::AlbumHead | List::ArtistHead => Size::Head,
            List::TopArtists | List::HomeShelf | List::ArtistAlbums | List::Albums | List::SearchArtists | List::SearchAlbums | List::SearchPlaylists => Size::Card,
        }
    }

    /// Lists that can run to thousands, whose covers follow the scroll.
    fn follows_view(self) -> bool {
        matches!(self, List::PlaylistRows | List::SongsRows | List::Albums | List::SearchSongs)
    }
}

/// Rows loaded on either side of those in view, so a slow scroll finds them ready.
const AHEAD: usize = 12;
/// Rows kept on either side before their covers are let go.
const KEPT: usize = 80;

#[derive(Default)]
struct Slots {
    /// Goes up whenever the list is filled anew: a cover for the old rows is dropped.
    epoch: u64,
    urls: Vec<Option<String>>,
    /// Asked for and not yet here.
    loading: HashMap<usize, Request>,
    /// Rows that show their cover.
    shown: Vec<bool>,
    /// The rows in view, as the list last said.
    view: (usize, usize),
}

#[derive(Default)]
pub(super) struct Covers {
    lists: HashMap<List, Slots>,
}

/// A row of the interface that can carry a cover.
pub(super) trait Covered: Clone + 'static {
    fn put(&mut self, cover: Option<slint::Image>);
}

macro_rules! covered {
    ($($kind:ty),*) => {$(
        impl Covered for $kind {
            fn put(&mut self, cover: Option<slint::Image>) {
                self.has_cover = cover.is_some();
                self.cover = cover.unwrap_or_default();
            }
        }
    )*};
}
covered!(crate::TrackRow, crate::Card, crate::SidebarPlaylist, crate::PageHead, crate::QueueTrack);

impl Covers {
    /// Forgets every cover of every list: the library was disconnected.
    pub(super) fn clear(&mut self) {
        self.lists.clear();
    }
}

impl App {
    /// The rows of `list` have changed wholesale; `urls` are their covers, by row.
    pub(super) fn cover_list(&mut self, list: List, urls: Vec<Option<String>>) {
        let slots = self.browser.covers.lists.entry(list).or_default();
        slots.epoch += 1;
        slots.loading.clear();
        slots.shown = vec![false; urls.len()];
        slots.urls = urls;
        if !list.follows_view() {
            slots.view = (0, usize::MAX);
        }
        self.load_covers(list);
    }

    /// Rows were added at the end of `list`.
    pub(super) fn extend_covers(&mut self, list: List, urls: impl IntoIterator<Item = Option<String>>) {
        let slots = self.browser.covers.lists.entry(list).or_default();
        slots.urls.extend(urls);
        slots.shown.resize(slots.urls.len(), false);
        self.load_covers(list);
    }

    /// The list says which of its rows are on screen.
    pub(super) fn covers_in_view(&mut self, list: List, first: usize, last: usize) {
        let Some(slots) = self.browser.covers.lists.get_mut(&list) else { return };
        slots.view = (first, last.max(first));
        let (keep_from, keep_to) = (first.saturating_sub(KEPT), last.saturating_add(KEPT));
        slots.loading.retain(|row, _| (keep_from..=keep_to).contains(row));
        let far: Vec<usize> = slots.shown.iter().enumerate().filter(|(row, shown)| **shown && !(keep_from..=keep_to).contains(row)).map(|(row, _)| row).collect();
        for &row in &far {
            slots.shown[row] = false;
        }
        for row in far {
            self.put_cover(list, row, None);
        }
        self.load_covers(list);
    }

    fn load_covers(&mut self, list: List) {
        let Some(slots) = self.browser.covers.lists.get_mut(&list) else { return };
        let (first, last) = slots.view;
        let from = first.saturating_sub(AHEAD);
        let to = last.saturating_add(AHEAD).min(slots.urls.len().saturating_sub(1));
        if slots.urls.is_empty() || from > to {
            return;
        }
        let mut ready = Vec::new();
        for row in from..=to {
            if slots.shown[row] || slots.loading.contains_key(&row) {
                continue;
            }
            let Some(url) = slots.urls[row].clone() else { continue };
            if let Some(pixels) = self.browser.thumbs.cached(&url, list.size()) {
                ready.push((row, pixels));
                continue;
            }
            let epoch = slots.epoch;
            let request = self.browser.thumbs.load(&url, list.size(), move |pixels| {
                with(|app| app.cover_arrived(list, epoch, row, pixels));
            });
            slots.loading.insert(row, request);
        }
        for (row, pixels) in ready {
            self.cover_arrived(list, self.browser.covers.lists[&list].epoch, row, pixels);
        }
    }

    fn cover_arrived(&mut self, list: List, epoch: u64, row: usize, pixels: Arc<Pixels>) {
        let Some(slots) = self.browser.covers.lists.get_mut(&list) else { return };
        if slots.epoch != epoch || row >= slots.shown.len() {
            return;
        }
        slots.loading.remove(&row);
        slots.shown[row] = true;
        self.put_cover(list, row, Some(thumbs::image(&pixels)));
    }

    fn put_cover(&mut self, list: List, row: usize, cover: Option<slint::Image>) {
        let Some(window) = self.window.upgrade() else { return };
        let models = &self.browser.models;
        match list {
            List::SidebarPinned => set_row(&models.sidebar_pinned, row, cover),
            List::SidebarAll => set_row(&models.sidebar_all, row, cover),
            List::Shortcuts => set_row(&models.shortcuts, row, cover),
            List::Recent => set_row(&models.recent, row, cover),
            List::TopArtists => set_row(&models.top_artists, row, cover),
            List::HomeShelf => set_row(&models.home_shelf, row, cover),
            List::PlaylistRows => set_row(&models.playlist_rows, row, cover),
            List::SongsRows => set_row(&models.songs_rows, row, cover),
            List::Popular => set_row(&models.popular, row, cover),
            List::ArtistAlbums => set_row(&models.artist_albums, row, cover),
            List::Albums => set_row(&models.albums, row, cover),
            List::SearchSongs => set_row(&models.search_songs, row, cover),
            List::SearchArtists => set_row(&models.search_artists, row, cover),
            List::SearchAlbums => set_row(&models.search_albums, row, cover),
            List::SearchPlaylists => set_row(&models.search_playlists, row, cover),
            List::Queue => set_row(&self.panels.queue, row, cover),
            List::QueueCurrent => {
                let connect = window.global::<crate::Connect>();
                let mut current = connect.get_current();
                current.put(cover);
                connect.set_current(current);
            }
            List::Avatar => {
                let account = window.global::<crate::Account>();
                account.set_has_avatar(cover.is_some());
                account.set_avatar(cover.unwrap_or_default());
            }
            List::PlaylistHead => {
                let data = window.global::<crate::PlaylistData>();
                let mut head = data.get_head();
                head.put(cover);
                data.set_head(head);
            }
            List::AlbumHead => {
                let data = window.global::<crate::AlbumData>();
                let mut head = data.get_head();
                head.put(cover);
                data.set_head(head);
            }
            List::ArtistHead => {
                let data = window.global::<crate::ArtistData>();
                let mut head = data.get_head();
                head.put(cover);
                data.set_head(head);
            }
        }
    }
}

fn set_row<T: Covered>(model: &Rc<VecModel<T>>, row: usize, cover: Option<slint::Image>) {
    if let Some(mut data) = model.row_data(row) {
        data.put(cover);
        model.set_row_data(row, data);
    }
}
