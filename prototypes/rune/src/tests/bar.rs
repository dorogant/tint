//! The song's bar is the player folded up: a press on it opens Now Playing, and Back, which says where it
//! leads, folds it up again.

use super::{FRAME, close, log, open, press, rect, settle, tap, to_words, turn};
use rune::{Key, Mods, Runtime};
use tint_ui::app::{Intent, MIN_SIZE, SIZE, State, Tint};
use tint_ui::model::Loadable;
use tint_ui::navigation::{Route, Surface};
use tint_ui::settings::Size;
use tint_ui::transport::Command;

/// What on the bar has a press of its own, and round it a little room where a press that just missed it does nothing.
const CONTROLS: [&str; 11] = ["shuffle", "previous", "play", "next", "repeat", "like", "bar-lyrics", "tool-queue", "tool-devices", "mute", "volume"];
/// What lights by itself too, with no such room.
const NAMES: [&str; 2] = ["bar-title", "bar-artist-0"];

fn click(runtime: &mut Runtime<Tint>, x: f32, y: f32) {
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.frame(FRAME);
}

fn frames(runtime: &mut Runtime<Tint>, count: usize) {
    for _ in 0..count {
        runtime.frame(FRAME);
    }
}

/// How far `x`, `y` is from the nearest of `places`, across or down. Nothing on one.
fn off(places: &[[f32; 4]], x: f32, y: f32) -> f32 {
    places.iter().map(|[left, top, wide, tall]| (left - x).max(x - left - wide).max(top - y).max(y - top - tall).max(0.0)).fold(f32::MAX, f32::min)
}

/// The times stand at the ends of the playhead: all of its line is its own.
fn playhead(runtime: &Runtime<Tint>) -> [f32; 4] {
    let ([_, y, _, h], [left, ..], [like, _, wide, _]) = (rect(runtime, "progress"), rect(runtime, "bar-title"), rect(runtime, "like"));
    [left, y, like + wide - left, h]
}

#[test]
fn a_press_on_the_bar_that_is_on_nothing_else_opens_the_player() {
    for (size, words) in [(MIN_SIZE, false), (SIZE, false), (SIZE, true)] {
        let mut runtime = open(size, 1.0);
        // No page then has to be waited for.
        runtime.update(move |app, _| {
            app.settings.reduce_motion = true;
            app.nav.show(if words { Surface::Lyrics } else { Surface::Library });
        });
        settle(&mut runtime);
        let from = runtime.state.nav.surface();
        let [left, top, wide, tall] = rect(&runtime, "bar");
        let mut own: Vec<_> = CONTROLS.iter().map(|key| rect(&runtime, key)).collect();
        own.push(playhead(&runtime));
        let others: Vec<_> = NAMES.iter().chain(&["open-player", "bar-open"]).map(|key| rect(&runtime, key)).collect();
        // Points all over it, and the ones right beside a control.
        let across = |y: f32| (0..).map(move |step| (left + 6.0 + step as f32 * 41.0, y)).take_while(|(x, _)| *x < left + wide);
        let mut points: Vec<(f32, f32)> = [top + 5.0, top + tall * 0.5, top + tall - 5.0].into_iter().flat_map(across).collect();
        for [x, y, w, h] in &own {
            let (middle, half) = ((x + w / 2.0, y + h / 2.0), (w / 2.0 + 2.5, h / 2.0 + 2.5));
            points.extend([(-half.0, 0.0), (half.0, 0.0), (0.0, -half.1), (0.0, half.1)].map(|(dx, dy)| (middle.0 + dx, middle.1 + dy)));
        }
        log(&mut runtime);
        let (mut opened, mut missed) = (0, 0);
        for (x, y) in points {
            let near = off(&own, x, y);
            if near == 0.0 || off(&others, x, y) == 0.0 {
                continue;
            }
            click(&mut runtime, x, y);
            let opens = runtime.state.nav.surface() == Surface::NowPlaying;
            assert!(opens || near < 16.0, "{size:?} from {from:?}: nothing happens at {x}, {y}, {near} from the nearest control");
            assert!(!opens || near > 3.0, "{size:?} from {from:?}: it opens at {x}, {y}, {near} from a control");
            if opens {
                opened += 1;
                tap(&mut runtime, "back");
            } else {
                missed += 1;
            }
            assert_eq!(runtime.state.nav.surface(), from, "{x}, {y}");
        }
        assert!(opened > 20 && missed > 25, "{size:?} from {from:?}: {opened} presses opened it, {missed} did nothing");
        assert_eq!(log(&mut runtime), [], "{size:?} from {from:?}: a press beside a control was taken for it");
    }
}

