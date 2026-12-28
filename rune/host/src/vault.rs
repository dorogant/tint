//! What this computer keeps between runs: the Spotify sign-in, the Soloist key,
//! the settings, and what Tint remembers about a library by itself.
//!
//! One folder with one writer. The Mac's Swift app and the Windows app have
//! stores of their own beside it, and their sign-in is never touched: Spotify
//! changes a refresh token now and then, and two programs holding the same one
//! would sign each other out. Of theirs three things are read and none is ever
//! written: the Soloist key, which never changes, while there is none here, the
//! listening history (`history`), and which developer app its sign-in is of.
//!
//! On the Mac the files are their owner's alone (0600 in a 0700 folder) and stay
//! out of backups, as `CredentialStore.swift` keeps them and for its reason: the
//! Keychain asked for the login password after every rebuild. On Windows the two
//! secrets are sealed with the signed-in user's own key (DPAPI).

use serde::{Deserialize, Serialize};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::{fs, io};
use std::time::Duration;
use tint_web::{Grant, GrantStore};

const GRANT: &str = "spotify-grant";
const SOLOIST_KEY: &str = "soloist-api-key";

/// A key is under a hundred characters. A file far past that isn't one.
const LARGEST_SECRET: u64 = 8192;

enum Job {
    Write(&'static str, Vec<u8>),
    Key(Option<String>),
    Else(Box<dyn FnOnce() + Send>),
    Flush(Sender<()>),
}

struct Store {
    folder: PathBuf,
    /// For what can be had again. None where the system has no place for that.
    caches: Option<PathBuf>,
    /// None in a test's folder: no test may come near the listener's.
    theirs: Option<Theirs>,
    /// The thread the interface's own saves go through, started by the first.
    writer: OnceLock<Sender<Job>>,
    /// What the disk wouldn't take (full, or a virus scanner had the file open), to be tried
    /// again, with None for a file that is to go. Held for every file operation, one at a time:
    /// a refresh can rotate the grant while a sign-out clears it.
    owed: Arc<Mutex<Owed>>,
}

type Owed = HashMap<String, Option<Vec<u8>>>;

/// What the other Tint on this computer keeps that this one reads.
struct Theirs {
    soloist_key: PathBuf,
    sign_in: PathBuf,
    plays: PathBuf,
}

impl Theirs {
    /// Where it is in that Tint's own folder.
    fn under(base: &Path) -> Theirs {
        if cfg!(windows) {
            Theirs { soloist_key: base.join(SOLOIST_KEY), sign_in: base.join(GRANT), plays: base.join("plays.jsonl") }
        } else {
            let kept = base.join("Credentials");
            Theirs { soloist_key: kept.join(SOLOIST_KEY), sign_in: kept.join("web-api"), plays: base.join("History/plays.jsonl") }
        }
    }
}

/// The store, or none: the tests, and a window opened only to be photographed,
/// find nothing and keep nothing.
#[derive(Clone, Default)]
pub struct Vault(Option<Arc<Store>>);

impl Vault {
    pub fn open() -> Vault {
        base().map_or_else(Vault::default, |base| Vault::keeping(base.join("Rune"), caches(), Some(Theirs::under(&base))))
    }

    #[cfg(test)]
    pub fn at(folder: PathBuf) -> Vault {
        let caches = folder.join("Caches");
        Vault::keeping(folder, Some(caches), None)
    }

    /// One with another Tint's folder beside it, as a test made it up.
    #[cfg(test)]
    pub fn beside(folder: PathBuf, base: &Path) -> Vault {
        Vault::keeping(folder, None, Some(Theirs::under(base)))
    }

    fn keeping(folder: PathBuf, caches: Option<PathBuf>, theirs: Option<Theirs>) -> Vault {
        Vault(Some(Arc::new(Store { folder, caches, theirs, writer: OnceLock::new(), owed: Arc::default() })))
    }

    pub fn is_open(&self) -> bool {
        self.0.is_some()
    }

    /// Where something of this name is kept, for what reads or removes it by itself.
    pub fn path(&self, name: &str) -> Option<PathBuf> {
        Some(self.0.as_ref()?.folder.join(name))
    }

    /// Where a cache of this name is. It is out of backups, and on Windows it doesn't travel
    /// with the listener's profile from one computer to the next.
    pub fn cache(&self, name: &str) -> Option<PathBuf> {
        Some(self.0.as_ref()?.caches.as_ref()?.join(name))
    }

    /// The folder itself, there and its owner's alone, for what writes a file in it by itself.
    pub fn folder(&self) -> Option<&Path> {
        let folder = &self.0.as_ref()?.folder;
        seal::folder(folder).ok().map(|()| folder.as_path())
    }

