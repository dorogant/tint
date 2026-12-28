//! Tint's own player (the `tint-player` crate the Windows app runs on) behind the
//! interface: its state becomes the snapshot the views read, and the listener's
//! intents become its calls. Nothing here starts an engine, opens a socket or
//! plays a sound; whoever builds a `Spotify` hands it a player and the channel
//! its engine's events arrive on.
//!
//! Two clocks meet here. The player reckons in `Instant`s and the interface in
//! the app clock's seconds, and the app clock may stand still while nothing is
//! drawn. So no time is ever converted from one to the other: every `send` and
//! `poll` reads both at that moment, asks the player where the song is, and
//! anchors the snapshot's `Clock` there.

use crate::app::{Backend, Intent, State};
use crate::model::{AlbumRef, ArtId, ArtistRef, CollectionKind, Library, Lyrics, Play, Track};
use crate::player::{Clock, Disconnect, Notice};
use crate::transport::{Command, Playback, Repeat, Transport};
use serde::{Deserialize, Serialize};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};
use tint_player::{Changes, CoreEvent, Engine, PlayRequest, Player, PlayerError, PlayerState, RepeatMode, Session, TrackInfo};

impl From<&PlayerState> for Transport {
    fn from(state: &PlayerState) -> Self {
        let playback = if !state.is_connected() {
            Playback::Unavailable
        } else if state.is_loading {
            Playback::Loading
        } else if state.is_playing {
            Playback::Playing
        } else {
            Playback::Paused
        };
        let repeat = match state.repeat_mode {
            RepeatMode::Off => Repeat::Off,
            RepeatMode::Context => Repeat::Context,
            RepeatMode::Track => Repeat::Track,
        };
        Self { playback, shuffle: Some(state.shuffle), repeat }
    }
}

pub fn dispatch(player: &mut Player<impl Engine>, command: Command, now: Instant) -> Changes {
    if !player.state().is_connected() {
        return Changes::NONE;
    }
    match command {
        Command::Shuffle => player.toggle_shuffle(),
        Command::Previous => player.previous(now),
        Command::TogglePlayPause => player.toggle_play_pause(now),
        Command::Resume => player.resume(),
        Command::Next => player.next(),
        Command::CycleRepeat => player.cycle_repeat(),
    }
}

/// The engine's song as the interface shows it. The cover's address is its key:
/// two rows with the same cover share one decoded picture.
pub fn track(info: &TrackInfo) -> Track {
    Track {
        uri: info.uri.clone(),
        name: info.name.clone(),
        artists: info.artists.iter().map(|artist| ArtistRef { name: artist.name.clone(), uri: artist.uri.clone() }).collect(),
        album: info.album.clone().map(|name| AlbumRef { name, uri: None }),
        duration_ms: info.duration_ms,
        explicit: info.explicit,
        art: info.cover_url.as_deref().map(ArtId::from),
        playable: true,
    }
}

/// A row's song as the player shows it until the engine reports the song itself.
pub fn info(track: &Track) -> TrackInfo {
    TrackInfo {
        uri: track.uri.clone(),
        name: track.name.clone(),
        artists: track
            .artists
            .iter()
            .map(|artist| tint_player::Artist { name: artist.name.clone(), uri: artist.uri.clone() })
            .collect(),
        album: track.album.as_ref().map(|album| album.name.clone()),
        duration_ms: track.duration_ms,
        explicit: track.explicit,
        cover_url: track.art.as_ref().map(|art| art.0.to_string()),
    }
}

/// What to tell the listener when playback is not all right.
fn notice(state: &PlayerState) -> Option<Notice> {
    if !state.is_connected() && state.has_connected {
        let reason = match &state.session {
            Session::AwaitingPairing { device_name } => Disconnect::Pairing { device: device_name.clone() },
            Session::Failed(message) => Disconnect::Rejected { message: message.clone() },
            Session::SoloistExpired | Session::LoggedOut | Session::Connecting | Session::Connected { .. } => Disconnect::Lost,
        };
        return Some(Notice::Disconnected { reason });
    }
    // The Mac app's sentences for the same two failures.
    state.last_error.map(|error| {
        Notice::Error(
            match error {
                PlayerError::CouldntStartPlayback => "Couldn't start playback. Is Tint connected?",
                PlayerError::CouldntAddToQueue => "Couldn't add this song to the queue.",
            }
            .to_owned(),
        )
    })
}

