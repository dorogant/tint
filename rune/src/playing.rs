//! The Now Playing and Lyrics surfaces (`NowPlayingView` and `LyricsView` on
//! the Mac): the cover with the visualizer round it, the song, the controls, and
//! the words beside or instead of them.
//!
//! Over a live background the page is clear, so what moves behind it is seen as
//! it is. Over the quiet gradient it has depth of its own instead: a large, soft
//! copy of the cover lies inside the panel, for the glass on it to bend.

pub(crate) mod cover;
pub(crate) mod lyrics;
pub(crate) mod tv;

pub(crate) use lyrics::Follow;

use crate::app::{TOOLBAR, Tint};
use crate::components::pill;
use crate::connect::{beside_the_panel, devices_tool, queue_tool};
use crate::controls::{PRESSED, sheen};
use crate::fx;
use crate::icons::{CAPTION, DOWN, SCREEN};
use crate::library::song::answering;
use crate::model::Track;
use crate::motion::names;
use crate::player::bar::{like, link};
use crate::player::progress::progress;
use crate::player::volume::{self, volume};
use crate::player::wave;
use crate::settings::CoverShape;
use crate::theme::{SECONDARY, Scale, WHITE, accent, label, on_pane, on_words};
use crate::transport::Placement;
use crate::visualizer;
use crate::words::t;
use rune::{Color, El, Side, Transition, Tx, col, el, row, spacer};

/// The playing cover's three lights (0xRRGGBB): its palette with each colour's
/// strongest channel raised to full, as the light round the disc shows them.
/// Tint's blues while there is no cover or its colours are not known yet.
pub(crate) fn lights(app: &Tint) -> [u32; 3] {
    let Some(palette) = app.colours() else { return [0x56aaff, 0x348dff, 0x9bd5ff] };
    let [_, a, b, c] = palette.colors.map(fx::vivid);
    [a, b, c]
}

/// The colour words take when they belong to the playing song (its artists, the
/// glow of the sung line): the cover's first light, most of the way to white, so
/// it reads whatever the cover is.
pub(crate) fn tint(app: &Tint) -> Color {
    Color::srgb(lights(app)[0]).mix(WHITE, 0.6)
}

/// What Now Playing and the lyrics lie on over the gradient, `width` by `height`: one panel in the
/// light of the playing cover, which stays while they give way to each other. When each had its
/// own there was none for a moment, and the window up to half as light again. A live background is seen
/// through each of them in its own way, and with the controls away it is all there is.
pub fn ground(app: &Tint, width: f32, height: f32) -> Option<El> {
    if app.settings.background.now.kind.is_live() || app.away() {
        return None;
    }
    let ground = app.scale().panel().key("ground").size(width, height);
    Some(match depth(app, width, height) {
        Some(depth) => ground.child(depth),
        None => ground,
    })
}

/// A large, soft, dim copy of the playing cover. Nothing while the cover is not decoded.
fn depth(app: &Tint, width: f32, height: f32) -> Option<El> {
    let (art, s) = (app.cover()?, app.scale());
    // Any cover will do for it, and the bar's is there whatever page came before.
    app.art.get(art, s.px(96.0))?;
    Some(fx::depth().key("stage-depth").absolute(0.0, 0.0).size(width, height).radius(s.corner).a11y_hidden())
}

/// The corner controls' height, and how far from the page's edges they stand, in Compact points.
const CORNER: f32 = 32.0;
const EDGE: f32 = 16.0;

/// Puts the controls away: TV mode's button, on both pages that have one.
fn screen(app: &Tint) -> El {
    let s = app.scale();
    let side = s.px(CORNER - 6.0);
    el().key("tv-mode")
        .size(side, side)
        .radius(side / 2.0)
        .center()
        .role("button")
        .label(t("Hide controls"))
        .help(t("Hide controls"))
        .focusable(true)
        .hover_group_pointer()
        .press_scale(PRESSED)
        .on_press(|app: &mut Tint, tx: &mut Tx| app.put_away(true, tx))
        .child(sheen(side / 2.0))
        .child(s.symbol(&SCREEN, 15.0, 0.85))
}

