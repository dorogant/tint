//! What plays on another of the account's devices: read from Spotify's Web API
//! into the player, and the commands sent back the same way.

use crate::catalog;
use base64::prelude::{BASE64_STANDARD, Engine};
use serde::{Deserialize, Deserializer};
use serde_json::value::RawValue;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tint_ui::app::{Intent, State};
use tint_ui::player::Clock;
use tint_ui::spotify::Left;
use tint_ui::transport::{Command, Playback, Repeat, Transport};
use tint_web::{ApiError, Client, ConnectDevice, PlaybackStart, Track, Wait};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use url::Url;

/// How many changes a playlist had seen when it had this version, which begins with that number. None for a version that
/// isn't written the way Spotify writes them, as seen on 2026-12-28.
pub fn changes(version: &str) -> Option<u32> {
    let bytes: [u8; 24] = BASE64_STANDARD.decode(version).ok()?.try_into().ok()?;
    bytes.first_chunk().map(|changes| u32::from_be_bytes(*changes))
}

/// What `GET me/player` says is playing, and where.
#[derive(Deserialize)]
pub struct Snapshot {
    device: ConnectDevice,
    is_playing: bool,
    shuffle_state: Option<bool>,
    repeat_state: Option<String>,
    progress_ms: Option<u32>,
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

