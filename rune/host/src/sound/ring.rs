//! Sound on its way from the tap on a player to Tint's own output
//! (`AudioRing` on the Mac). One thread writes, the system's for the tap, and
//! one reads, the system's for the output. Neither waits for the other and
//! neither allocates.
//!
//! The reader holds back a cushion before it plays, so that the two threads'
//! turns can come in any order without it running dry: one tap delivery and
//! 1024 frames, about 32 ms at 48 kHz. That is the delay the equalizer adds.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

/// Frames it holds: two thirds of a second at 48 kHz.
pub const CAPACITY: usize = 1 << 15;

/// Interleaved stereo. The samples are atomics only so that two threads may
/// share them; on both of Tint's processors that is a plain load and store.
pub struct Ring {
    samples: Box<[[AtomicU32; 2]]>,
    /// Frames written so far. The writer's alone to change, and it only grows.
    written: AtomicUsize,
    /// The largest delivery so far, which the cushion has to cover.
    largest: AtomicUsize,
    /// Counts the reader's turns, to tell an output that has stopped asking for
    /// sound while the player it came from is still kept quiet.
    turns: AtomicUsize,
    /// The reader is to give nothing more.
    hushed: AtomicBool,
}

impl Ring {
    pub fn new() -> Arc<Ring> {
        let samples = (0..CAPACITY).map(|_| [AtomicU32::new(0), AtomicU32::new(0)]).collect();
        Arc::new(Ring { samples, written: AtomicUsize::new(0), largest: AtomicUsize::new(0), turns: AtomicUsize::new(0), hushed: AtomicBool::new(false) })
    }

    /// The player is about to be heard again. The reader's next turn fades out, and from then
    /// on it gives silence: what was held back would be heard a second time.
    pub fn hush(&self) {
        self.hushed.store(true, Ordering::Relaxed);
    }

    pub fn turns(&self) -> usize {
        self.turns.load(Ordering::Relaxed)
    }

    /// The writer's side, before a delivery that it writes in parts: the cushion covers all of it.
    pub fn expect(&self, frames: usize) {
        self.largest.fetch_max(frames, Ordering::Relaxed);
    }

    /// The writer's side.
    pub fn write(&self, sound: &[f32]) {
        let frames = sound.len() / 2;
        if frames == 0 || frames > CAPACITY {
            return;
        }
        let start = self.written.load(Ordering::Relaxed);
        for (index, frame) in sound.as_chunks::<2>().0.iter().enumerate() {
            let slot = &self.samples[(start + index) % CAPACITY];
            slot[0].store(frame[0].to_bits(), Ordering::Relaxed);
            slot[1].store(frame[1].to_bits(), Ordering::Relaxed);
        }
        self.expect(frames);
        self.written.store(start + frames, Ordering::Release);
    }

    /// The other end. It starts at what is written from now on.
    pub fn reader(self: &Arc<Ring>) -> Reader {
        Reader { read: self.written.load(Ordering::Acquire), primed: false, faded: false, ring: self.clone() }
    }
}

pub struct Reader {
    ring: Arc<Ring>,
    read: usize,
    primed: bool,
    faded: bool,
}

