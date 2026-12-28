//! What the pointer does to the heading of a list's page: the cover leans to it, and the lamp it carries lights
//! that up and the ribs of the glass behind it, which swing when it passes. Then what it does to everything else that
//! is lit under it.

use super::backdrop::{Screen, TURN, within};
use super::*;
use rune::{Key, KeyEvent, KeyPlatform, Mods};
use std::time::Instant;
use tint_ui::model::{Account, Collection};
use tint_ui::navigation::Surface;
use tint_ui::settings::{Behind, Pointer, Settings};

/// Opens the page of a playlist whose cover is all one colour, and waits until it is at rest.
fn page(runtime: &mut Runtime<Tint>, [r, g, b]: [u8; 3]) {
    let cover = rune::Pixels::from_rgba(8, 8, [r, g, b, 255].repeat(64));
    runtime.update(move |app, _| {
        app.art.insert("plain".into(), cover);
        let list = Collection { art: Some("plain".into()), ..crate::fixture::playlist(1) };
        app.library.collections.insert("spotify:playlist:1".into(), Loadable::Ready(list));
        app.nav.select(Route::Playlist("1".into()));
    });
    settle(runtime);
}

/// The same drawn, with the pointer nowhere near. None without a graphics chip.
fn drawn(mut runtime: Runtime<Tint>, cover: [u8; 3]) -> Option<Screen> {
    page(&mut runtime, cover);
    let mut screen = Screen::over(runtime, SIZE, 1.0)?;
    // The window takes the colours of the song that is on over a second.
    screen.run(1.5);
    Some(screen)
}

/// The pointer goes there, and is given `seconds` to be followed.
fn point(screen: &mut Screen, [x, y]: [f32; 2], seconds: f64) {
    screen.runtime.pointer_move(x, y);
    screen.run(seconds);
}

/// Where nothing in the window is.
const AWAY: [f32; 2] = [3.0, 3.0];

/// The glass past the words of the heading, `down` of the way from the cover's upper edge to its lower one.
fn glass(screen: &Screen, down: f32) -> [f32; 2] {
    let ([_, y, _, h], [x, _, w, _]) = (rect(&screen.runtime, "library-cover"), rect(&screen.runtime, "collection-heading"));
    [x + w - 160.0, y + h * down]
}

/// What is `wide` points round a place.
fn round([x, y]: [f32; 2], wide: f32) -> [f32; 4] {
    [x - wide, y - wide, 2.0 * wide, 2.0 * wide]
}

/// The brightness of a part of the window, row by row, each pixel's from 0 to 1.
fn lights(screen: &Screen, picture: &[u8], part: [f32; 4]) -> Vec<f32> {
    let light = |p: &[u8; 4]| (0.2126 * f32::from(p[0]) + 0.7152 * f32::from(p[1]) + 0.0722 * f32::from(p[2])) / 255.0;
    within(screen, picture, part).as_chunks::<4>().0.iter().map(light).collect()
}

fn mean(values: &[f32]) -> f32 {
    values.iter().sum::<f32>() / values.len().max(1) as f32
}

/// How `ink` of white stands out from a ground that is that bright, as WCAG counts it.
fn contrast(ground: f32, ink: f32) -> f32 {
    let light = |shown: f32| if shown <= 0.04045 { shown / 12.92 } else { ((shown + 0.055) / 1.055).powf(2.4) };
    (light(ground + (1.0 - ground) * ink) + 0.05) / (light(ground) + 0.05)
}

/// Lets it come to rest, which takes a second or two. Then it asks for no picture any more, and all that
/// built no view: there were `before`.
fn rests(screen: &mut Screen, before: usize) -> bool {
    let mut still = |_| { screen.render(FRAME, false); !screen.gfx.moves() && !screen.runtime.frame(0.0) };
    (0..150).any(&mut still) && builds() == before
}

