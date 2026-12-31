//! How often the window is drawn: often enough to look smooth, and no more, for every picture
//! costs the graphics card the whole window.

use super::backdrop::{Screen, TURN, behind};
use super::{FRAME, builds, centre, counting, open, rect, settle, tap, to_words, turn};
use rune::Runtime;
use rune::compose::Compositor;
use tint_ui::app::{Intent, SIZE, Tint};
use tint_ui::backdrop::Backdrop;
use tint_ui::settings::Style;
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

    /// What the music moves on Now Playing, as it is painted: the shapes round the cover, where each is and how
    /// large, and where in the window the middle of the playhead's caret is, in thousandths of a point.
    fn sung(&self) -> (Vec<[u32; 4]>, i64) {
        let runtime = &self.screen.runtime;
        let [left, top, width, height] = rect(runtime, "visualizer-ring");
        let part = |place: &[f32; 4]| {
            let [x, y, w, h] = *place;
            x >= left && x + w <= left + width && y >= top && y + h <= top + height && w < 60.0
        };
        let ring = runtime.instances().iter().map(|instance| instance.rect).filter(part).map(|place| place.map(f32::to_bits)).collect();
        (ring, (f64::from(self.caret()) * 1_000.0).round() as i64)
    }

    /// The middle of the caret in the last picture. The window has a pixel to the point.
    fn caret(&self) -> f32 {
        self.screen.gfx.caret().expect("a caret")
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
        self.woken_for(seconds, hertz, |_| true)
    }

    /// The same of those pictures alone that `counts` says count.
    fn woken_for(&mut self, seconds: f64, hertz: f64, counts: impl FnMut(&Window) -> bool) -> Vec<i64> {
        self.woken_by(seconds, hertz, |_, _| false, counts)
    }

    /// The same with a `hand` at the window, which is told how many seconds have gone. The window is drawn with the
    /// next refresh for what it does, which it says it did.
    fn woken_by(&mut self, seconds: f64, hertz: f64, mut hand: impl FnMut(&mut Window, f64) -> bool, mut counts: impl FnMut(&Window) -> bool) -> Vec<i64> {
        let every = 1.0 / hertz;
        let (began, _) = display::NOW.get();
        let (mut now, mut stayed) = (began, Vec::new());
        while now < began + seconds {
            let touched = hand(self, now - began);
            let wake = self.screen.runtime.next_wake().map_or(f64::MAX, |wait| wait.as_secs_f64());
            let late = 0.0005 + 0.0005 * (now * 6007.0).sin();
            let next = if touched || self.moves() { ((now / every).floor() + 1.0) * every + 0.0002 } else { display::wakes(now, wake.max(0.0), every) + late };
            self.undrawn += next - now;
            let moves = touched || self.moves();
            display::NOW.set((next, every));
            let drawn = self.wake(next - now);
            now = next;
            if moves || drawn {
                self.screen.compose(std::mem::take(&mut self.undrawn), false);
                if !counts(self) {
                    continue;
                }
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
fn the_song_menu_keeps_the_background_on_its_usual_beat() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    display::NOW.set((3.0, FRAME));
    let Some(mut window) = Window::playing(open(SIZE, 1.0), Backdrop::Mercury) else { return };
    window.screen.runtime.state.watch_display(display::refresh);
    turn(&mut window.screen.runtime, "playlist-1");
    let [left, top, _, height] = rect(&window.screen.runtime, "row-101");
    window.screen.runtime.pointer_move(left + 200.0, top + height / 2.0);
    window.woken(1.0, 60.0);
    tap(&mut window.screen.runtime, "row-101-more");
    window.woken(1.0, 60.0);
    let seen = window.woken(2.0, 60.0);
    assert!(window.screen.runtime.popup_menu().is_none());
    assert!(window.screen.runtime.find("song-menu").is_some());
    assert!((59..=61).contains(&seen.len()) && seen.iter().all(|&gap| gap == 2), "{seen:?}");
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
/// display to another. The playhead of the page that is open was made for the display before, once: one that glided
/// had the window drawn at every refresh until the song was over, and one that was moved on by the pictures stood
/// still for a second at a time where those come with every refresh.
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
            window.caret()
        };
        let mut places: Vec<f32> = (0..20).map(|_| place(&mut window)).collect();
        places.dedup();
        assert!(places.len() >= 18, "from {before} to {now} Hz the playhead was in {} places in two seconds", places.len());
    }
}

