//! Where the window was left, for the next one to open there, how large the first one is,
//! and how large the screen is that a window is on, which everything in it is drawn for.

use rune::{WindowHandle, WindowPlacement};
use serde::{Deserialize, Serialize};
use std::cell::Cell;
use tint_ui::app::{MIN_SIZE, SIZE};
use tint_ui::growth;

/// The window's own frame, in the desktop's pixels, and whether it filled the
/// screen. The frame it goes back to then is the last one it had by itself.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Place {
    position: (i32, i32),
    size: (u32, u32),
    /// Pixels to a point on the display it was on: a Mac's desktop counts in points.
    scale: f64,
    maximized: bool,
    /// The size of that display, in pixels. It wasn't kept up to 0.5.13, when nothing grew on a large one.
    #[serde(default)]
    screen: Option<(u32, u32)>,
}

impl Place {
    /// What to keep of a window that came to rest at `now` and was at `last` before.
    /// One in full screen or in the Dock keeps the place it returns to.
    pub fn after(last: Option<Place>, now: WindowPlacement) -> Option<Place> {
        if now.full_screen || now.minimized {
            return last;
        }
        let screen = now.display.map(|(_, size)| size);
        let place = Place { position: now.position, size: now.content_size, scale: now.scale, maximized: now.maximized, screen };
        // Windows knows the frame it goes back to, a Mac doesn't say.
        Some(match (now.maximized, now.restore, last) {
            (true, Some((position, size)), _) => Place { position, size, ..place },
            (true, None, Some(last)) => Place { maximized: true, ..last },
            _ => place,
        })
    }
}

impl From<Place> for WindowPlacement {
    fn from(place: Place) -> WindowPlacement {
        WindowPlacement {
            position: place.position,
            content_position: place.position,
            content_size: place.size,
            scale: place.scale,
            maximized: place.maximized,
            restore: place.maximized.then_some((place.position, place.size)),
            ..WindowPlacement::default()
        }
    }
}

thread_local! {
    /// The size of the screen the window is on, in points. A window belongs to one thread.
    static SCREEN: Cell<Option<(f32, f32)>> = const { Cell::new(None) };
    /// Where the window was left, until it has opened and been told where that is now.
    static LEFT: Cell<Option<Place>> = const { Cell::new(None) };
}

/// The window is about to open at `last`.
pub fn returns(last: &Place) {
    LEFT.set(Some(*last));
}

/// The size, in points, for a window that comes back to another screen than it was left on, where it isn't right:
/// as small on a monitor as it was on a laptop, with everything in it, or as large on the laptop as it was on the
/// monitor, with the player beyond the edge. It takes that size in the middle of the screen. Only once, right after
/// it has opened: whatever it is given from then on is the listener's own choice.
pub fn misfit(now: &WindowPlacement) -> Option<(f32, f32)> {
    let (last, display) = (LEFT.take()?, now.display?);
    if now.maximized || now.full_screen || now.minimized || (last.screen, last.scale) == (Some(display.1), now.scale) {
        return None;
    }
    let points = |pixels: (u32, u32), scale: f64| ((f64::from(pixels.0) / scale) as f32, (f64::from(pixels.1) / scale) as f32);
    let (size, growth) = (points(now.content_size, now.scale), growth::on_a_screen(points(display.1, now.scale)));
    let there = last.screen.map(|screen| points(screen, last.scale));
    let usual = (SIZE.0 * growth, SIZE.1 * growth);
    if growth > there.map_or(1.0, growth::on_a_screen) && size.0 < usual.0 && size.1 < usual.1 {
        return Some(usual);
    }
    let ((left, top), free) = now.work_area.unwrap_or(display);
    let within = |at: i32, side: u32, from: i32, whole: u32| at >= from && i64::from(at) + i64::from(side) <= i64::from(from) + i64::from(whole);
    let ((x, y), (width, height)) = (now.content_position, now.content_size);
    if within(x, width, left, free.0) && within(y, height, top, free.1) {
        return None;
    }
    // As much smaller as everything in it is, and what a hand can take hold of is inside.
    let smaller = (growth / growth::in_a_window(there?, points(last.size, last.scale))).min(1.0);
    let room = points(free, now.scale);
    let side = |size: f32, room: f32, least: f32| (size * smaller).min(room - AROUND).max(least);
    Some((side(size.0, room.0, MIN_SIZE.0), side(size.1, room.1, MIN_SIZE.1)))
}

/// `State::screen`. None before there is a window, and where the system doesn't say.
pub fn screen() -> Option<(f32, f32)> {
    SCREEN.get()
}

/// `App::on_window`: its first picture is drawn right after this, as large as it stays.
pub fn opened(window: &WindowHandle) {
    if let Some(display) = window.display() {
        came_to(display.size, display.scale);
    }
}

