//! How the app hears the music, so the live background can move with it. Soloist
//! plays in its own process; a tap records what that process plays, and an
//! analysis thread turns it into thirty `SpectrumFrame`s a second.
//!
//! None of it runs unless `set_running(true)`: no capture, no analysis thread
//! awake, nothing for a game to share a core with.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Instant;

use tint_audio::{Feed, Pump, SpectrumFrame, Tap};

use crate::journal;

pub struct Sound {
    shared: Arc<Shared>,
    worker: Option<JoinHandle<()>>,
    /// The process to listen to and the tap on it while running.
    source: Mutex<(Option<u32>, Option<Tap>)>,
}

struct Shared {
    feed: Arc<Feed>,
    running: AtomicBool,
    quit: AtomicBool,
    /// The newest frame, and whether anyone has taken it yet.
    latest: Mutex<(SpectrumFrame, bool)>,
    /// The newest frame's levels and loudness for the visualizer, and how many
    /// frames there have been: read, never taken, since the background takes
    /// the frames themselves.
    levels: Mutex<Levels>,
}

#[derive(Clone, Copy)]
pub struct Levels {
    pub serial: u64,
    pub levels: [f32; tint_signal::BANDS],
    pub rms: f32,
}

impl Levels {
    const QUIET: Levels = Levels { serial: 0, levels: [0.0; tint_signal::BANDS], rms: 0.0 };
}

impl Sound {
    pub fn new() -> Sound {
        let shared = Arc::new(Shared {
            feed: Arc::new(Feed::new()),
            running: AtomicBool::new(false),
            quit: AtomicBool::new(false),
            latest: Mutex::new((SpectrumFrame::QUIET, false)),
            levels: Mutex::new(Levels::QUIET),
        });
        let worker = {
            let shared = shared.clone();
            thread::Builder::new().name("analysis".into()).spawn(move || analyse(&shared)).ok()
        };
        if worker.is_none() {
            journal::note("sound: no analysis thread; the background will not follow the music");
        }
        Sound { shared, worker, source: Mutex::new((None, None)) }
    }

    /// The process whose sound to follow: Soloist's, once it has started.
    pub fn set_source(&self, process: Option<u32>) {
        let Ok(mut source) = self.source.lock() else { return };
        if source.0 == process {
            return;
        }
        source.0 = process;
        self.retap(&mut source);
    }

    /// On while a song plays and its picture can be seen; off the rest of the time.
    pub fn set_running(&self, running: bool) {
        if self.shared.running.swap(running, Ordering::AcqRel) == running {
            return;
        }
        self.shared.feed.set_enabled(running);
        if let Ok(mut source) = self.source.lock() {
            self.retap(&mut source);
        }
        if let Some(worker) = &self.worker {
            worker.thread().unpark();
        }
    }

    /// The newest analysis frame, once. `None` until there is another.
    pub fn take(&self) -> Option<SpectrumFrame> {
        let mut latest = self.shared.latest.lock().ok()?;
        if !latest.1 {
            return None;
        }
        latest.1 = false;
        Some(latest.0)
    }

    /// The newest levels, for the visualizer.
    pub fn levels(&self) -> Levels {
        self.shared.levels.lock().map_or(Levels::QUIET, |levels| *levels)
    }

    /// Makes the tap match what is wanted now: one on the source while running,
    /// none otherwise.
    fn retap(&self, source: &mut (Option<u32>, Option<Tap>)) {
        if let Some(tap) = source.1.take()
            && let Err(error) = tap.stop()
        {
            journal::note(&format!("sound: the tap did not stop cleanly: {error:?}"));
        }
        let (Some(process), true) = (source.0, self.shared.running.load(Ordering::Acquire)) else { return };
        self.shared.feed.reset();
        match Tap::start(process, self.shared.feed.clone()) {
            Ok(tap) => {
                journal::note(&format!("sound: tapping process {process} at {} Hz", tap.sample_rate()));
                source.1 = Some(tap);
            }
            Err(error) => journal::note(&format!("sound: no tap on process {process}: {error:?}")),
        }
    }
}

impl Drop for Sound {
    fn drop(&mut self) {
        self.shared.quit.store(true, Ordering::Release);
        self.shared.running.store(false, Ordering::Release);
        if let Ok(mut source) = self.source.lock()
            && let Some(tap) = source.1.take()
        {
            let _ = tap.stop();
        }
        if let Some(worker) = self.worker.take() {
            worker.thread().unpark();
            let _ = worker.join();
        }
    }
}

fn analyse(shared: &Shared) {
    let mut pump = Pump::new();
    while !shared.quit.load(Ordering::Acquire) {
        if !shared.running.load(Ordering::Acquire) {
            thread::park();
            continue;
        }
        // Each tick is timed from the first, not from the one before, so late
        // ticks don't add up: the analyzer counts frames to find the tempo.
        let started = Instant::now();
        let mut ticks = 0u32;
        while shared.running.load(Ordering::Acquire) {
            let frame = pump.tick(&shared.feed);
            if let Ok(mut latest) = shared.latest.lock() {
                // A frame nobody took still gives its hits to the next, so a
                // late draw can't lose a kick.
                latest.0 = if latest.1 { frame.folding(&latest.0) } else { frame };
                latest.1 = true;
            }
            if let Ok(mut levels) = shared.levels.lock() {
                *levels = Levels { serial: levels.serial + 1, levels: frame.levels, rms: frame.rms };
            }
            ticks += 1;
            let due = started + Pump::INTERVAL * ticks;
            // A park can end early; only the clock or a stop ends the wait.
            while shared.running.load(Ordering::Acquire) {
                let now = Instant::now();
                if now >= due {
                    break;
                }
                thread::park_timeout(due - now);
            }
        }
        // Nothing left over for the next song to start with.
        if let Ok(mut latest) = shared.latest.lock() {
            *latest = (SpectrumFrame::QUIET, false);
        }
        if let Ok(mut levels) = shared.levels.lock() {
            *levels = Levels { serial: levels.serial + 1, ..Levels::QUIET };
        }
    }
}
