//! What the music is doing, drawn: the ring round the cover or the strip along the
//! page's foot (`VisualizerView` on the Mac), and the line of bars the playhead's lens
//! stands on. Where there is a strip, that is the lens's line.
//!
//! None of it costs a view build. The compositor moves the `Meter` on once a
//! frame from what the analyzer heard, and Rune draws these shapes again from
//! it, and nothing else. Paused, hidden or with motion off the meter comes to
//! rest and no frame is asked for.

use crate::app::Tint;
use crate::backdrop::SpectrumFrame;
use crate::settings::{Shape as Kind, Style};
use crate::theme::{BLACK, Scale, WHITE, accent};
use rune::{Color, El, LineCap, LiveRev, Shape, canvas_with_live};
use std::cell::Cell;
use std::f32::consts::{PI, TAU};
use std::rc::Rc;
use tint_song::BANDS;

/// One level per band of the spectrum, bass first, 0 to 1.
type Levels = [f32; BANDS];

/// What the shapes are drawn from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Reading {
    levels: Levels,
    /// How loud each band is for itself, and not against how loud it has been: the equalizer's.
    bands: Levels,
    /// Seconds the drifting shapes have drifted for. It runs faster when the
    /// music is louder, so their pace follows the song, and stops with it.
    flow: f64,
    /// 0 at rest to 1 while a song plays.
    awake: f32,
    /// 0 to 1 once the song is heard. A song on another device never is.
    hears: f32,
}

impl Reading {
    const REST: Reading = Reading { levels: [0.0; BANDS], bands: [0.0; BANDS], flow: 0.0, awake: 0.0, hears: 0.0 };

    /// How loud the song is round a frequency, 0 to 1 over the analyzer's `RANGE`. It hears from
    /// 40 Hz to 16 kHz. Past either end the last band dies away, as a song's own ends do.
    pub(crate) fn loudness(&self, hertz: f32) -> f32 {
        const ENDS: (f32, f32) = (40.0, 16_000.0);
        let past = (ENDS.0 / hertz).log2().max((hertz / ENDS.1).log2() * 2.0).clamp(0.0, 1.0);
        let along = (hertz / ENDS.0).ln() / (ENDS.1 / ENDS.0).ln() * BANDS as f32 - 0.5;
        sample(&self.bands, along / (BANDS - 1) as f32) * (1.0 - past)
    }
}

/// Decibels from the quietest that the analyzer tells apart from silence to the loudest there is.
pub(crate) const RANGE: f32 = 65.0;

struct Dial {
    now: Cell<Reading>,
    /// The latest frame's levels and bands, which the ones shown are on their way to.
    heard: Cell<(Levels, Levels)>,
    pace: Cell<f32>,
    /// Seconds since the analyzer said anything.
    silence: Cell<f32>,
    /// It has moved on since the shapes were last told to.
    unseen: Cell<bool>,
    rev: LiveRev,
}

/// The levels as they look now, shared by the view, which binds shapes to them,
/// and the compositor, which moves them.
#[derive(Clone)]
pub(crate) struct Meter(Rc<Dial>);

impl Default for Meter {
    fn default() -> Meter {
        let silence = Cell::new(f32::INFINITY);
        let (now, heard, pace) = (Cell::new(Reading::REST), Cell::new(([0.0; BANDS], [0.0; BANDS])), Cell::new(0.5));
        Meter(Rc::new(Dial { now, heard, pace, silence, unseen: Cell::default(), rev: LiveRev::new() }))
    }
}

/// How long without a frame counts as hearing nothing. The analyzer sends thirty a second.
const HUSH: f32 = 0.5;

/// How near a value has to be to where it is going to be there.
const THERE: f32 = 0.002;

