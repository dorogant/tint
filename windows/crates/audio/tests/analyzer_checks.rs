//! The Mac app's own checks of its analyzer, carried over: the ten in
//! `Tests/Phase4Tests.swift`, the three on single tones from the Chladni part
//! of `Tests/BackgroundTests.swift`, and what the groove in `tests/signals`
//! should read as.

mod signals;

use tint_audio::analyzer::{self, Analyzer, SAMPLE_RATE, SIZE};
use tint_signal::{BANDS, SpectrumFrame};

fn tone(frequency: f32) -> Vec<f32> {
    (0..SIZE).map(|n| 0.7 * (std::f32::consts::TAU * frequency * n as f32 / SAMPLE_RATE as f32).sin()).collect()
}

fn loudest(values: &[f32]) -> usize {
    (0..values.len()).max_by(|&a, &b| values[a].total_cmp(&values[b])).unwrap()
}

fn peak(values: &[f32]) -> f32 {
    values.iter().copied().fold(0.0, f32::max)
}

#[test]
fn silence_is_a_quiet_frame() {
    let zero = vec![0.0; SIZE];
    let quiet = Analyzer::new().process(&zero, &zero);
    assert_eq!(quiet, SpectrumFrame::QUIET);
}

#[test]
fn a_tone_lands_in_its_band() {
    for frequency in [220.0_f32, 1000.0, 8000.0] {
        let input = tone(frequency);
        let frame = Analyzer::new().process(&input, &input);
        let band = loudest(&frame.bands);
        let centre = analyzer::band_frequency(band);
        assert!((centre / frequency).log2().abs() < 0.35, "{frequency} Hz read as band {band} ({centre} Hz)");
        assert!(frame.rms > 0.3 && frame.bands[band] > 0.6);
        assert!(frame.bands.iter().all(|value| value.is_finite() && (0.0..=1.0).contains(value)));
    }
}

#[test]
fn channels_in_antiphase_do_not_cancel() {
    let input = tone(1000.0);
    let inverted: Vec<f32> = input.iter().map(|sample| -sample).collect();
    let frame = Analyzer::new().process(&input, &inverted);
    assert!(frame.rms > 0.3 && peak(&frame.bands) > 0.4);
}

#[test]
fn the_right_channel_alone_is_heard() {
    let input = tone(1000.0);
    let frame = Analyzer::new().process(&vec![0.0; SIZE], &input);
    assert!(frame.rms > 0.2 && peak(&frame.bands) > 0.4);
}

#[test]
fn small_blocks_fill_the_window_and_a_reset_empties_it() {
    let input = tone(1000.0);
    let mut rolling = Analyzer::new();
    let mut frame = SpectrumFrame::QUIET;
    for block in input.chunks(256) {
        frame = rolling.process(block, block);
    }
    assert!(frame.rms > 0.3 && peak(&frame.bands) > 0.5);
    rolling.reset();
    let zero = vec![0.0; SIZE];
    assert_eq!(rolling.process(&zero, &zero), SpectrumFrame::QUIET, "a reset must erase the previous track");
}

/// Fine-tuned per song, not scripted: a steady band settles below the top,
/// and a new sound elsewhere in the spectrum stands out above it.
#[test]
fn a_steady_band_settles_and_a_new_sound_stands_out() {
    let mut adaptive = Analyzer::new();
    let low = tone(220.0);
    let mut settled = SpectrumFrame::QUIET;
    for _ in 0..150 {
        settled = adaptive.process(&low, &low);
    }
    let low_band = loudest(&settled.bands);
    assert!(settled.levels[low_band] < 0.75, "a steady band must settle, not stay pinned");
    let mixed: Vec<f32> = low.iter().zip(tone(4000.0)).map(|(a, b)| a + b).collect();
    let hit = adaptive.process(&mixed, &mixed);
    let high_band = low_band + 1 + loudest(&hit.bands[low_band + 1..BANDS]);
    assert!(hit.levels[high_band] > settled.levels[low_band] + 0.1, "a new sound must stand out");
    assert!(hit.levels.iter().all(|value| value.is_finite() && (0.0..=1.0).contains(value)));
}

