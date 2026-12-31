//! The equalizer in Settings: which output it is set for, a ready-made sound or one of the
//! listener's own, the bands to pull, what pays for the boosts, and an effect on top.
//!
//! What there is and where it stands is Rustify's (crates/rustify/src/equalizer.rs in
//! https://github.com/Davidonchik/rustify), built from this window's own controls.
//! Copyright (c) 2026 Rustify contributors. MIT licence: THIRD_PARTY_LICENSES.md has it.

use crate::app::{State, Tint};
use crate::components::swapped;
use crate::controls::{Kit, PRESSED, Segment, chip, segmented, sheen, slider, toggle};
use crate::form::{self, chief, dimmed, marked, push, segment, words};
use crate::icons::{CLOSE, DOWN, PLUS, REDO, REPEAT, UNDO, VOLUME, WAVES};
use crate::model::Shaping;
use crate::settings::{Curve, Effect, Equalizer, Tone};
use crate::theme::{INK, SECONDARY, TERTIARY, WHITE, accent, accent_ink, hairline, well};
use crate::words::{decimal, fill, t};
use rune::{Color, El, Icon, Key, PopupItem, PopupMenu, TextEdit, Tx, col, el, icon, row, spacer};

mod chart;

/// The rate the page works its numbers out for. Most of what plays comes at it, and what comes
/// at another differs by less than anybody hears.
const RATE: f32 = 48_000.0;

/// What the page keeps between view builds.
#[derive(Default)]
pub(crate) struct Page {
    /// It shows the line as it comes out, and not the bands.
    response: bool,
    /// The name a preset is being saved under, while it is typed.
    naming: bool,
    name: TextEdit,
    /// The output whose sound that is. It may go to another before the name is typed.
    named_for: Option<String>,
    /// The preset of the listener's own that was chosen last: what is changed after that is
    /// most likely to be saved in its place.
    chosen: String,
    /// What was set when the hand took hold of something.
    taken: Option<Set>,
    /// That is the level's slider, and the hand still has it.
    sliding: bool,
    /// What Undo brings back, or Redo.
    before: Option<Set>,
    gauge: chart::Gauge,
}

/// What was set at one time, for the output it was set for.
#[derive(Clone, Debug, PartialEq)]
struct Set {
    output: Option<String>,
    tone: Tone,
    effect: Effect,
    /// It was undone, and is what Redo brings back.
    undone: bool,
}

impl Set {
    fn of(equalizer: &Equalizer) -> Set {
        Set { output: equalizer.output.clone(), tone: equalizer.tone, effect: equalizer.effect, undone: false }
    }

    fn is(&self, equalizer: &Equalizer) -> bool {
        (self.tone, self.effect) == (equalizer.tone, equalizer.effect)
    }
}

impl Page {
    pub(super) fn pose(&mut self, response: bool, naming: Option<&str>) {
        (self.response, self.naming) = (response, naming.is_some());
        self.name = TextEdit::new(naming.unwrap_or_default());
    }

    /// Settings were closed.
    pub(super) fn close(&mut self) {
        (self.naming, self.taken, self.sliding) = (false, None, false);
        self.gauge.show(false);
    }

    /// The hand takes hold of a band or the slider. All it does until it lets go is one change.
    fn take(&mut self, equalizer: &Equalizer) {
        self.taken = Some(Set::of(equalizer));
    }

    /// It let go, or gave up, and then everything is as it was. What was set when it took hold is
    /// kept a while: a second press right after belongs to the same change. Headphones may have
    /// gone in the middle of it, and what was set for them is nothing to the speakers.
    fn let_go(&mut self, equalizer: &mut Equalizer, gave_up: bool) {
        let Some(taken) = self.taken.as_ref().filter(|taken| taken.output == equalizer.output) else { return };
        if gave_up {
            (equalizer.tone, equalizer.effect) = (taken.tone, taken.effect);
        } else if !taken.is(equalizer) {
            self.before = Some(taken.clone());
        }
    }

    /// What Undo or Redo would bring back now. Nothing, on another output than it was set for.
    fn other(&self, equalizer: &Equalizer) -> Option<&Set> {
        self.before.as_ref().filter(|before| before.output == equalizer.output && !before.is(equalizer))
    }
}

/// Changes what is set at once, and remembers what was for Undo.
fn change(app: &mut Tint, change: impl FnOnce(&mut Equalizer)) {
    let was = Set::of(&app.settings.equalizer);
    change(&mut app.settings.equalizer);
    if !was.is(&app.settings.equalizer) {
        app.preferences.equalizer.before = Some(was);
    }
}