impl Meter {
    /// Moves on by `dt` seconds. Between two analysis frames the levels glide
    /// from one to the next, so a display that refreshes faster than the
    /// analyzer hears shows no steps. True while anything still moves.
    pub(crate) fn step(&self, heard: &[SpectrumFrame], dt: f32, alive: bool, still: bool) -> bool {
        let dial = &*self.0;
        dial.silence.set(dial.silence.get() + dt);
        if let Some(frame) = heard.last() {
            dial.heard.set((frame.levels, frame.bands));
            dial.pace.set(0.5 + (frame.rms * 5.0).min(1.5));
            dial.silence.set(0.0);
        }
        let before = dial.now.get();
        let hearing = alive && dial.silence.get() < HUSH;
        let (awake, hears) = if hearing { (1.0, 1.0) } else { (f32::from(u8::from(alive)), 0.0) };
        let (goal, loud) = if hearing { dial.heard.get() } else { ([0.0; BANDS], [0.0; BANDS]) };
        let ease = |rate: f32| 1.0 - (-dt * rate).exp();
        // Quick on the way between two frames, slower on the way to rest.
        let follow = ease(if hearing { 30.0 } else { 8.0 });
        let mut now = before;
        for (level, goal) in now.levels.iter_mut().zip(goal) {
            *level += (goal - *level) * follow;
        }
        // A band jumps up with a beat and sinks at leisure, or its bar would only flicker.
        let (rise, fall) = (ease(38.0), ease(7.0));
        for (band, loud) in now.bands.iter_mut().zip(loud) {
            *band += (loud - *band) * if loud > *band { rise } else { fall };
        }
        now.awake += (awake - now.awake) * ease(5.0);
        now.hears += (hears - now.hears) * ease(5.0);
        now.flow += f64::from(dt * now.awake * if hearing { dial.pace.get() } else { 0.6 });
        let near = |shown: &Levels, goal: &Levels| shown.iter().zip(goal).all(|(shown, goal)| (goal - shown).abs() < THERE);
        let arrived = near(&now.levels, &goal)
            && near(&now.bands, &loud)
            && (awake - now.awake).abs() < THERE
            && (hears - now.hears).abs() < THERE;
        let moving = !still && (alive || !arrived);
        if !moving {
            // To the exact value, so a meter at rest is the same every time it is looked at.
            now = Reading { flow: before.flow, ..Reading::REST };
        }
        if now != before {
            dial.now.set(now);
            dial.unseen.set(true);
        }
        moving
    }

    /// Has the shapes drawn as it stands now, which asks for a picture of the window.
    pub(crate) fn show(&self) {
        if self.0.unseen.take() {
            self.0.rev.bump();
        }
    }

    /// A shape drawn from the meter now and again whenever it moves, in the
    /// size it is laid out at.
    pub(crate) fn canvas(&self, draw: impl Fn([f32; 2], &Reading, Shape) -> Shape + 'static) -> El {
        let dial = self.0.clone();
        canvas_with_live(&self.0.rev, move |size, _, shape| draw(size, &dial.now.get(), shape)).a11y_hidden()
    }
}

/// The saturated colour a shape has where it is rooted and the pale one it
/// reaches out to, from the playing cover (`VisualizerView.tints` on the Mac).
#[derive(Clone, Copy)]
struct Tints {
    deep: Color,
    pale: Color,
}

impl Tints {
    fn of(app: &Tint) -> Tints {
        let (lead, neutral) = app.colours().map_or((accent(), false), |palette| (Color::srgb(palette.accent), palette.neutral));
        // A black-and-white cover's silver has no saturation to give a shape
        // depth, so its root steps down to a darker silver.
        let deep = if neutral { lead.mix(BLACK, 0.3) } else { lead };
        Tints { deep, pale: lead.mix(WHITE, if neutral { 0.7 } else { 0.45 }) }
    }

    /// `share` of the way from the root to the tip.
    fn at(self, share: f32) -> Color {
        self.deep.mix(self.pale, share)
    }
}

/// The ring reaches this multiple of the cover's radius.
pub(crate) const RING: f32 = 1.5;

/// The visualizer round a cover `diameter` across, in a box `RING` times that.
pub(crate) fn ring(app: &Tint, diameter: f32) -> El {
    let (kind, gain, tints) = (app.settings.visualizer.shape, app.settings.visualizer.sensitivity, Tints::of(app));
    let side = diameter * RING;
    let ring = app.meter.canvas(move |size, now, shape| {
        let levels = voiced(now, gain);
        match kind {
            Kind::Rays => radial_rays(size, &levels, tints, shape),
            Kind::Bars => radial_bars(size, &levels, tints, shape),
            Kind::Wave => halo(size, &levels, now.flow, tints, shape),
        }
    });
    ring.key("visualizer-ring").size(side, side)
}

/// The visualizer unrolled into a strip, in the size the caller gives it.
pub(crate) fn strip(app: &Tint) -> El {
    let (kind, gain, tints) = (app.settings.visualizer.shape, app.settings.visualizer.sensitivity, Tints::of(app));
    app.meter.canvas(move |size, now, shape| {
        let levels = voiced(now, gain);
        match kind {
            Kind::Rays => rays(size, &levels, tints, shape),
            Kind::Bars => bars(size, &levels, tints, shape),
            Kind::Wave => beads(size, &levels, now.flow, tints, shape),
        }
    })
}

