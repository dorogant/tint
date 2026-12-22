//! The bottom bar (`MiniPlayerView` on the Mac): transport on the left, the
//! playing song in the centre, and on the right its words, what comes next, where it
//! plays and how loud.

use crate::app::{Intent, Tint};
use crate::connect::{TOOL, beside_the_panel, devices_tool, lyrics_tool, queue_tool};
use crate::fx::On;
use crate::icons::{ADD, SAVED, UP};
use crate::library::song::{answering, keep};
use crate::model::Track;
use crate::motion::{BOUNCE, answers, names, replaces};
use crate::navigation::{Service, Surface};
use crate::player::progress::{Progress, progress};
use crate::player::volume::{LONG, SHORT, Volume, volume};
use crate::playing::cover::{flying, picture};
use crate::theme::{BLACK, SECONDARY, TERTIARY, WHITE, accent};
use crate::transport::Placement;
use crate::words::t;
use rune::{El, Side, Tx, col, el, icon, row, spacer};

/// What the playback controls keep between view builds.
#[derive(Default)]
pub struct BarState {
    pub progress: Progress,
    pub volume: Volume,
}

/// The bar's height in Compact points.
pub const HEIGHT: f32 = 76.0;

/// What the transport takes, on the left, and the speaker with its slider on the right.
const TRANSPORT: f32 = 200.0;
const SPEAKER: f32 = 32.0;
/// Between the buttons beside the volume, and between them and it.
const BETWEEN: f32 = 2.0;
const APART: f32 = 12.0;
/// The width under which the song's name comes before its place on the centre line and
/// before a long slider, and takes what those give.
const NARROW: f32 = 300.0;

pub fn bar(app: &Tint, width: f32, still: bool) -> El {
    let s = app.scale();
    let gap = s.px(16.0);
    let tools = s.px(TOOL) * 3.0 + s.px(BETWEEN) * 2.0;
    // Both sides are as wide as the wider, so the song sits on the window's centre line, under
    // the toolbar's switcher.
    let (left, right) = (s.px(TRANSPORT), tools + s.px(APART) + s.px(SPEAKER + LONG));
    // Four gaps between the five parts of the row, and the bar's inset at each end.
    let middle = width - right * 2.0 - gap * 6.0;
    let lacks = (s.px(NARROW) - middle).max(0.0);
    let from_left = lacks.min(right - left);
    let from_slider = (lacks - from_left).min(s.px(LONG - SHORT));
    let middle = (middle + from_left + from_slider).clamp(0.0, s.px(560.0));
    let (left, right) = (right - from_left, right - from_slider);
    // The library runs on under it. The words end above it.
    let on = if app.nav.surface() == Surface::Library { On::DRAWN } else { On::BACKGROUND };
    let tools = row()
        .center_y()
        .gap(s.px(BETWEEN))
        .child(lyrics_tool(app, s))
        .children(queue_tool(app, s, TOOL, Side::Top))
        .children(devices_tool(app, s, TOOL, Side::Top));
    let transport = beside_the_panel(app, crate::transport::controls(app, s, Placement::Mini));
    let sound = beside_the_panel(app, volume(app, s, Placement::Mini, s.px(LONG) - from_slider, still));
    s.floating(on).key("bar").size(width, s.px(HEIGHT)).justify_center().child(
        row()
            .w(width)
            .px(gap)
            .gap(gap)
            .center_y()
            .child(row().w(left).child(transport))
            .child(spacer())
            .child(now_playing(app, middle, still))
            .child(spacer())
            .child(row().w(right).center_y().justify_end().gap(s.px(APART)).child(tools).child(sound)),
    )
}