fn swap(app: &mut Tint, _: &mut Tx) {
    let Some(was) = app.preferences.equalizer.other(&app.settings.equalizer).cloned() else { return };
    let now = Set { undone: !was.undone, ..Set::of(&app.settings.equalizer) };
    (app.settings.equalizer.tone, app.settings.equalizer.effect) = (was.tone, was.effect);
    app.preferences.equalizer.before = Some(now);
}

/// A gain as it is written: with its sign, and a real minus.
fn signed(gain: f32) -> String {
    // What is a hair under nothing is nothing, and has no sign.
    if gain.abs() < 0.05 { "0".into() } else { decimal(format!("{gain:+}").replace('-', "\u{2212}")) }
}

fn decibels(gain: f32) -> String {
    format!("{} {}", signed(gain), t("dB"))
}

/// The page, in `width` points. Below 520 inside, three of its buttons have their marks alone.
pub(super) fn equalizer(app: &Tint, width: f32) -> Vec<El> {
    let s = app.scale();
    let edge = s.px(14.0);
    let inside = width - edge * 2.0;
    let narrow = inside < s.px(520.0);
    let equalizer = &app.settings.equalizer;
    let level = equalizer.tone.level(RATE);
    let mut card = col().w_full().radius(s.px(12.0)).fill(well()).px(edge).pt(s.px(4.0)).pb(s.px(8.0)).child(head(app));
    if equalizer.on && app.engine.shaping == Shaping::Waiting {
        card = card.child(words(app, crate::visuals::DEAF).key("equalizer-waiting"));
    }
    let line = if app.preferences.equalizer.naming { naming(app) } else { presets(app, narrow) };
    card = card
        .child(el().key("equalizer-line").w_full().h(s.px(40.0)).mount_whole().child(swapped(app, line)))
        .child(chart::chart(app, inside, level).mt(s.px(2.0)))
        .children(preamp(app, inside, narrow, level))
        .child(effect(app, narrow))
        .child(foot(app));
    let note = "The equalizer sends Spotify Soloist or YouTube Music through Tint, which adds a short delay. Every output, your headphones for one, keeps a sound of its own.";
    vec![col().w_full().gap(s.px(7.0)).child(card).child(s.label(t(note), 11.5, 400.0, TERTIARY).px(s.px(4.0)).wrap())]
}

/// The output it is set for, how many bands there are, and whether it is on.
fn head(app: &Tint) -> El {
    let s = app.scale();
    let equalizer = &app.settings.equalizer;
    let output = app.engine.output.as_deref().unwrap_or(t("This computer"));
    let output = row()
        .key("equalizer-output")
        .shrink()
        .min_w(0.0)
        .center_y()
        .gap(s.px(8.0))
        .help(t("What you set is kept for each output"))
        .child(s.symbol(&VOLUME, 16.0, SECONDARY))
        .child(s.label(output, 13.0, 500.0, SECONDARY).shrink().truncate());
    let modes = [(false, "equalizer-basic", "Basic"), (true, "equalizer-pro", "Pro")];
    let modes = modes.map(|(pro, key, name)| Segment::new(pro, key, t(name), segment(s, t(name))));
    row()
        .w_full()
        .h(s.px(48.0))
        .center_y()
        .gap(s.px(14.0))
        .child(output)
        .child(spacer())
        .child(segmented(Kit::of(app), 27, s.px(30.0), &modes, equalizer.tone.pro, |app: &mut Tint, pro, _: &mut Tx| {
            change(app, |equalizer| equalizer.tone.pro = pro)
        }))
        .child(toggle(Kit::of(app), "equalizer-on", t("Equalizer"), equalizer.on, |app: &mut Tint, on, _: &mut Tx| {
            app.settings.equalizer.on = on;
        }))
}

/// A capsule that says what is chosen of `what`, and opens a menu to choose another from.
fn menu(app: &Tint, key: &'static str, what: &str, chosen: &str, width: f32, open: impl Fn(&mut Tint, &mut Tx) + 'static) -> El {
    let s = app.scale();
    let height = s.px(28.0).max(24.0);
    let capsule = row()
        .key(key)
        .size(width, height)
        .px(s.px(12.0))
        .gap(s.px(6.0))
        .center_y()
        .radius(height / 2.0)
        .fill(WHITE.alpha(0.1))
        .role("button")
        .label(format!("{what}: {chosen}"))
        .focusable(true)
        .hover_group_pointer()
        .child(sheen(height / 2.0))
        .child(s.label(chosen, 12.0, 600.0, 0.95).shrink().truncate())
        .child(spacer())
        .child(icon(&DOWN, s.px(11.0)).color(WHITE.alpha(0.66)));
    capsule.press_scale(0.97).on_press(open)
}

