//! The playing song's words, from LRCLIB. They are looked up on a thread of
//! their own, a song that is no longer on is not looked up at all, and the
//! last two dozen answers are kept for an hour.

mod lrc;
mod service;

use rune::Waker;
use service::Failure;
pub use service::Source;
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};
use tint_ui::model::{Lyrics, Track};
use tint_ui::player::Player;

const UNAVAILABLE: &str = "Couldn't load lyrics. Try again later.";
const BUSY: &str = "The lyrics service is busy. Try again later.";

#[derive(Clone, Copy, PartialEq)]
struct Signature<'song> {
    title: &'song str,
    artist: &'song str,
    album: Option<&'song str>,
    duration: Option<f64>,
}

fn signature(track: &Track) -> Signature<'_> {
    let duration = track.duration_ms / 1000.0;
    Signature {
        title: track.name.trim(),
        artist: track.artists.first().map_or("", |artist| artist.name.trim()),
        album: track.album.as_ref().map(|album| album.name.trim()).filter(|name| !name.is_empty()),
        duration: (1.0..=3600.0).contains(&duration).then_some(duration),
    }
}

struct Cached {
    track: Arc<Track>,
    lyrics: Lyrics,
    expires: Instant,
}

#[derive(Default)]
struct Cache(VecDeque<Cached>);

impl Cache {
    fn get(&self, track: &Track, now: Instant) -> Option<Lyrics> {
        let song = signature(track);
        self.0.iter().find(|entry| entry.expires > now && signature(&entry.track) == song).map(|entry| entry.lyrics.clone())
    }

    fn save(&mut self, track: Arc<Track>, lyrics: &Lyrics, now: Instant) {
        let seconds = match lyrics {
            Lyrics::Missing => 300,
            Lyrics::Synced(_) | Lyrics::Plain(_) | Lyrics::Instrumental => 3600,
            _ => return,
        };
        self.0.retain(|entry| entry.expires > now);
        if self.0.len() >= 24 {
            self.0.pop_front();
        }
        self.0.push_back(Cached { track, lyrics: lyrics.clone(), expires: now + Duration::from_secs(seconds) });
    }
}

pub struct Words {
    shown: Option<(u64, Arc<Track>)>,
    revision: Arc<AtomicU64>,
    jobs: Sender<(u64, Arc<Track>)>,
    answers: Receiver<(u64, Lyrics)>,
    cache: Cache,
}

impl Drop for Words {
    fn drop(&mut self) {
        self.revision.fetch_add(1, Ordering::Release);
    }
}

impl Words {
    pub fn new(mut source: Source, wake: Waker) -> Self {
        let (jobs, requests) = mpsc::channel::<(u64, Arc<Track>)>();
        let (replies, answers) = mpsc::channel();
        let revision = Arc::new(AtomicU64::new(0));
        let latest = revision.clone();
        thread::spawn(move || {
            for (ticket, track) in requests {
                let current = || latest.load(Ordering::Acquire) == ticket;
                if !current() {
                    continue;
                }
                let lyrics = match source.load(signature(&track), current) {
                    Ok(lyrics) => lyrics,
                    Err(Failure::Busy) => Lyrics::Failed(BUSY.into()),
                    Err(Failure::Unavailable) => Lyrics::Failed(UNAVAILABLE.into()),
                    Err(Failure::Cancelled) => continue,
                };
                if current() && replies.send((ticket, lyrics)).is_ok() {
                    wake();
                }
            }
        });
        Self { shown: None, revision, jobs, answers, cache: Cache::default() }
    }

    pub fn poll(&mut self, player: &mut Player) -> bool {
        let mut changed = match (&self.shown, &player.track) {
            (Some((generation, shown)), Some(track)) => {
                *generation != player.generation || shown.uri != track.uri || signature(shown) != signature(track)
            }
            (None, None) => false,
            _ => true,
        };
        if changed {
            let ticket = self.revision.fetch_add(1, Ordering::AcqRel) + 1;
            self.shown = player.track.as_ref().map(|track| (player.generation, Arc::new(track.clone())));
            player.lyrics = match &self.shown {
                None => Lyrics::None,
                Some((_, track)) => self.request(ticket, track),
            };
        }
        while let Ok((ticket, lyrics)) = self.answers.try_recv() {
            if ticket == self.revision.load(Ordering::Acquire) && let Some((_, track)) = &self.shown {
                self.cache.save(track.clone(), &lyrics, Instant::now());
                player.lyrics = lyrics;
                changed = true;
            }
        }
        changed
    }

    /// Looks once more for words that couldn't be had. Anything else that is
    /// shown, or on its way, stays as it is.
    pub fn again(&mut self, player: &mut Player) {
        if matches!(player.lyrics, Lyrics::Failed(_)) {
            self.shown = None;
            self.poll(player);
        }
    }

    fn request(&self, ticket: u64, track: &Arc<Track>) -> Lyrics {
        let song = signature(track);
        if song.title.is_empty() || song.artist.is_empty() {
            return Lyrics::Missing;
        }
        if let Some(lyrics) = self.cache.get(track, Instant::now()) {
            return lyrics;
        }
        match self.jobs.send((ticket, track.clone())) {
            Ok(()) => Lyrics::Loading,
            Err(_) => Lyrics::Failed(UNAVAILABLE.into()),
        }
    }
}
