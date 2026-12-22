//! What can be done with a song wherever it is listed: follow its artists and its
//! album, keep it, put it in a playlist, hear it next (`TrackMenuItems`,
//! `LikeButton` and `ArtistLinks` on the Mac). A row, a cell, the bar and Now
//! Playing all come here, so a song answers the same in each of them.

use super::{Action, sheet};
use crate::app::{Intent, State, Tint};
use crate::icons::{ADD, MORE, SAVED};
use crate::mix;
use crate::model::{ArtistRef, Kept, Track};
use crate::motion::{BOUNCE, answers, replaces};
use crate::navigation::{Route, Service, Surface};
use crate::theme::{BLACK, INK, Scale, TERTIARY, WHITE, accent};
use crate::words::{fill, t};
use rune::{Color, El, Link, LinkPaint, PointerPress, PopupItem, PopupMenu, Tx, col, el, icon, row};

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

/// The names of a song's artists as one line that is cut short where the room
/// ends, each of them the way to its page. `line` styles the whole of it.
///
/// They are not stops of the Tab key: a list of thirty songs would have forty of
/// them. The row's menu, which the keyboard reaches, has the same pages.
pub(crate) fn credits(artists: &[ArtistRef], line: impl FnOnce(String) -> El) -> El {
    let mut names = String::new();
    let mut links = Vec::new();
    for artist in artists {
        if !names.is_empty() {
            names.push_str(", ");
        }
        let from = names.len();
        names.push_str(&artist.name);
        if let Some(uri) = &artist.uri {
            links.push((from..names.len(), uri.clone()));
        }
    }
    let line = line(names);
    if links.is_empty() {
        return line;
    }
    let under = LinkPaint::new().color(WHITE).underline(WHITE.alpha(0.7));
    let line = links.into_iter().fold(line.focusable(false), |line, (range, uri)| line.link(Link::new(range, uri).hover(under)));
    line.link_menu(false).on_link(|app: &mut Tint, uri: &str, _: &mut Tx| {
        app.nav.open(uri);
    })
}

/// A song's title over its artists. `lit` is the song on the player.
pub(crate) fn titled(app: &Tint, track: &Track, width: f32, lit: bool) -> El {
    titles(app, track, width, lit, true)
}

/// The same with the artists as words alone (`linked` false), for a cell a press
/// anywhere on plays the song.
pub(crate) fn titles(app: &Tint, track: &Track, width: f32, lit: bool, linked: bool) -> El {
    let s = app.scale();
    let title = s.label(&track.name, 13.0, 600.0, 0.98).shrink().truncate();
    let mut title = row().w_full().center_y().gap(s.px(5.0)).child(if lit { title.color(accent()) } else { title });
    if track.explicit {
        let letter = s.label("E", 9.0, 700.0, 1.0).color(BLACK);
        title = title.child(el().h(s.px(12.0)).px(s.px(3.0)).radius(2.0).center().fill(WHITE.alpha(TERTIARY)).child(letter));
    }
    let line = |names: String| s.label(names, 12.5, 400.0, 0.63);
    let names = if linked { credits(&track.artists, line) } else { line(track.artist_line()) };
    // As wide as its words where they fit, so the row past a short name is the
    // row's own to press.
    col().w(width.max(0.0)).gap(1.0).child(title).child(row().w_full().child(names.shrink().min_w(0.0).truncate()))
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
/// with the menu of `track`. `near` is as for `menu`.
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

/// Opens the menu of `track`. `near` is the key of what the "Add to playlist"
/// sheet will hang from, and `from` the row it was opened on.
pub(crate) fn menu(app: &mut Tint, tx: &mut Tx, track: &Track, from: Option<(String, u64)>, near: &str, at: At) {
    let menu = items(app, track, from.as_ref().map(|(list, _)| list.as_str()));
    if menu.entries().is_empty() {
        return;
    }
    let (track, near) = (track.clone(), near.to_owned());
    let done = move |app: &mut Tint, picked: Option<&str>, tx: &mut Tx| {
        let song = track.uri.clone();
        match picked {
            Some("queue") => app.send(tx, Intent::Library(Action::Queue { song })),
            Some(like @ ("like" | "unlike")) => app.send(tx, Intent::SetLiked { uri: song, liked: like == "like" }),
            Some("add") => sheet::open(app, tx, track.clone(), &near),
            Some("album") => match track.album.as_ref().and_then(|album| album.uri.as_deref()) {
                Some(album) => leave(app, album),
                None => app.send(tx, Intent::OpenAlbumOf(song)),
            },
            Some("copy") => {
                if let Some(address) = (app.web_address)(&song) {
                    tx.copy(address);
                    app.now = tx.clock();
                    app.say(t("Link copied"), false);
                }
            }
            Some("remove") => {
                if let Some((playlist, _)) = &from {
                    app.send(tx, Intent::Library(Action::Remove { playlist: playlist.clone(), song }));
                }
            }
            Some("unmix") => app.send(tx, Intent::Mix(mix::Action::Remove(song))),
            Some(artist) => {
                let artist = artist.strip_prefix("artist-").and_then(|at| track.artists.get(at.parse::<usize>().ok()?));
                if let Some(uri) = artist.and_then(|artist| artist.uri.as_deref()) {
                    leave(app, uri);
                }
            }
            None => {}
        }
    };
    match at {
        At::Pointer(press) => tx.popup_menu(menu, press, done),
        At::Element(key) => tx.popup_menu(menu, key, done),
    }
}

/// Goes to the page at `uri`, out of the panel the menu was opened in.
fn leave(app: &mut Tint, uri: &str) {
    if app.nav.open(uri) {
        app.toolbar.open = None;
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
        menu = menu.separator().item(item("remove", t("Remove from this playlist")).destructive(true));
    }
    // One of the songs a mix has chosen and not yet handed to Spotify.
    if app.nav.current() == &Route::Mix && app.mix.upcoming.iter().any(|song| song.uri == track.uri) {
        menu = menu.separator().item(item("unmix", t("Take this song out of the mix")));
    }
    menu
}
