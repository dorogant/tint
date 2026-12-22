//! Playback in Settings: this computer as a player, the Soloist it takes, and
//! the equalizer.

use crate::app::{Intent, Tint};
use crate::controls::{Kit, chip, toggle};
use crate::form::{chief, field, group, line, named, push, trouble, words};
use crate::fx;
use crate::model::{Engine, Link, Secret, Shaping, Stage};
use crate::settings::{Curve, Equalizer};
use crate::theme::{BLACK, SECONDARY, TERTIARY, TROUBLE, WHITE, accent};
use crate::words::{fill, relay, t};
use rune::{Color, Drag, El, FileDialogOptions, Tx, col, el, row};

pub(super) fn playback(app: &Tint, width: f32) -> Vec<El> {
    let mut groups = vec![here(app), soloist(app)];
    if app.engine.equalizer {
        groups.push(equalizer(app, width));
    }
    groups
}

/// Where playback on this computer stands, in a sentence, and what can be done about it.
pub(crate) fn standing(engine: &Engine) -> String {
    match &engine.stage {
        Stage::Unsupported => t("This window can't play by itself.").into(),
        Stage::Off => t("Songs play on another of your Spotify devices.").into(),
        Stage::Starting => t("Starting Soloist…").into(),
        Stage::NoEngine => t("Needs Spotify Soloist, Spotify's own player for computers.").into(),
        Stage::NoKey => t("Soloist needs an API key of yours.").into(),
        Stage::Pairing(device) => fill("Open Spotify on your phone or computer and select \"%@\" under Devices to finish pairing.", &[device]),
        Stage::Ready => t("Songs play here.").into(),
        Stage::Failed(message) => relay(message),
        Stage::Expired => t("This Soloist is past the 90 days Spotify lets one run. Get a newer one.").into(),
    }
}

fn here(app: &Tint) -> El {
    let on = app.settings.plays_here;
    // Chosen before there is an account to play for.
    let waiting = on && app.engine.stage == Stage::Off;
    let standing = if waiting { t("Songs will play here once Spotify is connected.").into() } else { standing(&app.engine) };
    let control = toggle(Kit::of(app), "plays-here", t("Play on this computer"), on, |app: &mut Tint, on, tx: &mut Tx| app.send(tx, Intent::PlayHere(on)));
    let mut rows = vec![named(app, t("Play on this computer"), &standing, control)];
    if on && matches!(app.engine.stage, Stage::Ready | Stage::Failed(_) | Stage::Pairing(_)) {
        let name = if app.engine.stage == Stage::Ready { "Reconnect Soloist" } else { "Try again" };
        rows.push(line(app, "Connection", "", push(app, "engine-again", name, true, |app, tx| app.send(tx, Intent::Reconnect))));
    }
    group(app, "This computer", "Tint streams only: it doesn't save audio to disk. Soloist manages lossless quality, normalization, gapless playback and crossfade.", rows)
}

fn soloist(app: &Tint) -> El {
    let s = app.scale();
    let engine = &app.engine;
    let place = match &engine.found {
        Some(found) => s.digits(found.clone(), 12.0, 500.0, SECONDARY).shrink().truncate(),
        None => s.label(t("Not installed"), 12.5, 600.0, 1.0).color(Color::srgb(TROUBLE)),
    };
    let mut get = row().w_full().flex_wrap().py(s.px(10.0)).center_y().gap(s.px(8.0));
    if engine.homebrew {
        let name = if engine.installing {
            "Working…"
        } else if engine.found.is_none() {
            "Install with Homebrew"
        } else {
            "Update with Homebrew"
        };
        get = get.child(push(app, "engine-install", name, !engine.installing, |app, tx| app.send(tx, Intent::InstallEngine)));
    }
    get = get
        .child(push(app, "engine-download", "Download from Spotify", true, |app, tx| app.send(tx, Intent::Open(Link::SoloistDownloads))))
        .child(push(app, "engine-choose", "Choose…", true, choose))
        .child(push(app, "engine-look", "Check Again", true, |app, tx| app.send(tx, Intent::FindEngine)));
    let mut rows = vec![line(app, "Spotify Soloist", "", place), get];
    if let Some(why) = &engine.trouble {
        rows.push(row().w_full().py(s.px(11.0)).child(trouble(app, "engine-trouble", &relay(why))));
    }
    let mut keys = row().center_y().gap(s.px(8.0)).child(push(app, "soloist-dashboard", "Get a key", true, |app, tx| {
        app.send(tx, Intent::Open(Link::SpotifyDashboard))
    }));
    if engine.has_key {
        keys = keys.child(push(app, "soloist-key-forget", "Forget the key", true, |app, tx| app.send(tx, Intent::SoloistKey(None))));
    }
    let kept = if engine.has_key { "Kept on this computer, for this app alone." } else { "Yours, from Spotify's developer dashboard." };
    rows.push(line(app, "API key", kept, keys));
    let typed = !app.preferences.key.text.trim().is_empty();
    rows.push(
        row()
            .w_full()
            .min_h(s.px(52.0))
            .center_y()
            .gap(s.px(10.0))
            .child(field(app, "soloist-key", if engine.has_key { "New Soloist API Key" } else { "Soloist API Key" }, true, |app| &mut app.preferences.key, &app.preferences.key, save_key))
            .child(chief(app, "soloist-key-save", "Save & Connect", typed && engine.found.is_some(), save_key)),
    );
    let note = if cfg!(windows) {
        "Generate a key under Spotify Soloist API Key in Spotify's developer dashboard and paste it here. Soloist builds expire after 90 days; download a fresh one from Spotify when Tint asks."
    } else {
        "Generate a key under Spotify Soloist API Key in Spotify's developer dashboard and paste it here. Soloist builds expire after 90 days; update with Homebrew or download a fresh one from Spotify when Tint asks."
    };
    group(app, "Spotify Soloist", note, rows)
}