#[test]
fn the_cover_leans_to_the_pointer_and_then_lies_as_it_lay() {
    let _turn = TURN.lock().unwrap_or_else(|gone| gone.into_inner());
    let Some(mut screen) = drawn(counting(SIZE), [240; 3]) else { return };
    let [x, y, side, _] = rect(&screen.runtime, "library-cover");
    let (flat, before) = (screen.draw(FRAME), builds());
    // How long the cover is along its left, right, upper and lower edge, inside its round corners.
    let edges = |screen: &Screen, picture: &[u8]| {
        let long = |part| lights(screen, picture, part).iter().filter(|light| **light > 0.6).count() as f32;
        let upright = |x| long([x, y - 20.0, 1.0, side + 40.0]);
        let level = |y| long([x - 20.0, y, side + 40.0, 1.0]);
        [upright(x + 16.0), upright(x + side - 16.0), level(y + 16.0), level(y + side - 16.0)]
    };
    assert_eq!(edges(&screen, &flat), [side; 4]);
    for (near, far, at) in [(0, 1, [0.05, 0.5]), (1, 0, [0.95, 0.5]), (2, 3, [0.5, 0.05]), (3, 2, [0.5, 0.95])] {
        point(&mut screen, [x + side * at[0], y + side * at[1]], 0.0);
        assert!(rests(&mut screen, before), "it is never done leaning");
        let picture = screen.draw(FRAME);
        let long = edges(&screen, &picture);
        assert!((5.0..14.0).contains(&(long[near] - long[far])), "the pointer is at {at:?} of it: {long:?}");
    }
    point(&mut screen, AWAY, 0.0);
    assert!(rests(&mut screen, before), "it is never done lying down");
    assert!(screen.draw(FRAME) == flat, "it lies another way than it lay");
}

#[test]
fn the_picture_is_lit_where_the_pointer_is_and_there_is_no_haze_on_it() {
    let _turn = TURN.lock().unwrap_or_else(|gone| gone.into_inner());
    // At the pointer and far from it: how much brighter each of these covers is there than it was, at least and at most.
    for (shade, near, far) in [(12, 0.0..0.1, -0.03..0.02), (120, 0.12..0.3, -0.1..0.03), (245, -0.03..0.05, -0.2..-0.03)] {
        let Some(mut screen) = drawn(open(SIZE, 1.0), [shade; 3]) else { return };
        let [x, y, side, _] = rect(&screen.runtime, "library-cover");
        let [here, there] = [0.25, 0.8].map(|part| round([x + side * part, y + side * part], 12.0));
        let flat = screen.draw(FRAME);
        point(&mut screen, [x + side * 0.25, y + side * 0.25], 0.8);
        let lit = screen.draw(FRAME);
        let more = |part| mean(&lights(&screen, &lit, part)) - mean(&lights(&screen, &flat, part));
        assert!(near.contains(&more(here)) && far.contains(&more(there)), "a cover of {shade}: {} and {}", more(here), more(there));
    }
}

/// Before the pointer is on the cover.
#[test]
fn the_light_goes_over_from_the_ribs_to_the_cover() {
    let _turn = TURN.lock().unwrap_or_else(|gone| gone.into_inner());
    let Some(mut screen) = drawn(open(SIZE, 1.0), [120; 3]) else { return };
    let [x, y, side, _] = rect(&screen.runtime, "library-cover");
    let flat = screen.draw(FRAME);
    let (edge, far) = ([x + side - 14.0, y + side * 0.4, 10.0, 20.0], [x + 4.0, y + side * 0.4, 10.0, 20.0]);
    point(&mut screen, [x + side + 12.0, y + side * 0.45], 1.0);
    let lit = screen.draw(FRAME);
    let more = |part| mean(&lights(&screen, &lit, part)) - mean(&lights(&screen, &flat, part));
    assert!(more(edge) > 0.08 && (-0.1..0.005).contains(&more(far)), "{} brighter at the edge it is at, and {} at the other", more(edge), more(far));
    point(&mut screen, [x + side + 90.0, y + side * 0.45], 1.0);
    let past = screen.draw(FRAME);
    // The ribs show at its round corners, and they are lit.
    let picture = round([x + side / 2.0, y + side / 2.0], side / 2.0 - 8.0);
    assert!(within(&screen, &past, picture) == within(&screen, &flat, picture), "it is still lit with the pointer further away");
}

