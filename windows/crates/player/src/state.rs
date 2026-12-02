//! The playback state as plain data: what `PlayerModel` publishes on the Mac.

use std::time::Instant;

use tint_soloist::{RepeatMode, TrackInfo};

/// Where the session with Spotify stands. `PlayerModel.Session` without
/// `authorizing`, which is librespot's browser sign-in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Session {
    LoggedOut,
    Connecting,
    /// Soloist is running and waiting to be chosen as `device_name` in a Spotify app.
    AwaitingPairing { device_name: String },
    Connected { username: String },
    /// The engine's own words for what went wrong.
    Failed(String),
    /// This Soloist build is past the 90 days Spotify lets one run. Only a newer
    /// download will start, so nothing is tried again.
    SoloistExpired,
}

/// Why the last request couldn't be done. The Mac app keeps the sentence itself;
/// here the interface has the words, in its own language.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PlayerError {
    /// The Mac's "Couldn't start playback. Is Tint connected?"
    CouldntStartPlayback,
    /// The Mac's "Couldn't add this song to the queue."
    CouldntAddToQueue,
}

/// Playback history from the engine, which holds only for the song it names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Navigation {
    pub uri: String,
    pub has_previous: bool,
}

/// Everything an interface shows about playback. Tint is a Spotify Connect
/// device, so any of it can also change from another device.
///
/// A `Player` owns one and is the only thing that changes it.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerState {
    pub session: Session,
    /// True once a session came up; reconnects after that keep the main interface.
    pub has_connected: bool,
    /// False until the saved key has been looked for. Until then nobody knows
    /// whether this is a first run, so the sign-in card must not show.
    pub has_checked_stored_session: bool,
    pub track: Option<TrackInfo>,
    /// Selected locally, before the engine confirms the loaded track.
    pub pending_track: Option<TrackInfo>,
    pub is_playing: bool,
    pub is_loading: bool,
    pub shuffle: bool,
    pub repeat_mode: RepeatMode,
    /// Slider position 0…1 (Spotify's volume / 65535).
    pub volume: f64,
    /// The context Tint last started, e.g. `spotify:playlist:…`, for highlighting.
    pub context_uri: Option<String>,
    pub last_error: Option<PlayerError>,
    /// Where the song was at `anchor`. Position is worked out from these two
    /// between engine events instead of asked for; `position_ms` does it.
    pub anchor_ms: f64,
    /// Moves on pause, resume, seek and position correction (the Mac's `playbackAnchor`).
    pub anchor: Instant,
    pub navigation: Option<Navigation>,
}

impl PlayerState {
    pub(crate) fn new(volume: f64, now: Instant) -> PlayerState {
        PlayerState {
            session: Session::LoggedOut,
            has_connected: false,
            has_checked_stored_session: false,
            track: None,
            pending_track: None,
            is_playing: false,
            is_loading: false,
            shuffle: false,
            repeat_mode: RepeatMode::Off,
            volume,
            context_uri: None,
            last_error: None,
            anchor_ms: 0.0,
            anchor: now,
            navigation: None,
        }
    }

    /// The song to show: the one just chosen, until the engine has loaded it.
    pub fn display_track(&self) -> Option<&TrackInfo> {
        self.pending_track.as_ref().or(self.track.as_ref())
    }

    pub fn is_connected(&self) -> bool {
        matches!(self.session, Session::Connected { .. })
    }

    pub fn username(&self) -> Option<&str> {
        match &self.session {
            Session::Connected { username } => Some(username),
            _ => None,
        }
    }

    /// Unknown until the engine reports history for the loaded track.
    pub fn has_previous_track(&self) -> Option<bool> {
        let navigation = self.navigation.as_ref()?;
        let track = self.track.as_ref()?;
        (navigation.uri == track.uri).then_some(navigation.has_previous)
    }

    /// Where the song is at `at`, in milliseconds. Arithmetic only, so it can be
    /// asked every frame.
    pub fn position_ms(&self, at: Instant) -> f64 {
        // The Mac clamps to the duration as it is, and a song reported without one
        // (0) then sits at 0 and can't be seeked. Without a length there is
        // nothing to clamp to.
        let end = self.track.as_ref().map(|track| track.duration_ms).filter(|&duration| duration > 0.0);
        self.running_position_ms(at).max(0.0).min(end.unwrap_or(f64::INFINITY))
    }

    /// The position before it is held inside the song.
    pub(crate) fn running_position_ms(&self, at: Instant) -> f64 {
        if !self.is_playing {
            return self.anchor_ms;
        }
        let elapsed = match at.checked_duration_since(self.anchor) {
            Some(since) => since.as_secs_f64(),
            None => -self.anchor.duration_since(at).as_secs_f64(),
        };
        self.anchor_ms + elapsed * 1000.0
    }
}
