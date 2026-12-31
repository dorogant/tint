//! The sidebar (`SidebarView` on the Mac): the library's sections, everything the listener keeps with the one used last
//! on top, and the two services. A song dragged onto a playlist of the listener's own is added to it.
//!
//! It folds to a strip of covers. Those stand in one column whether it is folded or not, and so do the pictures of all
//! else in it: what a press moves is the edge.

use super::order::{natural, plain};
use super::song::Carried;
use super::{Action, Landing, answers, flight, flying, ghost, gleam, identities, leads, picture, retry, settle};
use crate::app::{Intent, Tint};
use crate::backdrop::tiles::Cast;
use crate::components::cover;
use crate::form;
use crate::icons::{ALBUMS, ALERT, ARTISTS, CHECK, CLOSE, EXPLORE, FOLD, HOME, MORE, PAUSE, PIN, PLAY, PLUS, SEARCH, SORT, STAR, STATS, UNFOLD};
use crate::model::{Account, Card, Library, Loadable};
use crate::navigation::{Route, Service};
use crate::settings::Shelving;
use crate::theme::{BLACK, TERTIARY, TROUBLE, WHITE, accent, accent_hex, accent_ink, choice, snappy};
use crate::transport::Command;
use crate::visualizer;
use crate::words::{fill, relay, t};
use crate::youtube::{self, Place};
use rune::{Color, Curve, Easing, El, Icon, Key, KeyEvent, PopupItem, PopupMenu, ScrollPos, ScrollSpec, Side, Spring, TextEdit,
    Transition, Tx, col, el, icon, row, spacer};
use std::cmp::Reverse;
use std::ops::Range;

/// The sidebar's width in Compact points, and what it is folded to.
const WIDTH: f32 = 264.0;
const FOLDED: f32 = PAD * 2.0 + ROW_PAD * 2.0 + THUMB;

/// From the sidebar's edge to its plates, and from there to what is on one.
const PAD: f32 = 6.0;
const ROW_PAD: f32 = 4.0;

/// The row of a playlist or an album in Compact points, its cover, and from that to its words.
const ROW: f32 = 52.0;
const THUMB: f32 = 44.0;
const WORDS: f32 = 10.0;

/// So many playlists at a time come to be built as the list is scrolled, and so many are ready past
/// either edge of it.
const TURN: f32 = 6.0;
const PAST: f32 = 4.0;

/// The covers of so many more are had ready. Flung through, the list goes by at two rows and more a
/// picture, and a cover takes a few pictures to come: one that came after its row had only begun to
/// be seen when the row was gone again.
const AHEAD: f32 = 20.0;

/// How the library is looked through in the sidebar.
#[derive(Default)]
pub(super) struct Shelf {
    /// Only these are listed.
    only: Option<Only>,
    /// What is typed in the line over the list, and what for.
    field: Option<Field>,
    text: TextEdit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Only {
    Playlists,
    Albums,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Find,
    /// The name of a playlist that is to be made.
    Name,
}

/// How wide the sidebar is, in points.
pub(super) fn width(app: &Tint) -> f32 {
    app.scale().px(if app.settings.sidebar_folded { FOLDED } else { WIDTH })
}

/// Something in the listener's library, and the key of its row.
struct Kept<'a> {
    card: &'a Card,
    album: bool,
    pinned: bool,
    key: String,
}

/// What the list has, in its order: what is pinned, and then all else as the listener sorts it.
fn kept(app: &Tint) -> Vec<Kept<'_>> {
    let (library, shelf) = (&app.library, &app.browse.shelf);
    let folded = app.settings.sidebar_folded;
    // Folded, nothing says that some are left out.
    let only = shelf.only.filter(|_| !folded);
    let wanted = if shelf.field == Some(Field::Find) && !folded { plain(&shelf.text.text) } else { String::new() };
    let playlists = library.playlists.ready().filter(|_| only != Some(Only::Albums)).into_iter().flatten().enumerate();
    let playlists = playlists.map(|(index, card)| (card, false, format!("playlist-{index}")));
    let albums = library.albums.ready().filter(|_| only != Some(Only::Playlists)).into_iter().flatten().enumerate();
    let albums = albums.map(|(index, card)| (card, true, format!("saved-{index}")));
    let has = |text: &str| plain(text).contains(&wanted);
    let mut kept: Vec<_> = playlists
        .chain(albums)
        .filter(|(card, ..)| wanted.is_empty() || has(&card.title) || card.subtitle.as_deref().is_some_and(has))
        .map(|(card, album, key)| Kept { card, album, pinned: false, key })
        .collect();
    // Each of the two lists came in this order, and what nobody knows the time of stays as it came.
    match app.settings.shelving {
        Shelving::Recents => kept.sort_by_key(|kept| Reverse(library.used.at(&kept.card.uri))),
        Shelving::Name => kept.sort_by(|a, b| natural(&a.card.title, &b.card.title)),
        Shelving::Creator => {
            let by = |kept: &Kept| kept.card.subtitle.as_deref().unwrap_or_default().to_owned();
            kept.sort_by(|a, b| natural(&by(a), &by(b)).then_with(|| natural(&a.card.title, &b.card.title)));
        }
    }
    if !library.pinned.is_empty() {
        let place = |kept: &Kept| library.pinned.iter().position(|uri| *uri == kept.card.uri);
        kept.iter_mut().for_each(|kept| kept.pinned = library.pinned.contains(&kept.card.uri));
        kept.sort_by_key(|kept| place(kept).unwrap_or(usize::MAX));
    }
    kept
}

