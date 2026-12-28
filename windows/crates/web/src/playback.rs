//! The queue, the devices and starting playback over the Web API: the port of
//! Sources/Floe/API/PlaybackAPI.swift.

use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::client::Client;
use crate::error::ApiError;
use crate::http::lock;
use crate::models::{Track, lossy, lossy_list, one_line};

/// Something Spotify can play on: a phone, a speaker, this computer.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Deserialize)]
pub struct ConnectDevice {
    /// `None` for a device that can't be chosen.
    #[serde(default)]
    pub id: Option<String>,
    #[serde(deserialize_with = "one_line")]
    pub name: String,
    /// `Computer`, `Smartphone`, `Speaker`, …
    #[serde(rename = "type")]
    pub kind: String,
    pub is_active: bool,
    /// A restricted device takes no commands from the Web API.
    pub is_restricted: bool,
    #[serde(default)]
    pub volume_percent: Option<u32>,
    #[serde(default)]
    pub supports_volume: Option<bool>,
}

/// What is playing and what comes after it. Episodes and anything else that
/// isn't a song are left out.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct PlaybackQueue {
    #[serde(default, deserialize_with = "lossy")]
    pub currently_playing: Option<Track>,
    #[serde(default, deserialize_with = "lossy_list")]
    pub queue: Vec<Track>,
}

/// Where in a context or a list playback starts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Offset {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uri: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<usize>,
}

/// What `PUT me/player/play` starts: a context at one of its songs, or a list
/// of songs at one of them. Spotify Soloist's own `play` takes a single URI,
/// so it can do neither: a song chosen in a playlist played alone, with
/// whatever the queue held after it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PlaybackStart {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context_uri: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uris: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offset: Option<Offset>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position_ms: Option<u32>,
}

impl PlaybackStart {
    /// A list keeps this many songs, at most `LIST_BEFORE` of them ahead of
    /// the one that starts: the request stays small and Previous still has
    /// somewhere to go.
    pub const LIST_LIMIT: usize = 200;
    pub const LIST_BEFORE: usize = 50;

    /// `None` when one URI says it all (a whole context, a single song) or
    /// when the song to start isn't among `tracks`. `start_index` counts in
    /// `tracks` where they are given, and in the context where they aren't.
    pub fn new(context_uri: Option<&str>, tracks: Option<&[String]>, start_uri: Option<&str>, start_index: Option<usize>, position_ms: Option<u32>) -> Option<PlaybackStart> {
        let position_ms = position_ms.filter(|position| *position > 0);
        if let (Some(context), Some(start)) = (context_uri, start_uri) {
            if Self::takes_offset(context) {
                // Of a song that is there twice, the address starts the first.
                let offset = match start_index.filter(|_| tracks.is_none()) {
                    Some(place) => Offset { uri: None, position: Some(place) },
                    None => Offset { uri: Some(start.to_owned()), position: None },
                };
                return Some(PlaybackStart { context_uri: Some(context.to_owned()), uris: None, offset: Some(offset), position_ms });
            }
        }
        let tracks = tracks.filter(|tracks| tracks.len() > 1 && (start_uri.is_some() || context_uri.is_none()))?;
        let index = match start_uri {
            // The index says which of two copies of a song was chosen.
            Some(start) => match start_index.filter(|index| tracks.get(*index).is_some_and(|uri| uri == start)) {
                Some(index) => index,
                None => tracks.iter().position(|uri| uri == start)?,
            },
            None => start_index.unwrap_or(0).min(tracks.len() - 1),
        };
        let (uris, position) = Self::window(tracks, index);
        Some(PlaybackStart { context_uri: None, uris: Some(uris.to_vec()), offset: Some(Offset { uri: None, position: Some(position) }), position_ms })
    }

