//! The visualizer's outlines, as one SVG path for `Playing.visualizer`: the
//! port of `VisualizerGeometry` (Sources/Floe/Views/VisualizerView.swift) by
//! way of app/ui/playing/previews/visualizer.py, which the tests below hold it
//! to. Every outline is written in a fixed box that the view stretches over the
//! element (1000 by 1000 round the cover, 1000 by 100 for the strip), so the
//! path doesn't depend on how large the visualizer is drawn.

use std::f64::consts::PI;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Rays,
    Bars,
    Wave,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Ring,
    Strip,
}

const RING: f64 = 500.0;
const COVER: f64 = RING / 1.5;

/// The figure to write. The card stands on its reflection, so a ring can't go
/// round it and its visualizer is always the strip along the bottom
/// (now-playing.slint's `strip`, NowPlayingView on the Mac). With "Circular"
/// chosen the card's strip was once given the ring's figure: in a box ten
/// times shorter than its own, all but the loudest rays fell below the
/// window, and at rest none showed.
pub fn drawn_style(chosen: Style, card: bool) -> Style {
    if card { Style::Strip } else { chosen }
}

/// Writes the path for `levels` (0…1, lowest band first, the sensitivity
/// already applied) into `out`, which is emptied first. `clock` is the Mac's
/// `flow`: seconds that run only while music plays, faster when it is loud.
pub fn path(shape: Shape, style: Style, levels: &[f32], clock: f64, out: &mut String) {
    out.clear();
    let levels: Vec<f64> = levels.iter().map(|level| f64::from(level.clamp(0.0, 1.0))).collect();
    if levels.is_empty() {
        return;
    }
    match (shape, style) {
        (Shape::Rays, Style::Ring) => radial_rays(&levels, out),
        (Shape::Rays, Style::Strip) => rays(&levels, out),
        (Shape::Bars, Style::Ring) => radial_bars(&levels, out),
        (Shape::Bars, Style::Strip) => bars(&levels, out),
        (Shape::Wave, Style::Ring) => halo(&levels, clock, out),
        (Shape::Wave, Style::Strip) => beads(&levels, clock, out),
    }
}

/// One decimal, without a trailing ".0": a tenth of a pixel at twice the
/// largest size drawn.
/// Appends `letter` and `values`, each to a tenth with no trailing ".0", spaced
/// as SVG reads them. Written by hand from whole tenths: `{:.1}` through
/// `write!` took most of a frame: 24 to 138 µs before, 4 to 27 after, on an M3.
fn op(out: &mut String, letter: u8, values: &[f64]) {
    // SAFETY: only ASCII is pushed, so the string stays UTF-8.
    let bytes = unsafe { out.as_mut_vec() };
    bytes.push(letter);
    for (index, value) in values.iter().enumerate() {
        if index > 0 {
            bytes.push(b' ');
        }
        number(bytes, *value);
    }
}

fn number(out: &mut Vec<u8>, value: f64) {
    let tenths = (value * 10.0).round();
    if !tenths.is_finite() {
        out.push(b'0');
        return;
    }
    let tenths = tenths as i64;
    let mut text = [0u8; 24];
    let mut at = text.len();
    let mut rest = tenths.unsigned_abs();
    let fraction = (rest % 10) as u8;
    rest /= 10;
    if fraction != 0 {
        at -= 2;
        text[at] = b'.';
        text[at + 1] = b'0' + fraction;
    }
    loop {
        at -= 1;
        text[at] = b'0' + (rest % 10) as u8;
        rest /= 10;
        if rest == 0 {
            break;
        }
    }
    if tenths < 0 {
        at -= 1;
        text[at] = b'-';
    }
    out.extend_from_slice(&text[at..]);
}

fn sample(levels: &[f64], share: f64) -> f64 {
    let position = share.clamp(0.0, 1.0) * (levels.len() - 1) as f64;
    let index = position as usize;
    let blend = position - index as f64;
    levels[index] * (1.0 - blend) + levels[(index + 1).min(levels.len() - 1)] * blend
}

fn polar(angle: f64, radius: f64) -> (f64, f64) {
    (RING + angle.cos() * radius, RING + angle.sin() * radius)
}

