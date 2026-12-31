//! The Library surface: the sidebar and the page beside it.
//!
//! A cover is one thing in two places here. The tile, card or sidebar row that
//! opens a page hands its cover to the page's heading and takes it back on the
//! way back (`flight`, `flying`). A thing with no picture has a mesh gradient
//! picked by its address (`picture`). The glass is the two panels; what lies on
//! them is plain fills, with no edge of its own.

mod alike;
pub mod collection;
pub(crate) mod cover_edit;
mod rename;
pub(crate) mod gleam;
pub mod home;
pub mod order;
pub(crate) mod shed;
pub(crate) mod sheet;
pub(crate) mod releases;
mod sidebar;
pub(crate) mod song;

use crate::app::{Intent, STAND, State, Tint};
use crate::components::{cover, note};
use crate::form;
use crate::fx;
use crate::icons::{ALERT, MUSIC, STAR};
use crate::model::{ArtId, Card, CollectionKind, Library, Loadable, Play, ReleaseKind, ShelfKind};
use crate::navigation::{Arrival, Route, Service};
use crate::search::Past;
use crate::theme::{WHITE, smooth, symbol};
use crate::words::{relay, t};
use order::Look;
use rune::{Anim, Color, Curve, DragAutoScroll, Easing, El, Icon, PopupAnchor, PopupItem, PopupMenu, ScrollSpec, Spring, TextEdit, Transition, Tx, col, el, row};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone)]
pub struct CoverFile(pub Arc<rune::FileHandle>);

impl PartialEq for CoverFile {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl std::fmt::Debug for CoverFile {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str("CoverFile")
    }
}

/// What the listener asked to change in their library, and what a page needs
/// loaded before they can. A song and a playlist are named by their address.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// After the song that plays, and what was put there before.
    Queue { song: String },
    Pin { playlist: String, pinned: bool },
    ChooseCover { playlist: String, file: CoverFile },
    SaveCover,
    CancelCover,
    /// Give a playlist of the listener's own another name.
    Rename { playlist: String, name: String },
    /// Keep an album among the saved ones, or take it out.
    Save { album: String, saved: bool },
    /// Follow an artist, or no longer.
    Follow { artist: String, followed: bool },
    /// Have Spotify ask the listener whether Tint may, in the browser, and do it then (`Library::consent`).
    /// False gives that up. Asked for again while it is open, the browser is sent to the same page.
    Allow(bool),
    /// Read the list of followed artists again.
    Artists,
    Add { playlist: String, song: String },
    /// Links to songs, dropped on a playlist from elsewhere. The host reads them.
    AddLinks { playlist: String, text: String },
    /// Takes every copy of the song out of the playlist.
    Remove { playlist: String, song: String },
    /// Puts the row `id` into the gap before the row that is `gap`th now.
    Move { playlist: String, id: u64, gap: usize },
    /// The "Add to playlist" sheet is open for `song`: fill in `Library::places`.
    Locate { song: String },
    /// Make a playlist called `name` if no other is, with `song` in it or empty.
    Create { name: String, song: Option<String> },
    /// Put the song in some places and take it out of others. Only the places
    /// that changed are named.
    Keep { song: String, places: Vec<(String, bool)> },
    /// Load the next songs of `list`, or every one of them: finding and sorting
    /// say nothing true about half a list. `all` false calls that off.
    More { list: String, all: bool },
    /// Load what `artist` put out until the newest `upto` can be listed, of one kind or of every
    /// kind. `usize::MAX` stands for all of it, which finding and sorting by name need, and a
    /// number that is here already calls that off.
    Releases { artist: String, of: Option<ReleaseKind>, upto: usize },
    /// These releases of `artist` are in sight with their songs, the upper first: load those that
    /// aren't here, should they stay. Each is a request. `again` asks at once for what couldn't be had.
    Songs { artist: String, of: Vec<String>, again: bool },
}

/// What the library's pages keep between view builds.
#[derive(Default)]
pub struct LibraryState {
    /// The key of what was pressed to open each page, the latest last. Its cover
    /// is the one that flies to the page's heading and back; a page reached any
    /// other way (a key, a link in the bar) has none.
    origins: Vec<(String, String)>,
    /// How each page's list is looked through, by its address.
    looks: HashMap<String, Look>,
    /// The page that was last on show, and how far down each was left, the latest at the end.
    page: Option<String>,
    left: Vec<(String, f32)>,
    /// What [`keyboard_on_page`] said with the last picture.
    keyboard: Option<bool>,
    /// What the keyboard is given back to, and when that was asked for.
    opener: Option<(String, f64)>,
    /// How far down the sidebar is scrolled.
    sidebar: f32,
    /// How the library is looked through there.
    shelf: sidebar::Shelf,
    song_menu: Option<song::Menu>,
    /// The open "Add to playlist" sheet, and what is typed in its field.
    sheet: Option<sheet::Sheet>,
    sheet_find: TextEdit,
    over_cover: bool,
    /// The playlist that is being given another name on its page, and what is typed.
    naming: Option<String>,
    name: TextEdit,
    /// Where the song that is being carried would land.
    landing: Option<Landing>,
    /// How far down the window it is held, over a list it can be put in.
    held_at: f32,
    /// How far each strip of cards has been moved sideways, by its page and its place there.
    strips: HashMap<String, f32>,
    /// How each artist's releases are looked through, by the artist's address.
    releases: HashMap<String, releases::Browse>,
    /// What the pointer does to the heading of the page.
    pub(crate) gleam: gleam::Gleam,
}

