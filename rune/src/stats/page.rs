//! The Stats page: two sources of numbers, each under a bar that says which it
//! is and over what stretch it is showing.

use super::board::{board, meter};
use super::{Own, Ranking, Stats, dates};
use crate::app::{Intent, Tint};
use crate::components::{WHITE, cover};
use crate::controls::{Kit, Segment, segmented};
use crate::form;
use crate::backdrop::band::Of;
use crate::backdrop::tiles::Cast;
use crate::fx;
use crate::icons::STATS;
use crate::library::{collection, gleam, home, leads};
use crate::library::song::{answering, keep};
use crate::model::{Account, Entry, Loadable, Play};
use crate::settings::Range;
use crate::theme::{Scale, accent_ink, hover};
use crate::words::{fill, length, number, relay, t};
use rune::{Color, El, Tx, col, el, row, spacer};
use tint_history::{ListeningStats, Period, StatArtist};

/// The four number cards' faces: Tint's blue, then its neighbours round the wheel.
const FACES: [[u32; 4]; 4] = [
    [0x0b1626, 0x1d4f8f, 0x56aaff, 0x101a2c],
    [0x14122a, 0x4a3aa8, 0x8f7bff, 0x10142c],
    [0x0a1c24, 0x146a78, 0x4fd0c6, 0x0c1826],
    [0x22101f, 0x8a3a66, 0xf08ab0, 0x141226],
];

/// Spotify's songs shown before the rest is asked for.
const FIRST_SONGS: usize = 10;

pub(crate) fn page(app: &Tint, width: f32) -> El {
    let s = app.scale();
    // Room for the top lists side by side and the number cards in one row.
    let wide = width >= s.px(800.0);
    col()
        .key("stats")
        .gap(s.section_gap)
        .child(s.label(t("Stats"), 32.0, 800.0, 0.94).role("heading").h(s.px(38.0)))
        .child(in_tint(app, width, wide))
        .child(on_spotify(app, width, wide))
}

/// Heads one source's half of the page. The note goes under the badge and the
/// picker where there is no room for it beside them.
fn source(s: Scale, width: f32, wide: bool, badge: &str, note: String, picker: El) -> El {
    let badge = row()
        .h(s.px(21.0))
        .px(s.px(11.0))
        .radius(s.px(10.5))
        .fill(WHITE.alpha(0.10))
        .center()
        .child(s.label(badge.to_uppercase(), 10.5, 700.0, 0.88));
    let note = s.label(note, 12.0, 400.0, 0.65).wrap();
    let line = row().w_full().center_y().gap(s.px(12.0)).child(badge);
    let content = if wide {
        line.child(note.shrink().min_w(0.0)).child(spacer()).child(picker)
    } else {
        // In Ukrainian the largest sizes leave the picker no room beside the badge.
        col().w_full().gap(s.px(12.0)).child(line.flex_wrap().child(spacer()).child(picker)).child(note)
    };
    // Room above and below the picker for its glass to swell into.
    plate(s, width).py(s.px(11.0)).child(content)
}

/// What a half of the page says in place of numbers.
fn message(s: Scale, width: f32, key: &'static str, title: &str, words: &str) -> El {
    let mut said = col().key(key).w(width).py(s.px(48.0)).center().gap(s.px(10.0)).child(s.symbol(&STATS, 32.0, 0.4));
    if !title.is_empty() {
        said = said.child(s.label(title, 18.0, 700.0, 0.92));
    }
    said.child(s.label(words, 13.0, 400.0, 0.65).max_w(s.px(460.0)).wrap().align(rune::Align::Center))
}

// MARK: In Tint

fn in_tint(app: &Tint, width: f32, wide: bool) -> El {
    let s = app.scale();
    let period = app.settings.stats_period;
    let own = app.stats.own.as_ref();
    let mut note = t("What you listened to in Tint on this computer, for 30 seconds or more.").to_owned();
    if let Some((own, since)) = own.and_then(|own| Some((own, own.since()?))) {
        note.push(' ');
        if own.calendar.day(since) == own.today {
            note.push_str(t("Counting since today."));
        } else {
            note.push_str(&fill("Counting since %@.", &[&dates::day(since, &own.calendar)]));
        }
    }
    let periods: Vec<Segment<Period>> = Period::ALL
        .into_iter()
        .map(|period| Segment::new(period, format!("period-{}", period.key()), t(period.label()), form::segment(s, t(period.label()))))
        .collect();
    let picker = segmented(Kit::of(app), 2, s.px(30.0), &periods, period, |app: &mut Tint, period, _: &mut Tx| {
        app.settings.stats_period = period;
    });
    let half = col().gap(s.px(20.0)).child(source(s, width, wide, t("In Tint"), note, picker));
    // The history is being read. It takes too short a time to say so.
    let Some(own) = own else { return half };
    if own.since().is_none() {
        let words = t("Tint counts a song once you've listened to it here for 30 seconds. Play something and your numbers start today.");
        return half.child(message(s, width, "empty-history", t("Nothing counted yet"), words));
    }
    let numbers = own.numbers(period);
    let half = half.child(tiles(app, s, numbers, width, wide)).child(board(app, numbers, period, &own.calendar, width).mt(s.px(10.0)));
    if numbers.plays == 0 {
        let words = t(if period == Period::Today { "Nothing played in Tint today yet." } else { "Nothing played in Tint in these days." });
        return half.child(s.label(words, 13.0, 400.0, 0.66).key("empty-period"));
    }
    let between = s.px(40.0);
    let column = if wide { (width - between) / 2.0 } else { width };
    let lists = if wide { row().gap(between) } else { col().gap(s.section_gap) };
    half.child(lists.mt(s.px(12.0)).child(artists(s, numbers, column)).child(songs(app, own, period, column)))
}

