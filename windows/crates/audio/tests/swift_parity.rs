//! The analyzer against the Mac app's, frame by frame.
//!
//! `tests/fixtures/*.json` are the frames the Swift `SpectrumAnalyzer` made of
//! the sounds in `tests/signals`. To make them again after the Swift analyzer
//! has changed:
//!
//! 1. `TINT_AUDIO_EXPORT=<dir> cargo test -p tint-audio --test swift_parity export`
//!    writes each sound as `<name>.f32` (interleaved stereo, little-endian) and
//!    `<name>.steps` (a block length or `reset` per line).
//! 2. A Swift program (`tests/fixtures/dump.swift`) compiled with `Sources/Floe/Visualization/SpectrumAnalyzer.swift`,
//!    as `scripts/test-phase4.sh` compiles its tests, plays each sound to a
//!    `SpectrumAnalyzer` and writes `<name>.json`: `rms`, `layers` (11 a frame, in
//!    the order of `MusicLayers`), `frequency` and `amplitude` (6 a frame) and
//!    `rest` for every frame, and `bands` and `levels` for every `every`th.
//!
//! `TINT_AUDIO_FIXTURES=<dir>` compares against fixtures in another directory,
//! which is how the agreement over every frame's bands was measured.

mod signals;

use std::path::PathBuf;

use serde_json::Value;
use tint_audio::Analyzer;
use tint_signal::{BANDS, Partials, SpectrumFrame};

/// How far a value may be from the Swift one: a hundred times the largest
/// difference seen on the Mac the fixtures were made on (1e-6 in the levels and
/// envelopes, which run 0…1; 5e-6 of a partial's pitch), to leave room for
/// another processor's transform and another system's logarithm, plus the six
/// figures the fixtures are written to. Pitches are in hertz, beats count up
/// without limit and tempo is in beats a minute, so those are held to a share
/// of their size. Hits must be found on the same frames exactly.
const TOLERANCE: f32 = 1e-4;
const RELATIVE: f32 = 1e-4;

fn fixtures() -> PathBuf {
    std::env::var_os("TINT_AUDIO_FIXTURES").map_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures"), PathBuf::from)
}

fn numbers(fixture: &Value, key: &str) -> Vec<f32> {
    fixture[key].as_array().unwrap_or_else(|| panic!("no {key} in the fixture")).iter().map(|value| value.as_f64().unwrap() as f32).collect()
}

fn layers(frame: &SpectrumFrame) -> [f32; 11] {
    let l = &frame.layers;
    [l.bass, l.low_mid, l.mid, l.high, l.lead, l.kick, l.snare, l.hat, l.beats, l.tempo, l.confidence]
}

const LAYER_NAMES: [&str; 11] = ["bass", "low_mid", "mid", "high", "lead", "kick", "snare", "hat", "beats", "tempo", "confidence"];

#[derive(Default)]
struct Worst {
    absolute: f32,
    what: String,
}

impl Worst {
    fn see(&mut self, difference: f32, what: impl FnOnce() -> String) {
        if difference > self.absolute {
            self.absolute = difference;
            self.what = what();
        }
    }
}

