//! The playback state machine: `PlayerModel` of the Mac app
//! (Sources/Floe/Playback/PlayerModel.swift), with the same names and the same
//! order of statements wherever the two can be read side by side.
//!
//! Three things differ in kind. Time comes in as an argument, so nothing here
//! reads a clock. What the Mac does in a sleeping task happens in `tick`, at the
//! time `next_deadline` names. And every call says what it changed.

use std::time::{Duration, Instant};

use tint_soloist::{CoreEvent, PlayRequest, RepeatMode, TrackInfo};

use crate::carried::Carried;
use crate::changes::Changes;
use crate::engine::Engine;
use crate::state::{Navigation, PlayerError, PlayerState, Session};

/// The volume of a first run, as on the Mac.
pub const DEFAULT_VOLUME: f64 = 0.7;

/// Previous restarts the song from here on, and goes back before it.
const RESTART_FROM_MS: f64 = 3000.0;

/// How long after a Previous a stop of the same song is taken for its doing.
const PREVIOUS_RESTART_WINDOW: Duration = Duration::from_secs(2);

/// How much of a song is left when the next one of a list gone through here is
/// queued. Soloist gives nothing back that is queued: a song that is there when
/// something else is started comes up in the middle of that.
const QUEUED_BEFORE_MS: f64 = 20_000.0;

/// Soloist stops at an empty history. Recover only the just-issued local
/// Previous for this exact track, without restarting after a Connect takeover.
struct PreviousRestart {
    uri: String,
    request: PlayRequest,
    date: Instant,
}

/// Volumes sent to the engine whose echo hasn't come back. The engine reports
/// local changes too; a late echo of an earlier drag step must not pull the
/// slider back, nor redraw it a second time per step. A volume the engine
/// already had doesn't come back at all and isn't waited for: left here, it
/// would swallow the same volume set on another device later. The engine may
/// skip echoes too, so only a few are kept, the oldest giving way. A fixed
/// array: a drag sets the volume many times a second.
struct SentVolumes {
    values: [u16; SentVolumes::KEPT],
    count: usize,
    /// What the engine said last.
    heard: Option<u16>,
    /// Something else was reported since the last one was sent: the slider isn't at that one any more.
    astray: bool,
}

impl SentVolumes {
    const KEPT: usize = 8;

    const fn new() -> SentVolumes {
        SentVolumes { values: [0; SentVolumes::KEPT], count: 0, heard: None, astray: false }
    }

    fn push(&mut self, volume: u16) {
        self.astray = false;
        if self.values[..self.count].last().copied().or(self.heard) == Some(volume) {
            return;
        }
        if self.count == SentVolumes::KEPT {
            self.values.copy_within(1.., 0);
            self.count -= 1;
        }
        self.values[self.count] = volume;
        self.count += 1;
    }

    /// Whether the slider goes to `volume`, which the engine reports. Not to one that
    /// was sent: that one and those sent before it are done with, their echoes skipped
    /// or already heard. Unless a report from before the last was taken in has moved
    /// the slider since: the last one's echo then puts it back.
    fn moves_to(&mut self, volume: u16) -> bool {
        self.heard = Some(volume);
        let Some(echo) = self.values[..self.count].iter().position(|&sent| sent == volume) else {
            self.astray = true;
            return true;
        };
        self.values.copy_within(echo + 1..self.count, 0);
        self.count -= echo + 1;
        self.count == 0 && self.astray
    }
}

