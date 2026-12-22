//! The playing song's words (`LyricsView` on the Mac). Timed lines follow the
//! song: the one being sung rests two fifths of the way down on a pill of glass
//! that stands still while the others pass through it. Scrolled by hand they stay
//! where they were put, until the listener asks for the song's place back.

use crate::app::{Intent, Tint};
use crate::components::pill;
use crate::controls::{PRESSED, sheen};
use crate::faces::Face;
use crate::form;
use crate::fx::{self, On};
use crate::icons::{CAPTION, CHECK, MUSIC, PLAY};
use crate::model::{Line, Lyrics};
use crate::player::Player;
use crate::playing::tint;
use crate::theme::{BLACK, TERTIARY, WHITE, accent, accent_hex, duration, ink, on_words, snappy};
use crate::visualizer;
use crate::words::{relay, t};
use rune::{Align, Curve, Easing, El, Icon, Live, ScrollPos, ScrollSource, ScrollSpec, Side, Transition, Tx, WakeKey, col, el, icon, row, spacer, text};
use std::cell::Cell;

/// How the lyrics follow the song, between view builds.
pub(crate) struct Follow {
    /// The line last drawn as being sung.
    line: Option<usize>,
    /// The listener has scrolled away from it by hand, in the song `generation` names.
    astray: bool,
    generation: u64,
    /// The pointer has moved over the words since the song last moved them. A line that only
    /// passes under a pointer at rest isn't pointed at, and doesn't light up.
    pointed: bool,
    /// Where the glass under the sung line is drawn: from the column's left and
    /// top, and its size. As tall as the line, which only its layout knows.
    glass: Live<[f32; 4]>,
    /// The glass's left edge and width, and the height its middle stands at.
    rest: Cell<[f32; 3]>,
}

impl Default for Follow {
    fn default() -> Follow {
        Follow { line: None, astray: false, generation: 0, pointed: false, glass: Live::new([0.0; 4]), rest: Cell::new([0.0; 3]) }
    }
}

const WAKE: WakeKey = WakeKey::new(0x7469_6e74_0002);

/// The column's key, and the scrolling list's inside it.
const COLUMN: &str = "lyrics";
const LIST: &str = "lyrics-list";

impl Follow {
    /// Run from `poll`. True when the song has moved to another line while the
    /// lyrics are on screen: the one thing a playing song builds the view for.
    /// Asks to be woken as the next line starts, so no clock runs in between.
    pub(crate) fn tick(&mut self, player: &Player, now: f64, watching: bool, tx: &mut Tx) -> bool {
        let Lyrics::Synced(lines) = &player.lyrics else { return false };
        if !watching {
            return false;
        }
        // Another song's words are followed from the start, wherever the last one's were left.
        let found = self.generation != player.generation && std::mem::take(&mut self.astray);
        self.generation = player.generation;
        let position = player.position_ms(now);
        let line = player.lyrics.active(position);
        if player.clock.running
            && let Some(next) = lines.get(line.map_or(0, |line| line + 1))
        {
            // A few milliseconds late, so the wake lands inside the new line.
            tx.wake_at_key(WAKE, now + (next.at_ms - position) / 1000.0 + 0.004);
        }
        let moved = self.line != line;
        self.line = line;
        if moved {
            // Rune lands at once whatever nobody pressed for; a new line comes forward.
            tx.animated();
            if !self.astray {
                self.pointed = false;
                bring(line, false, tx);
            }
        }
        moved || found
    }

    #[cfg(test)]
    pub(super) fn astray(&mut self, astray: bool) {
        self.astray = astray;
    }

    /// The sung line is `tall` points tall as laid out: the glass under it is too.
    fn fit(&self, tall: f32) {
        let [left, width, middle] = self.rest.get();
        self.glass.set([left, middle - tall / 2.0, width, tall]);
    }
}