/// A place a carried song is held over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Landing {
    /// A playlist in the sidebar.
    Playlist(String),
    /// The gap before the row that is this one now, in the playlist that is open.
    Gap(String, usize),
}

impl LibraryState {
    pub fn song_menu(&self) -> Option<&PopupMenu> {
        self.song_menu.as_ref().map(|menu| &menu.items)
    }

    /// How many openings and places are remembered. An older page comes back with no flight and at its top.
    const REMEMBERED: usize = 64;

    /// Notes that the element keyed `source` opened `uri`.
    pub(crate) fn opened(&mut self, uri: &str, source: &str) {
        self.origins.retain(|(known, _)| known != uri);
        self.origins.push((uri.to_owned(), source.to_owned()));
        if self.origins.len() > Self::REMEMBERED {
            self.origins.remove(0);
        }
    }

    /// The key of what `uri` was last opened from.
    pub(crate) fn origin(&self, uri: &str) -> Option<&str> {
        self.origins.iter().find(|(known, _)| known == uri).map(|(_, source)| source.as_str())
    }

    /// Notes that the page keyed `page` is `down` points from its top.
    fn leave_at(&mut self, page: &str, down: f32) {
        if self.left.last().is_none_or(|(last, _)| last != page) {
            self.left.retain(|(known, _)| known != page);
            self.left.push((page.to_owned(), down));
            if self.left.len() > Self::REMEMBERED {
                self.left.remove(0);
            }
        } else if let Some((_, last)) = self.left.last_mut() {
            *last = down;
        }
    }

    /// How the list at `uri` is looked through, if the listener has said.
    pub(crate) fn look(&self, uri: &str) -> Option<&Look> {
        self.looks.get(uri)
    }

    pub(crate) fn look_mut(&mut self, uri: &str) -> &mut Look {
        self.looks.entry(uri.to_owned()).or_default()
    }

    /// Notes where a carried song is held, or that it has left there. True when
    /// that is news.
    pub(crate) fn held(&mut self, place: Landing, over: bool) -> bool {
        let landing = if over {
            Some(place)
        } else if self.landing.as_ref() == Some(&place) {
            None
        } else {
            // It is over another already: what it left is heard of after that.
            return false;
        };
        let news = self.landing != landing;
        self.landing = landing;
        news
    }

    /// Forgets everything that is about one listener's library.
    pub fn clear(&mut self) {
        *self = LibraryState::default();
    }
}

/// Follows a tile or a card, keyed `source`, to the page it stands for.
pub(crate) fn open(app: &mut Tint, uri: &str, source: &str) {
    app.browse.opened(uri, source);
    if uri == Library::SONGS {
        app.nav.push(Route::Songs);
    } else {
        app.nav.open(uri);
    }
}

/// Where the keyboard is on a page that has just opened: in front of all that is on it, which may be nothing yet.
const TOP: &str = "page-top";

/// The page has the keyboard, and whether that is to be seen on the next one.
fn keyboard_on_page(state: &State, tx: &Tx) -> Option<bool> {
    let at_top = tx.focused() == Some(TOP);
    // The way back from the site's page is on that page, and goes with it.
    let on_it = state.browse.page.as_ref().is_some_and(|page| tx.focus_within(page)) || tx.focus_within("youtube");
    (at_top || on_it).then(|| at_top || tx.focus_visible())
}

/// The library turned from `before` to another page. What had the keyboard on the old one is gone with it,
/// and left to itself that goes to the last thing in front of the page, the way to YouTube Music. On the new
/// page Tab goes on from its top. Back it is with what led away.
pub(crate) fn turned_from(state: &mut State, before: &(Service, Route), tx: &mut Tx) {
    if crate::search::takes_the_keyboard(state) {
        return;
    }
    // As it was before the key that turned it: let go of before the next picture, it has the window built anew
    // for that, and by now the keyboard has gone on.
    let Some(lit) = state.browse.keyboard.or_else(|| keyboard_on_page(state, tx)) else { return };
    if !lit {
        return tx.blur();
    }
    let opener = before.1.source(before.0).filter(|_| state.nav.arrival() == Arrival::Instant);
    let Some(opener) = opener.and_then(|uri| state.browse.origin(&uri).map(str::to_owned)) else { return to_top(tx) };
    // The sidebar may have been scrolled away from it.
    tx.scroll_into_view(opener.clone());
    tx.focus(opener.clone(), true);
    state.browse.opener = Some((opener, state.now));
    tx.request_poll();
}

/// The library shows the page it did: where the keyboard is on it, for [`turned_from`].
pub(crate) fn note_the_keyboard(state: &mut State, tx: &mut Tx) {
    // What led away may be on Home no more, and a long sidebar isn't built this far from where it was scrolled to.
    // That shows with the next picture.
    if let Some((opener, _)) = state.browse.opener.take_if(|(_, asked)| state.now > *asked)
        && tx.focused() != Some(opener.as_str())
    {
        to_top(tx);
    }
    state.browse.keyboard = keyboard_on_page(state, tx);
}

/// The keyboard goes to the top of the page.
pub(crate) fn to_top(tx: &mut Tx) {
    tx.focus(TOP, false);
}

/// `body`, which opens the page of `uri` when it is pressed, asking for it as the press begins. A press
/// takes about a tenth of a second, and Spotify's answer two or three: that much sooner it is there.
pub(crate) fn leads(body: El, uri: &str) -> El {
    let uri = uri.to_owned();
    body.on_pressing_change(move |app: &mut Tint, pressing, tx: &mut Tx| {
        // Nothing that is in view changes by it.
        tx.live_only();
        let page = if uri == Library::SONGS { Some((Service::Spotify, Route::Songs)) } else { Route::of(&uri) };
        if let Some((Service::Spotify, route)) = page.filter(|_| pressing) {
            app.send(tx, Intent::Expect(route));
        }
    })
}