/// App-wide playback: owns the `PlayerState`, takes the engine's events and the
/// listener's requests, and sends commands to the engine.
///
/// It keeps the Soloist API key in memory, to start Soloist again after a drop.
/// Saving the key, the volume and anything else across launches is the app's.
pub struct Player<E: Engine> {
    engine: E,
    state: PlayerState,
    /// What the call in progress has changed so far.
    changes: Changes,
    api_key: Option<String>,
    /// What was playing when the session went, to start again when it is back.
    pending_playback: Option<PlayRequest>,
    last_request: Option<PlayRequest>,
    previous_restart: Option<PreviousRestart>,
    /// The list that plays, where Spotify wouldn't start it.
    carried: Option<Carried>,
    /// When to start the engine again after a dropped session.
    reconnect_at: Option<Instant>,
    reconnect_attempt: u32,
    /// False once another device took over, so Play transfers playback back.
    is_active_device: bool,
    sent_volumes: SentVolumes,
    /// How loud this computer is, where the app says so (`keep_volume`).
    own_volume: Option<f64>,
}

impl<E: Engine> Player<E> {
    /// `volume` is the saved slider position, 0…1 (`DEFAULT_VOLUME` on a first run).
    pub fn new(engine: E, volume: f64, now: Instant) -> Player<E> {
        Player {
            engine,
            state: PlayerState::new(slider(volume), now),
            changes: Changes::NONE,
            api_key: None,
            pending_playback: None,
            last_request: None,
            previous_restart: None,
            carried: None,
            reconnect_at: None,
            reconnect_attempt: 0,
            is_active_device: false,
            sent_volumes: SentVolumes::new(),
            own_volume: None,
        }
    }

    pub fn state(&self) -> &PlayerState {
        &self.state
    }

    pub fn engine(&self) -> &E {
        &self.engine
    }

    /// `state().position_ms(at)`.
    pub fn position_ms(&self, at: Instant) -> f64 {
        self.state.position_ms(at)
    }

    // MARK: - Time

    /// When `tick` next has something to do, if ever. `None` whenever a session
    /// is up or nobody is signed in: the app then runs no timer for the player at
    /// all. A dropped session sets one, for the next attempt to reconnect, and a
    /// list that Spotify wouldn't start, for the song to queue next.
    /// `Changes::DEADLINE` says when the answer has changed.
    pub fn next_deadline(&self) -> Option<Instant> {
        self.reconnect_at.into_iter().chain(self.queues_at()).min()
    }

    fn queues_at(&self) -> Option<Instant> {
        let (carried, state) = (self.carried.as_ref()?, &self.state);
        let waits = carried.on.is_some() && carried.queued.is_none() && state.repeat_mode != RepeatMode::Track;
        let length = state.track.as_ref().filter(|_| waits && state.is_playing && self.is_active_device)?.duration_ms;
        let left = (length - QUEUED_BEFORE_MS - state.anchor_ms).max(0.0);
        Some(state.anchor + Duration::from_secs_f64(left / 1000.0))
    }

    /// Does what has come due. Calling it early or with nothing due does nothing.
    pub fn tick(&mut self, now: Instant) -> Changes {
        self.changing(|player| {
            if player.queues_at().is_some_and(|due| due <= now) {
                player.queue_next();
            }
            if player.reconnect_at.is_none_or(|due| due > now) {
                return;
            }
            player.reconnect_at = None;
            // Someone signed in or out in the meantime, or the engine came back
            // by itself.
            if player.state.session != Session::Connecting {
                return;
            }
            if let Some(key) = &player.api_key {
                player.engine.start(key, player.own_volume());
            }
        })
    }

    // MARK: - Session

    /// Starts the session the saved key gives, if the app found one in its
    /// credential store. Call it once at launch either way: until then
    /// `has_checked_stored_session` is false.
    pub fn restore_session(&mut self, stored_api_key: Option<&str>) -> Changes {
        self.changing(|player| {
            if player.state.session == Session::LoggedOut {
                if let Some(key) = stored_api_key.map(str::trim).filter(|key| !key.is_empty()) {
                    player.api_key = Some(key.to_owned());
                    player.set_session(Session::Connecting);
                    player.engine.start(key, player.own_volume());
                }
            }
            if !player.state.has_checked_stored_session {
                player.state.has_checked_stored_session = true;
                player.changes |= Changes::SESSION;
            }
        })
    }

