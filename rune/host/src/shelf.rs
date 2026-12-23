//! What Spotify answered, kept on this computer: the library and a page that was open before are
//! shown at once, and Spotify is asked meanwhile what has changed. What doesn't change, such as
//! an album's songs, isn't asked for again for a while at all. Every request that isn't made is
//! also one that Spotify doesn't count.
//!
//! One file for each address, with the address at its top. They are about the listener, so they
//! are kept as the sign-in is, for their eyes alone, and go when they sign out. What they search
//! for and what plays where is never put here, but for the song the bar begins the next run with.

use crate::vault::{self, Vault};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Once};
use std::time::{Duration, SystemTime};
use tint_ui::model::{ArtId, Palette};
use tint_ui::spotify::Left;
use tint_ui::transport::Repeat;
use tint_web::Shelf;

const ANSWERS: &str = "Answers";
/// Beside them, the covers that were fetched (`artwork`).
pub const COVERS: &str = "Covers";

/// How much of them is kept. An album is about 40 KB, a hundred songs of a playlist 200, and the
/// saved albums, which bring all of their songs along, some 3 MB for each fifty.
const CAPACITY: u64 = 64 * 1024 * 1024;

const HOUR: Duration = Duration::from_secs(60 * 60);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// What is kept of Spotify's answers, and how long one is as good as new. None isn't kept.
fn keeps(address: &str) -> Option<Duration> {
    // Shown until there is a new one, and never in its place.
    const MEANWHILE: Option<Duration> = Some(Duration::ZERO);
    let asked = address.split_once("/v1/")?.1;
    let (path, query) = asked.split_once('?').unwrap_or((asked, ""));
    let parts: Vec<&str> = path.split('/').collect();
    let from_the_top = query.split('&').any(|part| part == "offset=0");
    match parts[..] {
        ["me"] | ["me", "playlists" | "albums"] | ["me", "player", "recently-played"] | ["me", "top", _] => MEANWHILE,
        // The first screen of a list. What comes after it has moved by the next time.
        ["me", "tracks"] | ["playlists", _, "items"] if from_the_top => MEANWHILE,
        ["albums", _] | ["albums", _, "tracks"] | ["artists", _] => Some(14 * DAY),
        // Something may have come out since.
        ["artists", _, "albums"] if from_the_top => Some(HOUR),
        // An artist's popular songs. What the listener types is looked for among all kinds of things.
        ["search"] if query.contains("q=artist%3A%22") && query.ends_with("&type=track") => Some(DAY),
        _ => None,
    }
}

/// The same address has the same name in every version: FNV-1a, unlike the standard hasher.
fn name(address: &str) -> String {
    let hash = |seed: u64| address.bytes().fold(seed, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3));
    format!("{:016x}{:016x}", hash(0xcbf29ce484222325), hash(0x84222325cbf29ce4))
}

pub struct Answers {
    vault: Vault,
    folder: PathBuf,
    swept: Arc<Once>,
    /// The listener has signed out, or in as somebody else.
    closed: Arc<AtomicBool>,
}

impl Answers {
    /// None where nothing is kept.
    pub fn of(vault: &Vault) -> Option<Arc<Answers>> {
        let folder = vault.cache(ANSWERS)?;
        Some(Arc::new(Answers { vault: vault.clone(), folder, swept: Arc::new(Once::new()), closed: Arc::default() }))
    }

    /// What was kept at `address`, and how long ago.
    fn find(&self, address: &str) -> Option<(Vec<u8>, Duration)> {
        let path = self.folder.join(name(address));
        let mut kept = fs::read(&path).ok()?;
        // Two addresses could have one name, and another program could have been in the folder.
        let head = address.len() + 1;
        if kept.get(..head)? != [address.as_bytes(), b"\n"].concat() {
            return None;
        }
        let written = fs::metadata(&path).ok()?.modified().ok()?;
        // One from the future is of a clock that was wrong, and counts as old.
        let age = SystemTime::now().duration_since(written).unwrap_or(Duration::MAX);
        kept.drain(..head);
        Some((kept, age))
    }

    fn put(&self, address: &str, answer: &[u8]) {
        if self.closed.load(Ordering::Acquire) {
            return;
        }
        let file = [address.as_bytes(), b"\n", answer].concat();
        let (folder, name, swept, closed) = (self.folder.clone(), name(address), self.swept.clone(), self.closed.clone());
        self.vault.later(move || {
            // It was on its way when the folder was emptied.
            if closed.load(Ordering::Acquire) {
                return;
            }
            // One that can't be kept is asked for again. The one before it goes: a playlist's songs
            // would stay behind the version that is noted for them.
            if vault::stash(&folder, &name, &file).is_err() {
                let _ = fs::remove_file(folder.join(&name));
            }
            swept.call_once(|| sweep(&folder, CAPACITY));
        });
    }

    /// Which version of a playlist its first songs are of that are kept here.
    pub fn version(&self, playlist: &str) -> Option<String> {
        String::from_utf8(self.find(&version_of(playlist))?.0).ok()
    }

