//! The bar, Now Playing and Lyrics, clicked through over the made-up session.

use super::*;
use rune::{Cursor, Key, KeyEvent, Mods, PhysicalInput, PhysicalKeyCode};
use tint_ui::backdrop::Backdrop;
use tint_ui::faces::Face;
use tint_ui::model::{ArtistRef, Lyrics};
use tint_ui::settings::{CoverShape, Shape, Size, Style};

fn press(runtime: &mut Runtime<Tint>, key: Key, mods: Mods) {
    runtime.key(KeyEvent { key, mods });
    runtime.frame(FRAME);
}

/// The same key as the system repeats it while it is held.
fn hold(runtime: &mut Runtime<Tint>, key: Key, code: PhysicalKeyCode) {
    let mods = Mods::NONE;
    let input = PhysicalInput::Key { key: code, mods, pressed: true, repeat: true, text: None, consumed_mods: mods };
    runtime.physical_key_input(input, KeyEvent { key, mods }, None);
    runtime.frame(FRAME);
}

const TV: (Key, Mods) = (Key::Command('h'), Mods { shift: true, ..Mods::CMD });

fn run(runtime: &mut Runtime<Tint>, seconds: f64) {
    for _ in 0..(seconds / FRAME).round() as usize {
        runtime.frame(FRAME);
    }
}

/// Now Playing, at rest, paused.
fn stage(size: (f32, f32)) -> Runtime<Tint> {
    let mut runtime = open(size, 1.0);
    tap(&mut runtime, "open-player");
    settle(&mut runtime);
    runtime
}

#[test]
fn the_cover_flies_from_the_bar_to_the_stage() {
    let mut runtime = open(SIZE, 1.0);
    let [_, from, small, _] = rect(&runtime, "bar-cover");
    tap(&mut runtime, "open-player");
    let mut seen = Vec::new();
    while seen.len() < 90 {
        let [_, y, w, _] = rect(&runtime, "disc");
        seen.push((y, w));
        runtime.frame(FRAME);
    }
    let (first, last) = (seen[0], seen[89]);
    // It sets out from where it was, at the size it had, and arrives large above it.
    assert!((first.0 - from).abs() < 40.0 && first.1 < small * 1.5, "it set out from {first:?}, the bar's is at {from}, {small} wide");
    assert!(last.1 > small * 5.0 && last.0 < from - 300.0, "it arrived at {last:?}");
    assert!(seen.windows(2).all(|pair| pair[1].1 >= pair[0].1 - 0.5 && pair[1].0 <= pair[0].0 + 0.5), "it turned back on the way: {seen:?}");
}

#[test]
fn everything_on_the_stage_has_room_at_every_size() {
    let shapes = [
        (CoverShape::Disc, Style::Circular, true),
        (CoverShape::Disc, Style::Normal, true),
        (CoverShape::Card, Style::Circular, true),
        (CoverShape::Disc, Style::Circular, false),
    ];
    let row = ["stage-song", "shuffle", "previous", "play", "next", "repeat", "tool-queue", "tool-devices", "mute", "volume"];
    for size in [MIN_SIZE, (1000.0, 1100.0), SIZE, (2200.0, 1240.0)] {
        let mut runtime = stage(size);
        for scale in [Size::Compact, Size::Standard, Size::Large] {
            for (cover, style, shown) in shapes {
                for split in [true, false] {
                    runtime.update(|app, _| {
                        let settings = &mut app.settings;
                        (settings.size, settings.cover, settings.split_lyrics) = (scale, cover, split);
                        (settings.visualizer.style, settings.visualizer.shown) = (style, shown);
                    });
                    settle(&mut runtime);
                    let case = format!("{size:?} {scale:?} {cover:?} {style:?} shown {shown} split {split}");
                    // From the top down, nothing covers what is under it.
                    let down = |runtime: &Runtime<Tint>, parts: &[&str]| {
                        let [_, top, _, tall] = rect(runtime, "stage");
                        let mut foot = top;
                        for part in parts {
                            let [_, y, _, h] = rect(runtime, part);
                            assert!(y >= foot - 1.0, "{part} at {y} starts over {foot}: {case}");
                            foot = y + h;
                        }
                        assert!(foot <= top + tall + 1.0, "{foot} runs out of {}: {case}", top + tall);
                    };
                    down(&runtime, &["stage-visual", "progress-stage", "play"]);
                    let [.., picture, _] = rect(&runtime, "cover");
                    assert!(picture >= 230.0, "a cover {picture} wide: {case}");
                    // Nor does anything in the row of controls cover what comes after it.
                    let [left, _, wide, _] = rect(&runtime, "stage-deck");
                    let mut edge = left;
                    for part in row {
                        let [x, _, w, _] = rect(&runtime, part);
                        assert!(x >= edge - 0.5, "{part} at {x} starts over {edge}: {case}");
                        edge = x + w;
                    }
                    assert!(close(edge, left + wide), "the row ends at {edge} of {}: {case}", left + wide);
                    assert!((centre(&runtime, "play") - size.0 / 2.0).abs() < 1.5, "Play isn't in the middle: {case}");

                    // Without the controls the song stands under its cover, and over the visualizer.
                    press(&mut runtime, TV.0, TV.1);
                    run(&mut runtime, 1.0);
                    let [.., alone, _] = rect(&runtime, "cover");
                    assert!(alone <= picture && alone > picture * 0.85, "a cover {picture} wide is {alone} without the controls: {case}");
                    let words = format!("song-{}", playing(&runtime));
                    let mut parts = vec!["stage-visual", &words];
                    let strip = shown && (style, cover) != (Style::Circular, CoverShape::Disc);
                    assert_eq!(runtime.find("visualizer-strip").is_some(), strip, "{case}");
                    if strip {
                        parts.push("visualizer-strip");
                    }
                    down(&runtime, &parts);
                    press(&mut runtime, TV.0, TV.1);
                }
            }
        }
    }
}

