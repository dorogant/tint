//! Tint's icon on its window and in the taskbar. The icon is inside Tint.exe
//! (build.rs puts it there), which is enough for Explorer; a window shows the
//! plain default until it is told which icon is its own.

#[cfg(windows)]
pub fn show(window: &slint::Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_SHARED, LoadImageW, SM_CXICON, SM_CXSMICON, SendMessageW, WM_SETICON,
    };

    let handle = window.window_handle();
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
}

#[cfg(not(windows))]
pub fn show(_window: &slint::Window) {}
