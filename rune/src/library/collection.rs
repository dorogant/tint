//! A playlist, an album, an artist or Liked Songs (`CollectionPages` and
//! `TrackList` on the Mac): a heading over its songs. Only the rows in view are
//! built, so a playlist of thousands costs what a screenful does.
//!
//! The heading is drawn before the songs have loaded, from what the tile or row
//! that opened the page already knew: the cover that was pressed has somewhere
//! to fly to at once, and the songs land under it when they come.

use super::gleam;
use super::order::{Look, Sort};
use super::song::{At, Carried, credits, dots, keep, slip, way};
use super::{Action, Landing, alike, asking, face, failed, flight, flying, ghost, home, known, leads, picture, releases, rename, remark, remark_on, song, title, waiting};
use crate::app::{Intent, State, Tint};
use crate::backdrop::band::RIB;
use crate::backdrop::tiles::Cast;
use crate::components::{coin, cover, swapped, waits};
use crate::form;
use crate::fx;
use crate::icons::{ADD, ALERT, CLOCK, DOWN, LOCK, MUSIC, PAUSE, PENCIL, PIN, PLAY, SAVED, SHUFFLE, SORT};
use crate::model::{ArtId, Collection, CollectionKind, Entry, Library, Loadable, Play};
use crate::motion::{BOUNCE, KICK, answers, replaces};
use crate::navigation::Route;
use crate::theme::{BLACK, WHITE, accent, accent_hex, accent_ink, duration, selection};
use crate::transport::{self, Command, Playback};
use crate::visualizer::sounding as sounding_bars;
use crate::words::{self, fill, t};
use rune::{Align, Color, Curve, Easing, El, GrowthSpec, PopupMenu, TextStyle, Transition, Tx, col, el, icon, row, spacer, text};
use std::rc::Rc;

/// A row's height in Compact points, and an album's: its songs have no covers.
const ROW: f32 = 56.0;
pub(super) const ALBUM_ROW: f32 = 48.0;

/// The air between a song and the album beside it, however long its title is.
const BETWEEN: f32 = 16.0;
/// The sign in a row that keeps its song.
const KEEP: f32 = 15.0;

/// How many of an artist's popular songs the page opens with.
const POPULAR: usize = 5;

/// How far from the end of what has loaded the next songs are asked for, in rows.
const AHEAD: usize = 20;

/// How far past the rows that are built the covers and the ticks are had ready. For each that came after its
/// row was built the whole page was built again: the middle picture of a playlist scrolled by 30 points each
/// took an M3 2.8 ms, and takes it 1.5.
const NEXT: usize = 10;

/// The field that finds a song in the list, in Compact points across.
const FIND: f32 = 240.0;

/// The side of the cover that heads a page, in Compact points, and the least of it a
/// low window leaves: about as tall as the words and the buttons beside it.
const COVER: f32 = 200.0;
const SMALLEST: f32 = 150.0;
/// How much of what shows of a page at once its cover may take. In the smallest window,
/// at the largest size, a whole cover left no room for a single song under it.
const SHARE: f32 = 0.38;
/// What stands beside the cover, its maker's words about it aside, and the height of one
/// line of those. They get the lines that fit, for more would push the songs down.
const BESIDE: f32 = 163.0;
const WRITTEN: f32 = 16.0;

/// How far under the cover its light reaches, in Compact points: past the heading,
/// and gone by the first song.
const BAND: f32 = 100.0;

/// The strength of the small line under the title, which lies on that light.
const ABOUT: f32 = 0.72;

/// The page of the thing at `uri`, of which `tall` points show at once.
pub fn collection(app: &Tint, uri: &str, width: f32, tall: f32) -> El {
    let s = app.scale();
    let art = (tall * SHARE).clamp(s.px(SMALLEST), s.px(COVER)).round();
    let data = app.library.collection(uri);
    let songs = match data {
        Loadable::Ready(collection) => songs(app, collection, uri, width),
        Loadable::Failed(message) if uri == Library::SONGS || known(app, uri).is_some() => {
            col().key("collection-failed").child(remark(app, &ALERT, message, Some(again(app)), width).mt(s.px(24.0)))
        }
        Loadable::Failed(message) => return failed(app, t("Couldn't load this page"), message, again(app)),
        Loadable::Idle | Loadable::Loading => waiting(outline(app, width)),
    };
    // The heading keeps its place in the tree while the songs load under it, so a
    // cover on its way there is not swapped for another when they come.
    let mut page = col().key("library-collection");
    if let Some(band) = band(app, uri) {
        page = page.child(band.h(art + s.px(BAND)));
    }
    let page = page.child(heading(app, uri, data, width, art).key("collection-heading")).children(consent(app, uri, width)).child(songs);
    gleam::lit(app, page, art + s.px(BAND))
}

/// What stands between a press on Follow and the artist being followed: a sign-in from before Tint could do
/// that doesn't let it, and Spotify has to ask the listener once.
fn consent(app: &Tint, uri: &str, width: f32) -> Option<El> {
    let consent = app.library.consent.as_ref().filter(|consent| consent.artist == uri)?;
    let (words, press, back) = if consent.asking {
        ("Finish signing in to Spotify in your browser.", "Open the browser again", "Cancel")
    } else {
        ("Tint needs Spotify's permission once more to change which artists you follow.", "Ask Spotify", "Not now")
    };
    let button = |key: &'static str, name: &str, on: bool| {
        form::push(app, key, name, true, move |app: &mut Tint, tx: &mut Tx| app.send(tx, Intent::Library(Action::Allow(on))))
    };
    let note = remark_on(app, "consent", &LOCK, words, None, width);
    let note = note.child(button("consent-allow", press, true)).child(button("consent-back", back, false));
    Some(note.mt(app.scale().px(24.0)))
}