/// Beside the names of many artists the album had a dot and two letters, and the last name was cut
/// through in the middle. And "Device volume" ended a long way before the window does.
#[test]
fn many_names_have_their_line_to_themselves_and_the_row_ends_where_the_window_does() {
    for size in [MIN_SIZE, SIZE, (2200.0, 1240.0)] {
        let mut runtime = stage(size);
        settle(&mut runtime);
        let [_, _, song, _] = rect(&runtime, "stage-song");
        let [_, _, album, _] = rect(&runtime, "stage-album");
        assert!(album > 40.0, "one short name leaves the album {album} of {song} at {size:?}");
        runtime.update(|app, _| {
            app.player.volume_available = false;
            let artists = &mut app.player.track.as_mut().expect("a song").artists;
            let one = artists[0].clone();
            *artists = ["Mira Vale and the Others", "The Orchestra of a Small Town", "Iris Bloom", "A Quartet from the Coast"]
                .map(|name| ArtistRef { name: name.into(), ..one.clone() })
                .into();
        });
        settle(&mut runtime);
        assert!(runtime.find("stage-album").is_none(), "{size:?}");
        let ([left, _, wide, _], [x, _, w, _]) = (rect(&runtime, "stage-deck"), rect(&runtime, "device-volume"));
        assert!(close(x + w, left + wide), "the words end at {} and the row at {}: {size:?}", x + w, left + wide);
    }
}

/// It was a phone's: a narrow column of small controls with nothing at its sides, and a larger window
/// only brought more of that. A friend of the owner's said so.
#[test]
fn the_page_is_one_for_a_desk_and_grows_with_its_window() {
    for (cover, part) in [(CoverShape::Card, "card"), (CoverShape::Disc, "disc")] {
        for split in [true, false] {
            // The owner's PC has room for a window 824 points tall.
            for size in [(1360.0, 824.0), SIZE, (1728.0, 1080.0), (2560.0, 1440.0)] {
                let mut runtime = stage(size);
                runtime.update(|app, _| (app.settings.cover, app.settings.split_lyrics) = (cover, split));
                settle(&mut runtime);
                let [.., page] = rect(&runtime, "stage");
                let wide = |key: &str| rect(&runtime, key)[2];
                let (picture, coin, line) = (wide(part), wide("play"), wide("progress-stage"));
                let case = format!("{cover:?} {size:?} split {split}: {picture} of {page}, a coin {coin}, a line {line}");
                assert!(line >= size.0 * 0.85, "the playhead doesn't cross the window: {case}");
                assert!(picture >= page * if cover == CoverShape::Card { 0.4 } else { 0.45 }, "the cover is small: {case}");
                assert!((0.06..0.1).contains(&(coin / page)), "Play isn't the page's: {case}");
            }
        }
    }
}