#[test]
fn a_frame_falls_away_without_samples() {
    let input = tone(1000.0);
    let mut decay = Analyzer::new();
    let mut drained = decay.process(&input, &input);
    for _ in 0..30 {
        drained = decay.process(&[], &[]);
    }
    assert!(drained.rms < 0.001 && peak(&drained.bands) < 0.001 && peak(&drained.levels) < 0.001);
}

/// Frames of one plain tone, its phase running on from block to block.
fn held(pitch: f32, level: f32, frames: usize) -> SpectrumFrame {
    let mut analyzer = Analyzer::new();
    let mut frame = SpectrumFrame::QUIET;
    let mut phase = 0.0_f32;
    let mut samples = vec![0.0_f32; signals::BLOCK];
    for _ in 0..frames {
        for sample in &mut samples {
            phase += std::f32::consts::TAU * pitch / SAMPLE_RATE as f32;
            if phase > std::f32::consts::TAU {
                phase -= std::f32::consts::TAU;
            }
            *sample = level * phase.sin();
        }
        frame = analyzer.process(&samples, &samples);
    }
    frame
}

/// The analyzer has to name a tone's pitch far closer than a band is wide, or
/// the wrong figure rings on the plate.
#[test]
fn a_tone_is_heard_at_its_pitch_and_as_one_tone() {
    for pitch in [240.0_f32, 441.3, 1020.0, 2917.0, 6200.0] {
        let heard = held(pitch, 0.4, 15).partials;
        assert!((heard.frequency[0] - pitch).abs() < 2.5, "a {pitch} Hz tone was heard at {} Hz", heard.frequency[0]);
        assert!(heard.amplitude[0] > 4.0 * heard.amplitude[1], "and not as one tone: {:?}", heard.amplitude);
    }
    assert_eq!(held(0.0, 0.0, 15).partials.amplitude, [0.0; 8], "silence has no tones");
}

/// A sample that isn't a number must not stay in the frame for good.
#[test]
fn samples_that_are_not_numbers_count_as_silence() {
    let mut analyzer = Analyzer::new();
    let mut input = tone(1000.0);
    input[100] = f32::NAN;
    input[200] = f32::INFINITY;
    let frame = analyzer.process(&input, &input);
    assert!(frame.rms.is_finite() && frame.rms > 0.3);
    assert!(frame.bands.iter().chain(&frame.levels).all(|value| value.is_finite()));
}

/// Of a block longer than the window, the newest part is what counts.
#[test]
fn a_long_block_is_read_from_its_end() {
    let mut long = vec![0.0; 1000];
    long.extend(tone(1000.0));
    let whole = Analyzer::new().process(&long, &long);
    let end = Analyzer::new().process(&long[1000..], &long[1000..]);
    assert_eq!(whole, end);
}

/// The groove is 24 kicks at 120 beats a minute: every one is found, on the
/// frame it lands in or the next, and the tempo locks to it.
#[test]
fn a_groove_gives_its_kicks_and_its_tempo() {
    let mut analyzer = Analyzer::new();
    let mut frames = Vec::new();
    signals::groove().play(|block| {
        let (left, right) = block.unwrap();
        frames.push(analyzer.process(left, right));
    });
    let kicks: Vec<usize> = (0..frames.len()).filter(|&i| frames[i].layers.kick > 0.0).collect();
    assert_eq!(kicks.len(), 24, "kicks on frames {kicks:?}");
    for (beat, &frame) in kicks.iter().enumerate() {
        assert!((beat * 15..=beat * 15 + 1).contains(&frame), "kick {beat} on frame {frame}");
    }
    let last = frames.last().unwrap().layers;
    assert!((last.tempo - 120.0).abs() < 1.0, "the tempo read {}", last.tempo);
    assert!(last.confidence > 0.8, "and was held with confidence {}", last.confidence);
    // The voice comes in at four seconds, in the centre; before it the pad at
    // the sides is all the mids hold, and that counts for a third.
    let lead = |range: std::ops::Range<usize>| range.clone().map(|i| frames[i].layers.lead).sum::<f32>() / range.len() as f32;
    assert!(lead(240..360) > 2.0 * lead(60..120), "the voice must lead: {} against {}", lead(240..360), lead(60..120));
}
