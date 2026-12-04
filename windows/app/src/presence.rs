//! Whether anyone can see the window. Tint is meant to play beside a game, and the
//! usual place for its window then is under the game: minimised, or covered by a
//! full-screen window. In either case nothing is drawn and nothing is listened to.
//!
//! Windows tells a program when it is minimised but never when it is covered, so
//! this looks: at the windows above Tint's, for one that hides it whole. The app
//! asks once a second and only while a song plays.

/// A rectangle on the desktop, in pixels: left, top, right, bottom.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub struct Bounds {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl Bounds {
    /// True when nothing of `other` shows around this.
    pub fn hides(&self, other: &Bounds) -> bool {
        self.left <= other.left && self.top <= other.top && self.right >= other.right && self.bottom >= other.bottom
    }
}

/// True unless the window is known to be out of sight. Two or more windows that
/// only together cover it are not noticed: it then keeps drawing, which costs a
/// little and breaks nothing.
#[cfg(windows)]
pub fn in_sight(window: &slint::Window) -> bool {
    if window.is_minimized() {
        return false;
    }
    native::handle(window).is_none_or(native::in_sight)
}

/// A developer's machine: only minimising counts.
#[cfg(not(windows))]
pub fn in_sight(window: &slint::Window) -> bool {
    !window.is_minimized()
}

/// Tint's window is the one in front, as the Mac's `NSApp.isActive`.
#[cfg(windows)]
pub fn in_front(window: &slint::Window) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GA_ROOTOWNER, GetAncestor, GetForegroundWindow};
    let Some(handle) = native::handle(window) else { return true };
    // SAFETY: plain handle queries; a stale handle only makes them return null.
    unsafe {
        let front = GetForegroundWindow();
        // A menu or a file dialog of Tint's own counts as Tint.
        !front.is_null() && (front == handle || GetAncestor(front, GA_ROOTOWNER) == handle)
    }
}

#[cfg(not(windows))]
pub fn in_front(_window: &slint::Window) -> bool {
    true
}

/// The title bar Windows draws over the window's contents, in pixels at the
/// system's `scale`: 31 at 100% on Windows 10 and 11, rounded up.
fn title_bar(system: f32) -> f32 {
    32.0 * system
}

/// The largest interface size, over the system's scale `system`, at which the
/// window's smallest size (940 x 600 and a title bar) still fits `work`, the
/// part of the screen outside the taskbar: Large on a laptop at 150% would not.
pub fn largest_factor(work: Bounds, system: f32, minimum: (f32, f32)) -> f32 {
    let (width, height) = ((work.right - work.left) as f32, (work.bottom - work.top) as f32);
    (width / (minimum.0 * system)).min((height - title_bar(system)) / (minimum.1 * system))
}

/// Where the window goes and how large it is, in the screen's pixels: its
/// contents' size, and the top left of its frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    pub width: u32,
    pub height: u32,
    pub left: i32,
    pub top: i32,
}

/// The window at `scale`, `wanted` points large (the default, or its size
/// now), shrunk to what fits `work` but never below `minimum`. `at` is the
/// frame's top left now: kept where it fits, moved in where it doesn't; `None`
/// centres it. At 125% a window of the default 1220 x 800 at Standard's 1.12
/// would be 1120 pixels tall on a 1080 screen, and ended up past the taskbar.
pub fn place(work: Bounds, system: f32, scale: f32, wanted: (f32, f32), minimum: (f32, f32), at: Option<(i32, i32)>) -> Placement {
    let (room_width, room_height) = ((work.right - work.left) as f32, (work.bottom - work.top) as f32);
    let title = title_bar(system);
    let points_wide = wanted.0.min(room_width / scale).max(minimum.0);
    let points_high = wanted.1.min((room_height - title) / scale).max(minimum.1);
    let (width, height) = ((points_wide * scale).round() as i32, (points_high * scale).round() as i32);
    let outer = height + title.round() as i32;
    let fit = |at: i32, size: i32, low: i32, high: i32| if size >= high - low { low } else { at.clamp(low, high - size) };
    let (left, top) = match at {
        Some((left, top)) => (fit(left, width, work.left, work.right), fit(top, outer, work.top, work.bottom)),
        None => (fit(work.left + (work.right - work.left - width) / 2, width, work.left, work.right), fit(work.top + (work.bottom - work.top - outer) / 2, outer, work.top, work.bottom)),
    };
    Placement { width: width as u32, height: height as u32, left, top }
}

