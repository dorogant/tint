//! What can be done with a song wherever it is listed: follow its artists and its
//! album, keep it, put it in a playlist, hear it next (`TrackMenuItems`,
//! `LikeButton` and `ArtistLinks` on the Mac). A row, a cell, the bar and Now
//! Playing all come here, so a song answers the same in each of them.

use super::shed::shed;
use super::{Action, leads, sheet};
use crate::app::{Intent, State, Tint};
use crate::icons::{ADD, MORE, SAVED};
use crate::model::{ArtistRef, Kept, Track};
use crate::motion::{BOUNCE, answers, replaces};
use crate::navigation::{Route, Service, Surface};
use crate::theme::{BLACK, INK, Scale, TERTIARY, TROUBLE, WHITE, accent, accent_ink};
use crate::words::{fill, t};
use rune::{Align, Color, El, Link, LinkPaint, PointerPress, PopupEntry, PopupItem, PopupMenu, ScrollSpec, Side, Tx, col, el, icon, row};

/// A song being carried by the pointer, to a playlist in the sidebar or to
/// another place in its own.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Carried {
    pub song: String,
    pub name: String,
    /// The list it was taken from and its row there.
    pub from: (String, u64),
}

/// Whether Spotify itself lists the song. A file of the listener's own and a
/// podcast are in none of the places a song can be put.
pub(crate) fn is_listed(track: &Track) -> bool {
    track.uri.starts_with("spotify:track:")
}

/// The type size of a song's artists.
const NAMES: f32 = 12.5;

/// What rides under the pointer while a song is carried: its name on a slip.
pub(crate) fn slip(s: Scale, name: &str) -> El {
    let height = s.px(30.0);
    row()
        .h(height)
        .px(s.px(13.0))
        .max_w(s.px(280.0))
        .center_y()
        .radius(height / 2.0)
        .fill(accent())
        .shadow(4.0, 16.0, BLACK.alpha(0.4))
        .child(s.label(name, 12.5, 600.0, 1.0).color(Color::srgb(INK)).truncate())
}

/// The names of a song's artists as one line that is cut short at `width`
/// points, each of them the way to its page.
///
/// They are not stops of the Tab key: a list of thirty songs would have forty of
/// them. The row's menu, which the keyboard reaches, has the same pages.
pub(crate) fn credits(s: Scale, artists: &[ArtistRef], weight: f32, opacity: f32, width: f32) -> El {
    let mut names = String::new();
    let mut links = Vec::new();
    for artist in artists {
        if !names.is_empty() {
            names.push_str(", ");
        }
        if let Some(uri) = &artist.uri {
            links.push((names.len(), &artist.name, uri));
        }
        names.push_str(&artist.name);
    }
    let line = s.line(&names, NAMES, weight, opacity, width);
    // Those after the place where the names are cut have none.
    let end = s.end(&names, NAMES, weight, width);
    links.retain(|(from, ..)| *from < end);
    let line = match &links[..] {
        [] => return line,
        // Of several, the start of a press doesn't say which.
        [(.., only)] => leads(line, only),
        _ => line,
    };
    let line = links.into_iter().fold(line.focusable(false), |line, (from, name, uri)| line.link(way(name, uri, from, end)));
    line.link_menu(false).on_link(|app: &mut Tint, uri: &str, _: &mut Tx| {
        app.nav.open(uri);
    })
}

/// The link of `name` to `uri` in a line that has it at `from` and is cut at `end`. It ends there as well,
/// and is still read as the whole name.
pub(super) fn way(name: &str, uri: &str, from: usize, end: usize) -> Link {
    let under = LinkPaint::new().color(WHITE).underline(WHITE.alpha(0.7));
    let whole = from + name.len();
    let link = Link::new(from..whole.min(end), uri).hover(under);
    if end < whole { link.label(name) } else { link }
}

/// A song's title over its artists. `lit` is the song on the player.
pub(crate) fn titled(app: &Tint, track: &Track, width: f32, lit: bool) -> El {
    titles(app, track, width, lit, true)
}