impl Reader {
    /// Fills `sound`, with silence where there is none yet. False when all of
    /// it is silence.
    pub fn read(&mut self, sound: &mut [f32]) -> bool {
        let ring = &*self.ring;
        ring.turns.fetch_add(1, Ordering::Relaxed);
        let frames = sound.len() / 2;
        let end = ring.written.load(Ordering::Acquire);
        let cushion = ring.largest.load(Ordering::Relaxed) + (2 * frames).max(1024);
        let mut waiting = end - self.read;
        // Far behind (the output stalled, or its clock runs slower than the
        // tap's): on to the newest sound rather than play ever later.
        if waiting > (3 * cushion).max(cushion + 4096) || waiting > CAPACITY {
            waiting = cushion.min(CAPACITY).min(end);
            self.read = end - waiting;
        }
        self.primed |= waiting >= cushion;
        let count = if self.primed { frames.min(waiting) } else { 0 };
        let (heard, rest) = sound.split_at_mut(count * 2);
        for (index, frame) in heard.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            let slot = &ring.samples[(self.read + index) % CAPACITY];
            frame[0] = f32::from_bits(slot[0].load(Ordering::Relaxed));
            frame[1] = f32::from_bits(slot[1].load(Ordering::Relaxed));
        }
        rest.fill(0.0);
        self.read += count;
        if count < frames {
            // Ran dry: the cushion is gathered again before the sound goes on.
            self.primed = false;
        }
        if ring.hushed.load(Ordering::Relaxed) {
            if std::mem::replace(&mut self.faded, true) {
                sound.fill(0.0);
                return false;
            }
            for (index, frame) in sound.as_chunks_mut::<2>().0.iter_mut().enumerate() {
                let level = 1.0 - (index + 1) as f32 / frames as f32;
                *frame = frame.map(|sample| sample * level);
            }
        }
        count > 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// Writes a ramp, each frame its own number with the right channel negated,
    /// so that a frame lost, repeated or torn shows in what is read. The tests
    /// start it past 0, which is what silence reads as.
    struct Ramp {
        ring: Arc<Ring>,
        reader: Reader,
        written: usize,
    }

    impl Ramp {
        fn new() -> Ramp {
            let ring = Ring::new();
            Ramp { reader: ring.reader(), ring, written: 1 }
        }

        fn write(&mut self, frames: usize) {
            let sound: Vec<f32> = (self.written..self.written + frames).flat_map(|frame| [frame as f32, -(frame as f32)]).collect();
            self.ring.write(&sound);
            self.written += frames;
        }

        fn read(&mut self) -> Vec<usize> {
            let mut sound = [1.0; 1024];
            let any = self.reader.read(&mut sound);
            let heard: Vec<usize> = sound.as_chunks::<2>().0.iter().filter(|frame| frame[0] != 0.0).map(|frame| {
                assert_eq!(frame[0], -frame[1], "a frame came apart");
                frame[0] as usize
            }).collect();
            assert_eq!(any, !heard.is_empty());
            heard
        }
    }

    fn run(from: usize, frames: usize) -> Vec<usize> {
        (from..from + frames).collect()
    }

    #[test]
    fn the_sound_waits_for_its_cushion_and_then_comes_whole() {
        let mut ramp = Ramp::new();
        assert!(ramp.read().is_empty(), "an empty ring gives silence");
        ramp.write(512);
        ramp.write(512);
        assert!(ramp.read().is_empty(), "one delivery and 1024 frames are held back");
        ramp.write(512);
        assert_eq!(ramp.read(), run(1, 512));
        // The two sides taking turns in every order two clocks can produce, each
        // at most two turns ahead of the other.
        let (mut next, mut writes, mut reads, mut dice) = (513, 0i32, 0i32, 12345u32);
        for _ in 0..4000 {
            dice = dice.wrapping_mul(1_103_515_245).wrapping_add(12345);
            if writes - reads >= 2 || (reads - writes < 2 && dice & 0x10000 == 0) {
                assert_eq!(ramp.read(), run(next, 512));
                next += 512;
                reads += 1;
            } else {
                ramp.write(512);
                writes += 1;
            }
        }
        assert!(ramp.written > CAPACITY * 10, "the turns wrapped the ring many times");

        // The player pauses: what is left plays out, and the cushion is gathered
        // again before the sound goes on, with nothing lost.
        let tail: Vec<usize> = (0..8).flat_map(|_| ramp.read()).collect();
        assert_eq!(tail, run(next, ramp.written - next));
        let next = ramp.written;
        ramp.write(512);
        assert!(ramp.read().is_empty());
        ramp.write(512);
        ramp.write(512);
        assert_eq!(ramp.read(), run(next, 512));
    }