pub fn lyrics_page(app: &Tint, width: f32, height: f32) -> El {
    let s = app.scale();
    let (corner, live) = (s.px(CORNER), app.settings.background.now.kind.is_live());
    let glass = if live && !app.away() { s.reading() } else { s.bare() };
    let words = lyrics::words(app, s.px(780.0).min(width - s.px(32.0)), height, s.px(EDGE) + corner);
    let page = glass.key("lyrics-page").size(width, height).center().child(words);
    if app.away() {
        return page;
    }
    let tools = pill(on_words(live), corner).key("stage-corner").px(s.px(3.0)).child(screen(app));
    page.child(tools.pin(None, Some(s.px(EDGE)), Some(s.px(EDGE)), None))
}

/// The page these sizes are for, in points, and how much less and more of them another one gets: all
/// of it grows with the window, as a picture on a wall does. When nothing did, a large window was a
/// phone's column of small controls with the night round it.
const PAGE: (f32, f32) = (1344.0, 800.0);
const LEAST: f32 = 0.84;
const MOST: f32 = 1.3;

/// The largest cover, in Compact points: Spotify's own pictures are 640 pixels across.
const LARGEST: f32 = 640.0;

/// What lies round the player, the words and what is at the page's foot, and how far in from the
/// page's sides the foot stands, in Compact points.
const PAD: f32 = 8.0;
const SIDE: f32 = 26.0;

/// The page's foot with the controls there: the playhead from one side to the other, and under it a row
/// with the song at its start, the transport in the middle and what stands with the volume at its end.
/// Over the playhead, between the two and under the row, in Compact points.
const ROW: f32 = 74.0;
const OVER_HEAD: f32 = 10.0;
const UNDER_HEAD: f32 = 8.0;
const UNDER_ROW: f32 = 8.0;

/// The buttons beside the volume, a size up from the bar's, between them, and between them and it.
const TOOL: f32 = 36.0;
const BETWEEN: f32 = 4.0;
const APART: f32 = 14.0;

/// What a long name keeps clear of the transport.
const CLEAR: f32 = 18.0;

/// The song's name and the line under it, in the row; without the controls it stands under the cover
/// (`UNDER_COVER`, and right under a card, whose reflection has faded out there), and its album has a line too.
const TITLE: f32 = 38.0;
const CREDITS: f32 = 22.0;
const ALBUM: f32 = 19.0;
const UNDER_COVER: f32 = 10.0;

/// The visualizer's strip. With the controls there it is the playhead's line, and without them it
/// stands on its own along the foot of the page.
pub(crate) const STRIP: f32 = 78.0;

/// How the page is shared out. Its foot has one height, and the cover all the rest.
struct Plan {
    /// The ruler for everything but the words and the corners.
    s: Scale,
    cover: f32,
    /// What the foot takes, with the gap over it.
    foot: f32,
    /// How wide the player is: all of the page, or what the words leave it.
    player: f32,
    words: f32,
}

impl Plan {
    fn of(app: &Tint, width: f32, height: f32) -> Plan {
        let plan = Plan::made(app, width, height, app.away());
        if !app.away() {
            return plan;
        }
        // The cover is as large as it is with the controls, and only moves: when it grew into the room they
        // leave, it was 57 hundredths of the window's height and not 50, and the owner found it too big.
        let own = app.scale();
        let under_the_toolbar = height + own.margin - own.px(TOOLBAR);
        let cover = Plan::made(app, width, under_the_toolbar, false).cover.min(plan.cover);
        Plan { cover, ..plan }
    }

