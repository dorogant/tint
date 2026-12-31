//! The next Tint.exe in this one's place, on Windows. There Tint is one file, in whatever
//! folder the listener keeps it, and nothing of it is installed anywhere else: all it takes
//! is another file under the same name.
//!
//! Windows lets nobody write over the file of a program that runs, or delete it. But it lets
//! it have another name, and the program goes on. So this copy's file steps aside, the new one
//! takes its name, and the copy that opens next clears the old one away. Shortcuts, and what
//! is pinned to the taskbar, lead to a path, and so to the new one.
//!
//! As on the Mac, nothing is touched until the archive has proved to be Tint's own, and what
//! is in it a newer Tint. All of that is done in memory. The file is then written once, in the
//! folder it stays in, and by Tint: one that a browser or the Explorer brought is marked as
//! coming from the internet, and Windows warns of it before it opens.

use super::feed::Version;
use super::{Install, KEY, Problem, signed};
use std::fs::{self, File};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use std::{env, process, thread};
use tint_ui::app::Farewell;

/// What a release's archive calls it, whatever the listener calls theirs.
pub const NAME: &str = "Tint.exe";

/// How long a file is tried again that something else has open: a virus scanner reads every
/// program that is new.
const PATIENCE: Duration = Duration::from_secs(10);
/// How long the copy before this one may take to end, and to be let go of.
const ENDING: Duration = Duration::from_secs(60);

/// The copy to replace.
#[derive(Clone)]
pub struct Program {
    pub exe: PathBuf,
    pub running: Version,
    pub key: String,
    /// Where files are that nobody keeps. What runs from there was opened from inside its zip.
    pub passing: PathBuf,
}

impl Program {
    /// The one that runs. None where Windows can't say which that is.
    pub fn this(running: Version) -> Option<Program> {
        // Behind any link to it, and in the spelling it has on the disk.
        let real = |path: PathBuf| fs::canonicalize(&path).unwrap_or(path);
        Some(Program { exe: real(env::current_exe().ok()?), running, key: KEY.into(), passing: real(env::temp_dir()) })
    }

    /// Puts the program in an archive in this one's place.
    pub fn replace(&self, archive: &Path, signature: &str) -> Result<(), Problem> {
        self.preflight()?;
        let fresh = unpacked(&signed(archive, signature, &self.key)?, NAME).ok_or(Problem::Damaged)?;
        if version(&fresh).ok_or(Problem::Damaged)? <= self.running {
            return Err(Problem::NotNewer);
        }
        let new = self.beside("new");
        let placed = written(&new, &fresh).and_then(|()| self.exchange(|from, to| fs::rename(from, to)));
        // It is in the way now, unless it is the only one there is.
        if placed.is_err() && self.exe.exists() {
            let _ = fs::remove_file(new);
        }
        placed
    }

    /// Has the new file take this one's name, once that is free. While something holds one of the two this one has its
    /// name back: Tint may be closed meanwhile, and whatever stops this, there is a Tint where the listener looks for it.
    pub fn exchange(&self, rename: impl Fn(&Path, &Path) -> io::Result<()>) -> Result<(), Problem> {
        let (old, new) = (self.beside("old"), self.beside("new"));
        let exchanged = patiently(|| {
            rename(&self.exe, &old)?;
            rename(&new, &self.exe).inspect_err(|_| _ = patiently(|| rename(&old, &self.exe)))
        });
        exchanged.map_err(|_| Problem::Refused)
    }

    /// A name in the same folder that is nobody else's: `Tint.exe.old-4242`. With this process's
    /// number in it, what an update left can't be taken for something the listener put there.
    pub fn beside(&self, what: &str) -> PathBuf {
        let mut name = self.exe.clone().into_os_string();
        name.push(format!(".{what}-{}", process::id()));
        name.into()
    }

    /// Takes away what the copies before this one left, and says how many files can't go yet.
    pub fn clear(&self) -> usize {
        let Some(folder) = self.exe.parent().and_then(|folder| fs::read_dir(folder).ok()) else { return 0 };
        folder.flatten().map(|entry| entry.path()).filter(|file| self.is_left(file) && fs::remove_file(file).is_err()).count()
    }

    fn is_left(&self, file: &Path) -> bool {
        let name = |path: &Path| path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let (file, own) = (name(file), name(&self.exe));
        let what = file.strip_prefix(&own).and_then(|rest| rest.strip_prefix(".old-").or_else(|| rest.strip_prefix(".new-")));
        // Not this process's own: that is an update on its way.
        what.is_some_and(|by| !by.is_empty() && by.bytes().all(|byte| byte.is_ascii_digit()) && by != process::id().to_string())
    }
}

impl Install for Program {
    fn preflight(&self) -> Result<(), Problem> {
        // Opened from inside its zip, or moved since it was opened: another copy put here would
        // be none the listener finds again.
        if self.exe.starts_with(&self.passing) || !self.exe.is_file() {
            return Err(Problem::Translocated);
        }
        // Found out by doing it. A folder's own list of who may do what says nothing of a
        // scanner, or of the folders Windows guards against ransomware.
        let trial = self.beside("new");
        File::create(&trial).map_err(Problem::writing)?;
        let _ = fs::remove_file(trial);
        Ok(())
    }

