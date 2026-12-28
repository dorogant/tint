//! Home (`HomeView` on the Mac): a greeting over places to jump back into, what
//! was played lately, and shelves of artists and albums. The cards the shelves
//! are made of fill the page of saved albums as well.

use crate::app::{Intent, State, Tint};
use crate::backdrop::tiles::Cast;
use crate::components::cover;
use crate::icons::{ALBUMS, ALERT, ARTISTS, BACK, FORWARD, PAUSE, PLAY};
use crate::library::song::{answering, titles};
use crate::library::{Action, answers, asking, flight, flying, ghost, gleam, identities, is_artist, leads, name, open, picture, place, remark, settle, standin, waiting};
use crate::model::{ArtId, Card, Home, Loadable, Play, Recent, Shelf, ShelfKind, Track};
use crate::navigation::{Arrival, Route};
use crate::theme::{BLACK, Scale, WHITE, accent, accent_hex, accent_hover, bouncy};
use crate::transport::{Command, Playback};
use crate::visualizer::sounding;
use crate::words::{self, fill, t};
use rune::{Color, El, GrowthSpec, Icon, Transition, Tx, col, el, icon, row, spacer};
use std::ops::Range;

/// How many tiles and songs go on a line, and how wide each is.
pub(crate) fn columns(s: Scale, width: f32) -> (usize, f32) {
    let columns = if width >= s.px(1000.0) {
        4
    } else if width >= s.px(640.0) {
        3
    } else {
        2
    };
    let gap = s.px(12.0);
    (columns, (width + gap) / columns as f32 - gap)
}

pub fn home(app: &Tint, width: f32) -> El {
    let s = app.scale();
    let (columns, cell) = columns(s, width);
    let who = app.library.profile.as_ref().map(|profile| format!(", {}", profile.name)).unwrap_or_default();
    let greeting = match app.hour {
        5..12 => fill("Good morning%@", &[&who]),
        12..18 => fill("Good afternoon%@", &[&who]),
        _ => fill("Good evening%@", &[&who]),
    };
    // The greeting needs nothing from Spotify: the page opens with it, and it keeps
    // its place in the tree whatever comes under it.
    let greeting = s.label(greeting, 32.0, 800.0, 0.88).key("home-greeting").h(s.px(38.0)).role("heading");
    let greeting = row().w_full().flex_wrap().center_y().gaps(s.px(12.0), s.px(16.0)).child(greeting).child(spacer()).children(crate::welcome::offer(app));
    let page = |under: El| col().key("home").gap(s.section_gap).child(col().key("home-top").gap(s.px(20.0)).child(greeting).child(under));
    let home = match &app.library.home {
        Loadable::Ready(home) => home,
        Loadable::Failed(message) => return page(remark(app, &ALERT, message, Some(Intent::LoadLibrary), width)),
        Loadable::Idle | Loadable::Loading => return page(waiting(outline(app, columns, cell))),
    };
    let mut page = match &home.note {
        // Asked again, the songs stay up. That it is being asked shows on the button.
        Some(message) if matches!(app.library.playlists, Loadable::Loading) => page(asking(app, &ALERT, message, width)),
        Some(message) => page(remark(app, &ALERT, message, Some(Intent::LoadLibrary), width)),
        None => {
            let shortcuts = &home.shortcuts[..home.shortcuts.len().min(columns * 2)];
            page(tiles(app, shortcuts, columns, cell).key("home-tiles"))
        }
    };
    if !home.recent.is_empty() {
        page = page.child(
            col()
                .key("home-recent")
                .gap(s.header_gap)
                .child(s.label(t("Recently played"), 20.0, 700.0, 0.88).h(s.px(24.0)).role("heading"))
                .child(recent(app, home, columns, cell)),
        );
    }
    for (index, shelf) in home.shelves.iter().enumerate() {
        if !shelf.cards.is_empty() {
            page = page.child(self::shelf(app, shelf, index, width).key(format!("home-shelf-{index}")));
        }
    }
    page
}

