//! What the playback engine tells the interface. The Rust face of `CoreEvent`,
//! `TrackInfo` and `RepeatMode` in Sources/Floe/Core/CoreEvent.swift, with the same
//! names so the two read side by side.
//!
//! # JSON
//!
//! The interface is a web view and takes these as JSON. Every event is one object
//! whose `type` says which it is; the shape is the one the Mac app's `CoreEvent(json:)`
//! reads, so it must not change without the interface changing with it.
//!
//! | `type`             | other fields                                                             |
//! |--------------------|--------------------------------------------------------------------------|
//! | `connecting`       |                                                                          |
//! | `awaiting_pairing` | `device_name`: string                                                    |
//! | `connected`        | `username`: string                                                       |
//! | `login_failed`     | `message`: string, `refused`: bool                                       |
//! | `soloist_expired`  |                                                                          |
//! | `disconnected`     |                                                                          |
//! | `logged_out`       |                                                                          |
//! | `track`            | `uri`, `name`: string; `artists`: `[{name, uri: string or null}]`; `album`: string or null; `duration_ms`: number; `explicit`: bool; `cover_url`: string or null |
//! | `loading`          | `position_ms`: number                                                    |
//! | `playing`          | `position_ms`: number                                                    |
//! | `paused`           | `position_ms`: number                                                    |
//! | `position`         | `position_ms`: number                                                    |
//! | `stopped`          | `uri`: string or null                                                    |
//! | `device_inactive`  |                                                                          |
//! | `navigation`       | `uri`: string, `has_previous`: bool                                      |
//! | `shuffle`          | `shuffle`: bool                                                          |
//! | `repeat`           | `mode`: 0 off, 1 context, 2 track                                        |
//! | `volume`           | `volume`: integer 0…65535                                                |
//!
//! Positions and durations are milliseconds and may carry a fraction. A field that
//! can be null is always written. Reading is as forgiving as the Mac app's: a missing
//! position is 0, a missing `refused` is false, a missing `uri` on `stopped` is null.
//!
//! The Mac app's `credentials`, `end_of_track` and `unavailable` are left out: only
//! librespot sends them, and Windows plays through Soloist alone.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Metadata for the loaded track.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TrackInfo {
    #[serde(default)]
    pub uri: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub artists: Vec<Artist>,
    #[serde(default)]
    pub album: Option<String>,
    #[serde(default)]
    pub duration_ms: f64,
    #[serde(default)]
    pub explicit: bool,
    #[serde(default)]
    pub cover_url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Artist {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub uri: Option<String>,
}

impl TrackInfo {
    pub fn artist_line(&self) -> String {
        self.artists.iter().map(|artist| artist.name.as_str()).collect::<Vec<_>>().join(", ")
    }
}

/// Written as its number (0, 1, 2), which is what Spotify's own repeat states and
/// the Mac app's saved settings use.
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

impl Serialize for RepeatMode {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_i64(self.raw())
    }
}

impl<'de> Deserialize<'de> for RepeatMode {
    /// An unknown number reads as off, as the Mac app reads it.
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(RepeatMode::from_raw(i64::deserialize(deserializer)?).unwrap_or_default())
    }
}

/// Events from the playback engine. The module documentation has the JSON of each.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum CoreEvent {
    Connecting,
    /// Soloist is running and advertising on Spotify Connect, waiting for the user
    /// to select `device_name` in a Spotify app to finish pairing.
    AwaitingPairing { device_name: String },
    Connected {
        #[serde(default)]
        username: String,
    },
    /// `refused`: the same key or the same install won't work later either, so
    /// trying again on a timer is pointless.
    LoginFailed {
        #[serde(default)]
        message: String,
        #[serde(default)]
        refused: bool,
    },
    /// Soloist quit with exit code 10: this build is past the 90 days Spotify lets
    /// a build run after its build date, and only a newer download will start. The
    /// Mac app folds this into `login_failed`; here it is its own event so the
    /// interface can offer the download instead of asking for the key again.
    SoloistExpired,
    Disconnected,
    LoggedOut,
    Track(TrackInfo),
    Loading {
        #[serde(default)]
        position_ms: f64,
    },
    Playing {
        #[serde(default)]
        position_ms: f64,
    },
    Paused {
        #[serde(default)]
        position_ms: f64,
    },
    Position {
        #[serde(default)]
        position_ms: f64,
    },
    Stopped {
        #[serde(default)]
        uri: Option<String>,
    },
    /// Another Spotify Connect device took over; distinct from a queue boundary.
    DeviceInactive,
    /// Playback history from the engine, scoped to its current track. Without both
    /// fields it can't decide a boundary, so neither has a default.
    Navigation { uri: String, has_previous: bool },
    Shuffle {
        #[serde(default)]
        shuffle: bool,
    },
    #[serde(rename = "repeat")]
    RepeatMode {
        #[serde(default)]
        mode: RepeatMode,
    },
    /// Spotify volume, 0…65535 (local or remote change).
    Volume {
        #[serde(default)]
        volume: u16,
    },
}

impl CoreEvent {
    /// The event as the interface receives it.
    pub fn to_json(&self) -> String {
        // Every field is a string, a number, a bool or a list of those, none of
        // which serde_json can fail on.
        serde_json::to_string(self).expect("a CoreEvent always serialises")
    }

