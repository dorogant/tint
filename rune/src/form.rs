//! Rows of settings: what a thing is on the left, the control that sets it on
//! the right, a few of them in a well with a caption over it and a note under it.
//! The controls themselves are `controls`.

use crate::app::Tint;
use crate::controls::{Kit, PRESSED, Segment, Slide, segmented, sheen, slider, toggle};
use crate::icons::{ALERT, CLOSE, SEARCH};
use crate::theme::{INK, SECONDARY, Scale, TERTIARY, TROUBLE, WHITE, accent, hairline, well};
use crate::words::t;
use rune::{Align, Color, El, Icon, Key, TextEdit, TextStyle, Tx, col, el, icon, row, spacer, text_input};
use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::RangeInclusive;

/// What every slider of the window keeps between view builds, by its key.
#[derive(Default)]
pub struct Slides(RefCell<HashMap<&'static str, Slide>>);

impl Slides {
    pub(crate) fn of(&self, key: &'static str) -> Slide {
        self.0.borrow_mut().entry(key).or_default().clone()
    }
}

/// Rows that belong together. The caption and the note are said in the window's language, and the caption is the
/// group's key: one that comes or goes leaves those under it as they are.
pub fn group(app: &Tint, caption: &str, note: &str, rows: impl IntoIterator<Item = El>) -> El {
    let s = app.scale();
    let mut body = col().w_full().radius(s.px(12.0)).fill(well()).px(s.px(14.0));
    for (index, line) in rows.into_iter().enumerate() {
        if index > 0 {
            body = body.child(el().w_full().h(1.0).fill(WHITE.alpha(0.055)));
        }
        body = body.child(line);
    }
    let mut group = col().w_full().gap(s.px(7.0));
    if !caption.is_empty() {
        group = group.key(caption.to_owned()).child(s.label(t(caption), 12.0, 600.0, SECONDARY).px(s.px(4.0)).role("heading"));
    }
    group = group.child(body);
    if !note.is_empty() {
        group = group.child(s.label(t(note), 11.5, 400.0, TERTIARY).px(s.px(4.0)).wrap());
    }
    group
}

/// One row: a name, what it means if the name doesn't say, and its control. It is keyed by its name, or the
/// rows under one that comes or goes would be built anew, and fade in.
pub fn line(app: &Tint, name: &str, about: &str, control: El) -> El {
    named(app, t(name), if about.is_empty() { about } else { t(about) }, control).key(name.to_owned())
}

/// The same for words that aren't Tint's or are already in the window's
/// language: an artist called Rain is not the weather.
pub fn named(app: &Tint, name: &str, about: &str, control: El) -> El {
    let s = app.scale();
    let mut words = col().gap(s.px(2.0)).shrink().min_w(0.0).child(s.label(name, 13.0, 500.0, 0.95).wrap());
    if !about.is_empty() {
        words = words.child(s.label(about, 11.5, 400.0, SECONDARY).wrap());
    }
    row().w_full().min_h(s.px(44.0)).py(s.px(8.0)).center_y().gap(s.px(16.0)).child(words).child(spacer()).child(control)
}

/// A row that says something and has nothing to set.
pub fn words(app: &Tint, text: &str) -> El {
    let s = app.scale();
    row().w_full().min_h(s.px(44.0)).py(s.px(10.0)).center_y().child(s.label(t(text), 13.0, 400.0, SECONDARY).shrink().wrap())
}

/// What went wrong, in words that are already in the window's language.
pub fn trouble(app: &Tint, key: &'static str, words: &str) -> El {
    let s = app.scale();
    let color = Color::srgb(TROUBLE);
    row()
        .key(key)
        .role("alert")
        .w_full()
        .items_start()
        .gap(s.px(8.0))
        .child(icon(&ALERT, s.px(16.0)).color(color))
        .child(s.label(words, 13.0, 500.0, 1.0).color(color).shrink().min_w(0.0).wrap())
}

/// A row with a switch. Off for good (`enabled` false) it keeps its place, dimmed.
pub fn switch(app: &Tint, key: &'static str, name: &str, about: &str, on: bool, enabled: bool, flip: impl Fn(&mut Tint, bool) + 'static) -> El {
    let control = toggle(Kit::of(app), key, t(name), on, move |app: &mut Tint, on, _: &mut Tx| flip(app, on));
    dimmed(line(app, name, about, control), enabled)
}

/// What is there and can't be used now.
pub fn dimmed(row: El, enabled: bool) -> El {
    if enabled { row } else { row.opacity(0.42).inert() }
}

/// A row with a slider over `range`. The number at its end follows the hand.
pub fn dial(
    app: &Tint,
    key: &'static str,
    name: &str,
    value: f32,
    range: RangeInclusive<f32>,
    enabled: bool,
    set: impl Fn(&mut Tint, f32) + 'static,
) -> El {
    let s = app.scale();
    let (low, high) = (*range.start(), *range.end());
    let at = (value - low) / (high - low);
    let slide = app.preferences.slides.of(key);
    let hand = move |app: &mut Tint, at: f32, _: bool, _: &mut Tx| set(app, low + at * (high - low));
    let control = row()
        .center_y()
        .gap(s.px(10.0))
        // Said as it is written beside it, and not as a share of the way.
        .child(slider(Kit::of(app), key, t(name), &slide, at, s.px(190.0), hand).a11y_value(percent(value)))
        .child(s.digits(percent(value), 12.0, 500.0, SECONDARY).w(s.px(42.0)).align(Align::End));
    dimmed(line(app, name, "", control), enabled)
}

pub fn percent(value: f32) -> String {
    format!("{}%", (value * 100.0).round() as i32)
}

/// The room `label` needs as one choice of a switch: the type is about seven
/// points a letter wide in both languages.
pub fn segment(s: Scale, label: &str) -> f32 {
    s.px((24.0 + 7.4 * label.chars().count() as f32).max(56.0))
}

/// A row with a switch between a few named choices. `blob` numbers its glass,
/// one to a switch in a window.
pub fn pick<T: Copy + PartialEq + 'static>(
    app: &Tint,
    blob: u8,
    name: &str,
    choices: &[(T, &str)],
    chosen: T,
    enabled: bool,
    set: impl Fn(&mut Tint, T) + 'static,
) -> El {
    dimmed(line(app, name, "", choice(app, blob, choices, chosen, set)), enabled)
}

