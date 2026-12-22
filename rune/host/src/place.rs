//! Where the window was left, for the next one to open there, and how large the first one is.

use rune::WindowPlacement;
use serde::{Deserialize, Serialize};
use tint_ui::app::{MIN_SIZE, SIZE};

/// The window's own frame, in the desktop's pixels, and whether it filled the
/// screen. The frame it goes back to then is the last one it had by itself.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Place {
    position: (i32, i32),
    size: (u32, u32),
    /// Pixels to a point on the display it was on: a Mac's desktop counts in points.
    scale: f64,
    maximized: bool,
}

impl Place {
    /// What to keep of a window that came to rest at `now` and was at `last` before.
    /// One in full screen or in the Dock keeps the place it returns to.
    pub fn after(last: Option<Place>, now: WindowPlacement) -> Option<Place> {
        if now.full_screen || now.minimized {
            return last;
        }
        let place = Place { position: now.position, size: now.content_size, scale: now.scale, maximized: now.maximized };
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

/// What is left free round a window that would like more room than there is, in points: its
/// lower edge has to be there to be taken hold of.
const AROUND: f32 = 24.0;

/// The size a first window opens at where the usual one has no room, in pixels. Most laptops
/// with Windows make 1.25 pixels a point: there the usual window is taller than what a screen
/// of 1080 has above its taskbar, and the player would be behind it. A Mac sees to that itself.
pub fn first() -> Option<(u32, u32)> {
    let scale = rune::primary_display_scale()?;
    fitted(room()?, scale)
}

fn fitted(room: (u32, u32), scale: f32) -> Option<(u32, u32)> {
    let pixels = |points: f32| (points * scale).round() as u32;
    let side = |room: u32, usual: f32, least: f32| pixels(usual).min(room.saturating_sub(pixels(AROUND))).max(pixels(least));
    let size = (side(room.0, SIZE.0, MIN_SIZE.0), side(room.1, SIZE.1, MIN_SIZE.1));
    (size != (pixels(SIZE.0), pixels(SIZE.1))).then_some(size)
}

/// The main screen without its taskbar, in pixels: where a first window opens.
#[cfg(windows)]
fn room() -> Option<(u32, u32)> {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext};
    use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_GETWORKAREA, SystemParametersInfoW};
    let mut room = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    // SAFETY: the question writes one rectangle, which is what it is given. Before it has a
    // window a program is told sizes as if a point were a pixel, unless its thread says otherwise.
    let told = unsafe {
        let before = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let told = SystemParametersInfoW(SPI_GETWORKAREA, 0, (&raw mut room).cast(), 0);
        SetThreadDpiAwarenessContext(before);
        told
    };
    let side = |from: i32, to: i32| u32::try_from(to - from).ok().filter(|side| *side > 0);
    if told == 0 { None } else { side(room.left, room.right).zip(side(room.top, room.bottom)) }
}

#[cfg(not(windows))]
fn room() -> Option<(u32, u32)> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The screens Windows' laptops have, without a taskbar of 40 points.
    #[test]
    fn a_first_window_has_room_above_the_taskbar_and_no_page_is_cut_off() {
        assert_eq!(fitted((2560, 1400), 1.0), None, "the usual size");
        assert_eq!(fitted((3840, 2080), 2.0), None);
        assert_eq!(fitted((1920, 1030), 1.25), Some((1700, 1000)));
        assert_eq!(fitted((1920, 1040), 1.0), None);
        assert_eq!(fitted((1920, 1020), 1.5), Some((1884, 984)));
        assert_eq!(fitted((1366, 728), 1.0), Some((1342, 704)));
        // Larger than the screen rather than smaller than a page can be.
        assert_eq!(fitted((1366, 718), 1.25), Some((1336, 750)));
    }

    #[cfg(windows)]
    #[test]
    fn this_computers_screen_has_a_size_whoever_asks() {
        let (width, height) = room().expect("a screen");
        assert!(width >= 640 && height >= 400, "{width}x{height}");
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