    /// Keeps the folder for one running Tint, for as long as the file is held. Err is the process
    /// that has it and didn't let go within `patience`: one that is quitting still has things to
    /// put away. A disk that can't keep a file for one program turns nobody away.
    #[cfg(target_os = "macos")]
    pub fn claim(&self, patience: Duration) -> Result<Option<fs::File>, u32> {
        use std::io::{Read, Write};
        let mut how = fs::File::options();
        how.read(true).write(true).create(true).truncate(false);
        let Some(mut file) = self.folder().and_then(|folder| how.open(folder.join("running")).ok()) else { return Ok(None) };
        let began = std::time::Instant::now();
        while let Err(fs::TryLockError::WouldBlock) = file.try_lock() {
            if began.elapsed() >= patience {
                let mut holder = String::new();
                let _ = file.read_to_string(&mut holder);
                return Err(holder.parse().unwrap_or_default());
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = file.set_len(0).and_then(|()| write!(file, "{}", std::process::id()));
        Ok(Some(file))
    }

    /// The other Tint's listening history, which is only ever read.
    pub fn their_plays(&self) -> Option<&Path> {
        Some(&self.0.as_ref()?.theirs.as_ref()?.plays)
    }

    /// A file as it is, from a thread that may wait for the disk.
    pub fn get(&self, name: &str) -> Option<Vec<u8>> {
        self.0.as_ref()?.read(name)
    }

    /// Writes a whole file at once, so not from the interface's thread. True when it was kept.
    /// One that wasn't is the caller's to try again: something else may add to the file since.
    pub fn put(&self, name: &str, bytes: &[u8]) -> bool {
        self.0.as_ref().is_some_and(|store| {
            let _turn = store.turn();
            store.place(name, bytes).is_ok()
        })
    }

    /// A file of plain settings. One that can't be read counts as absent: a new
    /// build must open whatever an older or a newer one wrote. A value in it that this
    /// build can't make anything of is left out, and those around it stay.
    pub fn load<T: DeserializeOwned>(&self, name: &str) -> Option<T> {
        let kept = self.0.as_ref()?.read(name)?;
        serde_json::from_slice(&kept).ok().or_else(|| {
            let legible = legible(serde_json::from_slice(&kept).ok()?, &|part| serde_json::from_value::<T>(part).is_ok())?;
            serde_json::from_value(legible).ok()
        })
    }

    /// Saves a file of plain settings from the interface's thread, which doesn't
    /// wait for the disk. Saves land in the order they were asked for.
    pub fn save_later(&self, name: &'static str, value: &impl Serialize) {
        let Ok(bytes) = serde_json::to_vec_pretty(value) else { return };
        self.ask(Job::Write(name, bytes));
    }

    /// Waits for the saves asked for so far, and for another try at those the disk wouldn't
    /// take, for the moment before the program ends.
    pub fn flush(&self) {
        let (done, finished) = mpsc::channel();
        self.ask(Job::Flush(done));
        let _ = finished.recv_timeout(Duration::from_secs(2));
    }

    /// Has the thread that writes do `work` with files in its turn, after the saves asked for so far.
    pub fn later(&self, work: impl FnOnce() + Send + 'static) {
        self.ask(Job::Else(Box::new(work)));
    }

    /// Has the writer do it, once it has done all it was asked for before.
    fn ask(&self, job: Job) {
        let Some(store) = &self.0 else { return };
        let writer = store.writer.get_or_init(|| {
            let (jobs, queue) = mpsc::channel();
            // A store of its own over the same files. The last Vault may go before this thread
            // has run at all, and what was asked for until then is still to be written. The
            // queue ends with that Vault, and so does the thread.
            let files = Store { folder: store.folder.clone(), caches: None, theirs: None, writer: OnceLock::new(), owed: store.owed.clone() };
            std::thread::spawn(move || {
                while let Ok(job) = queue.recv() {
                    match job {
                        Job::Write(name, bytes) => _ = files.write(name, &bytes),
                        Job::Key(key) => _ = files.set_key(key.as_deref()),
                        Job::Else(work) => work(),
                        Job::Flush(done) => {
                            files.settle(&mut files.turn());
                            let _ = done.send(());
                        }
                    }
                }
            });
            jobs
        });
        let _ = writer.send(job);
    }

    /// The listener's Soloist key: this app's, or the one Tint already has on this computer.
    pub fn soloist_key(&self) -> Option<String> {
        let store = self.0.as_ref()?;
        let own = store.secret(SOLOIST_KEY);
        own.or_else(|| elsewhere(&store.theirs.as_ref()?.soloist_key)).filter(|key| !key.trim().is_empty() && !key.contains('\0'))
    }

    /// The developer app the sign-in kept here is of, or else the other Tint's. It is public, and all that is
    /// taken of either: a copy with none built in, as every release is, needn't ask a listener for what this
    /// computer knows.
    pub fn client_id(&self) -> Option<String> {
        #[derive(Deserialize)]
        struct SignIn {
            #[serde(alias = "clientID")]
            client_id: String,
        }
        let theirs = || {
            let sign_in = elsewhere(&self.0.as_ref()?.theirs.as_ref()?.sign_in)?;
            serde_json::from_str::<SignIn>(&sign_in).ok().map(|sign_in| sign_in.client_id)
        };
        GrantStore::load(self).map(|grant| grant.client_id).or_else(theirs)
    }

    /// True when it was kept.
    #[cfg(test)]
    pub fn set_soloist_key(&self, key: Option<&str>) -> bool {
        self.0.as_ref().is_some_and(|store| store.set_key(key))
    }

    /// Keeps the listener's Soloist key, or forgets it, in its turn among the other saves: one
    /// that is given and taken back at once is gone, and one given just before the end is kept.
    pub fn set_soloist_key_later(&self, key: Option<String>) {
        self.ask(Job::Key(key));
    }
}

impl Store {
    fn turn(&self) -> MutexGuard<'_, Owed> {
        self.owed.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn read(&self, name: &str) -> Option<Vec<u8>> {
        let owed = self.turn();
        // The file is behind what is still owed to it: a sign-in read from there would be one
        // Spotify has replaced.
        owed.get(name).cloned().unwrap_or_else(|| whole(&self.folder.join(name)))
    }

    fn secret(&self, name: &str) -> Option<String> {
        String::from_utf8(seal::open(&self.read(name)?)?).ok()
    }

    /// True when it was kept. None forgets it: a blank one is left in its place, or the other
    /// Tint's key would be back at the next start.
    fn set_key(&self, key: Option<&str>) -> bool {
        let key = key.map_or(" ", str::trim);
        seal::seal(key.as_bytes()).is_some_and(|sealed| self.write(SOLOIST_KEY, &sealed))
    }

    /// True when it is in its place, and false while it is owed.
    fn write(&self, name: &str, bytes: &[u8]) -> bool {
        let mut owed = self.turn();
        owed.insert(name.to_owned(), Some(bytes.to_owned()));
        self.settle(&mut owed);
        !owed.contains_key(name)
    }

    /// Writes what is owed, the latest and whatever couldn't be written before it.
    fn settle(&self, owed: &mut Owed) {
        owed.retain(|name, bytes| bytes.as_ref().map_or_else(|| self.discard(name), |bytes| self.place(name, bytes)).is_err());
    }

    /// Written beside, down to the disk, and renamed over: neither a crash nor a power cut can
    /// leave half a file, or an empty one, where a whole one was.
    fn place(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        let (path, fresh) = (self.folder.join(name), self.folder.join(format!("{name}.new")));
        let made = seal::folder(&self.folder).and_then(|()| path.parent().filter(|inner| **inner != self.folder).map_or(Ok(()), seal::folder));
        let written = made.and_then(|()| seal::create(&fresh, bytes)).and_then(|()| fs::rename(&fresh, &path));
        if written.is_err() {
            let _ = fs::remove_file(&fresh);
        }
        written
    }

    /// Owed as a write is, for as long as something else has the file open: Windows then deletes it for nobody, and the
    /// next start was signed in again.
    fn remove(&self, name: &str) {
        let mut owed = self.turn();
        owed.insert(name.to_owned(), None);
        self.settle(&mut owed);
    }

    fn discard(&self, name: &str) -> io::Result<()> {
        for file in [self.folder.join(name), self.folder.join(format!("{name}.new"))] {
            fs::remove_file(file).or_else(|error| if error.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(error) })?;
        }
        Ok(())
    }
}

/// A file, or None where there is none. One that is there and can't be read is another program's for a moment, as a
/// backup or a virus scanner on Windows has it, and is asked for again.
fn whole(path: &Path) -> Option<Vec<u8>> {
    for _ in 0..20 {
        match fs::read(path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => std::thread::sleep(Duration::from_millis(50)),
            read => return read.ok(),
        }
    }
    None
}

/// The library's sign-in. Its own file, so that settings sent along with a
/// question never carry it.
impl GrantStore for Vault {
    fn load(&self) -> Option<Grant> {
        serde_json::from_slice(&seal::open(&self.0.as_ref()?.read(GRANT)?)?).ok()
    }

