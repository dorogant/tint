//! The equalizer's chart: a point to pull for each band, the line through them, and the song's
//! own spectrum behind it. Or the line as it comes out, with every band's share in the others.
//!
//! How it looks and what the hand does is Rustify's (crates/rustify/src/equalizer.rs in
//! https://github.com/Davidonchik/rustify), drawn anew with what this window has for it.
//! Copyright (c) 2026 Rustify contributors. MIT licence: THIRD_PARTY_LICENSES.md has it.

use super::{RATE, change, decibels, signed};
use crate::app::{State, Tint};
use crate::components::swapped;
use crate::library::settle;
use crate::model::Shaping;
use crate::settings::{Effect, Tone};
use crate::theme::{BLACK, SECONDARY, Scale, TERTIARY, WHITE, glide, hairline, ink};
use crate::visualizer::RANGE;
use crate::words::{decimal, fill, t};
use rune::{Align, Color, Cursor, Drag, El, Key, KeyEvent, LineCap, Live, LiveText, Phase, PointerEvent, Shape, ShapeGradient, Tx};
use rune::{canvas_with, el};
use std::f32::consts::FRAC_PI_2;
use std::rc::Rc;

/// Where things stand on the chart, in points from its corner.
#[derive(Clone, Copy)]
struct Plan {
    width: f32,
    height: f32,
    left: f32,
    right: f32,
    /// Where the most stands that a gain can be, and the least.
    top: f32,
    bottom: f32,
}

impl Plan {
    fn new(s: Scale, width: f32) -> Plan {
        Plan { width, height: s.px(212.0), left: s.px(34.0), right: width - s.px(11.0), top: s.px(38.0), bottom: s.px(170.0) }
    }

    fn wide(self) -> f32 {
        self.right - self.left
    }

    fn tall(self) -> f32 {
        self.bottom - self.top
    }

    fn middle(self) -> f32 {
        (self.top + self.bottom) / 2.0
    }

    /// How far down a gain stands, where `most` decibels are at the top.
    fn down(self, gain: f32, most: f32) -> f32 {
        self.middle() - gain / most * self.tall() / 2.0
    }
}

/// The most a band can be given.
const MOST: f32 = *Tone::GAIN.end();

/// The line's colour `along` the way from the lowest tone to the highest: cyan, lilac, pink.
fn hue(along: f32) -> Color {
    let [low, middle, high] = [0x75dafa, LILAC, 0xfaa3d7].map(Color::srgb);
    if along < 0.5 { low.mix(middle, along * 2.0) } else { middle.mix(high, along * 2.0 - 1.0) }
}

const LILAC: u32 = 0xb69bff;

pub(super) fn chart(app: &Tint, width: f32, level: f32) -> El {
    let s = app.scale();
    let plan = Plan::new(s, width);
    let view = if app.preferences.equalizer.response { response(app, plan, level) } else { bands(app, plan, level) };
    // Off, it can be set all the same, and is only dimmer.
    let shown = if app.settings.equalizer.on { 1.0 } else { 0.48 };
    let view = view.absolute(0.0, 0.0).size(plan.width, plan.height).opacity(shown).opacity_motion(settle(app, glide()));
    el().key("equalizer-chart")
        .size(plan.width, plan.height)
        .radius(s.px(14.0))
        .gradient(Color::srgb(0x12122c).alpha(0.54), BLACK.alpha(0.22))
        .border(1.0, hairline(0.076))
        .mount_whole()
        .child(swapped(app, view))
}

/// Words on the chart, in the middle of a line `width` wide that begins at `left`.
fn mark(part: El, left: f32, top: f32, width: f32, height: f32) -> El {
    part.absolute(left, top).size(width, height).align(Align::Center).align_y(Align::Center).a11y_hidden()
}

