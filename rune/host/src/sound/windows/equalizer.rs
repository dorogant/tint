//! The equalizer's two ends on Windows. The player is turned down (`Quiet`) and recorded by process
//! loopback (`Taken`), and Tint plays it on the output in use (`Speaker`).
//!
//! Soloist is turned down in the system's mixer. As a program ends, Windows notes its volume by the file
//! it was started from, and the next one begins with it: should Tint go without putting it back,
//! Soloist is put right as it plays (`mend`). The browser behind the web view can't be treated so, as every program with a web
//! view plays from that same file. There the page itself turns its player down (`Hush`), and what it
//! did ends with it.
//!
//! Each has a thread, for as long as the equalizer has the sound. Those of the recording and the
//! output are the system's to wake every 10 ms, and it puts them before a game's (`hurry`); while
//! they run they allocate nothing and wait for nobody.

use super::super::filter::Filter;
use super::super::gate::{Gate, Guard, QUIET};
use super::super::Hush;
use super::super::ring::{Reader, Ring};
use super::{com, usual};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, mpsc};
use std::thread::{JoinHandle, Thread};
use std::time::Duration;
use tint_audio::Feed;
use tint_audio::analyzer::SAMPLE_RATE;
use tint_audio::resample::Resampler;
use wasapi::{AudioCaptureClient, AudioClient, AudioRenderClient, Direction, Handle, SampleType, StreamMode, WasapiError, WaveFormat};
use windows::Win32::Foundation::{CloseHandle, FILETIME};
use windows::Win32::Media::Audio::{IAudioSessionControl2, IAudioSessionManager2, IChannelAudioVolume};
use windows::Win32::System::Com::{CLSCTX_ALL, CoTaskMemFree};
use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
use windows::Win32::System::Threading::{AvSetMmThreadCharacteristicsW, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::core::{Interface, Result, w};

/// How long Windows is given to open a stream.
const PATIENCE: Duration = Duration::from_secs(5);
/// How long a stream is waited on before its thread looks whether it is to end.
const TURN_MS: u32 = 100;
/// How often the player's volume is looked at while nothing says that it is up.
const LOOK: Duration = Duration::from_secs(1);
/// Until a player that was turned down is heard to be, in seconds. In the mixer that took 52 ms at the
/// most, over and over on a PC. The page says when it has done it, and after that its sound goes
/// through the browser's own output first.
const MIXER: f64 = 0.08;
const PAGE: f64 = 0.3;

fn format(rate: u32) -> WaveFormat {
    WaveFormat::new(32, 32, SampleType::Float, rate as usize, 2, None)
}

/// Events, 20 ms of room, and Windows brings the sound to the device's own format.
fn mode() -> StreamMode {
    StreamMode::EventsShared { autoconvert: true, buffer_duration_hns: 200_000 }
}

/// Sound isn't to stop for whatever else keeps the processor busy.
fn hurry() {
    let mut task = 0;
    // SAFETY: names this thread's work to the system, which takes it back as the thread ends.
    let _ = unsafe { AvSetMmThreadCharacteristicsW(w!("Audio"), &mut task) };
}

// MARK: Keeping the player quiet

/// The volumes of the sessions that `process` and those it started have on the output in use.
fn volumes(process: u32) -> Result<Vec<(String, IChannelAudioVolume)>> {
    let family = family(process)?;
    // SAFETY: plain calls to objects that are kept for as long as they are used.
    unsafe {
        let manager: IAudioSessionManager2 = usual()?.Activate(CLSCTX_ALL, None)?;
        let sessions = manager.GetSessionEnumerator()?;
        let volume = |index| {
            let session: IAudioSessionControl2 = sessions.GetSession(index).ok()?.cast().ok()?;
            family.contains(&session.GetProcessId().ok()?).then_some(())?;
            let name = session.GetSessionInstanceIdentifier().ok()?;
            let id = name.to_string();
            CoTaskMemFree(Some(name.0.cast()));
            Some((id.ok()?, session.cast().ok()?))
        };
        Ok((0..sessions.GetCount()?).filter_map(volume).collect())
    }
}

/// `process` and all it started, and they in turn. The browser behind a web view plays from a process of its own.
fn family(process: u32) -> Result<Vec<u32>> {
    let mut parents = Vec::new();
    // SAFETY: the entry says how large it is, and the handle is closed once.
    unsafe {
        let all = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)?;
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut there = Process32FirstW(all, &mut entry);
        while there.is_ok() {
            parents.push((entry.th32ProcessID, entry.th32ParentProcessID));
            there = Process32NextW(all, &mut entry);
        }
        let _ = CloseHandle(all);
    }
    Ok(descendants(process, &parents, began))
}

