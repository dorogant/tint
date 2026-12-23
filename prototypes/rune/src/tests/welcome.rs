//! The first run, pressed through over the made-up session: a library first, and
//! playing on this computer before it, after it or not at all.

use super::{FRAME, builds, close, counting, log, open, rect, settle, tap, turn};
use crate::fixture::Fixture;
use crate::{SCENES, connected, first_run, has_soloist, settings};
use rune::{Key, KeyEvent, Mods, Runtime};
use tint_ui::app::{Intent, MIN_SIZE, SIZE, State, Tint};
use tint_ui::model::{Account, Link, Profile, Secret, Stage};
use tint_ui::navigation::{Route, Service};
use tint_ui::preferences::Section;
use tint_ui::settings::{Language, Size};

/// Made up, like the study's own, and another one.
const CLIENT: &str = "fedcba9876543210fedcba9876543210";

fn press(runtime: &mut Runtime<Tint>, key: Key) {
    runtime.key(KeyEvent { key, mods: Mods::default() });
    runtime.frame(FRAME);
}

fn type_in(runtime: &mut Runtime<Tint>, field: &str, text: &str) {
    tap(runtime, field);
    for letter in text.chars() {
        press(runtime, Key::Text(letter.to_string()));
    }
}

fn there(runtime: &Runtime<Tint>, key: &str) -> bool {
    runtime.find(key).is_some()
}

/// Whether the window says `words`, as a name or as text.
fn says(runtime: &mut Runtime<Tint>, words: &str) -> bool {
    runtime.accessibility_tree().nodes.iter().any(|(_, node)| [node.label(), node.value()].into_iter().flatten().any(|said| said.contains(words)))
}

/// A first launch, on a computer with no Soloist.
fn launch(size: (f32, f32)) -> Runtime<Tint> {
    let mut runtime = open(size, 1.0);
    runtime.update(|app, _| first_run(app, Account::SignedOut(None)));
    settle(&mut runtime);
    log(&mut runtime);
    runtime
}

/// What the browser or the player brings, on the next frame.
fn arrives(runtime: &mut Runtime<Tint>, answer: impl FnOnce(&mut State) + 'static) {
    runtime.state.backend::<Fixture>().expect("the fixture").arrives = Some(Box::new(answer));
    runtime.frame(FRAME);
}

/// The browser comes back with an account.
fn signs_in(state: &mut State) {
    state.library.account = Some(Account::Connected);
    state.library.profile = Some(Profile { name: "Robin".into(), art: None });
}

#[test]
fn a_first_launch_opens_on_two_steps_and_looks_once_for_what_the_second_needs() {
    let mut runtime = open(SIZE, 1.0);
    log(&mut runtime);
    runtime.update(|app, _| first_run(app, Account::SignedOut(None)));
    settle(&mut runtime);
    assert!(there(&runtime, "welcome-step-1") && there(&runtime, "welcome-step-2"));
    assert_eq!(log(&mut runtime).iter().filter(|intent| **intent == Intent::FindEngine).count(), 1);
    // Every page of a library that isn't there is this one. Tint's own count needs no account.
    for (link, welcome) in [("songs-link", true), ("stats-link", false), ("home-link", true)] {
        turn(&mut runtime, link);
        assert_eq!(there(&runtime, "welcome"), welcome, "{link}");
    }
    assert!(!log(&mut runtime).contains(&Intent::FindEngine), "it was looked for again");
}

#[test]
fn connecting_waits_for_the_browser_and_can_be_called_off() {
    let mut runtime = launch(SIZE);
    tap(&mut runtime, "welcome-connect");
    assert_eq!(log(&mut runtime), [Intent::GrantConnect]);
    assert!(there(&runtime, "welcome-waiting") && !there(&runtime, "welcome-connect"));
    assert!(says(&mut runtime, "Finish signing in to Spotify in your browser."));
    tap(&mut runtime, "welcome-cancel");
    assert_eq!(log(&mut runtime), [Intent::DisconnectAccount]);
    assert!(there(&runtime, "welcome-connect") && !there(&runtime, "welcome-waiting"));
}

/// Whether the words for a library that is opening can be seen: less than one
/// step of a colour can't.
fn opening(runtime: &Runtime<Tint>) -> bool {
    runtime.presented("welcome-opening").is_some_and(|(_, opacity)| opacity > 1.0 / 255.0)
}

