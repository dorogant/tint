//! How often the window is drawn: often enough to look smooth, and no more, for every picture
//! costs the graphics card the whole window.

use super::backdrop::{Screen, TURN, behind};
use super::{FRAME, builds, counting, open, rect, settle, tap, turn};
use rune::Runtime;
use rune::compose::Compositor;
use tint_ui::app::{Intent, SIZE, Tint};
use tint_ui::backdrop::Backdrop;
use tint_ui::transport::Command;

/// A window over the study's session on a display, and how long ago it was last stepped and last drawn.
struct Window {
    screen: Screen,
    rested: f64,
    undrawn: f64,
    /// The refresh its last picture was seen from, where it is drawn as soon as it is woken.
    seen: Option<i64>,
}

impl Window {
    /// A song plays in it, that was put on after a while.
    fn playing(mut runtime: Runtime<Tint>, kind: Backdrop) -> Option<Window> {
        runtime.frame_after_gap(10.0);
        runtime.update(|app, tx| {
            app.settings.background = behind(kind);
            app.send(tx, Intent::Transport(Command::TogglePlayPause));
        });
        let mut screen = Screen::over(runtime, SIZE, 1.0)?;
        screen.run(1.0);
        Some(Window { screen, rested: 0.0, undrawn: 0.0, seen: None })
    }

    fn moves(&self) -> bool {
        self.screen.runtime.animating() || self.screen.gfx.animating()
    }

    /// The song's seconds begin between two pictures, as they do unless it was put on at one.
    fn out_of_step(&mut self) {
        self.change(|app| app.player.clock.position_ms += 5.0);
    }

    /// Something is done to the app, which is drawn at once.
    fn change(&mut self, change: impl FnOnce(&mut Tint)) {
        self.screen.runtime.update(|app, _| change(app));
        self.draw(FRAME);
    }

    /// The bars in the middle of the playhead's line on Now Playing, as they are painted: where each is and how large.
    fn wave(&self) -> Vec<[u32; 4]> {
        let runtime = &self.screen.runtime;
        let [left, top, width, height] = rect(runtime, "progress-stage");
        let bars = |place: &[f32; 4]| {
            let [x, y, w, h] = *place;
            (left + width * 0.45..left + width * 0.6).contains(&x) && y >= top - 1.0 && y + h <= top + height + 1.0 && w < 12.0
        };
        runtime.instances().iter().map(|instance| instance.rect).filter(bars).map(|place| place.map(f32::to_bits)).collect()
    }

    fn draw(&mut self, step: f64) {
        self.screen.runtime.frame(step);
        self.screen.compose(self.undrawn + step, false);
        (self.rested, self.undrawn) = (0.0, 0.0);
    }

    /// A wake that is due `gap` seconds after the last, as Rune's window takes it: the app is asked by
    /// itself first, and a picture is drawn if that changed anything, a line of text or a number that
    /// is set without a view as well. Returns whether one was.
    fn wake(&mut self, gap: f64) -> bool {
        let runtime = &mut self.screen.runtime;
        if runtime.rests() {
            runtime.core_mut().clock += gap;
            let changed = runtime.poll_hidden() || runtime.stale() || runtime.live_pending();
            if !changed && runtime.next_wake().is_none_or(|wait| !wait.is_zero()) {
                return false;
            }
            // The picture goes by what the app has just said.
            runtime.resting_wake_frame(true);
            runtime.core_mut().clock -= gap;
        }
        runtime.frame_after_gap(gap);
        true
    }

    /// When a picture was drawn over the next `seconds` on a display that refreshes every `refresh`.
    /// This is the loop of Rune's own window: while something moves each refresh brings a picture,
    /// and otherwise the window rests until a wake is due by then. The app's clock goes on by all of
    /// a rest, and what moves by a quarter of a second at most.
    fn watch(&mut self, seconds: f64, refresh: f64) -> Vec<f64> {
        let mut pictures = Vec::new();
        for at in (1..=(seconds / refresh).round() as usize).map(|n| n as f64 * refresh) {
            self.rested += refresh;
            self.undrawn += refresh;
            let wake = self.screen.runtime.next_wake();
            let asked = self.moves() || wake.is_some_and(|wait| wait.is_zero());
            if !asked && wake.is_none_or(|wait| wait.as_secs_f64() > self.rested + 0.0005) {
                continue;
            }
            let rested = std::mem::take(&mut self.rested);
            if self.wake(rested) || asked {
                self.screen.compose(std::mem::take(&mut self.undrawn), false);
                pictures.push(at);
            }
        }
        pictures
    }
}

