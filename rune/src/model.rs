//! What the views show, as plain data. Nothing here knows a service, a network
//! client or a Rune element: a backend fills these in and the views read them.

use rune::Pixels;
use serde::{Deserialize, Serialize};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// A picture's identity: what the artwork store is asked for. It is the backend's
/// to choose and nothing here reads into it; two rows that show one cover must get
/// the same one, so they share a decode.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub struct ArtId(pub Arc<str>);

impl From<&str> for ArtId {
    fn from(id: &str) -> ArtId {
        ArtId(id.into())
    }
}

impl From<String> for ArtId {
    fn from(id: String) -> ArtId {
        ArtId(id.into())
    }
}

impl From<ArtId> for String {
    fn from(id: ArtId) -> String {
        id.0.as_ref().to_owned()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtistRef {
    pub name: String,
    /// None for a name with no page to open (a local file, a YouTube upload).
    pub uri: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlbumRef {
    pub name: String,
    pub uri: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub uri: String,
    pub name: String,
    pub artists: Vec<ArtistRef>,
    pub album: Option<AlbumRef>,
    /// 0 when the service gave no length; nothing may divide by it.
    pub duration_ms: f64,
    pub explicit: bool,
    pub art: Option<ArtId>,
    /// False for a song the listener's market or account can't play: shown, greyed, not started.
    pub playable: bool,
}

impl Track {
    pub fn artist_line(&self) -> String {
        self.artists.iter().map(|artist| artist.name.as_str()).collect::<Vec<_>>().join(", ")
    }
}

/// Which Connect panel is open. Queue and Devices share one popover.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectSection {
    Queue,
    Devices,
}

/// A Spotify Connect device. `id` is what a transfer names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub id: String,
    pub name: String,
    /// Spotify's word for the kind: computer, smartphone, speaker, and the rest.
    pub kind: String,
    pub active: bool,
    /// A restricted device is shown and cannot be chosen.
    pub restricted: bool,
}

/// Queue and Devices, as the last answer described them. The open panel is the
/// toolbar's, not this: a view must not decide that a fetch worked.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Connect {
    pub available: bool,
    pub remote: bool,
    pub revision: u64,
    /// False until the listener has granted the playback scopes.
    pub permitted: bool,
    pub loading: bool,
    /// Why there is no list, or why nothing came of the last press in the one there is.
    pub error: Option<String>,
    /// The song the queue reports as on, which can differ from the player bar
    /// until the two have agreed.
    pub current: Option<Track>,
    /// Upcoming songs, Spotify's order, at most 100. The same song can be here
    /// twice; a row's identity is its position, not its URI.
    pub queue: Vec<Track>,
    pub devices: Vec<Device>,
    /// The device a transfer was asked for, until the list confirms it.
    pub transferring: Option<String>,
    /// The one that music goes to while none is active, if it is known.
    pub chosen: Option<String>,
    /// Something is to be played, and which device it is for has to be chosen first.
    pub choosing: bool,
}

impl Connect {
    pub fn can_transfer(&self, device: &Device) -> bool {
        self.permitted && !self.loading && self.transferring.is_none()
            && !device.id.is_empty() && !device.restricted && !device.active
    }
}

/// Something typed that no log may show.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(pub String);

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(…)")
    }
}

/// How far playback on this computer has come.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Stage {
    /// This window can't play by itself; nothing offers to.
    #[default]
    Unsupported,
    /// Not asked to. Another device plays and this window steers it.
    Off,
    /// Soloist is being downloaded, started or connected.
    Starting,
    /// There is none to start, and why it couldn't be had.
    NoEngine(String),
    /// The listener's key for it isn't there.
    NoKey,
    /// It runs and waits to be picked, under this name, in a Spotify app's Devices menu.
    Pairing(String),
    Ready,
    Failed(String),
}

/// Playback on this computer, by Spotify's Soloist, which Tint runs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Engine {
    pub stage: Stage,
    /// A key is kept, whether or not it has been tried.
    pub has_key: bool,
    /// The version of the newest Soloist here. None before the first was downloaded.
    pub found: Option<String>,
    /// One is on its way here from Spotify.
    pub fetching: bool,
    /// What plays can be sent through the equalizer here.
    pub equalizer: bool,
    pub shaping: Shaping,
    /// Something has played here for a while and Tint has heard none of it, so
    /// nothing moves with the music. Its owner hasn't let it, most likely.
    pub unheard: bool,
    /// What everything is heard from here, by the name the system shows: speakers, or
    /// somebody's headphones. None until it was looked for.
    pub output: Option<String>,
}

/// Whether the equalizer shapes the sound, or only means to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shaping {
    /// It is off, or nothing plays here.
    #[default]
    Idle,
    /// Tint hasn't heard the player yet, so it can't take its sound over:
    /// nothing plays, or the system's permission is missing.
    Waiting,
    On,
}

/// The Spotify developer app a sign-in goes through.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeveloperApp {
    /// Its Client ID, which is public. None when there is no app to use yet.
    pub id: Option<String>,
    /// This copy of Tint came with an app of its own.
    pub built_in: bool,
    /// The address the app must allow Spotify to send the listener back to.
    pub redirect: String,
}

/// A page outside Tint. The host knows the addresses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    /// Where a developer app is made.
    NewApp,
    /// Where a key for Soloist is.
    SoloistKey,
    AboutSoloist,
    AboutLyrics,
    /// Whose the equalizer is.
    AboutEqualizer,
    /// Where the Mac's owner says which apps may hear what it plays.
    Hearing,
}

/// Data a page waits for. A page draws all four: a view that only handles
/// `Ready` shows an empty page for an error and for a slow network alike.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Loadable<T> {
    /// Not asked for yet.
    #[default]
    Idle,
    Loading,
    Ready(T),
    Failed(String),
}

impl<T> Loadable<T> {
    pub fn ready(&self) -> Option<&T> {
        match self {
            Loadable::Ready(value) => Some(value),
            _ => None,
        }
    }
}