#[test]
fn the_ribs_light_up_round_the_pointer_and_swing_when_it_passes() {
    let _turn = TURN.lock().unwrap_or_else(|gone| gone.into_inner());
    let Some(mut screen) = drawn(counting(SIZE), [60, 40, 90]) else { return };
    let (at, before) = (glass(&screen, 0.4), builds());
    let (near, far) = (round(at, 20.0), [at[0] - 460.0, at[1] - 60.0, 120.0, 40.0]);
    let dark = screen.draw(FRAME);
    // It is put down there, and lights up: the pointer came from outside, and there is no way it went.
    point(&mut screen, at, 0.1);
    assert!(!screen.gfx.moves(), "a pointer that comes in from the side stirs the glass");
    assert!(rests(&mut screen, before), "it is never done lighting up");
    let lit = screen.draw(FRAME);
    let more = |picture: &[u8], part| mean(&lights(&screen, picture, part)) - mean(&lights(&screen, &dark, part));
    assert!(more(&lit, near) > 0.03, "{} brighter", more(&lit, near));
    assert!(more(&lit, far).abs() < 0.0005, "{} brighter far away", more(&lit, far));
    // It passes by, and comes back to where it was.
    for step in (0..12).chain((0..12).rev()) {
        point(&mut screen, [at[0] - 15.0 * step as f32, at[1]], FRAME);
    }
    screen.run(0.1);
    assert!(screen.gfx.moves(), "nothing swings");
    assert!(rests(&mut screen, before), "it swings for ever");
    assert!(screen.draw(FRAME) == lit, "something is left of it");
    // Over the songs there is no glass, and beside the page neither.
    let below = rect(&screen.runtime, "collection-band");
    for out in [[at[0], below[1] + below[3] + 60.0], AWAY] {
        point(&mut screen, at, 1.0);
        point(&mut screen, out, 1.0);
        let picture = screen.draw(FRAME);
        assert_eq!(within(&screen, &picture, near), within(&screen, &dark, near), "it is still lit with the pointer at {out:?}");
    }
}

#[test]
fn a_page_opens_in_the_dark_though_the_pointer_lies_on_it() {
    let _turn = TURN.lock().unwrap_or_else(|gone| gone.into_inner());
    let Some(mut screen) = drawn(open(SIZE, 1.0), [60, 40, 90]) else { return };
    let ([x, y, side, _], at) = (rect(&screen.runtime, "library-cover"), glass(&screen, 0.4));
    // To another page and back, with the keyboard.
    let again = |screen: &mut Screen| {
        for (route, seconds) in [(Route::Stats, 0.6), (Route::Playlist("1".into()), 1.5)] {
            screen.runtime.update(move |app, _| app.nav.select(route));
            screen.run(seconds);
        }
        screen.draw(FRAME)
    };
    let dark = again(&mut screen);
    for (lies, seen) in [([x + side * 0.2, y + side * 0.2], [x, y, side, side]), (at, round(at, 20.0))] {
        point(&mut screen, lies, 1.0);
        let picture = screen.draw(FRAME);
        assert!(within(&screen, &picture, seen) != within(&screen, &dark, seen), "it takes no notice of a pointer at {lies:?}");
        let picture = again(&mut screen);
        assert!(within(&screen, &picture, seen) == within(&screen, &dark, seen), "it opened under a pointer at {lies:?} as if that had moved");
    }
}

#[test]
fn with_motion_off_the_heading_takes_no_notice_of_the_pointer() {
    let _turn = TURN.lock().unwrap_or_else(|gone| gone.into_inner());
    let mut runtime = open(SIZE, 1.0);
    runtime.update(|app, _| app.settings.reduce_motion = true);
    let Some(mut screen) = drawn(runtime, [60, 40, 90]) else { return };
    let ([x, y, side, _], at) = (rect(&screen.runtime, "library-cover"), glass(&screen, 0.4));
    let still = screen.draw(FRAME);
    for at in [[x + 20.0, y + 20.0], [x + side - 20.0, y + 60.0], [at[0] - 90.0, at[1]], at] {
        point(&mut screen, at, FRAME);
        assert!(screen.draw(FRAME) == still && !screen.gfx.moves(), "something moved with the pointer at {at:?}");
    }
}

