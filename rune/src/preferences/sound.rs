//! Playback in Settings: this computer as a player, and the Soloist it takes.

use crate::app::{Intent, Tint};
use crate::controls::{Kit, toggle};
use crate::form::{chief, field, group, line, named, push, trouble};
use crate::model::{Engine, Link, Secret, Stage};
use crate::theme::{SECONDARY, TROUBLE};
use crate::words::{fill, relay, t};
use rune::{Color, El, FileDialogError, FileDialogOptions, Tx, row};
use std::path::PathBuf;

pub(super) fn playback(app: &Tint) -> Vec<El> {
    vec![here(app), soloist(app)]
}

/// Where playback on this computer stands, in a sentence, and what can be done about it.
pub(crate) fn standing(engine: &Engine) -> String {
    match &engine.stage {
        Stage::Unsupported => t("This window can't play by itself.").into(),
        Stage::Off => t("Songs play on another of your Spotify devices.").into(),
        Stage::Starting => t("Starting Soloist…").into(),
        Stage::NoEngine => t("Needs Spotify Soloist, Spotify's own player for computers.").into(),
        Stage::NoKey => t("Soloist needs an API key of yours.").into(),
        // The first time, Windows asks whether Soloist may be heard on the network. Without that no Spotify sees it.
        Stage::Pairing(device) if cfg!(windows) => fill(
            "Open Spotify on your phone or computer and select \"%@\" under Devices to finish pairing. If it isn't there, both have to be on the same network, and Windows Firewall has to let soloist.exe through.",
            &[device],
        ),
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
        "Generate a key under Spotify Soloist API Key in Spotify's developer dashboard and paste it here. Soloist comes as a ZIP: extract it in Downloads and press Check Again. Builds expire after 90 days; download a fresh one from Spotify when Tint asks."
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
    // The program, and not the ZIP it came in. On a Mac it has no ending to tell it by.
    let filters = if cfg!(windows) { vec![("Spotify Soloist".into(), vec!["exe".into()])] } else { Vec::new() };
    let options = FileDialogOptions { title: t("Choose Spotify Soloist").into(), filters, ..FileDialogOptions::default() };
    tx.open_file(options, chosen);
}

fn chosen(app: &mut Tint, answer: Result<Option<PathBuf>, FileDialogError>, tx: &mut Tx) {
    match answer {
        Ok(Some(path)) => {
            app.settings.soloist = Some(path.to_string_lossy().into_owned());
            app.engine.trouble = None;
            app.send(tx, Intent::FindEngine);
        }
        Ok(None) => {}
        // The second press of a double click, while the window of the first is there.
        Err(why) if why.0.contains("already open") => {}
        Err(_) => app.engine.trouble = Some("The window to choose a file didn't open.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{self, Backend, State};
    use rune::{Env, FileDialogs};

    struct Nobody;

    impl Backend for Nobody {
        fn send(&mut self, _: &mut State, _: Intent) {}
    }

    /// `Choose…` did nothing at all in every version up to 0.5.6: Rune has this window only where it is
    /// asked for, and its error went nowhere. This doesn't build without it.
    #[test]
    fn the_window_to_choose_a_file_is_built_in_and_says_when_it_does_not_open() {
        let _ = FileDialogs::native;
        let mut runtime = app::window("Choose", || Tint::new(Nobody), &[]).headless_runtime(app::SIZE, Env { system_dark: true, scale: 1.0 });
        runtime.update(|app, tx| chosen(app, Err(FileDialogError("a file dialog is already open".into())), tx));
        assert_eq!(runtime.state.engine.trouble, None);
        runtime.update(|app, tx| chosen(app, Err(FileDialogError("made up".into())), tx));
        assert_eq!(runtime.state.engine.trouble.as_deref(), Some("The window to choose a file didn't open."));
        runtime.update(|app, tx| chosen(app, Ok(None), tx));
        assert_eq!(runtime.state.settings.soloist, None, "given up");
        runtime.update(|app, tx| chosen(app, Ok(Some("/made/up/soloist".into())), tx));
        assert_eq!((runtime.state.settings.soloist.as_deref(), &runtime.state.engine.trouble), (Some("/made/up/soloist"), &None));
    }
}