/// Whether Now Playing shows the ring, and whether it shows the strip. A cover
/// that stands on its reflection leaves a ring no way round it.
pub(crate) fn shown(app: &Tint, card: bool) -> (bool, bool) {
    let visualizer = &app.settings.visualizer;
    let circular = visualizer.style == Style::Circular && !card;
    (visualizer.shown && circular, visualizer.shown && !circular)
}

fn gained(levels: &Levels, gain: f32) -> Levels {
    levels.map(|level| (level * gain).clamp(0.0, 1.0))
}

/// The levels a ring or a strip is drawn at. A song that plays where nobody here hears it
/// has none, and a row of dots under a playing song looks broken: a low swell runs through
/// it instead, at a pace of its own, as in the playhead's line.
fn voiced(now: &Reading, gain: f32) -> Levels {
    let alone = now.awake * (1.0 - now.hears);
    let mut levels = gained(&now.levels, gain);
    if alone > 0.0 {
        for (band, level) in levels.iter_mut().enumerate() {
            let along = band as f64 / (BANDS - 1) as f64;
            let slow = (now.flow * 0.9 - along * 5.0).sin() * 0.1;
            let quick = (now.flow * 1.7 + along * 11.0).sin() * 0.05;
            *level = level.max((0.16 + (slow + quick) as f32) * alone);
        }
    }
    levels
}

/// The level `share` of the way from the lowest band (0) to the highest (1).
fn sample(levels: &[f32], share: f32) -> f32 {
    let at = share.clamp(0.0, 1.0) * (levels.len() - 1) as f32;
    let below = at as usize;
    let above = (below + 1).min(levels.len() - 1);
    levels[below] + (levels[above] - levels[below]) * at.fract()
}

fn around([x, y]: [f32; 2], angle: f32, distance: f32) -> [f32; 2] {
    [x + angle.cos() * distance, y + angle.sin() * distance]
}

/// How strongly a hairline is drawn: about a third at rest, full when loud, so
/// silence leaves a faint rim.
fn lit(level: f32) -> f32 {
    0.28 + 0.72 * level
}

/// Hairlines round the cover, bass at the top and treble at the bottom, mirrored.
fn radial_rays([width, height]: [f32; 2], levels: &Levels, tints: Tints, mut shape: Shape) -> Shape {
    const RAYS: usize = 168;
    let centre = [width / 2.0, height / 2.0];
    let outer = width.min(height) / 2.0;
    let cover = outer / RING;
    let gap = (cover * 0.07).max(3.0);
    let thick = (TAU * (cover + gap) / RAYS as f32 * 0.38).max(1.0);
    let start = cover + gap + thick / 2.0;
    let room = outer - start - thick / 2.0;
    for ray in 0..RAYS {
        let turn = (ray as f32 + 0.5) / RAYS as f32;
        let level = sample(levels, if turn < 0.5 { 2.0 * turn } else { 2.0 * (1.0 - turn) });
        let angle = turn * TAU - PI / 2.0;
        let tip = start + room * (0.04 + 0.96 * level);
        // Saturated where it leaves the cover, pale at its tip.
        let ink = tints.at(0.2 + 0.8 * level).alpha(lit(level));
        shape = shape.segment(around(centre, angle, start), around(centre, angle, tip), thick, LineCap::Round, ink);
    }
    shape
}

/// Bars round the cover with a glow under each, one to a band, mirrored.
fn radial_bars([width, height]: [f32; 2], levels: &Levels, tints: Tints, mut shape: Shape) -> Shape {
    const BARS: usize = BANDS * 2;
    let centre = [width / 2.0, height / 2.0];
    let outer = width.min(height) / 2.0;
    let inner = outer / RING + 3.0;
    let thick = (TAU * inner / BARS as f32 * 0.5).max(1.5);
    let start = inner + thick / 2.0;
    let room = outer - start - thick / 2.0;
    let ends = |bar: usize| {
        let level = levels[if bar < BANDS { bar } else { BARS - bar - 1 }];
        let angle = (bar as f32 + 0.5) / BARS as f32 * TAU - PI / 2.0;
        (around(centre, angle, start), around(centre, angle, start + room * (0.05 + 0.95 * level)))
    };
    for bar in 0..BARS {
        let (from, to) = ends(bar);
        shape = shape.segment(from, to, thick * 2.2, LineCap::Round, tints.deep.alpha(0.14));
    }
    for bar in 0..BARS {
        let (from, to) = ends(bar);
        // Pale at the top of the ring, saturated at its foot.
        shape = shape.segment(from, to, thick, LineCap::Round, tints.at(1.0 - to[1] / height).alpha(0.92));
    }
    shape
}

