//! The mix behind its page. `tint-mix` chooses the songs; this hands it what was
//! listened to here, the listener's library and whatever plays, and shows what
//! came of it.
//!
//! A mix has no clock of its own. It is told when the song or the playing
//! changes, and its threads say when they have something for the player to do.
//! It goes on with its page closed.

use super::{PLAYING_EVERY, Session};
use crate::catalog;
use crate::history::Keeper;
use rune::Waker;
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tint_history::Calendar;
use tint_mix::{Catalog, Config, NowPlaying, Phase, Song};
use tint_player::PlayerState;
use tint_ui::app::State;
use tint_ui::mix::{Action, Ending, Energy, Length, Mix, Mood, Origin, Problem, Recipe, SHOWN, Saved, Source, Stage};
use tint_ui::model::{ArtistRef, Play, Track};
use tint_ui::navigation::Route;
use tint_ui::transport::Playback;
use tint_web::{ApiError, Client};

/// How long a mix's thread waits for the listening history, which may still be
/// copying what the other Tint has.
const PATIENCE: Duration = Duration::from_secs(5);

/// A song that stops this many seconds before its end has ended.
const END: f64 = 3.0;

/// What a mix is told of the listener, on its own threads.
struct Listener {
    client: Client,
    history: Keeper,
}

impl tint_mix::Library for Listener {
    fn listened(&self, since: f64) -> Vec<String> {
        let plays = self.history.ask(PATIENCE, move |history| history.plays_since(since)).unwrap_or_default();
        plays.iter().filter_map(|play| tint_mix::id_of(&play.uri)).collect()
    }

    fn heard(&self) -> HashSet<String> {
        let heard = self.history.ask(PATIENCE, |history| history.heard()).unwrap_or_default();
        heard.iter().filter_map(|uri| tint_mix::id_of(uri)).collect()
    }

    fn recently_played(&self) -> Result<Vec<String>, String> {
        let played = self.client.recently_played().map_err(|error| error.to_string())?;
        Ok(played.into_iter().filter_map(|item| item.track.id).collect())
    }

    fn liked_songs(&self, offset: usize) -> Result<(Vec<tint_web::Track>, usize), String> {
        let page = self.client.saved_tracks(offset).map_err(|error| error.to_string())?;
        let tracks: Vec<_> = page.items.into_iter().map(|saved| saved.track).collect();
        let total = page.total.map_or(tracks.len(), |total| total as usize);
        Ok((tracks, total))
    }

    fn liked(&self, among: &[String]) -> Result<HashSet<String>, String> {
        let uris: Vec<String> = among.iter().map(|id| format!("spotify:track:{id}")).collect();
        let flags = self.client.library_contains(&uris).map_err(|error| error.to_string())?;
        Ok(flags.into_iter().filter(|(_, liked)| *liked).filter_map(|(uri, _)| tint_mix::id_of(&uri)).collect())
    }

    fn track(&self, id: &str) -> Result<tint_web::Track, String> {
        self.client.track(id).map_err(|error| error.to_string())
    }
}

/// The player as a mix sees it for one call. The mix holds its own lock during
/// that call, so nothing reached from here may ask it anything.
struct Hands<'a> {
    session: &'a mut Session,
    state: &'a mut State,
}

impl tint_mix::Player for Hands<'_> {
    fn playing_uri(&self) -> Option<String> {
        // Also while another service has the sound: this one's song is what will be named.
        match self.session.engine() {
            Some(player) => player.track.as_ref().map(|track| track.uri.clone()),
            None => self.state.player.track.as_ref().map(|track| track.uri.clone()),
        }
    }

    /// The song by itself: what follows it comes from the queue. An engine here
    /// refuses at once; another device's refusal comes later, to `mix_refused`.
    fn start(&mut self, song: &Song, details: Option<&tint_web::Track>) -> bool {
        self.session.play(self.state, Play::Track(shown(song, details)));
        self.session.local().is_none_or(|player| player.last_error.is_none())
    }

    fn queue(&mut self, song: &Song) -> bool {
        self.session.queue(self.state, song.uri())
    }
}

/// What the mix was last told of the player: `Player::generation` with it, for
/// a song that starts again.
type Told = (u64, NowPlaying);