/// Places on the bar that open the player, each of which has something else there once it is open: the cover,
/// the mark at its end, and two where nothing is on the bar.
fn doors(runtime: &Runtime<Tint>, size: (f32, f32)) -> [(f32, f32); 4] {
    let [left, top, _, tall] = rect(runtime, "bar");
    let middle = |key: &str| {
        let [x, y, w, h] = rect(runtime, key);
        (x + w / 2.0, y + h / 2.0)
    };
    [middle("open-player"), middle("bar-open"), (left + 5.0, top + tall / 2.0), (size.0 / 2.0, top + 4.0)]
}

/// Where the bar was the player has its controls. The second click of two, which is a habit, skipped the song, and one
/// on the mark at the bar's end turned the volume all the way up.
#[test]
fn a_second_click_does_nothing_to_the_player_that_has_opened() {
    for size in [MIN_SIZE, SIZE] {
        for later in [1, 6, 18, 33, 60, 200] {
            for spot in 0..4 {
                let mut runtime = open(size, 1.0);
                settle(&mut runtime);
                let (x, y) = doors(&runtime, size)[spot];
                let before = (runtime.state.player.clock.position_ms, runtime.state.player.volume, runtime.state.settings.clone());
                log(&mut runtime);
                click(&mut runtime, x, y);
                assert_eq!(runtime.state.nav.surface(), Surface::NowPlaying, "{size:?}: {x}, {y}");
                frames(&mut runtime, later - 1);
                // A hand is never quite still.
                click(&mut runtime, x + 3.0, y - 2.0);
                frames(&mut runtime, 40);
                let after = (runtime.state.player.clock.position_ms, runtime.state.player.volume, runtime.state.settings.clone());
                assert!(before == after && log(&mut runtime).is_empty(), "{size:?}: a click at {x}, {y} after {later} frames");
                assert_eq!((runtime.state.nav.surface(), runtime.state.toolbar.is_open()), (Surface::NowPlaying, false), "{size:?}: {x}, {y}");
            }
        }
    }
}

/// A hint came up for the button that happened to be there now, and stayed while one leaned back to look.
#[test]
fn a_pointer_that_stays_where_it_opened_the_player_points_at_nothing_until_it_moves() {
    for size in [MIN_SIZE, SIZE] {
        for spot in 0..4 {
            let mut runtime = open(size, 1.0);
            settle(&mut runtime);
            let (x, y) = doors(&runtime, size)[spot];
            runtime.pointer_move(x, y);
            click(&mut runtime, x, y);
            for frame in 0..180 {
                assert_eq!(runtime.help_tooltip(), None, "{size:?}: a hint at {x}, {y} after {frame} frames");
                runtime.frame(FRAME);
            }
            assert!(runtime.find("bar-rest").is_some());
            // On the volume, whether it got there from elsewhere or was there all along.
            let [left, top, wide, tall] = rect(&runtime, "volume");
            runtime.pointer_move(left + wide / 2.0, top + tall / 2.0);
            frames(&mut runtime, 90);
            assert!(runtime.find("bar-rest").is_none(), "{size:?}: it is still kept from what is at {x}, {y}");
            assert_eq!(runtime.help_tooltip().map(|(says, _)| says), Some("Volume"), "{size:?}");
        }
    }
}

