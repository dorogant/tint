//! Prism: slats of slanted glass with a lamp behind them, and light on them from above. They lean
//! across the whole window, and either light is a pale crest on each, bent at the seams, with the
//! cover's colour behind it. After the pictures Raycast drew for the end of 2026, but this one is
//! played.
//!
//! The slats slide along themselves while the lamp stands: one goes up, the next down, each at a
//! speed of its own, so its light passes from slat to slat. Every slat has a part of the sound for
//! itself, the lowest at the lower left and the highest at the upper right: as that gets louder the
//! slat slides faster, is pushed on its way, and turns up into the light from above, which then runs
//! far down it. A kick is a knock on the middle slat that runs outwards from one to the next. A snare
//! lets a glint run down the seams, a hat stirs the grain. The bass is the lamp's breath, the melody
//! lifts it, and chords bend its ring. How strongly the glass bends goes with how full the song is: in
//! a quiet passage it is nearly clear. When a section begins the slats slide into line and the glass
//! opens, so the lamp is whole for a moment and the light from above a straight line, and they part
//! again. A phrase that comes back finds the lamp where it was, in its colours.

use super::gpu::{self, Canvas, Card, Gone, Pass, Reads};
use super::rough::{Rough, Sheet};
use crate::app::Tint;
use rune::compose::Frame;
use rune_gpu as g;
use std::f64::consts::TAU;
use std::thread;
use tint_song::{BANDS, BackgroundAnimator, BackgroundConfiguration, BeatDetector, Change, Pulse, SpectrumFrame, Spring};

const SHADER: &str = include_str!("prism.wgsl");

/// How many slats the shader has numbers for. The one in the window's middle is `MIDDLE`.
const SLATS: usize = 16;
const MIDDLE: f32 = 8.0;
/// A slat's width in the window's heights: seven or eight of them in a window of common shape.
const WIDTH: f32 = 0.22;
/// Slats on each side of the middle one that the sound is shared out over. In a wider window the outermost repeat.
const PLAYED: f32 = 4.0;
/// Bands on each side of a slat's own that it hears as well.
const HEARD: usize = 3;
/// How far along a slat the lamp comes again, in the window's heights, so that a slat can slide for
/// ever. Longer than the lamp is wide, or it would be cut off, and short enough that a slat is never
/// empty from one end of the window to the other.
const AGAIN: f32 = 1.3;
/// How much further across the lamp a slat looks than the one before it while the glass bends, in
/// slats. At 1 the lamp reached four of the eight, and half the window had nothing to slide.
const CLOSER: f32 = 0.62;
/// Seconds a knock takes from one slat to the next.
const STEP: f32 = 0.038;
/// How strongly the glass bends when a song is full. At its seams a slat shows what lies a quarter of the
/// window's height further along it, and nearly all of it on one that is turned up.
const BEND: f32 = 0.0062;
/// Seconds the glass stays open as a section begins, and the least from one opening to the next.
const OPEN: f32 = 1.1;
const APART: f32 = 14.0;
/// How soon the lamp's light falls off around it: a third is left at one over the root of this, in the
/// window's heights. The rest of the window is for the light from above. A cover hides the middle of the
/// lamp, so behind one it reaches further.
const FALL: f32 = 3.0;
const FALL_BEHIND: f32 = 2.0;
/// How far along a slat, from where the window's upper edge crosses its middle, the light from above begins,
/// and how far that wanders by itself, in the window's heights. At the very edge there was no crest to see.
const TOP: f32 = 0.10;
const SWAY: f32 = 0.09;
/// How much of a crest is white, and the rest its colour: between two thirds and four fifths of Raycast's are.
const PALE: f32 = 0.78;
/// How much of its light a colour shows, with the largest of its three channels at 1. A colour as bright to
/// the eye as this or less shows all of it: a yellow one was three times as bright as a red one, and white
/// words were lost on it. What has no colour shows `GRAPHITE`, for a grey cover's light is white: it is black
/// satin with that, and was a wall of milk without.
const BRIGHT: f32 = 0.45;
const GRAPHITE: f32 = 0.27;
/// How far a grain of the glass throws light along a slat, in the window's heights, and across it, in halves
/// of a slat; and how much lighter or darker than its place it may be. Thrown 0.09 far and 0.35 lighter or
/// darker, as it was at first, it hid the crests.
const GRAIN: f32 = 0.055;
const ACROSS: f32 = 0.45;
const LIGHT: f32 = 0.2;

/// `Prism` in prism.wgsl, float for float.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct Uniforms {
    colors: [[f32; 4]; 4],
    size: [f32; 4],
    lamp: [f32; 4],
    ring: [f32; 4],
    front: [f32; 4],
    glass: [f32; 4],
    turn: [f32; 4],
    glints: [f32; 4],
    slats: [[f32; 4]; SLATS],
}

#[derive(Clone, Copy, Debug)]
struct Slat {
    /// How far what it shows has moved along it; up is less than nothing.
    moved: Spring,
    /// How far the slat itself has slid, in the same direction. After `AGAIN` it shows the same again.
    slid: f32,
    /// How loud its part of the sound is, as the last frame had it and eased.
    heard: f32,
    level: f32,
    /// How far it is turned up into the light from above, 0 to 1.
    tilt: Spring,
}