/// One layer of the halo: the share of the spectrum it shows, how many petals it
/// has, how far they reach at rest and at the loudest (as shares of the room
/// round the cover), how pointed they are and how fast it turns with the music.
struct Tier {
    bands: (f32, f32),
    petals: usize,
    rest: f32,
    reach: f32,
    sharpness: f32,
    spin: f64,
}

const TIERS: [Tier; 3] = [
    Tier { bands: (0.0, 0.25), petals: 4, rest: 0.2, reach: 1.0, sharpness: 1.0, spin: -0.05 }, // about 40 to 180 Hz
    Tier { bands: (0.25, 0.67), petals: 6, rest: 0.1, reach: 0.68, sharpness: 1.6, spin: 0.08 }, // to 2.2 kHz
    Tier { bands: (0.67, 1.0), petals: 10, rest: 0.04, reach: 0.48, sharpness: 2.0, spin: -0.13 }, // to 16 kHz
];

/// Where the flowers of the halo begin, as a share of the cover's radius: a little way under it, which a
/// press makes 1.5% smaller.
const UNDER: f32 = 0.95;

/// Three translucent flowers round the cover, bass at the back and treble in
/// front. Each turns its own way at the music's pace, so the petals drift
/// through each other.
///
/// Rune paints the box round each triangle. As fans from the middle of the cover, which hides all but
/// their ends, the three covered three and a half windows: 10 of the 12 ms a picture took on an M3.
fn halo([width, height]: [f32; 2], levels: &Levels, flow: f64, tints: Tints, mut shape: Shape) -> Shape {
    let centre = [width / 2.0, height / 2.0];
    let outer = width.min(height) / 2.0;
    let cover = outer / RING;
    let room = outer - cover - 4.0;
    let inks = [tints.deep.alpha(0.42), tints.at(0.5).alpha(0.55), tints.pale.alpha(0.8)];
    for (tier, ink) in TIERS.iter().zip(inks) {
        let bands = (tier.bands.0 * BANDS as f32) as usize..(tier.bands.1 * BANDS as f32) as usize;
        let mut heights = [0.0f32; 10];
        smoothed(&levels[bands], &mut heights[..tier.petals]);
        // Quiet petals keep a little height, so silence isn't a plain circle.
        let petal = |petal: usize| 0.12 + 0.88 * heights[petal % tier.petals];
        let turn = ((flow * tier.spin) % std::f64::consts::TAU) as f32;
        // Enough of them to a petal that its tip is round, and to the circle that its long sides are: round
        // a large cover a piece 18 points long was seen to be straight.
        let points = (tier.petals * 24).max(192);
        let towards = |point: usize| point as f32 / points as f32 * TAU + turn - PI / 2.0;
        let at = |point: usize, distance: f32| around(centre, towards(point), distance);
        let outline: Vec<[f32; 2]> = (0..points)
            .map(|point| {
                // Petals stand on the whole values of `along`, and the heights blend between them.
                let along = point as f32 / points as f32 * tier.petals as f32;
                let (from, eased) = (along as usize, along.fract() * along.fract() * (3.0 - 2.0 * along.fract()));
                let height = petal(from) * (1.0 - eased) + petal(from + 1) * eased;
                let swell = ((1.0 + (TAU * along).cos()) / 2.0).powf(tier.sharpness);
                at(point, cover + room * (tier.rest + (tier.reach - tier.rest) * height * swell))
            })
            .collect();
        // A band from under the cover out: no outline to cut up into triangles every frame.
        let mut band = Vec::with_capacity(points * 6);
        for point in 0..points {
            let [from, to] = [point, point + 1].map(|point| at(point, cover * UNDER));
            let (this, next) = (outline[point], outline[(point + 1) % points]);
            band.extend([from, this, next, from, next, to]);
        }
        let line = closed_line(&outline, 1.2);
        shape = shape.triangles(band, vec![ink]).triangles(line, vec![tints.deep.alpha(0.6)]);
    }
    shape
}