/// A round button with a mark. Lit, what it stands for is on.
fn round(
    app: &Tint,
    key: &'static str,
    glyph: &'static Icon,
    name: &str,
    lit: bool,
    enabled: bool,
    press: impl Fn(&mut Tint, &mut Tx) + 'static,
) -> El {
    let s = app.scale();
    let side = s.px(28.0).max(24.0);
    let ink = if lit { Color::srgb(INK) } else { WHITE.alpha(0.86) };
    let button = el()
        .key(key)
        .size(side, side)
        .radius(side / 2.0)
        .center()
        .fill(if lit { accent().alpha(0.9) } else { WHITE.alpha(0.1) })
        .role("button")
        .label(t(name))
        .help(t(name))
        .child(sheen(side / 2.0))
        .child(s.symbol(glyph, 14.0, 1.0).color(ink));
    if enabled {
        button.focusable(true).hover_group_pointer().press_scale(PRESSED).on_press(press)
    } else {
        button.disabled(true).opacity(0.42)
    }
}

// MARK: Presets

/// What is chosen: one of the listener's own by its name, a ready-made one, or neither any more.
fn chosen(equalizer: &Equalizer) -> &str {
    let own = equalizer.own().map(|at| equalizer.saved[at].name.as_str());
    own.or_else(|| equalizer.curve().map(|curve| t(curve.label()))).unwrap_or_else(|| t("Custom"))
}

fn presets(app: &Tint, narrow: bool) -> El {
    let s = app.scale();
    let equalizer = &app.settings.equalizer;
    let mut line = row().key("equalizer-presets").w_full().h(s.px(40.0)).center_y().gap(s.px(8.0)).child(menu(
        app,
        "equalizer-preset",
        t("Preset"),
        chosen(equalizer),
        s.px(if narrow { 144.0 } else { 190.0 }),
        choose,
    ));
    // What has a name already needs none.
    if equalizer.own().is_none() && equalizer.curve().is_none() {
        line = line.child(if narrow {
            round(app, "equalizer-save", &PLUS, "Save as preset", false, true, name)
        } else {
            marked(app, "equalizer-save", Some(&PLUS), "Save as preset", true, name)
        });
    }
    let shown = equalizer.spectrum && !app.still.get();
    let show = |app: &mut Tint, _: &mut Tx| app.settings.equalizer.spectrum = !app.settings.equalizer.spectrum;
    let spectrum = if narrow {
        round(app, "equalizer-spectrum", &WAVES, "Spectrum", shown, true, show).checked(shown)
    } else {
        chip(Kit::of(app), "equalizer-spectrum", t("Spectrum"), shown, show)
    };
    let other = app.preferences.equalizer.other(equalizer);
    let (glyph, name) = if other.is_some_and(|other| other.undone) { (&REDO, "Redo") } else { (&UNDO, "Undo") };
    let undo = round(app, "equalizer-undo", glyph, name, false, other.is_some(), swap);
    let flat = equalizer.tone == Tone { pro: equalizer.tone.pro, ..Tone::default() };
    let level = |app: &mut Tint, _: &mut Tx| {
        app.preferences.equalizer.chosen.clear();
        change(app, |equalizer| equalizer.tone = Curve::Flat.tone(equalizer.tone.pro));
    };
    let reset = if narrow {
        round(app, "equalizer-reset", &REPEAT, "Reset", false, !flat, level)
    } else {
        marked(app, "equalizer-reset", Some(&REPEAT), "Reset", !flat, level)
    };
    // With motion off nothing moves behind the line, and there is nothing to switch.
    let spectrum = dimmed(spectrum, !app.still.get());
    line.child(spacer()).child(spectrum).child(undo).child(reset)
}