    /// `away`: without the controls, as large as it all can be there.
    fn made(app: &Tint, width: f32, height: f32, away: bool) -> Plan {
        let own = app.scale();
        let s = own.by((width / PAGE.0).min(height / PAGE.1).clamp(LEAST, MOST));
        let pad = own.px(PAD);
        let words = if app.settings.split_lyrics { (width * 0.42).max(own.px(330.0)).round() } else { 0.0 };
        let player = width - pad * 2.0 - if words > 0.0 { words + pad } else { 0.0 };
        let (ring, below) = cover::room(app);
        let foot = if !away {
            s.px(OVER_HEAD) + wave::height(app, s) + s.px(UNDER_HEAD) + s.px(ROW) + s.px(UNDER_ROW)
        } else if strip(app) {
            s.px(OVER_HEAD) + s.px(STRIP)
        } else {
            0.0
        };
        let under = if away { under_cover(app, s) + s.px(TITLE) + s.px(CREDITS) + s.px(ALBUM) } else { 0.0 };
        let tallest = (height - pad * 2.0 - foot - under) / (ring + below);
        let widest = (player - own.px(40.0)) / ring;
        Plan { s, cover: tallest.min(widest).clamp(own.px(60.0), own.px(LARGEST)).floor(), foot, player, words }
    }
}

/// Whether the visualizer is a strip here, and not a ring round the cover.
pub(crate) fn strip(app: &Tint) -> bool {
    visualizer::shown(app, app.settings.cover == CoverShape::Card).1
}

fn under_cover(app: &Tint, s: Scale) -> f32 {
    if app.settings.cover == CoverShape::Card { 0.0 } else { s.px(UNDER_COVER) }
}

/// What the controls take of a page `width` by `height`, from its foot: what is said in passing stands over them.
pub(crate) fn foot(app: &Tint, width: f32, height: f32) -> f32 {
    app.scale().px(PAD) + Plan::of(app, width, height).foot
}

pub fn stage(app: &Tint, width: f32, height: f32, still: bool) -> El {
    let s = app.scale();
    let live = app.settings.background.now.kind.is_live();
    let pad = s.px(PAD);
    let plan = Plan::of(app, width, height);
    let inner = height - pad * 2.0 - plan.foot;

    let mut upper = row().h(inner).center_y().gap(pad).child(player(app, &plan, inner, still));
    if plan.words > 0.0 {
        upper = upper.child(slab(app, plan.words, inner));
    }
    // Keyed, as everything here is that has a sibling which comes and goes: Rune
    // knows an element without a key by its place among all of them, and would
    // take this page for another one when the controls round it are put away.
    let mut layout = col().key("stage-layout").size(width, height).px(pad).py(pad).child(upper);
    let side = s.px(SIDE - PAD);
    let wide = width - (pad + side) * 2.0;
    // The controls and the strip alone take each other's place: they come up from under the page's edge.
    let rises = |part: El| {
        let part = part.mx(side).mt(plan.s.px(OVER_HEAD));
        if still { part } else { part.transition(Transition::offset(0.0, s.px(24.0)).combined(Transition::opacity())) }
    };
    if !app.away() {
        layout = layout.child(rises(deck(app, plan.s, wide, still)));
    } else if strip(app) {
        let strip = visualizer::strip(app).key("visualizer-strip").size(wide, plan.s.px(STRIP));
        layout = layout.child(rises(row().key("stage-strip").child(strip)));
    }

    let corner = s.px(CORNER);
    let leave = pill(on_pane(live), corner)
        .key("leave")
        .w(corner)
        .justify_center()
        .role("button")
        .label(t("Back"))
        .help(t("Back"))
        .focusable(true)
        .hover_group_pointer()
        .press_scale(PRESSED)
        .on_press(|app: &mut Tint| app.nav.back())
        .child(sheen(corner / 2.0))
        .child(s.symbol(&DOWN, 16.0, 0.85));
    // Those on the right share one pill: one glass, not two.
    let right = pill(on_pane(live), corner).key("stage-corner").px(s.px(3.0)).gap(s.px(2.0));
    let right = right.child(screen(app)).child(beside(app));

    let panel = s.bare().key("stage").size(width, height).child(layout);
    if app.away() {
        return panel;
    }
    panel
        .child(leave.absolute(s.px(EDGE), s.px(EDGE)))
        .child(right.pin(None, Some(s.px(EDGE)), Some(s.px(EDGE)), None))
}

