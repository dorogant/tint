//! The first run in the window itself, with this computer's own backend behind it:
//! what is got ready before there is an account is kept, and is what the account
//! starts with. No test here presses Connect. It would open a browser.

use super::here::{Deck, finds, open_gate};
use super::*;
use crate::account;
use crate::computer::Computer;
use rune::{Env, Key, KeyEvent, Mods, Runtime};
use std::cell::RefCell;
use std::path::PathBuf;
use tint_ui::app::{self, Tint};
use tint_ui::model::Stage;
use tint_ui::settings::Settings;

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

/// Presses `key` wherever it is on the page. With no developer app built in, what the
/// first step takes is all there and the second is under the window's edge. In the middle, for just
/// inside that edge lies the bar, and a press there is the bar's.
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
    wait(&mut runtime, "the welcome", |runtime| runtime.find("welcome-ahead").is_some());
    wait(&mut runtime, "a look for Soloist", |runtime| runtime.state.engine.found.is_some());

    tap(&mut runtime, "welcome-ahead");
    tap(&mut runtime, "welcome-key");
    for letter in "made-up-key".chars() {
        runtime.key(KeyEvent { key: Key::Text(letter.to_string()), mods: Mods::default() });
    }
    runtime.frame(0.016);
    tap(&mut runtime, "welcome-key-save");
    assert!(runtime.find("welcome-done-2").is_some() && runtime.find("welcome-connect").is_some());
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