fn line(out: &mut String, a: (f64, f64), b: (f64, f64)) {
    op(out, b'M', &[a.0, a.1]);
    op(out, b'L', &[b.0, b.1]);
}

/// 168 hairlines round the cover, bass at the top and treble at the bottom, mirrored.
fn radial_rays(levels: &[f64], out: &mut String) {
    let count = 168;
    let gap = COVER * 0.07;
    let width = 2.0 * PI * (COVER + gap) / f64::from(count) * 0.38;
    let start = COVER + gap + width / 2.0;
    let room = RING - start - width / 2.0;
    for i in 0..count {
        let turn = (f64::from(i) + 0.5) / f64::from(count);
        let level = sample(levels, if turn < 0.5 { 2.0 * turn } else { 2.0 * (1.0 - turn) });
        let angle = turn * 2.0 * PI - PI / 2.0;
        line(out, polar(angle, start), polar(angle, start + room * (0.04 + 0.96 * level)));
    }
}

/// The rays unrolled: 120 that grow both ways from the middle line, bass in the centre.
fn rays(levels: &[f64], out: &mut String) {
    let count = 120;
    let reach = 46.7;
    for i in 0..count {
        let across = (f64::from(i) + 0.5) / f64::from(count);
        let level = sample(levels, (2.0 * across - 1.0).abs());
        let (x, half) = (across * 1000.0, reach * (0.03 + 0.97 * level));
        line(out, (x, 50.0 - half), (x, 50.0 + half));
    }
}

/// 96 bars round the cover: each band twice, bass at the top, treble at the bottom.
fn radial_bars(levels: &[f64], out: &mut String) {
    let count = levels.len() * 2;
    let inner = COVER + 6.0;
    let width = 2.0 * PI * inner / count as f64 * 0.5;
    let start = inner + width / 2.0;
    let room = RING - start - width / 2.0;
    for i in 0..count {
        let level = levels[if i < levels.len() { i } else { count - i - 1 }];
        let angle = (i as f64 + 0.5) / count as f64 * 2.0 * PI - PI / 2.0;
        line(out, polar(angle, start), polar(angle, start + room * (0.05 + 0.95 * level)));
    }
}

/// The ring unrolled: 96 bars standing on the strip's floor, bass in the middle.
fn bars(levels: &[f64], out: &mut String) {
    let count = levels.len() * 2;
    let step = 1000.0 / count as f64;
    let (bottom, span) = (96.5, 93.0);
    for i in 0..count {
        let level = if i < levels.len() { levels[levels.len() - 1 - i] } else { levels[i - levels.len()] };
        let x = (i as f64 + 0.5) * step;
        line(out, (x, bottom), (x, bottom - span * (0.04 + 0.96 * level)));
    }
}

/// Neighbouring bands averaged into `groups`, then blurred once more (1 2 1).
fn smoothed(levels: &[f64], groups: usize) -> Vec<f64> {
    let averaged: Vec<f64> = (0..groups)
        .map(|group| {
            let (low, high) = (group * levels.len() / groups, (group + 1) * levels.len() / groups);
            levels[low..high].iter().sum::<f64>() / (high - low).max(1) as f64
        })
        .collect();
    (0..groups).map(|i| (averaged[i.saturating_sub(1)] + 2.0 * averaged[i] + averaged[(i + 1).min(groups - 1)]) / 4.0).collect()
}

/// The halo's three layers, back to front: the share of the spectrum each
/// shows, its petals, how far they reach into the room round the cover (at
/// rest, and full), how pointed they are, and how fast the layer turns.
const TIERS: [((f64, f64), usize, f64, f64, f64, f64); 3] =
    [((0.00, 0.25), 4, 0.20, 1.00, 1.0, -0.05), ((0.25, 0.67), 6, 0.10, 0.68, 1.6, 0.08), ((0.67, 1.00), 10, 0.04, 0.48, 2.0, -0.13)];

