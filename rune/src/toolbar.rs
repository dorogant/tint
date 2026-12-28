//! The strip across the top of the window. It has no fill of its own: pieces of
//! glass sit straight on the window's backdrop. Which page shows is not chosen here:
//! the song's bar opens into the player, and Back, at the start of the strip, leads
//! from there to where one was and says where that is.

use crate::app::{Intent, TOOLBAR, Tint};
use crate::components::pill;
use crate::controls::{PRESSED, sheen, sheen_within};
use crate::fx::On;
use crate::icons::{BACK, BACKDROP, CAPTION, PALETTE, SCREEN, SETTINGS};
use crate::model::ConnectSection;
use crate::motion::{BOUNCE, answers, turns};
use crate::navigation::{Service, Surface};
use crate::theme::{Scale, WHITE, accent};
use crate::words::{fill, t};
use crate::youtube::Action;
use rune::{Align, ChromeInsets, Curve, Easing, El, Icon, Side, Transition, Tx, Vec2, el, row, spacer};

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
}

impl ToolbarState {
    /// Whether any popover is open.
    pub fn is_open(&self) -> bool {
        self.open.is_some() || self.visuals || self.appearance || self.cover
    }

    /// Puts away whichever popover is open.
    pub fn close(&mut self) {
        (self.open, self.visuals, self.appearance, self.cover) = (None, false, false, false);
    }
}

/// What the toolbar has open over the rest of the window (a popover), if
/// anything. The root view draws it last, over the pages and the bar.
pub fn overlay(app: &Tint) -> Option<El> {
    if app.toolbar.visuals {
        return Some(crate::visuals::panel(app));
    }
    if app.toolbar.appearance {
        return Some(crate::appearance::panel(app));
    }
    if app.toolbar.cover {
        return Some(crate::playing::cover::options(app));
    }
    app.toolbar.open.map(|section| crate::connect::panel(app, section))
}

/// How tall a piece of glass in the strip is, in Compact points: at Standard on a Mac as tall as the
/// glass in the toolbars of the system's own apps, 36.
const GLASS: f32 = 32.0;

/// How far what is lit on a piece of glass (the choice, what the pointer is on) stands in from its edge.
const INSET: f32 = 3.0;

/// The size of the words in the strip: the system's own there, 13 at Standard on a Mac.
pub(crate) const WORDS: f32 = 11.75;

/// The strip across the top: Back, Search in the middle of the window over the library, and at the
/// end the tools, with those of the player and the words before them. The window's own buttons stand
/// at one of its ends and take `chrome` of it: the first on a Mac, the last on Windows.
pub fn toolbar(app: &Tint, width: f32, chrome: ChromeInsets) -> El {
    let s = app.scale();
    let strip = s.px(TOOLBAR);
    // With as much of the strip over it as under it in whole points: with half a point its hair of light
    // lay between two rows of a screen that has one to the point.
    let height = tool_size(s);
    let gap = s.px(12.0);
    // The Mac's round buttons want more air beside them than Windows' square ones,
    // which bring their own.
    let left = if chrome.leading > 0.0 { chrome.leading + s.px(14.0) } else { s.margin };
    let right = if chrome.trailing > 0.0 { chrome.trailing + s.px(8.0) } else { s.margin };

    // Each opens a popover, and the same button closes it. Settings opens over
    // the whole window instead.
    let visuals = popover(app, height, "tool-visuals", ["Visuals", "Live background"], &BACKDROP, app.toolbar.visuals)
        .on_press(|app: &mut Tint, tx: &mut Tx| toggle(app, tx, "tool-visuals", |toolbar| &mut toolbar.visuals));
    let appearance = popover(app, height, "tool-appearance", ["Appearance", "Appearance"], &PALETTE, app.toolbar.appearance)
        .on_press(|app: &mut Tint, tx: &mut Tx| toggle(app, tx, "tool-appearance", |toolbar| &mut toolbar.appearance));
    let settings = popover(app, height, "tool-settings", ["Settings", "Settings"], &SETTINGS, app.preferences.open.is_some())
        .on_press(|app: &mut Tint, tx: &mut Tx| app.open_settings(None, tx));
    let tools = [visuals, appearance, settings];
    let tools_width = tools.len() as f32 * height;
    // With a popover open a press goes from one tool to the next, or closes what the tool
    // opened. With the sheet of playlists open it closes that and no more, like any press
    // outside it: the sheet has the keyboard, and a popover beside it could not be used.
    let tools = tools.into_iter().map(|tool| tool.modal_exempt(app.toolbar.is_open()));
    let tools = tools.fold(pill(On::BACKGROUND, height).key("tools"), |group, tool| group.child(tool));
    // They stay as the pages turn. In TV mode they give way to its one button.
    let (back, tools) = (turns(app, back(app, height)), turns(app, tools));

    let line = row().size(width, strip).center_y().pl(left).pr(right).child(back).child(spacer());
    // In a group with the tools it slid out from under them, as that group grew.
    if app.nav.surface() != Surface::Library {
        return line.child(turns(app, stage(app, height)).mr(gap)).child(tools);
    }
    // The site has a search of its own.
    if app.nav.service() != Service::Spotify {
        return line.child(tools);
    }
    // On the window's centre line, where the bar has the song, and no wider than the fuller of the
    // two sides leaves it there: on Windows that is the one with the window's own buttons.
    let side = (left + height).max(right + tools_width) + gap;
    let wide = s.px(SEARCH).min(width * 0.4).min(width - side * 2.0).floor();
    let field = turns(app, crate::search::field(app, wide, height));
    // Ahead of the tools, as it stands: Tab goes by the order here.
    line.child(field.absolute(((width - wide) / 2.0).round(), (strip - height) / 2.0)).child(tools)
}

