//! The keys and the menu bar's orders, pressed over the made-up session.

use super::{FRAME, log, open, settle, tap, turn};
use rune::{Key, KeyEvent, KeyPlatform, Mods, NativeView, PhysicalInput, PhysicalKeyCode, Runtime};
use tint_ui::app::{Intent, SIZE, Tint};
use tint_ui::model::{Account, ConnectSection};
use tint_ui::navigation::{Route, Service, Surface};
use tint_ui::transport::Command;
use tint_ui::youtube::{Stage, YouTube};

fn press(runtime: &mut Runtime<Tint>, key: Key, mods: Mods) {
    runtime.key(KeyEvent { key, mods });
    runtime.frame(FRAME);
}

/// The same key as the system repeats it while it is held.
fn hold(runtime: &mut Runtime<Tint>, key: Key, code: PhysicalKeyCode, mods: Mods) {
    let input = PhysicalInput::Key { key: code, mods, pressed: true, repeat: true, text: None, consumed_mods: Mods::default() };
    runtime.physical_key_input(input, KeyEvent { key, mods }, None);
    runtime.frame(FRAME);
}

fn command(letter: char) -> Key {
    Key::Command(letter)
}

const ALT: Mods = Mods { alt: true, ..Mods::NONE };

#[test]
fn the_keys_of_the_menus_do_what_the_menus_say() {
    let mut runtime = open(SIZE, 1.0);
    runtime.set_key_platform(KeyPlatform::Mac);
    log(&mut runtime);
    let with_alt = Mods { alt: true, ..Mods::CMD };
    for (key, mods, order) in [
        (Key::Right, Mods::CMD, Command::Next),
        (Key::Left, Mods::CMD, Command::Previous),
        (command('s'), with_alt, Command::Shuffle),
        (command('r'), with_alt, Command::CycleRepeat),
    ] {
        press(&mut runtime, key, mods);
        assert_eq!(log(&mut runtime), [Intent::Transport(order)]);
    }
    let before = runtime.state.player.volume;
    press(&mut runtime, Key::Up, Mods::CMD);
    press(&mut runtime, Key::Down, Mods::CMD);
    press(&mut runtime, Key::Down, Mods::CMD);
    assert!(matches!(log(&mut runtime)[..], [Intent::Volume(up), Intent::Volume(_), Intent::Volume(down)] if up > before && down < before));
}

#[test]
fn a_held_key_skips_one_song_and_goes_on_changing_the_volume() {
    let mut runtime = open(SIZE, 1.0);
    runtime.set_key_platform(KeyPlatform::Mac);
    log(&mut runtime);
    press(&mut runtime, Key::Right, Mods::CMD);
    for _ in 0..5 {
        hold(&mut runtime, Key::Right, PhysicalKeyCode::ArrowRight, Mods::CMD);
    }
    assert_eq!(log(&mut runtime), [Intent::Transport(Command::Next)]);
    press(&mut runtime, Key::Down, Mods::CMD);
    hold(&mut runtime, Key::Down, PhysicalKeyCode::ArrowDown, Mods::CMD);
    assert_eq!(log(&mut runtime).len(), 2);
}

#[test]
fn search_is_one_key_away_from_anywhere() {
    let mut runtime = open(SIZE, 1.0);
    // Nothing to search until there is an account.
    runtime.state.library.account = Some(Account::SignedOut(None));
    press(&mut runtime, command('f'), Mods::CMD);
    assert_eq!(runtime.state.nav.current(), &Route::Home);
    runtime.state.library.account = Some(Account::Connected);
    turn(&mut runtime, "lyrics");
    tap(&mut runtime, "tool-queue");
    assert!(runtime.state.toolbar.is_open());
    press(&mut runtime, command('f'), Mods::CMD);
    runtime.frame(FRAME);
    assert_eq!((runtime.state.nav.surface(), runtime.state.nav.current()), (Surface::Library, &Route::Search));
    assert!(!runtime.state.toolbar.is_open());
    assert!(runtime.state.search.field.focused);
    // What is being typed keeps the keys that move in it.
    log(&mut runtime);
    press(&mut runtime, Key::Text("a".into()), Mods::default());
    press(&mut runtime, Key::Left, Mods::CMD);
    press(&mut runtime, Key::Text(" ".into()), Mods::default());
    assert_eq!(runtime.state.search.field.text, " a");
    assert!(log(&mut runtime).iter().all(|intent| !matches!(intent, Intent::Transport(_))));
    // Pressed again it takes all of it, for something else to be typed.
    press(&mut runtime, command('f'), Mods::CMD);
    press(&mut runtime, Key::Text("b".into()), Mods::default());
    assert_eq!(runtime.state.search.field.text, "b");
}

