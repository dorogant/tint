//! A mix made to order: what was asked for, what of it is playing and what
//! comes next, as plain data. A host does the choosing. A mix goes on with its
//! page closed, and with the window away.

mod page;

use crate::app::State as App;
use crate::model::Track;
use crate::navigation::Route;
use crate::settings::{choices, known};
use serde::{Deserialize, Serialize};
use std::hash::{DefaultHasher, Hash, Hasher};

pub(crate) use page::page;

/// Songs shown of what comes next: enough to see where the mix is heading.
pub const SHOWN: usize = 12;

choices! {
    /// The songs a mix looks for neighbours of.
    Source { #[default] Today => "Today's listening", Week => "This week's", Liked => "Liked songs" }
}

choices! {
    /// Whether songs the listener has saved may be in it.
    Saved { #[default] LeaveOut => "Leave out", Allow => "Allow", Only => "Only liked" }
}

choices! {
    Mood { Sad => "Sad", Mellow => "Mellow", #[default] Any => "Any", Bright => "Bright", Happy => "Happy" }
}

choices! {
    Energy { Calm => "Calm", #[default] Any => "Any", Energetic => "Energetic" }
}

choices! {
    Length { HalfHour => "30 min", #[default] Hour => "1 hour", TwoHours => "2 hours", Endless => "Keep going" }
}

impl Length {
    /// None keeps going.
    pub fn ms(self) -> Option<f64> {
        const MINUTE: f64 = 60_000.0;
        match self {
            Length::HalfHour => Some(30.0 * MINUTE),
            Length::Hour => Some(60.0 * MINUTE),
            Length::TwoHours => Some(120.0 * MINUTE),
            Length::Endless => None,
        }
    }
}

/// The answers a mix is made from. The questionnaire's are kept with the
/// settings; a running mix has its own, which its switches change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Recipe {
    #[serde(deserialize_with = "known")]
    pub source: Source,
    #[serde(deserialize_with = "known")]
    pub saved: Saved,
    /// Nothing that was already played in Tint on this computer.
    pub unheard: bool,
    #[serde(deserialize_with = "known")]
    pub mood: Mood,
    #[serde(deserialize_with = "known")]
    pub energy: Energy,
    #[serde(deserialize_with = "known")]
    pub length: Length,
}

impl Default for Recipe {
    fn default() -> Recipe {
        Recipe { source: Source::Today, saved: Saved::LeaveOut, unheard: true, mood: Mood::Any, energy: Energy::Any, length: Length::Hour }
    }
}

/// How far a mix has come.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Stage {
    /// There is none.
    #[default]
    Idle,
    /// Its songs are being gathered.
    Choosing,
    /// Its first song was sent to the player and hasn't begun.
    Starting,
    Running,
}

/// Why the last mix is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    /// It reached the length asked for.
    Complete,
    /// The listener played something else.
    Replaced,
}

/// Where a mix's songs came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Today,
    Week,
    Liked,
    /// What Spotify says was played lately, on any device.
    RecentlyPlayed,
}

/// Why there is no mix, or no more of one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    /// No history, nothing recently played and no liked songs.
    NothingToStartFrom,
    NoLikedSongs,
    /// The service knows none of the songs it would start from.
    UnknownSongs,
    /// Songs came back and the answers leave none of them.
    NothingFits,
    /// The player refused the first song.
    CannotPlay,
    /// The service that suggests songs couldn't be reached, is busy, or failed.
    Unreachable,
    Busy,
    Service,
    Spotify,
}

impl Ending {
    /// The sentence for it, in English: the key it is translated by.
    pub fn words(self) -> &'static str {
        match self {
            Ending::Complete => "The last mix played to its end.",
            Ending::Replaced => "The last mix stopped when something else started playing.",
        }
    }
}

impl Origin {
    /// What to say when it isn't what was asked for.
    pub fn words(self) -> &'static str {
        match self {
            Origin::Today => "This mix started from today's listening.",
            Origin::Week => "There wasn't enough listening today, so this mix started from this week's.",
            Origin::RecentlyPlayed => "Tint's own history is still thin, so this mix started from what Spotify says you played recently.",
            Origin::Liked => "There was no recent listening to start from, so this mix started from your liked songs.",
        }
    }
}

impl Problem {
    pub fn words(self) -> &'static str {
        match self {
            Problem::NothingToStartFrom => "There's nothing to start from yet: no listening history, nothing recently played and no liked songs.",
            Problem::NoLikedSongs => "There are no liked songs to make a mix of.",
            Problem::UnknownSongs => "ReccoBeats doesn't know any of the songs this mix would start from. Try another place to start.",
            Problem::NothingFits => "Songs came back, but none fit these answers. Loosen the mood or allow more songs.",
            Problem::CannotPlay => "The first song couldn't be played. Check that Tint is connected to Spotify.",
            Problem::Unreachable => "ReccoBeats couldn't be reached. Check the connection and try again.",
            Problem::Busy => "ReccoBeats is busy right now. Try again in a moment.",
            Problem::Service => "ReccoBeats answered with an error. Try again in a moment.",
            Problem::Spotify => "Spotify didn't answer. Try again in a moment.",
        }
    }
}

