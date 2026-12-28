//! The live backgrounds, and what else only shows once it is drawn, for real: on
//! this machine's GPU, into a window that is never shown, and read back. A
//! machine with no GPU has nothing to draw them on and these say nothing there.

use super::{FRAME, builds, centre, counting, open, rect, settle, tap, to_words, turn};
use crate::board;
use crate::fixture::{Fixture, relief};
use rune::compose::{CacheTrim, Compositor, Frame};
use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
use rune::{Env, Key, KeyEvent, Mods, Runtime};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tint_ui::app::{AHEAD, Intent, MIN_SIZE, SIZE, Tint};
use tint_ui::backdrop::Backdrop;
use tint_ui::fx::{Gfx, is_slow};
use tint_ui::model::Palette;
use tint_ui::navigation::{Route, Surface};
use tint_ui::preferences::Section;
use tint_ui::settings::{Background, CoverShape, Playhead, Preset};
use tint_ui::transport::Command;

/// One at a time: several devices drawing at once only measure each other.
pub(super) static TURN: Mutex<()> = Mutex::new(());

fn live() -> impl Iterator<Item = Backdrop> {
    Backdrop::ALL.into_iter().filter(|kind| kind.is_live())
}

/// Every live kind as it is out of the box, and Chladni's other plate, which moves in a way of its own.
fn looks() -> Vec<(String, Background)> {
    let mut looks: Vec<_> = live().map(|kind| (kind.name().to_owned(), behind(kind))).collect();
    looks.push(("Chladni's aluminium plate".to_owned(), Background { physical: true, ..behind(Backdrop::Chladni) }));
    looks
}

pub(super) fn behind(kind: Backdrop) -> Background {
    let mut look = Background::default();
    look.now.kind = kind;
    look
}

/// The key of a kind's place in the picker.
fn pick(kind: Backdrop) -> String {
    format!("pick-{}", kind.name().to_lowercase().replace(' ', "-"))
}

/// A window and the GPU it is drawn on.
pub(super) struct Screen {
    gpu: Gpu,
    ui: Renderer,
    off: Offscreen,
    pub(super) gfx: Gfx,
    pub(super) runtime: Runtime<Tint>,
}

impl Screen {
    /// The background alone, filling a window of `points` at `scale`, a song playing.
    fn alone(look: &Background, points: (f32, f32), scale: f32) -> Option<Screen> {
        let mut runtime = board::backdrop().headless_runtime(points, Env { system_dark: true, scale });
        runtime.update(|app, _| app.settings.background = look.clone());
        runtime.frame(0.0);
        Screen::over(runtime, points, scale)
    }

    pub(super) fn over(mut runtime: Runtime<Tint>, points: (f32, f32), scale: f32) -> Option<Screen> {
        let gpu = Gpu::test_headless()?;
        let ui = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
        ui.attach_text(&mut runtime.text.atlas);
        // A window with a compositor is told to keep the effect slots; a bare
        // runtime drops them and the compositor finds nothing to draw.
        runtime.track_marks = true;
        let off = Offscreen::new(&gpu.device, (points.0 * scale) as u32, (points.1 * scale) as u32);
        Some(Screen { gpu, ui, off, gfx: Gfx::default(), runtime })
    }

    pub(super) fn resize(&mut self, points: (f32, f32), scale: f32) {
        self.runtime.set_viewport(points, scale);
        self.off = Offscreen::new(&self.gpu.device, (points.0 * scale) as u32, (points.1 * scale) as u32);
    }

    pub(super) fn render(&mut self, dt: f64, read: bool) -> Vec<u8> {
        self.runtime.frame(dt);
        self.compose(dt, read)
    }

    /// Draws the window as it is, `dt` after it was last drawn.
    pub(super) fn compose(&mut self, dt: f64, read: bool) -> Vec<u8> {
        let mut encoder = self.encode(dt);
        if read {
            self.off.copy(&mut encoder);
        }
        self.ui.submit(&self.gpu.queue, encoder);
        if read {
            return self.off.read(&self.gpu.device);
        }
        self.gpu.device.poll(rune::gpu::PollType::wait_indefinitely()).ok();
        Vec::new()
    }

    /// A picture of the window, told and not yet drawn.
    fn encode(&mut self, dt: f64) -> rune::gpu::CommandEncoder {
        // As Rune's window does ahead of the compositor. Without it a page has no covers.
        self.ui.upload_images(&self.gpu.device, &self.gpu.queue, self.runtime.paint_buffers_mut().images);
        let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
        let mut frame = Frame {
            device: &self.gpu.device,
            queue: &self.gpu.queue,
            encoder: &mut encoder,
            target: &self.off.view,
            format: OFFSCREEN_FORMAT,
            size: (self.off.width, self.off.height),
            dt,
            update_ms: 0.0,
            rt: &mut self.runtime,
            ui: &mut self.ui,
        };
        self.gfx.render(&mut frame);
        encoder
    }

    /// The milliseconds the graphics chip works on one picture. Two dozen are told without
    /// waiting for the first, for one at a time it mostly waits, and a chip that waits slows down.
    /// Each is handed over by itself, as a window does: a live background takes back what it wrote
    /// the last picture's numbers in, and wgpu refuses all of them when that one is still to go.
    ///
    /// Then how many milliseconds a picture the processor took to tell. Where the two are nearly
    /// one the chip waited for it, and the first is no measure of the chip.
    fn chip_time(&mut self, step: f64) -> (f64, f64) {
        self.chip_time_as(step, |_| {})
    }

    /// The same while `ahead` does something ahead of each picture.
    pub(super) fn chip_time_as(&mut self, step: f64, mut ahead: impl FnMut(&mut Runtime<Tint>)) -> (f64, f64) {
        const AT_ONCE: usize = 24;
        let once = |_| {
            let began = Instant::now();
            for _ in 0..AT_ONCE {
                ahead(&mut self.runtime);
                self.runtime.frame(step);
                let told = self.encode(step);
                self.ui.submit(&self.gpu.queue, told);
            }
            let handed = began.elapsed().as_secs_f64() * 1000.0 / AT_ONCE as f64;
            self.gpu.device.poll(rune::gpu::PollType::wait_indefinitely()).ok();
            (began.elapsed().as_secs_f64() * 1000.0 / AT_ONCE as f64, handed)
        };
        (0..8).map(once).fold((f64::MAX, f64::MAX), |least, now| if now.0 < least.0 { now } else { least })
    }

    /// The frame `dt` later, read back: RGBA, rows from the top.
    pub(super) fn draw(&mut self, dt: f64) -> Vec<u8> {
        self.render(dt, true)
    }

    /// Has what the window makes ahead once it rests, and waits for it.
    pub(super) fn made_ahead(&mut self) {
        self.ui.set_prewarm_effects(AHEAD);
        self.ui.warm_effects(&self.gpu.device);
        self.ui.bench_wait_effect_warm();
    }

    /// `seconds` of frames at the display's rate, none of them read back.
    pub(super) fn run(&mut self, seconds: f64) {
        for _ in 0..(seconds / FRAME).round() as usize {
            self.render(FRAME, false);
        }
    }

    /// Whether the study's analyzer hears the song, as it can't one that plays on another device.
    fn listen(&mut self, heard: bool) {
        self.runtime.update(|app, _| app.backend::<Fixture>().expect("the study's session").unheard = !heard);
    }

    pub(super) fn toggle_playback(&mut self) {
        self.runtime.update(|app, tx| app.send(tx, Intent::Transport(Command::TogglePlayPause)));
    }
}

/// Each pixel's brightness as the display shows it, 0 to 1, darkest first.
fn lumas(pixels: &[u8]) -> Vec<f32> {
    let mut lumas: Vec<f32> =
        pixels.as_chunks::<4>().0.iter().map(|p| (0.2126 * f32::from(p[0]) + 0.7152 * f32::from(p[1]) + 0.0722 * f32::from(p[2])) / 255.0).collect();
    lumas.sort_by(f32::total_cmp);
    lumas
}

fn mean(values: &[f32]) -> f32 {
    values.iter().sum::<f32>() / values.len().max(1) as f32
}

/// How many bytes differ between two pictures, as a share of them all.
fn changed(a: &[u8], b: &[u8]) -> f32 {
    a.iter().zip(b).filter(|(a, b)| a != b).count() as f32 / a.len().max(1) as f32
}

#[test]
fn every_live_background_is_drawn_at_full_strength_and_leaves_white_text_readable() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    for (name, look) in looks() {
        let Some(mut screen) = Screen::alone(&look, (940.0, 600.0), 1.0) else { return };
        screen.run(5.0);
        // The limits are the Mac's: under 0.2 on average, and nothing broad over
        // 0.62. A lamp or a line may pass that because it is small. Looked at over
        // a second, so one bright moment can't hide and one dark one can't flatter.
        let (mut average, mut broad, mut brightest) = (0.0f32, 0.0f32, 0.0f32);
        for _ in 0..12 {
            let lumas = lumas(&screen.draw(FRAME * 5.0));
            average += mean(&lumas) / 12.0;
            broad = broad.max(lumas[lumas.len() * 9 / 10]);
            brightest = brightest.max(lumas[lumas.len() - 1]);
        }
        assert!(average < 0.2, "{name} is {average} bright on average; white text needs it under 0.2");
        assert!(broad <= 0.62, "{name}: a tenth of the window is over {broad}");
        // A background drawn at half strength over the window's own dark (a
        // slot with square corners once was) reaches none of these.
        let reach = if look.now.kind == Backdrop::Beams { 0.6 } else { 0.3 };
        assert!(average > 0.03 && brightest > reach, "{name} is hardly there: {average} on average, {brightest} at its brightest");
    }
}

/// A picture's brightness as a whole. Every seventh pixel is enough for an average,
/// and keeps a test that looks at hundreds of them to a few seconds.
fn brightness(pixels: &[u8]) -> f32 {
    let sampled = pixels.as_chunks::<4>().0.iter().step_by(7);
    let count = sampled.len().max(1) as f32;
    sampled.map(|p| 0.2126 * f32::from(p[0]) + 0.7152 * f32::from(p[1]) + 0.0722 * f32::from(p[2])).sum::<f32>() / (255.0 * count)
}

/// The window's brightness as a whole, frame by frame, and how often it jumps:
/// a rise of more than 0.04 inside a tenth of a second is a flash.
fn flashes(means: &[f32]) -> (usize, f32) {
    let (mut count, mut steepest, mut rising) = (0, 0.0f32, false);
    for (index, now) in means.iter().enumerate().skip(6) {
        let rise = now - means[index - 6..index].iter().copied().fold(f32::MAX, f32::min);
        steepest = steepest.max(rise);
        if rise > 0.04 && !rising {
            count += 1;
        }
        rising = rise > 0.04;
    }
    (count, steepest)
}

#[test]
fn no_background_flashes_the_window_more_than_three_times_a_second() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    for (name, look) in looks() {
        let Some(mut screen) = Screen::alone(&look, (640.0, 400.0), 1.0) else { return };
        screen.run(2.0);
        // Four seconds of the made-up song: eight kicks, four snares, hats between.
        let means: Vec<f32> = (0..240).map(|_| brightness(&screen.draw(FRAME))).collect();
        let (count, steepest) = flashes(&means);
        println!("{name}: {count} flashes in four seconds, the steepest rise {steepest:.3}");
        assert!(count <= 12, "{name} flashes {count} times in four seconds; three a second is the limit");
    }
}