/// What is stacked in the list, with how far down the next thing goes. The
/// selection is one plate that travels between the entries, so it is placed by
/// arithmetic rather than being the ground of the entry it marks.
struct Stack {
    entries: Vec<El>,
    top: f32,
    gap: f32,
    marked: Option<(f32, f32)>,
    /// The part of the list that is in view and near it, and how far past that is soon to be.
    near: Range<f32>,
    ahead: f32,
    /// How much room the entries take that were passed over since the last one.
    passed: f32,
}

impl Stack {
    fn push(&mut self, entry: El, height: f32, marked: bool) {
        self.fill();
        if marked {
            self.marked = Some((self.top, height));
        }
        self.entries.push(entry);
        self.top += height + self.gap;
    }

    /// Whether what goes next, `height` tall, is far from what is in view.
    fn far(&self, height: f32) -> bool {
        self.top + height < self.near.start || self.top > self.near.end
    }

    /// Whether it may be there soon.
    fn soon(&self, height: f32) -> bool {
        self.top + height >= self.near.start - self.ahead && self.top <= self.near.end + self.ahead
    }

    /// Leaves the room of an entry that isn't built.
    fn pass(&mut self, height: f32) {
        self.top += height + self.gap;
        self.passed += height + self.gap;
    }

    fn fill(&mut self) {
        if self.passed > 0.0 {
            self.entries.push(el().h(self.passed - self.gap));
            self.passed = 0.0;
        }
    }
}

/// Where the rows that are built begin, in a list scrolled down by `down` whose rows are `step` apart.
fn leads_with(down: f32, step: f32) -> f32 {
    (down.max(0.0) / (step * TURN)).floor() * step * TURN
}

