//! A song as a mix knows it, and the two numbers it steers by.

/// What ReccoBeats says of a song, which is enough to queue it and name it.
/// The cover and the album come from Spotify later, for the few rows on screen.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Song {
    /// The Spotify track ID.
    pub id: String,
    pub title: String,
    pub artists: Vec<String>,
    pub duration_ms: i64,
}

impl Song {
    pub fn uri(&self) -> String {
        format!("spotify:track:{}", self.id)
    }

    pub fn artist_line(&self) -> String {
        self.artists.join(", ")
    }

    /// A song of the listener's library, as a mix candidate.
    pub fn from_track(track: &tint_web::Track) -> Option<Song> {
        let id = track.id.as_deref()?;
        if !is_track_id(id) || !track.is_catalog_track() {
            return None;
        }
        Some(Song {
            id: id.to_owned(),
            title: track.name.clone(),
            artists: track.artists.iter().map(|artist| artist.name.clone()).collect(),
            duration_ms: i64::from(track.duration_ms),
        })
    }
}

/// Spotify IDs are 22 letters and digits. Anything else (a local file, a
/// podcast episode) never leaves the PC.
pub fn is_track_id(text: &str) -> bool {
    text.len() == 22 && text.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

/// The ID in `spotify:track:<id>` or `https://open.spotify.com/track/<id>`.
pub fn track_id(address: &str) -> Option<&str> {
    let tail = if let Some(tail) = address.strip_prefix("spotify:track:") {
        tail
    } else {
        let start = address.find("open.spotify.com/track/")? + "open.spotify.com/track/".len();
        let tail = &address[start..];
        &tail[..tail.find(['?', '/']).unwrap_or(tail.len())]
    };
    is_track_id(tail).then_some(tail)
}

/// The two of ReccoBeats' audio features a mix steers by, each 0…1: valence
/// (sad to happy) and energy (calm to energetic). And the one it refuses by:
/// how much of the track is speech.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Features {
    pub valence: f64,
    pub energy: f64,
    pub speechiness: f64,
}

impl Features {
    pub fn new(valence: f64, energy: f64) -> Features {
        Features { valence, energy, speechiness: 0.0 }
    }

    /// Above this a track is all talk. Asked for calm, sad neighbours,
    /// ReccoBeats answered with chapters of audiobooks and children's radio
    /// plays among the songs; they score low on valence and energy, so a quiet
    /// mix ranked them first.
    pub const SPOKEN: f64 = 0.66;

    pub fn is_spoken(&self) -> bool {
        self.speechiness > Self::SPOKEN
    }
}