#[test]
fn with_more_contrast_asked_for_no_light_falls_on_what_words_stand_on() {
    let _turn = TURN.lock().unwrap_or_else(|gone| gone.into_inner());
    let Some(mut screen) = drawn(open(SIZE, 1.0), [60, 40, 90]) else { return };
    let at = glass(&screen, 0.4);
    point(&mut screen, at, 1.0);
    // Asked for while the lamp is lit.
    screen.runtime.set_system_increased_contrast(true);
    screen.run(1.0);
    let seen = screen.draw(FRAME);
    point(&mut screen, AWAY, 1.0);
    assert!(screen.draw(FRAME) == seen, "it is lit still");
    point(&mut screen, at, 1.0);
    assert!(screen.draw(FRAME) == seen, "it is lit again");
}

/// The song on the player has its title in the accent. Its row is lit up for whoever asks for more contrast, and the
/// title in Tint's own blue stood out 3 to 1 from that, where it is 5.3 to 1 for everybody else.
#[test]
fn with_more_contrast_asked_for_the_title_of_the_song_that_is_on_can_be_read() {
    let _turn = TURN.lock().unwrap_or_else(|gone| gone.into_inner());
    let mut runtime = open(SIZE, 2.0);
    // The covers of the study give lighter ones, which can be read as they are.
    runtime.update(|app, _| app.settings.accent_from_cover = false);
    turn(&mut runtime, "tile-0");
    tap(&mut runtime, "row-1-number");
    let Some(mut screen) = Screen::over(runtime, SIZE, 2.0) else { return };
    point(&mut screen, AWAY, 1.5);
    let [x, y, _, h] = rect(&screen.runtime, "row-1-song");
    let stands_out = |screen: &mut Screen| {
        let picture = screen.draw(FRAME);
        // Its title, over the artists, past the light that its cover throws. Two pixels to a point.
        let title = within(screen, &picture, [x + h + 40.0, y, 60.0, h / 2.0].map(|side| 2.0 * side));
        let lights = || title.as_chunks::<4>().0.iter().map(|p| rune::Color::srgb_u8(p[0], p[1], p[2]).luminance() + 0.05);
        lights().fold(0.0, f32::max) / lights().fold(f32::MAX, f32::min)
    };
    let usual = stands_out(&mut screen);
    screen.runtime.set_system_increased_contrast(true);
    screen.run(1.0);
    let asked = stands_out(&mut screen);
    println!("the title stands out {asked:.2} to 1 from its row, and {usual:.2} for whoever asks for nothing");
    assert!(asked > 4.4, "the title stands out {asked:.2} to 1 from its row, and {usual:.2} for whoever asks for nothing");
}

#[test]
fn a_cover_that_leans_flies_home_all_the_same() {
    let mut runtime = open(SIZE, 1.0);
    let tile = rect(&runtime, "library-tile-cover-1");
    turn(&mut runtime, "tile-1");
    settle(&mut runtime);
    let page = rect(&runtime, "library-cover");
    runtime.pointer_move(page[0] + 10.0, page[1] + 10.0);
    settle(&mut runtime);
    // With the keyboard, so that the pointer stays where it is.
    runtime.set_key_platform(KeyPlatform::Mac);
    runtime.key(KeyEvent { key: Key::Command('['), mods: Mods::CMD });
    let mut way = Vec::new();
    for _ in 0..90 {
        runtime.frame(FRAME);
        way.push(rect(&runtime, "library-tile-cover-1"));
    }
    let apart = |a: [f32; 4], b: [f32; 4]| a.iter().zip(b).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
    assert!(apart(way[0], page) < 40.0, "it set out from {:?}, the page's is at {page:?}", way[0]);
    assert!(apart(way[89], tile) < 0.5, "it came back to {:?} and not to {tile:?}", way[89]);
}