    /// Starts Soloist with `api_key`, which the listener just entered. The app
    /// saves the key; a blank one does nothing.
    pub fn connect_soloist(&mut self, api_key: &str, now: Instant) -> Changes {
        self.changing(|player| player.connect(api_key, now))
    }

    /// Tries the key in use again ("Sign in again" after a failure). Without one
    /// there is nothing to try and the sign-in card is due.
    pub fn log_in(&mut self, now: Instant) -> Changes {
        self.changing(|player| player.sign_in(now))
    }

    /// Stops the engine and forgets the key. The state empties when the engine
    /// answers with `LoggedOut`. The app deletes its saved copy of the key.
    pub fn log_out(&mut self) -> Changes {
        self.changing(|player| {
            player.previous_restart = None;
            player.state.navigation = None;
            player.reconnect_at = None;
            player.pending_playback = None;
            player.api_key = None;
            player.engine.log_out();
        })
    }

    /// Rebuilds the playback session ("Reconnect now"), preserving context and position.
    pub fn reconnect_playback(&mut self, now: Instant) -> Changes {
        self.changing(|player| {
            player.previous_restart = None;
            player.state.navigation = None;
            let Some(key) = player.api_key.clone() else {
                player.sign_in(now);
                return;
            };
            player.reconnect_at = None;
            player.remember_playback(now);
            player.engine.pause();
            player.set_anchor(player.state.position_ms(now), false, now);
            player.set_loading(false);
            player.set_session(Session::Connecting);
            player.engine.start(&key, player.own_volume());
        })
    }

    // MARK: - Transport

    /// Plays a context (playlist, album, artist, Liked Songs) or a track list,
    /// keeping the current shuffle and repeat settings. `selected_track` is the
    /// row that was chosen, shown until the engine reports the song itself.
    pub fn play(&mut self, request: PlayRequest, selected_track: Option<TrackInfo>, now: Instant) -> Changes {
        self.changing(|player| player.load(request, selected_track, now))
    }

    /// Starts a context with a deliberate shuffle state (page Play / Shuffle actions).
    pub fn play_context(&mut self, uri: &str, shuffled: bool, now: Instant) -> Changes {
        self.changing(|player| {
            player.shuffle_to(shuffled);
            let request = PlayRequest { context_uri: Some(uri.to_owned()), ..PlayRequest::default() };
            player.load(request, None, now);
        })
    }

    pub fn toggle_play_pause(&mut self, now: Instant) -> Changes {
        self.changing(|player| {
            if player.state.is_playing || player.state.is_loading {
                player.stop_clock(now);
            } else {
                player.start_playing();
            }
        })
    }

    /// Shown at once: the clock stops where it is without waiting for the engine.
    pub fn pause(&mut self, now: Instant) -> Changes {
        self.changing(|player| player.stop_clock(now))
    }

    /// Play. Nothing shows until the engine says it is playing: it can ignore a
    /// Play when there is nothing to take over.
    pub fn resume(&mut self) -> Changes {
        self.changing(|player| player.start_playing())
    }

    #[expect(clippy::should_implement_trait, reason = "the Mac's name for the skip button; a player is no iterator")]
    pub fn next(&mut self) -> Changes {
        self.changing(|player| {
            if !player.state.is_connected() {
                return;
            }
            player.set_pending_track(None);
            player.state.navigation = None;
            player.previous_restart = None;
            // A skip alone would go to what Spotify recommends.
            player.queue_next();
            if let Some(carried) = &mut player.carried {
                carried.goes_on();
            }
            player.engine.next();
            // A skip can be ignored at a context boundary or on an inactive device.
            // Only engine events establish loading and stop the playback clock.
        })
    }