pub(super) fn sidebar(app: &Tint, height: f32, under: f32) -> El {
    let s = app.scale();
    let folded = app.settings.sidebar_folded;
    let width = width(app);
    let (pad, gap) = (s.px(PAD), s.px(2.0));
    let inner = width - pad * 2.0;
    let radius = s.px(10.0);
    let spotify = app.nav.service() == Service::Spotify;
    let services_height = s.px(94.0);
    let section_height = s.px(32.0);
    let (update, update_height) = crate::updates::offered(app, width, folded);
    // It scrolls under a line as far below the panel's edge as the round corner reaches down where its
    // rows begin: nothing cuts it to that corner (`Scale::uncut`).
    let brim = s.px(3.0);
    // The list stops above the service switch, which stands clear of the bar.
    let tall = height - services_height - update_height - under - brim;
    // Only the rows near the ones in view are built. A picture costs by what is built, in sight or
    // not, and the sidebar is part of every one: with eighty playlists it was a third of it, and with
    // three hundred two thirds.
    let step = s.px(ROW) + gap;
    let first = leads_with(app.browse.sidebar, step);
    let near = first - step * PAST..first + step * (TURN + PAST) + tall;
    let mut stack = Stack { entries: Vec::new(), top: pad, gap, marked: None, near, ahead: step * AHEAD, passed: 0.0 };
    let sections: [(&str, &'static str, &'static Icon, Route); 5] = [
        ("home-link", "Home", &HOME, Route::Home),
        ("songs-link", "Songs", &STAR, Route::Songs),
        ("albums-link", "Albums", &ALBUMS, Route::Albums),
        ("artists-link", "Artists", &ARTISTS, Route::Artists),
        ("stats-link", "Stats", &STATS, Route::Stats),
    ];
    // Its picture stands over the middle of the covers, and its name over their names.
    let link = |key: &'static str, name: &'static str, glyph: &'static Icon, selected: bool, jumps: bool| {
        let color = if selected { accent() } else { WHITE.alpha(0.65) };
        let mark = icon(glyph, s.px(18.0)).color(color);
        let mark = el().size(s.px(THUMB), section_height).center().child(if jumps { app.sheds.jumping(mark) } else { mark });
        let link = row()
            .key(key)
            .size(inner, section_height)
            .center_y()
            .radius(radius)
            .gap(s.px(WORDS))
            .px(s.px(ROW_PAD))
            .role("button")
            .label(t(name))
            .focusable(true)
            .checked(selected)
            .hover_fill(WHITE.alpha(0.07))
            .child(mark);
        if folded { link.help(t(name)).help_side(Side::Right) } else { link.child(s.label(t(name), 13.0, 600.0, if selected { 1.0 } else { 0.65 })) }
    };
    // Beside YouTube Music's site in Tint's look: the site's own menu, which it goes without there. Spotify's
    // playlists aren't there, or two services would stand in one list.
    let site = !spotify && youtube::dressed(app);
    if site {
        for (key, name, glyph, place) in [
            ("youtube-home", "Home", &HOME, Place::Home),
            ("youtube-explore", "Explore", &EXPLORE, Place::Explore),
            ("youtube-library", "Library", &ALBUMS, Place::Library),
        ] {
            let selected = app.youtube.place == Some(place);
            let item = link(key, name, glyph, selected, false);
            let item = item.on_press(move |app: &mut Tint, tx: &mut Tx| app.send(tx, Intent::YouTube(youtube::Action::Go(place))));
            stack.push(item.press_scale(0.98), section_height, selected);
        }
        if youtube::has_the_bar(app) {
            let item = link("youtube-player", "Now Playing", &PLAY, false, false).on_press(|app: &mut Tint, tx: &mut Tx| app.open_player(tx));
            stack.push(item.press_scale(0.98), section_height, false);
        }
    }
    for (key, name, glyph, route) in sections.into_iter().filter(|_| !site) {
        let selected = spotify && app.nav.section() == &route;
        let item = link(key, name, glyph, selected, route == Route::Songs);
        let item = if route == Route::Songs { leads(item, Library::SONGS) } else { item };
        let item = item.on_press(move |app: &mut Tint| {
            app.nav.show_service(Service::Spotify);
            app.nav.select(route.clone());
        });
        stack.push(item.press_scale(0.98), section_height, selected);
    }
    let library = &app.library;
    let listed = !site && (library.playlists.ready().is_some_and(|all| !all.is_empty()) || library.albums.ready().is_some_and(|all| !all.is_empty()));
    let waits = !site && matches!(library.playlists, Loadable::Loading);
    let lacks = !site && matches!(library.playlists, Loadable::Failed(_));
    // Signed out, or with nothing kept yet, there would be nothing under the library's name.
    let (lead, head) = (s.px(10.0), s.px(36.0));
    stack.push(heading(app, inner, head, listed || waits || lacks).mt(lead), head + lead, false);
    if listed && !folded {
        let tools = s.px(36.0);
        stack.push(looking(app, inner, tools), tools, false);
    }
    if listed {
        let kept = kept(app);
        let none = kept.is_empty();
        let keys = identities("library-playlist", kept.iter().map(|kept| kept.card.uri.as_str()));
        for (kept, key) in kept.into_iter().zip(keys) {
            let marked = spotify && Route::of(&kept.card.uri).is_some_and(|(_, route)| app.nav.section() == &route);
            // The one that is played goes to the top of the list, and is seen to go wherever that is.
            let played = app.player.context.as_deref() == Some(kept.card.uri.as_str());
            if stack.far(s.px(ROW)) && !marked && !played {
                if let Some(art) = kept.card.art.as_ref().filter(|_| stack.soon(s.px(ROW))) {
                    app.art.ready(art, s.px(THUMB));
                }
                stack.pass(s.px(ROW));
                continue;
            }
            // Keyed by what it is and not by its place: one that moves up the list
            // travels there instead of the rows trading contents.
            let place = el().key(key).size(inner, s.px(ROW)).motion(settle(app, snappy()));
            stack.push(place.child(item(app, &kept, inner, radius, marked)), s.px(ROW), marked);
        }
        stack.fill();
        if none {
            stack.entries.push(s.label(t("Nothing found"), 12.5, 400.0, TERTIARY).key("library-none").px(s.px(ROW_PAD + 6.0)).py(s.px(8.0)));
        }
    }
    if lacks && folded {
        let again = icon_button(app, "playlists-again", "Try again", &ALERT, false).on_press(|app: &mut Tint, tx: &mut Tx| app.send(tx, Intent::LoadLibrary));
        stack.entries.push(row().key("library-again").w(inner).justify_center().child(again.help_side(Side::Right)));
    } else if let Loadable::Failed(message) = &library.playlists
        && lacks
    {
        stack.entries.push(s.label(relay(message), 12.0, 400.0, TERTIARY).key("playlists-failed").px(s.px(ROW_PAD + 6.0)).wrap());
        // Home has the same button when nothing at all came.
        if !matches!(library.home, Loadable::Failed(_)) {
            let again = retry(app, "playlists-again", Intent::LoadLibrary);
            stack.entries.push(row().key("library-again").px(s.px(ROW_PAD + 6.0)).mt(s.px(6.0)).child(again));
        }
    }
    if waits {
        for index in 0..6 {
            let line = row().key(format!("library-ghost-{index}")).size(inner, s.px(ROW)).center_y().gap(s.px(WORDS)).px(s.px(ROW_PAD));
            let words = || col().gap(s.px(8.0)).child(ghost(s.px(120.0), s.px(10.0), s.px(5.0))).child(ghost(s.px(80.0), s.px(8.0), s.px(4.0)));
            let line = line.child(ghost(s.px(THUMB), s.px(THUMB), s.px(6.0)));
            stack.entries.push(if folded { line } else { line.child(words()) });
        }
    }
    let mut list = col().px(pad).pt(pad - brim).pb(pad).gap(gap);
    if let Some((top, tall)) = stack.marked {
        // First, so the entries are drawn on it.
        let plate = el().key("library-selection").absolute(pad, top - brim).size(inner, tall).radius(radius).fill(accent().mix(WHITE, 0.4).alpha(0.19));
        list = list.child(plate.motion(settle(app, snappy())));
    }
    let list = col()
        .key("sidebar")
        .size(width, tall)
        .mt(brim)
        .scroll(ScrollSpec::default())
        // Come back to from the player, it is where it was left, as the page beside it is.
        .on_mount(|app: &mut Tint, tx: &mut Tx| {
            if app.browse.sidebar > 0.0 {
                tx.scroll_to_instant("sidebar", 0.0, app.browse.sidebar);
            }
            tx.live_only();
        })
        .on_scroll_offset_state(move |app: &mut Tint, at: ScrollPos, tx: &mut Tx| {
            let before = std::mem::replace(&mut app.browse.sidebar, at.offset[1]);
            if leads_with(before, step) == leads_with(at.offset[1], step) {
                tx.live_only();
            }
        })
        .child(list.children(stack.entries));
    let services = col()
        .key("services")
        .px(pad)
        .py(s.px(8.0))
        .gap(1.0)
        .child(service(app, Service::Spotify, inner, radius))
        .child(service(app, Service::YouTubeMusic, inner, radius));
    s.uncut().size(width, height).child(list).child(el().h(1.0).w_full().fill(WHITE.alpha(0.075))).children(update).child(services)
}

