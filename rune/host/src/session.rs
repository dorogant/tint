//! One signed-in account behind the window: its library and pages from Spotify's
//! Web API, and its playback, which is one of two things.
//!
//! Until the listener chooses this computer, Tint is a remote: a start, a pause
//! or a seek is a request to their own Spotify app or speaker, and what the bar
//! shows is what `GET me/player` last said, looked at every few seconds while
//! the window is in view. From then on Soloist plays here (`engine`), Tint's own
//! player keeps its state (`tint_ui::spotify`), and nothing is asked every few
//! seconds. Everything that waits runs on another thread and comes back through
//! `poll`.

mod ahead;
mod albums;
mod alike;
mod covers;
mod editing;
mod following;
mod mixing;
mod pages;
mod releases;

use crate::alike as alike_source;
use crate::artwork::Covers;
use crate::catalog;
use crate::connect::{self, Job, Panel, Reply, Worker};
use crate::engine::supply::{self, Supply};
use crate::engine::{self, Finder, Found, Missing, Process};
use crate::history::Keeper;
use crate::lyrics::{Source, Words};
use crate::remote::{Control, Remote, Snapshot};
use crate::search::Queries;
use crate::shelf::{Answers, Song};
use crate::updates::Problem;
use crate::vault::Vault;
use ahead::Ahead;
use albums::Albums;
pub use ahead::Queued;
use editing::{Edits, Made, unix_now};
pub use following::Followed;
use following::Following;
use mixing::{Mixing, part, whole};
use pages::{Known, Listed, Version};
use releases::{Front, Sight};
use rune::Waker;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};
use tint_artwork::Fetch;
use tint_player::PlayRequest;
use tint_ui::app::{Backend, Intent, State};
use tint_ui::model::{Account, Card, Connect, ConnectSection, Entry, Home, Library as Shown, Loadable, Lyrics, Play, Recent, ReleaseKind, Secret, Stage, Track};
use tint_ui::navigation::{Route, Service, Surface};
use tint_ui::player::{Clock, Notice, Origin};
use tint_ui::search::{History, Past};
use tint_ui::settings::Range;
use tint_ui::spotify::{Left, Spotify};
use tint_ui::transport::{Command, Playback, Repeat, Transport};
use tint_ui::welcome::{NOT_LISTED, OWNER_WITHOUT_PREMIUM};
use tint_web::uri::{self, Kind};
use tint_web::{
    Album, AlbumPage, AlbumRef, ApiError, Client, LibraryChanges, LibraryLoaded, Offset, PageRequest, Paging, PlaybackStart, PlaylistItem, PlaylistRef,
    PopularSongs, SavedAlbum, SavedAlbumsState, SavedTrack, TopRange,
};

#[path = "youtube/aside.rs"]
mod aside;
use aside::Aside;

/// Seconds between looks at what Spotify is playing while a song runs, and
/// while nothing does. Spotify counts requests over a rolling half minute; three
/// to six of them is far inside what it allows one listener.
const PLAYING_EVERY: f64 = 5.0;
const RESTING_EVERY: f64 = 10.0;

/// How long Spotify's own state takes to follow a command. A look sooner than
/// this shows the song still playing after Pause, and the button flips back.
const SETTLE: f64 = 0.8;

/// A second look after a command, for the device that was slower than `SETTLE`.
const CONFIRM: f64 = 2.5;

/// How long a picked song is shown while Spotify still reports the one before.
const PICK_PATIENCE: f64 = 6.0;

/// How long a song picked on an artist's page waits for the ones to come after it. They
/// take about as long as one answer of Spotify's, and no song is worth more silence.
const COMPANY_PATIENCE: f64 = 2.0;

/// How long Spotify isn't asked which songs are liked after it wouldn't say.
const LIKED_REST: f64 = 10.0;

/// What the page of saved albums says when they failed to load, in the Mac app's words.
const NO_ALBUMS: &str = "Your albums couldn't be loaded.";

fn hour() -> u8 {
    use chrono::Timelike;
    chrono::Local::now().hour() as u8
}

/// What a finished sign-in hands the window.
pub struct Setup {
    pub client: Client,
    pub remote: Remote,
    pub lyrics: Source,
    /// Who is asked which artists are alike.
    pub alike: alike_source::Source,
    pub finder: Finder,
    /// With what Tint remembers of it by itself, the hidden artists, the pins and when each
    /// playlist was last used, and with what Spotify said of it the last time.
    pub library: tint_web::Library,
    /// What it said then, of all there is to ask.
    pub known: LibraryChanges,
    /// Where its answers are kept. None where nothing is.
    pub answers: Option<Arc<Answers>>,
    /// The artists the listener followed then.
    pub artists: Option<Followed>,
    /// The song that was on the bar when Tint was closed.
    pub song: Option<Song>,
    /// What was searched for, the latest first.
    pub searches: Vec<Past>,
    pub vault: Vault,
    /// What was listened to on this computer.
    pub history: Keeper,
}

/// Where those are kept.
const PREFS: &str = "library.json";
const RECENTS: &str = "recents.json";
const SEARCHES: &str = "searches.json";
/// The device that was active last, by Spotify's ID for it.
const DEVICE: &str = "device.json";

impl Setup {
    /// Reads files, so not on the interface's thread.
    pub fn new(client: Client, vault: Vault, history: Keeper, supply: Arc<Supply>) -> Setup {
        let finder = engine::soloist(vault.clone(), supply);
        Setup::among(client, Remote::spotify(), Source::lrclib(), alike_source::Source::brainz(), finder, vault, history)
    }

    /// The same with others to ask.
    pub fn among(client: Client, remote: Remote, lyrics: Source, alike: alike_source::Source, finder: Finder, vault: Vault, history: Keeper) -> Setup {
        let answers = Answers::of(&vault);
        let client = answers.clone().map_or_else(|| client.clone(), |answers| client.keeping(answers));
        let mut library = tint_web::Library::new(vault.load(PREFS).unwrap_or_default());
        library.set_recents(vault.load(RECENTS).unwrap_or_default());
        let known = client.recalling().map_or(LibraryChanges::NONE, |kept| library.recall(&kept));
        let song = answers.as_ref().and_then(|answers| answers.song());
        let artists = answers.as_ref().and_then(|answers| answers.followed());
        Setup { client, remote, lyrics, alike, finder, library, known, answers, artists, song, searches: searches(&vault), vault, history }
    }
}

/// What was searched for on this computer. One that can't be read is left out, and those around it stay.
pub fn searches(vault: &Vault) -> Vec<Past> {
    let kept: Vec<serde_json::Value> = vault.load(SEARCHES).unwrap_or_default();
    kept.into_iter().filter_map(|past| serde_json::from_value(past).ok()).collect()
}

/// It belongs to the listener who signs out, and is not for the next one to see.
pub fn forget_searches(vault: &Vault) {
    vault.save_later(SEARCHES, &Vec::<Past>::new());
}

/// The player this computer plays through.
type Here = Spotify<Arc<dyn Process>>;

/// A song that is on the bar before Spotify has named it.
struct Picked {
    /// Until when it stays there whatever Spotify says.
    until: f64,
    /// For one that nobody picked by its name, the songs that were on the bar before it. Spotify
    /// may name those for a moment yet, and any other is the one that is on.
    passed: Option<Vec<String>>,
}

impl Picked {
    fn until(until: f64) -> Picked {
        Picked { until, passed: None }
    }
}

/// One that is empty, or is past the last song, is the last page, whatever it names as the next.
fn ending<Item>(page: Paging<Item>, asked: PageRequest) -> Paging<Item> {
    let past = page.items.is_empty() || page.total.is_some_and(|total| asked.offset >= total as usize);
    Paging { next: page.next.filter(|_| !past), ..page }
}

/// What a page asked for, as the engine takes it. Should Spotify refuse the list, Soloist
/// plays the picked song alone and the player goes on from there: so that one goes along by
/// name, and with an album or a playlist the songs around it on its page (`rows`).
fn request_here(start: PlaybackStart, picked: Option<&Track>, rows: &[Entry], mixed: bool) -> PlayRequest {
    let (uri, position) = start.offset.map_or((None, None), |offset| (offset.uri, offset.position));
    let named = position.and_then(|position| start.uris.as_ref()?.get(position).cloned());
    let start_uri = picked.map(|track| track.uri.clone()).or(uri).or(named);
    let around = || {
        let songs: Vec<&String> = rows.iter().filter(|row| row.track.playable).map(|row| &row.track.uri).collect();
        // A place says which of two copies it is, and counts in Spotify's list: beside songs it would count in those.
        let at = songs.iter().position(|song| Some(*song) == start_uri.as_ref()).filter(|_| position.is_none())?;
        Some(part(&songs, at, mixed).0.into_iter().cloned().collect())
    };
    PlayRequest {
        context_uri: start.context_uri,
        tracks: start.uris.or_else(around),
        start_uri,
        start_index: position.and_then(|position| i64::try_from(position).ok()),
        position_ms: start.position_ms,
        ..PlayRequest::default()
    }
}

fn stage(session: &tint_player::Session) -> Stage {
    use tint_player::Session;
    match session {
        // Past its days, it is about to be renewed.
        Session::Connecting | Session::SoloistExpired => Stage::Starting,
        Session::AwaitingPairing { device_name } => Stage::Pairing(device_name.clone()),
        Session::Connected { .. } => Stage::Ready,
        Session::Failed(message) => Stage::Failed(message.clone()),
        Session::LoggedOut => Stage::NoKey,
    }
}

/// What a loading thread brings back.
enum Loaded {
    Part(LibraryLoaded),
    /// A playlist that isn't in the library, looked up by its address.
    Playlist(String, Result<PlaylistRef, ApiError>),
    Items(String, u64, PageRequest, Result<Paging<PlaylistItem>, ApiError>),
    Saved(u64, PageRequest, Result<Paging<SavedTrack>, ApiError>),
    /// Which version of a playlist Spotify has.
    Version(Version, Result<String, ApiError>),
    /// The top of Liked Songs, to bring the open list in line, and whether the page
    /// was opened again rather than something liked.
    Newest(u64, bool, Result<Paging<SavedTrack>, ApiError>),
    LikedCount(Result<Option<u32>, ApiError>),
    /// Whether songs are liked of which that was in doubt.
    Likes(Result<Vec<(String, bool)>, ApiError>),
    /// The album saved last, and how many there are.
    NewestAlbum(Result<Paging<SavedAlbum>, ApiError>),
    /// Everybody the listener follows, and whether they follow one artist.
    Followed(Result<Followed, ApiError>),
    Follows(String, Result<bool, ApiError>),
    /// What came of asking the listener whether Tint may change that, the time with this number.
    Allowed(u64, Result<(), String>),
    CoverRead(u64, Option<rune::Pixels>),
    CoverSaved(u64, Result<rune::Pixels, ApiError>),
    /// All the songs of a playlist, and the version they are of.
    Songs(String, Option<String>, Result<Vec<String>, ApiError>),
    /// A change to the library, what is said if it worked, and whether something
    /// made along with it was refused.
    Made(Box<Made>, Option<String>, Arc<AtomicBool>),
    Album(String, Result<AlbumPage, ApiError>),
    Artist(String, Result<Box<Front>, ApiError>),
    /// Those like an artist.
    FirstAlike(String, Vec<Card>),
    Alike(String, Result<Vec<Card>, alike::Trouble>),
    /// Ten more of one kind of an artist's releases, from a place on.
    Releases(String, ReleaseKind, usize, Result<Paging<AlbumRef>, ApiError>),
    /// An artist, and one of their releases with its songs, both by address.
    Release(String, String, Result<AlbumPage, ApiError>),
    /// Pages from anywhere in Liked Songs, to mix a song that was picked there with.
    Strewn(Vec<(usize, Result<Paging<SavedTrack>, ApiError>)>),
    /// An artist's popular songs with the next of them.
    Popular(String, Result<PopularSongs, ApiError>),
    /// The same for a song that was picked among them, and albums of theirs by ID, to go on with.
    Company(String, Option<Result<PopularSongs, ApiError>>, Vec<(String, Result<Album, ApiError>)>),
    Search(tint_web::SearchRequest, Result<tint_web::SearchResults, ApiError>),
    /// The album of a song, for the link that opens it.
    AlbumOf(String, Result<Option<String>, ApiError>),
    /// Home without the songs played last, which Spotify didn't name, and those this
    /// computer remembers.
    Played(Box<Home>, Vec<Recent>),
    /// Spotify's top artists and songs of the listener.
    Ranking(Range, Result<(Vec<tint_web::Artist>, Vec<tint_web::Track>), ApiError>),
    /// What was kept of an answer that Spotify is asked for as well, to be shown until it has come.
    Kept(Box<Loaded>),
    /// The first songs of a playlist as they were kept, and the version they are of.
    KeptItems(String, u64, PageRequest, Option<(String, Paging<PlaylistItem>)>),
    /// The first of Liked Songs as they were kept.
    KeptSaved(u64, PageRequest, Option<Paging<SavedTrack>>),
}