    /// Restart after 3 s or at the start of the playback history; otherwise go back.
    pub fn previous(&mut self, now: Instant) -> Changes {
        self.changing(|player| {
            if !player.state.is_connected() {
                return;
            }
            let restarts = player.state.position_ms(now) >= RESTART_FROM_MS;
            // Soloist's own history holds nothing of a list that is gone through here.
            if let Some(carried) = player.carried.as_mut().filter(|_| !restarts) {
                match carried.back(player.state.shuffle) {
                    Some(song) => {
                        player.engine.add_to_queue(song);
                        player.engine.next();
                    }
                    None => player.seek_to(0.0, now),
                }
                return;
            }
            if restarts || player.state.has_previous_track() == Some(false) {
                player.seek_to(0.0, now);
                return;
            }
            player.set_pending_track(None);
            player.state.navigation = None;
            player.previous_restart = None;
            if player.is_active_device && !player.state.is_loading {
                if let Some(track) = &player.state.track {
                    let mut request = player.last_request.clone().unwrap_or_else(|| only(&track.uri));
                    request.start_uri = Some(track.uri.clone());
                    request.start_index = None;
                    request.position_ms = Some(0);
                    request.start_playing = player.state.is_playing;
                    player.previous_restart = Some(PreviousRestart { uri: track.uri.clone(), request, date: now });
                }
            }
            player.engine.previous();
        })
    }

    /// Shown at once, held inside the song. The engine's own position follows
    /// as a correction.
    pub fn seek(&mut self, ms: f64, now: Instant) -> Changes {
        self.changing(|player| player.seek_to(ms, now))
    }

    pub fn set_shuffle(&mut self, on: bool) -> Changes {
        self.changing(|player| player.shuffle_to(on))
    }

    pub fn toggle_shuffle(&mut self) -> Changes {
        self.changing(|player| player.shuffle_to(!player.state.shuffle))
    }

    pub fn set_repeat(&mut self, mode: RepeatMode) -> Changes {
        self.changing(|player| player.repeat_to(mode))
    }

    /// Off, the whole context, the one song, and off again.
    pub fn cycle_repeat(&mut self) -> Changes {
        self.changing(|player| player.repeat_to(player.state.repeat_mode.next()))
    }

    /// `value` is the slider position, 0…1. Every call reaches the engine, as a
    /// drag wants; `Changes::VOLUME` is how the app knows to save it.
    pub fn set_volume(&mut self, value: f64) -> Changes {
        self.changing(|player| {
            player.set_state_volume(slider(value));
            let echo = player.engine.set_volume(spotify_volume(player.state.volume));
            player.sent_volumes.push(echo);
        })
    }

    /// This computer is as loud as `value`, 0…1, and is to be when the engine starts again. The state
    /// shows how loud another device is while that plays: an engine lost then began as loud as a phone.
    pub fn keep_volume(&mut self, value: f64) {
        self.own_volume = Some(slider(value));
    }

    fn own_volume(&self) -> u16 {
        spotify_volume(self.own_volume.unwrap_or(self.state.volume))
    }

    pub fn add_to_queue(&mut self, uri: &str) -> Changes {
        self.changing(|player| {
            if !player.engine.add_to_queue(uri) {
                player.set_error(Some(PlayerError::CouldntAddToQueue));
            }
        })
    }

    pub fn dismiss_error(&mut self) -> Changes {
        self.changing(|player| player.set_error(None))
    }

    // MARK: - Events

    /// One event from the engine, at the time it was received.
    pub fn apply(&mut self, event: CoreEvent, now: Instant) -> Changes {
        self.changing(|player| player.handle(event, now))
    }

