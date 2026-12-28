//! The first run in the window itself, with this computer's own backend behind it: what is got ready
//! before there is an account is kept, and is what the account starts with. And an account that Spotify
//! lets in nowhere. No test here signs in. It would open a browser.

use super::here::{Deck, finds, open_gate};
use super::*;
use crate::account::{self, Live};
use crate::computer::Computer;
use rune::{Env, Key, KeyEvent, Mods, Runtime};
use std::cell::RefCell;
use std::path::PathBuf;
use tint_ui::app::{self, Backend, Tint};
use tint_ui::model::Stage;
use tint_ui::preferences::Section;
use tint_ui::settings::Settings;
use tint_ui::welcome::{self, Ask};

/// A computer that has Soloist and no Homebrew. It runs and opens nothing.
struct Shelf;

impl Computer for Shelf {
    fn soloist(&self, _: Option<PathBuf>) -> Option<String> {
        Some("Soloist 1.0 (made up)".into())
    }
}

thread_local! {
    /// The folder of the test on this thread: a window is opened by a plain function.
    static VAULT: RefCell<Vault> = RefCell::default();
}

fn first_run() -> Tint {
    account::window(VAULT.with_borrow(Vault::clone), Arc::new(Shelf))
}

fn wait(runtime: &mut Runtime<Tint>, what: &str, done: impl Fn(&Runtime<Tint>) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done(runtime) {
        assert!(Instant::now() < deadline, "never happened: {what}");
        std::thread::sleep(Duration::from_millis(2));
        runtime.frame(0.016);
    }
}

/// Presses `key` wherever it is on its page.
fn tap(runtime: &mut Runtime<Tint>, key: &'static str) {
    runtime.update(move |_, tx| tx.scroll_center(key));
    for _ in 0..60 {
        runtime.frame(0.016);
    }
    let ([left, top, width, height], _) = runtime.presented(key).unwrap_or_else(|| panic!("missing {key}"));
    runtime.pointer_down(left + width / 2.0, top + height / 2.0);
    runtime.pointer_up(left + width / 2.0, top + height / 2.0);
    // Long enough for what it opens to come to rest.
    for _ in 0..90 {
        runtime.frame(0.016);
    }
}

#[test]
fn a_key_given_before_there_is_an_account_is_kept_and_starts_the_player_for_it() {
    let folder = std::env::temp_dir().join(format!("tint-rune-welcome-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let vault = Vault::at(folder.clone());
    VAULT.set(vault.clone());
    let mut runtime = app::window("First run", first_run, &[]).headless_runtime(app::SIZE, Env { system_dark: true, scale: 1.0 });
    runtime.frame(0.0);
    // Nothing is said before it is known whether somebody is signed in.
    let deciding = runtime.state.library.account == Some(Account::Restoring);
    assert_eq!(runtime.find("welcome").is_none(), deciding);
    wait(&mut runtime, "the first question", |runtime| runtime.find("welcome-spotify").is_some());
    assert_eq!(welcome::ask(&runtime.state), Some(Ask::Where));

    runtime.update(|app, tx| app.open_settings(Some(Section::Playback), tx));
    wait(&mut runtime, "a look for Soloist", |runtime| runtime.state.engine.found.is_some());
    tap(&mut runtime, "soloist-key");
    for letter in "made-up-key".chars() {
        runtime.key(KeyEvent { key: Key::Text(letter.to_string()), mods: Mods::default() });
    }
    runtime.frame(0.016);
    tap(&mut runtime, "soloist-key-save");
    wait(&mut runtime, "the key is kept", |_| vault.soloist_key().as_deref() == Some("made-up-key"));
    wait(&mut runtime, "the choice is kept", |_| vault.load::<Settings>("settings.json").is_some_and(|settings| settings.plays_here));
    let settings = std::fs::read_to_string(folder.join("settings.json")).expect("the settings");
    assert!(!settings.contains("made-up-key"), "the key is in the settings, which are no secret");
    drop(runtime);

    // The browser brings a session over the same folder, opened with the same settings.
    let deck = Arc::new(Deck::default());
    let mut state = State::default();
    state.settings = vault.load("settings.json").expect("the settings");
    let mut host = Host::open(|_| None, state, finds(&deck, None, vault.clone(), open_gate()), vault.clone());
    assert_eq!(host.state.engine.stage, Stage::Starting);
    host.until("the player is started", |_| !deck.told.lock().unwrap().is_empty());
    assert!(deck.told()[0].starts_with("start made-up-key "));
    drop((host, vault));
    let _ = std::fs::remove_dir_all(&folder);
}

/// Spotify signs in whoever asks, and then answers nothing to an account the app's owner hasn't added.
#[test]
fn an_account_spotify_lets_in_nowhere_is_told_what_to_do_about_it() {
    let refused = |body: &'static str| {
        // The sign-in itself goes through.
        move |request: &Request| (request.path != "/api/token").then(|| Reply { status: 403, body: body.into(), wait: 0 })
    };
    let answers = [
        ("User not registered in the Developer Dashboard", welcome::NOT_LISTED),
        (r#"{"error":{"status":403,"message":"Active premium subscription required for the owner of the app."}}"#, welcome::OWNER_WITHOUT_PREMIUM),
    ];
    for (body, why) in answers {
        let mut host = Host::start(refused(body));
        host.until("Spotify's answer", |host| host.session.shut_out().is_some());
        let Host { spotify: _spotify, session, mut state, .. } = host;
        let mut live = Live::over(session, Vault::default(), waker().0);
        live.poll(&mut state);
        assert_eq!(state.library.account, Some(Account::SignedOut(Some(why.into()))));
    }
    // One that is known and is refused a part of its library stays where it is.
    let mut host = Host::start(|request| if request.path == "/v1/me/playlists" { Reply::status(403) } else { None });
    host.until("the library", |host| host.state.library.home.ready().is_some());
    assert_eq!(host.session.shut_out(), None);
}

/// Spotify had trouble telling who they are, and then refused a like of theirs.
#[test]
fn a_refused_like_signs_nobody_out() {
    let mut host = Host::start(|request| match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/v1/me") => Reply::status(500),
        ("PUT", "/v1/me/library") => Reply::status(403),
        _ => None,
    });
    host.rest();
    assert_eq!(host.session.shut_out(), None);
    host.send(Intent::SetLiked { uri: song_uri("One"), liked: true });
    host.rest();
    assert_eq!(host.session.shut_out(), None);
}