    fn save(&self, grant: &Grant) {
        let Some(store) = &self.0 else { return };
        if let Some(sealed) = serde_json::to_vec(grant).ok().and_then(|bytes| seal::seal(&bytes)) {
            store.write(GRANT, &sealed);
        }
    }

    fn clear(&self) {
        if let Some(store) = &self.0 {
            store.remove(GRANT);
        }
    }
}

/// The way a sign-in in the browser is kept, for as long as it is wanted. Spotify may answer
/// just as the listener presses Cancel, and the next start would then open the account they
/// had just said no to.
#[derive(Clone)]
pub struct Wanted {
    pub vault: Vault,
    pub given_up: Arc<AtomicBool>,
}

impl GrantStore for Wanted {
    fn load(&self) -> Option<Grant> {
        GrantStore::load(&self.vault)
    }

    fn save(&self, grant: &Grant) {
        if !self.given_up.load(Ordering::Acquire) {
            self.vault.save(grant);
        }
    }

    fn clear(&self) {
        if !self.given_up.load(Ordering::Acquire) {
            GrantStore::clear(&self.vault);
        }
    }
}

/// As much of `kept` as `reads` can read. Each value is tried by itself, which takes a
/// type that has a default for whatever is missing, as all that is kept here has. What
/// stands in a list has none, and is there as a whole or not at all.
fn legible(kept: Value, reads: &dyn Fn(Value) -> bool) -> Option<Value> {
    if reads(kept.clone()) {
        return Some(kept);
    }
    let rest = match kept {
        Value::Object(fields) => {
            let alone = |name: &str, value| Value::Object(Map::from_iter([(name.to_owned(), value)]));
            let rest = fields.into_iter().filter_map(|(name, value)| Some((name.clone(), legible(value, &|part| reads(alone(&name, part)))?)));
            Value::Object(rest.collect())
        }
        Value::Array(entries) => Value::Array(entries.into_iter().filter(|entry| reads(Value::Array(vec![entry.clone()]))).collect()),
        _ => return None,
    };
    // Nothing is left of an object that stands where a number is wanted, and that is no number either.
    reads(rest.clone()).then_some(rest)
}

/// Tint's own folder, which the program already on this computer also uses.
fn base() -> Option<PathBuf> {
    let (home, inside) = if cfg!(windows) { ("APPDATA", "Tint") } else { ("HOME", "Library/Application Support/Floe") };
    Some(PathBuf::from(std::env::var_os(home)?).join(inside))
}

/// Where the system has a program keep what it can make again: beside the shaders on Windows
/// (`shaders`), and on a Mac under the name the app goes by there.
fn caches() -> Option<PathBuf> {
    let (home, inside) = if cfg!(windows) { ("LOCALAPPDATA", "Tint/Rune".to_owned()) } else { ("HOME", format!("Library/Caches/{}", crate::ID)) };
    Some(PathBuf::from(std::env::var_os(home)?).join(inside))
}

/// Puts a file of a cache in its place, its owner's alone as all that is kept here is. Nothing
/// waits for the disk to have it: one that a power cut leaves empty is had again. One at a time
/// for a folder, so from `Vault::later`.
pub fn stash(folder: &Path, name: &str, bytes: &[u8]) -> io::Result<()> {
    seal::folder(folder)?;
    let (path, fresh) = (folder.join(name), folder.join("new"));
    seal::draft(&fresh, bytes).and_then(|_| fs::rename(&fresh, &path)).inspect_err(|_| _ = fs::remove_file(&fresh))
}

/// A secret another program wrote. Only one that is this user's alone counts.
fn elsewhere(path: &Path) -> Option<String> {
    let about = path.symlink_metadata().ok()?;
    if !about.is_file() || about.len() > LARGEST_SECRET || !seal::private(&about) {
        return None;
    }
    String::from_utf8(seal::open(&fs::read(path).ok()?)?).ok()
}

#[cfg(windows)]
mod seal {
    use std::fs::{File, Metadata};
    use std::io::{self, Write};
    use std::path::Path;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData};