/// The clock of a display that refreshes so many times a second, for a window drawn on Windows.
mod display {
    use std::cell::Cell;
    use tint_ui::app::Refresh;

    thread_local! {
        pub static NOW: Cell<(f64, f64)> = const { Cell::new((0.0, 1.0 / 60.0)) };
    }

    pub fn refresh() -> Refresh {
        let (now, every) = NOW.get();
        // It is a tenth of a millisecond out, now this way and now that.
        Refresh { every, since: Some(now % every + 0.0001 * (now * 7919.0).sin()) }
    }

    /// When Rune's window takes a wake that is due `wait` seconds after the app was last asked, on Windows. One
    /// that is due before the display refreshes again is taken with that refresh, wherever between the two it
    /// should have been, or with the one after if that is half a millisecond away (`poll_pace.rs` in `rune-host`).
    pub fn wakes(asked: f64, wait: f64, every: f64) -> f64 {
        if wait >= every.min(1.0 / 60.0) {
            return asked + wait;
        }
        let refresh = ((asked / every).floor() + 1.0) * every;
        if refresh - asked <= (every / 4.0).min(0.0005) { refresh + every } else { refresh }
    }
}

impl Window {
    /// For how many refreshes each picture is seen that another follows in the next `seconds`, where a
    /// woken window is drawn at once, as on Windows, and then, while something moves, whenever there is
    /// room for one more: just after a refresh. A wake is late by up to a millisecond, and a picture is
    /// drawn in three.
    fn woken(&mut self, seconds: f64, hertz: f64) -> Vec<i64> {
        let every = 1.0 / hertz;
        let (began, _) = display::NOW.get();
        let (mut now, mut stayed) = (began, Vec::new());
        while now < began + seconds {
            let wake = self.screen.runtime.next_wake().map_or(f64::MAX, |wait| wait.as_secs_f64());
            let late = 0.0005 + 0.0005 * (now * 6007.0).sin();
            let next = if self.moves() { ((now / every).floor() + 1.0) * every + 0.0002 } else { display::wakes(now, wake.max(0.0), every) + late };
            self.undrawn += next - now;
            let moves = self.moves();
            display::NOW.set((next, every));
            let drawn = self.wake(next - now);
            now = next;
            if moves || drawn {
                self.screen.compose(std::mem::take(&mut self.undrawn), false);
                let from = ((now + 0.003) / every).ceil() as i64;
                stayed.extend(self.seen.replace(from).map(|before| from - before));
            }
        }
        stayed
    }
}

/// Pictures a second.
fn rate(pictures: &[f64], seconds: f64) -> f64 {
    pictures.len() as f64 / seconds
}

#[test]
fn a_page_behind_which_music_moves_is_drawn_thirty_times_a_second_and_evenly() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    for kind in [Backdrop::Mercury, Backdrop::Chladni, Backdrop::Gradient] {
        let Some(mut window) = Window::playing(open(SIZE, 1.0), kind) else { return };
        window.watch(1.0, FRAME);
        for hertz in [60.0, 120.0] {
            let pictures = window.watch(3.0, 1.0 / hertz);
            let gaps = || pictures.windows(2).map(|pair| pair[1] - pair[0]);
            let (least, most) = (gaps().fold(f64::MAX, f64::min), gaps().fold(0.0, f64::max));
            let rate = rate(&pictures, 3.0);
            assert!((29.0..32.5).contains(&rate), "{kind:?} at {hertz} Hz: {rate:.1} pictures a second");
            assert!(most < 0.036 && least > 0.015, "{kind:?} at {hertz} Hz: {least:.4} to {most:.4} seconds between two");
        }
    }
}

#[test]
fn now_playing_is_drawn_at_every_refresh_the_graphics_can_keep_up_with() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    for slow in [false, true] {
        let Some(mut window) = Window::playing(open(SIZE, 1.0), Backdrop::Mercury) else { return };
        window.screen.gfx.set_slow(slow);
        // The first picture of a window finds out, long before a hand opens this page.
        window.draw(FRAME);
        turn(&mut window.screen.runtime, "open-player");
        window.watch(1.0, FRAME);
        let rate = rate(&window.watch(2.0, FRAME), 2.0);
        let wanted = if slow { 29.0..32.5 } else { 59.0..61.0 };
        assert!(wanted.contains(&rate), "{rate:.1} pictures a second, on slow graphics: {slow}");
    }
}