/// The cover in the middle of its part of the page, `height` tall, and under it the song while the
/// controls, which have it otherwise, are away.
fn player(app: &Tint, plan: &Plan, height: f32, still: bool) -> El {
    let s = plan.s;
    let column = col().key("stage-player").size(plan.player, height).center().child(cover::stand(app, plan.cover, still));
    if !app.away() {
        return column;
    }
    let widest = (plan.player - app.scale().px(40.0)).max(0.0);
    column.child(song(app, s, widest, true).mt(under_cover(app, s)))
}

/// The page's foot, `width` wide: the playhead, and under it one row, as on a desk and not in a hand.
fn deck(app: &Tint, s: Scale, width: f32, still: bool) -> El {
    let playhead = row().key("stage-playhead").h(wave::height(app, s)).child(progress(app, s, Placement::Stage, width, still));
    let transport = beside_the_panel(app, crate::transport::controls(app, s, Placement::Stage));
    // Both sides are as wide, so Play is in the middle of the window.
    let side = ((width - s.px(crate::transport::WIDE)) / 2.0 - s.px(APART)).max(0.0).floor();
    let room = side - s.px(TOOL) * 2.0 - s.px(BETWEEN) - s.px(APART);
    let tools = row()
        .center_y()
        .gap(s.px(BETWEEN))
        .children(queue_tool(app, s, TOOL, Side::Top))
        .children(devices_tool(app, s, TOOL, Side::Top));
    let sound = beside_the_panel(app, volume(app, s, Placement::Stage, volume::longest(s, room), still));
    let controls = row()
        .key("stage-row")
        .w(width)
        .h(s.px(ROW))
        .center_y()
        .child(row().w(side).child(song(app, s, (side - s.px(CLEAR)).max(0.0), false)))
        .child(spacer())
        .child(transport)
        .child(spacer())
        .child(row().w(side).center_y().justify_end().gap(s.px(APART)).child(tools).child(sound));
    col().key("stage-deck").w(width).gap(s.px(UNDER_HEAD)).pb(s.px(UNDER_ROW)).child(playhead).child(controls)
}

/// The title with the star beside it, the artists and the album, each opening its page: in the row of
/// controls, or `alone` under the cover, in the middle. Another song's rise into place as the last one's lift away.
fn song(app: &Tint, s: Scale, width: f32, alone: bool) -> El {
    let tall = s.px(TITLE) + s.px(CREDITS) + if alone { s.px(ALBUM) } else { 0.0 };
    let place = el().key("stage-song").size(width, tall);
    let Some(track) = &app.player.track else {
        let place = if alone { place.center() } else { place.center_y() };
        return place.child(s.label(t("Pick something to play"), 16.0, 500.0, SECONDARY));
    };
    // The star is as large beside the title in every window as it is there.
    let (star, grown) = (21.0, s.factor / app.scale().factor);
    let side = app.scale().px(star * grown + 7.0);
    let gap = s.px(10.0);
    // A long title is set smaller before it is cut: most fit at three quarters.
    let room = width - (side + gap) * if alone { 2.0 } else { 1.0 };
    let fits = room / (track.name.chars().count().max(1) as f32 * s.type_size(30.0) * 0.56);
    let size = (30.0 * fits.clamp(0.72, 1.0) * 2.0).round() / 2.0;
    let mut title = row().h(s.px(TITLE)).center_y().gap(gap).max_w(width);
    if alone {
        // As wide as the save button, so the title stays on the centre line.
        title = title.child(el().w(side));
    }
    let title = title
        .child(s.label(&track.name, size, 700.0, 0.96).shrink().truncate().role("heading").help_when_truncated(track.name.clone()))
        .child(like(app, track, star * grown).help_above());
    let words = col().absolute(0.0, 0.0).size(width, tall);
    // Across the column: its children sit on its centre line.
    let words = if alone { words.center_y() } else { words };
    let words = words.child(title).child(credits(app, s, track, width, alone));
    answering(place.child(names(&track.uri, s.px(14.0), words)), track, "like")
}

