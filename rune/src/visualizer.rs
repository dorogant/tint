//! What the music is doing, drawn: the ring round the cover or the strip along the
//! page's foot (`VisualizerView` on the Mac), which the playhead's caret stands on.
//!
//! None of it costs a view build. The compositor moves the `Meter` on once a
//! frame from what the analyzer heard, and Rune draws these shapes again from
//! it, and nothing else. Paused, hidden or with motion off the meter comes to
//! rest and no frame is asked for.

use crate::app::{State, Tint};
use crate::backdrop::SpectrumFrame;
use crate::player::progress::Played;
use crate::settings::{Shape as Kind, Style};
use crate::theme::{BLACK, WHITE, accent};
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
    /// How high the ring stands, 0 to a little over 1: it lies down as the disc turns over and leaps when that comes down.
    up: f32,
    /// Seconds since it leapt.
    leapt: f32,
    /// How near a hand is to the ring, 0 to 1, and in what direction from its middle, in radians. It swells out there.
    near: f32,
    toward: f32,
}

impl Reading {
    const REST: Reading = Reading { levels: [0.0; BANDS], bands: [0.0; BANDS], flow: 0.0, awake: 0.0, hears: 0.0, up: 1.0, leapt: CALM, near: 0.0, toward: 0.0 };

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
    /// Where the ring's height is on its way to, and how fast.
    stands: Cell<(f32, f32)>,
    /// Where in the window the pointer is on the page with the disc, and that one's middle and radius there.
    hand: Cell<Option<[f32; 2]>>,
    disc: Cell<Option<([f32; 2], f32)>>,
    /// How fast `near` and `toward` change, and whether either does.
    leans: Cell<([f32; 2], bool)>,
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
        let stands = Cell::new((1.0, 0.0));
        Meter(Rc::new(Dial { now, heard, pace, silence, unseen: Cell::default(), stands, hand: Cell::default(), disc: Cell::default(), leans: Cell::default(), rev: LiveRev::new() }))
    }
}

/// How long without a frame counts as hearing nothing. The analyzer sends thirty a second.
const HUSH: f32 = 0.5;

/// How near a value has to be to where it is going to be there.
const THERE: f32 = 0.002;

/// How long the ring takes to be calm again after it leapt, in seconds.
const CALM: f32 = 0.7;

/// The hand is felt from so many of the disc's radii away, and in full from the second of these on. In the disc's
/// middle it is in no direction from there: the ring lets go of it between the last two.
const FELT: [f32; 2] = [2.05, 1.16];
const LOST: [f32; 2] = [0.18, 0.62];

fn eased(from: f32, to: f32, at: f32) -> f32 {
    let share = ((at - from) / (to - from)).clamp(0.0, 1.0);
    share * share * (3.0 - 2.0 * share)
}

/// `angle` less whole turns, the short way round.
fn turned(angle: f32) -> f32 {
    angle - TAU * (angle / TAU).round()
}

impl Meter {
    /// The pointer is there in the window, on the page with the disc, or it isn't on that any more. Whoever plays
    /// nothing has no picture drawn for the ring, so it is asked for here.
    pub(crate) fn hand(&self, at: Option<[f32; 2]>) {
        self.0.hand.set(at);
        if self.feels().0 > 0.0 || self.0.now.get().near > 0.0 {
            self.0.rev.bump();
        }
    }

    /// Where the disc's middle is in the window, and its radius, if there is one.
    pub(crate) fn stands_round(&self, disc: Option<([f32; 2], f32)>) {
        self.0.disc.set(disc);
        if disc.is_none() {
            self.0.hand.take();
        }
    }

    /// How near the hand is and in what direction, as `Reading` has it once it is there.
    fn feels(&self) -> (f32, f32) {
        let (Some([x, y]), Some(([left, top], radius))) = (self.0.hand.get(), self.0.disc.get()) else { return (0.0, 0.0) };
        let (across, down) = (x - left, y - top);
        let far = across.hypot(down) / radius.max(1.0);
        (eased(FELT[0], FELT[1], far) * eased(LOST[0], LOST[1], far), down.atan2(across))
    }

    /// Whether the ring is still on its way to where the hand is, or back from there.
    pub(crate) fn leans(&self) -> bool {
        self.0.leans.get().1
    }