    #[test]
    fn an_output_that_stalled_goes_on_at_the_newest_sound() {
        let mut ramp = Ramp::new();
        for _ in 0..40 {
            ramp.write(512);
        }
        let heard = ramp.read();
        let behind = ramp.written - heard[0];
        assert!((512..=1536).contains(&behind), "{behind} frames behind");
        // And a reader made now starts at what comes next.
        let mut fresh = ramp.ring.reader();
        let before = ramp.written;
        (0..4).for_each(|_| ramp.write(512));
        let mut sound = [0.0; 1024];
        assert!(fresh.read(&mut sound));
        assert_eq!(sound[0] as usize, before);
        assert_eq!(ramp.ring.turns(), 2);
    }

    #[test]
    fn once_hushed_it_fades_and_stays_silent_whatever_still_comes() {
        let ring = Ring::new();
        let mut reader = ring.reader();
        let mut sound = [0.0; 1024];
        (0..4).for_each(|_| ring.write(&[0.5; 2048]));
        assert!(reader.read(&mut sound) && sound == [0.5; 1024]);
        ring.hush();
        assert!(reader.read(&mut sound));
        let steepest = sound.as_chunks::<2>().0.windows(2).map(|frames| (frames[0][0] - frames[1][0]).abs()).fold(0.0f32, f32::max);
        assert!(sound[0] > 0.49 && sound[1022] == 0.0 && steepest < 0.002, "from {} to {}, by {steepest}", sound[0], sound[1022]);
        for _ in 0..4 {
            ring.write(&[0.5; 1024]);
            assert!(!reader.read(&mut sound) && sound == [0.0; 1024]);
        }
    }

    /// Some Bluetooth devices deliver seldom and much.
    #[test]
    fn long_bursts_get_a_longer_cushion() {
        let mut ramp = Ramp::new();
        ramp.write(4096);
        assert!(ramp.read().is_empty(), "a delivery needs more than itself as a cushion");
        ramp.write(4096);
        let mut next = 1;
        for turn in 0..400 {
            if turn % 8 == 7 {
                ramp.write(4096);
            }
            assert_eq!(ramp.read(), run(next, 512), "turn {turn}");
            next += 512;
        }
    }

    /// A writer and a reader at their own pace on two threads: whatever the
    /// interleaving, what is read was written, is whole and moves forward.
    #[test]
    fn frames_stay_whole_and_in_order_between_two_threads() {
        let ring = Ring::new();
        let done = Arc::new(AtomicBool::new(false));
        let writer = std::thread::spawn({
            let (ring, done) = (ring.clone(), done.clone());
            move || {
                let mut next = 1usize;
                while !done.load(Ordering::Relaxed) {
                    let sound: Vec<f32> = (next..next + 480).flat_map(|frame| [frame as f32, -(frame as f32)]).collect();
                    ring.write(&sound);
                    // An f32 counts whole numbers to 2^24.
                    next = if next + 960 < 1 << 24 { next + 480 } else { 1 };
                    std::thread::sleep(Duration::from_micros(300));
                }
            }
        });
        let mut reader = ring.reader();
        let (mut last, mut heard, began) = (0usize, 0usize, Instant::now());
        let mut sound = [0.0f32; 1024];
        while heard < 200_000 && began.elapsed() < Duration::from_secs(20) {
            reader.read(&mut sound);
            for frame in sound.as_chunks::<2>().0.iter().filter(|frame| frame[0] != 0.0) {
                let now = frame[0] as usize;
                assert_eq!(frame[0], -frame[1], "torn");
                assert!(now > last || now < 2000, "{now} after {last}");
                (last, heard) = (now, heard + 1);
            }
            std::thread::sleep(Duration::from_micros(300));
        }
        done.store(true, Ordering::Relaxed);
        writer.join().unwrap();
        assert!(heard > 50_000, "only {heard} frames in {:?}", began.elapsed());
    }
}