fn now_playing(app: &Tint, width: f32, still: bool) -> El {
    let s = app.scale();
    let Some(track) = &app.player.track else {
        return row().key("bar-idle").w(width).center().child(s.label(t("Pick something to play"), 13.0, 400.0, SECONDARY));
    };
    let art = s.px(48.0);
    let column = (width - art - s.px(12.0)).max(0.0);
    // Under the pointer the cover shows that a click opens Now Playing, where it flies to.
    let open = el()
        .key("open-player")
        .size(art, art)
        .radius(s.px(7.0))
        .role("button")
        .label(t("Now Playing"))
        .help(t("Now Playing"))
        .help_above()
        .focusable(true)
        .hover_group()
        .hover_scale(1.03)
        .press_scale(0.96)
        .shadow(1.5, 3.0, BLACK.alpha(0.25))
        .on_press(|app: &mut Tint| app.nav.show(Surface::NowPlaying))
        // Cut to its corners by the frame that flies and not by the picture in it: only the
        // frame's own go from the round of Now Playing's disc to these on the way.
        .child(flying(app, el().key("bar-cover").size(art, art).radius(s.px(7.0)).clip_rounded(s.px(7.0)).child(picture(app, "bar", art, 0.0))))
        .child(
            el().size(art, art)
                .radius(s.px(7.0))
                .center()
                .fill(BLACK.alpha(0.38))
                .absolute(0.0, 0.0)
                .group_opacity(0.0, 1.0)
                .child(s.symbol(&UP, 16.0, 1.0)),
        );
    let headline = row()
        .w(column)
        .h(s.px(22.0))
        .center_y()
        .gap(s.px(4.0))
        .child(el().grow(1.0).min_w(0.0).clip_x().child(names(&track.uri, s.px(8.0), details(app, track).w_full())))
        .child(like(app, track, 15.0).help_above());
    let song = row()
        .key("bar-song")
        .w(width)
        .center_y()
        .gap(s.px(12.0))
        .hover_group()
        .child(open)
        .child(
            col().gap(s.px(3.0))
                .w(column)
                .child(headline)
                .child(progress(app, s, Placement::Mini, column, still)),
        );
    answering(song, track, "like")
}

/// The title, which opens the album, and the artists, each opening their page. Where there is
/// no room for both the artists fade out first, and only then the title is cut short.
fn details(app: &Tint, track: &Track) -> El {
    let s = app.scale();
    let title = link(
        "bar-title",
        s.label(&track.name, 13.0, 600.0, 1.0).truncate(),
        track.album.as_ref().and_then(|album| album.uri.clone()),
        Some(track.uri.clone()),
    );
    let mut artists = row().center_y().child(s.label("·", 13.0, 400.0, TERTIARY).mx(s.px(8.0)));
    for (index, artist) in track.artists.iter().enumerate() {
        if index > 0 {
            artists = artists.child(s.label(", ", 12.0, 400.0, SECONDARY));
        }
        let name = s.label(&artist.name, 12.0, 400.0, SECONDARY).group_color(WHITE);
        artists = artists.child(link(format!("bar-artist-{index}"), name, artist.uri.clone(), None));
    }
    // Names that fit end before the fade.
    let fade = s.px(14.0);
    let artists = artists.key("bar-artists").pr(fade).shrink_by(1000.0).clip_fade_x_edges(0.0, fade);
    row().center_y().child(title.shrink()).child(artists)
}

/// Text that opens `uri`. With no URI it asks the backend for the album of
/// `album_of`, when there is one, and is otherwise plain text.
pub(crate) fn link(key: impl Into<String>, body: El, uri: Option<String>, album_of: Option<String>) -> El {
    let target = el().key(key.into()).hover_group_pointer().child(body);
    match (uri, album_of) {
        (Some(uri), _) => target.role("link").focusable(true).on_press(move |app: &mut Tint| {
            app.nav.open(&uri);
        }),
        (None, Some(track)) => target.role("link").focusable(true).on_press(move |app: &mut Tint, tx: &mut Tx| {
            app.send(tx, Intent::OpenAlbumOf(track.clone()));
        }),
        (None, None) => target,
    }
}

/// Keeps the playing song. YouTube Music's page has a like of its own, on or
/// off: this presses it. It keeps its room while the page hasn't said which, so
/// the title does not move when it does.
pub fn like(app: &Tint, track: &Track, size: f32) -> El {
    if app.player.service != Service::YouTubeMusic {
        return keep(app, "like", track, size, true);
    }
    let s = app.scale();
    let side = s.px(size + 7.0);
    let frame = el().key("like").size(side, side).center().radius(side / 2.0);
    let Some(liked) = app.player.liked else {
        return frame;
    };
    let name = if liked { t("Remove from Liked Songs") } else { t("Save to Liked Songs") };
    let glyph = if liked { icon(&SAVED, s.px(size)).color(accent()) } else { s.symbol(&ADD, size, 0.62) };
    let glyph = replaces(if liked { &SAVED } else { &ADD }, answers(app, "like", BOUNCE, glyph));
    let uri = track.uri.clone();
    frame
        .role("button")
        .label(name)
        .help(name)
        .focusable(true)
        .checked(liked)
        .hover_fill(WHITE.alpha(0.06))
        .press_scale(0.9)
        .on_press(move |app: &mut Tint, tx: &mut Tx| {
            app.answer(tx, "like");
            app.send(tx, Intent::SetLiked { uri: uri.clone(), liked: !liked });
        })
        .child(glyph)
}
