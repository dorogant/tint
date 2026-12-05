//! The Stats page, and the listening history it reads (Views/StatsView.swift,
//! Stats/StatsModel.swift and `ListeningRecorder` on the Mac).
//!
//! The history is told of every change of song and of playing, and once more
//! when the song playing has been heard long enough to count: one timer per
//! song, never a clock. It lives on a thread of its own, which reads the file
//! on first use and appends a line when a play counts or ends; the page's
//! numbers are worked out there too (20,000 plays, four periods: 9 ms).

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use slint::{ComponentHandle, Model, ModelRc, SharedString, Timer, TimerMode, VecModel};
use tint_history::{Calendar, Credit, History, ListeningStats, Period, Song, Step, Summary, Tracker};
use tint_player::PlayRequest;
use tint_web::{Artist, Connection, TopRange, Track};

use super::library::{Route, ask};
use super::pages::{artist_card, track_row};
use super::{App, with};
use crate::thumbs::{self, Size};
use crate::vault::Vault;
use crate::{Card, LoadState, StatsData, Surface, TrackRow};

type Job = Box<dyn FnOnce(&mut History) + Send>;

/// Spotify refreshes its ranking about once a day; asked again after an hour.
const RANKING_LIFE: Duration = Duration::from_secs(3600);
/// Ten of Spotify's songs at first; the rest on request.
const FIRST_SONGS: usize = 10;
/// Fifty is the most one request gives.
const RANKED: usize = 50;

/// The history's own thread. Jobs run in the order sent, so a play that goes
/// on is never overtaken by its shorter self. Mix reads the history through a
/// copy of it.
#[derive(Clone)]
pub(super) struct Keeper {
    jobs: mpsc::Sender<Job>,
}

impl Keeper {
    fn new(file: Option<PathBuf>) -> Option<Keeper> {
        let (jobs, inbox) = mpsc::channel::<Job>();
        std::thread::Builder::new()
            .name("history".into())
            .spawn(move || {
                let mut history = History::new(file);
                while let Ok(job) = inbox.recv() {
                    job(&mut history);
                }
            })
            .ok()?;
        Some(Keeper { jobs })
    }

    fn run(&self, job: impl FnOnce(&mut History) + Send + 'static) {
        let _ = self.jobs.send(Box::new(job));
    }

    /// Runs `job` in turn and waits for its answer. Only from a thread that
    /// may wait: never the interface's.
    pub(super) fn ask<T: Send + 'static>(&self, job: impl FnOnce(&mut History) -> T + Send + 'static) -> Option<T> {
        let (answer, answered) = mpsc::channel();
        self.run(move |history| {
            let _ = answer.send(job(history));
        });
        answered.recv().ok()
    }
}

struct Ranking {
    artists: Vec<Artist>,
    tracks: Vec<Track>,
    loaded: Instant,
}

/// The page's two choices, remembered between launches as the Mac's are.
#[derive(Serialize, Deserialize)]
struct Prefs {
    #[serde(default)]
    period: String,
    #[serde(default)]
    range: String,
}

#[derive(Default)]
struct Models {
    bars: Rc<VecModel<crate::StatBar>>,
    artists: Rc<VecModel<crate::StatArtist>>,
    songs: Rc<VecModel<crate::StatSong>>,
    ranked_artists: Rc<VecModel<Card>>,
    ranked_songs: Rc<VecModel<TrackRow>>,
}

pub(super) struct StatsState {
    keeper: Option<Keeper>,
    tracker: Tracker,
    /// The song and playing state the tracker was last told of.
    told: Option<(String, bool)>,
    /// Wakes the tracker when the song playing is due to count.
    wake: Timer,
    /// Goes up with every play stored.
    revision: u64,
    summary: Option<Summary>,
    period: Period,
    range: TopRange,
    rankings: HashMap<TopRange, Ranking>,
    errors: HashMap<TopRange, String>,
    loading: HashSet<TopRange>,
    shown_songs: usize,
    /// Covers on their way; dropped with the page's rows.
    covers: Vec<tint_artwork::Request>,
    models: Models,
    prefs: Option<PathBuf>,
}

