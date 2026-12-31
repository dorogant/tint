//! The same window on a laptop and on a monitor: everything in it grows with the screen as far as the window has room
//! for that, and the sizes there are to choose from stay what the listener likes.

use super::*;
use tint_ui::growth::{in_a_window, on_a_screen};
use tint_ui::preferences::Section;
use tint_ui::settings::{Language, Size};

const LAPTOP: (f32, f32) = (1728.0, 1080.0);
/// Twice as wide as that and a little more, and exactly twice as tall.
const MONITOR: (f32, f32) = (3840.0, 2160.0);

/// A window that has come to rest on a screen, on a playlist's page.
fn on(screen: (f32, f32), window: (f32, f32), size: Size) -> Runtime<Tint> {
    let mut runtime = open(window, 1.0);
    runtime.update(|app, _| (app.screen, app.settings.size) = (Some(screen), size));
    turn(&mut runtime, "playlist-0");
    settle(&mut runtime);
    runtime
}

/// What is pressed all over the window: in the toolbar, in the list beside the page, on the page and in the bar.
const PRESSED: [&str; 7] = ["back", "tool-settings", "home-link", "playlist-0", "row-1-number", "open-player", "play"];

#[test]
fn a_window_that_fills_a_monitor_is_composed_as_it_is_on_a_laptop() {
    for &size in Size::ALL {
        let (small, large) = (on(LAPTOP, LAPTOP, size), on(MONITOR, MONITOR, size));
        for key in PRESSED {
            let ([_, top, _, height], [_, below, _, taller]) = (rect(&small, key), rect(&large, key));
            assert!((taller - height * 2.0).abs() <= 2.0, "{size:?}: {key} is {height} tall on a laptop and {taller} on the monitor");
            // Where all else is drawn smallest, what stands over the list keeps the size a hand needs.
            let kept = if size.scale().px(28.0) < 24.0 { 16.0 } else { 10.0 };
            assert!((below - top * 2.0).abs() <= kept, "{size:?}: {key} is {top} from the top on a laptop and {below} on the monitor");
        }
        assert_eq!(large.state.settings.size, size, "what was chosen is not what is drawn");
    }
}

/// Reckoned with the size that was chosen, a window with no room to spare took back what somebody had just made larger.
#[test]
fn a_size_that_is_chosen_shows_in_every_window_as_it_does_on_a_laptop() {
    let tall = |screen, window| [Size::Compact, Size::Standard, Size::Large].map(|size| rect(&on(screen, window, size), "bar")[3]);
    let shares = |[compact, standard, large]: [f32; 3]| [standard / compact, large / compact];
    let usual = shares(tall(LAPTOP, SIZE));
    // The usual window left on a monitor, a first one there, half of its screen, and a quarter of a larger one.
    let windows = [((2560.0, 1440.0), SIZE), ((2560.0, 1440.0), (1768.0, 1118.0)), ((2560.0, 1440.0), (1280.0, 1400.0)), (MONITOR, (1920.0, 1080.0))];
    for (screen, window) in windows {
        let tall = tall(screen, window);
        for (share, usual) in shares(tall).into_iter().zip(usual) {
            assert!((share - usual).abs() < 0.04, "{tall:?} in {window:?} on {screen:?}, and {usual} times Compact on a laptop");
        }
    }
}

#[test]
fn it_follows_to_another_screen_and_back_by_itself() {
    let mut runtime = on(LAPTOP, LAPTOP, Size::Standard);
    let places = |runtime: &Runtime<Tint>| PRESSED.map(|key| rect(runtime, key));
    let before = places(&runtime);
    let mut take_to = |screen: (f32, f32), window: (f32, f32)| {
        runtime.update(|app, _| app.screen = Some(screen));
        runtime.set_viewport(window, 1.0);
        settle(&mut runtime);
        places(&runtime)
    };
    // The same window has room there for some of it, and all of it once it fills the screen.
    let tall = |places: [[f32; 4]; 7]| places[1][3];
    let grows = |places, by: f32| assert!((tall(places) / tall(before) - by).abs() < 0.05, "{} after {}, and it has room for {by} times that", tall(places), tall(before));
    let (some, all) = (in_a_window(MONITOR, LAPTOP), on_a_screen(MONITOR));
    assert!(some > 1.25 && all > some * 1.3);
    grows(take_to(MONITOR, LAPTOP), some);
    grows(take_to(MONITOR, MONITOR), all);
    assert_eq!(take_to(LAPTOP, LAPTOP), before);
    assert_eq!(runtime.state.settings.size, Size::Standard);
}

#[test]
fn a_small_window_on_a_monitor_is_as_it_was() {
    for &size in Size::ALL {
        let places = |screen| {
            let runtime = on(screen, MIN_SIZE, size);
            PRESSED.map(|key| rect(&runtime, key))
        };
        assert_eq!(places(MONITOR), places(MIN_SIZE), "{size:?}");
    }
}

/// The parts of the bar and of the toolbar, and a sheet over the window, at every size and in the longer language.
#[test]
fn nothing_leaves_a_window_that_has_grown() {
    // Ultra-wide, on its side, as a first window opens on a monitor, and with little to spare on one.
    let whole = [(2560.0, 1440.0), (3440.0, 1440.0), (2160.0, 3840.0)].map(|screen| (screen, screen));
    let parts = [(MONITOR, (2720.0, 1720.0)), (MONITOR, (1920.0, 1080.0)), ((2560.0, 1440.0), (1768.0, 1118.0)), ((2560.0, 1440.0), (1280.0, 1400.0))];
    for (screen, window) in whole.into_iter().chain(parts) {
        for &size in Size::ALL {
            let mut runtime = on(screen, window, size);
            runtime.update(|app, _| app.settings.language = Language::Ukrainian);
            settle(&mut runtime);
            for key in PRESSED {
                let [x, y, w, h] = rect(&runtime, key);
                assert!(x >= 0.0 && y >= 0.0 && x + w <= window.0 && y + h <= window.1, "{key} at {size:?} in {window:?}");
            }
            runtime.update(|app, tx| app.open_settings(Some(Section::Appearance), tx));
            settle(&mut runtime);
            let [left, top, width, height] = rect(&runtime, "settings");
            assert!(left >= 0.0 && top >= 0.0 && left + width <= window.0 && top + height <= window.1, "{size:?} in {window:?}");
            let [x, _, w, _] = rect(&runtime, "pick-23-5");
            assert!(x >= left && x + w <= left + width, "the picker leaves the sheet at {size:?} in {window:?}");
        }
    }
}

#[test]
fn settings_say_that_it_grows_where_it_does() {
    let says = |screen: (f32, f32), window: (f32, f32)| {
        let mut runtime = on(screen, window, Size::Standard);
        runtime.update(|app, tx| app.open_settings(Some(Section::Appearance), tx));
        settle(&mut runtime);
        runtime.elements().iter().any(|element| element.text.as_ref().is_some_and(|text| text == "On a large screen it grows with the window."))
    };
    assert!(!says(LAPTOP, LAPTOP), "on a laptop it never does");
    assert!(says(MONITOR, MONITOR));
    assert!(says(MONITOR, SIZE), "and in a small window that is what the listener can do about it");
}