/// The largest differences from the Swift frames, by kind, after asserting
/// that none is past the tolerance.
fn compare(scenario: &signals::Scenario) -> [(&'static str, Worst); 5] {
    let path = fixtures().join(format!("{}.json", scenario.name));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let fixture: Value = serde_json::from_str(&text).unwrap();
    let every = fixture["every"].as_u64().unwrap() as usize;
    let (rms, layer, frequency, amplitude, rest) =
        (numbers(&fixture, "rms"), numbers(&fixture, "layers"), numbers(&fixture, "frequency"), numbers(&fixture, "amplitude"), numbers(&fixture, "rest"));
    let (bands, levels) = (numbers(&fixture, "bands"), numbers(&fixture, "levels"));

    let mut analyzer = Analyzer::new();
    let mut frames = Vec::new();
    scenario.play(|block| match block {
        Some((left, right)) => frames.push(analyzer.process(left, right)),
        None => analyzer.reset(),
    });
    assert_eq!(frames.len(), rms.len(), "{}: the fixture has another number of frames", scenario.name);

    let name = scenario.name;
    let mut worst = [("levels", Worst::default()), ("layers", Worst::default()), ("hits", Worst::default()), ("tempo", Worst::default()), ("partials", Worst::default())];
    let mut check = |kind: usize, i: usize, what: &str, ours: f32, theirs: f32, relative: bool| {
        let difference = (ours - theirs).abs();
        let allowed = if relative { TOLERANCE.max(RELATIVE * theirs.abs()) } else { TOLERANCE };
        assert!(difference <= allowed, "{name}, frame {i}, {what}: {ours} here, {theirs} in Swift");
        let measured = if relative { difference / theirs.abs().max(1.0) } else { difference };
        worst[kind].1.see(measured, || format!("{name} frame {i} {what}: {ours} against {theirs}"));
    };
    for (i, frame) in frames.iter().enumerate() {
        check(0, i, "rms", frame.rms, rms[i], false);
        for (j, value) in layers(frame).into_iter().enumerate() {
            let kind = match j {
                0..=4 => 1,
                5..=7 => 2,
                _ => 3,
            };
            // A hit found here and not there, or the other way round, is a
            // different answer however small the number.
            if kind == 2 {
                assert_eq!(value > 0.0, layer[i * 11 + j] > 0.0, "{name}, frame {i}: a {} in one and not the other", LAYER_NAMES[j]);
            }
            check(kind, i, LAYER_NAMES[j], value, layer[i * 11 + j], j >= 8);
        }
        for j in 0..Partials::COUNT {
            check(4, i, "a partial's pitch", frame.partials.frequency[j], frequency[i * 6 + j], true);
            check(4, i, "a partial's amplitude", frame.partials.amplitude[j], amplitude[i * 6 + j], false);
        }
        check(4, i, "the rest beside the partials", frame.partials.rest, rest[i], false);
        if i % every == 0 {
            for j in 0..BANDS {
                check(0, i, "a band", frame.bands[j], bands[i / every * BANDS + j], false);
                check(0, i, "a band's level", frame.levels[j], levels[i / every * BANDS + j], false);
            }
        }
    }
    worst
}

fn agrees(scenario: signals::Scenario) {
    for (kind, worst) in compare(&scenario) {
        println!("{:>9} {kind:<8} largest difference {:.2e}  ({})", scenario.name, worst.absolute, worst.what);
    }
}

#[test]
fn a_sweep_reads_as_in_swift() {
    agrees(signals::sweep());
}

#[test]
fn a_groove_reads_as_in_swift() {
    agrees(signals::groove());
}

#[test]
fn noise_reads_as_in_swift() {
    agrees(signals::noise());
}

#[test]
fn steady_tones_read_as_in_swift() {
    agrees(signals::tones());
}

#[test]
fn silence_and_pauses_read_as_in_swift() {
    agrees(signals::silence());
}

#[test]
fn uneven_blocks_and_a_reset_read_as_in_swift() {
    agrees(signals::irregular());
}

/// Not a check: writes the sounds for the Swift side when asked to.
#[test]
fn export() {
    let Some(directory) = std::env::var_os("TINT_AUDIO_EXPORT").map(PathBuf::from) else { return };
    std::fs::create_dir_all(&directory).unwrap();
    for scenario in signals::all() {
        let mut bytes = Vec::with_capacity(scenario.left.len() * 8);
        for (left, right) in scenario.left.iter().zip(&scenario.right) {
            bytes.extend_from_slice(&left.to_le_bytes());
            bytes.extend_from_slice(&right.to_le_bytes());
        }
        std::fs::write(directory.join(format!("{}.f32", scenario.name)), bytes).unwrap();
        let steps: String = scenario
            .steps
            .iter()
            .map(|step| match step {
                signals::Step::Block(count) => format!("{count}\n"),
                signals::Step::Reset => "reset\n".to_string(),
            })
            .collect();
        std::fs::write(directory.join(format!("{}.steps", scenario.name)), steps).unwrap();
    }
}