/// The pointer over the playhead has the window drawn at every refresh, for the bubble that follows it. The next
/// picture for the music was counted from the last one of any kind, so it never came: the visualizer stood still for
/// as long as the pointer moved, and the playhead went on in steps. The playhead has its place in every picture now.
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
        let (mut shapes, mut places, mut before) = (0_u32, 0_u32, window.sung());
        for at in 1..=hertz as usize {
            let now = began + at as f64 * every + 0.0002;
            let gap = now - display::NOW.get().0;
            display::NOW.set((now, every));
            // There and back over the line's end.
            let along = 0.8 + 0.15 * (at as f32 * 0.05).sin();
            window.screen.runtime.pointer_move(left + width * along, top + height / 2.0);
            window.screen.runtime.frame_after_gap(gap);
            window.undrawn = 0.0;
            window.screen.compose(gap, false);
            let sung = window.sung();
            shapes += u32::from(sung.0 != before.0);
            places += u32::from(sung.1 != before.1);
            before = sung;
        }
        let near = (f64::from(shapes) - wanted).abs() <= 2.0;
        assert!(near, "{hertz} Hz, slow: {slow}: {shapes} shapes in a second under the pointer, and {wanted} without it");
        assert!(f64::from(places) >= wanted - 2.0, "{hertz} Hz, slow: {slow}: the playhead was in {places} places in a second");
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
    to_words(&mut window.screen.runtime);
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
        let caret = |window: &Window| now_playing.then(|| window.caret());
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

/// A page the size of the window takes Rune 1.8 ms of a small core to go over, which it does when anything that is
/// bound moved, a hairline by half a pixel as well. A shape is drawn again by itself where nothing else did. With the
/// playhead bound to the song it was every fifth picture of Home, every third of Now Playing, and all of them where
/// the visualizer is a strip. The times change once a second.
#[test]
fn what_the_music_moves_is_drawn_without_going_over_the_page() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let pages = [("home-playing", 30.0), ("playlist-playing", 30.0), ("rays", 60.0), ("bars", 60.0), ("wave", 60.0)];
    for (scene, hertz) in pages.into_iter().chain([("strip-rays", 60.0), ("strip-bars", 60.0), ("strip-wave", 60.0), ("tv", 60.0)]) {
        let mut runtime = open(SIZE, 2.0);
        let (_, set) = crate::SCENES.iter().find(|(name, _)| *name == scene).expect("a scene");
        runtime.update(|app, _| {
            set(app);
            // Words that go on to the next line move the page, and have to.
            app.settings.split_lyrics = false;
        });
        let Some(mut screen) = Screen::over(runtime, SIZE, 2.0) else { return };
        let mut pictures = |seconds: f64| {
            let count = (seconds * hertz) as usize;
            let over = |screen: &Screen| u32::from(screen.runtime.core().last_frame_paint_passes() > 0);
            (0..count)
                .map(|_| {
                    screen.runtime.frame_after_gap(1.0 / hertz);
                    let walked = over(&screen);
                    screen.compose(1.0 / hertz, false);
                    walked
                })
                .sum::<u32>()
        };
        pictures(3.0);
        let walked = pictures(3.0);
        assert!(walked <= 4, "{scene}: {walked} times over the page in three seconds");
    }
}

