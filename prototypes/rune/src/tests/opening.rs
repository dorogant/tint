//! What a window on Windows opens with: a picture the processor paints, a few tenths of a second
//! before the graphics chip is ready, and seconds before it when its driver makes the shaders anew.

use super::backdrop::{Screen, TURN, behind};
use super::*;
use rune::compose::{Compositor, CpuFrame};
use rune::render::cpu_boot::{CpuPainter, NeedsGpu, attach_text};
use tint_ui::backdrop::Backdrop;
use tint_ui::fx::Gfx;

/// A window most laptops with Windows have room for, and the pixels to a point there.
const LAPTOP: ((f32, f32), f32) = ((1374.0, 811.0), 1.25);

fn opened(set: fn(&mut Tint)) -> Runtime<Tint> {
    let mut runtime = window().headless_runtime(LAPTOP.0, Env { system_dark: true, scale: LAPTOP.1 });
    runtime.update(|app, _| set(app));
    runtime.track_marks = true;
    runtime
}

/// The window's first picture as the processor paints it: RGBA, rows from the top. Or what there
/// is in it that only the graphics chip can draw.
fn painted(set: fn(&mut Tint)) -> Result<Vec<u8>, NeedsGpu> {
    painted_by(&mut Gfx::default(), set)
}

fn painted_by(gfx: &mut Gfx, set: fn(&mut Tint)) -> Result<Vec<u8>, NeedsGpu> {
    let mut runtime = opened(set);
    attach_text(&mut runtime.text.atlas);
    runtime.frame(0.0);
    let ((width, height), scale) = LAPTOP;
    let size = ((width * scale) as u32, (height * scale) as u32);
    let mut pixels = vec![0; (size.0 * size.1 * 4) as usize];
    let mut painter = CpuPainter::new(4);
    painter.fill_masks(&mut runtime.text.atlas);
    assert!(gfx.supports_cpu(), "Rune is told that this one needn't wait for the chip");
    let mut frame = CpuFrame::new(&mut painter, &mut pixels, size, size.0 as usize * 4, false, false, 0.0, 0.0, &mut runtime);
    gfx.render_cpu(&mut frame);
    let answer = frame.finish();
    assert!(!gfx.supports_cpu(), "and that from the next one on it is wanted, at once");
    pixels.as_chunks_mut::<4>().0.iter_mut().for_each(|pixel| pixel.swap(0, 2));
    answer.map(|_| pixels)
}

fn scene(name: &str) -> fn(&mut Tint) {
    SCENES.iter().find(|scene| scene.0 == name).unwrap_or_else(|| panic!("no scene {name}")).1
}

/// Rune waits for the chip with a first picture that has anything in it the processor can't do: a
/// blur, a mask, a turned layer. The window is hidden for that long, or white after a second of it.
#[test]
fn whatever_a_window_opens_on_is_there_before_the_graphics_chip_is() {
    for name in ["home", "large", "library-loading", "library-failed", "notice-lost", "welcome", "playlist", "stats", "lyrics"] {
        if let Err(why) = painted(scene(name)) {
            panic!("{name} waits for the graphics chip: {why:?}");
        }
    }
}

/// Flat plates stand where the glass comes, about as light as that, so the window only comes alive.
#[test]
fn it_looks_like_the_window_it_becomes() {
    for name in ["home", "library-loading", "playlist"] {
        let Some(mut screen) = Screen::over(opened(scene(name)), LAPTOP.0, LAPTOP.1) else { return };
        screen.run(0.1);
        let (first, then) = (painted(scene(name)).expect("a picture"), screen.compose(0.0, true));
        let apart = apart(&first, &then);
        println!("{name}: {apart:.1} of 255 apart");
        assert!(apart < 10.0, "{name} is {apart} of 255 from what it becomes");
    }
}

/// How far two pictures' channels are from each other, of 255.
fn apart(a: &[u8], b: &[u8]) -> f32 {
    a.iter().zip(b).map(|(a, b)| f32::from(a.abs_diff(*b))).sum::<f32>() / a.len().max(1) as f32
}