/// What will be under the greeting: the tiles and the songs played lately.
fn outline(app: &Tint, columns: usize, cell: f32) -> El {
    let s = app.scale();
    let gap = s.px(12.0);
    let line = |piece: &dyn Fn() -> El| (0..columns).fold(row().gap(gap), |line, _| line.child(piece()));
    let tile = || ghost(cell, s.px(56.0), s.px(8.0));
    let song = || {
        let words = col().gap(s.px(7.0)).child(ghost(s.px(120.0), s.px(10.0), s.px(5.0))).child(ghost(s.px(76.0), s.px(9.0), s.px(4.5)));
        row().w(cell).gap(s.px(12.0)).center_y().child(ghost(s.px(40.0), s.px(40.0), s.px(6.0))).child(words)
    };
    let heading = ghost(s.px(170.0), s.px(16.0), s.px(6.0)).my(s.px(4.0));
    col()
        .gap(s.section_gap)
        .child(col().gap(gap).child(line(&tile)).child(line(&tile)))
        .child(col().gap(s.header_gap).child(heading).child(col().gap(s.px(16.0)).child(line(&song)).child(line(&song))))
}

/// Cells `columns` to a line, each placed by arithmetic under a key that stays
/// with its item, rather than inside a row it happens to sit in: when the list
/// is reordered every cell springs to its new place, and one that joins or
/// leaves grows in or out. `reach` is how far a cell's plate goes past what it
/// holds, on every side.
pub(crate) fn grid(app: &Tint, columns: usize, size: (f32, f32), gap: (f32, f32), reach: f32, cells: Vec<(String, El)>) -> El {
    let lines = cells.len().div_ceil(columns);
    let width = columns as f32 * (size.0 + gap.0) - gap.0;
    let height = (lines as f32 * (size.1 + gap.1) - gap.1).max(0.0);
    let entrance = if app.still.get() { Transition::opacity() } else { Transition::scale(0.9) };
    // The grid arrives whole with its page. Only a cell that joins later makes an entrance.
    let mut grid = el().size(width, height).mount_whole();
    for (index, (kept, cell)) in cells.into_iter().enumerate() {
        let (column, line) = ((index % columns) as f32, (index / columns) as f32);
        grid = grid.child(
            el().key(kept)
                .absolute(column * (size.0 + gap.0) - reach, line * (size.1 + gap.1) - reach)
                .size(size.0 + reach * 2.0, size.1 + reach * 2.0)
                .motion(settle(app, bouncy()))
                .transition(entrance)
                .child(cell),
        );
    }
    grid
}

/// Play, coming up under the pointer on a tile or a cover: it starts the thing
/// without opening it. Of what plays now it is Pause, and with the pointer elsewhere
/// bars that move with the music stand in its place, on a plate of their own `over` a cover.
fn start(app: &Tint, key: String, card: &Card, side: f32, over: bool) -> El {
    let bars = format!("{key}-bars");
    let button = play(app, key, card, side).shadow(4.0, 16.0, BLACK.alpha(0.35)).group_opacity(0.0, 1.0);
    let place = el().size(side, side);
    if app.player.plays_from(&card.uri) != Some(true) {
        return place.child(button);
    }
    let bars = el().key(bars).absolute(0.0, 0.0).size(side, side).radius(side / 2.0).center().child(sounding((side * 0.5).round(), accent_hex()));
    let bars = if over { bars.fill(BLACK.alpha(0.62)) } else { bars };
    place.child(bars.group_opacity(1.0, 0.0)).child(button)
}

/// Starts what `card` stands for. While that is what the player has, it pauses it and goes on
/// with it, as on Spotify.
pub(crate) fn play(app: &Tint, key: String, card: &Card, side: f32) -> El {
    let uri = card.uri.clone();
    let here = app.player.plays_from(&uri);
    let (glyph, says) = if here == Some(true) { (&PAUSE, "Pause %@") } else { (&PLAY, "Play %@") };
    let face = el()
        .key(key)
        .size(side, side)
        .radius(side / 2.0)
        .center()
        .fill(accent())
        .hover_fill(accent_hover())
        .role("button")
        .label(fill(says, &[name(&card.uri, &card.title)]))
        .focusable(true)
        .child(icon(glyph, (side * 0.46).round()).color(BLACK))
        .on_press(move |app: &mut Tint, tx: &mut Tx| {
            // Asked now: what plays may have changed since the button was drawn.
            let next = match app.player.plays_from(&uri) {
                Some(_) => Intent::Transport(Command::TogglePlayPause),
                None => Intent::Play(Play::Context { uri: uri.clone(), shuffled: false }),
            };
            app.send(tx, next);
        });
    face.press_scale(0.94)
}