    /// The Web API takes an offset only for albums and playlists; for an
    /// artist it answers 400 ("Can't have offset for context type: ARTIST").
    pub fn takes_offset(context_uri: &str) -> bool {
        context_uri.starts_with("spotify:album:") || context_uri.starts_with("spotify:playlist:")
    }

    /// The part of a long list that goes into a request, and where in it the
    /// song at `index` is. `index` must be within `tracks`.
    pub fn window<T>(tracks: &[T], index: usize) -> (&[T], usize) {
        if tracks.len() <= Self::LIST_LIMIT {
            return (tracks, index);
        }
        let lower = index.saturating_sub(Self::LIST_BEFORE).min(tracks.len() - Self::LIST_LIMIT);
        (&tracks[lower..lower + Self::LIST_LIMIT], index - lower)
    }
}

/// Why playback couldn't be started over the Web API.
#[derive(Clone, Debug, PartialEq)]
pub enum StartError {
    /// The sign-in doesn't cover playback; connect Queue and Devices first.
    NotPermitted,
    /// No device of that name that takes commands.
    DeviceNotFound,
    Api(ApiError),
}

impl std::fmt::Display for StartError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StartError::NotPermitted => formatter.write_str("The sign-in doesn't cover playback."),
            StartError::DeviceNotFound => formatter.write_str("Tint isn't among the account's devices."),
            StartError::Api(error) => write!(formatter, "{error}"),
        }
    }
}

impl std::error::Error for StartError {}

/// Starts playback on Tint's own Connect device through the Web API. The
/// device is found by name once and remembered until Spotify stops knowing
/// its ID. Blocks like the client it calls.
#[derive(Debug, Default)]
pub struct PlaybackStarter {
    /// The device's name and ID.
    device: Mutex<Option<(String, String)>>,
}

impl PlaybackStarter {
    pub fn new() -> PlaybackStarter {
        PlaybackStarter::default()
    }