/// Where they are farthest from each other, for whoever reads why a test failed on a computer they can't get to.
fn farthest(a: &[u8], b: &[u8]) -> String {
    let (most, at) = a.iter().zip(b).map(|(a, b)| a.abs_diff(*b)).zip(0..).max().unwrap_or((0, 0));
    let wide = (LAPTOP.0.0 * LAPTOP.1) as usize;
    format!("{most} of 255 in the pixel at {}, {}", at / 4 % wide, at / 4 / wide)
}

/// Direct3D may take a second over the shaders of the glass. The window stood still for it, right behind its
/// first picture: now it goes on as the processor painted it, picture after picture, and the glass comes when
/// it is made. A graphics card that goes away in the middle of it, or later, is no different.
///
/// Each picture is held against what the processor painted, and not against the card's first. A computer without a
/// graphics card draws by itself on Windows, and gets the shader Rune begins with wrong in places (anomalyco/rune#10715):
/// the page may change a little there when Rune has made its other ones, which is at any time. Nor are the pictures
/// counted. They end with the glass's thread, after one on a Mac and after many there.
#[test]
fn the_window_goes_on_flat_until_its_glass_is_made() {
    let home = scene("home");
    let mut gfx = Gfx::default();
    let first = painted_by(&mut gfx, home).expect("a picture");
    // The covers are on the card before Rune hands the window over to it.
    let on_a_card = || {
        let mut screen = Screen::over(opened(home), LAPTOP.0, LAPTOP.1)?;
        screen.run(0.1);
        Some(screen)
    };
    let Some(mut usual) = on_a_card() else { return };
    let glass = usual.render(FRAME, true);
    for how in ["at the start", "with the first card gone while it was made", "with the second one gone later"] {
        let mut screen = on_a_card().expect("there was one before");
        screen.gfx = std::mem::take(&mut gfx);
        let mut flat = screen.render(FRAME, true);
        assert!(apart(&flat, &glass) > 4.0, "{how} it is {} of 255 from its glass, which isn't there yet", apart(&flat, &glass));
        let mut pictures = 1;
        let then = loop {
            let far = apart(&first, &flat);
            assert!(far < 1.0, "{how} picture {pictures} is {far} of 255 from what the processor painted, {}", farthest(&first, &flat));
            assert!(screen.gfx.animating(), "{how} nothing asks for another after picture {pictures}, and the glass comes with one");
            if how == "with the first card gone while it was made" {
                break None;
            }
            let next = screen.render(FRAME, true);
            if screen.gfx.has_glass() {
                break Some(next);
            }
            (flat, pictures) = (next, pictures + 1);
        };
        if let Some(mut last) = then {
            println!("{how}: {pictures} pictures without it");
            // It comes out of the plates over some twenty pictures, by 9 % of its way in the quickest. The page may
            // change a little under it, too.
            let whole = apart(&flat, &glass);
            assert!(apart(&flat, &last) < 1.0, "{how} it begins {} of 255 from the plates", apart(&flat, &last));
            for _ in 0..30 {
                let next = screen.render(FRAME, true);
                // How far it has to go is another matter on each system: 5.1 of 255 on a Mac.
                let step = apart(&last, &next) / whole;
                assert!(step < 0.2, "{how} it goes {:.0} % of its way in one picture", step * 100.0);
                last = next;
            }
            assert!(apart(&last, &glass) < 0.5, "{how} it comes to {} of 255 from what it always is", apart(&last, &glass));
        }
        screen.gfx.release_gpu();
        gfx = std::mem::take(&mut screen.gfx);
    }
}

