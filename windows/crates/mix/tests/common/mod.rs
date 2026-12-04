//! Stand-ins for everything a mix touches outside itself: the recommendation
//! service, the listener's history and library, and the player. Nothing here
//! opens a socket or plays a sound. Ported from Tests/MixTestSupport.swift.
#![allow(dead_code)]

pub mod fixtures;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

use fixtures::Row;
use tint_mix::{Catalog, Config, Failure, Features, Library, Mix, NowPlaying, Player, Recipe, Song};
use tint_web::{ArtistRef, Track};

/// A Spotify-shaped track ID (22 letters and digits) that says what it is.
pub fn tid(prefix: &str, number: usize) -> String {
    let tail = number.to_string();
    format!("{prefix}{}{tail}", "0".repeat(22usize.saturating_sub(prefix.len() + tail.len())))
}

/// A row of a table, owned.
#[derive(Clone, Debug)]
pub struct Line {
    pub id: String,
    pub title: String,
    pub artists: Vec<String>,
    pub duration_ms: i64,
    pub valence: f64,
    pub energy: f64,
}

pub fn lines(rows: &[Row]) -> Vec<Line> {
    rows.iter()
        .map(|(id, title, artists, ms, valence, energy)| Line {
            id: (*id).into(),
            title: (*title).into(),
            artists: artists.iter().map(|name| (*name).into()).collect(),
            duration_ms: *ms,
            valence: *valence,
            energy: *energy,
        })
        .collect()
}

pub fn song(line: &Line) -> Song {
    Song { id: line.id.clone(), title: line.title.clone(), artists: line.artists.clone(), duration_ms: line.duration_ms }
}

/// Ninety made-up songs for one fetch, each by its own artist, three minutes
/// twenty long, with valence and energy spread over the whole range.
pub fn synthetic(batch: usize) -> Vec<Line> {
    (0..90)
        .map(|index| Line {
            id: tid(&format!("b{batch}n"), index),
            title: format!("Song {batch}-{index}"),
            artists: vec![format!("Artist {batch}-{index}")],
            duration_ms: 200_000,
            valence: ((index * 37 + batch * 11) % 100) as f64 / 100.0,
            energy: ((index * 53 + batch * 29) % 100) as f64 / 100.0,
        })
        .collect()
}

pub fn track(id: &str, name: Option<&str>, artist: &str) -> Track {
    Track {
        id: Some(id.into()),
        uri: format!("spotify:track:{id}"),
        name: name.map_or_else(|| format!("Liked {id}"), str::to_owned),
        duration_ms: 200_000,
        explicit: false,
        artists: vec![ArtistRef { id: Some("artist".into()), uri: Some("spotify:artist:artist".into()), name: artist.into() }],
        album: None,
        track_number: Some(1),
        disc_number: Some(1),
        is_local: false,
        is_playable: Some(true),
    }
}

type Respond = Box<dyn Fn(&[String], usize) -> Vec<Line> + Send>;

#[derive(Default)]
pub struct CatalogState {
    /// What a fetch with these seeds answers; the number counts fetches from 1.
    pub respond: Option<Respond>,
    /// Features by ID, beyond those of the rows handed out.
    pub features: HashMap<String, Features>,
    /// Seeds the service doesn't know: a fetch made only of these answers 4002.
    pub unknown_seeds: HashSet<String>,
    pub failure: Option<Failure>,
    pub seed_log: Vec<Vec<String>>,
    pub target_log: Vec<(Option<f64>, Option<f64>)>,
    pub feature_log: Vec<Vec<String>>,
    /// Set to make the next fetch wait until `release()`.
    pub holds: bool,
    waiting: bool,
}

/// Answers from tables instead of ReccoBeats, and remembers what it was asked.
#[derive(Default)]
pub struct StubCatalog {
    state: Mutex<CatalogState>,
    released: Condvar,
}

