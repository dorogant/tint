use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::Deserialize;

use super::{Content, Failure, Signature, lrc};

const BASE: &str = "https://lrclib.net";
const MAX_RESPONSE: u64 = 2 * 1024 * 1024;
const MAX_PLAIN_BYTES: usize = 32 * 1024;
/// The exact lookup may make LRCLIB ask other sites for a song it doesn't hold
/// yet, which can take several seconds; the search only reads its own records.
/// With the two 250 ms pauses a whole lookup ends within 16.5 s.
const EXACT_LIMIT: Duration = Duration::from_secs(10);
const SEARCH_LIMIT: Duration = Duration::from_secs(6);
/// The Mac's tolerances: LRCLIB's exact answer may be another recording when
/// it is more than 6 s off; a searched one is matched on title and artist too.
const EXACT_TOLERANCE: f64 = 6.0;
const SEARCH_TOLERANCE: f64 = 10.0;

/// What one request to LRCLIB came back with, before it is read.
pub(super) struct Reply {
    pub status: u16,
    pub retry_after: Option<String>,
    pub body: Vec<u8>,
}

/// How a request reaches LRCLIB: the network in the app, a script in the tests.
/// It must return within `limit`: a request that never answers is a spinner
/// that never ends.
pub(super) trait Transport: Send + Sync {
    /// `Err(Failure::Unreachable)` when no answer came (no connection, DNS,
    /// TLS, the time limit), `Err(Failure::Unavailable)` for one too large to read.
    fn get(&self, path: &str, query: &[(&str, String)], limit: Duration) -> Result<Reply, Failure>;
}

#[derive(Clone)]
pub(super) struct Client {
    transport: Arc<dyn Transport>,
    pause: Duration,
}

impl Client {
    pub(super) fn new() -> Self {
        // LRCLIB asks for no more than a few requests a second; skipping through
        // songs faster than this pause sends nothing for the ones skipped.
        Self { transport: Arc::new(Network::new()), pause: Duration::from_millis(250) }
    }

    #[cfg(test)]
    pub(super) fn with_transport(transport: impl Transport + 'static) -> Self {
        Self { transport: Arc::new(transport), pause: Duration::ZERO }
    }

    /// The song's lyrics as the Mac's LyricsService finds them: the exact
    /// lookup, then the search when that found nothing or only untimed words.
    /// Unlike the Mac, the search is also tried when the exact lookup failed
    /// for any reason but a rate limit: LRCLIB answers it from its own records
    /// even while the exact lookup is stuck asking elsewhere. Every path ends
    /// in content or a failure the view shows.
    pub(super) fn load(&self, signature: &Signature, cancelled: &AtomicBool) -> Result<Content, Failure> {
        let mut query = vec![("track_name", signature.title.clone()), ("artist_name", signature.artist.clone())];
        if let Some(album) = &signature.album {
            query.push(("album_name", album.clone()));
        }
        if let Some(duration) = signature.duration {
            query.push(("duration", duration.to_string()));
        }
        let exact = match self.get::<Record>("/api/get", &query, EXACT_LIMIT, cancelled) {
            Ok(record) => Ok(record.filter(|record| record.duration_within(signature, EXACT_TOLERANCE)).map_or(Content::Missing, Record::content)),
            Err(failure @ (Failure::Busy(_) | Failure::Cancelled)) => return Err(failure),
            Err(failure) => Err(failure),
        };
        if matches!(exact, Ok(Content::Synced { .. } | Content::Instrumental)) {
            return exact;
        }

        let cleaned = clean_title(&signature.title);
        let title = if cleaned.is_empty() { &signature.title } else { cleaned };
        let query = [("track_name", title.to_owned()), ("artist_name", signature.artist.clone())];
        let found = match self.get::<Vec<Record>>("/api/search", &query, SEARCH_LIMIT, cancelled) {
            Ok(records) => records.and_then(|records| best_match(records, signature)),
            Err(Failure::Cancelled) => return Err(Failure::Cancelled),
            // The search only ever improves on the exact answer; its own trouble
            // leaves that answer (or that failure) standing.
            Err(_) => None,
        };
        match (exact, found) {
            (Ok(exact), Some(found)) if found.rank() > exact.rank() => Ok(found),
            (Err(_), Some(found)) => Ok(found),
            (exact, _) => exact,
        }
    }

