//! The live background's choices (`VisualOptions` on the Mac): which kind is
//! behind the window's glass, ready-made looks, and every knob of the one that
//! is on. The toolbar's popover shows the first two; Settings shows them all.
//! A kind is a mark and a name. What it looks like is behind the window as soon as it
//! is pressed, so nothing here draws a background, let alone eight, or describes one.

use crate::app::{Intent, Tint};
use crate::backdrop::Backdrop;
use crate::controls::{Kit, PRESSED, Segment, chip, segmented, toggle};
use crate::form::{dial, dimmed, line, named, push, segment, switch, tiles, trouble};
use crate::icons::{CARRIAGE, LAMPS, PLATE, SHADE, SIDE_WINDOW, SLATS, SWELL, SWIRL};
use crate::looks::Status;
use crate::model::Link;
use crate::preferences::Section;
use crate::settings::{Background, Preset, Tuning};
use crate::theme::{Scale, TERTIARY, WHITE};
use crate::words::t;
use rune::{Align, El, Icon, ScrollSpec, Side, Tx, col, el, row, spacer};

/// The open popover. Drawn only while it is open.
pub fn panel(app: &Tint) -> El {
    let s = app.scale();
    // Two lines of presets, and no wider: it lies over what it changes.
    let (width, edge) = (s.px(358.0), s.px(14.0));
    // Why nothing moves, where something should. That it moves with the music is there to see.
    let still = || app.still.get().then(|| s.label(t("Reduce Motion is on, so the background keeps still."), 11.5, 400.0, TERTIARY).wrap());
    let note = unheard(app, "visuals-unheard", false).or_else(still);
    let more = push(app, "visuals-more", "Fine-tune", true, |app: &mut Tint, tx: &mut Tx| app.open_settings(Some(Section::Background), tx));
    // The smallest window is too low for all of it at the large size. It ends at the panel's edge
    // then, in the middle of something, which says that there is more.
    let choices = col()
        .key("visuals-choices")
        .w_full()
        .pb(s.px(8.0))
        .shrink()
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(kinds(app, width - 2.0 * edge, 4).py(s.px(10.0)))
        .children((app.settings.background.now.kind == Backdrop::Train).then(|| hour(app).min_h(s.px(30.0)).pt(0.0).pb(s.px(12.0))))
        .child(presets(app, s.by(0.92)).pb(s.px(4.0)))
        .child(automatic(app, false).min_h(s.px(34.0)).py(s.px(4.0)))
        .children(note.map(|note| note.pb(s.px(5.0))));
    s.popover()
        .key("visuals-panel")
        .role("dialog")
        .label(t("Live background"))
        .w(width)
        .px(edge)
        .pt(s.px(12.0))
        .child(row().w_full().center_y().child(s.label(t("Live background"), 15.0, 700.0, 1.0)).child(spacer()).child(more))
        .child(choices)
        .anchored_fit("tool-visuals", Side::Bottom, Align::End, s.px(8.0))
        .modal(true, |app: &mut Tint| app.toolbar.visuals = false)
}

/// Why nothing moves with the music, where what would is chosen: Tint can't hear
/// the player. The system asks once whether it may, and never says what was answered.
/// So here is the way to where it is asked. The button is under the words, or beside them where there is room.
pub(crate) fn unheard(app: &Tint, key: &'static str, room: bool) -> Option<El> {
    let s = app.scale();
    app.engine.unheard.then(|| {
        // Nothing tells the host when it is allowed. It listens anew as they come back, until it hears something.
        let words = trouble(app, key, t("Tint can't hear the music. Allow System Audio Recording for it."));
        let open = push(app, format!("{key}-open"), "Open System Settings", true, |app: &mut Tint, tx: &mut Tx| {
            app.send(tx, Intent::Open(Link::Hearing));
        });
        if room {
            row().w_full().center_y().gap(s.px(14.0)).child(words.center_y().shrink().min_w(0.0)).child(open)
        } else {
            col().w_full().items_start().gap(s.px(8.0)).child(words).child(open.ml(s.px(24.0)))
        }
    })
}

/// Said while the equalizer has no sound to shape. Only the Mac has a permission that may be missing.
pub(crate) const DEAF: &str = if cfg!(target_os = "macos") {
    "Waiting for player audio. Check Tint’s System Audio Recording access in System Settings → Privacy & Security."
} else {
    "Waiting for player audio."
};

