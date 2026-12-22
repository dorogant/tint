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

use crate::app::Tint;
use crate::components::pill;
use crate::connect::{beside_the_panel, devices_tool, queue_tool};
use crate::controls::{PRESSED, sheen};
use crate::fx;
use crate::icons::{CAPTION, DOWN, SCREEN};
use crate::library::song::answering;
use crate::model::Track;
use crate::motion::names;
use crate::player::bar::{like, link};
use crate::player::progress::{STAGE_HEIGHT, progress};
use crate::player::volume::{LONG, volume};
use crate::settings::CoverShape;
use crate::theme::{SECONDARY, Scale, WHITE, accent, ink, label, on_pane, on_words};
use crate::transport::Placement;
use crate::visualizer;
use crate::words::t;
use rune::{Color, El, Side, Transition, Tx, col, el, row, spacer, text};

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

/// Opens the choice of what the words are set in, and says it with two letters of that face.
fn faces(app: &Tint) -> El {
    let s = app.scale();
    let side = s.px(CORNER - 6.0);
    let open = app.toolbar.face;
    let light = sheen(side / 2.0);
    let light = if open { light.group_opacity(1.0, 1.0) } else { light };
    let letters = text("Aa").font(app.settings.face.words(s.type_size(13.0))).color(ink(if open { 1.0 } else { 0.85 }));
    let button = el()
        .key("lyrics-face")
        .size(side, side)
        .radius(side / 2.0)
        .center()
        .role("button")
        .label(t("Lyrics font"))
        .expanded(open)
        .focusable(true)
        .hover_group_pointer()
        .press_scale(PRESSED)
        .on_press(|app: &mut Tint| {
            let open = !app.toolbar.face;
            app.toolbar.close();
            app.toolbar.face = open;
        })
        .child(light)
        .child(letters);
    if open { button } else { button.help(t("Lyrics font")) }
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
    let tools = pill(on_words(live), corner).key("stage-corner").px(s.px(3.0)).gap(s.px(2.0)).child(faces(app)).child(screen(app));
    page.child(tools.pin(None, Some(s.px(EDGE)), Some(s.px(EDGE)), None))
}

/// The heights of what stands under the cover on a page with room for all of it, in Compact
/// points: the song's three lines, and the box the transport and the volume are given.
/// The page is laid out round these and round `STAGE_HEIGHT`, never round what is drawn there.
const TITLE: f32 = 36.0;
const ARTISTS: f32 = 20.0;
const ALBUM: f32 = 18.0;
const TRANSPORT: f32 = 62.0;
const VOLUME: f32 = 22.0;

/// The two buttons at the ends of the volume's row, a size up from the bar's.
const TOOL: f32 = 30.0;

/// The gaps between them: under the cover (none for a card, whose reflection has faded out
/// where the words begin), over the artists, under the song, and between the controls.
const UNDER_COVER: f32 = 10.0;
const UNDER_TITLE: f32 = 3.0;
const UNDER_SONG: f32 = 14.0;
const BETWEEN: f32 = 8.0;

/// The visualizer's strip along the foot of the page, and the gap over it. In a
/// low window it gives way until the cover has `SMALLEST`, and under `LOW` it goes.
const STRIP: (f32, f32) = (84.0, 12.0);
const LOW: f32 = 40.0;
const SMALLEST: f32 = 150.0;

/// How small everything but the cover may get.
const LEAST: f32 = 0.78;

/// How the page is shared out. The cover leads it at every height: in a window too low for
/// everything at full size, all of it shrinks together, as a tall window seen from further
/// away, and only below `LEAST` does the cover give way alone.
struct Plan {
    /// The ruler for everything but the cover.
    s: Scale,
    cover: f32,
    strip: Option<f32>,
}

