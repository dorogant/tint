//! What plays on another of the account's devices: read from Spotify's Web API
//! into the player, and the commands sent back the same way.

use crate::catalog;
use serde::{Deserialize, Deserializer};
use serde_json::value::RawValue;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use tint_ui::app::{Intent, State};
use tint_ui::model::ReleaseKind;
use tint_ui::player::Clock;
use tint_ui::spotify::Left;
use tint_ui::transport::{Command, Playback, Repeat, Transport};
use tint_web::{AlbumRef, ApiError, Client, ConnectDevice, Paging, Track};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use url::Url;

/// What `GET me/player` says is playing, and where.
#[derive(Deserialize)]
pub struct Snapshot {
    device: ConnectDevice,
    is_playing: bool,
    shuffle_state: Option<bool>,
    repeat_state: Option<String>,
    progress_ms: Option<u32>,
    #[serde(default)]
    context: Option<Context>,
    /// None for an episode, an advertisement and anything else that isn't a song.
    #[serde(default, deserialize_with = "song")]
    item: Option<Track>,
}

/// What the song plays from: a playlist, an album, an artist or Liked Songs.
#[derive(Deserialize)]
struct Context {
    uri: String,
}

/// `tint-web` reads a song's optional parts from the JSON text itself, so the
/// item is kept as text and read from that: read out of a `serde_json::Value`
/// it never decodes, and the bar stayed empty while music played.
fn song<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Track>, D::Error> {
    let raw = Option::<Box<RawValue>>::deserialize(deserializer)?;
    Ok(raw.and_then(|raw| serde_json::from_str::<Track>(raw.get()).ok()).filter(Track::is_catalog_track))
}

/// Spotify's position is as old as the request took to come back. A clock that
/// agrees with it this closely is left alone, or the playhead would step back
/// and forth with every look.
const CLOCK_SLACK_MS: f64 = 1500.0;

/// What Spotify says of a command the player can't take as it stands. An account without
/// Premium gets the same status and other words.
const RESTRICTION: &str = "Restriction violated";

impl Snapshot {
    /// The address `picked` plays at, when it is the song that is on. Where that one isn't
    /// offered Spotify plays the same song from another of its addresses, and names that.
    pub fn address_of(&self, picked: &tint_ui::model::Track) -> Option<&str> {
        let song = self.item.as_ref()?;
        let by = (song.artists.first().map(|artist| &artist.name), picked.artists.first().map(|artist| &artist.name));
        let same = song.name == picked.name && by.0 == by.1;
        (song.uri == picked.uri || same).then_some(song.uri.as_str())
    }

    /// The song that is on, or was when it was paused, whichever device that is on.
    pub fn left(&self) -> Option<Left> {
        let track = catalog::track(self.item.as_ref()?);
        let context = self.context.as_ref().map(|context| context.uri.clone());
        Some(Left { track, context, position_ms: f64::from(self.progress_ms.unwrap_or(0)) })
    }

    /// The device is the active one, and is called `id`.
    pub fn is_on(&self, id: &str) -> bool {
        self.device.is_active && self.device.id.as_deref() == Some(id)
    }

    /// The device isn't active any more, and would take commands if it were.
    pub fn is_asleep(&self) -> bool {
        !self.device.is_active && !self.device.is_restricted
    }

    pub fn has_song(&self) -> bool {
        self.item.is_some()
    }