#[test]
fn a_sign_in_given_up_says_nothing_of_a_library_on_its_way_back() {
    let mut runtime = launch(SIZE);
    tap(&mut runtime, "welcome-connect");
    settle_or_wait(&mut runtime);
    // It goes back to the sign-in from before, and there is none.
    arrives(&mut runtime, |state| state.library.account = Some(Account::Restoring));
    for _ in 0..4 {
        assert!(!opening(&runtime));
        runtime.frame(FRAME);
    }
    arrives(&mut runtime, |state| state.library.account = Some(Account::SignedOut(None)));
    for _ in 0..40 {
        assert!(!opening(&runtime));
        runtime.frame(FRAME);
    }
    // One that takes its time is waited for in words.
    tap(&mut runtime, "welcome-connect");
    arrives(&mut runtime, |state| state.library.account = Some(Account::Restoring));
    settle_or_wait(&mut runtime);
    assert!(opening(&runtime) && says(&mut runtime, "Opening your library…"));
}

#[test]
fn a_refused_sign_in_says_why_and_can_be_tried_again() {
    let mut runtime = launch(SIZE);
    tap(&mut runtime, "welcome-connect");
    arrives(&mut runtime, |state| state.library.account = Some(Account::SignedOut(Some("Spotify sign-in timed out. Try again.".into()))));
    assert!(there(&runtime, "welcome-error") && says(&mut runtime, "Spotify sign-in timed out. Try again."));
    log(&mut runtime);
    tap(&mut runtime, "welcome-connect");
    assert_eq!(log(&mut runtime), [Intent::GrantConnect]);
    assert!(!there(&runtime, "welcome-error"), "the last refusal stands beside a new try");
}

/// A build with no developer app of its own.
fn bring_your_own(size: (f32, f32)) -> Runtime<Tint> {
    let mut runtime = launch(size);
    runtime.update(|app, _| (app.developer.id, app.developer.built_in) = (None, false));
    settle(&mut runtime);
    runtime
}

#[test]
fn with_no_app_built_in_it_takes_a_client_id_first() {
    let mut runtime = bring_your_own(SIZE);
    tap(&mut runtime, "welcome-connect");
    type_in(&mut runtime, "welcome-client", "not an ID");
    assert!(there(&runtime, "welcome-client-wrong"));
    press(&mut runtime, Key::Enter);
    tap(&mut runtime, "welcome-connect");
    assert_eq!(log(&mut runtime), []);
    tap(&mut runtime, "welcome-dashboard");
    assert_eq!(log(&mut runtime), [Intent::Open(Link::SpotifyDashboard)]);

    let mut runtime = bring_your_own(SIZE);
    // Pasted with a space after it and in capitals, as it may be.
    type_in(&mut runtime, "welcome-client", &format!("{} ", CLIENT.to_uppercase()));
    assert!(!there(&runtime, "welcome-client-wrong"));
    tap(&mut runtime, "welcome-connect");
    assert_eq!(log(&mut runtime), [Intent::ClientId(Some(CLIENT.into())), Intent::GrantConnect]);
    // An address that isn't the one here fails in the browser: they come back for it.
    assert!(there(&runtime, "welcome-waiting") && there(&runtime, "welcome-address"));
    tap(&mut runtime, "welcome-client");
    press(&mut runtime, Key::Enter);
    assert_eq!(log(&mut runtime), [], "a second browser window was asked for");
    // Return is as good as the button, and an app that is used already is not set again.
    tap(&mut runtime, "welcome-cancel");
    log(&mut runtime);
    tap(&mut runtime, "welcome-client");
    press(&mut runtime, Key::Enter);
    assert_eq!(log(&mut runtime), [Intent::GrantConnect]);
}

#[test]
fn an_app_built_in_is_used_unless_the_listener_brings_one() {
    let mut runtime = launch(SIZE);
    assert!(!there(&runtime, "welcome-client"), "the how-to is open for somebody who needs none of it");
    tap(&mut runtime, "welcome-own-app");
    settle(&mut runtime);
    assert!(!there(&runtime, "welcome-own-app"));
    // Opened and left empty, it changes nothing.
    tap(&mut runtime, "welcome-connect");
    assert_eq!(log(&mut runtime), [Intent::GrantConnect]);

    let mut runtime = launch(SIZE);
    tap(&mut runtime, "welcome-own-app");
    settle(&mut runtime);
    type_in(&mut runtime, "welcome-client", CLIENT);
    press(&mut runtime, Key::Enter);
    assert_eq!(log(&mut runtime), [Intent::ClientId(Some(CLIENT.into())), Intent::GrantConnect]);

    // One of their own from another day is there to be seen, and to be taken back.
    let mut runtime = launch(SIZE);
    runtime.update(|app, _| (app.settings.client_id, app.developer.id) = (Some(CLIENT.into()), Some(CLIENT.into())));
    tap(&mut runtime, "welcome-own-app");
    settle(&mut runtime);
    assert!(says(&mut runtime, CLIENT));
    tap(&mut runtime, "welcome-client");
    runtime.key(KeyEvent { key: Key::Command('a'), mods: Mods::CMD });
    press(&mut runtime, Key::Backspace);
    tap(&mut runtime, "welcome-connect");
    assert_eq!(log(&mut runtime), [Intent::ClientId(None), Intent::GrantConnect]);
}