/// The glass between frames, apart from the GPU.
#[derive(Clone, Debug)]
pub(crate) struct Glass {
    slats: [Slat; SLATS],
    /// Runs with the song's loudness. In 32 bits it would go in steps after some hours.
    clock: f64,
    pace: f32,
    /// How much the glass bends, 0 to 1.
    bend: Spring,
    /// Seconds since it last opened for a section.
    opened: f32,
    breath: Spring,
    light: f32,
    contour: f32,
    harmony: f32,
    wide: f32,
    hat: f32,
    /// Seconds since each of the last knocks, and how hard they were.
    knocks: [(f32, f32); 3],
    /// How far along the seams a glint is, and how strong.
    glint: (f32, f32),
    /// Where the playing cover lies, right and down from the window's middle in its heights, and how
    /// much of the way the lamp has gone to stand behind it.
    cover: [f32; 2],
    near: f32,
}

/// A number from 0 to 1 that depends on nothing but `n`.
fn chance(n: usize) -> f32 {
    ((n as f32 * 0.618_034 + 0.31) * 7.0).fract()
}

/// Where a slat's ribbon lies while nothing moves it: no two neighbours alike, or there is no glass to see.
fn resting(slat: usize) -> f32 {
    0.13 * (chance(slat) - 0.5)
}

/// How far a slat is turned up while its part of the sound is `level` loud, after `react`. Two or three of
/// those in sight are by themselves, and no two neighbours alike: all alike they were a blind, with one
/// line of light across the window.
fn tilted(slat: usize, level: f32, react: f32) -> f32 {
    let own = chance(5 * slat + 2);
    (0.06 + 0.72 * own * own + 0.7 * react * (level - 0.35)).clamp(0.0, 1.0)
}

/// The way a slat slides and the sound pushes it: down (1) or up (-1), and its neighbours the other.
fn way(slat: usize) -> f32 {
    if slat.is_multiple_of(2) { 1.0 } else { -1.0 }
}

/// How fast it slides while a song is full, in the window's heights a second. No two neighbours alike.
fn pace(slat: usize) -> f32 {
    0.028 + 0.085 * chance(slat + 5)
}

impl Default for Glass {
    /// As a window that opens with nothing playing shows it.
    fn default() -> Glass {
        let still = |position| Spring { position, velocity: 0.0 };
        let slat = |index| Slat { moved: still(resting(index)), slid: 0.0, heard: 0.35, level: 0.35, tilt: still(tilted(index, 0.35, 1.0)) };
        Glass {
            slats: std::array::from_fn(slat),
            clock: 0.0,
            pace: 0.0,
            bend: still(0.9),
            opened: APART,
            breath: Spring::default(),
            light: 0.78,
            contour: 0.0,
            harmony: 0.0,
            wide: 0.0,
            hat: 0.0,
            knocks: [(f32::INFINITY, 0.0); 3],
            glint: (0.0, 0.0),
            cover: [0.0; 2],
            near: 0.0,
        }
    }
}

