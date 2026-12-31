//! What is sent to Spotify's player. One thread sends the commands in the order they
//! were given. Another asks, in the order it was asked: for the Queue and Devices
//! panel, for what is playing, and for which of the songs in sight are liked. An answer
//! can take as long as a request is allowed to, and Pause doesn't wait for it.

use crate::catalog;
use crate::remote::{Control, Remote, Snapshot};
use crate::session::Queued;
use chrono::{DateTime, TimeDelta, TimeZone, Timelike};
use rune::Waker;
use std::collections::HashSet;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Duration;
use tint_ui::app::State;
use tint_ui::model::{ConnectSection, Device, Track};
use tint_ui::player::notice::NO_DEVICE;
use tint_ui::transport::Transport;
use tint_web::{ApiError, Client, Connect, ConnectLoaded, ConnectRequest, LikedCheck, Offset, PlaybackQueue, PlaybackStart};

pub fn message(error: &ApiError) -> String {
    match error {
        // Who hands out the tokens is down or busy. The sign-in is as good as it was.
        ApiError::Token { status: status @ (429 | 500..), .. } => format!("Spotify returned HTTP {status}. Try again."),
        ApiError::NotAuthorized | ApiError::Token { .. } => "Spotify authorization expired. Reconnect Spotify.".into(),
        ApiError::Http { status: 403, .. } => "Spotify refused access. Check your account and developer app permissions.".into(),
        ApiError::Http { status: 404, .. } => "Spotify couldn't find that item or device. Refresh and try again.".into(),
        ApiError::Http { status, .. } => format!("Spotify returned HTTP {status}. Try again."),
        ApiError::RateLimited { retry_after } => limit(*retry_after, chrono::Local::now()),
        ApiError::Cancelled => "Playback changed. Refresh and try again.".into(),
        ApiError::Decode(_) => "Spotify returned an unexpected response.".into(),
        ApiError::Network(_) => "Couldn't reach Spotify. Check the connection and try again.".into(),
    }
}

/// What is said when Spotify wants to be left alone for `wait` seconds from `now`. It is half a
/// minute mostly, and was ten hours after a day of many starts. A long wait is said as the time
/// it ends, which stays right for as long as it is shown.
fn limit<Zone: TimeZone>(wait: f64, now: DateTime<Zone>) -> String {
    let seconds = wait.ceil().clamp(2.0, 86_400.0) as i64;
    if seconds < 120 {
        return format!("Spotify's request limit was reached. Try again in {seconds} seconds.");
    }
    // The whole minute after it: a moment too early it would be refused again.
    let at = now + TimeDelta::seconds(seconds + 59);
    format!("Spotify's request limit was reached. Try again at {:02}:{:02}.", at.hour(), at.minute())
}

/// The same for a command to the player, where Spotify's 404 means no device is
/// active and its 403 that the account or the device doesn't take commands.
pub fn player_message(error: &ApiError) -> String {
    match error {
        ApiError::Http { message, .. } if message == SILENT => "Couldn't switch to that device. Check that it is on and try again.".into(),
        ApiError::Http { status: 404, .. } => NO_DEVICE.into(),
        ApiError::Http { status: 403, .. } => "Spotify refused that. Controlling playback needs Premium, and some devices don't allow it.".into(),
        other => message(other),
    }
}

pub enum Job {
    Panel(u64, ConnectRequest),
    Transfer(u64, String),
    /// `last` is the device that was active last, for when none is. Here and below.
    Queue { ticket: u64, selected: Selection, last: Option<String> },
    /// `fallback` is tried when Spotify answers that it can't start `start`. `there` is how
    /// the active device stood when it was last looked at, if there was one.
    Play { start: PlaybackStart, fallback: Option<PlaybackStart>, shuffle: Option<bool>, there: Option<Transport>, last: Option<String> },
    Control(String, Control),
    /// A command while no device is active. The one that was last is made active again for
    /// it. `shown` is the song on the bar and how to start it there, for a Play on a device
    /// that has another by now.
    Wake { device: Option<String>, control: Control, shown: Option<(Track, PlaybackStart)> },
    /// Puts a song after the one that plays, which the listener asked for and is told of.
    LineUp(String, String),
    Volume(String, u32),
    Read(u64),
    /// Where the account was when this computer took over.
    Left,
    /// What comes after the song that is on: the question of this number.
    Ahead(u64),
    LikedCheck(LikedCheck),
}

