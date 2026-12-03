//! The animator against the Mac's: the same scripted sequence through both
//! (tests/reference/sequence.txt holds what Swift's `BackgroundAnimator` gave),
//! and the checks of Tests/BackgroundTests.swift that need no picture.
//! Nothing here touches a GPU.

mod common;

use common::{SCENES, frames, palette, scene_uniforms};
use tint_backdrop::{BackgroundAnimator, BackgroundConfiguration, BackgroundKind, BeatDetector, FALLBACK_SHADES};
use tint_signal::SpectrumFrame;

#[test]
fn the_fallback_palette_is_the_macs() {
    assert_eq!(palette("fallback"), FALLBACK_SHADES.to_vec());
    assert_eq!(BackgroundConfiguration::default().colors, FALLBACK_SHADES.to_vec());
}

/// How far a value may be from Swift's: 2e-6 of it, or of 1 for the small ones.
/// On a Mac every value is the same to the bit (both call the system's `expf`
/// and `sinf`); the allowance is for Windows, whose own `expf` and `sinf` may
/// round the last bit the other way, 1.2e-7 of a value, and the flow clock adds
/// some hundreds of such steps up.
const TOLERANCE: f32 = 2e-6;

/// The same for Beams, Rain and Highway away from a Mac, and wider because
/// nobody has measured it there yet: their sequences are 2,700 steps long
/// where Fluid's is 600, and a car's place or a beam's angle is a sum over all
/// of them. On a Mac the test asks for every bit; on Windows it prints the
/// largest difference it found, which is the number to bring this down to.
const TOLERANCE_ELSEWHERE: f32 = 1e-4;

/// What following a sequence found.
struct Followed {
    states: usize,
    floats: u64,
    exact: u64,
    largest: f32,
}

/// Plays tests/reference/<file> through the animator op by op and holds every
/// state Swift wrote out to it.
fn follow(file: &str, kind: BackgroundKind, tolerance: f32) -> Followed {
    let path = common::reference().join(file);
    let script = std::fs::read_to_string(&path).unwrap();
    let tracks = [("loud", frames("loud")), ("coast", frames("coast")), ("hit", frames("hit"))];
    let mut animator = BackgroundAnimator::new();
    let mut found = Followed { states: 0, floats: 0, exact: 0, largest: 0.0 };
    for (number, line) in script.lines().enumerate().filter(|(_, line)| !line.starts_with('#')) {
        let mut words = line.split(' ');
        let op = words.next().unwrap();
        let rest: Vec<&str> = words.collect();
        let number = number + 1;
        match op {
            "configure" => {
                let v: Vec<f32> = rest[2..8].iter().map(|word| word.parse().unwrap()).collect();
                let mut configuration = BackgroundConfiguration {
                    kind,
                    colors: palette(rest.last().unwrap()),
                    neutral: rest[1] == "1",
                    reactivity: v[0],
                    speed: v[1],
                    glow: v[2],
                    punch: v[3],
                    vividness: v[4],
                    blur: v[5],
                    ..Default::default()
                };
                // Fluid's sequence was written before these two were: it has neither.
                if rest.len() == 11 {
                    configuration.beam_count = rest[8].parse().unwrap();
                    configuration.strobe = rest[9] == "1";
                }
                animator.configure(configuration, rest[0] == "1");
            }
            "receive" => {
                let track = &tracks.iter().find(|(name, _)| *name == rest[0]).unwrap().1;
                animator.receive(&track[rest[1].parse::<usize>().unwrap()]);
            }
            "step" => animator.step(rest[0].parse().unwrap()),
            "coast" => animator.coast(rest[0].parse().unwrap()),
            "settle" => assert_eq!(animator.settle(), rest[0] == "1", "{file} line {number}: settle"),
            "expect" => {
                let ours = scene_uniforms(&animator, 973.0, 616.0);
                let count = ours.len();
                assert_eq!(rest.len(), count + 3, "{file} line {number}: {kind:?} has {count} floats");
                for (i, (a, word)) in ours.iter().zip(&rest).enumerate() {
                    let b: f32 = word.parse().unwrap();
                    let off = (a - b).abs() / b.abs().max(1.0);
                    found.largest = found.largest.max(off);
                    found.exact += u64::from(a.to_bits() == b.to_bits());
                    assert!(off <= tolerance, "{file} line {number}: uniform float {i} is {a}, the Mac's is {b}");
                }
                let momentum: f32 = rest[count].parse().unwrap();
                assert!((animator.momentum() - momentum).abs() <= TOLERANCE, "{file} line {number}: momentum {} against {momentum}", animator.momentum());
                let elapsed: f64 = rest[count + 1].parse().unwrap();
                assert!((animator.elapsed() - elapsed).abs() <= 1e-9, "{file} line {number}: elapsed {} against {elapsed}", animator.elapsed());
                assert_eq!(animator.is_at_rest(), rest[count + 2] == "1", "{file} line {number}: at rest");
                found.states += 1;
                found.floats += count as u64;
            }
            other => panic!("{file} line {number}: unknown op {other}"),
        }
    }
    println!(
        "{kind:?}'s animator against Swift's: {} states, {} uniform floats, {} the same to the bit, largest difference {:e} of the value",
        found.states, found.floats, found.exact, found.largest
    );
    found
}