/// `pick`'s switch alone, for a row that says more than its name.
pub fn choice<T: Copy + PartialEq + 'static>(app: &Tint, blob: u8, choices: &[(T, &str)], chosen: T, set: impl Fn(&mut Tint, T) + 'static) -> El {
    let s = app.scale();
    let segments: Vec<_> = choices
        .iter()
        .enumerate()
        .map(|(index, (value, label))| {
            let label = t(label);
            Segment::new(*value, format!("pick-{blob}-{index}"), label, segment(s, label))
        })
        .collect();
    segmented(Kit::of(app), blob, s.px(30.0), &segments, chosen, move |app: &mut Tint, value, _: &mut Tx| set(app, value))
}

/// One of a few things on a tile of its own: its key, a mark over its name, what it is for those who can't see it,
/// whether it is the one that is chosen, and what a press does.
pub(crate) type Tile<F> = (String, &'static Icon, &'static str, &'static str, bool, F);

/// These on tiles, so many `across` a line of `width`, or half as many where one is too narrow for its name.
/// `name` is what is chosen here.
pub(crate) fn tiles<F: Fn(&mut Tint) + 'static>(app: &Tint, name: &str, width: f32, across: usize, all: impl Iterator<Item = Tile<F>>) -> El {
    let s = app.scale();
    let gap = s.px(6.0);
    let all: Vec<Tile<F>> = all.collect();
    let widest = all.iter().map(|one| s.wide(t(one.2), 11.5, 600.0) + 2.0).fold(0.0, f32::max);
    let across = if (width + gap) / across as f32 - gap < widest { across.div_ceil(2) } else { across };
    let room = width - gap * (across - 1) as f32;
    // In whole points, and what is over goes to the first of a line, a point each.
    let side = (room / across as f32).floor();
    let over = (room - side * across as f32) as usize;
    let mut tiles = row().w(width).flex_wrap().gap(gap).role("radiogroup").label(t(name));
    for (at, one) in all.into_iter().enumerate() {
        tiles = tiles.child(tile(app, one, if at % across < over { side + 1.0 } else { side }));
    }
    tiles
}

