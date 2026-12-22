//! The Settings sheet and this computer in Devices, clicked through over the
//! made-up session.

use super::{FRAME, close, log, open, rect, settle, tap};
use rune::{Key, KeyEvent, Mods, Runtime};
use tint_ui::app::{Intent, MIN_SIZE, SIZE, TOOLBAR, Tint};
use tint_ui::backdrop::Backdrop;
use tint_ui::faces::Face;
use tint_ui::model::{Account, Link, Secret, Stage};
use tint_ui::navigation::Route;
use tint_ui::preferences::Section;
use tint_ui::settings::{CoverShape, Curve, Language, Preset, Size, Style};
use tint_ui::transport::Command;

const COMMAND: Mods = Mods::CMD;

fn key(runtime: &mut Runtime<Tint>, key: Key, mods: Mods) {
    runtime.key(KeyEvent { key, mods });
    runtime.frame(FRAME);
}

fn type_in(runtime: &mut Runtime<Tint>, field: &str, text: &str) {
    tap(runtime, field);
    for letter in text.chars() {
        key(runtime, Key::Text(letter.to_string()), Mods::default());
    }
}

fn section(runtime: &Runtime<Tint>) -> Option<Section> {
    runtime.state.preferences.open
}

#[test]
fn settings_open_from_the_toolbar_and_the_comma_and_close_every_way_there_is() {
    let mut runtime = open(SIZE, 1.0);
    // It takes the place of whatever popover was open.
    tap(&mut runtime, "tool-queue");
    tap(&mut runtime, "tool-settings");
    assert_eq!((section(&runtime), runtime.state.toolbar.is_open()), (Some(Section::Visualizer), false));
    tap(&mut runtime, "settings-close");
    assert!(runtime.find("settings").is_none());
    key(&mut runtime, Key::Command(','), COMMAND);
    tap(&mut runtime, "settings-about");
    key(&mut runtime, Key::Escape, Mods::default());
    assert_eq!(section(&runtime), None);
    // It opens again where it was left.
    key(&mut runtime, Key::Command(','), COMMAND);
    assert_eq!(section(&runtime), Some(Section::About));
    key(&mut runtime, Key::Command(','), COMMAND);
    assert_eq!(section(&runtime), None);
    // A press beside it closes it and presses nothing else.
    tap(&mut runtime, "tool-settings");
    log(&mut runtime);
    tap(&mut runtime, "playlist-3");
    assert_eq!((section(&runtime), runtime.state.nav.current()), (None, &Route::Home));
    assert_eq!(log(&mut runtime), []);
}

#[test]
fn the_window_behind_settings_hears_no_key_but_the_musics() {
    let mut runtime = open(SIZE, 1.0);
    tap(&mut runtime, "playlist-3");
    tap(&mut runtime, "tool-settings");
    log(&mut runtime);
    key(&mut runtime, Key::Command('['), COMMAND);
    key(&mut runtime, Key::Command('2'), COMMAND);
    assert_eq!(log(&mut runtime), []);
    assert_eq!(runtime.state.nav.current(), &Route::Playlist("3".into()));
    key(&mut runtime, Key::Text(" ".into()), Mods::default());
    assert_eq!(log(&mut runtime), [Intent::Transport(Command::TogglePlayPause)]);
}

#[test]
fn every_section_fits_the_sheet_at_every_size() {
    // The last control of each section's widest rows.
    let ends: [(Section, &[&str]); 6] = [
        (Section::Visualizer, &["show-visualizer", "pick-20-1", "pick-21-2", "sensitivity", "pick-22-1", "cover-motion"]),
        (Section::Background, &["pick-beams", "preset-rainy", "reactivity", "strobe"]),
        (Section::Playback, &["plays-here", "engine-look", "soloist-dashboard", "soloist-key-save", "band-9", "curve-smallspeakers"]),
        (Section::Appearance, &["pick-23-2", "face-modern", "face-wide", "glass", "pick-24-2", "accent-amber"]),
        (Section::Account, &["account-leave", "redirect-copy", "client-dashboard"]),
        (Section::About, &["about-soloist"]),
    ];
    use Language::{English, Ukrainian};
    for (size, language) in [(MIN_SIZE, English), (MIN_SIZE, Ukrainian), (SIZE, English), (SIZE, Ukrainian)] {
        for interface in Size::ALL {
            let mut runtime = open(size, 1.0);
            runtime.update(|app, _| (app.settings.size, app.settings.language) = (*interface, language));
            for (section, keys) in ends {
                runtime.update(|app, tx| app.open_settings(Some(section), tx));
                settle(&mut runtime);
                let [left, top, width, height] = rect(&runtime, "settings");
                // The window's own buttons stand in the toolbar, and are drawn over the sheet too.
                let strip = interface.scale().px(TOOLBAR);
                assert!(left >= 0.0 && top >= strip && left + width <= size.0 && top + height <= size.1, "{interface:?} at {size:?}");
                let within = |runtime: &Runtime<Tint>, key: &str| {
                    let ([x, _, w, _], _) = runtime.presented(key).unwrap_or_else(|| panic!("{section:?} has no {key}"));
                    assert!(x >= left && x + w <= left + width, "{language:?}, {interface:?} at {size:?}: {key} runs from {x} to {}, past {}", x + w, left + width);
                };
                for key in keys {
                    within(&runtime, key);
                }
                if section == Section::Account {
                    // With nobody signed in the same row offers the way in.
                    runtime.update(|app, _| app.library.account = Some(Account::SignedOut(None)));
                    settle(&mut runtime);
                    within(&runtime, "account-connect");
                    runtime.update(|app, _| app.library.account = Some(Account::Connected));
                }
            }
        }
    }
}