pub enum Reply {
    Panel(u64, Result<ConnectLoaded, ApiError>),
    /// To which device as well.
    Transferred(u64, String, Result<(), ApiError>),
    Queued(u64, Result<(), ApiError>),
    Played(Result<(), ApiError>),
    Controlled(Result<(), ApiError>),
    /// Nothing says which of several devices this command is for, or a start where there is none.
    Several(Option<Control>),
    LinedUp(Result<(), ApiError>),
    Volume(Result<(), ApiError>),
    Read(u64, Result<Option<Box<Snapshot>>, ApiError>),
    Left(Result<Option<Box<Snapshot>>, ApiError>),
    Ahead(u64, Result<Queued, ApiError>),
    LikedCheck(LikedCheck, Result<Vec<(String, bool)>, ApiError>),
}

/// The upcoming song that was pressed, with the queue as it stood: if the queue
/// has changed by the time Spotify is asked, the press was for another list.
pub struct Selection {
    current: Option<String>,
    tracks: Vec<String>,
    position: usize,
}

impl Selection {
    fn new(state: &State, position: usize) -> Option<Self> {
        if !state.can_play_queued(position) {
            return None;
        }
        let queue = &state.connect.queue;
        Some(Self {
            current: state.connect.current.as_ref().map(|track| track.uri.clone()),
            tracks: queue.iter().filter(|track| track.playable).map(|track| track.uri.clone()).collect(),
            position: queue[..position].iter().filter(|track| track.playable).count(),
        })
    }

    fn playback(self, fresh: PlaybackQueue) -> Result<PlaybackStart, ApiError> {
        let (current, queue) = songs(fresh);
        if current.map(|track| track.uri) != self.current || queue.iter().filter(|track| track.playable).map(|track| &track.uri).ne(&self.tracks) {
            return Err(ApiError::Cancelled);
        }
        Ok(self.start())
    }

    fn start(self) -> PlaybackStart {
        PlaybackStart { context_uri: None, uris: Some(self.tracks), offset: Some(Offset { position: Some(self.position), uri: None }), position_ms: None }
    }
}

fn songs(queue: PlaybackQueue) -> (Option<Track>, Vec<Track>) {
    let song = |track: &tint_web::Track| !track.is_local && track.is_catalog_track();
    let current = queue.currently_playing.as_ref().filter(|track| song(track)).map(catalog::track);
    let upcoming = queue.queue.iter().filter(|track| song(track)).take(Connect::QUEUE_SHOWN).map(catalog::track).collect();
    (current, upcoming)
}

/// What Spotify's words are in `target`'s own 404, where there are several devices to choose from.
const SEVERAL: &str = "several devices";

/// The device a start goes to, and whether it is active: the active one, or the one that was
/// last, or the only one there is. With several and none of these the listener has to choose.
fn target(client: &Client, last: Option<&str>) -> Result<(String, bool), ApiError> {
    let listed = client.playback_devices()?.into_iter().filter(|device| !device.is_restricted);
    let usable: Vec<(String, bool)> = listed.filter_map(|device| Some((device.id.filter(|id| !id.is_empty())?, device.is_active))).collect();
    let active = usable.iter().find(|(_, active)| *active);
    let chosen = active.or_else(|| usable.iter().find(|(id, _)| Some(id.as_str()) == last)).or_else(|| usable.first().filter(|_| usable.len() == 1));
    chosen.cloned().ok_or_else(|| ApiError::Http { status: 404, message: if usable.is_empty() { String::new() } else { SEVERAL.into() } })
}

/// And in the answer to a move to a device that was picked and couldn't be reached. Spotify says 404 of one that has gone
/// since the list was made. Of a computer that was on it said 500 once, and yes half an hour later.
const SILENT: &str = "a device that doesn't answer";