/// The lines across with the gains they stand for, and what is counted in on either axis.
fn grid(s: Scale, plan: Plan, most: f32, faint: f32) -> Vec<El> {
    let gains = [-1.0, -0.5, 0.0, 0.5, 1.0].map(|share: f32| share * most);
    let lines = canvas_with(move |_, _| {
        gains.iter().fold(Shape::new(), |shape, gain| {
            let ink = WHITE.alpha(if *gain == 0.0 { 0.2 } else { faint });
            shape.rect([plan.left, plan.down(*gain, most) - 0.5, plan.wide(), 1.0], ink)
        })
    });
    let mut parts = vec![lines.absolute(0.0, 0.0).size(plan.width, plan.height).a11y_hidden()];
    let (room, high) = (plan.left - s.px(3.0), s.px(16.0));
    for gain in gains {
        let name = s.digits(signed(gain), 10.5, 500.0, SECONDARY);
        parts.push(mark(name, s.px(2.0), plan.down(gain, most) - high / 2.0, room, high));
    }
    for (unit, top) in [("dB", s.px(9.0)), ("Hz", plan.bottom + s.px(17.0))] {
        parts.push(mark(s.label(t(unit), 10.5, 500.0, TERTIARY), s.px(2.0), top, room, high));
    }
    parts
}

// MARK: The bands

/// Hertz as short as they are written under a band.
fn short(hertz: f32) -> String {
    if hertz >= 1000.0 { fill("%@k", &[&decimal((hertz / 1000.0).to_string())]) } else { hertz.to_string() }
}

fn bands(app: &Tint, plan: Plan, level: f32) -> El {
    let s = app.scale();
    let tone = &app.settings.equalizer.tone;
    let bands = tone.bands();
    let each = plan.wide() / bands.len() as f32;
    let spring = settle(app, glide());
    let mut view = el().key("equalizer-bands");
    let hertz = move |along: f32| between(bands, along * bands.len() as f32 - 0.5);
    view = view.child(sound(app, plan, bands.len(), level, hertz)).children(grid(s, plan, MOST, 0.065));
    // What the line is drawn through: they move as the points do, on the same spring, and are
    // beside it, where it can look for them.
    for (at, band) in bands.iter().enumerate() {
        let (across, down) = (plan.left + (at as f32 + 0.5) * each, plan.down(tone.gains[*band], MOST));
        view = view.child(el().key(anchor(*band)).absolute(across - 0.5, down - 0.5).size(1.0, 1.0).motion(spring));
    }
    view = view.child(if tone.pro { thread::<12>(bands, plan) } else { thread::<6>(bands, plan) });
    for (at, band) in bands.iter().enumerate() {
        let ink = hue(at as f32 / (bands.len() - 1) as f32);
        let part = column(app, plan, *band, each, ink).absolute(plan.left + at as f32 * each, 0.0).motion(spring);
        view = view.child(part);
    }
    view
}

fn anchor(band: usize) -> String {
    format!("band-at-{band}")
}

/// The frequency `along` the bands, counted from the middle of the first to that of the next.
fn between(bands: &[usize], along: f32) -> f32 {
    let from = (along.max(0.0) as usize).min(bands.len() - 2);
    let (low, high) = (Tone::BANDS[bands[from]], Tone::BANDS[bands[from + 1]]);
    (low * (high / low).powf(along - from as f32)).clamp(16.0, 22_000.0)
}

/// The line, through wherever the points are in this very picture, and a stem to each.
fn thread<const N: usize>(bands: &[usize], plan: Plan) -> El {
    let middle = plan.middle();
    let line = el().shape_between(std::array::from_fn::<_, N, _>(|at| anchor(bands[at])), move |anchors, mut shape| {
        let Some(anchors) = anchors else { return shape };
        let points = anchors.map(|[x, y, w, h]| [x + w / 2.0, y + h / 2.0]);
        for (at, [x, y]) in points.into_iter().enumerate() {
            let ink = hue(at as f32 / (N - 1) as f32).alpha(0.23);
            shape = shape.rect([x - 1.0, y.min(middle), 2.0, (y - middle).abs()], ink);
        }
        glowing(shape, &through(&points))
    });
    line.key("equalizer-line").absolute(0.0, 0.0).size(plan.width, plan.height).a11y_hidden()
}

