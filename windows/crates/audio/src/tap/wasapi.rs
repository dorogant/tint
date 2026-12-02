//! Windows: a process loopback stream read on a thread of its own.
//!
//! Written and checked for the Windows target on a Mac and never run by its
//! author. What is known and what is assumed:
//! - Known, from Microsoft's ApplicationLoopback sample and the `wasapi` crate's
//!   own device tests: a process loopback client has no format of its own. It
//!   is initialised with whatever PCM or float format the caller names and
//!   Windows converts, which is why 44.1 kHz float stereo can simply be asked for.
//! - Assumed: that packets stop arriving while the process plays nothing (the
//!   wait below times out ten times a second to look at `stop` either way), and
//!   that the stream outlives the process's own streams starting and stopping.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use wasapi::{AudioCaptureClient, AudioClient, DeviceEnumerator, Direction, Handle, SampleType, StreamMode, WasapiError, WaveFormat};

use super::TapError;
use crate::analyzer::SAMPLE_RATE;
use crate::feed::Feed;
use crate::resample::Resampler;

/// What Windows keeps for us between two reads, in units of 100 ns: 20 ms, the
/// figure in Microsoft's sample. The loopback client is documented to ignore it.
const BUFFER: i64 = 200_000;
/// How long `start` waits for Windows to open the stream.
const PATIENCE: Duration = Duration::from_secs(10);

struct Shared {
    stop: AtomicBool,
    running: AtomicBool,
    frames: AtomicU64,
    sounding: AtomicU64,
    ended: Mutex<Option<TapError>>,
}

pub struct Tap {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
    rate: u32,
}

impl Tap {
    pub fn start(process_id: u32, feed: Arc<Feed>, rates: &[u32]) -> Result<Tap, TapError> {
        let shared = Arc::new(Shared {
            stop: AtomicBool::new(false),
            running: AtomicBool::new(true),
            frames: AtomicU64::new(0),
            sounding: AtomicU64::new(0),
            ended: Mutex::new(None),
        });
        let (ready, started) = mpsc::sync_channel(1);
        let rates = rates.to_vec();
        let thread = std::thread::Builder::new()
            .name("tint-audio-tap".into())
            .spawn({
                let shared = shared.clone();
                move || run(process_id, &feed, &rates, &shared, &ready)
            })
            .map_err(|error| TapError::Failed(format!("the capture thread could not be started: {error}")))?;
        match started.recv_timeout(PATIENCE) {
            Ok(Ok(rate)) => Ok(Tap { shared, thread: Some(thread), rate }),
            Ok(Err(error)) => {
                let _ = thread.join();
                Err(error)
            }
            // The thread is left to itself: it ends as soon as Windows answers
            // and it sees `stop`.
            Err(RecvTimeoutError::Timeout) => {
                shared.stop.store(true, Ordering::Release);
                Err(TapError::Failed("Windows did not open the stream within ten seconds".into()))
            }
            Err(RecvTimeoutError::Disconnected) => {
                let _ = thread.join();
                Err(TapError::Failed("the capture thread ended before the stream was open".into()))
            }
        }
    }

    pub fn sample_rate(&self) -> u32 {
        self.rate
    }

    pub fn is_running(&self) -> bool {
        self.shared.running.load(Ordering::Acquire)
    }

    pub fn frames_captured(&self) -> u64 {
        self.shared.frames.load(Ordering::Relaxed)
    }

    pub fn sounding_deliveries(&self) -> u64 {
        self.shared.sounding.load(Ordering::Relaxed)
    }

    pub fn stop(mut self) -> Result<(), TapError> {
        self.halt();
        let ended = self.shared.ended.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).take();
        ended.map_or(Ok(()), Err)
    }

    fn halt(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for Tap {
    fn drop(&mut self) {
        self.halt();
    }
}

/// The capture thread, from start to end.
fn run(process_id: u32, feed: &Feed, rates: &[u32], shared: &Shared, ready: &SyncSender<Result<u32, TapError>>) {
    let com = wasapi::initialize_mta();
    if com.is_err() {
        let _ = ready.send(Err(TapError::Failed(format!("COM could not be started on the capture thread: {}", com.message()))));
        shared.running.store(false, Ordering::Release);
        return;
    }
    // A panic in the capture must not take the app down with it, and must not
    // leave `is_running` saying yes.
    let ended = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| capture(process_id, feed, rates, shared, ready)))
        .unwrap_or_else(|_| Err(TapError::Failed("the capture thread panicked".into())));
    // SAFETY: this balances the `initialize_mta` above, on the same thread, and
    // every object the `wasapi` crate made on this thread lived inside `capture`,
    // which has returned and dropped them.
    unsafe { wasapi::deinitialize() };
    if let Err(error) = ended {
        *shared.ended.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(error);
    }
    shared.running.store(false, Ordering::Release);
}

