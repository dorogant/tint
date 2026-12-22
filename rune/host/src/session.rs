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

mod editing;
mod mix;
mod pages;
mod releases;

use crate::artwork::Covers;
use crate::catalog;
use crate::connect::{self, Job, Panel, Reply, Worker, apart};
use crate::engine::{self, Finder, Found, Missing, Process};
use crate::history::Keeper;
use crate::lyrics::{Source, Words};
use crate::remote::{Control, Remote, Snapshot};
use crate::search::Queries;
use crate::vault::Vault;
use editing::{Edits, Made};
use mix::Mixer;
use pages::{Known, Listed, Version};
use releases::{Front, Sight};
use rune::Waker;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};
use tint_artwork::HttpFetcher;
use tint_mix::{Catalog, ReccoBeats};
use tint_player::PlayRequest;
use tint_ui::app::{Backend, Intent, State};
use tint_ui::model::{Account, Connect, ConnectSection, Home, Library as Shown, Loadable, Lyrics, Play, Recent, ReleaseKind, Secret, Stage, Track};
use tint_ui::navigation::{Route, Service};
use tint_ui::player::{Clock, Notice};
use tint_ui::search::{History, Past};
use tint_ui::settings::Range;
use tint_ui::spotify::Spotify;
use tint_ui::transport::{Command, Playback, Repeat, Transport};
use tint_web::uri::{self, Kind};
use tint_web::{
    Album, AlbumPage, AlbumRef, ApiError, Client, LibraryChanges, LibraryLoaded, LibraryPrefs, Offset, PageRequest, Paging, PlaybackStart, PlaylistItem,
    PlaylistRef, PopularSongs, Recents, SavedAlbumsState, SavedTrack, TopRange, play_rows,
};

#[path = "youtube/aside.rs"]
mod aside;
use aside::Aside;

/// Seconds between looks at what Spotify is playing while a song runs, and
/// while nothing does. Spotify counts requests over a rolling half minute; six
/// to twelve of them is far inside what it allows one listener.
const PLAYING_EVERY: f64 = 5.0;
const RESTING_EVERY: f64 = 10.0;

/// The same with the window out of view, while a mix goes on that has to hear which of
/// its songs is on. Spotify holds the next two, so it can be this late to hear of a skip.
const UNSEEN_EVERY: f64 = 60.0;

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
    pub finder: Finder,
    /// What Tint remembers of the library by itself: hidden artists and pins.
    pub prefs: LibraryPrefs,
    /// And when each playlist was last used, which is their order.
    pub recents: Recents,
    /// What was searched for, the latest first.
    pub searches: Vec<Past>,
    pub vault: Vault,
    /// What was listened to on this computer, for a mix to start from.
    pub history: Keeper,
    /// Who suggests songs for a mix. Only the IDs of songs are sent there.
    pub neighbours: Arc<dyn Catalog>,
}

/// Where those are kept.
const PREFS: &str = "library.json";
const RECENTS: &str = "recents.json";
const SEARCHES: &str = "searches.json";
/// The device that was active last, by Spotify's ID for it.
const DEVICE: &str = "device.json";