/// A round button with only a glyph on it. `on` says that what it stands for is.
pub(super) fn icon_button(app: &Tint, key: &'static str, name: &'static str, glyph: &'static Icon, on: bool) -> El {
    let s = app.scale();
    // No smaller than a hand can hit, however small all else is drawn.
    let side = s.px(28.0).max(24.0);
    let mark = icon(glyph, s.px(16.0)).color(if on { accent() } else { WHITE.alpha(0.65) });
    let button = el().key(key).size(side, side).radius(side / 2.0).center().role("button").label(t(name)).help(t(name)).focusable(true);
    button.hover_fill(WHITE.alpha(0.08)).child(mark).press_scale(0.93)
}

/// Over the list: what folds the sidebar, whose edge it is, the library's name, and what makes a playlist. Without a
/// library, as beside YouTube Music's site, the first of them is all there is.
fn heading(app: &Tint, width: f32, height: f32, library: bool) -> El {
    let s = app.scale();
    let folded = app.settings.sidebar_folded;
    let (says, glyph) = if folded { ("Open the sidebar", &UNFOLD) } else { ("Fold the sidebar", &FOLD) };
    let fold = icon_button(app, "sidebar-fold", says, glyph, false).help_side(Side::Right).on_press(|app: &mut Tint| {
        app.settings.sidebar_folded = !app.settings.sidebar_folded;
        app.browse.shelf.field = None;
    });
    let line = row().key("library-title").size(width, height).center_y().px(s.px(ROW_PAD)).gap(s.px(WORDS));
    let line = line.child(el().size(s.px(THUMB), height).center().child(fold));
    if folded || !library {
        return line;
    }
    let line = line.child(s.label(t("Your Library"), 13.5, 700.0, 0.94).role("heading").shrink().min_w(0.0).truncate()).child(spacer());
    // Only an account that has answered can have one made in it.
    if app.library.playlists.ready().is_none() {
        return line;
    }
    line.child(icon_button(app, "library-new", "New playlist", &PLUS, false).on_press(|app: &mut Tint, tx: &mut Tx| types(app, tx, Field::Name)))
}

