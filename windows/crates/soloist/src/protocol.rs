//! Translates Spotify Soloist's local WebSocket JSON protocol into `CoreEvent`s and
//! encodes control and query commands back to Soloist. A port of
//! Sources/Floe/Core/SoloistProtocol.swift, function for function, with no I/O in it.
//! Reference: https://developer.spotify.com/documentation/soloist/reference/websocket-api

use serde_json::{Map, Value, json};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::event::{Artist, CoreEvent, RepeatMode, TrackInfo};

type Object = Map<String, Value>;

/// What must be remembered between messages: Soloist reports a position only now
/// and then, and a status change says nothing about where the song is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub current_uri: Option<String>,
    pub last_position_ms: f64,
    pub last_timestamp_ms: f64,
    pub last_speed: f64,
    pub is_logged_in: bool,
    /// What Soloist last said about being the active Connect device.
    pub is_active: bool,
    /// A Play pressed while another device had the session: the play to send
    /// once Soloist says it has taken over, until this time (ms since 1970).
    pub play_when_active_until_ms: Option<f64>,
}

/// How long a Play pressed on an inactive device waits for the takeover.
/// Spotify's cloud usually answers within a second; a takeover that arrives
/// much later was probably someone else's doing and shouldn't start the music.
pub const TAKEOVER_WAIT_MS: f64 = 10_000.0;

// MARK: - Command encoding

/// One command for Soloist. `fields` must be a JSON object, or null for none.
pub fn command(name: &str, fields: Value) -> String {
    let mut payload = match fields {
        Value::Object(fields) => fields,
        _ => Object::new(),
    };
    payload.insert("type".into(), "command".into());
    payload.insert("command".into(), name.into());
    Value::Object(payload).to_string()
}

pub fn get_auth_state() -> String {
    command("get_auth_state", Value::Null)
}

pub fn get_state() -> String {
    command("get_state", Value::Null)
}

/// The Mac app asks for 10.
pub fn get_queue(limit: u32) -> String {
    command("get_queue", json!({ "limit": limit }))
}

/// Resumes, or with a URI starts that song or context.
pub fn play(uri: Option<&str>) -> String {
    match uri {
        Some(uri) => command("play", json!({ "uri": uri })),
        None => command("play", Value::Null),
    }
}

pub fn pause() -> String {
    command("pause", Value::Null)
}

pub fn skip_next() -> String {
    command("skip_next", Value::Null)
}

pub fn skip_prev() -> String {
    command("skip_prev", Value::Null)
}

pub fn seek(position_ms: u32) -> String {
    command("seek", json!({ "position_ms": position_ms }))
}

/// Soloist takes a percentage; Tint keeps Spotify's 0…65535.
pub fn set_volume(raw_spotify_volume: u16) -> String {
    command("set_volume", json!({ "volume": percent(raw_spotify_volume) }))
}

pub fn set_shuffle(enabled: bool) -> String {
    command("set_shuffle", json!({ "enabled": enabled }))
}

/// Soloist has two switches where Spotify has one mode. The one being turned off
/// goes first, so the two are never both on.
pub fn set_repeat_commands(mode: RepeatMode) -> Vec<String> {
    let track = |enabled: bool| command("set_repeat_track", json!({ "enabled": enabled }));
    let context = |enabled: bool| command("set_repeat_context", json!({ "enabled": enabled }));
    match mode {
        RepeatMode::Off => vec![track(false), context(false)],
        RepeatMode::Context => vec![track(false), context(true)],
        RepeatMode::Track => vec![context(false), track(true)],
    }
}

pub fn add_to_queue(uri: &str) -> String {
    command("add_to_queue", json!({ "uri": uri }))
}

/// Makes this device the one that plays.
pub fn activate() -> String {
    command("activate", Value::Null)
}

/// What a Play needs while Tint isn't known to hold the session. `activate`
/// only makes Soloist the active device and keeps the paused state it took
/// over, so the first Play after launch used to need a second press. The play
/// goes out when Soloist reports it is active (`Decoded::should_play`).
pub fn take_over(state: &mut State, now_ms: f64) -> String {
    if state.is_active {
        return play(None);
    }
    state.play_when_active_until_ms = Some(now_ms + TAKEOVER_WAIT_MS);
    activate()
}

/// Notes an `is_active` Soloist sent, and whether a Play waits on it.
fn note_active(active: Option<bool>, state: &mut State, result: &mut Decoded, now_ms: f64) {
    let Some(active) = active else { return };
    state.is_active = active;
    if active && let Some(until) = state.play_when_active_until_ms.take() {
        result.should_play = now_ms <= until;
    }
}

/// Whether this computer is the active device, for the interface as well as for ourselves.
fn tell_active(obj: &Object, state: &mut State, result: &mut Decoded, now_ms: f64) {
    let active = boolean(obj, "is_active");
    result.events.extend(active.map(|active| if active { CoreEvent::DeviceActive } else { CoreEvent::DeviceInactive }));
    note_active(active, state, result, now_ms);
}