/// `App::on_placement`: whether the window has come to a screen of another size, or the listener
/// has given this one another. Everything in it is built again then.
pub fn moved(now: &WindowPlacement) -> bool {
    now.display.is_some_and(|(_, size)| came_to(size, now.scale))
}

fn came_to(pixels: (u32, u32), scale: f64) -> bool {
    let points = |side: u32| (f64::from(side) / scale) as f32;
    let size = (points(pixels.0), points(pixels.1));
    // A screen that is being unplugged has no size for a moment.
    let known = [size.0, size.1].into_iter().all(|side| side.is_finite() && side >= 1.0);
    known && SCREEN.replace(Some(size)) != Some(size)
}

/// What is left free round a window that would like more room than there is, in points: its
/// lower edge has to be there to be taken hold of.
const AROUND: f32 = 24.0;

/// A screen, and what of it no bar of the system's lies over, in pixels.
#[derive(Clone, Copy)]
struct Room {
    screen: (u32, u32),
    free: (u32, u32),
}

/// The size a first window opens at where the usual one isn't right, in pixels. On a large screen
/// it is larger by what everything in it is. And most laptops with Windows make 1.25 pixels a
/// point: there the usual window is taller than what a screen of 1080 has above its taskbar,
/// and the player would be behind it. A Mac sees to that itself.
pub fn first() -> Option<(u32, u32)> {
    let scale = rune::primary_display_scale()?;
    fitted(room(scale)?, scale)
}

fn fitted(room: Room, scale: f32) -> Option<(u32, u32)> {
    let pixels = |points: f32| (points * scale).round() as u32;
    let grown = growth::on_a_screen((room.screen.0 as f32 / scale, room.screen.1 as f32 / scale));
    let side = |free: u32, usual: f32, least: f32| pixels(usual * grown).min(free.saturating_sub(pixels(AROUND))).max(pixels(least));
    let size = (side(room.free.0, SIZE.0, MIN_SIZE.0), side(room.free.1, SIZE.1, MIN_SIZE.1));
    (size != (pixels(SIZE.0), pixels(SIZE.1))).then_some(size)
}

/// The main screen, where a first window opens.
#[cfg(windows)]
fn room(_: f32) -> Option<Room> {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext};
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN, SPI_GETWORKAREA, SystemParametersInfoW};
    let mut free = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    // SAFETY: the question writes one rectangle, which is what it is given. Before it has a
    // window a program is told sizes as if a point were a pixel, unless its thread says otherwise.
    let (told, screen) = unsafe {
        let before = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let told = SystemParametersInfoW(SPI_GETWORKAREA, 0, (&raw mut free).cast(), 0);
        let screen = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        SetThreadDpiAwarenessContext(before);
        (told, screen)
    };
    let side = |from: i32, to: i32| u32::try_from(to - from).ok().filter(|side| *side > 0);
    let free = if told == 0 { None } else { side(free.left, free.right).zip(side(free.top, free.bottom)) };
    Some(Room { screen: side(0, screen.0).zip(side(0, screen.1))?, free: free? })
}

/// The screen with the menu bar, where a first window opens. None if it isn't a large one: a Mac
/// has a usual window fit a small screen by itself.
#[cfg(target_os = "macos")]
fn room(scale: f32) -> Option<Room> {
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSScreen;
    use objc2_foundation::NSRect;
    let first = NSScreen::screens(MainThreadMarker::new()?).firstObject()?;
    // Rune makes points of a new window's pixels by the screen in use, which may be another one.
    let pixels = |frame: NSRect| ((frame.size.width as f32 * scale).round() as u32, (frame.size.height as f32 * scale).round() as u32);
    let whole = first.frame();
    let large = growth::on_a_screen((whole.size.width as f32, whole.size.height as f32)) > 1.0;
    large.then(|| Room { screen: pixels(whole), free: pixels(first.visibleFrame()) })
}