pub(super) struct Mixer {
    mix: Rc<tint_mix::Mix>,
    /// Its threads left something: a song to start, the queue to top up, or only
    /// news for the page.
    news: Arc<AtomicBool>,
    /// One plays or is about to, and has to be told what does.
    pub(super) on: bool,
    /// The running mix's answers.
    recipe: Recipe,
    told: Option<Told>,
    /// When the song that is on is over, on the app clock.
    ends: Option<f64>,
    /// Whatever plays refused the last mix's first song.
    refused: bool,
    /// Songs the mix counts as queued on another device, and Spotify couldn't take.
    owed: Vec<String>,
    /// A look at that device was answered since.
    pub(super) answers: bool,
}

impl Mixer {
    pub(super) fn new(client: Client, history: Keeper, songs: Arc<dyn Catalog>, wake: Waker) -> Mixer {
        let news = Arc::new(AtomicBool::new(false));
        let told = news.clone();
        let config = Config {
            start_of_day: Box::new(|now| Calendar::local().start_of_day(now)),
            changed: Box::new(move || {
                // One wake for many changes: the whole state is read when it is answered.
                if !told.swap(true, Ordering::AcqRel) {
                    wake();
                }
            }),
            ..Config::default()
        };
        let mix = Rc::new(tint_mix::Mix::new(songs, Listener { client, history }, config));
        let recipe = Recipe::default();
        Mixer { mix, news, on: false, recipe, told: None, ends: None, refused: false, owed: Vec::new(), answers: false }
    }
}

impl Drop for Mixer {
    /// Its threads may be waiting for an answer. What they do with it ends here.
    fn drop(&mut self) {
        self.mix.stop();
    }
}

impl Session {
    pub(super) fn mix(&mut self, state: &mut State, action: Action) {
        let mixer = &mut self.mixer;
        mixer.refused = false;
        match action {
            Action::Create => {
                mixer.recipe = state.settings.mix;
                mixer.mix.set_draft(recipe(mixer.recipe));
                mixer.mix.create();
            }
            Action::Stop => mixer.mix.stop(),
            Action::Retry => mixer.mix.retry(),
            Action::Steer(asked) => {
                mixer.recipe = asked;
                mixer.mix.steer(|current| *current = recipe(asked));
            }
            Action::Remove(uri) => {
                if let Some(id) = tint_mix::id_of(&uri) {
                    mixer.mix.remove(&id);
                }
            }
        }
        self.show_mix(state);
    }

    /// Another device wouldn't take a song. For the first of a mix, that is the
    /// end of it.
    pub(super) fn mix_refused(&mut self, state: &mut State) {
        if state.mix.stage == Stage::Starting {
            self.mixer.mix.stop();
            self.mixer.refused = true;
            self.show_mix(state);
        }
    }

    /// Another device's queue was sent a song of the mix. One that Spotify was too busy
    /// for, or that never reached it, is owed: without the next two the mix would end
    /// with the song that is on. Nobody is told, as there is nothing to be done about it.
    pub(super) fn handed_over(&mut self, state: &mut State, song: String, taken: Result<(), ApiError>) -> bool {
        let Err(
            ApiError::Network(_)
            | ApiError::RateLimited { .. }
            | ApiError::Http { status: 500.., .. }
            | ApiError::Token { status: 429 | 500.., .. },
        ) = taken
        else {
            return self.refused(state, taken);
        };
        self.mixer.owed.push(song);
        self.mixer.answers = false;
        self.next_read = state.now + PLAYING_EVERY;
        false
    }

    /// Sends the device what it is owed once Spotify answers, but for what the mix has
    /// gone past since. Only after the mix has heard what plays: it may be over by that.
    fn hand_over_again(&mut self, state: &mut State) {
        if !self.mixer.answers || self.device.is_none() {
            return;
        }
        for song in std::mem::take(&mut self.mixer.owed) {
            if state.mix.queued.iter().any(|track| track.uri == song) {
                self.queue(state, song);
            }
        }
    }

    /// Does what the mix's threads left for the player, and tells the mix what
    /// plays. True when its page has something new.
    pub(super) fn follow_mix(&mut self, state: &mut State) -> bool {
        let mix = self.mixer.mix.clone();
        let news = self.mixer.news.swap(false, Ordering::AcqRel);
        if news {
            mix.apply(&mut Hands { session: self, state });
        } else if !state.mix.is_on() {
            self.mixer.told = None;
            self.mixer.owed.clear();
            return false;
        }
        if self.local().is_some_and(|player| player.last_error.is_some()) {
            // The engine took the first song and then couldn't play it.
            self.mix_refused(state);
        }
        let now = self.heard_playing(state);
        if let Some(now) = &now {
            mix.player_changed(Some(now), &mut Hands { session: self, state });
        }
        let changed = (news || now.is_some()) && self.show_mix(state);
        self.hand_over_again(state);
        changed
    }

