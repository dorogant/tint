//! A mix made to order: songs near what was listened to, chosen by the
//! questionnaire's answers and chosen again whenever a control is pressed
//! while it plays. The Mac's `MixModel`, rule for rule.
//!
//! Spotify's queue can be added to but not cleared, so it only ever holds the
//! next two songs (`LOOKAHEAD`). Everything further ahead lives here, where a
//! change of mind replaces it at once. The mix runs no timer: it acts when the
//! player reports a new song, and does nothing while playback is stopped.
//!
//! The network is asked on two threads of the mix's own, one for the fetches
//! (in turn, so two never choose over each other) and one for looking songs up
//! for the rows on screen. The player is the interface thread's: the work
//! threads leave what it must do (start the first song, top the queue up) for
//! `apply`, which the interface calls when told that something changed.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::PathBuf;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

use tint_web::Track;

use crate::chooser::{self, Candidate, Exclusions, Seeds};
use crate::reccobeats::{Catalog, FEATURE_BATCH, Failure, SEED_LIMIT};
use crate::recipe::{Liked, Recipe, Source};
use crate::song::{Features, Song, is_track_id, track_id};

/// The listener's side of a mix: what Tint has played on this PC and their
/// Spotify library. Called from the mix's own threads.
pub trait Library: Send + Sync {
    /// Track IDs of what Tint played since `since` (seconds since 1970), newest
    /// first, one for each play.
    fn listened(&self, since: f64) -> Vec<String>;
    /// Track IDs of everything Tint has ever played.
    fn heard(&self) -> HashSet<String>;
    /// Track IDs of Spotify's recently played, newest first.
    fn recently_played(&self) -> Result<Vec<String>, String>;
    /// One page of fifty liked songs, newest first, and how many there are.
    fn liked_songs(&self, offset: usize) -> Result<(Vec<Track>, usize), String>;
    /// Which of these track IDs are liked.
    fn liked(&self, among: &[String]) -> Result<HashSet<String>, String>;
    /// The song as Spotify has it, for its cover, album and artist links.
    fn track(&self, id: &str) -> Result<Track, String>;
}

impl<T: Library + ?Sized> Library for Arc<T> {
    fn listened(&self, since: f64) -> Vec<String> {
        (**self).listened(since)
    }
    fn heard(&self) -> HashSet<String> {
        (**self).heard()
    }
    fn recently_played(&self) -> Result<Vec<String>, String> {
        (**self).recently_played()
    }
    fn liked_songs(&self, offset: usize) -> Result<(Vec<Track>, usize), String> {
        (**self).liked_songs(offset)
    }
    fn liked(&self, among: &[String]) -> Result<HashSet<String>, String> {
        (**self).liked(among)
    }
    fn track(&self, id: &str) -> Result<Track, String> {
        (**self).track(id)
    }
}

impl<T: Catalog + ?Sized> Catalog for Arc<T> {
    fn recommendations(&self, seeds: &[String], valence: Option<f64>, energy: Option<f64>) -> Result<Vec<Song>, Failure> {
        (**self).recommendations(seeds, valence, energy)
    }
    fn features(&self, ids: &[String]) -> Result<HashMap<String, Features>, Failure> {
        (**self).features(ids)
    }
}

/// The two things a mix asks of the player, on the interface thread.
pub trait Player {
    fn playing_uri(&self) -> Option<String>;
    /// Starts this one song now. False when nothing can play.
    fn start(&mut self, song: &Song, details: Option<&Track>) -> bool;
    /// Adds the song to Spotify's queue. False when it couldn't be sent.
    fn queue(&mut self, song: &Song) -> bool;
}

/// What the player reports when its song or its playing changes.
#[derive(Clone, Debug, PartialEq)]
pub struct NowPlaying {
    pub uri: String,
    pub title: String,
    pub artists: Vec<String>,
    pub is_playing: bool,
    /// Within a few seconds of the song's end.
    pub at_end: bool,
}

impl NowPlaying {
    pub fn new(uri: impl Into<String>) -> NowPlaying {
        NowPlaying { uri: uri.into(), title: String::new(), artists: Vec::new(), is_playing: true, at_end: false }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Phase {
    /// The questionnaire.
    #[default]
    Idle,
    /// Gathering songs after the button was pressed.
    Preparing,
    /// The first song was sent to the player and hasn't started yet.
    Starting,
    Running,
}

/// Why the last mix is over, for a line above the questionnaire.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    /// It reached the length asked for.
    Complete,
    /// Something that isn't the mix's started playing.
    Replaced,
}

/// Where the songs the mix starts from really came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Today,
    Week,
    Liked,
    RecentlyPlayed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// No history, nothing recently played and no liked songs.
    NothingToStartFrom,
    NoLikedSongs,
    /// The service knows none of the songs the mix would start from.
    UnknownSongs,
    /// Songs came back, and the answers leave none of them.
    NothingFits,
    /// The player refused the first song.
    CannotPlay,
    Unreachable(String),
    Busy,
    Service(String),
    Spotify(String),
}