#[test]
fn where_a_woken_window_is_drawn_at_once_each_picture_is_seen_for_as_long() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    // Hertz, whether Now Playing is open, whether the graphics are slow, and the refreshes a picture is there for.
    let displays = [(60.0, false, false, 2), (60.0, true, true, 2), (75.0, true, false, 1), (144.0, true, false, 2), (144.0, false, false, 5)];
    for (hertz, now_playing, slow, stays) in displays {
        display::NOW.set((3.0, 1.0 / hertz));
        let Some(mut window) = Window::playing(open(SIZE, 1.0), Backdrop::Mercury) else { return };
        window.screen.runtime.state.watch_display(display::refresh);
        window.screen.gfx.set_slow(slow);
        // The words beside the cover glide for half a second when a line begins, at every refresh.
        window.change(|app| app.settings.split_lyrics = false);
        window.out_of_step();
        if now_playing {
            turn(&mut window.screen.runtime, "open-player");
        }
        window.woken(1.5, hertz);
        let seen = window.woken(2.0, hertz);
        let even = seen.iter().filter(|&&refreshes| refreshes == stays).count();
        assert_eq!(even, seen.len(), "{hertz} Hz, on Now Playing: {now_playing}, slow: {slow}: not all for {stays}: {seen:?}");
    }
}

/// Spotify answers every five seconds, and mostly that nothing has changed. The playhead took a step for it,
/// and that picture came between two others. Nor does it hold up the next one, which is due soon after.
#[test]
fn an_answer_that_says_nothing_new_brings_no_picture_of_its_own() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    display::NOW.set((3.0, FRAME));
    let Some(mut window) = Window::playing(open(SIZE, 1.0), Backdrop::Mercury) else { return };
    window.screen.runtime.state.watch_display(display::refresh);
    window.out_of_step();
    window.woken(1.5, 60.0);
    for _ in 0..12 {
        let seen = window.woken(0.3, 60.0);
        assert!(seen.iter().all(|&refreshes| refreshes == 2), "{seen:?}");
        // Where the song is, measured anew.
        let app = &mut window.screen.runtime.state;
        (app.player.clock.position_ms, app.player.clock.at) = (app.player.position_ms(app.now), app.now);
        let (now, every) = display::NOW.get();
        display::NOW.set((now + 0.026, every));
        window.undrawn += 0.026;
        assert!(!window.wake(0.026), "it has the window drawn");
    }
}

/// A laptop's display goes from 60 refreshes a second to 144 when it is plugged in, and a window is moved from one
/// display to another. The playhead of the page that is open was made for the display before: one that glides has
/// the window drawn at every refresh until the song is over, and one that is moved on by the pictures stood still
/// for a second at a time where those come with every refresh.
#[test]
fn a_page_that_is_open_goes_by_the_display_it_is_on_now() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    for (before, now, stays) in [(60.0, 144.0, 2), (144.0, 60.0, 1)] {
        display::NOW.set((3.0, 1.0 / before));
        let Some(mut window) = Window::playing(open(SIZE, 1.0), Backdrop::Mercury) else { return };
        window.screen.runtime.state.watch_display(display::refresh);
        window.change(|app| app.settings.split_lyrics = false);
        window.out_of_step();
        turn(&mut window.screen.runtime, "open-player");
        window.woken(1.5, before);
        window.woken(1.0, now);
        let seen = window.woken(2.0, now);
        let even = seen.iter().filter(|&&refreshes| refreshes == stays).count();
        assert_eq!(even, seen.len(), "from {before} to {now} Hz not all pictures for {stays}: {seen:?}");
        let place = |window: &mut Window| {
            window.woken(0.1, now);
            rect(&window.screen.runtime, "wave-caret")[0]
        };
        let mut places: Vec<f32> = (0..20).map(|_| place(&mut window)).collect();
        places.dedup();
        assert!(places.len() >= 18, "from {before} to {now} Hz the playhead was in {} places in two seconds", places.len());
    }
}

