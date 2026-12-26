//! The first run, pressed through over the made-up session by three people: somebody new, somebody new
//! whose copy of Tint has no developer app in it, and somebody whose sign-in came to nothing or who comes
//! back. Then playing on this computer, from where it is offered to the first song.

use super::{FRAME, builds, close, counting, log, open, rect, settle, tap, turn};
use crate::fixture::Fixture;
use crate::{SCENES, first_run, here, settings, without_an_app};
use rune::{Key, KeyEvent, Mods, Runtime};
use tint_ui::app::{Intent, MIN_SIZE, SIZE, State, Tint};
use tint_ui::model::{Account, Link, Profile, Secret, Stage};
use tint_ui::navigation::{Route, Service};
use tint_ui::player::notice::NO_DEVICE;
use tint_ui::player::{Disconnect, Notice};
use tint_ui::preferences::Section;
use tint_ui::settings::{Language, Size};
use tint_ui::welcome::{self, Ask};

/// Made up, like the study's own, and another one.
const CLIENT: &str = "fedcba9876543210fedcba9876543210";
const KEY: &str = "a-made-up-key-of-some-length";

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

/// Copies `text` somewhere else, and has it on the clipboard from here on.
fn copies(runtime: &mut Runtime<Tint>, text: &str) {
    let clipboard = rune::clipboard::memory();
    clipboard.set_text(text);
    runtime.use_clipboard(&clipboard);
}

/// Pastes that with the keyboard, into whatever has it.
fn paste(runtime: &mut Runtime<Tint>, text: &str) {
    copies(runtime, text);
    runtime.key(KeyEvent { key: Key::Command('v'), mods: Mods::CMD });
    // The window has to be asked for it, and answers a frame later.
    wait(runtime, 0.1);
}

/// The same by the button.
fn paste_by_button(runtime: &mut Runtime<Tint>, text: &str) {
    copies(runtime, text);
    tap(runtime, "welcome-paste");
    wait(runtime, 0.1);
}

fn there(runtime: &Runtime<Tint>, key: &str) -> bool {
    runtime.find(key).is_some()
}

/// Whether the window says `words`, as a name or as text.
fn says(runtime: &mut Runtime<Tint>, words: &str) -> bool {
    runtime.accessibility_tree().nodes.iter().any(|(_, node)| [node.label(), node.value()].into_iter().flatten().any(|said| said.contains(words)))
}

fn asks(runtime: &Runtime<Tint>) -> Option<Ask> {
    welcome::ask(&runtime.state)
}

/// Lets time go by. The rings go on for as long as they wait, so there the window never comes to rest.
fn wait(runtime: &mut Runtime<Tint>, seconds: f64) {
    for _ in 0..(seconds / FRAME) as usize {
        runtime.frame(FRAME);
    }
}

fn begin(size: (f32, f32), scene: impl FnOnce(&mut Tint) + 'static) -> Runtime<Tint> {
    let mut runtime = open(size, 1.0);
    log(&mut runtime);
    runtime.update(|app, _| scene(app));
    wait(&mut runtime, 1.0);
    runtime
}

/// A first launch of a copy with a developer app in it, on a computer with no Soloist.
fn launch() -> Runtime<Tint> {
    begin(SIZE, |app| first_run(app, Account::SignedOut(None)))
}

fn bare(runtime: &mut Runtime<Tint>, bare: bool) {
    runtime.state.backend::<Fixture>().expect("the fixture").bare = bare;
}

/// What the browser or the player brings, on the next frame.
fn arrives(runtime: &mut Runtime<Tint>, answer: impl FnOnce(&mut State) + 'static) {
    runtime.state.backend::<Fixture>().expect("the fixture").arrives = Some(Box::new(answer));
    runtime.frame(FRAME);
}

fn is_refused(runtime: &mut Runtime<Tint>, why: &'static str) {
    arrives(runtime, move |state| state.library.account = Some(Account::SignedOut(Some(why.into()))));
    wait(runtime, 1.0);
}

/// The browser comes back with an account.
fn signs_in(state: &mut State) {
    state.library.account = Some(Account::Connected);
    state.library.profile = Some(Profile { name: "Robin".into(), art: None });
}

// MARK: Somebody new

#[test]
fn a_first_launch_asks_where_the_music_is_and_nothing_else() {
    let mut runtime = launch();
    assert_eq!(asks(&runtime), Some(Ask::Where));
    assert!(says(&mut runtime, "Welcome to Tint") && says(&mut runtime, "Where is your music?"));
    assert!(there(&runtime, "welcome-spotify") && there(&runtime, "welcome-youtube"));
    // Playing here is no part of it, so nobody looks for a player either.
    assert!(!says(&mut runtime, "Soloist") && log(&mut runtime).is_empty());
    // Every page of a library that isn't there is this one. Tint's own count needs no account.
    for (link, welcome) in [("songs-link", true), ("stats-link", false), ("home-link", true)] {
        turn(&mut runtime, link);
        assert_eq!(there(&runtime, "welcome"), welcome, "{link}");
    }
}