    fn handle(&mut self, event: CoreEvent, now: Instant) {
        match event {
            CoreEvent::Connecting => {
                if !self.state.is_connected() {
                    self.set_session(Session::Connecting);
                }
            }
            CoreEvent::AwaitingPairing { device_name } => self.set_session(Session::AwaitingPairing { device_name }),
            CoreEvent::Connected { username } => {
                self.reconnect_attempt = 0;
                // The engine before this one won't answer any more.
                self.sent_volumes = SentVolumes::new();
                self.set_has_connected(true);
                self.set_session(Session::Connected { username });
                if let Some(request) = self.pending_playback.take() {
                    self.load(request, None, now);
                }
            }
            CoreEvent::LoginFailed { message, refused } => {
                if refused {
                    // A saved login Spotify no longer accepts was tried again every
                    // 30 s for as long as Tint ran. Signing in again is the way out.
                    self.reconnect_at = None;
                    self.reconnect_attempt = 0;
                    self.set_session(Session::Failed(message));
                } else if self.state.has_connected || self.reconnect_attempt > 0 {
                    self.set_session(Session::Connecting);
                    self.schedule_reconnect(now);
                } else {
                    self.set_session(Session::Failed(message));
                }
            }
            CoreEvent::SoloistExpired => {
                // As final as a refused login: the same build won't start later either.
                self.reconnect_at = None;
                self.reconnect_attempt = 0;
                self.set_session(Session::SoloistExpired);
            }
            CoreEvent::Disconnected => {
                self.remember_playback(now);
                self.is_active_device = false;
                self.state.navigation = None;
                self.previous_restart = None;
                self.set_session(Session::Connecting);
                self.set_loading(false);
                self.set_anchor(self.state.position_ms(now), false, now);
                self.schedule_reconnect(now);
            }
            CoreEvent::LoggedOut => {
                self.set_session(Session::LoggedOut);
                self.set_has_connected(false);
                self.set_track(None);
                self.set_pending_track(None);
                self.set_context_uri(None);
                self.state.navigation = None;
                self.previous_restart = None;
                self.set_loading(false);
                self.set_anchor(0.0, false, now);
            }
            CoreEvent::Track(mut info) => {
                self.previous_restart = None;
                self.carried.take_if(|carried| !carried.hears(&info.uri));
                // Preserve richer row/existing metadata if the engine sends a sparse
                // update for the same URI.
                let same = |known: &&TrackInfo| known.uri == info.uri;
                let prior = self.state.pending_track.as_ref().filter(same).or(self.state.track.as_ref().filter(same));
                if let Some(prior) = prior {
                    if info.artists.is_empty() {
                        info.artists.clone_from(&prior.artists);
                    }
                    if info.album.as_deref().is_none_or(str::is_empty) {
                        info.album.clone_from(&prior.album);
                    }
                    if info.cover_url.is_none() {
                        info.cover_url.clone_from(&prior.cover_url);
                    }
                    if info.duration_ms <= 0.0 {
                        info.duration_ms = prior.duration_ms;
                    }
                }
                if self.state.pending_track.as_ref().is_some_and(|pending| pending.uri == info.uri) {
                    self.set_pending_track(None);
                }
                self.set_track(Some(info));
            }
            CoreEvent::Loading { position_ms } => {
                self.previous_restart = None;
                self.set_loading(true);
                self.set_anchor(position_ms, false, now);
            }
            CoreEvent::Playing { position_ms } => {
                self.previous_restart = None;
                self.set_loading(false);
                self.set_pending_track(None);
                self.is_active_device = true;
                self.set_error(None);
                self.set_anchor(position_ms, true, now);
                if let (Some(carried), Some(track)) = (&mut self.carried, &self.state.track) {
                    carried.on.get_or_insert_with(|| track.uri.clone());
                }
            }
            CoreEvent::Paused { position_ms } => {
                self.previous_restart = None;
                self.set_loading(false);
                self.set_pending_track(None);
                self.set_anchor(position_ms, false, now);
            }
            // It is about the song before the one that loads, which would stand on the bar at that one's place.
            CoreEvent::Position { .. } if self.state.is_loading => {}
            CoreEvent::Position { position_ms } => {
                // A late correction can belong to a seek before a second Previous.
                // Explicit local seeks cancel intent when dispatched instead.
                self.set_anchor(position_ms, self.state.is_playing, now);
            }
            CoreEvent::Stopped { uri } => {
                let restart = self.previous_restart.take().filter(|restart| {
                    self.is_active_device
                        && uri.as_deref() == Some(restart.uri.as_str())
                        && self.state.track.as_ref().is_some_and(|track| track.uri == restart.uri)
                        && now.saturating_duration_since(restart.date) < PREVIOUS_RESTART_WINDOW
                });
                if let Some(restart) = restart {
                    self.set_loading(false);
                    self.is_active_device = false;
                    self.set_anchor(0.0, false, now);
                    self.load(restart.request, None, now);
                    return;
                }
                self.set_loading(false);
                self.is_active_device = false;
                self.state.navigation = None;
                self.set_pending_track(None);
                self.set_anchor(self.state.position_ms(now), false, now);
            }
            CoreEvent::Alone { uri } => {
                // Something else may have been asked for since.
                let refused = self.last_request.as_ref().filter(|request| request.start_uri.as_ref() == Some(&uri));
                self.carried = refused.and_then(Carried::of);
            }
            // For whoever shows whose player this is. A Play finds it out by itself.
            CoreEvent::DeviceActive => {}
            CoreEvent::DeviceInactive => {
                self.previous_restart = None;
                self.state.navigation = None;
                self.is_active_device = false;
            }
            CoreEvent::Navigation { uri, has_previous } => {
                self.state.navigation = Some(Navigation { uri, has_previous });
            }
            CoreEvent::Shuffle { shuffle } => self.set_state_shuffle(shuffle),
            CoreEvent::RepeatMode { mode } => self.set_state_repeat(mode),
            CoreEvent::Volume { volume } => {
                if self.sent_volumes.moves_to(volume) {
                    self.set_state_volume(f64::from(volume) / 65535.0);
                }
            }
        }
    }

