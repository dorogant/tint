//! LRCLIB's two questions: the exact song first, then a search whose best
//! match is taken. It rests before each, but for a song that comes after a quiet
//! moment, and for as long as the service asks.

use super::{Signature, lrc};
use chrono::{DateTime, Utc};
use serde::{Deserialize, de::DeserializeOwned};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use tint_ui::model::Lyrics;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use url::Url;

/// What Tint tells a service that asks its callers who they are.
pub const NAME: &str = concat!("Tint/", env!("CARGO_PKG_VERSION"), " (https://github.com/dorogant/tint)");

const MAX_RESPONSE: u64 = 2 * 1024 * 1024;
const EXACT_TOLERANCE: f64 = 6.0;
const SEARCH_TOLERANCE: f64 = 10.0;

/// Its copies keep to the same rest when the service asks for one.
#[derive(Clone)]
pub struct Source {
    agent: ureq::Agent,
    base: Url,
    pause: Duration,
    backoff: Arc<Mutex<Option<(Instant, Duration)>>>,
}

pub(super) enum Failure {
    Cancelled,
    Busy,
    Unavailable,
}

impl Source {
    pub fn lrclib() -> Self {
        let tls = TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build();
        let config = ureq::Agent::config_builder().tls_config(tls).https_only(true).max_redirects(0)
            .http_status_as_error(false).timeout_connect(Some(Duration::from_secs(5)));
        Self {
            agent: config.build().into(),
            base: Url::parse("https://lrclib.net/api/").unwrap(),
            pause: Duration::from_millis(250),
            backoff: Arc::default(),
        }
    }

    #[cfg(test)]
    pub fn local(port: u16) -> Self {
        let config = ureq::Agent::config_builder().proxy(None).max_redirects(0).http_status_as_error(false);
        Self {
            agent: config.build().into(),
            base: Url::parse(&format!("http://127.0.0.1:{port}/api/")).unwrap(),
            pause: Duration::ZERO,
            backoff: Arc::default(),
        }
    }

    /// The same with a rest of `pause` before each question.
    #[cfg(test)]
    pub fn resting(self, pause: Duration) -> Self {
        Self { pause, ..self }
    }

    /// `at_once` spares the exact song its rest. The search always has one: it is a second question.
    pub(super) fn load(&mut self, song: Signature<'_>, at_once: bool, current: impl Fn() -> bool) -> Result<Lyrics, Failure> {
        let mut exact = self.base.join("get").unwrap();
        exact.query_pairs_mut().append_pair("track_name", song.title).append_pair("artist_name", song.artist);
        if let Some(album) = song.album {
            exact.query_pairs_mut().append_pair("album_name", album);
        }
        if let Some(duration) = song.duration {
            exact.query_pairs_mut().append_pair("duration", &duration.to_string());
        }
        let rest = if at_once { Duration::ZERO } else { self.pause };
        let record = self.get::<Record>(exact, 10, rest, &current)?;
        let answer = record.filter(|record| record.distance(song).is_none_or(|delta| delta <= EXACT_TOLERANCE))
            .map_or(Lyrics::Missing, Record::content);
        if !matches!(answer, Lyrics::Missing | Lyrics::Plain(_)) {
            return Ok(answer);
        }

        let mut search = self.base.join("search").unwrap();
        search.query_pairs_mut().append_pair("track_name", clean_title(song.title)).append_pair("artist_name", song.artist);
        let records = match self.get::<Vec<Record>>(search, 6, self.pause, &current) {
            Ok(records) => records.unwrap_or_default(),
            Err(Failure::Cancelled) => return Err(Failure::Cancelled),
            Err(_) if matches!(answer, Lyrics::Plain(_)) => return Ok(answer),
            Err(error) => return Err(error),
        };
        Ok(best_match(records, song).filter(|found| rank(found) > rank(&answer)).unwrap_or(answer))
    }

    fn get<Data: DeserializeOwned>(
        &mut self,
        url: Url,
        seconds: u64,
        rest: Duration,
        current: &impl Fn() -> bool,
    ) -> Result<Option<Data>, Failure> {
        if self.backoff.lock().unwrap().is_some_and(|(since, delay)| since.elapsed() < delay) {
            return Err(Failure::Busy);
        }
        thread::sleep(rest);
        if !current() {
            return Err(Failure::Cancelled);
        }
        let mut response = self.agent.get(url.as_str())
            .header("User-Agent", NAME)
            .header("Accept", "application/json")
            .config().timeout_global(Some(Duration::from_secs(seconds))).build()
            .call().map_err(|_| Failure::Unavailable)?;
        match response.status().as_u16() {
            429 | 503 => {
                let value = response.headers().get("Retry-After").and_then(|header| header.to_str().ok());
                *self.backoff.lock().unwrap() = Some((Instant::now(), retry_delay(value, Utc::now())));
                Err(Failure::Busy)
            }
            _ if !current() => Err(Failure::Cancelled),
            404 => Ok(None),
            200 => {
                let body = response.body_mut().with_config().limit(MAX_RESPONSE).read_to_vec().map_err(|_| Failure::Unavailable)?;
                serde_json::from_slice(&body).map(Some).map_err(|_| Failure::Unavailable)
            }
            _ => Err(Failure::Unavailable),
        }
    }
}