impl Default for StatsState {
    fn default() -> StatsState {
        StatsState {
            keeper: None,
            tracker: Tracker::default(),
            told: None,
            wake: Timer::default(),
            revision: 0,
            summary: None,
            period: Period::Week,
            range: TopRange::Weeks,
            rankings: HashMap::new(),
            errors: HashMap::new(),
            loading: HashSet::new(),
            shown_songs: FIRST_SONGS,
            covers: Vec::new(),
            models: Models::default(),
            prefs: None,
        }
    }
}

const PERIODS: [Period; 4] = Period::ALL;
const RANGES: [TopRange; 3] = TopRange::ALL;

impl StatsState {
    pub(super) fn new(vault: &Vault) -> StatsState {
        let prefs = vault.path("stats.json");
        let saved: Option<Prefs> = prefs.as_ref().and_then(|file| std::fs::read(file).ok()).and_then(|bytes| serde_json::from_slice(&bytes).ok());
        StatsState {
            keeper: Keeper::new(vault.path("plays.jsonl")),
            period: saved.as_ref().and_then(|saved| Period::from_key(&saved.period)).unwrap_or(Period::Week),
            range: saved.as_ref().and_then(|saved| RANGES.into_iter().find(|range| range.name() == saved.range)).unwrap_or(TopRange::Weeks),
            prefs,
            ..StatsState::default()
        }
    }

    pub(super) fn keeper(&self) -> Option<Keeper> {
        self.keeper.clone()
    }

    fn save_prefs(&self) {
        let Some(file) = &self.prefs else { return };
        let prefs = Prefs { period: self.period.key().into(), range: self.range.name().into() };
        if let Ok(bytes) = serde_json::to_vec(&prefs) {
            let _ = std::fs::write(file, bytes);
        }
    }
}

impl App {
    pub(super) fn bind_stats(&mut self, window: &crate::MainWindow) {
        self.stats = StatsState::new(&self.vault);
        let data = window.global::<StatsData>();
        let models = &self.stats.models;
        data.set_bars(ModelRc::from(models.bars.clone()));
        data.set_top_artists(ModelRc::from(models.artists.clone()));
        data.set_top_songs(ModelRc::from(models.songs.clone()));
        data.set_ranked_artists(ModelRc::from(models.ranked_artists.clone()));
        data.set_ranked_songs(ModelRc::from(models.ranked_songs.clone()));
        data.set_period(PERIODS.iter().position(|period| *period == self.stats.period).unwrap_or(1) as i32);
        data.set_range(RANGES.iter().position(|range| *range == self.stats.range).unwrap_or(0) as i32);
        data.on_choose_period(|index| with(|app| {
            app.stats.period = PERIODS[index.clamp(0, 3) as usize];
            app.stats.save_prefs();
            app.show_own_numbers();
        }));
        data.on_choose_range(|index| with(|app| {
            app.stats.range = RANGES[index.clamp(0, 2) as usize];
            app.stats.shown_songs = FIRST_SONGS;
            app.stats.save_prefs();
            app.load_ranking(false);
            app.show_ranking();
        }));
        data.on_open_artist(|index| with(|app| app.open_stat_artist(index.max(0) as usize)));
        data.on_play_song(|index| with(|app| app.play_stat_song(index.max(0) as usize)));
        data.on_play_ranked(|index| with(|app| app.play_ranked(index.max(0) as usize)));
        data.on_show_more(|| with(|app| {
            app.stats.shown_songs = usize::MAX;
            app.show_ranking();
        }));
        data.on_retry(|| with(|app| {
            app.load_ranking(true);
            app.show_ranking();
        }));
    }

    /// Tells the history what plays. Called on every change the player reports;
    /// only a change of song or of playing reaches the tracker, as on the Mac.
    pub(super) fn track_listening(&mut self) {
        let state = self.player.state();
        let connected = state.is_connected();
        let key = (state.track.as_ref().filter(|_| connected).map_or_else(String::new, |track| track.uri.clone()), connected && state.is_playing);
        if self.stats.told.as_ref() == Some(&key) {
            return;
        }
        self.stats.told = Some(key);
        self.tell_tracker();
    }