/// A line through the points that rises and falls only as they do: one that swung past them would
/// show a gain nobody set (a monotone cubic).
fn through(points: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let rise = |from: usize| points[from + 1][1] - points[from][1];
    let slope = |at: usize| {
        if at == 0 || at + 1 == points.len() {
            return 0.0;
        }
        let (before, after) = (rise(at - 1), rise(at));
        if before * after <= 0.0 { 0.0 } else { 2.0 * before * after / (before + after) }
    };
    let mut line = vec![points[0]];
    for (at, pair) in points.windows(2).enumerate() {
        let ([ax, ay], [bx, by]) = (pair[0], pair[1]);
        let parts = if ay == by { 1 } else { ((bx - ax) / 4.0).clamp(9.0, 36.0) as usize };
        line.extend((1..=parts).map(|part| {
            let t = part as f32 / parts as f32;
            let lean = t * (1.0 - t) * ((1.0 - t) * slope(at) - t * slope(at + 1));
            [ax + t * (bx - ax), ay + (by - ay) * t * t * (3.0 - 2.0 * t) + lean]
        }));
    }
    line
}

/// How wide the line is.
const LINE: f32 = 3.0;

/// The line in its colours, with a faint light along it.
fn glowing(shape: Shape, line: &[[f32; 2]]) -> Shape {
    let (from, to) = (line[0][0], line[line.len() - 1][0]);
    let ink = |x: f32| hue((x - from) / (to - from));
    let light = [0.0, 0.5, 1.0].map(|along| (along, hue(along).alpha(0.065)));
    let mut shape = shape.fill_gradient(ribbon(line, 8.0), ShapeGradient::linear([from, 0.0], [to, 0.0], light));
    // The line itself is not filled in as its light is: that is done in strips, and each leaves a
    // pixel too bright where it meets an edge. The pieces of this go a little under each other.
    let mut rest = line;
    while rest.len() > 1 {
        let flat = level(rest);
        let far = flat.unwrap_or_else(|| straight(rest));
        let ([ax, ay], [bx, by]) = (rest[0], rest[far]);
        shape = if flat.is_some() {
            let inks = [0.0, 0.25, 0.5, 0.75, 1.0].map(|part| (part, ink(ax + (bx - ax) * part)));
            let bar = [ax - 0.5, ay - LINE / 2.0, bx - ax + 1.0, LINE];
            shape.rect_gradient(bar, ShapeGradient::linear_angle(FRAC_PI_2, inks))
        } else {
            let under = 0.25 / (bx - ax).hypot(by - ay);
            let [x, y] = [(bx - ax) * under, (by - ay) * under];
            shape.segment([ax - x, ay - y], [bx + x, by + y], LINE, LineCap::Butt, ink((ax + bx) / 2.0))
        };
        rest = &rest[far..];
    }
    shape
}

/// How many points on the line is still level, if that is far enough for a bar, whose edges are
/// clean wherever it stands.
fn level(line: &[[f32; 2]]) -> Option<usize> {
    let far = line.iter().skip(1).take_while(|[_, y]| (y - line[0][1]).abs() < 0.06).count();
    (line[far][0] - line[0][0] >= 12.0).then_some(far)
}

/// How many points on one straight piece can go in one colour, and pass all of those between.
fn straight(line: &[[f32; 2]]) -> usize {
    let [ax, ay] = line[0];
    let fits = |far: &usize| {
        let [bx, by] = line[*far];
        let beside = |[x, y]: &[f32; 2]| (ay + (by - ay) * (x - ax) / (bx - ax) - y).abs();
        bx - ax <= 10.0 && line[1..*far].iter().all(|point| beside(point) < 0.05)
    };
    (2..line.len()).take_while(fits).last().unwrap_or(1)
}