    pub fn seal(plain: &[u8]) -> Option<Vec<u8>> {
        convert(plain, true)
    }

    pub fn open(sealed: &[u8]) -> Option<Vec<u8>> {
        convert(sealed, false)
    }

    fn convert(bytes: &[u8], sealing: bool) -> Option<Vec<u8>> {
        let input = CRYPT_INTEGER_BLOB { cbData: u32::try_from(bytes.len()).ok()?, pbData: bytes.as_ptr().cast_mut() };
        let mut output = CRYPT_INTEGER_BLOB { cbData: 0, pbData: null_mut() };
        // SAFETY: `input` points at `bytes` for the length given and is only read;
        // `output` is filled with a buffer Windows allocates, copied and freed below.
        unsafe {
            let done = if sealing {
                CryptProtectData(&input, null(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut output)
            } else {
                CryptUnprotectData(&input, null_mut(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut output)
            };
            if done == 0 || output.pbData.is_null() {
                return None;
            }
            let result = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
            LocalFree(output.pbData.cast());
            Some(result)
        }
    }

    pub fn create(path: &Path, bytes: &[u8]) -> io::Result<()> {
        draft(path, bytes)?.sync_all()
    }

    /// The same without waiting for the disk.
    pub fn draft(path: &Path, bytes: &[u8]) -> io::Result<File> {
        let mut file = File::create(path)?;
        file.write_all(bytes)?;
        Ok(file)
    }

    /// `%APPDATA%` is the user's own already.
    pub fn folder(path: &Path) -> io::Result<()> {
        std::fs::create_dir_all(path)
    }

    pub fn private(_: &Metadata) -> bool {
        true
    }
}

#[cfg(not(windows))]
mod seal {
    use std::fs::{DirBuilder, File, Metadata, OpenOptions, Permissions};
    use std::io::{self, Write};
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
    use std::path::Path;

    pub fn seal(plain: &[u8]) -> Option<Vec<u8>> {
        Some(plain.to_vec())
    }

    pub fn open(sealed: &[u8]) -> Option<Vec<u8>> {
        Some(sealed.to_vec())
    }

    pub fn create(path: &Path, bytes: &[u8]) -> io::Result<()> {
        draft(path, bytes)?.sync_all()
    }

    /// The same without waiting for the disk.
    pub fn draft(path: &Path, bytes: &[u8]) -> io::Result<File> {
        // A copy a crash left behind may have been made by something else, with other rights.
        let _ = std::fs::remove_file(path);
        let mut file = OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)?;
        file.write_all(bytes)?;
        Ok(file)
    }

    pub fn folder(path: &Path) -> io::Result<()> {
        if path.is_dir() {
            return std::fs::set_permissions(path, Permissions::from_mode(0o700));
        }
        DirBuilder::new().recursive(true).mode(0o700).create(path)?;
        out_of_backups(path);
        Ok(())
    }

    pub fn private(about: &Metadata) -> bool {
        about.permissions().mode() & 0o077 == 0
    }

    /// What `isExcludedFromBackup` writes: the string "com.apple.backupd" as a
    /// binary property list, in an attribute Time Machine looks for.
    fn out_of_backups(path: &Path) {
        const NAME: &std::ffi::CStr = c"com.apple.metadata:com_apple_backup_excludeItem";
        const VALUE: &[u8; 61] = b"bplist00_\x10\x11com.apple.backupd\x08\0\0\0\0\0\0\x01\x01\0\0\0\0\0\0\0\x01\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\x1c";
        let Ok(path) = std::ffi::CString::new(std::os::unix::ffi::OsStrExt::as_bytes(path.as_os_str())) else { return };
        // SAFETY: both strings end in a zero, and `VALUE` is read for its own length.
        unsafe { libc::setxattr(path.as_ptr(), NAME.as_ptr(), VALUE.as_ptr().cast(), VALUE.len(), 0, 0) };
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde::Deserialize;
    use std::sync::atomic::AtomicUsize;
    use std::time::Instant;

    /// A folder of its own for a test, gone when the test is. The number keeps two of one name apart.
    pub(crate) struct Folder(pub(crate) PathBuf);

    impl Folder {
        pub(crate) fn new(name: &str) -> Folder {
            static MADE: AtomicUsize = AtomicUsize::new(0);
            let number = MADE.fetch_add(1, Ordering::Relaxed);
            let folder = std::env::temp_dir().join(format!("tint-rune-{name}-{}-{number}", std::process::id()));
            let _ = fs::remove_dir_all(&folder);
            fs::create_dir_all(&folder).expect("a folder for the test");
            Folder(folder)
        }

        pub(crate) fn vault(&self) -> Vault {
            Vault::at(self.0.join("Rune"))
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn grant(refresh: &str) -> Grant {
        Grant { client_id: "0123456789abcdef0123456789abcdef".into(), refresh_token: refresh.into(), scope: Some("user-library-read".into()) }
    }

    #[test]
    fn a_sign_in_is_there_for_the_next_run_and_gone_after_a_sign_out() {
        let folder = Folder::new("grant");
        assert_eq!(GrantStore::load(&folder.vault()), None);
        folder.vault().save(&grant("made-up-one"));
        folder.vault().save(&grant("made-up-two"));
        // Another run: another Vault over the same folder.
        assert_eq!(GrantStore::load(&folder.vault()), Some(grant("made-up-two")));
        folder.vault().clear();
        assert_eq!(GrantStore::load(&folder.vault()), None);
        assert_eq!(fs::read_dir(folder.0.join("Rune")).unwrap().count(), 0, "nothing of it is left behind");
    }

    /// Two that run at once would each renew the sign-in the other holds, and Spotify takes the
    /// second one for stolen.
    #[cfg(target_os = "macos")]
    #[test]
    fn one_running_tint_has_the_folder_and_the_next_waits_for_it_to_be_gone() {
        let folder = Folder::new("claim");
        let first = folder.vault().claim(Duration::ZERO).unwrap().expect("nobody has it");
        assert_eq!(folder.vault().claim(Duration::ZERO).unwrap_err(), std::process::id());
        // The first quits while the second waits. What it had started is still there, and has no
        // part in it: a player left behind by a crash would keep Tint from ever opening again.
        let mut left = std::process::Command::new("/bin/sleep").arg("60").spawn().unwrap();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            drop(first);
        });
        let second = folder.vault().claim(Duration::from_secs(20));
        left.kill().unwrap();
        left.wait().unwrap();
        assert!(second.unwrap().is_some());
        assert!(Vault::default().claim(Duration::ZERO).unwrap().is_none(), "a photographed window keeps nothing");
    }

    #[test]
    fn the_key_is_kept_apart_from_the_sign_in_and_a_blank_one_counts_as_none() {
        let folder = Folder::new("key");
        let vault = folder.vault();
        assert!(vault.set_soloist_key(Some("  made-up-key\n")));
        vault.save(&grant("made-up"));
        vault.clear();
        assert_eq!(folder.vault().soloist_key().as_deref(), Some("made-up-key"));
        assert!(vault.set_soloist_key(None));
        assert_eq!(folder.vault().soloist_key(), None);
        // From the interface, in the order it was asked.
        for key in [Some("one"), None, Some("two"), None, Some("three")] {
            vault.set_soloist_key_later(key.map(str::to_owned));
        }
        vault.flush();
        assert_eq!(folder.vault().soloist_key().as_deref(), Some("three"));
    }

    #[test]
    fn a_key_the_other_tint_has_is_used_until_this_one_has_its_own_or_is_told_to_forget_it() {
        let folder = Folder::new("borrowed");
        let theirs = Theirs::under(&folder.0).soloist_key;
        fs::create_dir_all(theirs.parent().unwrap()).unwrap();
        seal::create(&theirs, &seal::seal(b"their-key").unwrap()).unwrap();
        let vault = Vault::beside(folder.0.join("Rune"), &folder.0);
        assert_eq!(vault.soloist_key().as_deref(), Some("their-key"));
        vault.set_soloist_key(Some("own-key"));
        assert_eq!(vault.soloist_key().as_deref(), Some("own-key"));
        vault.set_soloist_key(None);
        assert_eq!(vault.soloist_key(), None);
        assert!(theirs.exists(), "it is the other app's to delete");
    }

    #[test]
    fn the_developer_app_is_known_from_the_sign_in_here_or_else_from_the_other_tint_s() {
        let folder = Folder::new("developer");
        let theirs = Theirs::under(&folder.0).sign_in;
        fs::create_dir_all(theirs.parent().unwrap()).unwrap();
        let vault = Vault::beside(folder.0.join("Rune"), &folder.0);
        assert_eq!(vault.client_id(), None);
        // As the Swift app writes it, and as an old one of it did.
        let (old, new) = (r#"{"refreshToken":"made-up"}"#, r#"{"accessToken":"made-up","clientID":"fedcba9876543210fedcba9876543210"}"#);
        for (kept, known) in [(old, None), (new, Some("fedcba9876543210fedcba9876543210"))] {
            let _ = fs::remove_file(&theirs);
            seal::create(&theirs, &seal::seal(kept.as_bytes()).unwrap()).unwrap();
            assert_eq!(vault.client_id().as_deref(), known);
        }
        assert!(GrantStore::load(&vault).is_none(), "its sign-in stays its own");
        GrantStore::save(&vault, &grant("made-up"));
        assert_eq!(vault.client_id().as_deref(), Some("0123456789abcdef0123456789abcdef"));
    }

    #[test]
    fn settings_asked_for_in_a_row_leave_the_last_one_and_a_strange_file_counts_as_none() {
        #[derive(Debug, PartialEq, Serialize, Deserialize)]
        struct Kept {
            level: u32,
        }
        let folder = Folder::new("settings");
        let vault = folder.vault();
        for level in 0..50 {
            vault.save_later("settings.json", &Kept { level });
        }
        vault.flush();
        assert_eq!(folder.vault().load("settings.json"), Some(Kept { level: 49 }));
        fs::write(folder.0.join("Rune/settings.json"), b"{\"level\":").unwrap();
        assert_eq!(folder.vault().load::<Kept>("settings.json"), None);
    }

    /// The thread that saves may not have run at all by the time the window is gone.
    #[test]
    fn what_was_asked_for_as_the_last_vault_went_is_kept_all_the_same() {
        let folder = Folder::new("parting");
        for level in 0..50 {
            folder.vault().save_later("settings.json", &level);
            let deadline = Instant::now() + Duration::from_secs(10);
            while folder.vault().load("settings.json") != Some(level) {
                assert!(Instant::now() < deadline, "save {level} was lost");
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    }

    /// A build that names a choice differently, or a hand in the file, costs that one setting:
    /// not the developer app, the key's switch and everything else that was ever set.
    #[test]
    fn one_strange_value_in_a_file_costs_nothing_but_itself() {
        use tint_ui::backdrop::Backdrop;
        use tint_ui::settings::{Accent, Settings, Tone};
        let folder = Folder::new("strange");
        fs::create_dir_all(folder.0.join("Rune")).unwrap();
        let kept = r#"{
            "client_id": "0123456789abcdef0123456789abcdef", "accent": "amber", "plays_here": true, "glass": "thick",
            "background": {"now": {"kind": "rain", "tuning": {"speed": 0.5, "beams": "many"}}, "blur": [1]},
            "equalizer": {"on": true, "tone": {"gains": [1, 2], "pro": true}, "saved": {"Kitchen": 1}}, "visualizer": 3,
            "volume": {"here": 0.4}, "soloist": {}
        }"#;
        fs::write(folder.0.join("Rune/settings.json"), kept).unwrap();
        let settings: Settings = folder.vault().load("settings.json").expect("the settings");
        assert_eq!(settings.client_id.as_deref(), Some("0123456789abcdef0123456789abcdef"));
        assert_eq!((settings.accent, settings.plays_here), (Accent::Amber, true));
        assert_eq!((settings.background.now.kind, settings.background.now.tuning.speed), (Backdrop::Car, 0.5));
        let usual = Settings::default();
        assert_eq!((settings.glass, settings.background.blur), (usual.glass, usual.background.blur));
        assert_eq!((settings.equalizer.on, settings.equalizer.tone), (true, Tone { pro: true, ..usual.equalizer.tone }));
        assert_eq!((settings.background.now.tuning.beams, settings.visualizer), (usual.background.now.tuning.beams, usual.visualizer));
        assert_eq!((settings.volume, settings.equalizer.saved, settings.soloist), (usual.volume, usual.equalizer.saved, None));
    }

    /// The listener's own presets are a list, and so is what each of their outputs sounds like.
    #[test]
    fn one_strange_entry_in_a_list_costs_nothing_but_itself() {
        use tint_ui::settings::Settings;
        let folder = Folder::new("strange-entry");
        fs::create_dir_all(folder.0.join("Rune")).unwrap();
        let gains = [1.5; 12];
        let preset = |name: &str| serde_json::json!({"name": name, "tone": {"gains": gains, "pro": true}});
        let output = |name: &str| serde_json::json!({"output": name, "voice": {"on": true, "tone": {"gains": gains}}});
        let kept = serde_json::json!({
            "equalizer": {
                "on": true,
                "saved": [preset("Kitchen"), {"name": "Later", "curve": [[30, 2]]}, preset("Night"), 7],
                "outputs": [output("speakers"), {"output": {"id": "headphones"}, "voice": {}}],
            }
        });
        fs::write(folder.0.join("Rune/settings.json"), kept.to_string()).unwrap();
        let equalizer = folder.vault().load::<Settings>("settings.json").expect("the settings").equalizer;
        assert!(equalizer.on);
        assert_eq!(equalizer.saved.iter().map(|saved| (saved.name.as_str(), saved.tone.gains)).collect::<Vec<_>>(), [("Kitchen", gains), ("Night", gains)]);
        assert_eq!(equalizer.outputs.iter().map(|left| (left.output.as_str(), left.voice.tone.gains)).collect::<Vec<_>>(), [("speakers", gains)]);
    }

    /// Taken for none at all, the settings were the usual ones again, and the first that was changed was written over
    /// everything there had been.
    #[test]
    fn a_file_another_program_has_to_itself_is_waited_for() {
        let folder = Folder::new("held");
        let (vault, file) = (folder.vault(), folder.0.join("Rune/settings.json"));
        assert!(vault.put("settings.json", b"7"));
        #[cfg(windows)]
        let let_go = {
            use std::os::windows::fs::OpenOptionsExt;
            let held = fs::File::options().read(true).share_mode(0).open(&file).unwrap();
            move || drop(held)
        };
        #[cfg(unix)]
        let let_go = {
            use std::os::unix::fs::PermissionsExt;
            let mode = move |mode| fs::set_permissions(&file, fs::Permissions::from_mode(mode)).unwrap();
            mode(0o000);
            move || mode(0o600)
        };
        let scanner = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(150));
            let_go();
        });
        assert_eq!(vault.load("settings.json"), Some(7));
        scanner.join().unwrap();
    }

    /// The disk is full, or something has the file open. Spotify's old token is no good any
    /// more, so one that can't be written now is still the one to use, and is written once it can be.
    #[test]
    fn what_the_disk_wont_take_is_written_when_it_will() {
        let folder = Folder::new("full");
        folder.vault().save(&grant("made-up-one"));
        let vault = folder.vault();
        let (inside, aside) = (folder.0.join("Rune"), folder.0.join("aside"));
        let refuse = || {
            fs::rename(&inside, &aside).unwrap();
            fs::write(&inside, "in the folder's way").unwrap();
        };
        let relent = || {
            fs::remove_file(&inside).unwrap();
            fs::rename(&aside, &inside).unwrap();
        };
        refuse();
        vault.save(&grant("made-up-two"));
        vault.save_later("settings.json", &1);
        vault.flush();
        assert!(!vault.set_soloist_key(Some("made-up-key")));
        assert_eq!(GrantStore::load(&vault), Some(grant("made-up-two")), "it went back to a token Spotify has replaced");
        relent();
        assert_eq!(GrantStore::load(&folder.vault()), Some(grant("made-up-one")));
        // As the program ends.
        vault.flush();
        let next = folder.vault();
        assert_eq!((GrantStore::load(&next), next.load("settings.json")), (Some(grant("made-up-two")), Some(1)));
        assert_eq!(next.soloist_key().as_deref(), Some("made-up-key"));

        // Another save that goes through takes the rest along, and a sign-out takes back what is owed.
        refuse();
        vault.save(&grant("made-up-three"));
        relent();
        vault.save_later("settings.json", &2);
        vault.flush();
        assert_eq!(GrantStore::load(&folder.vault()), Some(grant("made-up-three")));
        refuse();
        vault.save(&grant("made-up-four"));
        relent();
        vault.clear();
        vault.flush();
        assert_eq!(GrantStore::load(&folder.vault()), None, "a sign-in came back after its sign-out");
        // Nor may one that is there and can't be taken away just then. Windows says of a file whose folder is no folder that
        // there is none: what it doesn't let go of is one that something else has open, as in the next test.
        if cfg!(not(windows)) {
            vault.save(&grant("made-up-five"));
            refuse();
            vault.clear();
            relent();
            assert_eq!(GrantStore::load(&vault), None);
            vault.flush();
            assert_eq!(GrantStore::load(&folder.vault()), None, "it was only signed out until the next start");
        }
    }

    /// A backup or a virus scanner has the file open for a moment, and Windows then lets nobody delete it.
    #[cfg(windows)]
    #[test]
    fn a_sign_out_while_something_reads_the_sign_in_is_one_all_the_same() {
        use std::os::windows::fs::OpenOptionsExt;
        let folder = Folder::new("held");
        let vault = folder.vault();
        vault.save(&grant("made-up-one"));
        // Others may read and write it meanwhile (1 and 2), and not delete it (4).
        let held = fs::OpenOptions::new().read(true).share_mode(1 | 2).open(folder.0.join("Rune").join(GRANT)).unwrap();
        vault.clear();
        assert_eq!(GrantStore::load(&vault), None);
        drop(held);
        // As the program ends.
        vault.flush();
        assert_eq!(GrantStore::load(&folder.vault()), None, "the next start is signed in again");
    }

    #[test]
    fn a_sign_in_that_was_given_up_on_is_not_kept() {
        let folder = Folder::new("given-up");
        folder.vault().save(&grant("made-up-one"));
        let login = Wanted { vault: folder.vault(), given_up: Default::default() };
        login.save(&grant("made-up-two"));
        assert_eq!(GrantStore::load(&login), Some(grant("made-up-two")));
        login.given_up.store(true, Ordering::Release);
        login.save(&grant("made-up-three"));
        login.clear();
        assert_eq!(GrantStore::load(&folder.vault()), Some(grant("made-up-two")));
    }

    #[test]
    fn a_vault_with_nowhere_to_keep_things_keeps_nothing() {
        let vault = Vault::default();
        vault.save(&grant("made-up"));
        vault.save_later("settings.json", &1);
        vault.flush();
        assert!(!vault.set_soloist_key(Some("made-up")));
        assert_eq!((GrantStore::load(&vault), vault.load::<u32>("settings.json"), vault.soloist_key()), (None, None, None));
    }

    #[cfg(unix)]
    #[test]
    fn the_files_are_their_owners_alone_and_a_key_others_can_read_is_not_taken() {
        use std::os::unix::fs::PermissionsExt;
        let folder = Folder::new("rights");
        let vault = folder.vault();
        vault.save(&grant("made-up"));
        let rights = |path: PathBuf| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!((rights(folder.0.join("Rune")), rights(folder.0.join("Rune").join(GRANT))), (0o700, 0o600));

        let other = folder.0.join("their-key");
        fs::write(&other, "made-up-key").unwrap();
        fs::set_permissions(&other, fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(elsewhere(&other), None);
        fs::set_permissions(&other, fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(elsewhere(&other).as_deref(), Some("made-up-key"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_folder_is_marked_to_stay_out_of_backups() {
        let folder = Folder::new("backup");
        folder.vault().save(&grant("made-up"));
        let path = std::ffi::CString::new(folder.0.join("Rune").to_str().unwrap()).unwrap();
        let mut mark = [0u8; 128];
        // SAFETY: the path and the name end in a zero, and `mark` is written for no more than its length.
        let length = unsafe { libc::getxattr(path.as_ptr(), c"com.apple.metadata:com_apple_backup_excludeItem".as_ptr(), mark.as_mut_ptr().cast(), mark.len(), 0, 0) };
        assert_eq!(length, 61);
        assert!(mark.windows(17).any(|part| part == b"com.apple.backupd"));
    }
}