impl Loaded {
    /// All of it is there. Half a page isn't shown while a whole one is on its way.
    fn is_whole(&self) -> bool {
        match self {
            Loaded::Artist(_, front) => front.as_ref().is_ok_and(|front| front.is_whole()),
            Loaded::Ranking(_, ranking) => ranking.is_ok(),
            _ => false,
        }
    }
}

fn top(range: Range) -> TopRange {
    match range {
        Range::Weeks => TopRange::Weeks,
        Range::Months => TopRange::Months,
        Range::Year => TopRange::Year,
    }
}

/// Spotify's ranking over one `Range`: when the one shown was loaded, on the
/// app clock, and whether another is on its way.
#[derive(Clone, Copy, Default)]
struct Ranked {
    loaded: Option<f64>,
    loading: bool,
}

/// What a start comes down to once the page it was pressed on is known.
struct Start {
    start: PlaybackStart,
    fallback: Option<PlaybackStart>,
}

impl Start {
    /// Notes that it was pressed on `page`, which is all that is ever known of where a list of songs is from.
    /// What was found by Search, and the lists in Stats, are no pages to go on with another day.
    /// `all` is the whole of a list that only a part of is sent.
    fn come_from(&self, state: &mut State, page: Option<String>, all: Option<Vec<String>>) {
        let sent = self.start.uris.as_ref().or_else(|| self.fallback.as_ref()?.uris.as_ref());
        let songs = all.as_ref().or(sent);
        let page = page.filter(|page| page.starts_with("spotify:"));
        state.player.origin = page.zip(songs.cloned()).map(|(page, songs)| Arc::new(Origin { page, songs }));
    }
}

fn request(context: Option<String>, uris: Option<Vec<String>>, offset: Option<Offset>) -> PlaybackStart {
    PlaybackStart { context_uri: context, uris, offset, position_ms: None }
}

fn at(position: usize) -> Option<Offset> {
    Some(Offset { uri: None, position: Some(position) })
}

/// The song on the bar, to be shown as one that isn't playing.
fn on_the_bar(state: &State) -> Option<Left> {
    let player = &state.player;
    player.track.clone().map(|track| Left { track, context: player.context.clone(), position_ms: player.position_ms(state.now) })
}

/// How the other device was when it was last heard of. The bar shows a command before its
/// answer, and goes back to this when nothing comes of it: a look may not come through either.
struct Seen {
    track: Option<Track>,
    context: Option<String>,
    origin: Option<Arc<Origin>>,
    shuffled: Option<String>,
    clock: Clock,
    transport: Transport,
    volume: f32,
}

impl Seen {
    fn of(state: &State) -> Seen {
        let player = &state.player;
        Seen {
            track: player.track.clone(),
            context: player.context.clone(),
            origin: player.origin.clone(),
            shuffled: player.shuffled.clone(),
            clock: player.clock,
            transport: player.transport,
            volume: player.volume,
        }
    }

    fn show(&self, state: &mut State) {
        let player = &mut state.player;
        let address = |track: &Option<Track>| track.as_ref().map(|track| track.uri.clone());
        if address(&player.track) != address(&self.track) {
            player.generation += 1;
            player.lyrics = Lyrics::None;
        }
        (player.track, player.context) = (self.track.clone(), self.context.clone());
        (player.origin, player.shuffled) = (self.origin.clone(), self.shuffled.clone());
        (player.clock, player.transport, player.volume) = (self.clock, self.transport, self.volume);
    }
}

/// What of the player a view reads, to tell whether a look changed anything.
fn face(state: &State) -> impl PartialEq + use<> {
    let player = &state.player;
    (player.generation, player.track.is_some(), player.transport, player.clock, player.volume.to_bits(), player.volume_available, player.context.clone())
}

/// What waits for the listener to say on which device.
enum Undecided {
    Start(Play),
    Command(Control),
}

pub struct Session {
    client: Client,
    /// Who asks for the library's answers, one each, and who asks for what is searched for.
    askers: Vec<Client>,
    seeker: Client,
    /// Asks which version of a playlist Spotify has, and shares its wait with the thread that makes
    /// changes, which asks the same. The worker's looks and commands have another.
    remote: Remote,
    /// For what an artist put out, with a wait of its own.
    discography: Client,
    /// For whom the listener follows.
    followers: Client,
    answers: Option<Arc<Answers>>,
    wake: Waker,
    worker: Worker,
    loads: Sender<Loaded>,
    loaded: Receiver<Loaded>,
    library: tint_web::Library,
    /// The songs played last are those of the last run: Spotify hasn't said which they are now.
    dusty: bool,
    /// The song Tint was closed on. It is on the bar from the first picture on, and gives way to the
    /// one that is on now, or to one that was played elsewhere since.
    was: Option<Song>,
    /// It is known what is on now, if anything is.
    told: bool,
    /// What was pressed before that. It is done as soon as it is known where.
    early: Option<Command>,
    /// What of the song on the bar was noted for the next start: which it is, whether it played,
    /// and whether its colours were there.
    noted: Option<(Track, bool, bool)>,
    queries: Queries,
    /// Which of the lists of what was searched for is kept, by `History::revision`.
    searches: u64,
    /// Parts of the library still to answer before Home is whole.
    parts: usize,
    /// The listener asked for the library while it was being loaded in part from this computer: it is
    /// asked for once more after that.
    again: bool,
    /// The playlists made here meanwhile. The answer may be from before them.
    made: Vec<String>,
    /// When the library was last asked for: on the app clock, which stands still while the
    /// computer sleeps, and in seconds since 1970.
    refreshed: (f64, f64),
    /// Why the library didn't load then. The library's own error is also that of a like Spotify refused.
    failed: Option<ApiError>,
    rankings: [Ranked; Range::ALL.len()],
    lists: HashMap<String, Listed>,
    /// The artists whose pages are kept, to find more of their songs and releases by.
    artists: HashMap<String, Known>,
    /// Who is asked for others like them, and the artist whose first ones are being looked for.
    alike: alike_source::Source,
    asks_alike: Option<String>,
    /// The releases whose songs are wanted.
    sight: Sight,
    serial: u64,
    /// The pages kept, the one shown longest ago first.
    kept: Vec<String>,
    /// The collection the library is showing.
    showing: Option<String>,
    /// The one that was asked for as the press that opens it began, and when, on the app clock.
    expected: Option<(String, f64)>,
    edits: Edits,
    /// The albums saved or taken out here, which the library doesn't know of.
    albums: Albums,
    /// The artists the listener follows, which it doesn't know of either.
    following: Following,
    cover_ticket: u64,
    /// When the saved albums were last asked about, on the app clock, and how many Spotify said
    /// there are where so many were shown.
    albums_seen: (f64, Option<(u32, usize)>),
    /// The list of albums that is on screen is in another order now. It is put in that once the
    /// listener has left it: a cover that was just pressed isn't gone from under the pointer.
    albums_moved: Option<Route>,
    /// The song whose album was asked for, and the page it was asked on.
    asked_album: Option<(String, Route)>,
    panel: Panel,
    covers: Covers,
    words: Words,
    expired: Arc<AtomicBool>,
    /// The active device, as the last look found it: where commands go.
    device: Option<String>,
    /// The last look found none. Spotify says so ten minutes after a pause, while the app
    /// that was paused is open and has its song.
    asleep: bool,
    /// The device that was active last, in this run or the one before: the one to wake.
    last: Option<String>,
    /// What the newest start on another device was for, until that is answered.
    newest: Option<Play>,
    /// What was asked for while none of several devices was the active one or the last. The list of
    /// them is open for it, and one has to be chosen.
    undecided: Option<Undecided>,
    /// Goes up with every command, so a look asked before it is dropped.
    ticket: u64,
    reading: bool,
    /// Commands sent and not yet answered. No look is asked for meanwhile.
    commands: usize,
    /// How many of them start something.
    starts: usize,
    seen: Seen,
    next_read: f64,
    confirm: bool,
    /// The song on the bar was picked, and Spotify hasn't named it yet.
    picked: Option<Picked>,
    ahead: Ahead,
    /// Until when a song that was stopped while it loaded is stopped again should it play.
    hushed: Option<f64>,
    /// A volume request is on its way, and the level to send when it is back:
    /// a drag sends one request at a time, the latest level last.
    volume_busy: bool,
    volume_next: Option<(String, u32)>,
    /// The song (by `Player::generation`) whose liked state was looked up, and the
    /// one whose playlist was dated.
    followed: Option<u64>,
    dated: Option<u64>,
    /// When the songs that came into sight are asked about, on the app clock.
    liked_due: Option<f64>,
    /// Until when nothing is asked about any.
    liked_rest: f64,
    /// The songs being asked about, without those liked or unliked since: the answer is
    /// from before that.
    checking: Vec<String>,
    visible: bool,
    /// The window came back, or the computer woke, and no page of the library has been in front
    /// since to be looked at again.
    owed: bool,
    vault: Vault,
    history: Keeper,
    finder: Finder,
    /// An engine being looked for.
    finding: Option<Receiver<Result<Found, Missing>>>,
    /// The engine and its player, from when it was found until it is told to stop.
    here: Option<Here>,
    /// The bar shows what plays on this computer.
    playing_here: bool,
    /// What was asked to play while the engine was still starting.
    held: Option<Play>,
    /// Spotify is asked which song the account is on.
    asked_left: bool,
    /// A song picked before the ones to come after it were here, and until when it waits for
    /// them: one near the end of what has loaded of Liked Songs, or to be mixed with all of them, or one of an artist's.
    waiting: Option<(Play, f64)>,
    mixing: Mixing,
    /// Another service has the sound, and the bar with it.
    aside: Option<Aside>,
    /// Loads begun, and answers taken in from them. An answer that is dropped
    /// leaves no other trace for a test to wait on.
    #[cfg(test)]
    begun: std::cell::Cell<usize>,
    #[cfg(test)]
    taken: usize,
}

impl Drop for Session {
    fn drop(&mut self) {
        self.silence();
        self.close();
    }
}