#[test]
fn a_cover_s_light_comes_out_into_the_tile_under_the_pointer_alone() {
    let _turn = TURN.lock().unwrap_or_else(|gone| gone.into_inner());
    let Some(mut screen) = Screen::over(counting(SIZE), SIZE, 1.0) else { return };
    screen.run(1.5);
    let ([first, second], before) = ([0, 1].map(|tile| rect(&screen.runtime, &format!("tile-{tile}"))), builds());
    // Right of the name and left of Play.
    let clear = |[x, y, w, h]: [f32; 4]| [x + w - 84.0, y + 6.0, 24.0, h - 12.0];
    let dark = screen.draw(FRAME);
    point(&mut screen, [first[0] + 120.0, first[1] + 28.0], 0.0);
    assert!(rests(&mut screen, before), "it is never done coming out, or built a view");
    let lit = screen.draw(FRAME);
    let other = |picture: &[u8], part| within(&screen, picture, part) != within(&screen, &dark, part);
    assert!(other(&lit, clear(first)) && !other(&lit, clear(second)));
    point(&mut screen, AWAY, 0.0);
    assert!(rests(&mut screen, before), "it is never done going back");
    assert!(screen.draw(FRAME) == dark, "something is left of it");
}

/// The pointer lies on the heading of the page that opens, where the tile was.
#[test]
fn the_lamp_of_a_tile_doesn_t_go_along_to_its_page() {
    let _turn = TURN.lock().unwrap_or_else(|gone| gone.into_inner());
    let opened = |lies: bool| {
        let mut screen = Screen::over(open(SIZE, 1.0), SIZE, 1.0)?;
        screen.runtime.update(|app, _| app.settings.heading.lands = false);
        screen.run(1.5);
        let [x, y, w, h] = rect(&screen.runtime, "tile-1");
        point(&mut screen, if lies { [x + w * 0.6, y + h / 2.0] } else { AWAY }, 0.6);
        screen.runtime.update(|app, _| app.nav.select(Route::Playlist("1".into())));
        screen.run(1.5);
        let picture = screen.draw(FRAME);
        let band = rect(&screen.runtime, "collection-band");
        Some(within(&screen, &picture, band))
    };
    assert!(opened(true) == opened(false));
}

/// A window that is covered draws nothing, and what was stirred up is no reason to.
#[test]
fn a_window_nobody_sees_asks_for_nothing_while_the_ribs_swing() {
    let _turn = TURN.lock().unwrap_or_else(|gone| gone.into_inner());
    let Some(mut screen) = drawn(open(SIZE, 1.0), [60, 40, 90]) else { return };
    let at = glass(&screen, 0.4);
    point(&mut screen, at, 0.3);
    point(&mut screen, [at[0] - 80.0, at[1]], 0.1);
    assert!(screen.gfx.moves());
    screen.runtime.update(|app, _| app.visible = false);
    screen.run(0.1);
    assert!(!screen.gfx.moves(), "it asks for frames");
}

/// The lamp lights the ground the heading's words stand on. The smallest of them, on a plate of their own, stood out
/// 3.9 to 1 from the brightest covers before there was a lamp, and 3.3 under the first one there was. The window's glass
/// is as thin as it can be set: what is behind it makes the ground brighter, and with Windows' usual glass, thinner than
/// the Mac's, a grey cover was already lit too brightly.
#[test]
fn words_can_be_read_where_the_lamp_is() {
    let _turn = TURN.lock().unwrap_or_else(|gone| gone.into_inner());
    for cover in [[20, 20, 24], [90, 90, 90], [143, 143, 143], [255, 255, 255], [40, 170, 90]] {
        let mut runtime = open(SIZE, 1.0);
        runtime.update(|app, _| app.settings.glass = *Settings::GLASS.start());
        let Some(mut screen) = drawn(runtime, cover) else { return };
        // As high as the small word over the title stands, and past all words. Three ribs of it.
        let at = glass(&screen, 0.4);
        let ground = |screen: &mut Screen| mean(&{ let picture = screen.draw(FRAME); lights(screen, &picture, [at[0] - 10.0, at[1] - 6.0, 21.0, 12.0]) });
        let dark = ground(&mut screen);
        point(&mut screen, at, 1.0);
        let lit = ground(&mut screen);
        for (what, plate, ink) in [("PLAYLIST", 0.1, 0.72), ("whose it is", 0.0, 0.72), ("what is written about it", 0.0, 0.62)] {
            let [before, now] = [dark, lit].map(|ground| contrast(ground + (1.0 - ground) * plate, ink));
            println!("{cover:?}, {what}: {before:.2} and {now:.2} to 1");
            assert!(now >= 4.5 || now > before - 0.15, "{what} stands out {now} to 1 from the light of {cover:?}, and {before} without");
        }
    }
}

