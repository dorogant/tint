//! The Mac app's own analysis and motions, compiled here from its sources as they are and given the same
//! made-up song, and what they come to held against this crate's, block by block.

#![cfg(target_os = "macos")]

mod common;

use common::Step;
use std::fs;
use std::hash::{DefaultHasher, Hasher};
use std::path::{Path, PathBuf};
use std::process::Command;
use tint_song::{
    BANDS, BackgroundAnimator, BackgroundConfiguration, BackgroundKind, Change, MusicLayers, MusicalTheme, Partials, Pulse, Rgb, Section,
    SpectrumFrame,
};

const SOURCES: [&str; 9] = [
    "Visualization/SpectrumAnalyzer.swift",
    "Visualization/SongMemory.swift",
    "Visualization/BeatDetector.swift",
    "Visualization/BackgroundMotion.swift",
    "Visualization/BeamRig.swift",
    "Visualization/ChladniPlate.swift",
    "Visualization/PhysicalPlate.swift",
    "Visualization/VisualSettings.swift",
    "Images/CoverPalette.swift",
];

/// How far a number of the analysis may be from Swift's: what runs from 0 to 1, and as a share what doesn't.
/// The transforms are two different ones, and the largest difference in the song is 4e-6.
const TOLERANCE: f32 = 3e-5;

/// How far one of a motion may be, given the very frames Swift's was: the same arithmetic in the same order.
/// All but one in ten thousand are Swift's to the bit. Those are the floor lamps' of Beams, two places off in
/// the last digit at most: the system has two sines, `sinf` and the one of `__sincosf_stret`, whose last
/// digits differ for one angle in eight, and the two compilers don't choose the same one everywhere.
const MOTION: f32 = 1e-6;

/// The Swift program, built optimised as the app is. That takes eight seconds, so one of the same sources is kept.
fn reference(folder: &Path) -> PathBuf {
    let mut files = vec![PathBuf::from("tests/Reference.swift")];
    files.extend(SOURCES.map(|source| Path::new("../../Sources/Floe").join(source)));
    let mut hasher = DefaultHasher::new();
    files.iter().for_each(|file| hasher.write(&fs::read(file).unwrap()));
    let program = folder.join(format!("tint-song-reference-{:016x}", hasher.finish()));
    if !program.exists() {
        let made = folder.join("tint-song-reference-new");
        let status = Command::new("swiftc").args(["-swift-version", "6", "-O"]).args(&files).arg("-o").arg(&made).status().unwrap();
        assert!(status.success());
        fs::rename(made, &program).unwrap();
    }
    program
}

/// What Swift wrote, read in the order it was written.
struct Told(std::vec::IntoIter<f32>);

impl Told {
    fn take<const N: usize>(&mut self) -> [f32; N] {
        std::array::from_fn(|_| self.0.next().expect("Swift wrote as many numbers as are read here"))
    }

    fn many(&mut self, count: usize) -> Vec<f32> {
        self.0.by_ref().take(count).collect()
    }

    fn frame(&mut self) -> SpectrumFrame {
        let (bands, levels) = (self.take::<BANDS>(), self.take::<BANDS>());
        let [rms, bass, low_mid, mid, high, lead, contour, harmony, edge, width, activity] = self.take();
        let [kick, snare, hat, beats, tempo, confidence, motif, lag, section] = self.take();
        let section = [Section::Unknown, Section::Verse, Section::Chorus][section as usize];
        let theme = MusicalTheme { motif: motif as u8, lag_blocks: lag as u16, section };
        let layers = MusicLayers {
            bass, low_mid, mid, high, lead, contour, harmony, theme, edge, width, activity,
            kick, snare, hat, beats, tempo, confidence,
        };
        let partials = Partials { frequency: self.take(), amplitude: self.take(), rest: self.take::<1>()[0] };
        SpectrumFrame { bands, levels, rms, layers, partials, cut: false }
    }
}

/// The largest difference of a kind, and where it was.
#[derive(Default)]
struct Worst(f32, String);

impl Worst {
    fn see(&mut self, ours: f32, theirs: f32, scale: f32, what: impl Fn() -> String) {
        let off = (ours - theirs).abs() / scale;
        if off > self.0 || off.is_nan() {
            *self = Worst(off, format!("{}: {ours} here, {theirs} in Swift", what()));
        }
    }
}

const COVERS: [[Rgb; 5]; 2] = [
    [[0.93, 0.42, 0.21], [0.72, 0.18, 0.34], [0.98, 0.79, 0.38], [0.36, 0.12, 0.41], [0.85, 0.61, 0.55]],
    [[0.12, 0.44, 0.62], [0.31, 0.72, 0.66], [0.08, 0.2, 0.45], [0.77, 0.88, 0.9], [0.2, 0.55, 0.81]],
];