/// All of one report is here within this. Two things somebody does on a phone are further apart.
const AT_ONCE: Duration = Duration::from_millis(100);

/// This computer takes over from another device within this, or not at all.
const TAKES_OVER: Duration = Duration::from_secs(10);

/// A playing bar no further than this from where the engine has the song is left as it is, in
/// milliseconds. Where a song starts is a guess that the engine's next word puts right, and lyrics
/// that stay further off than this are seen to be. Much less, and the time a word takes to get here
/// and to the next picture would pass for a jump.
const AGREES_MS: f64 = 100.0;

/// Where the account was: the song, what it plays from and where in it that is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Left {
    pub track: Track,
    pub context: Option<String>,
    pub position_ms: f64,
}

/// The player as a `Backend`. It answers the intents that are playback's and
/// leaves the rest (pages, liking, albums) alone: a host's backend hands those to
/// whoever owns the library and passes everything through here as well.
///
/// A host that also steers other devices decides for itself when the snapshot is
/// this player's to write: it calls `hear` at every poll, and `show` only while
/// this computer is the one playing.
pub struct Spotify<E: Engine> {
    player: Player<E>,
    events: Receiver<CoreEvent>,
    /// The player's clock at an app-clock time. `|_| Instant::now()` in an app;
    /// a test's made-up clock gives its own.
    time: Box<dyn Fn(f64) -> Instant>,
    /// The number `Player::generation` had when this last wrote it.
    generation: u64,
    /// The song the snapshot shows, to tell a new one from more news of the same.
    shown: Option<String>,
    /// The last song the account played, which is shown while the engine has none. Play then
    /// takes over what Spotify still has, which is that song.
    offered: Option<Left>,
    /// Where the account was when this computer took over, until something plays here.
    left: Option<Left>,
    /// Something has: an answer about before that comes too late.
    played: bool,
    /// Another device is the active one, and what the engine reports is that one's.
    elsewhere: bool,
    /// A report of the whole player is coming in: since when, and whether its volume has come.
    report: Option<(Instant, bool)>,
    /// This computer's volume has been moved, here or from another device, to this level.
    moved: Option<f32>,
    /// When something was started here, and when a song was named last since then. It may still be another device's,
    /// which plays on until this computer has taken over.
    begun: Option<(Instant, Option<Instant>)>,
    /// When a song came on that isn't of what was started here last.
    foreign: Option<Instant>,
    /// Another device has one of those on: what plays there was started there, and from what the
    /// engine doesn't say. One that comes on here was queued, and the list goes on after it.
    strayed: bool,
    /// The shown song was picked here and the engine has not named it yet. Its
    /// naming then confirms the pick; it is not a second start.
    awaiting: bool,
    /// A song has started since the last `show`, perhaps the same one again.
    restarted: bool,
    /// The song a host shows and is still to `start`.
    expected: Option<String>,
    /// What this last had to say, so that it takes back its own words and no one else's.
    said: Option<Notice>,
    published: bool,
    wake: Option<f64>,
}