    // MARK: - What the public calls are made of

    /// Runs one call and gathers what it changed. History and the deadline each
    /// hang on more than one field, so they are compared across the whole call
    /// instead of at every place that touches one of those.
    fn changing(&mut self, change: impl FnOnce(&mut Self)) -> Changes {
        let history = self.state.has_previous_track();
        let deadline = self.next_deadline();
        self.changes = Changes::NONE;
        change(self);
        if self.state.has_previous_track() != history {
            self.changes |= Changes::HISTORY;
        }
        if self.next_deadline() != deadline {
            self.changes |= Changes::DEADLINE;
        }
        self.changes
    }

    fn connect(&mut self, api_key: &str, now: Instant) {
        let trimmed = api_key.trim();
        if trimmed.is_empty() {
            return;
        }
        self.previous_restart = None;
        self.reconnect_at = None;
        self.remember_playback(now);
        self.api_key = Some(trimmed.to_owned());
        self.set_session(Session::Connecting);
        self.engine.start(trimmed, self.own_volume());
    }

    fn sign_in(&mut self, now: Instant) {
        match self.api_key.clone() {
            Some(key) => self.connect(&key, now),
            None => {
                self.set_session(Session::LoggedOut);
                self.set_has_connected(false);
            }
        }
    }

    fn load(&mut self, mut request: PlayRequest, selected_track: Option<TrackInfo>, now: Instant) {
        self.previous_restart = None;
        request.shuffle = self.state.shuffle;
        request.repeat_mode = self.state.repeat_mode.raw();
        self.set_error(None);
        if !self.engine.load(&request) {
            self.set_error(Some(PlayerError::CouldntStartPlayback));
            return;
        }
        self.state.navigation = None;
        self.carried = None;
        self.set_context_uri(request.context_uri.clone());
        self.set_pending_track(selected_track);
        self.is_active_device = true;
        self.set_loading(true);
        self.set_anchor(f64::from(request.position_ms.unwrap_or(0)), false, now);
        self.last_request = Some(request);
    }

