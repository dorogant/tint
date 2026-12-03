mod common;

use std::f32::consts::PI;

use common::{Picture, Stage};
use tint_backdrop::{BackgroundAnimator, BackgroundConfiguration, BackgroundKind, SandStep};
use tint_signal::SpectrumFrame;

const DT: f32 = BackgroundAnimator::ANALYSIS_INTERVAL;

#[test]
fn the_windows_plate_caps_frame_rate_and_texture_size() {
    let kind = BackgroundKind::Chladni;
    let (width, height) = kind.drawable_size((7680.0, 4320.0), 1.0);
    assert_eq!(kind.frame_rate(), 30.0);
    assert!(width * height <= 1_002_000);
    assert_eq!(kind.drawable_size((512.0, 320.0), 1.0), (512, 320));
}

fn plate() -> BackgroundAnimator {
    let mut animator = BackgroundAnimator::new();
    animator.configure(BackgroundConfiguration { kind: BackgroundKind::Chladni, ..Default::default() }, false);
    animator
}

fn tone(pitch: f32) -> SpectrumFrame {
    let mut frame = SpectrumFrame { rms: 0.21, ..SpectrumFrame::QUIET };
    frame.partials.frequency[0] = pitch;
    frame.partials.amplitude[0] = 0.3;
    frame
}

fn drive(frame: &SpectrumFrame) -> SandStep {
    let mut animator = plate();
    for _ in 0..60 {
        animator.advance(DT, frame);
    }
    animator.sand_step(640.0, 400.0, DT, 8000)
}

#[test]
fn different_pitches_select_the_square_plates_resonances() {
    for (pitch, expected) in [(250.0, [1.0, 2.0]), (450.0, [0.0, 3.0]), (1000.0, [2.0, 4.0])] {
        let sand = drive(&tone(pitch));
        assert_eq!(sand.modes[0][..2], expected);
        assert!(sand.modes[0][2].abs() > 0.95 && sand.plate[3] > 0.8);
    }

    let mut noisy = tone(250.0);
    noisy.partials.rest = 0.2;
    let at_resonance = drive(&noisy);
    noisy.partials.frequency[0] = 275.0;
    let detuned = drive(&noisy);
    assert!(at_resonance.plate[2] < 0.10 && detuned.plate[2] > 0.5);

    let mut chord = tone(250.0);
    chord.partials.frequency[1] = 1000.0;
    chord.partials.amplitude[1] = 0.3;
    let sand = drive(&chord);
    let mut voices = [sand.modes[0], sand.modes[4]];
    voices.sort_by(|first, second| first[0].total_cmp(&second[0]));
    assert_eq!(voices[0][..2], [1.0, 2.0]);
    assert_eq!(voices[1][..2], [2.0, 4.0]);
    assert!(voices.iter().all(|voice| voice[2].abs() > 0.5));
}

#[test]
fn a_kick_shakes_the_plate_without_picking_a_figure() {
    let mut bass = tone(80.0);
    bass.layers.kick = 1.0;
    let sand = drive(&bass);
    assert_eq!(sand.modes, [[0.0; 4]; 16]);
    assert!(sand.motion[2] > 0.01);

    let mut animator = plate();
    animator.advance(DT, &bass);
    for _ in 0..90 {
        animator.advance(DT, &SpectrumFrame::QUIET);
    }
    assert_eq!(animator.sand_step(640.0, 400.0, DT, 8000).plate[3], 0.0);
}

fn gathered(picture: &Picture, p: f32, q: f32) -> f32 {
    let aspect = picture.width as f32 / picture.height as f32;
    let side = aspect.max(1.0);
    let (mut nodes, mut antinodes) = ((0.0, 0), (0.0, 0));
    for row in 0..picture.height {
        let y = (1.0 - 2.0 * (row as f32 + 0.5) / picture.height as f32) / side;
        for column in 0..picture.width {
            let x = (2.0 * (column as f32 + 0.5) / picture.width as f32 - 1.0) * aspect / side;
            let displacement = (p * PI * x).cos() * (q * PI * y).cos() + (q * PI * x).cos() * (p * PI * y).cos();
            let group = if displacement.abs() < 0.12 { &mut nodes } else if displacement.abs() > 0.9 { &mut antinodes } else { continue };
            group.0 += picture.luma(column, row);
            group.1 += 1;
        }
    }
    (nodes.0 / nodes.1 as f32) / (antinodes.0 / antinodes.1 as f32)
}

#[test]
fn gpu_grains_collect_at_the_driven_nodes_and_stop_after_pause() {
    let mut stage = Stage::new(512, 320);
    stage.renderer.prepare_chladni().expect("Chladni's GPU pipelines must compile");
    let mut animator = plate();
    let initial = stage.render(&animator);
    assert_eq!(initial.bytes, stage.render(&animator).bytes);

    for (pitch, p, q) in [(250.0, 1.0, 2.0), (1000.0, 2.0, 4.0)] {
        let frame = tone(pitch);
        for _ in 0..90 {
            animator.advance(DT, &frame);
            stage.renderer.draw(stage.offscreen.view(), &animator, 512.0, 320.0);
        }
        let image = stage.render(&animator);
        let concentration = gathered(&image, p, q);
        println!("{pitch} Hz: nodes/antinodes {concentration:.2}");
        assert!(concentration > 1.35 && concentration > gathered(&initial, p, q) * 1.2);
        if let Some(directory) = std::env::var_os("TINT_CHLADNI_PICTURES") {
            let directory = std::path::PathBuf::from(directory);
            std::fs::create_dir_all(&directory).unwrap();
            common::write_png(&directory.join(format!("chladni-{pitch}.png")), &image.bytes, 512, 320);
        }
    }

    for _ in 0..70 {
        animator.coast(DT);
        stage.renderer.draw(stage.offscreen.view(), &animator, 512.0, 320.0);
    }
    assert!(animator.is_at_rest());
    let paused = stage.render(&animator);
    animator.coast(DT);
    assert_eq!(paused.bytes, stage.render(&animator).bytes);
    assert!(paused.bytes.chunks_exact(4).all(|pixel| pixel[3] == 255));

    animator.configure(BackgroundConfiguration::default(), false);
    assert_ne!(paused.bytes, stage.render(&animator).bytes);
    assert_eq!(initial.bytes, stage.render(&plate()).bytes);
}