/// Something to open: a playlist, an album or an artist, as a tile or a shelf card.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Card {
    pub uri: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub art: Option<ArtId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShelfKind {
    /// Round portraits with the name centred under them.
    Artists,
    /// Square covers with a title and a line under it.
    Covers,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Shelf {
    /// Also the shelf's identity on its page, so it must be unique there.
    pub title: String,
    pub kind: ShelfKind,
    pub cards: Vec<Card>,
    /// Where "Show all" goes, when the shelf is the start of a longer list.
    pub more: Option<crate::navigation::Route>,
}

/// A song from the listening history, and the playlist or album it was played in.
#[derive(Clone, Debug, PartialEq)]
pub struct Recent {
    pub track: Track,
    pub context: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Home {
    /// Places to jump back into, shown as tiles under the greeting.
    pub shortcuts: Vec<Card>,
    pub recent: Vec<Recent>,
    pub shelves: Vec<Shelf>,
    /// Why the account's own isn't here, in the service's words. The songs are then
    /// those this computer remembers playing.
    pub note: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CollectionKind {
    Playlist,
    Album,
    Songs,
    Artist,
}

/// One row of a playlist or album. A playlist may hold the same song twice, so a
/// row is known by its place in the list, never by the song's URI alone.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// This row's own identity inside its collection, the same after the list is
    /// sorted, filtered or edited. Two rows of one song have different ids.
    pub id: u64,
    pub track: Track,
    /// When it was put in the list, in seconds since 1970, where the service says.
    pub added: Option<i64>,
    /// Its number on its album.
    pub number: Option<u32>,
}

impl Entry {
    /// A row nothing more is known of than its song.
    pub fn new(id: u64, track: Track) -> Entry {
        Entry { id, track, added: None, number: None }
    }
}

/// What kind of thing an artist put out, as the service sorts them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ReleaseKind {
    Album,
    /// A single or an EP. The service tells no difference.
    Single,
    Compilation,
}

impl ReleaseKind {
    pub const ALL: [ReleaseKind; 3] = [ReleaseKind::Album, ReleaseKind::Single, ReleaseKind::Compilation];

    /// What one with this many songs is called. The service has no word for an EP and calls it a
    /// single; four songs is where its own app begins to say otherwise.
    pub fn noun(self, songs: usize) -> &'static str {
        match self {
            ReleaseKind::Album => "Album",
            ReleaseKind::Single if songs >= 4 => "EP",
            ReleaseKind::Single => "Single",
            ReleaseKind::Compilation => "Compilation",
        }
    }
}

/// One thing an artist put out.
#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    /// Its second line is who made it.
    pub card: Card,
    pub kind: ReleaseKind,
    /// `2019`, `2019-05` or `2019-05-31`, as precisely as the service knows it. A later day is a
    /// greater text, and a day is greater than the year it is in.
    pub date: String,
    /// How many songs are on it.
    pub songs: usize,
}

impl Release {
    pub fn year(&self) -> &str {
        self.date.split('-').next().unwrap_or_default()
    }

    pub fn noun(&self) -> &'static str {
        self.kind.noun(self.songs)
    }
}

/// One kind of an artist's releases as far as it has loaded, in the service's order: the newest first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Releases {
    pub items: Vec<Release>,
    /// How many the service says there are.
    pub total: usize,
    /// Some of them haven't loaded yet.
    pub more: bool,
    /// The next of them are on their way.
    pub loading: bool,
    /// Why the next of them couldn't be had.
    pub note: Option<String>,
    /// All of them were wanted, and so many have come that the rest waits to be asked for again.
    pub held: bool,
}

/// Everything an artist put out. Each kind loads by itself: asked for together, the service lists
/// every album before the first single.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Discography {
    /// By `ReleaseKind`.
    pub kinds: [Releases; ReleaseKind::ALL.len()],
    /// What the artist is best known for, the newest of all in front.
    pub popular: Vec<Release>,
    /// Another number whenever the releases are others than they were.
    pub revision: u64,
}

impl Discography {
    pub fn of(&self, kind: ReleaseKind) -> &Releases {
        &self.kinds[kind as usize]
    }

    /// The releases of one kind, or of every kind, the newest first: where each is in its own kind.
    ///
    /// The kinds are merged as far as anyone knows what comes next. One that has run out with more
    /// to come ends the list, and is named: its next one may be newer than anything the others have
    /// left. So what is listed stays where it is when more has loaded, which goes after it.
    pub fn listed(&self, kind: Option<ReleaseKind>) -> (Vec<(ReleaseKind, usize)>, Option<ReleaseKind>) {
        let kinds = ReleaseKind::ALL.into_iter().filter(|each| kind.is_none_or(|kind| kind == *each));
        let mut at = [0; ReleaseKind::ALL.len()];
        let mut listed = Vec::new();
        loop {
            let mut next: Option<(ReleaseKind, &Release)> = None;
            for kind in kinds.clone() {
                match self.of(kind).items.get(at[kind as usize]) {
                    // Of the same day, the album comes before its single.
                    Some(release) if next.is_none_or(|(_, first)| release.date > first.date) => next = Some((kind, release)),
                    Some(_) => {}
                    None if self.of(kind).more => return (listed, Some(kind)),
                    None => {}
                }
            }
            let Some((kind, _)) = next else { return (listed, None) };
            listed.push((kind, at[kind as usize]));
            at[kind as usize] += 1;
        }
    }

    pub fn get(&self, (kind, place): (ReleaseKind, usize)) -> Option<&Release> {
        self.of(kind).items.get(place)
    }

    /// Every release that is here, in no order.
    pub fn all(&self) -> impl Iterator<Item = &Release> {
        self.kinds.iter().flat_map(|releases| &releases.items).chain(&self.popular)
    }

    /// The newest of all. None while there is a kind of which the newest isn't known.
    pub fn latest(&self) -> Option<&Release> {
        let known = self.kinds.iter().all(|releases| !releases.items.is_empty() || !releases.more);
        let first = self.kinds.iter().filter(|_| known).filter_map(|releases| releases.items.first());
        first.reduce(|newest, release| if release.date > newest.date { release } else { newest })
    }