    /// The player on this computer, while it is Spotify's.
    fn engine(&self) -> Option<&PlayerState> {
        self.here.as_ref().filter(|_| self.playing_here).map(|here| here.player().state())
    }

    /// The same, while it is the one that plays. Another service's song is on the bar,
    /// and ends a mix as any other does.
    fn local(&self) -> Option<&PlayerState> {
        self.engine().filter(|_| self.aside.is_none())
    }

    /// The song that is on, when that or its playing isn't what the mix was told last.
    fn heard_playing(&mut self, state: &State) -> Option<NowPlaying> {
        let player = &state.player;
        let (uri, playing, left) = match self.local() {
            // Not the song that was picked but the one that plays: until the engine
            // names the pick, the one before may report once more.
            Some(local) => {
                let track = local.track.as_ref()?;
                (track.uri.as_str(), local.is_playing, track.duration_ms - local.position_ms(Instant::now()))
            }
            None if self.picked.is_some() || player.transport.playback == Playback::Loading => return None,
            None => (player.track.as_ref()?.uri.as_str(), player.clock.running, player.duration_ms() - player.position_ms(state.now)),
        };
        let left = left / 1000.0;
        // Spotify says of another device's song that has ended that it is paused at
        // its start, so when it was due to end counts as well.
        let over = !playing && (left <= END || self.mixer.ends.is_some_and(|ends| state.now >= ends - END));
        let ends = playing.then_some(state.now + left);
        let same = self.mixer.told.as_ref().is_some_and(|(generation, told)| {
            *generation == player.generation && told.uri == uri && told.is_playing == playing && told.at_end == over
        });
        let now = (!same).then(|| {
            let (title, artists) = match self.local().and_then(|local| local.track.as_ref()) {
                Some(track) => (track.name.clone(), track.artists.iter().map(|artist| artist.name.clone()).collect()),
                None => player.track.as_ref().map_or_else(Default::default, |track| (track.name.clone(), track.artists.iter().map(|artist| artist.name.clone()).collect())),
            };
            NowPlaying { uri: uri.to_owned(), title, artists, is_playing: playing, at_end: over }
        });
        self.mixer.ends = ends;
        if let Some(now) = &now {
            self.mixer.told = Some((player.generation, now.clone()));
        }
        now
    }

    /// Shows the mix as it stands, and has the songs in sight looked up for
    /// their covers. True when anything of it changed.
    pub(super) fn show_mix(&mut self, state: &mut State) -> bool {
        let mixer = &mut self.mixer;
        let from = mixer.mix.state();
        mixer.on = matches!(from.phase, Phase::Starting | Phase::Running);
        let songs = |songs: &[Song]| songs.iter().map(|song| shown(song, from.details.get(&song.id))).collect::<Vec<_>>();
        let mut current = songs(from.current.as_slice()).pop();
        if let (Some(current), Some((_, now))) = (&mut current, &mixer.told) {
            // Spotify may play a song under another of its addresses, which the bar shows.
            current.uri.clone_from(&now.uri);
        }
        let mix = Mix {
            stage: match from.phase {
                Phase::Idle => Stage::Idle,
                Phase::Preparing => Stage::Choosing,
                Phase::Starting => Stage::Starting,
                Phase::Running => Stage::Running,
            },
            recipe: mixer.recipe,
            ending: from.ending.map(|ending| match ending {
                tint_mix::Ending::Complete => Ending::Complete,
                tint_mix::Ending::Replaced => Ending::Replaced,
            }),
            problem: if mixer.refused { Some(Problem::CannotPlay) } else { from.problem.as_ref().map(problem) },
            origin: from.origin.map(origin).filter(|origin| *origin != wanted(mixer.recipe.source)),
            unchecked: from.liked_unchecked,
            searching: from.is_choosing,
            current,
            queued: songs(&from.queued),
            upcoming: songs(&from.upcoming),
            whole: from.length_reached(),
            played_ms: from.played_ms as f64,
        };
        let mut seen: Vec<String> = Vec::new();
        if state.nav.current() == &Route::Mix {
            let ahead = from.upcoming.iter().take(SHOWN);
            seen.extend(from.current.iter().chain(&from.queued).chain(ahead).map(|song| song.id.clone()));
        }
        drop(from);
        for id in seen {
            mixer.mix.want_details(&id);
        }
        if state.mix == mix {
            return false;
        }
        state.mix = mix;
        true
    }
}