    /// What of the light on the disc's rim gathers on one side: towards where, and how much of it.
    pub(crate) fn side(&self) -> [f32; 3] {
        let Reading { near, toward, .. } = self.0.now.get();
        [toward.cos(), toward.sin(), near.clamp(0.0, 1.0)]
    }

    /// Has the ring follow the hand for `dt` seconds. True while it isn't there.
    fn lean(&self, now: &mut Reading, dt: f32, still: bool) -> bool {
        let (near, at) = if still { (0.0, 0.0) } else { self.feels() };
        let ([mut nears, mut turns], _) = self.0.leans.get();
        if near > 0.0 && now.near < 0.03 {
            // It rises where the hand is, and doesn't go round to there first.
            (now.toward, turns) = (at, 0.0);
        }
        let toward = if near > 0.0 { now.toward + turned(at - now.toward) } else { now.toward };
        let (pull, swing) = (TAU / 0.28, TAU / 0.18);
        for _ in 0..4 {
            nears += (pull * pull * (near - now.near) - 2.0 * pull * nears) * dt / 4.0;
            now.near += nears * dt / 4.0;
            turns += (swing * swing * (toward - now.toward) - 1.76 * swing * turns) * dt / 4.0;
            now.toward += turns * dt / 4.0;
        }
        let there = |at: f32, goal: f32, goes: f32| (at - goal).abs() < THERE && goes.abs() < 5.0 * THERE;
        let moves = !still && !(there(now.near, near, nears) && there(now.toward, toward, turns));
        if !moves {
            (now.near, now.toward, nears, turns) = (near, turned(toward), 0.0, 0.0);
        }
        self.0.leans.set(([nears, turns], moves));
        moves
    }

    /// The disc turns over, and the ring round it lies down.
    pub(crate) fn falls(&self) {
        self.0.stands.set((0.0, self.0.stands.get().1));
    }

    /// It lies down, or is about to.
    pub(crate) fn is_down(&self) -> bool {
        self.0.stands.get().0 == 0.0
    }

    /// The disc has come down: the ring leaps up, and the leap runs round it from below.
    pub(crate) fn leaps(&self) {
        self.0.stands.set((1.0, 0.0));
        let now = self.0.now.get();
        self.0.now.set(Reading { up: 0.0, leapt: 0.0, ..now });
    }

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
        let (goal_up, mut rises) = dial.stands.get();
        let pull = std::f32::consts::TAU / 0.36;
        for _ in 0..4 {
            rises += (pull * pull * (goal_up - now.up) - 1.64 * pull * rises) * dt / 4.0;
            now.up += rises * dt / 4.0;
        }
        let stands = (now.up - goal_up).abs() < THERE && rises.abs() < THERE;
        if stands {
            (now.up, rises) = (goal_up, 0.0);
        }
        now.leapt = (now.leapt + dt).min(CALM);
        let leans = self.lean(&mut now, dt, still);
        dial.stands.set((goal_up, rises));
        let near = |shown: &Levels, goal: &Levels| shown.iter().zip(goal).all(|(shown, goal)| (goal - shown).abs() < THERE);
        let arrived = stands
            && now.leapt >= CALM
            && near(&now.levels, &goal)
            && near(&now.bands, &loud)
            && (awake - now.awake).abs() < THERE
            && (hears - now.hears).abs() < THERE;
        let moving = !still && (alive || !arrived || leans);
        if !moving {
            // To the exact value, so a meter at rest is the same every time it is looked at.
            now = Reading { flow: before.flow, near: now.near, toward: now.toward, ..Reading::REST };
            dial.stands.set((1.0, 0.0));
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

    /// Half the height of each of the bars beside what plays (`sounding`), on the 24 points of a glyph.
    pub(crate) fn bars(&self) -> [f32; 6] {
        tall(&self.0.now.get())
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
        let levels = leaping(now, voiced(now, gain));
        match kind {
            Kind::Rays => radial_rays(size, &levels, now, tints, shape),
            Kind::Bars => radial_bars(size, &levels, now, tints, shape),
            Kind::Wave => halo(size, &levels, now, tints, shape),
        }
    });
    ring.key("visualizer-ring").size(side, side)
}

/// The visualizer unrolled into a strip, in the size the caller gives it.
pub(crate) fn strip(app: &Tint) -> El {
    unrolled(app, None)
}