#[test]
fn one_press_signs_in_and_the_library_opens_by_itself() {
    let mut runtime = launch();
    tap(&mut runtime, "welcome-spotify");
    assert_eq!(log(&mut runtime), [Intent::GrantConnect]);
    assert_eq!(asks(&runtime), Some(Ask::Browser));
    wait(&mut runtime, 0.5);
    assert!(there(&runtime, "welcome-waiting") && !there(&runtime, "welcome-spotify"));
    assert!(says(&mut runtime, "Finish signing in to Spotify in your browser."));
    arrives(&mut runtime, signs_in);
    assert!(!there(&runtime, "welcome") && there(&runtime, "home"), "it wants another press");
    assert_eq!(log(&mut runtime), [], "somebody was asked for something they never chose");
}

#[test]
fn a_browser_that_was_closed_is_opened_again_or_called_off() {
    let mut runtime = launch();
    tap(&mut runtime, "welcome-spotify");
    wait(&mut runtime, 0.5);
    tap(&mut runtime, "welcome-browser");
    assert_eq!(log(&mut runtime), [Intent::GrantConnect, Intent::GrantConnect]);
    assert!(!there(&runtime, "welcome-missed"), "no address of theirs can be missing");
    tap(&mut runtime, "welcome-cancel");
    assert_eq!(log(&mut runtime), [Intent::DisconnectAccount]);
    assert_eq!(asks(&runtime), Some(Ask::Where));
}

/// Whether the words for a library that is opening can be seen: less than one step of a colour can't.
fn opening(runtime: &Runtime<Tint>) -> bool {
    runtime.presented("welcome-opening").is_some_and(|(_, opacity)| opacity > 1.0 / 255.0)
}

#[test]
fn a_sign_in_given_up_says_nothing_of_a_library_on_its_way_back() {
    let mut runtime = launch();
    tap(&mut runtime, "welcome-spotify");
    wait(&mut runtime, 1.0);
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
    tap(&mut runtime, "welcome-spotify");
    arrives(&mut runtime, |state| state.library.account = Some(Account::Restoring));
    wait(&mut runtime, 1.5);
    assert!(opening(&runtime) && says(&mut runtime, "Opening your library…"));
}

#[test]
fn youtube_music_is_one_press_away() {
    let mut runtime = launch();
    turn(&mut runtime, "welcome-youtube");
    assert_eq!(runtime.state.nav.service(), Service::YouTubeMusic);
    assert!(!there(&runtime, "welcome"));
    // Spotify asks again where it is looked at.
    runtime.update(|app, _| app.nav.show_service(Service::Spotify));
    settle(&mut runtime);
    assert!(there(&runtime, "welcome-spotify"));
}

// MARK: Somebody new, with no app built in

/// Such a copy, as every release is.
fn bring_your_own() -> Runtime<Tint> {
    begin(SIZE, |app| without_an_app(app, None))
}

#[test]
fn with_no_app_built_in_making_one_goes_one_thing_at_a_time() {
    let mut runtime = bring_your_own();
    assert!(says(&mut runtime, "Set it up once, in your browser.") && !there(&runtime, "welcome-own-app"));
    tap(&mut runtime, "welcome-spotify");
    assert_eq!((asks(&runtime), log(&mut runtime)), (Some(Ask::Make), vec![]));
    wait(&mut runtime, 0.5);
    assert!(says(&mut runtime, "1 of 3") && !says(&mut runtime, "Client ID"));
    tap(&mut runtime, "welcome-dashboard");
    assert_eq!(log(&mut runtime), [Intent::Open(Link::SpotifyDashboard)]);
    wait(&mut runtime, 0.5);
    let address = runtime.state.developer.redirect.clone();
    assert!(says(&mut runtime, "2 of 3") && !address.is_empty() && says(&mut runtime, &address));
    let clipboard = rune::clipboard::memory();
    runtime.use_clipboard(&clipboard);
    tap(&mut runtime, "welcome-copy");
    assert_eq!(clipboard.text().as_deref(), Some(&address));
    wait(&mut runtime, 0.5);
    assert!(says(&mut runtime, "3 of 3") && says(&mut runtime, "Copied."));
    wait(&mut runtime, 1.5);
    assert!(!says(&mut runtime, "Copied.") && says(&mut runtime, "The Client ID is on the app's page."));
    // The field has the keyboard: pasted, with no press before it and none after it, that is all.
    paste(&mut runtime, &format!(" {}\n", CLIENT.to_uppercase()));
    assert_eq!(log(&mut runtime), [Intent::ClientId(Some(CLIENT.into())), Intent::GrantConnect]);
    assert_eq!(asks(&runtime), Some(Ask::Browser));
    arrives(&mut runtime, signs_in);
    assert!(there(&runtime, "home"));
}