/// Three closed outlines of petals in one path, each layer turning its own way.
fn halo(levels: &[f64], clock: f64, out: &mut String) {
    let room = RING - COVER - 8.0;
    let samples = 120;
    let count = levels.len() as f64;
    let mut points = Vec::with_capacity(samples);
    for ((low, high), petals, rest, reach, sharpness, spin) in TIERS {
        let heights = smoothed(&levels[(low * count) as usize..(high * count) as usize], petals);
        points.clear();
        for i in 0..samples {
            let angle = i as f64 / samples as f64 * 2.0 * PI;
            let u = (angle / (2.0 * PI) * petals as f64).rem_euclid(petals as f64);
            let k = u as usize;
            let f = u - k as f64;
            let eased = f * f * (3.0 - 2.0 * f);
            let blended = (0.12 + 0.88 * heights[k]) * (1.0 - eased) + (0.12 + 0.88 * heights[(k + 1) % petals]) * eased;
            let petal = ((1.0 + (2.0 * PI * u).cos()) / 2.0).powf(sharpness);
            let radius = COVER + room * (rest + (reach - rest) * blended * petal);
            points.push(polar(angle + clock * spin - PI / 2.0, radius));
        }
        // Catmull-Rom through every sample, written as cubic curves.
        op(out, b'M', &[points[0].0, points[0].1]);
        for i in 0..samples {
            let (p0, p1) = (points[(i + samples - 1) % samples], points[i]);
            let (p2, p3) = (points[(i + 1) % samples], points[(i + 2) % samples]);
            op(
                out,
                b'C',
                &[p1.0 + (p2.0 - p0.0) / 6.0, p1.1 + (p2.1 - p0.1) / 6.0, p2.0 - (p3.0 - p1.0) / 6.0, p2.1 - (p3.1 - p1.1) / 6.0, p2.0, p2.1],
            );
        }
        out.push('Z');
    }
}