    /// Queues the next song of a list that is gone through here, unless it is
    /// queued by now. After the last one there is no such list any more.
    fn queue_next(&mut self) {
        let around = self.state.repeat_mode == RepeatMode::Context;
        let Some(carried) = self.carried.as_mut().filter(|carried| carried.queued.is_none()) else { return };
        match carried.next(self.state.shuffle, around) {
            Some(song) => _ = self.engine.add_to_queue(song),
            None => self.carried = None,
        }
    }

    fn stop_clock(&mut self, now: Instant) {
        self.previous_restart = None;
        if self.state.is_loading {
            // The song still on its way must come up paused if it is started again.
            if let Some(request) = &mut self.last_request {
                request.start_playing = false;
            }
        }
        self.engine.pause();
        self.set_anchor(self.state.position_ms(now), false, now);
    }

    fn start_playing(&mut self) {
        self.previous_restart = None;
        // Without a session the engine drops the command and no event follows.
        if !self.state.is_connected() {
            return;
        }
        if self.is_active_device && self.state.track.is_some() {
            self.engine.play();
        } else {
            // Take over from the phone or another computer.
            self.engine.transfer_playback();
            self.is_active_device = true;
        }
    }

    fn seek_to(&mut self, ms: f64, now: Instant) {
        self.previous_restart = None;
        let end = self.state.track.as_ref().map(|track| track.duration_ms).filter(|&duration| duration > 0.0);
        let clamped = ms.max(0.0).min(end.unwrap_or(f64::INFINITY));
        self.engine.seek(clamped as u32);
        self.set_anchor(clamped, self.state.is_playing, now);
    }

    fn shuffle_to(&mut self, on: bool) {
        if self.state.shuffle != on {
            self.set_state_shuffle(on);
            self.engine.set_shuffle(on);
        }
    }

    fn repeat_to(&mut self, mode: RepeatMode) {
        if self.state.repeat_mode != mode {
            self.set_state_repeat(mode);
            self.engine.set_repeat(mode);
        }
    }

    fn remember_playback(&mut self, now: Instant) {
        // A phone's song is on show here too, but starting it would take it from the phone.
        let is_here = self.is_active_device || self.state.is_loading;
        if self.pending_playback.is_some() || !is_here {
            return;
        }
        let Some(track) = self.state.display_track() else { return };
        let mut request = self.last_request.clone().unwrap_or_else(|| only(&track.uri));
        if request.start_uri.as_ref() != Some(&track.uri) {
            // The place was another song's.
            request.start_index = None;
        }
        request.start_uri = Some(track.uri.clone());
        request.position_ms = Some(self.state.position_ms(now) as u32);
        if !self.state.is_loading {
            request.start_playing = self.state.is_playing;
        }
        self.pending_playback = Some(request);
    }

    /// Back-off: 2, 4, 8, 16, 30, 30… seconds.
    fn schedule_reconnect(&mut self, now: Instant) {
        self.reconnect_at = None;
        if self.api_key.is_none() {
            self.set_session(Session::LoggedOut);
            return;
        }
        self.reconnect_attempt = self.reconnect_attempt.saturating_add(1);
        let seconds = if self.reconnect_attempt < 5 { 1 << self.reconnect_attempt } else { 30 };
        self.reconnect_at = Some(now + Duration::from_secs(seconds));
    }

    // MARK: - Writing the state, noting what changed

    fn set_anchor(&mut self, ms: f64, playing: bool, now: Instant) {
        // Engines repeat themselves: a pause that is already shown, a correction
        // that agrees with the clock. Those must not restart what follows the song.
        if self.state.is_playing != playing || self.state.running_position_ms(now) != ms {
            self.changes |= Changes::POSITION;
        }
        self.state.anchor_ms = ms;
        self.state.anchor = now;
        if self.state.is_playing != playing {
            self.state.is_playing = playing;
            self.changes |= Changes::PLAYING;
        }
    }