/// A press on the song the player has pauses it, or goes on with it. False for any other song.
pub(crate) fn toggles(app: &mut Tint, tx: &mut Tx, song: &str) -> bool {
    let here = app.player.track.as_ref().is_some_and(|playing| playing.uri == song);
    if here && app.player.transport.playback != Playback::Loading {
        app.send(tx, Intent::Transport(Command::TogglePlayPause));
    }
    here
}

/// What a press does to a song, over its cover while the pointer is on it. On the one that
/// `sounds` it is Pause, and the bars that move with the music are there the rest of the time.
pub(crate) fn hint(app: &Tint, side: f32, radius: f32, sounds: bool) -> El {
    let s = app.scale();
    let veil = || el().absolute(0.0, 0.0).size(side, side).radius(radius).center().fill(BLACK.alpha(0.45));
    if !sounds {
        return veil().key("hint").group_opacity(0.0, 1.0).child(s.symbol(&PLAY, 16.0, 1.0));
    }
    let place = || el().absolute(0.0, 0.0).size(side, side).center();
    veil()
        .key("hint-plays")
        .child(place().group_opacity(1.0, 0.0).child(sounding(s.px(18.0), 0xff_ffff)))
        .child(place().group_opacity(0.0, 1.0).child(s.symbol(&PAUSE, 16.0, 1.0)))
}

/// Lines of tiles, each a cover flush to its leading edge and a title.
fn tiles(app: &Tint, cards: &[Card], columns: usize, cell: f32) -> El {
    let s = app.scale();
    let (height, radius) = (s.px(56.0), s.px(8.0));
    let (apart, clear) = (s.px(12.0), s.px(52.0));
    let kept = identities("library-tile", cards.iter().map(|card| card.uri.as_str()));
    let tiles = cards.iter().zip(kept).enumerate().map(|(index, (card, kept))| {
        let source = format!("tile-{index}");
        // An artist keeps the round portrait, inset like the picture of a person.
        let round = is_artist(&card.uri);
        let (side, corner) = if round { (height - s.px(12.0), (height - s.px(12.0)) / 2.0) } else { (height, 0.0) };
        // The tile's cover is the one its page's heading shows: it flies there and back.
        let art = picture(app, card.art.as_ref(), &card.uri, side, corner).key(format!("library-tile-cover-{index}"));
        let art = flying(app, art, flight(&source, &card.uri));
        let (uri, from) = (card.uri.clone(), source.clone());
        let tile = row()
            .key(source)
            .size(cell, height)
            .radius(radius)
            .clip_rounded(radius)
            .center_y()
            .gap(apart)
            .fill(WHITE.alpha(0.07))
            .role("button")
            .label(name(&card.uri, &card.title))
            .focusable(true)
            .group_fill(WHITE.alpha(0.12))
            // Swapped at once and whole when the tiles are reordered: what springs is the place it
            // sits in. Its cover and name are new there as well, and would come up out of nothing.
            .transition(Transition::none())
            .mount_whole()
            .on_press({
                let uri = uri.clone();
                move |app: &mut Tint| open(app, &uri, &from)
            })
            .on_secondary_press(move |app: &mut Tint, press, tx: &mut Tx| answers(app, tx, &uri, press))
            // Under the pointer the cover's light comes out into the tile, behind ribbed glass.
            .children(gleam::ribs(app, card.art.as_ref(), &card.uri, Cast::Tile, radius))
            .child(el().key("tile-art").size(height, height).center().child(art))
            // Room for the Play button, so the title never runs under it.
            .child(s.line(name(&card.uri, &card.title), 13.0, 600.0, 1.0, cell - height - apart - clear).key("tile-name").shrink().mr(clear));
        let play = start(app, format!("tile-play-{index}"), card, s.px(32.0), false).absolute(cell - s.px(44.0), s.px(12.0)).mount_whole();
        (kept, el().size(cell, height).hover_group().child(leads(tile, &card.uri).press_scale(0.98)).child(play))
    });
    grid(app, columns, (cell, height), (s.px(12.0), s.px(12.0)), 0.0, tiles.collect())
}

/// The side of a song's cover.
pub(crate) const SONG: f32 = 40.0;