    /// Notes that version. None when they are no longer the playlist's first songs. From the
    /// interface's thread, which doesn't wait for the disk.
    pub fn set_version(&self, playlist: &str, version: Option<&str>) {
        let address = version_of(playlist);
        match version {
            Some(version) => self.put(&address, version.as_bytes()),
            None => {
                let path = self.folder.join(name(&address));
                self.vault.later(move || _ = fs::remove_file(path));
            }
        }
    }

    /// Notes the covers the first page is drawn with, each with its side in pixels.
    pub fn set_first_page(&self, covers: &[(ArtId, u32)]) {
        if let Ok(covers) = serde_json::to_vec(covers) {
            self.put(FIRST_PAGE, &covers);
        }
    }

    /// Notes the song on the bar.
    pub fn set_song(&self, song: &Song) {
        if let Ok(song) = serde_json::to_vec(song) {
            self.put(SONG, &song);
        }
    }

    /// The one that was on it last.
    pub fn song(&self) -> Option<Song> {
        serde_json::from_slice(&self.find(SONG)?.0).ok()
    }

    /// Nothing is put here any more, whatever is still on its way.
    pub fn close(&self) {
        self.closed.store(true, Ordering::Release);
    }
}

impl Shelf for Answers {
    fn last(&self, address: &str) -> Option<Vec<u8>> {
        Some(self.find(address)?.0)
    }

    fn good(&self, address: &str) -> Option<Vec<u8>> {
        let lasts = keeps(address).filter(|lasts| !lasts.is_zero())?;
        self.find(address).filter(|(_, age)| *age < lasts).map(|(answer, _)| answer)
    }

    fn keep(&self, address: &str, answer: Vec<u8>) {
        if keeps(address).is_some() {
            self.put(address, &answer);
        }
    }
}

/// Not an address of Spotify's, so it can't be one of theirs.
const FIRST_PAGE: &str = "covers of the first page";

/// The covers the first page was last drawn with. Reads a file.
pub fn first_page(vault: &Vault) -> Vec<(ArtId, u32)> {
    let kept = Answers::of(vault).and_then(|answers| answers.find(FIRST_PAGE));
    kept.and_then(|(covers, _)| serde_json::from_slice(&covers).ok()).unwrap_or_default()
}

/// Nor is this one.
const SONG: &str = "song on the bar";

/// The song that was on the bar when Tint was closed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Song {
    pub left: Left,
    /// When it was, in seconds since 1970. A song that was played later was played elsewhere.
    pub at: i64,
    /// How large its cover was drawn, in pixels, and what its colours come to.
    pub side: Option<u32>,
    pub palette: Option<Palette>,
    pub shuffle: Option<bool>,
    pub repeat: Repeat,
    /// None where it couldn't be changed.
    pub volume: Option<f32>,
}

/// Nor is what this gives.
fn version_of(playlist: &str) -> String {
    format!("version of {playlist}")
}

/// Forgets what was kept of the listener who signs out, their covers too.
pub fn forget(vault: &Vault) {
    let folders: Vec<PathBuf> = [ANSWERS, COVERS].into_iter().filter_map(|name| vault.cache(name)).collect();
    vault.later(move || {
        for folder in folders {
            let _ = fs::remove_dir_all(folder);
        }
    });
}