/// The pointer over the wave has the window drawn at every refresh, for the bubble that follows it. The next picture
/// for the music was counted from the last one of any kind, so it never came: the wave and the visualizer stood still
/// for as long as the pointer moved, and the playhead went on in steps.
#[test]
fn what_the_music_moves_goes_on_under_a_pointer_that_moves() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    // Hertz, whether the graphics are slow, and the pictures a second that the music has.
    for (hertz, slow, wanted) in [(144.0, false, 72.0), (60.0, true, 30.0), (165.0, false, 55.0), (60.0, false, 60.0)] {
        display::NOW.set((3.0, 1.0 / hertz));
        let Some(mut window) = Window::playing(open(SIZE, 1.0), Backdrop::Mercury) else { return };
        // After some moves of the pointer a debug build makes the views again, to see that they are the same.
        window.screen.runtime.check_live_only(false);
        window.screen.runtime.state.watch_display(display::refresh);
        window.screen.gfx.set_slow(slow);
        window.change(|app| app.settings.split_lyrics = false);
        window.out_of_step();
        turn(&mut window.screen.runtime, "open-player");
        window.woken(1.5, hertz);
        let [left, top, width, height] = rect(&window.screen.runtime, "progress-stage");
        let every = 1.0 / hertz;
        let (began, _) = display::NOW.get();
        let (mut shown, mut before) = (0_u32, window.wave());
        for at in 1..=hertz as usize {
            let now = began + at as f64 * every + 0.0002;
            let gap = now - display::NOW.get().0;
            display::NOW.set((now, every));
            // There and back over its end, away from the bars that are looked at.
            let along = 0.8 + 0.15 * (at as f32 * 0.05).sin();
            window.screen.runtime.pointer_move(left + width * along, top + height / 2.0);
            window.screen.runtime.frame_after_gap(gap);
            window.undrawn = 0.0;
            window.screen.compose(gap, false);
            let wave = window.wave();
            shown += u32::from(wave != before);
            before = wave;
        }
        let near = (f64::from(shown) - wanted).abs() <= 2.0;
        assert!(near, "{hertz} Hz, slow: {slow}: the wave had {shown} shapes in a second under the pointer, and {wanted} without it");
    }
}

/// What a frosted pane shows of the background is blurred: few pixels are enough for it. A page
/// without panes has all of them from the moment it is asked for.
#[test]
fn a_background_has_fewer_pixels_once_panes_have_lain_over_it_and_all_of_them_on_now_playing() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let (whole, half) = ([SIZE.0 as u32, SIZE.1 as u32], [SIZE.0 as u32 / 2, SIZE.1 as u32 / 2]);
    let Some(mut window) = Window::playing(open(SIZE, 1.0), Backdrop::Beams) else { return };
    let size = |window: &Window| window.screen.gfx.backdrop_size().expect("it is behind the window");
    window.watch(1.0, FRAME);
    assert_eq!(size(&window), half, "on Home");
    tap(&mut window.screen.runtime, "open-player");
    window.draw(FRAME);
    assert_eq!(size(&window), whole, "as Now Playing begins to come in");
    window.watch(2.0, FRAME);
    assert_eq!(size(&window), whole, "on Now Playing");
    // Behind the page that comes in it stays as it is until the page is there.
    tap(&mut window.screen.runtime, "lyrics");
    window.watch(0.4, FRAME);
    assert_eq!(size(&window), whole, "while Lyrics come in");
    window.watch(1.0, FRAME);
    assert_eq!(size(&window), half, "on Lyrics");
}

#[test]
fn a_window_nobody_looks_at_and_a_paused_song_are_not_drawn() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    for now_playing in [false, true] {
        let Some(mut window) = Window::playing(open(SIZE, 1.0), Backdrop::Mercury) else { return };
        // The words beside the cover glide for half a second when a line begins.
        window.change(|app| app.settings.split_lyrics = false);
        if now_playing {
            turn(&mut window.screen.runtime, "open-player");
        }
        let seen = |window: &mut Window, what: &str, most: f64| {
            // What was moving comes to rest first: the background calms down in a little over two seconds.
            window.watch(3.0, FRAME);
            let rate = rate(&window.watch(4.0, FRAME), 4.0);
            assert!(rate <= most, "{what}: {rate:.1} pictures a second, on Now Playing: {now_playing}");
        };
        // Another program is in front. The time beside the playhead goes on, once a second.
        window.screen.runtime.window_focus(false);
        window.draw(FRAME);
        seen(&mut window, "with another program in front", 3.0);
        // The site's page has the keyboard and not the window, and Tint is in front all the same.
        window.change(|app| app.leads = true);
        window.watch(1.0, FRAME);
        assert!(rate(&window.watch(1.0, FRAME), 1.0) > 28.0, "it stands still while its own page has the keyboard");
        window.change(|app| app.leads = false);
        seen(&mut window, "with another program in front again", 3.0);
        window.screen.runtime.window_focus(true);
        window.draw(FRAME);
        window.watch(1.0, FRAME);
        assert!(rate(&window.watch(1.0, FRAME), 1.0) > 28.0, "it stands still in front");
        window.screen.toggle_playback();
        window.draw(FRAME);
        seen(&mut window, "paused", 0.0);
    }
}

