//! `fluidChecks` and Fluid's part of `coastChecks` from Tests/BackgroundTests.swift,
//! on pictures drawn by wgpu. Same tracks (the Mac analyzer's frames), same
//! palettes, same sizes and the same limits as the Mac's suite.

mod common;

use common::{Picture, Stage, distance3, frames, palette};
use tint_backdrop::{BackgroundAnimator, BackgroundConfiguration, Rgb};
use tint_signal::SpectrumFrame;

/// The brightest a pixel may get (Rec. 709 luma of the premultiplied output).
/// Under the window's 28% scrim that's 0.43 at the most, so white text keeps 4.5:1.
const LEGIBLE_LUMA: f32 = 0.6;

fn fluid(colors: &[Rgb]) -> BackgroundConfiguration {
    BackgroundConfiguration { colors: colors.to_vec(), ..Default::default() }
}

fn animator(configuration: BackgroundConfiguration) -> BackgroundAnimator {
    let mut animator = BackgroundAnimator::new();
    animator.configure(configuration, false);
    animator
}

/// Analysis at 30 Hz, the display at 60: each analysis frame is received once
/// and the motion steps twice. `each` sees every display frame.
fn play(animator: &mut BackgroundAnimator, frames: &[SpectrumFrame], mut each: impl FnMut(&BackgroundAnimator, usize, usize)) {
    for (i, frame) in frames.iter().enumerate() {
        animator.receive(frame);
        for half in 0..2 {
            animator.step(1.0 / 60.0);
            each(animator, i, i * 2 + half);
        }
    }
}