/// Every picture has the caret where the song is, and none where it was: on the element it was drawn for, it
/// was up to a second behind. Paused it stays there, and from there it glides when the song is moved.
#[test]
fn the_caret_is_where_the_song_is_in_every_picture() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    for style in [Style::Circular, Style::Normal] {
        let mut runtime = open(SIZE, 1.0);
        runtime.update(|app, _| (app.settings.split_lyrics, app.settings.visualizer.style) = (false, style));
        turn(&mut runtime, "open-player");
        let Some(mut screen) = Screen::over(runtime, SIZE, 1.0) else { return };
        screen.run(1.0);
        let [left, _, width, _] = rect(&screen.runtime, "progress-stage");
        let half = rect(&screen.runtime, "wave-caret")[2] / 2.0;
        let sung = |screen: &Screen| {
            let state = &screen.runtime.state;
            let share = (state.player.position_ms(state.now) / state.player.duration_ms()) as f32;
            left + half + share * (width - half * 2.0)
        };
        let caret = |screen: &Screen| screen.gfx.caret().expect("a caret");
        screen.toggle_playback();
        for picture in 0..150 {
            screen.render(FRAME, false);
            let (at, wanted) = (caret(&screen), sung(&screen));
            assert!((at - wanted).abs() < 0.02, "{style:?}: the caret at {at} in picture {picture}, the song at {wanted}");
        }
        screen.toggle_playback();
        screen.render(FRAME, false);
        let stays = caret(&screen);
        assert!((stays - sung(&screen)).abs() < 0.02);
        screen.run(1.0);
        assert_eq!(caret(&screen), stays, "{style:?}: it goes on with the song paused");
        let element = |screen: &Screen| centre(&screen.runtime, "wave-caret");
        assert!((element(&screen) - stays).abs() < 0.6, "{style:?}: the element was left behind, at {}", element(&screen));
        screen.runtime.update(|app, tx| {
            let (generation, position_ms) = (app.player.generation, app.player.duration_ms() * 0.9);
            app.send(tx, Intent::Seek { generation, position_ms });
        });
        let mut places = vec![stays];
        for _ in 0..60 {
            screen.render(FRAME, false);
            places.push(caret(&screen));
        }
        let steps: Vec<f32> = places.windows(2).map(|pair| pair[1] - pair[0]).collect();
        let far = places[60] - stays;
        assert!((places[60] - sung(&screen)).abs() < 0.6 && far > 200.0, "{style:?}: from {stays} to {}", places[60]);
        assert!(steps.iter().all(|step| *step > -1.0 && *step < far * 0.4), "{style:?}: it jumps: {steps:?}");
        assert!(steps.iter().filter(|step| **step > 1.0).count() > 5, "{style:?}: it jumps: {steps:?}");
    }
}

/// The ball is there under the pointer, and nowhere else. It goes with every step of the song then, and with the
/// times when nobody can see it.
#[test]
fn all_of_the_bars_playhead_goes_with_the_song_under_the_pointer() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let Some(mut window) = Window::playing(open(SIZE, 1.0), Backdrop::Mercury) else { return };
    // Ten times as fast as a song is, for the bar is short.
    window.change(|app| {
        app.player.clock.position_ms = 0.0;
        if let Some(track) = &mut app.player.track {
            track.duration_ms /= 10.0;
        }
    });
    let [left, top, width, height] = rect(&window.screen.runtime, "progress");
    // How far the ball gets behind the song in two seconds.
    let behind = |window: &mut Window| {
        let apart = |window: &mut Window| {
            window.watch(0.1, FRAME);
            let runtime = &window.screen.runtime;
            (left + runtime.state.progress_played() * width - centre(runtime, "progress-ball")).abs()
        };
        (0..20).map(|_| apart(window)).fold(0.0, f32::max)
    };
    let unseen = behind(&mut window);
    assert!(unseen > 5.0, "nobody sees the ball, and it goes along: {unseen} points behind");
    window.screen.runtime.pointer_move(left + width / 2.0, top + height / 2.0);
    window.watch(0.2, FRAME);
    let seen = behind(&mut window);
    assert!(seen < 0.6, "the ball is {seen} points behind under the pointer");
    window.screen.runtime.pointer_move(left + width / 2.0, top - 300.0);
    window.watch(0.2, FRAME);
    assert!(behind(&mut window) > 5.0, "it goes along after the pointer has left");
}