    /// Nothing was ever put out, or nothing is known of it.
    pub fn is_empty(&self) -> bool {
        self.kinds.iter().all(|releases| releases.items.is_empty() && !releases.more)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Collection {
    pub uri: String,
    pub kind: CollectionKind,
    pub title: String,
    /// The owner of a playlist. An album's artists are `artists`.
    pub byline: String,
    /// Who made an album, each a page to open.
    pub artists: Vec<ArtistRef>,
    /// What its maker wrote about it.
    pub about: String,
    /// The year an album came out.
    pub year: Option<String>,
    /// What kind of release an album is.
    pub release: ReleaseKind,
    /// What an artist plays.
    pub genres: Vec<String>,
    pub art: Option<ArtId>,
    pub entries: Vec<Entry>,
    /// Another number whenever `entries` are others than they were: what is
    /// worked out from them is kept by it.
    pub revision: u64,
    /// How many songs there are, where the service says so before they have loaded.
    pub total: Option<usize>,
    /// Some of its songs haven't loaded yet.
    pub more: bool,
    /// The next of them are on their way.
    pub loading: bool,
    /// The listener may take songs out, put songs in and move them.
    pub editable: bool,
    pub owned: bool,
    /// What an artist put out.
    pub releases: Discography,
    /// Something the page has to say about its list: that the service won't
    /// list these songs, or that the rest couldn't be loaded.
    pub note: Option<String>,
}

impl Collection {
    /// A page with nothing on it yet but its name.
    pub fn new(uri: impl Into<String>, kind: CollectionKind, title: impl Into<String>) -> Collection {
        Collection {
            uri: uri.into(),
            kind,
            title: title.into(),
            byline: String::new(),
            artists: Vec::new(),
            about: String::new(),
            year: None,
            release: ReleaseKind::Album,
            genres: Vec::new(),
            art: None,
            entries: Vec::new(),
            revision: 0,
            total: None,
            more: false,
            loading: false,
            editable: false,
            owned: false,
            releases: Discography::default(),
            note: None,
        }
    }

    pub fn total_ms(&self) -> f64 {
        self.entries.iter().map(|entry| entry.track.duration_ms).sum()
    }

    /// How many songs it has, as far as anyone knows.
    pub fn count(&self) -> usize {
        self.total.unwrap_or_default().max(self.entries.len())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    pub name: String,
    pub art: Option<ArtId>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Account {
    SignedOut(Option<String>),
    /// The sign-in this computer remembers is being picked up.
    Restoring,
    Authorizing,
    Connected,
}

/// What the library pages read. Collections are kept by URI so going back to a
/// page shows what was loaded, and a reply for a page left behind still lands.
#[derive(Default)]
pub struct Library {
    pub account: Option<Account>,
    pub albums: Loadable<Vec<Card>>,
    /// Everybody the listener follows, by name. Asked for once their page is opened.
    pub artists: Loadable<Vec<Card>>,
    /// Whether the listener follows an artist, by address, for those anybody has asked about.
    pub following: HashMap<String, bool>,
    /// What waits for Spotify to be asked once more.
    pub consent: Option<Consent>,
    pub cover_edit: Option<CoverEdit>,
    pub uploaded: HashMap<String, ArtId>,
    pub profile: Option<Profile>,
    /// The sidebar's playlists.
    pub playlists: Loadable<Vec<Card>>,
    pub home: Loadable<Home>,
    pub collections: HashMap<String, Loadable<Collection>>,
    /// Those like an artist, by the artist's address: the shelf on their page, which nobody may be on.
    pub alike: HashMap<String, Loadable<Shelf>>,
    /// Artists left out of the top artists on Home.
    pub hidden: Vec<HiddenArtist>,
    /// The addresses of the playlists pinned to the sidebar, in its order.
    pub pinned: Vec<String>,
    /// The addresses of the playlists whose songs the listener may change.
    pub editable: Vec<String>,
    /// When playlists and saved albums were last played from, added to or saved.
    pub used: Used,
    /// What the open "Add to playlist" sheet lists.
    pub places: Places,
}

/// When each playlist and saved album was used last, by address, in seconds since 1970: played from, added to, or
/// saved. One that nobody has used since anyone counted isn't in it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Used {
    at: HashMap<String, i64>,
    last: Option<String>,
}

impl Used {
    pub fn at(&self, uri: &str) -> Option<i64> {
        self.at.get(uri).copied()
    }

    /// The one used last of all.
    pub fn last(&self) -> Option<&str> {
        self.last.as_deref()
    }
}

impl FromIterator<(String, i64)> for Used {
    fn from_iter<I: IntoIterator<Item = (String, i64)>>(uses: I) -> Used {
        let at: HashMap<String, i64> = uses.into_iter().collect();
        // By its address where two are of one second, or it would be another each time.
        let last = at.iter().max_by_key(|(uri, at)| (**at, *uri)).map(|(uri, _)| uri.clone());
        Used { at, last }
    }
}

/// An artist to follow, or not to, that Spotify hasn't let Tint change yet: a sign-in from before
/// Tint could do it doesn't allow it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Consent {
    /// The artist's address.
    pub artist: String,
    pub followed: bool,
    /// Spotify is asking, in the browser.
    pub asking: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CoverStage {
    Reading,
    Ready,
    Asking,
    Saving,
}

pub struct CoverEdit {
    pub playlist: String,
    pub image: Option<Pixels>,
    pub crop: Crop,
    pub stage: CoverStage,
    pub needs_permission: bool,
    pub error: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crop {
    pub x: f32,
    pub y: f32,
    pub zoom: f32,
}

impl Default for Crop {
    fn default() -> Self {
        Self { x: 0.5, y: 0.5, zoom: 1.0 }
    }
}

impl Crop {
    pub fn frame(self, (width, height): (u32, u32), side: f32) -> [f32; 4] {
        let scale = side * self.zoom.clamp(1.0, 3.0) / width.min(height).max(1) as f32;
        let (wide, tall) = (width as f32 * scale, height as f32 * scale);
        [(side - wide) * self.x.clamp(0.0, 1.0), (side - tall) * self.y.clamp(0.0, 1.0), wide, tall]
    }
}

/// Where one song is kept, and where it could be.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Places {
    /// The song all of this is about.
    pub song: String,
    /// Liked Songs, then the playlists the listener may change, the one used last first.
    pub list: Vec<Place>,
    /// A playlist for the song is being made.
    pub making: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    /// `Library::SONGS` for Liked Songs.
    pub uri: String,
    pub title: String,
    pub art: Option<ArtId>,
    pub count: Option<u32>,
    /// Whether the song is there. None while its songs are being read.
    pub holds: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HiddenArtist {
    pub uri: String,
    pub name: String,
}

impl Library {
    pub const SONGS: &'static str = "spotify:collection:tracks";

    /// The page behind the address Spotify says something plays from. It has Liked Songs at one of its own, with
    /// whose they are in it.
    pub fn named(uri: &str) -> &str {
        if uri.starts_with("spotify:user:") && uri.ends_with(":collection") { Library::SONGS } else { uri }
    }

    pub fn collection(&self, uri: &str) -> &Loadable<Collection> {
        const IDLE: &Loadable<Collection> = &Loadable::Idle;
        self.collections.get(uri).unwrap_or(IDLE)
    }
}

/// Where a song is kept, as far as anyone knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kept {
    Nowhere,
    /// In Liked Songs, whatever playlist it is in besides.
    Liked,
    /// In a playlist of the listener's, and not in Liked Songs.
    Playlist,
}

/// What is known of the songs that are on screen. A view asks with `get`; a miss
/// is noted, so that the backend can ask the service about a screenful at once
/// and `set` the answers later. A view never waits.
#[derive(Default)]
pub struct Saved {
    songs: HashMap<String, Kept>,
    wanted: RefCell<Vec<String>>,
    /// The songs a view has drawn without an answer, until there is one.
    lacking: RefCell<HashSet<String>>,
    /// See `Artwork::waker`.
    waker: Option<rune::Waker>,
}

impl Saved {
    pub fn get(&self, song: &str) -> Option<Kept> {
        let known = self.songs.get(song).copied();
        if known.is_none() {
            self.want(song);
            let mut lacking = self.lacking.borrow_mut();
            if !lacking.contains(song) {
                lacking.insert(song.to_owned());
            }
        }
        known
    }

    /// Asks about a song that is about to come into sight. The answer is there by then, and
    /// is no news to a view.
    pub fn ready(&self, song: &str) {
        if !self.songs.contains_key(song) {
            self.want(song);
        }
    }

    fn want(&self, song: &str) {
        let mut wanted = self.wanted.borrow_mut();
        if let Some(wake) = self.waker.as_ref().filter(|_| wanted.is_empty()) {
            wake();
        }
        if !wanted.iter().any(|asked| asked == song) {
            wanted.push(song.to_owned());
        }
    }

    /// The songs views asked about since the last call and got no answer for.
    pub fn take_wanted(&mut self) -> Vec<String> {
        std::mem::take(self.wanted.get_mut())
    }

    /// True when a view has drawn the song without that, or with something else.
    pub fn set(&mut self, song: &str, kept: Kept) -> bool {
        match self.songs.get_mut(song) {
            Some(known) => std::mem::replace(known, kept) != kept,
            None => {
                self.songs.insert(song.to_owned(), kept);
                self.lacking.get_mut().remove(song)
            }
        }
    }

    /// The answer there was doesn't hold any more, and there is no other: whoever
    /// shows the song asks again. True when there was one.
    pub fn forget(&mut self, song: &str) -> bool {
        self.songs.remove(song).is_some()
    }

    /// Asks `kept` again about every song there is an answer for, which it is told.
    /// True when one changed. A song it has no answer for any more is forgotten.
    pub fn review(&mut self, kept: impl Fn(&str, Kept) -> Option<Kept>) -> bool {
        let mut changed = false;
        self.songs.retain(|song, known| {
            let now = kept(song, *known);
            changed |= now != Some(*known);
            *known = now.unwrap_or(*known);
            now.is_some()
        });
        changed
    }

    /// Forgets everything, for another account.
    pub fn clear(&mut self) {
        self.songs.clear();
        self.wanted.get_mut().clear();
        self.lacking.get_mut().clear();
    }

    pub fn set_waker(&mut self, waker: rune::Waker) {
        self.waker = Some(waker);
    }
}

/// One line of synced lyrics and when it starts.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub at_ms: f64,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Lyrics {
    /// No song, or not asked for yet.
    #[default]
    None,
    Loading,
    /// Timed lines in order of `at_ms`.
    Synced(Vec<Line>),
    /// Words with no times: shown, not followed.
    Plain(Vec<String>),
    Instrumental,
    /// The service has none for this song.
    Missing,
    Failed(String),
}

impl Lyrics {
    /// The line being sung at `position_ms`: the last one that has started.
    pub fn active(&self, position_ms: f64) -> Option<usize> {
        let Lyrics::Synced(lines) = self else { return None };
        lines.partition_point(|line| line.at_ms <= position_ms).checked_sub(1)
    }
}

/// What a cover's colours come to (`CoverPalette` on the Mac), as 0xRRGGBB.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Palette {
    /// What the window's background is mixed from, in no order.
    pub colors: [u32; 4],
    /// The colour that leads, light enough to read on the dark glass.
    pub accent: u32,
    /// The cover has no colour of its own: black, white, grey.
    pub neutral: bool,
}

/// Decoded covers, by what they show. A view asks with `get`; a miss is noted so
/// the backend can fetch and decode it off the main thread and `insert` it later.
/// Nothing is decoded here, and a view never waits.
#[derive(Default)]
pub struct Artwork {
    covers: HashMap<ArtId, Cover>,
    palettes: HashMap<ArtId, Palette>,
    wanted: RefCell<Vec<(ArtId, u32)>>,
    /// The covers of what is about to come into sight, asked for since the last `take_wanted`, and
    /// by the latest build before it. No view has a place for them yet.
    early: RefCell<Vec<(ArtId, u32)>>,
    placeless: Vec<ArtId>,
    /// The covers views had nothing to draw for since the last `take_wanted`, and the ones the
    /// latest build before it hadn't: whoever looks at the window sees those come.
    lacking: RefCell<Vec<ArtId>>,
    lacked: Vec<ArtId>,
    density: Cell<f32>,
    /// Goes up with every `take_wanted` that follows a view build: the age covers
    /// are compared by.
    round: Cell<u64>,
    /// A view asked for a cover since the last `take_wanted`.
    drawn: Cell<bool>,
    /// How many covers views have drawn so far.
    placed: Cell<u64>,
    /// Brings a poll after a view build that missed a cover. Without it a page
    /// that has just been drawn would wait for the next click to ask for its pictures.
    waker: Option<rune::Waker>,
}

struct Cover {
    pixels: Pixels,
    /// The side in pixels it was decoded for. A view that draws it larger asks again.
    side: u32,
    bytes: usize,
    /// See `Artwork::light`.
    light: f32,
    /// The round a view last drew it in.
    used: Cell<u64>,
    /// How that was, once one has.
    drawn: Cell<Option<Drawn>>,
    /// How it came, until it has been seen to come.
    came: RefCell<Option<Came>>,
}

#[derive(Clone, Copy)]
struct Drawn {
    round: u64,
    /// The largest side it had in that round, in pixels.
    pixels: u32,
    /// Which of the covers it was, counted from the program's start.
    place: u64,
}

/// A cover that has just come to a place somebody looks at.
struct Came {
    /// The smaller copy that stood in for it, or None for the quiet well.
    over: Option<Pixels>,
    /// A cover no view draws in this round has come to a page that was left meanwhile.
    round: u64,
    /// When it was first drawn, on the app clock.
    at: Option<f64>,
}

/// For how long a cover that comes is drawn over what stood in its place, in seconds: the fade, and
/// a little more for a first picture that comes late.
pub(crate) const ARRIVES: f64 = 0.3;

/// The brightest eighth of the middle half of a cover, which is what a wide band
/// of it shows. An average of the whole would call a cover dark that is white
/// just where the words lie.
fn light(pixels: &Pixels) -> f32 {
    /// Parts across and down, and the pixels read along each side of one: plenty
    /// for a mean, and the same few hundred whatever size the cover is.
    const PARTS: (usize, usize) = (4, 2);
    const READ: usize = 8;
    let brightest = pixels.with_rgba(|width, height, rgba| {
        let (width, height) = (width as usize, height as usize);
        let across = PARTS.0 * READ;
        let down = PARTS.1 * READ;
        let mut sums = [0.0f32; PARTS.0 * PARTS.1];
        for (row, column) in (0..down).flat_map(|row| (0..across).map(move |column| (row, column))) {
            let x = (column * 2 + 1) * width / (across * 2);
            let y = height / 4 + (row * 2 + 1) * height / (down * 4);
            let Some(pixel) = rgba.get((y * width + x) * 4..).and_then(|rest| rest.first_chunk::<3>()) else { continue };
            sums[row / READ * PARTS.0 + column / READ] += crate::fx::luma(pixel.map(f32::from));
        }
        sums.into_iter().fold(0.0f32, f32::max) / (READ * READ) as f32
    });
    // Pixels that can't be read are taken for white: the band is then as faint as it gets.
    brightest.unwrap_or(1.0)
}

impl Artwork {
    /// The cover for `id`, if it is decoded. `side` is how large it is drawn, in
    /// points; a miss asks for it at that size on this display, once per frame.
    /// A cover decoded for a smaller place is drawn meanwhile and asked for again.
    pub fn get(&self, id: &ArtId, side: f32) -> Option<&Pixels> {
        let pixels = (side * self.density.get().max(1.0)).ceil() as u32;
        self.drawn.set(true);
        let cover = self.covers.get(id);
        if let Some(cover) = cover {
            let round = self.round.get();
            cover.used.set(round);
            let again = cover.drawn.get().filter(|drawn| drawn.round == round);
            let first = || Drawn { round, pixels, place: self.placed.replace(self.placed.get() + 1) };
            cover.drawn.set(Some(again.map_or_else(first, |drawn| Drawn { pixels: drawn.pixels.max(pixels), ..drawn })));
        }
        if cover.is_none_or(|cover| cover.side < pixels) {
            self.want(id, pixels);
        }
        if cover.is_none() && !self.lacking.borrow().contains(id) {
            self.lacking.borrow_mut().push(id.clone());
        }
        cover.map(|cover| &cover.pixels)
    }