fn is_choice(error: &ApiError) -> bool {
    matches!(error, ApiError::Http { message, .. } if message == SEVERAL)
}

/// Starts something where the music is. Which device that is Spotify knows, so it isn't asked
/// first, and shuffle is only told what it doesn't stand at: a song that was pressed is one
/// request and no longer two, a list one and no longer three.
fn begin_there(client: &Client, remote: &mut Remote, start: &PlaybackStart, shuffle: Option<bool>, there: Transport) -> Result<(), ApiError> {
    if let Some(on) = shuffle.filter(|on| there.shuffle != Some(*on)) {
        match remote.control(client, None, Control::Shuffle(on)) {
            Err(error) if is_gone(&error) => return Err(error),
            // A device that can't shuffle still starts the list.
            _ => {}
        }
    }
    remote.start(client, start)
}

/// Starts something on a device found for it. Starting wakes one, and one that hears nothing
/// before it is active is made so first. `start` is told whether it is awake.
fn begin(client: &Client, remote: &mut Remote, last: Option<&str>, start: impl Fn(&mut Remote, &str, bool) -> Result<(), ApiError>) -> Result<(), ApiError> {
    let (id, active) = target(client, last)?;
    match start(remote, &id, active) {
        Err(error) if !active && is_gone(&error) => {
            let (id, _) = wake(client, remote, Some(id))?;
            start(remote, &id, true)
        }
        answer => answer,
    }
}

/// How often a device that was made the active one is asked whether it is, and how long
/// apart. Spotify says yes to that before it has done it.
const LOOKS: usize = 6;
const APART: Duration = Duration::from_millis(250);

fn is_gone(error: &ApiError) -> bool {
    error.status() == Some(404)
}

/// Makes `device` the active one again, or the only one there is when that has gone, and
/// waits for it to be. Returns its ID and what it has on by then.
fn wake(client: &Client, remote: &mut Remote, device: Option<String>) -> Result<(String, Option<Snapshot>), ApiError> {
    let known = device.map(|id| client.transfer(&id).map(|()| id));
    let id = match known {
        // It is listed and can't be reached (`SILENT`). Where the music goes instead isn't for Tint to say.
        Some(Err(ApiError::Http { status: 500.., .. })) => return Err(ApiError::Http { status: 404, message: SEVERAL.into() }),
        Some(Err(error)) if !is_gone(&error) => return Err(error),
        Some(Ok(id)) => id,
        _ => {
            let (id, _) = target(client, None)?;
            client.transfer(&id)?;
            id
        }
    };
    for look in 0..LOOKS {
        if look > 0 {
            thread::sleep(APART);
        }
        match remote.read(client) {
            Ok(Some(seen)) if seen.is_on(&id) => return Ok((id, Some(seen))),
            Ok(_) => {}
            // It may be awake all the same, and the command says so if it isn't.
            Err(_) => break,
        }
    }
    Ok((id, None))
}

/// Sends a command to the device that was active when it was last looked at. It may have
/// been left alone for so long since that it has to be woken.
fn command(client: &Client, remote: &mut Remote, id: &str, control: Control) -> Result<(), ApiError> {
    match remote.control(client, Some(id), control.clone()) {
        Err(error) if is_gone(&error) => {
            let (id, _) = wake(client, remote, Some(id.to_owned()))?;
            remote.control(client, Some(&id), control)
        }
        answer => answer,
    }
}

