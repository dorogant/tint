//! Time and memory of decoding a cover, for the numbers in src/decode.rs:
//! `cargo run --release -p tint-artwork --example measure`.
//! The cover is tests/fixtures/encoded/blobs-640.jpg, a drawn 640×640 JPEG of 133 KB.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Instant;
use tint_artwork::decode::{Image, downsample};
use tint_artwork::palette::CoverColorExtractor;

/// Counts what is allocated, on every thread, so a decode's peak can be read.
struct Counting;
static NOW: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let now = NOW.fetch_add(layout.size(), Relaxed) + layout.size();
        PEAK.fetch_max(now, Relaxed);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        NOW.fetch_sub(layout.size(), Relaxed);
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// The fastest of `runs` and the most memory any of them held beyond what was held before.
fn measure<T>(runs: usize, mut work: impl FnMut() -> T) -> (f64, usize, T) {
    let mut best = f64::INFINITY;
    let mut peak = 0;
    let mut last = None;
    for _ in 0..runs {
        drop(last.take());
        let before = NOW.load(Relaxed);
        PEAK.store(before, Relaxed);
        let start = Instant::now();
        last = Some(work());
        best = best.min(start.elapsed().as_secs_f64() * 1000.0);
        peak = peak.max(PEAK.load(Relaxed) - before);
    }
    (best, peak, last.unwrap())
}

fn main() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/encoded/blobs-640.jpg");
    let data = std::fs::read(&path).expect("the fixture cover");
    println!("{} ({} KB)", path.file_name().unwrap().to_string_lossy(), data.len() / 1024);
    let mut small: Option<Image> = None;
    for pixels in [96, 300, 600, 640, 720] {
        let (ms, peak, image) = measure(200, || downsample(&data, pixels).unwrap());
        println!(
            "shown at {pixels:>3} px: {}x{}, {ms:.2} ms, {} KB kept, {} KB at the most while decoding",
            image.width,
            image.height,
            image.bytes() / 1024,
            peak / 1024
        );
        if pixels == 96 {
            small = Some(image);
        }
    }
    let small = small.unwrap();
    let (ms, peak, colors) = measure(2000, || CoverColorExtractor::colors(&small).unwrap());
    println!("colours of the 96 px thumbnail: {:.0} µs, {} KB at the most (accent {:?})", ms * 1000.0, peak / 1024, colors.accent);
}