/// The same for every version of what a hand does to the glass, where the heading's words stand. A crest that goes by
/// may take a little more from them than what stays there does.
#[test]
fn words_can_be_read_whatever_a_hand_does_there() {
    let _turn = TURN.lock().unwrap_or_else(|gone| gone.into_inner());
    let covers: &[[u8; 3]] = if std::env::var_os("ALL_COVERS").is_some() { &[[60, 50, 70], [143; 3], [255; 3], [40, 170, 90]] } else { &[[143; 3]] };
    for cover in covers {
        let mut runtime = open(SIZE, 1.0);
        runtime.update(|app, _| app.settings.glass = *Settings::GLASS.start());
        let Some(mut screen) = drawn(runtime, *cover) else { return };
        // Right of the short words this page has.
        let [x, y, side, _] = rect(&screen.runtime, "library-cover");
        let at = [x + side + 250.0, y + side * 0.36];
        let read = |screen: &mut Screen| {
            let picture = screen.draw(FRAME);
            let ground = mean(&lights(screen, &picture, [at[0] - 10.0, at[1] - 6.0, 21.0, 12.0]));
            contrast(ground + (1.0 - ground) * 0.1, 0.72)
        };
        for behind in Behind::ALL.iter().copied() {
            screen.runtime.update(move |app, _| app.settings.heading.behind = behind);
            point(&mut screen, AWAY, 0.7);
            let before = read(&mut screen);
            let mut passes = before;
            for step in 0..24 {
                let left = 1.0 - (step as f32 / 12.0).min(1.0);
                point(&mut screen, [at[0] - 80.0 * left, at[1] + 30.0 * left], FRAME);
                passes = passes.min(read(&mut screen));
            }
            screen.run(1.0);
            let rests = read(&mut screen);
            println!("{cover:?}, {behind:?}: {before:.2}, {passes:.2} as the hand comes and {rests:.2} under it");
            assert!(passes >= 4.0 || passes > before - 0.55, "{behind:?} takes {passes} from words that had {before} to 1 on {cover:?}");
            assert!(rests >= 4.5 || rests > before - 0.4, "{behind:?} leaves {rests} to words that had {before} to 1 on {cover:?}");
        }
    }
}

/// What a picture costs the graphics chip, and what the processor took to tell it: with the pointer away, going round
/// on the glass, and going round on the cover.
///
/// `cargo test --release --offline -p tint-rune-study --features rune/tooling what_the_pointer_costs -- --ignored --nocapture`
#[test]
#[ignore = "a measurement, not a check"]
fn what_the_pointer_costs() {
    let _turn = TURN.lock().unwrap_or_else(|gone| gone.into_inner());
    let mut runtime = open(SIZE, 2.0);
    page(&mut runtime, [60, 40, 90]);
    let Some(mut screen) = Screen::over(runtime, SIZE, 2.0) else { return };
    screen.run(1.0);
    screen.made_ahead();
    let [x, y, side, _] = rect(&screen.runtime, "library-cover");
    let places = [("away", AWAY, 0.0), ("on the glass", glass(&screen, 0.4), 90.0), ("on the cover", [x + side / 2.0, y + side / 2.0], side * 0.4)];
    let others = Behind::ALL.iter().filter(|behind| **behind != Behind::Wave);
    // Wave everywhere, the others where they are seen, and Wave once more: a computer that is busy gives itself away.
    let mut measured: Vec<_> = places.iter().map(|place| (Behind::Wave, *place)).chain(others.map(|behind| (*behind, places[1]))).collect();
    measured.push((Behind::Wave, places[1]));
    for (behind, (what, about, wide)) in measured {
        screen.runtime.update(|app, _| app.settings.heading.behind = behind);
        // A version has its shader made when it is first chosen.
        point(&mut screen, AWAY, 1.5);
        let mut first = 0.0f64;
        for step in 0..12 {
            let began = Instant::now();
            point(&mut screen, [about[0] + step as f32, about[1]], FRAME);
            first = first.max(began.elapsed().as_secs_f64() * 1000.0);
        }
        let mut turn = 0.0f32;
        let (chip, told) = screen.chip_time_as(FRAME, |runtime| {
            turn += 0.2;
            runtime.pointer_move(about[0] + wide * turn.cos(), about[1] + wide * turn.sin());
        });
        println!("{behind:?}: {chip:.2} ms, {told:.2} of it to tell, the pointer {what}; {first:.1} for the longest of the first dozen");
    }
}

