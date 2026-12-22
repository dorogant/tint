//! The strip across the top of the window. It has no fill of its own: pieces of
//! glass sit straight on the window's backdrop, and the middle one, the surface
//! switch, swells round the surface that is showing.

use crate::app::{TOOLBAR, Tint};
use crate::components::pill;
use crate::controls::{Follow, Kit, PRESSED, Segment, segmented, sheen};
use crate::fx::On;
use crate::icons::{BACK, BACKDROP, PALETTE, SETTINGS};
use crate::model::ConnectSection;
use crate::motion::{BOUNCE, answers};
use crate::navigation::Surface;
use crate::theme::Scale;
use crate::words::t;
use rune::{ChromeInsets, Cx, El, Icon, Tx, el, row, spacer};

/// What the toolbar keeps between view builds. Which popover is open is the
/// interface's: closing one asks the backend for nothing. One at a time: the
/// buttons that open one close the others.
#[derive(Default)]
pub struct ToolbarState {
    pub open: Option<ConnectSection>,
    /// The Visuals popover is open.
    pub visuals: bool,
    /// The Appearance popover is open.
    pub appearance: bool,
    /// The one the playing cover opens is.
    pub cover: bool,
    /// The one over the lyrics is: what they are set in.
    pub face: bool,
    /// Where the surface switch's swell is while the pointer plays with it.
    switch: Follow,
}

impl ToolbarState {
    /// Whether any popover is open.
    pub fn is_open(&self) -> bool {
        self.open.is_some() || self.visuals || self.appearance || self.cover || self.face
    }

    /// Puts away whichever popover is open.
    pub(crate) fn close(&mut self) {
        (self.open, self.visuals, self.appearance, self.cover, self.face) = (None, false, false, false, false);
    }
}

/// What the toolbar has open over the rest of the window (a popover), if
/// anything. The root view draws it last, over the pages and the bar.
pub fn overlay(app: &Tint, cx: &Cx<Tint>) -> Option<El> {
    if app.toolbar.visuals {
        return Some(crate::visuals::panel(app));
    }
    if app.toolbar.appearance {
        return Some(crate::appearance::panel(app));
    }
    if app.toolbar.cover {
        return Some(crate::playing::cover::options(app));
    }
    if app.toolbar.face {
        return Some(crate::playing::lyrics::options(app));
    }
    app.toolbar.open.map(|section| {
        let (window, room) = (cx.window_size().0, crate::connect::beside(app));
        let fits = cx.layout_with("tool-devices", move |[x, _, width, _]| window - x - width >= room);
        crate::connect::panel(app, section, fits.unwrap_or(true))
    })
}