/// A line `width` wide along `outline` and back to its start, for points that lie close and never cross.
/// Rune's own checks every outline for that before it draws one: 3 to 4% of a core for the halo's three
/// at 60 pictures a second, which was more than all the rest of its shape.
fn closed_line(outline: &[[f32; 2]], width: f32) -> Vec<[f32; 2]> {
    let count = outline.len();
    let normal = |from: usize| {
        let ([ax, ay], [bx, by]) = (outline[from % count], outline[(from + 1) % count]);
        let long = (bx - ax).hypot(by - ay).max(1e-4);
        [(by - ay) / long, (ax - bx) / long]
    };
    // Where two of its pieces meet, both edges stand on the line that halves the angle between them.
    let edges = |point: usize| {
        let ([ax, ay], [bx, by]) = (normal(point + count - 1), normal(point));
        let reach = width / (1.0 + ax * bx + ay * by).max(0.5);
        let ([x, y], [dx, dy]) = (outline[point % count], [(ax + bx) * reach / 2.0, (ay + by) * reach / 2.0]);
        ([x + dx, y + dy], [x - dx, y - dy])
    };
    let mut line = Vec::with_capacity(count * 6);
    let mut before = edges(0);
    for point in 1..=count {
        let next = edges(point);
        line.extend([before.0, before.1, next.0, before.1, next.1, next.0]);
        before = next;
    }
    line
}

/// The rays unrolled: they grow both ways from the middle line, bass in the
/// centre and treble at both ends.
fn rays([width, height]: [f32; 2], levels: &Levels, tints: Tints, mut shape: Shape) -> Shape {
    const RAYS: usize = 120;
    let thick = (width / RAYS as f32 * 0.38).max(1.2);
    let middle = height / 2.0;
    let reach = middle - thick / 2.0 - 1.0;
    for ray in 0..RAYS {
        let across = (ray as f32 + 0.5) / RAYS as f32;
        let level = sample(levels, (2.0 * across - 1.0).abs());
        let (x, half) = (across * width, reach * (0.03 + 0.97 * level));
        // Saturated at the tips, pale in the middle.
        shape = shape
            .segment([x, middle - half], [x, middle + half], thick, LineCap::Round, tints.deep.alpha(lit(level)))
            .segment([x, middle - half * 0.5], [x, middle + half * 0.5], thick, LineCap::Round, tints.pale.alpha(0.7 * lit(level)));
    }
    shape
}

/// The ring's bars unrolled along the foot of the strip.
fn bars([width, height]: [f32; 2], levels: &Levels, tints: Tints, mut shape: Shape) -> Shape {
    const BARS: usize = BANDS * 2;
    let step = width / BARS as f32;
    let thick = (step * 0.5).max(2.0);
    let foot = height - thick / 2.0;
    for bar in 0..BARS {
        let level = levels[if bar < BANDS { BANDS - 1 - bar } else { bar - BANDS }];
        let x = (bar as f32 + 0.5) * step;
        let (from, to) = ([x, foot], [x, foot - (height - thick) * (0.04 + 0.96 * level)]);
        shape = shape
            .segment(from, to, thick * 1.8, LineCap::Round, tints.deep.alpha(0.1))
            .segment(from, to, thick, LineCap::Round, tints.at(level).alpha(0.92));
    }
    shape
}

/// A twisted ribbon of beads drifting sideways, bass in the middle. Each bead
/// takes its height from the spectrum at its own centre, so beads stay round and
/// swell or shrink as they pass; a dimmer ribbon shows through the pinches.
fn beads([width, height]: [f32; 2], levels: &Levels, flow: f64, tints: Tints, mut shape: Shape) -> Shape {
    const BEADS: f32 = 12.0;
    const STEPS: usize = 192;
    let middle = height / 2.0;
    let mut blurred = [0.0; BANDS];
    smoothed(levels, &mut blurred);
    let swell = |along: f32| {
        let along = along.clamp(0.0, 1.0);
        (middle - 3.0) * (0.08 + 0.92 * sample(&blurred, (2.0 * along - 1.0).abs())) * (PI * along).sin().max(0.0).sqrt()
    };
    let phase = ((flow * 1.1) % std::f64::consts::TAU) as f32;
    for (shift, ink) in [(PI / 2.0, tints.deep.alpha(0.3)), (0.0, tints.at(0.45).alpha(0.9))] {
        let half = |step: usize| {
            let along = step as f32 / STEPS as f32;
            let angle = PI * BEADS * along + phase + shift;
            let bead = ((angle / PI).floor() + 0.5) * PI;
            // Beads cut by the strip's edge still close to a point.
            let edge = ((PI * along).sin() * 4.0).clamp(0.0, 1.0);
            swell((bead - phase - shift) / (PI * BEADS)) * angle.sin().abs() * edge
        };
        let mut ribbon = Vec::with_capacity(STEPS * 6);
        for step in 0..STEPS {
            let (left, right) = (step as f32 / STEPS as f32 * width, (step + 1) as f32 / STEPS as f32 * width);
            let (a, b) = (half(step), half(step + 1));
            ribbon.extend([[left, middle - a], [right, middle - b], [right, middle + b]]);
            ribbon.extend([[left, middle - a], [right, middle + b], [left, middle + a]]);
        }
        shape = shape.triangles(ribbon, vec![ink]);
    }
    shape
}