/// A song with its cover, title and artists: a "Recently played" cell, and the
/// title column of a track row. `lit` is the song on the player, whose cover
/// stands in light of its own colour while it `sounds`. `key` names the cover,
/// which a ripple starts from when the song is picked. A `cell` stands by itself:
/// it shows Play or Pause over the cover while the pointer is on it, and its artists
/// are words, since a press anywhere on it plays the song.
pub(crate) fn song(app: &Tint, track: &Track, width: f32, lit: bool, sounds: bool, key: String, cell: bool) -> El {
    let s = app.scale();
    let art = s.px(SONG);
    let radius = s.px(6.0);
    let mut picture = cover(app, track.art.as_ref(), art, radius).key("cover");
    if sounds {
        let own = track.art.as_ref().and_then(|art| app.art.palette(art)).map_or(accent(), |palette| Color::srgb(palette.accent));
        picture = picture.shadow(0.0, 24.0, own.alpha(0.55));
    }
    // The cover lifts a touch toward the pointer, as the cards do.
    let mut frame = el().key(key).size(art, art).group_scale(1.03).child(picture);
    if cell {
        frame = frame.child(hint(app, art, radius, sounds));
    }
    let names = titles(app, track, width - art - s.px(12.0), lit, !cell);
    row().size(width, art).gap(s.px(12.0)).center_y().child(frame).child(names)
}

/// Resumes a song where it was played from, else by itself.
fn resume(app: &mut Tint, tx: &mut Tx, recent: &Recent) {
    let play = match &recent.context {
        Some(context) => Play::InContext { context: context.clone(), track: recent.track.clone(), index: None },
        None => Play::Track(recent.track.clone()),
    };
    app.send(tx, Intent::Play(play));
}

fn recent(app: &Tint, home: &Home, columns: usize, cell: f32) -> El {
    let s = app.scale();
    // Whole lines only, three at most.
    let shown = (home.recent.len() / columns).min(3) * columns;
    let shown = if shown == 0 { home.recent.len() } else { shown };
    let shown = &home.recent[..shown];
    let on = app.player.track.as_ref().map(|track| track.uri.as_str());
    let playing = app.player.transport.playback == Playback::Playing;
    // Half the gap between two songs, so their plates meet and don't overlap.
    let reach = s.px(6.0);
    let art = s.px(40.0);
    let kept = identities("library-recent", shown.iter().map(|recent| recent.track.uri.as_str()));
    let cells = shown.iter().zip(kept).enumerate().map(|(index, (recent, kept))| {
        let lit = on == Some(recent.track.uri.as_str());
        let key = format!("library-recent-cover-{index}");
        let (picked, from) = (recent.clone(), key.clone());
        let plate = row()
            .key(format!("recent-{index}"))
            .size(cell + reach * 2.0, art + reach * 2.0)
            .px(reach)
            .center_y()
            .radius(s.px(6.0) + reach)
            .hover_group()
            .role("button")
            .label(recent.track.name.clone())
            .focusable(true)
            .hover_fill(WHITE.alpha(0.07))
            .transition(Transition::none())
            .mount_whole()
            .on_press(move |app: &mut Tint, tx: &mut Tx| {
                if toggles(app, tx, &picked.track.uri) {
                    return;
                }
                // The wave leaves the cover of the song that was picked.
                app.ripple(tx, &from);
                resume(app, tx, &picked);
            })
            .children(gleam::ribs(app, recent.track.art.as_ref(), &recent.track.uri, Cast::row(s, reach, art), s.px(6.0) + reach))
            .child(song(app, &recent.track, cell, lit, lit && playing, key, true).key("recent-song"));
        (kept, answering(plate, &recent.track, format!("recent-{index}")).press_scale(0.98))
    });
    grid(app, columns, (cell, art), (s.px(12.0), s.px(16.0)), reach, cells.collect())
}

/// A card's cover, and the card with the lines under it.
pub(crate) fn card_size(s: Scale, kind: ShelfKind) -> (f32, f32) {
    match kind {
        ShelfKind::Artists => (s.px(128.0), s.px(128.0) + s.px(26.0)),
        ShelfKind::Covers => (s.px(156.0), s.px(156.0) + s.px(44.0)),
    }
}

/// A cover over its name. Under the pointer its light falls out from behind it, down over
/// the name, or with motion off a plate comes up there. Both reach past the cover, so the
/// covers stay on the page's lines, and Play comes up in the cover's corner. `source` and `play` are the keys of the two buttons.
pub(crate) fn card(app: &Tint, card: &Card, kind: ShelfKind, source: String, play: String) -> El {
    saying(app, card, card.subtitle.clone(), kind, source, play)
}