/// What the thing at `uri` is called. Names are left as they are: only Liked
/// Songs is this app's own to say in the listener's language.
pub(crate) fn name<'a>(uri: &str, title: &'a str) -> &'a str {
    if uri == Library::SONGS { t(title) } else { title }
}

/// What the thing at `uri` is called on its page, as soon as anything here knows it.
pub(crate) fn title<'a>(app: &'a State, uri: &str) -> Option<&'a str> {
    let loaded = app.library.collection(uri).ready().map(|collection| collection.title.as_str());
    let title = loaded.or_else(|| known(app, uri).map(|card| card.title.as_str()));
    // A playlist of Spotify's own comes without its name.
    let title = title.map(|title| if title.is_empty() { t("Playlist") } else { title });
    title.or((uri == Library::SONGS).then_some("Liked Songs")).map(|title| name(uri, title))
}

/// What the page that is open here is called, for the way back to it from the player.
pub(crate) fn called(app: &State) -> &str {
    let service = app.nav.service();
    if service == Service::YouTubeMusic {
        return "YouTube Music";
    }
    match app.nav.current() {
        Route::Home => t("Home"),
        Route::Search => t("Search"),
        Route::Albums => t("Albums"),
        Route::Artists => t("Artists"),
        Route::Stats => t("Stats"),
        list => list.source(service).and_then(|uri| title(app, &uri)).unwrap_or(t("Library")),
    }
}

/// The name a cover flies under between what opens `uri`, keyed `source`, and
/// the heading of its page. The source is part of it because a playlist can be on
/// screen twice, as a tile and as its sidebar row, and only the one that was
/// pressed should let go of its cover.
pub(crate) fn flight(source: &str, uri: &str) -> String {
    format!("library-cover:{source}:{uri}")
}

/// `cover` as one end of the flight `name`. With motion off nothing is matched,
/// by the app's own setting as by the system's, which Rune sees for itself.
pub(crate) fn flying(app: &Tint, cover: El, name: String) -> El {
    if app.still.get() { cover } else { cover.matched(name).matched_motion(smooth()) }
}

/// The spring a keyed thing moves on when its list changes under it, or none.
pub(crate) fn settle(app: &Tint, spring: Spring) -> Spring {
    if app.still.get() { Spring::NONE } else { spring }
}

/// A key for each address that stays with its item when the list is reordered:
/// the address, and for one that comes again, which copy it is.
pub(crate) fn identities<'a>(prefix: &str, uris: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut seen: HashMap<&str, usize> = HashMap::new();
    uris.map(|uri| {
        let copy = seen.entry(uri).or_default();
        *copy += 1;
        if *copy == 1 { format!("{prefix}:{uri}") } else { format!("{prefix}:{uri}#{copy}") }
    })
    .collect()
}

/// The colours a thing with no picture is drawn in, one set to an address.
const MESHES: [[u32; 4]; 8] = [
    [0x2b1055, 0x7597de, 0xff7eb3, 0x1b1f4b],
    [0x0f3443, 0x34e89e, 0x1cb5e0, 0x000851],
    [0x3a1c71, 0xd76d77, 0xffaf7b, 0x2a0845],
    [0x141e30, 0x4b6cb7, 0x9bc8f7, 0x182848],
    [0x42275a, 0xb06ab3, 0xf7b2d9, 0x1d1135],
    [0x1f3b2c, 0x5fb37c, 0xe8e36d, 0x0f2027],
    [0x4a1522, 0xf0544f, 0xffb36b, 0x1c0b19],
    [0x0b2a3a, 0x2ec4b6, 0xb8f1ea, 0x10162f],
];

/// Liked Songs' own, as on the Mac: violet into Tint's blue.
const LIKED: [u32; 4] = [0x1a1440, 0x4533bf, 0x56aaff, 0x241a63];

/// Below this side a thing with no picture is a still gradient: a sidebar of
/// playlists would otherwise be a mesh to every row.
const LIVE_MESH: f32 = 48.0;

/// FNV-1a. The same number for the same address on every machine and in every
/// build, which the standard hasher does not promise.
fn stamp(text: &str) -> u32 {
    text.bytes().fold(0x811c_9dc5, |hash: u32, byte| (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193))
}

/// The colours of the thing called `name`, and the seed they are arranged by.
pub(crate) fn face(name: &str) -> ([u32; 4], u8) {
    let stamp = stamp(name);
    (if name == Library::SONGS { LIKED } else { MESHES[stamp as usize % MESHES.len()] }, (stamp >> 8) as u8)
}

/// A square of mesh gradient in the colours `name` picks, with `glyph` on it.
pub(crate) fn badge(name: &str, glyph: &'static Icon, side: f32, radius: f32) -> El {
    let (colors, seed) = face(name);
    let glyph = symbol(glyph, (side * 0.38).round(), 0.72);
    if side < LIVE_MESH {
        let slant = [0.6, 2.2, 3.7, 5.3][(stamp(name) >> 16) as usize % 4];
        let stops = [(0.0, Color::srgb(colors[1])), (1.0, Color::srgb(colors[2]))];
        return el().size(side, side).radius(radius).center().fill(Color::srgb(colors[0])).linear_gradient(slant, stops).child(glyph);
    }
    fx::plate(fx::mesh_of(colors, seed), side, side, radius).center().child(glyph)
}