#[test]
fn follows_the_macs_animator_through_the_sequence() {
    let found = follow("sequence.txt", BackgroundKind::Fluid, TOLERANCE);
    assert!(found.states > 500, "the sequence must have been read ({} states)", found.states);
}

/// Beams, Rain and Highway through their own sequences: the groove, a cover
/// change with the strobe coming on, a pause to rest, playing again, every
/// setting off its default, one kick after silence, then eighteen seconds of
/// music (the beams change figure, lightning strikes three times) and a last
/// pause. Each is 420 states out of 2,700 steps.
#[test]
fn follows_the_macs_beams_rain_and_highway_through_their_sequences() {
    for (name, kind) in SCENES {
        let found = follow(&format!("sequence-{name}.txt"), kind, if cfg!(target_os = "macos") { TOLERANCE } else { TOLERANCE_ELSEWHERE });
        assert!(found.states >= 420, "the sequence must have been read ({} states)", found.states);
        // The same arithmetic in the same order with the same `sinf`, `expf` and `powf`.
        if cfg!(target_os = "macos") {
            assert_eq!(found.exact, found.floats, "on a Mac every float of {kind:?} is Swift's to the bit");
        }
    }
}

fn configuration(colors: &str) -> BackgroundConfiguration {
    BackgroundConfiguration { colors: palette(colors), ..Default::default() }
}

fn beats(frames: &[SpectrumFrame]) -> Vec<usize> {
    let mut detector = BeatDetector::new();
    (0..frames.len()).filter(|i| detector.update(&frames[*i], 1.0 / 30.0).beat > 0.0).collect()
}

/// `detectorChecks`, with the tracks the fixtures hold.
#[test]
fn the_detector_finds_the_grooves_beats() {
    let loud = frames("loud");
    let found = beats(&loud);
    assert!((10..=13).contains(&found.len()), "2 kicks a second for 6 s must give about 12 beats, got {}", found.len());
    // The track's kicks: the first at 0.25 s, then every half second. The Mac's
    // analyzer takes the track's first second to find them (it reports a hit on
    // the very first frame, where the sound starts from nothing).
    let kicks: Vec<usize> = (0..12).map(|k| ((0.25 + k as f32 * 0.5) * 30.0) as usize).collect();
    let settled: Vec<usize> = found.iter().copied().filter(|beat| *beat >= 30).collect();
    assert!(
        settled.len() == 10 && settled.iter().all(|beat| kicks.iter().any(|kick| kick.abs_diff(*beat) <= 2)),
        "beats must land on the kicks ({found:?} against {kicks:?})"
    );

    let quiet = &frames("hit")[..90];
    assert!(beats(quiet).is_empty(), "a soft pad without drums must not beat");
    let mut detector = BeatDetector::new();
    let mut quiet_energy = 0.0;
    for frame in quiet {
        quiet_energy = detector.update(frame, 1.0 / 30.0).energy;
    }
    let (mut loud_energy, mut peak_lift) = (0.0f32, 0.0f32);
    for frame in &loud[..90] {
        let pulse = detector.update(frame, 1.0 / 30.0);
        loud_energy = pulse.energy;
        peak_lift = peak_lift.max(pulse.lift);
    }
    assert!(loud_energy > quiet_energy + 0.25, "energy must follow loudness ({quiet_energy} to {loud_energy})");
    assert!(peak_lift > 0.8, "a drop after a quiet passage must lift ({peak_lift})");
}