/// The glass waits for the shaders of the first page alone, and what only Now Playing has is made after that: the
/// light round the disc, the playhead's line. Without either the page is there all the same.
#[test]
fn what_another_page_has_comes_behind_the_glass() {
    let opens = |mut gfx: Gfx, soon: bool| {
        let mut screen = Screen::over(opened(scene("home")), LAPTOP.0, LAPTOP.1)?;
        screen.gfx = std::mem::take(&mut gfx);
        while !screen.gfx.has_glass() {
            screen.run(FRAME);
        }
        if !soon {
            screen.run(1.0);
        }
        tap(&mut screen.runtime, "open-player");
        screen.run(1.5);
        // A busy computer has them later, and until then the window rightly goes on.
        let began = std::time::Instant::now();
        while screen.gfx.animating() && began.elapsed().as_secs() < 60 {
            screen.run(FRAME);
        }
        assert!(!screen.gfx.animating(), "it goes on for nothing");
        Some(screen.render(FRAME, true))
    };
    let Some(whole) = opens(Gfx::default(), false) else { return };
    for soon in [true, false] {
        let mut gfx = Gfx::default();
        painted_by(&mut gfx, scene("home")).expect("a picture");
        let late = opens(gfx, soon).expect("there was one before");
        let most = whole.iter().zip(&late).map(|(whole, late)| whole.abs_diff(*late)).max();
        assert!(most <= Some(2), "with it opened {}, something is missing: {most:?} of 255", if soon { "at once" } else { "later" });
    }
}

/// The light at the edge of a switch, and the swell round what is chosen in it, are `rune-fx`'s, whose shaders are made
/// last. A plain pane as dark as that glass lies in its place until then, and they come out of it.
#[test]
fn a_switch_is_there_before_the_light_at_its_edge_is() {
    fn moving(app: &mut Tint) {
        scene("stats")(app);
    }
    fn still(app: &mut Tint) {
        scene("stats")(app);
        app.settings.reduce_motion = true;
    }
    for (how, set) in [("with motion", moving as fn(&mut Tint)), ("without it", still)] {
        let mut gfx = Gfx::default();
        painted_by(&mut gfx, set).expect("a picture");
        let Some(mut screen) = Screen::over(opened(set), LAPTOP.0, LAPTOP.1) else { return };
        screen.run(1.0);
        let whole = screen.render(FRAME, true);
        screen.gfx = gfx;
        let mut last = screen.render(FRAME, true);
        while !screen.gfx.has_glass() {
            last = screen.render(FRAME, true);
        }
        let segments = Period::ALL.map(|period| rect(&screen.runtime, &format!("period-{}", period.key())).map(|side| side * LAPTOP.1));
        let ([left, top, _, tall], [end, _, wide, _]) = (segments[0], segments[segments.len() - 1]);
        let pixel = |picture: &[u8], x: f32, y: f32| picture[(y as usize * (LAPTOP.0.0 * LAPTOP.1) as usize + x as usize) * 4 + 1];
        if how == "without it" {
            // This is the first picture with glass in it, and nothing of `rune-fx`'s is there yet. Between the last two
            // segments there are no words and no edge: only what is behind the switch, as much darker as its glass is.
            for aside in [-4.0, 0.0, 4.0] {
                let [then, now] = [&whole, &last].map(|picture| pixel(picture, end + aside, top + tall / 2.0));
                println!("{how}: {now} of 255 where it comes to {then}");
                assert!(now.abs_diff(then) <= 2, "{how} it is {now} of 255 light where it comes to {then}");
            }
        }
        // All of it and the few pixels it swells by.
        let part = |picture: &[u8]| -> Vec<u8> {
            let line = |y: usize| (left as usize - 8..(end + wide) as usize + 8).map(move |x| (x, y));
            (top as usize - 8..(top + tall) as usize + 8).flat_map(line).map(|(x, y)| pixel(picture, x as f32, y as f32)).collect()
        };
        let most = |a: &[u8], b: &[u8]| a.iter().zip(b).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0);
        let (began, mut steepest) = (std::time::Instant::now(), 0);
        let whole = part(&whole);
        let (mut last, way) = (part(&last), most(&part(&last), &whole));
        // A busy computer has them later, and until then the window rightly goes on.
        while screen.gfx.moves() && began.elapsed().as_secs() < 60 {
            let next = part(&screen.render(FRAME, true));
            steepest = steepest.max(most(&last, &next));
            last = next;
        }
        println!("{how}: {way} of 255 to go, {steepest} in the steepest picture");
        assert!(how == "without it" || steepest <= 12, "{how} it goes {steepest} of 255 in one picture");
        assert!(most(&last, &whole) <= 2, "{how} it comes to {} of 255 from what it always is", most(&last, &whole));
    }
}

