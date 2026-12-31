//! Playback as the interface shows it: a snapshot a backend keeps up to date, and
//! the controls that read it. The views send `Intent`s and wait for the snapshot
//! to change; none of them decides that a click worked.

pub(crate) mod advert;
pub mod bar;
pub mod notice;
pub mod progress;
pub mod volume;
pub mod wave;

use crate::model::{Library, Lyrics, Play, Track};
use crate::navigation::Service;
use crate::transport::{Playback, Repeat, Transport};
use std::sync::Arc;

/// Where the song is, without a timer: a position, when it was read, and whether
/// it moves. Arithmetic only, so anything may ask every frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clock {
    /// Where the song was at `at`, in milliseconds.
    pub position_ms: f64,
    /// The app clock (the seconds `poll` and `Tx::clock` give) the position was read at.
    pub at: f64,
    pub running: bool,
}

impl Clock {
    pub const STOPPED: Clock = Clock { position_ms: 0.0, at: 0.0, running: false };

    /// Held inside the song. A song reported with no length (0) has nothing to
    /// hold it to and runs on, as in the Rust player (`PlayerState::position_ms`).
    pub fn position_ms(&self, now: f64, duration_ms: f64) -> f64 {
        let elapsed = if self.running { (now - self.at) * 1000.0 } else { 0.0 };
        let position = (self.position_ms + elapsed).max(0.0);
        if duration_ms > 0.0 { position.min(duration_ms) } else { position }
    }
}

/// Why playback's connection is down.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Disconnect {
    /// The engine waits to be picked in Spotify's Devices menu, under this name.
    Pairing { device: String },
    /// The saved login was not accepted. `message` is the engine's, or empty.
    Rejected { message: String },
    Lost,
}

/// A recoverable trouble shown above the player without covering the library.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    /// Playback had connected and no longer is.
    Disconnected { reason: Disconnect },
    /// What the engine said about the song it could not play.
    Error(String),
    Message(String),
}

/// Songs that were started here as a list, and the page they are from.
#[derive(Clone)]
pub struct Origin {
    pub page: String,
    pub songs: Vec<String>,
}

pub struct Player {
    pub transport: Transport,
    /// The song to show: the one just picked, until the engine has loaded it.
    pub track: Option<Track>,
    /// Goes up every time a song starts, the same song again included. A scrub or
    /// a reply aimed at an earlier number is for a song that is no longer there.
    pub generation: u64,
    pub clock: Clock,
    /// 0 to 1.
    pub volume: f32,
    pub volume_available: bool,
    /// What a service with a like of its own (YouTube Music's page) says of this
    /// song, None until it has. Where Spotify's songs are kept is `State::saved`.
    pub liked: Option<bool>,
    /// The playlist, album or artist the song plays from, where that is known.
    pub context: Option<String>,
    /// What a list was last started from here. Spotify names nothing its songs play from.
    pub origin: Option<Arc<Origin>>,
    /// The song plays from that list, and from nothing Spotify has a name for.
    pub listed: bool,
    /// The playlist, album or artist whose own Shuffle turned shuffle on. It is over with that list.
    pub shuffled: Option<String>,
    /// Which service the playing song comes from, whichever library is open.
    pub service: Service,
    pub notice: Option<Notice>,
    /// The playing song's words.
    pub lyrics: Lyrics,
}

impl Default for Player {
    fn default() -> Player {
        Player {
            transport: Transport { playback: Playback::Unavailable, shuffle: Some(false), repeat: Repeat::Off },
            track: None,
            generation: 0,
            clock: Clock::STOPPED,
            volume: 0.6,
            volume_available: true,
            liked: None,
            context: None,
            origin: None,
            listed: false,
            shuffled: None,
            service: Service::Spotify,
            notice: None,
            lyrics: Lyrics::None,
        }
    }
}

impl Player {
    /// Nobody plays any more. The count of songs goes on, or a reply about the
    /// last song could be taken for one about the next. And the list that was started
    /// here may play on, once the bar is Spotify's again.
    pub fn clear(&mut self) {
        let (origin, shuffled) = (self.origin.take(), self.shuffled.take());
        *self = Player { generation: self.generation + 1, origin, shuffled, ..Player::default() };
    }

    /// What a start on `page` makes of shuffle, None where it stays as it is. The page's own buttons say it (`asked`), and
    /// their Shuffle is for that page's list alone: whatever is started elsewhere goes in order again. Where shuffle was on
    /// by the listener's own hand it stays on, and a page's Shuffle takes nothing from that.
    pub fn shuffles(&mut self, page: Option<&str>, asked: Option<bool>) -> Option<bool> {
        let of_a_page = self.shuffled.is_some();
        let on = asked.or_else(|| (of_a_page && self.shuffled.as_deref() != page).then_some(false))?;
        let own = self.transport.shuffle == Some(true) && !of_a_page;
        self.shuffled = page.filter(|_| on && !own).map(str::to_owned);
        Some(on)
    }

    /// Whether `play` is to be mixed, before `shuffles` notes it.
    pub fn goes_shuffled(&self, play: &Play) -> bool {
        let stays = || self.transport.shuffle == Some(true) && self.shuffled.as_deref().is_none_or(|of| play.page() == Some(of));
        play.shuffled().unwrap_or_else(stays)
    }

    /// Notes what the song on the player plays from: `named` by Spotify, or else the page it was started from
    /// in a list.
    pub fn plays_in(&mut self, named: Option<&str>) {
        let on = |origin: &&Arc<Origin>| self.track.as_ref().is_some_and(|track| origin.songs.contains(&track.uri));
        let page = named.map(Library::named).or_else(|| self.origin.as_ref().filter(on).map(|origin| origin.page.as_str()));
        self.context = page.map(str::to_owned);
        self.listed = named.is_none() && self.context.is_some();
    }

    pub fn duration_ms(&self) -> f64 {
        let length = self.track.as_ref().map_or(0.0, |track| track.duration_ms);
        if (0.0..u64::MAX as f64).contains(&length) { length } else { 0.0 }
    }

    pub fn position_ms(&self, now: f64) -> f64 {
        self.clock.position_ms(now, self.duration_ms())
    }

    /// For the playlist, album or artist the song on the player comes from, whether it sounds: its button is the
    /// player's own then, and pauses or goes on. `None` for all others, whose button starts them.
    pub fn plays_from(&self, context: &str) -> Option<bool> {
        let here = self.context.as_deref() == Some(context) && self.transport.playback != Playback::Unavailable;
        here.then_some(self.transport.playback == Playback::Playing)
    }

    /// Whether `uri` is the song that is sounding now: what a row lights up for.
    pub fn is_playing(&self, uri: &str) -> bool {
        self.transport.playback == Playback::Playing && self.track.as_ref().is_some_and(|track| track.uri == uri)
    }
}