/// The same with other words under its name than the card's own.
pub(crate) fn saying(app: &Tint, card: &Card, words: Option<String>, kind: ShelfKind, source: String, play: String) -> El {
    let s = app.scale();
    let (side, height) = card_size(s, kind);
    let round = kind == ShelfKind::Artists;
    let corner = if round { side / 2.0 } else { s.px(8.0) };
    // The Mac's cards cast a shadow. On these pages it changed a pixel by ten of 255 steps at the
    // most, by a tenth of one on average, and was an eighth of what a picture of Home cost.
    let art = picture(app, card.art.as_ref(), &card.uri, side, corner).key(format!("{source}-cover"));
    // By the page as well: the top artists are on Home and on Stats, and from one to the other
    // their covers slid away over what was there.
    let from = format!("{:?} {source}", app.nav.current());
    let art = flying(app, art, flight(&from, &card.uri));
    // Only the picture grows: words that did would be redrawn at every size on the way.
    let art = el().size(side, side).group_scale(1.02).child(art);
    let title = s.line(name(&card.uri, &card.title), 13.0, 600.0, 0.92, side).h(s.px(18.0));
    let mut body = col()
        .key(source)
        .size(side, height)
        .role("button")
        .label(name(&card.uri, &card.title))
        .focusable(true)
        .on_press({
            let uri = card.uri.clone();
            move |app: &mut Tint| open(app, &uri, &from)
        })
        .on_secondary_press({
            let uri = card.uri.clone();
            move |app: &mut Tint, press, tx: &mut Tx| answers(app, tx, &uri, press)
        })
        .child(art)
        .child(if round { title.max_w_full().self_center().mt(s.px(8.0)) } else { title.w_full().mt(s.px(8.0)) });
    if let Some(words) = words {
        body = body.child(s.line(&words, 12.0, 400.0, 0.63, side).h(s.px(17.0)).w_full());
    }
    let reach = s.plate;
    // The light runs out into the room between two covers, which the plate is half of.
    let light = gleam::ribs(app, card.art.as_ref(), &card.uri, Cast::spill(s, round), s.px(8.0) + reach).map(|light| light.effect_bleed(reach));
    let plate = light.unwrap_or_else(|| el().radius(s.px(8.0) + reach).group_fill(WHITE.alpha(0.07)));
    let plate = plate.absolute(-reach, -reach).size(side + reach * 2.0, height + reach * 2.0);
    let button = s.px(if round { 34.0 } else { 40.0 });
    let corner = side - button - s.px(if round { 4.0 } else { 8.0 });
    el().size(side, height)
        .hover_group()
        .child(plate)
        .child(leads(body, &card.uri).press_scale(0.97))
        .child(start(app, play, card, button, true).absolute(corner, corner))
}

/// "Show all" at the end of a shelf's heading: the way from the start of a list to the whole of it.
pub(crate) fn all(app: &Tint, key: String, press: impl Fn(&mut Tint, &mut Tx) + 'static) -> El {
    let s = app.scale();
    let all = row()
        .key(key)
        .h(s.px(24.0))
        .px(s.px(11.0))
        .center()
        .radius(s.px(12.0))
        .fill(WHITE.alpha(0.07))
        .role("button")
        .label(t("Show all"))
        .focusable(true)
        .hover_fill(WHITE.alpha(0.12))
        .on_press(press)
        .child(s.label(t("Show all"), 12.0, 600.0, 0.74));
    all.press_scale(0.95)
}

/// How far a strip of `count` cards goes past the `width` it is seen through.
fn beyond(s: Scale, count: usize, pitch: f32, width: f32) -> f32 {
    count as f32 * pitch - s.plate * 2.0 - width
}