/// `rune-fx` makes a shader as something is first drawn with it, and what lays the gradient over the window was made as
/// somebody chose that. The window stood still for each: for 0.6 s at the first turn of the wheel on Home, 0.2 s as the page
/// of lyrics was opened, 0.7 s in Settings and 0.4 s for the gradient, on an i7-10510U that had never seen them. All of them
/// come behind the first glass, and nothing the study can show finds one missing.
#[test]
fn no_page_has_the_window_wait_for_a_shader() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut gfx = Gfx::default();
    painted_by(&mut gfx, scene("home")).expect("a picture");
    let Some(mut screen) = Screen::over(opened(scene("home")), LAPTOP.0, LAPTOP.1) else { return };
    screen.gfx = gfx;
    while !screen.gfx.has_glass() {
        screen.run(FRAME);
    }
    // Drawn faster than time passes, a window waits for what is on its way.
    for _ in 0..4 {
        screen.render(0.1, false);
    }
    let middle = (LAPTOP.0.0 * 0.6, LAPTOP.0.1 * 0.5);
    screen.runtime.pointer_move(middle.0, middle.1);
    let mut shows = |name: &str, app: Tint| {
        // In the same window, whose last page fades out under this one: both are drawn apart from it meanwhile, in a
        // layer of another format.
        screen.runtime.update(move |shown, _| *shown = app);
        for step in [0.05, 0.3] {
            screen.render(step, false);
        }
        assert_eq!(screen.gfx.shaders_waited_for(), 0, "the window waits for a shader as it comes to {name}");
        // Further down there is more of it.
        screen.runtime.wheel(middle.0, middle.1, -500.0);
        screen.render(0.3, false);
        assert_eq!(screen.gfx.shaders_waited_for(), 0, "the window waits for a shader as the wheel is turned over {name}");
    };
    let mut after = Vec::new();
    for (name, set) in SCENES {
        let mut app = crate::fixture::app();
        // Not every playlist has a cover. The card of one without is a gradient, in a strip that fades out at its ends.
        if let Loadable::Ready(home) = &mut app.library.home {
            home.shelves.iter_mut().for_each(|shelf| shelf.cards[0].art = None);
        }
        set(&mut app);
        match app.settings.background.now.kind {
            Backdrop::Mercury => shows(name, app),
            Backdrop::Gradient => after.push((name, set)),
            // The other live ones have a thread of their own for theirs (`backdrop.rs`).
            _ => {}
        }
    }
    for (name, set) in after {
        let mut app = crate::fixture::app();
        set(&mut app);
        shows(name, app);
    }
    // And back to one that moves: on the gradient the window keeps nothing of those.
    let mut app = crate::fixture::app();
    scene("home")(&mut app);
    shows("home after the gradient", app);
}

/// Spotify says which song plays about when the glass is made. The name there was leaves then, and stood at its
/// place as well: in the picture of the window without glass, for as long as that took to fade.
#[test]
fn a_song_that_changes_while_the_glass_comes_is_named_once() {
    let mut gfx = Gfx::default();
    painted_by(&mut gfx, scene("home")).expect("a picture");
    let Some(mut screen) = Screen::over(opened(scene("home")), LAPTOP.0, LAPTOP.1) else { return };
    screen.gfx = gfx;
    let plays = |screen: &mut Screen, song: &'static str| {
        let named = move |app: &mut Tint| {
            let track = app.player.track.as_mut().expect("a song");
            (track.name, track.uri) = (song.into(), format!("spotify:track:{song}"));
        };
        screen.runtime.update(move |app, _| named(app));
    };
    plays(&mut screen, "Its name goes on for a good while");
    while !screen.gfx.has_glass() {
        screen.run(FRAME);
    }
    let end = |screen: &Screen| rect(&screen.runtime, "bar-artists").iter().step_by(2).sum::<f32>();
    let ([_, top, _, tall], long) = (rect(&screen.runtime, "bar-artists"), end(&screen));
    plays(&mut screen, "Short");
    // Three times as long as the old name takes to go, and before the glass is whole.
    screen.run(0.15);
    let picture = screen.render(FRAME, true);
    let (scale, width) = (LAPTOP.1, (LAPTOP.0.0 * LAPTOP.1) as usize);
    let (from, to) = (((end(&screen) + 10.0) * scale) as usize, (long * scale) as usize);
    assert!(to > from + 60, "the names end at {from} and at {to}");
    let line = (top * scale) as usize..((top + tall) * scale) as usize;
    let lit = line.flat_map(|y| (from..to).map(move |x| (y * width + x) * 4)).map(|at| picture[at + 1]);
    let (dark, bright) = lit.fold((255, 0), |(dark, bright), one| (one.min(dark), one.max(bright)));
    assert!(bright - dark < 24, "where the old name was it is {dark} to {bright} of 255 light");
}

