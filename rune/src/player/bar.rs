//! The bottom bar (`MiniPlayerView` on the Mac): transport on the left, the
//! playing song in the centre, and on the right its words, what comes next, where it
//! plays and how loud.
//!
//! It is the player folded up. A press anywhere on it that is on none of its controls opens
//! Now Playing, where its cover flies to: there is no other button for that in the window.

use crate::app::{Intent, State, Tint};
use crate::connect::{TOOL, beside_the_panel, devices_tool, lyrics_tool, queue_tool};
use crate::fx::On;
use crate::icons::{ADD, SAVED, UP};
use crate::library::leads;
use crate::library::song::{answering, keep};
use crate::model::Track;
use crate::motion::{BOUNCE, answers, names, replaces};
use crate::navigation::{Service, Surface};
use crate::player::advert;
use crate::player::progress::{Progress, progress};
use crate::player::volume::{LONG, SHORT, Volume, volume};
use crate::playing::cover::{flying, picture};
use crate::theme::{BLACK, SECONDARY, TERTIARY, WHITE, accent};
use crate::transport::{Placement, mark};
use crate::words::t;
use rune::{El, Side, Tx, WakeKey, col, el, icon, row, spacer};

const WAKE: WakeKey = WakeKey::new(0x7469_6e74_000d);

/// What the playback controls keep between view builds.
#[derive(Default)]
pub struct BarState {
    pub progress: Progress,
    pub volume: Volume,
    rest: Option<Rest>,
}

/// The pointer, since it pressed the bar and the player opened under it.
struct Rest {
    at: (f32, f32),
    since: f64,
}

/// The bar's height in Compact points.
pub const HEIGHT: f32 = 76.0;

/// What the transport takes, on the left, and the speaker with its slider on the right.
const TRANSPORT: f32 = 200.0;
const SPEAKER: f32 = 32.0;
/// Between the buttons beside the volume, and between them and it.
const BETWEEN: f32 = 2.0;
const APART: f32 = 12.0;
/// How near a control a press was still meant for it, in Compact points, and nearer than that for what
/// lies closer together, among the song's own.
const NEAR: f32 = 7.0;
const NEARER: f32 = 4.0;
/// The width under which the song's name comes before the air round it, its place on the centre
/// line and a long slider, and takes what those give, in that order.
const NARROW: f32 = 300.0;

/// The glass the bar lies on, by itself: it comes and goes at other times than what is on it.
pub fn glass(app: &Tint, width: f32) -> El {
    let s = app.scale();
    // The library runs on under it. The words end above it.
    let on = if app.nav.surface() == Surface::Library { On::DRAWN } else { On::BACKGROUND };
    s.floating(on).key("bar-glass").size(width, s.px(HEIGHT))
}

pub fn bar(app: &Tint, width: f32, still: bool) -> El {
    let s = app.scale();
    let gap = s.px(16.0);
    let tools = s.px(TOOL) * 3.0 + s.px(BETWEEN) * 2.0;
    // Both sides are as wide as the wider, so the song sits on the window's centre line, under
    // the search field in the toolbar.
    let (left, right) = (s.px(TRANSPORT), tools + s.px(APART) + s.px(SPEAKER + LONG) + s.px(APART + TOOL));
    // Two gaps at each side of the song, of which one can go, and the bar's inset at each end.
    let middle = width - right * 2.0 - gap * 6.0;
    let lacks = (s.px(NARROW) - middle).max(0.0);
    let from_air = lacks.min(gap * 2.0);
    let from_left = (lacks - from_air).min(right - left);
    let from_slider = (lacks - from_air - from_left).min(s.px(LONG - SHORT));
    let middle = (middle + from_air + from_left + from_slider).clamp(0.0, s.px(560.0));
    let (left, right) = (right - from_left, right - from_slider);
    let tools = row()
        .center_y()
        .gap(s.px(BETWEEN))
        .child(lyrics_tool(app, s))
        .children(queue_tool(app, s, TOOL, Side::Top))
        .children(devices_tool(app, s, TOOL, Side::Top));
    let transport = beside_the_panel(app, crate::transport::controls(app, s, Placement::Mini));
    let sound = beside_the_panel(app, volume(app, s, Placement::Mini, s.px(LONG) - from_slider, still));
    let tools = row().center_y().gap(s.px(APART)).child(tools).child(sound);
    let near = s.px(NEAR);
    let light = el().key("bar-light").absolute(0.0, 0.0).size(width, s.px(HEIGHT)).radius(s.corner);
    let light = light.fill(WHITE.alpha(0.035)).group_opacity(0.0, 1.0);
    col()
        .key("bar")
        .size(width, s.px(HEIGHT))
        .radius(s.corner)
        .justify_center()
        .hover_group_pointer()
        .press_group()
        .on_background_press(open)
        .child(light)
        .child(
            row()
                .w(width)
                .px(gap)
                .center_y()
                .child(row().w(left).child(apart(transport, near)))
                .child(spacer())
                .child(now_playing(app, middle, still))
                .child(spacer())
                .child(row().w(right).center_y().justify_end().gap(s.px(APART)).child(apart(tools, near)).child(handle(app))),
        )
}