/// The two buttons that move the strip of cards keyed `key` sideways. `strip` is what its place
/// is remembered by. None for a strip that is all in view: it has nowhere to go.
pub(crate) fn arrows(app: &Tint, key: &str, strip: &str, count: usize, pitch: f32, width: f32) -> Option<El> {
    let s = app.scale();
    let end = beyond(s, count, pitch, width);
    if end <= 1.0 {
        return None;
    }
    // Told from where it is and how long it is now: a strip that was at its end has gone on
    // since, if more cards came.
    let at = moved(app, strip);
    let (before, after) = (at > 1.0, at < end - 1.0);
    let arrow = |step: f32, glyph: &'static Icon, words: &'static str, enabled: bool| {
        let arrow = el()
            .key(format!("{key}-{}", if step < 0.0 { "back" } else { "on" }))
            .size(s.px(26.0), s.px(26.0))
            .radius(s.px(13.0))
            .center()
            .role("button")
            .label(t(words))
            .child(s.symbol(glyph, 14.0, if enabled { 0.85 } else { 0.3 }));
        if !enabled {
            return arrow.disabled(true);
        }
        let cards = key.to_owned();
        // A screenful on, less the card at its edge, which then leads the next one.
        let step = step * ((width / pitch).floor() - 1.0).max(1.0);
        let arrow = arrow.focusable(true).help(t(words)).fill(WHITE.alpha(0.07)).hover_fill(WHITE.alpha(0.14));
        arrow.press_scale(0.92).on_press(move |_: &mut Tint, tx: &mut Tx| {
            let strip = cards.clone();
            tx.read_scroll_offset(cards.clone(), move |app: &mut Tint, at, tx: &mut Tx| {
                let Some(at) = at else { return };
                let to = (((at.offset[0] / pitch).round() + step) * pitch).clamp(0.0, at.max[0]);
                if app.still.get() { tx.scroll_to_x(strip, to) } else { tx.scroll_to(strip, to, 0.0) }
            });
        })
    };
    // Keyed: “Show all” comes in before them.
    let both = row().key(format!("{key}-arrows")).gap(s.px(6.0));
    Some(both.child(arrow(-1.0, &BACK, "Previous", before)).child(arrow(1.0, &FORWARD, "Next", after)))
}

/// How far the strip remembered by `strip` is moved sideways. On a page opened anew it starts at
/// its first card, wherever it was left the last time.
fn moved(app: &Tint, strip: &str) -> f32 {
    let left = app.browse.page.as_ref() == Some(&place(app)) || app.nav.arrival() == Arrival::Instant;
    if left { app.browse.strips.get(strip).copied().unwrap_or(0.0) } else { 0.0 }
}

/// What a strip of cards `height` tall scrolls sideways in, while the first cover rests on the page's
/// own line. It ends a gap past the last cover's place, short of the end of the bar over the page: run on
/// to the panel's edge, the next cover showed beside the bar as a sliver, cut off at the bar's foot. There
/// is no edge there to go under, so covers fade out. `news` says whether going from one place to another
/// is worth a view.
pub(crate) fn sideways(app: &Tint, key: String, strip: String, width: f32, height: f32, news: impl Fn(f32, f32) -> bool + 'static) -> El {
    let s = app.scale();
    let reach = s.plate;
    let past = reach * 2.0;
    // As the page is built for the first time. Once it is there, whatever it was left at is where it is.
    let left = moved(app, &strip);
    let (this, place) = (key.clone(), strip.clone());
    row()
        .key(key)
        .absolute(-s.gutter, -reach)
        .size(s.gutter + width + past, height + reach * 2.0)
        .pl(s.gutter)
        .pr(past)
        .py(reach)
        .gap(past)
        .scroll_x()
        .scroll_edge_fade(past)
        // As with the page: gone back to, it is where it was left, and a card has its place to
        // fly back to.
        .on_mount(move |app: &mut Tint, tx: &mut Tx| {
            app.browse.strips.insert(place.clone(), left);
            if left > 0.0 {
                tx.scroll_to_instant(this.clone(), left, 0.0);
            }
            tx.live_only();
        })
        .on_scroll_offset_state(move |app: &mut Tint, at, tx: &mut Tx| {
            // Scrolling is not worth a view; an end reached or left is.
            let ends = |x: f32| (x > 1.0, x < at.max[0] - 1.0);
            let now = at.offset[0];
            let before = app.browse.strips.insert(strip.clone(), now).unwrap_or(0.0);
            if ends(before) == ends(now) && !news(before, now) {
                tx.live_only();
            }
        })
}

