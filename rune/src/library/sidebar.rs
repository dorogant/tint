//! The sidebar (`SidebarView` on the Mac): the library's sections, the playlists
//! that are pinned, every playlist with the one played last on top, and the two
//! services. A song dragged onto a playlist of the listener's own is added to it.

use super::song::Carried;
use super::{Action, Landing, answers, flight, flying, ghost, identities, picture, pressed, retry, settle};
use crate::app::{Intent, Tint};
use crate::components::cover;
use crate::icons::{ALBUMS, HOME, MIX, MORE, MUSIC, PIN, PLAY, STAR, STATS, WAVES};
use crate::model::{Account, Card, Loadable};
use crate::navigation::{Route, Service};
use crate::theme::{TERTIARY, TROUBLE, WHITE, accent, snappy};
use crate::transport::Playback;
use crate::words::{relay, t};
use rune::{Color, El, Icon, PopupItem, PopupMenu, ScrollSpec, Transition, Tx, col, el, icon, row};

/// The sidebar's width in Compact points.
pub(super) const WIDTH: f32 = 240.0;

/// A playlist's row in Compact points.
const PLAYLIST: f32 = 36.0;

/// What is stacked in the list, with how far down the next thing goes. The
/// selection is one plate that travels between the entries, so it is placed by
/// arithmetic rather than being the ground of the entry it marks.
struct Stack {
    entries: Vec<El>,
    top: f32,
    gap: f32,
    marked: Option<(f32, f32)>,
}

impl Stack {
    fn push(&mut self, entry: El, height: f32, marked: bool) {
        if marked {
            self.marked = Some((self.top, height));
        }
        self.entries.push(entry);
        self.top += height + self.gap;
    }
}