#[test]
fn the_cover_opens_how_it_is_shown() {
    let mut runtime = stage(SIZE);
    tap(&mut runtime, "cover");
    settle(&mut runtime);
    assert!(runtime.find("cover-panel").is_some());
    // Disc and card, then the visualizer's shape: the rows Settings has.
    assert_eq!(runtime.state.settings.cover, CoverShape::Disc);
    tap(&mut runtime, "pick-22-1");
    assert_eq!(runtime.state.settings.cover, CoverShape::Card);
    settle(&mut runtime);
    assert!(runtime.find("card").is_some() && runtime.find("disc").is_none());
    tap(&mut runtime, "pick-22-0");
    let shape = runtime.state.settings.visualizer.shape;
    let other = if shape == Shape::Wave { ("pick-21-0", Shape::Rays) } else { ("pick-21-2", Shape::Wave) };
    tap(&mut runtime, other.0);
    assert_eq!(runtime.state.settings.visualizer.shape, other.1);
    settle(&mut runtime);
    press(&mut runtime, Key::Escape, Mods::NONE);
    settle(&mut runtime);
    assert!(runtime.find("cover-panel").is_none());
    assert_eq!(runtime.state.nav.surface(), Surface::NowPlaying, "Escape closes what is open first");
    // Left open, it goes with its page.
    tap(&mut runtime, "cover");
    runtime.update(|app, _| app.nav.show(Surface::Library));
    run(&mut runtime, 1.0);
    assert!(runtime.find("cover-panel").is_none());
}

#[test]
fn the_controls_go_away_and_the_cover_stays_as_large_as_it_was() {
    let mut runtime = stage(SIZE);
    let before = rect(&runtime, "disc");
    press(&mut runtime, TV.0, TV.1);
    let begun = rect(&runtime, "disc");
    assert!((begun[2] - before[2]).abs() < 1.0 && (begun[1] - before[1]).abs() < 24.0, "the cover jumped from {before:?} to {begun:?}");
    run(&mut runtime, 0.8);
    assert_eq!(rect(&runtime, "disc")[2], before[2]);
    for gone in ["play", "progress-stage", "leave", "back", "tools", "cover-panel"] {
        assert!(runtime.find(gone).is_none(), "{gone} is still there");
    }
    // The way back shows until the pointer has rested, and then nothing asks for a frame.
    assert!(runtime.find("show-controls").is_some());
    run(&mut runtime, 3.0);
    settle(&mut runtime);
    assert!(runtime.find("show-controls").is_none());
    assert_eq!(runtime.wake_deadline(), None);
    press(&mut runtime, Key::Escape, Mods::NONE);
    settle(&mut runtime);
    assert!(runtime.find("play").is_some());
    assert_eq!(rect(&runtime, "disc"), before);
    assert_eq!(runtime.state.nav.surface(), Surface::NowPlaying, "the first Escape only brings the controls back");
    press(&mut runtime, Key::Escape, Mods::NONE);
    assert_eq!(runtime.state.nav.surface(), Surface::Library);
}

#[test]
fn the_pointer_brings_the_controls_back_from_where_they_were() {
    let (width, height) = SIZE;
    let mut runtime = stage(SIZE);
    tap(&mut runtime, "tv-mode");
    settle(&mut runtime);
    assert!(runtime.find("play").is_none());
    run(&mut runtime, 3.0);
    // Moving shows the button; the foot of the window is where the controls live.
    runtime.pointer_move(width / 2.0, height * 0.4);
    run(&mut runtime, 0.1);
    assert!(runtime.find("show-controls").is_some() && runtime.find("play").is_none());
    runtime.pointer_move(width / 2.0, height * 0.9);
    run(&mut runtime, 0.1);
    assert!(runtime.find("play").is_some());
    // Put away with the pointer already down there, they stay away until it has been elsewhere.
    press(&mut runtime, TV.0, TV.1);
    runtime.pointer_move(width / 2.0 + 5.0, height * 0.92);
    run(&mut runtime, 0.6);
    assert!(runtime.find("play").is_none());
    tap(&mut runtime, "show-controls");
    run(&mut runtime, 0.6);
    assert!(runtime.find("play").is_some());
}

/// An arrow over the words is what a room looks at otherwise, and the line under it lights up.
#[test]
fn a_pointer_that_rests_in_tv_mode_is_out_of_sight_until_it_moves_or_the_mode_ends() {
    let mut runtime = open(SIZE, 1.0);
    turn(&mut runtime, "lyrics");
    settle(&mut runtime);
    let (x, y) = (SIZE.0 / 2.0, SIZE.1 / 2.0);
    runtime.pointer_move(x, y);
    let hidden = |runtime: &Runtime<Tint>| runtime.cursor() == Cursor::Hidden;
    let rest = |runtime: &mut Runtime<Tint>| {
        run(runtime, 3.0);
        assert!(hidden(runtime), "it rested and is still there");
    };
    run(&mut runtime, 3.0);
    assert!(!hidden(&runtime), "it only hides while the controls are away");
    press(&mut runtime, TV.0, TV.1);
    run(&mut runtime, 1.0);
    assert!(!hidden(&runtime));
    rest(&mut runtime);
    runtime.pointer_move(x + 4.0, y);
    runtime.frame(FRAME);
    assert!(!hidden(&runtime) && runtime.find("show-controls").is_some(), "it came back over the words");
    rest(&mut runtime);
    press(&mut runtime, Key::Escape, Mods::NONE);
    assert!(!hidden(&runtime), "it is needed again with the controls");
    press(&mut runtime, TV.0, TV.1);
    rest(&mut runtime);
    // Left by a key, with the pointer never touched.
    runtime.update(|app, _| app.nav.show(Surface::Library));
    runtime.frame(FRAME);
    assert!(!hidden(&runtime), "the library has no pointer");
}