/// Opens the line over the list to type in.
fn types(app: &mut Tint, tx: &mut Tx, field: Field) {
    (app.browse.shelf.field, app.browse.shelf.text) = (Some(field), TextEdit::default());
    tx.focus(if field == Field::Find { "library-find" } else { "library-name" }, false);
}

/// Puts that away again, with what was typed. A button on it that had the keyboard hands it back to the one that opened
/// it: left to itself it went on to a row of the list, and the next Return opened that.
fn typed(app: &mut Tint, tx: &mut Tx) {
    if tx.focus_visible() {
        tx.focus(if app.browse.shelf.field == Some(Field::Find) { "library-search" } else { "library-new" }, true);
    }
    (app.browse.shelf.field, app.browse.shelf.text) = (None, TextEdit::default());
}

/// Escape does so too, once there are no words left for it to take back.
fn escapes(app: &mut Tint, event: &KeyEvent, tx: &mut Tx) -> bool {
    let shelf = &app.browse.shelf;
    let over = shelf.field == Some(Field::Name) || shelf.text.text.is_empty();
    let leaves = over && event.key == Key::Escape && !shelf.text.is_composing();
    if leaves {
        typed(app, tx);
    }
    leaves
}

fn names(app: &mut Tint, tx: &mut Tx) {
    let name = app.browse.shelf.text.text.trim().to_owned();
    typed(app, tx);
    app.send(tx, Intent::Library(Action::Create { name, song: None }));
}

/// Under that: what the list is narrowed down to, looked through for and sorted by. What is typed takes the whole line.
fn looking(app: &Tint, width: f32, height: f32) -> El {
    let s = app.scale();
    let shelf = &app.browse.shelf;
    let line = row().key("library-tools").size(width, height).center_y().px(s.px(ROW_PAD)).gap(s.px(4.0));
    let close = || icon_button(app, "library-close", "Close", &CLOSE, false).on_press(|app: &mut Tint, tx: &mut Tx| typed(app, tx));
    match shelf.field {
        Some(Field::Find) => {
            let room = width - s.px(ROW_PAD) * 2.0 - s.px(28.0) - s.px(4.0);
            let find = form::finder(
                app,
                "library-find",
                t("Find in Your Library"),
                &shelf.text,
                room,
                |app: &mut Tint| &mut app.browse.shelf.text,
                |_: &mut Tint, _: &mut Tx| {},
                |_: &mut Tint, tx: &mut Tx| tx.blur(),
            );
            return line.on_key_preview(escapes).child(find).child(close());
        }
        Some(Field::Name) => {
            let name = form::field(app, "library-name", "Name of the playlist", false, |app| &mut app.browse.shelf.text, &shelf.text, names);
            let make = icon_button(app, "library-make", "Create", &CHECK, true).on_press(names);
            return line.on_key_preview(escapes).child(name).child(make).child(close());
        }
        None => {}
    }
    let library = &app.library;
    let both = [library.playlists.ready(), library.albums.ready()].iter().all(|all| all.is_some_and(|all| !all.is_empty()));
    // Said with whose they are: the page of saved albums is called the same.
    let chip = |key: &'static str, name: &'static str, only: Only| {
        let on = shelf.only == Some(only);
        let chip = row().key(key).h(s.px(26.0).max(24.0)).px(s.px(10.0)).center_y().radius(s.px(13.0)).role("button").label(format!("{}: {}", t("Your Library"), t(name))).focusable(true).checked(on);
        let chip = if on { chip.fill(accent().mix(WHITE, 0.4).alpha(0.24)) } else { chip.fill(choice()).hover_fill(WHITE.alpha(0.13)) };
        chip.press_scale(0.96).child(s.label(t(name), 11.5, 600.0, if on { 1.0 } else { 0.78 })).on_press(move |app: &mut Tint, tx: &mut Tx| {
            app.browse.shelf.only = (!on).then_some(only);
            tx.scroll_into_view("library-tools");
        })
    };
    // With only one kind there is nothing to choose between, unless the other went while it was chosen.
    let chips = [chip("library-playlists", "Playlists", Only::Playlists), chip("library-albums", "Albums", Only::Albums)];
    let line = if both || shelf.only.is_some() { line.children(chips) } else { line };
    let by = app.settings.shelving;
    let sort = icon_button(app, "library-sort", "Sort by", &SORT, by != Shelving::Recents).on_press(|app: &mut Tint, tx: &mut Tx| {
        let orders = Shelving::ALL.iter().map(|by| (by.label(), t(by.label())));
        tx.popup_menu(PopupMenu::picker(orders, app.settings.shelving.label()), "library-sort", |app: &mut Tint, picked: Option<&str>, _: &mut Tx| {
            if let Some(by) = Shelving::ALL.iter().find(|by| picked == Some(by.label())) {
                app.settings.shelving = *by;
            }
        });
    });
    let sort = sort.label(format!("{}: {}", t("Sort by"), t(by.label())));
    let find = icon_button(app, "library-search", "Find in Your Library", &SEARCH, false).on_press(|app: &mut Tint, tx: &mut Tx| types(app, tx, Field::Find));
    line.child(spacer()).child(find).child(sort)
}

