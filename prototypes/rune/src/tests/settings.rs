//! The Settings sheet and this computer in Devices, clicked through over the
//! made-up session.

use super::{FRAME, centre, close, log, open, press, rect, run, settle, tap, turn};
use rune::{Key, Mods, Runtime};
use tint_ui::app::{Intent, MIN_SIZE, SIZE, TOOLBAR, Tint};
use tint_ui::backdrop::Backdrop;
use tint_ui::faces::Face;
use tint_ui::model::{Account, Artwork, Link, Secret, Stage};
use tint_ui::navigation::Route;
use tint_ui::preferences::Section;
use tint_ui::settings::{Behind, CoverShape, Heading, Language, Playhead, Pointer, Preset, Size, Style};
use tint_ui::transport::Command;

fn type_in(runtime: &mut Runtime<Tint>, field: &str, text: &str) {
    tap(runtime, field);
    for letter in text.chars() {
        press(runtime, Key::Text(letter.to_string()), Mods::default());
    }
}

fn section(runtime: &Runtime<Tint>) -> Option<Section> {
    runtime.state.preferences.open
}

#[test]
fn feedback_copy_keeps_its_width_and_only_the_latest_deadline() {
    let mut runtime = open(SIZE, 1.0);
    turn(&mut runtime, "tool-settings");
    turn(&mut runtime, "settings-account");
    let before = rect(&runtime, "redirect-copy");
    let clipboard = rune::clipboard::memory();
    runtime.use_clipboard(&clipboard);
    tap(&mut runtime, "redirect-copy");
    assert_eq!(clipboard.text().as_deref(), Some(&runtime.state.developer.redirect));
    runtime.frame(0.04);
    let strength = runtime.presented("redirect-copied").unwrap().1;
    assert!(strength > 0.0 && strength < 1.0);
    run(&mut runtime, 1.0);
    assert!(runtime.find("redirect-copied").is_some());
    assert_eq!(rect(&runtime, "redirect-copy"), before);
    tap(&mut runtime, "redirect-copy");
    run(&mut runtime, 0.8);
    assert!(runtime.find("redirect-copied").is_some());
    run(&mut runtime, 0.9);
    assert!(runtime.find("redirect-copied").is_none());
    tap(&mut runtime, "redirect-copy");
    turn(&mut runtime, "settings-about");
    turn(&mut runtime, "settings-account");
    assert!(runtime.find("redirect-copied").is_none());
}

#[test]
fn feedback_accent_moves_only_the_ring_between_fixed_colours() {
    let mut runtime = open(SIZE, 1.0);
    runtime.update(|app, _| app.settings.accent_from_cover = true);
    turn(&mut runtime, "tool-settings");
    turn(&mut runtime, "settings-appearance");
    let ring = "accent-ring";
    let first = centre(&runtime, "accent-green");
    let last = centre(&runtime, "accent-amber");
    assert!(runtime.find(ring).is_none());
    tap(&mut runtime, "accent-green");
    assert!(close(centre(&runtime, ring), first));
    settle(&mut runtime);
    tap(&mut runtime, "accent-amber");
    runtime.frame(0.05);
    let middle = centre(&runtime, ring);
    assert!(first < middle && middle < last);
    assert!(close(centre(&runtime, "accent-amber"), last));
    settle(&mut runtime);
    assert!(close(centre(&runtime, ring), last));
    runtime.update(|_, tx| tx.focus("accent-green", true));
    runtime.frame(FRAME);
    press(&mut runtime, Key::Enter, Mods::NONE);
    assert!(close(centre(&runtime, ring), first));
    runtime.update(|app, _| app.settings.reduce_motion = true);
    settle(&mut runtime);
    tap(&mut runtime, "accent-amber");
    assert!(close(centre(&runtime, ring), last));
}