/// The same with the artists as words alone (`linked` false), for a cell a press
/// anywhere on plays the song.
pub(crate) fn titles(app: &Tint, track: &Track, width: f32, lit: bool, linked: bool) -> El {
    let s = app.scale();
    let width = width.max(0.0);
    let (gap, pad) = (s.px(5.0), s.px(3.0));
    let room = if track.explicit { width - gap - pad * 2.0 - s.wide("E", 9.0, 700.0) } else { width };
    let title = s.line(&track.name, 13.0, 600.0, 0.98, room.max(0.0)).shrink();
    let mut title = row().w_full().center_y().gap(gap).child(if lit { title.color(accent_ink()) } else { title });
    if track.explicit {
        // Windows has a text read out as it is written, whatever name it was given.
        let letter = s.label("E", 9.0, 700.0, 1.0).color(BLACK).a11y_hidden();
        title = title.child(el().role("img").label(t("Explicit")).h(s.px(12.0)).px(pad).radius(2.0).center().fill(WHITE.alpha(TERTIARY)).child(letter));
    }
    let (weight, opacity) = (400.0, 0.63);
    let names = if linked {
        credits(s, &track.artists, weight, opacity, width)
    } else {
        s.line(&track.artist_line(), NAMES, weight, opacity, width)
    };
    // As wide as its words where they fit, so the row past a short name is the
    // row's own to press.
    col().w(width).gap(1.0).child(title).child(row().w_full().child(names.shrink().min_w(0.0)))
}

/// Keeps a song, or shows where it is kept (`LikeButton` on the Mac): a plus for
/// one that is nowhere, which saves it to Liked Songs; a tick for one that is
/// somewhere, which opens the sheet. Its room is always there, so nothing moves
/// when the service answers. `always` shows the plus at rest; in a list it comes
/// up under the pointer, and the Tab key passes it by as it does the links.
pub(crate) fn keep(app: &Tint, key: impl Into<String>, track: &Track, size: f32, always: bool) -> El {
    let s = app.scale();
    let side = s.px(size + 7.0);
    let key = key.into();
    let frame = el().key(key.clone()).size(side, side).center().radius(side / 2.0);
    if !is_listed(track) {
        return frame;
    }
    let Some(kept) = app.saved.get(&track.uri) else { return frame };
    let saved = kept != Kept::Nowhere;
    let name = t(if saved { "Add to playlist" } else { "Save to Liked Songs" });
    let glyph = if saved { icon(&SAVED, s.px(size)).color(accent()) } else { s.symbol(&ADD, size, 0.62).group_color(WHITE) };
    let glyph = replaces(if saved { &SAVED } else { &ADD }, answers(app, &key, BOUNCE, glyph));
    let song = track.clone();
    let frame = frame
        .role("button")
        .label(name)
        .help(name)
        .focusable(always)
        .checked(saved)
        .hover_fill(WHITE.alpha(0.1))
        .press_scale(0.88)
        .on_press(move |app: &mut Tint, tx: &mut Tx| {
            if saved {
                sheet::open(app, tx, song.clone(), &key);
            } else {
                app.answer(tx, &key);
                shed(app, tx, &song, &key);
                app.send(tx, Intent::SetLiked { uri: song.uri.clone(), liked: true });
            }
        })
        .child(glyph);
    if saved || always { frame } else { frame.group_opacity(0.0, 1.0) }
}

/// The dots at the end of a row, under the pointer: the same menu as a right
/// click, for a hand that doesn't know it is there.
pub(crate) fn dots(app: &Tint, key: String, body: impl Fn(&mut Tint, &mut Tx, &str) + 'static) -> El {
    let s = app.scale();
    let side = s.px(24.0);
    let own = key.clone();
    el().key(key)
        .size(side, side)
        .radius(side / 2.0)
        .center()
        .role("button")
        .label(t("More"))
        .hover_fill(WHITE.alpha(0.1))
        .group_opacity(0.0, 1.0)
        .on_press(move |app: &mut Tint, tx: &mut Tx| body(app, tx, &own))
        .child(s.symbol(&MORE, 15.0, 0.85))
}