    fn tell_tracker(&mut self) {
        let state = self.player.state();
        let connected = state.is_connected();
        let song = state.track.as_ref().filter(|_| connected).map(|track| Song {
            uri: track.uri.clone(),
            name: track.name.clone(),
            artists: track.artists.iter().map(|artist| Credit { name: artist.name.clone(), uri: artist.uri.clone() }).collect(),
            album: track.album.clone(),
            cover: track.cover_url.clone(),
            duration_ms: track.duration_ms,
        });
        let playing = connected && state.is_playing;
        if let Some(play) = self.stats.tracker.update(song.as_ref(), playing, tint_history::now())
            && let Some(keeper) = &self.stats.keeper
        {
            keeper.run(move |history| {
                history.record(play);
                let _ = slint::invoke_from_event_loop(|| with(|app| app.play_recorded()));
            });
        }
        match self.stats.tracker.until_counted() {
            Some(wait) => self.stats.wake.start(TimerMode::SingleShot, Duration::from_secs_f64(wait + 0.5), || with(|app| app.tell_tracker())),
            None => self.stats.wake.stop(),
        }
    }

    fn play_recorded(&mut self) {
        self.stats.revision += 1;
        if self.stats_shown() {
            self.summarize();
        }
    }

    fn stats_shown(&self) -> bool {
        self.browser.route == Route::Stats && self.surface() == Surface::Library
    }

    /// The page has come into view: its numbers are worked out again (the day
    /// may have turned since), and Spotify's ranking asked for if it's old.
    pub(super) fn show_stats(&mut self) {
        self.summarize();
        self.load_ranking(false);
        self.show_own_numbers();
        self.show_ranking();
    }

    fn summarize(&mut self) {
        let Some(keeper) = &self.stats.keeper else { return };
        let revision = self.stats.revision;
        keeper.run(move |history| {
            let plays = history.plays();
            let summary = Summary::new(&plays, tint_history::now(), &Calendar::local());
            let _ = slint::invoke_from_event_loop(move || with(|app| {
                // A play stored meanwhile asks again; this one is still better than nothing.
                if app.stats.summary.as_ref() != Some(&summary) || revision != app.stats.revision {
                    app.stats.summary = Some(summary);
                    app.show_own_numbers();
                }
            }));
        });
    }

    fn show_own_numbers(&mut self) {
        let Some(window) = self.window.upgrade() else { return };
        let data = window.global::<StatsData>();
        let Some(summary) = &self.stats.summary else {
            data.set_ready(false);
            return;
        };
        let calendar = Calendar::local();
        let stats = summary.get(self.stats.period).clone();
        data.set_ready(true);
        data.set_counted(summary.since.is_some());
        data.set_note(note(summary.since, &calendar).into());
        let tiles: Vec<SharedString> =
            [tint_history::duration(stats.seconds), grouped(stats.plays), grouped(stats.songs as i64), grouped(stats.artists as i64)].into_iter().map(Into::into).collect();
        data.set_tiles(ModelRc::new(VecModel::from(tiles)));
        data.set_chart_title(chart_title(stats.step).into());
        data.set_chart_most(most_line(&stats, &calendar).into());
        self.stats.models.bars.set_vec(bars(&stats, &calendar));
        data.set_nothing(
            match (stats.plays, stats.period) {
                (0, Period::Today) => "Nothing played in Tint today yet.",
                (0, _) => "Nothing played in Tint in these days.",
                _ => "",
            }
            .into(),
        );
        let most = stats.top_artists.first().map_or(1, |artist| artist.seconds.max(1));
        self.stats.models.artists.set_vec(
            stats
                .top_artists
                .iter()
                .map(|artist| crate::StatArtist { name: artist.name.as_str().into(), time: tint_history::duration(artist.seconds).into(), share: artist.seconds as f32 / most as f32 })
                .collect::<Vec<_>>(),
        );
        let library = &self.browser.library;
        let rows: Vec<crate::StatSong> = stats
            .top_songs
            .iter()
            .enumerate()
            .map(|(index, song)| crate::StatSong { song: stat_row(song, index as i32 + 1, library.is_liked(&song.uri)), plays: format!("{}×", song.plays).into() })
            .collect();
        self.stats.models.songs.set_vec(rows);
        let uris: Vec<String> = stats.top_songs.iter().map(|song| song.uri.clone()).collect();
        let urls: Vec<Option<String>> = stats.top_songs.iter().map(|song| song.cover.clone()).collect();
        self.stats.covers.clear();
        self.stat_covers(urls, Size::Row, |models, row, image| {
            if let Some(mut entry) = models.songs.row_data(row) {
                entry.song.has_cover = true;
                entry.song.cover = image;
                models.songs.set_row_data(row, entry);
            }
        });
        self.want_liked(uris.iter().map(String::as_str));
    }

