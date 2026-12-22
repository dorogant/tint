//! What the feed has gathered, turned into frames for whatever moves with the music.

use std::mem::replace;
use std::time::Duration;
use tint_audio::Feed;
use tint_song::analyzer::{Analyzer, SIZE};
use tint_song::SpectrumFrame;

/// The analysis and what it is given to work on. The sound's thread has one.
pub(super) struct Pump {
    analyzer: Analyzer,
    left: Box<[f32]>,
    right: Box<[f32]>,
    /// The feed's count of its fresh starts, and the passage, as of the last tick.
    generation: u64,
    passage: u64,
}

impl Pump {
    /// The time from one tick to the next. The analyzer finds the hits and the tempo by counting frames, so
    /// a clock that keeps another pace gets the tempo wrong by as much.
    pub const INTERVAL: Duration = Duration::from_nanos(33_333_333);

    pub fn new() -> Pump {
        let samples = || vec![0.0; SIZE].into_boxed_slice();
        Pump { analyzer: Analyzer::new(), left: samples(), right: samples(), generation: 0, passage: 0 }
    }

    /// The frame for now, marked as a cut where the sound doesn't go on from what was heard last.
    ///
    /// Another `passage`, which is another song or a jump in one, takes with it all that was remembered. The feed
    /// also starts afresh in the middle of one: after a pause, when somebody can see the window again, and for a tap
    /// made anew. That is the same song still, and the phrases it has played are kept, for they may come back.
    pub fn tick(&mut self, feed: &Feed, passage: u64) -> SpectrumFrame {
        let (count, generation) = feed.read_latest(&mut self.left, &mut self.right);
        let same_passage = replace(&mut self.passage, passage) == passage;
        let cut = replace(&mut self.generation, generation) != generation || !same_passage;
        if cut {
            self.analyzer.reset(same_passage);
        }
        // Without new samples the frame falls away to nothing.
        SpectrumFrame { cut, ..self.analyzer.process(&self.left[..count], &self.right[..count]) }
    }
}