/// Averages neighbouring bands into as many groups as `out` holds, then blurs
/// once, so an outline gets a few broad lobes.
fn smoothed(levels: &[f32], out: &mut [f32]) {
    let groups = out.len();
    let mean = |group: usize| {
        let covered = &levels[group * levels.len() / groups..(group + 1) * levels.len() / groups];
        covered.iter().sum::<f32>() / covered.len().max(1) as f32
    };
    for (group, value) in out.iter_mut().enumerate() {
        *value = (mean(group.saturating_sub(1)) + 2.0 * mean(group) + mean((group + 1).min(groups - 1))) / 4.0;
    }
}

/// Three dots where a song has a gap in its words, in type of `size`. The gap
/// being played (`sung`) breathes with the music, bass in the first dot and
/// treble in the last.
pub(crate) fn gap(app: &Tint, size: f32, sung: bool) -> El {
    let (dot, step) = (size * 0.26, size * 0.56);
    // Room for a dot at its largest, on the line's own height.
    let [width, height] = [step * 2.0 + dot * 2.0, size * 1.2];
    let gain = app.settings.visualizer.sensitivity;
    let dots = app.meter.canvas(move |_, now, mut shape| {
        let levels = gained(&now.levels, gain);
        for (index, heard) in levels.chunks(BANDS.div_ceil(3)).enumerate() {
            let heard = heard.iter().sum::<f32>() / heard.len() as f32;
            // A song nobody here hears breathes at a pace of its own.
            let alone = 0.5 + 0.5 * ((now.flow * 2.4) as f32 - index as f32 * 0.8).sin();
            let swell = if sung { now.awake * (alone * 0.6 + (heard - alone * 0.6) * now.hears) } else { 0.0 };
            let radius = dot / 2.0 * (1.0 + swell);
            let x = dot + index as f32 * step;
            shape = shape.rounded_rect([x - radius, height / 2.0 - radius, radius * 2.0, radius * 2.0], radius, WHITE);
        }
        shape
    });
    dots.size(width, height)
}

/// How thick the playhead's bars are and how far apart, in Compact points.
const BAR: (f32, f32) = (3.0, 4.0);

/// The playhead's line: bars that swell and pinch into a string of beads, each
/// with a share of the spectrum of its own (bass in the middle of the line), and
/// drift with the music. A song nobody here hears (another device plays it)
/// swells slowly at a pace of its own, and a paused one leaves the beads where
/// they were, smaller. `inks` is the cover's palette, along the line.
pub(crate) fn line(app: &Tint, s: Scale, inks: [Color; 4]) -> El {
    let (thick, gap, gain) = (s.px(BAR.0), s.px(BAR.1), app.settings.visualizer.sensitivity);
    app.meter.canvas(move |[width, height], now, mut shape| {
        let now = &Reading { levels: gained(&now.levels, gain), ..*now };
        let count = (((width + gap) / (thick + gap)) as usize).max(1);
        let indent = (width - (count as f32 * (thick + gap) - gap)) / 2.0 + thick / 2.0;
        let beads = Beads::of(now, count);
        for bar in 0..count {
            let along = bar as f32 / (count - 1).max(1) as f32;
            let half = (height - thick) / 2.0 * beads.height(along);
            let x = indent + bar as f32 * (thick + gap);
            let ink = blend(&inks, along);
            shape = shape.segment([x, height / 2.0 - half], [x, height / 2.0 + half], thick, LineCap::Round, ink);
        }
        shape
    })
}

/// What the playhead's bars take their heights from, worked out once for all of them.
struct Beads<'a> {
    now: &'a Reading,
    count: f32,
    blurred: [f32; BANDS / 2],
}