/// The outline of a line `width` wide along points that lie close. It is drawn as one: pieces of
/// it would show where they meet.
fn ribbon(points: &[[f32; 2]], width: f32) -> Vec<[f32; 2]> {
    let last = points.len() - 2;
    let normal = |from: usize| {
        let ([ax, ay], [bx, by]) = (points[from], points[from + 1]);
        let long = (bx - ax).hypot(by - ay).max(1e-4);
        [(by - ay) / long, (ax - bx) / long]
    };
    // Where two pieces meet, both edges stand on the line that halves the angle between them.
    let edge = |at: usize, half: f32| {
        let ([ax, ay], [bx, by]) = (normal(at.saturating_sub(1)), normal(at.min(last)));
        let reach = half / (1.0 + ax * bx + ay * by).max(0.5);
        let [x, y] = points[at];
        [x + (ax + bx) * reach, y + (ay + by) * reach]
    };
    let there = (0..points.len()).map(|at| edge(at, width / 2.0));
    there.chain((0..points.len()).rev().map(|at| edge(at, -width / 2.0))).collect()
}

/// How far across a point is, and how much larger under the pointer.
const POINT: (f32, f32) = (15.0, 19.0 / 15.0);
/// How far over the points' reach, and under it, a press still takes hold of a band.
const REACH: f32 = 12.0;

/// One band: its gain, its point, and what it is a band of. It lights up as a whole.
fn column(app: &Tint, plan: Plan, band: usize, width: f32, hue: Color) -> El {
    let s = app.scale();
    let gain = app.settings.equalizer.tone.gains[band];
    let spring = settle(app, glide());
    let (middle, down) = (plan.middle(), plan.down(gain, MOST));
    // Two figures and a sign have to go into a column of the smallest window.
    let size = if width < s.px(43.0) { 10.5 } else { 12.0 };
    let high = s.px(18.0);
    let value = s.digits(signed(gain), size, 600.0, 1.0).color(if gain == 0.0 { ink(SECONDARY) } else { hue.mix(WHITE, 0.4) });
    let name = s.digits(short(Tone::BANDS[band]), size, 500.0, SECONDARY).group_color(WHITE);
    let line = el().absolute((width - 1.0) / 2.0, plan.top).size(1.0, plan.tall()).fill(WHITE.alpha(0.048)).group_fill(WHITE.alpha(0.168));
    let stem = el()
        .absolute(width / 2.0 - 1.0, middle.min(down))
        .size(2.0, (middle - down).abs())
        .fill(hue.alpha(0.4))
        .group_opacity(0.0, 1.0)
        .motion(spring);
    let side = s.px(POINT.0);
    let halo = s.px(4.0);
    let around = side + halo * 2.0;
    let point = el()
        .key(format!("band-point-{band}"))
        .absolute((width - side) / 2.0, down - side / 2.0)
        .size(side, side)
        .group_scale(POINT.1)
        .motion(spring)
        .child(el().absolute(-halo, -halo).size(around, around).radius(around / 2.0).fill(hue.alpha(0.13)).group_fill(hue.alpha(0.29)))
        .child(
            el().absolute(0.0, 0.0)
                .size(side, side)
                .radius(side / 2.0)
                .gradient(WHITE, hue.mix(WHITE, 0.48))
                .border(1.0, WHITE)
                .shadow(0.0, 11.0, hue.alpha(0.42)),
        );
    el().key(format!("band-column-{band}"))
        .size(width, plan.height)
        .hover_group_pointer()
        .child(line)
        .child(stem)
        .child(mark(value, 0.0, s.px(8.0), width, high))
        .child(mark(name, 0.0, plan.bottom + s.px(16.0), width, high))
        .child(point)
        .child(hold(app, plan, band, width, gain))
}