#[test]
fn a_background_moves_with_the_song_rests_when_it_is_paused_and_moves_again() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    for ((name, look), heard) in looks().into_iter().flat_map(|look| [(look.clone(), true), (look, false)]) {
        let name = if heard { name } else { format!("{name}, with a song nobody hears,") };
        let Some(mut screen) = Screen::alone(&look, (640.0, 400.0), 1.0) else { return };
        screen.listen(heard);
        screen.run(if heard { 2.0 } else { 3.0 });
        let (first, second) = (screen.draw(FRAME), screen.draw(FRAME * 2.0));
        assert!(changed(&first, &second) > 0.02, "{name} stands still while the song plays");
        assert!(screen.gfx.moves());

        screen.toggle_playback();
        // It glides for 2.2 s. Then nothing asks for a frame, and one drawn anyway is the same picture.
        screen.run(1.0);
        assert!(screen.gfx.moves(), "{name} stopped dead when the song was paused");
        screen.run(1.6);
        assert!(!screen.gfx.moves(), "{name} still asks for frames 2.6 s after the song was paused");
        let (resting, later) = (screen.draw(FRAME), screen.draw(1.0));
        assert_eq!(changed(&resting, &later), 0.0, "{name} moves while paused");
        assert!(mean(&lumas(&resting)) > 0.01, "{name} at rest is still a picture, not a black window");

        screen.toggle_playback();
        screen.run(0.5);
        assert!(screen.gfx.moves());
        assert!(changed(&later, &screen.draw(FRAME)) > 0.02, "{name} did not pick up again");
    }
}

/// The verse, the chorus and the verse again. On the Mac a phrase that comes back brings its own pose and colours with it
/// (Tests/BackgroundTests.swift, `themeRendering`). Neither that nor a chorus coming in may cost white words their ground.
#[test]
fn a_phrase_that_comes_back_shows_in_the_picture_and_no_part_of_a_song_flashes_or_dazzles() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    for kind in [Backdrop::Prism, Backdrop::Fluid, Backdrop::Beams, Backdrop::Car, Backdrop::Train, Backdrop::Chladni] {
        let name = kind.name();
        // Three seconds as the chorus comes in, and as many of the verse as it is known again.
        let play = |known: bool| {
            let mut screen = Screen::alone(&behind(kind), (480.0, 300.0), 1.0)?;
            screen.runtime.update(|app, _| app.backend::<Fixture>().expect("the study's session").tuneless = !known);
            let (mut means, mut pictures) = (Vec::new(), Vec::new());
            for (from, seconds) in [(15.0, 3.0), (35.2, 3.3)] {
                let generation = screen.runtime.state.player.generation;
                screen.runtime.update(|app, tx| app.send(tx, Intent::Seek { generation, position_ms: from * 1000.0 }));
                means.extend((0..(seconds / FRAME) as usize).map(|_| brightness(&screen.draw(FRAME))));
                pictures.push(screen.draw(FRAME));
            }
            Some((means, pictures))
        };
        let (Some((means, pictures)), Some((_, plain))) = (play(true), play(false)) else { return };
        let [new, known] = [0, 1].map(|at| apart(&pictures[at], &plain[at]));
        let (count, steepest) = flashes(&means);
        let (mut light, mut broad) = (0.0_f32, 0.0_f32);
        for lumas in pictures.iter().map(|picture| lumas(picture)) {
            (light, broad) = (light.max(mean(&lumas)), broad.max(lumas[lumas.len() * 9 / 10]));
        }
        println!("{name}: a new phrase moves it by {new:.4}, one that is known by {known:.4}");
        println!("  {count} flashes, the steepest rise {steepest:.3}; {light:.3} bright, a tenth over {broad:.3}");
        // It moves Prism, Fluid and Beams a lot (0.02 to 0.07 here), the other three only a little (0.0003 to 0.0023).
        // The Mac's own check asks for this much.
        assert!(new > 0.0001 && known > 0.0001, "{name} is the same picture with a phrase as without: {new}, {known}");
        assert!(count <= means.len() / 20, "{name} flashes {count} times in {} s", means.len() / 60);
        assert!(light < 0.2 && broad <= 0.62, "{name}: {light} on average, a tenth of it over {broad}");
    }
}

/// How far apart two pictures are: the mean difference in brightness of a pixel, 0 to 1.
pub(super) fn apart(a: &[u8], b: &[u8]) -> f32 {
    let light = |p: &[u8; 4]| 0.2126 * f32::from(p[0]) + 0.7152 * f32::from(p[1]) + 0.0722 * f32::from(p[2]);
    let (a, b) = (a.as_chunks::<4>().0, b.as_chunks::<4>().0);
    a.iter().zip(b).map(|(a, b)| (light(a) - light(b)).abs()).sum::<f32>() / (255.0 * a.len().max(1) as f32)
}

/// They stood still once, the beams dark and the sand lying where it was, while a song played on another device.
#[test]
fn a_song_nobody_hears_has_every_background_as_alive_as_a_quiet_passage() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    for (name, look) in looks() {
        // Light and movement over five seconds, half a second at a time: on average and at the least.
        let watch = |heard: bool| {
            let mut screen = Screen::alone(&look, (480.0, 300.0), 1.0)?;
            screen.listen(heard);
            screen.run(3.5);
            let mut last = screen.draw(FRAME);
            let (mut light, mut moved, mut least) = (0.0, 0.0, f32::MAX);
            for _ in 0..10 {
                screen.run(0.5);
                let now = screen.draw(FRAME);
                let step = apart(&last, &now);
                (light, moved, least) = (light + brightness(&now) / 10.0, moved + step / 10.0, least.min(step));
                last = now;
            }
            Some((light, moved, least))
        };
        let (Some(heard), Some(unheard)) = (watch(true), watch(false)) else { return };
        println!("{name}: light, movement and the least of it: heard {heard:.4?}, unheard {unheard:.4?}");
        assert!(unheard.0 > 0.55 * heard.0, "{name} goes dark: {} against {} with a song that is heard", unheard.0, heard.0);
        assert!(unheard.1 > 0.4 * heard.1, "{name} hardly moves: {} against {}", unheard.1, heard.1);
        assert!(unheard.2 > 0.002, "{name} lies still for half a second: {}", unheard.2);
    }
}

#[test]
fn a_song_that_begins_or_stops_to_be_heard_makes_no_flash() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    for (name, look) in looks() {
        let Some(mut screen) = Screen::alone(&look, (480.0, 300.0), 1.0) else { return };
        screen.listen(false);
        screen.run(4.0);
        let mut watch = |heard: bool, frames: usize| {
            screen.listen(heard);
            (0..frames).map(|_| brightness(&screen.draw(FRAME))).collect::<Vec<f32>>()
        };
        // Five seconds of the song: in two there may be no kick that shows, and then nothing may rise here.
        let (taken, song, lost) = (watch(true, 60), watch(true, 300), watch(false, 210));
        let [(_, taken), (_, own), (_, faded)] = [flashes(&taken), flashes(&song), flashes(&lost)];
        println!("{name}: the steepest rise is {own:.3} in the song, {taken:.3} as it is taken up and {faded:.3} once it is lost");
        // A kick is a flash of the beams; what isn't one in the song isn't one here either.
        let most = (own * 1.4).max(0.04);
        assert!(taken < most && faded < most, "{name} flashes by {taken} as the song is taken up, by {faded} as it is lost; {own} in the song");
        // Nor does it go out before it goes on by itself.
        let least = lost.iter().copied().fold(f32::MAX, f32::min);
        assert!(least > 0.4 * mean(&song), "{name} goes out for a moment: {least} against {} in the song", mean(&song));
    }
}

#[test]
fn with_motion_off_a_background_is_one_still_picture() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    for ((name, look), heard) in looks().into_iter().flat_map(|look| [(look.clone(), true), (look, false)]) {
        let Some(mut screen) = Screen::alone(&look, (640.0, 400.0), 1.0) else { return };
        screen.listen(heard);
        screen.runtime.update(|app, _| app.settings.reduce_motion = true);
        screen.run(if heard { 0.5 } else { 2.0 });
        assert!(!screen.gfx.moves(), "{name} asks for frames with motion off");
        let (first, later) = (screen.draw(FRAME), screen.draw(2.0));
        assert_eq!(changed(&first, &later), 0.0, "{name} moves with motion off");
        assert!(mean(&lumas(&first)) > 0.01, "{name} with motion off is a black window");
    }
}

/// The street beyond the car's window is lit by its signs, and those have the cover's colours. A cover without any, a pale one
/// and one of a single strong colour leave white words their ground all the same, standing at a red light and on the way.
#[test]
fn no_cover_lights_the_street_too_brightly_for_white_text() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    for (name, colors, neutral) in [
        ("grey", [0xe8_e8e8, 0xb0_b0b0, 0x70_7070, 0x30_3030], true),
        ("pale", [0xf4_e9d8, 0xd8_e4f0, 0xf0_d0d8, 0xc8_d8c0], false),
        ("green", [0x20_d060, 0x60_e020, 0x10_a080, 0x10_4020], false),
    ] {
        let Some(mut screen) = Screen::alone(&behind(Backdrop::Car), (480.0, 300.0), 1.0) else { return };
        screen.runtime.update(|app, _| {
            let art = app.player.track.as_ref().and_then(|track| track.art.clone()).expect("a song with a cover");
            app.art.set_palette(art, Palette { colors, accent: 0xaa_bbff, neutral });
        });
        let (mut average, mut brightest, mut broad) = (0.0_f32, 0.0_f32, 0.0_f32);
        for _ in 0..12 {
            // Four seconds on, in the longest steps it takes.
            (0..40).for_each(|_| drop(screen.render(0.1, false)));
            let lumas = lumas(&screen.draw(FRAME));
            average += mean(&lumas) / 12.0;
            (brightest, broad) = (brightest.max(mean(&lumas)), broad.max(lumas[lumas.len() * 9 / 10]));
        }
        println!("{name}: {average:.3} bright on average, {brightest:.3} at the most, a tenth over {broad:.3}");
        assert!(average < 0.2 && brightest < 0.23 && broad <= 0.62, "{name}: {average} on average, {brightest} at the most, a tenth of it over {broad}");
    }
}

/// Slow graphics draw the street in a third of the pixels. A drop is a few of them wide there, with a
/// lamp in it a thousand times as bright as the wall beside: it was a mosaic of light and dark squares,
/// with 361 hard steps from one pixel to the next where the same picture drawn larger had 103.
/// The car's window has many more drops, before brighter signs, and lamps in its mirror: 209 hard
/// steps drawn larger, and 874 while a drop of two pixels was all rim in one and all light in the next.
#[test]
fn a_raindrop_in_a_small_picture_is_no_mosaic() {
    let _turn = TURN.lock().unwrap_or_else(|gone| gone.into_inner());
    for (kind, most) in [(Backdrop::Train, 200), (Backdrop::Car, 500)] {
        let Some(mut screen) = Screen::alone(&behind(kind), (480.0, 300.0), 1.0) else { return };
        screen.run(4.0);
        let shown = screen.draw(FRAME);
        let light = |at: usize| {
            let p = &shown[at * 4..];
            (0.2126 * f32::from(p[0]) + 0.7152 * f32::from(p[1]) + 0.0722 * f32::from(p[2])) / 255.0
        };
        let is_step = |at: &usize| (light(*at) - light(at + 1)).abs().max((light(*at) - light(at + 480)).abs()) > 0.3;
        let steps = (0..299 * 480).filter(|at| at % 480 < 479).filter(is_step).count();
        println!("{}: {steps} hard steps", kind.name());
        assert!(steps < most, "{}: {steps} hard steps between a pixel and the next", kind.name());
    }
}

/// The time of day is a choice about a picture that is there. It gets dark and light again in it, and paused it is dark
/// at once; a window that opens at night doesn't begin in the evening.
#[test]
fn night_comes_over_the_train_without_a_jump() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let choose = |screen: &mut Screen, night: bool| screen.runtime.update(|app, _| app.settings.background.night = night);
    let Some(mut screen) = Screen::alone(&behind(Backdrop::Train), (480.0, 300.0), 1.0) else { return };
    screen.run(1.0);
    let evening = brightness(&screen.draw(FRAME));
    let mut last = evening;
    for night in [true, false] {
        choose(&mut screen, night);
        for frame in 0..108 {
            let now = brightness(&screen.draw(FRAME));
            assert!((now - last).abs() < 0.008, "from {last} to {now} at frame {frame}, to the night: {night}");
            last = now;
        }
        assert_eq!(night, last < evening * 0.85, "{last} after {evening}, to the night: {night}");
    }
    screen.toggle_playback();
    screen.run(3.0);
    let paused = brightness(&screen.draw(FRAME));
    choose(&mut screen, true);
    let dark = brightness(&screen.draw(FRAME));
    assert!(dark < paused * 0.85 && brightness(&screen.draw(1.0)) == dark, "{dark} after {paused}");
    let opened = Screen::alone(&Background { night: true, ..behind(Backdrop::Train) }, (480.0, 300.0), 1.0).map(|mut screen| brightness(&screen.draw(FRAME)));
    assert!(opened.is_some_and(|light| light < evening * 0.85), "it opens as bright as {opened:?}, and the evening is {evening}");
}