#[test]
fn a_client_id_is_taken_however_it_comes_and_nothing_else_is() {
    let client = || begin(SIZE, |app| without_an_app(app, Some(Ask::Client)));
    // By the button.
    let mut runtime = client();
    paste_by_button(&mut runtime, CLIENT);
    assert_eq!(log(&mut runtime), [Intent::ClientId(Some(CLIENT.into())), Intent::GrantConnect]);
    // By hand, with Return and with the button that is there by then.
    for with_return in [true, false] {
        let mut runtime = client();
        type_in(&mut runtime, "welcome-client", CLIENT);
        assert!(!there(&runtime, "welcome-client-wrong") && !there(&runtime, "welcome-paste"));
        if with_return { press(&mut runtime, Key::Enter) } else { tap(&mut runtime, "welcome-connect") }
        assert_eq!(log(&mut runtime), [Intent::ClientId(Some(CLIENT.into())), Intent::GrantConnect]);
    }
    // Something else that was copied stands there to be seen for what it is, and the right thing goes over it.
    let mut runtime = client();
    paste_by_button(&mut runtime, "the client secret, say");
    assert!(there(&runtime, "welcome-client-wrong") && says(&mut runtime, "the client secret, say"));
    press(&mut runtime, Key::Enter);
    assert_eq!(log(&mut runtime), []);
    paste_by_button(&mut runtime, CLIENT);
    assert_eq!(log(&mut runtime), [Intent::ClientId(Some(CLIENT.into())), Intent::GrantConnect]);
    // With nothing copied, the button says so.
    let mut runtime = client();
    paste_by_button(&mut runtime, " \n");
    assert_eq!(runtime.state.saying(), Some("There is nothing to paste yet."));
    assert_eq!(log(&mut runtime), []);
}

#[test]
fn every_part_of_it_has_a_way_back() {
    let mut runtime = bring_your_own();
    tap(&mut runtime, "welcome-spotify");
    wait(&mut runtime, 0.5);
    // Whoever has made one skips to its Client ID, and can look the address up all the same.
    tap(&mut runtime, "welcome-have");
    for ask in [Ask::Client, Ask::Address, Ask::Make] {
        wait(&mut runtime, 0.5);
        assert_eq!(asks(&runtime), Some(ask));
        tap(&mut runtime, "welcome-back");
    }
    assert_eq!((asks(&runtime), log(&mut runtime)), (Some(Ask::Where), vec![]));
}

#[test]
fn an_address_that_isnt_in_their_app_is_a_press_away_while_the_browser_waits() {
    let mut runtime = begin(SIZE, |app| without_an_app(app, Some(Ask::Client)));
    paste(&mut runtime, CLIENT);
    log(&mut runtime);
    wait(&mut runtime, 0.5);
    assert!(says(&mut runtime, "Tint's address isn't in your app yet."));
    tap(&mut runtime, "welcome-missed");
    assert_eq!((asks(&runtime), log(&mut runtime)), (Some(Ask::Address), vec![Intent::DisconnectAccount]));
    // From there it is the same way again, and the ID is still in its field.
    wait(&mut runtime, 0.5);
    tap(&mut runtime, "welcome-copy");
    wait(&mut runtime, 0.5);
    assert!(says(&mut runtime, CLIENT));
    tap(&mut runtime, "welcome-connect");
    assert_eq!(log(&mut runtime), [Intent::GrantConnect]);
}

#[test]
fn an_app_built_in_is_used_unless_the_listener_brings_one() {
    let mut runtime = launch();
    tap(&mut runtime, "welcome-own-app");
    wait(&mut runtime, 0.5);
    tap(&mut runtime, "welcome-have");
    paste(&mut runtime, CLIENT);
    assert_eq!(log(&mut runtime), [Intent::ClientId(Some(CLIENT.into())), Intent::GrantConnect]);

    // One of their own from another day is what Spotify is asked through, and can be looked at.
    let mut runtime = launch();
    runtime.update(|app, _| (app.settings.client_id, app.developer.id) = (Some(CLIENT.into()), Some(CLIENT.into())));
    tap(&mut runtime, "welcome-own-app");
    wait(&mut runtime, 0.5);
    assert!(asks(&runtime) == Some(Ask::Client) && says(&mut runtime, CLIENT));
    tap(&mut runtime, "welcome-connect");
    assert_eq!(log(&mut runtime), [Intent::GrantConnect]);
}

// MARK: Somebody whose sign-in came to nothing, or who comes back