impl From<Failure> for Problem {
    fn from(failure: Failure) -> Problem {
        match failure {
            Failure::UnknownSeeds => Problem::UnknownSongs,
            Failure::Busy => Problem::Busy,
            Failure::Rejected(detail) => Problem::Service(detail),
            Failure::Server(status) => Problem::Service(format!("HTTP {status}")),
            Failure::Unreadable => Problem::Service(String::new()),
            Failure::Unreachable(detail) => Problem::Unreachable(detail),
        }
    }
}

/// Songs kept in Spotify's queue beyond the one playing. They can't be taken
/// back, so this is how long a change takes to be heard.
pub const LOOKAHEAD: usize = 2;
/// Fewer songs than this still to play, and another batch is fetched.
pub const LOW_WATER: usize = 10;
/// How far ahead the mix chooses.
pub const AHEAD: usize = 20;
/// Fetches in one go while too few songs fit. Each is one recommendation
/// request and up to three for features.
pub const FETCHES_AT_ONCE: usize = 3;
/// Fewer distinct songs than this in the history is too thin to start from.
pub const THIN_HISTORY: usize = 5;
/// Candidates kept for choosing again; the oldest go first.
pub const POOL_LIMIT: usize = 300;
const LIKED_PAGE: usize = 50;

/// What the mix is, for the page to show. The fields after `details` are the
/// session's own.
#[derive(Default)]
pub struct State {
    /// The questionnaire's answers, remembered between launches.
    pub draft: Recipe,
    /// The running mix's answers, which its live controls change.
    pub recipe: Recipe,
    pub phase: Phase,
    pub ending: Option<Ending>,
    pub problem: Option<Problem>,
    /// Set when it differs from what was asked ("today" that was too thin).
    pub origin: Option<Origin>,
    /// Liked songs were to be left out and Spotify couldn't say which they are.
    pub liked_unchecked: bool,
    /// A fetch is under way.
    pub is_choosing: bool,
    pub current: Option<Song>,
    /// Handed to Spotify and not played yet: at most `LOOKAHEAD`.
    pub queued: Vec<Song>,
    /// Chosen and still the mix's own, so a control can replace them.
    pub upcoming: Vec<Song>,
    /// Milliseconds of the songs before the one playing.
    pub played_ms: i64,
    /// Songs as Spotify has them, looked up for the rows on screen.
    pub details: HashMap<String, Track>,

    /// Bumped whenever a mix starts or ends, so work begun for an earlier one stops.
    generation: u64,
    seeds: Seeds,
    seed_features: Option<HashMap<String, Features>>,
    /// Every candidate that hasn't been handed out or removed, chosen or not.
    pool: Vec<Candidate>,
    batch: usize,
    /// Every song given to the player, in order.
    handed: Vec<Song>,
    position: Option<usize>,
    /// Handed-out songs that have played or were skipped past.
    done: HashSet<String>,
    handed_ms: i64,
    removed: HashSet<String>,
    heard: HashSet<String>,
    liked_ids: HashSet<String>,
    liked_checked: HashSet<String>,
    features_asked: HashSet<String>,
    /// Other IDs Spotify played a handed-out song under.
    aliases: HashMap<String, String>,
    liked_total: Option<usize>,
    liked_pages_read: HashSet<usize>,
    /// Nothing more can be fetched: every liked page read, or no seed left.
    exhausted: bool,
    /// What was playing when the mix began, which isn't a reason to end it.
    playing_before: Option<String>,
    refill_pending: bool,
    /// The first song, chosen and waiting for `apply` to start it.
    start: Option<Song>,

    lookup_queue: Vec<String>,
    lookup_failed: HashSet<String>,
    looking_up: bool,
}

impl State {
    pub fn is_active(&self) -> bool {
        matches!(self.phase, Phase::Starting | Phase::Running)
    }

    /// The length asked for, in milliseconds; `None` keeps going.
    pub fn length_ms(&self) -> Option<i64> {
        self.recipe.length.milliseconds()
    }

    /// Everything the length allows has been handed to the player.
    pub fn length_reached(&self) -> bool {
        self.length_ms().is_some_and(|length| self.handed_ms >= length)
    }

    fn clear(&mut self) {
        self.generation += 1;
        self.seeds = Seeds::default();
        self.seed_features = None;
        self.pool.clear();
        self.batch = 0;
        self.handed.clear();
        self.position = None;
        self.done.clear();
        self.handed_ms = 0;
        self.removed.clear();
        self.heard.clear();
        self.liked_ids.clear();
        self.liked_checked.clear();
        self.features_asked.clear();
        self.aliases.clear();
        self.liked_total = None;
        self.liked_pages_read.clear();
        self.exhausted = false;
        self.playing_before = None;
        self.refill_pending = false;
        self.start = None;
        self.origin = None;
        self.liked_unchecked = false;
        self.is_choosing = false;
        self.current = None;
        self.queued.clear();
        self.upcoming.clear();
        self.played_ms = 0;
    }

