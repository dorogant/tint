//! ReccoBeats (https://reccobeats.com): recommendations and audio features by
//! Spotify track ID, free and without a key. Spotify's own versions of both are
//! closed to Development Mode apps. Only track IDs are ever sent.
//!
//! Measured on the Mac on 2026-11-27 with public chart songs:
//! - Asked for 100, it answers with 83–92 distinct songs, never the seeds, and a
//!   different set each time (two identical requests shared 18 of 88).
//! - `valence` and `energy` change nothing that can be measured. They are still
//!   sent, in case that changes.
//! - The seeds decide everything. One quiet piano piece as the seed gave 78 of 92
//!   songs with energy under 0.45; three pop songs gave none. So a mix reaches a
//!   mood by choosing seeds that already have it (`Seeds`) and ranking what
//!   comes back.
//! - Audio features take at most 40 IDs a request (41 answers 400).

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use serde::Deserialize;
use serde_json::value::RawValue;

use crate::song::{Features, Song, is_track_id, track_id};

pub const SEED_LIMIT: usize = 5;
pub const SIZE_LIMIT: usize = 100;
pub const FEATURE_BATCH: usize = 40;
const BASE: &str = "https://api.reccobeats.com/v1";

/// Why ReccoBeats gave no answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// Status 4002: none of the seeds is in their catalogue.
    UnknownSeeds,
    /// Status 4004 and other 4xx: the request itself was wrong.
    Rejected(String),
    /// 429: too many requests for now.
    Busy,
    Server(u16),
    /// A 200 whose body isn't what the endpoint answers.
    Unreadable,
    /// No answer at all: no network, a timeout.
    Unreachable(String),
}

/// Where a mix's suggestions come from. ReccoBeats in the app, a stub in the tests.
/// Called from the mix's own thread, never the interface's.
pub trait Catalog: Send + Sync {
    /// Songs near `seeds` (one to five Spotify track IDs), at most a hundred.
    fn recommendations(&self, seeds: &[String], valence: Option<f64>, energy: Option<f64>) -> Result<Vec<Song>, Failure>;
    /// Features by track ID. Songs the service doesn't know are missing from the answer.
    fn features(&self, ids: &[String]) -> Result<HashMap<String, Features>, Failure>;
}

/// The one edge that touches the network: an address in, the body and the HTTP status out.
pub trait Transport: Send + Sync {
    fn get(&self, url: &str) -> Result<(Vec<u8>, u16), String>;
}

pub struct ReccoBeats<T: Transport = Https> {
    transport: T,
}

impl ReccoBeats<Https> {
    pub fn new() -> ReccoBeats<Https> {
        ReccoBeats { transport: Https::new() }
    }
}

impl Default for ReccoBeats<Https> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Transport> ReccoBeats<T> {
    pub fn with(transport: T) -> ReccoBeats<T> {
        ReccoBeats { transport }
    }

    pub fn transport(&self) -> &T {
        &self.transport
    }

    fn answer(&self, url: &str) -> Result<Vec<u8>, Failure> {
        let (body, status) = self.transport.get(url).map_err(Failure::Unreachable)?;
        if (200..300).contains(&status) { Ok(body) } else { Err(failure(status, &body)) }
    }
}

impl<T: Transport> Catalog for ReccoBeats<T> {
    fn recommendations(&self, seeds: &[String], valence: Option<f64>, energy: Option<f64>) -> Result<Vec<Song>, Failure> {
        let url = recommendation_url(seeds, SIZE_LIMIT, valence, energy).ok_or(Failure::UnknownSeeds)?;
        songs(&self.answer(&url)?)
    }

    fn features(&self, ids: &[String]) -> Result<HashMap<String, Features>, Failure> {
        let mut result = HashMap::new();
        for url in feature_urls(ids) {
            result.extend(features(&self.answer(&url)?)?);
        }
        Ok(result)
    }
}

/// ReccoBeats over HTTPS with the system's TLS, as tint-web reaches Spotify.
/// Nothing kept between requests but the connection: no cookies.
pub struct Https {
    agent: ureq::Agent,
}

impl Https {
    pub fn new() -> Https {
        use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
        let tls = TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build();
        let config = ureq::Agent::config_builder()
            .tls_config(tls)
            .https_only(true)
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(20)))
            .build();
        Https { agent: config.into() }
    }
}

impl Default for Https {
    fn default() -> Self {
        Self::new()
    }
}

impl Transport for Https {
    fn get(&self, url: &str) -> Result<(Vec<u8>, u16), String> {
        let mut response = self.agent.get(url).header("Accept", "application/json").call().map_err(|error| describe(&error))?;
        let status = response.status().as_u16();
        let body = response.body_mut().with_config().limit(4 * 1024 * 1024).read_to_vec().map_err(|error| describe(&error))?;
        Ok((body, status))
    }
}

/// Why a request got no answer, in words that hold no address (the address
/// holds the listener's songs).
fn describe(error: &ureq::Error) -> String {
    match error {
        ureq::Error::Timeout(_) => "timed out".into(),
        ureq::Error::HostNotFound => "host not found".into(),
        ureq::Error::ConnectionFailed => "connection failed".into(),
        ureq::Error::Io(error) => error.kind().to_string(),
        ureq::Error::BodyExceedsLimit(_) => "the answer was too large".into(),
        ureq::Error::Tls(_) => "secure connection failed".into(),
        _ => "request failed".into(),
    }
}

