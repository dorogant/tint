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

/// The largest interface size, over the system's `scale`, at which the
/// window's smallest size (940 x 600 and a title bar) still fits the screen
/// it is on: Large on a laptop at 150% would not.
#[cfg(windows)]
pub fn largest_scale(window: &slint::Window, scale: f32) -> f32 {
    use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow};
    let Some(handle) = native::handle(window) else { return f32::MAX };
    // SAFETY: the monitor's handle comes from the window's; the info is sized as asked.
    let work = unsafe {
        let monitor = MonitorFromWindow(handle, MONITOR_DEFAULTTONEAREST);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return f32::MAX;
        }
        (info.rcWork.right - info.rcWork.left, info.rcWork.bottom - info.rcWork.top)
    };
    let title = 32.0 * scale;
    ((work.0 as f32) / (940.0 * scale)).min((work.1 as f32 - title) / (600.0 * scale))
}

#[cfg(not(windows))]
pub fn largest_scale(_window: &slint::Window, _scale: f32) -> f32 {
    f32::MAX
}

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
        GW_HWNDPREV, GWL_EXSTYLE, GetWindow, GetWindowLongPtrW, IsIconic, IsWindowVisible, WS_EX_LAYERED, WS_EX_TRANSPARENT,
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
    use super::Bounds;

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