#[test]
fn the_address_is_copied_and_the_button_says_so_for_a_moment() {
    let mut runtime = bring_your_own(SIZE);
    let clipboard = rune::clipboard::memory();
    runtime.use_clipboard(&clipboard);
    let address = runtime.state.developer.redirect.clone();
    assert!(!address.is_empty() && says(&mut runtime, &address));
    tap(&mut runtime, "welcome-copy");
    assert_eq!(clipboard.text().as_deref(), Some(&address));
    assert!(says(&mut runtime, "Copied"));
    for _ in 0..80 {
        runtime.frame(FRAME);
    }
    assert!(says(&mut runtime, "Copied"));
    for _ in 0..20 {
        runtime.frame(FRAME);
    }
    assert!(!says(&mut runtime, "Copied"));
}

#[test]
fn the_second_step_can_come_first() {
    let mut runtime = launch(SIZE);
    assert!(!there(&runtime, "welcome-parts"), "nobody has asked for it yet");
    tap(&mut runtime, "welcome-ahead");
    settle(&mut runtime);
    tap(&mut runtime, "welcome-download");
    tap(&mut runtime, "welcome-install");
    assert_eq!(log(&mut runtime), [Intent::Open(Link::SoloistDownloads), Intent::InstallEngine]);
    // Once is enough.
    tap(&mut runtime, "welcome-install");
    assert_eq!(log(&mut runtime), []);
    // A key is no use without a player to give it to.
    type_in(&mut runtime, "welcome-key", "made-up");
    press(&mut runtime, Key::Enter);
    tap(&mut runtime, "welcome-key-save");
    assert_eq!(log(&mut runtime), []);
    arrives(&mut runtime, |state| state.engine.installing = false);
    runtime.state.backend::<Fixture>().expect("the fixture").bare = false;
    tap(&mut runtime, "welcome-look");
    assert_eq!(log(&mut runtime), [Intent::FindEngine]);
    settle(&mut runtime);
    assert!(!there(&runtime, "welcome-install") && says(&mut runtime, "Soloist 1.4.2 (made up)"));
    // It is never read out, not to the screen's reader either.
    assert!(!says(&mut runtime, "made-up"));
    tap(&mut runtime, "welcome-key-save");
    assert_eq!(log(&mut runtime), [Intent::SoloistKey(Some(Secret("made-up".into())))]);
    settle(&mut runtime);
    // Done, though there is nobody to play for yet, and the first step is where it was.
    assert!(there(&runtime, "welcome-done-2") && !there(&runtime, "welcome-parts"));
    assert!(says(&mut runtime, "Songs will play here once Spotify is connected."));
    assert!(there(&runtime, "welcome-connect"));
    tap(&mut runtime, "welcome-key-forget");
    settle(&mut runtime);
    assert_eq!(log(&mut runtime), [Intent::SoloistKey(None)]);
    assert!(there(&runtime, "welcome-number-2") && there(&runtime, "welcome-key-save"));
}

#[test]
fn nothing_is_said_to_be_missing_before_it_was_looked_for() {
    let mut runtime = launch(SIZE);
    runtime.update(|app, _| (app.engine.looking, app.welcome.ahead) = (true, true));
    settle(&mut runtime);
    assert!(says(&mut runtime, "Looking for it on this computer…") && !says(&mut runtime, "Not installed"));
    assert!(!there(&runtime, "welcome-install"));
    arrives(&mut runtime, |state| state.engine.looking = false);
    assert!(says(&mut runtime, "Not installed") && there(&runtime, "welcome-install"));
    // Homebrew is not on every computer: then the download is the way.
    runtime.update(|app, _| app.engine.homebrew = false);
    settle(&mut runtime);
    assert!(!there(&runtime, "welcome-install") && there(&runtime, "welcome-download"));
}

