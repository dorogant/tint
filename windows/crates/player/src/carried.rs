//! A list gone through here, for one that Spotify wouldn't start. Soloist plays the chosen song by itself then, and what
//! Spotify has come after such a song is its own recommendations. A queued song comes before those, so the others are
//! queued one by one as their turn comes.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};

use tint_soloist::PlayRequest;
use tint_web::PlaybackStart;

pub(crate) struct Carried {
    songs: Vec<String>,
    /// The places in `songs` of those that were on. The last is the one that is, or that Soloist was told to skip to.
    played: Vec<usize>,
    /// What Soloist calls that one, once it plays: where a song isn't offered it plays from another address.
    pub on: Option<String>,
    /// The place of the next one, once it is in Soloist's queue.
    pub queued: Option<usize>,
}

impl Carried {
    /// None for a request that names no other songs.
    pub fn of(request: &PlayRequest) -> Option<Carried> {
        let index = request.start_index.and_then(|index| usize::try_from(index).ok());
        let list = PlaybackStart::new(None, request.tracks.as_deref(), request.start_uri.as_deref(), index, None)?;
        Some(Carried { songs: list.uris?, played: vec![list.offset?.position?], on: None, queued: None })
    }

    /// The song to queue as the next one, `around` from the top again after the last. None if that is on.
    pub fn next(&mut self, shuffled: bool, around: bool) -> Option<&str> {
        let at = *self.played.last()?;
        let next = if shuffled {
            let mut left: Vec<usize> = (0..self.songs.len()).filter(|place| !self.played.contains(place)).collect();
            if left.is_empty() && around {
                left = (0..self.songs.len()).filter(|place| *place != at).collect();
            }
            let random = RandomState::new().build_hasher().finish() as usize;
            *left.get(random % left.len().max(1))?
        } else {
            Some(at + 1).filter(|next| *next < self.songs.len()).or(around.then_some(0))?
        };
        self.queued = Some(next);
        Some(&self.songs[next])
    }

    /// The song to queue for Previous, and to skip to at once. None at the first of them.
    pub fn back(&mut self, shuffled: bool) -> Option<&str> {
        let at = *self.played.last().filter(|_| self.queued.is_none())?;
        let back = match self.played[..] {
            [.., before, _] => before,
            _ => at.checked_sub(1).filter(|_| !shuffled)?,
        };
        self.played.truncate(self.played.len().saturating_sub(2));
        self.queued = Some(back);
        self.goes_on();
        Some(&self.songs[back])
    }

    /// Soloist goes on to the song that is queued.
    pub fn goes_on(&mut self) {
        self.played.extend(self.queued.take());
        self.on = None;
    }

    /// Soloist says that `uri` is on. False where that is none of these: somebody has started something else.
    pub fn hears(&mut self, uri: &str) -> bool {
        let expected = self.played.last().is_some_and(|at| self.songs[*at] == uri);
        // Until the one it was told to play does, there may be word of the one before.
        if !expected && (self.on.is_none() || self.on.as_deref() == Some(uri)) {
            return true;
        }
        if !expected && self.queued.is_none() {
            return false;
        }
        if !expected {
            self.goes_on();
        }
        self.on = Some(uri.to_owned());
        true
    }
}