#[test]
fn fluid_answers_the_music_as_on_the_mac() {
    let mut stage = Stage::new(512, 336);
    let names = ["sunset", "ocean", "navy", "neutral"];
    let palettes: Vec<Vec<Rgb>> = names.iter().map(|name| palette(name)).collect();
    let hit_frames = frames("hit");
    let quiet_frames = &hit_frames[..90];
    let loud_frames = frames("loud");

    for (index, name) in names.iter().enumerate() {
        let colors = &palettes[index];
        let mut quiet = animator(fluid(colors));
        play(&mut quiet, quiet_frames, |_, _, _| {});
        let quiet_frame = stage.render(&quiet);

        // One kick after a quiet stretch: the twin keeps the quiet frames.
        let mut hit = animator(fluid(colors));
        let mut twin = hit.clone();
        let mut hit_index = None;
        // Each is the frame with the kick and its twin without.
        let mut swell: Option<(Picture, Picture)> = None;
        let mut settled: Option<(Picture, Picture)> = None;
        let mut peak_breath = 0.0f32;
        for (i, frame) in hit_frames.iter().enumerate() {
            hit.advance(1.0 / 30.0, frame);
            twin.advance(1.0 / 30.0, if i < quiet_frames.len() { frame } else { &quiet_frames[quiet_frames.len() - 1] });
            if hit_index.is_none() && hit.pulse().kick > 0.0 && i >= quiet_frames.len() {
                hit_index = Some(i);
            }
            peak_breath = peak_breath.max(hit.fluid().breath().position);
            // The breath peaks a few frames after the kick, then lets go.
            if hit_index.is_some_and(|at| i == at + 6) {
                swell = Some((stage.render(&hit), stage.render(&twin)));
            }
            if hit_index.is_some_and(|at| i == at + 36) {
                settled = Some((stage.render(&hit), stage.render(&twin)));
            }
        }
        let (Some(hit_index), Some(swell), Some(settled)) = (hit_index, swell, settled) else {
            panic!("{name}: the kick after a quiet stretch must register");
        };
        let moved = swell.0.difference(&swell.1);
        assert!(peak_breath > 0.3, "{name}: a kick must make the field breathe ({peak_breath})");
        assert!(moved > 0.004, "{name}: the breath must visibly move the ink ({moved})");
        assert!(settled.0.difference(&settled.1) < moved * 0.5, "{name}: the breath must settle within a second");
        assert!(
            swell.0.mean_luma() > swell.1.mean_luma() * 1.04,
            "{name}: a kick must swell the glow ({} to {})",
            swell.1.mean_luma(),
            swell.0.mean_luma()
        );
        // A breath, not a shove: with the glow off, the frame after a kick is
        // mostly the frame without it zoomed in about the centre (the kick's
        // click also fills the ink a little through the mids).
        let dark = BackgroundConfiguration { glow: 0.0, punch: 2.0, ..fluid(colors) };
        let (mut still, mut breathing) = (animator(dark.clone()), animator(dark));
        for (i, frame) in hit_frames.iter().take(hit_index + 7).enumerate() {
            breathing.advance(1.0 / 30.0, frame);
            still.advance(1.0 / 30.0, if i < quiet_frames.len() { frame } else { &quiet_frames[quiet_frames.len() - 1] });
        }
        let (breathed, unbreathed) = (stage.render(&breathing), stage.render(&still));
        let factor = 1.0 / (1.0 - 0.035 * breathing.fluid().breath().position);
        let as_zoom = breathed.difference(&unbreathed.zoomed(factor));
        let plain = breathed.difference(&unbreathed);
        assert!(as_zoom < plain * 0.7 && factor > 1.02, "{name}: the breath must be a zoom about the centre ({plain} to {as_zoom} once zoomed)");

        let mut loud = animator(fluid(colors));
        let mut loud_frame = None;
        play(&mut loud, &loud_frames, |animator, _, display| {
            if display == loud_frames.len() * 2 - 16 {
                loud_frame = Some(stage.render(animator));
            }
        });
        let loud_frame = loud_frame.unwrap();
        assert!(loud_frame.mean_luma() > quiet_frame.mean_luma(), "{name}: a loud passage must glow more than a quiet one");

        // Crossfade from the previous palette while the music plays.
        let previous = &palettes[(index + palettes.len() - 1) % palettes.len()];
        let mut fade = animator(fluid(previous));
        for frame in &quiet_frames[..30] {
            fade.advance(1.0 / 30.0, frame);
        }
        let start = stage.render(&fade).mean_color();
        fade.configure(fluid(colors), true);
        let mut steps = Vec::new();
        for frame in quiet_frames[30..].iter().take((BackgroundAnimator::CROSSFADE * 30.0) as usize + 2) {
            fade.advance(1.0 / 30.0, frame);
            steps.push(stage.render(&fade));
        }
        let end = steps.last().unwrap().mean_color();
        let whole = distance3(start, end);
        let halfway = distance3(steps[steps.len() / 2].mean_color(), end);
        let largest_step = steps.windows(2).map(|pair| distance3(pair[1].mean_color(), pair[0].mean_color())).fold(0.0, f32::max);
        assert!(whole > 0.01, "{name}: palettes must differ for the crossfade check");
        assert!(largest_step < whole * 0.2, "{name}: a cover change must crossfade, not snap (largest step {largest_step})");
        assert!(halfway > 0.1 * whole && halfway < whole, "{name}: halfway through the crossfade, both palettes must show");

        for frame in [&quiet_frame, &swell.0, &loud_frame].into_iter().chain(&steps) {
            assert!(frame.max_luma() <= LEGIBLE_LUMA, "{name}: Fluid must stay under the legibility limit ({})", frame.max_luma());
        }
        println!(
            "Fluid, {name}: mean luma {:.4} quiet, {:.4} on a kick ({:.4} without it), {:.4} loud; the kick moves the picture by {moved:.4}",
            quiet_frame.mean_luma(),
            swell.0.mean_luma(),
            swell.1.mean_luma(),
            loud_frame.mean_luma()
        );
    }

    // Calm: with the glow off, the picture moves as smoothly on a kick as
    // between kicks. The Mac's old random jolt spiked several times the median here.
    let mut calm = animator(BackgroundConfiguration { glow: 0.0, ..fluid(&palettes[0]) });
    let mut last: Option<Picture> = None;
    let mut changes = Vec::new();
    play(&mut calm, &loud_frames[..120], |animator, i, _| {
        if i < 45 {
            return;
        }
        let frame = stage.render(animator);
        if let Some(last) = &last {
            changes.push(frame.difference(last));
        }
        last = Some(frame);
    });
    let mut sorted = changes.clone();
    sorted.sort_by(f32::total_cmp);
    let (median, largest) = (sorted[sorted.len() / 2], sorted[sorted.len() - 1]);
    println!("Fluid motion per 60 Hz frame through a groove: median {median:.4}, largest {largest:.4} ({:.1}x)", largest / median);
    assert!(largest < median * 2.5, "Fluid must not jolt on the beat (largest step {largest} against a median of {median})");

    // The brightest settings with the loudest music still keep text readable.
    let mut extreme = animator(BackgroundConfiguration {
        reactivity: 2.0,
        speed: 2.0,
        glow: 2.0,
        punch: 2.0,
        vividness: 1.5,
        ..fluid(&[[1.0, 0.95, 0.6], [0.9, 1.0, 0.9]])
    });
    let (mut brightest, mut meanest) = (0.0f32, 0.0f32);
    for (i, frame) in loud_frames.iter().enumerate() {
        extreme.advance(1.0 / 30.0, frame);
        if i % 3 == 0 || extreme.pulse().beat > 0.0 {
            let rendered = stage.render(&extreme);
            brightest = brightest.max(rendered.max_luma());
            meanest = meanest.max(rendered.mean_luma());
        }
    }
    println!("Fluid at full glow on a pale cover: peak luma {brightest:.4}, largest mean {meanest:.4}");
    assert!(
        brightest <= LEGIBLE_LUMA && meanest < 0.32,
        "Fluid at full glow on a pale cover must stay dark enough for white text (peak {brightest}, mean {meanest})"
    );
}

