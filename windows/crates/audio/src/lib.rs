//! How Tint for Windows hears the music. The player is a child process; `Tap`
//! records what that process plays (WASAPI process loopback), a `Feed` carries
//! the samples to the analysis thread, and there an `Analyzer` turns them into
//! the `SpectrumFrame`s the visualizer and the live backgrounds draw from.
//!
//! ```text
//! Tap's capture thread --(stereo f32, 44.1 kHz)--> Feed --> Pump::tick, 30 times a second
//!                                                             -> Analyzer -> SpectrumFrame
//! ```
//!
//! Everything but `Tap` is the same on every system and is tested on a Mac; on
//! anything but Windows, `Tap::start` answers `TapError::Unsupported`.

pub mod analyzer;
pub mod feed;
pub mod resample;
pub mod tap;

use std::time::Duration;

pub use analyzer::Analyzer;
pub use feed::Feed;
pub use resample::Resampler;
pub use tap::{Tap, TapError};
pub use tint_signal::{MusicLayers, Partials, SpectrumFrame};

/// One analysis frame's work, as the Mac app's analysis queue does it: take
/// what the feed has gathered, start afresh if it belongs to another song, and
/// analyse. Owned by the analysis thread.
pub struct Pump {
    analyzer: Analyzer,
    left: Box<[f32]>,
    right: Box<[f32]>,
    generation: u64,
    read: usize,
}

impl Default for Pump {
    fn default() -> Self {
        Self::new()
    }
}

impl Pump {
    /// The time from one `tick` to the next: thirty frames a second. The
    /// analyzer's hit and tempo followers count frames, so a clock that keeps
    /// another pace gets the tempo wrong by as much. Time each tick from the
    /// first one, not from the last, so that late ticks don't add up.
    pub const INTERVAL: Duration = Duration::from_nanos(33_333_333);

    pub fn new() -> Self {
        Self {
            analyzer: Analyzer::new(),
            left: vec![0.0; analyzer::SIZE].into_boxed_slice(),
            right: vec![0.0; analyzer::SIZE].into_boxed_slice(),
            generation: 0,
            read: 0,
        }
    }

    /// The frame for now. Without new samples (a pause, a feed switched off)
    /// the frame falls away to nothing over about a second.
    pub fn tick(&mut self, feed: &Feed) -> SpectrumFrame {
        let (count, generation) = feed.read_latest(&mut self.left, &mut self.right);
        if generation != self.generation {
            self.analyzer.reset();
            self.generation = generation;
        }
        self.read = count;
        self.analyzer.process(&self.left[..count], &self.right[..count])
    }

    /// Stereo frames the last `tick` took from the feed: about 1470, none while
    /// nothing plays, and never more than the analyzer's window of 2048.
    pub fn frames_read(&self) -> usize {
        self.read
    }
}