    /// `None` for JSON that isn't an event this build knows.
    pub fn from_json(json: &[u8]) -> Option<CoreEvent> {
        serde_json::from_slice(json).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn written(event: &CoreEvent) -> Value {
        serde_json::from_str(&event.to_json()).unwrap()
    }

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

    // The first checks are the wire-decoding ones of Tests/PlaybackTransportTests.swift.

    #[test]
    fn navigation_wire_event_decoding() {
        let event = CoreEvent::from_json(br#"{"type":"navigation","uri":"spotify:track:first","has_previous":false}"#);
        assert_eq!(event, Some(CoreEvent::Navigation { uri: "spotify:track:first".into(), has_previous: false }));
        assert_eq!(
            CoreEvent::from_json(br#"{"type":"navigation","has_previous":false}"#),
            None,
            "Navigation without a track identity cannot be used for a boundary decision"
        );
        assert_eq!(CoreEvent::from_json(br#"{"type":"navigation","uri":"spotify:track:first"}"#), None);
    }

    #[test]
    fn stopped_identity_and_remote_device_wire_events() {
        assert_eq!(
            CoreEvent::from_json(br#"{"type":"stopped","uri":"spotify:track:first"}"#),
            Some(CoreEvent::Stopped { uri: Some("spotify:track:first".into()) })
        );
        assert_eq!(CoreEvent::from_json(br#"{"type":"device_inactive"}"#), Some(CoreEvent::DeviceInactive));
        assert_eq!(
            CoreEvent::from_json(br#"{"type":"stopped"}"#),
            Some(CoreEvent::Stopped { uri: None }),
            "A legacy stopped event must still decode"
        );
    }

    #[test]
    fn login_failures_decode_with_and_without_the_refused_flag() {
        assert_eq!(
            CoreEvent::from_json(br#"{"type":"login_failed","message":"bad","refused":true}"#),
            Some(CoreEvent::LoginFailed { message: "bad".into(), refused: true })
        );
        assert_eq!(
            CoreEvent::from_json(br#"{"type":"login_failed","message":"bad"}"#),
            Some(CoreEvent::LoginFailed { message: "bad".into(), refused: false })
        );
    }

    #[test]
    fn every_event_is_written_in_its_documented_shape() {
        let cases = [
            (CoreEvent::Connecting, json!({"type": "connecting"})),
            (
                CoreEvent::AwaitingPairing { device_name: "Tint".into() },
                json!({"type": "awaiting_pairing", "device_name": "Tint"}),
            ),
            (CoreEvent::Connected { username: "Tint".into() }, json!({"type": "connected", "username": "Tint"})),
            (
                CoreEvent::LoginFailed { message: "bad".into(), refused: true },
                json!({"type": "login_failed", "message": "bad", "refused": true}),
            ),
            (CoreEvent::SoloistExpired, json!({"type": "soloist_expired"})),
            (CoreEvent::Disconnected, json!({"type": "disconnected"})),
            (CoreEvent::LoggedOut, json!({"type": "logged_out"})),
            (
                CoreEvent::Track(track()),
                json!({
                    "type": "track",
                    "uri": "spotify:track:first",
                    "name": "Synthetic first",
                    "artists": [
                        {"name": "One", "uri": "spotify:artist:one"},
                        {"name": "Two", "uri": null},
                    ],
                    "album": "Synthetic album",
                    "duration_ms": 180000.0,
                    "explicit": false,
                    "cover_url": null,
                }),
            ),
            (CoreEvent::Loading { position_ms: 0.0 }, json!({"type": "loading", "position_ms": 0.0})),
            (CoreEvent::Playing { position_ms: 10500.5 }, json!({"type": "playing", "position_ms": 10500.5})),
            (CoreEvent::Paused { position_ms: 1234.0 }, json!({"type": "paused", "position_ms": 1234.0})),
            (CoreEvent::Position { position_ms: 42.0 }, json!({"type": "position", "position_ms": 42.0})),
            (CoreEvent::Stopped { uri: None }, json!({"type": "stopped", "uri": null})),
            (CoreEvent::DeviceInactive, json!({"type": "device_inactive"})),
            (
                CoreEvent::Navigation { uri: "spotify:track:first".into(), has_previous: true },
                json!({"type": "navigation", "uri": "spotify:track:first", "has_previous": true}),
            ),
            (CoreEvent::Shuffle { shuffle: true }, json!({"type": "shuffle", "shuffle": true})),
            (CoreEvent::RepeatMode { mode: RepeatMode::Track }, json!({"type": "repeat", "mode": 2})),
            (CoreEvent::Volume { volume: 65535 }, json!({"type": "volume", "volume": 65535})),
        ];
        for (event, shape) in cases {
            assert_eq!(written(&event), shape);
            assert_eq!(CoreEvent::from_json(event.to_json().as_bytes()), Some(event), "must read back what it wrote");
        }
    }

    #[test]
    fn reading_is_as_forgiving_as_the_mac_app() {
        assert_eq!(CoreEvent::from_json(br#"{"type":"playing"}"#), Some(CoreEvent::Playing { position_ms: 0.0 }));
        assert_eq!(
            CoreEvent::from_json(br#"{"type":"playing","uri":"spotify:track:first","position_ms":250}"#),
            Some(CoreEvent::Playing { position_ms: 250.0 }),
            "librespot's extra uri is ignored"
        );
        assert_eq!(
            CoreEvent::from_json(br#"{"type":"repeat","mode":7}"#),
            Some(CoreEvent::RepeatMode { mode: RepeatMode::Off })
        );
        assert_eq!(CoreEvent::from_json(br#"{"type":"track"}"#).map(|event| matches!(event, CoreEvent::Track(_))), Some(true));
        assert_eq!(CoreEvent::from_json(br#"{"type":"something_new"}"#), None);
        assert_eq!(CoreEvent::from_json(b"not json"), None);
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