#[test]
fn a_song_that_ends_in_tv_mode_leaves_it_on() {
    let mut runtime = stage(SIZE);
    tap(&mut runtime, "play");
    press(&mut runtime, TV.0, TV.1);
    let (generation, now) = (runtime.state.player.generation, runtime.state.now);
    let end = runtime.state.player.duration_ms();
    runtime.state.send_at(now, Intent::Seek { generation, position_ms: end - 50.0 });
    run(&mut runtime, 1.0);
    assert_eq!(playing(&runtime), "spotify:track:1");
    assert!(runtime.find("play").is_none() && runtime.find("disc").is_some());
}

#[test]
fn lyrics_scrolled_by_hand_stay_until_the_song_is_asked_for() {
    let mut runtime = open(SIZE, 1.0);
    turn(&mut runtime, "lyrics");
    settle(&mut runtime);
    let rests = rect(&runtime, "line-6");
    let glass = rect(&runtime, "stage-sung");
    assert!((glass[1] - rests[1]).abs() < 1.0 && (glass[3] - rests[3]).abs() < 1.0, "the glass {glass:?} lies under the sung line {rests:?}");
    assert!(runtime.find("follow-lyrics").is_none());
    runtime.wheel(rests[0] + 200.0, rests[1] + 100.0, -160.0);
    run(&mut runtime, 1.0);
    let strayed = rect(&runtime, "line-6")[1];
    assert!(strayed < rests[1] - 100.0, "scrolled to {strayed}");
    assert!(runtime.find("follow-lyrics").is_some() && runtime.find("stage-sung").is_none());
    // The next line begins 5.5 seconds on: the words stay where they were put.
    tap(&mut runtime, "play");
    run(&mut runtime, 6.5);
    assert_eq!(rect(&runtime, "line-6")[1], strayed);
    tap(&mut runtime, "follow-lyrics");
    run(&mut runtime, 1.2);
    let sung = rect(&runtime, "line-7");
    assert!((sung[1] + sung[3] / 2.0 - rests[1] - rests[3] / 2.0).abs() < 1.0, "the seventh line went to {sung:?}");
    assert!(runtime.find("follow-lyrics").is_none() && runtime.find("stage-sung").is_some());
}

#[test]
fn a_press_on_the_line_being_sung_brings_the_words_back_to_it() {
    let mut runtime = open(SIZE, 1.0);
    turn(&mut runtime, "lyrics");
    settle(&mut runtime);
    let rests = rect(&runtime, "line-6");
    runtime.wheel(rests[0] + 200.0, rests[1] + 100.0, -160.0);
    run(&mut runtime, 1.0);
    assert!(rect(&runtime, "line-6")[1] < rests[1] - 100.0);
    // The song stays on its line, so nothing but the press can bring the list along.
    tap(&mut runtime, "line-6");
    settle(&mut runtime);
    let (line, glass) = (rect(&runtime, "line-6"), rect(&runtime, "stage-sung"));
    assert!(close(line[1], rests[1]), "the line at {line:?} rests at {rests:?}");
    let under = close(line[1], glass[1]) && close(line[3], glass[3]);
    assert!(under, "the glass {glass:?} lies under another line than {line:?}");
}

/// Seen on Windows: the next line set out from too far right, and the line under the pointer
/// took a plate of its own along, beside the glass.
#[test]
fn a_change_of_line_neither_jumps_aside_nor_takes_a_second_box_along() {
    let mut runtime = open(SIZE, 1.0);
    turn(&mut runtime, "lyrics");
    settle(&mut runtime);
    tap(&mut runtime, "play");
    let [x, y, w, h] = rect(&runtime, "line-6");
    runtime.pointer_move(x + w / 2.0, y + h / 2.0);
    let (glass, at) = (rect(&runtime, "stage-sung"), rect(&runtime, "line-6/words")[0]);
    // The next line begins 5.5 seconds on, and the words glide for about half a second.
    let (mut before, mut after) = (0, 0);
    for _ in 0..(6.5 / FRAME) as usize {
        runtime.frame(FRAME);
        let sung = rect(&runtime, "line-7/words");
        assert!(close(sung[0], at), "the next line begins at {}, the others at {at}", sung[0]);
        assert_eq!(rect(&runtime, "stage-sung"), glass, "the glass stands still");
        *(if sung[1] > y + h { &mut before } else { &mut after }) += 1;
    }
    assert!(before > 300 && after > 30, "the line changed after {before} frames");
}