/// The bar opens into the player.
fn open(app: &mut Tint, tx: &mut Tx) {
    app.open_player(tx);
}

/// What the bar and the player both have, and the toolbar's tools, which are there on every page.
const STAYS: [&str; 13] = [
    "shuffle", "previous", "play", "next", "repeat", "like", "mute", "volume", "tool-queue", "tool-devices", "tool-visuals", "tool-appearance",
    "tool-settings",
];

impl Tint {
    /// Shows Now Playing, for a press on what leads there or for a key.
    pub(crate) fn open_player(&mut self, tx: &mut Tx) {
        self.show_over(Surface::NowPlaying, tx);
        let since = tx.clock();
        self.bar.rest = tx.press_point().map(|press| Rest { at: (press.window_x, press.window_y), since });
        tx.wake_at_key(WAKE, since + TAP);
    }

    /// Shows the player or the words over the page that was open.
    pub(crate) fn show_over(&mut self, surface: Surface, tx: &mut Tx) {
        self.toolbar.close();
        self.nav.show(surface);
        if tx.focus_visible() { self.hand_on("back", tx) } else { tx.blur() }
    }

    /// Back, wherever one is. The player folds up into the bar, and the keyboard goes there with it.
    pub(crate) fn go_back(&mut self, tx: &mut Tx) {
        let from = self.nav.surface();
        self.toolbar.close();
        if crate::welcome::lies_over(self) {
            return crate::welcome::step_aside(self);
        }
        self.nav.back();
        if from != Surface::Library && tx.focus_visible() {
            self.hand_on(if from == Surface::Lyrics { "bar-lyrics" } else { "bar-open" }, tx);
        }
    }

    /// As one page gives way to another the keyboard stays with what both have, and goes `to` this from
    /// anything else. Left to itself it went on to Settings, which the next Return opened.
    fn hand_on(&self, to: &str, tx: &mut Tx) {
        let bar = self.nav.surface() != Surface::NowPlaying;
        let there = |key: &&str| STAYS.contains(key) || bar && (key.starts_with("bar-") || matches!(*key, "open-player" | "progress"));
        let key = tx.focused().filter(there).unwrap_or(to).to_owned();
        tx.focus(key, true);
    }
}

/// How far a pointer may go, each way, and still rest where it was, in Compact points.
const STIR: f32 = 12.0;

/// How long a second tap may take, in seconds. A finger rests on nothing in between.
const TAP: f64 = 0.5;

/// What lies under the pointer until it moves on from where it pressed the bar. The player has its own
/// controls there, and it was never put on them: a second click, which is a habit, skipped the song or
/// turned the volume all the way up, and a hint said what that was for as long as one leaned back to look.
pub(crate) fn resting(app: &Tint) -> Option<El> {
    let (x, y) = app.bar.rest.as_ref()?.at;
    let side = app.scale().px(STIR) * 2.0;
    let place = el().key("bar-rest").absolute(x - side / 2.0, y - side / 2.0).size(side, side).a11y_hidden();
    // What flies there from the bar is drawn over the window, and this over that.
    let place = place.raise().on_background_press(|_: &mut Tint, tx: &mut Tx| tx.live_only());
    Some(place.on_hover_change(|app: &mut Tint, inside, tx: &mut Tx| {
        if inside { tx.live_only() } else { app.bar.rest = None }
    }))
}

/// Run from `poll`. True when the pointer was gone before anything could lie under it, or the player is.
pub(crate) fn tick(state: &mut State, now: f64, tx: &Tx) -> bool {
    let Some(rest) = &state.bar.rest else { return false };
    let over = state.nav.surface() != Surface::NowPlaying || now - rest.since >= TAP && !tx.is_hovered("bar-rest");
    if over {
        state.bar.rest = None;
    }
    over
}

/// `controls` on the bar. The pointer among them lights only what it is on and not the bar, and a press
/// that is off one of them by less than `near` was meant for it: it opens nothing.
fn apart(controls: El, near: f32) -> El {
    let ground = el().pin(Some(-near), Some(-near), Some(-near), Some(-near)).a11y_hidden();
    let ground = ground.on_background_press(|_: &mut Tint, tx: &mut Tx| tx.live_only());
    row().center_y().hover_alone().child(ground).child(controls)
}

