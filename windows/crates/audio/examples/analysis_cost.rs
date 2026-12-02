//! What a frame costs: `cargo run --release -p tint-audio --example analysis_cost`.
//! Analyses a minute and a half of noise, tones and beats in the blocks the app
//! reads, and prints the time a frame took. Plays nothing.

use std::time::Instant;

use tint_audio::{Analyzer, Feed, Pump, Resampler};

fn main() {
    const BLOCK: usize = 1470;
    const FRAMES: usize = 2700;
    // Busy on purpose: noise in every band, tones for the partials, a beat for
    // the tempo's autocorrelation, the channels different for the lead.
    let mut state = 1_u32;
    let mut noise = move || {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (state >> 8) as f32 / 8_388_608.0 - 1.0
    };
    let (mut left, mut right) = (Vec::with_capacity(FRAMES * BLOCK), Vec::with_capacity(FRAMES * BLOCK));
    for n in 0..FRAMES * BLOCK {
        let time = n as f32 / 44_100.0;
        let beat = (-((n % 22_050) as f32) / 2500.0).exp() * (std::f32::consts::TAU * 60.0 * time).sin();
        let tone = (std::f32::consts::TAU * 440.0 * time).sin() + 0.5 * (std::f32::consts::TAU * 1320.0 * time).sin();
        left.push(0.5 * beat + 0.1 * tone + 0.1 * noise());
        right.push(0.5 * beat + 0.1 * tone + 0.1 * noise());
    }

    let mut analyzer = Analyzer::new();
    let mut times = Vec::with_capacity(FRAMES);
    let mut kicks = 0;
    for (l, r) in left.chunks(BLOCK).zip(right.chunks(BLOCK)) {
        let begun = Instant::now();
        let frame = analyzer.process(l, r);
        times.push(begun.elapsed().as_secs_f64() * 1e6);
        kicks += (frame.layers.kick > 0.0) as usize;
    }
    report("Analyzer::process", &mut times);
    println!("  ({kicks} kicks found in {} s of sound)", FRAMES / 30);

    // The whole tick as the app runs it: three captured packets into the feed,
    // then the read and the analysis.
    let feed = Feed::new();
    feed.set_enabled(true);
    let mut pump = Pump::new();
    pump.tick(&feed);
    times.clear();
    for (l, r) in left.chunks(BLOCK).zip(right.chunks(BLOCK)) {
        let begun = Instant::now();
        for (a, b) in l.chunks(490).zip(r.chunks(490)) {
            feed.capture(a, b);
        }
        std::hint::black_box(pump.tick(&feed));
        times.push(begun.elapsed().as_secs_f64() * 1e6);
    }
    report("capture + Pump::tick", &mut times);

    // The conversion the tap does when Windows hands it 48 kHz: one 10 ms packet.
    let mut resampler = Resampler::new(48_000).expect("48 kHz is a rate");
    let packet: Vec<f32> = left.iter().zip(&right).take(480).flat_map(|(l, r)| [*l, *r]).collect();
    times.clear();
    for _ in 0..FRAMES {
        let begun = Instant::now();
        resampler.process(&packet, |block| {
            std::hint::black_box(block);
        });
        times.push(begun.elapsed().as_secs_f64() * 1e6);
    }
    report("Resampler, 10 ms from 48 kHz", &mut times);
}

fn report(what: &str, times: &mut [f64]) {
    times.sort_by(f64::total_cmp);
    let mean = times.iter().sum::<f64>() / times.len() as f64;
    println!(
        "{what}: mean {mean:.1} µs, median {:.1} µs, 99th percentile {:.1} µs, worst {:.1} µs",
        times[times.len() / 2],
        times[times.len() * 99 / 100],
        times[times.len() - 1]
    );
}