fn plate(s: Scale, width: f32) -> El {
    col().w(width).px(s.px(14.0)).radius(s.px(12.0)).fill(WHITE.alpha(0.05))
}

/// A number card: a mesh gradient for its face, veiled so the figures read on
/// any of its colours. The plate beneath is the whole card where no mesh is drawn.
fn card(app: &Tint, s: Scale, width: f32, face: usize) -> El {
    let corner = s.px(14.0);
    let (colors, seed) = (FACES[face % FACES.len()], face as u8);
    // Under the pointer it goes behind ribs, and its colours move out of the way.
    let lit = gleam::lights(app, Cast::Card).then(|| fx::under(fx::ribs(Of::Mesh(colors, seed.into()), Cast::Card), corner));
    plate(s, width)
        .radius(corner)
        .child(fx::under(fx::mesh_of(colors, seed), corner))
        .children(lit)
        .child(el().key("card-veil").absolute(0.0, 0.0).w_full().h_full().radius(corner).fill(Color::srgb(0x080a10).alpha(0.34)))
}

fn tiles(app: &Tint, s: Scale, numbers: &ListeningStats, width: f32, wide: bool) -> El {
    let values = [
        (t("Time listened"), length(numbers.seconds)),
        (t("Plays"), number(numbers.plays)),
        (t("Different songs"), number(numbers.songs as i64)),
        (t("Different artists"), number(numbers.artists as i64)),
    ];
    let columns = if wide { 4 } else { 2 };
    let gap = s.px(12.0);
    let cell = (width + gap) / columns as f32 - gap;
    let mut grid = col().gap(gap);
    for (line_index, group) in values.chunks(columns).enumerate() {
        let mut line = row().gap(gap);
        for (index, (title, value)) in group.iter().enumerate() {
            let size = (cell - s.px(28.0)) / (value.chars().count() as f32 * 0.56);
            let figure = crate::theme::label(value, size.clamp(s.type_size(16.0), s.type_size(26.0)), 800.0, 0.98);
            line = line.child(
                card(app, s, cell, line_index * columns + index)
                    .py(s.px(14.0))
                    .gap(s.px(6.0))
                    .child(s.label(*title, 12.0, 500.0, 0.78).key("card-title"))
                    .child(figure.key("card-figure").h(s.px(32.0)).w_full().truncate()),
            );
        }
        grid = grid.child(line);
    }
    grid
}

pub(super) fn list_header(s: Scale, title: &str) -> El {
    row().w_full().h(s.px(25.0)).center_y().child(s.label(title, 20.0, 700.0, 0.92).role("heading")).child(spacer())
}

/// One of the two lists of ten, with how it is ranked beside its title.
fn top_list(s: Scale, width: f32, title: &str, note: &str) -> El {
    col().w(width).gap(s.px(4.0)).child(list_header(s, title).mb(s.px(8.0)).child(s.label(note, 12.0, 400.0, 0.54)))
}

/// A row of such a list: something to press, on a plate that reaches a little
/// past what it holds, or on what `lights` it.
fn ranked(s: Scale, width: f32, index: usize, key: String, name: &str, lights: Option<El>) -> El {
    row()
        .key(key)
        .size(width + s.plate * 2.0, s.px(48.0))
        .mx(-s.plate)
        .px(s.plate)
        .radius(s.px(8.0))
        .center_y()
        .gap(s.px(APART))
        .role("button")
        .label(name.to_owned())
        .focusable(true)
        .hover_group_pointer()
        .hover_fill(hover())
        .children(lights)
        .child(row().key("ranked-place").w(s.px(NUMBER)).child(spacer()).child(s.digits((index + 1).to_string(), 12.0, 500.0, 0.52)))
}

/// How wide a row's place in the ranking is, and what is between the parts of it.
const NUMBER: f32 = 20.0;
const APART: f32 = 12.0;

