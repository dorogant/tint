//! How Tint hears the music it plays, so that the backgrounds and the
//! visualizer move with it, and how the equalizer shapes it.
//!
//! The player is a program of its own (Soloist) or a web view with a process of
//! its own. A tap records what that process plays. On the Mac a tap can also
//! keep the process quiet for as long as it is read, and then Tint plays its
//! sound instead, through the equalizer. The quiet ends with the tap: should
//! Tint stop or crash, the player is simply heard again. Windows' can't, and there the
//! player is turned down for as long, and put right by the next Tint after a crash (`gate`). Where neither of the two
//! plays, Spotify's own app may, and that is only listened to.
//!
//! All of it happens on one thread, which sleeps unless a song plays here and
//! something needs its sound: thirty analysis frames a second while the window
//! shows something that moves with the music, fifteen reads a second while it
//! doesn't and the song has a part nobody heard yet (`relief`), and one look a
//! second while the equalizer holds the sound. No test makes a tap or opens an
//! output: they are given a made-up `Desk`.

mod effects;
mod filter;
#[cfg_attr(not(windows), allow(dead_code))]
mod gate;
#[cfg(target_os = "macos")]
mod mac;
mod pump;
mod ring;
#[cfg(windows)]
mod windows;

use crate::youtube::Order;
use filter::{Curve, Filter};
use pump::Pump;
use ring::Reader;
pub use ring::Ring;
use rune::Waker;
use std::any::Any;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tint_audio::Feed;
use tint_song::SpectrumFrame;
use tint_song::relief::Place;
use tint_ui::model::Shaping;
use tint_ui::player::{Clock, Player};
use tint_ui::relief::SharedRelief;
use tint_ui::settings::Voice;

/// Whose sound it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// A program: Soloist, or on Windows the browser behind a web view.
    Process(u32),
    /// The web view in this window. The Mac plays it from a process it doesn't name.
    WebView,
    /// Spotify's own app, should the song on another device be on this computer after all.
    /// On a phone there is nothing to hear.
    Spotify,
}

/// What the window wants of the sound now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wants {
    pub source: Option<Source>,
    /// A song plays, or is about to.
    pub playing: bool,
    /// The player makes sound: it isn't loading still, and isn't turned down to nothing.
    pub sounding: bool,
    /// Something in sight moves with the music.
    pub seen: bool,
    /// Which song: `Player::generation`. One isn't analysed with another's sound.
    pub song: u64,
    /// How often the listener has come back to the window. It may be from where Tint is let hear the player.
    pub returns: u64,
    /// How often a song was jumped in so far. What sounded before a jump says nothing
    /// about what comes after it.
    pub jumps: u64,
    /// Where in the song the player is. None while it stands.
    pub spot: Option<Spot>,
    /// Some of what comes yet in the song was never heard here. It is written down while the sound is read.
    pub lacks: bool,
    /// The playhead shows how loud a song was. What was never heard is listened to then, whether or not
    /// anybody looks: one that knew only what was looked at would hardly ever know a song.
    pub remembers: bool,
    pub equalizer: Voice,
    /// It matters which of the computer's outputs is in use.
    pub outputs: bool,
}

impl Wants {
    /// The sound is needed for the song's own sake.
    fn listens(&self) -> bool {
        self.lacks && self.remembers
    }
}

/// A clock set this far from where it was going, in milliseconds, is a jump in the song.
/// Less is a player that says a little early or late where it is.
const JUMP_MS: f64 = 1_000.0;

/// Where a playing song was at a moment. It has gone on since.
#[derive(Clone, Debug, PartialEq)]
pub struct Spot {
    /// The song's address.
    uri: Arc<str>,
    at: Instant,
    position_ms: f64,
    length_ms: f64,
    /// How far up the player is turned, in percent.
    volume: u8,
}

impl Spot {
    fn place(&self, now: Instant) -> Place {
        let since = now.saturating_duration_since(self.at).as_secs_f64() * 1_000.0;
        Place { end_ms: self.position_ms + since, length_ms: self.length_ms, volume: self.volume }
    }
}