/// Scrolls the list to `line`, or to the top before the first is sung. `at_once`
/// is for a list that has only just appeared, or that another width has wrapped
/// again: nobody has seen it anywhere else.
fn bring(line: Option<usize>, at_once: bool, tx: &mut Tx) {
    match (line, at_once) {
        (Some(line), true) => tx.scroll_center_in_instant(COLUMN, format!("line-{line}")),
        (Some(line), false) => tx.scroll_center_in(COLUMN, format!("line-{line}")),
        (None, true) => tx.scroll_to_instant(LIST, 0.0, 0.0),
        (None, false) => tx.scroll_to(LIST, 0.0, 0.0),
    }
}

/// The line the song is on now.
fn being_sung(app: &Tint) -> Option<usize> {
    app.player.lyrics.active(app.player.position_ms(app.now))
}

/// How far down the column the sung line rests: above the middle, so there is
/// more to read ahead than behind.
const REST: f32 = 0.4;

/// The words of the playing song in a column `width` by `height`. The page's corner
/// controls lie over its first `over` points, and a line has faded out by the time it
/// would run under them.
pub(super) fn words(app: &Tint, width: f32, height: f32, over: f32) -> El {
    let s = app.scale();
    let over = if app.away() { 0.0 } else { over };
    let note = |glyph, words: &str| message(app, width, height, glyph, words, false);
    // As large as the column allows, in half points as everywhere.
    let size = ((width / 18.0).clamp(s.type_size(22.0), s.type_size(34.0)) * 2.0).round() / 2.0;
    let (kind, words) = match &app.player.lyrics {
        Lyrics::Synced(lines) => ("timed", timed(app, lines, size, width, height, over)),
        Lyrics::Plain(lines) => ("plain", plain(app, lines, size, width, height, over)),
        Lyrics::None if app.player.track.is_some() => ("none", el()),
        Lyrics::None => ("none", note(&CAPTION, t("Pick a song to see its lyrics."))),
        Lyrics::Loading => ("loading", message(app, width, height, &CAPTION, t("Looking for lyrics…"), true)),
        Lyrics::Instrumental => ("instrumental", note(&MUSIC, t("Instrumental"))),
        Lyrics::Missing => ("missing", note(&CAPTION, t("No lyrics found for this song."))),
        Lyrics::Failed(reason) => ("failed", failed(app, note(&CAPTION, &relay(reason)))),
    };
    // Words fade in as they are found. It also covers the frame in which a list
    // that opens in the middle of a song has yet to be scrolled there.
    let words = col().key(format!("words-{kind}-{}", app.player.generation)).absolute(0.0, 0.0).size(width, height).child(words);
    let words = if app.still.get() {
        words
    } else {
        let (arrive, leave) = (Curve::tween(0.3, Easing::EASE_OUT), Curve::tween(0.12, Easing::EASE_IN));
        words.transition(Transition::opacity()).transition_motion(arrive, leave)
    };
    el().key("lyrics-words").size(width, height).child(words)
}

/// Why there are no words, in the middle of the column. While they are being
/// looked for, rings leave the mark.
fn message(app: &Tint, width: f32, height: f32, glyph: &'static Icon, words: &str, waiting: bool) -> El {
    let s = app.scale();
    if app.away() {
        return el().size(width, height);
    }
    let side = s.px(46.0);
    let mut mark = el().size(side, side).radius(side / 2.0).center().fill(WHITE.alpha(0.07));
    if waiting {
        mark = mark.child(fx::under(fx::radar(accent_hex(), s.px(12.0), 2.0), side / 2.0));
    }
    col()
        .size(width, height)
        .center()
        // Far enough that the rings fade before they reach the words.
        .gap(s.px(28.0))
        .child(mark.child(s.symbol(glyph, 22.0, 0.66)))
        .child(s.label(words, 15.0, 500.0, 0.62).max_w(width - s.px(48.0)).wrap())
}