/// All the rest of the player can be used at once, and nothing is left behind where the bar was pressed.
#[test]
fn only_the_place_where_the_bar_was_pressed_waits_for_the_pointer() {
    let mut runtime = open(SIZE, 1.0);
    settle(&mut runtime);
    let (x, y) = doors(&runtime, SIZE)[1];
    click(&mut runtime, x, y);
    frames(&mut runtime, 12);
    log(&mut runtime);
    tap(&mut runtime, "play");
    assert_eq!(log(&mut runtime), [Intent::Transport(Command::TogglePlayPause)]);
    // The pointer was gone before the player was there.
    let mut runtime = open(SIZE, 1.0);
    settle(&mut runtime);
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.pointer_move(SIZE.0 / 2.0, 200.0);
    frames(&mut runtime, 40);
    assert!(runtime.state.nav.surface() == Surface::NowPlaying && runtime.find("bar-rest").is_none());
    // Nor is it there again when the player is opened by a key.
    for way in [Key::Escape, Key::Up] {
        press(&mut runtime, way, Mods::NONE);
        frames(&mut runtime, 3);
        assert!(runtime.find("bar-rest").is_none());
    }
    assert_eq!(runtime.state.nav.surface(), Surface::NowPlaying);
}

/// What has the keyboard, and whether that is to be seen.
fn focused(runtime: &mut Runtime<Tint>) -> (Option<String>, bool) {
    let mut there = (None, false);
    runtime.update(|_, tx| there = (tx.focused().map(str::to_owned), tx.focus_visible()));
    there
}

/// The bar went with the button that had the keyboard, and the keyboard went on to Settings.
#[test]
fn the_cover_and_the_mark_at_the_end_open_it_for_the_keyboard_and_back_folds_it_up_again() {
    for key in ["open-player", "bar-open"] {
        for by in [Key::Enter, Key::Text(" ".into())] {
            let mut runtime = open(SIZE, 1.0);
            settle(&mut runtime);
            runtime.update(move |_, tx| tx.focus(key, true));
            runtime.frame(FRAME);
            log(&mut runtime);
            press(&mut runtime, by.clone(), Mods::NONE);
            assert_eq!(runtime.state.nav.surface(), Surface::NowPlaying, "{key} by {by:?}");
            frames(&mut runtime, 40);
            assert_eq!(focused(&mut runtime), (Some("back".into()), true), "{key} by {by:?}");
            press(&mut runtime, by.clone(), Mods::NONE);
            assert_eq!(runtime.state.nav.surface(), Surface::Library, "{key} by {by:?}");
            frames(&mut runtime, 40);
            assert_eq!(focused(&mut runtime), (Some("bar-open".into()), true), "{key} by {by:?}");
            press(&mut runtime, by.clone(), Mods::NONE);
            assert_eq!((runtime.state.nav.surface(), log(&mut runtime)), (Surface::NowPlaying, vec![]), "{key} by {by:?}");
        }
    }
    // Opened with the mouse nothing has the keyboard, whatever Tab had reached before, and Space is the music's.
    let mut runtime = open(SIZE, 1.0);
    settle(&mut runtime);
    (0..12).for_each(|_| press(&mut runtime, Key::Tab, Mods::NONE));
    assert!(focused(&mut runtime).1);
    log(&mut runtime);
    turn(&mut runtime, "bar-open");
    assert_eq!(focused(&mut runtime), (None, false));
    press(&mut runtime, Key::Text(" ".into()), Mods::NONE);
    assert_eq!(log(&mut runtime), [Intent::Transport(Command::TogglePlayPause)]);
}