/// How wide the search field is where there is room for it, in Compact points.
const SEARCH: f32 = 380.0;

/// How much of a page's name Back shows, in Compact points.
const NAME: f32 = 220.0;

/// Back, `height` tall: a round button in the library, and a longer one over the player and the words,
/// which says where it leads. The arrow stands in the same place on both.
fn back(app: &Tint, height: f32) -> El {
    let s = app.scale();
    let arrow = 20.0;
    let button = pill(On::BACKGROUND, height).key("back").role("button");
    let face = face(height).pl(((height - s.px(arrow)) / 2.0).floor());
    // In Tint's look the site has no way back of its own in sight.
    let site = crate::youtube::in_view(app) && crate::youtube::dressed(app) && app.youtube.can_go_back;
    if !app.nav.can_go_back() && !site && !crate::welcome::lies_over(app) {
        // The same children as when it works, so the glyph keeps its identity when it does.
        let button = button.label(t("Back")).disabled(true).child(sheen(height / 2.0).opacity(0.0));
        return button.child(face.w(height).child(s.symbol(&BACK, arrow, 0.34)));
    }
    let button = button
        .focusable(true)
        .hover_group_pointer()
        .press_scale(PRESSED)
        .on_press(move |app: &mut Tint, tx: &mut Tx| if site { app.send(tx, Intent::YouTube(Action::Back)) } else { app.go_back(tx) })
        .child(sheen(height / 2.0));
    let face = face.child(s.symbol(&BACK, arrow, 0.9));
    let Some(beneath) = app.nav.beneath() else { return button.label(t("Back")).help(t("Back")).child(face.w(height)) };
    let place = match beneath {
        Surface::Library => crate::library::called(app),
        Surface::NowPlaying => t("Now Playing"),
        Surface::Lyrics => t("Lyrics"),
    };
    let name = s.told(place, WORDS, 600.0, 0.96, s.px(NAME)).key("back-name");
    button.label(fill("Back to %@", &[place])).child(face.pr(s.px(14.0)).child(turns(app, name)))
}

/// What is on a pill `height` tall that grows and shrinks as the pages turn, cut off where it ends
/// just then: a name stuck out of it until it had room.
fn face(height: f32) -> El {
    row().key("face").h(height).center_y().clip_rounded(height / 2.0)
}