    fn set_session(&mut self, session: Session) {
        if self.state.session != session {
            self.state.session = session;
            self.changes |= Changes::SESSION;
        }
    }

    fn set_has_connected(&mut self, has_connected: bool) {
        if self.state.has_connected != has_connected {
            self.state.has_connected = has_connected;
            self.changes |= Changes::SESSION;
        }
    }

    fn set_track(&mut self, track: Option<TrackInfo>) {
        if self.state.track != track {
            self.state.track = track;
            self.changes |= Changes::TRACK;
        }
    }

    fn set_pending_track(&mut self, track: Option<TrackInfo>) {
        if self.state.pending_track != track {
            self.state.pending_track = track;
            self.changes |= Changes::TRACK;
        }
    }

    fn set_loading(&mut self, loading: bool) {
        if self.state.is_loading != loading {
            self.state.is_loading = loading;
            self.changes |= Changes::LOADING;
        }
    }

    fn set_context_uri(&mut self, uri: Option<String>) {
        if self.state.context_uri != uri {
            self.state.context_uri = uri;
            self.changes |= Changes::CONTEXT;
        }
    }

    fn set_error(&mut self, error: Option<PlayerError>) {
        if self.state.last_error != error {
            self.state.last_error = error;
            self.changes |= Changes::ERROR;
        }
    }

    fn set_state_shuffle(&mut self, on: bool) {
        if self.state.shuffle != on {
            self.state.shuffle = on;
            self.changes |= Changes::SHUFFLE;
        }
    }

    fn set_state_repeat(&mut self, mode: RepeatMode) {
        if self.state.repeat_mode != mode {
            self.state.repeat_mode = mode;
            self.changes |= Changes::REPEAT;
        }
    }

    fn set_state_volume(&mut self, volume: f64) {
        if self.state.volume != volume {
            self.state.volume = volume;
            self.changes |= Changes::VOLUME;
        }
    }
}

/// A request for one song by itself: what there is to restart when Tint didn't
/// start what is playing.
fn only(uri: &str) -> PlayRequest {
    PlayRequest { tracks: Some(vec![uri.to_owned()]), ..PlayRequest::default() }
}

/// A slider position held to 0…1. Not `clamp`, which hands a NaN back: here one
/// becomes 0 and can't reach the engine as a volume.
#[expect(clippy::manual_clamp, reason = "clamp keeps a NaN")]
fn slider(value: f64) -> f64 {
    value.max(0.0).min(1.0)
}

/// The slider's 0…1 as Spotify's 0…65535.
fn spotify_volume(volume: f64) -> u16 {
    (volume * 65535.0).round() as u16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_echo_clears_itself_and_the_volumes_sent_before_it() {
        let mut sent = SentVolumes::new();
        for volume in [10, 20, 30] {
            sent.push(volume);
        }
        assert!(!sent.moves_to(20), "the engine skipped 10's echo, or it was the same volume");
        assert!(sent.count == 1 && !sent.moves_to(30));
        assert!(sent.moves_to(10) && sent.count == 0);
    }

    #[test]
    fn only_the_last_eight_sent_volumes_are_kept() {
        let mut sent = SentVolumes::new();
        for volume in 1..=9 {
            sent.push(volume);
        }
        assert!(!sent.moves_to(2) && sent.count == 7, "the oldest gave way");
        assert!(!sent.moves_to(9) && sent.count == 0);
        for volume in 1..=9 {
            sent.push(volume);
        }
        assert!(sent.moves_to(1));
    }

    #[test]
    fn the_slider_maps_onto_spotifys_scale() {
        assert_eq!(spotify_volume(0.0), 0);
        assert_eq!(spotify_volume(DEFAULT_VOLUME), 45875);
        assert_eq!(spotify_volume(1.0), 65535);
    }
}