/// The row of a playlist or an album. `open` is the one whose page is showing.
fn item(app: &Tint, kept: &Kept, width: f32, radius: f32, open: bool) -> El {
    let s = app.scale();
    let folded = app.settings.sidebar_folded;
    let (card, source) = (kept.card, kept.key.clone());
    let (side, gap, pad, button) = (s.px(THUMB), s.px(WORDS), s.px(ROW_PAD), s.px(28.0).max(24.0));
    // The row keeps a cover while its own has flown to the page's heading: a twin
    // with no part in the flight takes its place at once.
    let showing = if app.nav.service() == Service::Spotify { app.nav.current().uri(Service::Spotify) } else { None };
    let flown = showing.as_deref() == Some(card.uri.as_str()) && app.browse.origin(&card.uri) == Some(&source);
    let thumb = picture(app, card.art.as_ref(), &card.uri, side, s.px(6.0));
    let thumb = if flown {
        thumb.key(format!("library-side-twin-{source}")).transition(Transition::none())
    } else {
        flying(app, thumb.key(format!("library-side-cover-{source}")), flight(&source, &card.uri))
    };
    // What the song on the player comes from is lit, as its row is on the page. At its end stand
    // bars that move with the music, and under the pointer the button that pauses it or goes on.
    let playing = app.player.context.as_deref() == Some(card.uri.as_str());
    let plays = app.player.plays_from(&card.uri);
    let kind = t(if kept.album { "Album" } else { "Playlist" });
    let about = card.subtitle.as_deref().filter(|by| !by.is_empty()).map_or_else(|| kind.to_owned(), |by| format!("{kind} • {by}"));
    let mut item = row()
        .key(source.clone())
        .size(width, s.px(ROW))
        .radius(radius)
        .center_y()
        .gap(gap)
        .px(pad)
        .role("button")
        .label(format!("{}, {about}", card.title))
        .focusable(true)
        .checked(open)
        .group_fill(WHITE.alpha(0.07))
        // Swapped whole when the list is reordered: what moves is the place it is kept in.
        .transition(Transition::none())
        .mount_whole()
        .children(gleam::ribs(app, card.art.as_ref(), &card.uri, Cast::side(s, pad, side), radius))
        .child(thumb);
    if folded {
        item = item.help(format!("{}\n{about}", card.title)).help_side(Side::Right);
    } else {
        let room = width - pad * 2.0 - side - gap - if plays.is_some() { button } else { 0.0 };
        let title = s.line(&card.title, 13.0, if open || playing { 600.0 } else { 500.0 }, if open { 1.0 } else { 0.88 }, room.max(0.0));
        let title = if playing { title.color(accent_ink()) } else { title };
        let pin = kept.pinned.then(|| icon(&PIN, s.px(11.0)).color(accent()));
        let left = if kept.pinned { room - s.px(15.0) } else { room };
        let about = row().gap(s.px(4.0)).center_y().children(pin).child(s.line(&about, 11.5, 400.0, 0.55, left.max(0.0)).key("side-about"));
        item = item.child(col().key("side-names").grow(1.0).shrink().min_w(0.0).gap(s.px(2.0)).child(title).child(about));
        if plays.is_some() {
            item = item.child(el().w(button - gap));
        }
    }
    let (uri, held) = (card.uri.clone(), format!("{source}-play"));
    let item = item
        .on_press({
            let uri = uri.clone();
            move |app: &mut Tint| {
                app.browse.opened(&uri, &source);
                app.nav.select_uri(&uri);
            }
        })
        .on_secondary_press({
            let uri = uri.clone();
            move |app: &mut Tint, press, tx: &mut Tx| answers(app, tx, &uri, press)
        });
    let item = if app.library.editable.contains(&card.uri) { receiving(app, item, uri, width, radius) } else { item };
    // In a group whether or not it plays, so that the row stays the same one when it begins to.
    let item = el().size(width, s.px(ROW)).hover_group().child(leads(item, &card.uri).press_scale(0.98));
    let Some(plays) = plays else { return item };
    if folded {
        // On the cover, for there is nowhere else: darker, so that they are seen on a pale one.
        let bars = || visualizer::sounding(s.px(16.0), accent_hex());
        let veil = el().key(format!("{held}-bars")).absolute(pad, (s.px(ROW) - side) / 2.0).size(side, side).radius(s.px(6.0)).center().inert();
        return if plays { item.child(veil.fill(BLACK.alpha(0.5)).child(bars())) } else { item };
    }
    let place = || el().absolute(width - pad - button, (s.px(ROW) - button) / 2.0).size(button, button).center();
    let (glyph, says) = if plays { (&PAUSE, "Pause %@") } else { (&PLAY, "Play %@") };
    let press = place()
        .key(held.clone())
        .radius(button / 2.0)
        .hover_fill(WHITE.alpha(0.12))
        .role("button")
        .label(fill(says, &[&card.title]))
        .group_opacity(0.0, 1.0)
        .on_press(|app: &mut Tint, tx: &mut Tx| app.send(tx, Intent::Transport(Command::TogglePlayPause)))
        .child(s.symbol(glyph, 14.0, 0.95));
    let bars = plays.then(|| place().key(format!("{held}-bars")).inert().group_opacity(1.0, 0.0).child(visualizer::sounding(s.px(14.0), accent_hex())));
    item.children(bars).child(press.press_scale(0.92))
}