/// Who it is by and what it is on: one after the other, or one under the other with the song `alone`.
fn credits(app: &Tint, s: Scale, track: &Track, width: f32, alone: bool) -> El {
    let ink = tint(app);
    // The title may shrink a long way; these begin small, and stay fit to read.
    let words = |value: &str, size: f32, least: f32, weight: f32, opacity: f32| {
        label(value, s.type_size(size).max(app.scale().type_size(least)), weight, opacity)
    };
    let mut artists = row().h(s.px(CREDITS)).center_y().max_w(width);
    for (index, artist) in track.artists.iter().enumerate() {
        if index > 0 {
            artists = artists.child(words(", ", 16.0, 13.0, 500.0, 1.0).color(ink));
        }
        let name = words(&artist.name, 16.0, 13.0, 500.0, 1.0).color(ink).group_color(WHITE);
        artists = artists.child(link(format!("stage-artist-{index}"), name, artist.uri.clone(), None));
    }
    let album = track.album.as_ref().map(|album| {
        let name = words(&album.name, if alone { 13.5 } else { 15.0 }, 12.0, 400.0, 0.62).truncate().group_color(WHITE);
        link("stage-album", name, album.uri.clone(), Some(track.uri.clone())).shrink()
    });
    if alone {
        let album = album.map(|album| row().h(s.px(ALBUM)).center_y().max_w(width).child(album));
        return col().w(width).center_y().child(artists.clip_x()).children(album);
    }
    // The album gives way first: whose song it is, is asked more often than what it is on. Many names,
    // which would leave it three letters, have the line to themselves and fade out at its end. Names
    // that fit end before the fade.
    let letters: usize = track.artists.iter().map(|artist| artist.name.chars().count() + 2).sum();
    let many = letters as f32 * s.type_size(16.0) * 0.56 > width * 0.85;
    let (fade, album) = if many { (s.px(48.0), None) } else { (s.px(10.0), album) };
    let line = row().h(s.px(CREDITS)).center_y().max_w(width).child(artists.pr(fade).shrink().clip_fade_x_edges(0.0, fade));
    line.children(album.map(|album| {
        let dot = words("·", 15.0, 12.0, 400.0, 0.5).mr(fade);
        row().center_y().shrink_by(1000.0).min_w(0.0).clip_x().child(dot).child(album)
    }))
}

/// The words beside the player.
fn slab(app: &Tint, width: f32, height: f32) -> El {
    let s = app.scale();
    let corner = s.corner - s.px(4.0);
    let slab = el().key("stage-slab").size(width, height).radius(corner).clip_rounded(corner);
    // Frosted: a line waiting its turn is too faint to read against a crest of
    // light behind it, or against the ribs of fluted glass, which was tried here.
    let live = app.settings.background.now.kind.is_live();
    let slab = if app.away() { slab } else { slab.child(crate::theme::slab(live, corner)) };
    let slab = slab.child(lyrics::words(app, width, height, s.px(EDGE - PAD + CORNER)));
    if app.still.get() { slab } else { slab.transition(Transition::offset(s.px(40.0), 0.0).combined(Transition::opacity())) }
}

