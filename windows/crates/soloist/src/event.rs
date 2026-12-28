//! What the playback engine tells the interface. The Rust face of `CoreEvent`,
//! `TrackInfo` and `RepeatMode` in Sources/Floe/Core/CoreEvent.swift, with the same
//! names so the two read side by side.
//!
//! The Mac app's `credentials`, `end_of_track` and `unavailable` are left out: only
//! librespot sends them, and Windows plays through Soloist alone.

/// Metadata for the loaded track.
#[derive(Clone, Debug, PartialEq)]
pub struct TrackInfo {
    pub uri: String,
    pub name: String,
    pub artists: Vec<Artist>,
    pub album: Option<String>,
    pub duration_ms: f64,
    pub explicit: bool,
    pub cover_url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Artist {
    pub name: String,
    pub uri: Option<String>,
}

impl TrackInfo {
    pub fn artist_line(&self) -> String {
        self.artists.iter().map(|artist| artist.name.as_str()).collect::<Vec<_>>().join(", ")
    }
}

/// Numbered as Spotify's own repeat states are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum RepeatMode {
    #[default]
    Off = 0,
    Context = 1,
    Track = 2,
}

impl RepeatMode {
    pub fn from_raw(raw: i64) -> Option<RepeatMode> {
        match raw {
            0 => Some(RepeatMode::Off),
            1 => Some(RepeatMode::Context),
            2 => Some(RepeatMode::Track),
            _ => None,
        }
    }

    pub fn raw(self) -> i64 {
        self as i64
    }

    /// The mode the repeat button moves to.
    pub fn next(self) -> RepeatMode {
        match self {
            RepeatMode::Off => RepeatMode::Context,
            RepeatMode::Context => RepeatMode::Track,
            RepeatMode::Track => RepeatMode::Off,
        }
    }
}

/// Events from the playback engine.
#[derive(Clone, Debug, PartialEq)]
pub enum CoreEvent {
    Connecting,
    /// Soloist is running and advertising on Spotify Connect, waiting for the user
    /// to select `device_name` in a Spotify app to finish pairing.
    AwaitingPairing { device_name: String },
    Connected { username: String },
    /// `refused`: the same key or the same install won't work later either, so
    /// trying again on a timer is pointless.
    LoginFailed { message: String, refused: bool },
    /// Soloist quit with exit code 10: this build is past the 90 days Spotify lets
    /// a build run after its build date, and only a newer download will start. The
    /// Mac app folds this into `login_failed`; here it is its own event so the
    /// interface can offer the download instead of asking for the key again.
    SoloistExpired,
    Disconnected,
    LoggedOut,
    Track(TrackInfo),
    Loading { position_ms: f64 },
    Playing { position_ms: f64 },
    Paused { position_ms: f64 },
    Position { position_ms: f64 },
    Stopped { uri: Option<String> },
    /// The list that was to start at `uri` couldn't be, and that song plays by itself. Whatever Spotify has come after
    /// it is its own recommendation, and none of the list.
    Alone { uri: String },
    /// This computer is the active Spotify Connect device: a phone may have handed its music over.
    DeviceActive,
    /// Another Spotify Connect device took over; distinct from a queue boundary.
    DeviceInactive,
    /// Playback history from the engine, scoped to its current track.
    Navigation { uri: String, has_previous: bool },
    Shuffle { shuffle: bool },
    RepeatMode { mode: RepeatMode },
    /// Spotify volume, 0…65535 (local or remote change).
    Volume { volume: u16 },
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track() -> TrackInfo {
        TrackInfo {
            uri: "spotify:track:first".into(),
            name: "Synthetic first".into(),
            artists: vec![
                Artist { name: "One".into(), uri: Some("spotify:artist:one".into()) },
                Artist { name: "Two".into(), uri: None },
            ],
            album: Some("Synthetic album".into()),
            duration_ms: 180000.0,
            explicit: false,
            cover_url: None,
        }
    }

    #[test]
    fn repeat_mode_cycles_and_names_its_artists() {
        assert_eq!(RepeatMode::Off.next(), RepeatMode::Context);
        assert_eq!(RepeatMode::Context.next(), RepeatMode::Track);
        assert_eq!(RepeatMode::Track.next(), RepeatMode::Off);
        assert_eq!(RepeatMode::from_raw(3), None);
        assert_eq!(track().artist_line(), "One, Two");
    }
}