/// The same for words that couldn't be had, with the way to ask for them again.
fn failed(app: &Tint, message: El) -> El {
    if app.away() {
        return message;
    }
    message.child(form::push(app, "lyrics-again", "Try again", true, |app: &mut Tint, tx: &mut Tx| app.send(tx, Intent::FindLyrics)))
}

fn plain(app: &Tint, lines: &[String], size: f32, width: f32, height: f32, over: f32) -> El {
    let s = app.scale();
    let pad = s.px(29.0);
    let words = text(lines.join("\n"))
        .key("plain-words")
        .w(width - 2.0 * pad)
        .wrap_anywhere()
        .font(app.settings.face.words(size * 0.94))
        .color(WHITE.alpha(0.82));
    let list = col()
        .key(format!("plain-lyrics-{}", app.player.generation))
        .size(width, height)
        .scroll(ScrollSpec::default())
        .scroll_edge_fade(s.px(32.0))
        .child(
            col()
                .px(pad)
                .pt(if app.away() { s.px(56.0) } else { over + s.px(16.0) })
                .pb(s.px(56.0))
                .gap(s.px(14.0))
                .child(s.label(t("These lyrics have no timing."), 12.0, 500.0, TERTIARY))
                .child(words),
        );
    // One element round the list whether or not it fades, so that the list keeps its place
    // when the controls are put away.
    let over = if app.away() { 0.0 } else { over };
    let window = el().size(width, height - over).absolute(0.0, over).child(list.absolute(0.0, -over));
    el().size(width, height).child(if app.away() { window } else { window.clip_fade_linear(0.0, s.px(14.0), 0.0, 0.0) })
}

fn timed(app: &Tint, lines: &[Line], size: f32, width: f32, height: f32, over: f32) -> El {
    let s = app.scale();
    let follow = &app.follow;
    let still = app.still.get();
    let active = being_sung(app);
    let inset = s.px(12.0);
    let wide = width - inset * 2.0;

    // The list is taller than the column by as much as makes the resting height
    // its middle: Rune brings a line to the middle of what it scrolls in.
    let above = height * (1.0 - 2.0 * REST);
    let half = height * (1.0 - REST);
    let mut list = col()
        .key(LIST)
        .absolute(0.0, -above - over)
        .size(width, half * 2.0)
        .scroll(ScrollSpec::default())
        .on_scroll_offset_state(|app: &mut Tint, at: ScrollPos, tx: &mut Tx| {
            let by_hand = matches!(at.source, ScrollSource::Direct | ScrollSource::Momentum);
            if by_hand && !app.follow.astray {
                app.follow.astray = true;
            } else {
                tx.live_only();
            }
        });
    // Half the list's own height at each end lets the first line and the last
    // come to rest where the others do.
    let mut rows = col().px(inset).pt(half).pb(half).gap(s.px(2.0));
    for (index, line) in lines.iter().enumerate() {
        // Before the first line, every line is one still to come.
        let distance = index as i32 - active.map_or(-1, |active| active as i32);
        rows = rows.child(sung(app, line, index, distance, size, wide));
    }
    list = list.child(rows);
    // Keyed, because the glass before it comes and goes: known by its place it
    // would be another list, back at the top, the moment it is scrolled by hand.
    // Its edges fade as each word is drawn. A mask over the whole was a picture as large as
    // the column, drawn and laid in the window for every one of the window's own.
    let list = el()
        .key("lyrics-window")
        .size(width, height - over)
        .absolute(0.0, over)
        .clip_fade_linear(0.0, height * 0.1, 0.0, height * 0.12)
        .child(list);

    let mut column = col()
        .key(COLUMN)
        .size(width, height)
        // Opened again they are where the song is, wherever they were last left: this list is
        // another one, and has not been scrolled.
        .on_mount(|app: &mut Tint, _: &mut Tx| app.follow.astray = false)
        // Now, and whenever the column gets another width and the lines wrap again.
        .on_layout_tx(|app: &mut Tint, _, tx: &mut Tx| {
            if !app.follow.astray {
                bring(being_sung(app), true, tx);
            }
            tx.live_only();
        });
    let rest = [inset, wide, height * REST];
    if follow.rest.replace(rest) != rest {
        // One line's height until the sung line says how tall it is. What it said last holds until it
        // says it again, which it only does once it has moved by more than half a point.
        let [.., tall] = follow.glass.get();
        follow.fit(if tall > 0.0 { tall } else { (size * 1.2).round() + s.px(ROW) * 2.0 });
    }
    // One glass for the whole column, outside the list and its faded edges, which would
    // cut into the light round it.
    let glass = fx::crystal(on(app)).key("stage-sung").absolute(0.0, 0.0).size(1.0, 1.0).radius(s.px(CORNER)).a11y_hidden();
    let glass = if still { glass.live_rect(&follow.glass) } else { glass.live_rect(follow.glass.smooth(snappy())) };
    if active.is_some() && !follow.astray {
        column = column.child(glass);
    }
    column = column.child(list);
    if follow.astray {
        column = column.child(back(app, width).absolute(0.0, height - s.px(34.0 + 30.0)));
    }
    column
}