/// Everything in the library that is lit under the pointer, and the ring that reaches for it: where the pointer is put,
/// as shares of what has that key, and what is seen to change there.
#[allow(clippy::type_complexity)]
const LIT: [(&str, fn(&mut Tint), &str, [f32; 2]); 8] = [
    ("a song", |app| app.nav.select(Route::Playlist("1".into())), "row-101", [0.3, 0.5]),
    ("a playlist", |app| app.nav.select(Route::Songs), "playlist-2", [0.5, 0.5]),
    ("a song on Home", |_| {}, "recent-1", [0.5, 0.5]),
    ("an album", |app| app.nav.select(Route::Albums), "album-1", [0.5, 0.5]),
    ("an artist", |_| {}, "shelf-0-card-1", [0.5, 0.5]),
    ("the days", |app| app.nav.select(Route::Stats), "listening-dots", [0.4, 0.5]),
    ("a service", |app| app.library.account = Some(Account::SignedOut(None)), "welcome-youtube", [0.6, 0.5]),
    ("the disc", |app| app.nav.show(Surface::NowPlaying), "disc", [1.1, 0.5]),
];

#[test]
fn what_the_pointer_is_on_lights_up_builds_no_view_and_goes_dark_again() {
    let _turn = TURN.lock().unwrap_or_else(|gone| gone.into_inner());
    for (what, shows, key, at) in LIT {
        let mut runtime = counting(SIZE);
        runtime.update(move |app, _| shows(app));
        let Some(mut screen) = Screen::over(runtime, SIZE, 1.0) else { return };
        screen.run(2.0);
        let ([x, y, w, h], before) = (rect(&screen.runtime, key), builds());
        let dark = screen.draw(FRAME);
        point(&mut screen, [x + w * at[0], y + h * at[1]], 0.0);
        assert!(rests(&mut screen, before), "{what}: it is never done coming out, or built a view");
        let lit = screen.draw(FRAME);
        let part = [x - 4.0, y - 4.0, w + 8.0, h + 8.0];
        assert!(within(&screen, &lit, part) != within(&screen, &dark, part), "{what} takes no notice of the pointer");
        point(&mut screen, AWAY, 0.0);
        assert!(rests(&mut screen, before), "{what}: it is never done going back");
        assert!(screen.draw(FRAME) == dark, "{what}: something is left of it");
    }
}

/// Each has a switch in Settings, but for the two services at the first start. One that is off leaves the others lit, and has the plain plate that it has with motion
/// off: the same picture, to the last pixel.
#[test]
fn each_of_them_can_be_turned_off_by_itself() {
    let _turn = TURN.lock().unwrap_or_else(|gone| gone.into_inner());
    // A song on Home has the switch of a song in a list, and an artist that of an album.
    const NONE: usize = 9;
    const SWITCH: [usize; 8] = [1, 2, 1, 3, 3, 5, NONE, 4];
    let only = |on: usize| {
        let is = |at| at == on;
        Pointer { tiles: is(0), songs: is(1), sidebar: is(2), covers: is(3), ring: is(4), stats: is(5) }
    };
    let others = |off: usize| {
        let is = |at| at != off;
        Pointer { tiles: is(0), songs: is(1), sidebar: is(2), covers: is(3), ring: is(4), stats: is(5) }
    };
    let tile: (&str, fn(&mut Tint), &str, [f32; 2]) = ("a tile", |_| {}, "tile-0", [0.6, 0.5]);
    for ((what, shows, key, at), own) in LIT.into_iter().zip(SWITCH).chain([(tile, 0)]) {
        // What the pointer changes there.
        let seen = |set: Pointer| {
            let mut runtime = counting(SIZE);
            runtime.update(move |app, _| {
                app.settings.pointer = set;
                shows(app);
            });
            let mut screen = Screen::over(runtime, SIZE, 1.0)?;
            screen.run(2.0);
            let ([x, y, w, h], before) = (rect(&screen.runtime, key), builds());
            point(&mut screen, [x + w * at[0], y + h * at[1]], 0.0);
            assert!(rests(&mut screen, before), "{what}: it never rests, or built a view");
            let picture = screen.draw(FRAME);
            Some(within(&screen, &picture, [x - 4.0, y - 4.0, w + 8.0, h + 8.0]))
        };
        let Some(all) = seen(Pointer::default()) else { return };
        assert!(seen(only(own)) == seen(Pointer::default()), "{what} wants another switch than its own");
        if own == NONE {
            continue;
        }
        let off = seen(others(own)).unwrap();
        assert!(off != all, "{what} is lit with its switch off");
        assert!(Some(off) == seen(only(NONE)), "{what} takes notice of another's switch");
    }
}

