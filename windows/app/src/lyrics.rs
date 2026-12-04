mod lrc;
mod service;

use std::collections::VecDeque;
use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use tint_soloist::TrackInfo;

use self::service::Client;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Signature {
    /// The song, so that its details filling in (Soloist may send the album or
    /// the length a moment after the title) isn't taken for another song.
    uri: String,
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
        Some(Self { uri: track.uri.clone(), title: title.into(), artist: artist.into(), album, duration: (1.0..=3600.0).contains(&duration).then_some(duration as u32) })
    }

    /// The same song with a detail the lookup asks LRCLIB for that `earlier` lacked.
    fn refines(&self, earlier: &Self) -> bool {
        self.uri == earlier.uri
            && (self.duration.is_some() && earlier.duration.is_none() || self.album.is_some() && earlier.album.is_none())
    }
}

#[derive(Debug)]
pub(super) enum Content {
    Synced { lines: Vec<lrc::Line> },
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
    /// LRCLIB answered with an error or something that couldn't be read.
    Unavailable,
    /// No answer at all: no connection, or the time limit passed.
    Unreachable,
    /// Rate limited; asking again before this is pointless.
    Busy(Duration),
    Cancelled,
}

impl Failure {
    /// What the Lyrics view says, under its "Try Again".
    pub fn message(self) -> &'static str {
        match self {
            Self::Busy(_) => "The lyrics service is busy. Try again in a minute.",
            Self::Unreachable => "Couldn't reach the lyrics service. Check the connection and try again.",
            Self::Unavailable | Self::Cancelled => "Lyrics couldn't be loaded.",
        }
    }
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
    /// Always returns: the app waits for this answer to leave "Loading", so
    /// even a panic in the lookup comes back as a failure.
    pub fn run(self) -> Done {
        let Self { client, signature, cancelled } = self;
        let result = std::panic::catch_unwind(AssertUnwindSafe(|| client.load(&signature, &cancelled)))
            .unwrap_or(Err(Failure::Unavailable))
            .map(Arc::new);
        Done { signature, token: cancelled, result }
    }
}

/// A finished lookup, for `Lyrics::complete`.
pub(super) struct Done {
    signature: Signature,
    /// Which lookup it was: another for the same song may have started since.
    token: Arc<AtomicBool>,
    result: Loaded,
}

/// The lookup for the song shown and a bounded, memory-only cache. The
/// displayed result belongs to `selected`, even when a different request
/// finishes first. A lookup for a song no longer shown is cancelled and never
/// holds up the next one: it stops before its next request, and what it
/// already has goes to the cache.
pub(super) struct Lyrics {
    client: Client,
    selected: Option<Signature>,
    /// The lookup under way for `selected`, if any.
    request: Option<(Signature, Arc<AtomicBool>)>,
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
        // The same song with details filled in keeps its lookup, unless the
        // lookup can do better with them and has nothing to show yet.
        if let (Some(selected), Some(new)) = (&self.selected, &signature)
            && selected.uri == new.uri
            && (!new.refines(selected) || self.loaded.as_ref().is_some_and(|loaded| loaded.as_ref().is_ok_and(|content| content.rank() > 0)))
        {
            return false;
        }
        // A lookup for the same song with fewer details may still find its
        // words first (`complete` takes them), so only another song's is cancelled.
        if self.selected.as_ref().zip(signature.as_ref()).is_none_or(|(selected, new)| selected.uri != new.uri) {
            self.suspend();
        }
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
        if self.loaded.is_some() {
            return None;
        }
        let signature = self.selected.clone()?;
        if self.request.as_ref().is_some_and(|(asked, cancelled)| *asked == signature && !cancelled.load(Ordering::Relaxed)) {
            return None;
        }
        if let Some(wait) = self.retry_after.and_then(|retry| retry.checked_duration_since(now)).filter(|wait| !wait.is_zero()) {
            self.loaded = Some(Err(Failure::Busy(wait)));
            return None;
        }
        let cancelled = Arc::new(AtomicBool::new(false));
        self.request = Some((signature.clone(), cancelled.clone()));
        Some(Job { client: self.client.clone(), signature, cancelled })
    }

    /// Cancels the lookup under way; `begin` starts a new one when wanted.
    pub fn suspend(&self) {
        if let Some((_, cancelled)) = &self.request {
            cancelled.store(true, Ordering::Relaxed);
        }
    }

    pub fn complete(&mut self, done: Done, now: Instant) {
        let Done { signature, token, result } = done;
        if self.request.as_ref().is_some_and(|(_, running)| Arc::ptr_eq(running, &token)) {
            self.request = None;
        }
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
        let rank = result.as_ref().map_or(0, |content| content.rank());
        let current = self.selected.as_ref() == Some(&signature)
            && !matches!(result, Err(Failure::Cancelled))
            // Never trade words already shown for a poorer answer about the same song.
            && !self.loaded.as_ref().is_some_and(|loaded| loaded.as_ref().is_ok_and(|content| content.rank() > rank));
        // An earlier lookup for the same song, with fewer details, that found
        // words is as good as the one still running for it.
        let same_song = self.loaded.is_none()
            && self.selected.as_ref().is_some_and(|selected| selected.uri == signature.uri)
            && rank > 0;
        if current || same_song {
            if same_song {
                self.suspend();
            }
            self.loaded = Some(result);
            self.last_cue = None;
        }
    }

    /// The synced lines, each with where it starts in milliseconds.
    pub fn lines(&self) -> Vec<(u64, &str)> {
        match self.loaded.as_ref().and_then(|loaded| loaded.as_ref().ok()).map(|content| content.as_ref()) {
            Some(Content::Synced { lines, .. }) => lines.iter().map(|line| (line.ms, line.text.as_str())).collect(),
            _ => Vec::new(),
        }
    }

    /// The line being sung at `position_ms` (`None` before the first), when it
    /// differs from the last time this was asked; else `None` at the outer level.
    /// A line is taken 150 ms early, as the Mac does, so the glide to it lands
    /// with the voice.
    /// When `line_change` next has a new line for, after `position_ms`: the
    /// progress clock wakes then rather than looking four times a second.
    pub fn next_cue_ms(&self, position_ms: f64) -> Option<f64> {
        let Content::Synced { lines, .. } = self.loaded.as_ref()?.as_ref().ok()?.as_ref() else { return None };
        let next = lrc::active_index(lines, position_ms + 150.0).map_or(0, |index| index + 1);
        lines.get(next).map(|line| line.ms as f64 - 150.0)
    }

    pub fn line_change(&mut self, position_ms: f64) -> Option<Option<usize>> {
        let Content::Synced { lines, .. } = self.loaded.as_ref()?.as_ref().ok()?.as_ref() else { return None };
        let index = lrc::active_index(lines, position_ms + 150.0);
        if self.last_cue == Some(index) {
            return None;
        }
        self.last_cue = Some(index);
        Some(index)
    }
}