/// The scale Windows gives the window: its DPI over 96. Before the window
/// exists, the system's, which is the main screen's. Slint's own number isn't
/// it: it holds the interface size laid over Windows' scale, and before the
/// window first draws, the 1.0 it starts with (which once made Standard 1.12
/// over "1.00" at 125%, until the window was resized 25 s later).
#[cfg(windows)]
pub fn system_scale(window: &slint::Window) -> Option<f32> {
    use windows_sys::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow};
    // SAFETY: plain queries; a handle gone stale gives 0, which is refused.
    let dpi = unsafe { native::handle(window).map_or_else(|| GetDpiForSystem(), |handle| GetDpiForWindow(handle)) };
    (dpi > 0).then(|| dpi as f32 / 96.0)
}

#[cfg(not(windows))]
pub fn system_scale(_window: &slint::Window) -> Option<f32> {
    None
}

/// The screen the window is on, without the taskbar. `None` until the window exists.
#[cfg(windows)]
pub fn work_area(window: &slint::Window) -> Option<Bounds> {
    use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow};
    let handle = native::handle(window)?;
    // SAFETY: the monitor's handle comes from the window's; the info is sized as asked.
    unsafe {
        let monitor = MonitorFromWindow(handle, MONITOR_DEFAULTTONEAREST);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return None;
        }
        let work = info.rcWork;
        Some(Bounds { left: work.left, top: work.top, right: work.right, bottom: work.bottom })
    }
}

#[cfg(not(windows))]
pub fn work_area(_window: &slint::Window) -> Option<Bounds> {
    None
}

/// The main screen without the taskbar: where a new window opens.
#[cfg(windows)]
pub fn main_work_area() -> Option<Bounds> {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_GETWORKAREA, SystemParametersInfoW};
    let mut work = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    // SAFETY: the rectangle is what this question writes, sized as it expects.
    let read = unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, (&raw mut work).cast(), 0) };
    (read != 0 && work.right > work.left).then_some(Bounds { left: work.left, top: work.top, right: work.right, bottom: work.bottom })
}

#[cfg(not(windows))]
pub fn main_work_area() -> Option<Bounds> {
    None
}

/// The name a running Tint holds: one per signed-in user.
#[cfg(windows)]
const INSTANCE: &str = "Local\\Tint.Running";

/// True when no other Tint is running for this user; from then on this one
/// is the Tint the next one finds. A second Tint would run a second Soloist
/// and write over the first one's log.
#[cfg(windows)]
pub fn claim_single_instance() -> bool {
    use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
    use windows_sys::Win32::System::Threading::CreateMutexW;
    let name: Vec<u16> = INSTANCE.encode_utf16().chain([0]).collect();
    // SAFETY: the name is a terminated wide string that outlives the call. The
    // handle is never closed: Windows lets go of it when this process ends.
    unsafe {
        let mutex = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        mutex.is_null() || GetLastError() != ERROR_ALREADY_EXISTS
    }
}

#[cfg(not(windows))]
pub fn claim_single_instance() -> bool {
    true
}

/// Brings the running Tint's window to the front, restored if it was minimised.
/// Found by its title and by being another Tint.exe; a running Tint that hasn't
/// made its window yet is left alone.
#[cfg(windows)]
pub fn show_running_instance() {
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{EnumWindows, IsIconic, SW_RESTORE, SetForegroundWindow, ShowWindow};
    use windows_sys::core::BOOL;

    unsafe extern "system" fn visit(window: HWND, found: LPARAM) -> BOOL {
        // SAFETY: `found` is the address of the `HWND` below, alive for the whole walk.
        unsafe {
            if native::is_running_tint(window) {
                *(found as *mut HWND) = window;
                return 0;
            }
        }
        1
    }

    let mut found: HWND = std::ptr::null_mut();
    // SAFETY: the callback only reads windows and writes the one handle it was given.
    unsafe {
        EnumWindows(Some(visit), (&raw mut found) as LPARAM);
        if !found.is_null() {
            if IsIconic(found) != 0 {
                ShowWindow(found, SW_RESTORE);
            }
            // A program the listener just started may take the foreground.
            SetForegroundWindow(found);
        }
    }
}