struct Stream {
    client: AudioClient,
    packets: AudioCaptureClient,
    event: Handle,
    rate: u32,
}

/// Opens the stream, reports to `start`, and reads until told to stop. An error
/// is one that ended a stream that was already running.
fn capture(process_id: u32, feed: &Feed, rates: &[u32], shared: &Shared, ready: &SyncSender<Result<u32, TapError>>) -> Result<(), TapError> {
    let mut opened = Err(TapError::Failed("no sample rate was asked for".into()));
    for &rate in rates {
        opened = open(process_id, rate);
        if opened.is_ok() {
            break;
        }
    }
    let stream = match opened {
        Ok(stream) => stream,
        Err(error) => {
            let _ = ready.send(Err(error));
            return Ok(());
        }
    };
    let rate = stream.rate;
    let mut resampler = if rate == SAMPLE_RATE { None } else { Resampler::new(rate) };
    // Room for a second of sound, where a packet is 10 ms: all of this is
    // allocated before the stream is declared open and nothing after.
    let mut bytes = vec![0_u8; rate as usize * 8];
    let mut samples = vec![0.0_f32; rate as usize * 2];
    if ready.send(Ok(rate)).is_err() {
        return Ok(());
    }
    while !shared.stop.load(Ordering::Acquire) {
        loop {
            match stream.packets.get_next_packet_size() {
                Ok(Some(frames)) if frames > 0 => {}
                Ok(_) => break,
                Err(error) => return Err(explain(error)),
            }
            let frames = match stream.packets.read_from_device(&mut bytes) {
                Ok((0, _)) => break,
                Ok((frames, _)) => frames as usize,
                // A packet longer than a second, which `wasapi` has already
                // let go of: skipped, the analysis only wants the newest sound.
                Err(WasapiError::DataLengthTooShort { .. }) => continue,
                Err(error) => return Err(explain(error)),
            };
            let block = &mut samples[..frames * 2];
            let mut peak = 0.0_f32;
            for (sample, raw) in block.iter_mut().zip(bytes.chunks_exact(4)) {
                *sample = f32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]);
                peak = peak.max(sample.abs());
            }
            shared.frames.fetch_add(frames as u64, Ordering::Relaxed);
            if peak > 1e-5 {
                shared.sounding.fetch_add(1, Ordering::Relaxed);
            }
            match &mut resampler {
                Some(resampler) => resampler.process(block, |converted| feed.capture_interleaved(converted)),
                None => feed.capture_interleaved(block),
            }
        }
        // A timeout is the ordinary case while nothing plays.
        let _ = stream.event.wait_for_event(100);
    }
    let _ = stream.client.stop_stream();
    Ok(())
}

fn open(process_id: u32, rate: u32) -> Result<Stream, TapError> {
    if rate != SAMPLE_RATE && Resampler::new(rate).is_none() {
        return Err(TapError::Failed(format!("{rate} Hz is not a rate sound can be captured at")));
    }
    let attempt = || -> Result<Stream, WasapiError> {
        let format = WaveFormat::new(32, 32, SampleType::Float, rate as usize, 2, None);
        let mut client = AudioClient::new_application_loopback_client(process_id, true)?;
        let mode = StreamMode::EventsShared { autoconvert: true, buffer_duration_hns: BUFFER };
        client.initialize_client(&format, Direction::Capture, mode, None)?;
        let event = client.set_get_eventhandle()?;
        let packets = client.get_audiocaptureclient()?;
        client.start_stream()?;
        Ok(Stream { client, packets, event, rate })
    };
    attempt().map_err(|error| {
        // Whatever Windows called it: without an output device there is nothing
        // to hear, and that is the answer a build machine should get.
        let output = DeviceEnumerator::new().and_then(|devices| devices.get_default_device(Direction::Render));
        match (explain(error), output) {
            (TapError::Failed(detail), Err(missing)) => TapError::NoAudioDevice(format!("{detail}; and no default output device: {missing}")),
            (error, _) => error,
        }
    })
}

/// Windows' error, sorted into the two kinds a caller can do something about.
fn explain(error: WasapiError) -> TapError {
    /// Nothing to play to (`ERROR_NOT_FOUND`), the device went away, the
    /// endpoint could not be made, or the audio service is stopped or disabled.
    const NO_DEVICE: [u32; 5] = [0x8007_0490, 0x8889_0004, 0x8889_000F, 0x8889_0010, 0x8007_0422];
    match &error {
        WasapiError::Windows(windows) if NO_DEVICE.contains(&(windows.code().0 as u32)) => TapError::NoAudioDevice(error.to_string()),
        _ => TapError::Failed(error.to_string()),
    }
}
