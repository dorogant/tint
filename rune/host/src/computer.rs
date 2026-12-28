//! What Tint asks of the rest of the computer: a browser to show a page, its sound
//! (`sound`), where it shows the song that is on (`media`), and where a newer Tint
//! (`updates`) and Spotify's player (`engine::supply`) are to be had. A test, and a
//! window opened to be photographed, is given a computer with nothing on it.

use crate::engine::supply;
use crate::lamps::{self, Lamps};
use crate::media::{self, Keys, Panel};
use crate::sound::{self, Desk};
use crate::updates::Source;
use rune::Waker;
#[cfg(target_os = "macos")]
use std::{path::PathBuf, process::Command};
use tint_ui::model::Link;

/// Never have it show a page on the interface's thread: that takes as long as a program does.
pub trait Computer: Send + Sync {
    /// Shows a page in the listener's browser. False when it couldn't.
    fn browse(&self, _address: &str) -> bool {
        false
    }

    /// The computer's sound, to hear what plays and to shape it.
    fn desk(&self) -> Option<Box<dyn Desk>> {
        None
    }

    /// Where the computer shows the song that is on. It hands its keys to `keys`.
    fn panel(&self, _keys: Keys) -> Option<Box<dyn Panel>> {
        None
    }

    /// The keyboard's lights. `wake` is for when it is known whether there are any.
    fn lamps(&self, _wake: Waker) -> Option<Box<dyn Lamps>> {
        None
    }

    /// Where this copy of Tint finds a newer one, and what can put that in its place.
    fn updates(&self) -> Option<Source> {
        None
    }

    /// Where Spotify's player is downloaded from.
    fn players(&self) -> Option<supply::Source> {
        None
    }
}

/// A computer with nothing on it.
pub struct Bare;

impl Computer for Bare {}

/// The one Tint runs on.
pub struct This;

impl Computer for This {
    fn browse(&self, address: &str) -> bool {
        // A page of System Settings. `webbrowser` would hand it to the browser, whatever it is an address of.
        #[cfg(target_os = "macos")]
        if !address.starts_with("https:") {
            return Command::new("/usr/bin/open").arg(address).status().is_ok_and(|done| done.success());
        }
        webbrowser::open(address).is_ok()
    }

    fn desk(&self) -> Option<Box<dyn Desk>> {
        sound::this_computer()
    }

    fn panel(&self, keys: Keys) -> Option<Box<dyn Panel>> {
        media::this_computer(keys)
    }

    fn lamps(&self, wake: Waker) -> Option<Box<dyn Lamps>> {
        lamps::this_computer(wake)
    }

    fn updates(&self) -> Option<Source> {
        Source::built_in()
    }

    fn players(&self) -> Option<supply::Source> {
        Some(supply::Source::spotify())
    }
}

/// Brings a Tint that already runs to the front, from wherever it is by now: it may have been
/// moved to Applications since it was opened.
#[cfg(target_os = "macos")]
pub fn show(process: u32) {
    // Tint.app/Contents/MacOS/Tint. A program that isn't in an app would open in Terminal.
    let program = program(process);
    let app = program.as_ref().and_then(|program| program.ancestors().nth(3));
    if let Some(app) = app.filter(|app| app.extension().is_some_and(|extension| extension == "app")) {
        let _ = Command::new("/usr/bin/open").arg(app).status();
    }
}

/// Where the file a process runs is now.
#[cfg(target_os = "macos")]
fn program(process: u32) -> Option<PathBuf> {
    let mut path = vec![0_u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: at most as many bytes as `path` has are written to it, and how many is returned.
    let length = unsafe { libc::proc_pidpath(process.try_into().ok()?, path.as_mut_ptr().cast(), path.len() as u32) };
    path.truncate(usize::try_from(length).ok().filter(|length| *length > 0)?);
    Some(std::ffi::OsString::from(String::from_utf8(path).ok()?).into())
}

pub fn address(link: Link) -> &'static str {
    match link {
        Link::NewApp => "https://developer.spotify.com/dashboard/create",
        Link::SoloistKey => "https://developer.spotify.com/dashboard/soloist",
        Link::AboutSoloist => "https://developer.spotify.com/documentation/soloist",
        Link::AboutLyrics => "https://lrclib.net",
        Link::AboutEqualizer => "https://github.com/Davidonchik/rustify",
        // "Screen & System Audio Recording", at the apps that may record sound.
        Link::Hearing => "x-apple.systempreferences:com.apple.preference.security?Privacy_AudioCapture",
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    /// Only ever this process, and one there can't be: `show` itself opens an app.
    #[test]
    fn a_running_program_is_found_by_its_number() {
        let this = std::env::current_exe().unwrap().canonicalize().unwrap();
        assert_eq!(program(std::process::id()), Some(this));
        assert_eq!(program(0), None);
        assert_eq!(program(u32::MAX), None);
    }
}