#[test]
fn once_there_is_a_library_the_button_falls_to_the_way_in() {
    let mut runtime = launch(SIZE);
    let start = rect(&runtime, "welcome-coin");
    tap(&mut runtime, "welcome-connect");
    arrives(&mut runtime, signs_in);
    assert!(there(&runtime, "welcome-done-1") && says(&mut runtime, "Signed in as Robin."));
    let mut fall = Vec::new();
    for _ in 0..90 {
        fall.push(rect(&runtime, "welcome-coin")[1]);
        runtime.frame(FRAME);
    }
    settle(&mut runtime);
    let end = rect(&runtime, "welcome-coin");
    let steps = rect(&runtime, "welcome-steps");
    assert!(close(start[0], end[0]) && end[1] > start[1] + 100.0, "{start:?} {end:?}");
    assert!(close(end[1] + end[3] / 2.0, steps[1] + steps[3] - 50.0), "it isn't the panel's last line: {end:?} in {steps:?}");
    assert!(fall.iter().any(|y| *y > start[1] + 20.0 && *y < end[1] - 20.0), "it was never on its way: {fall:?}");
    // The other service was for somebody who had not chosen yet.
    assert!(!there(&runtime, "welcome-youtube"));
    turn(&mut runtime, "welcome-open");
    assert!(!there(&runtime, "welcome") && there(&runtime, "home"));
}

#[test]
fn with_motion_off_everything_is_where_it_belongs_at_once() {
    let mut runtime = launch(SIZE);
    runtime.update(|app, _| app.settings.reduce_motion = true);
    settle(&mut runtime);
    tap(&mut runtime, "welcome-ahead");
    let opened = rect(&runtime, "welcome-steps");
    settle(&mut runtime);
    assert_eq!(rect(&runtime, "welcome-steps"), opened);
    tap(&mut runtime, "welcome-connect");
    arrives(&mut runtime, signs_in);
    let landed = rect(&runtime, "welcome-coin");
    settle(&mut runtime);
    assert_eq!(rect(&runtime, "welcome-coin"), landed);
}

/// The smallest window at every size of text, in the language with the longer words, before
/// anything and once Spotify has said no.
#[test]
fn the_button_to_press_first_is_always_in_sight() {
    for size in Size::ALL {
        let mut runtime = launch(MIN_SIZE);
        runtime.update(move |app, _| (app.settings.size, app.settings.language) = (*size, Language::Ukrainian));
        settle(&mut runtime);
        for why in [None, Some("Spotify sign-in timed out. Try again.")] {
            arrives(&mut runtime, move |state| state.library.account = Some(Account::SignedOut(why.map(Into::into))));
            settle(&mut runtime);
            let ([_, y, _, h], bar) = (rect(&runtime, "welcome-connect"), rect(&runtime, "bar")[1]);
            assert!(y + h <= bar, "{size:?}, {why:?}: it ends at {}, and the bar begins at {bar}", y + h);
        }
    }
}

#[test]
fn in_a_low_window_the_way_in_stays_in_sight() {
    let mut runtime = launch(MIN_SIZE);
    // What opens is brought into view, as far as the page goes. The button itself starts under the bar.
    runtime.update(|_, tx| tx.scroll_center("welcome-ahead"));
    settle(&mut runtime);
    tap(&mut runtime, "welcome-ahead");
    settle(&mut runtime);
    let bar = rect(&runtime, "bar")[1];
    for key in ["welcome-key-save", "welcome-install"] {
        let [_, y, _, h] = rect(&runtime, key);
        assert!(y + h < bar, "{key} ends at {}, under the bar at {bar}", y + h);
    }
    arrives(&mut runtime, |state| state.library.account = Some(Account::Authorizing));
    arrives(&mut runtime, signs_in);
    settle(&mut runtime);
    let [_, y, _, h] = rect(&runtime, "welcome-open");
    let [_, top, _, _] = rect(&runtime, "library");
    assert!(y > top && y + h < bar, "the way in is at {y} of {top} to {bar}");
}

