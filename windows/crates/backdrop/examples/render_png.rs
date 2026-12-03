//! Draws every live background to PNG files with no window, and says which
//! adapter drew and how long a frame of each kind took. For looking at what a machine draws, above all
//! GitHub's Windows one, which has no GPU and draws with Direct3D's software
//! adapter:
//!
//! ```sh
//! cargo run --release -p tint-backdrop --example render_png -- [OUT_DIR] [WIDTHxHEIGHT]
//! ```
//!
//! Fluid's pictures are the four moments the Mac app's Metal renderer was
//! recorded at (tests/reference). At their own size, 973x616, each is also
//! measured against the Mac's. The other kinds are drawn after a drop of the
//! recorded music (tests/metal_reference.rs holds them to the Mac's). `TINT_BACKDROP_SOFTWARE=1` draws with the software
//! adapter even where there is a GPU.

#[path = "../tests/common/mod.rs"]
mod common;

use std::path::PathBuf;

use common::{FORMAT, REFERENCE_HEIGHT, REFERENCE_WIDTH, STATES, distance, state, write_png};
use tint_backdrop::{BackgroundAnimator, BackgroundConfiguration, BackgroundKind, Renderer};
use tint_backdrop::offscreen::{Gpu, Offscreen};

fn main() {
    let mut out = PathBuf::from("backdrop-pictures");
    let (mut width, mut height) = (REFERENCE_WIDTH, REFERENCE_HEIGHT);
    for argument in std::env::args().skip(1) {
        match argument.split_once('x').map(|(w, h)| (w.parse(), h.parse())) {
            Some((Ok(w), Ok(h))) => (width, height) = (w, h),
            _ => out = PathBuf::from(argument),
        }
    }
    let gpu = match Gpu::request() {
        Ok(gpu) => gpu,
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(1);
        }
    };
    println!("Adapter: {}", gpu.description());
    let started = std::time::Instant::now();
    let mut renderer = match Renderer::new(&gpu.device, &gpu.queue, FORMAT) {
        Ok(renderer) => renderer,
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(1);
        }
    };
    println!("Shaders compiled in {:.0} ms", started.elapsed().as_secs_f64() * 1000.0);
    std::fs::create_dir_all(&out).expect("the output folder must be writable");
    let mut offscreen = Offscreen::new(&gpu, width, height, FORMAT);
    let at_reference_size = (width, height) == (REFERENCE_WIDTH, REFERENCE_HEIGHT);
    for name in STATES {
        let state = state(name);
        let uniforms = state.uniforms.resized(width as f32, height as f32);
        let picture = offscreen.render_fluid(&renderer, &uniforms).to_vec();
        let path = out.join(format!("fluid-{name}.png"));
        write_png(&path, &picture, width, height);
        // The least of five runs of 60 frames: a software adapter takes tens of
        // milliseconds a frame, and this must not take minutes on it.
        let milliseconds = offscreen.milliseconds_per_frame(&renderer, &uniforms, 60, 5);
        print!("{}: {width}x{height}, {milliseconds:.3} ms a frame", path.display());
        if at_reference_size {
            print!("; against Metal: {}", distance(&picture, &state.metal));
        }
        println!();
    }
    // Every other kind after a drop of the recorded music, at the size asked
    // for: its pipelines' first compile, then a frame as it costs while playing.
    let music = common::frames("loud");
    for (name, kind) in KINDS {
        let started = std::time::Instant::now();
        if let Err(error) = renderer.prepare(kind) {
            println!("{name}: {error}");
            continue;
        }
        let compiled = started.elapsed().as_secs_f64() * 1000.0;
        let mut animator = BackgroundAnimator::new();
        animator.configure(BackgroundConfiguration { kind, colors: common::palette("sunset"), ..Default::default() }, false);
        for frame in music.iter().take(90) {
            animator.advance(1.0 / 30.0, frame);
        }
        let path = out.join(format!("{name}.png"));
        write_png(&path, offscreen.render(&mut renderer, &animator), width, height);
        let milliseconds = offscreen.milliseconds_per_frame_playing(&mut renderer, &animator, 60, 5);
        println!(
            "{}: {width}x{height}, {milliseconds:.3} ms a frame, pipelines compiled in {compiled:.0} ms, {:.2} MB of textures of its own",
            path.display(),
            renderer.texture_bytes() as f64 / 1e6
        );
    }
}

const KINDS: [(&str, BackgroundKind); 4] =
    [("beams", BackgroundKind::Beams), ("rain", BackgroundKind::Rain), ("highway", BackgroundKind::Highway), ("chladni", BackgroundKind::Chladni)];
