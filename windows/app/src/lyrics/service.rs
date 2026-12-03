use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::Deserialize;

use super::{Content, Failure, Signature, lrc};

const BASE: &str = "https://lrclib.net";
const MAX_RESPONSE: u64 = 2 * 1024 * 1024;
const MAX_PLAIN_BYTES: usize = 32 * 1024;

#[derive(Clone)]
pub(super) struct Client(ureq::Agent);

impl Client {
    pub(super) fn new() -> Self {
        let tls = ureq::tls::TlsConfig::builder()
            .provider(ureq::tls::TlsProvider::NativeTls)
            .root_certs(ureq::tls::RootCerts::PlatformVerifier)
            .build();
        let config = ureq::Agent::config_builder()
            .tls_config(tls)
            .https_only(true)
            .max_redirects(0)
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(8)))
            .build();
        Self(config.into())
    }

    pub(super) fn load(&self, signature: &Signature, cancelled: &AtomicBool) -> Result<Content, Failure> {
        let mut query = vec![("track_name", signature.title.clone()), ("artist_name", signature.artist.clone())];
        if let Some(album) = &signature.album {
            query.push(("album_name", album.clone()));
        }
        if let Some(duration) = signature.duration {
            query.push(("duration", duration.to_string()));
        }
        let exact: Option<Record> = self.get::<Record>("/api/get", &query, cancelled)?;
        let exact = exact.filter(|record| record.duration_matches(signature, false)).map_or(Content::Missing, Record::content);
        if !matches!(exact, Content::Missing) || signature.duration.is_none() {
            return Ok(exact);
        }

        let query = [("track_name", clean_title(&signature.title).to_owned()), ("artist_name", signature.artist.clone())];
        match self.get::<Vec<Record>>("/api/search", &query, cancelled) {
            Ok(Some(records)) => Ok(best_match(records, signature).unwrap_or(exact)),
            Ok(None) => Ok(exact),
            Err(error) => Err(error),
        }
    }

    fn get<T: serde::de::DeserializeOwned>(&self, path: &str, query: &[(&str, String)], cancelled: &AtomicBool) -> Result<Option<T>, Failure> {
        std::thread::sleep(Duration::from_millis(250));
        if cancelled.load(Ordering::Relaxed) {
            return Err(Failure::Cancelled);
        }
        let mut response = self.0.get(format!("{BASE}{path}"))
            .query_pairs(query.iter().map(|(key, value)| (*key, value.as_str())))
            .header("User-Agent", concat!("Tint/", env!("CARGO_PKG_VERSION"), " (https://github.com/dorogant/tint)"))
            .header("Accept", "application/json")
            .call().map_err(|_| Failure::Unavailable)?;
        match response.status().as_u16() {
            404 => Ok(None),
            429 | 503 => {
                let retry = response.headers().get("Retry-After").and_then(|header| header.to_str().ok());
                Err(Failure::Busy(retry_delay(retry)))
            }
            200 => {
                let bytes = response.body_mut().with_config().limit(MAX_RESPONSE).read_to_vec().map_err(|_| Failure::Unavailable)?;
                serde_json::from_slice(&bytes).map(Some).map_err(|_| Failure::Unavailable)
            }
            _ => Err(Failure::Unavailable),
        }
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
    fn duration_matches(&self, signature: &Signature, require_duration: bool) -> bool {
        match (signature.duration, self.duration) {
            (Some(wanted), Some(found)) => found.is_finite() && (f64::from(wanted) - found).abs() <= 6.0,
            _ => !require_duration,
        }
    }

    fn content(self) -> Content {
        if self.instrumental {
            return Content::Instrumental;
        }
        let lines = self.synced_lyrics.as_deref().map_or_else(Vec::new, lrc::parse);
        let plain = self.plain_lyrics.as_deref().unwrap_or_default().trim();
        let plain = &plain[..plain.floor_char_boundary(MAX_PLAIN_BYTES)];
        if lines.iter().any(|line| !line.text.is_empty()) {
            let full = if plain.is_empty() {
                let joined = lines.iter().map(|line| line.text.as_str()).collect::<Vec<_>>().join("\n");
                joined[..joined.floor_char_boundary(MAX_PLAIN_BYTES)].to_owned()
            } else {
                plain.to_owned()
            };
            Content::Synced { lines, full }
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
    let wanted_duration = f64::from(signature.duration?);
    records.into_iter()
        .filter(|record| record.duration_matches(signature, true)
            && same(&record.artist_name, &signature.artist)
            && same(clean_title(&record.track_name), clean_title(&signature.title)))
        .filter_map(|record| {
            let album = signature.album.as_ref().is_some_and(|album| same(&record.album_name, album));
            let distance = (wanted_duration - record.duration?).abs();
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
mod tests {
    use super::*;

    #[test]
    fn uses_timed_text_only_when_there_are_words() {
        let record: Record = serde_json::from_str(r#"{"syncedLyrics":"[00:01]", "plainLyrics":"Untimed", "lyricsfile":"ignored"}"#).unwrap();
        assert!(matches!(record.content(), Content::Plain(text) if text == "Untimed"));
        let record: Record = serde_json::from_str(r#"{"syncedLyrics":"[00:01]Sung\n[00:04]Again"}"#).unwrap();
        assert!(matches!(record.content(), Content::Synced { full, .. } if full == "Sung\nAgain"));
        assert!(matches!(Record { instrumental: true, ..Default::default() }.content(), Content::Instrumental));
    }

    #[test]
    fn fallback_rejects_covers_wrong_titles_and_different_recordings() {
        let signature = Signature { title: "One Song (feat. Guest) - Remastered 2011".into(), artist: "The Band".into(), album: None, duration: Some(200) };
        let record = |track: &str, artist: &str, duration: f64, text: &str| Record {
            track_name: track.into(), artist_name: artist.into(), duration: Some(duration), synced_lyrics: Some(format!("[00:10]{text}")), ..Default::default()
        };
        let records = vec![
            record("One Song", "Other Band", 200.0, "Cover"),
            record("Another Song", "The Band", 200.0, "Wrong title"),
            record("One Song", "The Band", 220.0, "Extended"),
            record("One Song", "The Band", 203.0, "Correct"),
        ];
        assert!(matches!(best_match(records, &signature), Some(Content::Synced { full, .. }) if full == "Correct"));
        assert_eq!(clean_title("One Song - Live"), "One Song - Live");
    }

    #[test]
    fn honors_the_server_backoff() {
        assert_eq!(retry_delay(Some("240")), Duration::from_secs(240));
        assert_eq!(retry_delay(None), Duration::from_secs(60));
    }
}