#[test]
fn settings_move_one_highlight_but_never_the_tabs() {
    for equalizer in [false, true] {
        let mut runtime = open(MIN_SIZE, 1.0);
        runtime.update(move |app, _| {
            app.engine.equalizer = equalizer;
            app.settings.size = Size::Large;
        });
        settle(&mut runtime);
        tap(&mut runtime, "tool-settings");
        settle(&mut runtime);
        let marker = "settings-selection";
        let start = rect(&runtime, "settings-visualizer");
        let end = rect(&runtime, "settings-appearance");
        assert_eq!(rect(&runtime, marker), start);
        tap(&mut runtime, "settings-appearance");
        runtime.frame(0.05);
        let top = rect(&runtime, marker)[1];
        assert!(start[1] < top && top < end[1]);
        assert_eq!(rect(&runtime, "settings-appearance"), end);
        settle(&mut runtime);
        assert_eq!(rect(&runtime, marker), end);
        runtime.update(|_, tx| tx.focus("settings-visualizer", true));
        runtime.frame(FRAME);
        press(&mut runtime, Key::Enter, Mods::NONE);
        assert_eq!(rect(&runtime, marker), start);
        runtime.update(|app, _| app.settings.reduce_motion = true);
        settle(&mut runtime);
        tap(&mut runtime, "settings-appearance");
        assert_eq!(rect(&runtime, marker), end);
    }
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
    press(&mut runtime, Key::Command(','), Mods::CMD);
    tap(&mut runtime, "settings-about");
    press(&mut runtime, Key::Escape, Mods::default());
    assert_eq!(section(&runtime), None);
    // It opens again where it was left.
    press(&mut runtime, Key::Command(','), Mods::CMD);
    assert_eq!(section(&runtime), Some(Section::About));
    press(&mut runtime, Key::Command(','), Mods::CMD);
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
    press(&mut runtime, Key::Command('['), Mods::CMD);
    press(&mut runtime, Key::Command('2'), Mods::CMD);
    assert_eq!(log(&mut runtime), []);
    assert_eq!(runtime.state.nav.current(), &Route::Playlist("3".into()));
    press(&mut runtime, Key::Text(" ".into()), Mods::default());
    assert_eq!(log(&mut runtime), [Intent::Transport(Command::TogglePlayPause)]);
}