pub(super) fn sidebar(app: &Tint, height: f32, under: f32) -> El {
    let s = app.scale();
    let width = s.px(WIDTH);
    let (pad, gap) = (s.px(8.0), s.px(2.0));
    let inner = width - pad * 2.0;
    let radius = s.px(10.0);
    let spotify = app.nav.service() == Service::Spotify;
    let services_height = s.px(94.0);
    let section_height = s.px(32.0);
    let mut stack = Stack { entries: Vec::new(), top: pad, gap, marked: None };
    let sections: [(&str, &'static str, &'static Icon, Route); 5] = [
        ("home-link", "Home", &HOME, Route::Home),
        ("songs-link", "Songs", &STAR, Route::Songs),
        ("albums-link", "Albums", &ALBUMS, Route::Albums),
        ("mix-link", "Mix", &MIX, Route::Mix),
        ("stats-link", "Stats", &STATS, Route::Stats),
    ];
    for (key, name, glyph, route) in sections {
        let selected = spotify && app.nav.section() == &route;
        let color = if selected { accent() } else { WHITE.alpha(0.65) };
        let item = row()
            .key(key)
            .size(inner, section_height)
            .center_y()
            .radius(radius)
            .gap(s.px(12.0))
            .px(s.px(10.0))
            .role("button")
            .label(t(name))
            .focusable(true)
            .checked(selected)
            .hover_fill(WHITE.alpha(0.07))
            .on_press(move |app: &mut Tint| {
                app.nav.show_service(Service::Spotify);
                app.nav.select(route.clone());
            })
            .child(icon(glyph, s.px(18.0)).color(color))
            .child(s.label(t(name), 13.0, 600.0, if selected { 1.0 } else { 0.65 }));
        stack.push(pressed(app, item, 0.98), section_height, selected);
    }
    let all = app.library.playlists.ready().map_or(&[][..], Vec::as_slice);
    let pinned: Vec<&Card> = app.library.pinned.iter().filter_map(|uri| all.iter().find(|card| &card.uri == uri)).collect();
    // The caption, and the playlists under it, each keyed by where it stands there.
    let group = |stack: &mut Stack, glyph: &'static Icon, title: &str, prefix: &'static str, playlists: &[&Card]| {
        let (title_height, lead) = (s.px(24.0), s.px(12.0));
        let title = row()
            .key(format!("{prefix}-title"))
            .h(title_height)
            .mt(lead)
            .px(s.px(10.0))
            .gap(s.px(15.0))
            .center_y()
            .child(s.symbol(glyph, 15.0, 0.42))
            .child(s.label(t(title).to_uppercase(), 10.5, 700.0, 0.46));
        stack.push(title, title_height + lead, false);
        let kept = identities(&format!("library-{prefix}"), playlists.iter().map(|playlist| playlist.uri.as_str()));
        for (index, (card, kept)) in playlists.iter().zip(kept).enumerate() {
            // One that is pinned is in both lists; the plate is on the pinned one.
            let open = spotify && Route::of(&card.uri).is_some_and(|(_, route)| app.nav.section() == &route);
            let marked = open && (prefix == "pinned" || !app.library.pinned.contains(&card.uri));
            // Keyed by the playlist and not its place: one that moves up the list
            // travels there instead of the rows trading contents.
            let place = el().key(kept).size(inner, s.px(PLAYLIST)).motion(settle(app, snappy()));
            stack.push(place.child(playlist(app, card, format!("{prefix}-{index}"), inner, radius, marked)), s.px(PLAYLIST), marked);
        }
    };
    if !pinned.is_empty() {
        group(&mut stack, &PIN, "Pinned Playlists", "pinned", &pinned);
    }
    // Signed out, or with no playlist yet, there would be nothing under it.
    if !all.is_empty() || matches!(app.library.playlists, Loadable::Loading | Loadable::Failed(_)) {
        group(&mut stack, &MUSIC, "All Playlists", "playlist", &all.iter().collect::<Vec<_>>());
    }
    match &app.library.playlists {
        Loadable::Failed(message) => {
            stack.entries.push(s.label(relay(message), 12.0, 400.0, TERTIARY).key("playlists-failed").px(s.px(10.0)).wrap());
            // Home has the same button when nothing at all came.
            if !matches!(app.library.home, Loadable::Failed(_)) {
                stack.entries.push(row().px(s.px(10.0)).mt(s.px(6.0)).child(retry(app, "playlists-again", Intent::LoadLibrary)));
            }
        }
        Loadable::Loading => {
            for index in 0..6 {
                let line = row().key(format!("library-ghost-{index}")).size(inner, s.px(PLAYLIST)).center_y().gap(s.px(8.0)).px(s.px(4.0));
                stack.entries.push(line.child(ghost(s.px(28.0), s.px(28.0), s.px(6.0))).child(ghost(s.px(110.0), s.px(10.0), s.px(5.0))));
            }
        }
        // Signed out there is nothing to wait for.
        Loadable::Idle | Loadable::Ready(_) => {}
    }
    // It scrolls under a line as far below the panel's edge as the round corner reaches down where its
    // rows begin: nothing cuts it to that corner (`Scale::uncut`).
    let brim = s.px(3.0);
    let mut list = col().px(pad).pt(pad - brim).pb(pad).gap(gap);
    if let Some((top, tall)) = stack.marked {
        // First, so the entries are drawn on it.
        let plate = el().key("library-selection").absolute(pad, top - brim).size(inner, tall).radius(radius).fill(accent().mix(WHITE, 0.4).alpha(0.19));
        list = list.child(plate.motion(settle(app, snappy())));
    }
    let list = list.children(stack.entries);
    let (update, update_height) = crate::updates::offered(app, width);
    // The list stops above the service switch, which stands clear of the bar.
    let tall = height - services_height - update_height - under - brim;
    let list = col().key("sidebar").size(width, tall).mt(brim).scroll(ScrollSpec::default()).child(list);
    let services = col()
        .px(pad)
        .py(pad)
        .gap(1.0)
        .child(service(app, Service::Spotify, inner, radius))
        .child(service(app, Service::YouTubeMusic, inner, radius));
    s.uncut().size(width, height).child(list).child(el().h(1.0).w_full().fill(WHITE.alpha(0.075))).children(update).child(services)
}

/// A playlist's row, keyed `source`. `open` is the one whose page is showing.
fn playlist(app: &Tint, card: &Card, source: String, width: f32, radius: f32, open: bool) -> El {
    let s = app.scale();
    // The row keeps a cover while its own has flown to the page's heading: a twin
    // with no part in the flight takes its place at once.
    let showing = if app.nav.service() == Service::Spotify { app.nav.current().uri(Service::Spotify) } else { None };
    let flown = showing.as_deref() == Some(card.uri.as_str()) && app.browse.origin(&card.uri) == Some(&source);
    let thumb = picture(app, card.art.as_ref(), &card.uri, s.px(28.0), s.px(6.0));
    let thumb = if flown {
        thumb.key(format!("library-side-twin-{source}")).transition(Transition::none())
    } else {
        flying(app, thumb.key(format!("library-side-cover-{source}")), flight(&source, &card.uri))
    };
    // What the song on the player comes from is lit, as its row is on the page.
    let playing = app.player.context.as_deref() == Some(card.uri.as_str());
    let title = s.label(&card.title, 12.5, if open { 600.0 } else { 400.0 }, if open { 1.0 } else { 0.7 }).grow(1.0).shrink().min_w(0.0).truncate();
    let mut item = row()
        .key(source.clone())
        .size(width, s.px(PLAYLIST))
        .radius(radius)
        .center_y()
        .gap(s.px(8.0))
        .px(s.px(4.0))
        .role("button")
        .label(card.title.clone())
        .focusable(true)
        .checked(open)
        .hover_fill(WHITE.alpha(0.07))
        // Swapped whole when the list is reordered: what moves is the place it is kept in.
        .transition(Transition::none())
        .child(thumb)
        .child(if playing { title.color(accent()) } else { title });
    if playing && app.player.transport.playback == Playback::Playing {
        item = item.child(icon(&WAVES, s.px(13.0)).color(accent()).mr(s.px(6.0)));
    }
    let uri = card.uri.clone();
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
    pressed(app, item, 0.98)
}