/// Rune's clocks part when a window rests: the app's goes on, and the one things move by hardly does.
#[test]
fn a_press_sends_its_wave_across_a_window_that_has_long_been_at_rest() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let pressed = |rested: f64| {
        let mut runtime = open(SIZE, 1.0);
        runtime.update(|app, _| app.settings.background = behind(Backdrop::Gradient));
        runtime.frame_after_gap(rested);
        let mut screen = Screen::over(runtime, SIZE, 1.0)?;
        screen.run(0.5);
        tap(&mut screen.runtime, "play");
        screen.run(0.3);
        Some(screen.draw(FRAME))
    };
    let (Some(soon), Some(late)) = (pressed(0.1), pressed(60.0)) else { return };
    let differs = changed(&soon, &late);
    assert!(differs < 0.01, "{:.1} % of the window look otherwise after a minute's rest", differs * 100.0);
}

/// It bends what it crosses. Where its slot is drawn apart from the window, as whatever fades in
/// is, there is nothing to bend, and a third of the window was black for a moment.
#[test]
fn the_wave_of_a_press_hides_none_of_the_window_it_crosses() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    for surface in [Surface::Library, Surface::NowPlaying] {
        let mut runtime = open(SIZE, 1.0);
        runtime.update(|app, _| {
            app.settings.background = behind(Backdrop::Gradient);
            app.nav.show(surface);
        });
        let Some(mut screen) = Screen::over(runtime, SIZE, 1.0) else { return };
        screen.run(1.0);
        let before = mean(&lumas(&screen.draw(FRAME)));
        tap(&mut screen.runtime, "play");
        for moment in 1..=10 {
            screen.run(0.1);
            let now = mean(&lumas(&screen.draw(FRAME)));
            assert!(now > before * 0.95, "{:.1} s into the wave over {surface:?} the window has {:.0} % of its light", moment as f64 / 10.0, now / before * 100.0);
        }
    }
}

/// Has the window go over to another background, and says what `see` makes of every picture on the way: of the one
/// before it, and on until three quarters of a second after the new one was there. Direct3D takes its time over the
/// shaders of one that wasn't seen yet.
fn over_to<T>(screen: &mut Screen, kind: Backdrop, see: impl Fn(&Screen, &[u8]) -> T) -> Vec<T> {
    let before = screen.draw(FRAME);
    let mut seen = vec![see(screen, &before)];
    screen.runtime.update(move |app, tx| {
        tx.animated();
        app.settings.background = behind(kind);
    });
    let there: Vec<Backdrop> = Some(kind).filter(|kind| kind.is_live()).into_iter().collect();
    let (chosen, mut since) = (Instant::now(), 0);
    while since < 45 {
        let pixels = screen.draw(FRAME);
        seen.push(see(screen, &pixels));
        since = if screen.gfx.backdrops_kept() == there { since + 1 } else { 0 };
        assert!(chosen.elapsed() < Duration::from_secs(120), "{kind:?} isn't there after two minutes");
    }
    seen
}

/// How far each has come on the straight way from the first colour to the last, and how far it is beside it, in steps
/// of a channel's 255.
fn way(seen: &[[f32; 3]]) -> Vec<(f32, f32)> {
    let from_first = |now: [f32; 3]| [0, 1, 2].map(|channel| now[channel] - seen[0][channel]);
    let long = |way: [f32; 3]| way.iter().map(|side| side * side).sum::<f32>().sqrt();
    let whole = from_first(seen[seen.len() - 1]);
    let ahead = whole.map(|side| side / long(whole));
    let come = |now: &[f32; 3]| {
        let gone = from_first(*now);
        let come = (0..3).map(|channel| gone[channel] * ahead[channel]).sum::<f32>();
        (come, long([0, 1, 2].map(|channel| gone[channel] - come * ahead[channel])))
    };
    seen.iter().map(come).collect()
}

/// The one that came and the one that went both lay over the window's own dark, each at its share of its strength, and
/// half way a quarter of that dark was seen. From the gradient to a live one whose shaders had to be made, which shows
/// the gradient's last picture until then, the window went dark and came back before anything of the new one was there.
#[test]
fn nothing_but_the_two_shows_as_one_background_gives_way_to_another() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut runtime = open(SIZE, 1.0);
    runtime.update(|app, _| app.settings.background = behind(Backdrop::Gradient));
    let Some(mut screen) = Screen::over(runtime, SIZE, 1.0) else { return };
    // With the song paused each is a still picture, and all that changes is how much there is of it.
    screen.toggle_playback();
    screen.run(3.0);
    let mut last = Backdrop::Gradient;
    for kind in [Backdrop::Fluid, Backdrop::Gradient, Backdrop::Mercury, Backdrop::Fluid] {
        // Beside the panes, where nothing lies on it.
        let seen = over_to(&mut screen, kind, |screen, pixels| shade(&within(screen, pixels, [0.0, 0.0, 90.0, 50.0])));
        let way = way(&seen);
        let whole = way[way.len() - 1].0;
        let mut most = 0.0f32;
        for (picture, (come, beside)) in way.iter().enumerate() {
            most = most.max(*come);
            // A live one drifts by three as it comes to rest. The dark took away six even where the shaders are made at once.
            assert!(
                *come > most - 4.5 && *beside < 4.5,
                "from {last:?} to {kind:?} picture {picture} of {} is {come:.0} of {whole:.0} steps on after {most:.0}, \
                 and {beside:.0} beside the way: {:.0?} between {:.0?} and {:.0?}",
                seen.len(), seen[picture], seen[0], seen[seen.len() - 1],
            );
        }
        last = kind;
    }
}

/// The panes and the toolbar's glass once went on showing the last background for a third of a
/// second, and turned when all that was beside them had.
#[test]
fn glass_shows_the_next_background_as_soon_as_the_window_beside_it() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut runtime = open(SIZE, 1.0);
    runtime.update(|app, _| app.settings.background = behind(Backdrop::Mercury));
    let search = rect(&runtime, "search-focus");
    // Beside the panes, through the page's between its heading and its edge, and through the
    // field to search in, past its words.
    let places = [[0.0, 0.0, 90.0, 50.0], [900.0, 70.0, 380.0, 40.0], [search[0] + search[2] * 0.6, search[1] + 6.0, search[2] * 0.3, search[3] - 12.0]];
    let Some(mut screen) = Screen::over(runtime, SIZE, 1.0) else { return };
    screen.run(1.0);
    for kind in [Backdrop::Gradient, Backdrop::Mercury, Backdrop::Gradient] {
        screen.run(1.0);
        let seen = over_to(&mut screen, kind, |screen, pixels| places.map(|place| shade(&within(screen, pixels, place))));
        let [beside, pane, clear] = [0, 1, 2].map(|at| {
            let seen: Vec<_> = seen.iter().map(|places| places[at]).collect();
            let way = way(&seen);
            let whole = way[way.len() - 1].0;
            assert!(whole > 20.0, "{kind:?} looks like the last one at the {at}. place");
            way.into_iter().map(|(come, _)| come / whole).collect::<Vec<_>>()
        });
        let half = beside.iter().position(|come| *come >= 0.5).expect("it is there at the end");
        let [beside, pane, clear] = [beside, pane, clear].map(|come| come[half] * 100.0);
        for (place, come) in [("a pane", pane), ("clear glass", clear)] {
            let apart = (beside - come).abs();
            assert!(apart < 35.0, "{beside:.0} % of {kind:?} are there beside the panes, and {come:.0} % through {place}");
        }
    }
}

/// The pane the words lie on beside the player has a blurred picture of its own, made with the first live background
/// after the gradient. That one came in over nothing, and the pane was black in one frame and dark for a third of a second.
/// And the kind itself, which is made anew after the gradient, came in out of the dark: Train, which takes the longest,
/// when the gradient had been gone for a third of a second.
#[test]
fn from_the_gradient_to_a_live_background_there_is_no_dark_moment() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    for kind in [Backdrop::Mercury, Backdrop::Prism, Backdrop::Train] {
        let mut runtime = open(SIZE, 1.0);
        runtime.update(|app, _| app.settings.background = behind(Backdrop::Gradient));
        tap(&mut runtime, "open-player");
        let Some(mut screen) = Screen::over(runtime, SIZE, 1.0) else { return };
        screen.run(1.0);
        // The strip over the page, and along the pane's right edge, past the words.
        let [x, y, w, h] = rect(&screen.runtime, "stage-slab");
        let places = [[0.0, 0.0, SIZE.0, 10.0], [x + w - 12.0, y + h * 0.2, 8.0, h * 0.6]];
        let light = |screen: &Screen, pixels: &[u8]| places.map(|place| mean(&shade(&within(screen, pixels, place))));
        let before = screen.compose(0.0, true);
        let mut seen = vec![light(&screen, &before)];
        screen.runtime.update(|app, tx| {
            tx.animated();
            app.settings.background = behind(kind);
        });
        // A thread makes the kind, and has the time it would have beside a window.
        seen.extend((0..70).map(|_| {
            let next = Instant::now() + Duration::from_secs_f64(FRAME);
            let pixels = screen.draw(FRAME);
            std::thread::sleep(next.saturating_duration_since(Instant::now()));
            light(&screen, &pixels)
        }));
        for (at, place) in ["the window", "the words' pane"].into_iter().enumerate() {
            let seen: Vec<f32> = seen.iter().map(|light| light[at]).collect();
            let (ends, least) = (seen[0].min(seen[70]), seen.iter().copied().fold(f32::MAX, f32::min));
            assert!(least > ends * 0.75, "to {kind:?} {place} is as dark as {least} of 255 on the way from {} to {}: {seen:.0?}", seen[0], seen[70]);
        }
    }
}

/// The gradient has to give way again while what was there before it is still to be seen, as when somebody goes through
/// the picker quickly. It was gone from one picture to the next, and back once the first one's remains were.
#[test]
fn the_gradient_goes_softly_too_when_it_was_only_coming() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut runtime = open(SIZE, 1.0);
    runtime.update(|app, _| app.settings.background = behind(Backdrop::Mercury));
    let Some(mut screen) = Screen::over(runtime, SIZE, 1.0) else { return };
    screen.run(1.0);
    let mut seen = Vec::new();
    for (kind, pictures) in [(Backdrop::Gradient, 12), (Backdrop::Fluid, 30)] {
        screen.runtime.update(move |app, tx| {
            tx.animated();
            app.settings.background = behind(kind);
        });
        seen.extend((0..pictures).map(|_| {
            let pixels = screen.draw(FRAME);
            // Over the page, where nothing lies on the background.
            mean(&lumas(&within(&screen, &pixels, [SIZE.0 * 0.72, 2.0, SIZE.0 * 0.14, 6.0])))
        }));
    }
    let (least, most) = seen.iter().fold((f32::MAX, 0.0f32), |(least, most), light| (least.min(*light), most.max(*light)));
    let step = seen.windows(2).map(|two| (two[0] - two[1]).abs()).fold(0.0, f32::max);
    assert!(most - least > 0.1 && step < 0.3 * (most - least), "{step} of {least} to {most} from one picture to the next: {seen:.3?}");
}

