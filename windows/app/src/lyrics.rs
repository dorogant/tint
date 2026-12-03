mod lrc;
mod service;

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use tint_soloist::TrackInfo;

use self::service::Client;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Signature {
    title: String,
    artist: String,
    album: Option<String>,
    duration: Option<u32>,
}

impl Signature {
    pub fn from_track(track: &TrackInfo) -> Option<Self> {
        let title = track.name.trim();
        let artist = track.artists.first()?.name.trim();
        if title.is_empty() || artist.is_empty() || !track.uri.starts_with("spotify:track:") {
            return None;
        }
        let duration = (track.duration_ms / 1000.0).round();
        let album = track.album.as_deref().map(str::trim).filter(|album| !album.is_empty()).map(str::to_owned);
        Some(Self { title: title.into(), artist: artist.into(), album, duration: (1.0..=3600.0).contains(&duration).then_some(duration as u32) })
    }
}

#[derive(Debug)]
pub(super) enum Content {
    Synced { lines: Vec<lrc::Line>, full: String },
    Plain(String),
    Instrumental,
    Missing,
}

impl Content {
    fn rank(&self) -> u8 {
        match self {
            Self::Synced { .. } => 3,
            Self::Plain(_) => 2,
            Self::Instrumental => 1,
            Self::Missing => 0,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Failure {
    Unavailable,
    Busy(Duration),
    Cancelled,
}

type Loaded = Result<Arc<Content>, Failure>;

struct Entry {
    signature: Signature,
    content: Arc<Content>,
    until: Instant,
}

pub(super) struct Job {
    client: Client,
    signature: Signature,
    cancelled: Arc<AtomicBool>,
}

impl Job {
    pub fn run(self) -> (Signature, Loaded) {
        let result = self.client.load(&self.signature, &self.cancelled).map(Arc::new);
        (self.signature, result)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Cue<'a> {
    pub previous: &'a str,
    pub current: &'a str,
    pub next: &'a str,
    pub started: bool,
}

/// A single in-flight lookup and a bounded, memory-only cache. The displayed
/// result belongs to `selected`, even when a different request finishes first.
pub(super) struct Lyrics {
    client: Client,
    selected: Option<Signature>,
    request: Option<Arc<AtomicBool>>,
    loaded: Option<Loaded>,
    cache: VecDeque<Entry>,
    retry_after: Option<Instant>,
    last_cue: Option<Option<usize>>,
}

impl Lyrics {
    pub fn new() -> Self {
        Self { client: Client::new(), selected: None, request: None, loaded: None, cache: VecDeque::new(), retry_after: None, last_cue: None }
    }

    pub fn select(&mut self, signature: Option<Signature>, now: Instant) -> bool {
        if self.selected == signature {
            return false;
        }
        self.suspend();
        self.cache.retain(|entry| entry.until > now);
        self.loaded = signature.as_ref().and_then(|signature| {
            let index = self.cache.iter().position(|entry| &entry.signature == signature)?;
            let entry = self.cache.remove(index)?;
            let content = entry.content.clone();
            self.cache.push_back(entry);
            Some(Ok(content))
        });
        self.selected = signature;
        self.last_cue = None;
        true
    }

    pub fn is_selected(&self) -> bool {
        self.selected.is_some()
    }

    pub fn loaded(&self) -> Option<Result<&Content, Failure>> {
        self.loaded.as_ref().map(|result| result.as_ref().map(Arc::as_ref).map_err(|error| *error))
    }

    pub fn retry(&mut self) {
        if self.loaded.as_ref().is_some_and(Result::is_err) {
            self.loaded = None;
        }
    }

    pub fn begin(&mut self, now: Instant) -> Option<Job> {
        if self.request.is_some() || self.loaded.is_some() {
            return None;
        }
        let signature = self.selected.clone()?;
        if let Some(wait) = self.retry_after.and_then(|retry| retry.checked_duration_since(now)).filter(|wait| !wait.is_zero()) {
            self.loaded = Some(Err(Failure::Busy(wait)));
            return None;
        }
        let cancelled = Arc::new(AtomicBool::new(false));
        self.request = Some(cancelled.clone());
        Some(Job { client: self.client.clone(), signature, cancelled })
    }

    pub fn suspend(&self) {
        if let Some(request) = &self.request {
            request.store(true, Ordering::Relaxed);
        }
    }

    pub fn complete(&mut self, signature: Signature, result: Loaded, now: Instant) {
        self.request = None;
        if let Err(Failure::Busy(wait)) = &result {
            self.retry_after = now.checked_add(*wait).or_else(|| now.checked_add(Duration::from_secs(86_400)));
        }
        if let Ok(content) = &result {
            let ttl = if matches!(**content, Content::Missing) { 300 } else { 3600 };
            self.cache.retain(|entry| entry.signature != signature && entry.until > now);
            self.cache.push_back(Entry { signature: signature.clone(), content: content.clone(), until: now + Duration::from_secs(ttl) });
            if self.cache.len() > 24 {
                self.cache.pop_front();
            }
        }
        if self.selected.as_ref() == Some(&signature) && !matches!(result, Err(Failure::Cancelled)) {
            self.loaded = Some(result);
            self.last_cue = None;
        }
    }

    pub fn cue(&mut self, position_ms: f64) -> Option<Cue<'_>> {
        let Content::Synced { lines, .. } = self.loaded.as_ref()?.as_ref().ok()?.as_ref() else { return None };
        let index = lrc::active_index(lines, position_ms);
        if self.last_cue == Some(index) {
            return None;
        }
        self.last_cue = Some(index);
        let text = |index: Option<usize>| index.and_then(|index| lines.get(index)).map_or("", |line| line.text.as_str());
        Some(Cue {
            previous: text(index.and_then(|index| index.checked_sub(1))),
            current: text(index),
            next: text(Some(index.map_or(0, |index| index + 1))),
            started: index.is_some(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signature(title: &str) -> Signature {
        Signature { title: title.into(), artist: "Artist".into(), album: None, duration: Some(200) }
    }

    #[test]
    fn a_stale_reply_cannot_replace_the_new_song_and_is_cached() {
        let now = Instant::now();
        let mut lyrics = Lyrics::new();
        let first = signature("First");
        let second = signature("Second");
        lyrics.select(Some(first.clone()), now);
        let job = lyrics.begin(now).unwrap();
        lyrics.select(Some(second.clone()), now);
        assert!(job.cancelled.load(Ordering::Relaxed));
        assert!(lyrics.begin(now).is_none());
        lyrics.complete(first.clone(), Ok(Arc::new(Content::Plain("First text".into()))), now);
        assert!(lyrics.loaded().is_none());
        assert_eq!(lyrics.begin(now).unwrap().signature, second);
        lyrics.complete(second, Err(Failure::Cancelled), now);
        lyrics.select(Some(first), now);
        assert!(matches!(lyrics.loaded(), Some(Ok(Content::Plain(text))) if text == "First text"));
        assert!(lyrics.begin(now).is_none());
    }

    #[test]
    fn seeks_and_instrumental_gaps_follow_the_playback_position() {
        let now = Instant::now();
        let mut lyrics = Lyrics::new();
        let track = signature("Synced");
        lyrics.select(Some(track.clone()), now);
        let lines = lrc::parse("[00:02]First\n[00:04]\n[00:05]Last");
        lyrics.complete(track, Ok(Arc::new(Content::Synced { lines, full: String::new() })), now);
        assert_eq!(lyrics.cue(0.0), Some(Cue { previous: "", current: "", next: "First", started: false }));
        assert!(lyrics.cue(1999.0).is_none());
        assert_eq!(lyrics.cue(4000.0), Some(Cue { previous: "First", current: "", next: "Last", started: true }));
        assert_eq!(lyrics.cue(5100.0).unwrap().current, "Last");
        assert_eq!(lyrics.cue(2000.0).unwrap().current, "First");
    }

    #[test]
    fn retry_after_applies_across_tracks_without_automatic_retries() {
        let now = Instant::now();
        let first = signature("First");
        let mut lyrics = Lyrics::new();
        lyrics.select(Some(first.clone()), now);
        assert!(lyrics.begin(now).is_some());
        lyrics.complete(first, Err(Failure::Busy(Duration::from_secs(20))), now);
        lyrics.select(Some(signature("Second")), now);
        assert!(lyrics.begin(now).is_none());
        assert!(matches!(lyrics.loaded(), Some(Err(Failure::Busy(_)))));
        let later = now + Duration::from_secs(21);
        assert!(lyrics.begin(later).is_none());
        lyrics.retry();
        assert!(lyrics.begin(later).is_some());
    }
}