    fn finish(&mut self, ending: Ending) {
        self.clear();
        self.ending = Some(ending);
        self.problem = None;
        self.phase = Phase::Idle;
    }

    /// A mix that couldn't begin: back to the questionnaire, with the reason.
    fn fail(&mut self, problem: Problem) {
        self.clear();
        self.problem = Some(problem);
        self.phase = Phase::Idle;
    }

    // Choosing

    fn exclusions(&self) -> Exclusions {
        let mut ids = self.seeds.ids();
        ids.extend(self.handed.iter().map(|song| song.id.clone()));
        ids.extend(self.removed.iter().cloned());
        Exclusions { ids, liked: self.liked_ids.clone(), heard: self.heard.clone() }
    }

    fn upcoming_ms(&self) -> i64 {
        self.upcoming.iter().map(|song| song.duration_ms).sum()
    }

    /// What's handed out and what's chosen already fill the length asked for.
    fn plan_is_full(&self) -> bool {
        self.length_ms().is_some_and(|length| self.handed_ms + self.upcoming_ms() >= length)
    }

    /// Too few songs that fit are left to keep the mix going.
    fn is_short(&self) -> bool {
        !self.plan_is_full() && self.queued.len() + chooser::fitting(&self.pool, &self.recipe, &self.exclusions()) < LOW_WATER
    }

    /// Too few songs are left to play, whatever the pool holds.
    fn is_low(&self) -> bool {
        !self.plan_is_full() && self.queued.len() + self.upcoming.len() < LOW_WATER
    }

    /// The songs found so far that are nearest to what's asked, as seeds for a
    /// fetch that steps further toward it when nothing in the source has the
    /// mood. They needn't fit yet: of 88 songs around three pop hits none was
    /// both sad and calm, and the nearest ones are the way there.
    fn stones(&self) -> Vec<String> {
        if !self.recipe.steers() {
            return Vec::new();
        }
        let recipe = &self.recipe;
        let mut near: Vec<(&String, f64)> = self
            .pool
            .iter()
            .filter_map(|candidate| candidate.features.as_ref().map(|features| (&candidate.song.id, features)))
            .filter(|(_, features)| !recipe.mood.refuses_misfits() || recipe.mood.fits(features.valence))
            .map(|(id, features)| (id, chooser::distance(features, recipe)))
            .collect();
        near.sort_by(|a, b| a.1.total_cmp(&b.1));
        near.into_iter().take(2 * SEED_LIMIT).map(|(id, _)| id.clone()).collect()
    }

    /// Adds to what's chosen, keeping the songs already listed where they are.
    fn extend(&mut self) {
        let chosen: HashSet<&String> = self.upcoming.iter().map(|song| &song.id).collect();
        let open: Vec<Candidate> = self.pool.iter().filter(|candidate| !chosen.contains(&candidate.song.id)).cloned().collect();
        let ranked = chooser::ranked(&open, &self.recipe, &self.exclusions());
        let budget = self.length_ms().map(|length| length - self.handed_ms - self.upcoming_ms());
        let after = self.upcoming.last().or(self.handed.last()).cloned();
        let picked = chooser::pick(&ranked, AHEAD.saturating_sub(self.upcoming.len()), after.as_ref(), budget);
        self.upcoming.extend(picked.into_iter().map(|candidate| candidate.song));
    }

    /// Chooses everything not handed to Spotify again, from all the candidates.
    fn rechoose(&mut self) {
        let ranked = chooser::ranked(&self.pool, &self.recipe, &self.exclusions());
        let budget = self.length_ms().map(|length| length - self.handed_ms);
        let picked = chooser::pick(&ranked, AHEAD, self.handed.last(), budget);
        self.upcoming = picked.into_iter().map(|candidate| candidate.song).collect();
    }

    fn add(&mut self, songs: Vec<Song>) {
        let mut known: HashSet<String> = self.pool.iter().map(|candidate| candidate.song.id.clone()).collect();
        known.extend(self.handed.iter().map(|song| song.id.clone()));
        known.extend(self.removed.iter().cloned());
        let fresh = songs.into_iter().filter(|song| known.insert(song.id.clone()));
        let batch = self.batch;
        self.pool.extend(fresh.enumerate().map(|(order, song)| Candidate { song, features: None, batch, order }));
    }