/// Every kind on a tile of its own, so many `across` a line of `width`.
pub(crate) fn kinds(app: &Tint, width: f32, across: usize) -> El {
    let now = app.settings.background.now.kind;
    let tile = |kind: Backdrop| {
        let press = move |app: &mut Tint| app.look_by_hand(|background| background.show(kind));
        (format!("pick-{}", kind.name().to_lowercase().replace(' ', "-")), mark(kind), kind.name(), kind.about(), now == kind, press)
    };
    tiles(app, "Live background", width, across, Backdrop::ALL.into_iter().map(tile))
}

/// What stands for a kind: the thing it is made of, in a few lines.
fn mark(kind: Backdrop) -> &'static Icon {
    match kind {
        Backdrop::Mercury => &SWELL,
        Backdrop::Prism => &SLATS,
        Backdrop::Fluid => &SWIRL,
        Backdrop::Beams => &LAMPS,
        Backdrop::Car => &SIDE_WINDOW,
        Backdrop::Train => &CARRIAGE,
        Backdrop::Chladni => &PLATE,
        Backdrop::Gradient => &SHADE,
    }
}

/// The ready-made looks, one press each so they can be compared quickly, on chips of the size `s`.
pub(crate) fn presets(app: &Tint, s: Scale) -> El {
    let kit = Kit { scale: s, ..Kit::of(app) };
    let chosen = app.settings.background.preset;
    let mut chips = row().w_full().flex_wrap().gap(s.px(6.0));
    for preset in Preset::GENERAL.into_iter().chain(Preset::GENRES).chain([Preset::Custom]) {
        // Custom brings back what was last tuned by hand, once something was.
        if preset == Preset::Custom && chosen != preset && app.settings.background.custom.is_none() {
            continue;
        }
        let key = format!("preset-{preset:?}").to_lowercase();
        chips = chips.child(chip(kit, key, t(preset.label()), chosen == preset, move |app: &mut Tint, _: &mut Tx| {
            app.look_by_hand(|background| background.choose(preset));
        }));
    }
    chips
}

/// The switch for looks that pick themselves (`looks`). On, it says what the song
/// that is on got and why. Off, it says what it would do, where there is room for that.
pub(crate) fn automatic(app: &Tint, roomy: bool) -> El {
    let s = app.scale();
    let on = app.settings.background.automatic;
    let help = "Picks a preset for each song from its genre on Spotify, or from how it sounds. Choosing a preset or moving a slider turns it off.";
    let status = app.looks.status.as_ref().filter(|_| on);
    let about = status.map(Status::caption).unwrap_or_else(|| if roomy { t(help).to_owned() } else { String::new() });
    let mut controls = row().center_y().gap(s.px(12.0));
    // A choice of the listener's own for a song would otherwise be there for good.
    if matches!(status, Some(Status::Chosen(_))) {
        controls = controls.child(push(app, "look-forget", "Forget", true, |app: &mut Tint, _: &mut Tx| app.forget_look()));
    }
    let flip = toggle(Kit::of(app), "auto-preset", t("Auto preset"), on, |app: &mut Tint, on, _: &mut Tx| app.settings.background.automatic = on);
    named(app, t("Auto preset"), &about, controls.child(flip)).help(t(help))
}