/// What the glass among the words is made for: the page's own glass or the slab beside the player.
/// With the controls away there is only the background, and it stays as it is: made for that, it
/// changed in one picture, while what is under it took ten to fade.
fn on(app: &Tint) -> On {
    on_words(app.settings.background.now.kind.is_live())
}

/// The room over and under the words of a line, and the corners of its plate, in
/// Compact points.
const ROW: f32 = 11.0;
const CORNER: f32 = 20.0;

/// One line, `distance` lines after the one being sung.
fn sung(app: &Tint, line: &Line, index: usize, distance: i32, size: f32, width: f32) -> El {
    let s = app.scale();
    let now = distance == 0;
    // What has been sung stands back, and what is to come dims with distance.
    let strength = match distance {
        0 => 1.0,
        ..0 => 0.36,
        _ => (0.8 - 0.07 * distance as f32).max(0.44),
    };
    let pad = s.px(18.0);
    let words = if line.text.is_empty() {
        visualizer::gap(app, size, now).opacity(strength)
    } else {
        let words = text(line.text.as_str())
            .w(width - pad * 2.0)
            .wrap()
            .font(app.settings.face.words(size))
            .color(ink(strength));
        if now {
            // Faint: any stronger, and it is a haze on the clear glass behind them.
            words.text_shadow(0.0, 0.0, s.px(10.0), tint(app).alpha(0.42))
        } else {
            words.group_color(ink(strength.max(0.86)))
        }
    };
    // A line grows into the one being sung from its left edge, where it is read from: about its
    // middle, the next one would jump to the right as it is reached.
    let words = words.key("words").origin(0.0, 0.5).scale(if now || app.still.get() { 1.0 } else { 0.94 });
    // Where a press lands, so the line reads as a way to get there.
    let at = row()
        .h(s.px(22.0))
        .px(s.px(8.0))
        .radius(s.px(11.0))
        .center_y()
        .gap(s.px(4.0))
        .fill(BLACK.alpha(0.42))
        .child(icon(&PLAY, s.px(8.0)).color(WHITE.alpha(0.8)))
        .child(s.digits(duration(line.at_ms), 11.0, 600.0, 0.8))
        .pin(None, Some(s.px(ROW) + (size * 1.2 - s.px(22.0)) / 2.0), Some(s.px(12.0)), None)
        .a11y_hidden()
        .key("at")
        .group_opacity(0.0, 1.0);
    let (generation, position_ms) = (app.player.generation, line.at_ms);
    let row = row()
        .key(format!("line-{index}"))
        .w(width)
        .px(pad)
        .py(s.px(ROW))
        .radius(s.px(CORNER))
        .role("button")
        .label(if line.text.is_empty() { t("Instrumental").to_owned() } else { line.text.clone() })
        .on_press(move |app: &mut Tint, tx: &mut Tx| {
            // To where it is sung, and along with the song from there.
            app.follow.astray = false;
            app.send(tx, Intent::Seek { generation, position_ms });
            // Asked for here, since the song only brings the words along when its line changes,
            // and this may be the line it is on.
            bring(being_sung(app), false, tx);
        });
    if now {
        // Scrolled away by hand, the line takes its plate along: the glass stands still.
        let row = row.fill(WHITE.alpha(if app.follow.astray { 0.1 } else { 0.0 }));
        return row.child(words).on_layout_tx(|app: &mut Tint, [.., tall]: [f32; 4], tx: &mut Tx| {
            app.follow.fit(tall);
            tx.live_only();
        });
    }
    // Under a pointer that is in sight a line brightens and says where it is sung. It has no plate:
    // the glass is the only box among the words, and one of its own would ride away with it.
    let row = if app.follow.pointed && !app.rested() { row.hover_group_pointer() } else { row };
    row.child(words).child(at).on_pointer_move_local(|app: &mut Tint, _, tx: &mut Tx| {
        if std::mem::replace(&mut app.follow.pointed, true) {
            tx.live_only();
        }
    })
}