fn configurations(cover: usize) -> Vec<BackgroundConfiguration> {
    let kinds = [BackgroundKind::Fluid, BackgroundKind::Beams, BackgroundKind::Rain, BackgroundKind::Highway];
    let both = kinds.map(|kind| {
        let plain = BackgroundConfiguration { kind, colors: COVERS[cover].to_vec(), ..Default::default() };
        let wild = BackgroundConfiguration {
            colors: COVERS[1 - cover].to_vec(),
            neutral: true,
            reactivity: 1.4,
            speed: 1.3,
            glow: 1.5,
            punch: 1.6,
            vividness: 1.2,
            beam_count: 7,
            strobe: true,
            blur: 0.4,
            ..plain.clone()
        };
        [plain, wild]
    });
    both.into_iter().flatten().collect()
}

/// The phrase it follows, and all that its shader is given.
fn numbers(animator: &BackgroundAnimator) -> Vec<f32> {
    let (width, height) = (973.0, 616.0);
    let mut all = animator.motif().to_vec();
    match animator.configuration().kind {
        BackgroundKind::Fluid => all.extend_from_slice(bytemuck::cast_slice(&[animator.fluid_uniforms(width, height)])),
        BackgroundKind::Beams => all.extend_from_slice(bytemuck::cast_slice(&[animator.beam_uniforms(width, height)])),
        BackgroundKind::Rain => all.extend_from_slice(bytemuck::cast_slice(&[animator.rain_uniforms(width, height)])),
        _ => {
            all.extend_from_slice(bytemuck::cast_slice(&[animator.rain_pane_uniforms(width, height)]));
            all.extend_from_slice(bytemuck::cast_slice(&[animator.highway_uniforms(width, height)]));
        }
    }
    all
}

fn told(p: &Pulse) -> [f32; 21] {
    let change = match p.change {
        Change::None => 0.0,
        Change::Breakdown => 1.0,
        Change::Drop => 2.0,
        Change::Instrumentation => 3.0,
    };
    [
        p.beat, p.kick, p.snare, p.hat, p.energy, p.lift, p.bass, p.low_mid, p.mid, p.high, p.lead, p.width, p.contour,
        p.harmony, p.texture, p.groove, p.build, change, p.beats, p.tempo, p.confidence,
    ]
}