/// The listener's own presets, and then the ready-made.
fn choose(app: &mut Tint, tx: &mut Tx) {
    let equalizer = &app.settings.equalizer;
    let (own, curve) = (equalizer.own(), equalizer.curve());
    let mut menu = PopupMenu::new();
    for (at, saved) in equalizer.saved.iter().enumerate() {
        menu = menu.item(PopupItem::new(format!("own {}", saved.name), &saved.name).checked(own == Some(at)));
    }
    if !equalizer.saved.is_empty() {
        menu = menu.separator();
    }
    let curve = curve.filter(|_| own.is_none());
    for ready in Curve::ALL.iter().copied() {
        menu = menu.item(PopupItem::new(ready.label(), t(ready.label())).checked(curve == Some(ready)));
    }
    if let Some(at) = own {
        let name = &equalizer.saved[at].name;
        menu = menu.separator().item(PopupItem::new("delete", fill("Delete “%@”", &[name])).destructive(true)).selected(format!("own {name}"));
    } else if let Some(curve) = curve {
        menu = menu.selected(curve.label());
    }
    tx.popup_menu(menu, "equalizer-preset", |app: &mut Tint, picked: Option<&str>, tx: &mut Tx| {
        let Some(picked) = picked else { return };
        // A menu's answer is no press, and the bands would jump.
        tx.animated();
        let saved = &app.settings.equalizer.saved;
        if let Some(name) = picked.strip_prefix("own ") {
            let Some(tone) = saved.iter().find(|saved| saved.name == name).map(|saved| saved.tone) else { return };
            app.preferences.equalizer.chosen = name.to_owned();
            change(app, |equalizer| equalizer.tone = tone);
        } else if picked == "delete" {
            // The sound stays as it is, under no name.
            if let Some(at) = app.settings.equalizer.own() {
                app.settings.equalizer.saved.remove(at);
                app.preferences.equalizer.chosen.clear();
            }
        } else if let Some(curve) = Curve::ALL.iter().copied().find(|curve| curve.label() == picked) {
            app.preferences.equalizer.chosen.clear();
            change(app, |equalizer| equalizer.tone = curve.tone(equalizer.tone.pro));
        }
    });
}

/// Asks for a name to keep what is set under.
fn name(app: &mut Tint, tx: &mut Tx) {
    let output = app.settings.equalizer.output.clone();
    let page = &mut app.preferences.equalizer;
    (page.naming, page.named_for) = (true, output);
    page.name = TextEdit::new(page.chosen.clone());
    page.name.set_selection(0, page.chosen.len());
    tx.focus("equalizer-name", false);
}

fn save(app: &mut Tint, _: &mut Tx) {
    let name = app.preferences.equalizer.name.text.trim().to_owned();
    if name.is_empty() {
        return;
    }
    let output = app.preferences.equalizer.named_for.take();
    let equalizer = &mut app.settings.equalizer;
    equalizer.save(&name, equalizer.tone_of(output.as_deref()));
    (app.preferences.equalizer.naming, app.preferences.equalizer.chosen) = (false, name);
}

fn naming(app: &Tint) -> El {
    let s = app.scale();
    let text = &app.preferences.equalizer.name;
    let height = s.px(30.0);
    let input = form::typed(app, text, 12.5, height)
        .key("equalizer-name")
        .label(t("Preset name"))
        .max_len(Equalizer::NAME)
        .placeholder(t("Preset name"), WHITE.alpha(0.45))
        .on_edit(|app: &mut Tint| &mut app.preferences.equalizer.name)
        .on_key_preview(|app: &mut Tint, event, _: &mut Tx| {
            // This and not the sheet is what Escape closes.
            let page = &mut app.preferences.equalizer;
            let leaves = event.key == Key::Escape && !page.name.is_composing();
            page.naming &= !leaves;
            leaves
        })
        .on_submit(save);
    let edge = if text.focused { accent().alpha(0.75) } else { hairline(0.08) };
    let field = row().h(height).grow(1.0).shrink().min_w(0.0).center_y().px(s.px(10.0)).radius(s.px(8.0));
    let known = app.settings.equalizer.named(&text.text).is_some();
    row()
        .key("equalizer-naming")
        .w_full()
        .h(s.px(40.0))
        .center_y()
        .gap(s.px(8.0))
        .child(field.fill(Color::srgb(0x05070b).alpha(0.4)).border(1.0, edge).child(input))
        .child(chief(app, "equalizer-keep", if known { "Replace" } else { "Save" }, !text.text.trim().is_empty(), save))
        .child(round(app, "equalizer-forget", &CLOSE, "Cancel", false, true, |app: &mut Tint, _: &mut Tx| {
            app.preferences.equalizer.naming = false;
        }))
}

// MARK: Under the bands