/// The picture of the thing at `uri`: Some(None) for one that has no picture,
/// None while nobody knows yet.
pub(crate) fn art<'a>(app: &'a State, uri: &str) -> Option<Option<&'a ArtId>> {
    if let Some(id) = super::uploaded(app, uri) {
        return Some(Some(id));
    }
    let loaded = app.library.collection(uri).ready().map(|collection| collection.art.as_ref());
    loaded.or_else(|| known(app, uri).map(|card| card.art.as_ref())).or((uri == Library::SONGS).then_some(None))
}

/// The page's cover once more, behind its heading and as wide as the page: soft,
/// under ribbed glass, running out into the songs. What has no picture has its
/// mesh gradient there. None until there is a cover to show.
fn band(app: &Tint, uri: &str) -> Option<El> {
    let s = app.scale();
    let light = match art(app, uri)? {
        Some(art) => {
            // Behind frosted glass it needs no more pixels than the tile that opened the page has. Where it is seen
            // as it is, it is as wide as the page.
            app.art.get(art, s.px(if app.settings.heading.behind.uncovers() { 320.0 } else { 96.0 }))?;
            fx::band(art)
        }
        None => {
            let (colors, seed) = face(uri);
            fx::band_of(colors, seed)
        }
    };
    // A rib past the page on either side, so the ends of the glass are never seen.
    let rib = s.px(RIB * app.settings.heading.ribs);
    Some(light.key("collection-band").pin(Some(-rib), Some(0.0), Some(-rib), None).a11y_hidden().transition(Transition::opacity()))
}

/// Asks for the page that is open once more.
pub(super) fn again(app: &Tint) -> Intent {
    Intent::Show { service: app.nav.service(), route: app.nav.current().clone() }
}

/// What is under the heading once the page has loaded.
fn songs(app: &Tint, collection: &Collection, uri: &str, width: f32) -> El {
    let s = app.scale();
    let mut page = col().key("collection");
    // A playlist the service won't show, or a list with nothing in it, has no columns to
    // head, and asking again changes neither. One that stopped partway can go on, and so
    // can an artist whose songs didn't come.
    let empty = collection.entries.is_empty();
    let closed = empty && collection.kind == CollectionKind::Playlist;
    let nothing = if collection.kind == CollectionKind::Playlist { "This playlist is empty." } else { "No songs here yet." };
    let note = match &collection.note {
        Some(note) if closed => Some(remark(app, &LOCK, note, None, width)),
        // An artist's songs are asked for by themselves, and the releases stay up meanwhile.
        Some(note) if collection.loading => Some(asking(app, &ALERT, note, width)),
        Some(note) => Some(remark(app, &ALERT, note, Some(again(app)), width)),
        None if empty && collection.releases.is_empty() => Some(remark(app, &MUSIC, nothing, None, width)),
        None => None,
    };
    if let Some(note) = note {
        page = page.child(note.key("collection-note").mt(s.px(24.0)));
    }
    page = match (empty, collection.kind) {
        (true, _) => page,
        (false, CollectionKind::Artist) => page.child(popular(app, collection, uri, width).key("collection-popular")),
        (false, _) => listed(app, page, collection, uri, width),
    };
    if !collection.releases.is_empty() {
        page = page.child(releases::shelf(app, collection, uri, width).key("collection-releases").mt(s.section_gap));
    }
    page.children(alike::shelf(app, uri, width).map(|shelf| shelf.key("collection-alike").mt(s.section_gap)))
}

/// The songs of a playlist, an album or Liked Songs, with what they are looked
/// through by and a caption over each column.
fn listed(app: &Tint, page: El, collection: &Collection, uri: &str, width: f32) -> El {
    let s = app.scale();
    let album = collection.kind == CollectionKind::Album;
    let title_width = title_width(app, width, album);
    let caption = |words: &str| s.label(words, 11.0, 600.0, 0.44);
    let mut columns = row().size(width, s.px(30.0)).mt(s.px(15.0)).center_y().child(caption("#").ml(s.px(10.0)).w(s.px(if album { 30.0 } else { 82.0 })));
    columns = columns.child(caption(t("Title")).w(title_width - s.px(if album { 0.0 } else { 52.0 })));
    if !album {
        columns = columns.child(caption(t("Album")));
    }
    let columns = columns.child(spacer()).child(s.symbol(&CLOCK, 14.0, 0.5).mr(s.px(34.0)));
    // An album is short, and in an order of its own.
    let page = if album {
        page.child(el().key("collection-tools").h(s.px(8.0)))
    } else {
        page.child(tools(app, collection, uri, width).key("collection-tools"))
    };
    let page = page.child(columns.key("collection-columns")).child(el().key("collection-line").w(width).h(1.0).fill(WHITE.alpha(0.08)));
    let look = app.browse.look(uri).filter(|look| !look.is_plain());
    let found = look.and_then(|look| look.rows(collection));
    if let (Some(look), Some(rows)) = (look, &found)
        && rows.is_empty()
    {
        // While the rest loads nobody can say yet that it isn't there.
        let words = if collection.more { t("Looking through the rest of the list…").to_owned() } else { fill("No songs match “%@”.", &[look.find.text.trim()]) };
        let nothing = s.line(&words, 13.0, 400.0, 0.62, width - s.px(10.0)).key("collection-nothing");
        return page.child(nothing.mt(s.px(22.0)).ml(s.px(10.0)));
    }
    page.child(tracks(app, uri, width))
}