    /// The address of the song that is on.
    pub fn song(&self) -> Option<&str> {
        self.item.as_ref().map(|song| song.uri.as_str())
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
        player.plays_in(self.context.as_ref().map(|context| context.uri.as_str()));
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

/// Spotify's player endpoints the way this host uses them: one look at what is
/// playing, and the commands a transport sends. `tint-web` has the rest, but for
/// which version of a playlist Spotify has now.
#[derive(Clone)]
pub struct Remote {
    agent: ureq::Agent,
    base: Url,
    /// When Spotify may be asked again after it turned something away. Every copy of this
    /// keeps to it, and only one made by `apart` has a wait of its own.
    retry: Arc<Mutex<Option<Wait>>>,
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
            .max_redirects_will_error(false).http_status_as_error(false).timeout_global(Some(Duration::from_secs(15)))
            // Nothing says that the answers may come packed: they are tiny, most of them are empty, and an
            // empty one that is marked as packed counts as broken.
            .accept_encoding("");
        Self { agent: config.build().into(), base: Url::parse("https://api.spotify.com/v1/").unwrap(), retry: Arc::default() }
    }

    #[cfg(test)]
    pub fn local(port: u16) -> Self {
        let config = ureq::Agent::config_builder().proxy(None).max_redirects(0).http_status_as_error(false)
            .accept_encoding("");
        Self { agent: config.build().into(), base: Url::parse(&format!("http://127.0.0.1:{port}/v1/")).unwrap(), retry: Arc::default() }
    }

    /// Another one with a wait of its own, as each of `connect`'s `Clients` has. Spotify can refuse
    /// to say anything of a playlist for hours and still tell what plays and take commands: with
    /// one wait for all of it, opening a playlist left the other device out of reach for as long.
    pub fn apart(&self) -> Self {
        Self { retry: Arc::default(), ..self.clone() }
    }

    fn player(&self) -> Url {
        self.base.join("me/player").unwrap()
    }

    pub fn read(&mut self, client: &Client) -> Result<Option<Snapshot>, ApiError> {
        let bytes = self.request(client, Verb::Get, &self.player(), None)?;
        if bytes.is_empty() { return Ok(None); }
        serde_json::from_slice(&bytes).map(Some).map_err(|_| ApiError::Decode("playback state".into()))
    }

    /// Which version of a playlist Spotify has now, where `known` is the last that was heard of. After a change Spotify goes
    /// on naming the one from before for up to minutes, though the songs are right at once: an older one is no news.
    pub fn version(&mut self, client: &Client, playlist: &str, known: Option<&str>) -> Result<String, ApiError> {
        #[derive(Deserialize)]
        struct Version {
            snapshot_id: String,
        }
        let mut url = self.base.join("playlists").unwrap();
        url.path_segments_mut().unwrap().push(playlist);
        url.query_pairs_mut().append_pair("fields", "snapshot_id");
        let bytes = self.request(client, Verb::Get, &url, None)?;
        let Version { snapshot_id: named } = serde_json::from_slice(&bytes).map_err(|_| ApiError::Decode("playlist version".into()))?;
        let older = |known: &&str| changes(&named).zip(changes(known)).is_some_and(|(named, known)| named < known);
        Ok(known.filter(older).map(str::to_owned).unwrap_or(named))
    }

    /// Starts something on the device that is active now, whichever that is by now. Spotify
    /// answers 404 when none is.
    pub fn start(&mut self, client: &Client, playback: &PlaybackStart) -> Result<(), ApiError> {
        let body = serde_json::to_vec(playback).map_err(|error| ApiError::Decode(error.to_string()))?;
        let mut url = self.player();
        url.path_segments_mut().unwrap().push("play");
        self.request(client, Verb::Put, &url, Some(&body)).map(drop)
    }

    /// Sends a command to `device`, or to the active one where none is named.
    pub fn control(&mut self, client: &Client, device: Option<&str>, action: Control) -> Result<(), ApiError> {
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
        url.query_pairs_mut().extend_pairs(device.map(|device| ("device_id", device))).extend_pairs(query);
        let verb = if matches!(action, Control::Next | Control::Previous | Control::Queue(_)) { Verb::Post } else { Verb::Put };
        match self.request(client, verb, &url, None) {
            // What is paused can't be paused, and what plays can't be started: it was on the
            // device itself, since the last look. The next one shows it.
            Err(ApiError::Http { status: 403, message }) if matches!(action, Control::Play | Control::Pause) && message.contains(RESTRICTION) => Ok(()),
            answer => answer.map(drop),
        }
    }

    fn request(&mut self, client: &Client, verb: Verb, url: &Url, body: Option<&[u8]>) -> Result<Vec<u8>, ApiError> {
        if let Some(left) = self.retry.lock().unwrap().and_then(|wait| wait.left()) {
            return Err(ApiError::RateLimited { retry_after: left.as_secs_f64() });
        }
        let tokens = client.tokens();
        for attempt in 0..2 {
            let token = tokens.access_token()?;
            let bearer = format!("Bearer {token}");
            let mut response = match (verb, body) {
                (Verb::Get, _) => self.agent.get(url.as_str()).header("Authorization", bearer).call(),
                (Verb::Post, _) => self.agent.post(url.as_str()).header("Authorization", bearer).send_empty(),
                (Verb::Put, None) => self.agent.put(url.as_str()).header("Authorization", bearer).send_empty(),
                (Verb::Put, Some(body)) => self.agent.put(url.as_str()).header("Authorization", bearer).content_type("application/json").send(body),
            }.map_err(|_| ApiError::Network("playback request failed".into()))?;
            match response.status().as_u16() {
                200..=299 => return response.body_mut().with_config().limit(2 * 1024 * 1024).read_to_vec()
                    .map_err(|_| ApiError::Decode("playback response".into())),
                401 if attempt == 0 => tokens.invalidate(&token),
                401 => return Err(ApiError::NotAuthorized),
                429 => {
                    let seconds = response.headers().get("Retry-After").and_then(|header| header.to_str().ok())
                        .and_then(|text| text.parse::<u64>().ok()).unwrap_or(30).max(1);
                    *self.retry.lock().unwrap() = Some(Wait::new(Duration::from_secs(seconds)));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_asks_for_no_packed_answer() {
        let packing = crate::tests::packing_of(|address| {
            // The agent the app uses, let through to a server on this machine.
            Remote::spotify().agent.put(address).config().https_only(false).proxy(None).build().send_empty().unwrap();
        });
        assert_eq!(packing, None);
    }
}