/// The gain on everything, and what else keeps the sound whole. By hand it has a slider, which in a
/// small window is on a line of its own.
fn preamp(app: &Tint, inside: f32, narrow: bool, level: f32) -> Vec<El> {
    let s = app.scale();
    let equalizer = &app.settings.equalizer;
    let auto = equalizer.tone.preamp.is_none();
    let flip = move |app: &mut Tint, auto: bool, _: &mut Tx| {
        change(app, |equalizer| if auto { equalizer.tone.preamp = None } else { equalizer.tone.trim(level) })
    };
    // What it shapes it also holds under full scale. The rest goes by as it came.
    let shapes = equalizer.voice().shapes();
    let ink = if shapes { Color::srgb(0x84e8c1) } else { WHITE.alpha(SECONDARY) };
    let dot = s.px(6.0);
    let limiter = row()
        .key("equalizer-limiter")
        .center_y()
        .gap(s.px(7.0))
        .child(el().size(dot, dot).radius(dot / 2.0).fill(ink))
        .child(s.label(t(if shapes { "Limiter on" } else { "Bypassed" }), 12.0, 600.0, 1.0).color(ink));
    let name = t("Auto preamp");
    let mut line = row()
        .key("equalizer-level")
        .w_full()
        .h(s.px(44.0))
        .center_y()
        .gap(s.px(10.0))
        .child(toggle(Kit::of(app), "equalizer-auto", name, auto, flip))
        .child(s.label(name, 13.0, 600.0, 1.0).help(t("Turns everything down by as much as the boosts add, so that nothing distorts")))
        .child(s.digits(decibels(level), 13.0, 600.0, 1.0).color(accent_ink()).w(s.px(60.0)));
    if auto {
        return vec![line.child(spacer()).child(limiter)];
    }
    let (low, high) = (*Tone::PREAMP.start(), *Tone::PREAMP.end());
    let slide = app.preferences.slides.of("equalizer-preamp");
    let hand = move |app: &mut Tint, at: f32, held: bool, _: &mut Tx| {
        let State { settings, preferences, .. } = &mut **app;
        let (equalizer, page) = (&mut settings.equalizer, &mut preferences.equalizer);
        if !page.sliding {
            page.take(equalizer);
        }
        page.sliding = held;
        equalizer.tone.trim(low + at * (high - low));
        if !held {
            page.let_go(equalizer, false);
        }
    };
    let long = if narrow { inside } else { (inside - s.px(370.0)).clamp(s.px(100.0), s.px(280.0)) };
    let control = slider(Kit::of(app), "equalizer-preamp", t("Preamp"), &slide, (level - low) / (high - low), long, hand)
        .a11y_value(decibels(level))
        .range_value(f64::from(level), f64::from(low), f64::from(high))
        .range_step(f64::from(Tone::STEP))
        .on_set_value(|app: &mut Tint, value: f64, _: &mut Tx| change(app, |equalizer| equalizer.tone.trim(value as f32)))
        .on_step(move |app: &mut Tint, steps: i32, _: &mut Tx| change(app, |equalizer| equalizer.tone.trim(level + steps as f32 * Tone::STEP)));
    if narrow {
        let below = row().key("equalizer-preamp-line").w_full().h(s.px(28.0)).center_y().child(control);
        return vec![line.child(spacer()).child(limiter), below];
    }
    line = line.child(control).child(spacer()).child(limiter);
    vec![line]
}

/// One effect on top of the bands, and how it sounds.
fn effect(app: &Tint, narrow: bool) -> El {
    let s = app.scale();
    let equalizer = &app.settings.equalizer;
    let now = equalizer.effect;
    let choose = |app: &mut Tint, tx: &mut Tx| {
        let now = app.settings.equalizer.effect;
        let effects = Effect::ALL.iter().map(|effect| (effect.label(), t(effect.label())));
        let menu = PopupMenu::picker(effects, now.label());
        tx.popup_menu(menu, "equalizer-effect", |app: &mut Tint, picked: Option<&str>, _: &mut Tx| {
            let Some(effect) = Effect::ALL.iter().copied().find(|effect| picked == Some(effect.label())) else { return };
            change(app, |equalizer| equalizer.effect = effect);
        });
    };
    let heard = equalizer.on && now != Effect::None;
    let about = s.label(t(now.about()), 12.0, 500.0, SECONDARY).shrink().min_w(0.0).max_lines(2);
    row()
        .key("equalizer-effects")
        .w_full()
        .h(s.px(44.0))
        .center_y()
        .gap(s.px(12.0))
        .child(s.label(t("Effect"), 13.0, 600.0, 1.0))
        .child(menu(app, "equalizer-effect", t("Effect"), t(now.label()), s.px(if narrow { 144.0 } else { 170.0 }), choose))
        .child(if heard { about.color(accent_ink()) } else { about })
}