#[test]
fn a_refused_sign_in_says_why_and_is_tried_again_with_one_press() {
    let mut runtime = launch();
    tap(&mut runtime, "welcome-spotify");
    is_refused(&mut runtime, "Spotify sign-in timed out. Try again.");
    assert_eq!(asks(&runtime), Some(Ask::Refused));
    assert!(says(&mut runtime, "Spotify sign-in timed out.") && !says(&mut runtime, "timed out. Try again."), "it says Try again twice");
    log(&mut runtime);
    tap(&mut runtime, "welcome-again");
    assert_eq!(log(&mut runtime), [Intent::GrantConnect]);
    wait(&mut runtime, 0.5);
    assert!(!there(&runtime, "welcome-trouble"), "the last refusal stands beside a new try");
    // The same again is said again. Read and put away, it isn't.
    is_refused(&mut runtime, "Spotify sign-in timed out. Try again.");
    assert!(there(&runtime, "welcome-trouble"));
    tap(&mut runtime, "welcome-back");
    wait(&mut runtime, 0.5);
    assert!(asks(&runtime) == Some(Ask::Where) && !there(&runtime, "welcome-trouble"));
}

#[test]
fn an_account_spotify_doesnt_let_in_is_told_whom_to_ask() {
    let mut runtime = launch();
    tap(&mut runtime, "welcome-spotify");
    is_refused(&mut runtime, welcome::NOT_LISTED);
    assert!(says(&mut runtime, "Ask the app's owner to add your email under User Management."));
    runtime.update(|app, _| app.settings.language = Language::Ukrainian);
    runtime.frame(FRAME);
    assert!(says(&mut runtime, "Попросіть власника застосунку додати вашу пошту в розділі User Management."));
    // Or they bring an app of their own. What was refused went through the other one.
    tap(&mut runtime, "welcome-own-app");
    wait(&mut runtime, 0.5);
    tap(&mut runtime, "welcome-have");
    wait(&mut runtime, 0.5);
    assert!(asks(&runtime) == Some(Ask::Client) && !there(&runtime, "welcome-trouble"));
    // Refused as well, it is said where its ID can be put right.
    paste(&mut runtime, CLIENT);
    is_refused(&mut runtime, "Spotify sign-in failed. Check the client ID and registered redirect URI.");
    assert!(asks(&runtime) == Some(Ask::Client) && there(&runtime, "welcome-trouble") && there(&runtime, "welcome-connect"));
}

#[test]
fn a_sign_in_picked_up_at_launch_is_no_first_run() {
    let mut runtime = begin(SIZE, |app| {
        first_run(app, Account::Restoring);
        // Whoever has it all set up on this computer already.
        (app.engine.has_key, app.settings.plays_here) = (true, true);
    });
    // It takes a moment, too short for a welcome or for the outline of a library.
    assert!(!there(&runtime, "welcome-coin") && !there(&runtime, "home"));
    // One that Spotify no longer knows ends here, and says why.
    is_refused(&mut runtime, "Spotify authorization expired. Connect again to continue.");
    assert!(says(&mut runtime, "Spotify authorization expired."));
    // From here the way back in is waited for on this page, and leads straight to the library.
    tap(&mut runtime, "welcome-again");
    arrives(&mut runtime, |state| state.library.account = Some(Account::Restoring));
    assert_eq!(asks(&runtime), Some(Ask::Opening));
    arrives(&mut runtime, signs_in);
    assert!(!there(&runtime, "welcome"));
}

#[test]
fn an_account_left_in_settings_can_be_signed_in_to_again() {
    let mut runtime = begin(SIZE, |app| {
        app.library.account = Some(Account::Connected);
        settings(app, Section::Account);
    });
    assert!(there(&runtime, "playlist-0"));
    log(&mut runtime);
    tap(&mut runtime, "account-leave");
    assert_eq!(log(&mut runtime), [Intent::DisconnectAccount]);
    tap(&mut runtime, "settings-close");
    settle(&mut runtime);
    // Nothing of the library is left beside the page, and nothing of it plays on.
    assert!(asks(&runtime) == Some(Ask::Where) && !there(&runtime, "playlist-0"));
    assert!(runtime.state.player.track.is_none());
    tap(&mut runtime, "welcome-spotify");
    wait(&mut runtime, 1.0);
    assert!(there(&runtime, "welcome-waiting"));
    wait(&mut runtime, 3.0);
    assert!(!there(&runtime, "welcome") && there(&runtime, "home") && there(&runtime, "playlist-0"));
}

#[test]
fn signing_out_leaves_nothing_in_the_fields() {
    let mut runtime = begin(SIZE, |app| without_an_app(app, Some(Ask::Client)));
    type_in(&mut runtime, "welcome-client", "half an ID");
    assert!(says(&mut runtime, "half an ID"));
    arrives(&mut runtime, signs_in);
    arrives(&mut runtime, |state| state.library.account = Some(Account::SignedOut(None)));
    assert_eq!(asks(&runtime), Some(Ask::Where));
    runtime.update(|app, _| app.welcome.own_app = Some(Ask::Client));
    wait(&mut runtime, 0.5);
    assert!(!says(&mut runtime, "half an ID"));
}

