//! What Spotify answered, kept on this computer: the library and a page that was open before are
//! shown at once, and Spotify is asked meanwhile what has changed. What doesn't change, such as
//! an album's songs, isn't asked for again for a while at all. Every request that isn't made is
//! also one that Spotify doesn't count.
//!
//! One file for each address, with the address at its top. They are about the listener, so they
//! are kept as the sign-in is, for their eyes alone, and go when they sign out. What they search
//! for and what plays where is never put here, but for the song the bar begins the next run with.

use crate::vault::{self, Vault};
use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Once, PoisonError};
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

/// The saved albums, which `tint_web` asks for in pages of fifty: the first, and with its answer in
/// hand those behind it.
const ALBUMS: &str = "/v1/me/albums?limit=50";

fn is_first_albums(address: &str) -> bool {
    address.ends_with(ALBUMS)
}

fn is_later_albums(address: &str) -> bool {
    address.split_once(ALBUMS).is_some_and(|(_, rest)| rest.starts_with("&offset="))
}

/// What the first page of the saved albums says of all of them: how many there are, and which were
/// saved last and when.
#[derive(Serialize, Deserialize)]
struct FirstAlbums {
    total: u32,
    items: Vec<Option<SavedAlbum>>,
}

#[derive(Serialize, Deserialize)]
struct SavedAlbum {
    added_at: Option<String>,
    album: Option<AlbumId>,
}

#[derive(Serialize, Deserialize)]
struct AlbumId {
    id: Option<String>,
}

/// That and nothing else, to tell one first page from another by. None where Spotify doesn't say how
/// many there are.
fn digest(first: &[u8]) -> Option<String> {
    serde_json::to_string(&serde_json::from_slice::<FirstAlbums>(first).ok()?).ok()
}

/// The album `id` as a page of the saved albums brought it, which is what `albums/{id}` answers. Of the
/// others nothing is read but where they end.
fn album_in(page: &[u8], id: &str) -> Option<Vec<u8>> {
    #[derive(Deserialize)]
    struct Page<'a> {
        #[serde(borrow)]
        items: Vec<&'a RawValue>,
    }
    #[derive(Deserialize)]
    struct Saved<'a> {
        #[serde(borrow)]
        album: &'a RawValue,
    }
    #[derive(Deserialize)]
    struct Whole {
        id: String,
        tracks: Songs,
    }
    #[derive(Deserialize)]
    struct Songs {
        items: Vec<Option<IgnoredAny>>,
        next: Option<String>,
        total: usize,
    }
    // Most pages don't have it, and a page is some 3 MB.
    let (page, quoted) = (std::str::from_utf8(page).ok()?, format!("\"{id}\""));
    if !page.contains(&quoted) {
        return None;
    }
    let page: Page = serde_json::from_str(page).ok()?;
    page.items.into_iter().filter(|saved| saved.get().contains(&quoted)).find_map(|saved| {
        let album = serde_json::from_str::<Saved>(saved.get()).ok()?.album.get();
        let Whole { id: own, tracks } = serde_json::from_str(album).ok()?;
        // Without its songs, or with some and no word of where the others are, it would be shown as if
        // that were all of it.
        let songs = tracks.items.iter().flatten().count();
        let whole = songs > 0 && (songs >= tracks.total || tracks.next.is_some());
        (own == id && whole).then(|| album.as_bytes().to_vec())
    })
}

/// Whether the later pages of the saved albums that are kept are still Spotify's. The disk is written
/// to later than this is changed, so what counts in a run is here.
#[derive(Default)]
struct Albums {
    /// The digest of the first page they belong to, as it is noted on the disk. None when they don't
    /// all belong to one.
    noted: Option<String>,
    /// That of the first page that came last.
    first: Option<String>,
    /// It was the one noted, so they needn't be asked for.
    same: bool,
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
    albums: Mutex<Albums>,
}

impl Answers {
    /// None where nothing is kept. Reads a file.
    pub fn of(vault: &Vault) -> Option<Arc<Answers>> {
        let folder = vault.cache(ANSWERS)?;
        let (swept, closed, albums) = (Arc::new(Once::new()), Arc::default(), Mutex::default());
        let mut answers = Answers { vault: vault.clone(), folder, swept, closed, albums };
        let noted = answers.find(FIRST_ALBUMS).and_then(|(noted, _)| String::from_utf8(noted).ok());
        answers.albums = Mutex::new(Albums { noted, ..Albums::default() });
        Some(Arc::new(answers))
    }