/// A heading over a strip of cards.
///
/// Only the cards near the ones in view are built. The strip on Home has every album that was saved: with
/// two hundred of them it was three quarters of what a picture of Home cost, and each had its cover fetched
/// and kept. Rune's own `virtual_cols` begins at the first card whatever the strip was left at, so a cover
/// gone back to from further along had no card to fly to.
pub(crate) fn shelf(app: &Tint, shelf: &Shelf, index: usize, width: f32) -> El {
    let s = app.scale();
    let mut header = row()
        .size(width, s.px(25.0))
        .center_y()
        .gap(s.px(16.0))
        .child(s.label(t(&shelf.title), 20.0, 700.0, 0.88).role("heading"))
        .child(spacer());
    if let Some(route) = &shelf.more {
        let route = route.clone();
        header = header.child(all(app, format!("shelf-{index}-all"), move |app: &mut Tint, _: &mut Tx| match &route {
            Route::Alike(_) => app.nav.push(route.clone()),
            // To a place the sidebar has, and so as a press there goes.
            _ => app.nav.select(route.clone()),
        }));
    }
    let (side, height) = card_size(s, shelf.kind);
    let key = format!("shelf-{index}");
    let pitch = side + s.plate * 2.0;
    // Kept by the page as well as the place on it: another page's strip is another.
    let strip = format!("{} {index}", place(app));
    if let Some(arrows) = arrows(app, &key, &strip, shelf.cards.len(), pitch, width) {
        header = header.child(arrows);
    }
    let mut cards = el().size(shelf.cards.len() as f32 * pitch - s.plate * 2.0, height);
    for position in built(moved(app, &strip), shelf.cards.len(), pitch, width + s.gutter) {
        let (item, name, play) = (&shelf.cards[position], format!("shelf-{index}-card-{position}"), format!("shelf-{index}-play-{position}"));
        cards = cards.child(card(app, item, shelf.kind, name, play).key(format!("place-{position}")).absolute(position as f32 * pitch, 0.0));
    }
    let news = move |before, now| leads_with(before, pitch) != leads_with(now, pitch);
    let strip = sideways(app, key, strip, width, height, news).child(cards);
    col().gap(s.header_gap).child(header).child(el().size(width, height).child(strip))
}

/// So many cards at a time come to be built as a strip is moved, and so many are ready past either edge.
const TURN: usize = 2;
const PAST: usize = 3;

/// The first of the cards a strip moved `at` points is built for.
fn leads_with(at: f32, pitch: f32) -> usize {
    (at.max(0.0) / pitch) as usize / TURN * TURN
}

/// The cards that are built of a strip moved `at` points and seen through `width`.
fn built(at: f32, count: usize, pitch: f32, width: f32) -> Range<usize> {
    let (first, seen) = (leads_with(at, pitch), (width / pitch).ceil() as usize);
    let end = count.min(first + TURN + seen + PAST);
    first.saturating_sub(PAST).min(end)..end
}

/// How cards of a `kind` stand in lines on a page `width` across: how many to a line, how far from
/// one to the next, and the height of a line. A cover keeps one size, so it is decoded once whatever
/// the window's width; the columns share out the room that is left.
pub(crate) fn ranks(s: Scale, kind: ShelfKind, width: f32) -> (usize, f32, f32) {
    let (side, height) = card_size(s, kind);
    let least = side + s.plate * 2.0;
    let columns = (((width + s.plate * 2.0) / least) as usize).max(1);
    (columns, (width + s.plate * 2.0) / columns as f32, height + s.plate * 2.0 + s.px(4.0))
}

/// `count` cards of a `kind` in lines. Only the lines near the ones in view are built, and the pictures of the
/// line after those, which `art` tells, are had ready. `card` draws the cover at a place of the list,
/// and the place itself is keyed by `name`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn lines(
    app: &Tint,
    key: &'static str,
    name: &'static str,
    kind: ShelfKind,
    width: f32,
    count: usize,
    art: impl Fn(&Tint, usize) -> Option<ArtId> + 'static,
    card: impl Fn(&Tint, usize) -> El + 'static,
) -> El {
    let (columns, pitch, line) = ranks(app.scale(), kind, width);
    col().key(key).w(width).growth(GrowthSpec::default()).virtual_rows(
        count.div_ceil(columns),
        line,
        |_: &Tint, line| format!("line-{line}").into(),
        move |app: &Tint, line_at| {
            let first = line_at * columns;
            let (before, after) = (first.saturating_sub(columns)..first, first + columns..count.min(first + columns * 2));
            for art in before.chain(after).filter_map(|index| art(app, index)) {
                app.art.ready(&art, card_size(app.scale(), kind).0);
            }
            (first..count.min(first + columns)).fold(el().h(line), |place, index| {
                let at = (index - first) as f32 * pitch;
                place.child(card(app, index).key(format!("{name}-place-{index}")).absolute(at, 0.0))
            })
        },
    )
}