/// Where the hand takes hold of a band: anywhere in its column. It is what the keyboard and a
/// screen reader know the band by, too.
fn hold(app: &Tint, plan: Plan, band: usize, width: f32, gain: f32) -> El {
    let s = app.scale();
    let above = s.px(REACH);
    let grip = s.px(POINT.0) / 2.0 + s.px(4.0);
    let put = move |app: &mut Tint, gain: f32| change(app, |equalizer| equalizer.tone.set(band, gain));
    let pull = move |app: &mut Tint, drag: &mut Drag, tx: &mut Tx| {
        let State { settings, preferences, .. } = &mut **app;
        let (equalizer, page) = (&mut settings.equalizer, &mut preferences.equalizer);
        let at = drag.y - above + plan.top;
        let now = equalizer.tone.gains[band];
        match drag.phase {
            // The second press of two puts it back in the middle, and is done.
            Phase::Down if drag.clicks > 1 => equalizer.tone.set(band, 0.0),
            Phase::Down => {
                page.take(equalizer);
                // Taken by the point it doesn't move until the hand does. Beside it, it comes there.
                let off = plan.down(now, MOST) - at;
                drag.data = if off.abs() <= grip { off } else { 0.0 };
            }
            Phase::Move | Phase::Up => {}
        }
        if drag.clicks < 2 && !drag.cancelled() {
            let gain = (plan.middle() - at - drag.data) / (plan.tall() / 2.0) * MOST;
            equalizer.tone.set(band, gain);
        }
        if drag.phase == Phase::Up {
            page.let_go(equalizer, drag.cancelled());
        } else if drag.phase == Phase::Move && equalizer.tone.gains[band] == now {
            tx.live_only();
        }
    };
    el().key(format!("band-{band}"))
        .absolute(0.0, plan.top - above)
        .size(width, plan.tall() + above * 2.0)
        .radius(s.px(10.0))
        .role("slider")
        .label(format!("{} {}", Tone::BANDS[band], t("Hz")))
        .a11y_value(decibels(gain))
        .range_value(f64::from(gain), f64::from(-MOST), f64::from(MOST))
        .range_step(f64::from(Tone::STEP))
        .focusable(true)
        .cursor(Cursor::Grab)
        .on_drag(pull)
        .on_secondary_press(move |app: &mut Tint, _, _: &mut Tx| put(app, 0.0))
        .on_step(move |app: &mut Tint, steps: i32, _: &mut Tx| {
            let now = app.settings.equalizer.tone.gains[band];
            put(app, now + steps as f32 * Tone::STEP);
        })
        .on_step_limit(move |app: &mut Tint, top: bool, _: &mut Tx| put(app, if top { MOST } else { -MOST }))
        .on_set_value(move |app: &mut Tint, gain: f64, _: &mut Tx| put(app, gain as f32))
        .on_key(move |app: &mut Tint, event: &KeyEvent, _: &mut Tx| {
            let flat = matches!(event.key, Key::Delete | Key::Backspace);
            if flat {
                put(app, 0.0);
            }
            flat
        })
}

// MARK: The song behind it

/// What an effect takes from a frequency, in decibels: near enough for a picture of the sound.
fn takes(effect: Effect, hertz: f32) -> f32 {
    let above = |corner: f32, steep: i32| -10.0 * (1.0 + (hertz / corner).powi(steep)).log10();
    let below = |corner: f32| -10.0 * (1.0 + (corner / hertz).powi(4)).log10();
    match effect {
        Effect::Underwater | Effect::UnderwaterWave => above(560.0, 8),
        Effect::Telephone => above(3200.0, 4) + below(320.0),
        Effect::LoFi => above(3400.0, 4),
        Effect::None | Effect::Echo | Effect::Chorus | Effect::Reverb => 0.0,
    }
}