/// Another background fades in over a third of a second, and all that shows it goes with it. A place that differs in one
/// picture by far more than in the two before and after it has jumped. The pane the words lie on did, and the glass of the
/// line being sung: over a live background they are made of something else than over the gradient. The toolbar's pills did
/// when the last background had gone, for a page darkens a live one and not the gradient. And the pane did once more as its
/// own turn ended, with a background that had to be made first still on its way in.
#[test]
fn nothing_on_the_player_jumps_as_one_background_gives_way_to_another() {
    const SIDE: usize = 10;
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    for (page, from, to) in ["open-player", "bar-lyrics"].into_iter().flat_map(|page| {
        [(page, Backdrop::Gradient, Backdrop::Prism), (page, Backdrop::Prism, Backdrop::Gradient)]
    }) {
        let mut runtime = open(MIN_SIZE, 1.0);
        runtime.update(move |app, _| app.settings.background = behind(from));
        turn(&mut runtime, page);
        let Some(mut screen) = Screen::over(runtime, MIN_SIZE, 1.0) else { return };
        screen.run(1.0);
        let across = screen.off.width as usize / SIDE;
        // The colour of each place, `SIDE` points a side.
        let places = |screen: &mut Screen| -> Vec<[f32; 3]> {
            let pixels = screen.draw(FRAME);
            let at = |x: usize, y: usize| shade(&within(screen, &pixels, [x, y, SIDE, SIDE].map(|side| side as f32)));
            (0..screen.off.height as usize / SIDE).flat_map(|y| (0..across).map(move |x| (x * SIDE, y * SIDE))).map(|(x, y)| at(x, y)).collect()
        };
        let mut seen: Vec<_> = (0..3).map(|_| places(&mut screen)).collect();
        screen.runtime.update(move |app, tx| {
            tx.animated();
            app.settings.background = behind(to);
        });
        seen.extend((0..40).map(|_| places(&mut screen)));
        let step = |at: usize, place: usize| -> f32 {
            seen[at][place].iter().zip(seen[at + 1][place]).map(|(before, after)| (before - after).abs()).sum()
        };
        for at in 2..seen.len() - 3 {
            let jumps = |place: &usize| {
                let beside = [at - 2, at - 1, at + 1, at + 2].into_iter().map(|at| step(at, *place)).fold(0.0, f32::max);
                step(at, *place) > 2.5 * beside + 10.0
            };
            let jumped = (0..seen[0].len()).filter(jumps).count();
            assert!(jumped < 15, "{jumped} of {} places jump in picture {} from {from:?} to {to:?} on {page}", seen[0].len(), at - 1);
        }
    }
}

/// Reduce Transparency on a Mac, Transparency Effects switched off in Windows. The Mac app's glass is the
/// system's, which sees to it by itself. Here glass is a plate as long as it is asked for.
#[test]
fn nothing_shows_through_what_words_stand_on_while_the_system_asks_for_that() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let runtime = open(SIZE, 1.0);
    let (search, bar) = (rect(&runtime, "search-focus"), rect(&runtime, "bar"));
    // A page between its heading and its edge, the field to search in past its words, and the bar before
    // its first button.
    let places = [
        ("a page", [900.0, 70.0, 380.0, 40.0]),
        ("the toolbar", [search[0] + search[2] * 0.6, search[1] + 6.0, search[2] * 0.3, search[3] - 12.0]),
        ("the bar", [bar[0] + 2.0, bar[1] + 24.0, 10.0, bar[3] - 48.0]),
    ];
    let Some(mut screen) = Screen::over(runtime, SIZE, 1.0) else { return };
    for asked in [false, true, false] {
        screen.runtime.set_system_reduced_transparency(asked);
        let [one, other] = [Backdrop::Mercury, Backdrop::Gradient].map(|kind| {
            screen.runtime.update(|app, _| app.settings.background = behind(kind));
            screen.run(1.0);
            let pixels = screen.draw(FRAME);
            places.map(|(_, place)| within(&screen, &pixels, place))
        });
        for (at, (name, _)) in places.iter().enumerate() {
            assert_eq!(one[at] == other[at], asked, "what is behind the window in {name}, with transparency to be reduced: {asked}");
        }
    }
}

/// Covers lie under the bar in the Library, and none over Lyrics or behind a bar that fades. Its glass
/// went from the one colour to the other between two frames: at the first as Now Playing opened and
/// on the way to Lyrics, and two thirds of a second after Now Playing was closed.
#[test]
fn the_bars_glass_turns_and_never_jumps() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    for kind in [Backdrop::Gradient, Backdrop::Mercury] {
        let mut runtime = open(SIZE, 1.0);
        runtime.update(|app, _| app.settings.background = behind(kind));
        // Between the song and the volume, where nothing is written.
        let ([_, y, _, h], song, volume) = (rect(&runtime, "bar"), rect(&runtime, "bar-song"), rect(&runtime, "mute"));
        let left = song[0] + song[2] + 12.0;
        let place = [left, y + h * 0.2, volume[0] - left - 8.0, h * 0.6];
        let Some(mut screen) = Screen::over(runtime, SIZE, 1.0) else { return };
        screen.run(1.0);
        for press in ["open-player", "back", "bar-lyrics", "bar-lyrics"] {
            let mut seen = vec![{
                let pixels = screen.compose(0.0, true);
                shade(&within(&screen, &pixels, place))
            }];
            tap(&mut screen.runtime, press);
            // A button lights up under a pointer that stays on it, and says what it does.
            screen.runtime.pointer_move(SIZE.0 / 2.0, 200.0);
            seen.extend((0..60).map(|_| {
                let pixels = screen.draw(FRAME);
                shade(&within(&screen, &pixels, place))
            }));
            let steps = seen.windows(2).map(|pair| (0..3).map(|c| (pair[1][c] - pair[0][c]).abs()).fold(0.0, f32::max));
            // For the first third of a second one page gives way to the other, and the bar with it. It is
            // there before, but for the one on Now Playing, and after.
            let there = |at: usize| at > 20 || (at == 0 && press != "back");
            let (at, most) = steps.enumerate().filter(|(at, _)| there(*at)).fold((0, 0.0), |most, now| if now.1 > most.1 { now } else { most });
            assert!(most < 4.0, "{kind:?}, {press}: its colour jumps by {most} of 255 at frame {at}");
        }
    }
}

/// Each had a panel of its own, and as one went and the other came there was none for a moment: over the
/// gradient the window was up to half as light again for a third of a second.
#[test]
fn over_the_gradient_now_playing_and_the_lyrics_lie_on_one_panel() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut runtime = open(SIZE, 1.0);
    runtime.update(|app, _| app.settings.background = behind(Backdrop::Gradient));
    turn(&mut runtime, "bar-lyrics");
    // Left of the words and over the cover, where nothing is on either.
    let [x, y, ..] = rect(&runtime, "lyrics-page");
    let place = [x + 240.0, y + 36.0, 24.0, 24.0];
    let Some(mut screen) = Screen::over(runtime, SIZE, 1.0) else { return };
    screen.run(1.0);
    for page in [Surface::NowPlaying, Surface::Lyrics] {
        let light = |screen: &Screen, pixels: &[u8]| mean(&shade(&within(screen, pixels, place)));
        let before = screen.compose(0.0, true);
        let mut seen = vec![light(&screen, &before)];
        if page == Surface::Lyrics { to_words(&mut screen.runtime) } else { tap(&mut screen.runtime, "open-player") }
        seen.extend((0..40).map(|_| {
            let pixels = screen.draw(FRAME);
            light(&screen, &pixels)
        }));
        let (ends, most) = (seen[0].max(seen[40]), seen.iter().copied().fold(0.0, f32::max));
        assert!(most < ends + 2.0, "to {page:?} it gets as light as {most} of 255, where it is {} and {}", seen[0], seen[40]);
    }
}

/// A file of the listener's own has no cover, and its page no light of one. That was gone from one picture to the
/// next, and there again as suddenly with the song after it, while the colours round the page took a second.
#[test]
fn the_light_of_a_cover_goes_and_comes_softly_where_a_song_has_none() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut runtime = open(SIZE, 1.0);
    runtime.update(|app, tx| {
        app.settings.background = behind(Backdrop::Gradient);
        app.nav.show(Surface::NowPlaying);
        // Its cover is red, which is far from the window's own colours.
        app.send(tx, Intent::Transport(Command::Next));
    });
    settle(&mut runtime);
    let [x, y, ..] = rect(&runtime, "ground");
    let art = runtime.state.player.track.as_ref().and_then(|track| track.art.clone());
    let Some(mut screen) = Screen::over(runtime, SIZE, 1.0) else { return };
    screen.run(2.0);
    let light = |screen: &mut Screen| {
        let pixels = screen.draw(FRAME);
        shade(&within(screen, &pixels, [x + 30.0, y + 60.0, 24.0, 24.0]))
    };
    let far = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).map(|(a, b)| (a - b).abs()).sum::<f32>();
    for art in [None, art] {
        let mut seen = vec![light(&mut screen)];
        screen.runtime.update(|app, _| {
            app.player.generation += 1;
            app.player.track.as_mut().expect("a song").art = art;
        });
        seen.extend((0..90).map(|_| light(&mut screen)));
        let (all, most) = (far(seen[0], seen[90]), seen.windows(2).map(|two| far(two[0], two[1])).fold(0.0, f32::max));
        assert!(all > 20.0 && most < all * 0.2, "of {all} it goes {most} from one picture to the next: {seen:.0?}");
    }
}

/// Where the visualizer is the playhead's line it is drawn once while a song plays, and while that stands as a pale strip
/// with a bright one over it. Rune had the first fade into the second: with every pause the whole song lit up.
#[test]
fn a_pause_lights_nothing_of_the_song_that_is_still_to_come() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut runtime = open(SIZE, 1.0);
    runtime.update(|app, _| (app.settings.background, app.settings.cover) = (behind(Backdrop::Gradient), CoverShape::Card));
    turn(&mut runtime, "open-player");
    let Some(mut screen) = Screen::over(runtime, SIZE, 1.0) else { return };
    screen.toggle_playback();
    screen.run(1.5);
    let [x, y, w, h] = rect(&screen.runtime, "stage-playhead");
    let light = |screen: &mut Screen| {
        let pixels = screen.draw(FRAME);
        mean(&lumas(&within(screen, &pixels, [x + w * 0.5, y, w * 0.45, h])))
    };
    let playing: Vec<f32> = (0..10).map(|_| light(&mut screen)).collect();
    screen.toggle_playback();
    let paused: Vec<f32> = (0..90).map(|_| light(&mut screen)).collect();
    // What the bars add to the window behind them, which they have sunk to in the end.
    let most = |lights: &[f32]| lights.iter().copied().fold(0.0, f32::max) - paused[89];
    assert!(most(&playing) > 0.005 && most(&paused) < most(&playing) * 1.2, "{playing:.3?}, and after the pause {paused:.3?}");
}

/// The playhead's caret was a lens once, and jumped from a dull pill to lit glass as its page landed.
#[test]
fn the_playhead_fades_with_its_page_and_never_jumps() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    for (kind, design) in [(Backdrop::Mercury, Playhead::Dots), (Backdrop::Beams, Playhead::Ridge), (Backdrop::Gradient, Playhead::Mercury)] {
        let mut runtime = open(SIZE, 1.0);
        runtime.update(|app, _| {
            (app.settings.background, app.settings.playhead) = (behind(kind), design);
            // Near the song's end, where the cover doesn't cross it on its way to the bar and back.
            app.player.clock.position_ms = app.player.duration_ms() * 0.9;
        });
        turn(&mut runtime, "open-player");
        let caret = rect(&runtime, "wave-caret");
        let Some(mut screen) = Screen::over(runtime, SIZE, 1.0) else { return };
        screen.run(1.0);
        for press in ["back", "open-player"] {
            let mut last = screen.compose(0.0, true);
            tap(&mut screen.runtime, press);
            for frame in 1..=40 {
                let next = screen.draw(FRAME);
                let step = apart(&within(&screen, &last, caret), &within(&screen, &next, caret));
                assert!(step < 0.1, "{kind:?}, {press}: it changes by {step} at frame {frame}");
                last = next;
            }
        }
    }
}