    fn get<T: serde::de::DeserializeOwned>(&self, path: &str, query: &[(&str, String)], limit: Duration, cancelled: &AtomicBool) -> Result<Option<T>, Failure> {
        std::thread::sleep(self.pause);
        if cancelled.load(Ordering::Relaxed) {
            return Err(Failure::Cancelled);
        }
        let reply = self.transport.get(path, query, limit)?;
        match reply.status {
            404 => Ok(None),
            429 | 503 => Err(Failure::Busy(retry_delay(reply.retry_after.as_deref()))),
            200 => serde_json::from_slice(&reply.body).map(Some).map_err(|_| Failure::Unavailable),
            _ => Err(Failure::Unavailable),
        }
    }
}

struct Network(ureq::Agent);

impl Network {
    fn new() -> Self {
        let tls = ureq::tls::TlsConfig::builder()
            .provider(ureq::tls::TlsProvider::NativeTls)
            .root_certs(ureq::tls::RootCerts::PlatformVerifier)
            .build();
        let config = ureq::Agent::config_builder()
            .tls_config(tls)
            .https_only(true)
            .max_redirects(0)
            .http_status_as_error(false)
            .timeout_connect(Some(Duration::from_secs(5)))
            .timeout_global(Some(EXACT_LIMIT))
            .build();
        Self(config.into())
    }
}

impl Transport for Network {
    fn get(&self, path: &str, query: &[(&str, String)], limit: Duration) -> Result<Reply, Failure> {
        // ureq's global limit covers the name lookup, the handshake and the body.
        let mut response = self.0.get(format!("{BASE}{path}"))
            .query_pairs(query.iter().map(|(key, value)| (*key, value.as_str())))
            .header("User-Agent", concat!("Tint/", env!("CARGO_PKG_VERSION"), " (https://github.com/dorogant/tint)"))
            .header("Accept", "application/json")
            .config()
            .timeout_global(Some(limit))
            .build()
            .call()
            .map_err(|_| Failure::Unreachable)?;
        let status = response.status().as_u16();
        let retry_after = response.headers().get("Retry-After").and_then(|header| header.to_str().ok()).map(str::to_owned);
        let body = if status == 200 {
            response.body_mut().with_config().limit(MAX_RESPONSE).read_to_vec().map_err(|error| match error {
                ureq::Error::BodyExceedsLimit(_) => Failure::Unavailable,
                _ => Failure::Unreachable,
            })?
        } else {
            Vec::new()
        };
        Ok(Reply { status, retry_after, body })
    }
}

