//! The keys and the menu bar's orders, pressed over the made-up session.

use super::library::many_playlists;
use super::{FRAME, log, open, press, rect, settle, site, tap, turn};
use rune::{Key, KeyEvent, KeyPlatform, Mods, NativeView, PhysicalInput, PhysicalKeyCode, Runtime};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use tint_ui::app::{Intent, SIZE, Tint};
use tint_ui::model::{Account, ConnectSection};
use tint_ui::navigation::{Route, Service, Surface};
use tint_ui::transport::Command;
use tint_ui::youtube::{Action, Stage, YouTube};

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

/// The key with an F on it, on a keyboard where it types `letter`, pressed or, with `again`, still down.
fn f(runtime: &mut Runtime<Tint>, letter: char, mods: Mods, again: bool) {
    let input = PhysicalInput::Key { key: PhysicalKeyCode::KeyF, mods, pressed: true, repeat: again, text: None, consumed_mods: Mods::default() };
    runtime.physical_key_input(input, KeyEvent { key: Key::Text(letter.to_string()), mods }, letter.to_lowercase().next());
    runtime.frame(FRAME);
}

/// Search is up with the keyboard in its field, and this in it.
fn searching(runtime: &Runtime<Tint>) -> Option<&str> {
    let nav = &runtime.state.nav;
    let there = nav.surface() == Surface::Library && nav.current() == &Route::Search && runtime.state.search.field.focused;
    there.then_some(runtime.state.search.field.text.as_str())
}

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

