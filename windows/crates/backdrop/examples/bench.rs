//! The live backgrounds' costs, as the Mac's `FLOE_BACKGROUND_ONLY=performance
//! scripts/test-background.sh` reports its own, for laying the two side by side on
//! the same machine:
//!
//! ```sh
//! cargo run --release -p tint-backdrop --example bench
//! ```
//!
//! Each kind is drawn at the size the Mac draws it for a 1500x950 pt window at 2x,
//! after a drop of the recorded music. Per kind: the wall time of a frame drawn
//! back to back (the GPU's time and wgpu's and the driver's queue on top, where the
//! Mac's figure is the GPU's own start to end), the CPU time to step the motion and
//! work out the uniforms, and the CPU time to encode and submit a frame.

#[path = "../tests/common/mod.rs"]
mod common;

use std::hint::black_box;
use std::time::Instant;

use common::FORMAT;
use tint_backdrop::offscreen::{Gpu, Offscreen};
use tint_backdrop::{BackgroundAnimator, BackgroundConfiguration, BackgroundKind, Renderer};

const KINDS: [(&str, BackgroundKind); 5] = [
    ("Fluid", BackgroundKind::Fluid),
    ("Beams", BackgroundKind::Beams),
    ("Rain", BackgroundKind::Rain),
    ("Highway", BackgroundKind::Highway),
    ("Chladni", BackgroundKind::Chladni),
];

fn main() {
    let gpu = Gpu::request().unwrap_or_else(|error| panic!("{error}"));
    println!("Adapter: {}", gpu.description());
    let mut renderer = Renderer::new(&gpu.device, &gpu.queue, FORMAT).expect("the renderer must build");
    let music = common::frames("loud");
    for (name, kind) in KINDS {
        renderer.prepare(kind).expect("the kind's pipelines must build");
        let (width, height) = kind.drawable_size((1500.0, 950.0), 2.0);
        let mut animator = BackgroundAnimator::new();
        let configuration = BackgroundConfiguration { kind, colors: common::palette("sunset"), beam_count: 8, ..Default::default() };
        animator.configure(configuration, false);
        for frame in music.iter().take(90) {
            animator.advance(1.0 / 30.0, frame);
        }
        let mut offscreen = Offscreen::new(&gpu, width, height, FORMAT);
        offscreen.render(&mut renderer, &animator);
        let frame_ms = offscreen.milliseconds_per_frame_playing(&mut renderer, &animator, 120, 5);
        let rate = f64::from(kind.frame_rate());

        // Motion and uniforms, as the Mac's "CPU per display frame": a music frame
        // received every other display frame, at 60 a second.
        let mut motion = animator.clone();
        let (w, h) = (width as f32, height as f32);
        let rounds = 20_000;
        let start = Instant::now();
        for round in 0..rounds {
            if round % 2 == 0 {
                motion.receive(&music[(round / 2) % music.len()]);
            }
            motion.step(1.0 / 60.0);
            match kind {
                BackgroundKind::Fluid => _ = black_box(motion.fluid_uniforms(w, h)),
                BackgroundKind::Beams => _ = black_box(motion.beam_uniforms(w, h)),
                BackgroundKind::Rain => _ = black_box(motion.rain_uniforms(w, h)),
                BackgroundKind::Highway => _ = black_box(motion.highway_scene(w, h)),
                // The plate makes its uniforms inside its renderer.
                _ => _ = black_box(motion.elapsed()),
            }
        }
        let motion_us = start.elapsed().as_secs_f64() * 1e6 / f64::from(rounds as u32);

        // Encoding and submitting alone: the GPU is let finish every 30 frames so
        // its queue never fills, and that wait is not counted.
        let mut encode = animator.clone();
        let mut spent = 0.0;
        let frames = 600;
        for index in 0..frames {
            encode.step(1.0 / 60.0);
            let start = Instant::now();
            renderer.draw(offscreen.view(), &encode, w, h);
            spent += start.elapsed().as_secs_f64();
            if index % 30 == 29 {
                gpu.device.poll(wgpu::PollType::wait_indefinitely()).expect("the GPU must finish");
            }
        }
        let encode_us = spent * 1e6 / f64::from(frames);
        println!(
            "{name} ({width}x{height}): {frame_ms:.2} ms a frame back to back ({:.1}% of the GPU at {rate:.0} Hz); motion and uniforms {motion_us:.1} µs; encode and submit {encode_us:.0} µs",
            frame_ms * rate / 10.0,
        );
    }
}
