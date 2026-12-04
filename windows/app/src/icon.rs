//! Tint's icon on its window and in the taskbar, and a dark title bar. The icon
//! is inside Tint.exe (build.rs puts it there), which is enough for Explorer; a
//! window shows the plain default until it is told which icon is its own.

#[cfg(windows)]
pub fn show(slint_window: &slint::Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_SHARED, LoadImageW, SM_CXICON, SM_CXSMICON, SendMessageW, WM_SETICON,
    };

    let handle = slint_window.window_handle();
    let Ok(RawWindowHandle::Win32(handle)) = handle.window_handle().map(|handle| handle.as_raw()) else { return };
    let window = handle.hwnd.get() as HWND;
    // SAFETY: the window is ours and alive; the icon is asked for by its number
    // in this program's own resources (1, as build.rs gives it), and `LR_SHARED`
    // leaves its lifetime to Windows. A missing icon gives null, which is skipped.
    unsafe {
        let program = GetModuleHandleW(std::ptr::null());
        for (which, metric) in [(ICON_BIG, SM_CXICON), (ICON_SMALL, SM_CXSMICON)] {
            let side = GetSystemMetrics(metric);
            let icon = LoadImageW(program, 1 as *const u16, IMAGE_ICON, side, side, LR_SHARED);
            if !icon.is_null() {
                SendMessageW(window, WM_SETICON, which as usize, icon as isize);
            }
        }
    }
    dark_title_bar(slint_window, window);
}

/// Windows 10 draws a white title bar over Tint's near-black window unless it is
/// told the window is dark. winit makes the window light when it is made and again
/// at every change of a system setting (a new display scale, a new theme) unless it
/// is given a theme of its own, so it is given Dark. The documented attribute (20
/// since 20H1) is set too, and on Windows 11 the caption takes the window's own
/// #0c0d0f, so the bar and the window read as one. Each is ignored where unknown.
#[cfg(windows)]
fn dark_title_bar(slint_window: &slint::Window, window: windows_sys::Win32::Foundation::HWND) {
    use slint::winit_030::{WinitWindowAccessor, winit};
    use windows_sys::Win32::Graphics::Dwm::{DWMWA_CAPTION_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SendMessageW, WM_NCACTIVATE};

    slint_window.with_winit_window(|winit_window| winit_window.set_theme(Some(winit::window::Theme::Dark)));
    let dark: u32 = 1;
    // COLORREF is 0x00BBGGRR.
    let caption: u32 = 0x000f_0d0c;
    // SAFETY: the window is ours; each value is a u32 that outlives the call, sized as given.
    unsafe {
        DwmSetWindowAttribute(window, DWMWA_USE_IMMERSIVE_DARK_MODE as u32, (&raw const dark).cast(), 4);
        DwmSetWindowAttribute(window, DWMWA_CAPTION_COLOR as u32, (&raw const caption).cast(), 4);
        // The bar was drawn white when the window first became active, and Windows 10
        // keeps it until the window is activated again (a changed frame isn't enough):
        // drawing it inactive and then as it is has it drawn dark at once.
        let active = usize::from(GetForegroundWindow() == window);
        SendMessageW(window, WM_NCACTIVATE, 1 - active, 0);
        SendMessageW(window, WM_NCACTIVATE, active, 0);
    }
}

#[cfg(not(windows))]
pub fn show(_window: &slint::Window) {}