/// Whether the playlist at `uri` is pinned. None for one that can't be: what isn't in the
/// sidebar can't be kept at its top.
fn pinned(app: &State, uri: &str) -> Option<bool> {
    let library = &app.library;
    let pinned = library.pinned.iter().any(|known| known == uri);
    let listed = || library.playlists.ready().is_some_and(|playlists| playlists.iter().any(|playlist| playlist.uri == uri));
    (pinned || listed()).then_some(pinned)
}

/// Whether the album at `uri` is among the saved ones. None for what is no album of Spotify's,
/// and while nobody knows: the list of them hasn't come, or nothing is known of the album to
/// list it by.
fn saved(app: &State, uri: &str) -> Option<bool> {
    let Some((Service::Spotify, Route::Album(_))) = Route::of(uri) else { return None };
    let saved = app.library.albums.ready()?.iter().any(|album| album.uri == uri);
    (saved || listed(app, uri).is_some()).then_some(saved)
}

/// Whether the listener follows the artist at `uri`. None for who is no artist of Spotify's, while
/// nobody knows, and until they are known by name: a press could list them nowhere.
fn followed(app: &State, uri: &str) -> Option<bool> {
    let Some((Service::Spotify, Route::Artist(_))) = Route::of(uri) else { return None };
    app.library.following.get(uri).copied().filter(|_| listed(app, uri).is_some())
}

/// The album or the artist at `uri` as the page of saved albums or of followed artists lists it, from
/// whatever is known of it.
pub fn listed(app: &State, uri: &str) -> Option<Card> {
    let library = &app.library;
    if let Some(page) = library.collection(uri).ready() {
        let artists: Vec<&str> = page.artists.iter().map(|artist| artist.name.as_str()).collect();
        let subtitle = (page.kind != CollectionKind::Artist).then(|| artists.join(", "));
        return Some(Card { uri: uri.into(), title: page.title.clone(), subtitle, art: page.art.clone() });
    }
    known(app, uri).cloned()
}

/// Whether the artist at `uri` is on Home's shelf of them. One of Home's tiles can be of
/// an artist who isn't, whom there is nothing to hide from.
fn is_ranked(app: &State, uri: &str) -> bool {
    let shelves = app.library.home.ready().into_iter().flat_map(|home| &home.shelves);
    shelves.filter(|shelf| shelf.kind == ShelfKind::Artists).flat_map(|shelf| &shelf.cards).any(|card| card.uri == uri)
}

/// Opens the menu of a playlist, an album or an artist, wherever it is drawn.
pub(crate) fn answers(app: &Tint, tx: &mut Tx, uri: &str, at: impl Into<PopupAnchor>) {
    let mut menu = PopupMenu::new().item(PopupItem::new("play", t("Play"))).item(PopupItem::new("shuffle", t("Shuffle")));
    let (pinned, saved) = (pinned(app, uri), saved(app, uri));
    if let Some(saved) = saved {
        menu = menu.separator().item(PopupItem::new("save", t(if saved { "Remove from Library" } else { "Save to Library" })));
    }
    match (Route::of(uri), pinned) {
        (Some((Service::Spotify, Route::Playlist(_))), Some(pinned)) => {
            menu = menu.separator().item(PopupItem::new("pin", t(if pinned { "Unpin" } else { "Pin to Sidebar" })));
        }
        // Home's shelf of them is Spotify's reckoning, and can be put right.
        (Some((Service::Spotify, Route::Artist(_))), _) if app.nav.current() == &Route::Home && is_ranked(app, uri) => {
            menu = menu.separator().item(PopupItem::new("hide", t("Hide from Top Artists")));
        }
        _ => {}
    }
    let uri = uri.to_owned();
    tx.popup_menu(menu, at, move |app: &mut Tint, picked: Option<&str>, tx: &mut Tx| match picked {
        Some(play @ ("play" | "shuffle")) => app.send(tx, Intent::Play(Play::Context { uri, shuffled: play == "shuffle" })),
        Some("pin") => app.send(tx, Intent::Library(Action::Pin { playlist: uri, pinned: pinned == Some(false) })),
        Some("save") => app.send(tx, Intent::Library(Action::Save { album: uri, saved: saved == Some(false) })),
        Some("hide") => app.send(tx, Intent::HideArtist { uri, hidden: true }),
        _ => {}
    });
}

/// The cover of the thing at `uri`, `side` points square: its picture, a quiet
/// well while that is on its way, and for what has none a mesh gradient that
/// belongs to its address, the same wherever the thing is drawn.
pub(crate) fn picture(app: &Tint, art: Option<&ArtId>, uri: &str, side: f32, radius: f32) -> El {
    if let Some(id) = uploaded(app, uri).or(art) {
        return cover(app, Some(id), side, radius);
    }
    badge(uri, if uri == Library::SONGS { &STAR } else { &MUSIC }, side, radius)
}

fn uploaded<'a>(app: &'a State, uri: &str) -> Option<&'a ArtId> {
    app.library.uploaded.get(uri).filter(|id| app.art.side(id).is_some())
}

/// Whether `uri` is an artist's, whose portrait is round wherever it is drawn.
pub(crate) fn is_artist(uri: &str) -> bool {
    matches!(Route::of(uri), Some((_, Route::Artist(_))))
}