/// What the page that comes has as well keeps the keyboard. From anything else it went on to Settings, which the next
/// Return opened.
#[test]
fn a_key_that_turns_the_page_takes_the_keyboard_along() {
    let (up, down, escape) = ((Key::Up, Mods::NONE), (Key::Down, Mods::NONE), (Key::Escape, Mods::NONE));
    let with_command = |key: &str| (Key::Text(key.into()), Mods::CMD);
    let (player, words, back) = (with_command("3"), with_command("4"), with_command("["));
    for (start, there, over, home, after) in [
        ("tile-0", &up, "back", &escape, "bar-open"),
        ("playlist-0", &player, "back", &back, "bar-open"),
        ("bar-lyrics", &up, "back", &down, "bar-open"),
        ("play", &up, "play", &down, "play"),
        ("volume", &player, "volume", &back, "volume"),
        ("tool-visuals", &player, "tool-visuals", &escape, "tool-visuals"),
        ("tile-0", &words, "back", &escape, "bar-lyrics"),
        ("bar-lyrics", &words, "bar-lyrics", &back, "bar-lyrics"),
    ] {
        let mut runtime = open(SIZE, 1.0);
        settle(&mut runtime);
        runtime.update(move |_, tx| tx.focus(start, true));
        runtime.frame(FRAME);
        for (key, expected) in [(there, over), (home, after)] {
            press(&mut runtime, key.0.clone(), key.1);
            frames(&mut runtime, 40);
            assert_eq!(focused(&mut runtime), (Some(expected.into()), true), "from {start}, {key:?}");
        }
        assert_eq!(runtime.state.nav.surface(), Surface::Library, "from {start}");
    }
    // The field for a search has it without showing more than its caret, and is not there over the player.
    let mut runtime = open(SIZE, 1.0);
    settle(&mut runtime);
    turn(&mut runtime, "search");
    assert_eq!(focused(&mut runtime), (Some("search".into()), false));
    press(&mut runtime, player.0, player.1);
    frames(&mut runtime, 40);
    assert_eq!((runtime.state.nav.surface(), focused(&mut runtime)), (Surface::NowPlaying, (None, false)));
}

/// With nothing on, the bar says so and opens all the same.
#[test]
fn the_bar_opens_with_nothing_playing() {
    let mut runtime = open(SIZE, 1.0);
    runtime.update(|app, _| app.player.track = None);
    settle(&mut runtime);
    assert!(runtime.find("open-player").is_none());
    let [x, y, w, h] = rect(&runtime, "bar-idle");
    click(&mut runtime, x + w / 2.0, y + h / 2.0);
    assert_eq!(runtime.state.nav.surface(), Surface::NowPlaying);
    settle(&mut runtime);
    turn(&mut runtime, "back");
    turn(&mut runtime, "bar-open");
    assert_eq!(runtime.state.nav.surface(), Surface::NowPlaying);
}

#[test]
fn the_bar_is_lit_where_a_press_opens_it_and_not_where_it_does_something_else() {
    let mut runtime = open(SIZE, 1.0);
    settle(&mut runtime);
    let lit = |runtime: &Runtime<Tint>| ["bar-light", "bar-open-light"].map(|key| runtime.presented(key).map_or(0.0, |(_, shown)| shown));
    let [left, top, _, tall] = rect(&runtime, "bar");
    runtime.pointer_move(left + 5.0, top + tall / 2.0);
    settle(&mut runtime);
    assert!(lit(&runtime).iter().all(|shown| *shown > 0.95), "over nothing: {:?}", lit(&runtime));
    let [x, y, w, h] = rect(&runtime, "bar-open");
    runtime.pointer_move(x + w / 2.0, y + h / 2.0);
    settle(&mut runtime);
    assert!(lit(&runtime).iter().all(|shown| *shown > 0.95), "over the mark at its end: {:?}", lit(&runtime));
    for key in CONTROLS.iter().chain(&NAMES).chain(&["progress"]) {
        let [x, y, w, h] = rect(&runtime, key);
        runtime.pointer_move(x + w / 2.0, y + h / 2.0);
        settle(&mut runtime);
        assert!(lit(&runtime).iter().all(|shown| *shown < 0.05), "over {key}: {:?}", lit(&runtime));
    }
    runtime.pointer_move(SIZE.0 / 2.0, SIZE.1 / 2.0);
    settle(&mut runtime);
    assert!(lit(&runtime).iter().all(|shown| *shown < 0.05), "over the page: {:?}", lit(&runtime));
}