/// The place of a cover that is on its way, or of a portrait, with its name's.
pub(crate) fn blank(s: Scale, kind: ShelfKind) -> El {
    let (side, height) = card_size(s, kind);
    let (radius, words) = if kind == ShelfKind::Artists { (side / 2.0, 80.0) } else { (s.px(8.0), 110.0) };
    let words = ghost(s.px(words), s.px(10.0), s.px(5.0)).mt(s.px(12.0));
    let words = if kind == ShelfKind::Artists { words.self_center() } else { words };
    col().size(side, height).child(ghost(side, side, radius)).child(words)
}

/// A page with a card for everything there is of one kind.
struct Wall {
    /// What the page is keyed by, and one of its cards.
    key: &'static str,
    name: &'static str,
    title: &'static str,
    kind: ShelfKind,
    glyph: &'static Icon,
    cards: fn(&State) -> &Loadable<Vec<Card>>,
    /// "12 albums".
    count: fn(u64) -> String,
    /// What it says with nothing on it.
    nothing: (&'static str, String),
    /// Asks for all of it again.
    again: Intent,
}

/// Every saved album.
pub fn albums(app: &Tint, width: f32) -> El {
    let nothing = ("No saved albums yet", fill("Albums you save in %@ show here.", &["Spotify"]));
    wall(app, width, Wall {
        key: "albums",
        name: "album",
        title: "Albums",
        kind: ShelfKind::Covers,
        glyph: &ALBUMS,
        cards: |app| &app.library.albums,
        count: words::albums,
        nothing,
        again: Intent::LoadLibrary,
    })
}

/// Everybody the listener follows.
pub fn artists(app: &Tint, width: f32) -> El {
    let nothing = ("No artists yet", t("You don't follow any artists yet. Open an artist's page and press Follow.").to_owned());
    wall(app, width, Wall {
        key: "artists",
        name: "followed",
        title: "Artists",
        kind: ShelfKind::Artists,
        glyph: &ARTISTS,
        cards: |app| &app.library.artists,
        count: words::artists,
        nothing,
        again: Intent::Library(Action::Artists),
    })
}

fn wall(app: &Tint, width: f32, wall: Wall) -> El {
    let s = app.scale();
    let Wall { key, name, title, kind, glyph, cards: list, count, nothing, again } = wall;
    let count_height = s.px(17.0);
    let page = || col().key(format!("{key}-page"));
    let heading = |count: El| {
        let title = s.label(t(title), 32.0, 800.0, 0.94).key(format!("{key}-title")).role("heading").h(s.px(38.0));
        col().key(format!("{key}-heading")).gap(s.px(6.0)).child(title).child(count.key(format!("{key}-count")))
    };
    let cards = match list(app) {
        Loadable::Ready(cards) => cards,
        Loadable::Failed(message) => return page().gap(s.px(20.0)).child(heading(el())).child(remark(app, &ALERT, message, Some(again), width)),
        Loadable::Idle | Loadable::Loading => {
            let (columns, pitch, line) = ranks(s, kind, width);
            let line = |_| (0..columns).fold(row().h(line), |line, _| line.child(el().w(pitch).child(blank(s, kind))));
            let outline = (0..2).map(line).fold(col(), |lines, line| lines.child(line));
            let count = row().h(count_height).center_y().child(ghost(s.px(64.0), s.px(9.0), s.px(4.5)));
            return page().gap(s.section_gap).child(heading(count)).child(waiting(outline));
        }
    };
    if cards.is_empty() {
        let (title, words) = nothing;
        return standin(app, format!("{key}-empty"), crate::library::badge(key, glyph, s.px(72.0), s.px(20.0)), t(title), &words);
    }
    let count = s.label(count(cards.len() as u64), 13.0, 400.0, 0.62).h(count_height);
    let art = move |app: &Tint, index: usize| list(app).ready()?.get(index)?.art.clone();
    let lines = lines(app, key, name, kind, width, cards.len(), art, move |app: &Tint, index| {
        let shown = list(app).ready().and_then(|cards| cards.get(index));
        shown.map_or_else(el, |shown| card(app, shown, kind, format!("{name}-{index}"), format!("{name}-play-{index}")))
    });
    page().gap(s.section_gap).child(heading(count)).child(lines)
}