/// `item` taking the songs that are dropped on it.
fn receiving(app: &Tint, item: El, uri: String, width: f32, radius: f32) -> El {
    let s = app.scale();
    let here = Landing::Playlist(uri.clone());
    let item = if app.browse.landing.as_ref() == Some(&here) {
        let ring = el().absolute(0.0, 0.0).size(width, s.px(PLAYLIST)).radius(radius).fill(accent().alpha(0.18)).border(1.5, accent());
        item.child(ring)
    } else {
        item
    };
    let (own, over, text) = (uri.clone(), here.clone(), uri.clone());
    item.accepts_payload(move |_: &Tint, load| load.downcast_ref::<Carried>().is_some_and(|carried| carried.from.0 != own))
        .on_payload_hover(move |app: &mut Tint, hover, tx: &mut Tx| {
            if !app.browse.held(here.clone(), hover.over()) {
                tx.live_only();
            }
        })
        .on_payload_drop_as(move |app: &mut Tint, carried: &Carried, _, tx: &mut Tx| {
            app.send(tx, Intent::Library(Action::Add { playlist: uri.clone(), song: carried.song.clone() }));
        })
        // Links to songs, from the browser or from Spotify's own app.
        .on_drop_hover(move |app: &mut Tint, inside, _: &mut Tx| {
            app.browse.held(over.clone(), inside);
        })
        .on_drop_text(move |app: &mut Tint, dropped, tx: &mut Tx| {
            app.browse.landing = None;
            app.send(tx, Intent::Library(Action::AddLinks { playlist: text.clone(), text: dropped.to_owned() }));
        })
}

/// One of the two services, and who is signed in there.
fn service(app: &Tint, target: Service, width: f32, radius: f32) -> El {
    let s = app.scale();
    let active = app.nav.service() == target;
    let portrait = s.px(28.0);
    let command = if cfg!(target_os = "macos") { "⌘" } else { "Ctrl+" };
    let profile = app.library.profile.as_ref();
    let (key, name, about, photo, hint) = match target {
        Service::Spotify => {
            // Orange while the library can't be read; its own colour says all is well.
            let well = matches!(app.library.account, None | Some(Account::Connected));
            let dot = el().size(7.0, 7.0).absolute(portrait - 7.0, portrait - 7.0).radius(4.0).fill(if well { accent() } else { Color::srgb(TROUBLE) });
            let photo = cover(app, profile.and_then(|profile| profile.art.as_ref()), portrait, portrait / 2.0).child(dot);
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
    let has_menu = target == Service::Spotify && matches!(app.library.account, None | Some(Account::Connected));
    // Under the pointer the keys give way to the account's menu.
    let hint = s.label(hint, 11.0, 500.0, 0.55);
    let hint = if has_menu { hint.group_opacity(1.0, 0.0) } else { hint };
    let item = row()
        .key(key)
        .size(width, s.px(38.0))
        .center_y()
        .gap(s.px(8.0))
        .radius(radius)
        .px(s.px(5.0))
        .fill(if active { WHITE.alpha(0.1) } else { Color::TRANSPARENT })
        .role("button")
        .label(name)
        .focusable(true)
        .checked(active)
        .hover_fill(WHITE.alpha(if active { 0.13 } else { 0.07 }))
        .on_press(move |app: &mut Tint| app.nav.show_service(target))
        .child(photo)
        .child(words)
        .child(hint.mr(s.px(4.0)));
    if !has_menu {
        return pressed(app, item, 0.98);
    }
    let side = s.px(24.0);
    let dots = el()
        .key("account-menu")
        .absolute(width - side - s.px(5.0), s.px(7.0))
        .size(side, side)
        .radius(side / 2.0)
        .center()
        .role("button")
        .label(t("Account"))
        .hover_fill(WHITE.alpha(0.12))
        .group_opacity(0.0, 1.0)
        .on_press(|_: &mut Tint, tx: &mut Tx| account(tx, "account-menu"))
        .child(s.symbol(&MORE, 15.0, 0.85));
    let item = item.on_secondary_press(|_: &mut Tint, press, tx: &mut Tx| account(tx, press));
    el().size(width, s.px(38.0)).hover_group().child(pressed(app, item, 0.98)).child(dots)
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
