//! Mix for Tint on Windows: a playlist made to order from what was listened
//! to. ReccoBeats finds the neighbours of the songs a mix starts from and says
//! how each sounds; the rules here choose among them, keep Spotify's queue two
//! songs ahead and choose again when a control is pressed. Ported from the
//! Mac (`Sources/Floe/Mix`) with its tests.

mod chooser;
mod model;
mod reccobeats;
mod recipe;
mod song;

pub use chooser::{Candidate, Exclusions, PER_ARTIST, Seed, Seeds, allowed, artist_key, distance, fits, fitting, pick, ranked, same};
pub use model::{
    AHEAD, Config, Ending, FETCHES_AT_ONCE, LOOKAHEAD, LOW_WATER, Library, Mix, NowPlaying, Origin, POOL_LIMIT, Phase, Player, Problem, State,
    THIN_HISTORY, id_of,
};
pub use reccobeats::{Catalog, FEATURE_BATCH, Failure, Https, ReccoBeats, SEED_LIMIT, SIZE_LIMIT, Transport, feature_urls, recommendation_url};
pub use recipe::{Energy, Length, Liked, Mood, Recipe, Source};
pub use song::{Features, Song, is_track_id, track_id};

/// The parts of an answer, for the tests that read captured ones.
pub mod answers {
    pub use crate::reccobeats::{failure, features, songs};
}

/// Seconds since 1970.
pub fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |time| time.as_secs_f64())
}