/// Faded into each other they were two rows of controls at once, one over the other: two coins of Play, and two volumes.
#[test]
fn what_both_the_bar_and_the_player_have_goes_from_one_to_the_other() {
    let both = ["shuffle", "previous", "play", "next", "repeat", "tool-queue", "tool-devices", "mute", "volume"];
    for size in [MIN_SIZE, SIZE, (1920.0, 1080.0)] {
        let mut runtime = open(size, 1.0);
        settle(&mut runtime);
        let places = |runtime: &Runtime<Tint>| {
            both.map(|key| {
                let ([x, y, w, h], shown) = runtime.presented(key).unwrap_or_else(|| panic!("{key} is gone"));
                (x + w / 2.0, y + h / 2.0, shown)
            })
        };
        let folded = places(&runtime);
        for (press, ends) in [("bar-open", None), ("back", Some(folded))] {
            let before = places(&runtime);
            tap(&mut runtime, press);
            let mut seen = vec![before, places(&runtime)];
            for _ in 0..120 {
                runtime.frame(FRAME);
                seen.push(places(&runtime));
            }
            let last = *seen.last().expect("where they are");
            for (index, key) in both.iter().enumerate() {
                let way: Vec<_> = seen.iter().map(|places| places[index]).collect();
                let whole = (last[index].0 - before[index].0).hypot(last[index].1 - before[index].1);
                for (frame, pair) in way.windows(2).enumerate() {
                    let step = (pair[1].0 - pair[0].0).hypot(pair[1].1 - pair[0].1);
                    // A quarter of the way in a sixtieth of a second is a jump. The first is where it was.
                    let most = if frame == 0 { whole * 0.15 } else { whole * 0.25 };
                    assert!(step <= most + 1.0, "{size:?}, {press}: {key} goes {step} of {whole} in frame {frame}");
                    assert!(pair[1].2 > 0.3, "{size:?}, {press}: {key} is hardly there in frame {frame}: {}", pair[1].2);
                }
            }
            if let Some(ends) = ends {
                assert!(last.iter().zip(&ends).all(|(a, b)| close(a.0, b.0) && close(a.1, b.1)), "{size:?}: {last:?} and not {ends:?}");
            }
        }
    }
}