#[test]
fn playing_here_is_set_up_and_paired_on_the_page() {
    let mut runtime = launch(SIZE);
    runtime.update(|app, _| has_soloist(app));
    tap(&mut runtime, "welcome-connect");
    arrives(&mut runtime, signs_in);
    settle(&mut runtime);
    log(&mut runtime);
    type_in(&mut runtime, "welcome-key", "made-up");
    press(&mut runtime, Key::Enter);
    assert_eq!(log(&mut runtime), [Intent::SoloistKey(Some(Secret("made-up".into())))]);
    arrives(&mut runtime, |state| state.engine.stage = Stage::Starting);
    assert!(says(&mut runtime, "Starting Soloist…"));
    arrives(&mut runtime, |state| state.engine.stage = Stage::Pairing("Tint on Made-up Mac".into()));
    assert!(there(&runtime, "welcome-device") && says(&mut runtime, "Tint on Made-up Mac"));
    tap(&mut runtime, "welcome-player-cancel");
    assert_eq!(log(&mut runtime), [Intent::PlayHere(false)]);
    // Called off, it can be taken up where it was: the key is still there.
    settle(&mut runtime);
    tap(&mut runtime, "welcome-play-here");
    assert_eq!(log(&mut runtime), [Intent::PlayHere(true)]);
    settle(&mut runtime);
    assert!(there(&runtime, "welcome-done-2") && says(&mut runtime, "Songs play here."));
    assert!(!there(&runtime, "welcome-parts") && there(&runtime, "welcome-open"));
}

#[test]
fn a_player_that_was_refused_can_be_tried_again_or_given_another_key() {
    let mut runtime = open(SIZE, 1.0);
    runtime.update(|app, _| {
        connected(app, Stage::Failed("Spotify Soloist didn't open its local WebSocket server.".into()));
    });
    settle(&mut runtime);
    log(&mut runtime);
    type_in(&mut runtime, "welcome-key", "another");
    tap(&mut runtime, "welcome-key-save");
    tap(&mut runtime, "welcome-again");
    assert_eq!(log(&mut runtime), [Intent::SoloistKey(Some(Secret("another".into()))), Intent::Reconnect]);
    // One that has run out is replaced, not asked again for the key it has.
    runtime.update(|app, _| app.engine.stage = Stage::Expired);
    settle(&mut runtime);
    tap(&mut runtime, "welcome-install");
    assert_eq!(log(&mut runtime), [Intent::InstallEngine]);
    assert!(!there(&runtime, "welcome-key"));
}

#[test]
fn whatever_is_chosen_next_is_a_way_on() {
    for (link, page) in [("home-link", Route::Home), ("songs-link", Route::Songs)] {
        let mut runtime = open(SIZE, 1.0);
        runtime.update(|app, _| connected(app, Stage::Off));
        settle(&mut runtime);
        assert!(there(&runtime, "welcome"), "it goes before anybody has chosen anything");
        turn(&mut runtime, link);
        assert_eq!((there(&runtime, "welcome"), runtime.state.nav.current()), (false, &page));
        turn(&mut runtime, "home-link");
        assert!(!there(&runtime, "welcome"), "it came back after {link}");
    }
}

#[test]
fn youtube_music_needs_neither_step() {
    let mut runtime = launch(SIZE);
    turn(&mut runtime, "welcome-youtube");
    assert_eq!(runtime.state.nav.service(), Service::YouTubeMusic);
    assert!(!there(&runtime, "welcome"));
    runtime.update(|app, _| app.nav.show_service(Service::Spotify));
    settle(&mut runtime);
    assert!(there(&runtime, "welcome-connect"));
}

#[test]
fn a_sign_in_picked_up_at_launch_is_no_first_run() {
    let mut runtime = open(SIZE, 1.0);
    runtime.update(|app, _| {
        first_run(app, Account::Restoring);
        // Whoever has it all set up on this computer already.
        (app.engine.has_key, app.settings.plays_here) = (true, true);
    });
    settle(&mut runtime);
    // It takes a moment, too short for a welcome or for the outline of a library.
    assert!(!there(&runtime, "welcome") && !there(&runtime, "home"));
    // One that Spotify no longer knows ends here, and says why.
    arrives(&mut runtime, |state| state.library.account = Some(Account::SignedOut(Some("Spotify sign-in expired.".into()))));
    settle(&mut runtime);
    assert!(there(&runtime, "welcome-error"));
    // From here the way back in is waited for on this page, and leads straight to the library.
    tap(&mut runtime, "welcome-connect");
    arrives(&mut runtime, |state| state.library.account = Some(Account::Restoring));
    assert!(there(&runtime, "welcome-waiting") && !there(&runtime, "welcome-cancel"));
    arrives(&mut runtime, signs_in);
    assert!(!there(&runtime, "welcome"));
}