fn save_key(app: &mut Tint, tx: &mut Tx) {
    let key = app.preferences.key.text.trim().to_owned();
    if key.is_empty() || app.engine.found.is_none() {
        return;
    }
    app.preferences.key = rune::TextEdit::new("").secure();
    app.send(tx, Intent::SoloistKey(Some(Secret(key))));
}

/// Points at a Soloist kept somewhere Tint doesn't look.
pub(crate) fn choose(_: &mut Tint, tx: &mut Tx) {
    let options = FileDialogOptions { title: t("Choose Spotify Soloist").into(), ..FileDialogOptions::default() };
    tx.open_file(options, |app: &mut Tint, answer, tx| {
        if let Ok(Some(path)) = answer {
            app.settings.soloist = Some(path.to_string_lossy().into_owned());
            app.send(tx, Intent::FindEngine);
        }
    });
}

// MARK: The equalizer

fn equalizer(app: &Tint, width: f32) -> El {
    let s = app.scale();
    let held = &app.settings.equalizer;
    let curve = held.curve();
    let mut curves = row().w_full().flex_wrap().gap(s.px(7.0)).py(s.px(12.0));
    for choice in Curve::ALL {
        let choice = *choice;
        curves = curves.child(chip(Kit::of(app), format!("curve-{choice:?}").to_lowercase(), t(choice.label()), curve == Some(choice), move |app: &mut Tint, _: &mut Tx| {
            app.settings.equalizer.gains = choice.gains();
        }));
    }
    let inside = width - s.px(28.0);
    let tall = s.px(132.0);
    let scale = col()
        .h(tall)
        .w(s.px(26.0))
        .justify_between()
        .child(s.digits("+12", 10.0, 500.0, TERTIARY))
        .child(s.digits("0", 10.0, 500.0, TERTIARY))
        .child(s.digits("\u{2212}12", 10.0, 500.0, TERTIARY));
    let each = ((inside - s.px(26.0)) / Equalizer::BANDS.len() as f32).floor();
    let mut bands = row().w_full().pt(s.px(4.0)).pb(s.px(14.0)).child(scale);
    for index in 0..Equalizer::BANDS.len() {
        bands = bands.child(band(app, index, each, tall));
    }
    if !held.on {
        (curves, bands) = (curves.opacity(0.5), bands.opacity(0.5));
    }
    let mut rows = vec![crate::form::switch(app, "equalizer-on", "Equalizer", "", held.on, true, |app, on| app.settings.equalizer.on = on)];
    if held.on && app.engine.shaping == Shaping::Waiting {
        rows.push(words(app, crate::visuals::DEAF));
    }
    rows.extend([curves, bands]);
    group(
        app,
        "Equalizer",
        "The equalizer routes Spotify Soloist or YouTube Music through Tint, adding a short delay. Boosts lower the overall level to prevent distortion.",
        rows,
    )
}

/// One band: a track with its level in the middle, filled from there to the ball.
fn band(app: &Tint, index: usize, width: f32, height: f32) -> El {
    let s = app.scale();
    let gain = app.settings.equalizer.gains[index];
    let (low, high) = (*Equalizer::GAIN.start(), *Equalizer::GAIN.end());
    let ball = s.px(16.0);
    let travel = height - ball;
    let place = |gain: f32| (high - gain) / (high - low) * travel;
    let (at, middle) = (place(gain), place(0.0));
    let bar = s.px(4.0);
    let left = (width - bar) / 2.0;
    let drag = move |app: &mut Tint, drag: &mut Drag, _: &mut Tx| {
        let gain = high - ((drag.y - ball / 2.0) / travel).clamp(0.0, 1.0) * (high - low);
        // Half a decibel at a time, and flat is easy to find again.
        let gain = if gain.abs() < 0.7 { 0.0 } else { (gain * 2.0).round() / 2.0 };
        app.settings.equalizer.set(index, gain);
    };
    let hertz = Equalizer::BANDS[index];
    let name = if hertz >= 1000.0 { format!("{}k", hertz / 1000.0) } else { format!("{hertz}") };
    let track = el()
        .key(format!("band-{index}"))
        .size(width, height)
        .role("slider")
        .label(format!("{name} Hz"))
        .a11y_value(format!("{gain:+} dB"))
        .range_value(f64::from(gain), f64::from(low), f64::from(high))
        .focusable(true)
        .on_drag(drag)
        .on_step(move |app: &mut Tint, steps: i32, _: &mut Tx| {
            let gain = app.settings.equalizer.gains[index];
            app.settings.equalizer.set(index, gain + steps as f32);
        })
        .child(el().absolute(left, ball / 2.0).size(bar, travel).radius(bar / 2.0).fill(WHITE.alpha(0.13)))
        .child(el().absolute(left, ball / 2.0 + at.min(middle)).size(bar, (at - middle).abs()).radius(bar / 2.0).fill(accent()))
        .child(
            fx::plate(fx::metal_own(app.settings.metal), ball, ball, ball / 2.0)
                .key(format!("band-{index}-ball"))
                .absolute((width - ball) / 2.0, at)
                .shadow(1.0, 3.0, BLACK.alpha(0.35)),
        );
    col().w(width).center_y().gap(s.px(6.0)).child(track).child(s.digits(name, 10.0, 500.0, SECONDARY))
}