// Requests

/// `None` when no seed is a Spotify track ID. More than five seeds are cut to the first five.
pub fn recommendation_url(seeds: &[String], size: usize, valence: Option<f64>, energy: Option<f64>) -> Option<String> {
    let ids: Vec<&str> = distinct(seeds).into_iter().take(SEED_LIMIT).collect();
    if ids.is_empty() {
        return None;
    }
    let mut url = format!("{BASE}/track/recommendation?size={}&seeds={}", size.clamp(1, SIZE_LIMIT), ids.join(","));
    if let Some(valence) = valence {
        url += &format!("&valence={}", number(valence));
    }
    if let Some(energy) = energy {
        url += &format!("&energy={}", number(energy));
    }
    Some(url)
}

/// One request per forty IDs, in order; none for no IDs.
pub fn feature_urls(ids: &[String]) -> Vec<String> {
    distinct(ids).chunks(FEATURE_BATCH).map(|chunk| format!("{BASE}/audio-features?ids={}", chunk.join(","))).collect()
}

fn distinct(ids: &[String]) -> Vec<&str> {
    let mut seen = HashSet::new();
    ids.iter().map(String::as_str).filter(|id| is_track_id(id) && seen.insert(*id)).collect()
}

fn number(value: f64) -> String {
    format!("{:.2}", value.clamp(0.0, 1.0))
}

// Answers

/// A list whose entries are read one at a time: one odd song mustn't cost the
/// other ninety-nine.
#[derive(Deserialize)]
struct Body<'a> {
    #[serde(borrow)]
    content: Vec<&'a RawValue>,
}

/// The songs of a recommendation answer, in its order, each once. Entries
/// without a Spotify link are skipped.
pub fn songs(data: &[u8]) -> Result<Vec<Song>, Failure> {
    #[derive(Deserialize)]
    struct Artist {
        name: Option<String>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Item {
        track_title: Option<String>,
        artists: Option<Vec<Artist>>,
        duration_ms: Option<i64>,
        href: String,
    }
    let body: Body = serde_json::from_slice(data).map_err(|_| Failure::Unreadable)?;
    let mut seen = HashSet::new();
    Ok(body
        .content
        .iter()
        .filter_map(|raw| {
            let item: Item = serde_json::from_str(raw.get()).ok()?;
            let id = track_id(&item.href)?.to_owned();
            seen.insert(id.clone()).then(|| Song {
                id,
                title: item.track_title.unwrap_or_default(),
                artists: item.artists.unwrap_or_default().into_iter().filter_map(|artist| artist.name).collect(),
                duration_ms: item.duration_ms.unwrap_or(0).max(0),
            })
        })
        .collect())
}

pub fn features(data: &[u8]) -> Result<HashMap<String, Features>, Failure> {
    #[derive(Deserialize)]
    struct Item {
        href: String,
        valence: f64,
        energy: f64,
        speechiness: Option<f64>,
    }
    let body: Body = serde_json::from_slice(data).map_err(|_| Failure::Unreadable)?;
    let mut result = HashMap::new();
    for raw in body.content {
        let Ok(item) = serde_json::from_str::<Item>(raw.get()) else { continue };
        let Some(id) = track_id(&item.href) else { continue };
        result.insert(
            id.to_owned(),
            Features {
                valence: item.valence.clamp(0.0, 1.0),
                energy: item.energy.clamp(0.0, 1.0),
                speechiness: item.speechiness.unwrap_or(0.0).clamp(0.0, 1.0),
            },
        );
    }
    Ok(result)
}

/// What an answer that isn't 2xx means. Their own `status` in the body tells
/// seeds they don't know (4002) from a malformed request (4004).
pub fn failure(status: u16, body: &[u8]) -> Failure {
    #[derive(Deserialize)]
    struct Detail {
        path: Option<String>,
        message: Option<String>,
    }
    #[derive(Deserialize)]
    struct Answer {
        status: Option<i64>,
        error: Option<String>,
        errors: Option<Vec<Detail>>,
    }
    let decoded: Option<Answer> = serde_json::from_slice(body).ok();
    if decoded.as_ref().and_then(|answer| answer.status) == Some(4002) {
        return Failure::UnknownSeeds;
    }
    if status == 429 {
        return Failure::Busy;
    }
    if (400..500).contains(&status) {
        let detail = decoded.as_ref().and_then(|answer| answer.errors.as_ref()).map(|errors| {
            errors
                .iter()
                .map(|detail| [detail.path.as_deref(), detail.message.as_deref()].into_iter().flatten().collect::<Vec<_>>().join(": "))
                .collect::<Vec<_>>()
                .join("; ")
        });
        let detail = detail.filter(|text| !text.is_empty()).or_else(|| decoded.and_then(|answer| answer.error));
        return Failure::Rejected(detail.unwrap_or_else(|| format!("HTTP {status}")));
    }
    Failure::Server(status)
}
