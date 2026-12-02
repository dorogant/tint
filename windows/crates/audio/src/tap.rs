//! Records what one process and its children play: WASAPI process loopback,
//! which Windows has from Windows 10 build 20348 on. The sound goes into a
//! `Feed` as stereo at 44.1 kHz, the rate the analysis is tuned to.
//!
//! Nothing here can be run on the Mac this was written on. `examples/tap_probe.rs`
//! is how it is tried on a Windows machine.

use std::fmt;
use std::sync::Arc;

use crate::feed::Feed;

#[cfg(not(windows))]
#[path = "tap/unsupported.rs"]
mod system;
#[cfg(windows)]
#[path = "tap/wasapi.rs"]
mod system;

/// Why a tap didn't start, or stopped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TapError {
    /// This isn't Windows.
    Unsupported,
    /// Windows has no sound device to speak of, or its audio service isn't
    /// running: the usual state of a build machine.
    NoAudioDevice(String),
    /// Anything else Windows refused, in its own words. On a Windows older than
    /// build 20348 this is what asking for process loopback gets.
    Failed(String),
}

impl fmt::Display for TapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TapError::Unsupported => write!(f, "recording another process's sound is only possible on Windows"),
            TapError::NoAudioDevice(detail) => write!(f, "no audio device ({detail})"),
            TapError::Failed(detail) => write!(f, "the capture failed: {detail}"),
        }
    }
}

impl std::error::Error for TapError {}

/// A running capture of one process tree's sound, on a thread of its own.
/// Dropping it stops it.
pub struct Tap(system::Tap);

impl Tap {
    /// Starts recording `process_id` and every process it has started, into
    /// `feed`. Returns once the stream runs, or with the reason it doesn't.
    ///
    /// Windows is asked for 44.1 kHz and converts to it; if it refuses, the
    /// stream is taken at 48 kHz and converted here. The feed must be switched
    /// on (`Feed::set_enabled`) for anything to be kept.
    pub fn start(process_id: u32, feed: Arc<Feed>) -> Result<Tap, TapError> {
        system::Tap::start(process_id, feed, &[crate::analyzer::SAMPLE_RATE, 48_000]).map(Tap)
    }

    /// The same at one given rate, converted here if it isn't 44.1 kHz. For
    /// trying the other path on a real machine.
    pub fn start_at(process_id: u32, feed: Arc<Feed>, rate: u32) -> Result<Tap, TapError> {
        system::Tap::start(process_id, feed, &[rate]).map(Tap)
    }

    /// The rate Windows delivers the stream at, in Hz. What reaches the feed is
    /// 44.1 kHz whatever this says.
    pub fn sample_rate(&self) -> u32 {
        self.0.sample_rate()
    }

    /// False once the capture thread has ended by itself; `stop` says why.
    pub fn is_running(&self) -> bool {
        self.0.is_running()
    }

    /// Stereo frames captured so far, at `sample_rate`.
    pub fn frames_captured(&self) -> u64 {
        self.0.frames_captured()
    }

    /// Deliveries so far that weren't silence. A process that plays nothing
    /// delivers nothing or zeros, so this is how to tell that it is heard.
    pub fn sounding_deliveries(&self) -> u64 {
        self.0.sounding_deliveries()
    }

    /// Ends the capture and waits for its thread. An error is what ended it
    /// before this call did.
    pub fn stop(self) -> Result<(), TapError> {
        self.0.stop()
    }
}