/// When `process` was started, in the system's own count.
fn began(process: u32) -> Option<u64> {
    let (mut began, mut rest) = (FILETIME::default(), [FILETIME::default(); 3]);
    let [ended, kernel, user] = &mut rest;
    // SAFETY: the times are written to where they are kept, and the handle is closed once.
    unsafe {
        let there = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).ok()?;
        let told = GetProcessTimes(there, &mut began, ended, kernel, user);
        let _ = CloseHandle(there);
        told.ok()?;
    }
    Some(u64::from(began.dwHighDateTime) << 32 | u64::from(began.dwLowDateTime))
}

/// A process goes on naming the one that started it after that has ended, and its number is given out
/// again. So nobody is the child of one that `began` later: it would be some other program.
fn descendants(process: u32, parents: &[(u32, u32)], began: impl Fn(u32) -> Option<u64>) -> Vec<u32> {
    let mut found = vec![process];
    let mut next = 0;
    while let Some(&parent) = found.get(next) {
        for &(child, _) in parents.iter().filter(|(_, by)| *by == parent) {
            let theirs = || matches!((began(parent), began(child)), (Some(parent), Some(child)) if parent <= child);
            if !found.contains(&child) && theirs() {
                found.push(child);
            }
        }
        next += 1;
    }
    found
}

/// Whether the player has anything on the output in use that could be turned down.
pub fn plays(process: u32) -> bool {
    volumes(process).is_ok_and(|volumes| !volumes.is_empty())
}

/// Turns every channel to `level` that isn't there yet and passes `which`. True when there was one.
fn turn(volume: &IChannelAudioVolume, level: f32, which: impl Fn(f32) -> bool) -> Result<bool> {
    let mut turned = false;
    // SAFETY: as in `volumes`. No event is given a name, as nobody here listens for them.
    unsafe {
        for channel in 0..volume.GetChannelCount()? {
            let now = volume.GetChannelVolume(channel)?;
            if now != level && which(now) {
                volume.SetChannelVolume(channel, level, std::ptr::null())?;
                turned = true;
            }
        }
    }
    Ok(turned)
}

/// Gives a player its voice back that an earlier Tint left turned down. It is known by a level
/// nobody else would set: Windows' own mixer has no such knob, and leaves the channels alone.
pub fn mend(process: u32) {
    let ours = |level: f32| (level - QUIET).abs() < QUIET * 0.01;
    for (_, volume) in volumes(process).unwrap_or_default() {
        let _ = turn(&volume, 1.0, ours);
    }
}

/// Keeps a player turned down until it is dropped.
enum Quiet {
    Mixer(Mixer),
    Page(Arc<Hush>),
}

impl Quiet {
    /// None when there is nothing to turn down, or Windows won't.
    fn over(process: u32, page: Option<&Arc<Hush>>, guard: &Arc<Guard>) -> Option<Quiet> {
        match page {
            Some(page) => {
                page.want(true);
                Some(Quiet::Page(page.clone()))
            }
            None => Mixer::over(process, guard.clone()).map(Quiet::Mixer),
        }
    }

    /// Wakes whoever answers for the guard.
    fn bell(&self) -> Option<Bell> {
        match self {
            Quiet::Mixer(mixer) => mixer.thread.as_ref().map(|thread| Bell::Mixer(thread.thread().clone())),
            Quiet::Page(page) => Some(Bell::Page(page.clone())),
        }
    }
}

enum Bell {
    Mixer(Thread),
    Page(Arc<Hush>),
}

impl Bell {
    fn ring(&self) {
        match self {
            Bell::Mixer(thread) => thread.unpark(),
            Bell::Page(page) => page.ring(),
        }
    }
}

impl Drop for Quiet {
    fn drop(&mut self) {
        if let Quiet::Page(page) = self {
            page.want(false);
        }
    }
}

