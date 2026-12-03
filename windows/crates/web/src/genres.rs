//! Spotify genres per artist, for the visualizer's automatic preset: the port
//! of Sources/Floe/Library/ArtistGenres.swift.
//!
//! One `GET artists/{id}` at most per song change, remembered so a song from
//! a known artist costs nothing. Development Mode apps may get the artist
//! with an empty `genres` list; that's remembered too (for less time), so
//! such an artist isn't asked again on every song.
//!
//! No file and no clock here: the app keeps `to_json()` somewhere and hands
//! it back at launch, and says what time it is.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::error::ApiError;

/// What is known of a song's genres.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GenreAnswer {
    /// The first artist (in credit order) with genres.
    pub artist_id: Option<String>,
    /// That artist's genres; empty when none of the looked-up artists had any.
    pub genres: Vec<String>,
    /// Each artist looked at, and where its genres came from, for a log.
    pub trail: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Entry {
    genres: Vec<String>,
    /// Seconds since 1970.
    fetched: u64,
}

/// The genres of the artists heard so far.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ArtistGenres {
    entries: HashMap<String, Entry>,
    /// After a 429 or a refusal, no requests until then (seconds since 1970).
    paused_until: u64,
    changed: bool,
}

impl ArtistGenres {
    /// Genres change rarely; an empty answer may just be Development Mode, or
    /// a new artist Spotify hasn't tagged yet, so it's checked again sooner.
    pub const LIFETIME: u64 = 30 * 86_400;
    pub const EMPTY_LIFETIME: u64 = 3 * 86_400;
    /// Artists remembered. Past it the oldest tenth is forgotten.
    pub const CAPACITY: usize = 1500;
    /// Only the first few credited artists are worth a look.
    pub const ARTISTS_CONSIDERED: usize = 3;

    pub fn new() -> ArtistGenres {
        ArtistGenres::default()
    }

    /// What `to_json` saved in an earlier run. Stale answers are dropped:
    /// they'd be asked again anyway, and the file would otherwise hold every
    /// artist ever played. Text that isn't a saved cache gives an empty one.
    pub fn from_json(text: &str, now: u64) -> ArtistGenres {
        let mut entries: HashMap<String, Entry> = serde_json::from_str(text).unwrap_or_default();
        entries.retain(|_, entry| is_fresh(entry, now));
        ArtistGenres { entries, paused_until: 0, changed: false }
    }

    /// The cache, to keep between runs.
    pub fn to_json(&self) -> String {
        serde_json::to_string(&self.entries).unwrap_or_else(|_| "{}".into())
    }

    /// Whether there is something new to save since this was last asked.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    /// The genres of the first credited artist that has any, asking Spotify
    /// (through `fetch`, which blocks) about one unknown artist at most.
    /// `now` is seconds since 1970. For `fetch`, pass
    /// `|id| client.artist(id).map(|artist| artist.genres)`.
    pub fn genres(&mut self, artist_ids: &[&str], now: u64, mut fetch: impl FnMut(&str) -> Result<Vec<String>, ApiError>) -> GenreAnswer {
        let mut answer = GenreAnswer::default();
        let mut asked = false;
        for id in artist_ids.iter().take(Self::ARTISTS_CONSIDERED) {
            if let Some(entry) = self.entries.get(*id).filter(|entry| is_fresh(entry, now)) {
                answer.trail.push(format!("{id}: cached {:?}", entry.genres));
                if !entry.genres.is_empty() {
                    return found(answer, id, entry.genres.clone());
                }
                continue;
            }
            if asked {
                answer.trail.push(format!("{id}: not asked (one request per song)"));
                continue;
            }
            if now < self.paused_until {
                answer.trail.push(format!("{id}: not asked (paused after an error)"));
                break;
            }
            asked = true;
            match fetch(id) {
                Ok(genres) => {
                    self.store(id, genres.clone(), now);
                    answer.trail.push(format!("{id}: Spotify returned {genres:?}"));
                    if !genres.is_empty() {
                        return found(answer, id, genres);
                    }
                }
                Err(error) => {
                    answer.trail.push(format!("{id}: {error}"));
                    self.pause(&error, now);
                    break;
                }
            }
        }
        answer
    }

    /// Rate limits wait as long as Spotify asks (at least a minute); a
    /// refusal (Development Mode may forbid the endpoint) stops asking for an
    /// hour. Network errors don't pause: the next song simply tries again.
    fn pause(&mut self, error: &ApiError, now: u64) {
        match error {
            ApiError::RateLimited { retry_after } => self.paused_until = now + (retry_after.clamp(60.0, 86_400.0) as u64),
            ApiError::Http { status: 403 | 404, .. } => self.paused_until = now + 3600,
            _ => {}
        }
        if self.paused_until > now {
            log::info!("artist genres paused for {} s", self.paused_until - now);
        }
    }

    fn store(&mut self, id: &str, genres: Vec<String>, now: u64) {
        self.entries.insert(id.to_owned(), Entry { genres, fetched: now });
        if self.entries.len() > Self::CAPACITY {
            // Forget the oldest tenth at once, so this doesn't sort on every song.
            let mut oldest: Vec<(u64, String)> = self.entries.iter().map(|(id, entry)| (entry.fetched, id.clone())).collect();
            oldest.sort();
            for (_, id) in oldest.into_iter().take(Self::CAPACITY / 10) {
                self.entries.remove(&id);
            }
        }
        self.changed = true;
    }
}

fn is_fresh(entry: &Entry, now: u64) -> bool {
    now.saturating_sub(entry.fetched) < if entry.genres.is_empty() { ArtistGenres::EMPTY_LIFETIME } else { ArtistGenres::LIFETIME }
}

fn found(mut answer: GenreAnswer, id: &str, genres: Vec<String>) -> GenreAnswer {
    answer.artist_id = Some(id.to_owned());
    answer.genres = genres;
    answer
}