#[test]
fn a_setting_takes_effect_at_once() {
    let mut runtime = open(SIZE, 1.0);
    tap(&mut runtime, "tool-settings");
    tap(&mut runtime, "show-visualizer");
    assert!(!runtime.state.settings.visualizer.shown);
    // Nothing to shape while there is no visualizer.
    tap(&mut runtime, "pick-20-0");
    assert_eq!(runtime.state.settings.visualizer.style, Style::Circular);
    tap(&mut runtime, "show-visualizer");
    tap(&mut runtime, "pick-20-0");
    assert_eq!(runtime.state.settings.visualizer.style, Style::Normal);
    tap(&mut runtime, "pick-22-1");
    assert_eq!(runtime.state.settings.cover, CoverShape::Card);

    tap(&mut runtime, "settings-background");
    tap(&mut runtime, "pick-fluid");
    assert_eq!(runtime.state.settings.background.now.kind, Backdrop::Fluid);
    assert_eq!(runtime.state.settings.background.preset, Preset::Custom);
    tap(&mut runtime, "preset-club");
    assert_eq!(runtime.state.settings.background.preset, Preset::Club);

    // The glass changes under the hand, and so does the number beside it.
    tap(&mut runtime, "settings-appearance");
    settle(&mut runtime);
    let [x, y, w, h] = rect(&runtime, "glass");
    runtime.pointer_down(x + w * 0.3, y + h / 2.0);
    runtime.pointer_move(x + w * 0.9, y + h / 2.0);
    runtime.frame(FRAME);
    let held = runtime.state.settings.glass;
    assert!(held > 0.8, "{held}");
    assert!(close(rect(&runtime, "glass-ball")[0] + rect(&runtime, "glass-ball")[2] / 2.0, x + w * 0.9));
    runtime.pointer_up(x + w * 0.9, y + h / 2.0);
    runtime.frame(FRAME);
    assert_eq!(runtime.state.settings.glass, held);
    for &face in Face::ALL {
        tap(&mut runtime, &format!("face-{}", face.label().to_lowercase()));
        assert_eq!(runtime.state.settings.face, face);
    }
    tap(&mut runtime, "pick-23-2");
    assert_eq!(runtime.state.settings.size, Size::Large);
}

#[test]
fn a_band_is_drawn_by_hand_and_a_curve_sets_them_all() {
    let mut runtime = open(SIZE, 1.0);
    runtime.update(|app, tx| {
        app.settings.equalizer.on = true;
        app.open_settings(Some(Section::Playback), tx);
    });
    settle(&mut runtime);
    runtime.update(|_, tx| tx.scroll_center("band-0"));
    settle(&mut runtime);
    let [x, y, w, h] = rect(&runtime, "band-0");
    runtime.pointer_down(x + w / 2.0, y + 2.0);
    runtime.pointer_up(x + w / 2.0, y + 2.0);
    runtime.frame(FRAME);
    assert_eq!(runtime.state.settings.equalizer.gains[0], 12.0);
    // The middle is flat, and close to it counts.
    runtime.pointer_down(x + w / 2.0, y + h / 2.0 + 2.0);
    runtime.pointer_up(x + w / 2.0, y + h / 2.0 + 2.0);
    runtime.frame(FRAME);
    assert_eq!(runtime.state.settings.equalizer.gains[0], 0.0);
    tap(&mut runtime, "curve-vocal");
    assert_eq!(runtime.state.settings.equalizer.curve(), Some(Curve::Vocal));
}