    /// The oldest leftovers go first; what's already chosen stays.
    fn trim_pool(&mut self) {
        if self.pool.len() <= POOL_LIMIT {
            return;
        }
        let chosen: HashSet<String> = self.upcoming.iter().map(|song| song.id.clone()).collect();
        let mut extra = self.pool.len() - POOL_LIMIT;
        self.pool.retain(|candidate| {
            if extra == 0 || chosen.contains(&candidate.song.id) {
                return true;
            }
            extra -= 1;
            false
        });
    }

    // Following the player

    fn handed_index(&mut self, now: &NowPlaying) -> Option<usize> {
        let alias = self.aliases.get(&now.uri);
        if let Some(index) = self.handed.iter().position(|song| song.uri() == now.uri || alias == Some(&song.id)) {
            return Some(index);
        }
        // Spotify can play a queued song under another ID. Among the songs still
        // owed, the same title by the same artist is that song.
        let index = self.handed.iter().position(|song| !self.done.contains(&song.id) && chooser::same(song, &now.title, &now.artists))?;
        self.aliases.insert(now.uri.clone(), self.handed[index].id.clone());
        Some(index)
    }

    fn refresh_queued(&mut self) {
        let after = self.position.map_or(0, |position| position + 1);
        self.queued = self.handed.iter().skip(after).filter(|song| !self.done.contains(&song.id)).cloned().collect();
    }

    /// Keeps Spotify's queue at `LOOKAHEAD` songs, while the mix is what plays.
    fn top_up(&mut self, player: &mut dyn Player) {
        if self.phase != Phase::Running {
            return;
        }
        while self.queued.len() < LOOKAHEAD && !self.length_reached() {
            let Some(next) = self.upcoming.first() else { break };
            if !player.queue(next) {
                break;
            }
            let next = self.upcoming.remove(0);
            self.hand(next);
        }
    }

    fn hand(&mut self, song: Song) {
        self.handed_ms += song.duration_ms;
        self.pool.retain(|candidate| candidate.song.id != song.id);
        self.handed.push(song);
        self.refresh_queued();
    }
}

/// How work on a mix's thread stops: its mix ended, or it failed.
enum Stop {
    Cancelled,
    Problem(Problem),
}

impl From<Failure> for Stop {
    fn from(failure: Failure) -> Stop {
        Stop::Problem(failure.into())
    }
}

/// The pieces of a mix that come from around it.
pub struct Config {
    /// Where the questionnaire's answers are kept; `None` keeps them in memory.
    pub recipe_path: Option<PathBuf>,
    /// Seconds since 1970.
    pub now: Box<dyn Fn() -> f64 + Send + Sync>,
    /// The listener's midnight before the moment given.
    pub start_of_day: Box<dyn Fn(f64) -> f64 + Send + Sync>,
    /// Picks which page of liked songs to read next; tests make it predictable.
    pub random_page: Box<dyn Fn(Range<usize>) -> usize + Send + Sync>,
    /// Something the page shows changed, or the player has work to do
    /// (`Mix::apply`). Called from the mix's threads.
    pub changed: Box<dyn Fn() + Send + Sync>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            recipe_path: None,
            now: Box::new(crate::now),
            start_of_day: Box::new(|now| (now / 86_400.0).floor() * 86_400.0),
            random_page: Box::new(random_in),
            changed: Box::new(|| {}),
        }
    }
}

/// A page number that needn't be good randomness, only differ between mixes.
fn random_in(range: Range<usize>) -> usize {
    if range.is_empty() {
        return range.start;
    }
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |time| time.subsec_nanos()) as usize;
    range.start + nanos.wrapping_mul(2_654_435_761) % range.len()
}

struct Shared {
    state: Mutex<State>,
    catalog: Box<dyn Catalog>,
    library: Box<dyn Library>,
    config: Config,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

pub struct Mix {
    shared: Arc<Shared>,
    work: Worker,
    lookups: Worker,
}

impl Mix {
    pub fn new(catalog: impl Catalog + 'static, library: impl Library + 'static, config: Config) -> Mix {
        let draft = config.recipe_path.as_deref().map(Recipe::load).unwrap_or_default();
        let state = State { draft, ..State::default() };
        let shared = Arc::new(Shared { state: Mutex::new(state), catalog: Box::new(catalog), library: Box::new(library), config });
        Mix { shared, work: Worker::new("mix"), lookups: Worker::new("mix lookups") }
    }