/// `coastChecks` for Fluid, the part that is the picture's: a pause must not
/// jolt it or dim it, and it must be still when the wind-down ends.
#[test]
fn a_pause_brings_the_picture_to_rest_without_a_jolt() {
    let mut stage = Stage::new(400, 250);
    let frames = frames("coast");
    let dt: f32 = 1.0 / 60.0;
    let steps = (BackgroundAnimator::WIND_DOWN / dt).ceil() as usize + 1;
    let mut animator = animator(fluid(&palette("sunset")));
    let mut picture = stage.render(&animator);
    let mut playing_change = 0.0;
    for (i, frame) in frames.iter().enumerate() {
        animator.receive(frame);
        for _ in 0..2 {
            animator.step(dt);
            if i >= frames.len() - 30 {
                let next = stage.render(&animator);
                playing_change += next.difference(&picture) / 60.0;
                picture = next;
            } else if i == frames.len() - 31 {
                picture = stage.render(&animator);
            }
        }
    }
    let paused = picture.mean_luma();
    let (mut first_change, mut last_change) = (0.0, 0.0);
    for step in 0..steps {
        animator.coast(dt);
        // Every frame is drawn, as the app draws them.
        let next = stage.render(&animator);
        if step == 0 {
            first_change = next.difference(&picture);
        }
        if step == steps - 1 {
            last_change = next.difference(&picture);
        }
        picture = next;
    }
    println!(
        "Coming to rest, fluid: picture changes per frame {playing_change:.5} playing, {first_change:.5} on the first frame of the pause, {last_change:.6} on the last; mean luma {paused:.3} paused, {:.3} at rest",
        picture.mean_luma()
    );
    assert!(animator.is_at_rest());
    assert!(
        first_change < (playing_change * 3.0).max(0.004),
        "a pause must not jolt the picture ({first_change} on its first frame against {playing_change} playing)"
    );
    assert!(picture.mean_luma() > paused * 0.75, "a paused background keeps its light (mean luma {paused} to {})", picture.mean_luma());
    assert!(
        first_change > last_change * 4.0 || first_change < 0.0005,
        "the picture must still be moving on the first frame of a pause ({first_change} against {last_change} at rest)"
    );
    assert!(last_change < 0.0008, "the picture must be still when the wind-down ends ({last_change} a frame)");
}