// MARK: Playing on this computer

#[test]
fn home_offers_to_play_here_until_that_is_put_away_for_good() {
    let mut runtime = begin(SIZE, |app| app.settings.offers_here = true);
    assert!(there(&runtime, "offer") && says(&mut runtime, "Play on this computer too"));
    // It isn't for somebody whose player is on its way or is there already, nor for who has switched it off.
    for stage in [Stage::Unsupported, Stage::Starting, Stage::Pairing("Tint".into()), Stage::Failed("Made up".into()), Stage::Off] {
        runtime.update(|app, _| (app.engine.has_key, app.engine.stage) = (stage == Stage::Off, stage));
        settle(&mut runtime);
        assert!(!there(&runtime, "offer"), "{:?}", runtime.state.engine.stage);
    }
    runtime.update(|app, _| app.engine.has_key = false);
    settle(&mut runtime);
    tap(&mut runtime, "offer-close");
    settle(&mut runtime);
    assert!(!there(&runtime, "offer") && there(&runtime, "home-greeting"));
    assert!(!runtime.state.settings.offers_here, "it is back at the next start");
    assert_eq!(log(&mut runtime), []);
}

/// Their songs went to the phone from one day to the next, and nothing said why.
#[test]
fn whoever_plays_here_is_told_that_the_player_has_to_be_renewed() {
    // On Home, and there is no putting it away.
    let mut runtime = begin(SIZE, |app| app.engine.stage = Stage::Expired);
    assert!(!runtime.state.settings.offers_here && says(&mut runtime, welcome::EXPIRED) && !there(&runtime, "offer-close"));
    tap(&mut runtime, "offer-set-up");
    // What is there is tried, for they may have the newer one by now.
    assert_eq!(log(&mut runtime), [Intent::FindEngine, Intent::Reconnect]);
    wait(&mut runtime, 0.5);
    assert!(asks(&runtime) == Some(Ask::Player) && says(&mut runtime, "Update Spotify's player"));
    // And over whatever they are at, where a new connection or a new sign-in helps nobody.
    let mut runtime = begin(SIZE, |app| {
        app.engine.stage = Stage::Expired;
        crate::troubled(app, Disconnect::Expired);
    });
    assert!(there(&runtime, "notice") && !there(&runtime, "reconnect") && !there(&runtime, "sign-in"));
    tap(&mut runtime, "notice-update");
    wait(&mut runtime, 0.5);
    assert!(asks(&runtime) == Some(Ask::Player) && !there(&runtime, "notice"));
}

#[test]
fn playing_here_is_set_up_one_thing_at_a_time_until_songs_play() {
    let mut runtime = begin(SIZE, |app| app.settings.offers_here = true);
    bare(&mut runtime, true);
    tap(&mut runtime, "offer-set-up");
    assert_eq!(log(&mut runtime), [Intent::FindEngine]);
    wait(&mut runtime, 0.5);
    assert!(asks(&runtime) == Some(Ask::Player) && says(&mut runtime, "1 of 3") && !there(&runtime, "welcome-key"));
    tap(&mut runtime, "welcome-install");
    wait(&mut runtime, 0.5);
    assert!(says(&mut runtime, "Installing…") && !there(&runtime, "welcome-install"), "once is enough");
    // Installed, the next part comes by itself.
    wait(&mut runtime, 3.0);
    assert_eq!(log(&mut runtime), [Intent::InstallEngine]);
    assert!(asks(&runtime) == Some(Ask::Key) && says(&mut runtime, "2 of 3"));
    tap(&mut runtime, "welcome-key-get");
    assert_eq!(log(&mut runtime), [Intent::Open(Link::SpotifyDashboard)]);
    wait(&mut runtime, 0.5);
    assert!(says(&mut runtime, "Paste your key"));
    // Back from the browser with it, ⌘V is enough, wherever they pressed last.
    comes_back(&mut runtime);
    paste(&mut runtime, KEY);
    assert_eq!(log(&mut runtime), [Intent::SoloistKey(Some(Secret(KEY.into())))]);
    assert!(asks(&runtime) == Some(Ask::Device) && !says(&mut runtime, KEY));
    wait(&mut runtime, 3.0);
    assert!(there(&runtime, "welcome-device") && says(&mut runtime, "Tint on Made-up Mac") && says(&mut runtime, "3 of 3"));
    // Picked over there, it is done, and the library is back.
    wait(&mut runtime, 4.5);
    assert!(!there(&runtime, "welcome") && there(&runtime, "home") && !there(&runtime, "offer"));
    assert!(runtime.state.engine.stage == Stage::Ready && !runtime.state.settings.offers_here);
    assert_eq!(log(&mut runtime), []);
}