impl<E: Engine + 'static> Spotify<E> {
    /// `events` is where the engine's reports arrive, sent by whichever thread
    /// hears the engine, which then calls the waker `Backend::start` was given.
    pub fn new(mut player: Player<E>, events: Receiver<CoreEvent>, time: impl Fn(f64) -> Instant + 'static) -> Spotify<E> {
        player.keep_volume(player.state().volume);
        Spotify {
            player,
            events,
            time: Box::new(time),
            generation: 0,
            shown: None,
            offered: None,
            left: None,
            played: false,
            elsewhere: false,
            report: None,
            moved: None,
            begun: None,
            foreign: None,
            strayed: false,
            awaiting: false,
            restarted: false,
            expected: None,
            said: None,
            published: false,
            wake: None,
        }
    }

    pub fn player(&self) -> &Player<E> {
        &self.player
    }

    /// Whether the volume that is shown is another device's.
    pub fn is_elsewhere(&self) -> bool {
        self.elsewhere
    }

    /// Until when nobody knows whose player the engine speaks of: a report says last that it is another
    /// device's.
    pub fn unsure_until(&self, app_now: f64) -> Option<f64> {
        let left = AT_ONCE.saturating_sub((self.time)(app_now).saturating_duration_since(self.report?.0));
        (!left.is_zero()).then_some(app_now + left.as_secs_f64())
    }

    /// Where this computer's own volume was moved to since this was last asked, which is what
    /// to keep of it. That of a phone that plays is only shown.
    pub fn moved_volume(&mut self) -> Option<f32> {
        self.moved.take()
    }

    /// What to show from the next `show` on while the engine has yet to play. Taking over a song
    /// it says little about it: not where in it that is, and at times neither whose it is nor
    /// how long.
    pub fn resume(&mut self, left: Left) {
        self.left = (!self.played).then_some(left);
    }

    /// What to show from the next `show` on while the engine has no song.
    pub fn offer(&mut self, last: Option<Left>) {
        self.offered = last;
    }

    /// Starts the engine with `key`: the saved one at launch, or one just entered.
    pub fn connect(&mut self, state: &mut State, key: &str) {
        let now = (self.time)(state.now);
        if self.player.state().has_checked_stored_session {
            self.player.connect_soloist(key, now);
        } else {
            self.player.restore_session(Some(key));
        }
        self.restlessly(state.now, now);
    }

    /// Tries the key there is once more: after a refusal, a pairing nobody
    /// finished, or an engine that was lost. The snapshot is left alone, as this
    /// may not be the player it shows.
    pub fn retry(&mut self, app_now: f64) {
        let now = (self.time)(app_now);
        self.player.log_in(now);
        self.restlessly(app_now, now);
    }

    /// Takes in what the engine has reported. True when `show` has something to write that `state`
    /// doesn't show already.
    pub fn hear(&mut self, state: &State) -> bool {
        let now = (self.time)(state.now);
        let mut changes = Changes::NONE;
        while let Ok(event) = self.events.try_recv() {
            // This computer has taken over once a song was named and nothing came with it that says it is another's.
            let elsewhere = self.elsewhere;
            self.begun.take_if(|(since, last)| {
                let own = !elsewhere && last.is_some_and(|last| now.saturating_duration_since(last) >= AT_ONCE);
                own || now.saturating_duration_since(*since) >= TAKES_OVER
            });
            // The engine names the song each time one starts, the same song again included.
            if let CoreEvent::Track(named) = &event {
                let confirms = self.awaiting && self.shown.as_deref() == Some(named.uri.as_str());
                self.awaiting = false;
                self.restarted |= !confirms;
                if let Some((_, last)) = &mut self.begun {
                    *last = Some(now);
                }
                if self.player.state().display_track().is_none_or(|on| on.uri != named.uri) {
                    // Where nobody can tell, a device that takes over with another song has begun something of its own,
                    // and one that plays already goes on with what it has.
                    let ours = self.is_of_the_list(state, &named.uri).unwrap_or(self.elsewhere);
                    self.foreign = (self.begun.is_none() && !ours).then_some(now);
                }
            }
            if let CoreEvent::Playing { .. } = &event {
                (self.played, self.left) = (true, None);
            }
            // The whole player is reported at once: how it stands, how loud it is, shuffle and
            // repeat, and at the end whether this computer is the active device. The same
            // comes one by one as well, and then nothing says whose it is.
            self.report.take_if(|(since, _)| now.saturating_duration_since(*since) >= AT_ONCE);
            let mut moved = false;
            match (&event, self.report) {
                (CoreEvent::Loading { .. } | CoreEvent::Playing { .. } | CoreEvent::Paused { .. } | CoreEvent::Stopped { .. }, _) => {
                    self.report = Some((now, false));
                }
                (CoreEvent::Volume { .. }, Some((since, false))) => self.report = Some((since, true)),
                (CoreEvent::Volume { .. }, _) => moved = !self.elsewhere,
                (CoreEvent::Shuffle { .. } | CoreEvent::RepeatMode { .. }, Some((_, true))) => self.elsewhere = false,
                (CoreEvent::DeviceActive, _) => (self.elsewhere, self.report) = (false, None),
                (CoreEvent::DeviceInactive, _) => (self.elsewhere, self.report) = (true, None),
                _ => {}
            }
            changes |= self.player.apply(event, now);
            if moved {
                let volume = self.player.state().volume;
                self.moved = Some(volume as f32);
                self.player.keep_volume(volume);
            }
        }
        // The report that names the song says last whose player it is about, and may come in two parts.
        let strays = self.elsewhere && !self.strayed && self.foreign.is_some_and(|since| now.saturating_duration_since(since) < AT_ONCE);
        self.strayed |= strays;
        if self.player.next_deadline().is_some_and(|due| due <= now) {
            changes |= self.player.tick(now);
        }
        self.restlessly(state.now, now);
        // The first poll has news whatever happened: until then the snapshot is
        // the interface's empty default, not the player's state.
        if strays || self.restarted || !self.published {
            return true;
        }
        // When something is due next moves with the position, and shows nowhere.
        let clocks = (Changes::POSITION | Changes::DEADLINE).contains(changes);
        !changes.is_empty() && !(clocks && self.agrees(state, now))
    }

    /// Whether the song is of what was started here last. None where nobody can tell: a list says that a song isn't in
    /// it only where it is here to its end, and an artist never does. Their page has what a search finds, and Spotify
    /// plays an order of its own.
    fn is_of_the_list(&self, state: &State, song: &str) -> Option<bool> {
        match (&self.player.state().context_uri, &state.player.origin) {
            (Some(context), _) => {
                let page = state.library.collection(Library::named(context)).ready()?;
                let has = page.entries.iter().any(|row| row.track.uri == song);
                let whole = page.kind != CollectionKind::Artist && !page.more && page.note.is_none();
                (has || whole).then_some(has)
            }
            (None, Some(origin)) => Some(origin.songs.iter().any(|known| known == song)),
            (None, None) => Some(true),
        }
    }

    /// Something is started here: whatever was known of another device's music is over.
    fn begins(&mut self, now: Instant) {
        (self.elsewhere, self.strayed, self.foreign, self.begun) = (false, false, None, Some((now, None)));
    }

    /// The song plays on where the bar has it. Soloist says about once a second where it is, and any
    /// word a hair off would have the whole view built. The bar's own clock is what it is held
    /// against, not the word before: small steps the same way would add up unseen.
    fn agrees(&self, state: &State, now: Instant) -> bool {
        let off = self.player.position_ms(now) - state.player.position_ms(state.now);
        state.player.clock.running && self.player.state().is_playing && off.abs() <= AGREES_MS
    }

    /// Writes the player's state into the snapshot, anchored at this moment.
    pub fn show(&mut self, state: &mut State) {
        let now = (self.time)(state.now);
        self.publish(state, now);
    }

    /// The snapshot is someone else's now. When it is this player's again,
    /// everything in it is written anew.
    pub fn stand_back(&mut self) {
        self.shown = None;
        self.said = None;
        self.published = false;
        self.played = self.player.state().is_playing;
    }

    /// Stops what plays here while the snapshot is someone else's, and leaves that alone.
    pub fn pause(&mut self, app_now: f64) {
        self.player.pause((self.time)(app_now));
    }

    /// Starts something a page has worked out in full: a list from one of its
    /// songs, or a playlist from a place in it. `picked` is the row that was
    /// chosen, shown until the engine names the song itself; `shuffle` is what a
    /// page's own Play and Shuffle buttons ask for.
    pub fn start(&mut self, state: &mut State, request: PlayRequest, picked: Option<&Track>, shuffle: Option<bool>) {
        let now = (self.time)(state.now);
        self.begins(now);
        if let Some(shuffle) = shuffle {
            self.player.set_shuffle(shuffle);
        }
        let picks = |uri: Option<&str>| picked.is_some_and(|track| uri == Some(track.uri.as_str()));
        let expected = picks(self.expected.take().as_deref()) && picks(state.player.track.as_ref().map(|track| track.uri.as_str()));
        if expected {
            // It is on the bar and has been counted.
            self.shown = picked.map(|track| track.uri.clone());
            (self.generation, self.restarted) = (state.player.generation, false);
        } else {
            // Picking the song that is already on starts it again.
            self.restarted |= picks(self.shown.as_deref());
        }
        self.player.play(request, picked.map(info), now);
        if expected {
            self.awaiting = self.player.state().pending_track.is_some();
        }
        self.publish(state, now);
    }

    /// The host shows `picked` as the song that loads, and has yet to find out what is to come
    /// after it. When it then calls `start`, that is no second song. Until then it keeps from
    /// `show`, which would bring back the one that still plays.
    pub fn expect(&mut self, picked: &Track) {
        self.expected = Some(picked.uri.clone());
    }

    /// Adds a song to what plays next. False while there is no connection to add it over.
    pub fn queue(&mut self, state: &mut State, uri: &str) -> bool {
        if !self.player.state().is_connected() {
            return false;
        }
        self.player.add_to_queue(uri);
        self.show(state);
        true
    }

    fn restlessly(&mut self, app_now: f64, now: Instant) {
        self.wake = self.player.next_deadline().map(|due| app_now + due.saturating_duration_since(now).as_secs_f64());
    }

    fn publish(&mut self, state: &mut State, now: Instant) {
        let from = self.player.state();
        let named = from.display_track();
        // Spotify can have the same song at another address.
        let other = |left: &Track| named.is_some_and(|named| named.uri != left.uri && (named.duration_ms > 0.0 || named.name != left.name));
        self.left.take_if(|left| other(&left.track));
        let mut position_ms = from.position_ms(now);
        let (shown, context) = match (named, &self.left, &self.offered) {
            (_, Some(left), _) if from.is_connected() && !from.is_loading => {
                position_ms = left.position_ms;
                (Some(left.track.clone()), if from.context_uri.is_some() { &from.context_uri } else { &left.context })
            }
            (None, _, Some(last)) if from.is_connected() => {
                position_ms = last.position_ms;
                (Some(last.track.clone()), &last.context)
            }
            (named, ..) => (named.map(track), if self.strayed { &None } else { &from.context_uri }),
        };
        let uri = shown.as_ref().map(|track| track.uri.as_str());
        let to = &mut state.player;
        if std::mem::take(&mut self.restarted) || uri != self.shown.as_deref() {
            self.shown = uri.map(str::to_owned);
            self.awaiting = from.pending_track.is_some();
            // Onward from whatever number is there: another device's song may have been the last.
            to.generation += 1;
            self.generation = to.generation;
            // What was known about the last song is not known about this one.
            to.liked = None;
            to.lyrics = Lyrics::None;
        }
        // The engine fills in a picked song's details later, under the same generation.
        to.track = shown;
        if self.strayed {
            to.origin = None;
        }
        to.plays_in(context.as_deref());
        to.transport = Transport::from(from);
        to.clock = Clock { position_ms, at: state.now, running: from.is_connected() && from.is_playing };
        to.volume = from.volume as f32;
        to.volume_available = true;
        // Only its own words are changed: a host has things to say here as well.
        let words = notice(from);
        if words != self.said {
            if words.is_some() || to.notice == self.said {
                to.notice.clone_from(&words);
            }
            self.said = words;
        }
        self.published = true;
        self.restlessly(state.now, now);
    }

    fn play(&mut self, play: Play, now: Instant) {
        match play {
            Play::Context { uri, .. } => self.player.play(PlayRequest { context_uri: Some(uri), ..PlayRequest::default() }, None, now),
            Play::InContext { context, track, index } => {
                let request = PlayRequest {
                    context_uri: Some(context),
                    start_uri: Some(track.uri.clone()),
                    start_index: index.and_then(|index| i64::try_from(index).ok()),
                    ..PlayRequest::default()
                };
                self.player.play(request, Some(info(&track)), now)
            }
            Play::Track(track) => {
                let request = PlayRequest { tracks: Some(vec![track.uri.clone()]), ..PlayRequest::default() };
                self.player.play(request, Some(info(&track)), now)
            }
            Play::Among { songs, at, track, .. } => {
                let request = PlayRequest {
                    tracks: Some(songs),
                    start_uri: Some(track.uri.clone()),
                    start_index: i64::try_from(at).ok(),
                    ..PlayRequest::default()
                };
                self.player.play(request, Some(info(&track)), now)
            }
        };
    }
}