/// The strip across the top: Back, the Library / Now Playing / Lyrics switch,
/// the tools and Search. The window's own buttons stand at one of its ends and
/// take `chrome` of it: the first on a Mac, the last on Windows.
pub fn toolbar(app: &Tint, width: f32, chrome: ChromeInsets) -> El {
    let s = app.scale();
    let nav = &app.nav;
    let strip = s.px(TOOLBAR);
    // The switch's swell stands out of its pill and must stay inside the strip.
    let height = s.px(36.0).min(strip - s.px(12.0));
    let gap = s.px(12.0);
    // The Mac's round buttons want more air beside them than Windows' square ones,
    // which bring their own.
    let left = if chrome.leading > 0.0 { chrome.leading + s.px(14.0) } else { s.margin };
    let right = if chrome.trailing > 0.0 { chrome.trailing + s.px(8.0) } else { s.margin };

    // Wide enough for the longer of the two languages' words.
    let surface = |surface, key, name, width: f32| {
        let name = t(name);
        Segment::new(surface, key, name, s.px(width.max(26.0 + 7.4 * name.chars().count() as f32)))
    };
    let surfaces = [
        surface(Surface::Library, "library", "Library", 84.0),
        surface(Surface::NowPlaying, "now-playing", "Now Playing", 116.0),
        surface(Surface::Lyrics, "lyrics", "Lyrics", 80.0),
    ];
    let switch_width: f32 = surfaces.iter().map(|surface| surface.width).sum();
    let show = |app: &mut Tint, surface: Surface, _: &mut Tx| app.nav.show(surface);
    let switch = segmented(Kit::of(app), 1, height, &surfaces, nav.surface(), Some(&app.toolbar.switch), show);

    let back = pill(On::BACKGROUND, height).key("back").w(height).justify_center().role("button").label(t("Back"));
    let back = if nav.can_go_back() {
        back.focusable(true)
            .help(t("Back"))
            .hover_group_pointer()
            .press_scale(PRESSED)
            .on_press(|app: &mut Tint| app.nav.back())
            .child(sheen(height / 2.0))
            .child(s.symbol(&BACK, 19.0, 0.9))
    } else {
        // The same children as when it works, so the glyph keeps its identity when it does.
        back.disabled(true).child(sheen(height / 2.0).opacity(0.0)).child(s.symbol(&BACK, 19.0, 0.34))
    };

    // Each opens a popover, and the same button closes it. Settings opens over
    // the whole window instead.
    let visuals = popover(app, "tool-visuals", "Visuals", "Live background", &BACKDROP, app.toolbar.visuals)
        .on_press(|app: &mut Tint, tx: &mut Tx| toggle(app, tx, "tool-visuals", |toolbar| &mut toolbar.visuals));
    let appearance = popover(app, "tool-appearance", "Appearance", "Appearance", &PALETTE, app.toolbar.appearance)
        .on_press(|app: &mut Tint, tx: &mut Tx| toggle(app, tx, "tool-appearance", |toolbar| &mut toolbar.appearance));
    let settings = popover(app, "tool-settings", "Settings", "Settings", &SETTINGS, app.preferences.open.is_some())
        .on_press(|app: &mut Tint, tx: &mut Tx| app.open_settings(None, tx));
    let tools = [visuals, appearance, settings];
    let between = s.px(4.0);
    let tools_width = tools.len() as f32 * (s.px(TOOL) + between) + between;
    // With a popover open a press goes from one tool to the next, or closes what the tool
    // opened. With the sheet of playlists open it closes that and no more, like any press
    // outside it: the sheet has the keyboard, and a popover beside it could not be used.
    let tools = tools.into_iter().map(|tool| tool.modal_exempt(app.toolbar.is_open()));
    let tools = tools.fold(pill(On::BACKGROUND, height).key("tools").px(between).gap(between), |group, tool| group.child(tool));

    // Search takes what is left between the tools and the window's edge. In a
    // small window at a large size the switch gives way instead.
    let centred = ((width - switch_width) / 2.0).round();
    let room = width - right - (centred + switch_width) - gap * 2.0 - tools_width;
    let search_width = room.clamp(s.px(110.0), s.px(325.0)).round();
    let switch_left = centred.min(width - right - search_width - tools_width - gap * 2.0 - switch_width);
    row()
        .size(width, strip)
        .center_y()
        .pl(left)
        .pr(right)
        .child(back)
        .child(spacer())
        .child(switch.absolute(switch_left, (strip - height) / 2.0))
        .child(row().gap(gap).child(tools).child(crate::search::field(app, search_width, height)))
}

/// A tool's side in Compact points.
const TOOL: f32 = 28.0;

/// The round place of one tool in the group of them.
fn tool(s: Scale, key: &'static str, name: &'static str) -> El {
    let side = s.px(TOOL);
    el().key(key).size(side, side).radius(side / 2.0).center().role("button").label(name)
}

/// A tool that opens something. The caller adds what a press does.
fn popover(app: &Tint, key: &'static str, name: &'static str, tip: &'static str, glyph: &'static Icon, open: bool) -> El {
    let s = app.scale();
    let (name, tip) = (t(name), t(tip));
    // While its popover is open the tool stays lit.
    let light = sheen(s.px(TOOL) / 2.0);
    let light = if open { light.group_opacity(1.0, 1.0) } else { light };
    let button = tool(s, key, name)
        .focusable(true)
        .expanded(open)
        .hover_group_pointer()
        .press_scale(PRESSED)
        .child(light)
        .child(answers(app, key, BOUNCE, s.symbol(glyph, 17.0, if open { 1.0 } else { 0.86 })));
    // Closed, the button says what it opens. Open, the popover's title says it,
    // and a tip would lie across its corner.
    if open { button } else { button.help(tip) }
}

/// Opens or closes a tool's popover. The one that opens has its button's picture say so.
fn toggle(app: &mut Tint, tx: &mut Tx, key: &str, which: fn(&mut ToolbarState) -> &mut bool) {
    let toolbar = &mut app.toolbar;
    let open = !*which(toolbar);
    toolbar.close();
    *which(toolbar) = open;
    if open {
        app.answer(tx, key);
    }
}