/// A line that only passes under a pointer at rest isn't pointed at.
#[test]
fn lines_light_up_for_a_pointer_that_moves_and_not_for_one_they_pass_under() {
    let mut runtime = open(SIZE, 1.0);
    turn(&mut runtime, "lyrics");
    settle(&mut runtime);
    tap(&mut runtime, "play");
    let shows = |runtime: &Runtime<Tint>, line: usize| runtime.presented(&format!("line-{line}/at")).unwrap().1;
    let [x, y, w, h] = rect(&runtime, "line-8");
    let middle = (x + w / 2.0, y + h / 2.0);
    runtime.pointer_move(middle.0, middle.1);
    run(&mut runtime, 1.0);
    assert!(shows(&runtime, 8) > 0.9, "the line under the pointer says where it is sung");
    // Line 9 comes to lie where line 8 was.
    run(&mut runtime, 6.0);
    let lit: Vec<usize> = (0..14).filter(|line| *line != 7 && shows(&runtime, *line) > 0.0).collect();
    assert!(lit.is_empty(), "{lit:?} lit up under a pointer at rest");
    runtime.pointer_move(middle.0 + 1.0, middle.1);
    run(&mut runtime, 1.0);
    assert!(shows(&runtime, 9) > 0.9);
}

#[test]
fn words_opened_again_are_where_the_song_is() {
    let mut runtime = stage(SIZE);
    let away = |runtime: &mut Runtime<Tint>| {
        let [x, y, ..] = rect(runtime, "line-6");
        runtime.wheel(x + 200.0, y + 100.0, -200.0);
        run(runtime, 1.0);
        assert!(runtime.find("follow-lyrics").is_some());
    };
    let follows = |runtime: &mut Runtime<Tint>, case: &str| {
        settle(runtime);
        assert!(runtime.find("follow-lyrics").is_none(), "{case}: they still wait to be asked");
        let (line, glass) = (rect(runtime, "line-6"), rect(runtime, "stage-sung"));
        assert!(close(line[1], glass[1]), "{case}: the sung line is at {line:?}, its glass at {glass:?}");
    };
    away(&mut runtime);
    turn(&mut runtime, "lyrics");
    follows(&mut runtime, "from beside the player to their own page");
    away(&mut runtime);
    turn(&mut runtime, "library");
    turn(&mut runtime, "lyrics");
    follows(&mut runtime, "back from the library");
    turn(&mut runtime, "now-playing");
    away(&mut runtime);
    turn(&mut runtime, "toggle-lyrics");
    turn(&mut runtime, "toggle-lyrics");
    follows(&mut runtime, "put away and brought back");
    // With the controls away it is still the same list, and stays where it was put.
    away(&mut runtime);
    // The column is taller then and has no panel round it, and so a sung line rests elsewhere.
    let from_rest = |runtime: &Runtime<Tint>, rests: f32| {
        let ([_, line, ..], [_, top, _, tall]) = (rect(runtime, "line-6"), rect(runtime, "stage-slab"));
        line - top - tall * rests
    };
    let strayed = from_rest(&runtime, 0.5);
    press(&mut runtime, TV.0, TV.1);
    settle(&mut runtime);
    assert!(runtime.find("follow-lyrics").is_some());
    assert!((from_rest(&runtime, 0.4) - strayed).abs() < 2.0);
}