/// A mark over a name. The one that is on is lit in the accent, as a preset is.
fn tile<F: Fn(&mut Tint) + 'static>(app: &Tint, (key, mark, name, about, on, press): Tile<F>, width: f32) -> El {
    let s = app.scale();
    let ink = if on { Color::srgb(INK) } else { WHITE.alpha(0.88) };
    col()
        .key(key)
        .size(width, s.px(54.0))
        .center()
        .gap(s.px(4.0))
        .radius(s.px(11.0))
        .fill(if on { accent().alpha(0.9) } else { WHITE.alpha(0.055) })
        .role("radio")
        .label(format!("{}: {}", t(name), t(about)))
        .checked(on)
        .focusable(true)
        .hover_group_pointer()
        .hover_fill(if on { accent() } else { WHITE.alpha(0.11) })
        .press_scale(PRESSED)
        .on_press(press)
        .child(icon(mark, s.px(20.0)).color(ink))
        .child(s.label(t(name), 11.5, 600.0, 1.0).color(ink))
}

/// A button that does something at once, in words.
pub fn push(app: &Tint, key: impl Into<String>, name: &str, enabled: bool, press: impl Fn(&mut Tint, &mut Tx) + 'static) -> El {
    marked(app, key, None, name, enabled, press)
}

/// The same with a mark before its words.
pub fn marked(
    app: &Tint,
    key: impl Into<String>,
    glyph: Option<&'static Icon>,
    name: &str,
    enabled: bool,
    press: impl Fn(&mut Tint, &mut Tx) + 'static,
) -> El {
    let s = app.scale();
    push_body(app, key, name, enabled, press)
        .children(glyph.map(|glyph| icon(glyph, s.px(12.0)).color(WHITE.alpha(0.8))))
        .child(s.label(t(name), 12.0, 600.0, 0.95))
}

pub(crate) fn push_body(
    app: &Tint,
    key: impl Into<String>,
    name: &str,
    enabled: bool,
    press: impl Fn(&mut Tint, &mut Tx) + 'static,
) -> El {
    let s = app.scale();
    let height = s.px(28.0).max(24.0);
    let button = row()
        .key(key.into())
        .h(height)
        .px(s.px(13.0))
        .gap(s.px(6.0))
        .radius(height / 2.0)
        .center_y()
        .fill(WHITE.alpha(0.1))
        .role("button")
        .label(t(name))
        .child(sheen(height / 2.0));
    if enabled {
        button.focusable(true).hover_group_pointer().press_scale(PRESSED).on_press(press)
    } else {
        button.disabled(true).opacity(0.42)
    }
}

/// The one button of a group that matters most.
pub fn chief(app: &Tint, key: impl Into<String>, name: &str, enabled: bool, press: impl Fn(&mut Tint, &mut Tx) + 'static) -> El {
    let s = app.scale();
    let height = s.px(28.0).max(24.0);
    let button = row()
        .key(key.into())
        .h(height)
        .px(s.px(14.0))
        .radius(height / 2.0)
        .center_y()
        .fill(accent())
        .role("button")
        .label(t(name))
        .child(sheen(height / 2.0))
        .child(s.label(t(name), 12.0, 700.0, 1.0).color(Color::srgb(INK)));
    if enabled {
        button.focusable(true).hover_group_pointer().press_scale(PRESSED).on_press(press)
    } else {
        button.disabled(true).opacity(0.42)
    }
}

/// Where something is typed, in letters of `size` on one line `height` high: every field in the window begins with this.
///
/// Its caret stands still while a song moves what is behind the page. Each time one comes or goes the window is
/// drawn, on a time of its own. Between the pictures the music has every thirtieth of a second that is one more,
/// four times in two seconds, and now and then the background's next came a refresh early and the one after it late.
pub(crate) fn typed(app: &Tint, text: &TextEdit, size: f32, height: f32) -> El {
    let input = text_input(text, TextStyle::new(app.scale().type_size(size), 500.0)).caret_blink(!app.flows());
    input.single_line().color(WHITE).grow(1.0).shrink().min_w(0.0).h(height).align_y(Align::Center)
}

