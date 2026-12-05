//! The Mix page and the mix behind it (Views/MixView.swift and Mix/MixWiring.swift
//! on the Mac). The mix is tint-mix's; this file hands it Tint's history, the
//! Spotify library and the player, and words what it is for the page.
//!
//! The mix runs no clock: it follows the player's changes of song and of
//! playing, and its own threads say when they have something (`mix_settle`).
//! It goes on with the page closed; the page is only filled while it shows.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use slint::{ComponentHandle, ModelRc, SharedString, Timer, VecModel};
use tint_mix::{Config, Ending, Energy, Length, Liked, Mix, Mood, NowPlaying, Origin, Phase, Problem, Recipe, ReccoBeats, Song, Source};
use tint_player::{Changes, Player, PlayRequest};
use tint_soloist::{SoloistBackend, TrackInfo};
use tint_web::{Client, Track};

use super::library::Route;
use super::pages::track_row;
use super::stats::Keeper;
use super::{App, with};
use crate::thumbs::{self, Size};
use crate::{MixData, MixPhase, MixRow, MixRowState, Surface, TrackRow};

/// Rows of what's next: enough to see where the mix is heading.
const SHOWN: usize = 12;

/// The listener's side of a mix: Tint's history on this PC and the Spotify
/// library, asked from the mix's own threads.
struct Listener {
    client: Client,
    history: Option<Keeper>,
}

impl tint_mix::Library for Listener {
    fn listened(&self, since: f64) -> Vec<String> {
        let plays = self.history.as_ref().and_then(|history| history.ask(move |history| history.plays_since(since))).unwrap_or_default();
        plays.into_iter().filter_map(|play| tint_mix::id_of(&play.uri)).collect()
    }

    fn heard(&self) -> HashSet<String> {
        let heard = self.history.as_ref().and_then(|history| history.ask(|history| history.heard())).unwrap_or_default();
        heard.iter().filter_map(|uri| tint_mix::id_of(uri)).collect()
    }

    fn recently_played(&self) -> Result<Vec<String>, String> {
        let played = self.client.recently_played().map_err(|error| error.to_string())?;
        Ok(played.into_iter().filter_map(|item| item.track.id).collect())
    }

    fn liked_songs(&self, offset: usize) -> Result<(Vec<Track>, usize), String> {
        let page = self.client.saved_tracks(offset).map_err(|error| error.to_string())?;
        let tracks: Vec<Track> = page.items.into_iter().map(|saved| saved.track).collect();
        let total = page.total.map_or(tracks.len(), |total| total as usize);
        Ok((tracks, total))
    }

    fn liked(&self, among: &[String]) -> Result<HashSet<String>, String> {
        let uris: Vec<String> = among.iter().map(|id| format!("spotify:track:{id}")).collect();
        let flags = self.client.library_contains(&uris).map_err(|error| error.to_string())?;
        Ok(flags.into_iter().filter(|(_, liked)| *liked).filter_map(|(uri, _)| tint_mix::id_of(&uri)).collect())
    }

    fn track(&self, id: &str) -> Result<Track, String> {
        self.client.track(id).map_err(|error| error.to_string())
    }
}

/// The player as a mix sees it, for one call; what the calls changed is shown after.
struct Hands<'a> {
    player: &'a mut Player<SoloistBackend>,
    changes: Changes,
}