#[test]
fn the_two_libraries_have_a_key_each_and_back_leaves_where_it_should() {
    let mut runtime = open(SIZE, 1.0);
    turn(&mut runtime, "playlist-3");
    turn(&mut runtime, "open-player");
    press(&mut runtime, command('2'), Mods::CMD);
    assert_eq!((runtime.state.nav.surface(), runtime.state.nav.service()), (Surface::Library, Service::YouTubeMusic));
    press(&mut runtime, command('1'), Mods::CMD);
    assert_eq!((runtime.state.nav.service(), runtime.state.nav.current()), (Service::Spotify, &Route::Playlist("3".into())));
    runtime.set_key_platform(KeyPlatform::Windows);
    press(&mut runtime, Key::Left, ALT);
    assert_eq!(runtime.state.nav.current(), &Route::Home);
}

#[test]
fn every_surface_has_a_key_and_so_has_the_queue() {
    let mut runtime = open(SIZE, 1.0);
    let queue = |runtime: &Runtime<Tint>| runtime.state.toolbar.open == Some(ConnectSection::Queue);
    for (key, surface) in [('3', Surface::NowPlaying), ('4', Surface::Lyrics), ('1', Surface::Library)] {
        press(&mut runtime, command('u'), Mods::CMD);
        assert!(queue(&runtime), "before {key}");
        press(&mut runtime, command(key), Mods::CMD);
        assert_eq!((runtime.state.nav.surface(), queue(&runtime)), (surface, false));
    }
    press(&mut runtime, command('u'), Mods::CMD);
    press(&mut runtime, command('u'), Mods::CMD);
    assert!(!queue(&runtime));
    // The controls it opens from come back with it.
    turn(&mut runtime, "now-playing");
    turn(&mut runtime, "tv-mode");
    assert!(runtime.find("play").is_none());
    press(&mut runtime, command('u'), Mods::CMD);
    (0..30).for_each(|_| _ = runtime.frame(FRAME));
    assert!(queue(&runtime) && runtime.find("play").is_some() && runtime.find("connect-panel").is_some());
}

/// The search field in the toolbar opens Search as it gets the keyboard, so Tab went there from every page and no further.
#[test]
fn tab_goes_past_the_search_field_into_the_page_and_return_presses_what_it_reaches() {
    let mut runtime = open(SIZE, 1.0);
    runtime.set_key_platform(KeyPlatform::Mac);
    let mut way = Vec::new();
    while way.len() < 60 {
        press(&mut runtime, Key::Tab, Mods::NONE);
        assert_eq!(runtime.state.nav.current(), &Route::Home, "after {way:?}");
        let mut at = String::new();
        runtime.update(|_, tx| at = tx.focused().unwrap_or_default().to_owned());
        if at == "tile-1" {
            press(&mut runtime, Key::Enter, Mods::NONE);
            assert!(matches!(runtime.state.nav.current(), Route::Playlist(_) | Route::Album(_) | Route::Artist(_)));
            return;
        }
        way.push(at);
    }
    panic!("it never came to the page: {way:?}");
}

#[test]
fn space_held_down_pauses_once() {
    let mut runtime = open(SIZE, 1.0);
    let space = || Key::Text(" ".into());
    log(&mut runtime);
    press(&mut runtime, space(), Mods::NONE);
    for _ in 0..5 {
        hold(&mut runtime, space(), PhysicalKeyCode::Space, Mods::NONE);
    }
    assert_eq!(log(&mut runtime), [Intent::Transport(Command::TogglePlayPause)]);
}

/// A panel opened with the mouse hands the keyboard to its first button and shows nothing of it: Space
/// pressed that button where the music was meant, and with Visuals open it opened Settings.
#[test]
fn space_is_the_musics_wherever_the_mouse_has_been() {
    const TOOLS: [&str; 4] = ["tool-visuals", "tool-queue", "tool-devices", "tool-appearance"];
    let mut runtime = open(SIZE, 1.0);
    let rest = |runtime: &mut Runtime<Tint>| (0..30).for_each(|_| _ = runtime.frame(FRAME));
    let space = |runtime: &mut Runtime<Tint>, when: &str| {
        rest(runtime);
        log(runtime);
        let (page, panel) = (runtime.state.nav.current().clone(), runtime.state.toolbar.is_open());
        // A pause, and on it goes.
        press(runtime, Key::Text(" ".into()), Mods::NONE);
        press(runtime, Key::Text(" ".into()), Mods::NONE);
        assert_eq!(log(runtime), [Intent::Transport(Command::TogglePlayPause), Intent::Transport(Command::TogglePlayPause)], "{when}");
        assert_eq!((runtime.state.nav.current(), runtime.state.toolbar.is_open()), (&page, panel), "{when}");
    };
    space(&mut runtime, "just opened");
    turn(&mut runtime, "tile-0");
    for part in ["row-1-number", "row-2", "play", "next", "volume"] {
        tap(&mut runtime, part);
        space(&mut runtime, part);
    }
    for tool in TOOLS {
        tap(&mut runtime, tool);
        assert!(runtime.state.toolbar.is_open(), "{tool}");
        space(&mut runtime, &format!("{tool} is open"));
        tap(&mut runtime, tool);
        space(&mut runtime, &format!("{tool} was closed by its button"));
        tap(&mut runtime, tool);
        press(&mut runtime, Key::Escape, Mods::NONE);
        space(&mut runtime, &format!("{tool} was closed by Escape"));
    }
    turn(&mut runtime, "tool-visuals");
    tap(&mut runtime, "pick-fluid");
    space(&mut runtime, "a background was picked");
    tap(&mut runtime, "tool-visuals");
    tap(&mut runtime, "tool-settings");
    let section = runtime.state.preferences.open;
    space(&mut runtime, "Settings are open");
    assert!(section.is_some() && runtime.state.preferences.open == section);
    press(&mut runtime, Key::Escape, Mods::NONE);
    space(&mut runtime, "Settings were closed");
    // Typed in, and then left with the mouse.
    for elsewhere in ["next", "home-link"] {
        tap(&mut runtime, "search");
        press(&mut runtime, Key::Text("s".into()), Mods::NONE);
        rest(&mut runtime);
        tap(&mut runtime, elsewhere);
        space(&mut runtime, &format!("Search was left for {elsewhere}"));
    }
    for surface in ["lyrics", "now-playing", "tv-mode"] {
        turn(&mut runtime, surface);
        space(&mut runtime, surface);
    }
    press(&mut runtime, Key::Escape, Mods::NONE);
    rest(&mut runtime);
    press(&mut runtime, Key::Tab, Mods::NONE);
    tap(&mut runtime, "library");
    space(&mut runtime, "Tab had been used, and then the mouse");
}