    /// What the page shows. Held briefly: the mix's threads wait for it.
    pub fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.shared.state)
    }

    /// The questionnaire changed; remembered at once.
    pub fn set_draft(&self, recipe: Recipe) {
        let mut state = self.state();
        if state.draft != recipe {
            state.draft = recipe;
            if let Some(path) = &self.shared.config.recipe_path {
                recipe.save(path);
            }
        }
    }

    fn enqueue(&self, job: impl FnOnce(&Shared) + Send + 'static) {
        let shared = Arc::clone(&self.shared);
        self.work.run(Box::new(move || {
            job(&shared);
            (shared.config.changed)();
        }));
    }

    // Starting and stopping

    /// The questionnaire's button: gathers songs and starts the first.
    pub fn create(&self) {
        let mut state = self.state();
        if state.phase != Phase::Idle {
            return;
        }
        state.clear();
        state.recipe = state.draft;
        state.ending = None;
        state.problem = None;
        state.phase = Phase::Preparing;
        let run = state.generation;
        drop(state);
        self.enqueue(move |shared| shared.prepare(run));
    }

    /// Back to the questionnaire. Playback is left alone: the songs already in
    /// Spotify's queue still play, and nothing more is added.
    pub fn stop(&self) {
        let mut state = self.state();
        if state.phase == Phase::Idle {
            return;
        }
        state.clear();
        state.ending = None;
        state.problem = None;
        state.phase = Phase::Idle;
    }

    pub fn dismiss_problem(&self) {
        self.state().problem = None;
    }

    /// After a fetch failed while the mix plays.
    pub fn retry(&self) {
        let mut state = self.state();
        if !state.is_active() || state.refill_pending {
            return;
        }
        state.problem = None;
        self.refill(&mut state);
    }

    fn refill(&self, state: &mut State) {
        if state.refill_pending || state.exhausted {
            return;
        }
        state.refill_pending = true;
        let run = state.generation;
        self.enqueue(move |shared| shared.stock(run, true, false));
    }

    // Steering

    /// A live control: one stop sadder, the "nothing I've heard" switch and so
    /// on. Everything not yet handed to Spotify is chosen again at once from
    /// the songs already found, and more are fetched if too few of them fit.
    pub fn steer(&self, change: impl FnOnce(&mut Recipe)) {
        let mut state = self.state();
        if !state.is_active() {
            return;
        }
        let mut changed = state.recipe;
        change(&mut changed);
        // The source and the length belong to the questionnaire.
        changed.source = state.recipe.source;
        changed.length = state.recipe.length;
        if state.recipe.liked == Liked::Only {
            changed.liked = Liked::Only;
        } else if changed.liked == Liked::Only {
            changed.liked = state.recipe.liked;
        }
        if changed == state.recipe {
            return;
        }
        state.recipe = changed;
        state.problem = None;
        state.rechoose();
        let run = state.generation;
        drop(state);
        self.enqueue(move |shared| shared.resettle(run));
    }

    /// Takes a song out of what's next, for good.
    pub fn remove(&self, id: &str) {
        let mut state = self.state();
        if !state.upcoming.iter().any(|song| song.id == id) {
            return;
        }
        state.removed.insert(id.to_owned());
        state.upcoming.retain(|song| song.id != id);
        state.pool.retain(|candidate| candidate.song.id != id);
    }

    // Following the player

    /// The player's song or its playing changed. This is the mix's only clock.
    pub fn player_changed(&self, now: Option<&NowPlaying>, player: &mut dyn Player) {
        let mut state = self.state();
        let Some(now) = now else { return };
        if !state.is_active() {
            return;
        }
        let Some(index) = state.handed_index(now) else {
            // The song from before the mix can report once more while the first one loads.
            if state.phase == Phase::Starting && state.playing_before.as_deref() == Some(now.uri.as_str()) {
                return;
            }
            // Something else plays: the listener's choice. Let go, and add nothing more.
            let ending = if state.length_reached() && state.queued.is_empty() { Ending::Complete } else { Ending::Replaced };
            return state.finish(ending);
        };
        state.phase = Phase::Running;
        state.position = Some(index);
        let played: Vec<String> = state.handed[..=index].iter().map(|song| song.id.clone()).collect();
        state.done.extend(played);
        state.current = Some(state.handed[index].clone());
        state.played_ms = state.handed[..index].iter().map(|song| song.duration_ms).sum();
        state.refresh_queued();
        if state.length_reached() && state.queued.is_empty() && state.upcoming.is_empty() && !now.is_playing && now.at_end {
            return state.finish(Ending::Complete);
        }
        state.top_up(player);
        // Nothing is fetched while playback is stopped.
        if now.is_playing && state.is_low() {
            self.refill(&mut state);
        }
    }

    /// Does what the mix's threads left for the player: starts the first song,
    /// keeps the queue at two. Called on the interface thread when told.
    pub fn apply(&self, player: &mut dyn Player) {
        let mut state = self.state();
        if let Some(first) = state.start.take() {
            state.hand(first.clone());
            state.playing_before = player.playing_uri();
            state.phase = Phase::Starting;
            let details = state.details.get(&first.id).cloned();
            if !player.start(&first, details.as_ref()) {
                state.fail(Problem::CannotPlay);
            }
        }
        state.top_up(player);
    }

    // Covers and links for the rows on screen

    /// A row came on screen. Songs are looked up on Spotify one at a time and
    /// kept; the candidates never shown are never asked about.
    pub fn want_details(&self, id: &str) {
        let mut state = self.state();
        if state.details.contains_key(id) || state.lookup_failed.contains(id) || state.lookup_queue.iter().any(|queued| queued == id) {
            return;
        }
        state.lookup_queue.push(id.to_owned());
        if state.looking_up {
            return;
        }
        state.looking_up = true;
        let shared = Arc::clone(&self.shared);
        self.lookups.run(Box::new(move || {
            shared.look_up();
            (shared.config.changed)();
        }));
    }

    /// Returns once nothing is in flight. For tests and previews.
    pub fn settled(&self) {
        self.work.settled();
        self.lookups.settled();
    }
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }

    /// The state, if its mix is still the one this work is for.
    fn check(&self, run: u64) -> Result<MutexGuard<'_, State>, Stop> {
        let state = self.state();
        if state.generation == run { Ok(state) } else { Err(Stop::Cancelled) }
    }

    /// Whether this work's mix is still the one running.
    fn still(&self, run: u64) -> Result<(), Stop> {
        self.check(run).map(drop)
    }

    fn prepare(&self, run: u64) {
        let heard = self.library.heard();
        let liked_only = {
            let Ok(mut state) = self.check(run) else { return };
            state.heard = heard;
            state.recipe.liked == Liked::Only
        };
        if !liked_only && let Err(stop) = self.gather_seeds(run) {
            return self.fail(run, stop);
        }
        self.stock(run, true, false);
        let Ok(mut state) = self.check(run) else { return };
        if state.upcoming.is_empty() {
            let problem = state.problem.clone().unwrap_or(Problem::NothingFits);
            return state.fail(problem);
        }
        let first = state.upcoming.remove(0);
        state.start = Some(first);
    }

    fn fail(&self, run: u64, stop: Stop) {
        if let (Stop::Problem(problem), Ok(mut state)) = (stop, self.check(run)) {
            state.fail(problem);
        }
    }

    // The songs to start from

    /// "Today" and "this week" come from Tint's own history. Too thin (it is
    /// empty the day this ships), and Spotify's recently played joins it; with
    /// nothing there either, the newest liked songs. `origin` says which.
    fn gather_seeds(&self, run: u64) -> Result<(), Stop> {
        let source = self.check(run)?.recipe.source;
        let (listened, origin) = match source {
            Source::Today | Source::Week => {
                let now = (self.config.now)();
                let since = if source == Source::Today { (self.config.start_of_day)(now) } else { now - 7.0 * 86_400.0 };
                let mut listened = self.library.listened(since);
                let mut origin = if source == Source::Today { Origin::Today } else { Origin::Week };
                if listened.iter().collect::<HashSet<_>>().len() < THIN_HISTORY {
                    match self.library.recently_played() {
                        Ok(recent) if !recent.is_empty() => {
                            listened.extend(recent);
                            origin = Origin::RecentlyPlayed;
                        }
                        _ if listened.is_empty() => {
                            if let Ok(liked) = self.liked_seeds()
                                && !liked.is_empty()
                            {
                                listened = liked;
                                origin = Origin::Liked;
                            }
                        }
                        _ => {}
                    }
                }
                (listened, origin)
            }
            Source::Liked => (self.liked_seeds().map_err(|error| Stop::Problem(Problem::Spotify(error)))?, Origin::Liked),
        };
        let mut state = self.check(run)?;
        state.origin = Some(origin);
        state.seeds = Seeds::new(&listened);
        if state.seeds.is_empty() {
            return Err(Stop::Problem(Problem::NothingToStartFrom));
        }
        Ok(())
    }

    /// The newest fifty liked songs and, in a larger library, one more page
    /// from anywhere in it.
    fn liked_seeds(&self) -> Result<Vec<String>, String> {
        let (mut tracks, total) = self.library.liked_songs(0)?;
        let pages = total.div_ceil(LIKED_PAGE);
        if pages > 1
            && let Ok((more, _)) = self.library.liked_songs((self.config.random_page)(1..pages) * LIKED_PAGE)
        {
            tracks.extend(more);
        }
        Ok(tracks.into_iter().filter_map(|track| track.id).collect())
    }

    // Fetching

    /// Fetches until enough songs fit, at most `FETCHES_AT_ONCE` times,
    /// choosing after each. With `always`, at least once: a refill always
    /// brings songs from other seeds, so the mix doesn't circle the same
    /// neighbours. A refill adds to what's chosen; after a steer (`replacing`)
    /// each fetch chooses everything again, so better fits take the place of
    /// the best there was a moment ago.
    fn stock(&self, run: u64, always: bool, replacing: bool) {
        let mut fetches = 0;
        loop {
            {
                let Ok(mut state) = self.check(run) else { return };
                let wanted = (always && fetches == 0) || state.is_short();
                if state.exhausted || state.plan_is_full() || fetches >= FETCHES_AT_ONCE || !wanted {
                    break;
                }
                state.is_choosing = true;
            }
            (self.config.changed)();
            let result = self.fetch(run);
            let Ok(mut state) = self.check(run) else { return };
            let failed = match result {
                Ok(()) => {
                    state.problem = None;
                    fetches += 1;
                    false
                }
                Err(Stop::Cancelled) => return,
                Err(Stop::Problem(problem)) => {
                    state.problem = Some(problem);
                    true
                }
            };
            if replacing { state.rechoose() } else { state.extend() }
            if failed {
                break;
            }
        }
        let Ok(mut state) = self.check(run) else { return };
        state.is_choosing = false;
        state.refill_pending = false;
        if state.upcoming.is_empty() && state.queued.is_empty() && state.problem.is_none() && !state.length_reached() {
            state.problem = Some(Problem::NothingFits);
        }
        // Topping the queue up is the player's, on the interface thread: `apply`.
    }

    fn fetch(&self, run: u64) -> Result<(), Stop> {
        if self.check(run)?.recipe.liked == Liked::Only {
            self.fetch_liked(run)?;
        } else {
            self.fetch_recommended(run)?;
        }
        self.check(run)?.trim_pool();
        Ok(())
    }

    /// One recommendation request, then the features of what's new in it and,
    /// if liked songs are left out, which of them are liked.
    fn fetch_recommended(&self, run: u64) -> Result<(), Stop> {
        let wanted = {
            let state = self.check(run)?;
            (state.recipe.steers() && state.seed_features.is_none())
                .then(|| state.seeds.source.iter().take(FEATURE_BATCH).map(|seed| seed.id.clone()).collect::<Vec<_>>())
        };
        if let Some(ids) = wanted {
            // The best forty of the source are enough to find the ones that fit: one request.
            let features = self.catalog.features(&ids)?;
            self.check(run)?.seed_features = Some(features);
        }
        let songs = loop {
            let (ids, valence, energy) = {
                let mut state = self.check(run)?;
                let stones = state.stones();
                let recipe = state.recipe;
                let features = state.seed_features.clone().unwrap_or_default();
                let ids = state.seeds.next(&recipe, &features, &stones);
                if ids.is_empty() {
                    state.exhausted = true;
                    return Err(Stop::Problem(Problem::UnknownSongs));
                }
                (ids, recipe.mood.target(), recipe.energy.target())
            };
            match self.catalog.recommendations(&ids, valence, energy) {
                Ok(songs) => {
                    self.still(run)?;
                    break songs;
                }
                Err(Failure::UnknownSeeds) => self.check(run)?.seeds.drop_unknown(&ids),
                Err(failure) => return Err(failure.into()),
            }
        };
        {
            let mut state = self.check(run)?;
            state.batch += 1;
            state.add(songs);
        }
        self.ensure_features(run)?;
        if self.check(run)?.recipe.liked == Liked::LeaveOut {
            self.ensure_liked_known(run);
        }
        self.still(run)?;
        Ok(())
    }

    /// "Only liked songs" needs no recommendations: two pages of the library
    /// from anywhere in it, and their features only if the mix steers. With
    /// mood and energy on Any nothing is sent to ReccoBeats at all.
    fn fetch_liked(&self, run: u64) -> Result<(), Stop> {
        let mut read = 0;
        if self.check(run)?.liked_total.is_none() {
            self.read_liked_page(0, run)?;
            read += 1;
        }
        let pages = self.check(run)?.liked_total.unwrap_or(0).div_ceil(LIKED_PAGE);
        while read < 2 {
            let unread: Vec<usize> = {
                let state = self.check(run)?;
                (0..pages).filter(|page| !state.liked_pages_read.contains(page)).collect()
            };
            if unread.is_empty() {
                break;
            }
            self.read_liked_page(unread[(self.config.random_page)(0..unread.len())], run)?;
            read += 1;
        }
        let steers = {
            let mut state = self.check(run)?;
            if state.liked_pages_read.len() >= pages {
                state.exhausted = true;
            }
            if state.liked_total == Some(0) {
                return Err(Stop::Problem(Problem::NoLikedSongs));
            }
            state.recipe.steers()
        };
        if steers {
            self.ensure_features(run)?;
        }
        Ok(())
    }

    fn read_liked_page(&self, page: usize, run: u64) -> Result<(), Stop> {
        let (tracks, total) = self.library.liked_songs(page * LIKED_PAGE).map_err(|error| Stop::Problem(Problem::Spotify(error)))?;
        let mut state = self.check(run)?;
        state.liked_total = Some(total);
        state.liked_pages_read.insert(page);
        state.batch += 1;
        let playable: Vec<Track> = tracks.into_iter().filter(|track| track.is_playable != Some(false) && !track.is_local).collect();
        let songs = playable.iter().filter_map(Song::from_track).collect();
        for track in playable {
            if let Some(id) = track.id.clone() {
                state.details.insert(id, track);
            }
        }
        state.add(songs);
        Ok(())
    }

    /// Features for every candidate not asked about yet. Songs the service
    /// doesn't know stay without, and aren't asked about again.
    fn ensure_features(&self, run: u64) -> Result<(), Stop> {
        let ids: Vec<String> = {
            let state = self.check(run)?;
            state.pool.iter().map(|candidate| &candidate.song.id).filter(|id| !state.features_asked.contains(*id)).cloned().collect()
        };
        if ids.is_empty() {
            return Ok(());
        }
        let features = self.catalog.features(&ids)?;
        let mut state = self.check(run)?;
        state.features_asked.extend(ids);
        for candidate in &mut state.pool {
            if let Some(found) = features.get(&candidate.song.id) {
                candidate.features = Some(*found);
            }
        }
        Ok(())
    }

    /// A failure here doesn't stop the mix; the page says liked songs may slip in.
    fn ensure_liked_known(&self, run: u64) {
        let ids: Vec<String> = {
            let Ok(state) = self.check(run) else { return };
            state.pool.iter().map(|candidate| &candidate.song.id).filter(|id| !state.liked_checked.contains(*id)).cloned().collect()
        };
        if ids.is_empty() {
            return;
        }
        let answer = self.library.liked(&ids);
        let Ok(mut state) = self.check(run) else { return };
        match answer {
            Ok(liked) => {
                state.liked_ids.extend(liked);
                state.liked_checked.extend(ids);
                state.liked_unchecked = false;
            }
            Err(_) => state.liked_unchecked = true,
        }
    }

    /// The network's part of a steer: what the new answers need to know about
    /// the candidates, then more candidates if they don't fit.
    fn resettle(&self, run: u64) {
        let (liked, steers) = {
            let Ok(mut state) = self.check(run) else { return };
            state.is_choosing = true;
            (state.recipe.liked, state.recipe.steers())
        };
        (self.config.changed)();
        if liked == Liked::LeaveOut {
            self.ensure_liked_known(run);
        }
        if steers {
            let _ = self.ensure_features(run);
        }
        {
            let Ok(mut state) = self.check(run) else { return };
            state.rechoose();
        }
        self.stock(run, false, true);
    }

    fn look_up(&self) {
        loop {
            let id = {
                let mut state = self.state();
                let Some(id) = state.lookup_queue.first().cloned() else {
                    state.looking_up = false;
                    return;
                };
                id
            };
            let answer = self.library.track(&id);
            let mut state = self.state();
            match answer {
                // Under the mix's own ID, whichever one Spotify answered with.
                Ok(track) => {
                    state.details.insert(id.clone(), track);
                }
                Err(_) => {
                    state.lookup_failed.insert(id.clone());
                }
            }
            state.lookup_queue.retain(|queued| *queued != id);
        }
    }
}

