//! What a tick costs. The analysis runs on the thread that reads the sound, thirty times a second, and the
//! motions with every picture, so neither may ask for memory on the way.

mod common;

use common::{BLOCK, Step};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::hint::black_box;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;
use tint_song::{Analyzer, BackgroundAnimator, BackgroundConfiguration, BackgroundKind, SpectrumFrame};

struct Counting;

static ASKED: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static WATCHED: Cell<bool> = const { Cell::new(false) };
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if WATCHED.try_with(Cell::get).unwrap_or(false) {
            ASKED.fetch_add(1, Ordering::Relaxed);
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

fn animators() -> Vec<BackgroundAnimator> {
    let kinds = [BackgroundKind::Fluid, BackgroundKind::Beams, BackgroundKind::Rain, BackgroundKind::Highway];
    let made = kinds.map(|kind| {
        let mut animator = BackgroundAnimator::new();
        animator.configure(BackgroundConfiguration { kind, strobe: true, ..Default::default() }, false);
        animator
    });
    made.into()
}

fn picture(animator: &BackgroundAnimator) {
    match animator.configuration().kind {
        BackgroundKind::Fluid => _ = black_box(animator.fluid_uniforms(973.0, 616.0)),
        BackgroundKind::Beams => _ = black_box(animator.beam_uniforms(973.0, 616.0)),
        BackgroundKind::Rain => _ = black_box(animator.rain_uniforms(973.0, 616.0)),
        _ => _ = black_box(animator.highway_scene(973.0, 616.0)),
    }
}

/// A whole song, with a jump and a pause in it and phrases that come back.
#[test]
fn neither_a_tick_nor_a_picture_asks_for_memory() {
    let (song, mut analyzer, mut animators) = (common::score(), Analyzer::new(), animators());
    let (mut at, mut cut, mut loudest, mut known) = (0, true, 0.0_f32, 0);
    WATCHED.set(true);
    for step in &song.steps {
        let Step::Block(count) = *step else {
            if *step != Step::Cover {
                analyzer.reset(*step == Step::Pause);
                animators.iter_mut().for_each(|animator| animator.coast(1.0 / 60.0));
                cut = true;
            }
            continue;
        };
        let frame = analyzer.process(&song.sound[0][at..at + count], &song.sound[1][at..at + count]);
        let frame = SpectrumFrame { cut: std::mem::take(&mut cut), ..frame };
        at += count;
        loudest = loudest.max(frame.rms);
        known += usize::from(frame.layers.theme.lag_blocks > 0);
        for animator in &mut animators {
            animator.advance(1.0 / 30.0, &frame);
            picture(animator);
        }
    }
    WATCHED.set(false);
    assert!(loudest > 0.05 && known > 100, "the song had sound and a phrase that came back: {loudest}, {known}");
    assert_eq!(ASKED.load(Ordering::Relaxed), 0);
}

/// `cargo test --release -p tint-song --test cost -- --ignored --nocapture`: true in an optimised build only.
#[test]
#[ignore = "measures, and only means something in an optimised build with nothing else running"]
fn what_a_tick_costs() {
    // Busy on purpose: noise in every band, tones for the pitches, a beat for the tempo, and the channels different.
    const BLOCKS: usize = 2700;
    let mut state = 1_u32;
    let mut noise = move || {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (state >> 8) as f32 / 8_388_608.0 - 1.0
    };
    let sound: [Vec<f32>; 2] = std::array::from_fn(|_| {
        let sample = |n: usize| {
            let time = n as f32 / common::RATE;
            let beat = (-((n % 22_050) as f32) / 2500.0).exp() * (std::f32::consts::TAU * 60.0 * time).sin();
            let tone = (std::f32::consts::TAU * 440.0 * time).sin() + 0.5 * (std::f32::consts::TAU * 1320.0 * time).sin();
            0.5 * beat + 0.1 * tone + 0.1 * noise()
        };
        (0..BLOCKS * BLOCK).map(sample).collect()
    });
    let mut analyzer = Analyzer::new();
    let blocks = sound[0].chunks(BLOCK).zip(sound[1].chunks(BLOCK));
    let (frames, times): (Vec<SpectrumFrame>, Vec<f64>) = blocks
        .map(|(left, right)| {
            let began = Instant::now();
            let frame = analyzer.process(left, right);
            (frame, began.elapsed().as_secs_f64() * 1e6)
        })
        .unzip();
    tell("the analysis of a block", times);
    for mut animator in animators() {
        let times = frames.iter().map(|frame| {
            let began = Instant::now();
            animator.advance(1.0 / 30.0, frame);
            picture(&animator);
            began.elapsed().as_secs_f64() * 1e6
        });
        let times = times.collect();
        tell(&format!("{:?}'s motion", animator.configuration().kind), times);
    }
}

fn tell(what: &str, mut times: Vec<f64>) {
    times.sort_by(f64::total_cmp);
    let mean = times.iter().sum::<f64>() / times.len() as f64;
    let [half, most, worst] = [times.len() / 2, times.len() * 99 / 100, times.len() - 1].map(|i| times[i]);
    println!("{what}: {mean:.1} µs on average, {half:.1} in the middle, 99 of 100 under {most:.1}, {worst:.1} at worst");
}
