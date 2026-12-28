//! Account and About.

use crate::app::{Intent, Tint};
use crate::form::{chief, field, group, line, push, push_body, words};
use crate::icons::CHECK;
use crate::model::{Account, Link};
use crate::theme::{SECONDARY, accent};
use crate::words::{fill, t};
use rune::{Curve, Easing, El, TextEdit, Transition, Tx, WakeKey, col, el, row};

const COPIED: WakeKey = WakeKey::new(0x7469_6e74_0012);

fn copy_address(app: &Tint) -> El {
    let s = app.scale();
    let copied = app.preferences.copied_until.is_some();
    let fade = Curve::tween(0.1, Easing::EASE_OUT);
    let name = if copied { "Copied" } else { "Copy" };
    let label = s.label(t("Copy"), 12.0, 600.0, 0.95).key("redirect-label").opacity(if copied { 0.0 } else { 1.0 });
    let button = push_body(app, "redirect-copy", name, true, |app, tx| {
        tx.copy(app.developer.redirect.clone());
        let until = tx.clock() + 1.5;
        app.preferences.copied_until = Some(until);
        tx.wake_at_key(COPIED, until);
        if tx.by_keys() {
            tx.instant();
        }
    }).child(label.opacity_motion(fade));
    if !copied {
        return button;
    }
    let turn = if app.still.get() { Transition::opacity() } else { Transition::scale(0.94) };
    button.child(el().key("redirect-copied").absolute(0.0, 0.0).w_full().h_full().center().inert()
        .transition(turn).transition_motion(fade, fade).child(s.symbol(&CHECK, 16.0, 1.0).color(accent())))
}

pub(super) fn account(app: &Tint) -> Vec<El> {
    let s = app.scale();
    let said = |words: &str| s.label(words, 13.0, 500.0, SECONDARY).shrink().truncate();
    let (state, action) = match &app.library.account {
        Some(Account::Connected) => (
            said(app.library.profile.as_ref().map_or(t("Connected"), |profile| &profile.name)),
            Some(push(app, "account-leave", "Disconnect Library", true, |app, tx| app.send(tx, Intent::DisconnectAccount))),
        ),
        Some(Account::Authorizing) => (
            said(t("Finish signing in to Spotify in your browser.")),
            Some(push(app, "account-cancel", "Cancel", true, |app, tx| app.send(tx, Intent::DisconnectAccount))),
        ),
        Some(Account::Restoring) => (said(t("Opening your library…")), None),
        Some(Account::SignedOut(_)) | None => (
            said(t("Not connected")),
            Some(chief(app, "account-connect", "Connect Library", app.developer.id.is_some(), |app, tx| app.send(tx, Intent::GrantConnect))),
        ),
    };
    let state = row().center_y().gap(s.px(12.0)).shrink().min_w(0.0).child(state);
    let state = if let Some(action) = action { state.child(action) } else { state };
    vec![
        group(
            app,
            "Spotify",
            "Playback signs in with Spotify's own app. Your library goes through a Spotify developer app.",
            [line(app, "Library", "", state)],
        ),
        developer(app),
    ]
}

/// Which Spotify developer app the library signs in through. Its Client ID is public.
fn developer(app: &Tint) -> El {
    let s = app.scale();
    let own = app.settings.client_id.is_some();
    let id = app.developer.id.clone().unwrap_or_else(|| t("None").into());
    let redirect = app.developer.redirect.clone();
    let source = if own {
        "This is your own app."
    } else if app.developer.built_in {
        "This app is built into this copy of Tint."
    } else {
        "None yet. Make one in Spotify's developer dashboard, allow it the address below and paste its Client ID."
    };
    let mut rows = vec![
        line(app, "Client ID", source, s.digits(id, 12.0, 500.0, SECONDARY)),
        line(
            app,
            "Redirect URI",
            "",
            row()
                .center_y()
                .gap(s.px(10.0))
                .child(s.digits(redirect, 12.0, 500.0, SECONDARY))
                .child(copy_address(app)),
        ),
        row()
            .w_full()
            .min_h(s.px(52.0))
            .center_y()
            .gap(s.px(10.0))
            .child(field(app, "client-id", "Another Client ID", false, |app| &mut app.preferences.client, &app.preferences.client, use_client))
            .child(push(app, "client-id-use", "Use", is_client_id(&app.preferences.client.text), use_client))
            .child(push(app, "client-dashboard", "Make an app", true, |app, tx| app.send(tx, Intent::Open(Link::SpotifyDashboard)))),
    ];
    if own && app.developer.built_in {
        rows.push(row().w_full().min_h(s.px(48.0)).center_y().child(push(app, "client-id-built-in", "Use the Built-in App", true, |app, tx| {
            app.send(tx, Intent::ClientId(None))
        })));
    }
    group(app, "Developer app", "Changing the app disconnects your library; connect it again in the main window.", rows)
}

/// 32 hexadecimal digits: enough to light the button. The host reads it again.
pub(crate) fn is_client_id(text: &str) -> bool {
    let text = text.trim();
    text.len() == 32 && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn use_client(app: &mut Tint, tx: &mut Tx) {
    let id = app.preferences.client.text.trim().to_owned();
    if is_client_id(&id) {
        app.preferences.client = TextEdit::new("");
        app.send(tx, Intent::ClientId(Some(id)));
    }
}

pub(super) fn about(app: &Tint) -> Vec<El> {
    let s = app.scale();
    let name = col()
        .w_full()
        .py(s.px(14.0))
        .gap(s.px(3.0))
        .child(s.label("Tint", 20.0, 700.0, 1.0))
        .child(s.digits(fill("Version %@", &[&app.version]), 12.5, 500.0, SECONDARY));
    let link = |key, name: &'static str, link| line(app, name, "", push(app, key, "Open", true, move |app: &mut Tint, tx: &mut Tx| app.send(tx, Intent::Open(link))).label(t(name)));
    let itself = group(app, "", "A Spotify client with a look of its own. Spotify Premium is required. Not affiliated with Spotify.", [name]);
    let mut thanks = vec![
        link("about-soloist", "Playback engine: Spotify Soloist", Link::AboutSoloist),
        link("about-lyrics", "Lyrics: LRCLIB", Link::AboutLyrics),
    ];
    if app.engine.equalizer {
        thanks.push(link("about-equalizer", "Equalizer: Rustify", Link::AboutEqualizer));
    }
    let rest = [
        group(app, "Thanks to", "", thanks),
        group(app, "Downloads", "", [words(app, "Offline downloads are unavailable. Tint does not save audio to disk.")]),
    ];
    [itself].into_iter().chain(crate::updates::section(app)).chain(rest).collect()
}
