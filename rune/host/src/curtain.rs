//! What is seen while Tint goes to full screen and comes back.
//!
//! Rune hides the window until its first picture in the new size is ready, so the desktop flashed up
//! in its place, and the window came back with the taskbar still over it for a tenth of a second. So a
//! picture of the screen as it was, taskbar and all, lies over everything meanwhile, and fades once the
//! window under it is whole. It takes no clicks and no keys, and Rune doesn't count it as a window that
//! covers its own, so what is under it is drawn.
//!
//! It has a thread of its own: the window's is busy with the change just then.

use std::mem::size_of;
use std::ptr::{from_mut, from_ref, null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{SyncSender, sync_channel};
use std::thread;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, POINT, RECT, SIZE};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmFlush, DwmGetWindowAttribute};
use windows_sys::Win32::Graphics::Gdi::{
    AC_SRC_OVER, BLENDFUNCTION, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetMonitorInfoW, HBITMAP, HDC, HGDIOBJ,
    MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow, ReleaseDC, SRCCOPY, SelectObject,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, GA_ROOT, GetAncestor, GetWindowRect, IsIconic, IsWindow, IsWindowVisible, MSG, PM_REMOVE, PeekMessageW,
    SW_SHOWNOACTIVATE, ShowWindow, ULW_ALPHA, UpdateLayeredWindow, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
    WindowFromPoint,
};
use windows_sys::w;

/// How long the picture takes to fade.
const FADE: f64 = 0.16;

/// The window waits this long for the picture to lie over it, and goes on without it then.
const DRAWN: Duration = Duration::from_millis(150);

/// The picture lies there no longer than this, whatever becomes of the window: Rune itself waits a
/// second for one that never gets its picture.
const LONGEST: Duration = Duration::from_millis(1100);

/// How long the taskbar has to go once the window is there. Something else that is kept above every
/// window may stand at the screen's edge for good.
const TASKBAR: Duration = Duration::from_millis(400);

/// A curtain hangs.
static HANGS: AtomicBool = AtomicBool::new(false);

/// Held by the thread of the one that does. Let go of however that ends.
struct Hangs;

impl Drop for Hangs {
    fn drop(&mut self) {
        HANGS.store(false, Ordering::Release);
    }
}

/// Draws it over the screen the window is on. To be called just before the window is told to change:
/// it returns when the picture is up. When `still`, the picture goes without a fade. False while the last
/// one hangs, and the window has to wait: a second one took its picture of the first, half faded, and
/// both pages stood one over the other.
pub fn draw(still: bool) -> bool {
    let Some(window) = crate::media::window_handle() else { return true };
    // SAFETY: asks about a window by its handle, which may be no window's any more.
    if unsafe { IsWindowVisible(window as HWND) == 0 || IsIconic(window as HWND) != 0 } {
        return true;
    }
    if HANGS.swap(true, Ordering::Acquire) {
        return false;
    }
    let hangs = Hangs;
    let (up, drawn) = sync_channel(1);
    let begun = thread::Builder::new().name("curtain".into()).spawn(move || {
        let _hangs = hangs;
        hang(window as HWND, still, &up);
    });
    if begun.is_ok() {
        // An error is a curtain that couldn't be made: the window changes without.
        let _ = drawn.recv_timeout(DRAWN);
    }
    true
}

/// Where a window is, or nowhere.
fn place(window: HWND) -> Option<[i32; 4]> {
    let mut at = RECT::default();
    // SAFETY: the answer has room for the call.
    (unsafe { GetWindowRect(window, &mut at) } != 0).then_some([at.left, at.top, at.right, at.bottom])
}

/// The whole of the screen the window is on.
fn screen(window: HWND) -> Option<[i32; 4]> {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: the answer has room for the call, and says how much.
    let told = unsafe { GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &mut info) } != 0;
    let RECT { left, top, right, bottom } = info.rcMonitor;
    (told && right > left && bottom > top).then_some([left, top, right, bottom])
}

/// Windows composes the window, as opposed to Rune's keeping it hidden.
fn shown(window: HWND) -> bool {
    let mut cloaked = 0_u32;
    // SAFETY: the answer is the four bytes the call is told of.
    let told = unsafe { DwmGetWindowAttribute(window, DWMWA_CLOAKED as u32, from_mut(&mut cloaked).cast(), 4) };
    told >= 0 && cloaked == 0
}