impl Job {
    fn execute(self, clients: &Clients, remote: &mut Remote) -> Reply {
        let client = &clients.player;
        match self {
            Self::Panel(ticket, request) => {
                let asks = if request.section() == tint_web::ConnectSection::Queue { &clients.queue } else { client };
                Reply::Panel(ticket, request.run(asks))
            }
            Self::Transfer(ticket, id) => {
                let answer = client.transfer(&id).map_err(|error| match error {
                    ApiError::Http { status: status @ (404 | 500..), .. } => ApiError::Http { status, message: SILENT.into() },
                    error => error,
                });
                Reply::Transferred(ticket, id, answer)
            }
            Self::Queue { ticket, selected, last } => Reply::Queued(
                ticket,
                (|| {
                    let (mut id, active) = target(client, last.as_deref())?;
                    if !active {
                        // Spotify knows the queue of an active device only.
                        id = wake(client, remote, Some(id))?.0;
                    }
                    let playback = selected.playback(clients.queue.playback_queue()?)?;
                    client.start_playback(&playback, &id)
                })(),
            ),
            Self::Play { start, fallback, shuffle, there, last } => {
                let answer = match there.map(|there| begin_there(client, remote, &start, shuffle, there)) {
                    // No device was active, or none is any more. Or it can't start that. Or looking
                    // has been too much for Spotify, which `client` was not told.
                    None | Some(Err(ApiError::Http { status: 400 | 404, .. } | ApiError::RateLimited { .. })) => begin(client, remote, last.as_deref(), |remote, id, awake| {
                        if let Some(shuffle) = shuffle {
                            let _ = remote.control(client, Some(id), Control::Shuffle(shuffle));
                        }
                        match (client.start_playback(&start, id), &fallback) {
                            // One that sleeps says 404 to everything.
                            (Err(ApiError::Http { status, .. }), Some(fallback)) if status == 400 || status == 404 && awake => {
                                client.start_playback(fallback, id)
                            }
                            (result, _) => result,
                        }
                    }),
                    Some(answer) => answer,
                };
                match answer {
                    Err(error) if is_choice(&error) => Reply::Several(None),
                    answer => Reply::Played(answer),
                }
            }
            Self::Control(id, control) => Reply::Controlled(command(client, remote, &id, control)),
            Self::Wake { device, control, shown } => {
                let queued = matches!(control, Control::Queue(_));
                // The volume or shuffle is not worth a question.
                let asks = matches!(control, Control::Play | Control::Next | Control::Previous).then(|| control.clone());
                let answer = wake(client, remote, device).and_then(|(id, on)| match (&control, shown) {
                    // It goes on where it was if the device still has it.
                    (Control::Play, Some((song, start))) if on.is_none_or(|on| on.address_of(&song).is_none()) => client.start_playback(&start, &id),
                    _ => remote.control(client, Some(&id), control),
                });
                match answer {
                    Err(error) if asks.is_some() && is_choice(&error) => Reply::Several(asks),
                    answer if queued => Reply::LinedUp(answer),
                    answer => Reply::Controlled(answer),
                }
            }
            Self::LineUp(id, song) => Reply::LinedUp(command(client, remote, &id, Control::Queue(song))),
            Self::Volume(id, percent) => Reply::Volume(remote.control(client, Some(&id), Control::Volume(percent))),
            Self::Read(ticket) => Reply::Read(ticket, remote.read(client).map(|result| result.map(Box::new))),
            Self::Left => Reply::Left(remote.read(client).map(|result| result.map(Box::new))),
            Self::Ahead(question) => {
                let queue = if clients.queue.has_playback_permission() { clients.queue.playback_queue() } else { Ok(PlaybackQueue::default()) };
                let answer = queue.map(|queue| {
                    let (current, mut upcoming) = songs(queue);
                    upcoming.retain(|song| song.playable);
                    (current, upcoming)
                });
                Reply::Ahead(question, answer)
            }
            Self::LikedCheck(check) => {
                let answer = check.run(&clients.liked);
                Reply::LikedCheck(check, answer)
            }
        }
    }
}

/// Who asks for what: each a client on the same sign-in with a wait of its own. One that Spotify
/// has told to wait sends nothing more until then, whatever it is asked. After a day of many starts
/// that was ten hours for the library and the queue, while the player went on taking commands: with
/// one client for everything no song could be picked in that time, and no device woken.
#[derive(Clone)]
struct Clients {
    player: Client,
    queue: Client,
    liked: Client,
}

pub struct Worker {
    commands: Sender<Job>,
    questions: Sender<Job>,
    pub replies: Receiver<Reply>,
}