impl Session {
    pub fn open(setup: Setup, covers: Covers, state: &mut State, wake: Waker) -> Session {
        let Setup { client, remote, lyrics, alike, finder, library, known, answers, artists, song, searches, vault, history } = setup;
        state.search.history = History::of(searches);
        let was = song.filter(|_| state.player.service == Service::Spotify && state.player.track.is_none());
        if let Some(Song { left, palette, shuffle, shuffled, repeat, volume, .. }) = &was {
            if let Some((cover, palette)) = left.track.art.clone().zip(*palette) {
                state.art.set_palette(cover, palette);
            }
            Session::lay(state, left.clone());
            let player = &mut state.player;
            player.transport = Transport { playback: Playback::Paused, shuffle: *shuffle, repeat: *repeat };
            player.shuffled.clone_from(shuffled);
            (player.volume, player.volume_available) = (volume.unwrap_or(player.volume), volume.is_some());
        }
        let expired = Arc::new(AtomicBool::new(false));
        let (flag, heard) = (expired.clone(), wake.clone());
        client.tokens().on_authorization_expired(move || {
            flag.store(true, Ordering::Release);
            heard();
        });
        let last = vault.load(DEVICE);
        let (loads, loaded) = mpsc::channel();
        let versions = remote.apart();
        let mut session = Session {
            worker: Worker::new(client.clone(), remote, wake.clone()),
            edits: Edits::new(client.apart(), versions.clone(), loads.clone(), wake.clone()),
            albums: Albums::default(),
            following: Following::recalling(artists),
            cover_ticket: 0,
            albums_seen: (state.now, None),
            albums_moved: None,
            words: Words::new(lyrics, wake.clone()),
            history,
            askers: Vec::new(),
            seeker: client.apart(),
            discography: client.apart(),
            followers: client.apart(),
            client,
            answers,
            remote: versions,
            wake,
            loads,
            loaded,
            library,
            dusty: known.intersects(LibraryChanges::RECENT),
            was,
            told: false,
            early: None,
            noted: None,
            queries: Queries::new(),
            searches: state.search.history.revision(),
            parts: 0,
            again: false,
            made: Vec::new(),
            refreshed: (state.now, tint_history::now()),
            failed: None,
            rankings: Default::default(),
            lists: HashMap::new(),
            artists: HashMap::new(),
            alike,
            asks_alike: None,
            sight: Sight::default(),
            serial: 0,
            kept: Vec::new(),
            showing: None,
            expected: None,
            asked_album: None,
            panel: Panel::default(),
            covers,
            expired,
            device: None,
            asleep: false,
            last,
            ticket: 0,
            reading: false,
            commands: 0,
            starts: 0,
            seen: Seen::of(state),
            next_read: state.now,
            confirm: false,
            picked: None,
            ahead: Ahead::default(),
            hushed: None,
            volume_busy: false,
            volume_next: None,
            followed: None,
            dated: None,
            liked_due: None,
            liked_rest: 0.0,
            checking: Vec::new(),
            visible: state.visible,
            owed: false,
            vault,
            finder,
            finding: None,
            here: None,
            playing_here: false,
            held: None,
            newest: None,
            undecided: None,
            asked_left: false,
            waiting: None,
            mixing: Mixing::default(),
            aside: (state.player.service != Service::Spotify).then(|| Aside::since(state.now)),
            #[cfg(test)]
            begun: Default::default(),
            #[cfg(test)]
            taken: 0,
        };
        state.library = Shown {
            account: Some(Account::Connected),
            playlists: Loadable::Loading,
            albums: Loadable::Loading,
            home: Loadable::Loading,
            artists: session.following.shown().map_or(Loadable::Idle, Loadable::Ready),
            hidden: catalog::hidden(&session.library),
            pinned: catalog::pinned(&session.library),
            ..Shown::default()
        };
        state.connect = Connect { available: true, remote: true, ..Connect::default() };
        state.hour = hour();
        session.recollect(state, known);
        let parts = session.library.start(true);
        session.load(parts, state.now);
        state.engine.stage = Stage::Off;
        if state.settings.plays_here {
            session.find(state);
        }
        // A page opened before there was an account to ask for it.
        let open = state.nav.current().clone();
        if open != Route::Home && state.nav.service() == Service::Spotify {
            session.show(state, &open);
        }
        session
    }

    /// The account's own way to Spotify, for what is asked beside the library.
    pub fn client(&self) -> &Client {
        &self.client
    }

    /// Forgets the sign-in. Requests still on their way answer "not authorized".
    pub fn sign_out(&self) {
        self.client.tokens().sign_out();
        self.close();
    }

    /// Nothing that is still on its way is kept.
    fn close(&self) {
        if let Some(answers) = &self.answers {
            answers.close();
        }
    }

    /// When Spotify is asked what comes after the song that is on.
    #[cfg(test)]
    pub fn asks_at(&self) -> Option<f64> {
        self.ahead.due
    }

    /// Whether a look at the player is on its way.
    #[cfg(test)]
    pub fn is_reading(&self) -> bool {
        self.reading
    }

    #[cfg(test)]
    pub fn covers_waiting(&self) -> usize {
        self.covers.waiting()
    }

    #[cfg(test)]
    pub fn taken(&self) -> usize {
        self.taken
    }

    /// Where the window's covers come from.
    pub fn cover_source(&self) -> Arc<dyn Fetch> {
        self.covers.source()
    }

    /// Every page, change and command that was asked for has been answered.
    #[cfg(test)]
    pub fn rests(&self) -> bool {
        self.begun.get() == self.taken && self.edits.is_done() && self.commands == 0
    }

    /// Spotify stopped honouring the sign-in.
    pub fn expired(&self) -> bool {
        self.expired.load(Ordering::Acquire)
    }

