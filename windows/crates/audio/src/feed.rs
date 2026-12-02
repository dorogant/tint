//! The samples on their way from the capture thread to the analysis: the Mac
//! core's `AnalysisTap` (core/src/analysis.rs) with the same behaviour. The
//! writer never waits and never allocates, and what the reader hasn't taken is
//! simply lost: the analysis only ever wants the newest 46 ms.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};

/// Stereo frames the ring holds: 93 ms at 44.1 kHz, 32 KiB. Three analysis
/// frames fit, so one late tick loses nothing the window would still have held.
pub const CAPACITY: usize = 4096;

struct Reader {
    consumer: rtrb::Consumer<f32>,
    generation: u64,
}

/// One writer, one reader, a lock-free ring of interleaved stereo between them.
/// Shared as an `Arc<Feed>`: the capture thread calls `capture`, the analysis
/// thread `read_latest`, and anyone may switch it on or off or call `reset`.
///
/// The two mutexes are there to make the ends shareable, not to be waited on.
/// The writer only ever tries its lock, so a second writer loses its block
/// instead of stalling the first, and the reader's is its own.
pub struct Feed {
    producer: Mutex<rtrb::Producer<f32>>,
    reader: Mutex<Reader>,
    enabled: AtomicBool,
    generation: AtomicU64,
}

impl Default for Feed {
    fn default() -> Self {
        Self::new()
    }
}

impl Feed {
    /// A feed that is switched off: nothing is kept until `set_enabled(true)`.
    pub fn new() -> Self {
        let (producer, consumer) = rtrb::RingBuffer::new(CAPACITY * 2);
        let feed = Self {
            producer: Mutex::new(producer),
            reader: Mutex::new(Reader { consumer, generation: 0 }),
            enabled: AtomicBool::new(false),
            generation: AtomicU64::new(0),
        };
        // On a Mac a mutex allocates the first time it is locked. Here, then,
        // and not on the capture thread's first block.
        drop(feed.producer.try_lock());
        drop(feed.reader.try_lock());
        feed
    }

    /// While off, `capture` keeps nothing. Either way what is in the ring now
    /// is thrown away, as by `reset`.
    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::Release);
        self.reset();
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::Acquire)
    }

    /// Marks everything captured so far as stale (another song, a seek, a new
    /// player): the next `read_latest` throws it away and reports a new generation.
    pub fn reset(&self) {
        self.generation.fetch_add(1, Ordering::AcqRel);
    }

    /// The capture thread's side, for separate channels. Keeps the frames that
    /// fit and drops the rest.
    pub fn capture(&self, left: &[f32], right: &[f32]) {
        let frames = left.len().min(right.len());
        self.write(frames, |frame, slot| {
            slot[0] = left[frame];
            slot[1] = right[frame];
        });
    }

    /// The capture thread's side, for left and right in turn as WASAPI delivers
    /// them. An odd sample at the end is ignored.
    pub fn capture_interleaved(&self, samples: &[f32]) {
        self.write(samples.len() / 2, |frame, slot| slot.copy_from_slice(&samples[frame * 2..frame * 2 + 2]));
    }

    fn write(&self, frames: usize, mut fill: impl FnMut(usize, &mut [f32])) {
        if !self.is_enabled() {
            return;
        }
        let Ok(mut producer) = self.producer.try_lock() else { return };
        let frames = frames.min(producer.slots() / 2);
        if frames == 0 {
            return;
        }
        let Ok(mut chunk) = producer.write_chunk(frames * 2) else { return };
        // The ring's size is even and only whole frames go in or out, so where
        // the chunk wraps, each half holds whole frames.
        let (first, second) = chunk.as_mut_slices();
        for (frame, slot) in first.chunks_exact_mut(2).chain(second.chunks_exact_mut(2)).enumerate() {
            fill(frame, slot);
        }
        chunk.commit_all();
    }

    /// The analysis thread's side: the newest frames that fit in `left` and
    /// `right`, oldest first, and the generation they belong to. Everything
    /// older is thrown away. When the generation has changed since the last
    /// call, or the feed is off, the ring is emptied and no frames come back:
    /// the caller resets its analyzer on a generation it hasn't seen.
    pub fn read_latest(&self, left: &mut [f32], right: &mut [f32]) -> (usize, u64) {
        let generation = self.generation.load(Ordering::Acquire);
        let mut reader = lock(&self.reader);
        if reader.generation != generation || !self.is_enabled() {
            let stale = reader.consumer.slots();
            if let Ok(chunk) = reader.consumer.read_chunk(stale) {
                chunk.commit_all();
            }
            reader.generation = generation;
            return (0, generation);
        }
        let available = reader.consumer.slots() / 2;
        let frames = available.min(left.len()).min(right.len());
        let discard = (available - frames) * 2;
        if discard > 0 {
            if let Ok(chunk) = reader.consumer.read_chunk(discard) {
                chunk.commit_all();
            }
        }
        if frames > 0 {
            if let Ok(chunk) = reader.consumer.read_chunk(frames * 2) {
                let (first, second) = chunk.as_slices();
                for (frame, pair) in first.chunks_exact(2).chain(second.chunks_exact(2)).enumerate() {
                    left[frame] = pair[0];
                    right[frame] = pair[1];
                }
                chunk.commit_all();
            }
        }
        (frames, generation)
    }
}