    /// Asks for a cover `side` points across that nothing waits for in its own place.
    pub(crate) fn ask(&self, id: &ArtId, side: f32) {
        let pixels = (side * self.density.get().max(1.0)).ceil() as u32;
        if self.covers.get(id).is_none_or(|cover| cover.side < pixels) {
            self.want(id, pixels);
        }
    }

    /// Has a cover `side` points across ready that is about to come into sight. One that is there
    /// when its place is first built costs no build of its own, and isn't seen to come.
    pub fn ready(&self, id: &ArtId, side: f32) {
        if !self.covers.contains_key(id) {
            self.note(&self.early, id, (side * self.density.get().max(1.0)).ceil() as u32);
        }
    }

    fn want(&self, id: &ArtId, pixels: u32) {
        self.note(&self.wanted, id, pixels);
    }

    fn note(&self, list: &RefCell<Vec<(ArtId, u32)>>, id: &ArtId, pixels: u32) {
        let mut list = list.borrow_mut();
        if let Some(wake) = self.waker.as_ref().filter(|_| list.is_empty()) {
            wake();
        }
        match list.iter_mut().find(|(known, _)| known == id) {
            Some((_, largest)) => *largest = (*largest).max(pixels),
            None => list.push((id.clone(), pixels)),
        }
    }