impl Plan {
    /// For a player `width` by `height` with the strip under it.
    fn of(app: &Tint, width: f32, height: f32) -> Plan {
        let s = app.scale();
        let (ring, foot) = cover::room(app);
        let (_, strip) = visualizer::shown(app, app.settings.cover == CoverShape::Card);
        // With the controls away the cover has their room, and may grow larger. Beside the
        // words it stays smaller, and what is under it doesn't grow into the difference.
        let full = if app.away() { 520.0 } else { 420.0 };
        let largest = if app.settings.split_lyrics { full * 0.86 } else { full };
        let under = |s: Scale| song_height(s) + under_cover(app, s) + if app.away() { 0.0 } else { controls_height(s) };
        let band = if strip { STRIP.0 + STRIP.1 } else { 0.0 };
        let whole = s.px(full) * (ring + foot) + under(s) + s.px(band);
        let own = s.by((height / whole).clamp(LEAST, 1.0));

        let cover = |strip: f32| (height - under(own) - strip) / (ring + foot);
        let tall = own.px(STRIP.0) - (s.px(SMALLEST) - cover(own.px(STRIP.0) + own.px(STRIP.1))).max(0.0) * (ring + foot);
        let strip = (strip && tall >= s.px(LOW)).then(|| tall.floor());
        let widest = (width - s.px(40.0)).max(0.0) / ring;
        let cover = cover(strip.map_or(0.0, |tall| tall + own.px(STRIP.1)));
        Plan { s: own, cover: cover.min(widest).clamp(s.px(60.0), s.px(largest)).floor(), strip }
    }
}

fn under_cover(app: &Tint, s: Scale) -> f32 {
    if app.settings.cover == CoverShape::Card { 0.0 } else { s.px(UNDER_COVER) }
}

fn song_height(s: Scale) -> f32 {
    s.px(TITLE) + s.px(UNDER_TITLE) + s.px(ARTISTS) + s.px(ALBUM)
}

/// The playhead, the transport and the volume, and the gaps over each.
fn controls_height(s: Scale) -> f32 {
    s.px(UNDER_SONG) + s.px(STAGE_HEIGHT) + s.px(BETWEEN) + s.px(TRANSPORT) + s.px(BETWEEN) + s.px(VOLUME)
}

/// What lies round the player, the words and the strip, in Compact points.
const PAD: f32 = 8.0;