#[test]
fn every_section_fits_the_sheet_at_every_size() {
    // The last control of each section's widest rows.
    let ends: [(Section, &[&str]); 8] = [
        (
            Section::Visualizer,
            &["settings-unheard-open", "show-visualizer", "pick-20-1", "pick-21-2", "sensitivity", "playhead-string", "playhead-mercury", "pick-22-1", "cover-motion"],
        ),
        (Section::Background, &["settings-unheard-open", "pick-beams", "preset-rainy", "reactivity", "strobe"]),
        (Section::Behind, &["behind-stage", "behind-prism", "behind-record", "behind-lands", "behind-knob-2", "behind-light", "behind-reset"]),
        (Section::Playback, &["plays-here", "engine-look", "soloist-dashboard", "soloist-key-save"]),
        (Section::Equalizer, &["equalizer-on", "equalizer-reset", "band-11", "equalizer-effect", "equalizer-view"]),
        (Section::Appearance, &["pick-23-0", "pick-23-5", "face-modern", "face-wide", "glass", "second-monitor", "pointer-tiles", "pointer-stats", "pick-24-2", "youtube-original", "accent-amber"]),
        (Section::Account, &["account-leave", "redirect-copy", "client-dashboard"]),
        (Section::About, &["about-soloist"]),
    ];
    use Language::{English, Ukrainian};
    for (size, language) in [(MIN_SIZE, English), (MIN_SIZE, Ukrainian), (SIZE, English), (SIZE, Ukrainian)] {
        for interface in Size::ALL {
            let mut runtime = open(size, 1.0);
            runtime.update(|app, _| {
                (app.settings.size, app.settings.language) = (*interface, language);
                app.engine.unheard = true;
            });
            for (section, keys) in ends {
                runtime.update(|app, tx| app.open_settings(Some(section), tx));
                settle(&mut runtime);
                let [left, top, width, height] = rect(&runtime, "settings");
                // The window's own buttons stand in the toolbar, and are drawn over the sheet too.
                let strip = runtime.state.scale().px(TOOLBAR);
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
    assert_eq!(runtime.state.settings.playhead, Playhead::Dots);
    for &design in Playhead::ALL.iter().rev() {
        tap(&mut runtime, &format!("playhead-{}", design.label().to_lowercase()));
        assert_eq!(runtime.state.settings.playhead, design);
    }
    tap(&mut runtime, "show-visualizer");
    tap(&mut runtime, "pick-20-0");
    assert_eq!(runtime.state.settings.visualizer.style, Style::Normal);
    // The visualizer's strip is the playhead now, whatever is chosen.
    tap(&mut runtime, "playhead-sand");
    assert_eq!(runtime.state.settings.playhead, Playhead::Dots);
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
    // It says how motion goes on, and there is none to go on.
    tap(&mut runtime, "settings-reduce-motion");
    tap(&mut runtime, "second-monitor");
    assert!(runtime.state.settings.reduce_motion && !runtime.state.settings.second_monitor);
    tap(&mut runtime, "settings-reduce-motion");
    tap(&mut runtime, "second-monitor");
    assert!(!runtime.state.settings.reduce_motion && runtime.state.settings.second_monitor);
    // What answers the pointer goes off one by one, and all of it while motion is.
    let answers = |runtime: &Runtime<Tint>| {
        let Pointer { tiles, songs, sidebar, covers, ring, stats } = runtime.state.settings.pointer;
        [tiles, songs, sidebar, covers, ring, stats]
    };
    let switches = ["tiles", "songs", "sidebar", "covers", "ring", "stats"].map(|name| format!("pointer-{name}"));
    let show = |runtime: &mut Runtime<Tint>, key: &str| {
        let key = key.to_owned();
        runtime.update(move |_, tx| tx.scroll_into_view(key.as_str()));
        settle(runtime);
    };
    // The card has no ring round it, and there is none to turn off.
    show(&mut runtime, "pointer-ring");
    tap(&mut runtime, "pointer-ring");
    assert_eq!(answers(&runtime), [true; 6]);
    runtime.update(|app, _| app.settings.cover = CoverShape::Disc);
    for (at, switch) in switches.iter().enumerate() {
        show(&mut runtime, switch);
        tap(&mut runtime, switch);
        assert_eq!(answers(&runtime), std::array::from_fn(|other| other > at), "{switch}");
    }
    runtime.update(|app, _| app.settings.reduce_motion = true);
    settle(&mut runtime);
    tap(&mut runtime, "pointer-stats");
    assert_eq!(answers(&runtime), [false; 6]);
    runtime.update(|app, _| app.settings.reduce_motion = false);
    show(&mut runtime, "pick-23-0");
    for (at, &size) in Size::ALL.iter().enumerate() {
        tap(&mut runtime, &format!("pick-23-{at}"));
        assert_eq!(runtime.state.settings.size, size);
    }
}

#[test]
fn what_is_behind_an_album_is_chosen_tried_and_set_on_one_page() {
    let mut runtime = open(SIZE, 1.0);
    runtime.update(|app, tx| app.open_settings(Some(Section::Behind), tx));
    settle(&mut runtime);
    assert_eq!(runtime.state.settings.heading, Heading::default());
    for &behind in Behind::ALL {
        tap(&mut runtime, &format!("behind-{}", behind.label().to_lowercase()));
        settle(&mut runtime);
        assert_eq!(runtime.state.settings.heading.behind, behind);
        assert!(runtime.find("behind-stage").is_some() && runtime.find("behind-knob-2").is_some());
    }
    // The cover fills the glass there, and is asked for as large as that is, whatever the interface's size.
    runtime.update(|app, _| (app.settings.size, app.settings.heading.behind) = (Size::ALL[0], Behind::Blocks));
    settle(&mut runtime);
    runtime.state.art.take_wanted();
    runtime.update(|app, _| app.art = Artwork::default());
    runtime.frame(FRAME);
    let ([_, _, across, _], wanted) = (rect(&runtime, "behind-stage"), runtime.state.art.take_wanted());
    let cover = runtime.state.player.track.as_ref().and_then(|track| track.art.clone()).expect("a cover");
    let side = wanted.iter().filter(|(art, _)| *art == cover).map(|(_, side)| *side).max();
    assert_eq!(side, Some(across.ceil() as u32), "of {wanted:?}");
    runtime.update(|app, _| app.settings.size = Size::default());
    tap(&mut runtime, "behind-koi");
    settle(&mut runtime);
    let stands = rect(&runtime, "behind-stage");
    // Down to the last of them, while what they are tried on stays.
    let [x, y, w, h] = rect(&runtime, "settings");
    runtime.wheel(x + w * 0.7, y + h * 0.8, -2000.0);
    settle(&mut runtime);
    assert_eq!(rect(&runtime, "behind-stage"), stands);
    for knob in ["behind-knob-0", "behind-ribs", "behind-light"] {
        let [x, y, w, h] = rect(&runtime, knob);
        runtime.pointer_down(x + w * 0.5, y + h / 2.0);
        runtime.pointer_up(x + w * 0.9, y + h / 2.0);
        runtime.frame(FRAME);
    }
    let set = runtime.state.settings.heading;
    assert!(set.knobs()[0] > 1.2 && set.ribs > 1.4 && set.light > 1.2, "{set:?}");
    assert_eq!(set.knobs_of(Behind::Wave), [1.0; 3], "another one's knobs were turned");
    tap(&mut runtime, "behind-lands");
    tap(&mut runtime, "behind-reset");
    let set = runtime.state.settings.heading;
    assert!(set.is_as_designed() && !set.lands && set.behind == Behind::Koi, "{set:?}");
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
    press(&mut runtime, Key::Enter, Mods::default());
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

/// Ridge, Sand and the backgrounds show what Tint hears, and a Mac asks its owner once whether it may. Who said no then
/// sees nothing move, and is told of it wherever one of them is chosen, and taken to where it is allowed.
#[test]
fn who_doesnt_let_tint_hear_the_music_is_told_where_what_moves_with_it_is_chosen() {
    let mut runtime = open((SIZE.0, MIN_SIZE.1), 1.0);
    runtime.update(|app, tx| app.open_settings(Some(Section::Visualizer), tx));
    settle(&mut runtime);
    assert!(runtime.presented("settings-unheard").is_none(), "it says so while Tint hears everything");
    runtime.update(|app, tx| {
        app.engine.unheard = true;
        // All the way down to the designs, in a window that is too low for them and what is over them.
        tx.scroll_into_view("playhead-ridge");
    });
    settle(&mut runtime);
    tap(&mut runtime, "playhead-ridge");
    assert_eq!(runtime.state.settings.playhead, Playhead::Ridge);
    // Under the page's head and over the designs, which is where it is seen.
    let [head, notice, tile] = ["settings-close", "settings-unheard", "playhead-ridge"].map(|key| rect(&runtime, key));
    assert!(notice[1] >= head[1] + head[3] && notice[1] + notice[3] <= tile[1], "{notice:?} is out of sight between {head:?} and {tile:?}");
    log(&mut runtime);
    tap(&mut runtime, "settings-unheard-open");
    assert_eq!(log(&mut runtime), [Intent::Open(Link::Hearing)]);
    runtime.update(|app, tx| app.open_settings(Some(Section::Playback), tx));
    settle(&mut runtime);
    assert!(runtime.presented("settings-unheard").is_none(), "nothing on that page moves with the music");
    tap(&mut runtime, "settings-close");
    // The toolbar's choice of a background has it too.
    tap(&mut runtime, "tool-visuals");
    settle(&mut runtime);
    log(&mut runtime);
    tap(&mut runtime, "visuals-unheard-open");
    assert_eq!(log(&mut runtime), [Intent::Open(Link::Hearing)]);
    // It is allowed, and something is heard.
    runtime.update(|app, _| app.engine.unheard = false);
    settle(&mut runtime);
    assert!(runtime.presented("visuals-unheard").is_none());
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
    // It is the last thing in the section.
    let [x, y, w, h] = rect(&runtime, "settings");
    runtime.wheel(x + w * 0.7, y + h / 2.0, -2000.0);
    settle(&mut runtime);
    tap(&mut runtime, "show-spotify:artist:1");
    assert_eq!((shown(&runtime), runtime.state.library.hidden.len()), (all, 0));
}

#[test]
fn this_computer_is_offered_in_devices_until_it_plays() {
    let mut runtime = open(SIZE, 1.0);
    // Whoever has played here before has its key.
    runtime.update(|app, _| app.engine.has_key = true);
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
    // What is missing is set up on a page of its own.
    press(&mut runtime, Stage::NoKey);
    assert!(runtime.find("welcome-key-get").is_some() && runtime.state.toolbar.open.is_none());
}