fn smooth(from: f32, to: f32, x: f32) -> f32 {
    let x = ((x - from) / (to - from)).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// How much of its light a colour may show, whose largest channel is 1.
fn exposure([r, g, b]: [f32; 3]) -> f32 {
    let bright = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let coloured = smooth(0.08, 0.45, r.max(g).max(b) - r.min(g).min(b));
    GRAPHITE + (BRIGHT / bright.max(BRIGHT) - GRAPHITE) * coloured
}

/// A place in the window's own directions, right and down, as across the slats and along them.
fn turned([x, y]: [f32; 2]) -> [f32; 2] {
    [(x - y) * std::f32::consts::FRAC_1_SQRT_2, (x + y) * std::f32::consts::FRAC_1_SQRT_2]
}

impl Glass {
    /// The seconds in which the lamp goes two thirds of the way to the cover, or back from it.
    const LAG: f32 = 0.45;

    /// Sends the lamp behind the playing cover, which lies `at` these shares of a window `aspect` as
    /// wide as it is high, or back to its own place. True while it is on its way.
    pub fn gather(&mut self, at: Option<[f32; 2]>, aspect: f32, still: bool, dt: f32) -> bool {
        let wanted = f32::from(u8::from(at.is_some()));
        let share = if still { 1.0 } else { 1.0 - (-dt / Self::LAG).exp() };
        let mut behind = 0.0f32;
        if let Some([x, y]) = at {
            let to = [(x - 0.5) * aspect, y - 0.5];
            // From nowhere it goes straight there: only a cover that moves is followed.
            let step = if self.near < 0.01 { 1.0 } else { share };
            self.cover = [0, 1].map(|i| self.cover[i] + (to[i] - self.cover[i]) * step);
            behind = (to[0] - self.cover[0]).abs().max((to[1] - self.cover[1]).abs());
        }
        let left = (self.near - wanted) * (1.0 - share);
        self.near = if left.abs() < 0.004 { wanted } else { wanted + left };
        self.near != wanted || behind > 0.002
    }

    pub fn gathered(&self) -> [f32; 3] {
        [self.cover[0], self.cover[1], self.near]
    }

    /// The slat a knock comes from: the one the cover lies behind, or the window's middle one.
    fn struck(&self) -> f32 {
        MIDDLE + (turned(self.cover)[0] / WIDTH * self.near).round()
    }

    /// One analysis frame, with the beat found in it.
    pub fn receive(&mut self, frame: &SpectrumFrame, pulse: &Pulse, tuning: &BackgroundConfiguration) {
        let layers = [pulse.bass, pulse.low_mid, pulse.mid, pulse.high];
        for (index, slat) in self.slats.iter_mut().enumerate() {
            let place = ((index as f32 - MIDDLE) / PLAYED).clamp(-1.0, 1.0) * 0.5 + 0.5;
            let own = (place * (BANDS - 1) as f32) as usize;
            let near = &frame.levels[own.saturating_sub(HEARD)..(own + HEARD + 1).min(BANDS)];
            let own = near.iter().sum::<f32>() / near.len() as f32;
            // The layer it belongs to as well: a song nobody hears has nothing else to tell.
            let at = place * (layers.len() - 1) as f32;
            let low = (at as usize).min(layers.len() - 2);
            let shared = layers[low] + (layers[low + 1] - layers[low]) * (at - low as f32);
            slat.heard = own.max(0.8 * shared).clamp(0.0, 1.0);
        }
        // A knock needs room before the next, or a roll is one long shake.
        if pulse.kick > 0.12 && tuning.punch > 0.0 && self.knocks[0].0 > 0.11 {
            self.knocks = [(0.0, (0.35 + 0.65 * pulse.kick) * tuning.punch), self.knocks[0], self.knocks[1]];
        }
        if pulse.snare > 0.2 && self.glint.1 < 0.25 {
            self.glint = (-1.2, (0.35 + 0.65 * pulse.snare) * tuning.reactivity.min(1.2));
        }
        self.hat = self.hat.max(pulse.hat * tuning.reactivity.min(1.2));
        if matches!(pulse.change, Change::Drop | Change::Instrumentation) && self.opened > APART {
            self.opened = 0.0;
        }
    }

    /// On by `dt`, with `momentum` of its pace left after a pause.
    pub fn step(&mut self, dt: f32, pulse: &Pulse, tuning: &BackgroundConfiguration, momentum: f32) {
        let dt = dt.clamp(0.0, 0.1);
        let react = tuning.reactivity;
        self.pace += (pulse.energy - self.pace) * BeatDetector::rate(dt * momentum, 1.2);
        let on = dt * tuning.speed * momentum * (0.45 + 0.55 * self.pace.min(1.0));
        self.clock += f64::from(on);
        self.opened += dt;

        let struck = self.struck();
        // They come into line gently at first, or a section would begin with a jerk.
        let together = if self.opened < OPEN { 6.0 * smooth(0.0, 0.35, self.opened) } else { 0.0 };
        for (index, slat) in self.slats.iter_mut().enumerate() {
            let rate = BeatDetector::rate(dt * momentum, if slat.heard > slat.level { 0.07 } else { 0.32 });
            slat.level += (slat.heard - slat.level) * rate;
            let due = (index as f32 - struck).abs() * STEP;
            for (age, strength) in self.knocks {
                if age <= due && age + dt > due {
                    slat.moved.velocity += 0.95 * strength * momentum * way(index);
                }
            }
            slat.moved.step(resting(index) + 0.24 * react * (slat.level - 0.35) * way(index), 1.7, 0.62, dt, 4.0);
            // Slower than a beat: it turns with the song, and not with each hit of it.
            slat.tilt.step(tilted(index, slat.level, react), 0.55, 0.8, dt, f32::INFINITY);
            slat.slid += way(index) * pace(index) * on * (0.7 + 0.8 * slat.level);
            slat.slid -= AGAIN * (slat.slid / AGAIN).round();
            slat.slid *= (-dt * together).exp();
        }
        self.knocks.iter_mut().for_each(|(age, _)| *age += dt);

        let full = 0.26 + 0.74 * smooth(0.04, 0.5, self.pace * react.max(0.4));
        let bend = if self.opened < OPEN { 0.04 } else { full };
        self.bend.step(bend, 0.42, 1.0, dt, f32::INFINITY);
        self.breath.step((react * pulse.bass).min(1.2), 1.4, 1.0, dt, f32::INFINITY);
        let ease = |now: &mut f32, to: f32, seconds: f32| *now += (to - *now) * BeatDetector::rate(dt * momentum, seconds);
        ease(&mut self.contour, pulse.contour * react.min(1.2), 0.5);
        ease(&mut self.harmony, pulse.harmony * react.min(1.2), 0.8);
        ease(&mut self.wide, pulse.width, 1.0);
        // Slower than a beat both ways: the lamp follows the song, and not each hit of it.
        let lit = 0.66 + react * (0.26 * pulse.energy + 0.12 * pulse.lead);
        let slowly = if lit > self.light { 0.3 } else { 0.8 };
        ease(&mut self.light, lit, slowly);
        self.hat *= (-dt / 0.12).exp();
        self.glint.0 += 2.7 * dt;
        self.glint.1 *= (-dt / 0.42).exp();
    }

    /// How rough the glass is over a picture `aspect` as wide as it is high, in a window with `scale` pixels
    /// to a point, with `share` of what it has.
    pub fn rough(&self, aspect: f32, scale: f32, share: f32) -> Rough {
        let aspect = aspect.max(0.1);
        let far = GRAIN * share * (1.0 + 0.7 * self.hat) * std::f32::consts::FRAC_1_SQRT_2;
        let slats = std::f32::consts::FRAC_1_SQRT_2 / WIDTH;
        Rough {
            along: [far / aspect, far],
            across: ACROSS * share,
            slats: [slats * aspect, -slats, 0.5 - 0.5 * (slats * aspect - slats)],
            large: (0.2 + 0.25 * (scale - 1.0)).clamp(0.2, 0.6),
            light: LIGHT * share,
        }
    }

    fn uniforms(&self, animator: &BackgroundAnimator, size: [u32; 2]) -> Uniforms {
        let (width, height) = (size[0].max(1) as f32, size[1].max(1) as f32);
        let aspect = width / height;
        let tuning = animator.configuration();
        let wave = |pace: f64, from: f64| ((self.clock * pace + from).rem_euclid(TAU) as f32).sin_cos();
        let [x, y, known, chorus] = animator.motif();
        let reach = aspect.min(1.8);

        // The lamp wanders by itself, stands where the phrase has it, and is lifted by the melody.
        let own = [0.09 * reach * wave(0.23, 0.0).0, 0.07 * wave(0.31, 1.0).0];
        let place = [own[0] * (1.0 - known) + 0.24 * reach * x, own[1] * (1.0 - known) + 0.15 * y - 0.1 * self.contour];
        // Behind the cover it keeps a third of that.
        let place = [0, 1].map(|i| place[i] * (1.0 - 0.65 * self.near) + self.cover[i] * self.near);
        let [across, along] = turned(place);
        // Behind a cover it is wider, or its crest lay under the cover's own edge.
        let radius = 0.34 + 0.05 * self.near + 0.045 * self.breath.position + 0.03 * chorus;
        let ([a, b], [c, d]) = (wave(0.5, 0.4).into(), wave(-0.37, 2.0).into());
        let (three, two): (f32, f32) = (0.035 + 0.05 * self.harmony, 0.06 + 0.05 * self.breath.position.abs());

        // The colours go round it slowly, and stand as the phrase has them while one plays.
        let (sine, cosine) = wave(0.06, 0.9);
        let round = [cosine * (1.0 - known) + x, sine * (1.0 - known) + y];
        let long = round[0].hypot(round[1]).max(0.01);

        let bend = self.bend.position.clamp(0.0, 1.0);
        // In a wider window than most the lamp reaches further, or a third of it has nothing to show,
        // and in a narrower one its light falls off sooner, for there it fills the window. So does the
        // light from above, which is why all of it is less there.
        let narrow = 1.6 / aspect;
        let closer = 1.0 + (CLOSER * narrow.clamp(0.5, 1.0) - 1.0) * bend;
        let fall = narrow.clamp(0.5, 1.6) * (FALL + (FALL_BEHIND - FALL) * self.near);
        let room = (0.6 + 0.25 * aspect).clamp(0.72, 1.0);
        let glow = 0.8 + 0.2 * tuning.glow;
        let colors = animator.colors();
        Uniforms {
            colors: std::array::from_fn(|i| {
                let color = animator.theme_tint(colors[i]);
                let most = color.into_iter().fold(0.1, f32::max);
                // As light that has come through coloured glass. The palette is lifted to be seen on black, and
                // by itself was greyer than Raycast's.
                let [r, g, b] = color.map(|channel| (channel / most).max(0.0)).map(|channel| channel * (0.5 + 0.5 * channel));
                [r, g, b, room * exposure([r, g, b])]
            }),
            size: [aspect, 1.0 / height, WIDTH, 1.0 - bend],
            // The light from above goes with the song too, but less: it is what is left in a quiet passage.
            lamp: [across, along, radius, glow * (0.55 + 0.5 * self.light)],
            ring: [three * b, three * a, two * d, two * c],
            front: [0.010 + 0.012 * tuning.blur, 0.070 + 0.035 * tuning.blur, PALE * tuning.glow.min(1.0), 0.10 * tuning.glow],
            glass: [BEND * bend, 0.42 + 0.08 * self.wide, (1.15 + 0.25 * self.near) * glow * self.light, 0.0],
            turn: [round[0] / long, round[1] / long, 0.0, 0.0],
            glints: [self.glint.0, self.glint.1, AGAIN, fall],
            slats: std::array::from_fn(|index| {
                let slat = &self.slats[index];
                let middle = (index as f32 - MIDDLE) * WIDTH;
                let looks = across + (middle - across) * closer;
                // Along a slat the window's upper edge is as much further down as the slat lies further across.
                let top = middle - std::f32::consts::FRAC_1_SQRT_2 + TOP;
                let own = SWAY * wave(0.35, 2.4 * f64::from(index as f32 - MIDDLE)).0 + slat.moved.position;
                [slat.moved.position + slat.slid, top + own * bend, looks, slat.tilt.position]
            }),
        }
    }
}

/// The shader that draws it, and the rough glass that its picture is seen through.
pub(crate) struct Renderer {
    pass: Pass,
    numbers: g::Buffer,
    group: g::BindGroup,
    pub(super) sheet: Sheet,
}

impl Renderer {
    /// Nothing if `gone` says that nobody waits for it.
    pub fn new(card: &Card, gone: Gone<'_>) -> Option<Renderer> {
        let (device, cache) = (&card.device, card.cache.as_ref());
        let module = gpu::module(device, "prism", &format!("{}\n{SHADER}", tint_song::shader::PRELUDE));
        let numbers = gpu::uniforms(device, "prism", size_of::<Uniforms>() as u64);
        if gone() {
            return None;
        }
        let glazed = || {
            let mut sheet = Sheet::new(device);
            sheet.ready(device, card.fit.formats, cache);
            Some(sheet)
        };
        // At once, for what `gpu::at_once` says.
        let (pass, sheet) = thread::scope(|threads| {
            let sheet = threads.spawn(|| gpu::sound(device, "rough glass", glazed));
            let pass = Pass::new(device, cache, "prism", &module, "prism_fragment", gpu::PICTURE, Reads::Nothing);
            (pass, sheet.join().expect("a shader"))
        });
        let group = pass.group(device, &numbers, None);
        Some(Renderer { pass, numbers, group, sheet: sheet? })
    }

    pub fn draw(&self, f: &mut Frame<'_, Tint>, glass: &Glass, animator: &BackgroundAnimator, picture: &Canvas) {
        f.write_buffer(&self.numbers, 0, bytemuck::bytes_of(&glass.uniforms(animator, picture.size)));
        self.pass.draw(f.encoder, &picture.view, &self.group);
    }
}

#[cfg(test)]
mod tests {
    use super::super::rough::seen_through;
    use super::*;

    const FRAME: f32 = 1.0 / 60.0;

    fn run(glass: &mut Glass, seconds: f32, pulse: &Pulse) {
        for _ in 0..(seconds / FRAME) as usize {
            glass.step(FRAME, pulse, &BackgroundConfiguration::default(), 1.0);
        }
    }

    #[test]
    fn the_numbers_are_laid_out_as_the_shader_reads_them() {
        let fields = SHADER.split("struct Prism {").nth(1).and_then(|rest| rest.split('}').next()).expect("the struct");
        let bytes = |kind: &str| match kind.trim_end_matches(',').strip_prefix("array<vec4<f32>, ") {
            Some(count) => 16 * count.trim_end_matches('>').parse::<usize>().expect("how many"),
            None => 16,
        };
        assert_eq!(fields.lines().filter_map(|line| line.split_once(": ")).map(|(_, kind)| bytes(kind)).sum::<usize>(), size_of::<Uniforms>());
        assert!(SHADER.contains("i32(number) + 8, 0, 15"), "the shader's middle slat isn't {MIDDLE} of {SLATS}");
    }

    #[test]
    fn a_knock_runs_outwards_from_the_slat_the_cover_lies_behind() {
        for (cover, struck) in [(None, 8), (Some([0.28, 0.5]), 7), (Some([0.75, 0.3]), 10)] {
            let mut glass = Glass::default();
            glass.gather(cover, 1.6, true, FRAME);
            run(&mut glass, 4.0, &Pulse::default());
            let kick = Pulse { kick: 1.0, ..Pulse::default() };
            glass.receive(&SpectrumFrame::QUIET, &kick, &BackgroundConfiguration::default());
            // The frame in which each slat is hit.
            let mut hit = [None; SLATS];
            for frame in 0..40 {
                let before = glass.slats.map(|slat| slat.moved.velocity);
                glass.step(FRAME, &Pulse::default(), &BackgroundConfiguration::default(), 1.0);
                for (slat, hit) in hit.iter_mut().enumerate() {
                    if hit.is_none() && (glass.slats[slat].moved.velocity - before[slat]) * way(slat) > 0.4 {
                        *hit = Some(frame);
                    }
                }
            }
            let hit = hit.map(|frame| frame.expect("every slat is hit"));
            assert_eq!(hit.iter().position(|frame| *frame == 0), Some(struck), "{hit:?}");
            assert!(hit[..=struck].is_sorted_by(|a, b| a > b) && hit[struck..].is_sorted_by(|a, b| a < b), "{hit:?}");
        }
    }

    /// How far each slat slides in a second with `momentum` of its pace: down is more than nothing.
    fn slides(glass: &mut Glass, pulse: &Pulse, momentum: f32) -> [f32; SLATS] {
        let before = glass.slats.map(|slat| slat.slid);
        for _ in 0..60 {
            glass.step(FRAME, pulse, &BackgroundConfiguration::default(), momentum);
        }
        std::array::from_fn(|slat| {
            let far = glass.slats[slat].slid - before[slat];
            far - AGAIN * (far / AGAIN).round()
        })
    }

    #[test]
    fn neighbours_slide_opposite_ways_each_at_a_speed_of_its_own_and_stop_with_the_song() {
        let mut glass = Glass::default();
        let song = Pulse { energy: 0.8, ..Pulse::default() };
        // A minute of it: by then every slat has come round to where it began, some more than once.
        for second in 0..60 {
            let slid = slides(&mut glass, &song, 1.0);
            for pair in slid.windows(2).filter(|_| second > 4) {
                let [slow, fast] = [pair[0].abs().min(pair[1].abs()), pair[0].abs().max(pair[1].abs())];
                assert!(pair[0] * pair[1] < 0.0, "two neighbours go the same way in second {second}: {slid:?}");
                assert!(slow > 0.02 && fast > 1.25 * slow && fast < 0.15, "{slow} and {fast} heights a second side by side");
            }
        }
        assert_eq!(slides(&mut glass, &song, 0.0), [0.0; SLATS], "they slide while the song is paused");
    }

    #[test]
    fn the_slats_come_into_line_as_a_section_begins_and_part_again() {
        let mut glass = Glass::default();
        let song = Pulse { energy: 0.8, ..Pulse::default() };
        run(&mut glass, 20.0, &song);
        let furthest = |glass: &Glass| glass.slats.iter().map(|slat| slat.slid.abs()).fold(0.0, f32::max);
        assert!(furthest(&glass) > 0.4, "{} after twenty seconds", furthest(&glass));
        glass.receive(&SpectrumFrame::QUIET, &Pulse { change: Change::Drop, ..song }, &BackgroundConfiguration::default());
        let mut fastest = 0.0f32;
        for _ in 0..(OPEN / FRAME) as usize {
            let before = glass.slats.map(|slat| slat.slid);
            glass.step(FRAME, &song, &BackgroundConfiguration::default(), 1.0);
            fastest = glass.slats.iter().zip(before).map(|(slat, before)| (slat.slid - before).abs() / FRAME).fold(fastest, f32::max);
        }
        assert!(furthest(&glass) < 0.03, "{} is the most one is out of line", furthest(&glass));
        assert!(fastest < 2.0, "one shoots into line at {fastest} heights a second");
        run(&mut glass, 6.0, &song);
        assert!(furthest(&glass) > 0.3, "{} six seconds later", furthest(&glass));
    }

    /// What the shader makes of `numbers`, behind glass as `rough`.
    fn drawn(card: &rune::render::Gpu, numbers: &Uniforms, size: [u32; 2], rough: Rough) -> Vec<u8> {
        let module = gpu::module(&card.device, "prism", &format!("{}\n{SHADER}", tint_song::shader::PRELUDE));
        let block = gpu::uniforms(&card.device, "prism", size_of::<Uniforms>() as u64);
        card.queue.write_buffer(&block, 0, bytemuck::bytes_of(numbers));
        let pass = Pass::new(&card.device, None, "prism", &module, "prism_fragment", gpu::PICTURE, Reads::Nothing);
        let group = pass.group(&card.device, &block, None);
        seen_through(card, &pass, &group, size, rough)
    }

    /// Each pixel of such a picture with the slat it is on, how far from that one's middle it is (a seam is at
    /// 1), and how far along it.
    fn places(pixels: &[u8], size: [u32; 2]) -> impl Iterator<Item = (i32, f32, f32, [f32; 3])> {
        let wide = 0.5 * size[0] as f32 / size[1] as f32;
        pixels.as_chunks::<4>().0.iter().enumerate().map(move |(at, pixel)| {
            let [right, down] = [at as u32 % size[0], at as u32 / size[0]].map(|at| (at as f32 + 0.5) / size[1] as f32);
            let [across, along] = turned([right - wide, down - 0.5]);
            let place = across / WIDTH + 0.5;
            (place.floor() as i32, 2.0 * place.rem_euclid(1.0) - 1.0, along, [0, 1, 2].map(|channel| f32::from(pixel[channel]) / 255.0))
        })
    }

    /// White slats that bend all they can, in the light from above alone, which begins in the window's middle.
    fn from_above(tilt: impl Fn(usize) -> f32) -> Uniforms {
        let mut numbers = Glass::default().uniforms(&BackgroundAnimator::new(), [1290, 860]);
        numbers.colors = [[1.0; 4]; 4];
        numbers.size[3] = 0.0;
        numbers.front[3] = 0.0;
        numbers.glass = [BEND, 0.36, 0.0, 0.0];
        numbers.slats = std::array::from_fn(|slat| [0.0, 0.0, 0.0, tilt(slat)]);
        numbers
    }

    /// The colours at the seams are the glass's own: with a cover that has none a light climbs the lower seam
    /// of its slat with blue ahead, and at the upper one it falls back and red is left ahead.
    #[test]
    fn light_climbs_one_seam_blue_ahead_and_falls_back_at_the_other_red_ahead() {
        const SIZE: [u32; 2] = [1290, 860];
        let Some(card) = rune::render::Gpu::test_headless() else { return };
        let pixels = drawn(&card, &from_above(|_| 0.5), SIZE, Rough::default());
        // How far along the slats each colour first has half of the most it gets.
        let [lower, middle, upper] = [-0.92..-0.88, -0.05..0.05, 0.88..0.92].map(|zone: std::ops::Range<f32>| {
            const STEPS: usize = 160;
            let (mut sums, mut counts) = ([[0.0f32; 3]; STEPS], [0.0f32; STEPS]);
            for (_, _, along, light) in places(&pixels, SIZE).filter(|(_, x, along, _)| zone.contains(x) && along.abs() < 0.4) {
                let step = ((along + 0.4) / 0.8 * STEPS as f32) as usize;
                (0..3).for_each(|channel| sums[step.min(STEPS - 1)][channel] += light[channel]);
                counts[step.min(STEPS - 1)] += 1.0;
            }
            [0, 1, 2].map(|channel| {
                let light: Vec<f32> = (0..STEPS).map(|step| sums[step][channel] / counts[step].max(1.0)).collect();
                let most = light.iter().copied().fold(0.0, f32::max);
                light.iter().position(|light| *light > 0.5 * most).expect("there is light") as f32 / STEPS as f32 * 0.8 - 0.4
            })
        });
        let all = format!("red, green and blue begin at {lower:.3?} by the lower seam, {middle:.3?} in the middle, {upper:.3?} by the upper one");
        assert!(lower[2] < lower[1] - 0.01 && lower[1] < lower[0] - 0.01 && lower[0] < middle[0] - 0.02, "{all}");
        assert!(upper[2] > upper[1] + 0.01 && upper[1] > upper[0] + 0.01 && upper[0] > middle[0] + 0.02, "{all}");
        assert!((middle[0] - middle[2]).abs() < 0.025, "{all}");
    }

    /// The grain knows where the slats lie from numbers of its own. If those were off, light would lie beyond a seam.
    #[test]
    fn the_grain_throws_none_of_a_slats_light_onto_the_next() {
        const SIZE: [u32; 2] = [1290, 860];
        let Some(card) = rune::render::Gpu::test_headless() else { return };
        // Every other slat is lit, and on the rest the light begins far below the window.
        let mut numbers = from_above(|slat| if slat % 2 == 0 { 1.0 } else { 0.0 });
        numbers.slats.iter_mut().skip(1).step_by(2).for_each(|slat| slat[1] = 9.0);
        for rough in [Rough::default(), Glass::default().rough(1.5, 1.0, 1.0)] {
            let pixels = drawn(&card, &numbers, SIZE, rough);
            let near = |lit: bool| {
                // A pixel is 0.011 of the way from a slat's middle to its seam.
                let there = places(&pixels, SIZE).filter(|(slat, x, along, _)| (slat % 2 == 0) == lit && (0.85..0.98).contains(&x.abs()) && (0.0..0.3).contains(along));
                there.map(|(_, _, _, light)| light[0]).fold(0.0, f32::max)
            };
            let (dark, lit) = (near(false), near(true));
            assert!(dark < 0.2 && lit > 0.5, "{dark} at most beside a slat with {lit}, {rough:?}");
        }
    }

    #[test]
    fn it_is_lightest_along_the_top_and_light_runs_further_down_a_slat_that_is_turned_up() {
        const SIZE: [u32; 2] = [1290, 860];
        let Some(card) = rune::render::Gpu::test_headless() else { return };
        let mut glass = Glass::default();
        run(&mut glass, 8.0, &Pulse { energy: 0.8, ..Pulse::default() });
        let pixels = drawn(&card, &glass.uniforms(&BackgroundAnimator::new(), SIZE), SIZE, glass.rough(1.5, 1.0, 1.0));
        let fifth = pixels.len() / 5;
        let light = |part: &[u8]| part.as_chunks::<4>().0.iter().map(|p| f32::from(p[0]) + f32::from(p[1]) + f32::from(p[2])).sum::<f32>() / part.len() as f32;
        let (top, bottom) = (light(&pixels[..fifth]), light(&pixels[4 * fifth..]));
        assert!(top > 1.7 * bottom, "{top} in the top fifth and {bottom} in the lowest");

        let pixels = drawn(&card, &from_above(|slat| if slat % 2 == 0 { 1.0 } else { 0.0 }), SIZE, Rough::default());
        let [up, flat] = [0, 1].map(|odd| {
            let there = places(&pixels, SIZE).filter(|(slat, x, along, _)| slat.rem_euclid(2) == odd && x.abs() < 0.3 && (0.2..0.25).contains(along));
            let (sum, count) = there.fold((0.0, 0.0), |(sum, count), (_, _, _, light)| (sum + light[1], count + 1.0));
            sum / count
        });
        assert!(up > 3.0 * flat, "a fifth of the window's height down it is {up} on a slat that is turned up and {flat} on a flat one");
    }

    #[test]
    fn a_slat_turns_up_as_its_part_of_the_sound_gets_louder_and_no_two_neighbours_stand_alike() {
        let mut glass = Glass::default();
        let tilts = |glass: &Glass| glass.slats.map(|slat| slat.tilt.position);
        let rest = tilts(&glass);
        let seen = &rest[4..=12];
        assert!((2..=3).contains(&seen.iter().filter(|tilt| **tilt > 0.5).count()), "{seen:.2?}");
        assert!(seen.windows(2).all(|pair| (pair[0] - pair[1]).abs() > 0.08), "{seen:.2?}");
        // The middle of the sound is loud, and with it the window's middle slat, and the rest is silent.
        let mut frame = SpectrumFrame::QUIET;
        frame.levels[BANDS / 2 - HEARD - 1..BANDS / 2 + HEARD + 1].fill(1.0);
        for _ in 0..180 {
            glass.receive(&frame, &Pulse::default(), &BackgroundConfiguration::default());
            glass.step(FRAME, &Pulse::default(), &BackgroundConfiguration::default(), 1.0);
        }
        let loud = tilts(&glass);
        assert!(loud[8] > rest[8] + 0.2, "{} where it was {}", loud[8], rest[8]);
        assert!(loud[5] < rest[5] - 0.1 && loud[11] < rest[11] - 0.1, "{loud:.2?} where it was {rest:.2?}");
    }

    #[test]
    fn the_light_from_above_is_one_straight_line_where_the_glass_is_open() {
        let mut glass = Glass::default();
        run(&mut glass, 8.0, &Pulse { energy: 0.9, ..Pulse::default() });
        // How far each slat's light begins from where a line along the window's upper edge has it.
        let off = |glass: &Glass| {
            let numbers = glass.uniforms(&BackgroundAnimator::new(), [1360, 860]);
            let from: [f32; SLATS] = std::array::from_fn(|slat| numbers.slats[slat][1] - (slat as f32 - MIDDLE) * WIDTH);
            from.iter().fold(0.0f32, |most, slat| most.max((slat - from[8]).abs()))
        };
        assert!(off(&glass) > 0.05, "they begin in one line while it bends: {}", off(&glass));
        glass.bend.position = 0.0;
        assert!(off(&glass) < 1e-4, "{} out of line", off(&glass));
    }

    #[test]
    fn a_cover_without_colour_is_graphite_and_a_bright_colour_is_held_back() {
        for grey in [[1.0; 3], [0.96, 0.98, 1.0], [1.0, 0.97, 0.94]] {
            assert!(exposure(grey) < 0.3, "{grey:?} shows {}", exposure(grey));
        }
        let shown = |color: [f32; 3]| exposure(color) * (0.2126 * color[0] + 0.7152 * color[1] + 0.0722 * color[2]);
        assert_eq!(exposure([1.0, 0.1, 0.1]), 1.0);
        for bright in [[1.0, 0.9, 0.1], [0.1, 1.0, 0.9], [1.0, 0.6, 0.5]] {
            assert!((0.4..0.451).contains(&shown(bright)), "{bright:?} is {} bright", shown(bright));
        }
    }

    /// Where a slat begins to show the lamp anew there must be no light left, or it is cut off there.
    #[test]
    fn the_lamp_at_its_widest_ends_before_it_comes_again() {
        let loudest = Pulse { bass: 1.0, harmony: 1.0, energy: 1.0, ..Pulse::default() };
        let mut glass = Glass::default();
        run(&mut glass, 5.0, &loudest);
        let numbers = glass.uniforms(&BackgroundAnimator::new(), [1360, 860]);
        let [three, two] = [0, 2].map(|at| numbers.ring[at].hypot(numbers.ring[at + 1]));
        // 0.03 is what a chorus adds to it.
        let widest = (numbers.lamp[2] + 0.03) * (1.0 + three + two) + 2.0 * numbers.front[0];
        assert!(widest < 0.5 * numbers.glints[2], "{widest} from its middle, and it comes again after {}", numbers.glints[2]);
    }

    #[test]
    fn the_lamp_goes_behind_the_cover_and_back_and_with_motion_off_it_is_there_at_once() {
        let mut glass = Glass::default();
        let seconds = |glass: &mut Glass, at| (1..=600).find(|_| !glass.gather(at, 1.6, false, FRAME)).map(|frames| frames as f32 * FRAME);
        assert!(!glass.gather(None, 1.6, false, FRAME), "it moves with no cover to go to");
        let there = seconds(&mut glass, Some([0.3, 0.4])).expect("it gets there");
        assert!((1.0..3.5).contains(&there), "{there} s to the cover");
        let [x, y, near] = glass.gathered();
        assert!((x + 0.32).abs() < 1e-3 && (y + 0.1).abs() < 1e-3 && near == 1.0, "{:?}", glass.gathered());
        // The words go, and the cover moves to the middle: with nothing playing no other frame comes.
        let across = seconds(&mut glass, Some([0.5, 0.4])).expect("it follows");
        assert!((1.0..3.5).contains(&across) && glass.gathered()[0].abs() < 3e-3, "{across} s to {:?}", glass.gathered());
        assert!(!glass.gather(Some([0.5, 0.4]), 1.6, false, FRAME), "it keeps still once it is there");
        let back = seconds(&mut glass, None).expect("it comes back");
        assert!((1.0..3.5).contains(&back) && glass.gathered()[2] == 0.0, "{back} s back");
        assert!(!glass.gather(Some([0.3, 0.4]), 1.6, true, FRAME) && glass.gathered()[2] == 1.0);
    }

    #[test]
    fn a_quiet_passage_is_nearly_clear_and_the_glass_opens_as_a_section_begins() {
        let mut glass = Glass::default();
        run(&mut glass, 8.0, &Pulse::default());
        assert!(glass.bend.position < 0.35, "{} in silence", glass.bend.position);
        let full = Pulse { energy: 0.9, ..Pulse::default() };
        run(&mut glass, 8.0, &full);
        assert!(glass.bend.position > 0.95, "{} in a full song", glass.bend.position);
        let section = Pulse { change: Change::Drop, ..full };
        let hear = |glass: &mut Glass| glass.receive(&SpectrumFrame::QUIET, &section, &BackgroundConfiguration::default());
        hear(&mut glass);
        run(&mut glass, OPEN, &full);
        assert!(glass.bend.position < 0.35, "{} as the section begins", glass.bend.position);
        run(&mut glass, 3.0, &full);
        assert!(glass.bend.position > 0.9, "{} three seconds into it", glass.bend.position);
        // Another so soon is the same one, heard twice.
        hear(&mut glass);
        run(&mut glass, OPEN, &full);
        assert!(glass.bend.position > 0.9, "it opens again after four seconds");
    }
}