/// Of a song that nobody has heard here yet there are low hills and a caret. The song's own shape comes into being behind
/// the caret and stands over them, and what is after it stays as low and as pale as it was. Paused, all of it rests.
#[test]
fn a_song_is_drawn_into_its_line_as_it_is_heard_for_the_first_time() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut runtime = counting(SIZE);
    runtime.update(|app, _| {
        (app.settings.background.now.kind, app.settings.playhead) = (Backdrop::Gradient, Playhead::Ridge);
        // Each line of the words is a view.
        app.settings.split_lyrics = false;
        app.nav.show(Surface::NowPlaying);
        relief::known(app, 0.0);
    });
    settle(&mut runtime);
    let [x, y, w, _] = rect(&runtime, "progress-stage");
    let caret = |screen: &Screen| centre(&screen.runtime, "wave-caret");
    let Some(mut screen) = Screen::over(runtime, SIZE, 1.0) else { return };
    screen.run(0.2);
    let from = caret(&screen);
    let silent = screen.draw(FRAME);
    screen.toggle_playback();
    screen.run(1.0);
    let built = builds();
    // Twenty seconds of it, ten pictures to each.
    (0..200).for_each(|_| drop(screen.render(0.1, false)));
    assert!(builds() - built <= 1, "{} views for a line that grows", builds() - built);
    let loud = screen.draw(FRAME);
    let to = caret(&screen);
    assert!(to - from > 50.0, "the song went from {from} to {to}");
    // Over the foot, clear of the caret's light at both ends.
    let light = |pixels: &[u8], left: f32, right: f32| mean(&lumas(&within(&screen, pixels, [left, y + 16.0, right - left, 14.0])));
    let heard = light(&loud, from + 4.0, to - 27.0) - light(&silent, from + 27.0, to);
    assert!(heard > 0.15, "what was heard is lighter by {heard}");
    for (left, right) in [(x + 8.0, from - 27.0), (to + 27.0, x + w - 8.0)] {
        // The hills drift while it plays.
        let other = light(&loud, left, right) - light(&silent, left, right);
        assert!(other.abs() < 0.02, "from {left} to {right}, where nobody heard it, it is lighter by {other}");
    }
    screen.toggle_playback();
    screen.run(2.0);
    assert!(!screen.gfx.animating() && !screen.runtime.animating(), "it goes on with the song paused");
    assert_eq!(screen.draw(FRAME), screen.draw(0.3));
}

/// Where the playhead's design is chosen, a sample of each is there in its colours, moves with the music and builds
/// no view for that. Tint hears the song for them, and only while that page is open.
#[test]
fn the_samples_of_the_playheads_designs_move_with_the_music() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut runtime = counting(SIZE);
    runtime.update(|app, _| {
        app.settings.background.now.kind = Backdrop::Gradient;
        app.settings.visualizer.shown = false;
    });
    settle(&mut runtime);
    let Some(mut screen) = Screen::over(runtime, SIZE, 1.0) else { return };
    screen.toggle_playback();
    screen.run(0.5);
    assert!(!screen.runtime.state.moves_with_music(), "nothing on Home needs to hear the song");
    screen.runtime.update(|app, tx| app.open_settings(Some(Section::Visualizer), tx));
    // The shaders of five of them are made meanwhile, one after the other.
    screen.run(2.0);
    assert!(screen.runtime.state.moves_with_music(), "nobody listens to the song for them");
    let sample = |screen: &Screen, design: &Playhead| {
        let [x, y, w, _] = rect(&screen.runtime, &format!("playhead-{}", design.label().to_lowercase()));
        [x + 12.0, y + 7.0, w - 24.0, 46.0]
    };
    let places: Vec<_> = Playhead::ALL.iter().map(|design| sample(&screen, design)).collect();
    // A driver that has other things to do takes longer, some tenths of a second for each. The plain line that
    // stands in for a design until then has a caret as well, but stands still.
    let (began, mut last) = (Instant::now(), screen.draw(0.1));
    loop {
        let picture = screen.draw(0.13);
        let plays = |place: &[f32; 4]| {
            let (before, now) = (within(&screen, &last, *place), within(&screen, &picture, *place));
            *lumas(&now).last().unwrap() > 0.9 && changed(&before, &now) > 0.01
        };
        if places.iter().all(plays) {
            break;
        }
        last = picture;
        assert!(began.elapsed().as_secs() < 120, "a design never gets its shader");
    }
    let built = builds();
    let pictures: Vec<_> = (0..5).map(|_| screen.draw(0.13)).collect();
    assert!(builds() - built <= 1, "{} views for what the music moves", builds() - built);
    for (design, place) in Playhead::ALL.iter().zip(&places) {
        let seen: Vec<_> = pictures.iter().map(|picture| within(&screen, picture, *place)).collect();
        assert!(*lumas(&seen[0]).last().unwrap() > 0.9, "{design:?} has no caret");
        let still = seen.windows(2).map(|pair| changed(&pair[0], &pair[1])).fold(1.0, f32::min);
        assert!(still > 0.01, "{design:?} stands still while a song plays: {still}");
    }
    screen.toggle_playback();
    screen.run(3.0);
    assert!(!screen.gfx.animating() && !screen.runtime.animating(), "they go on with the song paused");
    let (now, later) = (screen.draw(FRAME), screen.draw(0.3));
    for (design, place) in Playhead::ALL.iter().zip(&places) {
        assert_eq!(within(&screen, &now, *place), within(&screen, &later, *place), "{design:?} moves with nothing playing");
    }
    screen.toggle_playback();
    tap(&mut screen.runtime, "settings-close");
    assert!(!screen.runtime.state.moves_with_music(), "it is still listened to with the page closed");
}

/// It was made for what is under it or for the bare background, and with the controls away it was another
/// from one picture to the next, up to 23 of 255 lighter, while what is under it took ten to fade.
#[test]
fn the_glass_round_the_sung_line_stays_as_it_is_when_the_controls_go_and_come() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    for (kind, page) in [(Backdrop::Fluid, "open-player"), (Backdrop::Train, "bar-lyrics"), (Backdrop::Gradient, "open-player")] {
        let mut runtime = open(SIZE, 1.0);
        runtime.update(|app, _| app.settings.background = behind(kind));
        turn(&mut runtime, page);
        let Some(mut screen) = Screen::over(runtime, SIZE, 1.0) else { return };
        screen.run(1.0);
        // Between the last word and the round end of the glass.
        let light = |screen: &Screen, pixels: &[u8]| {
            let glass = if kind.is_live() { "stage-sung" } else { "stage-sung-plain" };
            let ([x, y, w, h], _) = screen.runtime.presented(glass).expect("the glass");
            (mean(&lumas(&within(screen, pixels, [x + w - 30.0, y + h / 2.0 - 6.0, 16.0, 12.0]))), y)
        };
        let first = screen.compose(0.0, true);
        let mut last = light(&screen, &first);
        for away in [true, false] {
            if away {
                tap(&mut screen.runtime, "tv-mode");
            } else {
                screen.runtime.key(KeyEvent { key: Key::Escape, mods: Mods::NONE });
            }
            for frame in 1..=40 {
                let pixels = screen.draw(FRAME);
                let now = light(&screen, &pixels);
                // The line goes to the new middle of the page, over another part of the background: as it
                // travels its glass gets that part's light, a little with every point.
                let allowed = 0.02 + 0.005 * (now.1 - last.1).abs();
                assert!((now.0 - last.0).abs() < allowed, "{kind:?}, {page}: from {last:?} to {now:?} at frame {frame}, away: {away}");
                last = now;
            }
        }
    }
}

#[test]
fn a_line_that_says_what_was_done_lands_in_the_shade_it_came_in() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    for kind in [Backdrop::Gradient, Backdrop::Chladni] {
        let mut runtime = open(SIZE, 1.0);
        runtime.update(|app, _| {
            app.settings.background = behind(kind);
            app.nav.select(Route::Playlist("1".into()));
        });
        let Some(mut screen) = Screen::over(runtime, SIZE, 1.0) else { return };
        screen.run(1.0);
        screen.runtime.update(|app, _| app.say("Added", false));
        // Between the last word and the round end of its capsule.
        let mut shade = || {
            let picture = screen.draw(FRAME);
            let ([x, y, w, h], _) = screen.runtime.presented("said").expect("the line");
            let at = ((y + h / 2.0) as usize * SIZE.0 as usize + (x + w - 8.0) as usize) * 4;
            [picture[at], picture[at + 1], picture[at + 2]]
        };
        let landing = (0..80).map(|_| shade()).skip(20).collect::<Vec<_>>();
        let apart = |c: usize| landing.iter().map(|s| s[c]).max().unwrap() - landing.iter().map(|s| s[c]).min().unwrap();
        assert!((0..3).all(|c| apart(c) <= 2), "{kind:?}: {:?} became {:?}", landing[0], landing[landing.len() - 1]);
    }
}

#[test]
fn a_hidden_window_draws_no_background() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let Some(mut screen) = Screen::alone(&behind(Backdrop::Mercury), (640.0, 400.0), 1.0) else { return };
    screen.run(1.0);
    assert!(screen.gfx.moves());
    screen.runtime.update(|app, _| app.visible = false);
    screen.run(2.6);
    assert!(!screen.gfx.moves(), "a window nobody can see still asks for frames");
}

/// Behind panes the picture has fewer pixels than on Now Playing, and another has to be made between
/// the two. On a display quicker than the kind is drawn it was laid behind the window before anything was in it.
#[test]
fn a_background_that_gets_other_pixels_is_never_out_for_a_moment() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    const QUICK: f64 = 1.0 / 120.0;
    for kind in [Backdrop::Mercury, Backdrop::Fluid, Backdrop::Beams] {
        let mut runtime = open(SIZE, 1.0);
        runtime.update(|app, tx| {
            app.settings.background = behind(kind);
            app.send(tx, Intent::Transport(Command::TogglePlayPause));
        });
        let Some(mut screen) = Screen::over(runtime, SIZE, 1.0) else { return };
        screen.run(1.0);
        for key in ["open-player", "back"] {
            tap(&mut screen.runtime, key);
            let mut last: Option<f32> = None;
            for frame in 0..100 {
                let pixels = screen.draw(QUICK);
                // Along the window's lower edge, under the bar and beside the panes.
                let light = mean(&lumas(&within(&screen, &pixels, [0.0, SIZE.1 - 5.0, SIZE.0, 5.0])));
                assert!(last.is_none_or(|last| light > 0.6 * last), "{kind:?} goes from {last:?} to {light} in frame {frame} after {key}");
                last = Some(light);
            }
        }
    }
}

/// What the background is drawn into is as large as the window, and with what it is drawn from on the
/// way up to 25 MB. Minimised, or behind others for a while, the window lets go of it.
#[test]
fn a_hidden_windows_pictures_go_and_are_back_with_the_first_frame_that_is_seen() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    for (name, look) in looks() {
        let kind = look.now.kind;
        let mut runtime = open(SIZE, 1.0);
        runtime.update(|app, _| app.settings.background = look);
        let Some(mut screen) = Screen::over(runtime, SIZE, 1.0) else { return };
        // The panes have landed, and what is behind them has the pixels it gets there.
        screen.run(1.5);
        let left = screen.draw(FRAME);
        for trim in [CacheTrim::Active, CacheTrim::Rest { all: false }, CacheTrim::MemoryWarning { all: false }] {
            screen.gfx.trim_caches(trim);
            assert!(screen.gfx.backdrops_kept() == [kind], "{name} goes while it can be seen");
        }
        assert!(screen.gfx.trim_caches(CacheTrim::Rest { all: true }));
        assert!(screen.gfx.backdrops_kept().is_empty(), "{name} is kept for a window nobody sees");
        let back = screen.draw(FRAME);
        let (light, was) = (mean(&lumas(&back)), mean(&lumas(&left)));
        println!("{name}: {:.4} apart, light {light:.3} after {was:.3}", apart(&left, &back));
        assert!(apart(&left, &back) < 0.01 && light > 0.9 * was, "{name} comes back as something else");
    }
}