#[cfg(not(windows))]
pub fn show_running_instance() {}

#[cfg(windows)]
pub fn animations_enabled() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW};

    let mut enabled = 1i32;
    let read = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut enabled).cast(), 0) };
    read == 0 || enabled != 0
}

#[cfg(not(windows))]
pub fn animations_enabled() -> bool {
    true
}

#[cfg(windows)]
mod native {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Foundation::{HWND, RECT};
    use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GW_HWNDPREV, GWL_EXSTYLE, GetWindow, GetWindowLongPtrW, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
        WS_EX_LAYERED, WS_EX_TRANSPARENT,
    };

    use super::Bounds;

    pub fn handle(window: &slint::Window) -> Option<HWND> {
        match window.window_handle().window_handle().ok()?.as_raw() {
            RawWindowHandle::Win32(handle) => Some(handle.hwnd.get() as HWND),
            _ => None,
        }
    }

    pub fn in_sight(window: HWND) -> bool {
        // SAFETY: every call takes a window handle and plain values, and a handle
        // that has gone stale only makes it fail, which each is checked for.
        unsafe {
            if IsIconic(window) != 0 || cloaked(window) {
                return false;
            }
            let Some(ours) = bounds(window) else { return true };
            // Upwards through the windows in front of ours. The count is a guard:
            // the order can change while it is being walked.
            let mut above = GetWindow(window, GW_HWNDPREV);
            for _ in 0..4096 {
                if above.is_null() {
                    break;
                }
                if blocks(above) && bounds(above).is_some_and(|theirs| theirs.hides(&ours)) {
                    return false;
                }
                above = GetWindow(above, GW_HWNDPREV);
            }
            true
        }
    }

    /// A window that hides what is under it. Overlays (a recorder's, a chat
    /// program's, the graphics driver's) are full-screen windows too, but layered
    /// and see-through, and Tint shows through them.
    unsafe fn blocks(window: HWND) -> bool {
        unsafe {
            if IsWindowVisible(window) == 0 || IsIconic(window) != 0 || cloaked(window) {
                return false;
            }
            let style = GetWindowLongPtrW(window, GWL_EXSTYLE) as u32;
            style & (WS_EX_LAYERED | WS_EX_TRANSPARENT) == 0
        }
    }

    /// On another virtual desktop, or otherwise kept from the screen by Windows.
    unsafe fn cloaked(window: HWND) -> bool {
        let mut cloaked = 0u32;
        let read = unsafe { DwmGetWindowAttribute(window, DWMWA_CLOAKED as u32, (&raw mut cloaked).cast(), size_of::<u32>() as u32) };
        read == 0 && cloaked != 0
    }

    /// A visible top-level window titled "Tint" of another process run from a
    /// file of the same name as this one.
    pub unsafe fn is_running_tint(window: HWND) -> bool {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
        unsafe {
            if IsWindowVisible(window) == 0 {
                return false;
            }
            let mut title = [0u16; 16];
            let length = GetWindowTextW(window, title.as_mut_ptr(), title.len() as i32);
            if String::from_utf16_lossy(&title[..length.max(0) as usize]) != "Tint" {
                return false;
            }
            let mut process = 0u32;
            GetWindowThreadProcessId(window, &mut process);
            if process == 0 || process == std::process::id() {
                return false;
            }
            let opened = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process);
            if opened.is_null() {
                return false;
            }
            let mut path = [0u16; 1024];
            let mut size = path.len() as u32;
            let read = QueryFullProcessImageNameW(opened, PROCESS_NAME_WIN32, path.as_mut_ptr(), &mut size);
            CloseHandle(opened);
            if read == 0 {
                return false;
            }
            let theirs = std::path::PathBuf::from(String::from_utf16_lossy(&path[..size as usize]));
            let ours = std::env::current_exe().ok();
            let name = |path: &std::path::Path| path.file_name().map(|name| name.to_string_lossy().to_lowercase());
            ours.is_some_and(|ours| name(&ours) == name(&theirs))
        }
    }

    /// What of the window can be seen: without the invisible border Windows adds
    /// around one for resizing, which would make a maximised window look larger
    /// than the screen and Tint's own larger than it is.
    unsafe fn bounds(window: HWND) -> Option<Bounds> {
        let mut rect = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        let read = unsafe {
            DwmGetWindowAttribute(window, DWMWA_EXTENDED_FRAME_BOUNDS as u32, (&raw mut rect).cast(), size_of::<RECT>() as u32)
        };
        (read == 0).then_some(Bounds { left: rect.left, top: rect.top, right: rect.right, bottom: rect.bottom })
    }
}