/// Shows the words beside the player, or puts them away.
fn beside(app: &Tint) -> El {
    let s = app.scale();
    let split = app.settings.split_lyrics;
    let tall = s.px(CORNER - 6.0);
    let ink = if split { 1.0 } else { 0.78 };
    row()
        .key("toggle-lyrics")
        .h(tall)
        .px(s.px(11.0))
        .radius(tall / 2.0)
        .center()
        .gap(s.px(6.0))
        .fill(if split { accent().alpha(0.3) } else { WHITE.alpha(0.0) })
        .role("button")
        .label(t("Lyrics"))
        .help(if split { t("Hide lyrics") } else { t("Show lyrics") })
        .focusable(true)
        .checked(split)
        .hover_group_pointer()
        .press_scale(PRESSED)
        .on_press(|app: &mut Tint| app.settings.split_lyrics ^= true)
        .child(sheen(tall / 2.0))
        .child(s.symbol(&CAPTION, 14.0, ink))
        .child(s.label(t("Lyrics"), 12.0, 600.0, ink))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{Backend, Intent, State};
    use crate::model::{AlbumRef, ArtistRef, Line, Lyrics};
    use crate::player::{Disconnect, Notice};

    struct Nobody;

    impl Backend for Nobody {
        fn send(&mut self, _: &mut State, _: Intent) {}
    }

    /// The stage, the lyrics, the bar and every notice, asked for in Ukrainian.
    #[test]
    fn every_sentence_of_the_player_has_a_translation() {
        let mut app = Tint::new(Nobody);
        let song = Track {
            uri: "spotify:track:1".into(),
            name: "Made up".into(),
            artists: vec![ArtistRef { uri: None, name: "Nobody".into() }],
            album: Some(AlbumRef { uri: None, name: "Nothing".into() }),
            duration_ms: 200_000.0,
            explicit: false,
            art: None,
            playable: true,
        };
        let line = |at_ms: f64, text: &str| Line { at_ms, text: text.into() };
        let known = [
            Lyrics::None,
            Lyrics::Loading,
            Lyrics::Missing,
            Lyrics::Instrumental,
            Lyrics::Failed("Playback failed".into()),
            Lyrics::Plain(vec!["La".into()]),
            Lyrics::Synced(vec![line(0.0, "La"), line(9_000.0, "")]),
        ];
        let reasons = [
            Disconnect::Pairing { device: "Made up".into() },
            Disconnect::Rejected { message: String::new() },
            Disconnect::Expired,
            Disconnect::Lost,
        ];
        let mut missed = crate::words::untranslated(|| {
            for (index, lyrics) in known.iter().enumerate() {
                app.player.lyrics = lyrics.clone();
                app.player.track = (index % 3 != 0).then(|| song.clone());
                app.player.liked = [None, Some(true), Some(false)][index % 3];
                app.player.volume_available = index % 2 == 0;
                app.player.volume = if index % 4 == 0 { 0.0 } else { 0.5 };
                app.settings.cover = if index % 2 == 0 { CoverShape::Disc } else { CoverShape::Card };
                app.settings.split_lyrics = index != 1;
                app.follow.astray(index % 2 == 0);
                for still in [false, true] {
                    app.still.set(still);
                    drop(stage(&app, 1200.0, 800.0, still));
                    drop(lyrics_page(&app, 1200.0, 700.0));
                    drop(crate::player::bar::bar(&app, 1200.0, still));
                }
                drop(cover::options(&app));
            }
            for notice in reasons.map(|reason| Notice::Disconnected { reason, signing_in: false }).into_iter().chain([Notice::Error("x".into()), Notice::Message("x".into())]) {
                app.player.notice = Some(notice);
                drop(crate::player::notice::notice(&app, 1200.0));
            }
            drop(tv::shown(&app));
        });
        // The one sentence that came from the host and not from here.
        missed.retain(|words| words != "Playback failed");
        assert!(missed.is_empty(), "not in Ukrainian: {missed:#?}");
    }
}
