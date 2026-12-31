//! Everything between a downloaded archive and the new Tint standing where the old one
//! did (`UpdateInstaller.swift`). Nothing is touched until the archive has proved to be
//! Tint's own. Then the two copies change places in one step of the file system's, so
//! that a whole Tint is there at every moment, whatever stops this halfway.

use super::feed::Version;
use super::{Install, KEY, Problem, signed};
use objc2::rc::Retained;
use objc2_foundation::{NSBundle, NSFileManager, NSSearchPathDirectory, NSSearchPathDomainMask, NSString, NSURL, ns_string};
use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::{env, fs, io};
use tint_ui::app::Farewell;

/// The two names Tint goes by on a Mac: the one the Swift app always had, whose copies move to
/// this app only when it has that, and the one this app had alone up to 0.5.5. It is one and the
/// same program, so either takes the other's place.
pub const NAMES: [&str; 2] = ["com.antonchurchyn.floe", crate::ID];

/// The copy to replace.
#[derive(Clone)]
pub struct Bundle {
    pub app: PathBuf,
    /// Its bundle ID, which the new one has as well, or the other of Tint's.
    pub id: String,
    pub running: Version,
    pub key: String,
}

impl Bundle {
    /// The one this program runs from. None for a program that isn't in one.
    pub fn this(running: Version) -> Option<Bundle> {
        // Tint.app/Contents/MacOS/Tint
        let app = env::current_exe().ok()?.ancestors().nth(3).filter(|app| is_app(app))?.to_owned();
        let id = NSBundle::mainBundle().bundleIdentifier()?.to_string();
        Some(Bundle { app, id, running, key: KEY.into() })
    }

    /// Puts what is in an archive in this copy's place, and says which folder the old one
    /// is in from then on.
    pub fn replace(&self, archive: &Path, signature: &str) -> Result<PathBuf, Problem> {
        self.preflight()?;
        signed(archive, signature, &self.key)?;
        let staging = self.staging()?;
        let replaced = unpack(archive, &staging).and_then(|fresh| {
            self.check(&fresh)?;
            exchange(&fresh, &self.app)
        });
        if let Err(problem) = replaced {
            let _ = fs::remove_dir_all(&staging);
            return Err(problem);
        }
        Ok(staging)
    }

    /// A folder of the system's on the disk the app is on: two things can only change
    /// places on one disk.
    fn staging(&self) -> Result<PathBuf, Problem> {
        let app = NSURL::fileURLWithPath(&said(&self.app));
        let folder = NSFileManager::defaultManager().URLForDirectory_inDomain_appropriateForURL_create_error(
            NSSearchPathDirectory::ItemReplacementDirectory,
            NSSearchPathDomainMask::UserDomainMask,
            Some(&app),
            true,
        );
        folder.ok().and_then(|folder| folder.path()).map(|path| path.to_string().into()).ok_or(Problem::NotWritable)
    }

    /// What was unpacked has to be this app, newer, and fit to start here: by the time
    /// macOS wouldn't, for its seal or for being too old itself, the old copy is gone.
    fn check(&self, fresh: &Path) -> Result<(), Problem> {
        let bundle = NSBundle::bundleWithPath(&said(fresh)).ok_or(Problem::Damaged)?;
        let version = |key| {
            let written = bundle.infoDictionary()?.objectForKey(key)?.downcast::<NSString>().ok()?;
            Version::parse(&written.to_string())
        };
        let ours = |id: &str| NAMES.contains(&id);
        let same = bundle.bundleIdentifier().map(|id| id.to_string()).is_some_and(|id| id == self.id || (ours(&id) && ours(&self.id)));
        let starts = bundle.executablePath().is_some_and(|path| NSFileManager::defaultManager().isExecutableFileAtPath(&path));
        let new = version(ns_string!("CFBundleShortVersionString")).filter(|_| same && starts).ok_or(Problem::Damaged)?;
        if new <= self.running {
            return Err(Problem::NotNewer);
        }
        // One that names no system asks for less than any.
        if version(ns_string!("LSMinimumSystemVersion")) > system() {
            return Err(Problem::NewerSystem);
        }
        let sealed = ran(Command::new("/usr/bin/codesign").args(["--verify", "--strict"]).arg(fresh));
        if sealed { Ok(()) } else { Err(Problem::Damaged) }
    }
}

impl Install for Bundle {
    fn preflight(&self) -> Result<(), Problem> {
        // An app opened without being moved out of Downloads runs from a random read-only
        // folder, and its real place can't be found from inside.
        if self.app.to_string_lossy().contains("/AppTranslocation/") {
            return Err(Problem::Translocated);
        }
        // Its folder, and itself: one that another administrator of this Mac put in
        // Applications can't be moved out of the way, though anything may be put beside it.
        let writable = |path: &Path| NSFileManager::defaultManager().isWritableFileAtPath(&said(path));
        let folder = self.app.parent().filter(|_| is_app(&self.app));
        if folder.is_some_and(|folder| writable(folder) && writable(&self.app)) { Ok(()) } else { Err(Problem::NotWritable) }
    }