/// A chain of twelve beads drifting sideways, bass in the middle.
fn beads(levels: &[f64], clock: f64, out: &mut String) {
    let half = smoothed(levels, levels.len());
    let mirrored: Vec<f64> = half.iter().rev().chain(half.iter()).copied().collect();
    let (count, steps, reach) = (12.0, 288, 46.4);
    let phase = clock * 1.1;
    let height = |t: f64| {
        let t = t.clamp(0.0, 1.0);
        let x = t * (mirrored.len() - 1) as f64;
        let i = x as usize;
        let f = x - i as f64;
        let level = mirrored[i] * (1.0 - f) + mirrored[(i + 1).min(mirrored.len() - 1)] * f;
        reach * (0.08 + 0.92 * level) * (PI * t).sin().sqrt()
    };
    let top: Vec<(f64, f64)> = (0..=steps)
        .map(|i| {
            let t = f64::from(i) / f64::from(steps);
            let angle = PI * count * t + phase;
            let centre = ((angle / PI).floor() + 0.5) * PI;
            let edge = ((PI * t).sin() * 4.0).min(1.0);
            let swell = height((centre - phase) / (PI * count)) * angle.sin().abs() * edge;
            (t * 1000.0, 50.0 - swell)
        })
        .collect();
    op(out, b'M', &[top[0].0, top[0].1]);
    for (x, y) in &top[1..] {
        op(out, b'L', &[*x, *y]);
    }
    for (x, y) in top.iter().rev() {
        op(out, b'L', &[*x, 100.0 - y]);
    }
    out.push('Z');
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The highest point of every line in `path`, in the box's units.
    fn top(path: &str) -> f64 {
        path.split(['M', 'L']).filter(|part| !part.is_empty()).filter_map(|part| part.split(' ').nth(1)?.parse::<f64>().ok()).fold(f64::MAX, f64::min)
    }

    #[test]
    fn the_card_draws_the_strip_whatever_style_is_chosen() {
        assert_eq!(drawn_style(Style::Ring, true), Style::Strip);
        assert_eq!(drawn_style(Style::Strip, true), Style::Strip);
        assert_eq!(drawn_style(Style::Ring, false), Style::Ring);
        // The strip's box is 100 high: its rays at rest stay inside it, round
        // the middle line. The ring's at rest start 359 down, out of that box.
        let mut out = String::new();
        path(Shape::Rays, drawn_style(Style::Ring, true), &[0.0; 48], 0.0, &mut out);
        let highest = top(&out);
        assert!((45.0..50.0).contains(&highest), "{highest}");
        path(Shape::Rays, Style::Ring, &[0.0; 48], 0.0, &mut out);
        assert!(top(&out) > 100.0);
    }

    /// visualizer.py's made-up loud moment.
    fn loud() -> Vec<f32> {
        (0..48)
            .map(|k| {
                let x = f64::from(k) / 47.0;
                let shape = 0.95 * (-x * 3.2).exp() + 0.55 * (-((x - 0.42) / 0.16).powi(2)).exp() + 0.3 * (-((x - 0.8) / 0.1).powi(2)).exp();
                let ripple = 0.72 + 0.28 * (f64::from(k) * 2.4).sin() * (f64::from(k) * 0.7 + 1.3).sin();
                (shape * ripple).clamp(0.0, 1.0) as f32
            })
            .collect()
    }

    fn preview(name: &str) -> String {
        let path = format!("{}/ui/playing/previews/data/visualizer-{name}.json", env!("CARGO_MANIFEST_DIR"));
        let data: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap_or_else(|_| panic!("{path}"))).unwrap();
        data["Playing.visualizer"].as_str().unwrap().to_owned()
    }

    #[test]
    fn every_kind_draws_what_the_reference_script_draws() {
        let kinds = [
            ("rays-ring", Shape::Rays, Style::Ring),
            ("rays-strip", Shape::Rays, Style::Strip),
            ("bars-ring", Shape::Bars, Style::Ring),
            ("bars-strip", Shape::Bars, Style::Strip),
            ("wave-ring", Shape::Wave, Style::Ring),
            ("wave-strip", Shape::Wave, Style::Strip),
        ];
        let mut out = String::new();
        for (name, shape, style) in kinds {
            for (state, levels) in [("rest", vec![0.0; 48]), ("loud", loud())] {
                path(shape, style, &levels, 3.0, &mut out);
                let expected = preview(&format!("{name}-{state}"));
                // Rounding to a tenth can land either side of a half in the last
                // place where f32 levels meet the script's f64 ones; the outline
                // is the same to the eye. Count the numbers that differ by more.
                let ours: Vec<f64> = numbers(&out);
                let theirs: Vec<f64> = numbers(&expected);
                assert_eq!(ours.len(), theirs.len(), "{name} {state}: a different outline");
                let off = ours.iter().zip(&theirs).filter(|(a, b)| (*a - *b).abs() > 0.11).count();
                assert_eq!(off, 0, "{name} {state}: {off} numbers differ by more than a tenth");
            }
        }
    }

    fn numbers(path: &str) -> Vec<f64> {
        path.split(|c: char| c.is_ascii_alphabetic() || c == ' ').filter(|part| !part.is_empty()).map(|part| part.parse().unwrap()).collect()
    }

    #[test]
    fn numbers_are_written_to_a_tenth_without_a_trailing_zero() {
        let mut written = String::new();
        op(&mut written, b'M', &[0.0, 0.04, -0.04, 1.0, 12.34, -7.25, 999.96, 0.5, -1234.5, f64::NAN]);
        assert_eq!(written, "M0 0 0 1 12.3 -7.3 1000 0.5 -1234.5 0");
    }

    #[test]
    fn a_frame_costs_little() {
        let levels = loud();
        let mut out = String::new();
        // As the Mac's LayerTests.visualizerCost reports its own, per style.
        for (shape, style) in [(Shape::Bars, Style::Ring), (Shape::Wave, Style::Ring), (Shape::Bars, Style::Strip), (Shape::Wave, Style::Strip), (Shape::Rays, Style::Ring), (Shape::Rays, Style::Strip)] {
            let started = std::time::Instant::now();
            for frame in 0..600 {
                path(shape, style, &levels, f64::from(frame) / 30.0, &mut out);
            }
            let each = started.elapsed() / 600;
            println!("visualizer {shape:?} {style:?}: {:.1} µs a frame, {} bytes of path", each.as_secs_f64() * 1e6, out.len());
            assert!(each < std::time::Duration::from_millis(2), "{each:?}");
        }
    }
}