/// The song that is on may pick another background a second after the window opened, when Spotify has said what it
/// is, and so may the listener. The glass is still being made then, for the background there was. The window stood
/// still for the other one's shaders as soon as it had its glass, as if nobody had seen it yet.
#[test]
fn a_background_picked_before_the_glass_is_made_is_not_waited_for() {
    let home = scene("home");
    for first in [Backdrop::Mercury, Backdrop::Gradient] {
        let mut gfx = Gfx::default();
        painted_by(&mut gfx, home).expect("a picture");
        let Some(mut screen) = Screen::over(opened(home), LAPTOP.0, LAPTOP.1) else { return };
        screen.gfx = gfx;
        screen.runtime.update(|app, _| app.settings.background = behind(first));
        screen.run(FRAME);
        assert!(!screen.gfx.has_glass(), "there is none yet for {first:?} either");
        screen.runtime.update(|app, _| app.settings.background = behind(Backdrop::Beams));
        // As many pictures as that takes, and each has to be asked for.
        while !screen.gfx.has_glass() {
            assert!(screen.gfx.animating(), "after {first:?} nothing asks for the picture the glass comes with");
            screen.run(FRAME);
        }
        assert!(!screen.gfx.backdrops_kept().contains(&Backdrop::Beams), "after {first:?} the window waited for Beams' shaders");
        while !screen.gfx.backdrops_kept().contains(&Backdrop::Beams) {
            // Once the glass has come up the next picture is asked for by a wake, and not at once.
            assert!(screen.gfx.moves(), "after {first:?} nothing asks for the picture Beams comes with");
            screen.run(FRAME);
        }
    }
}

/// How long the window stands still for its first pictures, with nothing painted before them and behind
/// what the processor painted. Optimised, by itself, and once under a name its driver hasn't seen:
/// `cargo test --release -p tint-rune-study how_long_the_first_glass_takes -- --ignored --nocapture`
#[test]
#[ignore = "a measurement, not a check"]
fn how_long_the_first_glass_takes() {
    let home = scene("home");
    let mut gfx = Gfx::default();
    painted_by(&mut gfx, home).expect("a picture");
    for (way, gfx) in [("behind the processor's picture", gfx), ("all at once", Gfx::default())] {
        let Some(mut screen) = Screen::over(opened(home), LAPTOP.0, LAPTOP.1) else { return };
        screen.gfx = gfx;
        let start = std::time::Instant::now();
        let (mut longest, mut flat, mut made) = (0.0f64, 0, None);
        for picture in 0..600 {
            let began = std::time::Instant::now();
            screen.run(FRAME);
            longest = longest.max(began.elapsed().as_secs_f64());
            if made.is_none() && screen.gfx.has_glass() {
                (flat, made) = (picture, Some(start.elapsed()));
            }
            if made.is_some_and(|made| start.elapsed() > made * 2) && picture > flat + 10 {
                break;
            }
        }
        let made = made.expect("glass").as_secs_f64();
        println!("{way}: glass after {:.0} ms and {flat} pictures without it, {:.0} ms for the longest of all", made * 1000.0, longest * 1000.0);
    }
}