impl tint_mix::Player for Hands<'_> {
    fn playing_uri(&self) -> Option<String> {
        self.player.state().track.as_ref().map(|track| track.uri.clone())
    }

    /// One song by itself: with Soloist that needs no playback permission,
    /// and what follows comes from the queue.
    fn start(&mut self, song: &Song, details: Option<&Track>) -> bool {
        let selected = TrackInfo {
            uri: song.uri(),
            name: details.map_or_else(|| song.title.clone(), |track| track.name.clone()),
            artists: match details {
                Some(track) => track.artists.iter().map(|artist| tint_soloist::Artist { name: artist.name.clone(), uri: artist.uri.clone() }).collect(),
                None => song.artists.iter().map(|name| tint_soloist::Artist { name: name.clone(), uri: None }).collect(),
            },
            album: details.and_then(|track| track.album.as_ref()).map(|album| album.name.clone()),
            duration_ms: song.duration_ms as f64,
            explicit: details.is_some_and(|track| track.explicit),
            cover_url: details.and_then(|track| track.album.as_ref()).and_then(|album| album.images.first()).map(|image| image.url.clone()),
        };
        let request = PlayRequest { tracks: Some(vec![song.uri()]), ..Default::default() };
        self.changes |= self.player.play(request, Some(selected), Instant::now());
        self.player.state().last_error.is_none()
    }

    fn queue(&mut self, song: &Song) -> bool {
        if !self.player.state().is_connected() {
            return false;
        }
        self.changes |= self.player.add_to_queue(&song.uri());
        true
    }
}

#[derive(Default)]
pub(super) struct MixState {
    mix: Option<Mix>,
    next: Rc<VecModel<MixRow>>,
    /// The track IDs of the rows of `next`, for taking one out.
    next_ids: Vec<String>,
    /// Covers on their way, by address.
    covers: HashMap<String, tint_artwork::Request>,
    /// A word from the mix's threads is on its way to the interface thread.
    told: Arc<AtomicBool>,
}

impl App {
    pub(super) fn bind_mix(&mut self, window: &crate::MainWindow) {
        let told = Arc::clone(&self.mix.told);
        let config = Config {
            recipe_path: self.vault.path("mix.json"),
            start_of_day: Box::new(|now| tint_history::Calendar::local().start_of_day(now)),
            changed: Box::new(move || {
                // One word at a time: the interface reads the whole state when it gets there.
                if !told.swap(true, Ordering::AcqRel) {
                    let _ = slint::invoke_from_event_loop(|| with(|app| app.mix_settle()));
                }
            }),
            ..Config::default()
        };
        let listener = Listener { client: self.browser.client.clone(), history: self.stats.keeper() };
        self.mix.mix = Some(Mix::new(ReccoBeats::new(), listener, config));

        let data = window.global::<MixData>();
        data.set_next(ModelRc::from(self.mix.next.clone()));
        data.on_answered(|| with(|app| app.mix_answered()));
        data.on_create(|| with(|app| {
            if let Some(mix) = &app.mix.mix {
                mix.create();
            }
            app.show_mix();
        }));
        data.on_stop(|| with(|app| app.mix_do(Mix::stop)));
        data.on_retry(|| with(|app| app.mix_do(Mix::retry)));
        data.on_steer_mood(|step| with(|app| app.mix_steer(move |recipe| recipe.mood = if step < 0 { recipe.mood.sadder() } else { recipe.mood.happier() })));
        data.on_steer_energy(|step| with(|app| app.mix_steer(move |recipe| recipe.energy = if step < 0 { recipe.energy.calmer() } else { recipe.energy.livelier() })));
        data.on_set_no_liked(|on| with(|app| app.mix_steer(move |recipe| recipe.liked = if on { Liked::LeaveOut } else { Liked::Allow })));
        data.on_set_skip_heard(|on| with(|app| app.mix_steer(move |recipe| recipe.skip_heard = on)));
        data.on_remove(|index| with(|app| {
            if let (Some(mix), Some(id)) = (&app.mix.mix, app.mix.next_ids.get(index.max(0) as usize)) {
                mix.remove(id);
            }
            app.show_mix();
        }));
        self.show_mix_answers();
    }

    fn mix_do(&mut self, action: fn(&Mix)) {
        if let Some(mix) = &self.mix.mix {
            action(mix);
        }
        self.show_mix();
    }