    fn install(&self, archive: &Path, signature: &str) -> Result<Farewell, Problem> {
        let staging = self.replace(archive, signature)?;
        Ok(Box::new(move || clear_after(std::process::id(), &staging)))
    }
}

fn is_app(path: &Path) -> bool {
    path.extension().is_some_and(|extension| extension == "app")
}

fn said(path: &Path) -> Retained<NSString> {
    NSString::from_str(&path.to_string_lossy())
}

/// The app in an archive. ditto, as the zip was made with it: it keeps a bundle's links,
/// permissions and seal.
fn unpack(archive: &Path, staging: &Path) -> Result<PathBuf, Problem> {
    let folder = staging.join("Unpacked");
    unpacked(Command::new("/usr/bin/ditto").args(["-x", "-k"]).arg(archive).arg(&folder))?;
    let mut unpacked = fs::read_dir(&folder).map_err(|_| Problem::Damaged)?.flatten().map(|entry| entry.path());
    unpacked.find(|path| is_app(path)).ok_or(Problem::Damaged)
}

/// Has a program of the system's unpack an archive.
pub fn unpacked(unpacker: &mut Command) -> Result<(), Problem> {
    match quiet(unpacker).stderr(Stdio::piped()).output() {
        Ok(told) if told.status.success() => Ok(()),
        Ok(told) if is_full(&String::from_utf8_lossy(&told.stderr)) => Err(Problem::NoRoom),
        _ => Err(Problem::Damaged),
    }
}

/// What ditto or tar said means that the disk is full. They end with 1 whatever went wrong.
fn is_full(said: &str) -> bool {
    [libc::ENOSPC, libc::EDQUOT].iter().any(|&code| {
        // SAFETY: the system's own words for a number, copied before anything else is asked.
        let words = unsafe { std::ffi::CStr::from_ptr(libc::strerror(code)) };
        said.contains(&*words.to_string_lossy())
    })
}

/// This Mac's system, as it calls itself: a program is told an older number than the real
/// one when it was built with an older SDK.
fn system() -> Option<Version> {
    let told = Command::new("/usr/bin/sw_vers").arg("-productVersion").output().ok()?;
    Version::parse(&String::from_utf8_lossy(&told.stdout))
}

fn exchange(fresh: &Path, app: &Path) -> Result<(), Problem> {
    let name = |path: &Path| CString::new(path.as_os_str().as_bytes()).map_err(|_| Problem::NotWritable);
    let (fresh, app) = (name(fresh)?, name(app)?);
    // SAFETY: both names end in a nul and are only read, before this returns.
    if unsafe { libc::renamex_np(fresh.as_ptr(), app.as_ptr(), libc::RENAME_SWAP) } == 0 {
        return Ok(());
    }
    // "Operation not permitted" is macOS keeping apps from changing one another (App
    // Management). The rest is the folder's: whose it is, or a disk that can't do this.
    let refused = io::Error::last_os_error().raw_os_error() == Some(libc::EPERM);
    Err(if refused { Problem::Refused } else { Problem::NotWritable })
}

/// Has the old copy cleared away once the program that runs from it has ended, by a shell
/// that outlives it. After a minute it gives up: the system clears its own folders too.
pub fn clear_after(pid: u32, staging: &Path) {
    const WAIT: &str = r#"
n=0
while /bin/kill -0 "$1" 2>/dev/null; do
    n=$((n + 1)); [ "$n" -gt 300 ] && exit 1
    /bin/sleep 0.2
done
exec /bin/rm -rf "$2"
"#;
    let mut shell = Command::new("/bin/sh");
    shell.args(["-c", WAIT, "sh"]).arg(pid.to_string()).arg(staging);
    // In a group of its own, or it would end with the program it waits for.
    let _ = quiet(&mut shell).process_group(0).spawn();
}

fn quiet(command: &mut Command) -> &mut Command {
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
}

fn ran(command: &mut Command) -> bool {
    quiet(command).status().is_ok_and(|status| status.success())
}

#[cfg(test)]
mod tests {
    /// As ditto said it on a disk of 3 MB and tar on one of 16, and then ditto of an archive that ends too soon.
    #[test]
    fn a_full_disk_is_told_from_a_broken_archive() {
        assert!(super::is_full("ditto: /Volumes/Small/Unpacked/big: No space left on device\nditto: Couldn't read pkzip signature."));
        assert!(super::is_full("soloist: Write failed: No space left on device\ntar: Error exit delayed from previous errors.\n"));
        assert!(!super::is_full("ditto: Couldn't read pkzip signature."));
    }
}