/// Tint's own switch, as well as the system's.
#[test]
fn with_motion_off_the_words_and_the_pages_jump_and_with_it_on_again_they_glide() {
    let mut runtime = open(SIZE, 1.0);
    turn(&mut runtime, "bar-lyrics");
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

/// Every blink of the caret had the window drawn between two pictures for the music, and the background behind Search
/// went on unevenly. It blinks while nothing moves, and stands there from the song's first picture on.
#[test]
fn the_caret_in_search_keeps_the_background_on_its_usual_beat() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    for (hertz, stays) in [(60.0, 2), (144.0, 5)] {
        display::NOW.set((3.0, 1.0 / hertz));
        let Some(mut window) = Window::playing(open(SIZE, 1.0), Backdrop::Mercury) else { return };
        // Without the keyboard a window has no caret at all.
        window.screen.runtime.window_focus(true);
        window.screen.runtime.state.watch_display(display::refresh);
        window.out_of_step();
        for size in [(1920.0, 1080.0), SIZE] {
            window.screen.resize(size, 1.0);
            window.woken(0.5, hertz);
        }
        tap(&mut window.screen.runtime, "search-focus");
        window.woken(1.5, hertz);
        assert!(window.screen.runtime.state.search.field.focused);
        let blinks = |window: &Window| window.screen.runtime.core().motion_wake_deadline().is_some();
        for again in [false, true] {
            let seen = window.woken(4.0, hertz);
            assert!(!seen.is_empty() && seen.iter().all(|&gap| gap == stays), "{hertz} Hz, played again: {again}: {seen:?}");
            let (mut before, _) = (window.screen.gfx.backdrops_drawn(), window.seen.take());
            let behind = window.woken_for(4.0, hertz, |window| {
                let now = window.screen.gfx.backdrops_drawn();
                std::mem::replace(&mut before, now) != now
            });
            assert!(!behind.is_empty() && behind.iter().all(|&gap| gap == stays), "{hertz} Hz, the background, played again: {again}: {behind:?}");
            assert!(!blinks(&window));
            window.screen.toggle_playback();
            window.woken(3.0, hertz);
            assert!(blinks(&window), "it stands still with the song paused");
            window.screen.toggle_playback();
            window.woken(1.5, hertz);
        }
    }
}

/// The pointer went from the heading of an album, whose glass it had stirred up, to the bar. The window was drawn at
/// every refresh until the glass had settled, 1.7 seconds later, and when that was over the background stood still for
/// 8 refreshes of a display of 144 in place of 5. On a display of 60 it was 3 in place of 2, now and then.
#[test]
fn the_background_goes_on_evenly_as_the_pointer_leaves_a_heading_for_the_bar() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    // Hertz, whether the graphics are slow, the refreshes a picture of the background is there for, and one more only
    // where what settles has the window drawn at a pace that isn't a multiple of the background's.
    // On the faster display it is two more once, as the glass comes to rest: whether it is depends on where on the
    // heading the pointer set out, for that is how long the glass takes.
    for (hertz, slow, stays, most) in [(60.0, false, 2, 2), (60.0, true, 2, 2), (144.0, false, 5, 7), (144.0, true, 5, 7)] {
        for (album, wait) in [(true, 0), (true, 1), (true, 2), (false, 0), (false, 1)] {
            display::NOW.set((3.0, 1.0 / hertz));
            let Some(mut window) = Window::playing(open(SIZE, 1.0), Backdrop::Mercury) else { return };
            // After some moves of the pointer a debug build makes the views again, to see that they are the same.
            window.screen.runtime.check_live_only(false);
            window.screen.runtime.state.watch_display(display::refresh);
            window.screen.gfx.set_slow(slow);
            window.out_of_step();
            if album {
                window.screen.runtime.update(|app, _| _ = app.nav.open("spotify:album:1"));
            }
            window.woken(3.0, hertz);
            let from = (SIZE.0 * 0.6, SIZE.1 * 0.2);
            window.screen.runtime.pointer_move(from.0, from.1);
            window.woken(2.0 + f64::from(wait) / hertz, hertz);
            let [left, top, width, _] = rect(&window.screen.runtime, "bar-song");
            let to = (left + width / 2.0, top + 4.0);
            let (mut drawn, mut pictures) = (window.screen.gfx.backdrops_drawn(), 0);
            window.seen = None;
            let hand = |window: &mut Window, gone: f64| {
                let along = (gone / 0.1) as f32;
                if along < 1.0 {
                    window.screen.runtime.pointer_move(from.0 + (to.0 - from.0) * along, from.1 + (to.1 - from.1) * along);
                }
                along < 1.0
            };
            let seen = window.woken_by(3.0, hertz, hand, |window| {
                pictures += 1;
                let now = window.screen.gfx.backdrops_drawn();
                std::mem::replace(&mut drawn, now) != now
            });
            let what = format!("{hertz} Hz, slow: {slow}, an album: {album}, {wait}");
            assert!(seen.len() > 80 && seen.iter().all(|gap| (stays - 1..=most).contains(gap)), "{what}: {seen:?}");
            assert!(seen.iter().filter(|gap| **gap > stays + 1).count() <= 1, "{what}: {seen:?}");
            assert!(seen[seen.len() - 20..].iter().all(|gap| *gap == stays), "{what}: {seen:?}");
            // Without what settles there are 90 in three seconds, and with every refresh of the faster display it had 287.
            assert!(pictures < 230, "{what}: {pictures} pictures in three seconds");
        }
    }
}