/// A field for one line of text. `secret` shows dots and keeps the text out of
/// the clipboard, the accessibility tree and the system's memory of what was typed.
pub fn field(
    app: &Tint,
    key: &'static str,
    prompt: &str,
    secret: bool,
    edit: fn(&mut Tint) -> &mut TextEdit,
    text: &TextEdit,
    submit: impl Fn(&mut Tint, &mut Tx) + 'static,
) -> El {
    let s = app.scale();
    let height = s.px(30.0);
    let mut input = typed(app, text, 12.5, height)
        .key(key)
        .label(t(prompt))
        .max_len(512)
        .placeholder(t(prompt), WHITE.alpha(0.45))
        .on_edit(edit)
        .on_submit(submit);
    if secret {
        input = input.secure();
    }
    let frame = row().h(height).grow(1.0).shrink().min_w(0.0).center_y().px(s.px(10.0)).radius(s.px(8.0)).fill(Color::srgb(0x05070b).alpha(0.4));
    frame.border(1.0, if text.focused { accent().alpha(0.75) } else { hairline(0.08) }).child(input)
}

/// A capsule `width` across to look through a list with: what is typed narrows it
/// down at once, and `changed` hears of it. Escape empties the field, and leaves
/// it when it is empty. `prompt` is already in the window's language.
#[allow(clippy::too_many_arguments)]
pub fn finder(
    app: &Tint,
    key: &'static str,
    prompt: &str,
    text: &TextEdit,
    width: f32,
    edit: impl Fn(&mut Tint) -> &mut TextEdit + Clone + 'static,
    changed: impl Fn(&mut Tint, &mut Tx) + Clone + 'static,
    submit: impl Fn(&mut Tint, &mut Tx) + 'static,
) -> El {
    let s = app.scale();
    let height = s.px(28.0).max(24.0);
    let clear = {
        let (edit, changed) = (edit.clone(), changed.clone());
        move |app: &mut Tint, tx: &mut Tx| {
            *edit(app) = TextEdit::default();
            tx.focus(key, false);
            changed(app, tx);
        }
    };
    let (escape, held) = (clear.clone(), edit.clone());
    let input = typed(app, text, 12.5, height)
        .key(key)
        .label(prompt)
        .max_len(128)
        .placeholder(prompt, WHITE.alpha(0.6))
        .on_edit(edit)
        .on_key_preview(move |app: &mut Tint, event, tx: &mut Tx| {
            let field = held(app);
            if event.key != Key::Escape || field.is_composing() {
                return false;
            }
            if field.text.is_empty() {
                // The key goes on to whatever the field is in, which may close by it.
                tx.blur();
                return false;
            }
            escape(app, tx);
            true
        })
        .on_input_change(changed)
        .on_submit(submit);
    let mut frame = row()
        .size(width, height)
        .center_y()
        .pl(s.px(10.0))
        .pr(s.px(4.0))
        .gap(s.px(7.0))
        .radius(height / 2.0)
        .fill(WHITE.alpha(if text.focused { 0.1 } else { 0.07 }))
        .border(1.0, if text.focused { accent().alpha(0.6) } else { hairline(0.0) })
        .child(s.symbol(&SEARCH, 15.0, if text.focused { 0.75 } else { 0.5 }))
        .child(input);
    if !text.text.is_empty() {
        let side = s.px(20.0);
        let close = el()
            .key(format!("{key}-clear"))
            .size(side, side)
            .radius(side / 2.0)
            .center()
            .role("button")
            .label(t("Clear"))
            .help(t("Clear"))
            .hover_fill(WHITE.alpha(0.12))
            .on_press(clear)
            .child(s.symbol(&CLOSE, 11.0, 0.8));
        frame = frame.child(close);
    }
    frame
}