/// What an artist is known for, the first few until the rest are asked for.
fn popular(app: &Tint, collection: &Collection, uri: &str, width: f32) -> El {
    let s = app.scale();
    let all = app.browse.look(uri).is_some_and(|look| look.all);
    let count = if all { collection.entries.len() } else { collection.entries.len().min(POPULAR) };
    let title = s.label(t("Popular"), 20.0, 700.0, 0.88).role("heading");
    let header = row().key("popular-header").size(width, s.px(25.0)).center_y().child(title);
    let mut section = col().mt(s.section_gap).gap(s.header_gap).mount_whole().child(header).child(rows(app, uri, width, count));
    if count < collection.entries.len() || collection.more {
        let waits = all && collection.loading;
        let list = uri.to_owned();
        let name = if waits { "Loading…" } else { "Show more" };
        let button = form::push(app, "popular-more", name, !waits, move |app: &mut Tint, tx: &mut Tx| {
            // What is here already is shown first, if there is more of it; the next press asks for more.
            let here = app.library.collection(&list).ready().map_or(0, |collection| collection.entries.len());
            let shown = std::mem::replace(&mut app.browse.look_mut(&list).all, true);
            if shown || here <= POPULAR {
                app.send(tx, more(app, &list));
            }
        });
        section = section.child(row().key("popular-footer").w(width).justify_end().child(button));
    }
    section
}

/// The songs' outline while they load.
fn outline(app: &Tint, width: f32) -> El {
    let s = app.scale();
    let lines = (0..5).fold(col().mt(s.px(50.0)), |lines, _| lines.child(outlined(app, width)));
    col().child(ghost(s.px(FIND), s.px(28.0), s.px(14.0)).mt(s.px(24.0))).child(lines)
}

/// Where a song will be.
pub(crate) fn outlined(app: &Tint, width: f32) -> El {
    let s = app.scale();
    let words = col().gap(s.px(8.0)).child(ghost(s.px(150.0), s.px(10.0), s.px(5.0))).child(ghost(s.px(96.0), s.px(9.0), s.px(4.5)));
    row().size(width, s.px(ROW)).center_y().gap(s.px(12.0)).pl(s.px(40.0)).child(ghost(s.px(40.0), s.px(40.0), s.px(6.0))).child(words)
}

/// What the page at `uri` is, before it has loaded as after.
fn kind_of(uri: &str) -> CollectionKind {
    match Route::of(uri) {
        Some((_, Route::Album(_))) => CollectionKind::Album,
        Some((_, Route::Artist(_))) => CollectionKind::Artist,
        _ if uri == Library::SONGS => CollectionKind::Songs,
        _ => CollectionKind::Playlist,
    }
}

/// The cover, `art` points a side, the title and the buttons. Until the page has loaded, the
/// heading shows what the library already knows of `uri`, and a place for what is on its way.
fn heading(app: &Tint, uri: &str, data: &Loadable<Collection>, width: f32, art: f32) -> El {
    let s = app.scale();
    let loaded = data.ready();
    let card = known(app, uri);
    let kind = loaded.map_or_else(|| kind_of(uri), |collection| collection.kind);
    let shown = self::art(app, uri);
    let picture_of = shown.flatten();
    let radius = if kind == CollectionKind::Artist { art / 2.0 } else { s.px(12.0) };

    // The big cover, the far end of the flight from whatever was pressed to open
    // this page. It stands in light of its own colour, which stays where it is.
    let tint = picture_of.and_then(|art| app.art.palette(art)).filter(|palette| !palette.neutral).map(|palette| Color::srgb(palette.accent));
    // A page nothing is known of yet, opened by a link, has a quiet well for its cover.
    let cover = if shown.is_some() { picture(app, picture_of, uri, art, radius) } else { cover(app, None, art, radius) };
    let mut cover = gleam::glossy(app, cover, picture_of, art, radius).key("library-cover").shadow(8.0, 24.0, BLACK.alpha(0.42));
    // An artist's goes on to the page of all they put out, however this one was opened.
    if let Some(source) = app.browse.origin(uri).or((kind == CollectionKind::Artist).then_some(releases::PORTRAIT)) {
        cover = flying(app, cover, flight(source, uri));
    }
    if kind == CollectionKind::Playlist && loaded.is_some_and(|page| page.owned) {
        cover = cover.child(super::cover_edit::change(app, uri, art, radius));
    }
    let glow = el().absolute(0.0, 0.0).size(art, art).radius(radius).shadow(14.0, 68.0, tint.unwrap_or(BLACK).alpha(0.38));
    let cover = el().size(art, art).child(glow).child(gleam::leaning(app, cover, art));

    let chip = t(match kind {
        CollectionKind::Playlist => "Playlist",
        CollectionKind::Album => loaded.map_or("Album", |collection| collection.release.noun(collection.count())),
        CollectionKind::Songs => "Library",
        CollectionKind::Artist => "Artist",
    });
    let chip = el().h(s.px(20.0)).px(s.px(10.0)).radius(s.px(10.0)).center().self_start().fill(WHITE.alpha(0.1)).child(
        text(chip.to_uppercase()).font(TextStyle::new(s.type_size(10.0), 700.0).tracking(0.8)).color(WHITE.alpha(0.72)),
    );
    let room = width - art - s.px(24.0);
    let title = match title(app, uri) {
        Some(_) if rename::is_open(app, uri) => rename::field(app, room).mt(s.px(12.0)),
        Some(title) => s.headline(title, room, 0.87).mt(s.px(9.0)),
        None => ghost(s.px(280.0), s.px(34.0), s.px(10.0)).mt(s.px(15.0)),
    };
    // Its foot is the cover's, unless a long name needs more room than that.
    let mut words = col().min_h(art).w(room).child(spacer()).child(chip).child(title);
    // What its maker wrote about it, two lines of it at most.
    let written = loaded.map(|collection| collection.about.as_str()).filter(|written| !written.is_empty());
    let lines = ((art - s.px(BESIDE)) / s.px(WRITTEN)).floor().clamp(0.0, 2.0) as usize;
    if let Some(written) = written.filter(|_| lines > 0) {
        words = words.child(s.lines(written, 12.5, 400.0, 0.62, room, lines).key("collection-about").mt(s.px(5.0)).w_full());
    }
    let about = match loaded {
        Some(collection) => about(app, collection, room),
        // Nothing is on its way to a page that failed: only the artists a card names.
        None if matches!(data, Loadable::Failed(_)) => {
            s.line(card.and_then(|card| card.subtitle.as_deref()).unwrap_or_default(), 12.5, 500.0, ABOUT, room)
        }
        None => ghost(s.px(170.0), s.px(10.0), s.px(5.0)).mt(s.px(6.0)),
    };
    let mut about = row().key("collection-facts").mt(s.px(5.0)).w_full().center_y().child(about);
    if let Some(written) = written.filter(|_| lines == 0) {
        about = about.help(written);
    }
    let words = words.child(about).child(buttons(app, uri, kind, loaded).key("collection-buttons"));
    row().gap(s.px(24.0)).child(cover).child(words)
}