#[test]
fn signing_out_comes_back_here_with_nothing_left_in_the_fields() {
    let mut runtime = launch(SIZE);
    runtime.update(|app, _| has_soloist(app));
    tap(&mut runtime, "welcome-ahead");
    settle(&mut runtime);
    type_in(&mut runtime, "welcome-key", "half a key");
    arrives(&mut runtime, signs_in);
    settle(&mut runtime);
    assert!(!there(&runtime, "welcome"), "an account that came some other way needs no welcome");
    arrives(&mut runtime, |state| state.library.account = Some(Account::SignedOut(None)));
    settle(&mut runtime);
    assert!(there(&runtime, "welcome-connect") && !there(&runtime, "welcome-key"));
    tap(&mut runtime, "welcome-ahead");
    settle(&mut runtime);
    log(&mut runtime);
    tap(&mut runtime, "welcome-key-save");
    assert_eq!(log(&mut runtime), [], "the key typed before signing out was still there");
}

#[test]
fn an_account_left_in_settings_can_be_signed_in_to_again() {
    let mut runtime = open(SIZE, 1.0);
    runtime.update(|app, _| {
        app.library.account = Some(Account::Connected);
        settings(app, Section::Account);
    });
    settle(&mut runtime);
    assert!(there(&runtime, "playlist-0"));
    log(&mut runtime);
    tap(&mut runtime, "account-leave");
    // The page that comes up behind Settings looks at once for what its second step needs.
    assert_eq!(log(&mut runtime), [Intent::DisconnectAccount, Intent::FindEngine]);
    tap(&mut runtime, "settings-close");
    settle(&mut runtime);
    // Nothing of the library is left beside the page, and nothing of it plays on.
    assert!(there(&runtime, "welcome-connect") && !there(&runtime, "playlist-0"));
    assert!(runtime.state.player.track.is_none());
    tap(&mut runtime, "welcome-connect");
    settle_or_wait(&mut runtime);
    assert!(there(&runtime, "welcome-waiting"));
    settle_or_wait(&mut runtime);
    settle(&mut runtime);
    assert!(there(&runtime, "welcome-done-1") && there(&runtime, "playlist-0"));
    turn(&mut runtime, "welcome-open");
    assert!(!there(&runtime, "welcome") && there(&runtime, "home"));
}

#[test]
fn waiting_costs_no_view_builds() {
    let mut runtime = counting(SIZE);
    runtime.update(|app, _| first_run(app, Account::Authorizing));
    for _ in 0..120 {
        runtime.frame(FRAME);
    }
    let before = builds();
    for _ in 0..120 {
        runtime.frame(FRAME);
    }
    assert!(there(&runtime, "welcome-waiting"));
    assert_eq!(builds(), before, "the rings are drawn by building the view");
}

#[test]
fn every_state_stays_inside_the_page_in_both_languages() {
    let scenes: Vec<_> = SCENES.iter().filter(|(name, _)| name.starts_with("welcome")).collect();
    assert!(scenes.len() >= 12);
    for size in [MIN_SIZE, SIZE] {
        for interface in Size::ALL {
            for language in [Language::English, Language::Ukrainian] {
                let mut runtime = open(size, 1.0);
                for (name, scene) in &scenes {
                    runtime.update(|app, tx| {
                        (app.engine, app.settings) = Default::default();
                        (app.settings.size, app.settings.language) = (*interface, language);
                        app.settings.reduce_motion = true;
                        app.welcome = Default::default();
                        app.engine.homebrew = true;
                        scene(app);
                        tx.instant();
                    });
                    runtime.frame(FRAME);
                    runtime.frame(FRAME);
                    let over: Vec<_> = runtime.overflow_warnings().into_iter().filter(|warning| format!("{warning:?}").contains("welcome")).collect();
                    assert!(over.is_empty(), "{name}, {interface:?} {language:?} at {size:?}: {over:#?}");
                }
            }
        }
    }
}

#[test]
fn everything_there_is_to_press_has_a_name() {
    for (name, scene) in SCENES.iter().filter(|(name, _)| name.starts_with("welcome")) {
        let mut runtime = open(SIZE, 1.0);
        runtime.update(|app, _| scene(app));
        settle_or_wait(&mut runtime);
        let issues: Vec<_> = runtime.a11y_audit().into_iter().filter(|issue| issue.key.as_deref().is_some_and(|key| key.contains("welcome"))).collect();
        assert!(issues.is_empty(), "{name}: {issues:#?}");
    }
}

/// Frames enough for anything but the rings, which go on as long as they wait.
fn settle_or_wait(runtime: &mut Runtime<Tint>) {
    for _ in 0..90 {
        runtime.frame(FRAME);
    }
}