impl Beads<'_> {
    /// Of a line of so many `bars`: about sixteen to a bead, whatever the line's width.
    fn of(now: &Reading, bars: usize) -> Beads<'_> {
        let mut blurred = [0.0; BANDS / 2];
        smoothed(&now.levels, &mut blurred);
        Beads { now, count: (bars as f32 / 16.0).round().max(2.0), blurred }
    }

    /// How tall the bar `along` the line stands, as a share of the tallest.
    fn height(&self, along: f32) -> f32 {
        let (now, beads) = (self.now, self.count);
        // Begins inside a bead, so a line at rest doesn't start with a stub.
        let phase = ((now.flow * 1.1) % std::f64::consts::TAU) as f32 + 1.1;
        let angle = PI * beads * along + phase;
        let bead = (((angle / PI).floor() + 0.5) * PI - phase) / (PI * beads);
        let heard = 0.25 + 0.75 * sample(&self.blurred, (2.0 * bead - 1.0).abs());
        let alone = 0.62 + 0.24 * (now.flow as f32 * 0.7 + bead * 9.0).sin();
        let resting = 0.55 + 0.25 * (bead * 11.0).sin();
        let playing = alone + (heard - alone) * now.hears;
        let swell = resting + (playing - resting) * now.awake;
        0.06 + 0.94 * swell.clamp(0.0, 1.0) * angle.sin().abs().powf(0.9)
    }
}