/// Above the middle of its panel the glass looked put there by mistake. With the controls away there is no
/// panel, and more to read ahead than behind.
#[test]
fn the_sung_line_rests_in_the_middle_of_its_panel() {
    for size in [MIN_SIZE, SIZE, (1728.0, 1080.0)] {
        for (page, panel) in [("now-playing", "stage-slab"), ("lyrics", "lyrics-page")] {
            let mut runtime = open(size, 1.0);
            turn(&mut runtime, page);
            settle(&mut runtime);
            let rests = |runtime: &Runtime<Tint>| {
                let ([x, y, w, h], [left, top, wide, tall]) = (rect(runtime, "stage-sung"), rect(runtime, panel));
                ((y + h / 2.0 - top) / tall, x - left, left + wide - x - w)
            };
            let (down, before, after) = rests(&runtime);
            assert!((down - 0.5).abs() < 0.005, "{page} at {size:?}: it rests {down} of the way down");
            assert!(close(before, after), "{page} at {size:?}: {before} at its left, {after} at its right");
            // The page of words is the same one without the controls: nothing moves that is being read.
            let glass = rect(&runtime, "stage-sung");
            press(&mut runtime, TV.0, TV.1);
            settle(&mut runtime);
            if page == "lyrics" {
                assert_eq!(rect(&runtime, "stage-sung"), glass, "{size:?}");
            } else {
                let (down, ..) = rests(&runtime);
                assert!((down - 0.4).abs() < 0.005, "{size:?}: beside the cover alone it rests {down} of the way down");
            }
        }
    }
}

#[test]
fn down_leaves_the_page_only_with_nothing_open_over_it() {
    for opens in ["tool-visuals", "tool-appearance", "tool-queue", "tool-devices", "cover", "like"] {
        let mut runtime = stage(SIZE);
        // A song that is kept somewhere: its tick opens the sheet of where.
        runtime.update(|app, tx| app.send(tx, Intent::SetLiked { uri: "spotify:track:0".into(), liked: true }));
        settle(&mut runtime);
        tap(&mut runtime, opens);
        settle(&mut runtime);
        let panels = ["visuals-panel", "appearance-panel", "connect-panel", "cover-panel", "save-sheet"];
        let panel = panels.into_iter().find(|panel| runtime.find(panel).is_some());
        let panel = panel.unwrap_or_else(|| panic!("{opens} opened nothing"));
        press(&mut runtime, Key::Tab, Mods::NONE);
        press(&mut runtime, Key::Down, Mods::NONE);
        settle(&mut runtime);
        assert_eq!(runtime.state.nav.surface(), Surface::NowPlaying, "{opens}: Down left the page under it");
        assert!(runtime.find(panel).is_some(), "{opens}: Down closed it");
        press(&mut runtime, Key::Escape, Mods::NONE);
        settle(&mut runtime);
        assert!(runtime.find(panel).is_none() && runtime.state.nav.surface() == Surface::NowPlaying, "{opens}");
        press(&mut runtime, Key::Down, Mods::NONE);
        assert_eq!(runtime.state.nav.surface(), Surface::Library, "{opens}: closed, Down leaves");
    }
}

/// As Down leaves Now Playing, Up opens it, over whatever page of the library is there.
#[test]
fn up_opens_now_playing_from_the_library_and_down_goes_back_to_the_same_page() {
    let mut runtime = open(SIZE, 1.0);
    let at = |runtime: &Runtime<Tint>| (runtime.state.nav.surface(), runtime.state.nav.current().clone());
    tap(&mut runtime, "playlist-3");
    let page = at(&runtime);
    assert_eq!(page.0, Surface::Library);
    for _ in 0..2 {
        press(&mut runtime, Key::Up, Mods::NONE);
        assert_eq!(at(&runtime), (Surface::NowPlaying, page.1.clone()));
        // Held, it does nothing more, and nor does Down once the library is there.
        hold(&mut runtime, Key::Up, PhysicalKeyCode::ArrowUp);
        assert_eq!(at(&runtime).0, Surface::NowPlaying);
        press(&mut runtime, Key::Down, Mods::NONE);
        assert_eq!(at(&runtime), page);
        hold(&mut runtime, Key::Down, PhysicalKeyCode::ArrowDown);
        assert_eq!(at(&runtime), page);
    }
    // On Lyrics the arrows are the words', and with Command they are the volume's.
    turn(&mut runtime, "lyrics");
    press(&mut runtime, Key::Up, Mods::NONE);
    assert_eq!(at(&runtime).0, Surface::Lyrics);
    turn(&mut runtime, "library");
    press(&mut runtime, Key::Up, Mods::CMD);
    assert_eq!(at(&runtime).0, Surface::Library);
    // Where one types it goes to the start of the words.
    tap(&mut runtime, "search");
    press(&mut runtime, Key::Text("a".into()), Mods::NONE);
    press(&mut runtime, Key::Up, Mods::NONE);
    assert_eq!(at(&runtime), (Surface::Library, Route::Search));
}