/// Whatever sessions the player opens meanwhile are turned down as well. It is their channels and not
/// the volume the mixer shows: that is the listener's, who finds it where they left it, and what they
/// do with it is heard.
struct Mixer {
    thread: Option<JoinHandle<()>>,
    ends: Arc<AtomicBool>,
}

impl Mixer {
    fn over(process: u32, guard: Arc<Guard>) -> Option<Mixer> {
        let ends = Arc::new(AtomicBool::new(false));
        let (say, said) = mpsc::sync_channel(1);
        let theirs = ends.clone();
        let thread = std::thread::Builder::new()
            .name("quiet".into())
            .spawn(move || {
                let mut held = Held::default();
                held.look(process);
                let _ = say.send(!held.0.is_empty());
                while !theirs.load(Ordering::Acquire) {
                    std::thread::park_timeout(LOOK);
                    if !theirs.load(Ordering::Acquire) {
                        let question = guard.question();
                        guard.answer(question, held.look(process));
                    }
                }
            })
            .ok()?;
        // Dropped, it gives back whatever was turned down.
        let mixer = Mixer { thread: Some(thread), ends };
        said.recv_timeout(PATIENCE).is_ok_and(|down| down).then_some(mixer)
    }
}

impl Drop for Mixer {
    fn drop(&mut self) {
        self.ends.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            let _ = thread.join();
        }
    }
}

/// What was turned down, by the name of its session.
#[derive(Default)]
struct Held(HashMap<String, IChannelAudioVolume>);

impl Held {
    /// True when something wasn't turned down yet.
    fn look(&mut self, process: u32) -> bool {
        let Ok(now) = volumes(process) else { return false };
        // A session that has ended is noted once more as the last one lets go of it, over what a newer
        // player has left there since. So it is turned up, and let go of at once.
        self.0.retain(|id, volume| {
            let there = now.iter().any(|(other, _)| other == id);
            if !there {
                let _ = turn(volume, 1.0, |_| true);
            }
            there
        });
        let mut turned = false;
        for (id, volume) in now {
            if let Ok(up) = turn(&volume, QUIET, |_| true) {
                turned |= up;
                self.0.entry(id).or_insert(volume);
            }
        }
        turned
    }
}

impl Drop for Held {
    /// Also when its thread ends by a panic.
    fn drop(&mut self) {
        for volume in self.0.values() {
            let _ = turn(volume, 1.0, |_| true);
        }
    }
}

// MARK: Recording it

#[derive(Default)]
struct Shared {
    ends: AtomicBool,
    /// The player was told to be quiet: from now on its sound goes on.
    live: AtomicBool,
    ended: AtomicBool,
    heard: AtomicU64,
    guard: Arc<Guard>,
    bell: OnceLock<Bell>,
}

/// The player's sound, taken from it. Dropping it has the player heard again.
pub struct Taken {
    process: u32,
    /// Set for the browser behind the web view.
    page: Option<Arc<Hush>>,
    rate: u32,
    shared: Arc<Shared>,
    quiet: Option<Quiet>,
    thread: Option<JoinHandle<()>>,
}

impl Taken {
    /// All but started: the player is as loud as it was. `rate` is the output's own, so that Windows
    /// has nothing to convert on either way.
    pub fn new(process: u32, page: Option<Arc<Hush>>, rate: u32, feed: Arc<Feed>, ring: Arc<Ring>) -> Option<Taken> {
        let resampler = if rate == SAMPLE_RATE { None } else { Some(Resampler::new(rate)?) };
        let guard = page.as_ref().map(|page| page.guard.clone()).unwrap_or_default();
        let shared = Arc::new(Shared { guard, ..Shared::default() });
        let theirs = shared.clone();
        let waits = page.is_some();
        let settling = if waits { PAGE } else { MIXER };
        let (say, said) = mpsc::sync_channel(1);
        let thread = std::thread::Builder::new()
            .name("equalizer-in".into())
            .spawn(move || {
                com();
                let stream = Recording::open(process, rate);
                let _ = say.send(stream.is_ok());
                if let Ok(stream) = stream {
                    hurry();
                    let mut ear = Ear { gate: Gate::new(f64::from(rate), settling, waits), feed, ring, resampler, shared: theirs.clone() };
                    let _ = stream.run(&mut ear);
                }
                theirs.ended.store(true, Ordering::Release);
            })
            .ok()?;
        let taken = Taken { process, page, rate, shared, quiet: None, thread: Some(thread) };
        said.recv_timeout(PATIENCE).is_ok_and(|open| open).then_some(taken)
    }
}