/// 0…65535 as the whole percentage Soloist's `--initial-volume` and `set_volume` take.
pub fn percent(raw_spotify_volume: u16) -> u8 {
    (f64::from(raw_spotify_volume) / 65535.0 * 100.0).round().clamp(0.0, 100.0) as u8
}

// MARK: - Event decoding

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Decoded {
    pub events: Vec<CoreEvent>,
    /// True when Soloist just transitioned to logged in and Tint should query state and queue.
    pub should_fetch_state: bool,
    /// Soloist has taken over after a Play on an inactive device: send `play`.
    pub should_play: bool,
    pub error_message: Option<String>,
}

/// Milliseconds since 1970, the clock Soloist stamps its positions with.
pub fn now_ms() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |since| since.as_secs_f64() * 1000.0)
}

/// One message from Soloist. Anything that isn't a JSON object with a `type`
/// decodes to nothing.
pub fn decode(json: &[u8], state: &mut State, now_ms: f64) -> Decoded {
    let mut result = Decoded::default();
    let Ok(Value::Object(obj)) = serde_json::from_slice::<Value>(json) else { return result };
    let Some(kind) = string(&obj, "type") else { return result };

    match kind {
        "auth_state" => {
            let logged_in = boolean(&obj, "logged_in").unwrap_or(false);
            let device_name = string(&obj, "device_name").filter(|name| !name.is_empty()).unwrap_or("Tint").to_owned();
            if logged_in {
                if !state.is_logged_in {
                    result.should_fetch_state = true;
                }
                state.is_logged_in = true;
                result.events.push(CoreEvent::Connected { username: device_name });
            } else {
                state.is_logged_in = false;
                result.events.push(CoreEvent::AwaitingPairing { device_name });
            }
            note_active(boolean(&obj, "is_active"), state, &mut result, now_ms);
        }

        "playback_state" => {
            if let Some(track) = object(&obj, "item").and_then(parse_track) {
                state.current_uri = Some(track.uri.clone());
                result.events.push(CoreEvent::Track(track));
            }
            let pos = update_position(object(&obj, "position"), state, now_ms);
            if let Some(event) = string(&obj, "status").and_then(|status| status_event(status, pos, state.current_uri.as_deref())) {
                result.events.push(event);
            }
            if let Some(volume) = number(&obj, "volume") {
                result.events.push(CoreEvent::Volume { volume: spotify_volume(volume) });
            }
            if let Some(options) = object(&obj, "options") {
                result.events.extend(parse_options(options));
            }
            tell_active(&obj, state, &mut result, now_ms);
        }

        "track_changed" => {
            if let Some(track) = object(&obj, "item").and_then(parse_track) {
                state.current_uri = Some(track.uri.clone());
                result.events.push(CoreEvent::Track(track));
            }
        }

        "playback_changed" => {
            let pos = current_position(state, now_ms);
            let status = string(&obj, "status");
            if let Some(event) = status.and_then(|status| status_event(status, pos, state.current_uri.as_deref())) {
                // This message carries no position, so the clock is stopped where
                // it had run to; otherwise a pause would go on counting.
                if status != Some("playing") {
                    state.last_position_ms = pos;
                    state.last_timestamp_ms = now_ms;
                    state.last_speed = 0.0;
                }
                result.events.push(event);
            }
        }

        "position_sync" => {
            let pos = update_position(object(&obj, "position"), state, now_ms);
            result.events.push(CoreEvent::Position { position_ms: pos });
        }

        "volume_changed" => {
            if let Some(volume) = number(&obj, "volume") {
                result.events.push(CoreEvent::Volume { volume: spotify_volume(volume) });
            }
        }

        "options_changed" => {
            if let Some(options) = object(&obj, "options") {
                result.events.extend(parse_options(options));
            }
        }

        "device_changed" => tell_active(&obj, state, &mut result, now_ms),

        "queue_changed" => {
            if let Some(uri) = state.current_uri.as_deref().filter(|uri| !uri.is_empty()) {
                let has_previous = obj.get("previous").and_then(objects).is_some_and(|previous| !previous.is_empty());
                result.events.push(CoreEvent::Navigation { uri: uri.to_owned(), has_previous });
            }
        }

        "error" => {
            result.error_message = Some(string(&obj, "message").unwrap_or("Soloist command failed").to_owned());
        }

        _ => {}
    }
    result
}

// MARK: - Helpers

// These read a field only when it has the asked-for JSON type, as the Swift casts
// do: a number where a string belongs counts as missing.

fn string<'a>(obj: &'a Object, key: &str) -> Option<&'a str> {
    obj.get(key)?.as_str()
}

fn boolean(obj: &Object, key: &str) -> Option<bool> {
    obj.get(key)?.as_bool()
}

fn number(obj: &Object, key: &str) -> Option<f64> {
    obj.get(key)?.as_f64()
}

fn object<'a>(obj: &'a Object, key: &str) -> Option<&'a Object> {
    obj.get(key)?.as_object()
}

