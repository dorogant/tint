//! The playing song's words, from LRCLIB, and those of the song that comes next.
//! Each are looked up on a thread of their own, a song that is no longer on is
//! not looked up at all, and the last two dozen answers are kept for an hour.

mod lrc;
mod service;

use rune::Waker;
use service::Failure;
pub use service::{NAME, Source};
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
/// With no song for this long before it, one was picked, or the one before played: nobody is skipping.
const QUIET: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, PartialEq)]
struct Signature<'song> {
    title: &'song str,
    artist: &'song str,
    album: Option<&'song str>,
    duration: Option<f64>,
}

impl Signature<'_> {
    /// The same recording. Spotify's queue and the player that has it on may tell its length
    /// a moment differently.
    fn fits(&self, other: &Signature<'_>) -> bool {
        let close = match (self.duration, other.duration) {
            (Some(one), Some(other)) => (one - other).abs() < 1.0,
            (one, other) => one == other,
        };
        close && (self.title, self.artist, self.album) == (other.title, other.artist, other.album)
    }
}

/// Whether there is enough to look for.
fn is_named(track: &Track) -> bool {
    let song = signature(track);
    !song.title.is_empty() && !song.artist.is_empty()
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
        self.0.iter().find(|entry| entry.expires > now && signature(&entry.track).fits(&song)).map(|entry| entry.lyrics.clone())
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

/// A thread that looks words up. An answer counts while nothing else was asked of it since.
struct Lane {
    number: u8,
    revision: Arc<AtomicU64>,
    /// The ticket, the song, and whether it is asked for without the rest before it.
    jobs: Sender<(u64, Arc<Track>, bool)>,
    /// The song there is no answer for yet.
    asked: Option<Arc<Track>>,
}

impl Lane {
    fn open(number: u8, mut source: Source, replies: Sender<Answer>, wake: Waker) -> Lane {
        let (jobs, requests) = mpsc::channel::<(u64, Arc<Track>, bool)>();
        let revision = Arc::new(AtomicU64::new(0));
        let latest = revision.clone();
        thread::spawn(move || {
            for (ticket, track, at_once) in requests {
                let current = || latest.load(Ordering::Acquire) == ticket;
                if !current() {
                    continue;
                }
                let lyrics = match source.load(signature(&track), at_once, current) {
                    Ok(lyrics) => lyrics,
                    Err(Failure::Busy) => Lyrics::Failed(BUSY.into()),
                    Err(Failure::Unavailable) => Lyrics::Failed(UNAVAILABLE.into()),
                    Err(Failure::Cancelled) => continue,
                };
                if current() && replies.send(Answer { lane: number, ticket, lyrics }).is_ok() {
                    wake();
                }
            }
        });
        Lane { number, revision, jobs, asked: None }
    }

    /// Nobody waits for what was asked any more.
    fn drop_it(&mut self) -> u64 {
        self.asked = None;
        self.revision.fetch_add(1, Ordering::AcqRel) + 1
    }

    /// False when the thread is gone.
    fn ask(&mut self, track: &Arc<Track>, at_once: bool) -> bool {
        let ticket = self.drop_it();
        self.asked = Some(track.clone());
        self.jobs.send((ticket, track.clone(), at_once)).is_ok()
    }

    /// The song `answer` is about, if it is the one that was asked for.
    fn take(&mut self, answer: &Answer) -> Option<Arc<Track>> {
        let fits = answer.lane == self.number && answer.ticket == self.revision.load(Ordering::Acquire);
        self.asked.take_if(|_| fits)
    }
}

impl Drop for Lane {
    fn drop(&mut self) {
        self.revision.fetch_add(1, Ordering::Release);
    }
}

struct Answer {
    lane: u8,
    ticket: u64,
    lyrics: Lyrics,
}

pub struct Words {
    shown: Option<(u64, Arc<Track>)>,
    /// When a song came last, or something else was said of the one that is on.
    came: Option<Instant>,
    /// For the song that is on, and for the one that comes next. When that comes they change places.
    now: Lane,
    next: Lane,
    /// The next song, whose words are looked for while this one plays.
    expected: Option<Arc<Track>>,
    answers: Receiver<Answer>,
    cache: Cache,
}

impl Words {
    pub fn new(source: Source, wake: Waker) -> Self {
        let (replies, answers) = mpsc::channel();
        let lane = |number| Lane::open(number, source.clone(), replies.clone(), wake.clone());
        Self { shown: None, came: None, now: lane(0), next: lane(1), expected: None, answers, cache: Cache::default() }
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
            self.shown = player.track.as_ref().map(|track| (player.generation, Arc::new(track.clone())));
            player.lyrics = match self.shown.clone() {
                None => {
                    self.now.drop_it();
                    Lyrics::None
                }
                Some((_, track)) => {
                    let now = Instant::now();
                    let quiet = self.came.replace(now).is_none_or(|came| now.duration_since(came) >= QUIET);
                    self.request(&track, quiet)
                }
            };
        }
        while let Ok(answer) = self.answers.try_recv() {
            if let Some(track) = self.now.take(&answer) {
                self.cache.save(track, &answer.lyrics, Instant::now());
                player.lyrics = answer.lyrics;
                changed = true;
            } else if let Some(track) = self.next.take(&answer) {
                self.cache.save(track, &answer.lyrics, Instant::now());
            }
        }
        changed
    }

    /// `track` comes next: its words are looked for now, and are there when it does. What of
    /// them can't be had is looked for again then.
    pub fn expect(&mut self, track: Option<&Track>) {
        if self.expected.as_deref().map(signature) == track.map(signature) {
            return;
        }
        self.expected = track.map(|track| Arc::new(track.clone()));
        let missing = self.expected.clone().filter(|track| is_named(track) && self.cache.get(track, Instant::now()).is_none());
        match missing {
            Some(track) => {
                self.next.ask(&track, false);
            }
            None => {
                self.next.drop_it();
            }
        }
    }

    /// Looks once more for words that couldn't be had. Anything else that is
    /// shown, or on its way, stays as it is.
    pub fn again(&mut self, player: &mut Player) {
        if matches!(player.lyrics, Lyrics::Failed(_)) {
            self.shown = None;
            self.poll(player);
        }
    }

    fn request(&mut self, track: &Arc<Track>, quiet: bool) -> Lyrics {
        if !is_named(track) {
            self.now.drop_it();
            return Lyrics::Missing;
        }
        if let Some(lyrics) = self.cache.get(track, Instant::now()) {
            self.now.drop_it();
            return lyrics;
        }
        // The player told the length of the one that is on a moment differently: its answer is on its way.
        if self.now.asked.as_ref().is_some_and(|asked| signature(asked).fits(&signature(track))) {
            return Lyrics::Loading;
        }
        // It is the one that was to come, and its answer is on its way.
        if self.next.asked.as_ref().is_some_and(|asked| signature(asked).fits(&signature(track))) {
            std::mem::swap(&mut self.now, &mut self.next);
            self.next.drop_it();
            return Lyrics::Loading;
        }
        // Songs skipped past are let go during the rest, before anything is asked about them. A song
        // without a length has it in a moment, and other words may fit it then.
        let at_once = quiet && signature(track).duration.is_some();
        if self.now.ask(track, at_once) { Lyrics::Loading } else { Lyrics::Failed(UNAVAILABLE.into()) }
    }
}