/// The arrows alone, on every page and with a panel open. What moves with them itself, a field and a slider, keeps them.
#[test]
fn the_right_arrow_is_the_next_song_and_the_left_one_the_one_before() {
    let skips = [Intent::Transport(Command::Next), Intent::Transport(Command::Previous)];
    let arrows = |runtime: &mut Runtime<Tint>| {
        log(runtime);
        press(runtime, Key::Right, Mods::NONE);
        // Held down it skips one.
        hold(runtime, Key::Right, PhysicalKeyCode::ArrowRight, Mods::NONE);
        press(runtime, Key::Left, Mods::NONE);
        log(runtime)
    };
    for platform in [KeyPlatform::Mac, KeyPlatform::Windows] {
        let mut runtime = open(SIZE, 1.0);
        runtime.set_key_platform(platform);
        assert_eq!(arrows(&mut runtime), skips, "Home");
        for page in ["playlist-3", "albums-link", "stats-link", "bar-lyrics", "bar-open", "tool-queue"] {
            turn(&mut runtime, page);
            assert_eq!(arrows(&mut runtime), skips, "{page}");
        }
    }
    let mut runtime = open(SIZE, 1.0);
    turn(&mut runtime, "playlist-3");
    for held in ["row-301", "play", "playlist-3", "collection-play"] {
        runtime.update(move |_, tx| tx.focus(held, true));
        runtime.frame(FRAME);
        assert_eq!(arrows(&mut runtime), skips, "with the keyboard on {held}");
    }
    for held in ["volume", "progress"] {
        runtime.update(move |_, tx| tx.focus(held, true));
        runtime.frame(FRAME);
        assert!(arrows(&mut runtime).iter().all(|intent| !matches!(intent, Intent::Transport(_))), "{held} lost its arrows");
    }
    // Turned up as far as it goes, it still doesn't let one through.
    runtime.update(|_, tx| tx.focus("volume", true));
    press(&mut runtime, Key::End, Mods::NONE);
    runtime.frame(FRAME);
    assert!(arrows(&mut runtime).iter().all(|intent| !matches!(intent, Intent::Transport(_))), "the volume at its end");
    press(&mut runtime, command('f'), Mods::CMD);
    settle(&mut runtime);
    press(&mut runtime, Key::Text("a".into()), Mods::NONE);
    assert!(arrows(&mut runtime).iter().all(|intent| !matches!(intent, Intent::Transport(_))), "Search lost its arrows");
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

/// Held a moment too long, what they open came and went for as long.
#[test]
fn a_held_key_opens_or_turns_something_once() {
    let shift = Mods { shift: true, ..Mods::CMD };
    let mut runtime = open(SIZE, 1.0);
    runtime.set_key_platform(KeyPlatform::Mac);
    press(&mut runtime, command('u'), Mods::CMD);
    for _ in 0..5 {
        hold(&mut runtime, command('u'), PhysicalKeyCode::KeyU, Mods::CMD);
        assert_eq!(runtime.state.toolbar.open, Some(ConnectSection::Queue));
    }
    turn(&mut runtime, "tool-queue");
    press(&mut runtime, command(','), Mods::CMD);
    for _ in 0..5 {
        hold(&mut runtime, command(','), PhysicalKeyCode::Comma, Mods::CMD);
        assert!(runtime.find("settings").is_some());
    }
    press(&mut runtime, command(','), Mods::CMD);
    turn(&mut runtime, "bar-open");
    let split = runtime.state.settings.split_lyrics;
    press(&mut runtime, command('l'), shift);
    for _ in 0..5 {
        hold(&mut runtime, command('l'), PhysicalKeyCode::KeyL, shift);
        assert_eq!(runtime.state.settings.split_lyrics, !split);
    }
    press(&mut runtime, command('h'), shift);
    for _ in 0..5 {
        hold(&mut runtime, command('h'), PhysicalKeyCode::KeyH, shift);
        assert!(runtime.state.away());
    }
}

#[test]
fn search_is_one_key_away_from_anywhere() {
    let mut runtime = open(SIZE, 1.0);
    // Nothing to search until there is an account.
    runtime.state.library.account = Some(Account::SignedOut(None));
    press(&mut runtime, command('f'), Mods::CMD);
    assert_eq!(runtime.state.nav.current(), &Route::Home);
    runtime.state.library.account = Some(Account::Connected);
    // The field isn't there over the words and the player: it comes with the library, and with the keyboard.
    for page in ["bar-lyrics", "bar-open"] {
        turn(&mut runtime, page);
        assert!(runtime.find("search-field").is_none(), "{page}");
        tap(&mut runtime, "tool-queue");
        assert!(runtime.state.toolbar.is_open());
        press(&mut runtime, command('f'), Mods::CMD);
        runtime.frame(FRAME);
        assert_eq!((runtime.state.nav.surface(), runtime.state.nav.current()), (Surface::Library, &Route::Search), "{page}");
        assert!(!runtime.state.toolbar.is_open());
        assert!(runtime.state.search.field.focused, "{page}");
        settle(&mut runtime);
    }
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

/// By itself, on every page, with a panel open and with the controls away. An "а" on a Ukrainian keyboard, and a large
/// one with Caps Lock, are the same key.
#[test]
fn f_opens_search_from_anywhere_whatever_letter_it_types() {
    let from = |way: &[&str], letter: char, platform: KeyPlatform| {
        let mut runtime = open(SIZE, 1.0);
        runtime.set_key_platform(platform);
        way.iter().for_each(|key| turn(&mut runtime, key));
        f(&mut runtime, letter, Mods::NONE, false);
        settle(&mut runtime);
        assert_eq!(searching(&runtime), Some(""), "{letter} on {platform:?} from {way:?}");
        assert!(!runtime.state.toolbar.is_open() && !runtime.state.away(), "{letter} on {platform:?} from {way:?}");
        // The field has the keyboard, and the same key is a letter there.
        f(&mut runtime, letter, Mods::NONE, false);
        assert_eq!(searching(&runtime), Some(letter.to_string().as_str()), "on {platform:?} from {way:?}");
    };
    for letter in ['f', 'F', 'а', 'А'] {
        from(&[], letter, KeyPlatform::Mac);
        from(&[], letter, KeyPlatform::Windows);
    }
    for way in ["playlist-3", "bar-lyrics", "bar-open", "tool-queue", "tool-visuals"] {
        from(&[way], 'а', KeyPlatform::Mac);
    }
    for way in ["bar-open", "bar-lyrics"] {
        from(&[way, "tv-mode"], 'а', KeyPlatform::Mac);
    }
}

/// The page that Search takes the place of had the keyboard, on a tile or in a field of its own, and what was typed next went nowhere.
#[test]
fn search_takes_the_keyboard_from_what_has_it_on_the_page() {
    // With a ring, as Tab leaves it, and without one, as a click into a field does.
    let mut lost = Vec::new();
    for (way, on, ring) in [(None, "tile-1", true), (Some("playlist-3"), "row-301", true), (Some("playlist-3"), "collection-find", false)] {
        let mut runtime = open(SIZE, 1.0);
        runtime.set_key_platform(KeyPlatform::Mac);
        way.iter().for_each(|key| turn(&mut runtime, key));
        runtime.update(|_, tx| tx.focus(on, ring));
        runtime.frame(FRAME);
        runtime.update(|_, tx| assert_eq!(tx.focused(), Some(on)));
        press(&mut runtime, command('f'), Mods::CMD);
        settle(&mut runtime);
        press(&mut runtime, Key::Text("o".into()), Mods::NONE);
        if searching(&runtime) != Some("o") {
            lost.push(on);
        }
    }
    assert!(lost.is_empty(), "what is typed is lost after {lost:?}");
}

/// A computer that is busy hears the keys late and all at once: the letters behind the one that opens Search are meant for its field.
#[test]
fn letters_on_the_heels_of_the_key_that_opens_search_are_in_its_field() {
    for (key, mods) in [(command('f'), Mods::CMD), (Key::Text("f".into()), Mods::NONE)] {
        let mut runtime = open(SIZE, 1.0);
        runtime.set_key_platform(KeyPlatform::Mac);
        log(&mut runtime);
        runtime.key(KeyEvent { key: key.clone(), mods });
        for letter in ["o", " ", "f"] {
            runtime.key(KeyEvent { key: Key::Text(letter.into()), mods: Mods::NONE });
        }
        runtime.frame(FRAME);
        settle(&mut runtime);
        assert_eq!(searching(&runtime), Some("o f"), "{key:?}");
        assert!(!log(&mut runtime).iter().any(|intent| matches!(intent, Intent::Transport(_))), "{key:?}: the space is one of the bar's");
    }
}

/// The field has the keyboard while the finger is still on the key that opened it.
#[test]
fn f_held_down_types_nothing_into_the_field_it_opens() {
    for letter in ['f', 'а'] {
        let mut runtime = open(SIZE, 1.0);
        f(&mut runtime, letter, Mods::NONE, false);
        for _ in 0..20 {
            f(&mut runtime, letter, Mods::NONE, true);
        }
        settle(&mut runtime);
        assert_eq!(searching(&runtime), Some(""), "{letter}");
        // Any other key says that it was let go, and what is held down then is typed as often as it comes.
        press(&mut runtime, Key::Text("o".into()), Mods::NONE);
        f(&mut runtime, letter, Mods::NONE, false);
        f(&mut runtime, letter, Mods::NONE, true);
        assert_eq!(searching(&runtime), Some(format!("o{letter}{letter}").as_str()));
    }
}

/// With another key held beside it, it is somebody else's. Where one types it is a letter, and over what is open it is
/// that one's: Settings has nothing for it, and the page under it is not to change.
#[test]
fn f_is_left_alone_with_a_modifier_and_over_a_dialog() {
    let mut runtime = open(SIZE, 1.0);
    runtime.set_key_platform(KeyPlatform::Mac);
    let elsewhere = |runtime: &Runtime<Tint>, when: &str| assert_eq!(runtime.state.nav.current(), &Route::Home, "{when}");
    for mods in [Mods { shift: true, ..Mods::NONE }, Mods { ctrl: true, ..Mods::NONE }, ALT] {
        f(&mut runtime, 'f', mods, false);
        elsewhere(&runtime, &format!("{mods:?}"));
    }
    runtime.update(|app, tx| app.open_settings(None, tx));
    settle(&mut runtime);
    f(&mut runtime, 'f', Mods::NONE, false);
    settle(&mut runtime);
    elsewhere(&runtime, "over Settings");
    assert!(runtime.state.preferences.open.is_some());
    press(&mut runtime, Key::Escape, Mods::NONE);
    settle(&mut runtime);
    // The song's playlists, opened from the star of one that is saved.
    runtime.update(|app, tx| app.send(tx, Intent::SetLiked { uri: "spotify:track:0".into(), liked: true }));
    settle(&mut runtime);
    tap(&mut runtime, "like");
    settle(&mut runtime);
    assert!(runtime.find("save-sheet").is_some());
    // In its field, on a button of its own, and after a click on nothing in particular.
    for on in ["save-find", "save-new", ""] {
        if on.is_empty() {
            let [x, y, ..] = rect(&runtime, "save-sheet");
            runtime.pointer_down(x + 5.0, y + 5.0);
            runtime.pointer_up(x + 5.0, y + 5.0);
        } else {
            runtime.update(move |_, tx| tx.focus(on, true));
        }
        runtime.frame(FRAME);
        f(&mut runtime, 'f', Mods::NONE, false);
        settle(&mut runtime);
        elsewhere(&runtime, &format!("over the playlists, on {on:?}"));
        assert!(runtime.find("save-sheet").is_some());
    }
    press(&mut runtime, Key::Escape, Mods::NONE);
    settle(&mut runtime);
    // Nothing to search until there is an account.
    runtime.state.library.account = Some(Account::SignedOut(None));
    f(&mut runtime, 'f', Mods::NONE, false);
    settle(&mut runtime);
    elsewhere(&runtime, "signed out");
}

/// On that side it is the site's own field. Once the site has the keyboard its page answers to the key by itself.
#[test]
fn f_goes_to_the_sites_own_search_on_its_side() {
    for letter in ['f', 'а'] {
        // The song on is one of Spotify's, so its bar is under the site.
        let mut runtime = open(SIZE, 1.0);
        let slot = NativeView::new();
        slot.set_occupied(true);
        runtime.update(|app, _| app.youtube = YouTube { stage: Stage::Ready, slot: Some(slot), host: Some("music.youtube.com".into()), ..YouTube::default() });
        settle(&mut runtime);
        turn(&mut runtime, "service-youtube");
        for from in ["", "open-player"] {
            if !from.is_empty() {
                turn(&mut runtime, from);
            }
            log(&mut runtime);
            f(&mut runtime, letter, Mods::NONE, false);
            assert_eq!(log(&mut runtime), [Intent::YouTube(Action::Search)], "{letter} {from}");
            (0..30).for_each(|_| _ = runtime.frame(FRAME));
            let mut theirs = false;
            runtime.update(|_, tx| theirs = tx.focus_within("youtube-site"));
            assert!(theirs && runtime.state.nav.surface() == Surface::Library, "{letter} {from}");
            f(&mut runtime, letter, Mods::NONE, false);
            assert_eq!(log(&mut runtime), [], "{letter} {from}");
            runtime.update(|_, tx| tx.blur());
            runtime.frame(FRAME);
        }
    }
}

/// The field left the window with the library, and nothing told it that the keyboard had gone. For as long as it was
/// taken to have it, the keyboard was taken from the site at every look, and a page opened later turned into Search.
#[test]
fn a_search_field_that_has_left_the_window_no_longer_has_the_keyboard() {
    for letter in ['f', 'а'] {
        let mut runtime = open(SIZE, 1.0);
        let slot = NativeView::new();
        slot.set_occupied(true);
        runtime.update(|app, _| app.youtube = YouTube { stage: Stage::Ready, slot: Some(slot), host: Some("music.youtube.com".into()), ..YouTube::default() });
        settle(&mut runtime);
        f(&mut runtime, letter, Mods::NONE, false);
        settle(&mut runtime);
        press(&mut runtime, Key::Text("o".into()), Mods::NONE);
        assert_eq!(searching(&runtime), Some("o"));
        press(&mut runtime, command('2'), Mods::CMD);
        settle(&mut runtime);
        log(&mut runtime);
        // Nobody types any more.
        press(&mut runtime, Key::Text(" ".into()), Mods::NONE);
        assert_eq!(log(&mut runtime), [Intent::Transport(Command::TogglePlayPause)]);
        press(&mut runtime, command('f'), Mods::CMD);
        assert_eq!(log(&mut runtime), [Intent::YouTube(Action::Search)]);
        (0..30).for_each(|_| _ = runtime.frame(FRAME));
        let mut theirs = false;
        runtime.update(|_, tx| theirs = tx.focus_within("youtube-site"));
        assert!(theirs, "the site's own search lost the keyboard");
    }
    let mut runtime = open(SIZE, 1.0);
    settle(&mut runtime);
    press(&mut runtime, command('f'), Mods::CMD);
    press(&mut runtime, Key::Text("o".into()), Mods::NONE);
    press(&mut runtime, command('3'), Mods::CMD);
    settle(&mut runtime);
    turn(&mut runtime, "stage-artist-0");
    settle(&mut runtime);
    assert!(matches!(runtime.state.nav.current(), Route::Artist(_)), "it is {:?}", runtime.state.nav.current());
}

/// Rune hands on the keyboard of what leaves the window, and next to Search is the button of the live backgrounds. Nothing showed
/// that it had it, and Enter opened them.
#[test]
fn nobody_has_the_keyboard_once_the_search_field_has_left_the_window() {
    for away in ['2', '3'] {
        let mut runtime = open(SIZE, 1.0);
        settle(&mut runtime);
        press(&mut runtime, command('f'), Mods::CMD);
        press(&mut runtime, Key::Text("o".into()), Mods::NONE);
        assert_eq!(searching(&runtime), Some("o"));
        press(&mut runtime, command(away), Mods::CMD);
        settle(&mut runtime);
        runtime.update(|_, tx| assert_eq!(tx.focused(), None, "after the {away}"));
        press(&mut runtime, Key::Enter, Mods::NONE);
        assert!(!runtime.state.toolbar.is_open());
    }
}

#[test]
fn the_search_field_says_its_key_until_it_is_typed_in() {
    let mut runtime = open(SIZE, 1.0);
    let hint = |runtime: &mut Runtime<Tint>, away: f32| {
        let [x, y, w, h] = rect(runtime, "search-field");
        runtime.pointer_move(x + w * away, y + h / 2.0);
        (0..60).for_each(|_| _ = runtime.frame(FRAME));
        runtime.core_mut().help_tooltip().map(|(words, _)| words.to_owned())
    };
    for place in [0.03, 0.5, 0.97] {
        assert_eq!(hint(&mut runtime, place).as_deref(), Some("Search (F)"), "at {place}");
    }
    tap(&mut runtime, "search");
    settle(&mut runtime);
    assert_eq!(hint(&mut runtime, 0.6), None);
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
    turn(&mut runtime, "open-player");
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

/// Most of them aren't built before the list is scrolled to them.
#[test]
fn tab_goes_down_a_long_sidebar_one_playlist_after_another() {
    let mut runtime = open(SIZE, 1.0);
    many_playlists(&mut runtime, 100);
    runtime.set_key_platform(KeyPlatform::Mac);
    let next = |runtime: &mut Runtime<Tint>, mods| {
        press(runtime, Key::Tab, mods);
        settle(runtime);
        let mut at = String::new();
        runtime.update(|_, tx| at = tx.focused().unwrap_or_default().to_owned());
        at
    };
    assert!((0..60).any(|_| next(&mut runtime, Mods::NONE) == "playlist-0"), "it never came to the first");
    for index in 1..100 {
        assert_eq!(next(&mut runtime, Mods::NONE), format!("playlist-{index}"));
        let ([_, y, _, h], [_, top, _, tall]) = (rect(&runtime, &format!("playlist-{index}")), rect(&runtime, "sidebar"));
        assert!(y >= top - 0.5 && y + h <= top + tall + 0.5, "{index} has the keyboard at {y}, out of sight");
    }
    assert_eq!(next(&mut runtime, Mods::NONE), "service-spotify");
    let back = Mods { shift: true, ..Mods::NONE };
    for index in (0..100).rev() {
        assert_eq!(next(&mut runtime, back), format!("playlist-{index}"));
    }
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
    for surface in ["bar-lyrics", "open-player", "tv-mode"] {
        turn(&mut runtime, surface);
        space(&mut runtime, surface);
    }
    press(&mut runtime, Key::Escape, Mods::NONE);
    rest(&mut runtime);
    press(&mut runtime, Key::Tab, Mods::NONE);
    tap(&mut runtime, "back");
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
    let mut runtime = site::at_the_site(SIZE, true);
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

/// Left to itself it went on to YouTube Music, the last thing in front of the page, with a ring round it:
/// a playlist opened with Return, and Return again, and Spotify's library was gone.
#[test]
fn the_keyboard_goes_with_the_page_that_opens_and_back_to_what_opened_it() {
    let at = |runtime: &mut Runtime<Tint>| {
        settle(runtime);
        let mut at = (String::new(), false);
        runtime.update(|_, tx| at = (tx.focused().unwrap_or_default().to_owned(), tx.focus_visible()));
        at
    };
    let tab_to = |runtime: &mut Runtime<Tint>, key: &str| {
        assert!((0..400).any(|_| {
            press(runtime, Key::Tab, Mods::NONE);
            let mut there = false;
            runtime.update(|_, tx| there = tx.focused() == Some(key));
            there
        }));
    };
    let lit = |key: &str| (key.to_owned(), true);
    let nowhere = (String::new(), false);
    let mut runtime = open(SIZE, 1.0);
    runtime.set_key_platform(KeyPlatform::Mac);
    tab_to(&mut runtime, "tile-1");
    press(&mut runtime, Key::Enter, Mods::NONE);
    // The page itself, which may have nothing on it yet. Return again does nothing there, and Tab goes on.
    assert_eq!(at(&mut runtime), ("page-top".to_owned(), false));
    let shown = runtime.state.nav.current().clone();
    press(&mut runtime, Key::Enter, Mods::NONE);
    assert_eq!((runtime.state.nav.current(), runtime.state.nav.service()), (&shown, Service::Spotify));
    press(&mut runtime, command('['), Mods::CMD);
    assert_eq!(at(&mut runtime), lit("tile-1"));
    press(&mut runtime, Key::Enter, Mods::NONE);
    press(&mut runtime, Key::Tab, Mods::NONE);
    assert_eq!(at(&mut runtime), lit("collection-play"));
    press(&mut runtime, command('['), Mods::CMD);
    assert_eq!(at(&mut runtime), lit("tile-1"));
    // What stays between two pages keeps it.
    tab_to(&mut runtime, "playlist-1");
    press(&mut runtime, Key::Enter, Mods::NONE);
    assert_eq!(at(&mut runtime), lit("playlist-1"));
    // A card far down the page that Shift+Tab came to is left as the first tile is.
    press(&mut runtime, command('['), Mods::CMD);
    runtime.update(|_, tx| tx.focus("shuffle", true));
    settle(&mut runtime);
    let mut card = String::new();
    while !card.contains("-card-") {
        press(&mut runtime, Key::Tab, Mods { shift: true, ..Mods::NONE });
        (card, _) = at(&mut runtime);
    }
    // Let go of before the next picture: for that Rune builds the window anew first, and the card is gone by then.
    runtime.key(KeyEvent { key: Key::Enter, mods: Mods::NONE });
    runtime.key_up(KeyEvent { key: Key::Enter, mods: Mods::NONE });
    assert_eq!(at(&mut runtime), ("page-top".to_owned(), false), "from {card}");
    // The sidebar may have been scrolled away meanwhile: back it goes to the playlist, unless that is too far to be built.
    for (down, there) in [(500.0, lit("playlist-2")), (3000.0, ("page-top".to_owned(), false))] {
        let mut runtime = open(SIZE, 1.0);
        many_playlists(&mut runtime, 100);
        runtime.set_key_platform(KeyPlatform::Mac);
        tab_to(&mut runtime, "playlist-2");
        press(&mut runtime, Key::Enter, Mods::NONE);
        settle(&mut runtime);
        let [x, y, w, h] = rect(&runtime, "sidebar");
        runtime.wheel(x + w / 2.0, y + h / 2.0, -down);
        runtime.update(|_, tx| tx.focus("collection-play", true));
        settle(&mut runtime);
        press(&mut runtime, command('['), Mods::CMD);
        assert_eq!(at(&mut runtime), there, "{down} down");
        if there.1 {
            let [_, row, _, tall] = rect(&runtime, "playlist-2");
            assert!(row >= y && row + tall <= y + h, "it is at {row}, out of sight");
        }
    }
    // Nothing is lit for the mouse, though what was typed in goes with its page.
    for leave in [true, false] {
        turn(&mut runtime, "playlist-3");
        tap(&mut runtime, "collection-find");
        press(&mut runtime, Key::Text("r".into()), Mods::NONE);
        assert_eq!(at(&mut runtime), ("collection-find".to_owned(), false));
        if leave { press(&mut runtime, command('['), Mods::CMD) } else { turn(&mut runtime, "playlist-1") }
        assert_eq!(at(&mut runtime), nowhere);
    }
}

/// The bar lies over the end of every page: what Tab came to there was behind it.
#[test]
fn what_the_keyboard_comes_to_on_a_page_is_in_full_view() {
    let back = Mods { shift: true, ..Mods::NONE };
    let mut hidden = Vec::new();
    for route in [Route::Home, Route::Albums, Route::Artist("3".into()), Route::Songs] {
        let mut runtime = open(tint_ui::app::MIN_SIZE, 1.0);
        runtime.set_key_platform(KeyPlatform::Mac);
        runtime.state.nav.select(route.clone());
        settle(&mut runtime);
        let page = format!("page:spotify:{route:?}");
        for (from, mods) in [("tool-settings", Mods::NONE), ("shuffle", back)] {
            runtime.update(move |_, tx| tx.focus(from, true));
            for _ in 0..90 {
                press(&mut runtime, Key::Tab, mods);
                settle(&mut runtime);
                let (mut at, mut on_page) = (String::new(), false);
                runtime.update(|_, tx| {
                    on_page = tx.focus_within(&page);
                    at = tx.focused().unwrap_or_default().to_owned();
                });
                if !on_page {
                    continue;
                }
                let ([_, y, _, h], [_, bar, ..]) = (rect(&runtime, &at), rect(&runtime, "bar"));
                if y + h > bar {
                    hidden.push(format!("{at} on {route:?} ends at {}, and the bar begins at {bar}", y + h));
                }
            }
        }
    }
    assert!(hidden.is_empty(), "{hidden:#?}");
}

/// The window has its new size before the next picture, and the curtain over it is drawn for a page that is whole.
#[test]
fn the_page_has_its_new_size_at_once_in_full_screen() {
    let (window, full) = ((1374.4, 807.2), (1536.0, 864.0));
    for (from, to) in [(window, full), (full, window)] {
        let mut runtime = open(from, 1.25);
        runtime.set_key_platform(KeyPlatform::Windows);
        settle(&mut runtime);
        runtime.key(KeyEvent { key: Key::Function(11), mods: Mods::NONE });
        runtime.set_viewport(to, 1.25);
        runtime.frame(FRAME);
        let first = ["bar", "tools"].map(|key| rect(&runtime, key));
        settle(&mut runtime);
        assert_eq!(first, ["bar", "tools"].map(|key| rect(&runtime, key)), "{from:?} to {to:?}");
    }
}

/// Windows' key. Its taskbar stays over a window that is only maximised. A Mac's F11 shows the desktop.
#[test]
fn f11_fills_the_screen_and_brings_the_window_back_wherever_the_keyboard_is() {
    let f11 = Key::Function(11);
    let mut runtime = open(SIZE, 1.0);
    runtime.set_key_platform(KeyPlatform::Windows);
    // What hides the change has to be up each time the window is asked to.
    static DRAWN: AtomicUsize = AtomicUsize::new(0);
    runtime.state.cover_full_screen(|_| DRAWN.fetch_add(1, Relaxed) < 100);
    let asked = |runtime: &mut Runtime<Tint>| {
        let (asks, drawn) = (runtime.core_mut().take_full_screen_request().is_some(), DRAWN.swap(0, Relaxed));
        assert_eq!(drawn, usize::from(asks));
        asks
    };
    press(&mut runtime, f11.clone(), Mods::NONE);
    assert!(asked(&mut runtime), "the library");
    hold(&mut runtime, f11.clone(), PhysicalKeyCode::F11, Mods::NONE);
    assert!(!asked(&mut runtime), "held down it would come and go");
    turn(&mut runtime, "open-player");
    press(&mut runtime, f11.clone(), Mods::NONE);
    assert!(asked(&mut runtime), "Now Playing");
    press(&mut runtime, Key::Command('f'), Mods::CMD);
    settle(&mut runtime);
    press(&mut runtime, f11.clone(), Mods::NONE);
    assert!(asked(&mut runtime), "the search field");
    press(&mut runtime, Key::Command(','), Mods::CMD);
    settle(&mut runtime);
    press(&mut runtime, f11.clone(), Mods::NONE);
    assert!(asked(&mut runtime), "Settings");
    // Pressed in YouTube Music's page, which has the keyboard to itself on Windows.
    runtime.state.full_screen_asked = true;
    let now = runtime.state.now;
    runtime.update(|app, tx| {
        tint_ui::app::poll(app, now, tx);
    });
    assert!(asked(&mut runtime), "the site");
    // Pressed while the last change is still to be seen, it waits for the end of that. Pressed twice, it was for nothing.
    for (presses, goes) in [(1, true), (2, false), (3, true)] {
        DRAWN.store(100, Relaxed);
        for _ in 0..presses {
            press(&mut runtime, f11.clone(), Mods::NONE);
        }
        assert!(runtime.core_mut().take_full_screen_request().is_none(), "{presses}: it didn't wait");
        DRAWN.store(0, Relaxed);
        let now = runtime.state.now;
        runtime.update(|app, tx| {
            tint_ui::app::poll(app, now, tx);
        });
        assert_eq!(asked(&mut runtime), goes, "{presses} presses");
    }
    runtime.set_key_platform(KeyPlatform::Mac);
    press(&mut runtime, f11, Mods::NONE);
    assert!(!asked(&mut runtime), "a Mac's");
}

/// Ctrl and the comma, pressed in YouTube Music's page, which has the keyboard to itself on Windows.
#[test]
fn settings_open_from_the_page_as_well() {
    let mut runtime = site::at_the_site(SIZE, true);
    settle(&mut runtime);
    assert!(runtime.state.preferences.open.is_none());
    runtime.state.settings_asked = true;
    let now = runtime.state.now;
    runtime.update(|app, tx| {
        tint_ui::app::poll(app, now, tx);
    });
    settle(&mut runtime);
    assert!(runtime.state.preferences.open.is_some() && !runtime.state.settings_asked);
}

/// Windows makes the window's new size known some pictures after the key, and whatever else is in that picture had
/// the page glide there for a third of a second: a tap lets the key go just then.
#[test]
fn the_page_takes_its_size_in_full_screen_at_once_whatever_comes_with_it() {
    let sizes = [(1374.4, 807.2), (1536.0, 864.0)];
    let key = |runtime: &mut Runtime<Tint>, pressed: bool, repeat: bool| {
        let (key, mods) = (PhysicalKeyCode::F11, Mods::NONE);
        let input = PhysicalInput::Key { key, mods, pressed, repeat, text: None, consumed_mods: mods };
        runtime.physical_key_input(input, KeyEvent { key: Key::Function(11), mods: Mods::NONE }, None);
    };
    let ends = |runtime: &Runtime<Tint>| {
        let [x, y, w, h] = rect(runtime, "bar");
        [x + w, y + h]
    };
    for (from, to) in [(sizes[0], sizes[1]), (sizes[1], sizes[0])] {
        let mut there = open(to, 1.25);
        there.set_key_platform(KeyPlatform::Windows);
        settle(&mut there);
        // What else happens, how many pictures after the key, whether the app's state changes as well, and before the size or after.
        let rest = [(false, true), (true, true), (true, false)];
        let cases = (0..5).flat_map(|event| [0, 1, 3].map(|pictures| (event, pictures)));
        for (event, pictures, (changes, before)) in cases.flat_map(|(event, pictures)| rest.map(|rest| (event, pictures, rest))) {
            let mut runtime = open(from, 1.25);
            runtime.set_key_platform(KeyPlatform::Windows);
            settle(&mut runtime);
            key(&mut runtime, true, false);
            // The key's own picture, and those until the size is known.
            (0..=pictures).for_each(|_| _ = runtime.frame(FRAME));
            if !before {
                runtime.set_viewport(to, 1.25);
            }
            match event {
                1 => key(&mut runtime, false, false),
                2 => key(&mut runtime, true, true),
                3 => runtime.pointer_move(500.0, 300.0),
                4 => {
                    runtime.pointer_down(700.0, 400.0);
                    runtime.pointer_up(700.0, 400.0);
                }
                _ => {}
            }
            if changes {
                runtime.update(|app, tx| tint_ui::app::on_focus(app, false, tx));
            }
            if before {
                runtime.set_viewport(to, 1.25);
            }
            runtime.frame(FRAME);
            let (is, wanted) = (ends(&runtime), ends(&there));
            let same = super::close(is[0], wanted[0]) && super::close(is[1], wanted[1]);
            assert!(same, "event {event}, {pictures} later, {changes}, {before}: {is:?}, not {wanted:?}");
        }
    }
}

/// The page that had the keyboard makes way for the other service's. Left to itself the keyboard goes on
/// to the next thing in the window, which is Shuffle, with a ring round it, and the next Space presses that.
#[test]
fn the_other_service_puts_the_keyboard_on_nothing_one_never_went_to() {
    let mut wrong = Vec::new();
    for (route, key) in [(Route::Home, "tile-1"), (Route::Artist("3".into()), "collection-play"), (Route::Playlist("1".into()), "collection-play"), (Route::Songs, "collection-play")] {
        let mut runtime = open(SIZE, 1.0);
        runtime.state.nav.select(route.clone());
        settle(&mut runtime);
        runtime.update(move |_, tx| tx.focus(key, true));
        settle(&mut runtime);
        let mut path = Vec::new();
        for service in ['2', '1'] {
            press(&mut runtime, command(service), Mods::CMD);
            settle(&mut runtime);
            let mut there = String::new();
            runtime.update(|_, tx| there = format!("{:?}, lit {}", tx.focused(), tx.focus_visible()));
            path.push(there);
        }
        let shuffled = runtime.state.player.transport.shuffle;
        log(&mut runtime);
        press(&mut runtime, Key::Text(" ".into()), Mods::NONE);
        let asked = log(&mut runtime);
        if asked != [Intent::Transport(Command::TogglePlayPause)] || runtime.state.player.transport.shuffle != shuffled {
            wrong.push(format!("from {key} on {route:?}: {path:?}, and Space asks for {asked:?}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Return on the way back from the site's page, which Tab has reached there.
#[test]
fn the_way_back_from_the_site_leaves_the_keyboard_on_no_button() {
    let mut runtime = site::at_the_site(SIZE, true);
    runtime.update(|_, tx| tx.focus("youtube-leave", true));
    settle(&mut runtime);
    press(&mut runtime, Key::Enter, Mods::NONE);
    settle(&mut runtime);
    assert_eq!(runtime.state.nav.service(), Service::Spotify);
    let mut there = (None, false);
    runtime.update(|_, tx| there = (tx.focused().map(str::to_owned), tx.focus_visible()));
    assert!(!there.1 || there.0.as_deref().is_some_and(|key| key.starts_with("service-")), "it went on to {there:?}");
}
