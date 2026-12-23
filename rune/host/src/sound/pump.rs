//! What the feed has gathered, turned into frames for whatever moves with the music, and written
//! down for the playhead, which shows how loud each part of a song was.

use std::mem::replace;
use std::time::Duration;
use tint_audio::Feed;
use tint_audio::feed::CAPACITY;
use tint_song::SpectrumFrame;
use tint_song::analyzer::{Analyzer, SIZE};
use tint_song::relief::{Listener, Place, Relief};

/// Up to where the sound was followed: how often it was read, the feed's count of its fresh starts,
/// and the passage.
#[derive(Clone, Copy, Default, PartialEq)]
struct Mark {
    reads: u64,
    generation: u64,
    passage: u64,
}

impl Mark {
    /// Goes on to `now`, and says whether the sound went on up to there with none of it missed.
    fn go(&mut self, now: Mark) -> bool {
        let last = replace(self, now);
        Mark { reads: last.reads + 1, ..last } == now
    }
}

/// The analysis, the listener and what the two are given to work on. The sound's thread has one.
pub(super) struct Pump {
    left: Box<[f32]>,
    right: Box<[f32]>,
    count: usize,
    now: Mark,
    analyzer: Analyzer,
    analyzed: Mark,
    listener: Listener,
    listened: Mark,
    song: u64,
}

impl Pump {
    /// The time from one read to the next. The analyzer finds the hits and the tempo by counting frames, so
    /// a clock that keeps another pace gets the tempo wrong by as much.
    pub const INTERVAL: Duration = Duration::from_nanos(33_333_333);
    /// The same while the sound is only written down: the feed holds 93 ms of it.
    pub const UNSEEN: Duration = Duration::from_nanos(66_666_667);

    pub fn new() -> Pump {
        let samples = || vec![0.0; CAPACITY].into_boxed_slice();
        Pump {
            left: samples(),
            right: samples(),
            count: 0,
            now: Mark::default(),
            analyzer: Analyzer::new(),
            analyzed: Mark::default(),
            listener: Listener::default(),
            listened: Mark::default(),
            song: 0,
        }
    }

    /// Takes what has come since the last time. Another `passage` is another song or a jump in one.
    pub fn read(&mut self, feed: &Feed, passage: u64) {
        let (count, generation) = feed.read_latest(&mut self.left, &mut self.right);
        (self.count, self.now) = (count, Mark { reads: self.now.reads + 1, generation, passage });
    }

    /// The frame for what was read, marked as a cut where the sound doesn't go on from what was analysed last.
    ///
    /// Another passage takes with it all that was remembered. The feed also starts afresh in the middle of one:
    /// after a pause, when somebody can see the window again, and for a tap made anew. That is the same song still,
    /// and the phrases it has played are kept, for they may come back.
    pub fn frame(&mut self) -> SpectrumFrame {
        let same_passage = self.analyzed.passage == self.now.passage;
        let cut = !self.analyzed.go(self.now);
        if cut {
            self.analyzer.reset(same_passage);
        }
        // Without new samples the frame falls away to nothing.
        let newest = self.count.saturating_sub(SIZE)..self.count;
        SpectrumFrame { cut, ..self.analyzer.process(&self.left[newest.clone()], &self.right[newest]) }
    }

    /// Writes down in `relief` how loud what was read is, which ends at `place` in its song. True if that is news.
    pub fn listen(&mut self, song: u64, place: Place, relief: &mut Relief) -> bool {
        let goes_on = self.listened.go(self.now);
        if replace(&mut self.song, song) != song {
            self.listener.begin();
        } else if !goes_on {
            self.listener.cut();
        }
        self.listener.hear(&self.left[..self.count], &self.right[..self.count], place, relief)
    }
}