impl Worker {
    pub fn new(client: Client, remote: Remote, wake: Waker) -> Self {
        let (results, replies) = mpsc::channel();
        let clients = Clients { player: client.apart(), queue: client.apart(), liked: client.apart() };
        let lane = || {
            let (sender, jobs) = mpsc::channel::<Job>();
            let (clients, mut remote, results, wake) = (clients.clone(), remote.clone(), results.clone(), wake.clone());
            thread::spawn(move || {
                while let Ok(job) = jobs.recv() {
                    let reply = job.execute(&clients, &mut remote);
                    if results.send(reply).is_err() {
                        break;
                    }
                    wake();
                }
            });
            sender
        };
        Self { commands: lane(), questions: lane(), replies }
    }

    pub fn send(&self, job: Job) {
        let lane = if matches!(job, Job::Panel(..) | Job::Read(_) | Job::Left | Job::Ahead(_) | Job::LikedCheck(_)) { &self.questions } else { &self.commands };
        let _ = lane.send(job);
    }
}

/// How many seconds after a move the list of devices is asked for, and how long apart from then on, until it names the
/// one that was picked. Spotify took 0.9 and 1.2 seconds to on 2026-12-28, and had answered the move itself in 0.2.
const MOVED: f64 = 0.9;
const AGAIN: f64 = 0.6;
/// One that still names another after so many looks isn't going to.
const MOVE_LOOKS: usize = 5;

/// The open Queue or Devices panel: what was asked for it, so an answer for a
/// panel that has since closed, changed section or moved to another song is
/// dropped and not shown.
#[derive(Default)]
pub struct Panel {
    requests: Connect,
    section: Option<ConnectSection>,
    generation: u64,
    /// The song the queue that is known came after.
    queue_of: Option<u64>,
    /// While the music is on its way to another device: when the list is asked for next, on the app clock, and how many
    /// more times it may be.
    next: Option<f64>,
    looks: usize,
}

impl Panel {
    pub fn refresh(&mut self, state: &mut State, worker: &Worker) {
        let Some(section) = state.toolbar.open.filter(|_| state.can_connect()) else { return };
        let opened = self.section.replace(section) != Some(section);
        self.generation = state.player.generation;
        // What is there stays up until its answer comes. Not a queue from songs ago, on a
        // panel that has only just opened.
        if opened && self.queue_of != Some(self.generation) {
            state.connect.current = None;
            state.connect.queue.clear();
        }
        let request = self.requests.refresh(match section {
            ConnectSection::Queue => tint_web::ConnectSection::Queue,
            ConnectSection::Devices => tint_web::ConnectSection::Devices,
        });
        let panel = &mut state.connect;
        panel.revision += 1;
        panel.error = None;
        panel.loading = true;
        self.next = None;
        worker.send(Job::Panel(panel.revision, request));
    }

    pub fn wake_at(&self) -> Option<f64> {
        self.next
    }

    /// Follows the panel as it opens, closes and outlives a song. True when it asked again.
    pub fn sync(&mut self, state: &mut State, worker: &Worker) -> bool {
        let open = state.toolbar.open.filter(|_| state.can_connect());
        if self.section != open {
            (self.next, state.connect.transferring) = (None, None);
        }
        if open.is_none() {
            if self.section.take().is_some() {
                state.connect.revision += 1;
                state.connect.loading = false;
            }
            return false;
        }
        let due = self.next.is_some_and(|due| state.now >= due);
        if self.section != open || due || (open == Some(ConnectSection::Queue) && self.generation != state.player.generation) {
            self.refresh(state, worker);
            return true;
        }
        false
    }

    pub fn current(&self, state: &State, ticket: u64) -> bool {
        state.can_connect()
            && state.connect.revision == ticket
            && self.section.is_some()
            && self.section == state.toolbar.open
            && (self.section != Some(ConnectSection::Queue) || self.generation == state.player.generation)
    }