#[cfg(test)]
mod tests {
    use super::{Bounds, Placement, largest_factor, place};

    const MINIMUM: (f32, f32) = (940.0, 600.0);
    const DEFAULT: (f32, f32) = (1220.0, 800.0);
    /// 1920 x 1080 at 125%, the taskbar (48 points, 60 pixels) along the bottom.
    const LAPTOP: Bounds = Bounds { left: 0, top: 0, right: 1920, bottom: 1020 };

    #[test]
    fn at_125_percent_on_1080p_standard_and_large_fit_and_the_window_stays_above_the_taskbar() {
        let largest = largest_factor(LAPTOP, 1.25, MINIMUM);
        // (1020 - 40) / (600 x 1.25): the height is what limits.
        assert!((largest - 1.3067).abs() < 1e-3, "{largest}");
        let standard = 1.12f32.min(largest);
        assert_eq!(standard, 1.12);
        let scale = 1.25 * standard;

        // The default window is 800 points tall: 1120 pixels at 1.4 is more than
        // the screen, so it is made as tall as fits, centred across.
        let first = place(LAPTOP, 1.25, scale, DEFAULT, MINIMUM, None);
        assert_eq!(first, Placement { width: 1708, height: 980, left: 106, top: 0 });
        assert!(first.top + first.height as i32 + 40 <= LAPTOP.bottom);
        assert!(first.height as f32 / scale >= MINIMUM.1);

        // The window the test ended with: 1234 x 838 points at y = 102, its
        // bottom past the screen's. It comes back in, as tall as fits.
        let moved = place(LAPTOP, 1.25, scale, (1234.0, 838.0), MINIMUM, Some((96, 102)));
        assert_eq!(moved, Placement { width: 1728, height: 980, left: 96, top: 0 });

        // A window that fits stays where it is, as large as it is.
        let small = place(LAPTOP, 1.25, scale, (1000.0, 640.0), MINIMUM, Some((300, 50)));
        assert_eq!(small, Placement { width: 1400, height: 896, left: 300, top: 50 });
    }

    #[test]
    fn larger_system_scales_cap_the_interface_size() {
        // 150% on 1080p, the taskbar 72 pixels: Standard no longer fits whole.
        let work = Bounds { left: 0, top: 0, right: 1920, bottom: 1008 };
        let largest = largest_factor(work, 1.5, MINIMUM);
        assert!((largest - 1.0667).abs() < 1e-3, "{largest}");
        let placed = place(work, 1.5, 1.5 * largest, DEFAULT, MINIMUM, None);
        assert!(placed.top >= 0 && placed.top + placed.height as i32 + 48 <= 1008, "{placed:?}");
        // 100% on 1080p: everything fits, Large too.
        assert!(largest_factor(Bounds { bottom: 1032, ..work }, 1.0, MINIMUM) > 1.25);
        // A second screen to the left, at negative coordinates.
        let left = Bounds { left: -1920, top: 0, right: 0, bottom: 1040 };
        let placed = place(left, 1.0, 1.12, DEFAULT, MINIMUM, None);
        assert!(placed.left >= -1920 && placed.left + placed.width as i32 <= 0, "{placed:?}");
    }

    #[test]
    fn a_window_is_hidden_only_by_one_that_reaches_past_every_edge() {
        let tint = Bounds { left: 100, top: 100, right: 1280, bottom: 860 };
        let screen = Bounds { left: 0, top: 0, right: 1920, bottom: 1080 };
        assert!(screen.hides(&tint));
        assert!(tint.hides(&tint));
        assert!(!tint.hides(&screen));
        // Everything but a strip along one edge.
        assert!(!Bounds { left: 101, ..screen }.hides(&tint));
        assert!(!Bounds { bottom: 859, ..screen }.hides(&tint));
        // A second screen to the left covers none of it.
        assert!(!Bounds { left: -1920, top: 0, right: 0, bottom: 1080 }.hides(&tint));
    }
}