/// Where the song that is on was last said to be. Its clock tells of every jump, whether
/// it was made on Tint's bar, on the site's own page or on a phone.
#[derive(Default)]
struct Course {
    song: u64,
    clock: Option<Clock>,
    jumps: u64,
    spot: Option<Spot>,
}

impl Course {
    fn follow(&mut self, player: &Player, now: f64) -> u64 {
        let length_ms = player.duration_ms();
        let before = self.clock.replace(player.clock).filter(|_| self.song == player.generation);
        self.song = player.generation;
        if let Some(before) = before.filter(|before| *before != player.clock) {
            let off = player.clock.position_ms(now, length_ms) - before.position_ms(now, length_ms);
            self.jumps += u64::from(off.abs() > JUMP_MS);
        }
        let last = self.spot.take().filter(|_| before == Some(player.clock));
        let song = player.track.as_ref().filter(|_| player.clock.running && length_ms > 0.0);
        self.spot = song.map(|track| {
            let volume = (player.volume * 100.0).round() as u8;
            // As it was, unless the clock was set: worked out anew at every poll it would be another each time.
            match last.filter(|last| *last.uri == *track.uri && last.length_ms == length_ms) {
                Some(last) => Spot { volume, ..last },
                None => Spot { uri: track.uri.as_str().into(), at: Instant::now(), position_ms: player.position_ms(now), length_ms, volume },
            }
        });
        self.jumps
    }
}

/// A tap on what a process plays. Dropping it ends it.
pub trait Tap {
    /// Begins to deliver, and with that to keep the process quiet if its sound is taken over.
    /// False when it can't. One that only listens may have begun already.
    fn start(&mut self) -> bool {
        true
    }
    /// Frames a second it delivers.
    fn rate(&self) -> f64;
    /// Deliveries so far with any sound in them. A tap the system gave no
    /// permission starts like any other and delivers silence.
    fn heard(&self) -> u64;
    /// False once it ended by itself.
    fn runs(&self) -> bool {
        true
    }
}

/// One of the computer's outputs: its speakers, or somebody's headphones.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Output {
    /// The system's own name for it, the same whenever it is there.
    pub id: String,
    /// What the listener knows it by.
    pub name: String,
}

pub enum Refused {
    /// The process hasn't opened an audio device yet. It will have by the time
    /// it plays. Windows listens to a process whether or not it has.
    NotYet,
    Failed,
}

/// The web view as the equalizer has it turned down, where the page has to do that itself: Windows
/// keeps one volume for all that any program's web view plays. The sound's thread asks, and the
/// window's tells the page.
#[derive(Default)]
pub struct Hush {
    /// The process that plays for the page. 0 while there is none.
    process: AtomicU32,
    wanted: AtomicBool,
    wake: OnceLock<Waker>,
    /// What the gate asks, and the page alone can answer.
    guard: Arc<gate::Guard>,
}

impl Hush {
    /// Whom to wake when it is asked for.
    pub fn wakes(&self, wake: Waker) {
        let _ = self.wake.set(wake);
    }

    /// Is told who plays for the page, and says at what share of its volume that is to be.
    pub fn order(&self, process: Option<u32>) -> Order {
        self.process.store(process.unwrap_or(0), Ordering::Relaxed);
        if self.wanted.load(Ordering::Acquire) { Order { share: gate::QUIET.into(), question: self.guard.question() } } else { Order { share: 1.0, question: 0 } }
    }