impl Setup {
    /// Reads files, so not on the interface's thread.
    pub fn new(client: Client, vault: Vault, history: Keeper) -> Setup {
        let (prefs, recents) = (vault.load(PREFS).unwrap_or_default(), vault.load(RECENTS).unwrap_or_default());
        let (finder, searches) = (engine::soloist(vault.clone()), searches(&vault));
        let neighbours = Arc::new(ReccoBeats::new());
        Setup { client, remote: Remote::spotify(), lyrics: Source::lrclib(), finder, prefs, recents, searches, vault, history, neighbours }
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

/// What a page asked for, as the engine takes it. The picked row's song goes
/// along by name: should Spotify refuse the list, Soloist plays that song alone.
fn request_here(start: PlaybackStart, picked: Option<&Track>) -> PlayRequest {
    let (uri, position) = start.offset.map_or((None, None), |offset| (offset.uri, offset.position));
    let named = position.and_then(|position| start.uris.as_ref()?.get(position).cloned());
    PlayRequest {
        context_uri: start.context_uri,
        tracks: start.uris,
        start_uri: picked.map(|track| track.uri.clone()).or(uri).or(named),
        start_index: position.and_then(|position| i64::try_from(position).ok()),
        position_ms: start.position_ms,
        ..PlayRequest::default()
    }
}

fn stage(session: &tint_player::Session) -> Stage {
    use tint_player::Session;
    match session {
        Session::Connecting => Stage::Starting,
        Session::AwaitingPairing { device_name } => Stage::Pairing(device_name.clone()),
        Session::Connected { .. } => Stage::Ready,
        Session::Failed(message) => Stage::Failed(message.clone()),
        Session::SoloistExpired => Stage::Expired,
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
    /// All the songs of a playlist, and the version they are of.
    Songs(String, Option<String>, Result<Vec<String>, ApiError>),
    /// A change to the library, what is said if it worked, and whether something
    /// made along with it was refused.
    Made(Box<Made>, Option<String>, Arc<AtomicBool>),
    Album(String, Result<AlbumPage, ApiError>),
    Artist(String, Result<Box<Front>, ApiError>),
    /// Ten more of one kind of an artist's releases, from a place on.
    Releases(String, ReleaseKind, usize, Result<Paging<AlbumRef>, ApiError>),
    /// An artist, and one of their releases with its songs, both by address.
    Release(String, String, Result<AlbumPage, ApiError>),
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
    shuffle: Option<bool>,
}

fn request(context: Option<String>, uris: Option<Vec<String>>, offset: Option<Offset>) -> PlaybackStart {
    PlaybackStart { context_uri: context, uris, offset, position_ms: None }
}

fn at(position: usize) -> Option<Offset> {
    Some(Offset { uri: None, position: Some(position) })
}

/// How the other device was when it was last heard of. The bar shows a command before its
/// answer, and goes back to this when nothing comes of it: a look may not come through either.
struct Seen {
    track: Option<Track>,
    context: Option<String>,
    clock: Clock,
    transport: Transport,
    volume: f32,
}

impl Seen {
    fn of(state: &State) -> Seen {
        let player = &state.player;
        Seen { track: player.track.clone(), context: player.context.clone(), clock: player.clock, transport: player.transport, volume: player.volume }
    }

    fn show(&self, state: &mut State) {
        let player = &mut state.player;
        let address = |track: &Option<Track>| track.as_ref().map(|track| track.uri.clone());
        if address(&player.track) != address(&self.track) {
            player.generation += 1;
            player.lyrics = Lyrics::None;
        }
        (player.track, player.context) = (self.track.clone(), self.context.clone());
        (player.clock, player.transport, player.volume) = (self.clock, self.transport, self.volume);
    }
}

/// What of the player a view reads, to tell whether a look changed anything.
fn face(state: &State) -> impl PartialEq + use<> {
    let player = &state.player;
    (player.generation, player.track.is_some(), player.transport, player.clock, player.volume.to_bits(), player.volume_available, player.context.clone())
}

pub struct Session {
    client: Client,
    /// Who asks for the library's answers, one each, and who asks for what is searched for.
    askers: Vec<Client>,
    seeker: Client,
    /// For what `client` doesn't ask. The worker and the thread that makes changes have their own.
    remote: Remote,
    /// For what an artist put out, with a wait of its own.
    discography: Remote,
    wake: Waker,
    worker: Worker,
    loads: Sender<Loaded>,
    loaded: Receiver<Loaded>,
    library: tint_web::Library,
    queries: Queries,
    /// Which of the lists of what was searched for is kept, by `History::revision`.
    searches: u64,
    /// Parts of the library still to answer before Home is whole.
    parts: usize,
    /// When the library was last asked for: on the app clock, which stands still while the
    /// computer sleeps, and in seconds since 1970.
    refreshed: (f64, f64),
    rankings: [Ranked; Range::ALL.len()],
    lists: HashMap<String, Listed>,
    /// The artists whose pages are kept, to find more of their songs and releases by.
    artists: HashMap<String, Known>,
    /// The releases whose songs are wanted.
    sight: Sight,
    serial: u64,
    /// The pages kept, the one shown longest ago first.
    kept: Vec<String>,
    /// The collection the library is showing.
    showing: Option<String>,
    edits: Edits,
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
    /// Until when the song just picked is shown whatever Spotify says.
    picked: Option<f64>,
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
    /// them: one near the end of what has loaded of Liked Songs, or one of an artist's.
    waiting: Option<(Play, f64)>,
    /// Another service has the sound, and the bar with it.
    aside: Option<Aside>,
    mixer: Mixer,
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
    }
}

impl Session {
    pub fn start(setup: Setup, state: &mut State, wake: Waker) -> Session {
        let covers = Covers::new(HttpFetcher::new, wake.clone());
        Session::open(setup, covers, state, wake)
    }

    pub fn open(setup: Setup, covers: Covers, state: &mut State, wake: Waker) -> Session {
        let Setup { client, remote, lyrics, finder, prefs, recents, searches, vault, history, neighbours } = setup;
        state.search.history = History::of(searches);
        let expired = Arc::new(AtomicBool::new(false));
        let (flag, heard) = (expired.clone(), wake.clone());
        client.tokens().on_authorization_expired(move || {
            flag.store(true, Ordering::Release);
            heard();
        });
        let last = vault.load(DEVICE);
        let (loads, loaded) = mpsc::channel();
        let mut library = tint_web::Library::new(prefs);
        library.set_recents(recents);
        let mut session = Session {
            worker: Worker::new(client.clone(), remote.clone(), wake.clone()),
            edits: Edits::new(apart(&client), remote.clone(), loads.clone(), wake.clone()),
            words: Words::new(lyrics, wake.clone()),
            mixer: Mixer::new(apart(&client), history.clone(), neighbours, wake.clone()),
            history,
            askers: Vec::new(),
            seeker: apart(&client),
            client,
            discography: remote.apart(),
            remote,
            wake,
            loads,
            loaded,
            library,
            queries: Queries::new(),
            searches: state.search.history.revision(),
            parts: 0,
            refreshed: (state.now, tint_history::now()),
            rankings: Default::default(),
            lists: HashMap::new(),
            artists: HashMap::new(),
            sight: Sight::default(),
            serial: 0,
            kept: Vec::new(),
            showing: None,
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
            hushed: None,
            volume_busy: false,
            volume_next: None,
            followed: None,
            dated: None,
            liked_due: None,
            liked_rest: 0.0,
            checking: Vec::new(),
            visible: state.visible,
            vault,
            finder,
            finding: None,
            here: None,
            playing_here: false,
            held: None,
            asked_left: false,
            waiting: None,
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
            hidden: catalog::hidden(&session.library),
            pinned: catalog::pinned(&session.library),
            ..Shown::default()
        };
        state.connect = Connect { available: true, remote: true, ..Connect::default() };
        state.hour = hour();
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
    }

    #[cfg(test)]
    pub fn taken(&self) -> usize {
        self.taken
    }

    /// Every page and every change that was asked for has been answered.
    #[cfg(test)]
    pub fn rests(&self) -> bool {
        self.begun.get() == self.taken && self.edits.is_done()
    }

    /// Spotify stopped honouring the sign-in.
    pub fn expired(&self) -> bool {
        self.expired.load(Ordering::Acquire)
    }

    /// Another device is looked at once `next_read` comes: somebody sees what it plays,
    /// or a mix waits to hear of its next song. Not while a look or a command is on its way.
    fn looks(&self) -> bool {
        (self.visible || self.mixer.on) && !self.reading && self.commands == 0 && self.steers()
    }

    /// When the next look at the player is due, or something else that has to be asked.
    pub fn wake_at(&self) -> Option<f64> {
        // A lost engine is tried again whether or not anyone is looking.
        let here = self.here.as_ref().and_then(Backend::wake_at);
        let look = self.looks().then_some(self.next_read);
        let search = self.queries.deadline().filter(|_| self.visible);
        let waits = self.waiting.as_ref().map(|(_, until)| *until);
        [here, look, search, self.liked_due, self.sight.due, waits].into_iter().flatten().reduce(f64::min)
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

    fn load(&mut self, parts: Vec<tint_web::LibraryLoad>, now: f64) {
        self.parts = parts.len();
        self.refreshed = (now, tint_history::now());
        // They come in the same order each time.
        for (place, part) in parts.into_iter().enumerate() {
            if place == self.askers.len() {
                self.askers.push(apart(&self.client));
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
        match intent {
            Intent::Show { service: Service::Spotify, route } => self.show(state, &route),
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
                match &mut self.here {
                    Some(here) if self.playing_here => here.send(state, intent),
                    _ => self.control(state, &intent),
                }
            }
            Intent::SetLiked { uri, liked } => self.set_liked(state, &uri, liked),
            Intent::Library(action) => self.act(state, action),
            Intent::HideArtist { uri, hidden } => self.hide(state, &uri, hidden),
            Intent::OpenAlbumOf(track) => {
                if let Some(id) = uri::id(&track, Kind::Track).map(str::to_owned) {
                    self.asked_album = Some((track.clone(), state.nav.current().clone()));
                    self.run(move |client| Loaded::AlbumOf(track, client.track(&id).map(|song| song.album.map(|album| album.uri))));
                }
            }
            Intent::RefreshConnect(_) => self.panel.refresh(state, &self.worker),
            Intent::Transfer { device } => {
                if self.panel.transfer(state, &self.worker, device) {
                    self.commanded();
                }
            }
            Intent::PlayQueued { position } => match &mut self.here {
                Some(here) if self.playing_here => {
                    if let Some(start) = self.panel.start(state, position) {
                        self.waiting = None;
                        let picked = state.connect.queue[position].clone();
                        here.start(state, request_here(start, Some(&picked)), Some(&picked), None);
                    }
                }
                _ => {
                    if self.panel.play(state, &self.worker, position, self.last.clone()) {
                        self.waiting = None;
                        self.hushed = None;
                        self.commanded();
                    }
                }
            },
            Intent::DismissNotice => match &mut self.here {
                Some(here) if self.playing_here => here.send(state, intent),
                _ => state.player.notice = None,
            },
            Intent::PlayHere(true) => {
                state.settings.plays_here = true;
                self.find(state);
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
                self.find_with(state, Some(key));
            }
            Intent::SoloistKey(None) => {
                state.settings.plays_here = false;
                state.engine.has_key = false;
                self.leave(state, Stage::Off);
                self.vault.set_soloist_key_later(None);
            }
            Intent::LoadLibrary => self.reload(state),
            Intent::LoadRanking => self.rank(state),
            Intent::Mix(action) => self.mix(state, action),
            Intent::FindLyrics => self.words.again(&mut state.player),
            // What is on screen is from before the computer slept.
            Intent::Sleep(false) => {
                self.next_read = state.now;
                if state.nav.current() == &Route::Home {
                    self.show(state, &Route::Home);
                }
            }
            // The account's own, and the computer's, are the window's.
            Intent::GrantConnect
            | Intent::DisconnectAccount
            | Intent::LogOut
            | Intent::ClientId(_)
            | Intent::FindEngine
            | Intent::InstallEngine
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
            None => self.find_with(state, None),
        }
    }

    fn find_with(&mut self, state: &mut State, key: Option<Secret>) {
        let (answer, found) = mpsc::channel();
        let (client, wake, vault, finder) = (self.client.clone(), self.wake.clone(), self.vault.clone(), self.finder.clone());
        let named = state.settings.soloist.clone().map(Into::into);
        if let Some(Secret(key)) = key {
            self.vault.set_soloist_key_later(Some(key));
        }
        thread::spawn(move || {
            // The engine is found with the key that was given last.
            vault.flush();
            // The one before may still be on its way out of the folder they share.
            engine::see_out();
            if answer.send(finder(&client, named, wake.clone())).is_ok() {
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
                let mut here = Spotify::new(player, events, |_| Instant::now());
                here.offer(self.last_played(state));
                here.connect(state, &key);
                state.engine.has_key = true;
                self.here = Some(here);
            }
            Err(missing) => {
                state.engine.stage = if missing == Missing::Key { Stage::NoKey } else { Stage::NoEngine };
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
                    self.found(state, answer.unwrap_or(Err(Missing::Engine)));
                    changed = true;
                }
            }
        }
        let Some(here) = &mut self.here else { return changed };
        let news = here.hear(state.now);
        let told = here.player().state();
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
                // stand on the bar for a moment, and then the one that is.
                self.asked_left = true;
                here.offer(None);
                self.worker.send(Job::Left);
            }
            here.show(state);
            changed = true;
        } else if self.playing_here && news && self.waiting.is_none() {
            // While a picked song waits, this would be about the one before it.
            here.show(state);
            changed = true;
        }
        if let Some(volume) = here.moved_volume().filter(|_| self.playing_here) {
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

    fn control(&mut self, state: &mut State, intent: &Intent) {
        let Some(control) = Control::for_intent(state, intent) else { return };
        if self.device.is_none() && !self.asleep {
            return;
        }
        let now = state.now;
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
            if matches!(control, Control::Play | Control::Next | Control::Previous) {
                // It takes a moment to wake.
                player.clock.running = false;
                player.transport.playback = Playback::Loading;
            }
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
    fn wake_for(&mut self, state: &State, control: Control) {
        let shown = state.player.track.clone().filter(|_| control == Control::Play).and_then(|track| {
            let play = match state.player.context.clone() {
                Some(context) if self.liked_context().as_ref() == Some(&context) => {
                    Play::InContext { context: Shown::SONGS.into(), track: track.clone(), index: None }
                }
                Some(context) => Play::InContext { context, track: track.clone(), index: None },
                None => Play::Track(track.clone()),
            };
            let mut start = self.resolve(state, play)?.start;
            start.position_ms = Some(state.player.position_ms(state.now) as u32).filter(|position| *position > 0);
            Some((track, start))
        });
        self.commanded();
        self.worker.send(Job::Wake { device: self.last.clone(), control, shown });
    }

    // MARK: Starting something

    fn play(&mut self, state: &mut State, play: Play) {
        self.take_back(state);
        self.waiting = None;
        self.hushed = None;
        let picked = play.song().cloned();
        if self.starting() {
            self.held = Some(play);
            Session::pick(state, picked);
            return;
        }
        // Liked Songs plays as the rows that are here, so with the last of them picked
        // the music would run out a few songs later: the next rows come first.
        if self.lists.get(Shown::SONGS).is_some_and(|listed| listed.is_near_end(&play)) {
            self.put_off(state, play, PICK_PATIENCE);
            self.load_more(state, Shown::SONGS, false);
            return;
        }
        // An artist's page does too, and has ten songs at first.
        if let Some(artist) = self.runs_out(state, &play) {
            self.put_off(state, play, COMPANY_PATIENCE);
            self.find_company(state, &artist);
            return;
        }
        self.begin(state, play);
    }

    /// Shows what was picked and starts it once it is known what comes after it, or in
    /// `patience` seconds with what is here.
    fn put_off(&mut self, state: &mut State, play: Play, patience: f64) {
        let picked = play.song().cloned();
        self.picked = picked.as_ref().map(|_| state.now + PICK_PATIENCE);
        if let (Some(here), Some(song)) = (self.here.as_mut().filter(|_| self.playing_here), &picked) {
            here.expect(song);
        }
        Session::pick(state, picked);
        self.waiting = Some((play, state.now + patience));
    }

    /// What comes after a song that was picked in `list` is here, or won't come.
    fn follow_on(&mut self, state: &mut State, list: &str) {
        if matches!(&self.waiting, Some((Play::InContext { context, .. }, _)) if context == list) {
            self.go_ahead(state);
        }
    }

    fn go_ahead(&mut self, state: &mut State) {
        if let Some((play, _)) = self.waiting.take() {
            self.begin(state, play);
        }
    }

    fn begin(&mut self, state: &mut State, play: Play) {
        let picked = play.song().cloned();
        let Some(Start { start, fallback, shuffle }) = self.resolve(state, play) else {
            // It may have been shown already, while the engine started.
            match &mut self.here {
                Some(here) if self.playing_here => here.show(state),
                _ => self.seen.show(state),
            }
            Session::say(state, "Your library is still loading. Try again in a moment.".into());
            return;
        };
        if let Some(here) = self.here.as_mut().filter(|_| self.playing_here) {
            here.start(state, request_here(start, picked.as_ref()), picked.as_ref(), shuffle);
            return;
        }
        self.picked = picked.as_ref().map(|_| state.now + PICK_PATIENCE);
        Session::pick(state, picked);
        self.commanded();
        self.starts += 1;
        self.worker.send(Job::Play { start, fallback, shuffle, last: self.last.clone() });
    }

    /// Adds a song to what plays next, wherever that is. False when nothing there can take it.
    fn queue(&mut self, state: &mut State, uri: String) -> bool {
        // What plays next then is the other service's, and so is the bar.
        if self.aside.is_some() {
            return false;
        }
        if let Some(here) = self.here.as_mut().filter(|_| self.playing_here) {
            return here.queue(state, &uri);
        }
        let Some(device) = self.device.clone() else { return false };
        self.commanded();
        self.worker.send(Job::HandOver(device, uri));
        true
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
        let alone = |track: Track| Start { start: request(None, Some(vec![track.uri]), None), fallback: None, shuffle: None };
        Some(match play {
            Play::Track(track) => alone(track),
            // An order the service doesn't know goes as a list.
            Play::Among { songs, at: place, track } => {
                if songs.len() < 2 || songs.get(place) != Some(&track.uri) {
                    return Some(alone(track));
                }
                let (window, position) = PlaybackStart::window(&songs, place);
                Start { start: request(None, Some(window.to_vec()), at(position)), fallback: None, shuffle: None }
            }
            Play::Context { uri, shuffled } if uri == Shown::SONGS => {
                // Should Spotify not take the collection as a context: the songs loaded so far.
                let loaded = self.lists.get(Shown::SONGS).map(|listed| listed.list.entries()).filter(|rows| !rows.is_empty());
                let fallback = loaded.map(|rows| {
                    let songs = rows.iter().filter(|entry| entry.track.is_catalog_track()).take(PlaybackStart::LIST_LIMIT);
                    request(None, Some(songs.map(|entry| entry.track.uri.clone()).collect()), at(0))
                });
                Start { start: request(Some(self.liked_context()?), None, None), fallback, shuffle: Some(shuffled) }
            }
            Play::Context { uri, shuffled } => Start { start: request(Some(uri), None, None), fallback: None, shuffle: Some(shuffled) },
            // Liked Songs can't be started at a song as a context: the rows around the song go instead.
            Play::InContext { context, track, index } if context == Shown::SONGS => {
                let rows = self.lists.get(Shown::SONGS).map_or(&[][..], |listed| listed.list.entries());
                let same = |entry: &&tint_web::TrackEntry| entry.track.uri == track.uri;
                let Some(entry) = index.and_then(|index| rows.get(index)).filter(same).or_else(|| rows.iter().find(same)) else { return Some(alone(track)) };
                let around = play_rows(rows, entry, "", false);
                match around.start_index {
                    Some(position) if around.tracks.len() > 1 => Start { start: request(None, Some(around.tracks), at(position)), fallback: None, shuffle: None },
                    _ => alone(track),
                }
            }
            // An album and a playlist start at a place in their own list.
            Play::InContext { context, track, index } if PlaybackStart::takes_offset(&context) => {
                let position = index.and_then(|index| match self.lists.get(&context) {
                    // Rows that aren't songs were left out of the page and still count in Spotify's list.
                    Some(listed) => listed.list.entries().get(index).filter(|entry| entry.track.uri == track.uri).and(listed.list.positions().get(index).copied()),
                    None => {
                        let page = state.library.collection(&context).ready().filter(|_| context.starts_with("spotify:album:"));
                        page.and_then(|page| page.entries.get(index)).filter(|entry| entry.track.uri == track.uri).map(|_| index)
                    }
                });
                let offset = match position {
                    Some(position) => at(position),
                    None => Some(Offset { uri: Some(track.uri), position: None }),
                };
                Start { start: request(Some(context), None, offset), fallback: None, shuffle: None }
            }
            // An artist takes no place to start at: the page's songs go as a list, and what is
            // known of their albums after them.
            Play::InContext { context, track, index } => {
                let rows = state.entries(&context).unwrap_or_default();
                let mut songs: Vec<(usize, &str)> = rows.iter().enumerate().filter(|(_, entry)| entry.track.playable).map(|(row, entry)| (row, entry.track.uri.as_str())).collect();
                let chosen = songs.iter().position(|(row, uri)| Some(*row) == index && *uri == track.uri).or_else(|| songs.iter().position(|(_, uri)| *uri == track.uri));
                songs.extend(self.beyond(&context, rows).map(|uri| (usize::MAX, uri)));
                match chosen {
                    Some(chosen) if songs.len() > 1 => {
                        let (window, position) = PlaybackStart::window(&songs, chosen);
                        Start { start: request(None, Some(window.iter().map(|(_, uri)| (*uri).to_owned()).collect()), at(position)), fallback: None, shuffle: None }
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
        if self.followed == Some(state.player.generation) {
            return;
        }
        self.followed = Some(state.player.generation);
        let Some(song) = state.player.track.as_ref().map(|track| track.uri.as_str()) else { return };
        if self.library.is_liked(song).is_none() && state.now >= self.liked_rest {
            self.library.request_liked_state(song, Instant::now());
            self.check_liked();
        }
    }

    /// Music plays from a playlist: it goes to the top of the ones used last.
    fn date(&mut self, state: &mut State) {
        let player = &state.player;
        if self.dated == Some(player.generation) || self.aside.is_some() || player.transport.playback != Playback::Playing {
            return;
        }
        let Some(id) = player.context.as_deref().and_then(|context| uri::id(context, Kind::Playlist)).map(str::to_owned) else { return };
        self.dated = Some(player.generation);
        self.used(state, &id);
    }

    // MARK: Answers

    fn arrived(&mut self, state: &mut State, loaded: Loaded) -> bool {
        match loaded {
            Loaded::Part(part) => {
                let changes = self.library.apply(part);
                self.parts = self.parts.saturating_sub(1);
                self.publish(state, changes);
                if changes.intersects(LibraryChanges::RECENT) {
                    self.offer(state);
                }
                // Whose playlist it is says whether an open one can be changed.
                if changes.intersects(LibraryChanges::PLAYLISTS | LibraryChanges::PROFILE) {
                    self.renamed(state);
                    self.review_all(state);
                }
            }
            Loaded::Playlist(key, playlist) => return self.looked_up(state, key, playlist),
            Loaded::Items(key, serial, request, page) => {
                let Some(listed) = self.awaited(&key, serial) else { return false };
                let added = listed.list.finish_playlist(request, page);
                self.landed(state, &key, added);
            }
            Loaded::Saved(serial, request, page) => {
                let Some(listed) = self.awaited(Shown::SONGS, serial) else { return false };
                let added = listed.list.finish_saved(request, page);
                self.landed(state, Shown::SONGS, added);
            }
            Loaded::Version(asked, answer) => return self.versioned(state, asked, answer),
            Loaded::Newest(serial, reopened, page) => return self.renewed(state, serial, reopened, page),
            Loaded::LikedCount(count) => {
                // Without it the sheet's row says nothing of how many there are.
                self.library.set_liked_total(count.ok().flatten());
                return self.place(state);
            }
            Loaded::Songs(id, version, songs) => return self.read(state, id, version, songs),
            Loaded::Made(made, said, together) => self.made(state, *made, said, &together),
            Loaded::Album(key, page) => return self.paged(state, key, page.as_ref().map(catalog::album)),
            Loaded::Artist(key, page) => return self.artist(state, key, page),
            Loaded::Releases(artist, kind, from, answer) => return self.released(state, &artist, kind, from, answer),
            Loaded::Release(artist, release, page) => return self.sung(state, &artist, release, page),
            Loaded::Popular(key, found) => return self.popular(state, &key, found),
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
        let shown = &mut state.library;
        if changes.intersects(LibraryChanges::CONNECTION) {
            self.expired.store(true, Ordering::Release);
        }
        if changes.intersects(LibraryChanges::PROFILE) {
            shown.profile = self.library.profile().map(catalog::profile);
        }
        if changes.intersects(LibraryChanges::PLAYLISTS) {
            shown.playlists = Loadable::Ready(catalog::playlists(&self.library));
        }
        // Whose playlist it is says whether it can be changed, so both answers bear on it.
        if changes.intersects(LibraryChanges::PLAYLISTS | LibraryChanges::PROFILE) {
            shown.editable = catalog::editable(&self.library);
            self.place(state);
            self.read_on(state);
        }
        let shown = &mut state.library;
        if changes.intersects(LibraryChanges::SAVED_ALBUMS) {
            shown.albums = match self.library.saved_albums_state() {
                SavedAlbumsState::Loaded => Loadable::Ready(catalog::saved_albums(&self.library)),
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
        let mut home = if refused.is_some() { Home { note: refused, ..Home::default() } } else { catalog::home(&self.library) };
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
        if back && self.mixer.on {
            // The next look was put off for as long as nobody saw what it shows.
            self.next_read = state.now;
        }
        // Home may have been left open for days.
        let mut changed = back && state.nav.current() == &Route::Home;
        if changed {
            self.show(state, &Route::Home);
        }
        if self.visible && let Some(request) = self.queries.poll(state.now) {
            self.search(request);
        }
        while let Ok(loaded) = self.loaded.try_recv() {
            #[cfg(test)]
            if !matches!(loaded, Loaded::Made(..)) {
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
        changed |= self.follow_mix(state);
        self.follow(state);
        self.date(state);
        changed |= self.tell_saved(state);
        changed |= self.words.poll(&mut state.player);
        changed |= self.panel.sync(state, &self.worker);
        changed |= self.covers.poll(state);
        if self.looks() && state.now >= self.next_read {
            self.reading = true;
            self.worker.send(Job::Read(self.ticket));
        }
        self.keep_searches(state);
        changed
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
                self.panel.receive(state, ticket, result)
            }
            Reply::Transferred(ticket, result) | Reply::Queued(ticket, result) => {
                self.answered(now);
                self.panel.finish(state, &self.worker, ticket, result)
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
                if result.is_err() {
                    self.mix_refused(state);
                }
                self.settled(state, result)
            }
            Reply::Controlled(result) => {
                self.answered(now);
                self.settled(state, result)
            }
            Reply::HandedOver(song, result) => {
                self.answered(now);
                self.handed_over(state, song, result)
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
                let last = self.last_played(state);
                let Some(here) = &mut self.here else { return false };
                here.offer(last);
                if let Some(left) = snapshot.and_then(|snapshot| snapshot.left()) {
                    here.resume(left);
                }
                let shows = self.playing_here && self.aside.is_none();
                if shows {
                    here.show(state);
                }
                shows
            }
            Reply::LinedUp(result) => {
                self.answered(now);
                if let Err(error) = &result {
                    self.heard(error);
                }
                self.lined_up(state, result.map_err(|error| connect::player_message(&error)));
                true
            }
            Reply::LikedCheck(check, mut answer) => {
                let asked = check.uris().to_vec();
                if let Ok(flags) = &mut answer {
                    flags.retain(|(song, _)| self.checking.contains(song));
                }
                if let Err(error) = &answer {
                    self.heard(error);
                    // Rows that are drawn again ask again: not at once, or a service that
                    // turns requests away would get one for every frame.
                    self.liked_rest = now + if let ApiError::RateLimited { retry_after } = error { retry_after.max(LIKED_REST) } else { LIKED_REST };
                }
                self.library.finish_liked_check(check, answer);
                self.check_liked();
                asked.iter().fold(false, |changed, song| changed | self.show_kept(state, song))
            }
        }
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

    /// The last song the account played, and what from. Where Spotify won't name it, it is the
    /// last one this computer remembers, as on Home.
    fn last_played(&self, state: &State) -> Option<(Track, Option<String>)> {
        if let Some(last) = self.library.recent().first() {
            return Some((catalog::track(&last.track), last.context.as_ref().map(|context| context.uri.clone())));
        }
        let last = state.library.home.ready()?.recent.first()?;
        Some((last.track.clone(), last.context.clone()))
    }

    /// It has just become known. A player with no song shows it.
    fn offer(&mut self, state: &mut State) {
        let (last, empty) = (self.last_played(state), state.player.track.is_none() && self.aside.is_none());
        if let Some(here) = self.here.as_mut().filter(|_| !self.asked_left) {
            here.offer(last);
            if self.playing_here && empty {
                here.show(state);
            }
        }
        if empty && self.asleep && self.steers() {
            self.rest(state);
        }
    }

    /// No device is active. The song that was on stays on the bar, paused, and Play goes on
    /// with it. Where there is none, as when Tint has just been opened, it is the last one
    /// the account played.
    fn rest(&mut self, state: &mut State) {
        let now = state.now;
        let last = if state.player.track.is_none() { self.last_played(state) } else { None };
        let player = &mut state.player;
        player.volume_available = false;
        if player.track.is_none() {
            player.clock = Clock::STOPPED;
            let Some((track, context)) = last else {
                player.context = None;
                player.transport.playback = Playback::Unavailable;
                return;
            };
            player.generation += 1;
            player.lyrics = Lyrics::None;
            (player.track, player.context) = (Some(track), context);
        }
        if player.clock.running {
            player.clock = Clock { position_ms: player.position_ms(now), at: now, running: false };
        }
        player.transport.playback = Playback::Paused;
        self.seen = Seen::of(state);
    }

    fn look(&mut self, state: &mut State, result: Result<Option<Box<Snapshot>>, ApiError>) -> bool {
        let now = state.now;
        let resting = if self.visible { RESTING_EVERY } else { UNSEEN_EVERY };
        let snapshot = match result {
            Ok(snapshot) => snapshot.map(|snapshot| *snapshot),
            // What is shown stays: a network that dropped one answer hasn't stopped the music.
            Err(error) => {
                self.heard(&error);
                let wait = match error {
                    ApiError::RateLimited { retry_after } => retry_after + 1.0,
                    _ => 0.0,
                };
                self.next_read = now + wait.max(resting);
                return false;
            }
        };
        let mut taken = false;
        if let Some(until) = self.picked {
            if let (Some(snapshot), Some(picked)) = (&snapshot, &mut state.player.track) && let Some(address) = snapshot.address_of(picked) {
                picked.uri = address.to_owned();
                taken = true;
            }
            // Spotify still has the song before the one just picked.
            if now < until && !taken {
                self.next_read = now + SETTLE;
                return false;
            }
            self.picked = None;
        }
        let before = face(state);
        // That none is active Spotify says with nothing at all, or with one that isn't.
        self.asleep = snapshot.as_ref().is_none_or(Snapshot::is_asleep);
        // One that sleeps and names no song says nothing of the one that was on.
        let device = snapshot.filter(|snapshot| !self.asleep || snapshot.has_song()).and_then(|snapshot| snapshot.publish(state));
        if self.asleep {
            self.rest(state);
        }
        self.seen = Seen::of(state);
        let moved = device != self.device;
        self.device = device;
        if self.device.is_some() && self.device != self.last {
            self.last.clone_from(&self.device);
            self.vault.save_later(DEVICE, &self.last);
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
        let mut wait = if self.visible && playing { PLAYING_EVERY } else { resting };
        if player.clock.running && player.duration_ms() > 0.0 {
            // The song's end is a look of its own: the next one has started by then.
            let left = (player.duration_ms() - player.position_ms(now)) / 1000.0;
            wait = wait.min((left + 0.5).max(1.0));
        }
        if std::mem::take(&mut self.confirm) {
            wait = wait.min(CONFIRM);
        }
        self.next_read = now + wait;
        self.mixer.answers = true;
        late || before != face(state)
    }
}