#[test]
fn up_leaves_what_is_open_over_the_library_alone() {
    let opens = ["tool-visuals", "tool-appearance", "tool-queue", "tool-devices", "tool-settings", "like"];
    let panels = ["visuals-panel", "appearance-panel", "connect-panel", "settings", "save-sheet"];
    for tool in opens {
        let mut runtime = open(SIZE, 1.0);
        runtime.update(|app, tx| app.send(tx, Intent::SetLiked { uri: "spotify:track:0".into(), liked: true }));
        settle(&mut runtime);
        tap(&mut runtime, tool);
        settle(&mut runtime);
        let panel = panels.into_iter().find(|panel| runtime.find(panel).is_some());
        let panel = panel.unwrap_or_else(|| panic!("{tool} opened nothing"));
        press(&mut runtime, Key::Up, Mods::NONE);
        settle(&mut runtime);
        assert_eq!(runtime.state.nav.surface(), Surface::Library, "{tool}: Up left the page under it");
        assert!(runtime.find(panel).is_some(), "{tool}: Up closed it");
        press(&mut runtime, Key::Escape, Mods::NONE);
        settle(&mut runtime);
        press(&mut runtime, Key::Up, Mods::NONE);
        assert_eq!(runtime.state.nav.surface(), Surface::NowPlaying, "{tool}: closed, Up opens the player");
    }
}

/// Over the page of words and beside the player no line gets another height or another place with
/// another face. Which one it is, is chosen in Settings: over the words nothing asks.
#[test]
fn no_line_moves_when_the_words_are_set_in_another_face() {
    for page in ["lyrics", "now-playing"] {
        let mut runtime = open(SIZE, 1.0);
        turn(&mut runtime, page);
        settle(&mut runtime);
        assert!(runtime.find("tv-mode").is_some() && runtime.find("lyrics-face").is_none(), "{page}");
        let lines = |runtime: &Runtime<Tint>| ["line-5", "line-6", "line-7"].map(|line| rect(runtime, line));
        let before = lines(&runtime);
        for &face in Face::ALL {
            runtime.update(move |app, _| app.settings.face = face);
            settle(&mut runtime);
            assert_eq!(lines(&runtime), before, "{page}: the lines moved for {face:?}");
        }
    }
}

/// The service that knows the words is one listener's work and is often busy.
#[test]
fn words_that_could_not_be_had_are_asked_for_again() {
    let mut runtime = open(SIZE, 1.0);
    let busy = || Lyrics::Failed("The lyrics service is busy. Try again later.".into());
    runtime.update(|app, _| app.player.lyrics = busy());
    turn(&mut runtime, "lyrics");
    assert!(runtime.find("line-6").is_none());
    log(&mut runtime);
    tap(&mut runtime, "lyrics-again");
    settle(&mut runtime);
    assert_eq!(log(&mut runtime), [Intent::FindLyrics]);
    assert!(runtime.find("lyrics-again").is_none() && runtime.find("line-6").is_some());
    // With the controls away there is nothing to press.
    runtime.update(|app, _| app.player.lyrics = busy());
    settle(&mut runtime);
    assert!(runtime.find("lyrics-again").is_some());
    press(&mut runtime, TV.0, TV.1);
    settle(&mut runtime);
    assert!(runtime.find("lyrics-again").is_none());
}

#[test]
fn a_line_that_wraps_rests_where_the_others_do() {
    let mut runtime = stage(MIN_SIZE);
    runtime.update(|app, _| {
        app.settings.size = Size::Large;
        // Two lines in one: at Windows' Large, which is smaller than the Mac's, one alone fits.
        let Lyrics::Synced(lines) = &mut app.player.lyrics else { panic!("the song has no words") };
        let next = lines[7].text.clone();
        lines[6].text = format!("{} {next}", lines[6].text);
    });
    settle(&mut runtime);
    let sung = rect(&runtime, "line-6");
    let short = rect(&runtime, "line-8");
    assert!(sung[3] > short[3] * 1.3, "nothing wrapped: {sung:?}, {short:?}");
    let glass = rect(&runtime, "stage-sung");
    assert!((glass[1] - sung[1]).abs() < 1.0 && (glass[3] - sung[3]).abs() < 1.0, "the glass {glass:?} lies under {sung:?}");
    let slab = rect(&runtime, "stage-slab");
    let middle = (sung[1] + sung[3] / 2.0 - slab[1]) / slab[3];
    assert!((middle - 0.5).abs() < 0.02, "it rests {middle} of the way down");
    // A line says how tall it is once it has moved by more than half a point, and in a window that
    // is made one taller it moves by less: the glass was as tall as one line again, and stayed so.
    for taller in 1..=4 {
        runtime.set_viewport((MIN_SIZE.0, MIN_SIZE.1 + taller as f32), 1.0);
        settle(&mut runtime);
        let (sung, glass) = (rect(&runtime, "line-6"), rect(&runtime, "stage-sung"));
        let (top, tall) = ((glass[1] - sung[1]).abs(), (glass[3] - sung[3]).abs());
        assert!(top < 1.0 && tall < 1.0, "{taller} taller, the glass {glass:?} lies under {sung:?}");
    }
}