    pub fn receive(&mut self, state: &mut State, ticket: u64, reply: Result<ConnectLoaded, ApiError>) -> bool {
        if !self.current(state, ticket) {
            return false;
        }
        let panel = &mut state.connect;
        panel.loading = false;
        let to = panel.transferring.take();
        if !matches!(reply, Ok(ConnectLoaded::Queue(_) | ConnectLoaded::Devices(_))) {
            panel.current = None;
            panel.queue.clear();
            panel.devices.clear();
        }
        match reply {
            Ok(ConnectLoaded::NeedsPermission) => panel.permitted = false,
            Ok(ConnectLoaded::Queue(queue)) => {
                panel.permitted = true;
                (panel.current, panel.queue) = songs(*queue);
                self.queue_of = Some(self.generation);
            }
            Ok(ConnectLoaded::Devices(devices)) => {
                panel.permitted = true;
                let mut seen = HashSet::new();
                let listed = devices.into_iter().filter_map(|item| {
                    let id = item.id.filter(|id| !id.is_empty() && seen.insert(id.clone()))?;
                    Some(Device { id, name: item.name, kind: item.kind, active: item.is_active, restricted: item.is_restricted })
                });
                panel.devices = listed.collect();
                // While nothing plays it names none, and that is all there is to wait for.
                if to.is_some() && panel.devices.iter().any(|device| device.active && Some(&device.id) != to.as_ref()) {
                    if self.looks > 0 {
                        self.looks -= 1;
                        self.next = Some(state.now + AGAIN);
                        panel.transferring = to;
                    } else {
                        panel.error = Some(player_message(&ApiError::Http { status: 404, message: SILENT.into() }));
                    }
                }
            }
            Err(error) => panel.error = Some(message(&error)),
        }
        true
    }

    /// True when the move was sent.
    pub fn transfer(&self, state: &mut State, worker: &Worker, id: String) -> bool {
        let panel = &state.connect;
        let known = panel.devices.iter().any(|device| device.id == id && panel.can_transfer(device));
        if !self.current(state, panel.revision) || self.section != Some(ConnectSection::Devices) || !known {
            return false;
        }
        state.connect.error = None;
        state.connect.transferring = Some(id.clone());
        worker.send(Job::Transfer(state.connect.revision, id));
        true
    }

    /// True when the start was sent.
    pub fn play(&self, state: &mut State, worker: &Worker, position: usize, last: Option<String>) -> bool {
        if !self.current(state, state.connect.revision) {
            return false;
        }
        let Some(selected) = Selection::new(state, position) else { return false };
        state.connect.error = None;
        state.connect.loading = true;
        worker.send(Job::Queue { ticket: state.connect.revision, selected, last });
        true
    }

    /// The same start, for where no answer from Spotify is needed first.
    pub fn start(&self, state: &State, position: usize) -> Option<PlaybackStart> {
        self.current(state, state.connect.revision).then(|| Selection::new(state, position))?.map(Selection::start)
    }

    /// How a move or a start asked from the panel ended, which is still open. A refusal is
    /// the panel's to show, over its list; after a success the panel is asked for again.
    pub fn finish(&mut self, state: &mut State, worker: &Worker, result: Result<(), ApiError>) {
        match result {
            // It is being switched to until the list says it is.
            Ok(()) if state.connect.transferring.is_some() => (self.next, self.looks) = (Some(state.now + MOVED), MOVE_LOOKS - 1),
            Ok(()) => self.refresh(state, worker),
            Err(error) => {
                state.connect.loading = false;
                state.connect.transferring = None;
                state.connect.error = Some(player_message(&error));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::limit;
    use chrono::{TimeZone, Utc};

    #[test]
    fn a_short_wait_is_said_in_seconds_and_a_long_one_as_the_time_it_ends() {
        let now = Utc.with_ymd_and_hms(2026, 12, 22, 15, 22, 40).unwrap();
        let said = |wait| limit(wait, now).split_once("reached. ").unwrap().1.to_owned();
        assert_eq!([0.0, 29.2, 119.0].map(said), ["Try again in 2 seconds.", "Try again in 30 seconds.", "Try again in 119 seconds."]);
        // Never a moment too early, and past midnight as well as before it.
        assert_eq!([140.0, 141.0, 36_432.0].map(said), ["Try again at 15:25.", "Try again at 15:26.", "Try again at 01:30."]);
    }
}