/// The song's spectrum as it leaves Tint, as many bars to each of the `columns`. Tint hears the
/// player before the equalizer does, so what that does is added. Switched off it leaves its place, by which
/// the figures after it are known.
fn sound(app: &Tint, plan: Plan, columns: usize, level: f32, hertz: impl Fn(f32) -> f32) -> El {
    let equalizer = &app.settings.equalizer;
    // With motion off nothing is heard either, and it would stand still as it last was.
    if !equalizer.spectrum || app.still.get() {
        return el();
    }
    let shaped = equalizer.on && app.engine.shaping == Shaping::On;
    let sweep = equalizer.tone.sweep(RATE);
    let count = ((plan.wide() / 8.0) as usize).clamp(36, 132) / columns * columns;
    let bar = |at: usize| {
        let along = (at as f32 + 0.5) / count as f32;
        let hertz = hertz(along);
        let gain = if shaped { sweep(hertz) + level + takes(equalizer.effect, hertz) } else { 0.0 };
        (hertz, gain / RANGE, hue(along).alpha(0.23))
    };
    let bars: Vec<(f32, f32, Color)> = (0..count).map(bar).collect();
    let foot = Color::srgb(LILAC).alpha(0.025);
    let canvas = app.meter.canvas(move |[width, height], now, mut shape| {
        let step = width / bars.len() as f32;
        for (at, (hertz, gain, ink)) in bars.iter().enumerate() {
            let heard = now.loudness(*hertz);
            // Silence stays silence, whatever is put on it.
            let loud = (heard + gain * (heard * 8.0).min(1.0)).min(1.0);
            if loud > 0.015 {
                let (tall, wide) = (height * loud, step * 0.72);
                let bar = [(at as f32 + 0.14) * step, height - tall, wide, tall];
                shape = shape.rounded_rect_gradient(bar, wide.min(tall) / 2.0, ShapeGradient::vertical(*ink, foot));
            }
        }
        shape
    });
    canvas.key("equalizer-spectrum-bars").absolute(plan.left, plan.top).size(plan.wide(), plan.tall())
}

// MARK: The line as it comes out

/// What reads the line under the pointer, and is moved without a view build.
#[derive(Clone)]
pub(super) struct Gauge {
    said: LiveText,
    /// 1 while the pointer is over the line, and the other way round.
    on: Live<f32>,
    off: Live<f32>,
    across: Live<[f32; 2]>,
    at: Live<[f32; 2]>,
}

impl Default for Gauge {
    fn default() -> Gauge {
        Gauge { said: LiveText::new(""), on: Live::new(0.0), off: Live::new(1.0), across: Live::new([0.0; 2]), at: Live::new([0.0; 2]) }
    }
}

impl Gauge {
    pub(super) fn show(&self, on: bool) {
        self.on.set(f32::from(u8::from(on)));
        self.off.set(f32::from(u8::from(!on)));
    }
}

/// Pieces the line as it comes out is drawn in, from 20 Hz to 20 kHz.
const PIECES: usize = 256;