/// The colour `along` a line that runs through the four in order.
fn blend(inks: &[Color; 4], along: f32) -> Color {
    let at = along.clamp(0.0, 1.0) * 3.0;
    let from = (at as usize).min(2);
    inks[from].mix(inks[from + 1], at - from as f32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::shape::Op;

    const FRAME: f32 = 1.0 / 60.0;

    fn loud(level: f32) -> SpectrumFrame {
        SpectrumFrame { levels: [level; BANDS], bands: [level; BANDS], rms: 0.3, ..SpectrumFrame::QUIET }
    }

    fn run(meter: &Meter, heard: Option<f32>, seconds: f32, alive: bool) -> bool {
        let mut moving = false;
        for frame in 0..(seconds / FRAME) as usize {
            // Thirty analysis frames a second into a window that draws sixty.
            let heard: Vec<_> = heard.filter(|_| frame % 2 == 0).map(loud).into_iter().collect();
            moving = meter.step(&heard, FRAME, alive, false);
            meter.show();
        }
        moving
    }

    #[test]
    fn the_meter_follows_the_song_and_comes_to_rest_without_it() {
        let meter = Meter::default();
        // A window with nothing playing never asks for a frame and never moves.
        assert!(!meter.step(&[], FRAME, false, false));
        assert_eq!(meter.0.rev.get(), 0);
        assert!(run(&meter, Some(0.8), 1.0, true));
        let heard = meter.0.now.get();
        assert!(heard.levels.iter().all(|level| (level - 0.8).abs() < 0.02), "{:?}", heard.levels[0]);
        assert!(heard.awake > 0.95 && heard.hears > 0.95 && heard.flow > 0.5);
        // Paused, it glides down, stops asking for frames and stays where it is.
        assert!(meter.step(&[], FRAME, false, false));
        assert!(!run(&meter, None, 3.0, false));
        let rest = meter.0.now.get();
        assert_eq!(rest, Reading { flow: rest.flow, ..Reading::REST });
        let drawn = meter.0.rev.get();
        assert!(!run(&meter, None, 1.0, false));
        assert_eq!(meter.0.rev.get(), drawn, "a meter at rest was drawn again");
    }

    #[test]
    fn a_song_nobody_hears_has_no_levels_but_still_moves() {
        let meter = Meter::default();
        run(&meter, Some(0.8), 1.0, true);
        assert!(run(&meter, None, 3.0, true));
        let now = meter.0.now.get();
        assert!(now.levels.iter().chain(&now.bands).all(|level| *level < 0.01) && now.hears < 0.01 && now.awake > 0.99);
        let before = now.flow;
        run(&meter, None, 1.0, true);
        assert!(meter.0.now.get().flow > before + 0.3);
    }

    #[test]
    fn a_bar_jumps_with_a_beat_and_sinks_at_leisure() {
        let meter = Meter::default();
        run(&meter, Some(0.1), 1.0, true);
        run(&meter, Some(0.9), 0.05, true);
        let up = meter.0.now.get().bands[7];
        run(&meter, Some(0.1), 0.05, true);
        let down = meter.0.now.get().bands[7];
        assert!(up > 0.7 && down > up - 0.3 && down < up, "{up} and then {down}");
    }

    #[test]
    fn a_frequency_is_as_loud_as_its_band_and_dies_away_past_the_ends() {
        let mut now = Reading::REST;
        // Two semitones to a band, from 40 Hz: the 24th begins at 800.
        now.bands[24] = 0.8;
        let at = |hertz: f32| now.loudness(hertz);
        assert!((at(40.0 * 400f32.powf(24.5 / 48.0)) - 0.8).abs() < 0.001 && at(1000.0) < 0.4, "{} and {}", at(850.0), at(1000.0));
        let now = Reading { bands: [0.6; BANDS], ..Reading::REST };
        let ends: Vec<f32> = [16.0, 20.0, 30.0, 40.0, 1000.0, 16_000.0, 18_000.0, 22_000.0].map(|hertz| now.loudness(hertz)).to_vec();
        assert_eq!((ends[0], ends[1], ends[3], ends[4], ends[5]), (0.0, 0.0, 0.6, 0.6, 0.6));
        assert!(ends[2] > 0.2 && ends[2] < 0.5 && ends[6] < 0.5 && ends[7] < 0.1, "{ends:?}");
    }

    #[test]
    fn with_motion_off_nothing_moves_however_loud_it_is() {
        let meter = Meter::default();
        for _ in 0..30 {
            assert!(!meter.step(&[loud(1.0)], FRAME, true, true));
            meter.show();
        }
        assert_eq!(meter.0.now.get(), Reading::REST);
        assert_eq!(meter.0.rev.get(), 0);
    }

    /// The box round everything a shape draws, line widths included.
    fn extent(shape: &Shape) -> [f32; 4] {
        let mut extent = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        let mut reach = |[x, y]: [f32; 2], by: f32| {
            extent = [extent[0].min(x - by), extent[1].min(y - by), extent[2].max(x + by), extent[3].max(y + by)];
        };
        for op in &shape.ops {
            match op {
                Op::Segment { a, b, width, .. } => [*a, *b].into_iter().for_each(|point| reach(point, width / 2.0)),
                Op::Stroke { points, width, .. } => points.iter().for_each(|point| reach(*point, width / 2.0)),
                Op::Tris(triangles) => triangles.points.iter().for_each(|point| reach(*point, 0.0)),
                other => panic!("not measured: {other:?}"),
            }
        }
        extent
    }

    #[test]
    fn every_shape_stays_in_its_box_from_silence_to_the_loudest() {
        let tints = Tints { deep: accent(), pale: WHITE };
        for level in [0.0, 0.4, 1.0] {
            let levels = [level; BANDS];
            for flow in [0.0, 3.7, 90_000.0] {
                let drawn = |size: [f32; 2]| {
                    [
                        radial_rays(size, &levels, tints, Shape::new()),
                        radial_bars(size, &levels, tints, Shape::new()),
                        halo(size, &levels, flow, tints, Shape::new()),
                        rays(size, &levels, tints, Shape::new()),
                        bars(size, &levels, tints, Shape::new()),
                        beads(size, &levels, flow, tints, Shape::new()),
                    ]
                };
                for size in [[300.0, 300.0], [900.0, 84.0]] {
                    for (index, shape) in drawn(size).into_iter().enumerate() {
                        assert!(!shape.is_empty());
                        let [left, top, right, bottom] = extent(&shape);
                        // A glow may reach a point or two past the ends it is round.
                        let slack = 4.0;
                        assert!(
                            left > -slack && top > -slack && right < size[0] + slack && bottom < size[1] + slack,
                            "shape {index} at {level} in {size:?}: {left} {top} {right} {bottom}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn the_playheads_bars_are_beads_that_the_music_swells() {
        let heights = |now: &Reading| (0..80).map(|bar| Beads::of(now, 80).height(bar as f32 / 79.0)).collect::<Vec<_>>();
        let peak = |heights: &[f32]| heights.iter().fold(0.0f32, |most, height| most.max(*height));
        let rest = heights(&Reading::REST);
        assert!(rest.iter().all(|height| (0.05..=1.0).contains(height)));
        // Five beads: the line is pinched between them even at rest.
        let pinches = rest.windows(3).filter(|near| near[1] < near[0] && near[1] <= near[2]).count();
        assert_eq!(pinches, 5);
        let loud = Reading { levels: [1.0; BANDS], awake: 1.0, hears: 1.0, ..Reading::REST };
        let quiet = Reading { levels: [0.1; BANDS], awake: 1.0, hears: 1.0, ..Reading::REST };
        assert!(peak(&heights(&loud)) > 0.95 && peak(&heights(&quiet)) < 0.4);
    }
}