/// What Tab has reached is lit, and Space is its press, as everywhere on both systems.
#[test]
fn space_is_a_buttons_that_tab_has_reached_and_a_fields_that_is_typed_in() {
    let mut runtime = open(SIZE, 1.0);
    log(&mut runtime);
    for _ in 0..60 {
        press(&mut runtime, Key::Tab, Mods::NONE);
        let mut there = false;
        runtime.update(|_, tx| there = tx.focused() == Some("tile-1"));
        if there {
            press(&mut runtime, Key::Text(" ".into()), Mods::NONE);
            break;
        }
    }
    assert!(matches!(runtime.state.nav.current(), Route::Playlist(_) | Route::Album(_) | Route::Artist(_)));
    assert!(log(&mut runtime).iter().all(|intent| !matches!(intent, Intent::Transport(_))));
    // With Alt it opens the window's menu on Windows, and with Command it is the system's.
    tap(&mut runtime, "play");
    log(&mut runtime);
    for mods in [ALT, Mods::CMD, Mods { ctrl: true, ..Mods::NONE }] {
        press(&mut runtime, Key::Text(" ".into()), mods);
    }
    assert_eq!(log(&mut runtime), []);
}

/// Search opens with the keyboard in its field, and nothing is looked for that begins with a space.
#[test]
fn space_is_the_musics_in_a_search_that_has_no_words_yet() {
    let mut runtime = open(SIZE, 1.0);
    tap(&mut runtime, "search-focus");
    settle(&mut runtime);
    assert!(runtime.state.search.field.focused);
    log(&mut runtime);
    press(&mut runtime, Key::Text(" ".into()), Mods::NONE);
    assert_eq!(log(&mut runtime), [Intent::Transport(Command::TogglePlayPause)]);
    assert_eq!(runtime.state.search.field.text, "");
    for letter in ["d", "o", " ", "i"] {
        press(&mut runtime, Key::Text(letter.into()), Mods::NONE);
    }
    assert_eq!(runtime.state.search.field.text, "do i");
    assert!(log(&mut runtime).iter().all(|intent| !matches!(intent, Intent::Transport(_))));
}

/// The site plays and pauses by itself once it has the keyboard. Until then nothing did: its page was shown, and Space was dead.
#[test]
fn space_is_the_sites_only_once_the_site_was_clicked() {
    let mut runtime = open(SIZE, 1.0);
    let slot = NativeView::new();
    slot.set_occupied(true);
    runtime.state.youtube = YouTube { stage: Stage::Ready, slot: Some(slot), host: Some("music.youtube.com".into()), can_go_back: false };
    turn(&mut runtime, "service-youtube");
    log(&mut runtime);
    press(&mut runtime, Key::Text(" ".into()), Mods::NONE);
    assert_eq!(log(&mut runtime), [Intent::Transport(Command::TogglePlayPause)]);
    runtime.update(|_, tx| tx.focus("youtube-site", false));
    runtime.frame(FRAME);
    press(&mut runtime, Key::Text(" ".into()), Mods::NONE);
    assert_eq!(log(&mut runtime), []);
    press(&mut runtime, command('1'), Mods::CMD);
    (0..30).for_each(|_| _ = runtime.frame(FRAME));
    log(&mut runtime);
    press(&mut runtime, Key::Text(" ".into()), Mods::NONE);
    assert_eq!(log(&mut runtime), [Intent::Transport(Command::TogglePlayPause)]);
}