    /// Spotify signed somebody in and then answers them nothing, and what they can do about it. A developer app
    /// is only for its owner and the people they add, and only while the owner has Premium.
    pub fn shut_out(&self) -> Option<&'static str> {
        if self.parts > 0 || self.library.profile().is_some() {
            return None;
        }
        match self.failed.as_ref()? {
            ApiError::Http { status: 403, message } if message.to_lowercase().contains("premium") => Some(OWNER_WITHOUT_PREMIUM),
            ApiError::Http { status: 403, .. } => Some(NOT_LISTED),
            _ => None,
        }
    }

    /// Another device is looked at once `next_read` comes, while the window is visible
    /// and no look or command is on its way.
    fn looks(&self) -> bool {
        self.visible && !self.reading && self.commands == 0 && self.steers()
    }

    /// When the next look at the player is due, or something else that has to be asked.
    pub fn wake_at(&self) -> Option<f64> {
        // A lost engine is tried again whether or not anyone is looking.
        let here = self.here.as_ref().and_then(Backend::wake_at);
        let look = self.looks().then_some(self.next_read);
        let search = self.queries.deadline().filter(|_| self.visible);
        let waits = self.waiting.as_ref().map(|(_, until)| *until);
        let unsure = self.aside.as_ref().and_then(|aside| aside.unsure);
        [here, look, search, self.liked_due, self.sight.due, waits, unsure, self.ahead.due, self.panel.wake_at(), self.covers.wake_at()]
            .into_iter()
            .flatten()
            .reduce(f64::min)
    }

    fn search(&self, request: tint_web::SearchRequest) {
        let client = self.seeker.clone();
        self.run(move |_| {
            let answer = request.run(&client);
            Loaded::Search(request, answer)
        });
    }

    fn run(&self, work: impl FnOnce(&Client) -> Loaded + Send + 'static) {
        #[cfg(test)]
        self.begun.set(self.begun.get() + 1);
        let (client, loads, wake) = (self.client.clone(), self.loads.clone(), self.wake.clone());
        thread::spawn(move || {
            if loads.send(work(&client)).is_ok() {
                wake();
            }
        });
    }

    /// Does `work` with what was kept, which takes a few milliseconds, and then with Spotify. It is
    /// handed two clients, one of them for what an artist put out: the waits they have to keep to
    /// are each their own.
    fn run_both(&self, work: impl Fn(&Client, &Client) -> Loaded + Send + 'static) {
        let (discography, loads, wake) = (self.discography.clone(), self.loads.clone(), self.wake.clone());
        self.run(move |client| {
            if let Some((client, discography)) = client.recalling().zip(discography.recalling()) {
                let kept = work(&client, &discography);
                if kept.is_whole() && loads.send(Loaded::Kept(Box::new(kept))).is_ok() {
                    wake();
                }
            }
            work(client, &discography)
        });
    }

    /// Shows what was kept of the library, before Spotify is asked for it.
    fn recollect(&mut self, state: &mut State, known: LibraryChanges) {
        const HOME: [LibraryChanges; 5] =
            [LibraryChanges::PROFILE, LibraryChanges::PLAYLISTS, LibraryChanges::RECENT, LibraryChanges::TOP_ARTISTS, LibraryChanges::SAVED_ALBUMS];
        // Home comes whole or not at all, see `publish`.
        self.parts = usize::from(!HOME.into_iter().all(|part| known.intersects(part)));
        self.publish(state, known);
    }

    fn load(&mut self, parts: Vec<tint_web::LibraryLoad>, now: f64) {
        self.parts = parts.len();
        self.albums.asked();
        self.albums_seen.0 = now;
        self.refreshed = (now, tint_history::now());
        self.failed = None;
        // They come in the same order each time.
        for (place, part) in parts.into_iter().enumerate() {
            if place == self.askers.len() {
                self.askers.push(self.client.apart());
            }
            let client = self.askers[place].clone();
            self.run(move |_| Loaded::Part(part.run(&client)));
        }
    }

    /// Asks for the library's four answers again. What failed is waited for once
    /// more; what is there stays up until its new answer comes.
    fn reload(&mut self, state: &mut State) {
        if self.parts > 0 {
            return;
        }
        fn wait<T>(shown: &mut Loadable<T>) {
            if matches!(shown, Loadable::Failed(_)) {
                *shown = Loadable::Loading;
            }
        }
        wait(&mut state.library.home);
        wait(&mut state.library.playlists);
        wait(&mut state.library.albums);
        let parts = self.library.refresh();
        self.load(parts, state.now);
    }

    /// A refusal that means the sign-in is gone, whichever call met it.
    fn heard(&self, error: &ApiError) {
        if matches!(error, ApiError::NotAuthorized) {
            self.expired.store(true, Ordering::Release);
        }
    }

    fn say(state: &mut State, words: String) {
        state.player.notice = Some(Notice::Message(words));
    }

    // MARK: Commands

    pub fn send(&mut self, state: &mut State, intent: Intent) {
        if let Intent::Show { service, route } = &intent
            && let Some(edit) = &state.library.cover_edit
            && (*service != Service::Spotify || !matches!(route, Route::Playlist(id) if uri::id(&edit.playlist, Kind::Playlist) == Some(id.as_str())))
        {
            self.cancel_cover(state);
        }
        match intent {
            Intent::Show { service: Service::Spotify, route } => self.show(state, &route),
            Intent::Expect(route) => self.expect(state, &route),
            Intent::Show { .. } => {
                self.showing = None;
                self.look_away(None);
            }
            Intent::Play(play) => self.play(state, play),
            Intent::Search(action) => {
                if let Some(request) = self.queries.send(state, action) {
                    self.search(request);
                }
            }
            Intent::Transport(_) | Intent::Seek { .. } | Intent::Volume(_) => {
                // A pause is for the song on the bar, and that one may still wait to be started.
                if !matches!(intent, Intent::Volume(_)) {
                    self.go_ahead(state);
                }
                let early = !self.told && self.is_as_it_was(state);
                let shuffled = state.player.transport.shuffle;
                match &mut self.here {
                    Some(here) if self.playing_here => here.send(state, intent),
                    _ if early => self.hasten(state, &intent),
                    _ => self.control(state, &intent),
                }
                if shuffled == Some(false) && state.player.transport.shuffle == Some(true) {
                    self.mixing.widen();
                    self.widen(state);
                }
            }
            Intent::SetLiked { uri, liked } => self.set_liked(state, &uri, liked),
            Intent::Library(action) => self.act(state, action),
            Intent::HideArtist { uri, hidden } => self.hide(state, &uri, hidden),
            Intent::OpenAlbumOf(track) => {
                let Some(id) = uri::id(&track, Kind::Track).map(str::to_owned) else { return };
                if let Some(album) = self.album_of(&track) {
                    // What was asked about another song before is no longer wanted.
                    self.asked_album = None;
                    if state.nav.service() == Service::Spotify {
                        state.nav.open(&album);
                    }
                } else {
                    self.asked_album = Some((track.clone(), state.nav.current().clone()));
                    self.run(move |client| Loaded::AlbumOf(track, client.track(&id).map(|song| song.album.map(|album| album.uri))));
                }
            }
            Intent::RefreshConnect(_) => self.panel.refresh(state, &self.worker),
            Intent::Transfer { device } => {
                if let Some(undecided) = self.undecided.take() {
                    self.remember(&device);
                    state.toolbar.open = None;
                    self.decided(state, undecided);
                } else if self.panel.transfer(state, &self.worker, device) {
                    self.commanded();
                }
            }
            Intent::PlayQueued { position } => self.play_queued(state, position),
            Intent::DismissNotice => match &mut self.here {
                Some(here) if self.playing_here => here.send(state, intent),
                _ => state.player.notice = None,
            },
            Intent::PlayHere(true) => {
                state.settings.plays_here = true;
                self.find(state);
                // This computer can be the answer as well. The list says how far it is.
                if let Some(undecided) = self.undecided.take() {
                    let play = match undecided {
                        Undecided::Start(play) => Some(play),
                        Undecided::Command(_) => Session::shown(state),
                    };
                    state.connect.choosing = false;
                    if let Some(play) = play {
                        self.play(state, play);
                    }
                }
            }
            Intent::PlayHere(false) => {
                state.settings.plays_here = false;
                self.leave(state, Stage::Off);
            }
            Intent::Reconnect | Intent::SignIn => match &mut self.here {
                Some(here) if self.playing_here && self.aside.is_none() => here.send(state, intent),
                _ => self.find(state),
            },
            Intent::SoloistKey(Some(key)) => {
                state.settings.plays_here = true;
                self.leave(state, Stage::Starting);
                self.find_with(state, Some(key), false);
            }
            Intent::SoloistKey(None) => {
                state.settings.plays_here = false;
                state.engine.has_key = false;
                self.leave(state, Stage::Off);
                self.vault.set_soloist_key_later(None);
            }
            Intent::LoadLibrary => {
                // One that is on its way is as good as another, unless albums that are kept here were taken for it.
                let kept = self.doubt_albums();
                self.again |= kept && self.parts > 0;
                self.doubt_artists(state);
                self.reload(state);
            }
            Intent::LoadRanking => self.rank(state),
            Intent::FindLyrics => self.words.again(&mut state.player),
            // What is on screen is from before the computer slept. And how long Spotify wanted to be left alone is
            // the client's to know, by the time of day: the clock these two go by stood still.
            Intent::Sleep(false) => {
                (self.next_read, self.liked_rest) = (state.now, state.now);
                self.owed = true;
                self.ahead.woken();
            }
            // The account's own, and the computer's, are the window's.
            Intent::GrantConnect
            | Intent::DisconnectAccount
            | Intent::LogOut
            | Intent::ClientId(_)
            | Intent::Open(_)
            | Intent::Sleep(true)
            | Intent::YouTube(_)
            | Intent::Genres(_)
            | Intent::Updates(_) => {}
        }
    }

    // MARK: This computer

    /// Not yet connected for the first time, and nothing says it won't be.
    fn starting(&self) -> bool {
        self.finding.is_some()
            || self.here.as_ref().is_some_and(|here| {
                let state = here.player().state();
                state.session == tint_player::Session::Connecting && !state.has_connected
            })
    }

    /// The bar shows what plays on another device, which is looked at.
    pub fn steers(&self) -> bool {
        !self.playing_here && !self.starting() && self.aside.is_none()
    }

    fn find(&mut self, state: &mut State) {
        if self.finding.is_some() {
            return;
        }
        match &mut self.here {
            // It is there and stopped short: refused, or never picked.
            Some(here) if !matches!(state.engine.stage, Stage::Ready | Stage::Starting) => {
                here.retry(state.now);
                state.engine.stage = Stage::Starting;
            }
            Some(_) => {}
            None => self.find_with(state, None, false),
        }
    }

    /// `expired`: the player there is past its days.
    fn find_with(&mut self, state: &mut State, key: Option<Secret>, expired: bool) {
        let (answer, found) = mpsc::channel();
        // It starts songs over the web as well. Told to wait for a page, this one could start nothing for as long.
        let (client, wake, vault, finder) = (self.client.apart(), self.wake.clone(), self.vault.clone(), self.finder.clone());
        if let Some(Secret(key)) = key {
            self.vault.set_soloist_key_later(Some(key));
        }
        thread::spawn(move || {
            // The engine is found with the key that was given last.
            vault.flush();
            // The one before may still be on its way out of the folder they share.
            engine::see_out();
            if answer.send(finder(&client, expired, wake.clone())).is_ok() {
                wake();
            }
        });
        self.finding = Some(found);
        state.engine.stage = Stage::Starting;
    }

    fn found(&mut self, state: &mut State, found: Result<Found, Missing>) {
        match found {
            Ok(Found { engine, events, key }) => {
                let player = tint_player::Player::new(engine, f64::from(state.settings.volume), Instant::now());
                #[cfg(not(test))]
                let mut here = Spotify::new(player, events, |_| Instant::now());
                #[cfg(test)]
                let mut here = Spotify::new(player, events, crate::tests::clock);
                here.offer(self.last_played(state));
                here.connect(state, &key);
                state.engine.has_key = true;
                self.here = Some(here);
            }
            Err(missing) => {
                state.engine.stage = match missing {
                    Missing::Key => Stage::NoKey,
                    Missing::Engine(why) => Stage::NoEngine(why.into()),
                };
                self.release_held(state);
            }
        }
    }

    /// Follows the engine: takes in what it says, and hands the bar over to it
    /// when it connects.
    fn follow_engine(&mut self, state: &mut State) -> bool {
        let mut changed = false;
        if let Some(finding) = &self.finding {
            match finding.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {}
                answer => {
                    self.finding = None;
                    self.found(state, answer.unwrap_or(Err(Missing::Engine(supply::words(Problem::Stopped)))));
                    changed = true;
                }
            }
        }
        let Some(here) = &mut self.here else { return changed };
        let news = here.hear(state);
        let told = here.player().state();
        if told.session == tint_player::Session::SoloistExpired {
            // What was asked of this one is for the next to do.
            let held = self.held.take();
            self.leave(state, Stage::Starting);
            self.held = held;
            self.find_with(state, None, true);
            return true;
        }
        let (stage, up) = (stage(&told.session), told.is_connected() || told.has_connected);
        if state.engine.stage != stage {
            state.engine.stage = stage;
            changed = true;
        }
        if self.aside.is_some() {
            return self.overhear(state) | changed;
        }
        if up && !self.playing_here {
            // Whatever the last look or command left behind was about another device.
            self.playing_here = true;
            self.device = None;
            self.picked = None;
            self.ticket += 1;
            state.connect.remote = false;
            state.player.notice = None;
            here.stand_back();
            if self.held.is_none() {
                // The last song played is for when none is on, which is asked first: it would
                // stand on the bar for a moment, and then the one that is. What stands there
                // already stays meanwhile.
                self.asked_left = true;
                here.offer(on_the_bar(state));
                self.worker.send(Job::Left);
            }
            here.show(state);
            self.catch_up(state);
            changed = true;
        } else if self.playing_here && self.waiting.is_none() {
            // While a picked song waits, this would be about the one before it.
            if news {
                here.show(state);
                changed = true;
            }
            // Whether or not there was news: a song that played as the engine connected may have none.
            if state.player.clock.running {
                self.was = None;
            }
        }
        if let Some(volume) = self.here.as_mut().and_then(Spotify::moved_volume).filter(|_| self.playing_here) {
            state.settings.volume = volume;
        }
        if self.held.is_some() && !self.starting() {
            self.release_held(state);
            changed = true;
        }
        changed
    }

    /// What was asked for while the engine started goes where playback is now.
    fn release_held(&mut self, state: &mut State) {
        if let Some(play) = self.held.take() {
            self.play(state, play);
        }
    }

    /// What the bar shows plays on this computer, not on another device.
    pub fn plays_here(&self) -> bool {
        self.playing_here
    }

    /// Whose sound the songs playing on this computer are.
    pub fn sound(&self) -> Option<crate::sound::Source> {
        let here = self.here.as_ref().filter(|_| self.playing_here)?;
        here.player().engine().id().map(crate::sound::Source::Process)
    }

    /// Stops playing on this computer and steers whatever device plays instead.
    fn leave(&mut self, state: &mut State, stage: Stage) {
        self.finding = None;
        self.held = None;
        self.waiting = None;
        self.silence();
        state.engine.stage = stage;
        if std::mem::take(&mut self.playing_here) {
            if self.aside.is_none() {
                state.player.clear();
                self.seen = Seen::of(state);
            }
            state.connect.remote = true;
            self.followed = None;
            self.ticket += 1;
        }
        self.next_read = state.now;
    }

    /// The engine that runs, for the caller to end.
    pub fn part(&mut self) -> Option<Arc<dyn Process>> {
        self.here.take().map(|here| here.player().engine().clone())
    }

    /// Tells the engine to end, without waiting for it.
    pub fn silence(&mut self) {
        if let Some(engine) = self.part() {
            engine::dismiss(engine);
        }
    }

    /// A command is on its way: a look asked before it would show what it is about to change.
    fn commanded(&mut self) {
        (self.was, self.early) = (None, None);
        self.commands += 1;
        self.ticket += 1;
    }

    /// A command was answered. Spotify's state follows a moment later.
    fn answered(&mut self, now: f64) {
        self.commands = self.commands.saturating_sub(1);
        self.ticket += 1;
        self.next_read = now + SETTLE;
        self.confirm = true;
    }

    /// A press on the song Tint was closed on, while it isn't known yet which device plays: it waits
    /// for that. Play pressed once more is taken back.
    fn hasten(&mut self, state: &mut State, intent: &Intent) {
        let Intent::Transport(command) = intent else { return };
        let plays = |command: Command| matches!(command, Command::TogglePlayPause | Command::Resume);
        let back = plays(*command) && self.early.is_some_and(plays);
        self.early = (!back).then_some(*command);
        let turns = matches!(command, Command::Shuffle | Command::CycleRepeat);
        state.player.transport.playback = if back || turns { Playback::Paused } else { Playback::Loading };
        // Spotify may have failed to answer, and would be asked again only in a while.
        self.next_read = state.now;
    }

    /// It is known where: what was pressed meanwhile is done.
    fn catch_up(&mut self, state: &mut State) {
        let Some(command) = self.early.take() else { return };
        // It was for a song that didn't play, and one may.
        let resumes = matches!(command, Command::TogglePlayPause | Command::Resume);
        if resumes && state.player.transport.playback == Playback::Playing {
            return;
        }
        self.send(state, Intent::Transport(if resumes { Command::Resume } else { command }));
    }

    fn control(&mut self, state: &mut State, intent: &Intent) {
        let Some(control) = Control::for_intent(state, intent) else { return };
        if self.device.is_none() && !self.asleep {
            return;
        }
        let now = state.now;
        if self.device.is_some() && matches!(control, Control::Next | Control::Previous) {
            self.turn(state, control == Control::Next);
        }
        let player = &mut state.player;
        let position = player.position_ms(now);
        match control {
            Control::Pause => self.hushed = (player.transport.playback == Playback::Loading).then_some(now + PICK_PATIENCE),
            Control::Play | Control::Next | Control::Previous => self.hushed = None,
            _ => {}
        }
        // Shown at once, on the assumption the device agrees; the next look says what it did.
        match control {
            Control::Pause => {
                player.clock = Clock { position_ms: position, at: now, running: false };
                player.transport.playback = Playback::Paused;
            }
            Control::Play => {
                player.clock = Clock { position_ms: position, at: now, running: player.track.is_some() };
                player.transport.playback = Playback::Playing;
            }
            Control::Seek(to) => player.clock = Clock { position_ms: f64::from(to), at: now, running: player.clock.running },
            Control::Shuffle(on) => player.transport.shuffle = Some(on),
            Control::Repeat(mode) => {
                player.transport.repeat = match mode {
                    "track" => Repeat::Track,
                    "context" => Repeat::Context,
                    _ => Repeat::Off,
                }
            }
            Control::Volume(percent) => player.volume = percent as f32 / 100.0,
            Control::Next | Control::Previous | Control::Queue(_) => {}
        }
        let Some(device) = self.device.clone() else {
            self.wake_for(state, control);
            return;
        };
        match control {
            Control::Volume(percent) if self.volume_busy => {
                self.volume_next = Some((device, percent));
                self.ticket += 1;
            }
            Control::Volume(percent) => {
                self.volume_busy = true;
                self.commanded();
                self.worker.send(Job::Volume(device, percent));
            }
            other => {
                self.commanded();
                self.worker.send(Job::Control(device, other));
            }
        }
    }

    /// Stops a song that plays though it was stopped while it loaded. A device that is still
    /// opening what it plays from now and then forgets the pause: Spotify says yes to it, and
    /// the song begins all the same.
    fn hush(&mut self, state: &mut State) {
        self.hushed = self.hushed.filter(|until| state.now < *until);
        if self.hushed.is_some() && state.player.transport.playback == Playback::Playing {
            let until = self.hushed;
            self.control(state, &Intent::Transport(Command::TogglePlayPause));
            self.hushed = until;
        }
    }

    /// Sends a command with no device active: to the one that was last, which is made the
    /// active one for it.
    fn wake_for(&mut self, state: &mut State, control: Control) {
        if matches!(control, Control::Play | Control::Next | Control::Previous) {
            // It takes a moment to wake.
            state.player.clock.running = false;
            state.player.transport.playback = Playback::Loading;
        }
        let shown = Session::shown(state).filter(|_| control == Control::Play).and_then(|play| {
            let track = play.song()?.clone();
            let page = play.page().map(str::to_owned);
            let (all, mixed) = (whole(&play), state.player.goes_shuffled(&play));
            let mut start = self.resolve(state, play)?;
            start.come_from(state, page, all);
            self.mixing.sent(mixed);
            start.start.position_ms = Some(state.player.position_ms(state.now) as u32).filter(|position| *position > 0);
            Some((track, start.start))
        });
        self.commanded();
        self.worker.send(Job::Wake { device: self.last.clone(), control, shown });
    }

    /// The song on the bar, as it would be picked on the page it plays from.
    fn shown(state: &State) -> Option<Play> {
        let track = state.player.track.clone()?;
        Some(match state.player.context.clone() {
            Some(context) => Play::InContext { context, track, index: None },
            None => Play::Track(track),
        })
    }

    /// Several devices are there, and nothing says which of them `command` is for, or the newest
    /// start. The list of them opens, and until one is chosen the bar shows what it did before.
    fn ask_where(&mut self, state: &mut State, command: Option<Control>) -> bool {
        let undecided = command.map(Undecided::Command).or_else(|| self.newest.take().map(Undecided::Start));
        let opens = state.can_connect() && !state.away();
        let Some(undecided) = undecided.filter(|_| opens) else {
            return self.settled(state, Err(ApiError::Http { status: 404, message: String::new() }));
        };
        self.picked = None;
        if self.commands == 0 && !self.playing_here && self.aside.is_none() {
            self.seen.show(state);
        }
        state.toolbar.close();
        state.toolbar.open = Some(ConnectSection::Devices);
        state.connect.choosing = true;
        self.undecided = Some(undecided);
        true
    }

    /// The device that was chosen is the last one now, which is where this goes.
    fn decided(&mut self, state: &mut State, undecided: Undecided) {
        state.connect.choosing = false;
        match undecided {
            Undecided::Start(play) => self.play(state, play),
            Undecided::Command(control) => self.wake_for(state, control),
        }
    }

    /// `device` is where the next start goes when none is active.
    fn remember(&mut self, device: &str) {
        if self.last.as_deref() != Some(device) {
            self.last = Some(device.to_owned());
            self.vault.save_later(DEVICE, &self.last);
        }
    }

    // MARK: Starting something

    /// Starts a song of Queue, in the list it comes from where that is known.
    fn play_queued(&mut self, state: &mut State, position: usize) {
        let Some(queue) = self.panel.start(state, position) else { return };
        if let Some(play) = self.of_its_list(state, position) {
            return self.play_or(state, play, Some(queue));
        }
        if let Some(here) = self.here.as_mut().filter(|_| self.playing_here) {
            let picked = state.connect.queue[position].clone();
            here.start(state, request_here(queue, Some(&picked), &[], false), Some(&picked), None);
        } else if self.panel.play(state, &self.worker, position, self.last.clone()) {
            self.hushed = None;
            self.commanded();
        } else {
            return;
        }
        self.waiting = None;
        self.ahead.forget(state.now);
    }

    fn play(&mut self, state: &mut State, play: Play) {
        self.play_or(state, play, None);
    }

    /// `instead` is started where Spotify won't start `play`, which wasn't picked on its page and may be gone from it.
    fn play_or(&mut self, state: &mut State, play: Play, instead: Option<PlaybackStart>) {
        self.take_back(state);
        (self.waiting, self.early) = (None, None);
        (self.undecided, state.connect.choosing) = (None, false);
        self.hushed = None;
        self.ahead.forget(state.now);
        let picked = play.song().cloned();
        if self.starting() {
            self.held = Some(play);
            Session::pick(state, picked);
            return;
        }
        // Liked Songs plays as the rows that are here, so with the last of them picked
        // the music would run out a few songs later: the next rows come first.
        // Mixed, they are from all over the list.
        let mixed = state.player.goes_shuffled(&play);
        if !mixed && self.lists.get(Shown::SONGS).is_some_and(|listed| listed.is_near_end(&play)) {
            self.put_off(state, play, PICK_PATIENCE);
            self.load_more(state, Shown::SONGS, false);
            return;
        }
        // On Home such a song can be pressed before any of them are here.
        let lacks = |listed: &Listed| listed.list.entries().is_empty() && !listed.is_whole();
        let liked = matches!(&play, Play::InContext { context, .. } if context == Shown::SONGS);
        if liked && self.lists.get(Shown::SONGS).is_none_or(lacks) {
            self.put_off(state, play, PICK_PATIENCE);
            self.expect(state, &Route::Songs);
            return;
        }
        if liked && mixed && self.strew() {
            self.put_off(state, play, COMPANY_PATIENCE);
            return;
        }
        // An artist's page does too, and has ten songs at first.
        if let Some(artist) = self.runs_out(state, &play) {
            self.put_off(state, play, COMPANY_PATIENCE);
            self.find_company(state, &artist);
            return;
        }
        self.begin(state, play, instead);
    }

    /// Shows what was picked and starts it once it is known what comes after it, or in
    /// `patience` seconds with what is here.
    fn put_off(&mut self, state: &mut State, play: Play, patience: f64) {
        let picked = play.song().cloned();
        self.picked = picked.as_ref().map(|_| Picked::until(state.now + PICK_PATIENCE));
        if let (Some(here), Some(song)) = (self.here.as_mut().filter(|_| self.playing_here), &picked) {
            here.expect(song);
        }
        Session::pick(state, picked);
        self.waiting = Some((play, state.now + patience));
    }

    /// What comes after a song that was picked in `list` is here, or won't come.
    fn follow_on(&mut self, state: &mut State, list: &str) {
        let Some((play, _)) = self.waiting.as_ref().filter(|(play, _)| play.page() == Some(list)) else { return };
        let mixed = state.player.goes_shuffled(play);
        if !mixed && self.lists.get(list).is_some_and(|listed| listed.is_near_end(play)) {
            self.load_more(state, list, false);
        } else if !(mixed && list == Shown::SONGS && self.strew_on(state)) {
            self.go_ahead(state);
        }
    }

    fn go_ahead(&mut self, state: &mut State) {
        if let Some((play, _)) = self.waiting.take() {
            self.begin(state, play, None);
        }
    }

    fn begin(&mut self, state: &mut State, play: Play, instead: Option<PlaybackStart>) {
        let picked = play.song().cloned();
        let newest = (!self.playing_here).then(|| play.clone());
        let (page, asked) = (play.page().map(str::to_owned), play.shuffled());
        let (all, mixed) = (whole(&play), state.player.goes_shuffled(&play));
        let Some(start) = self.resolve(state, play) else {
            // It may have been shown already, while the engine started.
            match &mut self.here {
                Some(here) if self.playing_here => here.show(state),
                _ => self.seen.show(state),
            }
            Session::say(state, "Your library is still loading. Try again in a moment.".into());
            return;
        };
        let shuffle = state.player.shuffles(page.as_deref(), asked);
        start.come_from(state, page, all);
        self.mixing.sent(mixed);
        let Start { start, fallback } = start;
        let fallback = fallback.or(instead.filter(|_| start.context_uri.is_some()));
        if let Some(here) = self.here.as_mut().filter(|_| self.playing_here) {
            let rows = start.context_uri.as_deref().and_then(|list| state.entries(list)).unwrap_or_default();
            let mut request = request_here(start, picked.as_ref(), rows, mixed);
            if request.tracks.is_none() && picked.is_some() {
                request.tracks = fallback.and_then(|queue| queue.uris);
            }
            here.start(state, request, picked.as_ref(), shuffle);
            return;
        }
        self.picked = picked.as_ref().map(|_| Picked::until(state.now + PICK_PATIENCE));
        let there = self.device.is_some().then_some(state.player.transport);
        Session::pick(state, picked);
        if let (Some(shuffle), Some(shown)) = (shuffle, &mut state.player.transport.shuffle) {
            *shown = shuffle;
        }
        self.commanded();
        self.starts += 1;
        self.newest = newest;
        self.worker.send(Job::Play { start, fallback, shuffle, there, last: self.last.clone() });
    }

    /// The picked song is shown at once, loading, until whatever plays it reports it.
    fn pick(state: &mut State, picked: Option<Track>) {
        let now = state.now;
        let player = &mut state.player;
        match picked {
            // It has been on the bar since it was pressed, while it waited for the ones after it.
            Some(track) if player.transport.playback == Playback::Loading && player.track.as_ref().is_some_and(|shown| shown.uri == track.uri) => {}
            Some(track) => {
                player.track = Some(track);
                player.generation += 1;
                player.lyrics = Lyrics::None;
                player.clock = Clock { position_ms: 0.0, at: now, running: false };
                player.transport.playback = Playback::Loading;
            }
            None if player.track.is_some() => player.transport.playback = Playback::Loading,
            None => {}
        }
        player.notice = None;
    }

    /// The context Liked Songs plays as, once the account is known.
    fn liked_context(&self) -> Option<String> {
        self.library.profile().map(|profile| uri::liked_songs(&profile.id))
    }

    fn resolve(&self, state: &State, play: Play) -> Option<Start> {
        let mixed = state.player.goes_shuffled(&play);
        let alone = |track: Track| Start { start: request(None, Some(vec![track.uri]), None), fallback: None };
        Some(match play {
            Play::Track(track) => alone(track),
            // An order the service doesn't know goes as a list.
            Play::Among { songs, at: place, track, .. } => {
                if songs.len() < 2 || songs.get(place) != Some(&track.uri) {
                    return Some(alone(track));
                }
                let (songs, position) = part(&songs, place, mixed);
                Start { start: request(None, Some(songs), at(position)), fallback: None }
            }
            Play::Context { uri, .. } if uri == Shown::SONGS => {
                // Should Spotify not take the collection as a context, or not say whose it is: the songs
                // loaded so far.
                let loaded = Some(self.liked_songs(mixed)).filter(|songs| !songs.is_empty());
                let fallback = loaded.map(|songs| request(None, Some(part(&songs, 0, mixed).0), at(0)));
                let (start, fallback) = match self.liked_context() {
                    Some(context) => (request(Some(context), None, None), fallback),
                    None => (fallback.filter(|_| self.parts == 0)?, None),
                };
                Start { start, fallback }
            }
            Play::Context { uri, .. } => Start { start: request(Some(uri), None, None), fallback: None },
            // Liked Songs can't be started at a song as a context: the songs around it go instead, or some of them all.
            Play::InContext { context, track, .. } if context == Shown::SONGS => {
                let mut songs = self.liked_songs(mixed);
                let place = songs.iter().position(|song| *song == track.uri).unwrap_or_else(|| {
                    // Further down than the ones that are here, or unliked since: they come after it.
                    songs.insert(0, track.uri.clone());
                    0
                });
                if songs.len() < 2 {
                    return Some(alone(track));
                }
                let (songs, position) = part(&songs, place, mixed);
                Start { start: request(None, Some(songs), at(position)), fallback: None }
            }
            // An album and a playlist start at the song's address: a place is another song's as soon as the list
            // has been changed, here or on a phone. But where a playlist has the song twice, that is the first.
            Play::InContext { context, track, index } if PlaybackStart::takes_offset(&context) => {
                let place = index.zip(self.lists.get(&context)).and_then(|(index, listed)| {
                    let same = |entry: &tint_web::TrackEntry| entry.track.uri == track.uri;
                    let rows = listed.list.entries();
                    let copy = rows.get(index).is_some_and(same) && rows[..index].iter().any(same);
                    // Rows that aren't songs were left out of the page and still count in Spotify's list.
                    listed.list.positions().get(index).copied().filter(|_| copy)
                });
                let offset = place.map_or(Some(Offset { uri: Some(track.uri), position: None }), at);
                Start { start: request(Some(context), None, offset), fallback: None }
            }
            // An artist takes no place to start at: the page's songs go as a list, and what is
            // known of their albums after them.
            Play::InContext { context, track, index } => {
                let rows = state.entries(&context).unwrap_or_default();
                let mut songs: Vec<(usize, &str)> = rows.iter().enumerate().filter(|(_, entry)| entry.track.playable).map(|(row, entry)| (row, entry.track.uri.as_str())).collect();
                let chosen = songs.iter().position(|(row, uri)| Some(*row) == index && *uri == track.uri).or_else(|| songs.iter().position(|(_, uri)| *uri == track.uri));
                songs.extend(self.beyond(&context, rows).map(|uri| (usize::MAX, uri)));
                let album = track.album.as_ref().and_then(|album| album.uri.clone());
                match (chosen, album) {
                    (Some(chosen), _) if songs.len() > 1 => {
                        let (songs, position) = part(&songs, chosen, mixed);
                        Start { start: request(None, Some(songs.into_iter().map(|(_, uri)| uri.to_owned()).collect()), at(position)), fallback: None }
                    }
                    // It isn't on their page, or that hasn't been here: the song's own album goes on after it.
                    (_, Some(album)) => {
                        let offset = Some(Offset { uri: Some(track.uri), position: None });
                        Start { start: request(Some(album), None, offset), fallback: None }
                    }
                    _ => alone(track),
                }
            }
        })
    }

    /// Takes an artist off Home's top artists, or puts them back. Spotify's own
    /// ranking can't be changed.
    fn hide(&mut self, state: &mut State, artist: &str, hidden: bool) {
        if hidden {
            let Some(artist) = self.library.top_artists().iter().find(|known| known.uri == artist).cloned() else { return };
            self.library.hide(&artist);
        } else {
            self.library.unhide(artist);
        }
        self.vault.save_later(PREFS, self.library.prefs());
        state.library.hidden = catalog::hidden(&self.library);
        self.publish(state, LibraryChanges::TOP_ARTISTS);
    }

    // MARK: Liked

    /// Answers what the rows in sight asked: whether their songs are kept, and where.
    /// What nobody knows is asked of Spotify together, a moment later.
    fn tell_saved(&mut self, state: &mut State) -> bool {
        let mut changed = false;
        for song in state.saved.take_wanted() {
            if self.show_kept(state, &song) {
                changed = true;
            } else if state.now >= self.liked_rest {
                self.library.request_liked_state(&song, Instant::now());
            }
        }
        if self.liked_due.is_none() && self.library.liked_deadline().is_some() {
            self.liked_due = Some(state.now + tint_web::Library::LIKED_DELAY.as_secs_f64());
        }
        if self.liked_due.is_some_and(|due| state.now >= due) {
            self.check_liked();
        }
        changed
    }

    /// Asks about the songs that wait for it, now.
    fn check_liked(&mut self) {
        self.liked_due = None;
        if let Some(check) = self.library.next_liked_check(Instant::now() + tint_web::Library::LIKED_DELAY) {
            self.checking = check.uris().to_vec();
            self.worker.send(Job::LikedCheck(check));
        }
    }

    /// A song has started. It has no company to wait for: whether it is liked is asked at once.
    fn follow(&mut self, state: &State) {
        // Nobody sees it in a hidden window. The song isn't marked as looked up either: the one that is on
        // when the window comes back is asked about then.
        if !self.visible {
            return;
        }
        // The one Tint was closed on waits until it is known what is on now: that is asked first, and
        // one question waits for the other.
        if self.followed == Some(state.player.generation) || self.was.is_some() && !self.told {
            return;
        }
        self.followed = Some(state.player.generation);
        let Some(song) = state.player.track.as_ref().map(|track| track.uri.as_str()) else { return };
        if self.library.is_liked(song).is_none() && state.now >= self.liked_rest {
            self.library.request_liked_state(song, Instant::now());
            self.check_liked();
        }
    }

    /// Music plays from a playlist or an album: it goes to the top of the ones used last.
    fn date(&mut self, state: &mut State) {
        let player = &state.player;
        if self.dated == Some(player.generation) || self.aside.is_some() || player.transport.playback != Playback::Playing {
            return;
        }
        let context = player.context.as_deref();
        let Some(id) = context.and_then(|context| uri::id(context, Kind::Playlist).or_else(|| uri::id(context, Kind::Album))).map(str::to_owned) else { return };
        self.dated = Some(player.generation);
        self.used(state, &id);
    }

    // MARK: Answers

    fn arrived(&mut self, state: &mut State, loaded: Loaded) -> bool {
        match loaded {
            Loaded::Part(part) => {
                let known: HashSet<String> = self.library.playlists().iter().map(|playlist| playlist.id.clone()).collect();
                let used = self.library.recents().clone();
                let made: Vec<_> = self.made.iter().filter_map(|id| self.library.playlist(id).cloned()).collect();
                let changes = self.library.apply(part);
                if changes.intersects(LibraryChanges::PLAYLISTS) {
                    for playlist in made {
                        if self.library.playlist(&playlist.id).is_none() {
                            self.library.add_playlist(playlist, unix_now());
                        }
                    }
                    self.call_again();
                }
                if changes.intersects(LibraryChanges::ERROR) {
                    self.failed = self.library.load_error().cloned();
                }
                // Made or followed somewhere else since: Spotify doesn't say when, and it would stand
                // under all that were ever played.
                if !known.is_empty() && changes.intersects(LibraryChanges::PLAYLISTS) {
                    let new = self.library.playlists().iter().filter(|playlist| !known.contains(&playlist.id));
                    for id in new.map(|playlist| playlist.id.clone()).collect::<Vec<_>>() {
                        self.library.note_used(&id, unix_now());
                    }
                }
                if *self.library.recents() != used {
                    self.vault.save_later(RECENTS, self.library.recents());
                }
                // The list itself, and not the songs played last, which can put it in another order.
                if changes == LibraryChanges::SAVED_ALBUMS && self.library.saved_albums_state() == SavedAlbumsState::Loaded {
                    self.albums.arrived();
                    self.judge_albums();
                }
                self.parts = self.parts.saturating_sub(1);
                if self.parts == 0 {
                    self.made.clear();
                    self.forget_names();
                }
                self.dusty &= !changes.intersects(LibraryChanges::RECENT);
                self.publish(state, changes);
                if changes.intersects(LibraryChanges::RECENT) {
                    self.offer(state);
                }
                // Whose playlist it is says whether an open one can be changed.
                if changes.intersects(LibraryChanges::PLAYLISTS | LibraryChanges::PROFILE) {
                    self.renamed(state);
                    self.review_all(state);
                }
                if self.parts == 0 && std::mem::take(&mut self.again) {
                    self.reload(state);
                }
            }
            Loaded::Playlist(key, playlist) => return self.looked_up(state, key, playlist),
            Loaded::Items(key, serial, request, page) => {
                let Some(listed) = self.awaited(&key, serial) else { return false };
                let added = listed.list.finish_playlist(request, page.map(|page| ending(page, request)));
                self.landed(state, &key, added);
            }
            Loaded::Saved(serial, request, page) => {
                let Some(listed) = self.awaited(Shown::SONGS, serial) else { return false };
                let added = listed.list.finish_saved(request, page.map(|page| ending(page, request)));
                self.liked_more(state, added);
            }
            Loaded::KeptItems(key, serial, request, songs) => return self.recalled_items(state, key, serial, request, songs),
            Loaded::KeptSaved(serial, request, songs) => return self.recalled_songs(state, serial, request, songs),
            Loaded::Version(asked, answer) => return self.versioned(state, asked, answer),
            Loaded::Newest(serial, reopened, page) => return self.renewed(state, serial, reopened, page),
            Loaded::LikedCount(count) => {
                // Without it the sheet's row says nothing of how many there are.
                self.library.set_liked_total(count.ok().flatten());
                return self.place(state);
            }
            Loaded::Likes(answer) => self.likes_settled(state, answer),
            Loaded::NewestAlbum(newest) => self.compare_albums(state, newest),
            Loaded::Followed(artists) => self.artists_read(state, artists),
            Loaded::Follows(artist, followed) => return self.follows(state, &artist, followed),
            Loaded::Allowed(ticket, answer) => return self.allowed(state, ticket, answer),
            Loaded::CoverRead(ticket, image) => return self.cover_read(state, ticket, image),
            Loaded::CoverSaved(ticket, result) => return self.cover_saved(state, ticket, result),
            Loaded::Songs(id, version, songs) => return self.read(state, id, version, songs),
            Loaded::Made(made, said, together) => self.made(state, *made, said, &together),
            Loaded::Album(key, page) => return self.paged(state, key, page.as_ref().map(catalog::album)),
            Loaded::Artist(key, page) => return self.artist(state, key, page),
            Loaded::FirstAlike(key, cards) => return self.found_first_alike(state, key, cards),
            Loaded::Alike(key, cards) => return self.found_alike(state, key, cards),
            Loaded::Kept(kept) => return self.recalled(state, *kept),
            Loaded::Releases(artist, kind, from, answer) => return self.released(state, &artist, kind, from, answer),
            Loaded::Release(artist, release, page) => return self.sung(state, &artist, release, page),
            Loaded::Popular(key, found) => return self.popular(state, &key, found),
            Loaded::Strewn(pages) => return self.strewn(state, pages),
            Loaded::Company(key, popular, albums) => return self.joined(state, &key, popular, albums),
            Loaded::Search(request, answer) => {
                if let Err(error) = &answer { self.heard(error); }
                return self.queries.finish(state, request, answer);
            }
            Loaded::Ranking(range, answer) => {
                self.rankings[range as usize].loading = false;
                let shown = &mut state.stats.rankings[range as usize];
                match answer {
                    Ok((artists, songs)) => {
                        *shown = Loadable::Ready(catalog::ranking(&artists, &songs));
                        self.rankings[range as usize].loaded = Some(state.now);
                    }
                    Err(error) => {
                        // An old ranking says more than why there is no new one.
                        if shown.ready().is_none() {
                            *shown = Loadable::Failed(connect::message(&error));
                        }
                        self.heard(&error);
                    }
                }
            }
            Loaded::Played(mut home, recent) => {
                // Spotify is being asked again, or has answered since.
                if self.parts > 0 || state.library.home.ready().is_some() {
                    return false;
                }
                home.recent = recent;
                state.library.home = match &home.note {
                    Some(words) if home.recent.is_empty() => Loadable::Failed(words.clone()),
                    _ => Loadable::Ready(*home),
                };
                self.offer(state);
            }
            Loaded::AlbumOf(track, album) => {
                // Another was asked for since, or the listener has gone on somewhere else.
                let Some((_, page)) = self.asked_album.take_if(|(asked, _)| *asked == track) else { return false };
                if state.nav.service() != Service::Spotify || *state.nav.current() != page {
                    return false;
                }
                match album {
                    Ok(album) => return album.is_some_and(|album| state.nav.open(&album)),
                    Err(error) => {
                        self.heard(&error);
                        state.say(connect::message(&error), true);
                    }
                }
            }
        }
        true
    }

    /// Shows the parts of the library that an answer changed.
    fn publish(&mut self, state: &mut State, changes: LibraryChanges) {
        state.library.used = self.uses();
        let shown = &mut state.library;
        if changes.intersects(LibraryChanges::CONNECTION) {
            self.expired.store(true, Ordering::Release);
        }
        if changes.intersects(LibraryChanges::PROFILE) {
            shown.profile = self.library.profile().map(catalog::profile);
        }
        if changes.intersects(LibraryChanges::PLAYLISTS) {
            let playlists = catalog::playlists(&self.library);
            let before: HashMap<_, _> = shown.playlists.ready().into_iter().flatten().map(|card| (&card.uri, &card.art)).collect();
            for card in &playlists {
                if before.get(&card.uri).is_some_and(|old| **old != card.art) {
                    shown.uploaded.remove(&card.uri);
                }
                if let (Some(Some(before)), Some(art)) = (before.get(&card.uri), &card.art) {
                    state.art.stand_in(before, art);
                }
            }
            shown.playlists = Loadable::Ready(playlists);
        }
        // Whose playlist it is says whether it can be changed, so both answers bear on it.
        if changes.intersects(LibraryChanges::PLAYLISTS | LibraryChanges::PROFILE) {
            shown.editable = catalog::editable(&self.library);
            self.place(state);
            self.read_on(state);
        }
        let shown = &mut state.library;
        if changes.intersects(LibraryChanges::SAVED_ALBUMS) {
            self.albums_moved = None;
            let used = |album: &str| self.library.album_used(uri::id(album, Kind::Album)?);
            shown.albums = match self.library.saved_albums_state() {
                SavedAlbumsState::Loaded => Loadable::Ready(self.albums.over(catalog::saved_albums(&self.library), used)),
                SavedAlbumsState::Failed => Loadable::Failed(NO_ALBUMS.into()),
                SavedAlbumsState::Loading => Loadable::Loading,
            };
        }
        // Home waits for all four answers: filling in shelf by shelf, it would move under the pointer.
        if self.parts > 0 {
            return;
        }
        // With all four in, what isn't there isn't on its way either. An account can
        // answer with its name and without its playlists, and albums that fail a
        // second time are no change the library speaks of.
        let trouble = self.library.load_error().map(connect::message);
        if let Some(words) = trouble.as_ref().filter(|_| shown.playlists.ready().is_none()) {
            shown.playlists = Loadable::Failed(words.clone());
        }
        if shown.albums.ready().is_none() && self.library.saved_albums_state() == SavedAlbumsState::Failed {
            shown.albums = Loadable::Failed(NO_ALBUMS.into());
        }
        // Only an account that didn't answer at all leaves nothing to build Home from.
        let refused = trouble.filter(|_| self.library.profile().is_none());
        let mut home = if refused.is_some() { Home { note: refused, ..Home::default() } } else {
            catalog::home(&self.library, shown.albums.ready().map_or(&[], Vec::as_slice))
        };
        // The library doesn't tell songs it was refused from there being none.
        if home.recent.is_empty() {
            let Loadable::Ready(before) = &mut shown.home else {
                // The page goes on waiting for the few milliseconds the history takes.
                let history = self.history.clone();
                self.run(move |_| {
                    let plays = history.ask(Duration::from_secs(5), |history| history.plays()).unwrap_or_default();
                    Loaded::Played(Box::new(home), catalog::played(&plays))
                });
                return;
            };
            // Those that are up stay.
            home.recent = std::mem::take(&mut before.recent);
        }
        shown.home = Loadable::Ready(home);
    }

    // MARK: Each frame

    /// The start of a frame: takes in what the other threads brought.
    pub fn poll(&mut self, state: &mut State) -> bool {
        let back = state.visible && !self.visible;
        self.visible = state.visible;
        // Home may have been left open for days.
        // And an album may have been saved on a phone meanwhile.
        // Under the player, and behind YouTube Music, nobody sees that: the library is many requests, so it is
        // looked at once it is in front. Only a return owes that look, or each closing of the player would ask.
        self.owed |= back;
        let front = state.nav.service() == Service::Spotify && state.nav.surface() == Surface::Library;
        let left = (self.owed && self.visible && front).then(|| state.nav.current().clone());
        if left.is_some() {
            self.owed = false;
        }
        let mut changed = left.is_some();
        match left {
            Some(route @ (Route::Home | Route::Albums | Route::Artists)) => self.show(state, &route),
            // Nothing is asked about them behind a hidden window.
            Some(Route::Artist(id)) => self.look_at_artist(state, &id, false),
            _ => changed = false,
        }
        if self.visible && let Some(request) = self.queries.poll(state.now) {
            self.search(request);
        }
        while let Ok(loaded) = self.loaded.try_recv() {
            #[cfg(test)]
            if !matches!(loaded, Loaded::Made(..) | Loaded::Kept(..) | Loaded::FirstAlike(..)) {
                self.taken += 1;
            }
            changed |= self.arrived(state, loaded);
        }
        if self.waiting.as_ref().is_some_and(|(_, until)| state.now >= *until) {
            self.go_ahead(state);
            changed = true;
        }
        while let Ok(reply) = self.worker.replies.try_recv() {
            changed |= self.replied(state, reply);
        }
        if self.sight.due.is_some_and(|due| state.now >= due) {
            self.sing(state);
        }
        changed |= self.follow_engine(state);
        self.follow(state);
        self.date(state);
        if self.albums_moved.as_ref().is_some_and(|on| on != state.nav.current()) {
            self.publish(state, LibraryChanges::SAVED_ALBUMS);
            changed = true;
        }
        changed |= self.tell_saved(state);
        // The words of a song that has just come may be on their way as those of the next one:
        // they are taken over before the next one is another.
        // Behind a hidden window they are looked up only for a page that has them on it. Any other catches up with
        // the song that is on by then before its next picture.
        if state.visible || state.has_words() {
            changed |= self.words.poll(&mut state.player);
        }
        changed |= self.widen(state);
        self.look_ahead(state);
        if self.undecided.is_some() && state.toolbar.open != Some(ConnectSection::Devices) {
            // The list was closed again without an answer.
            (self.undecided, state.connect.choosing) = (None, false);
        }
        changed |= self.panel.sync(state, &self.worker);
        changed |= self.covers.poll(state);
        if let Some((covers, answers)) = self.covers.first_page(state).zip(self.answers.as_ref()) {
            answers.set_first_page(covers);
        }
        if self.looks() && state.now >= self.next_read {
            self.reading = true;
            self.worker.send(Job::Read(self.ticket));
        }
        self.keep_searches(state);
        self.keep_song(state, false);
        changed
    }

    /// Notes the song on the bar, for the next start to begin with: as another comes on, as it starts
    /// and stops, and as Tint is `closing`, since where it was is noted with it.
    pub fn keep_song(&mut self, state: &State, closing: bool) {
        let player = &state.player;
        let Some((answers, track)) = self.answers.as_ref().zip(player.track.as_ref()) else { return };
        // It is another service's, or the one that is noted already.
        if self.aside.is_some() || self.is_as_it_was(state) {
            return;
        }
        let cover = track.art.as_ref();
        let (running, palette) = (player.clock.running, cover.and_then(|cover| state.art.palette(cover)).copied());
        if !closing && self.noted.as_ref().is_some_and(|(noted, ran, coloured)| (*ran, *coloured) == (running, palette.is_some()) && noted == track) {
            return;
        }
        self.noted = Some((track.clone(), running, palette.is_some()));
        let side = cover.and_then(|cover| state.art.side(cover));
        if let Some(left) = on_the_bar(state) {
            let (Transport { shuffle, repeat, .. }, volume) = (player.transport, player.volume_available.then_some(player.volume));
            let (at, shuffled) = (tint_history::now() as i64, player.shuffled.clone());
            answers.set_song(&Song { left, at, side, palette, shuffle, shuffled, repeat, volume });
        }
    }

    /// Keeps what was searched for when it is another list than the one that was kept last.
    pub fn keep_searches(&mut self, state: &State) {
        let history = &state.search.history;
        if self.searches != history.revision() {
            self.searches = history.revision();
            self.vault.save_later(SEARCHES, &history.past());
        }
    }

    fn replied(&mut self, state: &mut State, reply: Reply) -> bool {
        let now = state.now;
        match reply {
            Reply::Panel(ticket, result) => {
                if let Err(error) = &result {
                    self.heard(error);
                }
                state.connect.chosen.clone_from(&self.last);
                self.panel.receive(state, ticket, result)
            }
            Reply::Transferred(ticket, device, result) => {
                self.answered(now);
                if result.is_ok() {
                    // With nothing playing, Spotify doesn't call it the active one after that.
                    self.remember(&device);
                    state.connect.chosen = Some(device);
                }
                self.pressed(state, ticket, result)
            }
            Reply::Queued(ticket, result) => {
                self.answered(now);
                self.pressed(state, ticket, result)
            }
            Reply::Several(command) => {
                self.answered(now);
                if command.is_none() {
                    self.starts -= 1;
                    if self.starts > 0 {
                        // Something else was picked since, which has an answer of its own.
                        return false;
                    }
                }
                self.ask_where(state, command)
            }
            Reply::Played(result) => {
                self.answered(now);
                self.starts -= 1;
                if self.starts > 0 {
                    // Something else was picked since, and the bar shows that.
                    if let Err(error) = &result {
                        self.heard(error);
                    }
                    return false;
                }
                self.newest = None;
                self.settled(state, result)
            }
            Reply::Controlled(result) => {
                self.answered(now);
                self.settled(state, result)
            }
            Reply::Volume(result) => {
                self.answered(now);
                match self.volume_next.take() {
                    // The level the drag has reached since goes next; the look waits for the last.
                    Some((device, percent)) => {
                        self.commanded();
                        self.worker.send(Job::Volume(device, percent));
                    }
                    None => self.volume_busy = false,
                }
                self.settled(state, result)
            }
            Reply::Read(ticket, result) => {
                self.reading = false;
                // Asked before a command that has since been sent, it shows what the
                // command changed; asked before this computer took over, another device.
                if ticket != self.ticket {
                    return false;
                }
                self.look(state, result)
            }
            Reply::Left(result) => {
                let snapshot = match result {
                    Ok(snapshot) => snapshot,
                    Err(error) => {
                        self.heard(&error);
                        None
                    }
                };
                self.asked_left = false;
                self.told = true;
                let left = snapshot.and_then(|snapshot| snapshot.left());
                let last = self.last_played(state);
                self.was.take_if(|_| left.is_some() || !self.dusty);
                let Some(here) = &mut self.here else { return false };
                here.offer(last);
                if let Some(left) = left {
                    here.resume(left);
                }
                let shows = self.playing_here && self.aside.is_none();
                if shows {
                    here.show(state);
                }
                shows
            }
            Reply::Ahead(question, result) => {
                if let Err(error) = &result {
                    self.heard(error);
                }
                self.ahead.answered(now, question, result);
                false
            }
            Reply::LinedUp(result) => {
                self.answered(now);
                self.ahead.grown(now);
                if let Err(error) = &result {
                    self.heard(error);
                }
                self.lined_up(state, result.map_err(|error| connect::player_message(&error)));
                true
            }
            Reply::LikedCheck(check, mut answer) => {
                let asked = check.uris().to_vec();
                // Rows that are drawn again ask again: not at once, or a service that turns requests
                // away, or says nothing of some of them, would get one for every frame.
                let wait = match &mut answer {
                    Ok(flags) => {
                        let all = flags.len() == asked.len();
                        flags.retain(|(song, _)| self.checking.contains(song));
                        (!all).then_some(LIKED_REST)
                    }
                    Err(ApiError::RateLimited { retry_after }) => Some(retry_after.max(LIKED_REST)),
                    Err(error) => {
                        self.heard(error);
                        Some(LIKED_REST)
                    }
                };
                if let Some(wait) = wait {
                    self.liked_rest = now + wait;
                }
                self.library.finish_liked_check(check, answer);
                self.check_liked();
                asked.iter().fold(false, |changed, song| changed | self.show_kept(state, song))
            }
        }
    }

    /// How a press in the Queue or Devices panel ended. The panel says so itself, unless it has been
    /// closed since or is another song's by now.
    fn pressed(&mut self, state: &mut State, ticket: u64, result: Result<(), ApiError>) -> bool {
        if self.panel.current(state, ticket) {
            self.panel.finish(state, &self.worker, result);
            return true;
        }
        // Where something else was picked since, the bar shows that.
        self.starts == 0 && self.refused(state, result)
    }

    /// A command that was shown ahead of its answer has it. Unless more of them are on their
    /// way, the bar shows how it is now, or goes back to how it was.
    fn settled(&mut self, state: &mut State, result: Result<(), ApiError>) -> bool {
        if self.commands == 0 && !self.playing_here && self.aside.is_none() {
            match result {
                Ok(()) => self.seen = Seen::of(state),
                Err(_) => self.seen.show(state),
            }
        }
        self.refused(state, result)
    }

    /// A command Spotify refused: what was shown ahead of it is wrong, so the
    /// player is looked at again at once, and the listener is told why.
    fn refused(&mut self, state: &mut State, result: Result<(), ApiError>) -> bool {
        let Err(error) = result else { return false };
        self.heard(&error);
        self.picked = None;
        self.next_read = state.now;
        self.confirm = false;
        if self.aside.is_some() {
            return false;
        }
        Session::say(state, connect::player_message(&error));
        true
    }

    /// The last song the account played, what from, and how far it was. Where Spotify won't name it,
    /// it is the last one this computer remembers, as on Home.
    fn last_played(&self, state: &State) -> Option<Left> {
        let was = self.was.as_ref();
        // Another may have been played on a phone since the last run, and the first song that is
        // offered stays on the bar.
        if self.dusty {
            return was.map(|was| was.left.clone());
        }
        let recent = self.library.recent().first();
        // Spotify counts a song as played some time after it has begun: the one Tint was closed on
        // may be missing there.
        if let Some(was) = was.filter(|was| recent.and_then(|last| last.played_at).is_none_or(|at| at.unix_seconds() <= was.at)) {
            return Some(was.left.clone());
        }
        if let Some(last) = recent {
            let context = last.context.as_ref().map(|context| context.uri.clone());
            return Some(Left { track: catalog::track(&last.track), context, position_ms: 0.0 });
        }
        let last = state.library.home.ready()?.recent.first()?;
        Some(Left { track: last.track.clone(), context: last.context.clone(), position_ms: 0.0 })
    }

    /// It has just become known. A player with no song shows it, and so does one with the song Tint
    /// was closed on, if that isn't it.
    fn offer(&mut self, state: &mut State) {
        let (last, empty) = (self.last_played(state), (state.player.track.is_none() || self.is_as_it_was(state)) && self.aside.is_none());
        if let Some(here) = self.here.as_mut().filter(|_| !self.asked_left) {
            here.offer(last);
            if self.playing_here && empty {
                here.show(state);
                self.was.take_if(|_| !self.dusty);
            }
        }
        if empty && self.asleep && self.steers() {
            self.rest(state);
        }
    }

    /// The song on the bar is the one Tint was closed on, and may have to give way yet.
    fn is_as_it_was(&self, state: &State) -> bool {
        let on = state.player.track.as_ref().map(|track| &track.uri);
        self.was.as_ref().is_some_and(|was| on == Some(&was.left.track.uri))
    }

    /// Puts a song on the bar that isn't playing.
    fn lay(state: &mut State, song: Left) {
        let player = &mut state.player;
        player.generation += 1;
        player.lyrics = Lyrics::None;
        player.clock = Clock { position_ms: song.position_ms, at: state.now, running: false };
        player.track = Some(song.track);
        player.plays_in(song.context.as_deref());
    }

    /// No device is active. The song that was on stays on the bar, paused, and Play goes on
    /// with it. Where there is none, as when Tint has just been opened, it is the last one
    /// the account played.
    fn rest(&mut self, state: &mut State) {
        let now = state.now;
        state.player.volume_available = false;
        let on = |state: &State| state.player.track.as_ref().map(|track| track.uri.clone());
        if state.player.track.is_none() || self.is_as_it_was(state) {
            let last = self.last_played(state);
            self.was.take_if(|_| !self.dusty);
            match last {
                Some(last) if on(state).as_ref() != Some(&last.track.uri) => Session::lay(state, last),
                None if state.player.track.is_none() => {
                    state.player.clock = Clock::STOPPED;
                    state.player.context = None;
                    state.player.transport.playback = Playback::Unavailable;
                    return;
                }
                _ => {}
            }
        }
        let player = &mut state.player;
        if player.clock.running {
            player.clock = Clock { position_ms: player.position_ms(now), at: now, running: false };
        }
        player.transport.playback = Playback::Paused;
        self.seen = Seen::of(state);
    }

    fn look(&mut self, state: &mut State, result: Result<Option<Box<Snapshot>>, ApiError>) -> bool {
        let now = state.now;
        let snapshot = match result {
            Ok(snapshot) => snapshot.map(|snapshot| *snapshot),
            // What is shown stays: a network that dropped one answer hasn't stopped the music.
            Err(error) => {
                self.heard(&error);
                let pressed = self.early.take().is_some();
                if pressed {
                    state.player.transport.playback = Playback::Paused;
                    Session::say(state, connect::player_message(&error));
                }
                let wait = match error {
                    ApiError::RateLimited { retry_after } => retry_after + 1.0,
                    _ => 0.0,
                };
                self.next_read = now + wait.max(RESTING_EVERY);
                self.ahead.rest(now + wait);
                return pressed;
            }
        };
        self.told = true;
        let mut taken = false;
        if let Some(Picked { until, passed }) = &self.picked {
            if let (Some(snapshot), Some(picked)) = (&snapshot, &mut state.player.track) && let Some(address) = snapshot.address_of(picked) {
                picked.uri = address.to_owned();
                taken = true;
            }
            let on = snapshot.as_ref().and_then(Snapshot::song);
            let other = on.zip(passed.as_ref()).is_some_and(|(on, passed)| !passed.iter().any(|song| song == on));
            // Spotify still has the song before the one just picked.
            if now < *until && !taken && !other {
                self.next_read = now + SETTLE;
                return false;
            }
            self.picked = None;
        }
        let before = face(state);
        // That none is active Spotify says with nothing at all, or with one that isn't.
        self.asleep = snapshot.as_ref().is_none_or(Snapshot::is_asleep);
        // One that sleeps and names no song says nothing of the one that was on.
        let says = snapshot.filter(|snapshot| !self.asleep || snapshot.song().is_some());
        if says.is_some() {
            self.was = None;
        }
        let device = says.and_then(|snapshot| snapshot.publish(state));
        if self.asleep {
            self.rest(state);
        }
        self.seen = Seen::of(state);
        let moved = device != self.device;
        self.device = device;
        if let Some(device) = self.device.clone() {
            self.remember(&device);
        }
        self.hush(state);
        // What an open panel was told right behind the press was still from before it.
        let late = match state.toolbar.open {
            Some(ConnectSection::Queue) => taken,
            Some(ConnectSection::Devices) => moved,
            None => false,
        };
        if late {
            self.panel.refresh(state, &self.worker);
        }
        let player = &state.player;
        // An advert or a podcast comes without a name and has no clock. A song follows it all the same.
        let playing = player.clock.running || player.transport.playback == Playback::Playing;
        let mut wait = if playing { PLAYING_EVERY } else { RESTING_EVERY };
        if player.clock.running && player.duration_ms() > 0.0 {
            // The song's end is a look of its own: the next one has started by then.
            let left = (player.duration_ms() - player.position_ms(now)) / 1000.0;
            wait = wait.min((left + 0.5).max(1.0));
        }
        if std::mem::take(&mut self.confirm) {
            wait = wait.min(CONFIRM);
        }
        self.next_read = now + wait;
        self.catch_up(state);
        late || before != face(state)
    }
}