/// A list only if every entry is an object. One stray entry makes the Swift cast
/// fail for the whole list, and the next source is tried instead.
fn objects(value: &Value) -> Option<Vec<&Object>> {
    value.as_array()?.iter().map(Value::as_object).collect()
}

fn strings(value: &Value) -> Option<Vec<&str>> {
    value.as_array()?.iter().map(Value::as_str).collect()
}

/// Spotify's 0…65535 for a percentage Soloist reports.
pub fn spotify_volume(percent: f64) -> u16 {
    (percent / 100.0 * 65535.0).round().clamp(0.0, 65535.0) as u16
}

fn current_position(state: &State, now_ms: f64) -> f64 {
    if state.last_speed <= 0.0 || state.last_timestamp_ms <= 0.0 {
        return state.last_position_ms;
    }
    let elapsed = (now_ms - state.last_timestamp_ms).max(0.0);
    (state.last_position_ms + elapsed * state.last_speed).max(0.0)
}

fn update_position(pos_obj: Option<&Object>, state: &mut State, now_ms: f64) -> f64 {
    let Some(pos_obj) = pos_obj else { return current_position(state, now_ms) };
    let pos_ms = number(pos_obj, "position_ms").unwrap_or(state.last_position_ms);
    let ts_ms = number(pos_obj, "timestamp_ms").unwrap_or(now_ms);
    let speed = number(pos_obj, "speed").unwrap_or(0.0);
    state.last_position_ms = pos_ms;
    state.last_timestamp_ms = ts_ms;
    state.last_speed = speed;
    let elapsed = if speed > 0.0 { (now_ms - ts_ms).max(0.0) } else { 0.0 };
    (pos_ms + elapsed * speed).max(0.0)
}

fn status_event(status: &str, position_ms: f64, uri: Option<&str>) -> Option<CoreEvent> {
    match status {
        "playing" => Some(CoreEvent::Playing { position_ms }),
        "paused" => Some(CoreEvent::Paused { position_ms }),
        "buffering" => Some(CoreEvent::Loading { position_ms }),
        "idle" => Some(CoreEvent::Stopped { uri: uri.map(str::to_owned) }),
        _ => None,
    }
}

fn parse_options(options: &Object) -> Vec<CoreEvent> {
    let mut events = Vec::new();
    if let Some(shuffle) = boolean(options, "shuffle") {
        events.push(CoreEvent::Shuffle { shuffle });
    }
    if let Some(repeat_name) = string(options, "repeat") {
        let mode = match repeat_name {
            "context" => RepeatMode::Context,
            "track" => RepeatMode::Track,
            _ => RepeatMode::Off,
        };
        events.push(CoreEvent::RepeatMode { mode });
    }
    events
}

/// A track out of Soloist's entity, whose facts sit in `decorations`. Older and
/// simpler shapes with the facts on the entity itself are read too. `None` without
/// a URI and a name, which is everything a row needs.
pub fn parse_track(entity: &Object) -> Option<TrackInfo> {
    let uri = string(entity, "uri").filter(|uri| !uri.is_empty())?;
    let decorations = object(entity, "decorations");
    let decoration = |key: &str| decorations.and_then(|decorations| object(decorations, key));
    let identity = decoration("identity");
    let name = identity.and_then(|identity| string(identity, "name")).or_else(|| string(entity, "name")).unwrap_or("");
    if name.is_empty() {
        return None;
    }

    let creators = decorations.and_then(|decorations| decorations.get("creators")).and_then(objects).unwrap_or_default();
    let artists = creators
        .into_iter()
        .filter_map(|raw_creator| {
            let creator = object(raw_creator, "entity").unwrap_or(raw_creator);
            let artist_name = object(creator, "decorations")
                .and_then(|decorations| object(decorations, "identity"))
                .and_then(|identity| string(identity, "name"))
                .or_else(|| string(creator, "name"))
                .or_else(|| string(raw_creator, "name"))
                .unwrap_or("");
            if artist_name.is_empty() {
                return None;
            }
            let artist_uri = string(creator, "uri").or_else(|| string(raw_creator, "uri")).filter(|uri| !uri.is_empty());
            Some(Artist { name: artist_name.to_owned(), uri: artist_uri.map(str::to_owned) })
        })
        .collect();

    let parent_obj = decoration("parent");
    let parent = parent_obj.and_then(|parent| object(parent, "entity")).or(parent_obj);
    let album = parent
        .and_then(|parent| object(parent, "decorations"))
        .and_then(|decorations| object(decorations, "identity"))
        .and_then(|identity| string(identity, "name"))
        .or_else(|| parent.and_then(|parent| string(parent, "name")));

    let playback = decoration("playback");
    let duration_ms = playback
        .and_then(|playback| number(playback, "duration_ms"))
        .or_else(|| decorations.and_then(|decorations| number(decorations, "duration_ms")))
        .or_else(|| number(entity, "duration_ms"))
        .unwrap_or(0.0);
    let ratings = playback
        .and_then(|playback| playback.get("content_ratings"))
        .and_then(strings)
        .or_else(|| decorations.and_then(|decorations| decorations.get("content_ratings")).and_then(strings))
        .unwrap_or_default();
    let explicit = ratings.contains(&"explicit");

    let visual = decoration("visual_identity");
    let covers = visual
        .and_then(|visual| visual.get("cover"))
        .and_then(objects)
        .or_else(|| visual.and_then(|visual| visual.get("images")).and_then(objects))
        .unwrap_or_default();

    Some(TrackInfo {
        uri: uri.to_owned(),
        name: name.to_owned(),
        artists,
        album: album.map(str::to_owned),
        duration_ms,
        explicit,
        cover_url: best_cover_url(&covers).map(str::to_owned),
    })
}