#[test]
fn with_nothing_to_play_on_every_way_leads_to_the_set_up() {
    // What is said of a press on Play.
    let mut runtime = open(SIZE, 1.0);
    arrives(&mut runtime, |state| state.player.notice = Some(Notice::Message(NO_DEVICE.into())));
    settle(&mut runtime);
    log(&mut runtime);
    tap(&mut runtime, "notice-here");
    assert_eq!(log(&mut runtime), [Intent::DismissNotice, Intent::FindEngine]);
    wait(&mut runtime, 0.5);
    assert!(there(&runtime, "welcome-coin") && !there(&runtime, "notice"));
    // Any other message has nothing to do with it, and with a player here there is nothing to set up.
    for (words, stage) in [("Made up", Stage::Off), (NO_DEVICE, Stage::Ready), (NO_DEVICE, Stage::Unsupported)] {
        let mut runtime = open(SIZE, 1.0);
        arrives(&mut runtime, move |state| (state.engine.stage, state.player.notice) = (stage, Some(Notice::Message(words.into()))));
        settle(&mut runtime);
        assert!(there(&runtime, "notice") && !there(&runtime, "notice-here"), "{words}");
    }
    // This computer among the devices, from Now Playing.
    let mut runtime = open(SIZE, 1.0);
    turn(&mut runtime, "bar-cover");
    tap(&mut runtime, "tool-devices");
    settle(&mut runtime);
    log(&mut runtime);
    tap(&mut runtime, "play-here");
    assert_eq!(log(&mut runtime), [Intent::FindEngine]);
    wait(&mut runtime, 1.0);
    assert!(there(&runtime, "welcome-coin") && runtime.state.toolbar.open.is_none());
}

/// The window goes behind another and comes back.
fn comes_back(runtime: &mut Runtime<Tint>) {
    for focused in [false, true] {
        runtime.window_focus(focused);
        runtime.frame(FRAME);
    }
}

#[test]
fn a_player_fetched_by_hand_is_found_when_they_come_back() {
    // Homebrew is not on every computer: then the download is the way.
    let mut runtime = begin(SIZE, |app| {
        here(app, Stage::Off, false);
        app.engine.homebrew = false;
    });
    assert!(!there(&runtime, "welcome-install"));
    tap(&mut runtime, "welcome-download");
    assert_eq!(log(&mut runtime), [Intent::Open(Link::SoloistDownloads)]);
    comes_back(&mut runtime);
    assert_eq!((log(&mut runtime), asks(&runtime)), (vec![Intent::FindEngine], Some(Ask::Player)));
    bare(&mut runtime, false);
    comes_back(&mut runtime);
    assert_eq!((log(&mut runtime), asks(&runtime)), (vec![Intent::FindEngine], Some(Ask::Key)));
    // There is nothing more to look for, neither here nor anywhere else in the window.
    comes_back(&mut runtime);
    tap(&mut runtime, "welcome-later");
    comes_back(&mut runtime);
    assert_eq!(log(&mut runtime), []);
}

#[test]
fn nothing_is_said_to_be_missing_before_it_was_looked_for() {
    let mut runtime = begin(SIZE, |app| {
        here(app, Stage::Off, false);
        app.engine.looking = true;
    });
    assert_eq!(asks(&runtime), Some(Ask::Look));
    assert!(says(&mut runtime, "Looking for Spotify's player on this computer…") && !there(&runtime, "welcome-later"));
    arrives(&mut runtime, |state| state.engine.looking = false);
    assert!(asks(&runtime) == Some(Ask::Player) && there(&runtime, "welcome-later"));
    // Looked for again, it stays what it is.
    arrives(&mut runtime, |state| state.engine.looking = true);
    assert_eq!(asks(&runtime), Some(Ask::Player));
}

#[test]
fn an_install_that_failed_leaves_the_download() {
    let mut runtime = begin(SIZE, |app| {
        here(app, Stage::Off, false);
        app.engine.trouble = Some("Homebrew couldn't install Spotify Soloist.".into());
    });
    assert!(there(&runtime, "welcome-trouble") && there(&runtime, "welcome-install"));
    tap(&mut runtime, "welcome-download");
    assert_eq!(log(&mut runtime), [Intent::Open(Link::SoloistDownloads)]);
}

#[test]
fn a_player_that_ran_out_is_replaced_and_started_again() {
    let mut runtime = begin(SIZE, |app| here(app, Stage::Expired, true));
    assert!(says(&mut runtime, "Update Spotify's player") && !there(&runtime, "welcome-key"));
    // The same one is still there.
    comes_back(&mut runtime);
    assert_eq!(log(&mut runtime), [Intent::FindEngine]);
    // They fetched a newer one.
    arrives(&mut runtime, |state| state.engine.found = Some("Soloist 2.0.0 (made up)".into()));
    assert_eq!(log(&mut runtime), [Intent::Reconnect]);
    // Whoever puts it off has played here before, and goes on doing so another day.
    tap(&mut runtime, "welcome-later");
    assert!(!there(&runtime, "welcome-coin") && log(&mut runtime).is_empty() && runtime.state.settings.plays_here);
}

