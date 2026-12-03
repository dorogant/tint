//! What Home shows, worked out from the library: the port of the parts of
//! `HomeView` (Sources/Floe/Views/DiscoverPages.swift) that aren't drawing.
//!
//! Home is built from the listener's own data (Spotify removed browse and
//! recommendations for new apps). Each section has its own shape, from most
//! to least immediate: tiles to jump back into, recent songs, top artists,
//! then saved albums, or the playlists when no album is saved. Nothing shows
//! twice: later sections skip what a tile already offers.

use std::collections::HashSet;

use crate::library::Library;
use crate::models::{AlbumRef, Artist, Image, PlayHistory, PlaylistRef};
use crate::uri;

/// What a tile opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ShortcutKind {
    Playlist,
    Album,
    Artist,
    /// Liked Songs. It has no cover and its name is the interface's to say.
    Liked,
}

/// Somewhere to jump back into: a playlist, album, artist or Liked Songs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shortcut<'a> {
    /// The context URI, which is also what Play starts.
    pub uri: &'a str,
    pub kind: ShortcutKind,
    /// The playlist's, album's or artist's ID, for its page. `None` for Liked Songs.
    pub id: Option<&'a str>,
    /// `None` for Liked Songs.
    pub title: Option<&'a str>,
    pub images: &'a [Image],
}

impl<'a> Shortcut<'a> {
    fn playlist(playlist: &'a PlaylistRef) -> Shortcut<'a> {
        Shortcut { uri: &playlist.uri, kind: ShortcutKind::Playlist, id: Some(&playlist.id), title: Some(&playlist.name), images: &playlist.images }
    }

    fn album(album: &'a AlbumRef) -> Shortcut<'a> {
        Shortcut { uri: &album.uri, kind: ShortcutKind::Album, id: Some(&album.id), title: Some(&album.name), images: &album.images }
    }

    fn artist(artist: &'a Artist) -> Shortcut<'a> {
        Shortcut { uri: &artist.uri, kind: ShortcutKind::Artist, id: Some(&artist.id), title: Some(&artist.name), images: &artist.images }
    }
}

/// Home's last shelf.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HomeShelf<'a> {
    SavedAlbums(Vec<&'a AlbumRef>),
    /// Playlists already fill the sidebar, so they are a shelf only when
    /// there are no saved albums.
    Playlists(Vec<&'a PlaylistRef>),
}

/// Home, top to bottom. An empty section isn't shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Home<'a> {
    /// Two rows of tiles.
    pub shortcuts: Vec<Shortcut<'a>>,
    /// Up to three full rows of distinct songs.
    pub recent_songs: Vec<&'a PlayHistory>,
    pub top_artists: Vec<&'a Artist>,
    pub shelf: HomeShelf<'a>,
}

/// The most tiles there are, whatever the window's width.
pub const SHORTCUT_LIMIT: usize = 8;

/// How many columns the tiles and the song rows share: four across a wide
/// window, three at the default size, two at the smallest. `width` is in the
/// interface's unscaled points.
pub fn columns(width: f64) -> usize {
    if width >= 1000.0 {
        4
    } else if width >= 640.0 {
        3
    } else {
        2
    }
}

/// Which of the three greetings fits the hour (0 to 23) on the listener's clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Greeting {
    Morning,
    Afternoon,
    Evening,
}

impl Greeting {
    pub fn at(hour: u32) -> Greeting {
        match hour {
            5..=11 => Greeting::Morning,
            12..=17 => Greeting::Afternoon,
            _ => Greeting::Evening,
        }
    }
}

/// What was played from most recently, newest first, then pinned and other
/// playlists to fill the grid. Songs played without a context stand in for
/// their album; contexts Tint can't name (editorial playlists) are skipped.
pub fn shortcuts(library: &Library, limit: usize) -> Vec<Shortcut<'_>> {
    fn add<'a>(result: &mut Vec<Shortcut<'a>>, seen: &mut HashSet<&'a str>, limit: usize, shortcut: Option<Shortcut<'a>>) {
        if let Some(shortcut) = shortcut {
            if result.len() < limit && seen.insert(shortcut.uri) {
                result.push(shortcut);
            }
        }
    }
    let mut result = Vec::new();
    let mut seen = HashSet::new();
    for item in library.recent() {
        if result.len() >= limit {
            break;
        }
        let Some(context) = &item.context else {
            add(&mut result, &mut seen, limit, item.track.album.as_ref().map(Shortcut::album));
            continue;
        };
        if uri::is_liked_songs(&context.uri) {
            add(&mut result, &mut seen, limit, Some(Shortcut { uri: &context.uri, kind: ShortcutKind::Liked, id: None, title: None, images: &[] }));
            continue;
        }
        let shortcut = match context.kind.as_str() {
            "playlist" => library.playlists().iter().find(|playlist| playlist.uri == context.uri).map(Shortcut::playlist),
            "album" => item.track.album.as_ref().filter(|album| album.uri == context.uri).map(Shortcut::album),
            "artist" => library.top_artists().iter().find(|artist| artist.uri == context.uri).map(Shortcut::artist),
            _ => None,
        };
        add(&mut result, &mut seen, limit, shortcut);
    }
    // Every playlist can be hundreds; stop as soon as the grid is full.
    for playlist in library.pinned_playlists().into_iter().chain(library.playlists()) {
        if result.len() >= limit {
            break;
        }
        add(&mut result, &mut seen, limit, Some(Shortcut::playlist(playlist)));
    }
    result
}

/// Up to three full rows of distinct songs. A song whose album is already a
/// tile above would only repeat its cover, so it's left out.
pub fn recent_songs<'a>(library: &'a Library, shown: &HashSet<&str>, columns: usize) -> Vec<&'a PlayHistory> {
    let mut seen = HashSet::new();
    let mut songs: Vec<&PlayHistory> = library
        .recent()
        .iter()
        .filter(|item| !shown.contains(item.track.album.as_ref().map_or("", |album| album.uri.as_str())) && seen.insert(item.track.uri.as_str()))
        .take(columns * 3)
        .collect();
    // A ragged last row reads as unfinished; keep a short history whole.
    if columns > 0 && songs.len() >= columns {
        songs.truncate(songs.len() - songs.len() % columns);
    }
    songs
}

/// Where to resume a recently played song: the context it was played from,
/// else its album, else nowhere (it plays by itself).
pub fn resume_context(item: &PlayHistory) -> Option<&str> {
    item.context.as_ref().map(|context| context.uri.as_str()).or(item.track.album.as_ref().map(|album| album.uri.as_str()))
}

impl Library {
    /// Home for a window `columns` wide (`home::columns`).
    pub fn home(&self, columns: usize) -> Home<'_> {
        let mut shortcuts = shortcuts(self, SHORTCUT_LIMIT);
        shortcuts.truncate(columns * 2);
        let shown: HashSet<&str> = shortcuts.iter().map(|shortcut| shortcut.uri).collect();
        let recent_songs = recent_songs(self, &shown, columns);
        let top_artists = self.shown_top_artists().into_iter().filter(|artist| !shown.contains(artist.uri.as_str())).collect();
        let shelf = if self.saved_albums().is_empty() {
            HomeShelf::Playlists(self.playlists().iter().filter(|playlist| !shown.contains(playlist.uri.as_str())).collect())
        } else {
            HomeShelf::SavedAlbums(self.saved_albums().iter().filter(|album| !shown.contains(album.uri.as_str())).collect())
        };
        Home { shortcuts, recent_songs, top_artists, shelf }
    }
}