/// Opens the artist's page, or looks for a name the history kept no address for.
fn visit(app: &mut Tint, tx: &mut Tx, artist: &StatArtist) {
    if !artist.uri.as_ref().is_some_and(|uri| app.nav.open(uri)) {
        crate::search::look_up(app, &artist.name, tx);
    }
}

fn artists(s: Scale, numbers: &ListeningStats, width: f32) -> El {
    let mut list = top_list(s, width, t("Top artists"), t("By time listened")).key("top-artists");
    let most = numbers.top_artists.first().map_or(1, |artist| artist.seconds.max(1));
    let track = width - s.px(32.0);
    for (index, artist) in numbers.top_artists.iter().enumerate() {
        let fraction = (artist.seconds as f32 / most as f32).max(0.02);
        let (gap, heard) = (s.px(8.0), length(artist.seconds));
        let room = (track - gap * 2.0 - s.figures(&heard, 12.0, 400.0)).max(0.0);
        let line = row()
            .w(track)
            .center_y()
            .gap(gap)
            .child(s.line(&artist.name, 13.0, 500.0, 0.95, room).shrink().min_w(0.0))
            .child(spacer())
            .child(s.digits(heard, 12.0, 400.0, 0.66));
        let meter = meter(s, fraction, track, index == 0);
        let known = artist.clone();
        let row = ranked(s, width, index, format!("top-artist-{index}"), &artist.name, None);
        let row = if let Some(uri) = &artist.uri { leads(row, uri) } else { row };
        let row = row.on_press(move |app: &mut Tint, tx: &mut Tx| visit(app, tx, &known));
        list = list.child(row.child(col().gap(s.px(6.0)).child(line).child(meter)));
    }
    list
}

fn songs(app: &Tint, own: &Own, period: Period, width: f32) -> El {
    let s = app.scale();
    let mut list = top_list(s, width, t("Top songs"), t("By plays")).key("top-songs");
    let side = s.px(36.0);
    let corner = s.px(6.0);
    let playing = app.player.track.as_ref().map(|track| track.uri.as_str());
    for (index, (Entry { track, .. }, counted)) in own.songs(period).iter().zip(&own.numbers(period).top_songs).enumerate() {
        let (star, times) = (15.0, format!("{}×", number(counted.plays)));
        // What the rest of the row leaves the names.
        let rest = s.px(NUMBER) + side + s.px(star + 7.0) + s.figures(&times, 12.0, 500.0) + s.px(APART) * 5.0;
        let room = (width - rest).max(0.0);
        let name = s.line(&track.name, 13.0, 500.0, 0.95, room).w_full();
        let names = col()
            .shrink()
            .min_w(0.0)
            .gap(s.px(2.0))
            .child(if playing == Some(track.uri.as_str()) { name.color(accent_ink()) } else { name })
            .child(s.line(&track.artist_line(), 12.0, 400.0, 0.66, room).w_full());
        let from = s.plate + s.px(NUMBER) + s.px(APART);
        let light = gleam::ribs(app, track.art.as_ref(), &track.uri, Cast::row(s, from, side), s.px(8.0)).filter(|_| track.playable);
        let row = ranked(s, width, index, format!("top-song-{index}"), &track.name, light);
        let art = cover(app, track.art.as_ref(), side, corner);
        let (art, row) = if track.playable {
            // The mark of what a press does, over the cover it does it to.
            let hint = home::hint(app, side, corner, app.player.is_playing(&track.uri));
            let start = track.clone();
            let press = move |app: &mut Tint, tx: &mut Tx| {
                if home::toggles(app, tx, &start.uri) {
                    return;
                }
                // The list goes on from this song, so Next and Previous move through it.
                app.send(tx, Intent::Play(Play::InContext { context: Stats::OWN.into(), track: start.clone(), index: Some(index) }));
            };
            (art.child(hint), row.on_press(press))
        } else {
            (art, row.disabled(true))
        };
        let times = s.digits(times, 12.0, 500.0, 0.68).help(length(counted.seconds));
        let kept = format!("top-song-{index}-keep");
        let row = answering(row, track, kept.clone());
        let row = row.child(art.key("ranked-art")).child(names.key("ranked-names")).child(spacer());
        list = list.child(row.child(keep(app, kept, track, star, false)).child(times.key("ranked-times")));
    }
    list
}

// MARK: On Spotify