/// `body` answering a right click, or the menu key while it has the keyboard,
/// with the menu of `track`. `near` is the key of what the "Add to playlist" sheet will hang from.
pub(crate) fn answering(body: El, track: &Track, near: impl Into<String>) -> El {
    let (track, near) = (track.clone(), near.into());
    body.on_secondary_press(move |app: &mut Tint, press, tx: &mut Tx| menu(app, tx, &track, None, &near, At::Pointer(press)))
}

/// Where a song's menu opens.
pub(crate) enum At<'a> {
    /// Under the pointer.
    Pointer(PointerPress),
    /// Under the element with this key.
    Element(&'a str),
}

pub(super) struct Menu {
    pub(super) items: PopupMenu,
    track: Track,
    from: Option<String>,
    near: String,
    anchor: [f32; 4],
}

pub(crate) fn menu(app: &mut Tint, tx: &mut Tx, track: &Track, from: Option<&str>, near: &str, at: At) {
    let items = items(app, track, from);
    if items.entries().is_empty() {
        return;
    }
    let (track, near, from) = (track.clone(), near.to_owned(), from.map(str::to_owned));
    let anchored = move |anchor| Menu { items, track, near, from, anchor };
    match at {
        At::Pointer(press) => app.browse.song_menu = Some(anchored([press.x, press.y, 0.0, 0.0])),
        At::Element(key) => tx.read_layout(key, move |app: &mut Tint, rect, _| app.browse.song_menu = rect.map(anchored)),
    }
}

pub(crate) fn dismiss(app: &mut Tint) {
    app.browse.song_menu = None;
}

pub(crate) fn panel(app: &Tint, width: f32) -> Option<El> {
    let menu = app.browse.song_menu.as_ref()?;
    let scale = app.scale();
    let edge = scale.px(6.0);
    let inset = scale.px(10.0);
    let entries = menu.items.entries();
    let longest = entries.iter().fold(scale.px(192.0), |wide, entry| match entry {
        PopupEntry::Item(item) => wide.max(scale.wide(item.title(), 13.0, 500.0)),
        _ => wide,
    });
    let text_width = longest.ceil().min(scale.px(360.0)).min(width - 2.0 * (edge + inset) - 16.0).max(0.0);
    let choices = entries.iter().map(|entry| {
        let PopupEntry::Item(item) = entry else { return el().h(1.0).my(edge).mx(inset).fill(WHITE.alpha(0.12)) };
        let id = item.id().to_owned();
        let label = scale.told(item.title(), 13.0, 500.0, if item.is_enabled() { 1.0 } else { 0.4 }, text_width);
        let label = if item.is_destructive() { label.color(Color::srgb(TROUBLE)) } else { label };
        let choice = row()
            .key(format!("song-action-{id}"))
            .role("menuitem")
            .label(item.title())
            .w_full().h(scale.px(30.0)).px(inset).radius(scale.px(7.0)).center_y().child(label);
        if !item.is_enabled() {
            return choice.disabled(true);
        }
        choice.focusable(true).hover_fill(WHITE.alpha(0.12)).on_press(move |app: &mut Tint, tx: &mut Tx| {
            if let Some(menu) = app.browse.song_menu.take() {
                menu.pick(app, tx, &id);
            }
        })
    });
    let align = if menu.anchor[2] == 0.0 { Align::Start } else { Align::End };
    let list = col().w_full().min_h(0.0).shrink().scroll(ScrollSpec::default()).child(col().w_full().children(choices));
    Some(
        scale.popover()
            .key("song-menu")
            .role("menu")
            .label(t("More"))
            .focus_group()
            .w(text_width + 2.0 * (edge + inset))
            .px(edge).py(edge)
            .child(list)
            .anchored_rect_fit(menu.anchor, Side::Bottom, align, scale.px(3.0))
            .modal(true, dismiss),
    )
}