#[test]
fn a_soloist_key_is_handed_over_once_and_never_left_in_the_field() {
    let mut runtime = open(SIZE, 1.0);
    runtime.update(|app, tx| app.open_settings(Some(Section::Playback), tx));
    runtime.frame(FRAME);
    // Opening the section looks for Soloist by itself.
    assert!(log(&mut runtime).contains(&Intent::FindEngine));
    tap(&mut runtime, "soloist-key-save");
    assert_eq!(log(&mut runtime), [], "there is no key to save yet");
    type_in(&mut runtime, "soloist-key", "made-up");
    assert_eq!(runtime.state.preferences_key(), "made-up");
    tap(&mut runtime, "soloist-key-save");
    assert_eq!(log(&mut runtime), [Intent::SoloistKey(Some(Secret("made-up".into())))]);
    assert_eq!(runtime.state.preferences_key(), "");
    // One that was typed and not used goes when the sheet does.
    type_in(&mut runtime, "soloist-key", "half");
    tap(&mut runtime, "settings-close");
    tap(&mut runtime, "tool-settings");
    assert_eq!(runtime.state.preferences_key(), "");
}

#[test]
fn only_a_client_id_can_be_used_as_one() {
    let mut runtime = open(SIZE, 1.0);
    runtime.update(|app, tx| app.open_settings(Some(Section::Account), tx));
    runtime.frame(FRAME);
    log(&mut runtime);
    type_in(&mut runtime, "client-id", "not an ID");
    tap(&mut runtime, "client-id-use");
    key(&mut runtime, Key::Enter, Mods::default());
    assert_eq!(log(&mut runtime), []);
    tap(&mut runtime, "settings-close");
    runtime.update(|app, tx| app.open_settings(Some(Section::Account), tx));
    runtime.frame(FRAME);
    let id = "fedcba9876543210fedcba9876543210";
    type_in(&mut runtime, "client-id", id);
    tap(&mut runtime, "client-id-use");
    assert_eq!(log(&mut runtime), [Intent::ClientId(Some(id.into()))]);
    tap(&mut runtime, "client-dashboard");
    assert_eq!(log(&mut runtime), [Intent::Open(Link::SpotifyDashboard)]);
}

#[test]
fn a_hidden_artist_leaves_home_and_can_be_shown_again() {
    let mut runtime = open(SIZE, 1.0);
    let shown = |runtime: &Runtime<Tint>| runtime.state.library.home.ready().unwrap().shelves[0].cards.len();
    let all = shown(&runtime);
    runtime.update(|app, tx| {
        app.send(tx, Intent::HideArtist { uri: "spotify:artist:1".into(), hidden: true });
        app.open_settings(Some(Section::Appearance), tx);
    });
    runtime.frame(FRAME);
    assert_eq!((shown(&runtime), runtime.state.library.hidden.len()), (all - 1, 1));
    tap(&mut runtime, "show-spotify:artist:1");
    assert_eq!((shown(&runtime), runtime.state.library.hidden.len()), (all, 0));
}

#[test]
fn this_computer_is_offered_in_devices_until_it_plays() {
    let mut runtime = open(SIZE, 1.0);
    tap(&mut runtime, "tool-devices");
    log(&mut runtime);
    let press = |runtime: &mut Runtime<Tint>, stage: Stage| {
        runtime.update(|app, _| app.engine.stage = stage);
        runtime.frame(FRAME);
        tap(runtime, "play-here");
        log(runtime)
    };
    assert_eq!(press(&mut runtime, Stage::Off), [Intent::PlayHere(true)]);
    assert_eq!(press(&mut runtime, Stage::Starting), [Intent::PlayHere(false)]);
    assert_eq!(press(&mut runtime, Stage::Pairing("Tint".into())), [Intent::PlayHere(false)]);
    assert_eq!(press(&mut runtime, Stage::Failed("Made up".into())), [Intent::Reconnect]);
    // It is there while Spotify's own list is still on its way.
    runtime.update(|app, _| {
        (app.engine.stage, app.connect.loading) = (Stage::Off, true);
        app.connect.devices.clear();
    });
    runtime.frame(FRAME);
    assert!(runtime.find("connect-loading").is_some() && runtime.find("play-here").is_some());
    // Playing, it is one of the listed devices, and can be let go of.
    runtime.update(|app, _| (app.engine.stage, app.connect.loading) = (Stage::Ready, false));
    runtime.frame(FRAME);
    assert!(runtime.find("play-here").is_none());
    tap(&mut runtime, "stop-here");
    assert_eq!(log(&mut runtime), [Intent::PlayHere(false)]);
    // What is missing is set up in Settings.
    press(&mut runtime, Stage::NoKey);
    assert_eq!((section(&runtime), runtime.state.toolbar.open), (Some(Section::Playback), None));
}