    /// Loads covers for rows of the page's own lists and puts each in place as it arrives.
    fn stat_covers(&mut self, urls: Vec<Option<String>>, size: Size, put: fn(&Models, usize, slint::Image)) {
        for (row, url) in urls.into_iter().enumerate() {
            let Some(url) = url.filter(|url| !url.is_empty()) else { continue };
            if let Some(pixels) = self.browser.thumbs.cached(&url, size) {
                put(&self.stats.models, row, thumbs::image(&pixels));
                continue;
            }
            let request = self.browser.thumbs.load(&url, size, move |pixels| with(|app| {
                if app.stats_shown() {
                    put(&app.stats.models, row, thumbs::image(&pixels));
                }
            }));
            self.stats.covers.push(request);
        }
    }

    fn load_ranking(&mut self, again: bool) {
        if self.browser.library.connection() != &Connection::Connected {
            return;
        }
        let range = self.stats.range;
        if !again && self.stats.rankings.get(&range).is_some_and(|known| known.loaded.elapsed() < RANKING_LIFE) {
            return;
        }
        if !self.stats.loading.insert(range) {
            return;
        }
        self.stats.errors.remove(&range);
        ask(
            self,
            move |client| (client.top_artists_over(range, RANKED), client.top_tracks_over(range, RANKED)),
            move |app, (artists, tracks)| {
                app.stats.loading.remove(&range);
                match (artists, tracks) {
                    (Ok(artists), Ok(tracks)) => {
                        app.stats.rankings.insert(range, Ranking { artists, tracks, loaded: Instant::now() });
                    }
                    (Err(error), _) | (_, Err(error)) => {
                        app.stats.errors.insert(range, error.to_string());
                    }
                }
                if app.stats_shown() && app.stats.range == range {
                    app.show_ranking();
                }
            },
        );
    }

    fn show_ranking(&mut self) {
        let Some(window) = self.window.upgrade() else { return };
        let data = window.global::<StatsData>();
        let connected = self.browser.library.connection() == &Connection::Connected;
        data.set_connected(connected);
        let range = self.stats.range;
        let Some(ranking) = self.stats.rankings.get(&range) else {
            let failed = self.stats.errors.get(&range);
            data.set_ranking_state(if failed.is_some() { LoadState::Failed } else { LoadState::Loading });
            data.set_ranking_error(failed.map(String::as_str).unwrap_or_default().into());
            self.stats.models.ranked_artists.set_vec(Vec::new());
            self.stats.models.ranked_songs.set_vec(Vec::new());
            return;
        };
        let library = &self.browser.library;
        let shown = ranking.tracks.len().min(self.stats.shown_songs);
        data.set_ranking_state(LoadState::Ready);
        data.set_can_show_more(shown < ranking.tracks.len());
        self.stats.models.ranked_artists.set_vec(ranking.artists.iter().map(artist_card).collect::<Vec<_>>());
        self.stats.models.ranked_songs.set_vec(ranking.tracks[..shown].iter().map(|track| track_row(track, 0, library.is_liked(&track.uri))).collect::<Vec<_>>());
        let thumbs = &self.browser.thumbs;
        let artist_urls: Vec<Option<String>> = ranking.artists.iter().map(|artist| thumbs.pick(&artist.images, Size::Card).map(str::to_owned)).collect();
        let song_urls: Vec<Option<String>> =
            ranking.tracks[..shown].iter().map(|track| track.album.as_ref().and_then(|album| thumbs.pick(&album.images, Size::Row)).map(str::to_owned)).collect();
        let uris: Vec<String> = ranking.tracks[..shown].iter().map(|track| track.uri.clone()).collect();
        self.stat_covers(artist_urls, Size::Card, |models, row, image| {
            if let Some(mut card) = models.ranked_artists.row_data(row) {
                card.has_cover = true;
                card.cover = image;
                models.ranked_artists.set_row_data(row, card);
            }
        });
        self.stat_covers(song_urls, Size::Row, |models, row, image| {
            if let Some(mut song) = models.ranked_songs.row_data(row) {
                song.has_cover = true;
                song.cover = image;
                models.ranked_songs.set_row_data(row, song);
            }
        });
        self.want_liked(uris.iter().map(String::as_str));
    }