/// Whose it is, and how much of it there is, on a line of `width` points.
fn about(app: &Tint, collection: &Collection, width: f32) -> El {
    let s = app.scale();
    let line = |words: &str| s.line(words, 12.5, 500.0, ABOUT, width);
    let count = collection.count();
    let mut parts: Vec<String> = Vec::new();
    match collection.kind {
        CollectionKind::Artist => {
            // The service writes them in small letters; they stand here as a title does.
            let genres = collection.genres.iter().take(3).map(|genre| {
                let mut letters = genre.chars();
                letters.next().map_or_else(String::new, |first| first.to_uppercase().chain(letters).collect())
            });
            return line(&genres.collect::<Vec<_>>().join(" · ")).shrink();
        }
        CollectionKind::Playlist => parts.push(words::apart(&collection.byline).into_owned()),
        CollectionKind::Album => parts.extend(collection.year.clone()),
        CollectionKind::Songs => {}
    }
    if count > 0 || collection.note.is_none() {
        parts.push(words::songs(count as u64));
    }
    // The length of a part of it would be wrong, and creep up as the rest loads.
    if !collection.entries.is_empty() && !collection.more {
        parts.push(words::length((collection.total_ms() / 1000.0) as i64));
    }
    parts.retain(|part| !part.is_empty());
    let rest = parts.join(" · ");
    if collection.artists.is_empty() {
        return line(&rest).shrink();
    }
    // The names are links, and give way to the figures.
    let dot = " · ";
    let room = width - s.wide(dot, 12.5, 500.0) - s.wide(&rest, 12.5, 500.0);
    let names = credits(s, &collection.artists, 600.0, 0.9, room.max(0.0)).shrink().min_w(0.0);
    row().w_full().center_y().child(names).child(line(dot)).child(line(&rest))
}

/// Play, Shuffle and what keeps it: for an album a place among the saved ones, for an artist one among
/// those the listener follows, for a playlist one of its own in the sidebar.
fn buttons(app: &Tint, uri: &str, kind: CollectionKind, loaded: Option<&Collection>) -> El {
    let s = app.scale();
    // A playlist, an album or an artist starts by its address, whether or not its
    // songs are here or Spotify lists them; Liked Songs has none, and is started
    // from its songs. A page that turned out to hold nothing has nothing to start.
    let can_start = match loaded {
        Some(collection) => !collection.entries.is_empty() || (kind == CollectionKind::Playlist && collection.note.is_some()),
        None => kind != CollectionKind::Songs,
    };
    // Play is the one thing to press here: a coin of the trim metal. While this is what plays it is the player's own
    // button, as on Spotify: it pauses, and goes on from there.
    let here = app.player.plays_from(uri);
    let plays = here == Some(true);
    let name = t(if plays { "Pause" } else { "Play" });
    let play = coin(app, if plays { &PAUSE } else { &PLAY }, s.px(48.0), s.px(22.0)).hover_scale(1.05);
    let play = play.key("collection-play").role("button").label(name);
    let play = if here.is_none() && !can_start {
        play.disabled(true).opacity(0.4)
    } else {
        let start = here.is_none().then(|| uri.to_owned());
        play.help(name).focusable(true).press_scale(0.93).on_press(move |app: &mut Tint, tx: &mut Tx| {
            // The wave leaves the button that started the music.
            if start.is_some() || app.player.transport.playback != Playback::Playing {
                app.ripple(tx, "collection-play");
            }
            app.send(tx, match &start {
                Some(uri) => Intent::Play(Play::Context { uri: uri.clone(), shuffled: false }),
                None => Intent::Transport(Command::TogglePlayPause),
            });
        })
    };
    let round = || el().size(s.px(36.0), s.px(36.0)).center().radius(s.px(18.0)).hover_fill(WHITE.alpha(0.09));
    let shuffle = shuffle(app, "collection-shuffle".into(), uri, can_start).ml(s.px(4.0));
    let mut buttons = row().mt(s.px(16.0)).gap(s.px(8.0)).center_y().child(play).child(shuffle);
    // The plus and the tick that keep a song. An album is in one place alone, so the tick takes it out again.
    if let Some(saved) = super::saved(app, uri) {
        let name = t(if saved { "Remove from Library" } else { "Save to Library" });
        let glyph = if saved { icon(&SAVED, s.px(18.0)).color(accent()) } else { s.symbol(&ADD, 18.0, 0.78) };
        let glyph = replaces(if saved { &SAVED } else { &ADD }, answers(app, "collection-save", BOUNCE, glyph));
        let album = uri.to_owned();
        let save = round().key("collection-save").role("button").label(name).help(name).focusable(true).checked(saved).child(glyph);
        buttons = buttons.child(save.press_scale(0.93).on_press(move |app: &mut Tint, tx: &mut Tx| {
            app.answer(tx, "collection-save");
            app.send(tx, Intent::Library(Action::Save { album: album.clone(), saved: !saved }));
        }));
    }
    // An artist is followed in words: a plus beside Shuffle doesn't say what it adds, or to what. Once they are
    // followed there is nothing more to do here, and the button steps back.
    if let Some(followed) = super::followed(app, uri) {
        buttons = buttons.child(follow(app, uri.to_owned(), followed).ml(s.px(4.0)));
    }
    if let Some(pinned) = super::pinned(app, uri).filter(|_| kind == CollectionKind::Playlist) {
        let name = t(if pinned { "Unpin" } else { "Pin to Sidebar" });
        let glyph = icon(&PIN, s.px(18.0)).color(if pinned { accent() } else { WHITE.alpha(0.78) });
        let glyph = answers(app, "collection-pin", BOUNCE, glyph);
        let playlist = uri.to_owned();
        let pin = round().key("collection-pin").role("button").label(name).help(name).focusable(true).checked(pinned).child(glyph);
        buttons = buttons.child(pin.press_scale(0.93).on_press(move |app: &mut Tint, tx: &mut Tx| {
            app.answer(tx, "collection-pin");
            app.send(tx, Intent::Library(Action::Pin { playlist: playlist.clone(), pinned: !pinned }));
        }));
    }
    if let Some(page) = loaded.filter(|page| page.owned && kind == CollectionKind::Playlist) {
        let name = t("Rename");
        let (playlist, title) = (uri.to_owned(), page.title.clone());
        let glyph = icon(&PENCIL, s.px(18.0)).color(WHITE.alpha(0.78));
        let rename = round().key("collection-rename").role("button").label(name).help(name).focusable(true).child(glyph);
        buttons = buttons.child(rename.press_scale(0.93).on_press(move |app: &mut Tint, tx: &mut Tx| rename::open(app, tx, &playlist, &title)));
    }
    buttons
}