fn on_spotify(app: &Tint, width: f32, wide: bool) -> El {
    let s = app.scale();
    let range = app.settings.stats_range;
    let ranges: Vec<Segment<Range>> = Range::ALL
        .iter()
        .enumerate()
        .map(|(index, range)| Segment::new(*range, format!("range-{index}"), t(range.label()), form::segment(s, t(range.label()))))
        .collect();
    let picker = segmented(Kit::of(app), 3, s.px(30.0), &ranges, range, |app: &mut Tint, range, tx: &mut Tx| {
        app.settings.stats_range = range;
        app.stats.all_songs = false;
        app.send(tx, Intent::LoadRanking);
    });
    let note = t("Spotify's own ranking of your account, from everything you play with it on any device.");
    let half = col().gap(s.px(20.0)).child(source(s, width, wide, t("On Spotify"), note.to_owned(), picker));
    if app.library.account.as_ref().is_some_and(|account| *account != Account::Connected) {
        let words = t("Connect your Spotify library to see how Spotify ranks your listening.");
        return half.child(message(s, width, "ranking-signed-out", "", words));
    }
    match app.stats.ranking(range) {
        Loadable::Ready(ranking) => half.child(ranked_by_spotify(app, ranking, width)),
        Loadable::Failed(words) => {
            let again = form::push(app, "ranking-again", "Try again", true, |app: &mut Tint, tx: &mut Tx| app.send(tx, Intent::LoadRanking));
            half.child(message(s, width, "ranking-failed", "", &relay(words)).child(again))
        }
        Loadable::Idle | Loadable::Loading => half.child(message(s, width, "ranking-loading", "", t("Loading…"))),
    }
}

fn ranked_by_spotify(app: &Tint, ranking: &Ranking, width: f32) -> El {
    let s = app.scale();
    let count = ranking.songs.len();
    if ranking.artists.cards.is_empty() && count == 0 {
        return message(s, width, "ranking-empty", "", t("Spotify has no ranking for this stretch yet."));
    }
    let mut lists = col().gap(s.section_gap).mt(s.px(8.0));
    if !ranking.artists.cards.is_empty() {
        // Each stretch has a strip of its own, which begins at its first.
        lists = lists.child(home::shelf(app, &ranking.artists, app.settings.stats_range as usize, width));
    }
    if count > 0 {
        let shown = if app.stats.all_songs { count } else { count.min(FIRST_SONGS) };
        let mut header = list_header(s, t("Top songs"));
        if shown < count {
            header = header.child(form::push(app, "ranking-more", "Show more", true, |app: &mut Tint, _: &mut Tx| app.stats.all_songs = true));
        }
        lists = lists.child(col().w(width).gap(s.header_gap).child(header).child(collection::rows(app, Stats::SPOTIFY, width, shown)));
    }
    lists
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::Nobody;
    use crate::model::{Card, Shelf, ShelfKind, Track};
    use tint_history::{Calendar, FixedZone, Play as Played};

    const NOW: f64 = 1_797_789_600.0;

    fn played(days_ago: f64) -> Played {
        Played {
            uri: "spotify:track:1".into(),
            name: "Rain".into(),
            artists: vec!["Rain".into()],
            artist_uris: Vec::new(),
            album: None,
            cover: None,
            duration_ms: 200_000,
            played_at: NOW - days_ago * 86_400.0,
            listened_seconds: 4000,
        }
    }

    /// The page in every state it can be in, asked for in Ukrainian.
    #[test]
    fn every_sentence_of_stats_has_a_translation() {
        let mut app = Tint::new(Nobody);
        let histories = [Vec::new(), vec![played(0.0)], vec![played(0.0), played(400.0)], vec![played(20.0)]];
        let track = Track { uri: "spotify:track:1".into(), name: "Rain".into(), artists: Vec::new(), album: None, duration_ms: 1.0, explicit: false, art: None, playable: true };
        let songs = (0..12).map(|id| Entry::new(id, track.clone())).collect();
        let cards = vec![Card { uri: "spotify:artist:1".into(), title: "Rain".into(), subtitle: None, art: None }];
        let shelf = |cards| Shelf { title: "Top artists".into(), kind: ShelfKind::Artists, cards, more: None };
        let rankings = [
            Loadable::Idle,
            Loadable::Loading,
            Loadable::Failed("Playback failed".into()),
            Loadable::Ready(Ranking { artists: shelf(Vec::new()), songs: Vec::new() }),
            Loadable::Ready(Ranking { artists: shelf(cards), songs }),
        ];
        let mut missed = crate::words::untranslated(|| {
            drop(page(&app, 900.0));
            for history in histories {
                app.stats.own = Some(Own::new(&history, NOW, Calendar::new(FixedZone(0), 0)));
                for period in Period::ALL {
                    app.settings.stats_period = period;
                    drop(page(&app, 900.0));
                }
            }
            for account in [Account::SignedOut(None), Account::Connected] {
                app.library.account = Some(account);
                for ranking in &rankings {
                    app.stats.rankings[0] = ranking.clone();
                    drop(page(&app, 640.0));
                }
            }
        });
        // The one sentence that came from Spotify's answer and not from here.
        missed.retain(|words| words != "Playback failed");
        assert!(missed.is_empty(), "not in Ukrainian: {missed:#?}");
    }
}