/// What the hand can do here, and the other way to look at it.
fn foot(app: &Tint) -> El {
    let s = app.scale();
    let response = app.preferences.equalizer.response;
    let says = match (response, app.settings.equalizer.tone.pro) {
        (true, _) => "Frequency response \u{b7} Includes preamp gain",
        (false, true) => "12 bands \u{b7} Drag to adjust \u{b7} Double-click to reset \u{b7} Arrow keys for fine tuning",
        (false, false) => "6 bands \u{b7} Drag to adjust \u{b7} Double-click to reset",
    };
    let turn = |app: &mut Tint, _: &mut Tx| {
        let page = &mut app.preferences.equalizer;
        page.response = !page.response;
        page.gauge.show(false);
    };
    row()
        .key("equalizer-foot")
        .w_full()
        .h(s.px(44.0))
        .center_y()
        .gap(s.px(12.0))
        .child(s.label(t(says), 11.5, 400.0, TERTIARY).grow(1.0).shrink().min_w(0.0).max_lines(2))
        .child(push(app, "equalizer-view", if response { "Edit bands" } else { "Response" }, true, turn))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::Nobody;

    /// The page in every state it can be in, asked for in Ukrainian. What the menus offer is what
    /// their buttons say once it is chosen.
    #[test]
    fn every_sentence_of_the_page_has_a_translation() {
        let mut app = Tint::new(Nobody);
        let mut missed = crate::words::untranslated(|| {
            for width in [420.0, 900.0] {
                (app.settings.equalizer, app.preferences.equalizer) = (Equalizer::default(), Page::default());
                app.settings.equalizer.on = true;
                app.engine.output = None;
                for shaping in [Shaping::Idle, Shaping::Waiting, Shaping::On] {
                    app.engine.shaping = shaping;
                    drop(equalizer(&app, width));
                }
                for &effect in Effect::ALL {
                    app.settings.equalizer.effect = effect;
                    drop(equalizer(&app, width));
                }
                for &curve in Curve::ALL {
                    app.settings.equalizer.tone = curve.tone(width > 500.0);
                    drop(equalizer(&app, width));
                }
                // Under no name, by hand, and something to do again.
                app.preferences.equalizer.before = Some(Set { undone: true, ..Set::of(&app.settings.equalizer) });
                app.settings.equalizer.tone.set(1, 5.5);
                app.settings.equalizer.tone.trim(-4.5);
                drop(equalizer(&app, width));
                for named in ["", "Made up"] {
                    let tone = app.settings.equalizer.tone;
                    app.settings.equalizer.save("Made up", tone);
                    app.preferences.equalizer.pose(true, Some(named));
                    drop(equalizer(&app, width));
                }
            }
        });
        missed.retain(|words| words != "Made up");
        assert!(missed.is_empty(), "not in Ukrainian: {missed:#?}");
    }

    #[test]
    fn a_gain_has_its_sign_and_nothing_has_none() {
        let said = [2.5, 3.0, -0.5, -12.0, 0.0, -0.0, 0.04, -0.04].map(signed);
        assert_eq!(said, ["+2.5", "+3", "\u{2212}0.5", "\u{2212}12", "0", "0", "0", "0"]);
    }

    /// Undo is for the output it was set for, and what is there already is nothing to go back to.
    #[test]
    fn only_another_sound_for_this_output_can_be_brought_back() {
        let mut set = Equalizer::default();
        set.go_to("speakers");
        let mut page = Page::default();
        page.take(&set);
        page.let_go(&mut set, false);
        assert_eq!(page.other(&set), None, "the hand came and went");
        page.take(&set);
        set.tone.set(3, 2.0);
        page.let_go(&mut set, false);
        assert_eq!(page.other(&set).map(|was| was.tone), Some(Tone::default()));
        set.tone.set(3, 0.0);
        assert_eq!(page.other(&set), None);
        set.tone.set(3, 2.0);
        set.go_to("headphones");
        assert_eq!(page.other(&set), None);
        set.tone.set(3, -1.0);
        set.go_to("speakers");
        assert!(page.other(&set).is_some());
        // The speakers go while a band is in the hand, and it gives up.
        page.take(&set);
        set.go_to("headphones");
        page.let_go(&mut set, true);
        assert_eq!(set.tone.gains[3], -1.0);
    }
}
