//! Nothing on the way from a captured block to a frame may allocate: the
//! capture side runs beside the sound, and the Mac app holds its analysis to
//! the same rule. One test, so that nothing else in this binary allocates on
//! its thread while it counts.

mod signals;

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};

use tint_audio::{Feed, Pump, Resampler};

struct Counting;

static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static WATCHED: Cell<bool> = const { Cell::new(false) };
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if WATCHED.try_with(Cell::get).unwrap_or(false) {
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        }
        // SAFETY: the caller's contract is passed on unchanged.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        // SAFETY: `pointer` came from `System.alloc` above with this layout.
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

#[test]
fn capture_resampling_and_analysis_allocate_nothing() {
    let scenario = signals::groove();
    let interleaved: Vec<f32> = scenario.left.iter().zip(&scenario.right).flat_map(|(l, r)| [*l, *r]).collect();
    let feed = Feed::new();
    feed.set_enabled(true);
    let mut pump = Pump::new();
    let mut resampler = Resampler::new(48_000).unwrap();
    pump.tick(&feed);

    WATCHED.set(true);
    let mut heard = 0.0_f32;
    // The sound as a 48 kHz capture would deliver it (the pitch is beside the
    // point here): 480 frames at a time, three deliveries to a tick, and a
    // reset on the way.
    for (i, packet) in interleaved.chunks(960).enumerate() {
        resampler.process(packet, |block| feed.capture_interleaved(block));
        feed.capture(&scenario.left[..64], &scenario.right[..64]);
        if i % 3 == 2 {
            heard = heard.max(pump.tick(&feed).rms);
        }
        if i == 300 {
            feed.reset();
            resampler.reset();
        }
    }
    WATCHED.set(false);

    assert!(heard > 0.05, "the frames must have had sound in them ({heard})");
    assert_eq!(ALLOCATIONS.load(Ordering::Relaxed), 0);
}