impl<E: Engine + 'static> Backend for Spotify<E> {
    fn send(&mut self, state: &mut State, intent: Intent) {
        let now = (self.time)(state.now);
        match intent {
            Intent::Transport(command) => {
                if let (Command::Previous, Some(left)) = (command, &mut self.left) {
                    left.position_ms = 0.0;
                }
                let stands = !self.player.state().is_playing && !self.player.state().is_loading;
                if stands && matches!(command, Command::TogglePlayPause | Command::Resume) {
                    // This computer takes over. The engine says so only once it has.
                    self.elsewhere = false;
                }
                dispatch(&mut self.player, command, now);
            }
            // A scrub aimed at a song that has since given way is dropped.
            Intent::Seek { generation, position_ms } if generation == self.generation => {
                if let Some(left) = &mut self.left {
                    left.position_ms = position_ms;
                }
                self.player.seek(position_ms, now);
            }
            Intent::Volume(level) => {
                self.player.set_volume(f64::from(level));
                if !self.elsewhere {
                    self.moved = Some(level);
                    self.player.keep_volume(f64::from(level));
                }
            }
            Intent::Play(play) => {
                self.begins(now);
                if let Some(on) = state.player.shuffles(play.page(), play.shuffled()) {
                    self.player.set_shuffle(on);
                }
                self.play(play, now);
            }
            Intent::Reconnect => {
                self.player.reconnect_playback(now);
            }
            Intent::SignIn => {
                self.player.log_in(now);
            }
            Intent::DismissNotice => {
                self.player.dismiss_error();
                // A lost connection says so again as long as it is lost.
                self.said = None;
                state.player.notice = None;
            }
            Intent::Seek { .. }
            | Intent::Search(_)
            | Intent::SetLiked { .. }
            | Intent::OpenAlbumOf(_)
            | Intent::Show { .. }
            | Intent::Expect(_)
            | Intent::RefreshConnect(_)
            | Intent::GrantConnect
            | Intent::DisconnectAccount
            | Intent::LogOut
            | Intent::PlayQueued { .. }
            | Intent::Transfer { .. }
            | Intent::PlayHere(_)
            | Intent::SoloistKey(_)
            | Intent::ClientId(_)
            | Intent::HideArtist { .. }
            | Intent::LoadLibrary
            | Intent::LoadRanking
            | Intent::Library(_)
            | Intent::Sleep(_)
            | Intent::Open(_)
            | Intent::YouTube(_)
            | Intent::Genres(_)
            | Intent::FindLyrics
            | Intent::Updates(_) => return,
        }
        self.publish(state, now);
    }

    fn poll(&mut self, state: &mut State) -> bool {
        let news = self.hear(state);
        if news {
            self.show(state);
        }
        news
    }

    fn wake_at(&self) -> Option<f64> {
        self.wake
    }
}