fn retry_delay(value: Option<&str>, now: DateTime<Utc>) -> Duration {
    let value = value.unwrap_or_default().trim();
    if let Ok(date) = DateTime::parse_from_rfc2822(value) {
        return date.signed_duration_since(now).to_std().unwrap_or_default();
    }
    value.parse::<f64>().ok().and_then(|seconds| Duration::try_from_secs_f64(seconds).ok())
        .unwrap_or(Duration::from_secs(30)).max(Duration::from_secs(1))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    track_name: Option<String>,
    artist_name: Option<String>,
    duration: Option<f64>,
    #[serde(default)]
    instrumental: bool,
    plain_lyrics: Option<String>,
    synced_lyrics: Option<String>,
}

impl Record {
    fn distance(&self, song: Signature<'_>) -> Option<f64> {
        Some((song.duration? - self.duration?).abs())
    }

    fn content(self) -> Lyrics {
        if self.instrumental {
            return Lyrics::Instrumental;
        }
        let lines = lrc::parse(self.synced_lyrics.as_deref().unwrap_or_default());
        if lines.iter().any(|line| !line.text.is_empty()) {
            return Lyrics::Synced(lines);
        }
        let words = lrc::plain(self.plain_lyrics.as_deref().unwrap_or_default());
        if words.is_empty() { Lyrics::Missing } else { Lyrics::Plain(words) }
    }
}

fn rank(content: &Lyrics) -> u8 {
    match content {
        Lyrics::Synced(_) => 3,
        Lyrics::Plain(_) => 2,
        Lyrics::Instrumental => 1,
        _ => 0,
    }
}

fn best_match(records: Vec<Record>, song: Signature<'_>) -> Option<Lyrics> {
    let title = clean_title(song.title).to_lowercase();
    let artist = song.artist.to_lowercase();
    records.into_iter().filter_map(|record| {
        if record.artist_name.as_deref().is_some_and(|name| name.trim().to_lowercase() != artist)
            || record.track_name.as_deref().is_some_and(|name| clean_title(name).to_lowercase() != title)
        {
            return None;
        }
        let delta = record.distance(song).unwrap_or_default();
        (delta <= SEARCH_TOLERANCE).then(|| (record.content(), delta))
    }).max_by(|first, second| rank(&first.0).cmp(&rank(&second.0)).then_with(|| second.1.total_cmp(&first.1)))
        .map(|(content, _)| content)
}

fn clean_title(mut title: &str) -> &str {
    loop {
        let current = title.trim();
        let suffix = current.strip_suffix(')').and_then(|part| part.rsplit_once('('))
            .or_else(|| current.strip_suffix(']').and_then(|part| part.rsplit_once('[')))
            .or_else(|| current.rsplit_once(" - "));
        let Some((base, suffix)) = suffix else { return current };
        let suffix = suffix.trim().to_ascii_lowercase();
        let removable = ["feat. ", "feat ", "ft. ", "ft ", "with ", "remaster", "deluxe", "album version", "single version", "explicit", "clean"];
        if base.trim().is_empty() || !removable.iter().any(|prefix| suffix.starts_with(prefix)) {
            return current;
        }
        title = base;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_after_seconds_http_date_and_default() {
        let now = "2026-12-21T11:00:00Z".parse().unwrap();
        assert_eq!(retry_delay(Some("120"), now), Duration::from_secs(120));
        assert_eq!(retry_delay(Some("Mon, 21 Dec 2026 11:02:30 GMT"), now), Duration::from_secs(150));
        assert_eq!(retry_delay(None, now), Duration::from_secs(30));
        assert_eq!(retry_delay(Some("0"), now), Duration::from_secs(1));
    }

    #[test]
    fn search_prefers_the_closest_sung_recording_without_losing_versions() {
        let song = Signature { title: "Wave (feat. River) - Remastered 2011", artist: "Brook", album: None, duration: Some(200.0) };
        assert_eq!(clean_title(song.title), "Wave");
        let records = serde_json::from_str(r#"[
            {"trackName":"Wave","artistName":"Other","duration":200,"syncedLyrics":"[00:02]Cover"},
            {"trackName":"Wave - Live","artistName":"Brook","duration":200,"syncedLyrics":"[00:02]Live"},
            {"trackName":"Wave","artistName":"Brook","duration":211,"syncedLyrics":"[00:02]Extended"},
            {"trackName":"Wave","artistName":"Brook","duration":202,"syncedLyrics":"[00:02]Closest"},
            {"trackName":"Wave","artistName":"Brook","duration":204,"syncedLyrics":"[00:02]Another"},
            {"trackName":"Wave","artistName":"Brook","duration":200,"plainLyrics":"Untimed"}
        ]"#).unwrap();
        assert!(matches!(best_match(records, song), Some(Lyrics::Synced(lines)) if lines[0].text == "Closest"));
    }
}
