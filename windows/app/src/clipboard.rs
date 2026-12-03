//! Puts text on the clipboard: a song's link, the redirect address.

#[cfg(windows)]
pub fn copy(text: &str) {
    use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
    const CF_UNICODETEXT: u32 = 13;

    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: the clipboard is opened, filled with a moveable global block that
    // holds `wide` (which owns the system from then on) and closed again; the
    // block is freed only when the system didn't take it.
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            crate::journal::note("clipboard: busy");
            return;
        }
        EmptyClipboard();
        let block = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2);
        if !block.is_null() {
            let target = GlobalLock(block).cast::<u16>();
            if !target.is_null() {
                std::ptr::copy_nonoverlapping(wide.as_ptr(), target, wide.len());
                GlobalUnlock(block);
                if SetClipboardData(CF_UNICODETEXT, block).is_null() {
                    GlobalFree(block);
                }
            } else {
                GlobalFree(block);
            }
        }
        CloseClipboard();
    }
}

/// A developer's Mac has no use for it.
#[cfg(not(windows))]
pub fn copy(_text: &str) {}