/// `coastChecks` for Fluid, the part that is the animator's: what a pause does
/// to the drift. tests/fluid.rs has the part that is the picture's.
#[test]
fn a_pause_glides_to_rest_and_playing_picks_up_again() {
    let frames = frames("coast");
    let dt: f32 = 1.0 / 60.0;
    let steps = (BackgroundAnimator::WIND_DOWN / dt).ceil() as usize + 1;
    let mut animator = BackgroundAnimator::new();
    animator.configure(configuration("sunset"), false);
    let mut playing = 0.0;
    for frame in &frames {
        animator.receive(frame);
        for _ in 0..2 {
            let before = animator.fluid().flow();
            animator.step(dt);
            playing = (animator.fluid().flow() - before).abs();
        }
    }
    assert!(animator.momentum() == 1.0 && !animator.is_at_rest(), "a playing background has all its momentum");

    let (mut first, mut halfway, mut last, mut momentum) = (0.0, 0.0, 0.0, animator.momentum());
    let mut falling = true;
    let glow = animator.fluid().glow();
    for step in 0..steps {
        let before = animator.fluid().flow();
        animator.coast(dt);
        let moved = (animator.fluid().flow() - before).abs();
        if step == 0 {
            first = moved;
        }
        if step == (BackgroundAnimator::GLIDE / dt / 2.0) as usize {
            halfway = moved;
        }
        last = moved;
        falling = falling && animator.momentum() <= momentum;
        momentum = animator.momentum();
        if step == steps - 2 {
            assert!(!animator.is_at_rest(), "the wind-down takes its whole time");
        }
    }
    assert!(animator.is_at_rest() && animator.momentum() == 0.0 && falling, "the momentum must run out, never rising, and say when it has");
    assert!(playing > 0.0, "the fixture must be moving");
    assert!(first > playing * 0.9, "the first frame of a pause must keep its pace ({first} against {playing} playing)");
    assert!(halfway < first * 0.6 && halfway > first * 0.02, "halfway through the glide it must be slower and still moving ({halfway} against {first})");
    assert!(last == 0.0, "at rest nothing drifts ({last})");
    // The pause takes the pace away, not the music: the last pulse still holds the glow up.
    assert!(animator.fluid().glow() > glow * 0.5, "a paused background keeps its light (glow {glow} to {})", animator.fluid().glow());

    // The song goes on: the drift is back within half a second, and stays.
    for (i, frame) in frames.iter().take(30).enumerate() {
        animator.advance(1.0 / 30.0, frame);
        if i == 0 {
            assert!(!animator.is_at_rest() && animator.momentum() > 0.15, "playing again must move at once");
        }
        if i == 14 {
            assert!(animator.momentum() > 0.9, "half a second on, the drift is back ({})", animator.momentum());
        }
    }
    assert!(animator.momentum() == 1.0, "a second on, all of it");
    // Paused again before it was back: the glide starts from what there was.
    animator.coast(1.0);
    animator.step(0.05);
    let regained = animator.momentum();
    animator.coast(dt);
    assert!(animator.momentum() <= regained && animator.momentum() > regained * 0.9, "a second pause straight after must carry on from the pace there was");
}

/// A kick after a quiet stretch breathes the field in and lets it go (the
/// animator's side of `fluidChecks`).
#[test]
fn a_kick_makes_the_field_breathe_and_settle() {
    let hit = frames("hit");
    let mut animator = BackgroundAnimator::new();
    animator.configure(configuration("ocean"), false);
    let (mut hit_index, mut peak, mut at_peak_glow, mut quiet_glow) = (None, 0.0f32, 0.0f32, 0.0f32);
    for (i, frame) in hit.iter().enumerate() {
        animator.advance(1.0 / 30.0, frame);
        if i == 89 {
            quiet_glow = animator.fluid().glow();
        }
        if hit_index.is_none() && i >= 90 && animator.pulse().kick > 0.0 {
            hit_index = Some(i);
        }
        peak = peak.max(animator.fluid().breath().position);
        if hit_index.is_some_and(|at| i == at + 6) {
            at_peak_glow = animator.fluid().glow();
        }
    }
    assert!(hit_index.is_some(), "the kick after a quiet stretch must register");
    assert!(peak > 0.3 && peak <= 1.5, "a kick must make the field breathe ({peak})");
    assert!(at_peak_glow > quiet_glow + 0.1, "a kick must swell the glow ({quiet_glow} to {at_peak_glow})");
    assert!(animator.fluid().breath().position < peak * 0.5, "the breath must settle within a second ({})", animator.fluid().breath().position);
}