#[cfg(not(any(target_os = "macos", windows)))]
fn room(_: f32) -> Option<Room> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a first window is on a screen of these pixels with a taskbar of 40 points.
    fn opens(screen: (u32, u32), scale: f32) -> Option<(u32, u32)> {
        fitted(Room { screen, free: (screen.0, screen.1 - (40.0 * scale) as u32) }, scale)
    }

    /// The screens Windows' laptops have.
    #[test]
    fn a_first_window_has_room_above_the_taskbar_and_no_page_is_cut_off() {
        assert_eq!(opens((3840, 2160), 2.0), None, "the usual size");
        assert_eq!(opens((1920, 1080), 1.0), None);
        assert_eq!(opens((1920, 1080), 1.25), Some((1700, 1000)));
        assert_eq!(opens((1920, 1080), 1.5), Some((1884, 984)));
        assert_eq!(opens((1366, 768), 1.0), Some((1342, 704)));
        // Larger than the screen rather than smaller than a page can be.
        assert_eq!(opens((1366, 768), 1.25), Some((1336, 750)));
    }

    #[test]
    fn a_first_window_on_a_large_screen_is_as_much_of_it_as_on_a_small_one() {
        let share = |screen: (u32, u32), scale: f32| {
            let (width, height) = opens(screen, scale).unwrap_or(((SIZE.0 * scale) as u32, (SIZE.1 * scale) as u32));
            assert!(width < screen.0 && height < screen.1 - (40.0 * scale) as u32, "{width}x{height} on {screen:?}");
            (width as f32 / screen.0 as f32, height as f32 / screen.1 as f32)
        };
        let usual = share((1920, 1080), 1.0);
        for (screen, scale) in [((2560, 1440), 1.0), ((3840, 2160), 1.0), ((3840, 2160), 1.5), ((5120, 2880), 2.0)] {
            let (width, height) = share(screen, scale);
            assert!((width - usual.0).abs() < 0.04 && (height - usual.1).abs() < 0.04, "{width} by {height} of {screen:?} at {scale}, {usual:?} on a laptop");
        }
        // As tall as an ultra-wide screen has room for, and no wider for all its width.
        assert_eq!(opens((3440, 1440), 1.0), opens((2560, 1440), 1.0));
        // One on its side is no wider than a laptop's, and so is the window.
        assert_eq!(opens((1440, 2560), 1.0), None);
    }

    #[test]
    fn everything_is_built_again_for_a_screen_of_another_size_and_not_for_a_move() {
        let on = |size, scale, position| WindowPlacement { display: Some(((0, 0), size)), scale, position, ..WindowPlacement::default() };
        assert_eq!(screen(), None);
        assert!(moved(&on((3024, 1964), 2.0, (0, 0))));
        assert_eq!(screen(), Some((1512.0, 982.0)));
        assert!(!moved(&on((3024, 1964), 2.0, (400, 90))), "a window being dragged");
        assert!(moved(&on((3840, 2160), 1.0, (3100, 0))), "to the monitor beside it");
        assert_eq!(screen(), Some((3840.0, 2160.0)));
        assert!(moved(&on((3840, 2160), 1.5, (3100, 0))), "the listener has everything drawn larger there");
        assert_eq!(screen(), Some((2560.0, 1440.0)));
        for nowhere in [WindowPlacement::default(), on((0, 0), 1.0, (0, 0)), on((3840, 2160), 0.0, (0, 0))] {
            assert!(!moved(&nowhere));
            assert_eq!(screen(), Some((2560.0, 1440.0)), "the last one it was on");
        }
    }

    #[test]
    fn a_window_an_older_tint_left_small_on_a_monitor_opens_as_a_first_one_would_once() {
        let older: Place = serde_json::from_str(r#"{"position":[300,200],"size":[1360,860],"scale":1.0,"maximized":false}"#).unwrap();
        let on = |screen: (u32, u32), content_size: (u32, u32)| WindowPlacement { display: Some(((0, 0), screen)), content_size, ..older.into() };
        returns(&older);
        assert_eq!(misfit(&on((3840, 2160), (1360, 860))), Some((SIZE.0 * 2.0, SIZE.1 * 2.0)));
        assert_eq!(misfit(&on((3840, 2160), (1360, 860))), None, "made small again it stays so");
        // What is kept from now on is the listener's own choice.
        returns(&Place::after(Some(older), on((3840, 2160), (1360, 860))).unwrap());
        assert_eq!(misfit(&on((3840, 2160), (1360, 860))), None);
        for (screen, size) in [((1728, 1117), (1360, 860)), ((1920, 1080), (1000, 700)), ((3840, 2160), (3000, 1900)), ((3840, 2160), (1360, 2000))] {
            returns(&older);
            assert_eq!(misfit(&on(screen, size)), None, "{size:?} on {screen:?}");
        }
        returns(&older);
        assert_eq!(misfit(&WindowPlacement { maximized: true, ..on((3840, 2160), (1360, 860)) }), None);
        // Where it stood beyond the edge it was put there, as far as anybody knows.
        returns(&older);
        assert_eq!(misfit(&on((1512, 982), (1360, 860))), None);
    }

    /// Whoever takes the laptop from its monitor has no edge there to make the window smaller by.
    #[test]
    fn a_window_that_was_left_on_another_screen_opens_as_large_as_it_would_be_here() {
        let monitor = ((2560, 1440), 1.0);
        let on = |(screen, scale): ((u32, u32), f64), position: (i32, i32), size: (f32, f32)| {
            let pixels = |points: f32| (f64::from(points) * scale).round() as u32;
            let at = ((f64::from(position.0) * scale) as i32, (f64::from(position.1) * scale) as i32);
            let bar = pixels(40.0);
            WindowPlacement {
                position: at,
                content_position: at,
                content_size: (pixels(size.0), pixels(size.1)),
                scale,
                display: Some(((0, 0), screen)),
                work_area: Some(((0, bar as i32), (screen.0, screen.1 - bar))),
                ..WindowPlacement::default()
            }
        };
        let left = |screen, position, size| returns(&Place::after(None, on(screen, position, size)).unwrap());
        let (first, corner) = ((1768.0, 1118.0), (396, 150));
        // A MacBook, and Windows' most usual laptop.
        for laptop in [((3024, 1964), 2.0), ((1920, 1080), 1.0)] {
            left(monitor, corner, first);
            let (width, height) = misfit(&on(laptop, corner, first)).expect("it is larger than the screen");
            assert!((width - SIZE.0).abs() < 1.0 && (height - SIZE.1).abs() < 1.0, "{width}x{height} on {laptop:?}");
            // As large as it was where it had been small, and in sight again.
            left(monitor, (1500, 600), (1000.0, 700.0));
            assert_eq!(misfit(&on(laptop, (1500, 600), (1000.0, 700.0))), Some((1000.0, 700.0)), "{laptop:?}");
            // And back to the monitor, as a first one would open there.
            left(laptop, (60, 60), SIZE);
            assert_eq!(misfit(&on(monitor, (60, 60), SIZE)).map(|size| (size.0.round(), size.1.round())), Some(first), "{laptop:?}");
        }
        // One with room for it everywhere stays where it was put.
        left(monitor, corner, (940.0, 700.0));
        assert_eq!(misfit(&on(((1920, 1080), 1.0), corner, (940.0, 700.0))), None);
        // On its own screen it may stand beyond the edge: that is where it was put.
        left(monitor, (1500, 600), first);
        assert_eq!(misfit(&on(monitor, (1500, 600), first)), None);
        // Never smaller than a page can be, and never as large as all there is.
        left(((3840, 2160), 1.0), (0, 40), (3700.0, 2000.0));
        let (width, height) = misfit(&on(((1366, 768), 1.0), (0, 40), (3700.0, 2000.0))).unwrap();
        assert!(width >= MIN_SIZE.0 && height >= MIN_SIZE.1 && width <= 1366.0 - AROUND && height <= 728.0 - AROUND, "{width}x{height}");
    }

    #[test]
    fn the_first_picture_is_drawn_for_the_screen_the_window_opened_on() {
        let mut app = crate::account::window(crate::vault::Vault::default(), std::sync::Arc::new(crate::computer::Bare));
        came_to((3840, 2160), 1.0);
        tint_ui::app::poll(&mut app, 0.0, &mut rune::Tx::default());
        assert_eq!(app.screen, Some((3840.0, 2160.0)), "nothing is drawn before the first of these");
    }

    #[cfg(windows)]
    #[test]
    fn this_computers_screen_has_a_size_whoever_asks() {
        let Room { screen, free } = room(1.0).expect("a screen");
        assert!(free.0 >= 640 && free.1 >= 400, "{free:?}");
        assert!(screen.0 >= free.0 && screen.1 >= free.1, "{free:?} of {screen:?}");
    }

    fn at(position: (i32, i32), size: (u32, u32)) -> WindowPlacement {
        WindowPlacement { position, content_size: size, scale: 2.0, ..WindowPlacement::default() }
    }

    #[test]
    fn a_window_that_filled_the_screen_goes_back_to_the_frame_it_had() {
        let own = Place::after(None, at((300, 200), (2720, 1720)));
        let whole = WindowPlacement { maximized: true, ..at((0, 50), (3456, 2100)) };
        let filled = Place::after(own, whole).unwrap();
        assert_eq!((filled.position, filled.size, filled.maximized), ((300, 200), (2720, 1720), true));
        // Windows says itself what that frame is, and it may have moved to another display.
        let moved = Place::after(own, WindowPlacement { restore: Some(((-1800, 90), (1880, 1200))), ..whole }).unwrap();
        assert_eq!((moved.position, moved.size), ((-1800, 90), (1880, 1200)));
        let opened = WindowPlacement::from(filled);
        assert!(opened.maximized && opened.restore == Some(((300, 200), (2720, 1720))));
    }

    #[test]
    fn a_window_in_full_screen_or_in_the_dock_keeps_its_place() {
        let own = Place::after(None, at((300, 200), (2720, 1720)));
        for away in [WindowPlacement { full_screen: true, ..at((0, 0), (3456, 2234)) }, WindowPlacement { minimized: true, ..at((9, 9), (1, 1)) }] {
            assert_eq!(Place::after(own, away), own);
            assert_eq!(Place::after(None, away), None);
        }
    }
}