/// What the player and the page of words have before the tools, `height` tall: every control put away
/// (TV mode), and beside the player its words. In a corner of the page they were a second line of
/// buttons right under this one.
fn stage(app: &Tint, height: f32) -> El {
    let s = app.scale();
    let screen = tool(height, "tv-mode", t("Hide controls"))
        .help(t("Hide controls"))
        .focusable(true)
        .hover_group_pointer()
        .press_scale(PRESSED)
        .on_press(|app: &mut Tint, tx: &mut Tx| app.put_away(true, tx))
        .child(sheen_within(height / 2.0, s.px(INSET)))
        .child(s.symbol(&SCREEN, 17.0, 0.9));
    let face = face(height).child(screen);
    let face = if app.nav.surface() == Surface::NowPlaying { face.child(beside(app, height)) } else { face };
    pill(On::BACKGROUND, height).key("stage-tools").child(face)
}

/// Shows the words beside the player, or puts them away. While they are there it is a lit capsule on
/// the glass, which is as much of it to be seen over it as beside it and under it.
fn beside(app: &Tint, height: f32) -> El {
    let s = app.scale();
    let split = app.settings.split_lyrics;
    let inset = s.px(INSET);
    let tall = height - inset * 2.0;
    let ink = if split { 1.0 } else { 0.9 };
    row()
        .key("toggle-lyrics")
        .h(tall)
        .mr(inset)
        .pl(s.px(10.0))
        .pr(s.px(12.0))
        .radius(tall / 2.0)
        .center()
        .gap(s.px(6.0))
        .fill(if split { accent().alpha(0.22) } else { WHITE.alpha(0.0) })
        .role("button")
        .label(t("Lyrics"))
        .help(if split { t("Hide lyrics") } else { t("Show lyrics") })
        .focusable(true)
        .checked(split)
        .hover_group_pointer()
        .press_scale(PRESSED)
        .on_press(|app: &mut Tint| app.settings.split_lyrics ^= true)
        .child(sheen(tall / 2.0))
        .child(s.symbol(&CAPTION, 15.0, ink))
        .child(s.label(t("Lyrics"), WORDS, 600.0, ink))
}

/// The place of one tool in a group of them on glass `height` tall: as wide as that, so the first and the
/// last stand in the round ends of it.
fn tool(height: f32, key: &'static str, name: &'static str) -> El {
    el().key(key).size(height, height).radius(height / 2.0).center().role("button").label(name)
}

/// A tool that opens something, by its name and by what it is said to be for. The caller adds what a press does.
fn popover(app: &Tint, height: f32, key: &'static str, said: [&'static str; 2], glyph: &'static Icon, open: bool) -> El {
    let s = app.scale();
    let [name, tip] = said.map(t);
    // While its popover is open the tool stays lit.
    let light = sheen_within(height / 2.0, s.px(INSET));
    let light = if open { light.group_opacity(1.0, 1.0) } else { light };
    let button = tool(height, key, name)
        .focusable(true)
        .expanded(open)
        .hover_group_pointer()
        .press_scale(PRESSED)
        .child(light)
        .child(answers(app, key, BOUNCE, s.symbol(glyph, 18.0, if open { 1.0 } else { 0.9 })));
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
    if tx.by_keys() {
        tx.instant();
    } else if open {
        app.answer(tx, key);
    }
}

fn tool_size(s: Scale) -> f32 {
    let height = s.px(GLASS);
    height + (s.px(TOOLBAR) - height) % 2.0
}

pub(crate) fn tool_panel(app: &Tint, tool: &'static str, width: f32) -> El {
    let s = app.scale();
    let panel = s.popover()
        .w(width)
        .anchored_fit(tool, Side::Bottom, Align::End, s.px(8.0))
        .modal_tx(true, |app: &mut Tint, tx: &mut Tx| {
            app.toolbar.close();
            if tx.by_keys() {
                tx.instant();
            }
        });
    let (turn, arrive, leave) = if app.still.get() {
        (Transition::opacity(), 0.1, 0.1)
    } else {
        let anchor = Vec2::new(1.0 - tool_size(s) / (2.0 * width), 0.0);
        (Transition::scale_anchor(0.97, anchor), 0.18, 0.12)
    };
    panel.transition(turn).transition_motion(Curve::tween(arrive, Easing::EASE_OUT), Curve::tween(leave, Easing::EASE_IN))
}