/// The tile, card or sidebar row the library knows `uri` by, for what it can
/// say about a page before the page has loaded.
pub(crate) fn known<'a>(app: &'a State, uri: &str) -> Option<&'a Card> {
    let (library, found) = (&app.library, app.search.results.ready());
    let home = library.home.ready();
    let listed = library.playlists.ready().into_iter().chain(library.albums.ready()).chain(library.artists.ready()).flatten();
    let tiles = home.into_iter().flat_map(|home| &home.shortcuts);
    let shelves = home.into_iter().flat_map(|home| &home.shelves).chain(found.into_iter().flat_map(|found| &found.shelves));
    let before = app.search.history.past().iter().filter_map(|past| if let Past::Card(card) = past { Some(card) } else { None });
    let artists = library.collections.values().filter_map(Loadable::ready).filter(|page| page.kind == CollectionKind::Artist);
    let releases = artists.flat_map(|artist| artist.releases.all()).map(|release| &release.card);
    let shelves = shelves.chain(library.alike.values().filter_map(Loadable::ready));
    listed.chain(tiles).chain(shelves.flat_map(|shelf| &shelf.cards)).chain(before).chain(releases).find(|card| card.uri == uri)
}

/// A number that changes when something the library was waiting for has come, or
/// has failed to, the open page's cover with it, and when something else heads one
/// of its lists: a song just played, a playlist it was played from. None of them is
/// anybody's press, and all of them are meant to be seen moving.
pub(crate) fn standing(app: &State) -> u32 {
    fn stage<T>(data: &Loadable<T>) -> u32 {
        match data {
            Loadable::Idle => 0,
            Loadable::Loading => 1,
            Loadable::Ready(_) => 2,
            Loadable::Failed(_) => 3,
        }
    }
    let library = &app.library;
    let page = app.nav.current().source(app.nav.service());
    let lit = page.as_deref().is_some_and(|uri| collection::art(app, uri).flatten().is_some_and(|art| app.art.light(art).is_some()));
    let page = page.map_or(0, |uri| stage(library.collection(&uri)) + 4 * library.alike.get(&uri).map_or(0, stage));
    let home = library.home.ready();
    let heads = [
        home.and_then(|home| home.recent.first()).map(|recent| recent.track.uri.as_str()),
        home.and_then(|home| home.shortcuts.first()).map(|card| card.uri.as_str()),
        library.playlists.ready().and_then(|playlists| playlists.first()).map(|card| card.uri.as_str()),
        library.used.last(),
    ];
    let ranking = stage(app.stats.ranking(app.settings.stats_range));
    let lists = [stage(&library.home), stage(&library.playlists), stage(&library.albums), stage(&library.artists), ranking];
    let stages = lists.into_iter().chain([page, u32::from(lit)]);
    stages.chain(heads.map(|head| head.map_or(0, stamp))).fold(0, |number, part| number.rotate_left(5) ^ part)
}

/// How one page gives way to another. The one that goes is gone before the words
/// of the next are up, or for a moment they are two pages to be read at once.
/// A page gone on to rises into place; one gone back to is only there again.
fn turned(app: &Tint, page: El) -> El {
    let back = app.nav.arrival() == Arrival::Instant;
    let rise = if back || app.still.get() { 0.0 } else { app.scale().px(10.0) };
    let arrive: Anim = if back { Curve::tween(0.18, Easing::EASE_OUT).into() } else { smooth().into() };
    let turn = Transition::asymmetric(Transition::offset(0.0, rise).combined(Transition::opacity()), Transition::opacity());
    page.transition(turn).transition_motion(arrive, Curve::tween(0.1, Easing::EASE_IN)).enter_delay(0.06)
}

/// How near its edges a carried song sets a page scrolling, faster the nearer it is. The
/// lower edge lies `under` the bar, which a song can't be held over: just above the bar,
/// where the page can be seen to end, it is well on its way. Both edges have one measure and
/// nothing covers the upper one, so this is for a song in the lowest third of the page.
fn carrying(app: &Tint, height: f32, under: f32) -> DragAutoScroll {
    let usual = DragAutoScroll::default();
    let low = matches!(app.browse.landing, Some(Landing::Gap(..))) && app.browse.held_at > height * 2.0 / 3.0;
    if !low {
        return usual;
    }
    usual.edge_zone(under + DragAutoScroll::DEFAULT_EDGE_ZONE).max_speed(DragAutoScroll::DEFAULT_MAX_SPEED * 3.0)
}

/// The page that is open, as it is remembered by. One place to a page, so going back lands where
/// it was left; what another search found is another page.
pub(crate) fn place(app: &State) -> String {
    let (scheme, route) = (app.nav.service().scheme(), app.nav.current());
    if route == &Route::Search { format!("page:{scheme}:Search:{}", app.search.revision) } else { format!("page:{scheme}:{route:?}") }
}