    /// Brings the page's stars in line with what is known of these songs.
    pub(super) fn stats_show_liked(&mut self, uris: &[String]) {
        let library = &self.browser.library;
        let models = &self.stats.models;
        for (index, mut entry) in models.songs.iter().enumerate() {
            if uris.iter().any(|uri| uri.as_str() == entry.song.uri.as_str()) {
                entry.song.liked = library.is_liked(&entry.song.uri).unwrap_or(false);
                models.songs.set_row_data(index, entry);
            }
        }
        for (index, mut row) in models.ranked_songs.iter().enumerate() {
            if uris.iter().any(|uri| uri.as_str() == row.uri.as_str()) {
                row.liked = library.is_liked(&row.uri).unwrap_or(false);
                models.ranked_songs.set_row_data(index, row);
            }
        }
    }

    /// The artist's page, or a search for a name stored without a link.
    fn open_stat_artist(&mut self, index: usize) {
        let Some(artist) = self.stats.summary.as_ref().and_then(|summary| summary.get(self.stats.period).top_artists.get(index)).cloned() else { return };
        if let Some(id) = artist.uri.as_deref().and_then(|uri| tint_web::uri::id(uri, tint_web::uri::Kind::Artist)) {
            self.go(Route::Artist(id.to_owned()));
            return;
        }
        // Typed into the toolbar's field once this call has let go of the app.
        let window = self.window.clone();
        Timer::single_shot(Duration::ZERO, move || {
            if let Some(window) = window.upgrade() {
                let shell = window.global::<crate::Shell>();
                shell.set_search_text(artist.name.as_str().into());
                shell.invoke_search_accepted(artist.name.as_str().into());
            }
        });
    }

    /// Plays the own top list from this song, so next and previous move through it.
    fn play_stat_song(&mut self, index: usize) {
        let Some(songs) = self.stats.summary.as_ref().map(|summary| summary.get(self.stats.period).top_songs.clone()) else { return };
        let Some(song) = songs.get(index) else { return };
        let selected = tint_soloist::TrackInfo {
            uri: song.uri.clone(),
            name: song.name.clone(),
            artists: song
                .artists
                .iter()
                .enumerate()
                .map(|(at, name)| tint_soloist::Artist { name: name.clone(), uri: song.artist_uris.get(at).cloned() })
                .collect(),
            album: song.album.clone(),
            duration_ms: song.duration_ms as f64,
            explicit: false,
            cover_url: song.cover.clone(),
        };
        let request = PlayRequest { tracks: Some(songs.iter().map(|song| song.uri.clone()).collect()), start_uri: Some(song.uri.clone()), ..Default::default() };
        self.change(|player| player.play(request, Some(selected), Instant::now()));
    }