pub fn stage(app: &Tint, width: f32, height: f32, still: bool) -> El {
    let s = app.scale();
    let live = app.settings.background.now.kind.is_live();
    let split = app.settings.split_lyrics;
    let pad = s.px(PAD);
    let right = (width * 0.42).max(s.px(330.0)).round();
    let left = width - pad * 2.0 - if split { right + pad } else { 0.0 };
    let plan = Plan::of(app, left, height - pad * 2.0);
    let gap = plan.s.px(STRIP.1);
    let inner = height - pad * 2.0 - plan.strip.map_or(0.0, |tall| tall + gap);

    let mut upper = row().h(inner).center_y().gap(pad).child(player(app, &plan, left, inner, still));
    if split {
        upper = upper.child(slab(app, right, inner));
    }
    // Keyed, as everything here is that has a sibling which comes and goes: Rune
    // knows an element without a key by its place among all of them, and would
    // take this page for another one when the controls round it are put away.
    let mut layout = col().key("stage-layout").size(width, height).px(pad).py(pad).gap(gap).child(upper);
    if let Some(tall) = plan.strip {
        let side = s.px(24.0);
        let mut strip = row().key("stage-strip").px(side).child(visualizer::strip(app, width - pad * 2.0 - side * 2.0, tall));
        if !still {
            strip = strip.transition(Transition::offset(0.0, s.px(24.0)).combined(Transition::opacity()));
        }
        layout = layout.child(strip);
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
    // Those on the right share one pill: one glass, not three.
    let right = pill(on_pane(live), corner).key("stage-corner").px(s.px(3.0)).gap(s.px(2.0));
    let right = right.children(split.then(|| faces(app))).child(screen(app)).child(beside(app));

    let panel = s.bare().key("stage").size(width, height).child(layout);
    if app.away() {
        return panel;
    }
    panel
        .child(leave.absolute(s.px(EDGE), s.px(EDGE)))
        .child(right.pin(None, Some(s.px(EDGE)), Some(s.px(EDGE)), None))
}

/// How wide the playhead is: this much of the cover, within these Compact points.
const PLAYHEAD: f32 = 1.3;
const WIDE: (f32, f32) = (360.0, 500.0);

/// The cover, the song and its controls, in a column `width` by `height`.
fn player(app: &Tint, plan: &Plan, width: f32, height: f32, still: bool) -> El {
    let s = plan.s;
    let widest = (width - app.scale().px(40.0)).max(0.0);
    let part = |key: &str, height: f32| row().key(key).size(widest, s.px(height)).center();
    let column = col()
        .key("stage-player")
        .size(width, height)
        .center()
        .child(cover::stand(app, plan.cover, still))
        .child(song(app, s, widest).mt(under_cover(app, s)));
    if app.away() {
        return column;
    }
    let long = (plan.cover * PLAYHEAD).clamp(s.px(WIDE.0), s.px(WIDE.1)).min(widest).round();
    let playhead = progress(app, s, Placement::Stage, long, still);
    let transport = beside_the_panel(app, crate::transport::controls(app, s, Placement::Stage));
    // The volume in the middle, and under the ends of the playhead what comes next and where it
    // plays. Their hints go inwards, where there is room for them.
    let place = || el().size(s.px(TOOL), s.px(TOOL));
    let sound = row()
        .w(long)
        .center_y()
        .child(place().children(queue_tool(app, s, TOOL, Side::Right)))
        .child(spacer())
        .child(beside_the_panel(app, volume(app, s, Placement::Stage, s.px(LONG), still)))
        .child(spacer())
        .child(place().children(devices_tool(app, s, TOOL, Side::Left)));
    column
        .child(part("stage-playhead", STAGE_HEIGHT).mt(s.px(UNDER_SONG)).child(playhead))
        .child(part("stage-transport", TRANSPORT).mt(s.px(BETWEEN)).child(transport))
        .child(part("stage-volume", VOLUME).mt(s.px(BETWEEN)).child(sound))
}

/// The title with the star beside it, the artists and the album, each opening
/// its page. Another song's rise into place as the last one's lift away.
fn song(app: &Tint, s: Scale, width: f32) -> El {
    let tall = song_height(s);
    let place = el().key("stage-song").size(width, tall);
    let Some(track) = &app.player.track else {
        return place.center().child(s.label(t("Pick something to play"), 15.0, 500.0, SECONDARY));
    };
    let side = app.scale().px(27.0);
    // A long title is set smaller before it is cut: most fit at three quarters.
    let room = width - (side + s.px(10.0)) * 2.0;
    let fits = room / (track.name.chars().count().max(1) as f32 * s.type_size(28.0) * 0.56);
    let size = (28.0 * fits.clamp(0.72, 1.0) * 2.0).round() / 2.0;
    let title = row()
        .h(s.px(TITLE))
        .center_y()
        .gap(s.px(10.0))
        .max_w(width)
        // As wide as the save button, so the title stays on the centre line.
        .child(el().w(side))
        .child(s.label(&track.name, size, 700.0, 0.96).shrink().truncate().role("heading").help_when_truncated(track.name.clone()))
        .child(like(app, track, 20.0));
    let words = col()
        .absolute(0.0, 0.0)
        .size(width, tall)
        // Across the column: its children sit on its centre line.
        .center_y()
        .child(title)
        .child(credits(app, s, track, width));
    answering(place.child(names(&track.uri, s.px(14.0), words)), track, "like")
}

fn credits(app: &Tint, s: Scale, track: &Track, width: f32) -> El {
    let ink = tint(app);
    // The title may shrink a long way; these begin small, and stay fit to read.
    let words = |value: &str, size: f32, least: f32, weight: f32, opacity: f32| {
        label(value, s.type_size(size).max(app.scale().type_size(least)), weight, opacity)
    };
    let mut artists = row().h(s.px(ARTISTS)).mt(s.px(UNDER_TITLE)).center_y().max_w(width).clip_x();
    for (index, artist) in track.artists.iter().enumerate() {
        if index > 0 {
            artists = artists.child(words(", ", 15.0, 13.0, 500.0, 1.0).color(ink));
        }
        let name = words(&artist.name, 15.0, 13.0, 500.0, 1.0).color(ink).group_color(WHITE);
        artists = artists.child(link(format!("stage-artist-{index}"), name, artist.uri.clone(), None));
    }
    let credits = col().w(width).center_y().child(artists);
    let Some(album) = &track.album else { return credits };
    let name = words(&album.name, 12.5, 11.5, 400.0, 0.62).truncate().group_color(WHITE);
    let album = link("stage-album", name, album.uri.clone(), Some(track.uri.clone())).shrink();
    credits.child(row().h(s.px(ALBUM)).center_y().max_w(width).child(album))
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
                drop(lyrics::options(&app));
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
