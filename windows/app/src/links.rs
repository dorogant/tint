//! Opening a web page in the listener's browser.

use crate::journal;

pub const SOLOIST_DOWNLOADS: &str = "https://developer.spotify.com/documentation/soloist/reference/downloads-and-updates";
pub const SPOTIFY_DASHBOARD: &str = "https://developer.spotify.com/dashboard";

#[cfg(windows)]
pub fn open(url: &str) {
    use std::ptr::null;

    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (verb, target) = (wide("open"), wide(url));
    // SAFETY: both strings are NUL-terminated and outlive the call; the rest are
    // optional and left out.
    let result = unsafe { ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), target.as_ptr(), null(), null(), SW_SHOWNORMAL) };
    // Anything up to 32 is one of its error codes.
    if result as usize <= 32 {
        journal::note(&format!("links: {url} did not open ({})", result as usize));
    }
}

/// A developer's machine: the app is never run there to be used, so it only says
/// what it would have opened.
#[cfg(not(windows))]
pub fn open(url: &str) {
    journal::note(&format!("links: would open {url}"));
}