/// What the words are set in: each face says its name in itself.
pub(crate) fn options(app: &Tint) -> El {
    let s = app.scale();
    let mut faces = col().gap(s.px(4.0)).role("radiogroup").label(t("Lyrics font"));
    for &face in Face::ALL {
        let on = app.settings.face == face;
        faces = faces.child(
            row()
                .key(format!("face-{}", face.label().to_lowercase()))
                .h(s.px(40.0))
                .px(s.px(12.0))
                .center_y()
                .radius(s.px(12.0))
                .fill(if on { accent().alpha(0.16) } else { WHITE.alpha(0.0) })
                .role("radio")
                .label(t(face.label()))
                .checked(on)
                .focusable(true)
                .hover_fill(if on { accent().alpha(0.2) } else { WHITE.alpha(0.07) })
                .press_scale(PRESSED)
                .on_press(move |app: &mut Tint| app.settings.face = face)
                .child(text(t(face.label())).font(face.words(s.type_size(17.0))).color(ink(if on { 1.0 } else { 0.84 })))
                .child(spacer())
                .children(on.then(|| icon(&CHECK, s.px(15.0)).color(accent()))),
        );
    }
    s.popover()
        .key("face-panel")
        .role("dialog")
        .label(t("Lyrics font"))
        .w(s.px(236.0))
        .gap(s.px(10.0))
        .px(s.px(10.0))
        .pt(s.px(16.0))
        .pb(s.px(10.0))
        .child(s.label(t("Lyrics font"), 15.0, 600.0, 1.0).px(s.px(12.0)))
        .child(faces)
        .anchored_fit("lyrics-face", Side::Bottom, Align::End, s.px(10.0))
        .modal(true, |app: &mut Tint| app.toolbar.face = false)
}

/// Goes back to the line being sung.
fn back(app: &Tint, width: f32) -> El {
    let s = app.scale();
    let tall = s.px(34.0);
    let button = pill(on(app), tall)
        .key("follow-lyrics")
        .px(s.px(16.0))
        .role("button")
        .label(t("Follow lyrics"))
        .focusable(true)
        .hover_group_pointer()
        .press_scale(PRESSED)
        .on_press(|app: &mut Tint, tx: &mut Tx| {
            app.follow.astray = false;
            bring(app.follow.line, false, tx);
        })
        .child(sheen(tall / 2.0))
        .child(s.label(t("Follow lyrics"), 12.5, 600.0, 0.95));
    let place = row().key("lyrics-back").w(width).justify_center();
    if app.still.get() { place.child(button) } else { place.transition(Transition::offset(0.0, 24.0).combined(Transition::opacity())).child(button) }
}