impl Menu {
    fn pick(self, app: &mut Tint, tx: &mut Tx, picked: &str) {
        let Self { track, near, from, .. } = self;
        let song = track.uri.clone();
        match picked {
            "queue" => app.send(tx, Intent::Library(Action::Queue { song })),
            like @ ("like" | "unlike") => {
                if like == "like" {
                    shed(app, tx, &track, &near);
                }
                app.send(tx, Intent::SetLiked { uri: song, liked: like == "like" });
            }
            "add" => sheet::open(app, tx, track, &near),
            "album" => match track.album.as_ref().and_then(|album| album.uri.as_deref()) {
                Some(album) => leave(app, tx, album),
                None => app.send(tx, Intent::OpenAlbumOf(song)),
            },
            "copy" => {
                if let Some(address) = (app.web_address)(&song) {
                    tx.copy(address);
                    app.now = tx.clock();
                    app.say(t("Link copied"), false);
                }
            }
            "remove" => {
                if let Some(playlist) = from {
                    app.send(tx, Intent::Library(Action::Remove { playlist, song }));
                }
            }
            artist => {
                let artist = artist.strip_prefix("artist-").and_then(|at| track.artists.get(at.parse::<usize>().ok()?));
                if let Some(uri) = artist.and_then(|artist| artist.uri.as_deref()) {
                    leave(app, tx, uri);
                }
            }
        }
    }
}

/// Goes to the page at `uri`, out of the panel the menu was opened in. The menu would hand the keyboard back to
/// what had it before, and Search's field opens Search with it.
fn leave(app: &mut Tint, tx: &mut Tx, uri: &str) {
    if app.nav.open(uri) {
        app.toolbar.open = None;
        super::to_top(tx);
    }
}

/// What can be done with `track`, listed at `list` if anywhere.
fn items(app: &State, track: &Track, list: Option<&str>) -> PopupMenu {
    let item = |id: &str, name: &str| PopupItem::new(id, name);
    // The page that is open is no place to go to.
    let here = |uri: &str| {
        let page = Route::of(uri).filter(|_| app.nav.surface() == Surface::Library);
        page.is_some_and(|(service, route)| service == app.nav.service() && &route == app.nav.current())
    };
    let mut menu = PopupMenu::new();
    if is_listed(track) {
        menu = menu.item(item("queue", t("Add to Queue")).enabled(app.connect.available));
        menu = match app.saved.get(&track.uri) {
            Some(Kept::Liked) => menu.item(item("unlike", t("Remove from Liked Songs"))),
            _ => menu.item(item("like", t("Save to Liked Songs"))),
        };
        menu = menu.item(item("add", t("Add to playlist…"))).separator();
    }
    // Where the album isn't known the service is asked for it. The site's albums are on the site.
    if track.uri.starts_with(Service::YouTubeMusic.scheme()) {
        menu = menu.item(item("album", t("Open YouTube Music")));
    } else if track.album.as_ref().and_then(|album| album.uri.as_deref()).map_or(is_listed(track), |album| !here(album)) {
        menu = menu.item(item("album", t("Go to Album")));
    }
    let leads = |artist: &ArtistRef| artist.uri.as_deref().is_some_and(|uri| !here(uri));
    for (index, artist) in track.artists.iter().enumerate().filter(|(_, artist)| leads(artist)) {
        menu = menu.item(item(&format!("artist-{index}"), &fill("Go to %@", &[&artist.name])));
    }
    if (app.web_address)(&track.uri).is_some() {
        menu = if menu.entries().is_empty() { menu } else { menu.separator() }.item(item("copy", t("Copy Song Link")));
    }
    if list.is_some_and(|list| app.library.collection(list).ready().is_some_and(|list| list.editable)) {
        // A file of the listener's own has nothing above it.
        menu = if menu.entries().is_empty() { menu } else { menu.separator() }.item(item("remove", t("Remove from this playlist")).destructive(true));
    }
    menu
}