/// Somebody works on one monitor, or plays there, and has Tint on the other.
#[test]
fn on_a_second_monitor_everything_goes_on_while_another_program_is_in_front() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    for (now_playing, wanted) in [(false, 29.0..32.5), (true, 59.0..61.0)] {
        let Some(mut window) = Window::playing(open(SIZE, 1.0), Backdrop::Mercury) else { return };
        window.change(|app| (app.settings.split_lyrics, app.settings.second_monitor) = (false, true));
        if now_playing {
            turn(&mut window.screen.runtime, "open-player");
        }
        window.screen.runtime.window_focus(false);
        window.draw(FRAME);
        // As long as what moves needs to come to rest in a window that isn't in front.
        window.watch(3.0, FRAME);
        let caret = |window: &Window| now_playing.then(|| rect(&window.screen.runtime, "wave-caret")[0]);
        let from = caret(&window);
        let seen = rate(&window.watch(2.0, FRAME), 2.0);
        assert!(wanted.contains(&seen), "{seen:.1} pictures a second, on Now Playing: {now_playing}");
        assert!(caret(&window) > from || !now_playing, "the playhead stands still");
        assert!(window.screen.runtime.state.moves_with_music(), "nobody listens to the song for it");
        // Nobody sees a window that is covered or put away, whatever it is set to.
        let rests = |window: &mut Window, what: &str| {
            window.watch(3.0, FRAME);
            let rate = rate(&window.watch(4.0, FRAME), 4.0);
            assert!(rate <= 3.0, "{what}: {rate:.1} pictures a second, on Now Playing: {now_playing}");
        };
        window.change(|app| app.set_visible(false, app.now));
        rests(&mut window, "covered");
        window.change(|app| app.set_visible(true, app.now));
        window.watch(1.0, FRAME);
        let seen = rate(&window.watch(2.0, FRAME), 2.0);
        assert!(wanted.contains(&seen), "back in sight: {seen:.1} pictures a second, on Now Playing: {now_playing}");
        window.change(|app| app.settings.second_monitor = false);
        rests(&mut window, "with the mode off again");
    }
}

/// The picture is asked for by a wake, and Rune is told that no view reads what it is for. A press
/// that comes with it has to be seen all the same.
#[test]
fn a_press_in_the_frame_of_a_picture_that_is_due_is_answered_in_that_frame() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    for wait in 0..4 {
        let Some(mut window) = Window::playing(counting(SIZE), Backdrop::Mercury) else { return };
        window.watch(1.0 + f64::from(wait) * FRAME, FRAME);
        let before = builds();
        tap(&mut window.screen.runtime, "tool-devices");
        assert!(builds() > before, "{wait} refreshes on, the press changed nothing in sight");
        assert!(window.screen.runtime.find("connect-panel").is_some(), "{wait} refreshes on, no panel");
    }
}

/// The view is built for what it shows, and what the music moves isn't in it.
#[test]
fn pictures_of_what_the_music_moves_build_no_view() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let Some(mut window) = Window::playing(counting(SIZE), Backdrop::Mercury) else { return };
    window.watch(1.0, FRAME);
    let before = builds();
    let pictures = window.watch(4.0, FRAME).len();
    // The time beside the playhead changes once a second.
    assert!(pictures > 100 && builds() - before <= 6, "{} views for {pictures} pictures", builds() - before);
}

/// Tint's own switch, as well as the system's.
#[test]
fn with_motion_off_the_words_and_the_pages_jump_and_with_it_on_again_they_glide() {
    let mut runtime = open(SIZE, 1.0);
    turn(&mut runtime, "lyrics");
    settle(&mut runtime);
    tap(&mut runtime, "play");
    let mut steps = |still: bool, seconds: f64| {
        runtime.update(|app, _| app.settings.reduce_motion = still);
        let mut places = Vec::new();
        for _ in 0..(seconds / FRAME) as usize {
            let y = rect(&runtime, "line-9")[1];
            if places.last() != Some(&y) {
                places.push(y);
            }
            runtime.frame(FRAME);
        }
        places.len()
    };
    // The seventh line begins 5.5 seconds on, and each of the next ones a few seconds after the last.
    assert!(steps(true, 6.5) <= 3, "the words glide with motion off");
    assert!(steps(false, 8.0) > 10, "the words jump with motion on");
}