#[test]
fn the_caret_marks_the_song_and_a_drag_seeks_without_a_view_build() {
    let mut runtime = counting(SIZE);
    tap(&mut runtime, "open-player");
    settle(&mut runtime);
    let slider = rect(&runtime, "progress-stage");
    let caret = |runtime: &Runtime<Tint>| centre(runtime, "wave-caret");
    let half = rect(&runtime, "wave-caret")[2] / 2.0;
    let at = |share: f32| slider[0] + half + share * (slider[2] - half * 2.0);
    let share = |runtime: &Runtime<Tint>| (runtime.state.player.position_ms(runtime.state.now) / runtime.state.player.duration_ms()) as f32;
    assert!((caret(&runtime) - at(share(&runtime))).abs() < 1.0, "the caret at {}, the song at {}", caret(&runtime), at(share(&runtime)));
    let middle = slider[1] + slider[3] / 2.0;
    runtime.pointer_down(at(0.5), middle);
    runtime.frame(FRAME);
    let held = builds();
    for step in 1..=20 {
        runtime.pointer_move(at(0.5 + 0.015 * step as f32), middle);
        runtime.frame(FRAME);
    }
    assert_eq!(builds(), held, "dragging built the view");
    assert!((caret(&runtime) - at(0.8)).abs() < 1.0);
    // The bubble says the time the hand is over, above the caret.
    let bubble = rect(&runtime, "scrub-readout");
    assert!((bubble[0] + bubble[2] / 2.0 - at(0.8)).abs() < 2.0 && bubble[1] < slider[1]);
    runtime.pointer_up(at(0.8), middle);
    runtime.frame(FRAME);
    assert!((share(&runtime) - 0.8).abs() < 0.005);
    // Playing, it is carried by the renderer and the view is left alone.
    tap(&mut runtime, "play");
    run(&mut runtime, 1.5);
    let (built, from) = (builds(), caret(&runtime));
    run(&mut runtime, 0.9);
    assert!(caret(&runtime) > from);
    assert!(builds() - built <= 1, "{} builds in a second of a playing song", builds() - built);
}

#[test]
fn the_caret_stays_while_a_song_loads_and_cannot_be_moved() {
    let mut runtime = stage(SIZE);
    runtime.update(|app, _| app.player.transport.playback = Playback::Loading);
    settle_waiting(&mut runtime);
    let caret = rect(&runtime, "wave-caret");
    runtime.pointer_down(caret[0] + 200.0, caret[1] + caret[3] / 2.0);
    runtime.pointer_up(caret[0] + 200.0, caret[1] + caret[3] / 2.0);
    log(&mut runtime);
    run(&mut runtime, 0.5);
    assert_eq!(rect(&runtime, "wave-caret"), caret);
    assert!(log(&mut runtime).is_empty());
}

/// A while: what waits keeps a clock of its own and never comes to rest.
fn settle_waiting(runtime: &mut Runtime<Tint>) {
    run(runtime, 1.0);
}

#[test]
fn only_the_press_that_starts_music_sends_a_wave() {
    let mut runtime = open(SIZE, 1.0);
    tap(&mut runtime, "play");
    assert!(runtime.find("ripple").is_some());
    run(&mut runtime, 1.5);
    assert!(runtime.find("ripple").is_none(), "it takes its slot away when it has crossed");
    tap(&mut runtime, "play");
    assert_eq!(runtime.state.player.transport.playback, Playback::Paused);
    assert!(runtime.find("ripple").is_none());
    runtime.update(|app, _| app.settings.reduce_motion = true);
    tap(&mut runtime, "play");
    assert!(runtime.find("ripple").is_none());
}

#[test]
fn with_motion_off_the_pages_swap() {
    let mut runtime = open(SIZE, 1.0);
    runtime.update(|app, _| app.settings.reduce_motion = true);
    runtime.frame(FRAME);
    tap(&mut runtime, "open-player");
    runtime.frame(FRAME);
    let at_once = rect(&runtime, "disc");
    settle(&mut runtime);
    assert_eq!(rect(&runtime, "disc"), at_once);
    // Every background stands still behind it.
    for kind in Backdrop::ALL {
        runtime.update(|app, _| app.settings.background.now.kind = kind);
        settle(&mut runtime);
    }
}