    fn mix_steer(&mut self, change: impl FnOnce(&mut Recipe)) {
        if let Some(mix) = &self.mix.mix {
            mix.steer(change);
        }
        self.show_mix();
    }

    /// The questionnaire changed: remembered at once, as on the Mac.
    fn mix_answered(&mut self) {
        let (Some(window), Some(mix)) = (self.window.upgrade(), &self.mix.mix) else { return };
        let data = window.global::<MixData>();
        let pick = |index: i32, len: usize| index.clamp(0, len as i32 - 1) as usize;
        let recipe = Recipe {
            source: [Source::Today, Source::Week, Source::Liked][pick(data.get_source(), 3)],
            liked: [Liked::LeaveOut, Liked::Allow, Liked::Only][pick(data.get_liked(), 3)],
            skip_heard: data.get_heard() == 0,
            mood: Mood::ALL[pick(data.get_mood(), 5)],
            energy: Energy::ALL[pick(data.get_energy(), 3)],
            length: [Length::HalfHour, Length::Hour, Length::TwoHours, Length::Endless][pick(data.get_length(), 4)],
        };
        mix.set_draft(recipe);
    }

    /// The player's song or its playing changed: the mix's only clock. Called
    /// from `show` on every such change, whether the page shows or not.
    pub(super) fn mix_follow(&mut self) {
        let Some(mix) = &self.mix.mix else { return };
        let now = now_playing(&self.player);
        let mut hands = Hands { player: &mut self.player, changes: Changes::NONE };
        mix.player_changed(now.as_ref(), &mut hands);
        let changes = hands.changes;
        self.mix_changed(changes);
    }

    /// The mix's threads have something: the first song to start, the queue
    /// to top up, or only new state for the page.
    fn mix_settle(&mut self) {
        self.mix.told.store(false, Ordering::Release);
        let Some(mix) = &self.mix.mix else { return };
        let mut hands = Hands { player: &mut self.player, changes: Changes::NONE };
        mix.apply(&mut hands);
        let changes = hands.changes;
        self.mix_changed(changes);
    }

    fn mix_changed(&mut self, changes: Changes) {
        if !changes.is_empty() {
            // Shown once this call has let go of the app: `show` may be what called it.
            Timer::single_shot(Duration::ZERO, move || with(|app| app.show(changes)));
        }
        self.show_mix();
    }

    fn mix_shown(&self) -> bool {
        self.browser.route == Route::Mix && self.surface() == Surface::Library
    }

    /// Stars on the rows, when a liked state arrived.
    pub(super) fn mix_show_liked(&mut self) {
        self.show_mix();
    }

    fn show_mix_answers(&self) {
        let (Some(window), Some(mix)) = (self.window.upgrade(), &self.mix.mix) else { return };
        let data = window.global::<MixData>();
        let draft = mix.state().draft;
        data.set_source(match draft.source {
            Source::Today => 0,
            Source::Week => 1,
            Source::Liked => 2,
        });
        data.set_liked(liked_index(draft.liked));
        data.set_heard(if draft.skip_heard { 0 } else { 1 });
        data.set_mood(draft.mood.index() as i32);
        data.set_energy(draft.energy.index() as i32);
        data.set_length(match draft.length {
            Length::HalfHour => 0,
            Length::Hour => 1,
            Length::TwoHours => 2,
            Length::Endless => 3,
        });
    }