/// The mix there is, or what became of the last one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mix {
    pub stage: Stage,
    /// What the running mix is made from.
    pub recipe: Recipe,
    pub ending: Option<Ending>,
    pub problem: Option<Problem>,
    /// Where its songs came from, when that isn't what was asked for.
    pub origin: Option<Origin>,
    /// Liked songs were to stay out, and Spotify couldn't say which they are.
    pub unchecked: bool,
    /// More songs are being looked for.
    pub searching: bool,
    pub current: Option<Track>,
    /// In Spotify's queue already, which can't be taken back: two at most.
    pub queued: Vec<Track>,
    /// Chosen, and still the mix's own to change.
    pub upcoming: Vec<Track>,
    /// Everything its length allows has been handed to Spotify.
    pub whole: bool,
    /// The songs before the one playing, in milliseconds.
    pub played_ms: f64,
}

/// What the page asks for.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Make a mix from the answers in the settings, and play it.
    Create,
    /// No more of it, or never mind. The song that is on goes on, and so do the queued ones.
    Stop,
    /// Look for songs again, after that failed.
    Retry,
    /// Change what comes next: all that Spotify doesn't hold yet is chosen again.
    Steer(Recipe),
    /// Take a song that comes next out of the mix.
    Remove(String),
}

impl Mix {
    /// There is one, whether or not its first song has begun.
    pub fn is_on(&self) -> bool {
        matches!(self.stage, Stage::Starting | Stage::Running)
    }

    /// A number that changes with its songs and its stage: whether a page that
    /// shows it has something to move.
    pub(crate) fn outline(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.stage.hash(&mut hasher);
        for track in self.current.iter().chain(&self.queued).chain(&self.upcoming) {
            track.uri.hash(&mut hasher);
        }
        self.queued.len().hash(&mut hasher);
        hasher.finish()
    }

    /// How long all that is known of it lasts.
    fn known_ms(&self) -> f64 {
        self.played_ms + self.current.iter().chain(&self.queued).chain(&self.upcoming).map(|track| track.duration_ms).sum::<f64>()
    }

    /// Where playback is in the whole mix.
    fn at_ms(&self, app: &App) -> f64 {
        let on = self.current.as_ref().is_some_and(|current| app.player.track.as_ref().is_some_and(|track| track.uri == current.uri));
        self.played_ms + if on { app.player.position_ms(app.now) } else { 0.0 }
    }
}

/// "11:40", "1:00:00": a mix runs past an hour, which a song's own clock doesn't.
fn clock(ms: f64) -> String {
    let seconds = (ms.max(0.0) / 1000.0) as u64;
    if seconds < 3600 {
        return crate::theme::duration(ms);
    }
    format!("{}:{:02}:{:02}", seconds / 3600, seconds % 3600 / 60, seconds % 60)
}

/// How far the mix has come, as the page says it.
fn progress(app: &App) -> String {
    let at = clock(app.mix.at_ms(app));
    match app.mix.recipe.length.ms() {
        Some(whole) => format!("{at} / {}", clock(whole)),
        None => at,
    }
}

/// Moves the page's clock on. Run from `poll`, which the playhead wakes at every
/// second of a song: the text is bound, so no view is built for it.
pub(crate) fn tick(app: &App) {
    if app.mix.is_on() && app.nav.current() == &Route::Mix {
        app.mix_clock.set(progress(app));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;

    #[test]
    fn the_answers_are_kept_and_one_this_build_doesnt_know_takes_its_default() {
        let recipe = Recipe { source: Source::Liked, saved: Saved::Allow, unheard: false, mood: Mood::Sad, energy: Energy::Calm, length: Length::Endless };
        let kept = serde_json::to_string(&Settings { mix: recipe, ..Settings::default() }).unwrap();
        assert_eq!(serde_json::from_str::<Settings>(&kept).unwrap().mix, recipe);
        let other: Settings = serde_json::from_str(r#"{"mix":{"mood":"furious","length":"two-hours"}}"#).unwrap();
        assert_eq!(other.mix, Recipe { length: Length::TwoHours, ..Recipe::default() });
    }

    #[test]
    fn a_long_mix_counts_its_hours() {
        assert_eq!([0.0, 700_000.0, 3_599_000.0, 3_600_000.0, 7_265_000.0].map(clock), ["0:00", "11:40", "59:59", "1:00:00", "2:01:05"]);
    }

    /// The clock reads the song's own position while that song is the mix's.
    #[test]
    fn the_clock_adds_the_song_that_is_on_to_the_ones_before_it() {
        let song = |uri: &str| Track { uri: uri.into(), name: "Rain".into(), artists: Vec::new(), album: None, duration_ms: 200_000.0, explicit: false, art: None, playable: true };
        let mut app = App::default();
        app.mix = Mix { stage: Stage::Running, current: Some(song("spotify:track:1")), played_ms: 400_000.0, ..Mix::default() };
        assert_eq!(progress(&app), "6:40 / 1:00:00");
        app.player.track = Some(song("spotify:track:1"));
        app.player.clock = crate::player::Clock { position_ms: 5_000.0, at: 0.0, running: true };
        app.now = 10.0;
        assert_eq!(progress(&app), "6:55 / 1:00:00");
        app.mix.recipe.length = Length::Endless;
        assert_eq!(progress(&app), "6:55");
        // Something else is on, and the mix hasn't heard yet.
        app.player.track = Some(song("spotify:track:2"));
        assert_eq!(progress(&app), "6:40");
    }
}