    /// What a cover that has just come is drawn over while it fades in: the smaller copy that stood
    /// in for it, or None for the well. No answer for one that has come in, or was there all along.
    pub(crate) fn under(&self, id: &ArtId, now: f64) -> Option<Option<Pixels>> {
        let mut came = self.covers.get(id)?.came.borrow_mut();
        let news = came.as_mut()?;
        let seen = *news.at.get_or_insert(if news.round == self.round.get() { now } else { f64::NEG_INFINITY });
        if now - seen < ARRIVES {
            return Some(news.over.clone());
        }
        *came = None;
        None
    }

    /// A cover that is right at any size it is drawn: nothing asks for it again.
    pub fn insert(&mut self, id: ArtId, pixels: Pixels) {
        self.insert_sized(id, pixels, u32::MAX);
    }

    /// A cover decoded for a place `side` pixels across. False when no view has a place for it
    /// yet, so that none has to be built for it.
    pub fn insert_sized(&mut self, id: ArtId, pixels: Pixels, side: u32) -> bool {
        let (width, height) = pixels.size();
        let bytes = width as usize * height as usize * 4;
        let light = light(&pixels);
        let round = self.round.get();
        // Into an empty place in sight, or over a copy that was plainly drawn larger than it is.
        let over = match self.covers.get(&id) {
            Some(small) => (small.used.get() + 1 >= round && small.side < side / 4 * 3).then(|| Some(small.pixels.clone())),
            None => (self.lacked.contains(&id) || self.lacking.get_mut().contains(&id)).then_some(None),
        };
        let news = over.is_some() || !self.placeless.contains(&id);
        let came = RefCell::new(over.map(|over| Came { over, round, at: None }));
        self.covers.insert(id, Cover { pixels, side, bytes, light, used: Cell::new(round), drawn: Cell::default(), came });
        news
    }

    /// The picture at `before` is another one now, `id`, as a playlist's is with other songs in it. It is
    /// drawn for that until the new one comes and fades in over it, where the place would be empty between them.
    pub fn stand_in(&mut self, before: &ArtId, id: &ArtId) {
        if self.covers.contains_key(id) {
            return;
        }
        let Some(Cover { pixels, bytes, light, used, .. }) = self.covers.get(before) else { return };
        // Of a side that is too small for any place, so the new one is asked for all the same.
        let cover = Cover { pixels: pixels.clone(), side: 0, bytes: *bytes, light: *light, used: used.clone(), drawn: Cell::default(), came: RefCell::default() };
        self.covers.insert(id.clone(), cover);
    }