/// The same as the playhead's line while a song plays: bright up to where that is, and `ahead` as strong
/// after it.
///
/// It looks like a pale strip with a part of a bright one over it, which it is while the song stands: the two
/// are no more than a few of 255 apart. That one is everything twice, the pale one in a picture of its own, and
/// Rune goes over the whole page each time the part gets longer. On an M3 Now Playing with it took 365 million
/// instructions a second with the wave, and takes 240 like this.
pub(crate) fn sung(app: &Tint, played: &Played, ahead: f32) -> El {
    unrolled(app, Some((played.clone(), ahead)))
}

fn unrolled(app: &Tint, song: Option<(Played, f32)>) -> El {
    let (kind, gain, tints) = (app.settings.visualizer.shape, app.settings.visualizer.sensitivity, Tints::of(app));
    app.meter.canvas(move |size, now, shape| {
        let levels = voiced(now, gain);
        let tone = song.as_ref().map_or(Tone::EVEN, |(played, ahead)| Tone { until: played.share() * size[0], ahead: *ahead });
        match kind {
            Kind::Rays => rays(size, &levels, tints, tone, shape),
            Kind::Bars => bars(size, &levels, tints, tone, shape),
            Kind::Wave => beads(size, &levels, now.flow, tints, tone, shape),
        }
    })
}

/// How strongly the parts of a strip are drawn: as they are up to `until`, and from there on `ahead` as strong.
#[derive(Clone, Copy)]
struct Tone {
    until: f32,
    ahead: f32,
}

impl Tone {
    const EVEN: Tone = Tone { until: f32::INFINITY, ahead: 0.0 };

    /// The ink of a part from `left` to `right` that has nothing under it, in the ink it has by itself. It is to
    /// look as in a pale strip with some of a bright one over it.
    fn ink(self, ink: Color, left: f32, right: f32) -> Color {
        let sung = ((self.until - left) / (right - left)).clamp(0.0, 1.0);
        ink.alpha(1.0 - (1.0 - self.ahead * ink.a) * (1.0 - ink.a * sung))
    }

    /// The same for a part on another one, `under`. Both strips have the two over each other, so there is more of
    /// what is on top to see than one of them lets through: its colour is further from the one under it for that.
    fn over(self, under: Color, ink: Color, left: f32, right: f32) -> Color {
        let sung = ((self.until - left) / (right - left)).clamp(0.0, 1.0);
        let both = 1.0 - (1.0 - under.a) * (1.0 - ink.a);
        let lets = (1.0 - self.ahead * both) / (1.0 - self.ahead * under.a) * (1.0 - ink.a * sung);
        let seen = ink.a * sung + self.ahead * ink.a * (1.0 - both * sung);
        let much = (1.0 - lets).max(0.001);
        let far = under.alpha(1.0).mix(ink.alpha(1.0), seen / much);
        Color { r: far.r.clamp(0.0, 1.0), g: far.g.clamp(0.0, 1.0), b: far.b.clamp(0.0, 1.0), a: much }
    }
}

/// Whether Now Playing shows the ring, and whether it shows the strip. A cover
/// that stands on its reflection leaves a ring no way round it.
pub(crate) fn shown(app: &State, card: bool) -> (bool, bool) {
    let visualizer = &app.settings.visualizer;
    let circular = visualizer.style == Style::Circular && !card;
    (visualizer.shown && circular, visualizer.shown && !circular)
}

fn gained(levels: &Levels, gain: f32) -> Levels {
    levels.map(|level| (level * gain).clamp(0.0, 1.0))
}

/// The levels a ring or a strip is drawn at. A song that plays where nobody here hears it
/// has none, and a row of dots under a playing song looks broken: a low swell runs through
/// it instead, at a pace of its own.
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

/// The ring's levels as the disc turns over.
fn leaping(now: &Reading, mut levels: Levels) -> Levels {
    if now.up == 1.0 && now.leapt >= CALM {
        return levels;
    }
    let (front, dies) = (now.leapt * 2.2, 0.85 * now.awake * (1.0 - now.leapt / CALM));
    for (band, level) in levels.iter_mut().enumerate() {
        let off = (band as f32 / (BANDS - 1) as f32 - front) / 0.105;
        *level = (*level * now.up.max(0.0) + dies * (-off * off).exp()).min(1.0);
    }
    levels
}