    /// Fills the page from the mix, when it shows: a dozen rows, and only on a
    /// change, never on a clock.
    pub(super) fn show_mix(&mut self) {
        if !self.mix_shown() {
            return;
        }
        let (Some(window), Some(mix)) = (self.window.upgrade(), &self.mix.mix) else { return };
        let data = window.global::<MixData>();
        self.show_mix_answers();
        let state = mix.state();
        data.set_phase(match state.phase {
            Phase::Idle => MixPhase::Idle,
            Phase::Preparing => MixPhase::Preparing,
            Phase::Starting => MixPhase::Starting,
            Phase::Running => MixPhase::Running,
        });
        data.set_ending(state.ending.map_or("", ending_line).into());
        data.set_problem(state.problem.as_ref().map_or("", problem_line).into());
        let asked = match state.recipe.source {
            Source::Today => Origin::Today,
            Source::Week => Origin::Week,
            Source::Liked => Origin::Liked,
        };
        data.set_origin(state.origin.filter(|origin| *origin != asked).map_or("", origin_line).into());
        data.set_liked_unchecked(state.liked_unchecked);
        data.set_choosing(state.is_choosing);
        data.set_live_mood(state.recipe.mood.index() as i32);
        data.set_live_energy(state.recipe.energy.index() as i32);
        data.set_live_liked(liked_index(state.recipe.liked));
        data.set_live_skip_heard(state.recipe.skip_heard);
        data.set_progress(match state.length_ms() {
            Some(length) => format!("{} / {}", clock(state.played_ms), clock(length)),
            None => "Keeps going".into(),
        }
        .into());
        data.set_nothing_next(
            if state.is_choosing {
                "Looking for songs that fit."
            } else if state.length_reached() {
                "That's the whole mix."
            } else {
                "Nothing more fits these answers yet."
            }
            .into(),
        );

        let library = &self.browser.library;
        let thumbs = &self.browser.thumbs;
        let mut wanted_details = Vec::new();
        let mut covers: Vec<(String, Option<Arc<thumbs::Pixels>>)> = Vec::new();
        let mut row = |song: &Song, row_state: MixRowState| {
            let details = state.details.get(&song.id);
            if details.is_none() {
                wanted_details.push(song.id.clone());
            }
            let mut row = mix_row(song, details, library.is_liked(&song.uri()));
            if let Some(url) = details.and_then(|track| track.album.as_ref()).and_then(|album| thumbs.pick(&album.images, Size::Row)) {
                let pixels = thumbs.cached(url, Size::Row);
                if let Some(pixels) = &pixels {
                    row.cover = thumbs::image(pixels);
                    row.has_cover = true;
                }
                covers.push((url.to_owned(), pixels));
            }
            MixRow { song: row, state: row_state }
        };
        let current = state.current.as_ref().map(|song| row(song, MixRowState::Playing));
        let shown: Vec<&Song> = state.queued.iter().chain(state.upcoming.iter().take(SHOWN)).collect();
        let rows: Vec<MixRow> = shown
            .iter()
            .enumerate()
            .map(|(index, song)| row(song, if index < state.queued.len() { MixRowState::Queued } else { MixRowState::Upcoming }))
            .collect();
        let uris: Vec<String> = state.current.iter().chain(shown.iter().copied()).map(Song::uri).collect();
        let ids: Vec<String> = shown.iter().map(|song| song.id.clone()).collect();
        drop(state);

        data.set_has_current(current.is_some());
        data.set_current(current.unwrap_or_default());
        self.mix.next.set_vec(rows);
        self.mix.next_ids = ids;
        for id in &wanted_details {
            mix.want_details(id);
        }
        // Covers not drawn yet come in and the rows are filled again; those
        // no longer shown are let go.
        let needed: HashSet<&String> = covers.iter().map(|(url, _)| url).collect();
        self.mix.covers.retain(|url, _| needed.contains(url));
        for (url, pixels) in covers {
            if pixels.is_some() || self.mix.covers.contains_key(&url) {
                continue;
            }
            let request = self.browser.thumbs.load(&url, Size::Row, |_| with(|app| app.show_mix()));
            self.mix.covers.insert(url, request);
        }
        self.want_liked(uris.iter().map(String::as_str));
    }
}