/// Every knob, in rows. One that does nothing for the chosen kind keeps its
/// place, dimmed, so changing the kind doesn't make the page jump. The last two
/// places are for what a kind has of its own.
pub(crate) fn tuning(app: &Tint, look: &Background) -> Vec<El> {
    let kind = look.now.kind;
    let knobs = &look.now.tuning;
    let live = kind.is_live();
    let sand = kind == Backdrop::Chladni;
    let mut rows = vec![
        dial(app, "reactivity", "Reactivity", knobs.reactivity, Tuning::REACTIVITY, live, |app, value| turn(app, |knobs| knobs.reactivity = value)),
        dial(app, "speed", "Speed", knobs.speed, Tuning::SPEED, live, |app, value| turn(app, |knobs| knobs.speed = value)),
        dial(app, "glow", "Glow", knobs.glow, Tuning::GLOW, live, |app, value| turn(app, |knobs| knobs.glow = value)),
        dial(app, "vividness", "Vividness", knobs.vividness, Tuning::VIVIDNESS, live, |app, value| turn(app, |knobs| knobs.vividness = value)),
        dial(app, "blur", "Blur", look.blur, Background::BLUR, live, |app, value| app.settings.background.blur = value),
        // The aluminium plate is shaken by every tone alike: it has no drums to hit it harder.
        dial(app, "punch", "Bass punch", knobs.punch, Tuning::PUNCH, live && !(sand && look.physical), |app, value| turn(app, |knobs| knobs.punch = value)),
    ];
    // How large the figures are is a taste, like the blur: no preset sets it, and turning it leaves the preset alone.
    rows.push(dial(app, "figures", "Figure size", look.figures, Background::FIGURES, sand, |app, value| {
        app.settings.background.figures = value
    }));
    if sand {
        rows.extend(plate(app, look));
        return rows;
    }
    let stage = kind == Backdrop::Beams;
    rows.push(if kind == Backdrop::Train { hour(app) } else { dimmed(line(app, "Beam count", "", stepper(app, knobs.beams)), stage) });
    rows.push(switch(app, "strobe", "Strobe on the beat", "", look.strobe, stage, |app, on| app.settings.background.strobe = on));
    rows
}

/// When the train goes by. A taste as well, and the one thing to choose about it: the popover has it too.
fn hour(app: &Tint) -> El {
    let s = app.scale();
    let hours = [(false, "train-evening", "Evening"), (true, "train-night", "Night")]
        .map(|(night, key, name)| Segment::new(night, key, t(name), segment(s, t(name))));
    let night = app.settings.background.night;
    line(app, "Time of day", "", segmented(Kit::of(app), 28, s.px(28.0), &hours, night, |app: &mut Tint, night, _: &mut Tx| app.settings.background.night = night))
}

/// What there is to choose about Chladni's plate. A taste, as its size is: it goes with every preset.
fn plate(app: &Tint, look: &Background) -> [El; 2] {
    let s = app.scale();
    let ways = [(false, "plate-musical", "Musical"), (true, "plate-physical", "Physical")]
        .map(|(physical, key, name)| Segment::new(physical, key, t(name), segment(s, t(name))));
    let way = segmented(Kit::of(app), 25, s.px(30.0), &ways, look.physical, |app: &mut Tint, physical, _: &mut Tx| {
        app.settings.background.physical = physical;
    });
    let about = "Musical follows the melody and beat. Physical lets the sand settle where an aluminum plate vibrates least.";
    let bow = "Shake the plate away from its center to reveal asymmetric patterns.";
    [
        line(app, "Plate mode", about, way),
        switch(app, "off-center", "Off-center drive", bow, look.off_center, look.physical, |app, on| app.settings.background.off_center = on),
    ]
}

fn turn(app: &mut Tint, change: impl FnOnce(&mut Tuning)) {
    app.look_by_hand(|background| background.tune(|look| change(&mut look.tuning)));
}

/// A small whole number between a minus and a plus.
fn stepper(app: &Tint, beams: u8) -> El {
    let s = app.scale();
    let (low, high) = (*Tuning::BEAMS.start(), *Tuning::BEAMS.end());
    let step = |key: &'static str, sign: &'static str, name: &str, to: Option<u8>| {
        let side = s.px(26.0);
        let face = el().key(key).size(side, side).radius(side / 2.0).center().fill(WHITE.alpha(0.1)).role("button").label(t(name)).child(s.label(sign, 14.0, 600.0, 0.9));
        match to {
            Some(to) => face
                .focusable(true)
                .hover_fill(WHITE.alpha(0.18))
                .press_scale(PRESSED)
                .on_press(move |app: &mut Tint| turn(app, |knobs| knobs.beams = to)),
            None => face.disabled(true).opacity(0.4),
        }
    };
    row()
        .center_y()
        .gap(s.px(8.0))
        .child(step("beams-fewer", "\u{2212}", "Fewer beams", (beams > low).then(|| beams - 1)))
        .child(s.digits(beams.to_string(), 13.0, 600.0, 0.95).w(s.px(22.0)).align(Align::Center))
        .child(step("beams-more", "+", "More beams", (beams < high).then(|| beams + 1)))
}