/// How much further the ring stands out at `angle` for the hand that is near it.
fn swells(now: &Reading, angle: f32) -> f32 {
    if now.near <= 0.0 {
        return 0.0;
    }
    let off = turned(angle - now.toward);
    (now.near * now.up.clamp(0.0, 1.0) * 1.25 * (-off * off / 0.075).exp()).min(1.0)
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
fn radial_rays([width, height]: [f32; 2], levels: &Levels, now: &Reading, tints: Tints, mut shape: Shape) -> Shape {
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
        let angle = turn * TAU - PI / 2.0;
        let level = (sample(levels, if turn < 0.5 { 2.0 * turn } else { 2.0 * (1.0 - turn) }) + swells(now, angle)).min(1.0);
        let tip = start + room * (0.04 + 0.96 * level);
        // Saturated where it leaves the cover, pale at its tip.
        let ink = tints.at(0.2 + 0.8 * level).alpha(lit(level));
        shape = shape.segment(around(centre, angle, start), around(centre, angle, tip), thick, LineCap::Round, ink);
    }
    shape
}

/// Bars round the cover with a glow under each, one to a band, mirrored.
fn radial_bars([width, height]: [f32; 2], levels: &Levels, now: &Reading, tints: Tints, mut shape: Shape) -> Shape {
    const BARS: usize = BANDS * 2;
    let centre = [width / 2.0, height / 2.0];
    let outer = width.min(height) / 2.0;
    let inner = outer / RING + 3.0;
    let thick = (TAU * inner / BARS as f32 * 0.5).max(1.5);
    let start = inner + thick / 2.0;
    let room = outer - start - thick / 2.0;
    let ends = |bar: usize| {
        let angle = (bar as f32 + 0.5) / BARS as f32 * TAU - PI / 2.0;
        let level = (levels[if bar < BANDS { bar } else { BARS - bar - 1 }] + swells(now, angle)).min(1.0);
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
fn halo([width, height]: [f32; 2], levels: &Levels, now: &Reading, tints: Tints, mut shape: Shape) -> Shape {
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
        let turn = ((now.flow * tier.spin) % std::f64::consts::TAU) as f32;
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
                let out = tier.rest + (tier.reach - tier.rest) * height * swell;
                at(point, cover + room * (out + (tier.reach - out) * swells(now, towards(point))))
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
fn rays([width, height]: [f32; 2], levels: &Levels, tints: Tints, tone: Tone, mut shape: Shape) -> Shape {
    const RAYS: usize = 120;
    let thick = (width / RAYS as f32 * 0.38).max(1.2);
    let middle = height / 2.0;
    let reach = middle - thick / 2.0 - 1.0;
    for ray in 0..RAYS {
        let across = (ray as f32 + 0.5) / RAYS as f32;
        let level = sample(levels, (2.0 * across - 1.0).abs());
        let (x, half) = (across * width, reach * (0.03 + 0.97 * level));
        let (left, right) = (x - thick / 2.0, x + thick / 2.0);
        // Saturated at the tips, pale in the middle.
        let (tips, core) = (tints.deep.alpha(lit(level)), tints.pale.alpha(0.7 * lit(level)));
        shape = shape
            .segment([x, middle - half], [x, middle + half], thick, LineCap::Round, tone.ink(tips, left, right))
            .segment([x, middle - half * 0.5], [x, middle + half * 0.5], thick, LineCap::Round, tone.over(tips, core, left, right));
    }
    shape
}

/// The ring's bars unrolled along the foot of the strip.
fn bars([width, height]: [f32; 2], levels: &Levels, tints: Tints, tone: Tone, mut shape: Shape) -> Shape {
    const BARS: usize = BANDS * 2;
    let step = width / BARS as f32;
    let thick = (step * 0.5).max(2.0);
    let foot = height - thick / 2.0;
    for bar in 0..BARS {
        let level = levels[if bar < BANDS { BANDS - 1 - bar } else { bar - BANDS }];
        let x = (bar as f32 + 0.5) * step;
        let (from, to) = ([x, foot], [x, foot - (height - thick) * (0.04 + 0.96 * level)]);
        let (glow, ink) = (tints.deep.alpha(0.1), tints.at(level).alpha(0.92));
        shape = shape
            .segment(from, to, thick * 1.8, LineCap::Round, tone.ink(glow, x - thick * 0.9, x + thick * 0.9))
            .segment(from, to, thick, LineCap::Round, tone.over(glow, ink, x - thick / 2.0, x + thick / 2.0));
    }
    shape
}

/// A twisted ribbon of beads drifting sideways, bass in the middle. Each bead
/// takes its height from the spectrum at its own centre, so beads stay round and
/// swell or shrink as they pass; a dimmer ribbon is behind, and seen at the pinches.
fn beads([width, height]: [f32; 2], levels: &Levels, flow: f64, tints: Tints, tone: Tone, mut shape: Shape) -> Shape {
    const BEADS: f32 = 12.0;
    const STEPS: usize = 192;
    // In points: the least a part is wide and high, and how far the ribbon behind goes under the one in front.
    const LEAST: f32 = 0.03;
    const UNDER: f32 = 0.5;
    let middle = height / 2.0;
    let mut blurred = [0.0; BANDS];
    smoothed(levels, &mut blurred);
    let swell = |along: f32| {
        let along = along.clamp(0.0, 1.0);
        (middle - 3.0) * (0.08 + 0.92 * sample(&blurred, (2.0 * along - 1.0).abs())) * (PI * along).sin().max(0.0).sqrt()
    };
    let phase = ((flow * 1.1) % std::f64::consts::TAU) as f32;
    let half = |along: f32, shift: f32| {
        let angle = PI * BEADS * along + phase + shift;
        let bead = ((angle / PI).floor() + 0.5) * PI;
        // Beads cut by the strip's edge still close to a point.
        let edge = ((PI * along).sin() * 4.0).clamp(0.0, 1.0);
        let tall = swell((bead - phase - shift) / (PI * BEADS)) * angle.sin().abs() * edge;
        if along > 0.0 && along < 1.0 { tall.max(LEAST) } else { tall }
    };
    // One more step ends where the song is. Rune goes over the whole page when a shape has more parts than
    // before or fewer, and leaves out one without a size: each has some, and what isn't seen is there as well.
    let mut places: Vec<f32> = (0..=STEPS).map(|step| step as f32 / STEPS as f32).collect();
    if tone.until.is_finite() {
        let (until, least) = (tone.until / width, LEAST / width);
        let after = places.partition_point(|place| *place < until).clamp(1, STEPS);
        places.insert(after, until.clamp(places[after - 1] + least, places[after] - least));
    }
    let (front, behind) = (tints.at(0.45).alpha(0.93), tints.deep.alpha(0.3));
    let (mut ribbon, mut inks) = (Vec::with_capacity(places.len() * 6), Vec::with_capacity(places.len() * 2));
    let (mut lobes, mut dim) = (Vec::with_capacity(places.len() * 12), Vec::with_capacity(places.len() * 4));
    for step in places.windows(2) {
        let [left, right] = [step[0], step[1]].map(|along| along * width);
        // Two triangles between one height and another at either end of the step, counted from the middle.
        let part = |[a, b]: [[f32; 2]; 2]| {
            let [a0, a1, b0, b1] = [[left, middle + a[0]], [right, middle + a[1]], [left, middle + b[0]], [right, middle + b[1]]];
            [a0, a1, b1, a0, b1, b0]
        };
        let tall = [step[0], step[1]].map(|along| half(along, 0.0));
        ribbon.extend(part([tall.map(|a| -a), tall]));
        inks.extend([tone.ink(front, left, right); 2]);
        let far = [step[0], step[1]].map(|along| half(along, PI / 2.0));
        if far[0] > tall[0] || far[1] > tall[1] {
            // What stands out over the front one and under it. Seen through that, it would be a pattern in it.
            let from = tall.map(|a| (a - UNDER).max(0.0));
            let to = [0, 1].map(|end| far[end].max(from[end] + LEAST));
            lobes.extend(part([to.map(|a| -a), from.map(|a| -a)]));
            lobes.extend(part([from, to]));
            dim.extend([tone.ink(behind, left, right); 4]);
        }
    }
    for _ in dim.len()..(places.len() - 1) * 4 {
        shape = shape.hidden();
    }
    shape.triangles(lobes, dim).triangles(ribbon, inks)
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

/// The bars that say "this is what plays": `icons::WAVES` while nothing sounds, and with a song each rises and falls in
/// its own time. They go by the song's pace and not by its bands, so that they move for one on another device too, and
/// nobody has to listen to a song for them.
pub(crate) fn sounding(side: f32, ink: u32) -> El {
    crate::fx::bars(ink).size(side, side)
}

/// Half of each bar's height, on the 24 points the glyph is drawn on.
fn tall(now: &Reading) -> [f32; 6] {
    const REST: [f32; 6] = [2.0, 6.0, 9.0, 5.0, 7.0, 3.0];
    // Turns a second. No two bars go together for long, and the ends stay the lowest.
    const PACE: [f64; 6] = [0.83, 1.13, 0.97, 1.31, 1.07, 0.91];
    std::array::from_fn(|bar| {
        let turn = (now.flow * PACE[bar] + bar as f64 * 0.37).fract() * std::f64::consts::TAU;
        let swing = 0.5 + 0.5 * turn.sin() as f32;
        let most = REST[bar].max(4.0) * 1.1;
        REST[bar] + (1.5 + (most - 1.5) * swing - REST[bar]) * now.awake
    })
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
    fn the_bars_of_what_plays_move_with_any_song_and_stand_as_the_glyph_does_without() {
        let meter = Meter::default();
        let glyph = [2.0, 6.0, 9.0, 5.0, 7.0, 3.0];
        assert_eq!(tall(&meter.0.now.get()), glyph);
        // A song on another device: nothing is heard of it.
        let (mut low, mut high) = ([f32::MAX; 6], [0.0_f32; 6]);
        run(&meter, None, 2.0, true);
        for _ in 0..240 {
            run(&meter, None, FRAME * 1.5, true);
            for (bar, tall) in tall(&meter.0.now.get()).into_iter().enumerate() {
                (low[bar], high[bar]) = (low[bar].min(tall), high[bar].max(tall));
            }
        }
        assert!(low.iter().all(|low| *low < 1.7) && high.iter().zip(low).all(|(high, low)| high - low > 2.5), "{low:?} to {high:?}");
        assert!(high.iter().all(|high| *high <= 11.0), "a bar leaves the glyph's square: {high:?}");
        run(&meter, None, 3.0, false);
        assert_eq!(tall(&meter.0.now.get()), glyph);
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
                Op::Hidden => {}
                other => panic!("not measured: {other:?}"),
            }
        }
        extent
    }

    /// One part on another, both `ahead` as strong, and then the two again at full strength where the song has been:
    /// that is what a strip is that stands. The one that goes with the song has two parts for the four.
    #[test]
    fn a_strip_drawn_once_looks_like_a_bright_one_over_a_pale_one() {
        let laid = |ground: f32, ink: Color| ground + (ink.r - ground) * ink.a;
        let ahead = 0.34;
        for (under, ink) in [(Color::srgb(0x3060c0).alpha(0.4), Color::srgb(0x90b0f0).alpha(0.3)), (accent().alpha(0.1), WHITE.alpha(0.9))] {
            for (until, sung) in [(0.0, 0.0), (10.0, 1.0)] {
                let tone = Tone { until, ahead };
                for ground in [0.0, 0.2, 1.0] {
                    let pale = ground + (laid(laid(ground, under), ink) - ground) * ahead;
                    let twice = if sung > 0.0 { laid(laid(pale, under), ink) } else { pale };
                    let once = laid(laid(ground, tone.ink(under, 2.0, 4.0)), tone.over(under, ink, 2.0, 4.0));
                    assert!((once - twice).abs() < 0.03, "over {ground}, sung {sung}: {once} instead of {twice}");
                }
            }
        }
        // What stands is drawn in the inks it has.
        let (under, ink) = (accent().alpha(0.4), WHITE.alpha(0.3));
        let same = |a: Color, b: Color| [(a.r, b.r), (a.g, b.g), (a.b, b.b), (a.a, b.a)].iter().all(|(a, b)| (a - b).abs() < 0.001);
        assert!(same(Tone::EVEN.ink(under, 0.0, 1.0), under) && same(Tone::EVEN.over(under, ink, 0.0, 1.0), ink));
    }

    /// Rune leaves out a triangle that has no size, and goes over the whole page when a shape has more parts or
    /// fewer than it had. The ribbon's beads drift through each other and through the song's place.
    #[test]
    fn the_ribbon_has_as_many_parts_in_every_picture() {
        let size = [900.0, 44.0];
        let tints = Tints { deep: accent(), pale: WHITE };
        let mut seen = std::collections::BTreeSet::new();
        for picture in 0..400 {
            let at = picture as f32;
            let levels = std::array::from_fn(|band| 0.5 + 0.5 * (at * 0.31 + band as f32 * 0.7).sin());
            let tone = Tone { until: at / 400.0 * size[0], ahead: 0.34 };
            let shape = beads(size, &levels, f64::from(at) * 0.05, tints, tone, Shape::new());
            let mut parts = 0;
            for op in &shape.ops {
                match op {
                    Op::Hidden => parts += 1,
                    Op::Tris(triangles) => {
                        parts += triangles.points.len() / 3;
                        for corners in triangles.points.chunks(3).filter(|corners| corners.iter().all(|[x, _]| *x > 0.0 && *x < size[0])) {
                            let [a, b, c] = [corners[0], corners[1], corners[2]].map(|point| point.map(|side| (side * 64.0).round()));
                            let twice = (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]);
                            assert!(twice != 0.0, "a triangle without a size at {} in picture {picture}", corners[0][0]);
                        }
                    }
                    other => panic!("not counted: {other:?}"),
                }
            }
            seen.insert(parts);
        }
        assert_eq!(seen.len(), 1, "{seen:?} parts");
    }

    #[test]
    fn the_ring_reaches_for_the_hand_and_lies_down_again_when_that_goes() {
        let meter = Meter::default();
        meter.stands_round(Some(([400.0, 300.0], 100.0)));
        let rests = |meter: &Meter| (1..200).find(|_| !meter.step(&[], 1.0 / 60.0, false, false)).expect("it is never done");
        assert!(!meter.step(&[], 1.0 / 60.0, false, false));
        // To the right of the disc, below it, far from it and in its middle.
        for (at, near, toward) in [([520.0, 300.0], 1.0, 0.0), ([400.0, 412.0], 1.0, PI / 2.0), ([640.0, 300.0], 0.0, PI / 2.0), ([402.0, 301.0], 0.0, PI / 2.0)] {
            meter.hand(Some(at));
            let frames = rests(&meter);
            let now = meter.0.now.get();
            assert!((now.near - near).abs() < 0.01 && turned(now.toward - toward).abs() < 0.01, "{at:?}: {now:?}");
            assert!(frames < 60, "{frames} frames to {at:?}");
            // It swells on that side alone, and by no more than there is room for.
            assert!((swells(&now, toward) - near).abs() < 0.01 && swells(&now, toward + PI) < 0.001);
        }
        // Across the seam of the circle it goes the short way.
        meter.hand(Some([280.0, 299.0]));
        rests(&meter);
        meter.hand(Some([280.0, 301.0]));
        while meter.step(&[], 1.0 / 60.0, false, false) {
            assert!(meter.0.now.get().toward.abs() > 3.0, "it goes round");
        }
        // With motion off there is none of it, and none where no disc is.
        meter.step(&[], 1.0 / 60.0, false, true);
        assert_eq!(meter.side()[2], 0.0);
        meter.stands_round(None);
        assert_eq!(meter.feels(), (0.0, 0.0));
    }

    #[test]
    fn every_shape_stays_in_its_box_from_silence_to_the_loudest() {
        let tints = Tints { deep: accent(), pale: WHITE };
        for level in [0.0, 0.4, 1.0] {
            let levels = [level; BANDS];
            // With no hand near it, and with one to the right of it.
            for (flow, near) in [(0.0, 0.0), (3.7, 1.0), (90_000.0, 0.6)] {
                let now = Reading { flow, near, ..Reading::REST };
                let drawn = |size: [f32; 2]| {
                    [
                        radial_rays(size, &levels, &now, tints, Shape::new()),
                        radial_bars(size, &levels, &now, tints, Shape::new()),
                        halo(size, &levels, &now, tints, Shape::new()),
                        rays(size, &levels, tints, Tone::EVEN, Shape::new()),
                        bars(size, &levels, tints, Tone::EVEN, Shape::new()),
                        beads(size, &levels, flow, tints, Tone::EVEN, Shape::new()),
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
}