#[test]
fn a_song_sounds_and_moves_as_it_does_in_swift() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let program = reference(folder);
    let song = common::score();
    let [sound, steps, answer] = ["sound", "steps", "answer"].map(|name| folder.join(format!("tint-song-{name}")));
    let [left, right] = &song.sound;
    let samples: Vec<[f32; 2]> = left.iter().zip(right).map(|(left, right)| [*left, *right]).collect();
    fs::write(&sound, bytemuck::cast_slice(&samples)).unwrap();
    let write = |step: &Step| if let Step::Block(count) = step { count.to_string() } else { format!("{step:?}") };
    let written: Vec<String> = song.steps.iter().map(write).collect();
    fs::write(&steps, written.join("\n")).unwrap();
    let status = Command::new(program).args([&sound, &steps, &answer]).status().unwrap();
    assert!(status.success());
    let answer = fs::read(&answer).unwrap();
    let mut swift = Told(answer.as_chunks().0.iter().map(|word| f32::from_le_bytes(*word)).collect::<Vec<_>>().into_iter());

    let mut analyzer = tint_song::Analyzer::new();
    let mut animators: Vec<BackgroundAnimator> = configurations(0)
        .into_iter()
        .map(|configuration| {
            let mut animator = BackgroundAnimator::new();
            animator.configure(configuration, false);
            animator
        })
        .collect();
    let mut worst: [Worst; 5] = Default::default();
    let (mut exact, mut all, mut moved) = (0u64, 0u64, Worst::default());
    let mut same = |what: &str, block: usize, ours: &[f32], theirs: &[f32]| {
        assert_eq!(ours.len(), theirs.len());
        for (i, (ours, theirs)) in ours.iter().zip(theirs).enumerate() {
            all += 1;
            exact += u64::from(ours.to_bits() == theirs.to_bits());
            moved.see(*ours, *theirs, theirs.abs().max(1.0), || format!("block {block}, {what}, number {i}"));
        }
    };
    let (mut at, mut cut, mut block) = (0, true, 0);
    let (mut sections, mut changes, mut hits) = (Vec::new(), Vec::new(), [0; 3]);
    for step in &song.steps {
        let count = match *step {
            Step::Block(count) => count,
            Step::Cover => {
                for (animator, configuration) in animators.iter_mut().zip(configurations(1)) {
                    animator.configure(configuration, true);
                }
                continue;
            }
            Step::Jump | Step::Pause => {
                if *step == Step::Pause {
                    for tick in 0..140 {
                        animators.iter_mut().for_each(|animator| animator.coast(1.0 / 60.0));
                        if tick % 20 == 19 {
                            for animator in &animators {
                                let ours = numbers(animator);
                                same("coasting", block, &ours, &swift.many(ours.len()));
                            }
                        }
                    }
                }
                analyzer.reset(*step == Step::Pause);
                cut = true;
                continue;
            }
        };
        let (ours, theirs) = (analyzer.process(&song.sound[0][at..at + count], &song.sound[1][at..at + count]), swift.frame());
        at += count;
        let (a, b) = (&ours.layers, &theirs.layers);
        assert_eq!(a.theme, b.theme, "block {block}");
        for (i, (here, there)) in [(a.kick, b.kick), (a.snare, b.snare), (a.hat, b.hat)].into_iter().enumerate() {
            assert_eq!(here > 0.0, there > 0.0, "block {block}: a hit in one and not in the other ({i}): {here}, {there}");
            hits[i] += usize::from(here > 0.0);
        }
        for band in 0..BANDS {
            worst[0].see(ours.bands[band], theirs.bands[band], 1.0, || format!("block {block}, band {band}"));
            worst[1].see(ours.levels[band], theirs.levels[band], 1.0, || format!("block {block}, level {band}"));
        }
        let layers = |l: &MusicLayers| {
            [l.bass, l.low_mid, l.mid, l.high, l.lead, l.contour, l.harmony, l.edge, l.width, l.activity, l.kick, l.snare, l.hat, l.confidence]
        };
        for (i, (here, there)) in layers(a).into_iter().zip(layers(b)).chain([(ours.rms, theirs.rms)]).enumerate() {
            worst[2].see(here, there, 1.0, || format!("block {block}, layer {i}"));
        }
        for (here, there) in [(a.beats, b.beats), (a.tempo, b.tempo)] {
            worst[3].see(here, there, there.abs().max(1.0), || format!("block {block}, the beat"));
        }
        let (p, q) = (&ours.partials, &theirs.partials);
        for i in 0..8 {
            worst[4].see(p.frequency[i], q.frequency[i], q.frequency[i].max(1.0), || format!("block {block}, pitch {i}"));
            worst[4].see(p.amplitude[i], q.amplitude[i], 1.0, || format!("block {block}, tone {i}"));
        }
        worst[4].see(p.rest, q.rest, 1.0, || format!("block {block}, the rest"));

        // From here on both go by Swift's frame, or the smallest difference in one would grow into the next.
        let frame = SpectrumFrame { cut, ..theirs };
        for (i, animator) in animators.iter_mut().enumerate() {
            animator.receive(&frame);
            if i == 0 {
                same("the beat", block, &told(&animator.pulse()), &swift.take::<21>());
                changes.extend(Some(animator.pulse().change).filter(|change| *change != Change::None));
            }
            animator.step(1.0 / 60.0);
            animator.step(1.0 / 60.0);
            let ours = numbers(animator);
            same(&format!("{:?}", animator.configuration().kind), block, &ours, &swift.many(ours.len()));
        }
        if sections.last() != Some(&b.theme) {
            sections.push(b.theme);
        }
        cut = false;
        block += 1;
    }
    assert!(swift.0.next().is_none(), "Swift wrote more than was read");

    println!("{block} blocks, {hits:?} kicks, snares and hats, {changes:?}");
    println!("phrases: {sections:?}");
    for (kind, Worst(off, at)) in ["bands", "levels", "layers", "beat", "tones"].iter().zip(&worst) {
        println!("{kind}: at most {off:.1e} from Swift's ({at})");
    }
    println!("motions: {exact} of {all} to the bit, and at most {:.1e} from Swift's ({})", moved.0, moved.1);
    for (Worst(off, at), allowed) in worst.iter().map(|worst| (worst, TOLERANCE)).chain([(&moved, MOTION)]) {
        assert!(*off <= allowed, "{off:e}: {at}");
    }
    // The song has in it what it was made for.
    let known = |section, across: usize| sections.iter().any(|theme| theme.section == section && usize::from(theme.lag_blocks) >= across);
    assert!(known(Section::Verse, 24) && known(Section::Chorus, 24), "{sections:?}");
    assert!([Change::Breakdown, Change::Drop].iter().all(|change| changes.contains(change)), "{changes:?}");
    assert!(hits.iter().all(|count| *count > 20), "{hits:?}");
}