/// What this process's textures and buffers take, in MB, by the system's own count. On Linux nobody says.
fn held(screen: &Screen) -> Option<i64> {
    let bytes = rune::gpu::metal_current_allocated_size(&screen.gpu.device).or_else(on_every_card)?;
    Some(bytes as i64 / 1_000_000)
}

/// On Windows' graphics cards, and what those have of the computer's memory. Rune's Direct3D doesn't say.
#[cfg(windows)]
fn on_every_card() -> Option<u64> {
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL, DXGI_QUERY_VIDEO_MEMORY_INFO, IDXGIAdapter3, IDXGIFactory1};
    use windows::core::Interface;
    // SAFETY: each call has what it asks for, and what it fills in outlives it.
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        let mut bytes = 0;
        for card in (0..).map_while(|at| factory.EnumAdapters1(at).ok()) {
            let card: IDXGIAdapter3 = card.cast().ok()?;
            for group in [DXGI_MEMORY_SEGMENT_GROUP_LOCAL, DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL] {
                let mut takes = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
                card.QueryVideoMemoryInfo(0, group, &mut takes).ok()?;
                bytes += takes.CurrentUsage;
            }
        }
        Some(bytes)
    }
}

#[cfg(not(windows))]
fn on_every_card() -> Option<u64> {
    None
}

/// The same once the card is through with all it was given.
fn left(screen: &Screen) -> Option<i64> {
    screen.gpu.device.poll(rune::gpu::PollType::wait_indefinitely()).ok();
    held(screen)
}

/// What a hidden window lets go of is only free when nothing is kept that has read it: the lens on
/// the playhead alone kept Rune's copy of the window, 19 MB of it on a Retina display.
#[test]
fn nothing_keeps_what_a_hidden_window_lets_go_of() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let kept = |_| {
        let mut runtime = open(SIZE, 2.0);
        runtime.update(|app, _| {
            app.settings.background = behind(Backdrop::Fluid);
            app.nav.show(Surface::NowPlaying);
        });
        let mut screen = Screen::over(runtime, SIZE, 2.0)?;
        screen.run(1.0);
        // Both of them let go, as when Rune finds that nobody sees the window.
        screen.gfx.trim_caches(CacheTrim::Rest { all: true });
        screen.ui.give_back(true, &mut Default::default(), &screen.runtime.images);
        let hidden = left(&screen)?;
        screen.gfx.release_gpu();
        Some(hidden - left(&screen)?)
    };
    // Metal counts the other tests' windows too: the least of three of this one's.
    let Some(least) = (0..3).filter_map(kept).min() else { return };
    assert!(least < 15, "{least} MB of Tint's are left in a window nobody sees");
}

/// Rune lets go of its copy of the window once that has rested for two seconds, and makes another for the next picture. The
/// glass of the bar over a page kept up to eight of them, 29 MB each in a window of 3420x2146: one more with every rest.
/// Whoever looks at the window sees nothing of it.
#[test]
fn a_window_that_rests_lets_go_of_the_copy_of_it_and_one_that_goes_on_has_one() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let weighed = |_| {
        let mut screen = Screen::over(open(SIZE, 2.0), SIZE, 2.0)?;
        screen.run(1.0);
        let before = screen.draw(FRAME);
        let (drawn, mut rested) = (left(&screen)?, 0);
        for _ in 0..3 {
            screen.gfx.trim_caches(CacheTrim::Rest { all: false });
            screen.ui.give_back(false, &mut Default::default(), &screen.runtime.images);
            rested = left(&screen)?;
            assert!(screen.draw(FRAME) == before, "a window that stands still is another after a rest");
        }
        Some((left(&screen)? - drawn, rested - drawn))
    };
    // As above: the least of three windows. The copy of this one is 19 MB.
    let windows: Vec<_> = (0..3).filter_map(weighed).collect();
    let (Some(grown), Some(rested)) = (windows.iter().map(|w| w.0).min(), windows.iter().map(|w| w.1).min()) else { return };
    assert!(grown < 15, "{grown} MB more after three rests");
    assert!(rested < -15, "{rested} MB at rest beside what it takes to draw");
}

/// The one that goes and the one that comes fill the window and have no gap, so each is laid at its share straight onto
/// what is there. Each had a layer of the window's size for that, 57 MB for both at 3420x2146, where Home takes 82.
#[test]
fn a_change_of_background_takes_no_layer_as_large_as_the_window() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let weighed = |_| {
        let mut screen = Screen::over(open(SIZE, 2.0), SIZE, 2.0)?;
        let mut more = |kind| {
            screen.run(1.0);
            let before = held(&screen)?;
            screen.runtime.update(|app, tx| {
                tx.animated();
                app.settings.background = behind(kind);
            });
            let mut most = 0;
            for _ in 0..30 {
                screen.draw(FRAME);
                most = most.max(held(&screen)? - before);
            }
            Some(most)
        };
        // There and back first, so that what the live ones are drawn with has been made. The gradient takes next to nothing.
        for kind in [Backdrop::Mercury, Backdrop::Fluid, Backdrop::Mercury] {
            more(kind)?;
        }
        Some([more(Backdrop::Fluid)?, more(Backdrop::Gradient)?])
    };
    // As above: the least of three windows. One layer of this one is 19 MB.
    let windows: Vec<_> = (0..3).filter_map(weighed).collect();
    for (at, next) in [Backdrop::Fluid, Backdrop::Gradient].into_iter().enumerate() {
        let Some(most) = windows.iter().map(|more| more[at]).min() else { return };
        assert!(most < 15, "{most} MB more while a background gives way to {next:?}");
    }
}

/// A window opens before anything plays, and so may the picker. Each kind stands in the light a
/// quiet song leaves behind: Beams' lamps were out, and it was a black window.
#[test]
fn a_background_can_be_seen_before_anything_has_played() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    for (name, look) in looks() {
        let mut runtime = open(SIZE, 1.0);
        runtime.update(|app, _| {
            app.settings.background = look;
            app.nav.show(Surface::NowPlaying);
        });
        let Some(mut screen) = Screen::over(runtime, SIZE, 1.0) else { return };
        screen.run(1.0);
        let pixels = screen.draw(FRAME);
        // Beside the cover, where nothing else is drawn.
        let lumas = lumas(&within(&screen, &pixels, [0.0, 80.0, 110.0, SIZE.1 - 160.0]));
        let bright = lumas[lumas.len() * 97 / 100];
        assert!(bright > 0.08, "{name}: {bright:.3} is the most light in it");
    }
}

#[test]
fn only_the_background_that_is_on_is_drawn_and_the_picker_draws_none() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut runtime = open(SIZE, 1.0);
    runtime.update(|app, tx| app.send(tx, Intent::Transport(Command::TogglePlayPause)));
    let Some(mut screen) = Screen::over(runtime, SIZE, 1.0) else { return };
    screen.run(0.2);
    assert_eq!(screen.gfx.backdrops_kept(), [Backdrop::Mercury]);
    tap(&mut screen.runtime, "tool-visuals");
    screen.run(0.5);
    assert_eq!(screen.gfx.backdrops_kept(), [Backdrop::Mercury], "the picker draws a background of its own");
    // Each comes in over the one before as its shaders are through, which on Direct3D takes seconds.
    // Then the one before lets go of everything: no street is left, no sand, no smoke.
    for kind in live().skip(1) {
        tap(&mut screen.runtime, &pick(kind));
        let pressed = Instant::now();
        while screen.gfx.backdrops_kept() != [kind] && pressed.elapsed() < Duration::from_secs(60) {
            screen.run(FRAME);
        }
        assert_eq!(screen.gfx.backdrops_kept(), [kind], "a minute after {kind:?} was chosen");
    }
    tap(&mut screen.runtime, "pick-gradient");
    screen.run(0.5);
    assert!(screen.gfx.backdrops_kept().is_empty(), "nothing live is on screen");
}

#[test]
fn the_picker_changes_what_is_behind_the_window() {
    let mut runtime = open(SIZE, 1.0);
    assert_eq!(runtime.state.settings.background.now.kind, Backdrop::Mercury);
    assert!(runtime.find("visuals-panel").is_none() && runtime.find("backdrop-Mercury").is_some());
    tap(&mut runtime, "tool-visuals");
    assert!(runtime.find("visuals-panel").is_some());
    for kind in Backdrop::ALL.into_iter().rev() {
        tap(&mut runtime, &pick(kind));
        assert_eq!(runtime.state.settings.background.now.kind, kind);
        // The choice stays open, so one can be tried after another.
        assert!(runtime.find("visuals-panel").is_some());
        // The old one fades out while the new one fades in; a third of a second later only the new is there.
        for _ in 0..30 {
            runtime.frame(FRAME);
        }
        for other in Backdrop::ALL {
            assert_eq!(runtime.find(&format!("backdrop-{}", other.name())).is_some(), other == kind, "{other:?} behind the window after choosing {kind:?}");
        }
    }
    // Escape closes it, and so does opening the queue beside it.
    runtime.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    runtime.frame(FRAME);
    assert!(!runtime.state.toolbar.visuals);
    tap(&mut runtime, "tool-visuals");
    assert!(runtime.state.toolbar.visuals);
    tap(&mut runtime, "tool-queue");
    assert!(!runtime.state.toolbar.visuals && runtime.find("connect-panel").is_some());
    tap(&mut runtime, "tool-visuals");
    assert!(runtime.state.toolbar.visuals && runtime.find("connect-panel").is_none());
    tap(&mut runtime, "tool-visuals");
    assert!(!runtime.state.toolbar.visuals);
}

#[test]
fn a_knob_turns_only_for_the_backgrounds_it_does_something_to() {
    let mut runtime = open(SIZE, 1.0);
    runtime.update(|app, tx| app.open_settings(Some(Section::Background), tx));
    settle(&mut runtime);
    let still = ("Gradient".to_owned(), behind(Backdrop::Gradient));
    let late = ("The night train".to_owned(), Background { night: true, ..behind(Backdrop::Train) });
    for (name, look) in looks().into_iter().chain([still, late]) {
        let kind = look.now.kind;
        let (sand, live) = (kind == Backdrop::Chladni, kind.is_live());
        let stage = kind == Backdrop::Beams;
        let train = kind == Backdrop::Train;
        // Whether it does something, and whether that makes the look the listener's own. A kind's own
        // knobs share two places, so the plate's are there with the sand and the beams with the rest.
        for (knob, there, works, tunes) in [
            ("reactivity", true, live, true),
            ("punch", true, live && !look.physical, true),
            ("figures", true, sand, false),
            ("beams-more", !sand && !train, stage, true),
            ("strobe", !sand, stage, false),
            (if look.physical { "plate-musical" } else { "plate-physical" }, sand, true, false),
            ("off-center", sand, look.physical, false),
            (if look.night { "train-evening" } else { "train-night" }, train, true, false),
        ] {
            runtime.update(|app, tx| {
                app.settings.background = look.clone();
                tx.scroll_center(knob);
            });
            settle(&mut runtime);
            assert_eq!(runtime.find(knob).is_some(), there, "{knob} with {name} behind the window");
            if !there {
                continue;
            }
            let [x, y, w, h] = rect(&runtime, knob);
            runtime.pointer_down(x + w * 0.9, y + h / 2.0);
            runtime.pointer_up(x + w * 0.9, y + h / 2.0);
            runtime.frame(FRAME);
            let now = &runtime.state.settings.background;
            assert_eq!(*now != look, works, "{knob} with {name} behind the window");
            // A taste goes with every preset; the rest is what a preset is.
            assert_eq!(now.preset, if works && tunes { Preset::Custom } else { Preset::Balanced }, "{knob} with {name}");
        }
    }
}

