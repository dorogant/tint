//! The listener's own listening in numbers, from two sources that are kept
//! apart: what was played in Tint on this computer, from its listening history,
//! and Spotify's own ranking of the account, which covers every device and goes
//! back further than Tint does.
//!
//! Nothing here opens a file or asks Spotify. A host hands over the plays and
//! the rankings, worked out on threads of its own.

mod board;
pub(crate) mod dates;
mod page;
pub(crate) mod walk;
pub(crate) use board::DOTS;

use crate::model::{AlbumRef, ArtId, ArtistRef, Entry, Loadable, Shelf, Track};
use crate::settings::Range;
use std::collections::{HashMap, VecDeque};
use std::io::{self, BufRead, BufReader, Read};
use tint_history::{LIMIT, ListeningStats, StatSong, Summary};

pub(crate) use page::page;
pub use tint_history::{Calendar, FixedZone, Period, Play};

#[derive(Default)]
pub struct Stats {
    /// Tint's own count. None until the history has been read.
    pub own: Option<Own>,
    /// Spotify's ranking over each `Range`.
    pub rankings: [Loadable<Ranking>; Range::ALL.len()],
    /// All of Spotify's songs are shown, not only the first ten.
    pub(crate) all_songs: bool,
}

/// Spotify's top artists and songs over one stretch.
#[derive(Clone, Debug, PartialEq)]
pub struct Ranking {
    pub artists: Shelf,
    pub songs: Vec<Entry>,
}

impl Stats {
    /// What the page's two lists of songs are played as. They are Tint's own and
    /// have no address at Spotify, so a host plays them as the songs they hold.
    pub const OWN: &'static str = "tint:stats";
    pub const SPOTIFY: &'static str = "tint:ranking";

    pub fn ranking(&self, range: Range) -> &Loadable<Ranking> {
        &self.rankings[range as usize]
    }

    /// Lets go of what belongs to the account. The history is this computer's.
    pub fn forget_account(&mut self) {
        self.rankings = Default::default();
        self.all_songs = false;
    }
}

/// Tint's own count, worked out for every period at once, so that changing the
/// period on the page is instant.
pub struct Own {
    summary: Summary,
    calendar: Calendar,
    /// The day it was worked out on.
    today: i64,
    /// Each period's top songs, as rows that can be played.
    songs: [Vec<Entry>; Period::ALL.len()],
}

impl Own {
    /// `plays` in any order. A history holds up to 20,000, so this is work for a
    /// thread of the host's, never for a view.
    pub fn new(plays: &[Play], now: f64, calendar: Calendar) -> Own {
        let summary = Summary::new(plays, now, &calendar);
        let songs = Period::ALL.map(|period| {
            let songs = summary.get(period).top_songs.iter().enumerate();
            songs.map(|(index, song)| Entry::new(index as u64, track(song))).collect()
        });
        Own { today: calendar.day(now), summary, calendar, songs }
    }

    pub fn numbers(&self, period: Period) -> &ListeningStats {
        self.summary.get(period)
    }

    /// The period's top songs, in the order of its `top_songs`.
    pub fn songs(&self, period: Period) -> &[Entry] {
        &self.songs[Period::ALL.iter().position(|known| *known == period).unwrap_or(0)]
    }

    /// When the oldest play kept was listened to. None: nothing was yet.
    pub fn since(&self) -> Option<f64> {
        self.summary.since
    }
}

/// Enough of a song for the player to show while it loads.
fn track(song: &StatSong) -> Track {
    let artists = song.artists.iter().enumerate();
    Track {
        uri: song.uri.clone(),
        name: song.name.clone(),
        artists: artists.map(|(index, name)| ArtistRef { name: name.clone(), uri: song.artist_uris.get(index).cloned() }).collect(),
        album: song.album.clone().map(|name| AlbumRef { name, uri: None }),
        duration_ms: song.duration_ms as f64,
        explicit: false,
        art: song.cover.as_deref().map(ArtId::from),
        // The history also holds what played on YouTube Music's page, which only that page can play again.
        playable: song.uri.starts_with("spotify:track:"),
    }
}

/// What a history file held.
#[derive(Debug, Default)]
pub struct History {
    /// In the file's order, each play once with its latest length.
    pub plays: Vec<Play>,
    /// Lines that weren't plays, or not ones that can have been.
    pub skipped: usize,
}

/// Reads a listening history another program keeps, and only reads it. A damaged
/// line costs itself and no other; a file past any history's size is refused.
pub fn read(source: impl Read, now: f64) -> io::Result<History> {
    const MAX_BYTES: u64 = 32 * 1024 * 1024;
    let mut reader = BufReader::new(source.take(MAX_BYTES + 1));
    let mut plays = VecDeque::new();
    let mut index = HashMap::new();
    let mut skipped = 0;
    for line in reader.by_ref().split(b'\n') {
        let line = line?;
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let Some(play) = decode(&line, now) else {
            skipped += 1;
            continue;
        };
        let key = (play.uri.clone(), play.played_at.to_bits());
        let next = index.len();
        let position = *index.entry(key).or_insert(next);
        let first = next - plays.len();
        if position == next {
            if plays.len() == LIMIT {
                plays.pop_front();
            }
            plays.push_back(play);
        } else if position >= first {
            plays[position - first] = play;
        }
    }
    if reader.get_ref().limit() == 0 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "History exceeds the 32 MiB import limit"));
    }
    if skipped > 0 && plays.is_empty() {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "No readable plays in this file"));
    }
    Ok(History { plays: plays.into(), skipped })
}

fn decode(line: &[u8], now: f64) -> Option<Play> {
    if line.len() > 64 * 1024 {
        return None;
    }
    let play = serde_json::from_slice::<Play>(line).ok()?;
    if play.uri.is_empty()
        || !(0.0..=now).contains(&play.played_at)
        || !(0..=i32::MAX as i64).contains(&play.listened_seconds)
        || play.artists.len() > 256
    {
        return None;
    }
    Some(play)
}