/// Shuffle for the whole list at `uri`. While that is what plays, and shuffled, the button is lit as the bar's is and turns
/// it off: with nothing on the page to say so, a shuffle that was asked for here once passed for one that can't be ended.
pub(super) fn shuffle(app: &Tint, key: String, uri: &str, can_start: bool) -> El {
    let s = app.scale();
    let lit = app.player.plays_from(uri).is_some() && app.player.transport.shuffle == Some(true);
    let live = can_start || lit;
    let mark = icon(&SHUFFLE, s.px(18.0)).color(if lit { accent() } else { WHITE.alpha(0.78) });
    let button = transport::face(answers(app, &key, KICK, mark), s.px(36.0), lit, live);
    let button = button.key(key.clone()).role("button").label(t("Shuffle")).checked(lit);
    if !live {
        return button.disabled(true).opacity(0.4);
    }
    let uri = uri.to_owned();
    button.help(t("Shuffle")).focusable(true).on_press(move |app: &mut Tint, tx: &mut Tx| {
        app.answer(tx, &key);
        if lit {
            return app.send(tx, Intent::Transport(Command::Shuffle));
        }
        app.ripple(tx, &key);
        app.send(tx, Intent::Play(Play::Context { uri: uri.clone(), shuffled: true }));
    })
}

fn follow(app: &Tint, artist: String, followed: bool) -> El {
    let s = app.scale();
    let side = s.px(12.0);
    let wide = |name| s.wide(t(name), 12.0, 600.0).ceil();
    let width = wide("Follow").max(side + s.px(6.0) + wide("Following")) + 2.0 * s.px(13.0);
    let name = if followed { "Following" } else { "Follow" };
    let mut button = form::push_body(app, "collection-follow", name, true, move |app, tx| {
        app.send(tx, Intent::Library(Action::Follow { artist: artist.clone(), followed: !followed }));
        if tx.by_keys() {
            tx.instant();
        }
    }).checked(followed).w(width).justify_center().opacity(if followed { 0.7 } else { 1.0 });
    let fade = Curve::tween(0.1, Easing::EASE_OUT);
    if followed {
        let (turn, time) = if app.still.get() { (Transition::opacity(), fade) } else {
            (Transition::scale(0.94), Curve::tween(0.14, Easing::EASE_OUT))
        };
        let mark = icon(&SAVED, side).key("follow-check").color(WHITE.alpha(0.8));
        button = button.child(mark.transition(turn).transition_motion(time, time));
    }
    let label = s.label(t(name), 12.0, 600.0, 0.95).key(name).transition(Transition::opacity());
    button.opacity_motion(fade).child(label.transition_motion(fade, fade))
}

/// A field to find a song in the list by, and the order it is in.
fn tools(app: &Tint, collection: &Collection, uri: &str, width: f32) -> El {
    let s = app.scale();
    // Built with nothing typed when there is no look yet; the first letter makes one.
    let blank = Look::default();
    let look = app.browse.look(uri).unwrap_or(&blank);
    let prompt = t(if collection.kind == CollectionKind::Songs { "Find in Liked Songs" } else { "Find in playlist" });
    let (edited, narrowed) = (uri.to_owned(), uri.to_owned());
    let find = form::finder(
        app,
        "collection-find",
        prompt,
        &look.find,
        s.px(FIND),
        move |app: &mut Tint| &mut app.browse.look_mut(&edited).find,
        move |app: &mut Tint, tx: &mut Tx| looked(app, tx, &narrowed),
        |_: &mut Tint, tx: &mut Tx| tx.blur(),
    );
    let list = uri.to_owned();
    let order = sorter(app, "collection-sort", look.sort.label(), look.sort != Sort::Custom).on_press(move |app: &mut Tint, tx: &mut Tx| {
        let now = app.browse.look(&list).map_or(Sort::Custom, |look| look.sort);
        let list = list.clone();
        let orders = Sort::ALL.map(|sort| (sort.label(), t(sort.label())));
        tx.popup_menu(PopupMenu::picker(orders, now.label()), "collection-sort", move |app: &mut Tint, picked: Option<&str>, tx: &mut Tx| {
            let Some(sort) = Sort::ALL.into_iter().find(|sort| picked == Some(sort.label())) else { return };
            app.browse.look_mut(&list).sort = sort;
            looked(app, tx, &list);
        });
    });
    let mut line = row().w(width).gap(s.px(12.0)).center_y().mt(s.px(24.0)).child(find);
    // How far the search has come, where that is not at once.
    if !look.is_plain() && collection.more {
        let far = fill("%@ of %@", &[&words::number(collection.entries.len() as i64), &words::number(collection.count() as i64)]);
        line = line.child(waits(app).key("collection-reading").ml(s.px(6.0))).child(s.digits(far, 12.0, 500.0, 0.6).ml(s.px(4.0)));
    }
    // A page is let go once enough others have been opened, and comes back with its first
    // songs alone. What it is looked through for is still there, and wants the rest.
    let list = uri.to_owned();
    line.child(spacer()).child(order).on_mount(move |app: &mut Tint, tx: &mut Tx| {
        if app.browse.look(&list).is_none_or(Look::is_plain) { tx.live_only() } else { looked(app, tx, &list) }
    })
}