    fn play_ranked(&mut self, index: usize) {
        let Some(ranking) = self.stats.rankings.get(&self.stats.range) else { return };
        let Some(track) = ranking.tracks.get(index) else { return };
        let request = PlayRequest { tracks: Some(ranking.tracks.iter().map(|track| track.uri.clone()).collect()), start_uri: Some(track.uri.clone()), ..Default::default() };
        self.change(|player| player.play(request, None, Instant::now()));
    }
}

/// A song of the own list as a row, so it has the menu every song has.
fn stat_row(song: &tint_history::StatSong, number: i32, liked: Option<bool>) -> TrackRow {
    let aligned = song.artist_uris.len() == song.artists.len();
    let artists: Vec<crate::ArtistRef> = song
        .artists
        .iter()
        .enumerate()
        .map(|(at, name)| crate::ArtistRef {
            id: aligned.then(|| tint_web::uri::id(&song.artist_uris[at], tint_web::uri::Kind::Artist)).flatten().unwrap_or_default().into(),
            name: name.as_str().into(),
        })
        .collect();
    TrackRow {
        uri: song.uri.as_str().into(),
        number,
        title: song.name.as_str().into(),
        explicit: false,
        artists: ModelRc::new(VecModel::from(artists)),
        artist_line: song.artist_line().into(),
        album: song.album.as_deref().unwrap_or_default().into(),
        album_id: SharedString::new(),
        duration: tint_web::format::duration(song.duration_ms.max(0) as u32).into(),
        cover: Default::default(),
        has_cover: false,
        liked: liked.unwrap_or(false),
        saved: liked.unwrap_or(false),
        unplayable: false,
        local: !tint_web::uri::is_catalog_track(&song.uri),
    }
}

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// Says since when Tint has been counting: the history began with this version.
fn note(since: Option<f64>, calendar: &Calendar) -> String {
    let what = "What you listened to in Tint on this PC, for 30 seconds or more.";
    let Some(since) = since else { return what.into() };
    let day = calendar.day(since);
    if day == calendar.day(tint_history::now()) {
        return format!("{what} Counting since today.");
    }
    let (year, month, date) = tint_history::civil(day);
    format!("{what} Counting since {date} {} {year}.", MONTHS[(month - 1) as usize])
}

fn chart_title(step: Step) -> &'static str {
    match step {
        Step::Hour => "Listening by the hour",
        Step::Day => "Listening by the day",
        Step::Week => "Listening by the week",
        Step::Month => "Listening by the month",
    }
}

/// "Most: Wed, 2 Dec, 51 min": the first of the busiest bars.
fn most_line(stats: &ListeningStats, calendar: &Calendar) -> String {
    let most = stats.bars.iter().map(|bar| bar.seconds).max().unwrap_or(0);
    let Some(busiest) = stats.bars.iter().find(|bar| bar.seconds == most).filter(|_| most > 0) else { return String::new() };
    format!("Most: {}, {}", tint_history::bar_label(busiest.start, stats.step, true, stats.bars.len(), calendar), tint_history::duration(most))
}

fn bars(stats: &ListeningStats, calendar: &Calendar) -> Vec<crate::StatBar> {
    let most = stats.bars.iter().map(|bar| bar.seconds).max().unwrap_or(0).max(1);
    let count = stats.bars.len();
    stats
        .bars
        .iter()
        .enumerate()
        .map(|(index, bar)| crate::StatBar {
            share: bar.seconds as f32 / most as f32,
            label: if tint_history::labelled(index, count, stats.step) { tint_history::bar_label(bar.start, stats.step, false, count, calendar).into() } else { SharedString::new() },
            tip: format!("{}: {}", tint_history::bar_label(bar.start, stats.step, true, count, calendar), tint_history::duration(bar.seconds)).into(),
        })
        .collect()
}

/// "1,046"
fn grouped(number: i64) -> String {
    let digits = number.abs().to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3 + 1);
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    if number < 0 { format!("-{out}") } else { out }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_grouped() {
        assert_eq!(grouped(0), "0");
        assert_eq!(grouped(999), "999");
        assert_eq!(grouped(1046), "1,046");
        assert_eq!(grouped(1_234_567), "1,234,567");
    }
}