impl StubCatalog {
    pub fn get(&self) -> MutexGuard<'_, CatalogState> {
        self.state.lock().unwrap()
    }

    pub fn respond(&self, respond: impl Fn(&[String], usize) -> Vec<Line> + Send + 'static) {
        self.get().respond = Some(Box::new(respond));
    }

    pub fn is_waiting(&self) -> bool {
        self.get().waiting
    }

    pub fn release(&self) {
        let mut state = self.get();
        state.holds = false;
        self.released.notify_all();
    }

    pub fn features_of(&self, id: &str) -> Option<Features> {
        self.get().features.get(id).copied()
    }

    /// Waits for a fetch held by `holds` to arrive.
    pub fn wait_for_hold(&self) {
        while !self.is_waiting() {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
}

impl Catalog for StubCatalog {
    fn recommendations(&self, seeds: &[String], valence: Option<f64>, energy: Option<f64>) -> Result<Vec<Song>, Failure> {
        let mut state = self.get();
        if state.holds {
            state.waiting = true;
            while state.holds {
                state = self.released.wait(state).unwrap();
            }
            state.waiting = false;
        }
        state.seed_log.push(seeds.to_vec());
        state.target_log.push((valence, energy));
        if let Some(failure) = &state.failure {
            return Err(failure.clone());
        }
        if seeds.iter().all(|seed| state.unknown_seeds.contains(seed)) {
            return Err(Failure::UnknownSeeds);
        }
        let fetch = state.seed_log.len();
        let rows = match &state.respond {
            Some(respond) => respond(seeds, fetch),
            None => synthetic(fetch),
        };
        for row in &rows {
            state.features.insert(row.id.clone(), Features::new(row.valence, row.energy));
        }
        Ok(rows.iter().map(song).collect())
    }

    fn features(&self, ids: &[String]) -> Result<HashMap<String, Features>, Failure> {
        let mut state = self.get();
        state.feature_log.push(ids.to_vec());
        if let Some(failure) = &state.failure {
            return Err(failure.clone());
        }
        Ok(state.features.iter().filter(|(id, _)| ids.contains(id)).map(|(id, features)| (id.clone(), *features)).collect())
    }
}

pub struct LibraryState {
    /// Plays newest first, with how many seconds ago each was.
    pub plays: Vec<(String, f64)>,
    pub now: f64,
    pub heard_ids: HashSet<String>,
    pub recent: Vec<String>,
    pub liked_tracks: Vec<Track>,
    pub liked_ids: HashSet<String>,
    pub spotify_fails: bool,
    pub liked_pages_asked: Vec<usize>,
    pub liked_checks: Vec<Vec<String>>,
    pub lookups: Vec<String>,
}

pub const NOW: f64 = 1_800_000_000.0;

/// The listener's history and library, from arrays.
pub struct StubLibrary {
    state: Mutex<LibraryState>,
}

impl Default for StubLibrary {
    fn default() -> Self {
        StubLibrary {
            state: Mutex::new(LibraryState {
                plays: Vec::new(),
                now: NOW,
                heard_ids: HashSet::new(),
                recent: Vec::new(),
                liked_tracks: Vec::new(),
                liked_ids: HashSet::new(),
                spotify_fails: false,
                liked_pages_asked: Vec::new(),
                liked_checks: Vec::new(),
                lookups: Vec::new(),
            }),
        }
    }
}

impl StubLibrary {
    pub fn get(&self) -> MutexGuard<'_, LibraryState> {
        self.state.lock().unwrap()
    }
}

impl Library for StubLibrary {
    fn listened(&self, since: f64) -> Vec<String> {
        let state = self.get();
        state.plays.iter().filter(|(_, ago)| state.now - ago >= since).map(|(id, _)| id.clone()).collect()
    }

    fn heard(&self) -> HashSet<String> {
        self.get().heard_ids.clone()
    }

    fn recently_played(&self) -> Result<Vec<String>, String> {
        let state = self.get();
        if state.spotify_fails { Err("offline".into()) } else { Ok(state.recent.clone()) }
    }

    fn liked_songs(&self, offset: usize) -> Result<(Vec<Track>, usize), String> {
        let mut state = self.get();
        if state.spotify_fails {
            return Err("offline".into());
        }
        state.liked_pages_asked.push(offset);
        Ok((state.liked_tracks.iter().skip(offset).take(50).cloned().collect(), state.liked_tracks.len()))
    }

    fn liked(&self, among: &[String]) -> Result<HashSet<String>, String> {
        let mut state = self.get();
        if state.spotify_fails {
            return Err("offline".into());
        }
        state.liked_checks.push(among.to_vec());
        Ok(among.iter().filter(|id| state.liked_ids.contains(*id)).cloned().collect())
    }

    fn track(&self, id: &str) -> Result<Track, String> {
        let mut state = self.get();
        if state.spotify_fails {
            return Err("offline".into());
        }
        state.lookups.push(id.into());
        Ok(track(id, Some(&format!("Looked up {id}")), "Someone"))
    }
}

/// Spotify as a mix sees it: one song playing and a queue that only grows at
/// its end and shrinks at its front.
pub struct FakePlayer {
    pub playing_uri: Option<String>,
    pub connected: bool,
    pub started: Vec<Song>,
    pub queue: Vec<Song>,
    /// Every song ever queued, for checking nothing is added after a mix lets go.
    pub ever_queued: Vec<Song>,
}