/// The button that says what a page is sorted `by`, lit once that is not the order it comes in.
pub(super) fn sorter(app: &Tint, key: &'static str, by: &'static str, sorted: bool) -> El {
    let s = app.scale();
    let ink = if sorted { accent_ink() } else { WHITE.alpha(0.66) };
    row()
        .key(key)
        .h(s.px(28.0))
        .px(s.px(10.0))
        .gap(s.px(6.0))
        .center_y()
        .radius(s.px(14.0))
        .role("button")
        .label(format!("{}: {}", t("Sort by"), t(by)))
        .help(t("Sort by"))
        .focusable(true)
        .press_scale(0.97)
        .hover_fill(WHITE.alpha(0.08))
        .child(icon(&SORT, s.px(16.0)).color(ink))
        .child(s.label(t(by), 12.0, 600.0, 1.0).color(ink))
        .child(icon(&DOWN, s.px(11.0)).color(ink))
}

/// The listener changed how the list at `uri` is looked through, or came back to one they do.
fn looked(app: &mut Tint, tx: &mut Tx, uri: &str) {
    if app.library.collection(uri).ready().is_some_and(|collection| collection.more) {
        app.send(tx, more(app, uri));
    }
}

/// Asks for the next songs of the list at `uri`. To find and to sort, all of it has to be
/// here, and asking for less would call that off.
fn more(app: &State, uri: &str) -> Intent {
    let all = app.browse.look(uri).is_some_and(|look| !look.is_plain());
    Intent::Library(Action::More { list: uri.to_owned(), all })
}

/// The room a song's title has, the number before it left out.
fn title_width(app: &Tint, width: f32, album: bool) -> f32 {
    let s = app.scale();
    if album { width - s.px(40.0 + 22.0 + 44.0 + 34.0 + 24.0) } else { width * 0.49 - s.px(40.0) }
}

/// Which row of a list stands where, when it isn't in its own order.
type Order = Option<Rc<[usize]>>;

pub(crate) fn tracks(app: &Tint, uri: &str, width: f32) -> El {
    let entries = app.entries(uri).unwrap_or_default();
    let collection = app.library.collection(uri).ready();
    let order: Order = collection.and_then(|collection| app.browse.look(uri)?.rows(collection));
    let count = order.as_ref().map_or(entries.len(), |order| order.len());
    let list = listing(app, uri, width, count, order.clone());
    let Some(collection) = collection else { return list };
    let place = col().key("tracks-place").w(width).child(list);
    // The songs still to come have their places under the last one, so scrolling
    // down to them doesn't end at an edge.
    let place = if order.is_none() && collection.more && collection.note.is_none() {
        let missing = collection.count().saturating_sub(count).clamp(1, 3);
        (0..missing).fold(place, |place, index| place.child(outlined(app, width).key(format!("row-next-{index}"))))
    } else {
        place
    };
    if collection.editable && order.is_none() { arranged(app, place, uri, width, count) } else { place }
}

/// The first `count` songs of a list.
pub(crate) fn rows(app: &Tint, uri: &str, width: f32, count: usize) -> El {
    listing(app, uri, width, count, None)
}

fn listing(app: &Tint, uri: &str, width: f32, count: usize, order: Order) -> El {
    let scale = app.scale();
    let (album, artist) = (kind_of(uri) == CollectionKind::Album, kind_of(uri) == CollectionKind::Artist);
    let (keys, rows, order_of_rows) = (uri.to_owned(), uri.to_owned(), order.clone());
    let version = app.library.collection(uri).ready().map(|collection| (collection.revision, order.clone()));
    let at = |order: &Order, index: usize| order.as_ref().map_or(Some(index), |order| order.get(index).copied());
    // Past the ones that are built, whichever way the list is scrolled.
    let next = move |app: &Tint, order: &Order, uri: &str, index: usize| {
        for near in [index.checked_sub(NEXT), Some(index + NEXT)].into_iter().flatten().filter(|near| *near < count) {
            let Some(entry) = at(order, near).and_then(|at| app.entries(uri)?.get(at)) else { continue };
            if let Some(art) = entry.track.art.as_ref().filter(|_| !album) {
                app.art.ready(art, app.scale().px(home::SONG));
            }
            if song::is_listed(&entry.track) {
                app.saved.ready(&entry.track.uri);
            }
        }
    };
    // A growth stack: a row that joins or leaves while the page is open opens or
    // closes its place instead of the list jumping.
    let list = col().key("tracks").w(width).mt(scale.px(4.0)).growth(GrowthSpec::default()).virtual_rows(
        count,
        scale.px(if album { ALBUM_ROW } else { ROW }),
        move |app: &Tint, index| match app.entries(&keys).and_then(|entries| entries.get(at(&order, index)?)) {
            Some(entry) => format!("row-{}", entry.id).into(),
            None => format!("gone-{index}").into(),
        },
        move |app: &Tint, index| {
            let at = at(&order_of_rows, index).unwrap_or(usize::MAX);
            let key = app.entries(&rows).and_then(|entries| entries.get(at)).map_or_else(String::new, |entry| format!("row-{}", entry.id));
            let row = track_row(app, key, &rows, at, index, width);
            next(app, &order_of_rows, &rows, index);
            // The rest of what an artist is known for comes up as the shelf below makes room for it.
            if artist && index >= POPULAR { swapped(app, row) } else { row }
        },
    );
    // Every build of the view asks for the key of every row, thousands of them, to learn what
    // has moved. The same songs in the same order are known by this without.
    let list = match version {
        Some(version) => list.virtual_rows_version(version),
        None => list,
    };
    let list_of = uri.to_owned();
    // The row at the top of the view keeps its place when others come or go over it. With the
    // head of the list in view there is none to keep: put in another order, the list would
    // carry the page off to wherever its first song went.
    list.scroll_anchor_off_top().on_visible_rows(move |app: &mut Tint, seen| {
        // The next songs are asked for before the last ones are reached. One that
        // failed is asked for again by the listener, not by the wheel.
        let wanted = app.library.collection(&list_of).ready().is_some_and(|collection| {
            collection.more && !collection.loading && collection.note.is_none() && seen.end + AHEAD >= collection.entries.len()
        });
        // An artist's page has a button for it.
        let wanted = wanted && kind_of(&list_of) != CollectionKind::Artist;
        if wanted {
            app.send_at(app.now, more(app, &list_of));
        }
        wanted
    })
}