    /// What was kept at `address`, and how long ago.
    fn find(&self, address: &str) -> Option<(Vec<u8>, Duration)> {
        find(&self.folder, address, SystemTime::now())
    }

    /// The album at `address` out of the saved albums, where one of their pages younger than `lasts` has
    /// it with its songs. One that was taken out since is there too, and is the album it was. Reads the
    /// pages one after the other, up to the first that isn't there.
    fn saved(&self, address: &str, lasts: Duration) -> Option<Vec<u8>> {
        let (root, id) = address.split_once("/v1/albums/")?;
        if id.is_empty() || id.contains(['/', '?']) {
            return None;
        }
        let first = format!("{root}{ALBUMS}");
        let later = (1..).map(|page| format!("{first}&offset={}", page * 50));
        let pages = std::iter::once(first.clone()).chain(later).map_while(|page| self.find(&page));
        pages.filter(|(_, age)| *age < lasts).find_map(|(page, _)| album_in(&page, id))
    }

    fn put(&self, address: &str, answer: &[u8]) {
        let file = [address.as_bytes(), b"\n", answer].concat();
        self.put_file(address, move || file);
    }

    /// Puts what `file` gives there, address and all. It is asked as its turn to be written comes, so
    /// it can go by what is there until then.
    fn put_file(&self, address: &str, file: impl FnOnce() -> Vec<u8> + Send + 'static) {
        if self.closed.load(Ordering::Acquire) {
            return;
        }
        let (folder, name, swept, closed) = (self.folder.clone(), name(address), self.swept.clone(), self.closed.clone());
        self.vault.later(move || {
            // It was on its way when the folder was emptied.
            if closed.load(Ordering::Acquire) {
                return;
            }
            // One that can't be kept is asked for again. The one before it goes: a playlist's songs
            // would stay behind the version that is noted for them.
            if vault::stash(&folder, &name, &file()).is_err() {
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
            None => self.remove(&address),
        }
    }

    fn remove(&self, address: &str) {
        let path = self.folder.join(name(address));
        self.vault.later(move || _ = fs::remove_file(path));
    }

    fn albums(&self) -> MutexGuard<'_, Albums> {
        self.albums.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The first page of the saved albums has come. Those behind it are asked for after this, on
    /// the same thread or on others it starts.
    fn first_albums_came(&self, answer: &[u8]) {
        let first = digest(answer);
        let mut albums = self.albums();
        albums.same = first.is_some() && first == albums.noted;
        // Some of the later ones may come now and others fail, and then they belong to no first page,
        // also not to this one should it be the same again one day.
        if !albums.same && albums.noted.take().is_some() {
            self.remove(FIRST_ALBUMS);
        }
        albums.first = first;
    }

    /// All of the saved albums have come, and nothing was changed here since they were asked for:
    /// the later pages belong to the first.
    pub fn albums_are_whole(&self) {
        let mut albums = self.albums();
        if albums.first == albums.noted {
            return;
        }
        if let Some(first) = &albums.first {
            self.put(FIRST_ALBUMS, first.as_bytes());
        }
        albums.noted = albums.first.clone();
    }

    /// The saved albums are asked for to the last the next time, whatever their first page says:
    /// they are changed here, or the listener wants to see what changed elsewhere. True if the later
    /// pages were taken from here until now.
    pub fn doubt_albums(&self) -> bool {
        let before = std::mem::take(&mut *self.albums());
        if before.noted.is_some() {
            self.remove(FIRST_ALBUMS);
        }
        before.same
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

    /// The addresses of all songs of a playlist as they were kept, if those are of `version` and were
    /// read long enough after it was first met. That they are still its songs is for Spotify to say, by
    /// naming that version. Reads a file.
    pub fn songs(&self, playlist: &str, version: &str) -> Option<Vec<String>> {
        let (kept, _) = self.find(&songs_of(playlist)).filter(|(_, age)| *age < SONGS_LAST)?;
        let (of, known, songs): (String, u64, Vec<String>) = serde_json::from_slice(&kept).ok()?;
        (of == version && known >= SETTLED).then_some(songs)
    }

    /// Keeps them, with the version they are of. They were `asked` for at that moment, and for how long
    /// the version had been known here by then is kept too: what was known as those before them were
    /// read, and the time since. Those of a version that is new here are the first that is known of it.
    pub fn set_songs(&self, playlist: &str, version: &str, songs: &[String], asked: SystemTime) {
        let (folder, address) = (self.folder.clone(), songs_of(playlist));
        let (version, songs, place) = (version.to_owned(), songs.to_vec(), address.clone());
        self.put_file(&place, move || {
            // By a clock that was put back they were asked for before those there were written.
            let before = find(&folder, &address, asked).filter(|(_, since)| *since < Duration::MAX);
            let before = before.and_then(|(kept, since)| Some((version_in(&kept)?, since)));
            let known = match before {
                Some(((of, known), since)) if of == version => known.saturating_add(since.as_secs()),
                _ => 0,
            };
            let kept = serde_json::to_vec(&(version, known, songs)).unwrap_or_default();
            [address.as_bytes(), b"\n", &kept].concat()
        });
    }

    /// The playlist is of `version` now. Those of another are no longer its songs. That is looked up
    /// once all that was to be kept until now has been, so the songs of this one stay.
    pub fn forget_other_songs(&self, playlist: &str, version: &str) {
        let (folder, address, version) = (self.folder.clone(), songs_of(playlist), version.to_owned());
        self.vault.later(move || {
            let kept = find(&folder, &address, SystemTime::now()).and_then(|(kept, _)| version_in(&kept));
            if kept.is_none_or(|(of, _)| of != version) {
                let _ = fs::remove_file(folder.join(name(&address)));
            }
        });
    }

    /// The playlist is changed from here. Spotify may go on naming the version before for a moment.
    pub fn forget_songs(&self, playlist: &str) {
        self.remove(&songs_of(playlist));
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
        // Those behind an unchanged first page are as they were, but for as many added as taken out
        // further down: that shows after a day at the latest.
        let unchanged = is_later_albums(address) && self.albums().same;
        let lasts = if unchanged { DAY } else { keeps(address).filter(|lasts| !lasts.is_zero())? };
        let own = self.find(address).filter(|(_, age)| *age < lasts).map(|(answer, _)| answer);
        own.or_else(|| self.saved(address, lasts))
    }

    fn keep(&self, address: &str, answer: Vec<u8>) {
        if is_first_albums(address) {
            self.first_albums_came(&answer);
        }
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

/// Nor this: which first page the later pages of the saved albums belong to.
const FIRST_ALBUMS: &str = "first page of the saved albums";

/// Nor is what this gives.
fn version_of(playlist: &str) -> String {
    format!("version of {playlist}")
}

/// Nor this. The first songs alone, with all that is said of them, are kept as Spotify's answer.
fn songs_of(playlist: &str) -> String {
    format!("songs of {playlist}")
}

/// For how long the songs of a playlist that hasn't changed are taken from here. They are what the
/// sheet goes by, and a mistake in them is not to stay for ever.
const SONGS_LAST: Duration = DAY.saturating_mul(14);

/// For how many seconds a version must have been known here as its songs were asked for. Spotify could
/// name a new one while it still hands out the songs of the one before, and that mistake would stay.
const SETTLED: u64 = 10 * 60;

/// Which version the songs kept of a playlist are of, and for how many seconds it had been known here as
/// they were asked for.
fn version_in(kept: &[u8]) -> Option<(String, u64)> {
    let (version, known, _): (String, u64, IgnoredAny) = serde_json::from_slice(kept).ok()?;
    Some((version, known))
}

/// What was kept in `folder` at `address`, and how long before `at`.
fn find(folder: &Path, address: &str, at: SystemTime) -> Option<(Vec<u8>, Duration)> {
    let path = folder.join(name(address));
    let mut kept = fs::read(&path).ok()?;
    // Two addresses could have one name, and another program could have been in the folder.
    let head = address.len() + 1;
    if kept.get(..head)? != [address.as_bytes(), b"\n"].concat() {
        return None;
    }
    let written = fs::metadata(&path).ok()?.modified().ok()?;
    // One from the future is of a clock that was wrong, and counts as old.
    let age = at.duration_since(written).unwrap_or(Duration::MAX);
    kept.drain(..head);
    Some((kept, age))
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

    #[test]
    fn the_later_saved_albums_are_as_good_as_new_behind_the_first_page_they_came_with() {
        let folder = Folder::new("albums");
        let (first, later) = (spotify("me/albums?limit=50"), spotify("me/albums?limit=50&offset=50"));
        let page = |total: &str, id: &str, added: &str| {
            let saved = format!(r#"{{"added_at":"{added}","album":{{"id":"{id}","name":"n"}}}}"#);
            format!(r#"{{{total}"items":[null,{saved}]}}"#).into_bytes()
        };
        let known = page(r#""total":60,"#, "a", "2026");
        let answers = folder.answers();
        answers.keep(&first, known.clone());
        answers.keep(&later, b"{}".to_vec());
        answers.albums_are_whole();
        assert!(answers.good(&later).is_none(), "nobody has said yet that they are");
        answers.vault.flush();
        let others = [
            page(r#""total":61,"#, "a", "2026"),
            page(r#""total":60,"#, "b", "2026"),
            page(r#""total":60,"#, "a", "2025"),
            page("", "a", "2026"),
        ];
        for (first_page, good) in [(&known, true)].into_iter().chain(others.iter().map(|other| (other, false))) {
            // Each in a run of its own, and none of them written to the disk.
            let answers = folder.answers();
            assert!(answers.good(&later).is_none(), "the first page hasn't come");
            answers.first_albums_came(first_page);
            assert_eq!(answers.good(&later).is_some(), good, "{}", String::from_utf8_lossy(first_page));
            assert!(answers.good(&first).is_none() && answers.good(&spotify("me/playlists?limit=50&offset=50")).is_none());
            answers.doubt_albums();
            assert!(answers.good(&later).is_none());
            answers.vault.flush();
            // The note is gone from the disk with that.
            assert!(folder.answers().albums().noted.is_none());
            answers.first_albums_came(&known);
            answers.albums_are_whole();
            answers.vault.flush();
        }
        // Without their number one first page can't be told from another.
        let answers = folder.answers();
        for _ in 0..2 {
            answers.first_albums_came(&others[3]);
            answers.albums_are_whole();
            assert!(answers.good(&later).is_none());
        }
    }

    #[test]
    fn a_saved_albums_songs_are_those_its_list_brought_along() {
        let folder = Folder::new("saved");
        let answers = folder.answers();
        let of = |id: &str, tracks: &str| format!(r#"{{"id":"{id}","name":"é","tracks":{tracks}}}"#);
        let whole = r#"{"items":[{"id":"s"}],"next":null,"total":1}"#;
        let list = |albums: &[String]| {
            let saved = |album: &String| format!(r#"{{"added_at":"2026","album":{album}}}"#);
            let saved: Vec<String> = albums.iter().map(saved).collect();
            format!(r#"{{"items":[null,{}],"total":60}}"#, saved.join(",")).into_bytes()
        };
        let (first, second) = (spotify("me/albums?limit=50"), spotify("me/albums?limit=50&offset=50"));
        let album = |id: &str| Some(String::from_utf8(answers.good(&spotify(&format!("albums/{id}")))?).unwrap());
        // The small question brings one along too, but is no page of the list.
        answers.keep(&spotify("me/albums?limit=1"), list(&[of("small", whole)]));
        // Its songs have the name that is looked for, and it is another album.
        let other = r#"{"items":[{"id":"song"}],"next":null,"total":1}"#;
        let long = r#"{"items":[{"id":"s"}],"next":"further","total":2}"#;
        answers.keep(&first, list(&[of("a", whole), of("b", other), of("long", long)]));
        let short = [
            ("empty", r#"{"items":[],"next":null,"total":0}"#),
            ("none", r#"{"next":null,"total":1}"#),
            ("null", "null"),
            ("cut", r#"{"items":[{"id":"s"}],"next":null,"total":2}"#),
            ("uncounted", r#"{"items":[{"id":"s"}],"next":null}"#),
        ];
        let mut on_second: Vec<String> = short.iter().map(|(id, tracks)| of(id, tracks)).collect();
        on_second.extend([r#"{"id":"bare"}"#.to_owned(), of("second", whole)]);
        answers.keep(&second, list(&on_second));
        answers.vault.flush();
        assert_eq!(album("a"), Some(of("a", whole)));
        assert_eq!((album("long"), album("second")), (Some(of("long", long)), Some(of("second", whole))));
        for id in ["small", "song", "bare", "nowhere", "", "a/tracks?limit=50&offset=50", "a?market=SE"] {
            assert!(album(id).is_none(), "{id}");
        }
        for (id, _) in short {
            assert!(album(id).is_none(), "{id}");
        }
        // It is no file of its own, and what was last said at its address is still nothing.
        assert!(answers.last(ALBUM).is_none());
        // One that is there comes first, for as long as it is good.
        answers.keep(ALBUM, b"{}".to_vec());
        answers.vault.flush();
        assert_eq!(album("a").as_deref(), Some("{}"));
        date(&answers, ALBUM, 14 * DAY);
        assert_eq!(album("a"), Some(of("a", whole)));
        // An old page is passed over, and those behind it are looked at.
        date(&answers, &first, 14 * DAY);
        assert!(album("a").is_none() && album("second").is_some());
        date(&answers, &first, 13 * DAY);
        assert!(album("a").is_some());
        // Behind one that is missing nothing is.
        fs::remove_file(answers.folder.join(name(&first))).unwrap();
        assert!(album("second").is_none());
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
    fn all_songs_of_a_playlist_are_there_for_the_version_they_are_of_and_for_two_weeks() {
        let folder = Folder::new("songs");
        let answers = folder.answers();
        let songs = ["spotify:track:a".to_owned(), "spotify:local:b::c:1".into()];
        for asked in [SystemTime::now(), SystemTime::now() + HOUR] {
            answers.set_songs("p", "one", &songs, asked);
            answers.set_songs("empty", "one", &[], asked);
        }
        answers.vault.flush();
        let answers = folder.answers();
        assert_eq!(answers.songs("p", "one").as_deref(), Some(&songs[..]));
        assert_eq!(answers.songs("empty", "one"), Some(Vec::new()));
        assert!([("p", "two"), ("p", ""), ("q", "one")].iter().all(|(list, version)| answers.songs(list, version).is_none()));
        date(&answers, &songs_of("p"), 13 * DAY);
        assert!(answers.songs("p", "one").is_some());
        date(&answers, &songs_of("p"), 14 * DAY);
        assert!(answers.songs("p", "one").is_none());
        // The new version's are written and the old one's forgotten in the order that was asked for.
        answers.set_songs("p", "two", &songs, SystemTime::now());
        answers.set_songs("p", "two", &songs, SystemTime::now() + HOUR);
        answers.forget_other_songs("p", "two");
        answers.vault.flush();
        assert!(answers.songs("p", "two").is_some());
        answers.forget_other_songs("p", "three");
        answers.forget_songs("empty");
        answers.vault.flush();
        assert!(answers.songs("p", "two").is_none());
        assert!(answers.songs("empty", "one").is_none());
    }

    #[test]
    fn songs_of_a_playlist_count_once_they_were_asked_for_ten_minutes_after_their_version_was_met() {
        let folder = Folder::new("settled");
        let answers = folder.answers();
        // The minutes that have passed since the songs before were kept, and those that these took to come.
        let read = |version: &str, since: u64, took: u64| {
            answers.vault.flush();
            if answers.find(&songs_of("p")).is_some() {
                date(&answers, &songs_of("p"), Duration::from_secs(since * 60));
            }
            answers.set_songs("p", version, &[], SystemTime::now() - Duration::from_secs(took * 60));
            answers.vault.flush();
            answers.songs("p", version).is_some()
        };
        assert!(!read("one", 0, 0));
        assert!(!read("one", 9, 0));
        assert!(read("one", 2, 0), "nine minutes were known already");
        assert!(read("one", 0, 0) && read("one", 20 * 24 * 60, 0), "it stays known");
        assert!(!read("two", 60, 0), "another version is new here");
        assert!(!read("two", 60, 55), "they began to come after five minutes");
        assert!(read("two", 6, 0));
        // They were asked for before those there were written: the clock was put back.
        assert!(!read("two", 5, 10));
        assert!(!read("two", 9, 0));
        assert!(read("two", 2, 0));
        // Kept by a clock that ran ahead, they neither count nor help those that come after them.
        let path = folder.answers().folder.join(name(&songs_of("p")));
        let ahead = SystemTime::now() + HOUR;
        File::options().write(true).open(path).unwrap().set_modified(ahead).unwrap();
        assert!(answers.songs("p", "two").is_none());
        answers.set_songs("p", "two", &[], SystemTime::now());
        answers.vault.flush();
        assert!(answers.songs("p", "two").is_none());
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