/// A cover change while playing crossfades the palette slot by slot; a paused one applies at once.
#[test]
fn a_new_cover_crossfades_and_a_paused_one_snaps() {
    let mut animator = BackgroundAnimator::new();
    animator.configure(configuration("sunset"), false);
    let sunset = *animator.colors();
    animator.configure(configuration("ocean"), true);
    assert_eq!(*animator.colors(), sunset, "a crossfade starts from the colours on screen");
    let mut turned = [0usize; 5];
    let frames = (BackgroundAnimator::CROSSFADE * 60.0) as usize + 2;
    for frame in 0..frames {
        animator.step(1.0 / 60.0);
        for (slot, color) in animator.colors().iter().enumerate() {
            if turned[slot] == 0 && *color != sunset[slot] {
                turned[slot] = frame + 1;
            }
        }
    }
    assert!(turned.windows(2).all(|pair| pair[0] < pair[1]), "each slot turns at its own moment ({turned:?})");
    let ocean = *animator.colors();
    assert!(!animator.settle(), "the crossfade is over after its time");
    let mut snapped = BackgroundAnimator::new();
    snapped.configure(configuration("ocean"), false);
    // To a rounding: `from + (to - from) * 1` is not always `to`.
    let close = |a: &[[f32; 3]; 5], b: &[[f32; 3]; 5]| a.iter().flatten().zip(b.iter().flatten()).all(|(a, b)| (a - b).abs() < 1e-6);
    assert!(close(snapped.colors(), &ocean), "a crossfade ends on the colours a paused change gives at once");

    animator.configure(configuration("navy"), true);
    animator.step(0.2);
    assert!(animator.settle() && !animator.settle(), "settle finishes a crossfade once");
    let mut navy = BackgroundAnimator::new();
    navy.configure(configuration("navy"), false);
    assert!(close(animator.colors(), navy.colors()), "a settled crossfade is on the new colours");
}

/// `BackgroundRenderer.pixelBudget`, `drawableSize` and `frameRate` for the
/// kinds ported from them. The sizes are the Mac's own for a 1500x950 point
/// window on a Retina display, which `scripts/test-background.sh` prints.
#[test]
fn each_kind_draws_within_the_macs_pixel_budget_at_the_macs_rate() {
    for (kind, rate, budget, window) in [
        (BackgroundKind::Beams, 60.0, 1_600_000.0, (1589, 1007)),
        (BackgroundKind::Rain, 60.0, 1_000_000.0, (1257, 796)),
        (BackgroundKind::Highway, 60.0, 750_000.0, (1088, 689)),
    ] {
        assert_eq!(kind.frame_rate(), rate, "{kind:?}");
        assert_eq!(kind.pixel_budget(), budget, "{kind:?}");
        assert_eq!(kind.drawable_size((1500.0, 950.0), 2.0), window, "{kind:?}");
        // A small view on a Retina display is drawn at full scale, a huge one at half a pixel a point.
        assert_eq!(kind.drawable_size((400.0, 300.0), 2.0), (800, 600), "{kind:?}");
        assert_eq!(kind.drawable_size((4000.0, 2000.0), 1.0), (2000, 1000), "{kind:?}");
    }
}

/// `BackgroundRenderer.drawableSize` and `frameRate` for Fluid.
#[test]
fn fluid_draws_within_its_pixel_budget_at_thirty_a_second() {
    let fluid = BackgroundKind::Fluid;
    assert_eq!(fluid.frame_rate(), 30.0);
    // A small view on a Retina display is drawn at full scale.
    assert_eq!(fluid.drawable_size((400.0, 300.0), 2.0), (800, 600));
    // A window of 1500x950 points, which the Mac's shader timings are quoted for,
    // comes to the 973x616 the reference pictures are drawn at.
    assert_eq!(fluid.drawable_size((1500.0, 950.0), 2.0), (973, 616));
    // A huge view is drawn at half a pixel a point, never fewer.
    assert_eq!(fluid.drawable_size((4000.0, 2000.0), 1.0), (2000, 1000));
    assert_eq!(fluid.drawable_size((0.0, 0.0), 2.0), (1, 1));
}