/// `place` with its rows free to be put in another order by hand. What is carried
/// lands in the gap nearest the pointer, where a line shows.
fn arranged(app: &Tint, place: El, uri: &str, width: f32, count: usize) -> El {
    let s = app.scale();
    let height = s.px(ROW);
    let lead = s.px(4.0);
    let own = uri.to_owned();
    let gap_at = move |y: f32| (((y - lead) / height).round().max(0.0) as usize).min(count);
    let (hovered, dropped) = (uri.to_owned(), uri.to_owned());
    // To put a song last the hand goes past the last one. The page has as much room under it.
    let place = place
        .pb(s.gutter)
        .mb(-s.gutter)
        .accepts_payload(move |_: &Tint, load| load.downcast_ref::<Carried>().is_some_and(|carried| carried.from.0 == own))
        .on_payload_hover(move |app: &mut Tint, hover, tx: &mut Tx| {
            let landing = match hover.point() {
                Some(point) if hover.over() => {
                    app.browse.held_at = point.window_y;
                    Some(Landing::Gap(hovered.clone(), gap_at(point.y)))
                }
                _ => None,
            };
            if app.browse.landing == landing {
                tx.live_only();
            }
            app.browse.landing = landing;
        })
        .on_payload_drop_as(move |app: &mut Tint, carried: &Carried, point, tx: &mut Tx| {
            let (playlist, id, gap) = (dropped.clone(), carried.from.1, gap_at(point.y));
            // Let go where it was taken from, it stays: the gaps on either side of it.
            let at = app.entries(&playlist).and_then(|entries| entries.iter().position(|entry| entry.id == id));
            if at.is_some_and(|at| gap != at && gap != at + 1) {
                app.send(tx, Intent::Library(Action::Move { playlist, id, gap }));
            }
        });
    let gap = match &app.browse.landing {
        Some(Landing::Gap(playlist, gap)) if playlist == uri => *gap,
        _ => return place,
    };
    let ring = s.px(8.0);
    let line = row()
        .key("tracks-gap")
        .absolute(0.0, lead + gap as f32 * height - ring / 2.0)
        .size(width, ring)
        .center_y()
        .child(el().size(ring, ring).radius(ring / 2.0).border(2.0, accent()))
        .child(el().grow(1.0).h(2.0).fill(accent()));
    place.child(line)
}

/// The row of the song that is `at`th in its list and `shown`th on screen. `key` is its own, and
/// what its parts are called begins with it.
pub(super) fn track_row(app: &Tint, key: String, uri: &str, at: usize, shown: usize, width: f32) -> El {
    let s = app.scale();
    let album = kind_of(uri) == CollectionKind::Album;
    let height = s.px(if album { ALBUM_ROW } else { ROW });
    let Some(entry) = app.entries(uri).and_then(|entries| entries.get(at)) else {
        return el().h(height);
    };
    let (track, id) = (&entry.track, entry.id);
    // The row of the song on the player, sounding or not; a playlist that holds
    // the song twice lights both, as the Mac does.
    let current = app.player.track.as_ref().is_some_and(|playing| playing.uri == track.uri);
    let playback = app.player.transport.playback;
    let sounding = current && playback == Playback::Playing;
    let number = entry.number.filter(|_| album).map_or(shown + 1, |number| number as usize);
    let title_width = title_width(app, width, album);
    let cover_key = format!("library-row-cover-{id}");
    let names = if album {
        // The cover is the page's own. A wave leaves the row's number instead.
        song::titled(app, track, title_width, current)
    } else {
        home::song(app, track, title_width - s.px(BETWEEN), current, sounding, cover_key.clone(), false)
    };
    let from = if album { format!("{key}-number") } else { cover_key };
    let place = ordinal(app, track.playable, number, current).key(format!("{key}-number"));
    let (clear, tail, long) = (s.px(12.0), s.px(34.0), s.px(48.0));
    // An album's songs have no cover in their rows for it to come from.
    let lit = !album && track.playable;
    let light = || gleam::ribs(app, track.art.as_ref(), &track.uri, Cast::row(s, s.px(10.0) + s.px(30.0), s.px(home::SONG)), s.px(10.0));
    let mut line = row()
        .key(key.clone())
        .size(width, height)
        .radius(s.px(10.0))
        .center_y()
        .hover_group()
        .role("row")
        .label(track.name.clone())
        .children(lit.then(light).flatten())
        .child(place)
        .child(names.key(format!("{key}-song")));
    if !album {
        let room = width - s.px(10.0) - s.px(30.0) - title_width - clear - s.px(KEEP + 7.0) - long - tail;
        line = line.child(album_of(app, entry, room.max(0.0)).key(format!("{key}-album")).ml(s.px(BETWEEN)));
    }
    let kept = format!("{key}-keep");
    let more = {
        let (list, near) = (uri.to_owned(), kept.clone());
        dots(app, format!("{key}-more"), move |app: &mut Tint, tx: &mut Tx, own: &str| options(app, tx, &list, id, &near, At::Element(own)))
    };
    line = line
        .child(spacer().min_w(clear))
        .child(keep(app, kept.clone(), track, KEEP, false))
        .child(s.digits(duration(track.duration_ms), 12.0, 500.0, 0.65).key("row-long").w(long).align(Align::End))
        .child(row().key("row-tail").w(tail).justify_center().child(more));
    if current {
        line = line.fill(selection());
    }
    let list = uri.to_owned();
    let line = line.on_secondary_press({
        let (list, near) = (list.clone(), kept);
        move |app: &mut Tint, press, tx: &mut Tx| options(app, tx, &list, id, &near, At::Pointer(press))
    });
    let line = line.focusable(true);
    let line = if song::is_listed(track) { carried(line, uri, id) } else { line };
    if !track.playable {
        // It can't be played; what can be done with it otherwise still can.
        return line.opacity(0.4);
    }
    let line = line.hover_fill(WHITE.alpha(if current { 0.13 } else { 0.06 }));
    let revision = (uri == crate::search::Search::SONGS).then_some(app.search.revision);
    line.press_scale(0.994).on_press(move |app: &mut Tint, tx: &mut Tx| {
        if revision.is_none_or(|revision| app.search.revision == revision) {
            picked(app, tx, &list, id, &from);
        }
    })
}