fn best_cover_url<'a>(covers: &[&'a Object]) -> Option<&'a str> {
    fn rank(size: Option<&str>) -> u8 {
        match size {
            Some("xlarge") => 4,
            Some("large") => 3,
            Some("default") => 2,
            Some("small") => 1,
            _ => 0,
        }
    }
    // Among equals the first wins, as Swift's `max(by:)` has it; `Iterator::max_by_key`
    // would take the last.
    let mut best: Option<(u8, &str)> = None;
    for cover in covers {
        // Foundation's `URL(string:)` turns down only the empty string.
        let Some(url) = string(cover, "url").filter(|url| !url.is_empty()) else { continue };
        let rank = rank(string(cover, "size"));
        if best.is_none_or(|(best_rank, _)| best_rank < rank) {
            best = Some((rank, url));
        }
    }
    best.map(|(_, url)| url)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode_str(json: &str, state: &mut State, now_ms: f64) -> Decoded {
        decode(json.as_bytes(), state, now_ms)
    }

    fn parsed(command: &str) -> Value {
        serde_json::from_str(command).unwrap()
    }

    const SNAPSHOT: &str = r#"
    {
      "type": "playback_state",
      "status": "playing",
      "item": {
        "uri": "spotify:track:abc",
        "entity_type": "track",
        "decorations": {
          "identity": { "name": "Starlight" },
          "visual_identity": { "cover": [
            { "url": "https://i.scdn.co/small", "size": "small" },
            { "url": "https://i.scdn.co/xlarge", "size": "xlarge" }
          ] },
          "parent": { "entity": { "decorations": { "identity": { "name": "Black Holes" } } } },
          "creators": [ { "uri": "spotify:artist:muse", "decorations": { "identity": { "name": "Muse" } } } ],
          "playback": { "duration_ms": 240000, "content_ratings": ["explicit"] }
        }
      },
      "position": { "position_ms": 10000, "timestamp_ms": 1000000, "speed": 1.0 },
      "volume": 50,
      "is_active": true,
      "options": { "shuffle": true, "repeat": "context" }
    }"#;

    /// The Soloist section of Tests/PlaybackTransportTests.swift, check for check
    /// and with its messages, in its order because each step leans on the state
    /// the one before left.
    #[test]
    fn soloist_websocket_protocol_decoding_and_command_encoding() {
        let mut state = State::default();

        let unauth =
            decode_str(r#"{"type":"auth_state","logged_in":false,"is_active":false,"device_name":"Tint"}"#, &mut state, now_ms());
        assert_eq!(
            unauth.events.first(),
            Some(&CoreEvent::AwaitingPairing { device_name: "Tint".into() }),
            "Unauthenticated auth_state must emit awaitingPairing"
        );
        assert!(!unauth.should_fetch_state);

        let authed =
            decode_str(r#"{"type":"auth_state","logged_in":true,"is_active":true,"device_name":"Tint"}"#, &mut state, now_ms());
        assert_eq!(
            authed.events.first(),
            Some(&CoreEvent::Connected { username: "Tint".into() }),
            "Authenticated auth_state must emit connected and request state"
        );
        assert!(authed.should_fetch_state);

        let snap = decode_str(SNAPSHOT, &mut state, 1000500.0);
        assert!(
            snap.events.iter().any(|event| matches!(event, CoreEvent::Track(t)
                if t.uri == "spotify:track:abc" && t.name == "Starlight" && t.album.as_deref() == Some("Black Holes")
                    && t.artist_line() == "Muse" && t.explicit && t.cover_url.as_deref() == Some("https://i.scdn.co/xlarge"))),
            "Soloist playback_state must decode full track metadata and highest-res cover"
        );
        assert!(
            snap.events.iter().any(|event| matches!(event, CoreEvent::Playing { position_ms } if (position_ms - 10500.0).abs() < 1.0)),
            "Soloist playback_state must interpolate position from timestamp_ms and speed"
        );
        assert!(
            snap.events.contains(&CoreEvent::Shuffle { shuffle: true })
                && snap.events.contains(&CoreEvent::RepeatMode { mode: RepeatMode::Context }),
            "Soloist playback_state must decode shuffle and repeat options"
        );

        let queue_evt = decode_str(r#"{"type":"queue_changed","previous":[{"uid":"1"}],"upcoming":[]}"#, &mut state, now_ms());
        assert_eq!(
            queue_evt.events.first(),
            Some(&CoreEvent::Navigation { uri: "spotify:track:abc".into(), has_previous: true }),
            "Soloist queue_changed must map previous entries to navigation event"
        );

        let repeat_cmds = set_repeat_commands(RepeatMode::Track);
        assert!(
            repeat_cmds.len() == 2 && repeat_cmds[0].contains("set_repeat_context") && repeat_cmds[1].contains("set_repeat_track"),
            "Soloist repeat mode must coordinate set_repeat_context and set_repeat_track"
        );
    }

    // The rest pins what the Swift test leaves to the eye, so a later edit here
    // can't drift from the Mac app unnoticed.

    #[test]
    fn the_snapshot_decodes_to_exactly_these_events_in_this_order() {
        let mut state = State::default();
        let snap = decode_str(SNAPSHOT, &mut state, 1000500.0);
        assert_eq!(
            snap.events,
            vec![
                CoreEvent::Track(TrackInfo {
                    uri: "spotify:track:abc".into(),
                    name: "Starlight".into(),
                    artists: vec![Artist { name: "Muse".into(), uri: Some("spotify:artist:muse".into()) }],
                    album: Some("Black Holes".into()),
                    duration_ms: 240000.0,
                    explicit: true,
                    cover_url: Some("https://i.scdn.co/xlarge".into()),
                }),
                CoreEvent::Playing { position_ms: 10500.0 },
                CoreEvent::Volume { volume: 32768 },
                CoreEvent::Shuffle { shuffle: true },
                CoreEvent::RepeatMode { mode: RepeatMode::Context },
                CoreEvent::DeviceActive,
            ]
        );
        assert!(!snap.should_fetch_state && snap.error_message.is_none());
        assert_eq!(
            state,
            State {
                current_uri: Some("spotify:track:abc".into()),
                last_position_ms: 10000.0,
                last_timestamp_ms: 1000000.0,
                last_speed: 1.0,
                is_logged_in: false,
                is_active: true,
                play_when_active_until_ms: None,
            }
        );
    }

    #[test]
    fn auth_state_asks_for_the_state_once_per_login() {
        let mut state = State::default();
        let logged_in = r#"{"type":"auth_state","logged_in":true}"#;
        let first = decode_str(logged_in, &mut state, 0.0);
        assert!(first.should_fetch_state);
        assert_eq!(first.events, vec![CoreEvent::Connected { username: "Tint".into() }], "a missing name falls back to Tint");
        assert!(!decode_str(logged_in, &mut state, 0.0).should_fetch_state, "already logged in: nothing new to fetch");

        let out = decode_str(r#"{"type":"auth_state","device_name":""}"#, &mut state, 0.0);
        assert_eq!(out.events, vec![CoreEvent::AwaitingPairing { device_name: "Tint".into() }]);
        assert!(!state.is_logged_in);
        assert!(decode_str(logged_in, &mut state, 0.0).should_fetch_state, "a new login fetches again");

        let named = decode_str(r#"{"type":"auth_state","logged_in":true,"device_name":"Kitchen"}"#, &mut state, 0.0);
        assert_eq!(named.events, vec![CoreEvent::Connected { username: "Kitchen".into() }]);
    }

    #[test]
    fn every_status_becomes_its_event() {
        let mut state = State { current_uri: Some("spotify:track:abc".into()), ..State::default() };
        let position = r#""position":{"position_ms":2000,"timestamp_ms":5000,"speed":0}"#;
        let status = |name: &str, state: &mut State| {
            decode_str(&format!(r#"{{"type":"playback_state","status":"{name}",{position}}}"#), state, 9000.0).events
        };
        assert_eq!(status("playing", &mut state), vec![CoreEvent::Playing { position_ms: 2000.0 }]);
        assert_eq!(status("paused", &mut state), vec![CoreEvent::Paused { position_ms: 2000.0 }], "speed 0 doesn't run on");
        assert_eq!(status("buffering", &mut state), vec![CoreEvent::Loading { position_ms: 2000.0 }]);
        assert_eq!(status("idle", &mut state), vec![CoreEvent::Stopped { uri: Some("spotify:track:abc".into()) }]);
        assert_eq!(status("dancing", &mut state), vec![]);

        let mut fresh = State::default();
        assert_eq!(
            decode_str(r#"{"type":"playback_state","status":"idle"}"#, &mut fresh, 0.0).events,
            vec![CoreEvent::Stopped { uri: None }]
        );
    }

    #[test]
    fn playback_state_reports_an_inactive_device_last() {
        let mut state = State::default();
        let events =
            decode_str(r#"{"type":"playback_state","status":"paused","volume":100,"is_active":false}"#, &mut state, 0.0).events;
        assert_eq!(
            events,
            vec![CoreEvent::Paused { position_ms: 0.0 }, CoreEvent::Volume { volume: 65535 }, CoreEvent::DeviceInactive]
        );
    }

    #[test]
    fn track_changed_replaces_the_current_song() {
        let mut state = State::default();
        let changed = decode_str(
            r#"{"type":"track_changed","item":{"uri":"spotify:track:next","name":"Plain"}}"#,
            &mut state,
            0.0,
        );
        assert_eq!(
            changed.events,
            vec![CoreEvent::Track(TrackInfo {
                uri: "spotify:track:next".into(),
                name: "Plain".into(),
                artists: vec![],
                album: None,
                duration_ms: 0.0,
                explicit: false,
                cover_url: None,
            })]
        );
        assert_eq!(state.current_uri.as_deref(), Some("spotify:track:next"));

        let nameless = decode_str(r#"{"type":"track_changed","item":{"uri":"spotify:track:other"}}"#, &mut state, 0.0);
        assert!(nameless.events.is_empty());
        assert_eq!(state.current_uri.as_deref(), Some("spotify:track:next"), "an unreadable item changes nothing");
    }

    #[test]
    fn playback_changed_runs_the_clock_on_and_stops_it_on_a_pause() {
        let mut state = State::default();
        decode_str(
            r#"{"type":"position_sync","position":{"position_ms":1000,"timestamp_ms":50000,"speed":1}}"#,
            &mut state,
            50000.0,
        );

        let playing = decode_str(r#"{"type":"playback_changed","status":"playing"}"#, &mut state, 50250.0);
        assert_eq!(playing.events, vec![CoreEvent::Playing { position_ms: 1250.0 }]);
        assert_eq!((state.last_position_ms, state.last_timestamp_ms, state.last_speed), (1000.0, 50000.0, 1.0));

        let paused = decode_str(r#"{"type":"playback_changed","status":"paused"}"#, &mut state, 50400.0);
        assert_eq!(paused.events, vec![CoreEvent::Paused { position_ms: 1400.0 }]);
        assert_eq!((state.last_position_ms, state.last_timestamp_ms, state.last_speed), (1400.0, 50400.0, 0.0));

        let later = decode_str(r#"{"type":"playback_changed","status":"paused"}"#, &mut state, 99999.0);
        assert_eq!(later.events, vec![CoreEvent::Paused { position_ms: 1400.0 }], "a paused clock stays put");

        let before = state.clone();
        let unknown = decode_str(r#"{"type":"playback_changed","status":"dancing"}"#, &mut state, 123456.0);
        assert!(unknown.events.is_empty());
        assert_eq!(state, before, "an unknown status must not touch the clock");
    }

    #[test]
    fn position_sync_interpolates_and_falls_back() {
        let mut state = State::default();
        let sync = |json: &str, state: &mut State, now: f64| decode_str(json, state, now).events;

        assert_eq!(
            sync(r#"{"type":"position_sync","position":{"position_ms":3000,"timestamp_ms":7000,"speed":2}}"#, &mut state, 7100.0),
            vec![CoreEvent::Position { position_ms: 3200.0 }]
        );
        assert_eq!(
            sync(r#"{"type":"position_sync"}"#, &mut state, 7200.0),
            vec![CoreEvent::Position { position_ms: 3400.0 }],
            "no position object: where the running clock is now"
        );
        assert_eq!(
            sync(r#"{"type":"position_sync","position":{"position_ms":500,"timestamp_ms":9000,"speed":1}}"#, &mut state, 8000.0),
            vec![CoreEvent::Position { position_ms: 500.0 }],
            "a timestamp ahead of this clock doesn't run the position backwards"
        );
        assert_eq!(
            sync(r#"{"type":"position_sync","position":{"speed":1}}"#, &mut state, 8000.0),
            vec![CoreEvent::Position { position_ms: 500.0 }],
            "missing fields keep the last position and take the time as now"
        );
        assert_eq!((state.last_position_ms, state.last_timestamp_ms, state.last_speed), (500.0, 8000.0, 1.0));
        assert_eq!(
            sync(r#"{"type":"position_sync","position":{"position_ms":-40}}"#, &mut state, 8000.0),
            vec![CoreEvent::Position { position_ms: 0.0 }]
        );
    }

    #[test]
    fn volume_options_and_device_changes() {
        let mut state = State::default();
        let events = |json: &str, state: &mut State| decode_str(json, state, 0.0).events;

        assert_eq!(events(r#"{"type":"volume_changed","volume":0}"#, &mut state), vec![CoreEvent::Volume { volume: 0 }]);
        assert_eq!(events(r#"{"type":"volume_changed","volume":33}"#, &mut state), vec![CoreEvent::Volume { volume: 21627 }]);
        assert_eq!(events(r#"{"type":"volume_changed","volume":250}"#, &mut state), vec![CoreEvent::Volume { volume: 65535 }]);
        assert_eq!(events(r#"{"type":"volume_changed","volume":-3}"#, &mut state), vec![CoreEvent::Volume { volume: 0 }]);
        assert_eq!(events(r#"{"type":"volume_changed","volume":"loud"}"#, &mut state), vec![]);

        assert_eq!(
            events(r#"{"type":"options_changed","options":{"shuffle":false,"repeat":"track"}}"#, &mut state),
            vec![CoreEvent::Shuffle { shuffle: false }, CoreEvent::RepeatMode { mode: RepeatMode::Track }]
        );
        assert_eq!(
            events(r#"{"type":"options_changed","options":{"repeat":"none"}}"#, &mut state),
            vec![CoreEvent::RepeatMode { mode: RepeatMode::Off }]
        );
        assert_eq!(events(r#"{"type":"options_changed"}"#, &mut state), vec![]);

        assert_eq!(events(r#"{"type":"device_changed","is_active":false}"#, &mut state), vec![CoreEvent::DeviceInactive]);
        assert_eq!(events(r#"{"type":"device_changed","is_active":true}"#, &mut state), vec![CoreEvent::DeviceActive]);
        assert_eq!(events(r#"{"type":"device_changed"}"#, &mut state), vec![]);
    }

    #[test]
    fn the_first_play_on_an_inactive_device_takes_over_and_then_plays() {
        // `activate` alone kept the paused session it took over, so the play goes
        // out when Soloist says it is active, and only then.
        let mut state = State::default();
        decode_str(r#"{"type":"playback_state","status":"paused","is_active":false}"#, &mut state, 1000.0);
        assert_eq!(take_over(&mut state, 2000.0), activate());
        assert!(!decode_str(r#"{"type":"device_changed","is_active":false}"#, &mut state, 2300.0).should_play);
        assert!(decode_str(r#"{"type":"device_changed","is_active":true}"#, &mut state, 2600.0).should_play);
        assert!(
            !decode_str(r#"{"type":"playback_state","status":"paused","is_active":true}"#, &mut state, 2700.0).should_play,
            "one Play starts the music once"
        );
        assert_eq!(take_over(&mut state, 3000.0), play(None), "on the active device a Play plays at once");

        decode_str(r#"{"type":"device_changed","is_active":false}"#, &mut state, 4000.0);
        take_over(&mut state, 5000.0);
        let late = decode_str(r#"{"type":"device_changed","is_active":true}"#, &mut state, 5000.0 + TAKEOVER_WAIT_MS + 1.0);
        assert!(!late.should_play, "a takeover long after the Play must not start the music");
    }

    #[test]
    fn queue_changed_needs_a_current_song() {
        let mut state = State::default();
        assert!(decode_str(r#"{"type":"queue_changed","previous":[{"uid":"1"}]}"#, &mut state, 0.0).events.is_empty());

        state.current_uri = Some("spotify:track:abc".into());
        let navigation =
            |has_previous: bool| vec![CoreEvent::Navigation { uri: "spotify:track:abc".into(), has_previous }];
        assert_eq!(decode_str(r#"{"type":"queue_changed","previous":[]}"#, &mut state, 0.0).events, navigation(false));
        assert_eq!(decode_str(r#"{"type":"queue_changed"}"#, &mut state, 0.0).events, navigation(false));
        assert_eq!(
            decode_str(r#"{"type":"queue_changed","previous":[{"uid":"1"},"stray"]}"#, &mut state, 0.0).events,
            navigation(false),
            "a list that isn't all objects reads as no list"
        );
    }

    #[test]
    fn errors_and_noise() {
        let mut state = State::default();
        let failed = decode_str(r#"{"type":"error","message":"no such device"}"#, &mut state, 0.0);
        assert_eq!(failed.error_message.as_deref(), Some("no such device"));
        assert!(failed.events.is_empty());
        assert_eq!(
            decode_str(r#"{"type":"error"}"#, &mut state, 0.0).error_message.as_deref(),
            Some("Soloist command failed")
        );

        for noise in [r#"{"type":"something_new","x":1}"#, r#"{"no_type":true}"#, r#"{"type":7}"#, "[1,2]", "not json", ""] {
            assert_eq!(decode_str(noise, &mut state, 0.0), Decoded::default(), "{noise}");
        }
        assert_eq!(state, State::default());
    }

    fn track(item: &str) -> Option<TrackInfo> {
        parse_track(serde_json::from_str::<Value>(item).unwrap().as_object().unwrap())
    }

    #[test]
    fn parse_track_takes_each_fact_from_the_first_place_that_has_it() {
        assert_eq!(track(r#"{"name":"No URI"}"#), None);
        assert_eq!(track(r#"{"uri":"","name":"Empty URI"}"#), None);
        assert_eq!(
            track(r#"{"uri":"spotify:track:a","name":"Outer","decorations":{"identity":{"name":""}}}"#),
            None,
            "an empty decorated name is the answer, not a reason to look further"
        );

        let flat = track(
            r#"{
              "uri": "spotify:track:a", "name": "Flat", "duration_ms": 1000,
              "decorations": {
                "duration_ms": 2000,
                "content_ratings": ["explicit"],
                "parent": { "name": "Flat album" },
                "creators": [
                  { "name": "Bare" },
                  { "uri": "spotify:artist:raw", "name": "Raw", "entity": { "uri": "", "name": "Inner" } },
                  { "entity": { "uri": "spotify:artist:inner", "decorations": { "identity": { "name": "Decorated" } } }, "name": "Raw" },
                  { "uri": "spotify:artist:nameless" }
                ],
                "visual_identity": { "images": [
                  { "url": "https://i.scdn.co/unsized" },
                  { "url": "https://i.scdn.co/default-1", "size": "default" },
                  { "url": "", "size": "xlarge" },
                  { "url": "https://i.scdn.co/default-2", "size": "default" }
                ] }
              }
            }"#,
        )
        .unwrap();
        assert_eq!(flat.name, "Flat");
        assert_eq!(flat.album.as_deref(), Some("Flat album"));
        assert_eq!(flat.duration_ms, 2000.0, "decorations come before the entity");
        assert!(flat.explicit);
        assert_eq!(
            flat.artists,
            vec![
                Artist { name: "Bare".into(), uri: None },
                Artist { name: "Inner".into(), uri: None },
                Artist { name: "Decorated".into(), uri: Some("spotify:artist:inner".into()) },
            ],
            "an empty inner URI is no URI; a creator without a name is left out"
        );
        assert_eq!(flat.cover_url.as_deref(), Some("https://i.scdn.co/default-1"), "the first of equal sizes; no empty URL");

        let layered = track(
            r#"{
              "uri": "spotify:track:b",
              "decorations": {
                "identity": { "name": "Layered" },
                "playback": { "duration_ms": 3000, "content_ratings": ["clean"] },
                "content_ratings": ["explicit"],
                "duration_ms": 9,
                "creators": [ { "name": "Kept" }, "stray" ],
                "visual_identity": { "cover": [], "images": [ { "url": "https://i.scdn.co/ignored" } ] }
              }
            }"#,
        )
        .unwrap();
        assert_eq!(layered.duration_ms, 3000.0);
        assert!(!layered.explicit, "playback's ratings come before the decorations'");
        assert!(layered.artists.is_empty(), "a creators list that isn't all objects reads as none");
        assert_eq!(layered.cover_url, None, "an empty cover list is still the cover list");
        assert_eq!(layered.album, None);
    }

    #[test]
    fn commands_are_encoded_as_soloist_expects() {
        assert_eq!(parsed(&get_auth_state()), json!({"type": "command", "command": "get_auth_state"}));
        assert_eq!(parsed(&get_state()), json!({"type": "command", "command": "get_state"}));
        assert_eq!(parsed(&get_queue(10)), json!({"type": "command", "command": "get_queue", "limit": 10}));
        assert_eq!(parsed(&play(None)), json!({"type": "command", "command": "play"}));
        assert_eq!(
            parsed(&play(Some("spotify:track:abc"))),
            json!({"type": "command", "command": "play", "uri": "spotify:track:abc"})
        );
        assert_eq!(parsed(&pause()), json!({"type": "command", "command": "pause"}));
        assert_eq!(parsed(&skip_next()), json!({"type": "command", "command": "skip_next"}));
        assert_eq!(parsed(&skip_prev()), json!({"type": "command", "command": "skip_prev"}));
        assert_eq!(parsed(&seek(4_000_000_000)), json!({"type": "command", "command": "seek", "position_ms": 4_000_000_000u32}));
        assert_eq!(parsed(&set_shuffle(true)), json!({"type": "command", "command": "set_shuffle", "enabled": true}));
        assert_eq!(
            parsed(&add_to_queue("spotify:track:abc")),
            json!({"type": "command", "command": "add_to_queue", "uri": "spotify:track:abc"})
        );
        assert_eq!(parsed(&activate()), json!({"type": "command", "command": "activate"}));
        assert_eq!(
            parsed(&command("play", json!({"type": "mine", "command": "mine"}))),
            json!({"type": "command", "command": "play"}),
            "a field can't replace the envelope"
        );
    }

    #[test]
    fn volume_is_sent_as_a_whole_percentage() {
        let sent = |raw: u16| parsed(&set_volume(raw))["volume"].clone();
        assert_eq!(parsed(&set_volume(0)), json!({"type": "command", "command": "set_volume", "volume": 0}));
        assert_eq!(sent(65535), json!(100));
        assert_eq!(sent(32768), json!(50));
        assert_eq!(sent(327), json!(0));
        assert_eq!(sent(328), json!(1));
        assert_eq!(percent(21627), 33, "and back to the percentage Soloist reported");
    }

    #[test]
    fn repeat_turns_one_switch_off_before_the_other_on() {
        let order = |mode: RepeatMode| -> Vec<(String, bool)> {
            set_repeat_commands(mode)
                .iter()
                .map(|command| {
                    let command = parsed(command);
                    (command["command"].as_str().unwrap().to_owned(), command["enabled"].as_bool().unwrap())
                })
                .collect()
        };
        let named = |pairs: [(&str, bool); 2]| pairs.map(|(name, enabled)| (name.to_owned(), enabled)).to_vec();
        assert_eq!(order(RepeatMode::Off), named([("set_repeat_track", false), ("set_repeat_context", false)]));
        assert_eq!(order(RepeatMode::Context), named([("set_repeat_track", false), ("set_repeat_context", true)]));
        assert_eq!(order(RepeatMode::Track), named([("set_repeat_context", false), ("set_repeat_track", true)]));
    }
}