#[test]
fn a_player_that_didnt_start_is_tried_again_or_given_another_key() {
    let mut runtime = begin(SIZE, |app| here(app, Stage::Failed("Spotify Soloist didn't open its local WebSocket server.".into()), true));
    tap(&mut runtime, "welcome-again");
    assert_eq!(log(&mut runtime), [Intent::Reconnect]);
    tap(&mut runtime, "welcome-key-another");
    wait(&mut runtime, 0.5);
    assert_eq!(asks(&runtime), Some(Ask::Key));
    tap(&mut runtime, "welcome-back");
    wait(&mut runtime, 0.5);
    assert_eq!(asks(&runtime), Some(Ask::Device));
    tap(&mut runtime, "welcome-key-another");
    wait(&mut runtime, 0.5);
    // Typed by hand, a short one too, it waits for the button.
    type_in(&mut runtime, "welcome-key", "another");
    assert_eq!(log(&mut runtime), []);
    tap(&mut runtime, "welcome-key-save");
    assert_eq!(log(&mut runtime), [Intent::SoloistKey(Some(Secret("another".into())))]);
    assert_eq!(asks(&runtime), Some(Ask::Device));
}

#[test]
fn it_can_be_left_for_another_day_and_taken_up_where_it_was() {
    let mut runtime = begin(SIZE, |app| here(app, Stage::Off, true));
    paste(&mut runtime, KEY);
    wait(&mut runtime, 0.5);
    log(&mut runtime);
    tap(&mut runtime, "welcome-later");
    assert_eq!(log(&mut runtime), [Intent::PlayHere(false)]);
    settle(&mut runtime);
    assert!(!there(&runtime, "welcome") && there(&runtime, "home"));
    // With the player and its key there, all that is left is to play.
    runtime.update(welcome::set_up);
    wait(&mut runtime, 0.5);
    assert_eq!(log(&mut runtime), [Intent::FindEngine, Intent::PlayHere(true)]);
    assert!(!there(&runtime, "welcome") && runtime.state.engine.stage == Stage::Ready);

    // Called off among the devices, the page has nothing left to wait for.
    let mut runtime = begin(SIZE, |app| here(app, Stage::Off, true));
    paste(&mut runtime, KEY);
    wait(&mut runtime, 0.5);
    runtime.update(|app, tx| app.send(tx, Intent::PlayHere(false)));
    wait(&mut runtime, 0.5);
    assert!(!there(&runtime, "welcome"));
}

#[test]
fn whatever_is_chosen_next_is_a_way_on() {
    for (link, page) in [("home-link", Route::Home), ("songs-link", Route::Songs), ("stats-link", Route::Stats)] {
        let mut runtime = begin(SIZE, |app| here(app, Stage::Off, true));
        assert!(there(&runtime, "welcome"), "it goes before anybody has chosen anything");
        turn(&mut runtime, link);
        assert_eq!((there(&runtime, "welcome"), runtime.state.nav.current()), (false, &page));
        turn(&mut runtime, "home-link");
        assert!(!there(&runtime, "welcome"), "it came back after {link}");
    }
}

/// The page stayed, with what was found and the page that Back led to unseen beneath it.
#[test]
fn a_search_and_back_are_ways_on_as_well() {
    // From any page, and from another search.
    for from in [Route::Home, Route::Search] {
        let begin = || {
            let from = from.clone();
            let runtime = begin(SIZE, move |app| {
                app.nav.select(from);
                here(app, Stage::Off, true);
            });
            assert!(there(&runtime, "welcome"));
            runtime
        };
        let mut typed = begin();
        type_in(&mut typed, "search", "ra");
        let mut asked = begin();
        asked.key(KeyEvent { key: Key::Command('f'), mods: Mods::CMD });
        for (runtime, how) in [(&mut typed, "typed"), (&mut asked, "asked for")] {
            settle(runtime);
            assert!(!there(runtime, "welcome") && runtime.state.nav.current() == &Route::Search, "a search that is {how}, from {from:?}");
        }
        let mut back = begin();
        tap(&mut back, "back");
        settle(&mut back);
        assert_eq!((there(&back, "welcome"), back.state.nav.current()), (false, &from));
    }
    // Back is there for that where it led nowhere, and then it leads nowhere again.
    let mut runtime = begin(SIZE, |app| here(app, Stage::Off, true));
    let lit = |runtime: &Runtime<Tint>| runtime.elements().iter().any(|element| element.key.as_deref() == Some("back") && element.focusable);
    assert!(lit(&runtime) && !runtime.state.nav.can_go_back());
    tap(&mut runtime, "back");
    settle(&mut runtime);
    assert!(!there(&runtime, "welcome") && there(&runtime, "home") && !lit(&runtime));
}