fn response(app: &Tint, plan: Plan, level: f32) -> El {
    let s = app.scale();
    let sweep = app.settings.equalizer.tone.sweep(RATE);
    let hertz = |along: f32| 20.0 * 1000f32.powf(along);
    let gains: Rc<[f32]> = (0..=PIECES).map(|piece| sweep(hertz(piece as f32 / PIECES as f32)) + level).collect();
    // As far as it has to go for all of the line, in steps of what a band can do.
    let most = (gains.iter().fold(MOST, |most, gain| most.max(gain.abs())) / MOST).ceil() * MOST;
    let line: Vec<[f32; 2]> = gains
        .iter()
        .enumerate()
        .map(|(piece, gain)| [plan.left + piece as f32 / PIECES as f32 * plan.wide(), plan.down(*gain, most)])
        .collect();
    let mut view = el().key("equalizer-response");
    view = view.child(sound(app, plan, 1, level, hertz)).children(grid(s, plan, most, 0.08));
    for tone in [20.0, 50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10_000.0, 20_000.0] {
        let x = plan.left + (tone / 20f32).log10() / 3.0 * plan.wide();
        let room = s.px(40.0);
        let line = el().absolute(x - 0.5, plan.top).size(1.0, plan.tall()).fill(WHITE.alpha(0.06));
        // The last one's name would go over the edge, and the first one's up to what they are counted in.
        let left = x.clamp(plan.left + s.px(7.0), plan.right - s.px(6.0)) - room / 2.0;
        let name = s.digits(short(tone), 10.5, 500.0, SECONDARY);
        view = view.child(line).child(mark(name, left, plan.bottom + s.px(16.0), room, s.px(18.0)));
    }
    let gauge = &app.preferences.equalizer.gauge;
    let (follow, leave) = (gauge.clone(), gauge.clone());
    let dot = s.px(11.0);
    let words = |words: El| {
        words.absolute(plan.left, s.px(7.0)).size(plan.wide(), s.px(20.0)).align(Align::Center).align_y(Align::Center)
    };
    let hint = words(s.label(t("Hover to inspect gain"), 12.0, 500.0, SECONDARY)).live_opacity(&gauge.off);
    let said = words(s.digits(gauge.said.get().to_string(), 12.5, 600.0, 1.0));
    let said = said.key("equalizer-said").live_text(&gauge.said).live_opacity(&gauge.on).a11y_hidden();
    let hair = el().absolute(-0.5, 0.0).size(1.0, plan.tall()).fill(WHITE.alpha(0.36));
    let point = el().absolute(-dot / 2.0, -dot / 2.0).size(dot, dot).radius(dot / 2.0).fill(WHITE);
    let over = el()
        .key("equalizer-gauge")
        .absolute(plan.left, plan.top)
        .size(plan.wide(), plan.tall())
        .on_pointer_move_local(move |_: &mut Tint, at: PointerEvent, tx: &mut Tx| {
            let along = (at.x / plan.wide()).clamp(0.0, 1.0);
            let gain = gains[(along * PIECES as f32).round() as usize];
            let x = along * plan.wide();
            follow.across.set([x, 0.0]);
            follow.at.set([x, plan.down(gain, most) - plan.top]);
            follow.said.set(format!("{} \u{b7} {}", spelled(hertz(along)), exactly(gain)));
            follow.show(true);
            tx.live_only();
        })
        .on_hover_change(move |_: &mut Tint, inside: bool, tx: &mut Tx| {
            if !inside {
                leave.show(false);
            }
            tx.live_only();
        })
        .child(hair.live_offset(&gauge.across).live_opacity(&gauge.on))
        .child(point.live_offset(&gauge.at).live_opacity(&gauge.on));
    let drawn = canvas_with(move |_, _| glowing(Shape::new(), &line)).key("equalizer-line-out");
    view.child(drawn.absolute(0.0, 0.0).size(plan.width, plan.height).a11y_hidden()).child(hint).child(said).child(over)
}

fn spelled(hertz: f32) -> String {
    // As it is rounded: there is no thousand hertz beside a kilohertz.
    if hertz < 999.5 {
        return format!("{hertz:.0} {}", t("Hz"));
    }
    format!("{} {}", decimal(format!("{:.1}", hertz / 1000.0)), t("kHz"))
}