/// What a picture of those places costs the graphics chip: with motion off, when nothing is there to be lit, with the
/// pointer away, and with it going to and fro there.
///
/// `cargo test --release --offline -p tint-rune-study --features rune/tooling what_lights_up_costs -- --ignored --nocapture`
#[test]
#[ignore = "a measurement, not a check"]
fn what_lights_up_costs() {
    let _turn = TURN.lock().unwrap_or_else(|gone| gone.into_inner());
    for (what, shows, key, at) in LIT {
        let mut told = Vec::new();
        for (still, moves) in [(true, false), (false, false), (false, true), (true, false), (false, false), (false, true)] {
            let mut runtime = open(SIZE, 2.0);
            runtime.update(move |app, _| {
                app.settings.reduce_motion = still;
                shows(app);
            });
            let Some(mut screen) = Screen::over(runtime, SIZE, 2.0) else { return };
            screen.run(1.5);
            screen.made_ahead();
            let [x, y, w, h] = rect(&screen.runtime, key);
            let place = if moves { [x + w * at[0], y + h * at[1]] } else { AWAY };
            point(&mut screen, place, 0.7);
            let mut turn = 0.0f32;
            told.push(screen.chip_time_as(FRAME, |runtime| {
                turn += 0.2;
                runtime.pointer_move(place[0] + if moves { 0.2 * w.min(300.0) * turn.sin() } else { 0.0 }, place[1]);
            }));
        }
        let least = |of: usize| [0, 1].map(|one| [told[of], told[of + 3]].map(|(chip, own)| [chip, own][one]).into_iter().fold(f64::MAX, f64::min));
        let [still, away, there] = [0, 1, 2].map(least);
        println!("{what}: {:.2} ms with motion off, {:.2} with the pointer away, {:.2} there; to tell {:.2}, {:.2}, {:.2}", still[0], away[0], there[0], still[1], away[1], there[1]);
    }
}

#[test]
fn the_service_the_pointer_is_on_opens_and_the_other_steps_back() {
    for still in [false, true] {
        let mut runtime = counting(SIZE);
        runtime.update(move |app, _| {
            app.settings.reduce_motion = still;
            app.library.account = Some(Account::SignedOut(None));
        });
        settle(&mut runtime);
        let wide = |runtime: &Runtime<Tint>| ["welcome-spotify", "welcome-youtube"].map(|key| rect(runtime, key));
        let (shut, before) = (wide(&runtime), builds());
        assert_eq!(shut[0][2], shut[1][2]);
        let over = |runtime: &mut Runtime<Tint>, at: [f32; 2]| {
            runtime.pointer_move(at[0], at[1]);
            settle(runtime);
            wide(runtime)
        };
        let middle = |[x, y, w, h]: [f32; 4]| [x + w / 2.0, y + h / 2.0];
        for open in [0, 1] {
            let now = over(&mut runtime, middle(shut[open]));
            if still {
                assert_eq!(now, shut, "with motion off they move");
                continue;
            }
            let share = now[open][2] / (now[0][2] + now[1][2]);
            assert!((share - 0.56).abs() < 0.005, "{share}");
            // Neither gets higher or lower, and both together stay as wide.
            assert_eq!([now[0][3], now[1][3], now[0][0]], [shut[0][3], shut[1][3], shut[0][0]]);
            assert!((now[1][0] + now[1][2] - shut[1][0] - shut[1][2]).abs() < 0.6);
        }
        assert_eq!(over(&mut runtime, AWAY), shut);
        assert!(still || builds() == before, "it built a view");
    }
}