/// `under` is how much of the bottom the floating bar covers: the panels run on
/// beneath it, and what they hold stops short or scrolls clear of it. It is seen
/// through the bar's glass and no further: between the bar and the panel's own edge
/// there was room for half a line of a song's name.
pub fn library(app: &Tint, width: f32, height: f32, under: f32) -> El {
    let s = app.scale();
    let sidebar_width = sidebar::width(app);
    let panel_width = width - sidebar_width - s.margin;
    let content = panel_width - s.gutter * 2.0;
    let service = app.nav.service();
    // The site brings a sidebar of its own. It is one page in either look: another one would wait for its turn, with the web
    // view out of the window for as long, and the keyboard gone that Google's page had been given.
    if service == Service::YouTubeMusic && app.youtube.opened() {
        let one = row().key("library").size(width, height).gap(s.margin);
        if !crate::youtube::dressed(app) {
            return one.child(crate::youtube::page(app, width, height, under));
        }
        let side = sidebar::sidebar(app, height, under).mount_whole();
        return one.child(side).child(crate::youtube::plain(app, panel_width, height, under));
    }
    let route = app.nav.current();
    // Tint's own count is this computer's, whoever is signed in.
    let welcome = service == Service::Spotify && route != &Route::Stats && crate::welcome::shows(app);
    let page = if service == Service::YouTubeMusic {
        crate::youtube::card(app)
    } else if welcome {
        crate::welcome::page(app, content, height, under)
    } else {
        match route {
            Route::Home => home::home(app, content),
            Route::Stats => crate::stats::page(app, content),
            Route::Playlist(_) | Route::Album(_) | Route::Artist(_) => {
                let uri = route.uri(service).expect("playlists and albums have addresses");
                collection::collection(app, &uri, content, height - under)
            }
            Route::Search => crate::search::page(app, content),
            Route::Songs => collection::collection(app, Library::SONGS, content, height - under),
            Route::Albums => home::albums(app, content),
            Route::Artists => home::artists(app, content),
            Route::Releases(_) => releases::page(app, &route.source(service).expect("releases have an artist"), content),
            Route::Alike(_) => alike::page(app, &route.source(service).expect("they are like an artist"), content),
        }
    };
    let key = if welcome { crate::welcome::PAGE.to_owned() } else { place(app) };
    let (this, leaving) = (key.clone(), key.clone());
    let below = if under > 0.0 { s.px(STAND) } else { 0.0 };
    let viewport = col()
        .key(key)
        .size(panel_width, height - below)
        .scroll(ScrollSpec::default())
        // What Tab comes to is to be seen above the bar.
        .scroll_margin(under - below)
        // Rune forgets where a page was once it is gone. Gone back to, or come back to from
        // another surface, it is where it was left; opened anew it starts at its top.
        .on_mount(move |app: &mut Tint, tx: &mut Tx| {
            let same = app.browse.page.as_ref() == Some(&this);
            if (same || app.nav.arrival() == Arrival::Instant)
                && let Some((_, down)) = app.browse.left.iter().find(|(page, _)| *page == this)
            {
                tx.scroll_to_instant(this.clone(), 0.0, *down);
            }
            if app.browse.page.as_ref().is_some_and(|page| *page != this) {
                app.browse.naming = None;
            }
            app.browse.page = Some(this.clone());
            tx.live_only();
        })
        .on_scroll_offset_state(move |app: &mut Tint, at: rune::ScrollPos, tx: &mut Tx| {
            app.browse.leave_at(&leaving, at.offset[1]);
            tx.live_only();
        })
        .scroll_drag_auto_scroll(carrying(app, height, under - below))
        .child(page.px(s.gutter).pt(s.gutter).pb(s.gutter + under - below));
    // For `turned_from`. Tab doesn't stop at it, and it is no part of the page: a page that can have the keyboard
    // takes the presses that are for what slides in over it.
    let top = el().key(TOP).absolute(0.0, 0.0).size(1.0, 1.0).focusable(true).tab_index(-1).no_focus_ring();
    let top = top.role("group").label(called(app));
    // Keyed: a notice comes and goes over it, and it must not start again at the top for that.
    // Both panels stand whole when the surface comes: the surface itself fades in, and only
    // a page turned to while they stand makes an entrance of its own.
    let both = row()
        .key("library")
        .size(width, height)
        .gap(s.margin)
        .child(sidebar::sidebar(app, height, under).mount_whole())
        .child(s.panel().size(panel_width, height).mount_whole().child(top).child(turned(app, viewport)));
    gleam::followed(app, both)
}

/// What a page that has nothing to list shows instead: a badge, a title and a
/// sentence, where a page's heading would be.
pub(crate) fn standin(app: &Tint, key: impl Into<String>, badge: El, title: &str, words: &str) -> El {
    let s = app.scale();
    let said = col()
        .gap(s.px(8.0))
        .child(s.label(title, 32.0, 800.0, 0.94).wrap().role("heading"))
        .child(s.label(words, 13.0, 400.0, 0.65).max_w(s.px(460.0)).wrap());
    col().key(key.into()).gap(s.px(16.0)).child(badge).child(said)
}

/// What a page shows when loading it failed and nothing is known to head it
/// with: the service's own words, and the way to ask again.
pub(crate) fn failed(app: &Tint, title: &str, message: &str, again: Intent) -> El {
    let s = app.scale();
    let mark = el().size(s.px(72.0), s.px(72.0)).radius(s.px(20.0)).center().fill(WHITE.alpha(0.07)).child(s.symbol(&ALERT, 28.0, 0.7));
    standin(app, "page-failed", mark, title, &relay(message)).child(row().child(retry(app, "page-again", again)))
}

/// Asks once more for what failed to load.
fn retry(app: &Tint, key: impl Into<String>, again: Intent) -> El {
    form::push(app, key, "Try again", true, move |app: &mut Tint, tx: &mut Tx| app.send(tx, again.clone()))
}

/// A note about a list, under the page's own heading and where the list would
/// be: why it isn't there or isn't whole, and where asking again could help, the
/// way to. The heading stays, so a page that failed is still the page it was.
fn remark(app: &Tint, glyph: &'static Icon, words: &str, again: Option<Intent>, width: f32) -> El {
    remark_on(app, "page", glyph, words, again, width)
}