    fn install(&self, archive: &Path, signature: &str) -> Result<Farewell, Problem> {
        self.replace(archive, signature)?;
        // The old file is in use until this has ended. The new copy clears it away.
        Ok(Box::new(|| ()))
    }

    fn tidy(&self) {
        let this = self.clone();
        thread::spawn(move || {
            let deadline = Instant::now() + ENDING;
            while this.clear() > 0 && Instant::now() < deadline {
                thread::sleep(Duration::from_secs(1));
            }
        });
    }
}

/// Writes a program that is to take another's place, all of it on the disk before anything goes by its name.
pub fn written(place: &Path, program: &[u8]) -> Result<(), Problem> {
    let write = || {
        let mut file = File::create(place)?;
        file.write_all(program)?;
        file.sync_all()
    };
    patiently(write).map_err(Problem::writing)
}

/// Does something to a file that a virus scanner may have open.
pub fn patiently(mut step: impl FnMut() -> io::Result<()>) -> io::Result<()> {
    // Access denied is one of Windows' words for it. The other two have no kind of their own:
    // somebody else is using the file, and somebody else has locked a part of it.
    let held = |error: &io::Error| error.kind() == ErrorKind::PermissionDenied || matches!(error.raw_os_error(), Some(32 | 33));
    let deadline = Instant::now() + PATIENCE;
    loop {
        match step() {
            Err(error) if held(&error) && Instant::now() < deadline => thread::sleep(Duration::from_millis(100)),
            done => return done,
        }
    }
}

/// The number in so many bytes, the smallest first, as zips and programs both write theirs.
fn number<const BYTES: usize>(file: &[u8], at: usize) -> Option<usize> {
    let bytes = file.get(at..at.checked_add(BYTES)?)?;
    Some(bytes.iter().rev().fold(0, |number, byte| (number << 8) | usize::from(*byte)))
}

/// A file out of a zip, whole. None when there is none of that name, or it isn't as it was
/// when it was packed.
pub fn unpacked(zip: &[u8], name: &str) -> Option<Vec<u8>> {
    // What is in it is listed at its end, behind which only a remark may stand.
    let end = (0..=zip.len().checked_sub(22)?).rev().take(1 << 16).find(|&at| zip[at..].starts_with(b"PK\x05\x06"))?;
    let mut at = number::<4>(zip, end + 16)?;
    for _ in 0..number::<2>(zip, end + 10)? {
        if !zip.get(at..)?.starts_with(b"PK\x01\x02") {
            return None;
        }
        let [method, named, extra, remark] = [10, 28, 30, 32].map(|of| number::<2>(zip, at + of));
        let [sum, packed, whole, file] = [16, 20, 24, 42].map(|of| number::<4>(zip, at + of));
        let next = at + 46 + named?;
        if zip.get(at + 46..next)? != name.as_bytes() {
            at = next + extra? + remark?;
            continue;
        }
        // The file has a header of its own, with a name and extras of other lengths.
        let (file, whole) = (file?, whole?);
        if !zip.get(file..)?.starts_with(b"PK\x03\x04") {
            return None;
        }
        let start = file + 30 + number::<2>(zip, file + 26)? + number::<2>(zip, file + 28)?;
        let packed = zip.get(start..start + packed?)?;
        let mut unpacked = Vec::new();
        unpacked.try_reserve_exact(whole).ok()?;
        match method? {
            0 => unpacked.extend_from_slice(packed),
            8 => _ = rune_deflate::decompress_raw_into(packed, &mut unpacked, whole).ok()?,
            _ => return None,
        }
        return (unpacked.len() == whole && rune_deflate::crc32(&unpacked) as usize == sum?).then_some(unpacked);
    }
    None
}

/// The version a program says it has, in the numbers Windows shows in its properties
/// (`rune/host/build.rs` writes them). None for what this PC couldn't start: Tint is only
/// made for 64-bit ones.
pub fn version(program: &[u8]) -> Option<Version> {
    let header = number::<4>(program, 0x3c)?;
    if !program.starts_with(b"MZ") || !program.get(header..)?.starts_with(b"PE\0\0\x64\x86") {
        return None;
    }
    // A header of no fixed length, and then forty bytes about each part of the file.
    let parts = header + 24 + number::<2>(program, header + 20)?;
    let mut parts = program.get(parts..)?.as_chunks::<40>().0.iter().take(number::<2>(program, header + 6)?);
    let resources = parts.find(|part| part.starts_with(b".rsrc\0"))?;
    let (length, start) = (number::<4>(resources, 16)?, number::<4>(resources, 20)?);
    let resources = program.get(start..start + length)?;
    // They stand behind eight bytes that are the same in every program.
    let numbers = resources.windows(8).step_by(4).position(|bytes| bytes == [0xbd, 0x04, 0xef, 0xfe, 0, 0, 1, 0])? * 4;
    let [minor, major, build, patch] = [8, 10, 12, 14].map(|of| number::<2>(resources, numbers + of));
    Version::parse(&format!("{}.{}.{}.{}", major?, minor?, patch?, build?))
}