/// `item` taking the songs that are dropped on it.
fn receiving(app: &Tint, item: El, uri: String, width: f32, radius: f32) -> El {
    let s = app.scale();
    let held = matches!(&app.browse.landing, Some(Landing::Playlist(place)) if place == &uri);
    let dropped = app.answered.as_ref().is_some_and(|answer| !answer.over && answer.key == uri);
    let item = if held || dropped {
        let ring = el().key(format!("drop-{uri}")).absolute(0.0, 0.0).size(width, s.px(ROW)).radius(radius)
            .fill(accent().alpha(0.18)).border(1.5, accent()).inert().transition(Transition::none());
        let fade = Curve::tween(if app.still.get() { 0.1 } else { 0.18 }, Easing::EASE_OUT);
        item.child(if held { ring.opacity_motion(Spring::NONE) } else { ring.opacity(0.0).opacity_motion(fade) })
    } else {
        item
    };
    let entered = |app: &mut Tint, place: &str, inside| {
        if inside && app.answered.as_ref().is_some_and(|answer| answer.key == place) {
            app.answered = None;
        }
        app.browse.held(Landing::Playlist(place.to_owned()), inside)
    };
    let (own, here, over, text) = (uri.clone(), uri.clone(), uri.clone(), uri.clone());
    item.accepts_payload(move |_: &Tint, load| load.downcast_ref::<Carried>().is_some_and(|carried| carried.from.0 != own))
        .on_payload_hover(move |app: &mut Tint, hover, tx: &mut Tx| {
            if !entered(app, &here, hover.over()) {
                tx.live_only();
            }
        })
        .on_payload_drop_as(move |app: &mut Tint, carried: &Carried, _, tx: &mut Tx| {
            app.answer(tx, &uri);
            app.send(tx, Intent::Library(Action::Add { playlist: uri.clone(), song: carried.song.clone() }));
        })
        // Links to songs, from the browser or from Spotify's own app.
        .on_drop_hover(move |app: &mut Tint, inside, _: &mut Tx| {
            entered(app, &over, inside);
        })
        .on_drop_text(move |app: &mut Tint, dropped, tx: &mut Tx| {
            app.browse.landing = None;
            app.answer(tx, &text);
            app.send(tx, Intent::Library(Action::AddLinks { playlist: text.clone(), text: dropped.to_owned() }));
        })
}