/// A panic elsewhere while a lock was held leaves the ring as usable as before.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    // The first three are the Mac core's tests of `AnalysisTap`, unchanged.

    #[test]
    fn disabled_feed_and_generation_reset_discard_samples() {
        let feed = Feed::new();
        let mut l = [0.; 8];
        let mut r = [0.; 8];
        feed.capture(&[1.; 8], &[2.; 8]);
        assert_eq!(feed.read_latest(&mut l, &mut r).0, 0);
        feed.set_enabled(true);
        feed.read_latest(&mut l, &mut r); // acknowledges the new generation
        feed.capture(&[1.; 8], &[-1.; 8]);
        assert_eq!(feed.read_latest(&mut l, &mut r).0, 8);
        assert_eq!(l, [1.; 8]);
        assert_eq!(r, [-1.; 8]);
        feed.capture(&[3.; 8], &[4.; 8]);
        feed.reset();
        assert_eq!(feed.read_latest(&mut l, &mut r).0, 0);
        feed.capture(&[5.; 8], &[6.; 8]);
        assert_eq!(feed.read_latest(&mut l, &mut r).0, 8);
        assert_eq!(l, [5.; 8]);
    }

    #[test]
    fn reader_keeps_latest_whole_stereo_frames() {
        let feed = Feed::new();
        feed.set_enabled(true);
        let mut l = [0.; 2];
        let mut r = [0.; 2];
        feed.read_latest(&mut l, &mut r);
        feed.capture(&[1., 2., 3., 4.], &[10., 20., 30., 40.]);
        assert_eq!(feed.read_latest(&mut l, &mut r).0, 2);
        assert_eq!(l, [3., 4.]);
        assert_eq!(r, [30., 40.]);
    }

    #[test]
    fn full_ring_never_blocks_the_writer_and_recovers() {
        let feed = Feed::new();
        feed.set_enabled(true);
        let mut l = [0.; 64];
        let mut r = [0.; 64];
        feed.read_latest(&mut l, &mut r);
        for _ in 0..200 {
            feed.capture(&[0.5; 64], &[-0.5; 64]);
        }
        assert_eq!(feed.read_latest(&mut l, &mut r).0, 64);
        assert_eq!(feed.read_latest(&mut l, &mut r).0, 0);
        feed.capture(&[1.; 64], &[0.; 64]);
        assert_eq!(feed.read_latest(&mut l, &mut r).0, 64);
        assert_eq!(l, [1.; 64]);
    }

    #[test]
    fn interleaved_samples_arrive_as_the_same_frames() {
        let feed = Feed::new();
        feed.set_enabled(true);
        let mut l = [0.; 4];
        let mut r = [0.; 4];
        feed.read_latest(&mut l, &mut r);
        feed.capture_interleaved(&[1., -1., 2., -2., 3., -3., 9.]);
        assert_eq!(feed.read_latest(&mut l, &mut r).0, 3);
        assert_eq!(l[..3], [1., 2., 3.]);
        assert_eq!(r[..3], [-1., -2., -3.]);
    }

    #[test]
    fn a_generation_is_reported_once_and_then_holds() {
        let feed = Feed::new();
        feed.set_enabled(true);
        let (mut l, mut r) = ([0.; 4], [0.; 4]);
        let first = feed.read_latest(&mut l, &mut r).1;
        assert_eq!(feed.read_latest(&mut l, &mut r).1, first);
        feed.reset();
        assert_eq!(feed.read_latest(&mut l, &mut r).1, first + 1);
    }

    /// A writer and a reader at full speed on two threads: every frame that
    /// arrives is whole (left and right still belong together) and in order,
    /// across every wrap of the ring.
    #[test]
    fn frames_stay_whole_and_in_order_between_two_threads() {
        let feed = Arc::new(Feed::new());
        feed.set_enabled(true);
        let (mut l, mut r) = (vec![0.0; 2048], vec![0.0; 2048]);
        feed.read_latest(&mut l, &mut r);
        let writer = {
            let feed = feed.clone();
            std::thread::spawn(move || {
                let mut block = [0.0_f32; 2 * 441];
                let mut next = 1.0_f32;
                for _ in 0..4000 {
                    for frame in block.chunks_exact_mut(2) {
                        frame[0] = next;
                        frame[1] = -next;
                        next += 1.0;
                    }
                    feed.capture_interleaved(&block);
                }
            })
        };
        let (mut last, mut read) = (0.0_f32, 0_usize);
        while !writer.is_finished() || read == 0 {
            let (frames, _) = feed.read_latest(&mut l, &mut r);
            for i in 0..frames {
                assert_eq!(r[i], -l[i], "a frame came apart");
                assert!(l[i] > last, "frames out of order: {} after {last}", l[i]);
                last = l[i];
            }
            read += frames;
        }
        writer.join().unwrap();
        assert!(read > 0);
    }
}