#[test]
fn the_switch_picks_the_look_a_press_by_hand_takes_over_and_forget_gives_it_back() {
    let mut runtime = open(SIZE, 1.0);
    // The second of the study's artists plays techno.
    runtime.update(|app, _| app.player.track.as_mut().expect("a song").artists[0].uri = Some("spotify:artist:1".into()));
    tap(&mut runtime, "tool-visuals");
    let press = |runtime: &mut Runtime<Tint>, key: &str| {
        tap(runtime, key);
        settle(runtime);
        let background = &runtime.state.settings.background;
        (background.automatic, background.preset, runtime.find("look-forget").is_some())
    };
    assert_eq!(press(&mut runtime, "auto-preset"), (true, Preset::Club, false));
    assert_eq!(press(&mut runtime, "preset-rock"), (false, Preset::Rock, false));
    // Switched on again, the song has the look it was given by hand.
    assert_eq!(press(&mut runtime, "auto-preset"), (true, Preset::Rock, true));
    assert_eq!(press(&mut runtime, "look-forget"), (true, Preset::Club, false));
    // The kind that is on already is a choice as well.
    assert_eq!(press(&mut runtime, "pick-beams"), (false, Preset::Club, false));
    assert_eq!(press(&mut runtime, "auto-preset"), (true, Preset::Club, true));
}

/// Picking the train by hand turns the switch off, and brings a row of its own in above it.
#[test]
fn a_switch_slides_over_although_a_row_comes_in_above_it() {
    let mut runtime = open(SIZE, 1.0);
    tap(&mut runtime, "tool-visuals");
    tap(&mut runtime, "auto-preset");
    settle(&mut runtime);
    let ball = |runtime: &Runtime<Tint>| rect(runtime, "auto-preset-ball")[0] - rect(runtime, "auto-preset")[0];
    let on = ball(&runtime);
    tap(&mut runtime, "pick-train");
    let way: Vec<f32> = std::iter::repeat_with(|| (runtime.frame(FRAME), ball(&runtime)).1).take(30).collect();
    assert!(runtime.find("train-evening").is_some() && way[29] < on - 10.0, "{on} {way:?}");
    assert!(way.iter().any(|at| (way[29] + 3.0..on - 3.0).contains(at)), "it jumps: {on} {way:?}");
}

/// The colour of some pixels, all of them taken together.
fn shade(pixels: &[u8]) -> [f32; 3] {
    let mut color = [0.0; 3];
    pixels.as_chunks::<4>().0.iter().for_each(|pixel| (0..3).for_each(|channel| color[channel] += f32::from(pixel[channel])));
    color.map(|sum: f32| sum / (pixels.len() / 4) as f32)
}

/// The pixels of a window at one pixel to the point inside `rect`.
pub(super) fn within(screen: &Screen, pixels: &[u8], [x, y, w, h]: [f32; 4]) -> Vec<u8> {
    let (width, height) = (screen.off.width as usize, screen.off.height as usize);
    let (left, right) = (x.max(0.0) as usize, ((x + w) as usize).min(width));
    let rows = y.max(0.0) as usize..((y + h) as usize).min(height);
    rows.flat_map(|row| pixels[(row * width + left) * 4..(row * width + right) * 4].to_vec()).collect()
}

#[test]
fn the_ring_round_the_cover_moves_with_the_music_and_builds_no_view() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut runtime = counting(SIZE);
    runtime.update(|app, _| {
        app.settings.background.now.kind = Backdrop::Gradient;
        app.nav.show(Surface::NowPlaying);
    });
    settle(&mut runtime);
    let ([x, y, w, _], disc) = (rect(&runtime, "visualizer-ring"), rect(&runtime, "disc"));
    // Over the cover, where the ring is and nothing else moves.
    let over = [x + w * 0.3, y, w * 0.4, disc[1] - y - 2.0];
    let Some(mut screen) = Screen::over(runtime, SIZE, 1.0) else { return };
    screen.run(0.5);
    let (silent, later) = (screen.draw(FRAME), screen.draw(0.2));
    assert_eq!(within(&screen, &silent, over), within(&screen, &later, over), "it moves with nothing playing");
    screen.toggle_playback();
    screen.run(1.5);
    let built = builds();
    let loud = screen.draw(FRAME);
    screen.run(0.15);
    let louder = screen.draw(FRAME);
    assert_eq!(builds(), built, "the ring built the view");
    let (silent, loud, louder) = (within(&screen, &silent, over), within(&screen, &loud, over), within(&screen, &louder, over));
    assert!(changed(&loud, &louder) > 0.05, "it stands still while a song plays");
    assert!(mean(&lumas(&loud)) > mean(&lumas(&silent)) + 0.01, "it is no longer than in silence");
}

/// A page that fades is drawn apart from the window, where its glass has nothing
/// behind it: it was black there once, and then a flat dark sheet, and either way
/// snapped to its own colour as it landed.
#[test]
fn glass_on_a_page_that_fades_in_looks_as_it_will_when_it_lands() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    for kind in [Backdrop::Gradient, Backdrop::Fluid] {
        let mut runtime = open(SIZE, 1.0);
        // From a page without covers, which are bright and go in a moment.
        runtime.update(|app, _| {
            app.settings.background.now.kind = kind;
            app.nav.select(Route::Search);
        });
        settle(&mut runtime);
        let Some(mut screen) = Screen::over(runtime, SIZE, 1.0) else { return };
        screen.run(1.0);
        // A press, for only what somebody asked for fades.
        tap(&mut screen.runtime, "open-player");
        // At the slab's left edge, under the words beside the player, where nothing is written.
        let light = |screen: &mut Screen| {
            let picture = screen.draw(FRAME);
            let slab = rect(&screen.runtime, "stage-slab");
            mean(&lumas(&within(screen, &picture, [slab[0] + 4.0, slab[1] + slab[3] * 0.5, 14.0, slab[3] * 0.3])))
        };
        let mut seen: Vec<f32> = (0..45).map(|_| light(&mut screen)).collect();
        screen.run(1.0);
        seen.push(light(&mut screen));
        let steps: Vec<f32> = seen.windows(2).map(|pair| (pair[1] - pair[0]).abs()).collect();
        // By how much the light changes there hangs on where the page before has its words, and so
        // on the system's letters: 0.042 on a Mac, 0.019 on Windows. A fade takes its time on both.
        assert!(steps.iter().filter(|step| **step > 0.0005).count() >= 8, "{kind:?}: nothing faded: {seen:.4?}");
        let step = steps.into_iter().fold(0.0, f32::max);
        assert!(step < 0.035, "{kind:?}: it jumps by {step} from one frame to the next: {seen:.3?}");
    }
}

/// The bar over the library, and a line said in passing, blur the window as it is drawn. The
/// background was left out under them, for nothing of it is seen there, and the bar went dark for
/// as long as one page gave way to another, the line as it landed.
#[test]
fn glass_that_shows_what_is_under_it_shows_the_background_there() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut runtime = open(SIZE, 1.0);
    runtime.update(|app, _| {
        app.settings.background = behind(Backdrop::Gradient);
        app.nav.show(Surface::Lyrics);
    });
    let Some(mut screen) = Screen::over(runtime, SIZE, 1.0) else { return };
    screen.run(1.5);
    // At its left end, where nothing is written.
    let light = |screen: &mut Screen, key: &str| {
        let picture = screen.draw(FRAME);
        let [x, y, _, h] = rect(&screen.runtime, key);
        mean(&lumas(&within(screen, &picture, [x + 5.0, y + h * 0.35, 6.0, h * 0.3])))
    };
    let glides = |key: &str, seen: &[f32]| {
        let step = seen.windows(2).map(|pair| (pair[1] - pair[0]).abs()).fold(0.0, f32::max);
        assert!(step < 0.02, "{key} jumps by {step} from one frame to the next: {seen:.3?}");
    };
    let mut bar = vec![light(&mut screen, "bar")];
    // A press, for only what somebody asked for fades.
    tap(&mut screen.runtime, "bar-lyrics");
    bar.extend((0..45).map(|_| light(&mut screen, "bar")));
    assert!(bar[0] - bar[45] > 0.02, "the library's page didn't come between: {bar:.3?}");
    glides("bar", &bar);
    tap(&mut screen.runtime, "open-player");
    screen.run(1.0);
    // With the controls away there is nothing under the line but the background.
    tap(&mut screen.runtime, "tv-mode");
    screen.run(1.5);
    screen.runtime.update(|app, _| app.say("Added to the queue", false));
    let said: Vec<f32> = (0..60).map(|_| light(&mut screen, "said")).collect();
    glides("said", &said);
}

/// A pane as large as the page once darkened what is behind it, and its rim lay round the page,
/// eight points inside the window, to be seen wherever a light crossed it.
#[test]
fn now_playing_darkens_a_background_out_to_the_windows_edges() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut runtime = open(SIZE, 1.0);
    runtime.update(|app, _| {
        app.settings.background = behind(Backdrop::Beams);
        app.nav.show(Surface::NowPlaying);
    });
    let Some(mut screen) = Screen::over(runtime, SIZE, 1.0) else { return };
    // Along the window's left edge, half of it in the page and half beside it, from under the two
    // buttons there: where the Mac has its traffic lights, Back stands in the corner on Windows.
    let edge = [0.0, 120.0, 16.0, SIZE.1 - 120.0];
    let look = |screen: &mut Screen| {
        screen.run(1.5);
        let picture = screen.draw(FRAME);
        within(screen, &picture, edge)
    };
    let page = look(&mut screen);
    // With the controls away there is nothing there but the background.
    tap(&mut screen.runtime, "tv-mode");
    let open = look(&mut screen);
    assert!(*lumas(&open).last().expect("it is in the window") > 0.15, "no lamp shines there");
    // A fifth at the glass the Mac ships with. Windows ships lighter glass.
    let dusk = 0.2 * screen.runtime.state.settings.glass / 0.62;
    let veil = [16.0, 19.0, 26.0, 255.0].map(|channel: f32| channel * dusk);
    let off = page.iter().zip(&open).enumerate().map(|(at, (page, open))| (f32::from(*page) - f32::from(*open) * (1.0 - dusk) - veil[at % 4]).abs());
    let most = off.fold(0.0, f32::max);
    assert!(most <= 2.0, "it is {most} of 255 lighter or darker somewhere at the edge than it should be");
}

/// The toolbar's words are small, some are four fifths of white, and a lamp of Beams stands
/// just behind them, brighter than anything else a background draws.
#[test]
fn the_toolbars_glass_keeps_its_ground_dark_under_a_lamp() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut runtime = open(SIZE, 1.0);
    runtime.update(|app, _| {
        app.settings.background.choose(Preset::Intense);
        crate::pale(app, Backdrop::Beams);
        app.nav.show(Surface::Library);
    });
    // A song that plays never lets the window rest.
    (0..60).for_each(|_| _ = runtime.frame(FRAME));
    // Search's glass past its word, inside its rim, and the strip of window over it.
    let [x, y, w, h] = rect(&runtime, "search-field");
    let from = rect(&runtime, "search")[0] + runtime.state.scale().px(48.0);
    let glass = [from, y + 8.0, x + w - h / 2.0 - from, h - 16.0];
    let above = [glass[0], 0.0, glass[2], y - 1.0];
    let Some(mut screen) = Screen::over(runtime, SIZE, 1.0) else { return };
    let (mut ground, mut lamp) = (0.0f32, 0.0f32);
    for _ in 0..8 {
        screen.run(0.4);
        let picture = screen.draw(FRAME);
        let brightest = |rect: [f32; 4]| *lumas(&within(&screen, &picture, rect)).last().expect("it is in the window");
        (ground, lamp) = (ground.max(brightest(glass)), lamp.max(brightest(above)));
    }
    assert!(lamp > 0.7, "no lamp came by: {lamp}");
    let light = |shown: f32| if shown <= 0.04045 { shown / 12.92 } else { ((shown + 0.055) / 1.055).powf(2.4) };
    let contrast = (light(ground + (1.0 - ground) * 0.78) + 0.05) / (light(ground) + 0.05);
    assert!(contrast >= 4.5, "words stand out {contrast} to 1 from a ground of {ground}");
}