/// What shows that the bar opens, at its end, and opens it for the keyboard. It is lit and gives
/// way with the bar round it, wherever that is pointed at and pressed.
fn handle(app: &Tint) -> El {
    let s = app.scale();
    let side = s.px(TOOL);
    let plate = el().key("bar-open-light").absolute(0.0, 0.0).size(side, side).radius(side / 2.0);
    let plate = plate.fill(WHITE.alpha(0.09)).group_opacity(0.0, 1.0);
    let face = el().size(side, side).center().group_press_scale(0.9).child(plate).child(mark(&UP, s.px(16.0), false, true));
    el().key("bar-open")
        .size(side, side)
        .radius(side / 2.0)
        .role("button")
        .label(t("Now Playing"))
        .help(t("Now Playing"))
        .help_above()
        .focusable(true)
        .press_scale(0.9)
        .on_press(open)
        .child(face)
}

fn now_playing(app: &Tint, width: f32, still: bool) -> El {
    let s = app.scale();
    let Some(track) = &app.player.track else {
        return row().key("bar-idle").w(width).center().child(s.label(t("Pick something to play"), 13.0, 400.0, SECONDARY));
    };
    let art = s.px(48.0);
    let column = (width - art - s.px(12.0)).max(0.0);
    // Under the pointer the cover shows that a click opens Now Playing, where it flies to.
    let cover = el()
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
        .on_press(open)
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
    let (star, gap) = (15.0, s.px(4.0));
    let room = (column - gap - s.px(star + 7.0)).max(0.0);
    let headline = row()
        .w(column)
        .h(s.px(22.0))
        .center_y()
        .gap(gap)
        .child(el().grow(1.0).min_w(0.0).clip_x().child(names(&track.uri, s.px(8.0), details(app, track, room).w_full())))
        .child(apart(like(app, track, star).help_above(), s.px(NEARER)));
    let song = row()
        .key("bar-song")
        .w(width)
        .center_y()
        .gap(s.px(12.0))
        .child(cover)
        .child(
            col().gap(s.px(3.0))
                .w(column)
                .child(headline)
                .child(apart(progress(app, s, Placement::Mini, column, still), s.px(NEARER))),
        );
    answering(song, track, "like")
}

/// The capsule beside an advertisement's title, and its letters, in Compact points.
const MARK: (f32, f32) = (18.0, 11.0);
/// The least of that title there is any use in: "Br…" tells nobody anything.
const LEAST: f32 = 44.0;

/// The title, which opens the album, and the artists, each opening their page. Where there is
/// no room for both on `width` points the artists fade out first, and only then the title is cut short.
/// An advertisement says that it is one where they would be, and its title is cut short for that.
fn details(app: &Tint, track: &Track, width: f32) -> El {
    let s = app.scale();
    let gap = s.px(8.0);
    let mark = app.advert().then(|| advert::mark("bar-advert", s, MARK.0, MARK.1));
    let room = if mark.is_some() { (width - gap - advert::width(s, MARK.0, MARK.1)).max(0.0) } else { width };
    // Names that fit end before the fade.
    let fade = s.px(14.0);
    let title = link(
        "bar-title",
        s.line(&track.name, 13.0, 600.0, 1.0, room),
        track.album.as_ref().and_then(|album| album.uri.clone()),
        Some(track.uri.clone()),
    );
    if let Some(mark) = mark {
        return row().center_y().gap(gap).children((room >= s.px(LEAST)).then_some(title)).child(mark);
    }
    let mut artists = row().center_y().child(s.label("·", 13.0, 400.0, TERTIARY).mx(gap));
    for (index, artist) in track.artists.iter().enumerate() {
        if index > 0 {
            artists = artists.child(s.label(", ", 12.0, 400.0, SECONDARY));
        }
        let name = s.label(&artist.name, 12.0, 400.0, SECONDARY).group_color(WHITE);
        artists = artists.child(link(format!("bar-artist-{index}"), name, artist.uri.clone(), None));
    }
    let artists = artists.key("bar-artists").pr(fade).shrink().clip_fade_x_edges(0.0, fade);
    row().center_y().child(title).child(artists)
}

/// Text that opens `uri`. With no URI it asks the backend for the album of
/// `album_of`, when there is one, and is otherwise plain text. Pointed at, it lights by itself
/// and not what it stands on, which does something else.
pub(crate) fn link(key: impl Into<String>, body: El, uri: Option<String>, album_of: Option<String>) -> El {
    let target = el().key(key.into()).hover_group_pointer().child(body);
    match (uri, album_of) {
        (Some(uri), _) => leads(target.role("link").focusable(true).hover_alone(), &uri).on_press(move |app: &mut Tint| {
            app.nav.open(&uri);
        }),
        (None, Some(track)) => target.role("link").focusable(true).hover_alone().on_press(move |app: &mut Tint, tx: &mut Tx| {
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
    let frame = frame.role("button").label(name).checked(liked).hover_fill(WHITE.alpha(0.06)).press_scale(0.9);
    let frame = if app.advert() { advert::waiting(frame) } else { frame.focusable(true).help(name) };
    frame
        .on_press(move |app: &mut Tint, tx: &mut Tx| {
            if !app.advert() {
                app.answer(tx, "like");
            }
            app.send(tx, Intent::SetLiked { uri: uri.clone(), liked: !liked });
        })
        .child(glyph)
}
