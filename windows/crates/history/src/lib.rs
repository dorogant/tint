//! What Tint has played on this PC, and the listener's own numbers worked out
//! from it. The Mac app's Swift stays the reference:
//!
//! | here       | Mac app (Sources/Floe)                                         |
//! |------------|----------------------------------------------------------------|
//! | `play`     | `Play` and `ListeningTracker` in Library/ListeningHistory.swift |
//! | `store`    | `ListeningHistory` in the same file                            |
//! | `calendar` | what Foundation's `Calendar` does for Stats/ListeningStats.swift |
//! | `stats`    | Stats/ListeningStats.swift                                     |
//! | `format`   | `StatsFormat` and the chart's labels in Views/StatsView.swift  |
//!
//! No clock and no thread: every call that depends on time is handed the time
//! (seconds since 1970, as the Mac stores them), and the store blocks on its
//! file, so the app calls it off the interface's thread.

mod calendar;
mod format;
mod play;
mod stats;
mod store;

pub use calendar::{Calendar, FixedZone, LocalZone, Zone, civil};
pub use format::{bar_label, duration, labelled};
pub use play::{Credit, Play, Song, Tracker};
pub use stats::{Bar, ListeningStats, Period, StatArtist, StatSong, Step, Summary, TOP_COUNT};
pub use store::{History, LIMIT};

/// Now, in seconds since 1970.
pub fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |since| since.as_secs_f64())
}