/// A page of the library, and what opens it.
type Page = (&'static str, fn(&mut State));

/// The accessible names of all that is in the window.
fn named(runtime: &Runtime<Tint>) -> Vec<String> {
    runtime.accessibility_tree().nodes.iter().filter_map(|(_, node)| node.label().map(str::to_owned)).collect()
}

#[test]
fn back_says_where_it_leads_from_the_player_and_leads_there() {
    let says = |runtime: &Runtime<Tint>, name: &str| {
        let ([x, _, w, _], shown) = runtime.presented("back-name").expect("where it leads");
        let [left, _, wide, _] = rect(runtime, "back");
        assert!(shown > 0.99 && x >= left && x + w <= left + wide, "{name}: its words are at {x}, {w} wide, on a button at {left}, {wide} wide");
        assert!(named(runtime).contains(&format!("Back to {name}")), "{name}: {:?}", named(runtime));
    };
    let pages: [Page; 7] = [
        ("Home", |app| app.nav.select(Route::Home)),
        ("Liked Songs", |app| app.nav.select(Route::Songs)),
        ("Albums", |app| app.nav.select(Route::Albums)),
        ("Artists", |app| app.nav.select(Route::Artists)),
        ("Stats", |app| app.nav.select(Route::Stats)),
        ("Search", |app| app.nav.select(Route::Search)),
        ("On Repeat", |app| app.nav.select(Route::Playlist("3".into()))),
    ];
    for (name, show) in pages {
        let mut runtime = open(SIZE, 1.0);
        runtime.update(move |app, _| show(app));
        settle(&mut runtime);
        let page = runtime.state.nav.current().clone();
        assert!(runtime.presented("back-name").is_none() && named(&runtime).contains(&"Back".into()), "{name}: in the library it is an arrow");
        turn(&mut runtime, "bar-open");
        settle(&mut runtime);
        says(&runtime, name);
        // The words are opened over the player, and lead back to it first.
        to_words(&mut runtime);
        settle(&mut runtime);
        says(&runtime, "Now Playing");
        turn(&mut runtime, "back");
        assert_eq!(runtime.state.nav.surface(), Surface::NowPlaying);
        settle(&mut runtime);
        says(&runtime, name);
        turn(&mut runtime, "back");
        assert_eq!((runtime.state.nav.surface(), runtime.state.nav.current()), (Surface::Library, &page), "{name}");
        // And the player over the words.
        turn(&mut runtime, "bar-lyrics");
        settle(&mut runtime);
        says(&runtime, name);
        turn(&mut runtime, "bar-open");
        settle(&mut runtime);
        says(&runtime, "Lyrics");
        turn(&mut runtime, "back");
        assert_eq!(runtime.state.nav.surface(), Surface::Lyrics, "{name}");
    }
}

/// A playlist opened from a link has no name until it has loaded, and a name can be longer than the button.
#[test]
fn back_has_a_word_for_a_page_without_a_name_and_cuts_a_long_one() {
    let mut runtime = open(MIN_SIZE, 1.0);
    runtime.update(|app, _| app.nav.select(Route::Playlist("99".into())));
    turn(&mut runtime, "bar-open");
    settle(&mut runtime);
    assert!(named(&runtime).contains(&"Back to Library".into()), "{:?}", named(&runtime));
    let long = "Songs for the Whole of a Very Long Winter and What Came After It";
    runtime.update(|app, _| app.nav.select(Route::Playlist("3".into())));
    settle(&mut runtime);
    runtime.update(move |app, _| {
        app.nav.show(Surface::NowPlaying);
        if let Some(Loadable::Ready(page)) = app.library.collections.get_mut("spotify:playlist:3") {
            page.title = long.into();
        }
    });
    settle(&mut runtime);
    let ([_, _, name, _], [_, _, button, _]) = (rect(&runtime, "back-name"), rect(&runtime, "back"));
    assert!(name <= 220.5 && button < 280.0, "its name is {name} wide, the button {button}");
    // All of it is there to be read out.
    assert!(named(&runtime).contains(&format!("Back to {long}")));
}

/// A panel that hangs from a button of the player had gone on to the bar's, over the page, where the player was folded up
/// by a key. A press outside a panel only closes that.
#[test]
fn a_panel_goes_with_the_player_it_was_opened_in() {
    let mut runtime = open(SIZE, 1.0);
    runtime.set_key_platform(rune::KeyPlatform::Mac);
    for (tool, panel) in [("tool-queue", "connect-panel"), ("tool-devices", "connect-panel"), ("tool-visuals", "visuals-panel"), ("tool-appearance", "appearance-panel")] {
        for way in ["3", "4"] {
            press(&mut runtime, Key::Text(way.into()), Mods::CMD);
            frames(&mut runtime, 40);
            // The page of the words has the bar's.
            tap(&mut runtime, tool);
            frames(&mut runtime, 40);
            assert!(runtime.find(panel).is_some(), "{tool} opened nothing");
            press(&mut runtime, Key::Text("[".into()), Mods::CMD);
            frames(&mut runtime, 40);
            assert_eq!(runtime.state.nav.surface(), Surface::Library, "{tool}");
            assert!(runtime.find(panel).is_none(), "{panel} was left over the page, from ⌘{way}");
        }
    }
}

/// A mix of ten hours: "\u{2212}598:55" ran out of its place at the end of the bar's playhead.
#[test]
fn the_times_of_a_long_mix_have_room_beside_the_playhead() {
    for (surface, size) in [(Surface::Library, Size::Small), (Surface::Library, Size::Huge), (Surface::NowPlaying, Size::Small), (Surface::NowPlaying, Size::Huge)] {
        let mut runtime = open(MIN_SIZE, 1.0);
        runtime.update(move |app, _| {
            app.settings.reduce_motion = true;
            app.settings.size = size;
            app.player.track.as_mut().unwrap().duration_ms = 35_999_000.0;
            app.nav.show(surface);
        });
        settle(&mut runtime);
        let elements = runtime.elements();
        let times: Vec<_> = elements.iter().filter(|element| element.text.as_deref().is_some_and(|text| text.contains("598:"))).collect();
        assert!(!times.is_empty(), "no time on {surface:?}");
        for time in times {
            assert!(time.text_size.unwrap()[0] <= time.rect[2], "{:?} on {surface:?} at {size:?} in {:?}", time.text, time.rect);
        }
    }
}