/// A gain to a tenth, which is as well as anybody can hear.
fn exactly(gain: f32) -> String {
    format!("{} {}", signed((gain * 10.0).round() / 10.0), t("dB"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// It goes through every point, and between two of them never over the higher or under the lower:
    /// a line that swung past them would show a gain nobody set.
    #[test]
    fn the_line_goes_through_the_points_and_no_further() {
        let heights: [[f32; 6]; 4] = [[0.0; 6], [60.0, -60.0, 60.0, -60.0, 60.0, -60.0], [0.0, 0.0, 55.0, 55.0, 5.5, 60.0], [-60.0, -30.0, 0.0, 5.5, 11.0, 60.0]];
        for heights in heights {
            let points: Vec<[f32; 2]> = heights.iter().enumerate().map(|(at, y)| [at as f32 * 90.0, *y]).collect();
            let line = through(&points);
            for pair in points.windows(2) {
                let ([from, a], [to, b]) = (pair[0], pair[1]);
                assert!(line.contains(&pair[0]) && line.iter().any(|[x, y]| (x - to).abs() < 0.01 && (y - b).abs() < 0.01), "{heights:?}");
                let piece = line.iter().filter(|[x, _]| *x >= from && *x <= to);
                for [x, y] in piece {
                    assert!(*y >= a.min(b) - 0.01 && *y <= a.max(b) + 0.01, "{heights:?}: {y} at {x}");
                }
            }
            assert!(line.windows(2).all(|pair| pair[1][0] > pair[0][0]), "it never turns back");
            // It is drawn in pieces that begin where the last one ended, and leave no point beside.
            let mut rest = &line[..];
            while rest.len() > 1 {
                let far = level(rest).unwrap_or_else(|| straight(rest));
                let ([ax, ay], [bx, by]) = (rest[0], rest[far]);
                let off = |[x, y]: &[f32; 2]| (ay + (by - ay) * (x - ax) / (bx - ax) - y).abs();
                assert!(rest[..=far].iter().all(|point| off(point) < 0.07), "{heights:?} from {ax} to {bx}");
                assert!(ay == by || bx - ax < 24.0, "{heights:?}: one colour from {ax} to {bx}");
                rest = &rest[far..];
            }
            // Its light is as wide as was asked for everywhere it is level or nearly so.
            let outline = ribbon(&line, 3.0);
            assert_eq!(outline.len(), line.len() * 2);
            let wide = outline.iter().zip(outline.iter().rev()).take(line.len());
            wide.for_each(|(a, b)| assert!((2.99..=4.3).contains(&(a[0] - b[0]).hypot(a[1] - b[1])), "{heights:?}: {a:?} {b:?}"));
        }
    }

    #[test]
    fn the_song_stands_behind_the_bands_it_is_in() {
        let bands = Tone::default().bands();
        for (at, band) in bands.iter().enumerate() {
            assert!((between(bands, at as f32) / Tone::BANDS[*band] - 1.0).abs() < 0.001);
        }
        // Half a band beside the first and the last it is still something that can be heard.
        assert!((25.0..60.0).contains(&between(bands, -0.5)) && (15_000.0..=22_000.0).contains(&between(bands, bands.len() as f32 - 0.5)));
        assert!(between(bands, 2.3) < between(bands, 2.4));
    }

    #[test]
    fn an_effect_takes_from_the_picture_what_it_takes_from_the_sound() {
        for effect in [Effect::None, Effect::Echo, Effect::Chorus, Effect::Reverb] {
            assert!([30.0, 1000.0, 15_000.0].iter().all(|hertz| takes(effect, *hertz) == 0.0));
        }
        assert!(takes(Effect::Underwater, 100.0) > -0.1 && takes(Effect::Underwater, 2400.0) < -40.0);
        let phone = [60.0, 1000.0, 15_000.0].map(|hertz| takes(Effect::Telephone, hertz));
        assert!(phone[0] < -20.0 && phone[1] > -1.0 && phone[2] < -20.0, "{phone:?}");
    }

    #[test]
    fn a_frequency_is_written_as_short_as_there_is_room() {
        assert_eq!([30.0, 1000.0, 2400.0, 15_000.0].map(short), ["30", "1k", "2.4k", "15k"]);
        assert_eq!([20.0, 999.4, 999.96, 1040.0, 20_000.0].map(spelled), ["20 Hz", "999 Hz", "1.0 kHz", "1.0 kHz", "20.0 kHz"]);
        assert_eq!([0.04, -1.96].map(exactly), ["0 dB", "\u{2212}2 dB"]);
    }
}