/// A row's number, which under the pointer gives way to what a press will do.
fn ordinal(app: &Tint, playable: bool, number: usize, current: bool) -> El {
    let s = app.scale();
    let playback = app.player.transport.playback;
    let sounding = current && playback == Playback::Playing;
    let waiting = current && playback == Playback::Loading;
    let height = s.px(16.0);
    let rest = if waiting {
        waits(app).ml(s.px(3.0))
    } else if sounding {
        el().role("img").label(t("Playing")).child(sounding_bars(s.px(14.0), accent_hex()))
    } else if current {
        s.digits(number.to_string(), 12.0, 600.0, 1.0).color(accent_ink())
    } else {
        s.digits(number.to_string(), 12.0, 400.0, 0.45)
    };
    let gives_way = playable && !waiting;
    let mut place = el().ml(s.px(10.0)).size(s.px(30.0), height);
    if gives_way {
        let press = s.symbol(if sounding { &PAUSE } else { &PLAY }, 13.0, 0.95).absolute(0.0, s.px(1.5));
        place = place.child(press.group_opacity(0.0, 1.0));
    }
    let rest = row().absolute(0.0, 0.0).h(height).center_y().child(rest);
    place.child(if gives_way { rest.group_opacity(1.0, 0.0) } else { rest })
}

/// The album a song is on, which leads to it, on a line of `width` points.
fn album_of(app: &Tint, entry: &Entry, width: f32) -> El {
    let s = app.scale();
    let Some(album) = &entry.track.album else { return el() };
    let (size, weight) = (12.5, 400.0);
    let line = s.line(&album.name, size, weight, 0.65, width).shrink().min_w(0.0);
    let Some(uri) = &album.uri else { return line };
    let link = way(&album.name, uri, 0, s.end(&album.name, size, weight, width));
    leads(line, uri).focusable(false).link(link).link_menu(false).on_link(|app: &mut Tint, uri: &str, _: &mut Tx| {
        app.nav.open(uri);
    })
}

/// `line` free to be carried off, to a playlist or to another place in its own.
fn carried(line: El, uri: &str, id: u64) -> El {
    let (from, named) = (uri.to_owned(), uri.to_owned());
    let entry = move |app: &Tint, list: &str| app.entries(list)?.iter().find(|entry| entry.id == id).map(|entry| entry.track.clone());
    line.on_drag_payload(move |app: &Tint| {
        let track = entry(app, &from)?;
        Some(rune::DragPayload::new(Carried { song: track.uri, name: track.name, from: (from.clone(), id) }))
    })
    .drag_preview(move |app: &Tint| entry(app, &named).map_or_else(el, |track| slip(app.scale(), &track.name)))
    .on_payload_drag_end(|app: &mut Tint, _, _: &mut Tx| app.browse.landing = None)
}

/// Opens the menu of the row `id` of a list.
fn options(app: &mut Tint, tx: &mut Tx, list: &str, id: u64, near: &str, at: At) {
    let track = app.entries(list).and_then(|entries| entries.iter().find(|entry| entry.id == id)).map(|entry| entry.track.clone());
    if let Some(track) = track {
        song::menu(app, tx, &track, Some(list), near, at);
    }
}

/// Plays the row `id` of a list, or pauses it when it is the song that plays.
/// The row is found again by its id: the list may have changed since it was built.
fn picked(app: &mut Tint, tx: &mut Tx, list: &str, id: u64, from: &str) {
    let found = app.entries(list).and_then(|entries| entries.iter().enumerate().find(|(_, entry)| entry.id == id));
    let Some((index, track)) = found.map(|(index, entry)| (index, entry.track.clone())) else { return };
    if home::toggles(app, tx, &track.uri) {
        return;
    }
    let Some(entries) = app.entries(list) else { return };
    // A list in the listener's own order goes on in that order, and one that was
    // searched with what was found. The service knows neither.
    let collection = app.library.collection(list).ready();
    let play = match collection.and_then(|collection| app.browse.look(list)?.rows(collection)) {
        Some(rows) => {
            let playable: Vec<&Entry> = rows.iter().map(|row| &entries[*row]).filter(|entry| entry.track.playable).collect();
            let at = playable.iter().position(|entry| entry.id == id).unwrap_or_default();
            Play::Among { page: list.to_owned(), songs: playable.into_iter().map(|entry| entry.track.uri.clone()).collect(), at, track }
        }
        None => Play::InContext { context: list.to_owned(), track, index: Some(index) },
    };
    // A song picked: the wave leaves its cover.
    app.ripple(tx, from);
    app.send(tx, Intent::Play(play));
}