    /// How bright the cover gets, 0 to 1: what white words over a soft copy of it
    /// have to stand out from. None while it is not decoded.
    pub fn light(&self, id: &ArtId) -> Option<f32> {
        self.covers.get(id).map(|cover| cover.light)
    }

    /// The side in pixels it is decoded for, if it is. Asks for nothing.
    pub fn side(&self, id: &ArtId) -> Option<u32> {
        self.covers.get(id).map(|cover| cover.side)
    }

    /// The covers the latest view build drew, the first of them first, each with the side in
    /// pixels it was drawn at.
    pub fn on_screen(&self) -> Vec<(ArtId, u32)> {
        // A build counts as a round of its own once a poll has come after it.
        let latest = if self.drawn.get() { Some(self.round.get()) } else { self.round.get().checked_sub(1) };
        let drawn = self.covers.iter().filter_map(|(id, cover)| Some((id, cover.drawn.get()?)));
        let mut drawn: Vec<_> = drawn.filter(|(_, drawn)| Some(drawn.round) == latest).collect();
        drawn.sort_unstable_by_key(|(_, drawn)| drawn.place);
        drawn.into_iter().map(|(id, drawn)| (id.clone(), drawn.pixels)).collect()
    }

    /// The cover as it was last decoded, however small, and how bright it gets. Asks for nothing.
    pub(crate) fn held(&self, id: &ArtId) -> Option<(&Pixels, f32)> {
        self.covers.get(id).map(|cover| (&cover.pixels, cover.light))
    }

    /// `held` for the cover `band::number` gives this number.
    pub(crate) fn numbered(&self, number: [f32; 2]) -> Option<(&Pixels, f32)> {
        let found = self.covers.iter().find(|(id, _)| crate::backdrop::band::number(id) == number);
        found.map(|(_, cover)| (&cover.pixels, cover.light))
    }

    /// Lets go of the covers no view has drawn for longest until what is kept
    /// fits `bytes`. The ones drawn in the latest round stay whatever they weigh:
    /// they are on screen.
    pub fn trim(&mut self, bytes: usize) {
        let mut held: usize = self.covers.values().map(|cover| cover.bytes).sum();
        if held <= bytes {
            return;
        }
        let latest = self.round.get();
        let mut resting: Vec<(u64, usize, ArtId)> = self
            .covers
            .iter()
            .filter(|(_, cover)| cover.used.get() + 1 < latest)
            .map(|(id, cover)| (cover.used.get(), cover.bytes, id.clone()))
            .collect();
        resting.sort_unstable_by_key(|(used, ..)| *used);
        for (_, weight, id) in resting {
            if held <= bytes {
                break;
            }
            self.covers.remove(&id);
            held -= weight;
        }
    }

    /// The cover's colours. The backend that decodes a cover sets them; until it
    /// has, the window keeps Tint's own.
    pub fn palette(&self, id: &ArtId) -> Option<&Palette> {
        self.palettes.get(id)
    }

    pub fn set_palette(&mut self, id: ArtId, palette: Palette) {
        self.palettes.insert(id, palette);
    }

    /// The covers views missed since the last call, each with the largest side in
    /// pixels it was wanted at. Those that are only about to be missed are the last of them.
    pub fn take_wanted(&mut self) -> Vec<(ArtId, u32)> {
        let mut wanted = std::mem::take(self.wanted.get_mut());
        let mut early = std::mem::take(self.early.get_mut());
        early.retain(|(id, _)| !wanted.iter().any(|(known, _)| known == id));
        // Polls outnumber view builds; only a build makes the covers it didn't draw older.
        if self.drawn.replace(false) {
            self.round.set(self.round.get() + 1);
            self.lacked = std::mem::take(self.lacking.get_mut());
            self.placeless = early.iter().map(|(id, _)| id.clone()).collect();
        }
        wanted.append(&mut early);
        wanted
    }

    /// How many view builds have asked for covers. A backend counts by it how
    /// long ago a cover it is still fetching was last wanted.
    pub fn builds(&self) -> u64 {
        self.round.get()
    }

    /// Lets go of every cover and colour, for another account. The display's
    /// density and the waker are the window's and stay.
    pub fn clear(&mut self) {
        self.covers.clear();
        self.palettes.clear();
        self.wanted.get_mut().clear();
        self.early.get_mut().clear();
        self.placeless.clear();
        self.lacking.get_mut().clear();
        self.lacked.clear();
    }

    /// Pixels per point of the display the window is on, noted at every view build.
    pub fn set_density(&self, density: f32) {
        self.density.set(density);
    }

    /// What a miss calls, so that a poll follows the view build it happened in.
    pub fn set_waker(&mut self, waker: rune::Waker) {
        self.waker = Some(waker);
    }
}

/// What to start, as a view asks for it.
#[derive(Clone, Debug, PartialEq)]
pub enum Play {
    /// A song inside the playlist, album or artist it was picked from, which goes
    /// on after it. `index` is the row in the list as the service keeps it, so the
    /// second copy of a song starts there; None starts at the song wherever it is.
    InContext { context: String, track: Track, index: Option<usize> },
    /// A song by itself, with nothing queued after it by Tint.
    Track(Track),
    /// The song at `at` of `songs`, then the ones after it: the list on `page` as the
    /// listener has put it in another order or searched it, which the service doesn't know.
    Among { page: String, songs: Vec<String>, at: usize, track: Track },
    /// A whole playlist or album from its first song, or shuffled.
    Context { uri: String, shuffled: bool },
}

impl Play {
    /// The song it starts with, where one was picked.
    pub fn song(&self) -> Option<&Track> {
        match self {
            Play::InContext { track, .. } | Play::Track(track) | Play::Among { track, .. } => Some(track),
            Play::Context { .. } => None,
        }
    }

    /// The page it is started from.
    pub fn page(&self) -> Option<&str> {
        match self {
            Play::InContext { context: page, .. } | Play::Context { uri: page, .. } | Play::Among { page, .. } => Some(page),
            Play::Track(_) => None,
        }
    }