impl Default for FakePlayer {
    fn default() -> Self {
        FakePlayer { playing_uri: None, connected: true, started: Vec::new(), queue: Vec::new(), ever_queued: Vec::new() }
    }
}

impl FakePlayer {
    /// The song just started begins to play.
    pub fn begin(&mut self) -> Option<NowPlaying> {
        let song = self.started.last()?.clone();
        self.playing_uri = Some(song.uri());
        Some(NowPlaying { title: song.title.clone(), artists: song.artists.clone(), ..NowPlaying::new(song.uri()) })
    }

    /// The song playing ends and the queue's first takes over.
    pub fn advance(&mut self) -> Option<NowPlaying> {
        if self.queue.is_empty() {
            return None;
        }
        let song = self.queue.remove(0);
        self.playing_uri = Some(song.uri());
        Some(NowPlaying { title: song.title.clone(), artists: song.artists.clone(), ..NowPlaying::new(song.uri()) })
    }
}

impl Player for FakePlayer {
    fn playing_uri(&self) -> Option<String> {
        self.playing_uri.clone()
    }

    fn start(&mut self, song: &Song, _details: Option<&Track>) -> bool {
        if !self.connected {
            return false;
        }
        self.started.push(song.clone());
        true
    }

    fn queue(&mut self, song: &Song) -> bool {
        if !self.connected {
            return false;
        }
        self.queue.push(song.clone());
        self.ever_queued.push(song.clone());
        true
    }
}

/// A folder of its own for one test's saved answers.
pub fn scratch(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("tint-mix-tests-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

/// A mix with stand-ins for everything around it.
pub struct Rig {
    pub catalog: Arc<StubCatalog>,
    pub library: Arc<StubLibrary>,
    pub player: FakePlayer,
    pub recipe_path: PathBuf,
    pub mix: Mix,
    pub source: Vec<String>,
}

impl Rig {
    pub fn new(answers: impl FnOnce(&mut Recipe)) -> Rig {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static RIGS: AtomicUsize = AtomicUsize::new(0);
        let catalog = Arc::new(StubCatalog::default());
        let library = Arc::new(StubLibrary::default());
        let recipe_path = scratch(&format!("rig{}", RIGS.fetch_add(1, Ordering::Relaxed))).join("mix.json");
        let config = Config {
            recipe_path: Some(recipe_path.clone()),
            now: Box::new(|| NOW),
            random_page: Box::new(|range| range.start),
            ..Config::default()
        };
        let mix = Mix::new(Arc::clone(&catalog), Arc::clone(&library), config);
        let source: Vec<String> = (0..12).map(|index| tid("src", index)).collect();
        // Twelve songs listened to this morning.
        library.get().plays = source.iter().enumerate().map(|(index, id)| (id.clone(), index as f64 * 240.0)).collect();
        let mut recipe = Recipe::default();
        answers(&mut recipe);
        mix.set_draft(recipe);
        Rig { catalog, library, player: FakePlayer::default(), recipe_path, mix, source }
    }

    /// Waits for the mix's threads, then does what they left for the player.
    pub fn settle(&mut self) {
        self.mix.settled();
        self.mix.apply(&mut self.player);
    }

    /// Presses the button and waits for the first song to be sent to the player.
    pub fn create(&mut self) {
        self.mix.create();
        self.settle();
    }

    /// Presses the button, and the first song starts playing.
    pub fn start(&mut self) {
        self.create();
        let now = self.player.begin();
        self.changed(now);
    }

    pub fn changed(&mut self, now: Option<NowPlaying>) {
        self.mix.player_changed(now.as_ref(), &mut self.player);
        self.settle();
    }

    /// The song playing ends; Spotify moves on to its queue.
    pub fn next(&mut self) -> bool {
        let Some(now) = self.player.advance() else { return false };
        self.changed(Some(now));
        true
    }

    pub fn steer(&mut self, change: impl FnOnce(&mut Recipe)) {
        self.mix.steer(change);
        self.settle();
    }

    pub fn features(&self, song: &Song) -> Option<Features> {
        self.catalog.features_of(&song.id)
    }

    pub fn upcoming(&self) -> Vec<Song> {
        self.mix.state().upcoming.clone()
    }

    pub fn queued(&self) -> Vec<Song> {
        self.mix.state().queued.clone()
    }

    pub fn current(&self) -> Option<Song> {
        self.mix.state().current.clone()
    }

    pub fn seed_log(&self) -> Vec<Vec<String>> {
        self.catalog.get().seed_log.clone()
    }
}