fn retry_delay(value: Option<&str>) -> Duration {
    Duration::from_secs(value.and_then(|value| value.trim().parse::<u64>().ok()).unwrap_or(60).max(1))
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Record {
    track_name: String,
    artist_name: String,
    album_name: String,
    duration: Option<f64>,
    instrumental: bool,
    plain_lyrics: Option<String>,
    synced_lyrics: Option<String>,
}

impl Record {
    /// How far the record's length is from the song's, when both are known.
    fn distance(&self, signature: &Signature) -> Option<f64> {
        let (wanted, found) = (signature.duration?, self.duration?);
        Some(if found.is_finite() { (f64::from(wanted) - found).abs() } else { f64::INFINITY })
    }

    fn duration_within(&self, signature: &Signature, tolerance: f64) -> bool {
        self.distance(signature).is_none_or(|distance| distance <= tolerance)
    }

    fn content(self) -> Content {
        if self.instrumental {
            return Content::Instrumental;
        }
        let lines = self.synced_lyrics.as_deref().map_or_else(Vec::new, lrc::parse);
        let plain = self.plain_lyrics.as_deref().unwrap_or_default().trim();
        let plain = &plain[..plain.floor_char_boundary(MAX_PLAIN_BYTES)];
        // Timed lines are all the window shows when there are any: the untimed
        // text beside them would only be held.
        if lines.iter().any(|line| !line.text.is_empty()) {
            Content::Synced { lines }
        } else if !plain.is_empty() {
            Content::Plain(plain.to_owned())
        } else {
            Content::Missing
        }
    }
}

fn same(first: &str, second: &str) -> bool {
    first.trim().to_lowercase() == second.trim().to_lowercase()
}

fn best_match(records: Vec<Record>, signature: &Signature) -> Option<Content> {
    records.into_iter()
        .filter(|record| record.duration_within(signature, SEARCH_TOLERANCE)
            // A song of known length only takes a record that gives one.
            && (signature.duration.is_none() || record.duration.is_some())
            && same(&record.artist_name, &signature.artist)
            && same(clean_title(&record.track_name), clean_title(&signature.title)))
        .filter_map(|record| {
            let album = signature.album.as_ref().is_some_and(|album| same(&record.album_name, album));
            let distance = record.distance(signature).unwrap_or(0.0);
            let content = record.content();
            (!matches!(content, Content::Missing)).then_some((album, distance, content))
        })
        .max_by(|first, second| first.2.rank().cmp(&second.2.rank())
            .then_with(|| first.0.cmp(&second.0))
            .then_with(|| second.1.total_cmp(&first.1)))
        .map(|(_, _, content)| content)
}

fn clean_title(mut title: &str) -> &str {
    loop {
        let current = title.trim();
        let suffix = if let Some((base, suffix)) = current.strip_suffix(')').and_then(|part| part.rsplit_once('(')) {
            Some((base, suffix))
        } else if let Some((base, suffix)) = current.strip_suffix(']').and_then(|part| part.rsplit_once('[')) {
            Some((base, suffix))
        } else {
            current.rsplit_once(" - ")
        };
        let Some((base, suffix)) = suffix else { return current };
        let suffix = suffix.trim().to_ascii_lowercase();
        if base.trim().is_empty() || !["feat. ", "ft. ", "remaster", "deluxe", "album version", "single version"].iter().any(|prefix| suffix.starts_with(prefix)) {
            return current;
        }
        title = base;
    }
}

#[cfg(test)]
pub(super) mod tests {
    use std::sync::Mutex;

    use super::*;

    /// A transport that answers each path from a script and notes every request.
    #[derive(Clone, Default)]
    pub(in crate::lyrics) struct Script {
        pub exact: Option<Answer>,
        pub search: Option<Answer>,
        pub asked: Arc<Mutex<Vec<String>>>,
    }

    #[derive(Clone)]
    pub(in crate::lyrics) enum Answer {
        Status(u16),
        Json(&'static str),
        Fails(Failure),
        Panics,
    }

    impl Transport for Script {
        fn get(&self, path: &str, _: &[(&str, String)], limit: Duration) -> Result<Reply, Failure> {
            assert!(limit <= EXACT_LIMIT, "every request has a time limit");
            self.asked.lock().unwrap().push(path.to_owned());
            let answer = if path == "/api/get" { &self.exact } else { &self.search };
            match answer.clone().expect("an unexpected request") {
                Answer::Status(status) => Ok(Reply { status, retry_after: Some("120".into()), body: Vec::new() }),
                Answer::Json(body) => Ok(Reply { status: 200, retry_after: None, body: body.as_bytes().to_vec() }),
                Answer::Fails(failure) => Err(failure),
                Answer::Panics => panic!("the transport broke"),
            }
        }
    }

    fn song() -> Signature {
        Signature { uri: "spotify:track:a".into(), title: "Low Road (Front Lines)".into(), artist: "The Band".into(), album: Some("Hours".into()), duration: Some(200) }
    }

    fn load(script: &Script) -> Result<Content, Failure> {
        Client::with_transport(script.clone()).load(&song(), &AtomicBool::new(false))
    }

    const SYNCED: &str = r#"{"trackName":"Low Road (Front Lines)","artistName":"The Band","duration":201,"syncedLyrics":"[00:10]A made-up line"}"#;
    const SEARCHED: &str = r#"[{"trackName":"Low Road (Front Lines)","artistName":"the band","albumName":"Hours","duration":203,"syncedLyrics":"[00:10]Found by search"}]"#;

    fn text(result: &Result<Content, Failure>) -> Option<&str> {
        match result {
            Ok(Content::Synced { lines }) => Some(&lines[0].text),
            Ok(Content::Plain(text)) => Some(text),
            _ => None,
        }
    }

    #[test]
    fn an_exact_hit_needs_no_search() {
        let script = Script { exact: Some(Answer::Json(SYNCED)), ..Default::default() };
        assert_eq!(text(&load(&script)), Some("A made-up line"));
        assert_eq!(script.asked.lock().unwrap().len(), 1);
    }

    #[test]
    fn a_miss_or_untimed_words_try_the_search() {
        let script = Script { exact: Some(Answer::Status(404)), search: Some(Answer::Json(SEARCHED)), ..Default::default() };
        assert_eq!(text(&load(&script)), Some("Found by search"));
        let plain = r#"{"duration":200,"plainLyrics":"Untimed words"}"#;
        let script = Script { exact: Some(Answer::Json(plain)), search: Some(Answer::Json(SEARCHED)), ..Default::default() };
        assert_eq!(text(&load(&script)), Some("Found by search"), "timed lines beat untimed ones");
        let script = Script { exact: Some(Answer::Json(plain)), search: Some(Answer::Json("[]")), ..Default::default() };
        assert_eq!(text(&load(&script)), Some("Untimed words"));
        let script = Script { exact: Some(Answer::Status(404)), search: Some(Answer::Json("[]")), ..Default::default() };
        assert!(matches!(load(&script), Ok(Content::Missing)));
        let script = Script { exact: Some(Answer::Status(404)), search: Some(Answer::Status(404)), ..Default::default() };
        assert!(matches!(load(&script), Ok(Content::Missing)));
    }

    #[test]
    fn a_failed_exact_lookup_still_tries_the_search() {
        for failure in [Answer::Fails(Failure::Unreachable), Answer::Status(500), Answer::Status(400), Answer::Json("not json")] {
            let script = Script { exact: Some(failure.clone()), search: Some(Answer::Json(SEARCHED)), ..Default::default() };
            assert_eq!(text(&load(&script)), Some("Found by search"));
            let script = Script { exact: Some(failure), search: Some(Answer::Json("[]")), ..Default::default() };
            assert!(matches!(load(&script), Err(Failure::Unreachable | Failure::Unavailable)), "nothing found is not the same as no lyrics");
        }
        let script = Script { exact: Some(Answer::Fails(Failure::Unreachable)), search: Some(Answer::Fails(Failure::Unreachable)), ..Default::default() };
        assert!(matches!(load(&script), Err(Failure::Unreachable)));
    }

    #[test]
    fn a_rate_limit_stops_the_lookup_and_a_late_one_keeps_the_answer() {
        let script = Script { exact: Some(Answer::Status(429)), ..Default::default() };
        assert!(matches!(load(&script), Err(Failure::Busy(wait)) if wait == Duration::from_secs(120)));
        assert_eq!(script.asked.lock().unwrap().len(), 1);
        let script = Script { exact: Some(Answer::Status(404)), search: Some(Answer::Status(503)), ..Default::default() };
        assert!(matches!(load(&script), Ok(Content::Missing)));
    }

    #[test]
    fn a_cancelled_lookup_stops_before_its_next_request() {
        let script = Script { exact: Some(Answer::Status(404)), ..Default::default() };
        let result = Client::with_transport(script.clone()).load(&song(), &AtomicBool::new(true));
        assert!(matches!(result, Err(Failure::Cancelled)));
        assert!(script.asked.lock().unwrap().is_empty());
    }

    #[test]
    fn a_song_of_unknown_length_can_still_be_found_by_search() {
        let script = Script { exact: Some(Answer::Status(404)), search: Some(Answer::Json(SEARCHED)), ..Default::default() };
        let signature = Signature { duration: None, ..song() };
        let result = Client::with_transport(script).load(&signature, &AtomicBool::new(false));
        assert_eq!(text(&result), Some("Found by search"));
    }

    #[test]
    fn uses_timed_text_only_when_there_are_words() {
        let record: Record = serde_json::from_str(r#"{"syncedLyrics":"[00:01]", "plainLyrics":"Untimed", "lyricsfile":"ignored"}"#).unwrap();
        assert!(matches!(record.content(), Content::Plain(text) if text == "Untimed"));
        let record: Record = serde_json::from_str(r#"{"syncedLyrics":"[00:01]Sung\n[00:04]Again"}"#).unwrap();
        assert!(matches!(record.content(), Content::Synced { lines } if lines.len() == 2 && lines[1].text == "Again"));
        assert!(matches!(Record { instrumental: true, ..Default::default() }.content(), Content::Instrumental));
    }

    #[test]
    fn fallback_rejects_covers_wrong_titles_and_different_recordings() {
        let signature = Signature { uri: "spotify:track:b".into(), title: "One Song (feat. Guest) - Remastered 2011".into(), artist: "The Band".into(), album: None, duration: Some(200) };
        let record = |track: &str, artist: &str, duration: f64, text: &str| Record {
            track_name: track.into(), artist_name: artist.into(), duration: Some(duration), synced_lyrics: Some(format!("[00:10]{text}")), ..Default::default()
        };
        let records = vec![
            record("One Song", "Other Band", 200.0, "Cover"),
            record("Another Song", "The Band", 200.0, "Wrong title"),
            record("One Song", "The Band", 220.0, "Extended"),
            record("One Song", "The Band", 203.0, "Correct"),
        ];
        assert!(matches!(best_match(records, &signature), Some(Content::Synced { lines }) if lines[0].text == "Correct"));
        assert_eq!(clean_title("One Song - Live"), "One Song - Live");
    }

    #[test]
    fn honors_the_server_backoff() {
        assert_eq!(retry_delay(Some("240")), Duration::from_secs(240));
        assert_eq!(retry_delay(None), Duration::from_secs(60));
    }
}