/// Once in a run: the oldest go, down to four fifths of what is kept.
fn sweep(folder: &Path, capacity: u64) {
    let files = fs::read_dir(folder).into_iter().flatten().flatten();
    let mut files: Vec<_> = files.filter_map(|file| Some((file.metadata().ok()?, file.path()))).filter_map(|(about, path)| Some((about.modified().ok()?, about.len(), path))).collect();
    let mut total: u64 = files.iter().map(|(_, size, _)| size).sum();
    if total <= capacity {
        return;
    }
    files.sort_by_key(|(written, ..)| *written);
    for (_, size, path) in files {
        if total <= capacity / 5 * 4 {
            break;
        }
        if fs::remove_file(path).is_ok() {
            total -= size;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Folder {
            let folder = std::env::temp_dir().join(format!("tint-shelf-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&folder);
            Folder(folder)
        }

        fn answers(&self) -> Arc<Answers> {
            Answers::of(&Vault::at(self.0.clone())).unwrap()
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn spotify(rest: &str) -> String {
        format!("https://api.spotify.com/v1/{rest}")
    }

    const ALBUM: &str = "https://api.spotify.com/v1/albums/a";

    /// Makes the file at `address` look as if it had been written `age` ago.
    fn date(answers: &Answers, address: &str, age: Duration) {
        let file = File::options().write(true).open(answers.folder.join(name(address))).unwrap();
        file.set_modified(SystemTime::now() - age).unwrap();
    }

    #[test]
    fn what_is_searched_for_and_what_plays_is_never_kept() {
        let kept = [
            "me", "me/playlists?limit=50", "me/playlists?limit=50&offset=50", "me/albums?limit=50", "me/player/recently-played?limit=50",
            "me/top/artists?limit=30&time_range=short_term", "me/tracks?limit=50&offset=0", "playlists/p/items?additional_types=track&limit=100&offset=0",
            "albums/a", "albums/a/tracks?limit=50&offset=50", "artists/a", "artists/a/albums?include_groups=single&limit=10&offset=0",
            "search?limit=10&offset=10&q=artist%3A%22Daft+Punk%22&type=track",
        ];
        for address in kept {
            assert!(keeps(&spotify(address)).is_some(), "{address}");
        }
        let never = [
            "search?limit=10&offset=0&q=daft+punk&type=track%2Cartist%2Calbum%2Cplaylist", "search?limit=10&offset=0&q=artist%3A%22a%22&type=track%2Cartist",
            "me/player", "me/player/queue", "me/player/devices", "me/library/contains?uris=spotify%3Atrack%3Aa", "me/tracks?limit=1",
            "me/tracks?limit=50&offset=50", "playlists/p/items?additional_types=track&limit=100&offset=100", "playlists/p?fields=snapshot_id",
            "artists/a/albums?include_groups=single&limit=10&offset=10", "tracks/t",
        ];
        for address in never {
            assert!(keeps(&spotify(address)).is_none(), "{address}");
        }
        assert!(keeps("http://127.0.0.1/me").is_none());
    }

    #[test]
    fn an_answer_is_there_for_the_next_run_and_as_good_as_new_for_a_while() {
        let folder = Folder::new("age");
        let answers = folder.answers();
        assert!(answers.last(ALBUM).is_none());
        for address in [ALBUM, &spotify("me"), &spotify("me/player/queue")] {
            answers.keep(address, b"{\"id\":1}".to_vec());
        }
        answers.vault.flush();
        let answers = folder.answers();
        assert_eq!(answers.last(ALBUM).as_deref(), Some(&b"{\"id\":1}"[..]));
        assert!(answers.good(ALBUM).is_some());
        assert!(answers.last(&spotify("me")).is_some() && answers.good(&spotify("me")).is_none(), "the library is asked for each time");
        assert!(answers.last(&spotify("me/player/queue")).is_none());
        date(&answers, ALBUM, 15 * DAY);
        assert!(answers.last(ALBUM).is_some() && answers.good(ALBUM).is_none());
        // Its name is all that a file of another address would have in common with it.
        fs::write(answers.folder.join(name(ALBUM)), b"https://api.spotify.com/v1/albums/b\n{}").unwrap();
        assert!(answers.last(ALBUM).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn they_are_for_the_listener_alone() {
        use std::os::unix::fs::PermissionsExt;
        let folder = Folder::new("rights");
        let answers = folder.answers();
        answers.keep(ALBUM, b"{}".to_vec());
        answers.vault.flush();
        let rights = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!((rights(&answers.folder), rights(&answers.folder.join(name(ALBUM)))), (0o700, 0o600));
    }

    #[test]
    fn a_playlists_songs_go_with_the_version_they_are_of() {
        let folder = Folder::new("version");
        let answers = folder.answers();
        answers.set_version("p", Some("one"));
        answers.vault.flush();
        assert_eq!((folder.answers().version("p").as_deref(), folder.answers().version("q")), (Some("one"), None));
        answers.set_version("p", None);
        answers.vault.flush();
        assert_eq!(folder.answers().version("p"), None);
    }

    #[test]
    fn a_sign_out_leaves_nothing_and_an_answer_that_was_on_its_way_doesnt_come_after_it() {
        let folder = Folder::new("sign-out");
        let answers = folder.answers();
        answers.keep(ALBUM, b"{}".to_vec());
        let covers = answers.vault.cache(COVERS).unwrap();
        fs::create_dir_all(&covers).unwrap();
        answers.close();
        forget(&answers.vault);
        answers.keep(ALBUM, b"{}".to_vec());
        answers.set_version("p", Some("one"));
        answers.vault.flush();
        assert!(!answers.folder.exists() && !covers.exists());
        // The next listener's are kept.
        let next = folder.answers();
        next.keep(ALBUM, b"{}".to_vec());
        next.vault.flush();
        assert!(next.last(ALBUM).is_some());
        assert!(Answers::of(&Vault::default()).is_none(), "a photographed window keeps nothing");
    }

    #[test]
    fn the_oldest_make_room() {
        let folder = Folder::new("sweep");
        let answers = folder.answers();
        let address = |number: u32| spotify(&format!("albums/{number}"));
        for number in 0..10 {
            answers.keep(&address(number), vec![b' '; 1000]);
        }
        answers.vault.flush();
        for number in 0..10 {
            date(&answers, &address(number), DAY * (10 - number));
        }
        sweep(&answers.folder, 20_000);
        assert!((0..10).all(|number| answers.last(&address(number)).is_some()), "there is room for all of them");
        sweep(&answers.folder, 6_000);
        let left: Vec<u32> = (0..10).filter(|number| answers.last(&address(*number)).is_some()).collect();
        assert_eq!(left, [6, 7, 8, 9]);
    }
}