    /// The page is turned down, and `turned` when it wasn't until a moment ago.
    pub fn answer(&self, question: u32, turned: bool) {
        self.guard.answer(question, turned);
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    fn is(&self, process: u32) -> bool {
        self.process.load(Ordering::Relaxed) == process
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    fn want(&self, on: bool) {
        if on {
            self.guard.ask();
        }
        self.wanted.store(on, Ordering::Release);
        self.ring();
    }

    /// Has the window's thread see to it that the page is told.
    fn ring(&self) {
        if let Some(wake) = self.wake.get() {
            wake();
        }
    }
}

/// The computer's sound, as far as Tint touches it.
pub trait Desk: Send {
    /// Records what `process` plays into `feed`, once it is started. Given a ring, the
    /// process is kept quiet meanwhile and its sound goes there too.
    fn tap(&self, process: u32, feed: &Arc<Feed>, taken: Option<&Arc<Ring>>) -> Result<Box<dyn Tap>, Refused>;

    /// Whether a tap can take the sound over at all.
    fn takes_over(&self) -> bool {
        false
    }

    /// The web view's part in that, where it has one.
    fn hush(&self) -> Option<Arc<Hush>> {
        None
    }

    /// Gives `process` its voice back, should an earlier Tint have ended without doing so. False
    /// where that can't have happened.
    fn mend(&self, _process: u32) -> bool {
        false
    }

    /// Plays what comes through `sound` until the answer is dropped. None when it can't.
    fn play(&self, _sound: Reader, _filter: Filter, _rate: f64) -> Option<Box<dyn Any>> {
        None
    }

    /// Where sound goes now. Another answer means headphones came or went, and
    /// a running tap may no longer have the rate it started with.
    fn place(&self) -> u64 {
        0
    }

    /// The output in use.
    fn output(&self) -> Option<Output> {
        None
    }

    /// The process that plays for this window's web view, once it does.
    fn web_player(&self) -> Option<u32> {
        None
    }

    /// The process of Spotify's own app, while it makes sound. None for one that rests, as it
    /// does while a phone plays.
    fn spotify(&self) -> Option<u32> {
        None
    }
}

/// This computer's.
pub fn this_computer() -> Option<Box<dyn Desk>> {
    #[cfg(target_os = "macos")]
    return Some(Box::new(mac::Mac));
    #[cfg(windows)]
    return Some(Box::new(windows::Windows::default()));
}

// MARK: What runs, and whether it should

/// How long the equalizer holds the sound after the player stops. The last of
/// it is still on its way out, and a pause between two songs shouldn't hand the
/// sound back and forth. A tap that only listens is kept for as long once there is
/// nothing to write down.
const LINGER: Duration = Duration::from_secs(3);
/// How long it holds it with nothing set that can be heard, which still costs an output and a
/// delay. A drag goes through there, and so does a listener who compares, and the sound can be
/// heard to change hands.
const FLAT: Duration = Duration::from_secs(30);
const SECOND: Duration = Duration::from_secs(1);
/// How often a player is put right after it has begun a song, a second apart: it takes a moment to open
/// an output, and Windows another to give it the volume it had.
const MENDS: u32 = 3;
/// How soon a player that wasn't playing yet is looked at again.
const SOON: Duration = Duration::from_millis(250);
/// The web view's and Spotify's app are looked for as often for five seconds. By then the one
/// may never be told apart and the other isn't what plays, and each look goes through every
/// program with sound, so they get seldom.
const LOOKS: u32 = 20;
const SELDOM: Duration = Duration::from_secs(4);

/// Seconds of nothing from a player that says it makes sound before it gets its voice
/// back, or before the listener is told that Tint can't hear it: the permission
/// may have been taken away, or never given.
const SILENT: u32 = 10;
/// Less for a player whose silence says more: the web view's is found by guessing, and one
/// not heard yet in this run may be out of reach since the last, as the permission goes
/// with a copy of Tint signed anew.
const SILENT_SOON: u32 = 4;
/// Seconds an output may not ask for sound, and how often it is made anew before it is given up.
const STALLED: u32 = 2;
const REBUILDS: u32 = 2;

/// A tap that runs, and the output its sound goes to when it was taken over.
struct Held {
    process: u32,
    place: u64,
    heard: u64,
    silent: u32,
    turns: usize,
    stalled: u32,
    /// Before the output, so that it goes first: the player is heard again before the output
    /// closes, which takes a while for headphones that have just gone.
    tap: Box<dyn Tap>,
    output: Option<(Arc<Ring>, Box<dyn Any>)>,
}

impl Drop for Held {
    /// Tint is quiet once the player is heard again, or the last of the sound would come twice.
    fn drop(&mut self) {
        if let Some((ring, _)) = &self.output {
            ring.hush();
        }
    }
}

struct Keeper {
    desk: Box<dyn Desk>,
    feed: Arc<Feed>,
    curve: Arc<Curve>,
    wants: Wants,
    /// Counts the songs and the jumps in them: what the analysis remembers of a song ends with either.
    passage: u64,
    held: Option<Held>,
    /// The last moment something played.
    played: Option<Instant>,
    /// The last moment the equalizer was on and did something to the sound.
    curved: Option<Instant>,
    /// The last moment there was something in a song to be written down.
    lacked: Option<Instant>,
    look: Instant,
    /// When a tap that was refused is asked for again, and how often it was.
    retry: Instant,
    refusals: u32,
    /// Soloist's sound has come through a tap on this computer, now or in an
    /// earlier run, so keeping it quiet won't leave silence. The system offers
    /// no way to ask whether it gave the permission.
    known: bool,
    /// The process whose sound came through in this run.
    proven: Option<u32>,
    /// The song in which a player was heard last.
    heard_in: Option<u64>,
    /// Seconds that a player not heard in this run has made sound.
    unheard: u32,
    /// The sound couldn't be taken over, or nothing would open to play it through: the player
    /// keeps its own voice for this song.
    refused: bool,
    /// How often Tint's output stopped asking for sound and was made anew. After a few times
    /// the player keeps its own voice until something changes: each cost seconds of silence.
    rebuilt: u32,
    steady: u32,
    standing: Shaping,
    /// How often the player is still to be put right, and when next.
    mends: u32,
    mend_at: Instant,
    /// The output in use when it last mattered, and when it is looked at again.
    output: Option<Output>,
    output_at: Instant,
}

impl Keeper {
    fn new(desk: Box<dyn Desk>, known: bool, now: Instant) -> Keeper {
        Keeper {
            desk,
            feed: Arc::new(Feed::new()),
            curve: Arc::default(),
            wants: Wants::default(),
            passage: 0,
            held: None,
            played: None,
            curved: None,
            lacked: None,
            look: now,
            retry: now,
            refusals: 0,
            known,
            proven: None,
            heard_in: None,
            unheard: 0,
            refused: false,
            rebuilt: 0,
            steady: 0,
            standing: Shaping::Idle,
            mends: 0,
            mend_at: now,
            output: None,
            output_at: now,
        }
    }

    /// How often the sound is read: for what moves with it in sight, or only to write down how
    /// loud the song is.
    fn reads(&self) -> Option<Duration> {
        let wants = self.held.as_ref().map(|_| &self.wants).filter(|wants| wants.playing)?;
        if wants.seen { Some(Pump::INTERVAL) } else { wants.listens().then_some(Pump::UNSEEN) }
    }

    /// Brings what runs in line with what is wanted. Says when it needs to be
    /// asked again if nothing changes before that.
    fn attend(&mut self, wants: &Wants, now: Instant) -> Option<Instant> {
        if wants.playing && (!self.wants.playing || (wants.source, wants.song) != (self.wants.source, self.wants.song)) {
            (self.mends, self.mend_at) = (MENDS, now);
        }
        let again = self.tend(wants, now);
        let mend = self.mend(now);
        let again = [again, mend].into_iter().flatten().min();
        if !wants.outputs {
            return again;
        }
        if now >= self.output_at {
            self.output_at = now + SECOND;
            // None as one goes and before the next has come.
            self.output = self.desk.output().or(self.output.take());
        }
        Some(again.map_or(self.output_at, |again| again.min(self.output_at)))
    }

    /// Nobody but this computer's own player was ever turned down, and while the equalizer has it, it is to be.
    fn mend(&mut self, now: Instant) -> Option<Instant> {
        let Some(Source::Process(process)) = self.wants.source.filter(|_| self.wants.playing) else { return None };
        if self.mends == 0 || self.held.as_ref().is_some_and(|held| held.output.is_some()) {
            return None;
        }
        if now >= self.mend_at {
            self.mends = if self.desk.mend(process) { self.mends - 1 } else { 0 };
            self.mend_at = now + SECOND;
        }
        (self.mends > 0).then_some(self.mend_at)
    }

    fn tend(&mut self, wants: &Wants, now: Instant) -> Option<Instant> {
        if self.wants.playing || wants.playing {
            self.played = Some(now);
        }
        if self.wants.equalizer.shapes() || wants.equalizer.shapes() {
            self.curved = Some(now);
        }
        if self.wants.listens() || wants.listens() {
            self.lacked = Some(now);
        }
        let starts = wants.playing && !self.wants.playing;
        if wants.source != self.wants.source {
            // The other player's sound is nobody's any more.
            self.held = None;
            self.unheard = 0;
        }
        // A tap from before the listener let Tint hear the player may stay as deaf as it
        // was, and nothing tells when they have. So each song gets one of its own until
        // something is heard, and so does whoever comes back to the window. Nobody hears it
        // change: such a tap only listens.
        let anew = wants.song != self.wants.song || wants.returns != self.wants.returns;
        if anew && self.unheard > 0 && self.held.as_ref().is_some_and(|held| held.output.is_none()) {
            self.held = None;
        }
        if starts || wants.equalizer.on != self.wants.equalizer.on || wants.source != self.wants.source {
            self.rebuilt = 0;
        }
        // Songs that follow each other without a gap never start in that sense, and each is
        // worth a try of its own.
        if starts || wants.equalizer.on != self.wants.equalizer.on || wants.source != self.wants.source || wants.song != self.wants.song {
            (self.refused, self.retry, self.refusals) = (false, now, 0);
        }
        if (wants.song, wants.jumps) != (self.wants.song, self.wants.jumps) {
            self.passage += 1;
            self.feed.reset();
        }
        let curve_moved = wants.equalizer != self.wants.equalizer;
        self.wants = wants.clone();

        let lingers = self.played.is_some_and(|played| now < played + LINGER);
        // What only lingers has to be let go in time.
        let end = self.played.map(|played| played + LINGER).filter(|_| !wants.playing);
        let by = |wait: Instant| Some(end.map_or(wait, |end| wait.min(end)));
        // The equalizer is for Tint's own two players. Spotify's app isn't Tint's to keep quiet:
        // while it plays the equalizer stands idle, and nothing is waited for.
        let ours = wants.source != Some(Source::Spotify);
        let curved = wants.equalizer.on && self.curved.is_some_and(|curved| now < curved + FLAT);
        let shaping = curved && ours && self.desk.takes_over() && (wants.playing || lingers);
        let seeing = wants.playing && wants.seen;
        // What the next song lacks is known a moment after it has begun. A tap that is there is kept
        // meanwhile, and none is made for it.
        let lately = self.held.is_some() && self.lacked.is_some_and(|lacked| now < lacked + LINGER);
        let listening = wants.playing && (wants.listens() || lately);
        let Some(source) = wants.source.filter(|_| shaping || seeing || listening) else {
            self.rest();
            return None;
        };
        let Some(process) = self.find(source, now) else {
            self.rest();
            // Nobody makes a sound here, which is nothing the listener could allow.
            self.unheard = 0;
            self.standing = if shaping { Shaping::Waiting } else { Shaping::Idle };
            return by(self.retry);
        };
        if now >= self.look {
            self.look = now + SECOND;
            self.look_over(process);
        }
        if curve_moved && let Some(held) = &self.held {
            self.curve.set(&self.wants.equalizer, held.tap.rate());
        }
        self.aim(process, shaping && !self.refused && self.rebuilt <= REBUILDS && self.trusts(process), now);
        if self.feed.is_enabled() != self.reads().is_some() {
            self.feed.set_enabled(self.reads().is_some());
        }
        self.standing = match &self.held {
            _ if !shaping => Shaping::Idle,
            Some(held) if held.output.is_some() => Shaping::On,
            _ => Shaping::Waiting,
        };
        by(if self.held.is_none() { self.look.min(self.retry) } else { self.look })
    }

    /// The process that plays for `source`. One that has to be looked for is looked for once a
    /// second while it is heard: WebKit may have started another, and Spotify's app may have
    /// ended or gone quiet. When there is none, `retry` says when to look again.
    fn find(&mut self, source: Source, now: Instant) -> Option<u32> {
        if let Source::Process(process) = source {
            return Some(process);
        }
        match &self.held {
            Some(held) if now < self.look => return Some(held.process),
            None if now < self.retry => return None,
            _ => {}
        }
        let found = if source == Source::Spotify { self.desk.spotify() } else { self.desk.web_player() };
        if found.is_none() {
            self.refusals += 1;
            self.retry = now + if self.refusals < LOOKS { SOON } else { SELDOM };
        }
        found
    }

    /// Nothing is wanted: nothing runs.
    fn rest(&mut self) {
        self.held = None;
        self.feed.set_enabled(false);
        self.standing = Shaping::Idle;
    }

    fn trusts(&self, process: u32) -> bool {
        self.proven == Some(process) || (self.known && matches!(self.wants.source, Some(Source::Process(_))))
    }

    /// The player has made sound for a while and Tint has heard none of it.
    fn deaf(&self) -> bool {
        self.unheard >= SILENT
    }

    fn trust(&mut self, process: u32, heard: bool) {
        self.proven = heard.then_some(process);
        if matches!(self.wants.source, Some(Source::Process(_))) {
            self.known = heard;
        }
    }

    /// Has the tap run on `process`, taking its sound over or only listening.
    fn aim(&mut self, process: u32, take: bool, now: Instant) {
        if self.held.as_ref().is_some_and(|held| held.process == process && held.output.is_some() == take) {
            return;
        }
        if self.held.take().is_none() && now < self.retry {
            return;
        }
        // Before the tap starts, or its first deliveries are thrown away as an earlier song's.
        self.feed.reset();
        match self.open(process, take) {
            Ok(held) => {
                self.refusals = 0;
                self.look = now + SECOND;
                self.held = Some(held);
            }
            // It can't be taken over, but perhaps it can be heard.
            Err(Refused::Failed) if take => {
                self.refused = true;
                self.aim(process, false, now);
            }
            Err(refused) => {
                self.refusals += 1;
                self.retry = now + match refused {
                    Refused::NotYet => SOON,
                    Refused::Failed => SECOND * (1 << self.refusals.min(5)),
                };
            }
        }
    }

    /// A tap on `process` that runs, with the output for one that takes its sound over. That is
    /// open before the tap starts and the player falls quiet: headphones may take a second to
    /// open, and one that never does leaves the player as it was.
    fn open(&self, process: u32, take: bool) -> Result<Held, Refused> {
        // Asked before the tap is made, which takes a while: headphones that come meanwhile
        // are then noticed at the next look, or it would run on at the rate of the old ones.
        let place = self.desk.place();
        let ring = take.then(Ring::new);
        let mut tap = self.desk.tap(process, &self.feed, ring.as_ref())?;
        let output = match ring {
            None => None,
            Some(ring) => {
                self.curve.set(&self.wants.equalizer, tap.rate());
                let filter = Filter::new(self.curve.clone(), tap.rate());
                let output = self.desk.play(ring.reader(), filter, tap.rate()).ok_or(Refused::Failed)?;
                Some((ring, output))
            }
        };
        if !tap.start() {
            return Err(Refused::Failed);
        }
        let turns = output.as_ref().map_or(0, |(ring, _)| ring.turns());
        Ok(Held { process, place, heard: tap.heard(), silent: 0, turns, stalled: 0, tap, output })
    }

    /// Once a second while a tap runs: whether it still hears, and the ways
    /// keeping a player quiet could leave silence.
    fn look_over(&mut self, process: u32) {
        let Some(held) = self.held.as_mut().filter(|held| held.process == process) else { return };
        if !held.tap.runs() || held.place != self.desk.place() {
            // Its end, or new headphones: taken over afresh, at their rate.
            self.held = None;
            (self.refused, self.rebuilt) = (false, 0);
            return;
        }
        let heard = held.tap.heard();
        let sounded = heard != std::mem::replace(&mut held.heard, heard);
        let taken = held.output.is_some();
        held.silent = if sounded || !taken || !self.wants.sounding { 0 } else { held.silent + 1 };
        let proven = self.proven == Some(process);
        let limit = if proven && self.wants.source != Some(Source::WebView) { SILENT } else { SILENT_SOON };
        let deaf = held.silent >= limit;
        let stalled = match &held.output {
            Some((ring, _)) => {
                let turns = ring.turns();
                held.stalled = if std::mem::replace(&mut held.turns, turns) == turns { held.stalled + 1 } else { 0 };
                held.stalled >= STALLED
            }
            None => false,
        };
        if sounded {
            self.unheard = 0;
            self.heard_in = Some(self.wants.song);
            self.trust(process, true);
        } else {
            if self.wants.sounding && !proven {
                // A song that was heard may have a minute of silence in it, so only a second of that counts. A permission
                // taken away is told of in the next song, which that second gives a tap of its own.
                self.unheard = if self.heard_in == Some(self.wants.song) { 1 } else { self.unheard + 1 };
            }
            if deaf {
                self.trust(process, false);
            }
        }
        if stalled {
            self.held = None;
            self.rebuilt += 1;
            self.steady = 0;
        } else if taken {
            self.steady += 1;
            if self.steady >= 30 {
                self.rebuilt = 0;
            }
        }
    }
}

// MARK: The thread it happens on

#[derive(Default)]
struct Inbox {
    wants: Wants,
    changed: bool,
    quit: bool,
}

#[derive(Default)]
struct Shared {
    inbox: Mutex<Inbox>,
    bell: Condvar,
    standing: AtomicU8,
    deaf: AtomicBool,
    /// The output in use, until the interface was told of it.
    moved: Mutex<Option<Output>>,
}

/// Where what is heard goes, and what must be remembered of it.
pub struct Ears {
    /// Thirty times a second while there is something to hear and somebody to see it, on the
    /// sound's own thread.
    pub hear: Box<dyn FnMut(SpectrumFrame) + Send>,
    /// How loud the parts of the song that is on are.
    pub relief: SharedRelief,
    /// Whether the system lets Tint hear its player, when that was found out.
    pub remember: Box<dyn FnMut(bool) + Send>,
    /// What was last remembered.
    pub known: bool,
    pub wake: Waker,
}

/// The sound's thread, as the interface has it. Dropping it ends everything.
pub struct Sound {
    shared: Arc<Shared>,
    sent: Wants,
    course: Course,
    worker: Option<JoinHandle<()>>,
}

impl Sound {
    pub fn new(desk: Box<dyn Desk>, ears: Ears) -> Sound {
        let shared = Arc::new(Shared::default());
        let theirs = shared.clone();
        let worker = std::thread::Builder::new().name("sound".into()).spawn(move || run(desk, ears, &theirs)).ok();
        Sound { shared, sent: Wants::default(), course: Course::default(), worker }
    }

    /// How often a song was jumped in so far, and where in the one that is on the player is. To be
    /// asked at every poll.
    pub fn follow(&mut self, player: &Player, now: f64) -> (u64, Option<Spot>) {
        (self.course.follow(player, now), self.course.spot.clone())
    }

    /// Says what is wanted now. Cheap to say again.
    pub fn want(&mut self, wants: Wants) {
        if wants == self.sent {
            return;
        }
        self.sent = wants.clone();
        let mut inbox = self.shared.inbox.lock().unwrap_or_else(PoisonError::into_inner);
        (inbox.wants, inbox.changed) = (wants, true);
        self.shared.bell.notify_one();
    }

    /// Whether the equalizer is really shaping the sound.
    pub fn standing(&self) -> Shaping {
        match self.shared.standing.load(Ordering::Relaxed) {
            1 => Shaping::Waiting,
            2 => Shaping::On,
            _ => Shaping::Idle,
        }
    }

    /// The output in use, once for each time it is another than before.
    pub fn moved(&self) -> Option<Output> {
        self.shared.moved.lock().unwrap_or_else(PoisonError::into_inner).take()
    }

    /// Whether the player has been playing for a while with none of it heard.
    pub fn is_deaf(&self) -> bool {
        self.shared.deaf.load(Ordering::Relaxed)
    }
}

/// How long its thread is given to let go of the player's sound.
const ENDING: Duration = Duration::from_secs(2);

impl Drop for Sound {
    fn drop(&mut self) {
        self.shared.inbox.lock().unwrap_or_else(PoisonError::into_inner).quit = true;
        self.shared.bell.notify_one();
        let Some(worker) = self.worker.take() else { return };
        let began = Instant::now();
        // It ends within a millisecond, unless the system's sound keeps one of its calls. Then
        // the program goes without it, and what it held goes with the program.
        while !worker.is_finished() && began.elapsed() < ENDING {
            std::thread::sleep(Duration::from_millis(1));
        }
        if worker.is_finished() {
            let _ = worker.join();
        }
    }
}

/// Behind by more than this the sound is counted afresh. The computer may have
/// slept, and an hour of reads would all come due at once.
const LATE: Duration = Duration::from_millis(500);

/// When the sound is read. The analysis counts its frames to find the tempo, so each is timed
/// from the first and not from the one before: late ones don't add up.
struct Beat {
    since: Instant,
    count: u32,
    every: Duration,
}

impl Beat {
    fn new(every: Duration) -> Beat {
        Beat { since: Instant::now(), count: 1, every }
    }

    fn due(&self) -> Instant {
        self.since + self.every * self.count
    }
}

fn run(desk: Box<dyn Desk>, mut ears: Ears, shared: &Shared) {
    let mut keeper = Keeper::new(desk, ears.known, Instant::now());
    let mut pump = Pump::new();
    let mut wants = Wants::default();
    let mut output = None;
    let mut attend: Option<Instant> = None;
    let mut beat: Option<Beat> = None;
    loop {
        let due = [attend, beat.as_ref().map(Beat::due)].into_iter().flatten().min();
        let changed = {
            let mut inbox = shared.inbox.lock().unwrap_or_else(PoisonError::into_inner);
            loop {
                if inbox.quit {
                    return;
                }
                if inbox.changed {
                    inbox.changed = false;
                    wants = inbox.wants.clone();
                    break true;
                }
                let left = due.map(|due| due.saturating_duration_since(Instant::now()));
                inbox = match left {
                    Some(Duration::ZERO) => break false,
                    Some(left) => shared.bell.wait_timeout(inbox, left).unwrap_or_else(PoisonError::into_inner).0,
                    None => shared.bell.wait(inbox).unwrap_or_else(PoisonError::into_inner),
                };
            }
        };
        let now = Instant::now();
        if changed || attend.is_some_and(|due| now >= due) {
            attend = keeper.attend(&wants, now);
            beat = keeper.reads().map(|every| beat.filter(|beat| beat.every == every).unwrap_or_else(|| Beat::new(every)));
            if keeper.known != ears.known {
                ears.known = keeper.known;
                (ears.remember)(keeper.known);
            }
            if keeper.output != output {
                output.clone_from(&keeper.output);
                shared.moved.lock().unwrap_or_else(PoisonError::into_inner).clone_from(&output);
                (ears.wake)();
            }
            let standing = match keeper.standing {
                Shaping::Idle => 0,
                Shaping::Waiting => 1,
                Shaping::On => 2,
            };
            let deaf = keeper.deaf();
            // Both are swapped whatever became of the first.
            if (shared.standing.swap(standing, Ordering::Relaxed), shared.deaf.swap(deaf, Ordering::Relaxed)) != (standing, deaf) {
                (ears.wake)();
            }
        }
        if let Some(beat) = &mut beat {
            let now = Instant::now();
            if now >= beat.due() {
                pump.read(&keeper.feed, keeper.passage);
                if let Some(spot) = wants.spot.as_ref().filter(|_| wants.lacks && wants.sounding) {
                    ears.relief.add(&spot.uri, |relief| pump.listen(wants.song, spot.place(now), relief));
                }
                if wants.seen {
                    (ears.hear)(pump.frame());
                }
                if now - beat.due() > LATE {
                    *beat = Beat::new(beat.every);
                } else {
                    beat.count += 1;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
