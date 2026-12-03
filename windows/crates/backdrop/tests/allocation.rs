//! No allocation per frame: the Mac's rule for the live backgrounds
//! (`frameAllocations` in Tests/BackgroundTests.swift), held here for the
//! animator. Alone in its own test binary, because the count is of the whole process.

mod common;

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicU64, Ordering};

use common::{FORMAT, frames, palette};
use tint_backdrop::offscreen::{Gpu, Offscreen};
use tint_backdrop::{BackgroundAnimator, BackgroundConfiguration, Renderer};

struct Counting;

static ALLOCATIONS: AtomicU64 = AtomicU64::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        unsafe { System.realloc(pointer, layout, size) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// One test, so nothing else in the process allocates while it counts.
#[test]
fn a_frame_allocates_nothing_in_the_animator() {
    let frames = frames("loud");
    let mut animator = BackgroundAnimator::new();
    animator.configure(BackgroundConfiguration { colors: palette("sunset"), ..Default::default() }, false);
    let mut sink = 0.0f32;
    let before = ALLOCATIONS.load(Ordering::Relaxed);
    for frame in &frames {
        animator.receive(frame);
        animator.step(1.0 / 60.0);
        sink += animator.fluid_uniforms(1600.0, 1000.0).motion[0];
        animator.step(1.0 / 60.0);
        sink += animator.fluid_uniforms(1600.0, 1000.0).blobs[5][2];
    }
    for _ in 0..140 {
        animator.coast(1.0 / 60.0);
        sink += animator.fluid_uniforms(1600.0, 1000.0).size[2];
    }
    let playing = ALLOCATIONS.load(Ordering::Relaxed) - before;
    assert!(sink.is_finite());
    assert_eq!(playing, 0, "receiving, stepping, coasting and building uniforms must not allocate");

    // What wgpu itself allocates to encode and submit a frame, for the record:
    // the renderer adds no buffer, texture, bind group or collection of its own.
    let gpu = Gpu::request().expect("a GPU or the software adapter");
    let mut renderer = Renderer::new(&gpu.device, &gpu.queue, FORMAT).expect("the shaders must compile");
    let offscreen = Offscreen::new(&gpu, 256, 160, FORMAT);
    for _ in 0..10 {
        renderer.draw(offscreen.view(), &animator, 256.0, 160.0);
    }
    gpu.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    let before = ALLOCATIONS.load(Ordering::Relaxed);
    let start = std::time::Instant::now();
    for _ in 0..100 {
        animator.step(1.0 / 60.0);
        renderer.draw(offscreen.view(), &animator, 256.0, 160.0);
    }
    let microseconds = start.elapsed().as_secs_f64() * 1e6 / 100.0;
    let drawing = (ALLOCATIONS.load(Ordering::Relaxed) - before) as f64 / 100.0;
    gpu.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    println!("A drawn frame: {drawing:.1} allocations, all inside wgpu and the driver, and {microseconds:.0} microseconds to step, encode and submit");
}