    /// What it says of shuffle: a page's own Play and Shuffle do, and a song that is picked doesn't.
    pub fn shuffled(&self) -> Option<bool> {
        let Play::Context { shuffled, .. } = self else { return None };
        Some(*shuffled)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 40 by 40 cover that is white where `lit` says so and black elsewhere.
    fn cover(lit: impl Fn(usize, usize) -> bool) -> f32 {
        let rgba = (0..40 * 40).flat_map(|at| [if lit(at % 40, at / 40) { 255 } else { 0 }; 3].into_iter().chain([255])).collect();
        light(&Pixels::from_rgba(40, 40, rgba))
    }

    #[test]
    fn a_cover_is_as_bright_as_its_brightest_part_behind_the_words() {
        assert_eq!((cover(|_, _| false), cover(|_, _| true)), (0.0, 1.0));
        // One corner of the middle half is an eighth of what is looked at, and all that counts.
        assert_eq!(cover(|x, y| x < 10 && (10..20).contains(&y)), 1.0);
        // What the band leaves out doesn't.
        assert_eq!(cover(|_, y| !(10..30).contains(&y)), 0.0);
        // Half of every part is half as bright.
        assert!((cover(|x, _| x % 2 == 0) - 0.5).abs() < 0.13);
    }

    #[test]
    fn what_a_view_build_drew_is_told_in_its_order_and_as_large_as_it_was() {
        let mut art = Artwork::default();
        let of = |name: &str| ArtId::from(name);
        for name in ["row", "tile", "elsewhere", "never"] {
            art.insert_sized(of(name), Pixels::from_rgba(1, 1, vec![0; 4]), 400);
        }
        art.set_density(2.0);
        assert_eq!(art.on_screen(), []);
        art.get(&of("elsewhere"), 40.0);
        assert_eq!(art.on_screen(), [(of("elsewhere"), 80)]);
        art.take_wanted();
        assert_eq!(art.on_screen(), [(of("elsewhere"), 80)], "until there is another build");
        // One that isn't here has nothing to be drawn with.
        for (name, side) in [("tile", 40.0), ("missing", 40.0), ("row", 20.0), ("tile", 100.0), ("tile", 40.0)] {
            art.get(&of(name), side);
        }
        for _ in 0..3 {
            assert_eq!(art.on_screen(), [(of("tile"), 200), (of("row"), 40)]);
            art.take_wanted();
        }
    }

    /// Rows that scroll by are asked about together, once each.
    #[test]
    fn a_song_nobody_has_asked_about_is_noted_until_there_is_an_answer() {
        let mut saved = Saved::default();
        assert_eq!([saved.get("a"), saved.get("b"), saved.get("a")], [None; 3]);
        assert_eq!(saved.take_wanted(), ["a", "b"]);
        assert!(saved.set("a", Kept::Liked) && !saved.set("a", Kept::Liked));
        assert_eq!((saved.get("a"), saved.get("b")), (Some(Kept::Liked), None));
        assert_eq!(saved.take_wanted(), ["b"]);
        // The library changed: what it no longer has an answer for is asked about again.
        saved.set("b", Kept::Nowhere);
        assert!(!saved.review(|_, known| Some(known)));
        assert!(saved.review(|song, _| (song == "a").then_some(Kept::Playlist)));
        assert_eq!((saved.get("a"), saved.get("b")), (Some(Kept::Playlist), None));
    }

    /// What a list asks for ahead of itself is there when it gets to it.
    #[test]
    fn what_is_had_ready_is_news_to_no_view_unless_one_got_to_it_first() {
        let mut saved = Saved::default();
        saved.ready("next");
        saved.ready("late");
        assert!(saved.get("late").is_none());
        assert_eq!(saved.take_wanted(), ["next", "late"]);
        assert_eq!(["next", "late"].map(|song| saved.set(song, Kept::Liked)), [false, true]);
        saved.ready("next");
        assert_eq!((saved.get("next"), saved.take_wanted()), (Some(Kept::Liked), vec![]));
        assert!(saved.set("next", Kept::Nowhere), "it is another answer than was drawn");

        let (mut art, picture) = (Artwork::default(), Pixels::from_rgba(1, 1, vec![90; 4]));
        let of = |name: &str| ArtId::from(name);
        art.ready(&of("next"), 40.0);
        art.ready(&of("row"), 40.0);
        assert!(art.get(&of("row"), 40.0).is_none());
        assert_eq!(art.take_wanted(), [(of("row"), 40), (of("next"), 40)], "what is in sight first");
        assert_eq!(art.take_wanted(), [], "polls outnumber view builds");
        assert_eq!(["next", "row"].map(|name| art.insert_sized(of(name), picture.clone(), 40)), [false, true]);
        art.ready(&of("next"), 40.0);
        art.ready(&of("late"), 40.0);
        assert!(art.get(&of("next"), 40.0).is_some() && art.under(&of("next"), 1.0).is_none(), "it was there all along");
        assert_eq!(art.take_wanted(), [(of("late"), 40)]);
        assert!(art.get(&of("late"), 40.0).is_none());
        art.take_wanted();
        assert!(art.insert_sized(of("late"), picture, 40));
    }

    /// A cover comes as a host brings it: asked for after the view build that missed it, and put in
    /// at a later poll.
    #[test]
    fn a_cover_is_seen_to_come_where_it_was_missed_and_nowhere_else() {
        let (mut art, picture) = (Artwork::default(), |side: u32| Pixels::from_rgba(side, side, vec![90; (side * side * 4) as usize]));
        let of = |name: &str| ArtId::from(name);
        // Two builds want it: the second is what the window shows when it comes.
        for _ in 0..2 {
            assert!(art.get(&of("row"), 40.0).is_none());
            assert_eq!(art.take_wanted(), [(of("row"), 40)]);
        }
        art.insert_sized(of("row"), picture(40), 40);
        assert!(art.get(&of("row"), 40.0).is_some());
        assert!(matches!(art.under(&of("row"), 5.0), Some(None)), "over the well that was there");
        // It goes on coming in while the window is built for something else, and then it is in.
        art.take_wanted();
        assert!(art.get(&of("row"), 40.0).is_some() && art.under(&of("row"), 5.1).is_some());
        assert!(art.under(&of("row"), 5.1 + ARRIVES).is_none() && art.under(&of("row"), 5.1).is_none());

        // Drawn six times as large, it stands in for a sharper one.
        assert!(art.get(&of("row"), 240.0).is_some());
        assert_eq!(art.take_wanted(), [(of("row"), 240)]);
        art.insert_sized(of("row"), picture(240), 240);
        let under = art.get(&of("row"), 240.0).and_then(|_| art.under(&of("row"), 6.0)).flatten();
        assert_eq!(under.expect("the smaller copy").size(), (40, 40));

        // Another picture in its place has this one there until it comes.
        art.stand_in(&of("row"), &of("other"));
        assert_eq!(art.get(&of("other"), 40.0).expect("the one before").size(), (240, 240));
        assert_eq!(art.take_wanted(), [(of("other"), 40)]);
        assert!(art.insert_sized(of("other"), picture(40), 40));
        art.stand_in(&of("row"), &of("other"));
        assert_eq!(art.get(&of("other"), 40.0).expect("the new one").size(), (40, 40));
        assert_eq!(art.under(&of("other"), 6.5).flatten().expect("the one before").size(), (240, 240));
        art.stand_in(&of("nowhere"), &of("nothing"));
        assert!(art.held(&of("nothing")).is_none());
        art.take_wanted();

        // Nobody missed this one, nobody looks at the page that missed the next, and the playing
        // song's has the last one's in its place.
        art.insert(of("known"), picture(8));
        assert!(art.get(&of("left"), 40.0).is_none());
        art.take_wanted();
        assert!(art.get(&of("known"), 40.0).is_some());
        art.take_wanted();
        art.insert_sized(of("left"), picture(40), 40);
        art.ask(&of("next"), 40.0);
        assert_eq!(art.take_wanted(), [(of("next"), 40)]);
        art.insert_sized(of("next"), picture(40), 40);
        for name in ["known", "left", "next"] {
            assert!(art.get(&of(name), 40.0).is_some() && art.under(&of(name), 7.0).is_none(), "{name}");
        }
        // One that came to a page that was left is simply there when the page is opened again.
        assert!(art.get(&of("gone"), 40.0).is_none());
        art.take_wanted();
        art.insert_sized(of("gone"), picture(40), 40);
        assert!(art.get(&of("known"), 40.0).is_some());
        art.take_wanted();
        assert!(art.get(&of("gone"), 40.0).is_some() && art.under(&of("gone"), 8.0).is_none());
    }

    fn release(kind: ReleaseKind, date: &str) -> Release {
        let card = Card { uri: format!("spotify:album:{date}"), title: date.into(), subtitle: None, art: None };
        Release { card, kind, date: date.into(), songs: 1 }
    }

    fn put_out(kind: ReleaseKind, dates: &[&str], more: bool) -> Releases {
        Releases { items: dates.iter().map(|date| release(kind, date)).collect(), total: dates.len(), more, ..Releases::default() }
    }

    /// The dates of what is listed, and the kind that keeps the rest from being.
    fn dates(all: &Discography, kind: Option<ReleaseKind>) -> (Vec<&str>, Option<ReleaseKind>) {
        let (listed, waits) = all.listed(kind);
        (listed.into_iter().map(|place| all.get(place).unwrap().date.as_str()).collect(), waits)
    }

    #[test]
    fn albums_and_singles_are_listed_by_their_day_as_one() {
        use ReleaseKind::{Album, Compilation, Single};
        let all = Discography {
            // Known to the day, to the month and to the year.
            kinds: [put_out(Album, &["2026-03-01", "2024", "2019-05"], false), put_out(Single, &["2026-06-01", "2026-03-01", "2024-01-02"], false), put_out(Compilation, &["2020"], false)],
            ..Discography::default()
        };
        assert_eq!(dates(&all, None), (vec!["2026-06-01", "2026-03-01", "2026-03-01", "2024-01-02", "2024", "2020", "2019-05"], None));
        // The album and its single came out on one day: the album first.
        let places: Vec<_> = all.listed(None).0.into_iter().take(3).collect();
        assert_eq!(places, [(Single, 0), (Album, 0), (Single, 1)]);
        assert_eq!(dates(&all, Some(Album)), (vec!["2026-03-01", "2024", "2019-05"], None));
        assert_eq!(dates(&Discography::default(), None), (Vec::new(), None));
    }

    /// Thirty albums and ten of sixty singles are here. The eleventh single is newer than most of the albums.
    #[test]
    fn nothing_is_listed_that_something_still_to_come_may_go_before() {
        use ReleaseKind::{Album, Single};
        let mut all = Discography { kinds: [put_out(Album, &["2025", "2021", "2018", "2015"], false), put_out(Single, &["2026", "2023"], true), Releases::default()], ..Discography::default() };
        assert_eq!(dates(&all, None), (vec!["2026", "2025", "2023"], Some(Single)));
        // Albums alone have nothing to wait for.
        assert_eq!(dates(&all, Some(Album)), (vec!["2025", "2021", "2018", "2015"], None));
        assert_eq!(dates(&all, Some(Single)), (vec!["2026", "2023"], Some(Single)));

        // What comes goes after what was listed, and never in between.
        let before = all.listed(None).0;
        all.kinds[Single as usize].items.extend(["2020", "2017"].map(|date| release(Single, date)));
        assert_eq!(dates(&all, None), (vec!["2026", "2025", "2023", "2021", "2020", "2018", "2017"], Some(Single)));
        assert_eq!(all.listed(None).0[..before.len()], before[..]);
        all.kinds[Single as usize].more = false;
        assert_eq!(dates(&all, None).0.last(), Some(&"2015"));

        assert_eq!(all.latest().unwrap().date, "2026");

        // Nothing of a kind is here, and there is some: nobody knows what is first.
        all.kinds[Single as usize] = Releases { more: true, ..Releases::default() };
        assert_eq!(dates(&all, None), (Vec::new(), Some(Single)));
        assert_eq!(all.latest(), None);
        assert!(!all.is_empty() && Discography::default().is_empty());
    }

    #[test]
    fn a_release_is_called_what_it_is() {
        let called = |kind: ReleaseKind, songs| Release { songs, ..release(kind, "2019-05-31") }.noun();
        assert_eq!([1, 3, 4].map(|songs| called(ReleaseKind::Single, songs)), ["Single", "Single", "EP"]);
        assert_eq!([called(ReleaseKind::Album, 1), called(ReleaseKind::Compilation, 40)], ["Album", "Compilation"]);
        assert_eq!(["2019-05-31", "2019", ""].map(|date| release(ReleaseKind::Album, date).year().to_owned()), ["2019", "2019", ""]);
    }

    #[test]
    fn a_cover_smaller_than_what_is_read_of_it_is_read_all_the_same() {
        assert_eq!(light(&Pixels::from_rgba(1, 1, vec![255; 4])), 1.0);
    }
}