#[cfg(test)]
mod tests {
    use super::service::tests::{Answer, Script};
    use super::*;

    const FOUND: &str = r#"{"duration":200,"syncedLyrics":"[00:02]An invented line"}"#;

    fn signature(title: &str) -> Signature {
        Signature { uri: format!("spotify:track:{title}"), title: title.into(), artist: "Artist".into(), album: None, duration: Some(200) }
    }

    fn lyrics(exact: Answer) -> Lyrics {
        let mut lyrics = Lyrics::new();
        lyrics.client = Client::with_transport(Script { exact: Some(exact), search: Some(Answer::Json("[]")), ..Default::default() });
        lyrics
    }

    fn shown(lyrics: &Lyrics) -> &'static str {
        match lyrics.loaded() {
            None => "loading",
            Some(Ok(Content::Synced { .. })) => "synced",
            Some(Ok(Content::Plain(_))) => "plain",
            Some(Ok(Content::Instrumental)) => "instrumental",
            Some(Ok(Content::Missing)) => "missing",
            Some(Err(Failure::Busy(_))) => "busy",
            Some(Err(Failure::Unreachable)) => "unreachable",
            Some(Err(_)) => "failed",
        }
    }

    #[test]
    fn every_answer_ends_the_spinner() {
        let now = Instant::now();
        let cases = [
            (Answer::Json(FOUND), "synced"),
            (Answer::Status(404), "missing"),
            (Answer::Status(500), "failed"),
            (Answer::Status(429), "busy"),
            (Answer::Fails(Failure::Unreachable), "unreachable"),
            (Answer::Json("{broken"), "failed"),
            (Answer::Panics, "failed"),
        ];
        for (answer, expected) in cases {
            let mut lyrics = lyrics(answer);
            lyrics.select(Some(signature("Song")), now);
            let job = lyrics.begin(now).unwrap();
            assert_eq!(shown(&lyrics), "loading");
            lyrics.complete(job.run(), now);
            assert_eq!(shown(&lyrics), expected);
            assert!(lyrics.begin(now).is_none(), "a shown answer isn't asked again by itself");
        }
    }

    #[test]
    fn a_lookup_for_the_last_song_never_holds_up_the_next() {
        let now = Instant::now();
        let mut lyrics = lyrics(Answer::Json(FOUND));
        let (first, second) = (signature("First"), signature("Second"));
        lyrics.select(Some(first.clone()), now);
        let stale = lyrics.begin(now).unwrap();
        lyrics.select(Some(second.clone()), now);
        assert!(stale.cancelled.load(Ordering::Relaxed));
        let current = lyrics.begin(now).expect("the new song's lookup starts at once");
        assert_eq!(current.signature, second);
        // The old lookup had already got its answer: cached, not shown, and
        // it doesn't clear the new lookup's place.
        let mut late = stale.run();
        late.result = Ok(Arc::new(Content::Plain("First text".into())));
        lyrics.complete(late, now);
        assert_eq!(shown(&lyrics), "loading");
        assert!(lyrics.begin(now).is_none(), "the new lookup is still the one running");
        lyrics.complete(current.run(), now);
        assert_eq!(shown(&lyrics), "synced");
        lyrics.select(Some(first), now);
        assert_eq!(shown(&lyrics), "plain");
        assert!(lyrics.begin(now).is_none());
    }

    #[test]
    fn hiding_and_showing_again_starts_one_new_lookup() {
        let now = Instant::now();
        let mut lyrics = lyrics(Answer::Json(FOUND));
        lyrics.select(Some(signature("Song")), now);
        let hidden = lyrics.begin(now).unwrap();
        lyrics.suspend();
        let shown_again = lyrics.begin(now).expect("a cancelled lookup doesn't block");
        assert!(lyrics.begin(now).is_none(), "but one is enough");
        lyrics.complete(hidden.run(), now);
        assert_eq!(shown(&lyrics), "loading", "a cancelled lookup shows nothing");
        assert!(lyrics.begin(now).is_none(), "and doesn't free the running one's place");
        lyrics.complete(shown_again.run(), now);
        assert_eq!(shown(&lyrics), "synced");
    }

    #[test]
    fn details_arriving_for_the_same_song_keep_or_improve_its_lookup() {
        let now = Instant::now();
        let mut lyrics = lyrics(Answer::Json(FOUND));
        let sparse = Signature { duration: None, ..signature("Song") };
        lyrics.select(Some(sparse.clone()), now);
        let first = lyrics.begin(now).unwrap();
        // Same details, another spelling of nothing new: the lookup carries on.
        assert!(!lyrics.select(Some(Signature { title: "Song ".into(), ..sparse.clone() }), now));
        assert!(lyrics.begin(now).is_none());
        // The length arrives: a better lookup starts, without waiting for the first.
        assert!(lyrics.select(Some(signature("Song")), now));
        let second = lyrics.begin(now).unwrap();
        // The first one had words after all: they show, and the second is called off.
        lyrics.complete(first.run(), now);
        assert_eq!(shown(&lyrics), "synced");
        assert!(second.cancelled.load(Ordering::Relaxed));
        // Had the second still finished, with less, it wouldn't replace them.
        let mut poorer = second.run();
        poorer.result = Ok(Arc::new(Content::Missing));
        lyrics.complete(poorer, now);
        assert_eq!(shown(&lyrics), "synced");
    }

    #[test]
    fn seeks_and_instrumental_gaps_follow_the_playback_position() {
        let now = Instant::now();
        let mut lyrics = lyrics(Answer::Json(r#"{"syncedLyrics":"[00:02]First\n[00:04]\n[00:05]Last"}"#));
        lyrics.select(Some(signature("Synced")), now);
        let job = lyrics.begin(now).unwrap();
        lyrics.complete(job.run(), now);
        assert_eq!(lyrics.line_change(0.0), Some(None));
        assert!(lyrics.line_change(1800.0).is_none());
        assert_eq!(lyrics.line_change(1850.0), Some(Some(0)), "a line is taken 150 ms early");
        assert_eq!(lyrics.line_change(4000.0), Some(Some(1)));
        assert_eq!(lyrics.line_change(5100.0), Some(Some(2)));
        assert_eq!(lyrics.line_change(2000.0), Some(Some(0)));
        assert_eq!(lyrics.lines()[2], (5000, "Last"));
        // The progress clock wakes for each line's cue, and for none after the last.
        assert_eq!(lyrics.next_cue_ms(0.0), Some(1850.0));
        assert_eq!(lyrics.next_cue_ms(1850.0), Some(3850.0));
        assert_eq!(lyrics.next_cue_ms(4000.0), Some(4850.0));
        assert_eq!(lyrics.next_cue_ms(4900.0), None);
    }

    #[test]
    fn retry_after_applies_across_tracks_without_automatic_retries() {
        let now = Instant::now();
        let mut lyrics = lyrics(Answer::Status(429));
        lyrics.select(Some(signature("First")), now);
        let job = lyrics.begin(now).unwrap();
        lyrics.complete(job.run(), now);
        lyrics.select(Some(signature("Second")), now);
        assert!(lyrics.begin(now).is_none());
        assert_eq!(shown(&lyrics), "busy");
        let later = now + Duration::from_secs(121);
        assert!(lyrics.begin(later).is_none());
        lyrics.retry();
        assert!(lyrics.begin(later).is_some());
    }
}