    pub fn start(&self, client: &Client, playback: &PlaybackStart, device_name: &str) -> Result<(), StartError> {
        if !client.has_playback_permission() {
            return Err(StartError::NotPermitted);
        }
        let known = lock(&self.device).clone().filter(|(name, _)| name == device_name);
        if let Some((_, id)) = known {
            match client.start_playback(playback, &id) {
                // Spotify gives a device a new ID now and then.
                Err(error) if error.status() == Some(404) => *lock(&self.device) = None,
                other => return other.map_err(StartError::Api),
            }
        }
        let devices = client.playback_devices().map_err(StartError::Api)?;
        let mut named = devices.iter().filter(|device| device.name == device_name && device.id.is_some() && !device.is_restricted);
        // Two computers can both run Tint; the one that's playing is this one more often than not.
        let chosen = named.clone().find(|device| device.is_active).or_else(|| named.next());
        let id = chosen.and_then(|device| device.id.clone()).ok_or(StartError::DeviceNotFound)?;
        client.start_playback(playback, &id).map_err(StartError::Api)?;
        *lock(&self.device) = Some((device_name.to_owned(), id));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn uris(count: usize) -> Vec<String> {
        (0..count).map(|index| format!("spotify:track:{index}")).collect()
    }

    #[test]
    fn an_album_or_playlist_starts_at_a_song_by_its_uri() {
        let start = PlaybackStart::new(Some("spotify:album:a"), Some(&uris(3)), Some("spotify:track:1"), Some(1), Some(0)).unwrap();
        assert_eq!(serde_json::to_string(&start).unwrap(), r#"{"context_uri":"spotify:album:a","offset":{"uri":"spotify:track:1"}}"#);
        let start = PlaybackStart::new(Some("spotify:playlist:p"), None, Some("spotify:track:1"), None, Some(1500)).unwrap();
        assert_eq!(serde_json::to_string(&start).unwrap(), r#"{"context_uri":"spotify:playlist:p","offset":{"uri":"spotify:track:1"},"position_ms":1500}"#);
    }

    #[test]
    fn other_contexts_start_as_a_list_of_songs() {
        // Liked Songs and artists take no offset, so the songs go along.
        let tracks = uris(3);
        let start = PlaybackStart::new(Some("spotify:user:someone:collection"), Some(&tracks), Some("spotify:track:2"), None, None).unwrap();
        assert_eq!(
            serde_json::to_string(&start).unwrap(),
            r#"{"uris":["spotify:track:0","spotify:track:1","spotify:track:2"],"offset":{"position":2}}"#
        );
        let start = PlaybackStart::new(None, Some(&tracks), None, Some(9), None).unwrap();
        assert_eq!(start.offset, Some(Offset { uri: None, position: Some(2) }), "an index past the end is the last song");
        let start = PlaybackStart::new(None, Some(&tracks), None, None, None).unwrap();
        assert_eq!(start.offset, Some(Offset { uri: None, position: Some(0) }));
    }

    #[test]
    fn the_index_tells_two_copies_of_a_song_apart() {
        let tracks: Vec<String> = ["a", "b", "a", "c"].iter().map(|name| format!("spotify:track:{name}")).collect();
        let at = |index| PlaybackStart::new(None, Some(&tracks), Some("spotify:track:a"), index, None).unwrap().offset.unwrap().position;
        assert_eq!(at(Some(2)), Some(2));
        assert_eq!(at(Some(1)), Some(0), "the index names another song, so the first copy");
        assert_eq!(at(Some(99)), Some(0));
        assert_eq!(at(None), Some(0));
    }

    #[test]
    fn a_place_in_a_playlist_goes_along_unless_it_counts_in_the_rows() {
        let tracks: Vec<String> = ["a", "b", "a"].iter().map(|name| format!("spotify:track:{name}")).collect();
        let at = |tracks: Option<&[String]>, index| PlaybackStart::new(Some("spotify:playlist:p"), tracks, Some("spotify:track:a"), index, None).unwrap().offset.unwrap();
        let song = Offset { uri: Some("spotify:track:a".into()), position: None };
        assert_eq!(at(None, Some(120)), Offset { uri: None, position: Some(120) });
        assert_eq!((at(None, None), at(Some(&tracks), Some(2))), (song.clone(), song));
    }

    #[test]
    fn one_uri_that_says_it_all_needs_no_request() {
        let tracks = uris(3);
        assert_eq!(PlaybackStart::new(Some("spotify:album:a"), None, None, None, None), None, "a whole context");
        assert_eq!(PlaybackStart::new(Some("spotify:artist:a"), None, Some("spotify:track:1"), None, None), None);
        assert_eq!(PlaybackStart::new(Some("spotify:artist:a"), Some(&tracks), None, None, None), None, "an artist from the top");
        assert_eq!(PlaybackStart::new(None, Some(&uris(1)), Some("spotify:track:0"), None, None), None, "a single song");
        assert_eq!(PlaybackStart::new(None, Some(&tracks), Some("spotify:track:missing"), None, None), None);
        assert_eq!(PlaybackStart::new(None, None, None, None, None), None);
    }

    #[test]
    fn a_long_list_is_cut_to_two_hundred_around_the_song() {
        let tracks = uris(1000);
        let (window, position) = PlaybackStart::window(&tracks, 500);
        assert_eq!((window.len(), position), (200, 50));
        assert_eq!(window[position], "spotify:track:500");
        assert_eq!(window[0], "spotify:track:450");
        let (window, position) = PlaybackStart::window(&tracks, 10);
        assert_eq!((window[0].as_str(), position), ("spotify:track:0", 10), "near the start nothing is ahead to cut");
        let (window, position) = PlaybackStart::window(&tracks, 990);
        assert_eq!((window[0].as_str(), window.len(), position), ("spotify:track:800", 200, 190), "near the end the window ends with the list");
        let short = uris(200);
        assert_eq!(PlaybackStart::window(&short, 150), (&short[..], 150));
    }
}