/// The ID of a track URI, if it is one a mix can use.
pub fn id_of(uri: &str) -> Option<String> {
    track_id(uri).filter(|id| is_track_id(id)).map(str::to_owned)
}

type Job = Box<dyn FnOnce() + Send>;

/// A thread of its own that runs jobs in the order given, started with the
/// first job and ended with the mix.
struct Worker {
    name: &'static str,
    sender: Mutex<Option<Sender<Job>>>,
    pending: Arc<(Mutex<usize>, Condvar)>,
}

impl Worker {
    fn new(name: &'static str) -> Worker {
        Worker { name, sender: Mutex::new(None), pending: Arc::new((Mutex::new(0), Condvar::new())) }
    }

    fn run(&self, job: Job) {
        *lock(&self.pending.0) += 1;
        let mut sender = lock(&self.sender);
        if sender.is_none() {
            let (send, receive) = mpsc::channel::<Job>();
            let pending = Arc::clone(&self.pending);
            let spawned = std::thread::Builder::new().name(self.name.into()).spawn(move || {
                for job in receive {
                    job();
                    let (count, done) = &*pending;
                    *lock(count) -= 1;
                    done.notify_all();
                }
            });
            if spawned.is_err() {
                *lock(&self.pending.0) -= 1;
                return;
            }
            *sender = Some(send);
        }
        if let Some(send) = sender.as_ref() {
            let _ = send.send(job);
        }
    }

    fn settled(&self) {
        let (count, done) = &*self.pending;
        let mut count = lock(count);
        while *count > 0 {
            count = done.wait(count).unwrap_or_else(PoisonError::into_inner);
        }
    }
}