fn now_playing(player: &Player<SoloistBackend>) -> Option<NowPlaying> {
    let state = player.state();
    let track = state.track.as_ref()?;
    Some(NowPlaying {
        uri: track.uri.clone(),
        title: track.name.clone(),
        artists: track.artists.iter().map(|artist| artist.name.clone()).collect(),
        is_playing: state.is_playing,
        at_end: track.duration_ms > 0.0 && state.position_ms(Instant::now()) >= track.duration_ms - 3000.0,
    })
}

/// A song of the mix as a row: Spotify's own details where they have been
/// looked up, under the mix's ID (Spotify may answer with a relinked one).
fn mix_row(song: &Song, details: Option<&Track>, liked: Option<bool>) -> TrackRow {
    match details {
        Some(track) => {
            let mut row = track_row(track, 0, liked);
            row.uri = song.uri().into();
            row
        }
        None => {
            let artists: Vec<crate::ArtistRef> = song.artists.iter().map(|name| crate::ArtistRef { id: SharedString::new(), name: name.as_str().into() }).collect();
            TrackRow {
                uri: song.uri().into(),
                number: 0,
                title: song.title.as_str().into(),
                explicit: false,
                artists: ModelRc::new(VecModel::from(artists)),
                artist_line: song.artist_line().into(),
                album: SharedString::new(),
                album_id: SharedString::new(),
                duration: tint_web::format::duration(song.duration_ms.clamp(0, i64::from(u32::MAX)) as u32).into(),
                cover: Default::default(),
                has_cover: false,
                liked: liked.unwrap_or(false),
                saved: liked.unwrap_or(false),
                unplayable: false,
                local: false,
            }
        }
    }
}

fn liked_index(liked: Liked) -> i32 {
    match liked {
        Liked::LeaveOut => 0,
        Liked::Allow => 1,
        Liked::Only => 2,
    }
}

/// "11:40", "1:00:00".
fn clock(ms: i64) -> String {
    let seconds = ms.max(0) / 1000;
    if seconds >= 3600 {
        format!("{}:{:02}:{:02}", seconds / 3600, seconds % 3600 / 60, seconds % 60)
    } else {
        format!("{}:{:02}", seconds / 60, seconds % 60)
    }
}

fn ending_line(ending: Ending) -> &'static str {
    match ending {
        Ending::Complete => "The last mix played to its end.",
        Ending::Replaced => "The last mix stopped when something else started playing.",
    }
}

/// Said when the mix couldn't start from what was asked.
fn origin_line(origin: Origin) -> &'static str {
    match origin {
        Origin::Today => "This mix started from today's listening.",
        Origin::Week => "There wasn't enough listening today, so this mix started from this week's.",
        Origin::RecentlyPlayed => "Tint's own history is still thin, so this mix started from what Spotify says you played recently.",
        Origin::Liked => "There was no recent listening to start from, so this mix started from your liked songs.",
    }
}

fn problem_line(problem: &Problem) -> &'static str {
    match problem {
        Problem::NothingToStartFrom => "There's nothing to start from yet: no listening history, nothing recently played and no liked songs.",
        Problem::NoLikedSongs => "There are no liked songs to make a mix of.",
        Problem::UnknownSongs => "ReccoBeats doesn't know any of the songs this mix would start from. Try another place to start.",
        Problem::NothingFits => "Songs came back, but none fit these answers. Loosen the mood or allow more songs.",
        Problem::CannotPlay => "The first song couldn't be played. Check that Tint is connected to Spotify.",
        Problem::Unreachable(_) => "ReccoBeats couldn't be reached. Check the connection and try again.",
        Problem::Busy => "ReccoBeats is busy right now. Try again in a moment.",
        Problem::Service(_) => "ReccoBeats answered with an error. Try again in a moment.",
        Problem::Spotify(_) => "Spotify didn't answer. Try again in a moment.",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clocks() {
        assert_eq!(clock(700_000), "11:40");
        assert_eq!(clock(3_600_000), "1:00:00");
        assert_eq!(clock(-5), "0:00");
    }
}