/// Nothing stands over the window at the middle of any edge of the screen: the taskbar may be at each.
/// The curtain doesn't count, for what clicks go through isn't found here.
fn uncovered(window: HWND, [left, top, right, bottom]: [i32; 4]) -> bool {
    let (x, y) = (left.midpoint(right), top.midpoint(bottom));
    [(x, top + 2), (x, bottom - 3), (left + 2, y), (right - 3, y)].into_iter().all(|(x, y)| {
        // SAFETY: asks what is at a point, and for the window that is a part of.
        unsafe { GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT) == window }
    })
}

/// The picture, and the window it is in. Both belong to the thread that made them.
struct Curtain {
    window: HWND,
    memory: HDC,
    picture: HBITMAP,
    before: HGDIOBJ,
}

impl Curtain {
    fn new([left, top, right, bottom]: [i32; 4]) -> Option<Curtain> {
        let (wide, tall) = (right - left, bottom - top);
        // SAFETY: every handle made here is let go of in `drop`, and the screen's at once.
        unsafe {
            let screen = GetDC(null_mut());
            let memory = CreateCompatibleDC(screen);
            let picture = CreateCompatibleBitmap(screen, wide, tall);
            let before = SelectObject(memory, picture);
            let copied = BitBlt(memory, 0, 0, wide, tall, screen, left, top, SRCCOPY) != 0;
            ReleaseDC(null_mut(), screen);
            let style = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            let window = CreateWindowExW(style, w!("STATIC"), null(), WS_POPUP, left, top, wide, tall, null_mut(), null_mut(), null_mut(), null());
            let curtain = Curtain { window, memory, picture, before };
            let (at, size, from) = (POINT { x: left, y: top }, SIZE { cx: wide, cy: tall }, POINT { x: 0, y: 0 });
            let drawn = copied
                && !window.is_null()
                && UpdateLayeredWindow(window, null_mut(), &at, &size, memory, &from, 0, from_ref(&blend(1.0)), ULW_ALPHA) != 0;
            if !drawn {
                return None;
            }
            ShowWindow(window, SW_SHOWNOACTIVATE);
            Some(curtain)
        }
    }

    fn fade(&self, to: f64) {
        // SAFETY: a window of this thread's. Without a picture given it keeps the one it has.
        unsafe { UpdateLayeredWindow(self.window, null_mut(), null(), null(), null_mut(), null(), 0, from_ref(&blend(to)), ULW_ALPHA) };
    }
}

impl Drop for Curtain {
    fn drop(&mut self) {
        // SAFETY: what `new` made, on the thread that made it, and nobody else has them.
        unsafe {
            if !self.window.is_null() {
                DestroyWindow(self.window);
            }
            SelectObject(self.memory, self.before);
            DeleteObject(self.picture);
            DeleteDC(self.memory);
        }
    }
}

fn blend(strength: f64) -> BLENDFUNCTION {
    BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: (strength.clamp(0.0, 1.0) * 255.0).round() as u8, AlphaFormat: 0 }
}

/// Until the next picture of the whole screen, with what Windows has to tell this thread's window dealt with.
fn turn() {
    let mut message = MSG::default();
    // SAFETY: the thread's own messages, and a wait that asks nothing. Without a compositor it returns at once.
    unsafe {
        while PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) != 0 {
            DispatchMessageW(&message);
        }
        if DwmFlush() < 0 {
            thread::sleep(Duration::from_millis(8));
        }
    }
}

fn hang(window: HWND, still: bool, up: &SyncSender<()>) {
    let Some((before, screen)) = place(window).zip(screen(window)) else { return };
    let Some(curtain) = Curtain::new(screen) else { return };
    // Twice: the first may be the picture that was on its way already.
    turn();
    turn();
    let _ = up.send(());

    let began = Instant::now();
    let (mut there, mut whole) = (None, 0);
    // Two pictures of the window as it is to be, for the first may be the one it is shown with.
    while whole < 2 && began.elapsed() < LONGEST {
        turn();
        // SAFETY: asks whether the handle is a window's.
        if unsafe { IsWindow(window) } == 0 {
            return;
        }
        let now = place(window);
        let ready = now.is_some_and(|now| now != before) && shown(window);
        let since = ready.then(|| *there.get_or_insert_with(Instant::now));
        let clear = now != Some(screen) || uncovered(window, screen) || since.is_some_and(|since| since.elapsed() > TASKBAR);
        whole = if ready && clear { whole + 1 } else { 0 };
    }
    if still {
        return;
    }
    let fading = Instant::now();
    loop {
        let gone = fading.elapsed().as_secs_f64() / FADE;
        if gone >= 1.0 {
            return;
        }
        // Quick at first, for the press has gone unanswered for as long as the window took to change.
        curtain.fade((1.0 - gone).powi(2));
        turn();
    }
}