impl super::super::Tap for Taken {
    fn start(&mut self) -> bool {
        let Some(quiet) = Quiet::over(self.process, self.page.as_ref(), &self.shared.guard) else { return false };
        if let Some(bell) = quiet.bell() {
            let _ = self.shared.bell.set(bell);
        }
        self.quiet = Some(quiet);
        self.shared.live.store(true, Ordering::Release);
        true
    }

    fn rate(&self) -> f64 {
        f64::from(self.rate)
    }

    fn heard(&self) -> u64 {
        self.shared.heard.load(Ordering::Relaxed)
    }

    fn runs(&self) -> bool {
        !self.shared.ended.load(Ordering::Acquire)
    }
}

impl Drop for Taken {
    fn drop(&mut self) {
        // The player first: the thread may take a turn to end.
        self.shared.live.store(false, Ordering::Release);
        self.quiet = None;
        self.shared.ends.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Where a delivery goes.
struct Ear {
    gate: Gate,
    feed: Arc<Feed>,
    ring: Arc<Ring>,
    resampler: Option<Resampler>,
    shared: Arc<Shared>,
}

impl Ear {
    /// To the equalizer, and to the analysis, which takes it as it left the player.
    fn take(&mut self, sound: &mut [f32]) {
        if !self.shared.live.load(Ordering::Acquire) {
            return;
        }
        if self.gate.pass(sound, &self.shared.guard)
            && let Some(bell) = self.shared.bell.get()
        {
            bell.ring();
        }
        if sound.iter().any(|sample| sample.abs() > 1e-5) {
            self.shared.heard.fetch_add(1, Ordering::Relaxed);
        }
        self.ring.write(sound);
        if self.feed.is_enabled() {
            match &mut self.resampler {
                Some(resampler) => resampler.process(sound, |sound| self.feed.capture_interleaved(sound)),
                None => self.feed.capture_interleaved(sound),
            }
        }
    }
}

struct Recording {
    client: AudioClient,
    packets: AudioCaptureClient,
    event: Handle,
    bytes: Vec<u8>,
    sound: Vec<f32>,
}

impl Recording {
    fn open(process: u32, rate: u32) -> std::result::Result<Recording, WasapiError> {
        let mut client = AudioClient::new_application_loopback_client(process, true)?;
        client.initialize_client(&format(rate), Direction::Capture, mode(), None)?;
        let event = client.set_get_eventhandle()?;
        let packets = client.get_audiocaptureclient()?;
        client.start_stream()?;
        // A second of it, where a delivery is 10 ms.
        Ok(Recording { client, packets, event, bytes: vec![0; rate as usize * 8], sound: vec![0.0; rate as usize * 2] })
    }

    fn run(mut self, ear: &mut Ear) -> std::result::Result<(), WasapiError> {
        while !ear.shared.ends.load(Ordering::Acquire) {
            while self.packets.get_next_packet_size()?.is_some_and(|frames| frames > 0) {
                let (frames, about) = match self.packets.read_from_device(&mut self.bytes) {
                    Ok(read) => read,
                    // Longer than a second, and let go of already.
                    Err(WasapiError::DataLengthTooShort { .. }) => continue,
                    Err(error) => return Err(error),
                };
                let sound = &mut self.sound[..frames as usize * 2];
                if about.flags.silent {
                    sound.fill(0.0);
                } else {
                    for (sample, raw) in sound.iter_mut().zip(self.bytes.as_chunks::<4>().0) {
                        *sample = f32::from_le_bytes(*raw);
                    }
                }
                ear.take(sound);
            }
            // While nothing plays nothing may come, and it is only looked whether to end.
            if self.event.wait_for_event(TURN_MS).is_err() {
                ear.gate.paused();
            }
        }
        self.client.stop_stream()
    }
}

// MARK: Playing it

/// Plays what was taken, through the equalizer, on whichever output is the usual one: Windows
/// moves the stream along when that changes.
pub struct Speaker {
    ends: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Speaker {
    pub fn start(reader: Reader, filter: Filter, rate: u32) -> Option<Speaker> {
        let ends = Arc::new(AtomicBool::new(false));
        let theirs = ends.clone();
        let (say, said) = mpsc::sync_channel(1);
        let thread = std::thread::Builder::new()
            .name("equalizer-out".into())
            .spawn(move || {
                com();
                let stream = Playing::open(rate);
                let _ = say.send(stream.is_ok());
                if let Ok(stream) = stream {
                    hurry();
                    // Should it end by an error, the reader's turns end with it, which is noticed.
                    let _ = stream.run(reader, filter, &theirs);
                }
            })
            .ok()?;
        let speaker = Speaker { ends, thread: Some(thread) };
        said.recv_timeout(PATIENCE).is_ok_and(|open| open).then_some(speaker)
    }
}

impl Drop for Speaker {
    fn drop(&mut self) {
        self.ends.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct Playing {
    client: AudioClient,
    output: AudioRenderClient,
    event: Handle,
    sound: Vec<f32>,
    bytes: Vec<u8>,
}

impl Playing {
    fn open(rate: u32) -> std::result::Result<Playing, WasapiError> {
        let mut client = AudioClient::new_default_device_client(Direction::Render)?;
        client.initialize_client(&format(rate), Direction::Render, mode(), None)?;
        let event = client.set_get_eventhandle()?;
        let output = client.get_audiorenderclient()?;
        let frames = client.get_buffer_size()? as usize;
        client.start_stream()?;
        Ok(Playing { client, output, event, sound: vec![0.0; frames * 2], bytes: vec![0; frames * 8] })
    }

    fn run(mut self, mut reader: Reader, mut filter: Filter, ends: &AtomicBool) -> std::result::Result<(), WasapiError> {
        while !ends.load(Ordering::Acquire) {
            let frames = (self.client.get_available_space_in_frames()? as usize).min(self.sound.len() / 2);
            if frames > 0 {
                let (sound, bytes) = (&mut self.sound[..frames * 2], &mut self.bytes[..frames * 8]);
                if reader.read(sound) {
                    filter.process(sound);
                } else {
                    filter.rest();
                }
                for (raw, sample) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(&*sound) {
                    *raw = sample.to_le_bytes();
                }
                self.output.write_to_device(bytes, None)?;
            }
            let _ = self.event.wait_for_event(TURN_MS);
        }
        self.client.stop_stream()
    }
}

/// What the tests by hand do to a player, and read of it.
#[cfg(test)]
pub mod by_hand {
    use super::*;

    pub fn levels(process: u32) -> Vec<f32> {
        let volumes = volumes(process).unwrap();
        // SAFETY: as in `volumes`.
        volumes.iter().flat_map(|(_, volume)| unsafe { (0..volume.GetChannelCount().unwrap()).map(|channel| volume.GetChannelVolume(channel).unwrap()) }).collect()
    }

    pub fn up(process: u32) {
        volumes(process).unwrap().iter().for_each(|(_, volume)| _ = turn(volume, 1.0, |_| true).unwrap());
    }

    pub fn leave(process: u32) {
        volumes(process).unwrap().iter().for_each(|(_, volume)| _ = turn(volume, QUIET, |_| true).unwrap());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_browsers_own_processes_are_its_family_and_nobody_elses_are() {
        let parents = [(10, 1), (20, 10), (21, 10), (30, 20), (40, 1), (41, 40), (0, 0), (5, 10), (6, 5), (7, 10)];
        // 5 was there before 10 was: whoever started it has ended, and had the number then. 7 can't be asked.
        let began = |process| (process != 7).then_some(u64::from(process));
        let mut family = descendants(10, &parents, began);
        family.sort();
        assert_eq!(family, [10, 20, 21, 30]);
        // The system's own first process is its own parent.
        assert_eq!(descendants(0, &parents, began), [0]);
        assert_eq!(descendants(99, &parents, began), [99], "one that has ended");
    }

    #[test]
    fn a_process_is_known_to_be_younger_than_the_one_that_started_it() {
        let mut child = std::process::Command::new("ping").args(["-n", "30", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap();
        let family = family(std::process::id());
        let _ = child.kill();
        let _ = child.wait();
        assert!(family.unwrap().contains(&child.id()));
    }
}