    /// Shows the snapshot on the player. Returns the device commands can be sent to, when
    /// there is one.
    pub fn publish(self, state: &mut State) -> Option<String> {
        let now = state.now;
        let player = &mut state.player;
        let track = self.item.as_ref().map(catalog::track);
        let position_ms = f64::from(self.progress_ms.unwrap_or(0));
        // The same song from its start while the clock stood at its end: it began again.
        let again = player.clock.running && position_ms < 2000.0 && player.duration_ms() > 3500.0 && player.position_ms(now) > player.duration_ms() - 1500.0;
        let fresh = again || track.as_ref().map(|song| &song.uri) != player.track.as_ref().map(|song| &song.uri);
        if fresh {
            player.generation += 1;
            player.lyrics = Default::default();
        }
        player.track = track;
        player.context = self.context.map(|context| context.uri);
        let running = self.is_playing && player.track.is_some();
        if fresh || player.clock.running != running || (player.position_ms(now) - position_ms).abs() > CLOCK_SLACK_MS {
            player.clock = Clock { position_ms, running, at: now };
        }
        let device = self.device;
        let Some(id) = device.id.filter(|id| !id.is_empty() && device.is_active && !device.is_restricted) else {
            // A device that takes no commands: what it plays is shown and nothing can be pressed.
            player.transport.playback = Playback::Unavailable;
            player.volume_available = false;
            return None;
        };
        player.volume_available = device.supports_volume != Some(false) && device.volume_percent.is_some();
        if let Some(percent) = device.volume_percent {
            player.volume = percent.min(100) as f32 / 100.0;
        }
        player.transport = Transport {
            playback: if self.is_playing { Playback::Playing } else { Playback::Paused },
            shuffle: self.shuffle_state,
            repeat: match self.repeat_state.as_deref() {
                Some("track") => Repeat::Track,
                Some("context") => Repeat::Context,
                _ => Repeat::Off,
            },
        };
        Some(id)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Control {
    Play,
    Pause,
    Next,
    Previous,
    Seek(u32),
    Shuffle(bool),
    Repeat(&'static str),
    Volume(u32),
    /// Adds the song at this address to what plays next.
    Queue(String),
}

impl Control {
    pub fn for_intent(state: &State, intent: &Intent) -> Option<Self> {
        let transport = state.player.transport;
        if transport.playback == Playback::Unavailable { return None; }
        Some(match intent {
            Intent::Transport(command) => match command {
                // One that still loads plays in a moment, and can be told not to.
                Command::TogglePlayPause if matches!(transport.playback, Playback::Playing | Playback::Loading) => Self::Pause,
                Command::TogglePlayPause | Command::Resume => Self::Play,
                Command::Next => Self::Next,
                Command::Previous if state.player.position_ms(state.now) > 3000.0 => Self::Seek(0),
                Command::Previous => Self::Previous,
                Command::Shuffle => Self::Shuffle(!transport.shuffle?),
                Command::CycleRepeat => Self::Repeat(match transport.repeat {
                    Repeat::Off => "context",
                    Repeat::Context => "track",
                    Repeat::Track => "off",
                }),
            },
            Intent::Seek { generation, position_ms } if *generation == state.player.generation
                && state.player.duration_ms() > 0.0 && position_ms.is_finite() => {
                Self::Seek(position_ms.clamp(0.0, state.player.duration_ms()) as u32)
            }
            Intent::Volume(level) if state.player.volume_available && level.is_finite() => {
                Self::Volume((level.clamp(0.0, 1.0) * 100.0).round() as u32)
            }
            _ => return None,
        })
    }
}

/// A wait Spotify asks for is sat through when it is this short, in seconds, as `tint-web` does.
const LONGEST_WAIT: f64 = 15.0;

/// Spotify's player endpoints the way this host uses them: one look at what is
/// playing, and the commands a transport sends. `tint-web` has the rest, but for
/// which version of a playlist Spotify has now, and one kind of an artist's releases.
#[derive(Clone)]
pub struct Remote {
    agent: ureq::Agent,
    base: Url,
    /// When Spotify may be asked again after it turned something away. It counts all
    /// requests together, so every copy of this keeps to it.
    retry: Arc<Mutex<Option<Instant>>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Verb {
    Get,
    Put,
    Post,
}

impl Remote {
    pub fn spotify() -> Self {
        let tls = TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build();
        let config = ureq::Agent::config_builder().tls_config(tls).https_only(true).max_redirects(0)
            .max_redirects_will_error(false).http_status_as_error(false).timeout_global(Some(Duration::from_secs(15)));
        Self { agent: config.build().into(), base: Url::parse("https://api.spotify.com/v1/").unwrap(), retry: Arc::default() }
    }

    #[cfg(test)]
    pub fn local(port: u16) -> Self {
        let config = ureq::Agent::config_builder().proxy(None).max_redirects(0).http_status_as_error(false);
        Self { agent: config.build().into(), base: Url::parse(&format!("http://127.0.0.1:{port}/v1/")).unwrap(), retry: Arc::default() }
    }

    fn player(&self) -> Url {
        self.base.join("me/player").unwrap()
    }

    pub fn read(&mut self, client: &Client) -> Result<Option<Snapshot>, ApiError> {
        let bytes = self.request(client, Verb::Get, &self.player())?;
        if bytes.is_empty() { return Ok(None); }
        serde_json::from_slice(&bytes).map(Some).map_err(|_| ApiError::Decode("playback state".into()))
    }

    /// Which version of a playlist Spotify has now. A change to it counts the places
    /// of its songs in the version it names.
    pub fn version(&mut self, client: &Client, playlist: &str) -> Result<String, ApiError> {
        #[derive(Deserialize)]
        struct Version {
            snapshot_id: String,
        }
        let mut url = self.base.join("playlists").unwrap();
        url.path_segments_mut().unwrap().push(playlist);
        url.query_pairs_mut().append_pair("fields", "snapshot_id");
        let bytes = self.request(client, Verb::Get, &url)?;
        serde_json::from_slice::<Version>(&bytes).map(|version| version.snapshot_id).map_err(|_| ApiError::Decode("playlist version".into()))
    }

    /// The same way to Spotify with a wait of its own. The player is told what to do, whatever
    /// was refused to a page.
    pub fn apart(&self) -> Self {
        Self { retry: Arc::default(), ..self.clone() }
    }

    /// How many of an artist's releases Spotify names at once in Development Mode.
    pub const RELEASES: usize = 10;

    /// The releases of one kind that an artist put out, the newest first, from the place `from` on.
    ///
    /// `tint-web` asks for albums and singles together and takes the first thirty. Spotify lists
    /// every album before any single: with thirty albums out, an artist had no singles here at all.
    pub fn releases(&mut self, client: &Client, artist: &str, kind: ReleaseKind, from: usize) -> Result<Paging<AlbumRef>, ApiError> {
        let group = match kind {
            ReleaseKind::Album => "album",
            ReleaseKind::Single => "single",
            ReleaseKind::Compilation => "compilation",
        };
        let mut url = self.base.join("artists").unwrap();
        url.path_segments_mut().unwrap().extend([artist, "albums"]);
        url.query_pairs_mut().append_pair("include_groups", group).append_pair("limit", &Self::RELEASES.to_string()).append_pair("offset", &from.to_string());
        let mut waits = 0;
        let bytes = loop {
            match self.request(client, Verb::Get, &url) {
                Err(ApiError::RateLimited { retry_after }) if waits < 2 && retry_after <= LONGEST_WAIT => {
                    thread::sleep(Duration::from_secs_f64(retry_after));
                    waits += 1;
                }
                answer => break answer?,
            }
        };
        serde_json::from_slice(&bytes).map_err(|_| ApiError::Decode("an artist's releases".into()))
    }

    pub fn control(&mut self, client: &Client, device: &str, action: Control) -> Result<(), ApiError> {
        let (path, query) = match &action {
            Control::Play => ("play", None),
            Control::Pause => ("pause", None),
            Control::Next => ("next", None),
            Control::Previous => ("previous", None),
            Control::Seek(ms) => ("seek", Some(("position_ms", ms.to_string()))),
            Control::Shuffle(on) => ("shuffle", Some(("state", on.to_string()))),
            Control::Repeat(mode) => ("repeat", Some(("state", (*mode).to_owned()))),
            Control::Volume(percent) => ("volume", Some(("volume_percent", percent.to_string()))),
            Control::Queue(uri) => ("queue", Some(("uri", uri.clone()))),
        };
        let mut url = self.player();
        url.path_segments_mut().unwrap().push(path);
        url.query_pairs_mut().append_pair("device_id", device).extend_pairs(query);
        let verb = if matches!(action, Control::Next | Control::Previous | Control::Queue(_)) { Verb::Post } else { Verb::Put };
        match self.request(client, verb, &url) {
            // What is paused can't be paused, and what plays can't be started: it was on the
            // device itself, since the last look. The next one shows it.
            Err(ApiError::Http { status: 403, message }) if matches!(action, Control::Play | Control::Pause) && message.contains(RESTRICTION) => Ok(()),
            answer => answer.map(drop),
        }
    }

    fn request(&mut self, client: &Client, verb: Verb, url: &Url) -> Result<Vec<u8>, ApiError> {
        let due = *self.retry.lock().unwrap();
        if let Some(wait) = due.and_then(|due| due.checked_duration_since(Instant::now())) {
            return Err(ApiError::RateLimited { retry_after: wait.as_secs_f64() });
        }
        let tokens = client.tokens();
        for attempt in 0..2 {
            let token = tokens.access_token()?;
            let bearer = format!("Bearer {token}");
            let mut response = match verb {
                Verb::Get => self.agent.get(url.as_str()).header("Authorization", bearer).call(),
                Verb::Post => self.agent.post(url.as_str()).header("Authorization", bearer).send_empty(),
                Verb::Put => self.agent.put(url.as_str()).header("Authorization", bearer).send_empty(),
            }.map_err(|_| ApiError::Network("playback request failed".into()))?;
            match response.status().as_u16() {
                200..=299 => return response.body_mut().with_config().limit(2 * 1024 * 1024).read_to_vec()
                    .map_err(|_| ApiError::Decode("playback response".into())),
                401 if attempt == 0 => tokens.invalidate(&token),
                401 => return Err(ApiError::NotAuthorized),
                429 => {
                    let seconds = response.headers().get("Retry-After").and_then(|header| header.to_str().ok())
                        .and_then(|text| text.parse::<u64>().ok()).unwrap_or(30).max(1);
                    *self.retry.lock().unwrap() = Instant::now().checked_add(Duration::from_secs(seconds));
                    return Err(ApiError::RateLimited { retry_after: seconds as f64 });
                }
                status => {
                    let message = response.body_mut().with_config().limit(64 * 1024).read_to_string().unwrap_or_default();
                    return Err(ApiError::Http { status, message });
                }
            }
        }
        Err(ApiError::NotAuthorized)
    }
}