/// One of the two services, and who is signed in there.
fn service(app: &Tint, target: Service, width: f32, radius: f32) -> El {
    let s = app.scale();
    let active = app.nav.service() == target;
    let folded = app.settings.sidebar_folded;
    let portrait = s.px(28.0);
    let command = if cfg!(target_os = "macos") { "⌘" } else { "Ctrl+" };
    let profile = app.library.profile.as_ref();
    let (key, name, about, photo, hint) = match target {
        Service::Spotify => {
            // Orange while the library can't be read; its own colour says all is well.
            let well = matches!(app.library.account, None | Some(Account::Connected));
            let light = el().key("account-light").size(7.0, 7.0).absolute(portrait - 7.0, portrait - 7.0).radius(4.0);
            let light = light.fill(if well { accent() } else { Color::srgb(TROUBLE) });
            let photo = cover(app, profile.and_then(|profile| profile.art.as_ref()), portrait, portrait / 2.0).child(light);
            // Whose it is takes a moment to hear at each start, and isn't heard at all while
            // Spotify refuses or can't be reached. They are signed in all the same.
            let who = match (profile, &app.library.account) {
                (Some(profile), _) => profile.name.as_str(),
                (None, Some(Account::Connected)) => t("Connected"),
                // It is being found out. The line keeps its place for the moment it takes.
                (None, Some(Account::Restoring)) => "\u{a0}",
                (None, Some(Account::SignedOut(_) | Account::Authorizing) | None) => t("Not signed in"),
            };
            let who = who.to_owned();
            ("service-spotify", "Spotify", who, photo, format!("{command}1"))
        }
        Service::YouTubeMusic => {
            let photo = el().size(portrait, portrait).center().radius(portrait / 2.0).fill(WHITE.alpha(0.08)).child(s.symbol(&PLAY, 14.0, 0.64));
            ("service-youtube", "YouTube Music", t("Web player").to_owned(), photo, format!("{command}2"))
        }
    };
    let words = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .child(s.label(name, 12.5, 600.0, if active { 1.0 } else { 0.65 }))
        .child(s.label(about, 11.0, 400.0, 0.52).truncate());
    let has_menu = match target {
        Service::Spotify => matches!(app.library.account, None | Some(Account::Connected)),
        Service::YouTubeMusic => app.youtube.opened(),
    };
    let menu = move |app: &Tint, tx: &mut Tx, at: rune::PopupAnchor| if target == Service::Spotify { account(tx, at) } else { youtube::menu(app, tx, at) };
    // Under the pointer the keys give way to the account's menu.
    let hint = s.label(hint, 11.0, 500.0, 0.55);
    let hint = if has_menu { hint.group_opacity(1.0, 0.0) } else { hint };
    let item = row()
        .key(key)
        .size(width, s.px(38.0))
        .center_y()
        .gap(s.px((THUMB - 28.0) / 2.0 + WORDS))
        .radius(radius)
        .px(s.px(ROW_PAD + (THUMB - 28.0) / 2.0))
        .fill(if active { WHITE.alpha(0.1) } else { Color::TRANSPARENT })
        .role("button")
        .label(name)
        .focusable(true)
        .checked(active)
        .hover_fill(WHITE.alpha(if active { 0.13 } else { 0.07 }))
        .on_press(move |app: &mut Tint| app.nav.show_service(target))
        .child(photo);
    let item = if folded { item.help(name).help_side(Side::Right) } else { item.child(words).child(hint) };
    let item = if has_menu { item.on_secondary_press(move |app: &mut Tint, press, tx: &mut Tx| menu(app, tx, press.into())) } else { item };
    let button = (has_menu && !folded).then(|| {
        let side = s.px(24.0);
        let dots = if target == Service::Spotify { "account-menu" } else { "youtube-menu" };
        el()
            .key(dots)
            .absolute(width - side - s.px(8.0), s.px(7.0))
            .size(side, side)
            .radius(side / 2.0)
            .center()
            .role("button")
            .label(t("Account"))
            .hover_fill(WHITE.alpha(0.12))
            .group_opacity(0.0, 1.0)
            .on_press(move |app: &mut Tint, tx: &mut Tx| menu(app, tx, dots.into()))
            .child(s.symbol(&MORE, 15.0, 0.85))
    });
    // Around it with a button or without, or it would be another one as that comes.
    el().size(width, s.px(38.0)).hover_group().child(item.press_scale(0.98)).children(button)
}

/// What can be done about the account as a whole.
fn account(tx: &mut Tx, at: impl Into<rune::PopupAnchor>) {
    let menu = PopupMenu::new()
        .item(PopupItem::new("reload", t("Reload Library")))
        .separator()
        .item(PopupItem::new("leave", t("Disconnect Library")))
        .item(PopupItem::new("out", t("Log Out of Spotify")).destructive(true));
    tx.popup_menu(menu, at, |app: &mut Tint, picked: Option<&str>, tx: &mut Tx| match picked {
        Some("reload") => app.send(tx, Intent::LoadLibrary),
        Some("leave") => app.send(tx, Intent::DisconnectAccount),
        Some("out") => app.send(tx, Intent::LogOut),
        _ => {}
    });
}
