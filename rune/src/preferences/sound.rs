//! Playback in Settings: this computer as a player, and the Soloist it takes.

use crate::app::{Intent, Tint};
use crate::controls::{Kit, toggle};
use crate::form::{chief, field, group, line, named, push};
use crate::model::{Engine, Link, Secret, Stage};
use crate::theme::SECONDARY;
use crate::words::{fill, relay, t};
use rune::{El, Tx, el, row};

pub(super) fn playback(app: &Tint) -> Vec<El> {
    vec![here(app), soloist(app)]
}

/// Where playback on this computer stands, in a sentence, and what can be done about it.
pub(crate) fn standing(engine: &Engine) -> String {
    match &engine.stage {
        Stage::Unsupported => t("This window can't play by itself.").into(),
        Stage::Off => t("Songs play on another of your Spotify devices.").into(),
        Stage::Starting => t(if engine.fetching { "Downloading Soloist…" } else { "Starting Soloist…" }).into(),
        Stage::NoKey => t("Soloist needs an API key of yours.").into(),
        // The first time, Windows asks whether Soloist may be heard on the network. Without that no Spotify sees it.
        Stage::Pairing(device) if cfg!(windows) => fill(
            "Open Spotify on your phone or computer and select \"%@\" under Devices to finish pairing. If it isn't there, both have to be on the same network, and Windows Firewall has to let soloist.exe through.",
            &[device],
        ),
        Stage::Pairing(device) => fill("Open Spotify on your phone or computer and select \"%@\" under Devices to finish pairing.", &[device]),
        Stage::Ready => t("Songs play here.").into(),
        Stage::NoEngine(why) | Stage::Failed(why) => relay(why),
    }
}

fn here(app: &Tint) -> El {
    let on = app.settings.plays_here;
    // Chosen before there is an account to play for.
    let waiting = on && app.engine.stage == Stage::Off;
    let standing = if waiting { t("Songs will play here once Spotify is connected.").into() } else { standing(&app.engine) };
    let control = toggle(Kit::of(app), "plays-here", t("Play on this computer"), on, |app: &mut Tint, on, tx: &mut Tx| app.send(tx, Intent::PlayHere(on)));
    let mut rows = vec![named(app, t("Play on this computer"), &standing, control)];
    if on && matches!(app.engine.stage, Stage::NoEngine(_) | Stage::Ready | Stage::Failed(_) | Stage::Pairing(_)) {
        let name = if app.engine.stage == Stage::Ready { "Reconnect Soloist" } else { "Try again" };
        rows.push(line(app, "Connection", "", push(app, "engine-again", name, true, |app, tx| app.send(tx, Intent::Reconnect))));
    }
    group(app, "This computer", "Tint streams only: it doesn't save audio to disk. Soloist manages lossless quality, normalization, gapless playback and crossfade.", rows)
}

fn soloist(app: &Tint) -> El {
    let s = app.scale();
    let engine = &app.engine;
    let version = engine.found.clone().map(|found| s.digits(found, 12.0, 500.0, SECONDARY));
    let version = if engine.fetching { s.label(t("Downloading…"), 12.5, 500.0, SECONDARY) } else { version.unwrap_or_else(el) };
    let mut keys = row().center_y().gap(s.px(8.0)).child(push(app, "soloist-dashboard", "Get a key", true, |app, tx| {
        app.send(tx, Intent::Open(Link::SoloistKey))
    }));
    if engine.has_key {
        keys = keys.child(push(app, "soloist-key-forget", "Forget the key", true, |app, tx| app.send(tx, Intent::SoloistKey(None))));
    }
    let kept = if engine.has_key { "Kept on this computer, for this app alone." } else { "Yours, from Spotify's developer dashboard." };
    let typed = !app.preferences.key.text.trim().is_empty();
    let name = if engine.has_key { "New Soloist API Key" } else { "Soloist API Key" };
    let entry = row()
        .key("soloist-key-row")
        .w_full()
        .min_h(s.px(52.0))
        .center_y()
        .gap(s.px(10.0))
        .child(field(app, "soloist-key", name, true, |app| &mut app.preferences.key, &app.preferences.key, save_key))
        .child(chief(app, "soloist-key-save", "Save & Connect", typed, save_key));
    let rows = [
        line(app, "Spotify Soloist", "Spotify's own player. Tint downloads it and keeps it up to date.", version),
        line(app, "API key", kept, keys),
        entry,
    ];
    group(app, "Spotify Soloist", "Generate a key under Spotify Soloist API Key in Spotify's developer dashboard and paste it here.", rows)
}

fn save_key(app: &mut Tint, tx: &mut Tx) {
    let key = app.preferences.key.text.trim().to_owned();
    if key.is_empty() {
        return;
    }
    app.preferences.key = rune::TextEdit::new("").secure();
    app.send(tx, Intent::SoloistKey(Some(Secret(key))));
}