/// The same about a part of a page, `part`, which can have more than one of them.
fn remark_on(app: &Tint, part: &str, glyph: &'static Icon, words: &str, again: Option<Intent>, width: f32) -> El {
    let note = note(app, glyph, relay(words)).key(format!("{part}-remark")).self_start().max_w(width.min(app.scale().px(720.0)));
    match again {
        Some(again) => note.child(retry(app, format!("{part}-again"), again)),
        None => note,
    }
}

/// The same while it is being asked again: the button is there and can't be pressed.
fn asking(app: &Tint, glyph: &'static Icon, words: &str, width: f32) -> El {
    remark(app, glyph, words, None, width).child(form::push(app, "page-again", "Try again", false, |_: &mut Tint, _: &mut Tx| {}))
}

/// A place something will be once the page has loaded: a faint plate its size.
pub(crate) fn ghost(width: f32, height: f32, radius: f32) -> El {
    el().size(width, height).radius(radius).fill(WHITE.alpha(0.05))
}

/// What a page shows while it waits. `outline` draws the places things will be,
/// so what loads lands where the eye already is.
pub(crate) fn waiting(outline: El) -> El {
    col().key("page-loading").role("progressbar").label(t("Loading")).child(outline)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::Nobody;
    use crate::model::{Collection, CollectionKind, Discography, Entry, Home, Profile, Recent, Release, ReleaseKind, Releases, Shelf, ShelfKind, Track};
    use crate::words::untranslated;

    fn track() -> Track {
        Track { uri: "spotify:track:1".into(), name: "Rain".into(), artists: Vec::new(), album: None, duration_ms: 1000.0, explicit: false, art: None, playable: true }
    }

    /// Every page in every state it can be in, asked for in Ukrainian. Names are
    /// left as they are: "Rain" is in no table, so asking for it would be reported.
    #[test]
    fn every_sentence_of_the_library_has_a_translation() {
        let mut app = Tint::new(Nobody);
        app.library.profile = Some(Profile { name: "Rain".into(), art: None });
        let card = |uri: &str| Card { uri: uri.into(), title: "Rain".into(), subtitle: Some("Clouds".into()), art: None };
        let cards = || vec![card("spotify:playlist:1"), card("spotify:artist:1"), card("spotify:album:1")];
        let shelf = |title: &str| Shelf { title: title.into(), kind: ShelfKind::Covers, cards: cards(), more: Some(Route::Albums) };
        let home = Home {
            shortcuts: cards().into_iter().chain([Card { title: "Liked Songs".into(), ..card(Library::SONGS) }]).collect(),
            recent: vec![Recent { track: track(), context: None }],
            shelves: ["Your top artists", "Saved albums", "Playlists"].map(shelf).into(),
            note: None,
        };
        // Of each kind one that is here, a long one too, and more to come where it isn't `whole`.
        let put_out = |whole: [bool; 3]| {
            let released = |kind: ReleaseKind, songs| Release { card: card(&format!("spotify:album:{}{songs}", kind as usize)), kind, date: "2019-05-31".into(), songs };
            let kinds = ReleaseKind::ALL.map(|kind| Releases { items: vec![released(kind, 1), released(kind, 5)], total: 4, more: !whole[kind as usize], ..Releases::default() });
            Discography { popular: kinds.iter().flat_map(|kind| kind.items.clone()).collect(), kinds, revision: 1 }
        };
        let page = |kind, full: bool, note: Option<&str>| Collection {
            byline: "Clouds".into(),
            release: if full { ReleaseKind::Single } else { ReleaseKind::Album },
            note: note.map(str::to_owned),
            entries: if full { (1..9).map(|id| Entry::new(id, track())).collect() } else { Vec::new() },
            releases: if kind == CollectionKind::Artist { put_out([full; 3]) } else { Discography::default() },
            ..Collection::new("", kind, "Rain")
        };
        let refusal = || "Couldn't reach Spotify. Check the connection and try again.".to_owned();
        let pages = [
            (Route::Playlist("1".into()), "spotify:playlist:1", CollectionKind::Playlist),
            (Route::Album("1".into()), "spotify:album:1", CollectionKind::Album),
            (Route::Artist("1".into()), "spotify:artist:1", CollectionKind::Artist),
            (Route::Songs, Library::SONGS, CollectionKind::Songs),
            // One that nothing is known of.
            (Route::Album("9".into()), "spotify:album:9", CollectionKind::Album),
        ];
        let missed = untranslated(|| {
            let draw = |app: &mut Tint, route: &Route| {
                app.nav.select(route.clone());
                drop(library(app, 1200.0, 800.0, 90.0));
            };
            for hour in [8, 14, 22] {
                app.hour = hour;
                app.library.home = Loadable::Ready(home.clone());
                app.library.playlists = Loadable::Ready(cards());
                draw(&mut app, &Route::Home);
            }
            app.library.home = Loadable::Ready(Home { recent: home.recent.clone(), note: Some(refusal()), ..Home::default() });
            for playlists in [Loadable::Failed(refusal()), Loadable::Loading] {
                app.library.playlists = playlists;
                draw(&mut app, &Route::Home);
            }
            for albums in [Loadable::Loading, Loadable::Failed(refusal()), Loadable::Ready(Vec::new()), Loadable::Ready(cards())] {
                app.library.albums = albums;
                draw(&mut app, &Route::Albums);
            }
            for artists in [Loadable::Loading, Loadable::Failed(refusal()), Loadable::Ready(Vec::new()), Loadable::Ready(cards())] {
                app.library.artists = artists;
                draw(&mut app, &Route::Artists);
            }
            for (route, uri, kind) in &pages {
                let (short, closed) = (page(*kind, true, Some("The rest couldn't be loaded.")), page(*kind, false, Some("The rest couldn't be loaded.")));
                let states = [Loadable::Loading, Loadable::Failed(refusal()), Loadable::Ready(page(*kind, true, None)), Loadable::Ready(page(*kind, false, None)), Loadable::Ready(short), Loadable::Ready(closed)];
                for state in states {
                    app.library.collections.insert((*uri).into(), state);
                    draw(&mut app, route);
                }
            }
            // An artist who is followed or isn't, and what stands there until Spotify lets that be changed.
            for (followed, asking) in [(false, false), (true, false), (true, true)] {
                app.library.following.insert("spotify:artist:1".into(), followed);
                app.library.consent = Some(crate::model::Consent { artist: "spotify:artist:1".into(), followed: !followed, asking });
                draw(&mut app, &Route::Artist("1".into()));
            }
            // And others like them: on their way, not to be had, nobody, and some.
            let alike = |cards| Loadable::Ready(Shelf { kind: ShelfKind::Artists, cards, ..shelf("Fans also like") });
            for others in [Loadable::Loading, Loadable::Failed("Similar artists couldn't be loaded. Try again later.".into()), alike(Vec::new()), alike(cards())] {
                app.library.alike.insert("spotify:artist:1".into(), others);
                draw(&mut app, &Route::Artist("1".into()));
                draw(&mut app, &Route::Alike("1".into()));
            }
            // A playlist looked through in every order, all of it here and with more on the way.
            let (playlist, list) = (Route::Playlist("1".into()), "spotify:playlist:1");
            app.library.pinned = vec![list.into()];
            for more in [false, true] {
                let whole = Collection { more, loading: more, total: Some(40), editable: true, ..page(CollectionKind::Playlist, true, None) };
                app.library.collections.insert(list.into(), Loadable::Ready(whole));
                for sort in order::Sort::ALL {
                    for text in ["", "rain", "no such song"] {
                        let look = app.browse.look_mut(list);
                        (look.sort, look.find) = (sort, TextEdit::new(text));
                        draw(&mut app, &playlist);
                    }
                }
            }
            app.browse.looks.clear();
            // An artist's releases in every order and as each kind, with songs and as covers, whole,
            // with more to come, and with what is to come refused.
            let artist = "spotify:artist:1";
            app.library.collections.insert("spotify:album:01".into(), Loadable::Ready(page(CollectionKind::Album, true, None)));
            app.library.collections.insert("spotify:album:11".into(), Loadable::Failed(refusal()));
            for state in [Loadable::Loading, Loadable::Failed(refusal())] {
                app.library.collections.insert(artist.into(), state);
                draw(&mut app, &Route::Releases("1".into()));
            }
            for (whole, note, held) in [([true; 3], None, false), ([true, false, true], None, false), ([false; 3], Some(refusal()), false), ([false; 3], None, true)] {
                let mut releases = put_out(whole);
                for kind in &mut releases.kinds {
                    (kind.note, kind.held) = (note.clone(), held);
                }
                app.library.collections.insert(artist.into(), Loadable::Ready(Collection { releases, ..page(CollectionKind::Artist, true, None) }));
                for (number, look) in releases::every_look().into_iter().enumerate() {
                    app.settings.releases_as_covers = number % 2 == 1;
                    app.browse.releases.insert(artist.into(), look);
                    draw(&mut app, &Route::Artist("1".into()));
                    draw(&mut app, &Route::Releases("1".into()));
                }
                releases::every_row(&app, artist);
            }
            // One that nothing was put out by.
            app.library.collections.insert(artist.into(), Loadable::Ready(Collection { releases: Discography::default(), ..page(CollectionKind::Artist, true, None) }));
            app.browse.releases.clear();
            draw(&mut app, &Route::Releases("1".into()));
            app.nav.show_service(Service::YouTubeMusic);
            drop(library(&app, 1200.0, 800.0, 90.0));
            app.nav.show_service(Service::Spotify);
            for lists in [Loadable::Failed(refusal()), Loadable::Loading] {
                app.library.playlists = lists;
                draw(&mut app, &Route::Home);
            }
            for home in [Loadable::Loading, Loadable::Failed(refusal())] {
                app.library.home = home;
                draw(&mut app, &Route::Home);
            }
        });
        assert!(missed.is_empty(), "not in Ukrainian: {missed:#?}");
    }

    /// FNV-1a's own published values. A cover drawn for an address has to be the
    /// same one tomorrow and on the other computer.
    #[test]
    fn an_address_has_the_same_number_everywhere() {
        assert_eq!([stamp(""), stamp("a"), stamp("foobar")], [0x811c_9dc5, 0xe40c_292c, 0xbf9c_f968]);
    }

    /// The same playlist twice in one list is two things to move, not one.
    #[test]
    fn copies_in_a_list_have_keys_of_their_own() {
        assert_eq!(identities("tile", ["a", "b", "a"].into_iter()), ["tile:a", "tile:b", "tile:a#2"]);
    }

    #[test]
    fn the_latest_opening_of_a_page_is_the_one_remembered() {
        let mut browse = LibraryState::default();
        for page in 0..LibraryState::REMEMBERED + 1 {
            browse.opened(&format!("page {page}"), "tile-0");
        }
        browse.opened("page 5", "playlist-2");
        assert_eq!((browse.origin("page 5"), browse.origin("page 0")), (Some("playlist-2"), None));
        assert_eq!(browse.origins.len(), LibraryState::REMEMBERED);
    }
}