// MARK: The page itself

type Scene = (&'static str, fn(&mut Tint));

/// The scenes in which the page shows.
fn pages() -> Vec<Scene> {
    let not = ["welcome-offer", "welcome-offer-expired", "welcome-no-device"];
    let pages: Vec<_> = SCENES.iter().copied().filter(|(name, _)| name.starts_with("welcome") && !not.contains(name)).collect();
    assert!(pages.len() >= 19);
    pages
}

/// The smallest window at every size of text, in both languages: whatever is asked, all of it is there
/// without scrolling, with one thing in liquid metal on it.
#[test]
fn everything_a_page_asks_is_in_sight_in_the_smallest_window() {
    for size in Size::ALL {
        for language in [Language::English, Language::Ukrainian] {
            let mut runtime = open(MIN_SIZE, 1.0);
            runtime.update(move |app, _| (app.settings.size, app.settings.language, app.settings.reduce_motion) = (*size, language, true));
            for (name, scene) in pages() {
                runtime.update(|app, tx| {
                    (app.engine, app.welcome) = Default::default();
                    app.engine.homebrew = true;
                    scene(app);
                    tx.instant();
                });
                wait(&mut runtime, 0.6);
                let page = format!("welcome-{:?}", asks(&runtime).expect("a page"));
                let ([_, y, _, h], bar) = (rect(&runtime, &page), rect(&runtime, "bar")[1]);
                assert!(y + h <= bar, "{name}, {size:?} {language:?}: it ends at {}, and the bar begins at {bar}", y + h);
                assert!(there(&runtime, "welcome-coin"), "{name}: nothing on it says what to press");
            }
        }
    }
}

#[test]
fn every_state_stays_inside_the_page_in_both_languages() {
    let scenes: Vec<_> = SCENES.iter().filter(|(name, _)| name.starts_with("welcome")).collect();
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
                    let ours = |warning: &String| warning.contains("welcome") || warning.contains("offer") || warning.contains("notice");
                    let over: Vec<_> = runtime.overflow_warnings().into_iter().map(|warning| format!("{warning:?}")).filter(ours).collect();
                    assert!(over.is_empty(), "{name}, {interface:?} {language:?} at {size:?}: {over:#?}");
                }
            }
        }
    }
}

#[test]
fn everything_there_is_to_press_has_a_name() {
    for (name, scene) in SCENES.iter().filter(|(name, _)| name.starts_with("welcome")) {
        let runtime = begin(SIZE, scene);
        let ours = |key: &str| key.contains("welcome") || key.contains("offer") || key.contains("notice");
        let issues: Vec<_> = runtime.a11y_audit().into_iter().filter(|issue| issue.key.as_deref().is_some_and(ours)).collect();
        assert!(issues.is_empty(), "{name}: {issues:#?}");
    }
}

#[test]
fn the_drop_of_metal_goes_on_to_what_is_pressed_next() {
    let mut runtime = launch();
    let start = rect(&runtime, "welcome-coin");
    tap(&mut runtime, "welcome-spotify");
    let mut way = Vec::new();
    for _ in 0..90 {
        way.push(rect(&runtime, "welcome-coin")[0]);
        runtime.frame(FRAME);
    }
    let end = rect(&runtime, "welcome-coin");
    assert!(end[0] > start[0] + 60.0, "{start:?} {end:?}");
    assert!(way.iter().any(|x| *x > start[0] + 10.0 && *x < end[0] - 10.0), "it was never on its way: {way:?}");

    // With motion off everything is where it belongs at once.
    let mut runtime = launch();
    runtime.update(|app, _| app.settings.reduce_motion = true);
    settle(&mut runtime);
    tap(&mut runtime, "welcome-spotify");
    runtime.frame(FRAME);
    let landed = rect(&runtime, "welcome-coin");
    wait(&mut runtime, 0.5);
    let still = rect(&runtime, "welcome-coin");
    assert!(close(landed[0], still[0]) && close(landed[1], still[1]) && close(still[0], end[0]), "{landed:?} {still:?} {end:?}");
}

#[test]
fn waiting_costs_no_view_builds() {
    let waits: [fn(&mut Tint); 2] = [|app| first_run(app, Account::Authorizing), |app| here(app, Stage::Pairing("Tint".into()), true)];
    for scene in waits {
        let mut runtime = counting(SIZE);
        runtime.update(|app, _| scene(app));
        wait(&mut runtime, 2.0);
        let before = builds();
        wait(&mut runtime, 2.0);
        assert!(there(&runtime, "welcome-waiting"));
        assert_eq!(builds(), before, "the rings are drawn by building the view");
    }
}