/// A song of the mix as a row: as Spotify has it once it was looked up, under the
/// mix's own address, for Spotify may answer with another one's.
fn shown(song: &Song, details: Option<&tint_web::Track>) -> Track {
    let uri = song.uri();
    match details {
        Some(details) => Track { uri, ..catalog::track(details) },
        None => Track {
            uri,
            name: song.title.clone(),
            artists: song.artists.iter().map(|name| ArtistRef { name: name.clone(), uri: None }).collect(),
            album: None,
            duration_ms: song.duration_ms as f64,
            explicit: false,
            art: None,
            playable: true,
        },
    }
}

/// The page's answers as `tint-mix` takes them.
fn recipe(from: Recipe) -> tint_mix::Recipe {
    tint_mix::Recipe {
        source: match from.source {
            Source::Today => tint_mix::Source::Today,
            Source::Week => tint_mix::Source::Week,
            Source::Liked => tint_mix::Source::Liked,
        },
        liked: match from.saved {
            Saved::LeaveOut => tint_mix::Liked::LeaveOut,
            Saved::Allow => tint_mix::Liked::Allow,
            Saved::Only => tint_mix::Liked::Only,
        },
        skip_heard: from.unheard,
        mood: match from.mood {
            Mood::Sad => tint_mix::Mood::Sad,
            Mood::Mellow => tint_mix::Mood::Mellow,
            Mood::Any => tint_mix::Mood::Any,
            Mood::Bright => tint_mix::Mood::Bright,
            Mood::Happy => tint_mix::Mood::Happy,
        },
        energy: match from.energy {
            Energy::Calm => tint_mix::Energy::Calm,
            Energy::Any => tint_mix::Energy::Any,
            Energy::Energetic => tint_mix::Energy::Energetic,
        },
        length: match from.length {
            Length::HalfHour => tint_mix::Length::HalfHour,
            Length::Hour => tint_mix::Length::Hour,
            Length::TwoHours => tint_mix::Length::TwoHours,
            Length::Endless => tint_mix::Length::Endless,
        },
    }
}

fn origin(from: tint_mix::Origin) -> Origin {
    match from {
        tint_mix::Origin::Today => Origin::Today,
        tint_mix::Origin::Week => Origin::Week,
        tint_mix::Origin::Liked => Origin::Liked,
        tint_mix::Origin::RecentlyPlayed => Origin::RecentlyPlayed,
    }
}

/// Where a mix that got what it was asked for starts from.
fn wanted(source: Source) -> Origin {
    match source {
        Source::Today => Origin::Today,
        Source::Week => Origin::Week,
        Source::Liked => Origin::Liked,
    }
}

/// What went wrong, without the service's own words for it.
fn problem(from: &tint_mix::Problem) -> Problem {
    use tint_mix::Problem as From;
    match from {
        From::NothingToStartFrom => Problem::NothingToStartFrom,
        From::NoLikedSongs => Problem::NoLikedSongs,
        From::UnknownSongs => Problem::UnknownSongs,
        From::NothingFits => Problem::NothingFits,
        From::CannotPlay => Problem::CannotPlay,
        From::Unreachable(_) => Problem::Unreachable,
        From::Busy => Problem::Busy,
        From::Service(_) => Problem::Service,
        From::Spotify(_) => Problem::Spotify,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The numbers behind the answers are `tint-mix`'s; both sides must mean the same by them.
    #[test]
    fn the_answers_mean_the_same_on_both_sides() {
        assert_eq!(recipe(Recipe::default()), tint_mix::Recipe::default());
        for length in Length::ALL {
            assert_eq!(recipe(Recipe { length: *length, ..Recipe::default() }).length.milliseconds().map(|ms| ms as f64), length.ms());
        }
        let moods: Vec<_> = Mood::ALL.iter().map(|mood| recipe(Recipe { mood: *mood, ..Recipe::default() }).mood).collect();
        assert_eq!(moods, tint_mix::Mood::ALL);
        let energies: Vec<_> = Energy::ALL.iter().map(|energy| recipe(Recipe { energy: *energy, ..Recipe::default() }).energy).collect();
        assert_eq!(energies, tint_mix::Energy::ALL);
        assert_eq!(recipe(Recipe { saved: Saved::Only, ..Recipe::default() }).liked, tint_mix::Liked::Only);
    }
}