/// The lyrics lay on glass as blurred as that of a page of covers, and the one round the sung line showed no more
/// of the background. Both show its shapes now, that one sharper yet, and words can be read whatever comes by.
#[test]
fn the_lyrics_lie_on_clear_glass_and_words_stand_out_from_it() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    // The steepest step between two pixels side by side and the brightest pixel, over some seconds: on the glass
    // round the sung line past its last word, where one of Prism's seams crosses it, and on the pane as far right
    // under it.
    let seen = |look: fn(&mut Tint)| -> Option<[(f32, f32); 2]> {
        let mut runtime = open(SIZE, 1.0);
        runtime.update(|app, _| {
            look(app);
            app.nav.show(Surface::Lyrics);
        });
        (0..60).for_each(|_| _ = runtime.frame(FRAME));
        let mut screen = Screen::over(runtime, SIZE, 1.0)?;
        screen.run(1.0);
        let mut most = [(0.0f32, 0.0f32); 2];
        for _ in 0..8 {
            screen.run(0.4);
            let picture = screen.draw(FRAME);
            let [x, y, w, h] = rect(&screen.runtime, "stage-sung").map(f32::round);
            let (from, wide) = ((x + w * 0.65).round(), (w * 0.35 - 30.0).round());
            for (most, (top, tall)) in most.iter_mut().zip([(y + 8.0, h - 16.0), (y + h + 12.0, h * 2.0)]) {
                let pixels = within(&screen, &picture, [from, top, wide, tall]);
                let light = |p: &[u8; 4]| (0.2126 * f32::from(p[0]) + 0.7152 * f32::from(p[1]) + 0.0722 * f32::from(p[2])) / 255.0;
                let lights: Vec<f32> = pixels.as_chunks::<4>().0.iter().map(light).collect();
                let steps = lights.chunks(wide as usize).flat_map(|row| row.windows(2)).map(|two| (two[1] - two[0]).abs());
                *most = (steps.fold(most.0, f32::max), lights.iter().copied().fold(most.1, f32::max));
            }
        }
        Some(most)
    };
    let Some([glass, pane]) = seen(|app| crate::behind(app, Backdrop::Prism)) else { return };
    // Blurred as a page of covers is, it was 0.0042 on the pane, and is 0.0081.
    assert!(pane.0 > 0.006 && glass.0 > 3.0 * pane.0, "its steepest edge: {} on the glass, {} on the pane", glass.0, pane.0);
    let lamps = seen(|app| {
        app.settings.background.choose(Preset::Intense);
        crate::pale(app, Backdrop::Beams);
    });
    let [glass, pane] = lamps.expect("there was a card").map(|(_, brightest)| brightest);
    let light = |shown: f32| if shown <= 0.04045 { shown / 12.92 } else { ((shown + 0.055) / 1.055).powf(2.4) };
    let contrast = |ground: f32, ink: f32| (light(ground + (1.0 - ground) * ink) + 0.05) / (light(ground) + 0.05);
    // The sung line is white, and the next one at 0.73 of it.
    for (what, ground, ink) in [("the sung line", glass, 1.0), ("the next line", pane, 0.73)] {
        let stands_out = contrast(ground, ink);
        assert!(stands_out >= 4.5, "{what} stands out {stands_out} to 1 from a ground of {ground}");
    }
}

/// What a frame costs with each background behind it, in a window as large as
/// the study's on a Retina display. Not a check: run it to read the numbers.
///
/// `cargo test --offline -p tint-rune-study a_frame_costs -- --ignored --nocapture`
#[test]
#[ignore = "a measurement, not a check"]
fn a_frame_costs() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    for (points, scale) in [(SIZE, 2.0), (SIZE, 1.0), ((1720.0, 1080.0), 2.0)] {
        for (name, look) in looks().into_iter().chain([("Gradient".to_owned(), behind(Backdrop::Gradient))]) {
            let Some(mut screen) = Screen::alone(&look, points, scale) else { return };
            // The shaders are compiled by the first picture, and Chladni's sand settles in it.
            let began = Instant::now();
            screen.render(FRAME, false);
            let first = began.elapsed().as_secs_f64() * 1000.0;
            screen.run(2.0);
            let mut times: Vec<f64> = (0..240)
                .map(|_| {
                    let began = Instant::now();
                    screen.render(FRAME, false);
                    began.elapsed().as_secs_f64() * 1000.0
                })
                .collect();
            times.sort_by(f64::total_cmp);
            let mean = times.iter().sum::<f64>() / times.len() as f64;
            println!(
                "{name:>25} alone in {}x{} at {scale}x: {mean:.2} ms a frame, median {:.2}, 95th {:.2}, the first {first:.1} (encoded, submitted and finished on the GPU)",
                points.0,
                points.1,
                times[times.len() / 2],
                times[times.len() * 95 / 100]
            );
        }
    }
}

/// What a picture costs the graphics chip, page by page and background by background, in a
/// window of 1374 by 811 points on a display at 125 %, which is what most of a laptop's is.
/// Each page is drawn as such a window would draw it with these graphics, and as often: in
/// brackets is the share of the chip that comes to at its full clock.
/// `TINT_ONLY=lyrics` leaves the other rows out, and `TINT_SCALE` is another display.
///
/// Only an optimised build measures it. In any other the processor is the slower of the two on
/// every page: it said 1.9 ms for a picture of Home that takes 1.1.
///
/// `cargo test --release --offline -p tint-rune-study --features rune/tooling a_picture_costs_the_chip -- --ignored --nocapture`
#[test]
#[ignore = "a measurement, not a check"]
fn a_picture_costs_the_chip() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let points = (1374.0, 811.0);
    let told = |name: &str| std::env::var(name).unwrap_or_default().to_lowercase();
    let (only, scale) = (told("TINT_ONLY"), told("TINT_SCALE").parse().unwrap_or(1.25));
    println!("milliseconds a picture, {} by {} points at {scale}", points.0, points.1);
    for page in ["alone", "home", "playlist", "playing", "lyrics"] {
        let mut row = format!("{page:>8}:");
        for kind in [Backdrop::Gradient].into_iter().chain(live()) {
            if !format!("{page} {}", kind.name()).to_lowercase().contains(&only) {
                continue;
            }
            let screen = if page == "alone" {
                Screen::alone(&behind(kind), points, scale)
            } else {
                let mut runtime = open(points, scale);
                runtime.update(|app, tx| {
                    app.settings.background = behind(kind);
                    match page {
                        "playing" => app.nav.show(Surface::NowPlaying),
                        "lyrics" => app.nav.show(Surface::Lyrics),
                        _ => {}
                    }
                    app.send(tx, Intent::Transport(Command::TogglePlayPause));
                });
                if page == "playlist" {
                    tap(&mut runtime, "playlist-2");
                }
                Screen::over(runtime, points, scale)
            };
            let Some(mut screen) = screen else { return };
            // A renderer that was made for no window doesn't know what it draws with.
            let slow = is_slow(Some(&screen.gpu.adapter));
            screen.gfx.set_slow(slow);
            let step = if matches!(page, "alone" | "playing") && !slow { FRAME } else { 1.0 / 30.0 };
            screen.run(1.5);
            let (time, told) = screen.chip_time(step);
            row += &format!("  {} {time:.2}/{told:.2} ({:.0} %)", kind.name(), time / step / 10.0);
        }
        println!("{row}");
    }
}

/// What a picture of every scene of the study costs the graphics chip, the dearest first: a page or a setting that is
/// out of all proportion shows here. `TINT_ONLY=stats` leaves out all but those with that in their name, and
/// `TINT_SCALE` is another display than a Mac's. Two minutes for all of them, and only an optimised build measures it.
///
/// `cargo test --release --offline -p tint-rune-study --features rune/tooling every_scene_costs_the_chip -- --ignored --nocapture`
#[test]
#[ignore = "a measurement, not a check"]
fn every_scene_costs_the_chip() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let told = |name: &str| std::env::var(name).unwrap_or_default().to_lowercase();
    let (only, scale) = (told("TINT_ONLY"), told("TINT_SCALE").parse().unwrap_or(2.0));
    let mut costs = Vec::new();
    for (name, set) in crate::SCENES.iter().filter(|(name, _)| name.contains(&only)) {
        let mut runtime = open(SIZE, scale);
        runtime.update(|app, _| set(app));
        let Some(mut screen) = Screen::over(runtime, SIZE, scale) else { return };
        let slow = is_slow(Some(&screen.gpu.adapter));
        screen.gfx.set_slow(slow);
        screen.run(1.0);
        costs.push((screen.chip_time(FRAME), *name));
    }
    costs.sort_by(|a, b| b.0.0.total_cmp(&a.0.0));
    println!("milliseconds a picture, {} by {} points at {scale}, and what the processor took of it", SIZE.0, SIZE.1);
    for ((time, told), name) in costs {
        println!("{time:6.2} {told:6.2}  {name}");
    }
}

/// How long the window stands still when a background is chosen for the first time and its shaders are made.
/// Not a check either. macOS keeps what it has compiled by the program's identifier, so with
/// nothing kept this has to run from a bundle whose identifier it has never seen: a folder
/// `Cold.app/Contents` with an `Info.plist` and a copy of the test program in `MacOS`.
#[test]
#[ignore = "a measurement, not a check"]
fn choosing_a_background_costs() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut runtime = open(SIZE, 2.0);
    runtime.update(|app, tx| app.send(tx, Intent::Transport(Command::TogglePlayPause)));
    let Some(mut screen) = Screen::over(runtime, SIZE, 2.0) else { return };
    // Frames at the display's own pace, so that whatever works beside them has the time it would have.
    let frame = |screen: &mut Screen| {
        let began = Instant::now();
        screen.render(FRAME, false);
        let took = began.elapsed();
        std::thread::sleep(Duration::from_secs_f64(FRAME).saturating_sub(took));
        took.as_secs_f64() * 1000.0
    };
    println!("the first picture took {:.1} ms", frame(&mut screen));
    tap(&mut screen.runtime, "tool-visuals");
    for _ in 0..60 {
        frame(&mut screen);
    }
    for kind in live().skip(1) {
        tap(&mut screen.runtime, &pick(kind));
        let (pressed, mut times) = (Instant::now(), Vec::new());
        while screen.gfx.backdrops_kept() != [kind] && pressed.elapsed() < Duration::from_secs(60) {
            times.push(frame(&mut screen));
        }
        times.sort_by(f64::total_cmp);
        let late = times.iter().filter(|time| **time > FRAME * 1000.0).count();
        println!(
            "{:>8}: alone behind the window after {} ms; the longest frames {:.1?} ms, {late} of {} too late for the display",
            kind.name(),
            pressed.elapsed().as_millis(),
            &times[times.len().saturating_sub(3)..],
            times.len()
        );
    }
}

/// Rune takes back the covers' room on the graphics chip each time the window rests, also of the ones that have only
/// been drawn since and not built. Every one of them was gone after the second rest.
#[test]
fn the_covers_are_still_there_after_the_window_has_rested_twice() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut runtime = open(SIZE, 1.0);
    runtime.update(|app, _| app.settings.background.now.kind = Backdrop::Gradient);
    settle(&mut runtime);
    let Some(mut screen) = Screen::over(runtime, SIZE, 1.0) else { return };
    screen.run(1.0);
    let before = screen.draw(FRAME);
    for rest in 1..=3 {
        // What Rune's window does then, and what it asks Tint.
        screen.runtime.core_mut().rest();
        screen.runtime.update_if(tint_ui::app::on_rest);
        screen.run(0.2);
        let gone = changed(&before, &screen.draw(FRAME));
        assert!(gone < 0.001, "{:.1} % of the window is another after rest {rest}", gone * 100.0);
    }
}
