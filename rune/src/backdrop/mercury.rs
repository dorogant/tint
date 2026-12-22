//! Mercury: the window as a tray of liquid metal, dark under a room lit in the
//! cover's colours. A slow swell rocks it, and over that lies a real pool: a
//! wave equation stepped on the GPU.
//!
//! The music stirs it and lets it settle. Once in a bar or two, on a beat, the
//! metal heaves where the playing cover lies and a wave runs out from there,
//! broad and low, seen by how it bends the lights it passes under. The bass
//! deepens the swell, each hat strikes a glint off the one thin light, and the
//! lights come up with the song's loudness. With nothing to hear (a song playing
//! on another device) the swell goes on and a wave starts somewhere every few
//! seconds, on no beat.
//!
//! It was a ring at every kick and a lighter one at every snare, each drawn as
//! lines of light. In a club song or a rock song that is four and a half a
//! second and up to fifteen in the window at once, and the owner, who lives with
//! it, found it irritating.

use super::gpu::{self, Canvas, Given, Gone, Pass};
use crate::app::Tint;
use crate::settings::Tuning;
use rune::compose::Frame;
use rune_gpu as g;
use tint_song::{BackgroundAnimator, BeatDetector, Change, Pulse, Spring, SpectrumFrame};

/// Cells along each side of the square grid the waves live on. The window is a
/// tray inside it, as wide or as tall as the whole grid. In one of 1360 by 860 points
/// a wave is 28 cells across where it starts, and with 512 cells a side the picture was
/// the same for eight times the work: rings as thin as lines had needed them.
const SIDE: u32 = 256;
/// Cells of it to one of the grid the swell is worked out on, across and down.
const COARSE: u32 = 2;
/// Cells before its walls in which a wave runs out. On 14 of them, enough for thin rings, a
/// third of a broad one came back; on these it is a tenth.
const BEACH: f32 = 40.0;
/// Seconds a wave takes along the tray's longer side. What is heavy moves slowly.
const CROSSING: f32 = 5.5;
/// (wave speed x tick / cell) squared, which says how often the pool ticks. Under 0.75 the
/// nine-point scheme is stable. The nearer to 1, the less a wave's finest parts fall behind
/// it as it runs, and the fewer ticks there are to work out.
const STRIDE: f32 = 0.7;
/// Seconds for a wave to lose all but 1/e of its pace: while a song plays,
/// and once it has been paused, when the pool should be flat before the clock stops.
const CALM: f32 = 2.0;
const CALM_PAUSED: f32 = 0.3;
/// Seconds from one wave to the next at the least. By the time the next one starts, one
/// from the middle of the window has reached its sides.
const APART: f32 = 2.4;
/// How wide a wave is where it starts, as a radius in window heights, and the pace it gives the surface there,
/// in the pool's heights a second. At a third as wide it is a line, and the eye follows lines.
const WIDE: f32 = 0.09;
const PUSH: f32 = 0.38;
/// How deep the swell is with nothing playing; the bass deepens it. At 0.3 the
/// surface only brushed the room's lights, and the one picture Reduce Motion
/// shows was a dim wash, 0.056 bright on average. It is 0.09 to 0.12 at this.
const SWELL: f32 = 0.5;
/// How far the swell's three waves come in a second of its clock, in radians, and how fast the room turns.
const ROCKING: [f64; 3] = [0.55, 0.41, 0.66];
const TURNING: f64 = 0.045;
/// How many cells a second the fields that bend them slide, and after how many each comes round.
const SLIDING: [f64; 2] = [0.06, 0.05];
const CELLS: f64 = 64.0;
const DROPS: usize = 2;

/// What the passes read: `Pool` in mercury.wgsl, float for float.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct Uniforms {
    pub colors: [[f32; 4]; 4],
    pub motion: [f32; 4],
    pub size: [f32; 4],
    pub tray: [f32; 4],
    pub edge: [f32; 4],
    pub cover: [f32; 4],
    pub wave: [f32; 4],
    pub rocked: [f32; 4],
    pub slid: [f32; 4],
    pub drops: [[f32; 4]; DROPS],
}

/// The window in the grid, in cells: left, top, width, height.
fn tray(aspect: f32) -> [f32; 4] {
    let side = SIDE as f32;
    let (width, height) = if aspect >= 1.0 { (side, side / aspect) } else { (side * aspect, side) };
    [(side - width) / 2.0, (side - height) / 2.0, width, height]
}

/// The pool's motion between frames, apart from the GPU so it can be stepped
/// and tested without one.
#[derive(Clone, Debug)]
pub(crate) struct Pool {
    /// The listener's knobs. Blur and the strobe are the lit backgrounds' own.
    pub tuning: Tuning,
    detector: BeatDetector,
    pulse: Pulse,
    /// The swell's clock. It runs with the song's loudness and stops with the song. In 32 bits
    /// it would go in steps after some hours, and after two days stand still.
    flow: f64,
    pace: f32,
    /// The bass in the swell's depth.
    breath: Spring,
    swell: f32,
    /// The glint a hat strikes, dying away.
    glint: f32,
    light: f32,
    /// Ticks of the pool owed to the next frame drawn.
    owed: f32,
    /// What has fallen since the last frame drawn: centre x and y from the
    /// window's top left as shares of its size, radius in window heights, how hard
    /// (the pace it gives the surface, in the pool's heights a second).
    fallen: Vec<[f32; 4]>,
    /// How many drops have fallen, which is what places the next one.
    count: u32,
    /// Seconds since a wave started, and until the pool's own next one.
    since_wave: f32,
    drip: f32,
    /// Seconds since anything was heard.
    unheard: f32,
    momentum: f32,
    coasted: Option<f32>,
    carried: f32,
}

impl Default for Pool {
    /// At rest, as a window that opens with nothing playing shows it: the first
    /// `step` is what sets it moving.
    fn default() -> Pool {
        Pool {
            tuning: Tuning::default(),
            detector: BeatDetector::new(),
            pulse: Pulse::default(),
            flow: 0.0,
            pace: 0.0,
            breath: Spring::default(),
            swell: SWELL,
            glint: 0.0,
            light: 0.7,
            owed: 0.0,
            fallen: Vec::new(),
            count: 0,
            since_wave: f32::INFINITY,
            drip: 0.6,
            unheard: f32::INFINITY,
            momentum: 0.0,
            coasted: Some(BackgroundAnimator::WIND_DOWN),
            carried: 0.0,
        }
    }
}

/// A number from 0 to 1 that depends on nothing but `n`: where the nth drop lands.
fn scatter(n: u32) -> f32 {
    let mut x = n.wrapping_mul(0x9e37_79b9) ^ 0x85eb_ca6b;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2c1b_3c6d);
    x ^= x >> 12;
    (x >> 8) as f32 / (1u32 << 24) as f32
}

/// Seconds from one wave to the next in a song with this pulse: as many whole bars as last
/// `APART`, once its beat is known, so that every wave comes on the same beat of its bar. A
/// third of a beat less, for one that comes early.
fn apart(pulse: &Pulse) -> f32 {
    if pulse.tempo <= 0.0 || pulse.confidence < 0.4 {
        return APART;
    }
    let beat = 60.0 / pulse.tempo;
    4.0 * beat * (APART / (4.0 * beat)).ceil() - beat / 3.0
}

impl Pool {
    /// After this long without an analysis frame the pool takes it that nobody is listening.
    const DEAF_AFTER: f32 = 0.5;

    /// Ticks in a second, whatever the display's rate: as few as the waves' pace allows.
    fn ticks(&self) -> f32 {
        let pace = (self.tuning.speed * self.tuning.speed).clamp(0.15, 1.4).sqrt();
        SIDE as f32 / CROSSING * pace / STRIDE.sqrt()
    }

    pub fn is_at_rest(&self) -> bool {
        self.coasted.unwrap_or(0.0) >= BackgroundAnimator::WIND_DOWN
    }

    fn drop(&mut self, at: [f32; 2], radius: f32, push: f32) {
        self.count += 1;
        if self.fallen.len() == DROPS {
            self.fallen.remove(0);
        }
        self.fallen.push([at[0], at[1], radius, push]);
    }

    /// Somewhere in the window, away from its edges: where a drop with nowhere of its own lands.
    fn anywhere(&self) -> [f32; 2] {
        [0.1 + 0.8 * scatter(self.count * 2), 0.12 + 0.76 * scatter(self.count * 2 + 1)]
    }

    /// One new analysis frame. A hit in it starts a wave, if the last one has had its time.
    /// `cover` is where the playing cover lies, as shares of the window from its top left.
    pub fn hear(&mut self, frame: &SpectrumFrame, cover: Option<[f32; 2]>) {
        self.unheard = 0.0;
        let pulse = self.detector.update(frame, BackgroundAnimator::ANALYSIS_INTERVAL);
        self.pulse = pulse;
        let Tuning { punch, reactivity, .. } = self.tuning;
        let hit = pulse.kick.max(0.7 * pulse.snare);
        // The band coming back in is worth a wave of its own, and a higher one.
        let (wait, high) = if pulse.change == Change::Drop { (0.5 * APART, 1.5) } else { (apart(&pulse), 1.0) };
        if hit > 0.2 && self.since_wave > wait && punch > 0.0 {
            self.since_wave = 0.0;
            // From the cover, each of them: waves from two places cross, and that is a net.
            self.drop(cover.unwrap_or([0.5, 0.5]), WIDE, PUSH * (0.6 + 0.4 * hit) * high * punch);
        }
        if pulse.hat > 0.0 {
            self.glint = self.glint.max(((0.25 + 0.75 * pulse.hat) * reactivity).min(1.0));
        }
    }

    /// A new song: its cover falls into the pool.
    pub fn splash(&mut self, cover: Option<[f32; 2]>) {
        self.since_wave = 0.0;
        self.drop(cover.unwrap_or([0.5, 0.5]), 1.4 * WIDE, 1.5 * PUSH);
    }

    /// Moves the pool on by `dt` seconds of display time, with the song playing.
    pub fn step(&mut self, dt: f32) {
        let dt = dt.clamp(0.0, 0.1);
        self.coasted = None;
        if self.momentum < 1.0 {
            self.momentum += (1.0 - self.momentum) * BeatDetector::rate(dt, 0.15);
            if self.momentum > 0.995 {
                self.momentum = 1.0;
            }
        }
        self.unheard += dt;
        if self.unheard > Self::DEAF_AFTER {
            // Nobody is listening: what the last frame said has gone stale, and
            // the pool keeps its own unhurried time.
            self.pulse = Pulse { energy: 0.32, bass: 0.2, ..Pulse::default() };
            self.drip -= dt;
            if self.drip <= 0.0 {
                self.drip = APART + 2.4 * scatter(self.count.wrapping_mul(7) + 3);
                let at = self.anywhere();
                self.drop(at, WIDE * (1.0 + 0.4 * scatter(self.count + 11)), PUSH);
            }
        }
        self.advance(dt);
    }

    /// Moves the pool on after the song was paused: the swell glides to a stop,
    /// the waves already out are left to die and no new drop falls.
    pub fn coast(&mut self, dt: f32) {
        let dt = dt.clamp(0.0, 0.1);
        if self.coasted.is_none() {
            self.carried = self.momentum;
        }
        let coasted = (self.coasted.unwrap_or(0.0) + dt).min(BackgroundAnimator::WIND_DOWN);
        self.coasted = Some(coasted);
        let left = (1.0 - coasted / BackgroundAnimator::GLIDE).max(0.0);
        self.momentum = self.carried * left * left;
        self.pulse = Pulse { energy: self.pulse.energy, ..Pulse::default() };
        self.fallen.clear();
        self.advance(dt);
    }

    fn advance(&mut self, dt: f32) {
        let pulse = self.pulse;
        let Tuning { reactivity, speed, .. } = self.tuning;
        self.since_wave += dt;
        self.owed = (self.owed + dt * self.ticks()).min(12.0);
        self.pace += (pulse.energy - self.pace) * BeatDetector::rate(dt, 1.5);
        self.flow += f64::from(dt * speed * self.momentum * (0.4 + 0.6 * self.pace.min(1.0)));
        // Critically damped, as Fluid's breath is: the swell deepens and settles without a wobble.
        self.breath.step((0.9 * reactivity * pulse.bass).min(1.2), 1.3, 1.0, dt, f32::INFINITY);
        self.swell = SWELL + 0.12 * self.breath.position;
        self.glint *= (-dt / 0.18).exp();
        let lit = 0.62 + reactivity * (0.3 * pulse.energy + 0.22 * pulse.lead);
        // Slower than a beat both ways: the room's lights follow the song, not each hit of it.
        self.light += (lit - self.light) * BeatDetector::rate(dt, if lit > self.light { 0.3 } else { 0.8 });
    }

    /// Nothing moving and nothing left over: the picture a window shows with motion off.
    pub fn settle(&mut self) {
        self.fallen.clear();
        self.owed = 0.0;
        self.glint = 0.0;
        self.breath = Spring::default();
        self.swell = SWELL;
        self.light = 0.7;
    }

    /// The whole ticks owed to this frame, and the drops that fall in its first.
    fn take(&mut self) -> (u32, Vec<[f32; 4]>) {
        let ticks = self.owed.floor();
        self.owed -= ticks;
        (ticks as u32, if ticks > 0.0 { std::mem::take(&mut self.fallen) } else { Vec::new() })
    }

    /// The block for a picture `size` pixels large.
    /// `dent`: the cover's centre x, y and radius as shares of the window's width, height and
    /// height, then how deep it lies, 0 for none.
    pub fn uniforms(&self, colors: [[f32; 3]; 4], size: [u32; 2], dent: [f32; 4], paused: bool) -> Uniforms {
        let (width, height) = (size[0].max(1) as f32, size[1].max(1) as f32);
        let aspect = width / height;
        let ticks = self.ticks();
        let tray = tray(aspect);
        let first = |from: f32| (from - 0.5).ceil();
        let calm = if paused { CALM_PAUSED } else { CALM };
        let Tuning { glow, vividness, .. } = self.tuning;
        // Half the light stays with the glow all the way down: the metal is seen by nothing else.
        let light = self.light * (0.5 + 0.5 * glow);
        let turned = |pace: f64| (self.flow * pace).rem_euclid(std::f64::consts::TAU) as f32;
        let slid = |pace: f64| {
            let cells = (self.flow * pace).rem_euclid(CELLS);
            [cells.fract() as f32, cells.floor() as f32]
        };
        let ([a, b, c], [[one, ones], [two, twos]]) = (ROCKING.map(turned), SLIDING.map(slid));
        let (sine, cosine) = turned(TURNING).sin_cos();
        Uniforms {
            colors: colors.map(|color| {
                let grey = 0.2126 * color[0] + 0.7152 * color[1] + 0.0722 * color[2];
                let color = color.map(|channel| (grey + (channel - grey) * vividness).clamp(0.0, 1.0));
                let most = color.into_iter().fold(0.08, f32::max);
                let [r, g, b] = color.map(|channel| channel / most);
                [r, g, b, 1.0]
            }),
            motion: [cosine, self.swell, self.glint, light],
            size: [width, height, SIDE as f32, BEACH],
            tray,
            edge: [first(tray[0]), first(tray[1]), first(tray[0] + tray[2]) - 1.0, first(tray[1] + tray[3]) - 1.0],
            cover: [dent[0] * aspect, dent[1], dent[2], dent[3]],
            wave: [STRIDE, (-1.0 / (calm * ticks)).exp(), (-1.0 / (6.0 * ticks)).exp(), sine],
            rocked: [a, b, c, 1.0 - self.owed.fract()],
            slid: [one, ones, two, twos],
            drops: [[0.0; 4]; DROPS],
        }
    }
}

/// The pool on the GPU: its passes, and the grid they work on.
pub(crate) struct Renderer {
    ripple: Pass,
    drop: Pass,
    swell: Pass,
    surface: Pass,
    shade: Pass,
    numbers: g::Buffer,
    /// Nothing until the first picture.
    grid: Option<Grid>,
}

/// Two textures of heights and paces that take turns being the present, one of the swell's
/// tilts, one of the surface's, and what the passes read of them.
struct Grid {
    heights: [Canvas; 2],
    swells: Canvas,
    tilts: Canvas,
    /// `ripples[from]`: a tick reading `heights[from]` into the other, and one with drops in it.
    ripples: [g::BindGroup; 2],
    drops: [g::BindGroup; 2],
    swelling: g::BindGroup,
    surfaces: [g::BindGroup; 2],
    shading: g::BindGroup,
    /// Which of `heights` is the present.
    now: usize,
    /// They hold nothing yet, or should hold nothing again.
    flat: bool,
}

/// Heights and paces need all of a float. Sixteen bits step by a two-thousandth of the
/// height, the tilt is the difference between neighbours, and the lights showed those steps
/// as grain. The tilts themselves are read between cells, which wants a format that smooths.
const FIELD: g::TextureFormat = g::TextureFormat::Rg32Float;
const TILT: g::TextureFormat = g::TextureFormat::Rgba16Float;
const SWELLS: g::TextureFormat = g::TextureFormat::Rg16Float;

impl Renderer {
    /// Nothing if `gone` says that nobody waits for it, asked before each shader.
    pub fn new(device: &g::Device, cache: Option<&g::PipelineCache>, gone: Gone<'_>) -> Option<Renderer> {
        let source = format!("{}\n{}", tint_song::shader::PRELUDE, include_str!("mercury.wgsl"));
        let module = gpu::module(device, "mercury", &source);
        let numbers = (0, Given::Numbers);
        let cells: &[_] = &[numbers, (1, Given::Cells), (4, Given::Exact)];
        let [ripple, drop, swell, surface, shade] = Pass::all(device, cache, &module, [
            ("mercury ripple", "ripple_fragment", FIELD, cells),
            ("mercury drop", "drop_fragment", FIELD, cells),
            ("mercury swell", "swell_fragment", SWELLS, &[numbers]),
            ("mercury surface", "surface_fragment", TILT, &[numbers, (1, Given::Cells), (2, Given::Sampler), (3, Given::Picture)]),
            ("mercury", "mercury_fragment", gpu::PICTURE, &[numbers, (1, Given::Picture), (2, Given::Sampler)]),
        ], gone)?;
        Some(Renderer {
            ripple,
            drop,
            swell,
            surface,
            shade,
            numbers: gpu::uniforms(device, "mercury", size_of::<Uniforms>() as u64),
            grid: None,
        })
    }

    /// Empties the pool: the next frame starts from a flat surface.
    pub fn flatten(&mut self) {
        if let Some(grid) = &mut self.grid {
            grid.flat = true;
        }
    }

    fn grid(&self, device: &g::Device) -> Grid {
        let heights = [0, 1].map(|_| Canvas::new(device, "mercury heights", [SIDE; 2], FIELD));
        let swells = Canvas::new(device, "mercury swell", [SIDE / COARSE; 2], SWELLS);
        let tilts = Canvas::new(device, "mercury tilts", [SIDE; 2], TILT);
        let numbers = || (0, self.numbers.as_entire_binding());
        let (smooth, exact) = (gpu::smooth_sampler(device), gpu::exact_sampler(device));
        let [ripples, drops] = [&self.ripple, &self.drop].map(|pass| {
            [0, 1].map(|from: usize| pass.with(device, [numbers(), (1, gpu::seen(&heights[from].view)), (4, gpu::through(&exact))]))
        });
        let surfaces = [0, 1].map(|from: usize| {
            let present = (1, gpu::seen(&heights[from].view));
            self.surface.with(device, [numbers(), present, (2, gpu::through(&smooth)), (3, gpu::seen(&swells.view))])
        });
        let swelling = self.swell.with(device, [numbers()]);
        let shading = self.shade.with(device, [numbers(), (1, gpu::seen(&tilts.view)), (2, gpu::through(&smooth))]);
        Grid { heights, swells, tilts, ripples, drops, swelling, surfaces, shading, now: 0, flat: true }
    }

    /// Moves the pool on by what `pool` owes and draws it into `picture`, as `uniforms` has it.
    pub fn draw(&mut self, f: &mut Frame<'_, Tint>, pool: &mut Pool, mut uniforms: Uniforms, picture: &Canvas) {
        let mut grid = self.grid.take().unwrap_or_else(|| self.grid(f.device));
        if std::mem::take(&mut grid.flat) {
            for heights in &grid.heights {
                gpu::clear(f.encoder, &heights.view, g::Color::TRANSPARENT);
            }
        }
        let pace = pool.ticks();
        let (ticks, fallen) = pool.take();
        let falls = !fallen.is_empty();
        let [left, top, width, height] = uniforms.tray;
        for (slot, [x, y, radius, push]) in uniforms.drops.iter_mut().zip(fallen) {
            *slot = [left + x * width, top + y * height, radius * height, push / pace];
        }
        f.write_buffer(&self.numbers, 0, bytemuck::bytes_of(&uniforms));
        // The grid is square and the window isn't: two fifths of it lie outside a wide one.
        let clear = g::LoadOp::Clear(g::Color::TRANSPARENT);
        let part = Some(around(uniforms.edge, SIDE));
        for tick in 0..ticks {
            let (pass, groups) = if falls && tick == 0 { (&self.drop, &grid.drops) } else { (&self.ripple, &grid.ripples) };
            pass.draw_on(f.encoder, &grid.heights[1 - grid.now].view, &groups[grid.now], clear, part);
            grid.now = 1 - grid.now;
        }
        let coarse = Some(around(uniforms.edge.map(|cell| cell / COARSE as f32), SIDE / COARSE));
        self.swell.draw_on(f.encoder, &grid.swells.view, &grid.swelling, clear, coarse);
        self.surface.draw_on(f.encoder, &grid.tilts.view, &grid.surfaces[grid.now], clear, part);
        self.shade.draw(f.encoder, &picture.view, &grid.shading);
        self.grid = Some(grid);
    }
}

/// The part of a grid of `side` cells the picture is read from: the window's cells, from the first
/// to the last (`Uniforms::edge`), and two more each way, which is as far as a tilt between two
/// cells looks.
fn around([left, top, right, bottom]: [f32; 4], side: u32) -> [u32; 4] {
    let span = |first: f32, last: f32| {
        let (from, to) = ((first - 2.0).max(0.0).floor(), (last + 3.0).min(side as f32).ceil());
        (from as u32, (to - from) as u32)
    };
    let ((x, width), (y, height)) = (span(left, right), span(top, bottom));
    [x, y, width, height]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::looks::songs::{Kind, frames};
    use tint_song::MusicLayers;

    const FRAME: f32 = 1.0 / 60.0;

    fn hit(kick: f32, snare: f32, hat: f32) -> SpectrumFrame {
        SpectrumFrame { layers: MusicLayers { kick, snare, hat, ..SpectrumFrame::QUIET.layers }, ..SpectrumFrame::QUIET }
    }

    /// A pool that has been playing for a moment, with nothing fallen in it yet.
    fn playing() -> Pool {
        let mut pool = Pool::default();
        pool.hear(&SpectrumFrame::QUIET, None);
        pool.step(FRAME);
        pool
    }

    #[test]
    fn a_new_pool_is_at_rest_and_the_first_step_sets_it_moving() {
        let mut pool = Pool::default();
        assert!(pool.is_at_rest());
        let before = pool.flow;
        pool.step(FRAME);
        assert!(!pool.is_at_rest());
        for _ in 0..60 {
            pool.step(FRAME);
        }
        assert!(pool.flow > before, "the swell's clock runs once the song does");
    }

    #[test]
    fn a_wave_starts_on_a_beat_where_the_cover_lies_and_the_next_waits_its_turn() {
        let mut pool = playing();
        // Twelve seconds of a kick every half second and a snare on every other, twice as strong or not.
        let mut starts = Vec::new();
        for frame in 0..(30 * 12) {
            let beat = frame % 15 == 0;
            let before = pool.count;
            pool.hear(&hit(if beat { 0.9 } else { 0.0 }, if frame % 30 == 15 { 0.8 } else { 0.0 }, 0.0), Some([0.3, 0.4]));
            if pool.count > before {
                assert!(beat, "a wave started between two beats");
                assert_eq!(pool.count, before + 1);
                starts.push(frame as f32 / 30.0);
            }
            pool.step(1.0 / 30.0);
        }
        assert_eq!(starts[0], 0.0, "the first beat of a song is answered at once");
        assert!(starts.windows(2).all(|pair| (APART..APART + 0.5).contains(&(pair[1] - pair[0]))), "{starts:?}");
        let [x, y, wide, push] = pool.fallen[0];
        assert_eq!(([x, y], wide), ([0.3, 0.4], WIDE));
        assert!(push > 0.0);
        // With no cover in the window it starts at its middle.
        let mut pool = playing();
        pool.hear(&hit(0.9, 0.0, 0.0), None);
        assert_eq!(pool.fallen[0][..2], [0.5, 0.5]);
    }

    /// It was four and a half rings a second in a club song and a rock song, and up to fifteen in the window at once.
    #[test]
    fn a_song_has_few_waves_however_busy_it_is_and_each_on_the_same_beat() {
        for (kind, drums) in [Kind::Groove, Kind::Club, Kind::Trap, Kind::BoomBap, Kind::Rock].map(|kind| (kind, true)).into_iter().chain([(Kind::Pad, false)]) {
            let mut pool = Pool::default();
            let mut starts: Vec<(f32, f32)> = Vec::new();
            for (at, frame) in frames(&[(kind, 32.0)]).iter().enumerate() {
                let before = pool.count;
                pool.hear(frame, None);
                pool.step(1.0 / 30.0);
                if pool.count > before {
                    starts.push((at as f32 / 30.0, 60.0 / pool.pulse.tempo));
                }
            }
            let gaps: Vec<f32> = starts.windows(2).map(|pair| pair[1].0 - pair[0].0).collect();
            println!("{kind:?}: waves at {:.1?}, {gaps:.1?} apart", starts.iter().map(|start| start.0).collect::<Vec<f32>>());
            assert!(gaps.iter().all(|gap| *gap > 0.5 * APART), "{kind:?} has two waves on each other's heels: {gaps:.2?}");
            assert_eq!(starts.len() >= 5, drums, "{kind:?} has {} waves in 32 s", starts.len());
            assert!(starts.len() <= 14, "{kind:?} has {} waves in 32 s", starts.len());
        }
    }

    #[test]
    fn a_wave_waits_for_whole_bars_once_the_beat_is_known() {
        let at = |tempo: f32, confidence: f32| apart(&Pulse { tempo, confidence, ..Pulse::default() });
        for (tempo, bars) in [(60.0f32, 1.0f32), (90.0, 1.0), (100.0, 1.0), (120.0, 2.0), (140.0, 2.0), (180.0, 2.0)] {
            let beat = 60.0 / tempo;
            let wait = at(tempo, 0.9);
            // It lets the beat through that ends the last of them, and none before it.
            assert!((4.0 * bars - 1.0) * beat < wait && wait < 4.0 * bars * beat, "{wait} s at {tempo} to the minute");
            assert!((APART - beat..5.0).contains(&wait));
        }
        assert_eq!((at(0.0, 0.0), at(120.0, 0.2)), (APART, APART), "with no beat to go by it counts seconds");
    }

    #[test]
    fn a_hat_strikes_a_glint_and_starts_no_wave() {
        let mut pool = playing();
        pool.hear(&hit(0.0, 0.0, 0.8), None);
        assert!(pool.fallen.is_empty());
        assert!(pool.glint > 0.5);
        for _ in 0..60 {
            pool.step(FRAME);
        }
        assert!(pool.glint < 0.01, "a glint is over within a second");
    }

    #[test]
    fn no_more_drops_wait_for_a_frame_than_the_shader_has_room_for() {
        let mut pool = playing();
        for _ in 0..12 {
            pool.splash(None);
        }
        assert_eq!(pool.fallen.len(), DROPS);
    }

    #[test]
    fn the_drops_fall_in_the_first_tick_of_the_frame_that_has_one() {
        let mut pool = playing();
        pool.take();
        pool.hear(&hit(0.9, 0.0, 0.0), None);
        // No time has passed: no tick is owed, and the drop waits.
        let (ticks, fallen) = pool.take();
        assert_eq!((ticks, fallen.len()), (0, 0));
        pool.step(2.0 * FRAME);
        let (ticks, fallen) = pool.take();
        assert!(ticks > 0);
        assert_eq!(fallen.len(), 1);
        pool.step(2.0 * FRAME);
        assert_eq!(pool.take().1.len(), 0, "a drop falls once");
    }

    #[test]
    fn the_pool_keeps_its_own_time_whatever_the_display_does() {
        for rate in [30.0f32, 60.0, 120.0] {
            let mut pool = playing();
            pool.take();
            let mut ticks = 0;
            for _ in 0..(rate as usize * 4) {
                pool.step(1.0 / rate);
                ticks += pool.take().0;
            }
            // A wave goes `STRIDE.sqrt()` cells in each.
            let (gone, along) = (ticks as f32 * STRIDE.sqrt(), SIDE as f32 * 4.0 / CROSSING);
            assert!((gone - along).abs() <= 2.0, "{gone} cells of {along} in 4 s at {rate} Hz");
        }
        // A frame that took a second is not a second's worth of ticks in one frame.
        let mut pool = playing();
        pool.take();
        pool.step(1.0);
        assert!(pool.take().0 <= 18);
    }

    #[test]
    fn with_nothing_to_hear_it_drips_on_no_beat() {
        let mut pool = Pool::default();
        let mut drops = Vec::new();
        for _ in 0..(60 * 20) {
            pool.step(FRAME);
            drops.extend(pool.take().1);
        }
        // One every 2.4 to 4.8 s.
        assert!((4..=9).contains(&drops.len()), "{} drops in 20 s", drops.len());
        for [x, y, radius, push] in drops {
            assert!((0.1..=0.9).contains(&x) && (0.12..=0.88).contains(&y), "a drop lands inside the window, not at ({x}, {y})");
            assert!(radius > 0.0 && push > 0.0);
        }
        // A song that is heard has no drops but its own hits.
        let mut pool = playing();
        for _ in 0..(30 * 6) {
            pool.hear(&SpectrumFrame::QUIET, None);
            pool.step(1.0 / 30.0);
        }
        assert_eq!(pool.count, 0);
    }

    #[test]
    fn paused_it_glides_to_rest_and_nothing_new_falls() {
        let mut pool = playing();
        for _ in 0..120 {
            pool.step(FRAME);
        }
        pool.hear(&hit(0.9, 0.0, 0.0), None);
        let mut seconds = 0.0;
        let mut flows = Vec::new();
        while !pool.is_at_rest() {
            pool.coast(FRAME);
            seconds += FRAME;
            flows.push(pool.flow);
            assert!(pool.fallen.is_empty(), "no drop falls into a paused pool");
            assert!(seconds < 5.0);
        }
        assert!((seconds - BackgroundAnimator::WIND_DOWN).abs() < 0.05, "at rest after {seconds} s");
        assert!(flows.windows(2).all(|pair| pair[1] >= pair[0]), "the swell slows; it never runs back");
        let last = flows[flows.len() - 1];
        assert_eq!(flows[flows.len() - 20], last, "the swell has stopped before the clock does");
        // And the song picks it up again.
        pool.step(FRAME);
        assert!(!pool.is_at_rest());
    }

    #[test]
    fn a_new_song_splashes() {
        let mut pool = playing();
        pool.splash(Some([0.2, 0.8]));
        let [x, y, radius, push] = pool.fallen[0];
        assert_eq!([x, y], [0.2, 0.8]);
        assert!(radius > WIDE && push > PUSH, "more than a beat's");
        // Its first beat comes a moment later, and has none of its own.
        pool.step(0.1);
        pool.hear(&hit(0.9, 0.0, 0.0), None);
        assert_eq!(pool.count, 1);
    }

    #[test]
    fn the_tray_is_the_window_inside_the_grid() {
        for size in [[300, 600], [600, 600], [940, 600], [1360, 860], [1800, 600]] {
            let aspect = size[0] as f32 / size[1] as f32;
            let [left, top, width, height] = tray(aspect);
            assert!((width / height - aspect).abs() < 1e-4);
            assert!(width.max(height) == SIDE as f32 && left >= 0.0 && top >= 0.0);
            assert!((left * 2.0 + width - SIDE as f32).abs() < 1e-3 && (top * 2.0 + height - SIDE as f32).abs() < 1e-3);
            let uniforms = Pool::default().uniforms([[0.5; 3]; 4], size, [0.0; 4], false);
            let [first_x, first_y, last_x, last_y] = uniforms.edge;
            assert!(first_x >= left - 0.5 && first_y >= top - 0.5 && last_x <= left + width && last_y <= top + height);
            assert!(last_x > first_x && last_y > first_y);
            // Every cell a tilt between two of them looks at is worked out, and none past the grid.
            let part = around(uniforms.edge, SIDE);
            for (from, long, part, span) in [(left, width, part[0], part[2]), (top, height, part[1], part[3])] {
                let looks = [(from - 0.5).floor() - 1.0, (from + long - 0.5).floor() + 2.0].map(|cell| cell.clamp(0.0, SIDE as f32 - 1.0));
                assert!(part as f32 <= looks[0] && (part + span - 1) as f32 >= looks[1] && part + span <= SIDE, "{aspect}: {part}+{span} for {looks:?}");
            }
        }
    }

    #[test]
    fn what_the_shader_is_given_is_finite_and_a_paused_pool_calms_faster() {
        let mut pool = Pool::default();
        for frame in 0..(60 * 30) {
            if frame % 2 == 0 {
                pool.hear(&hit(if frame % 30 == 0 { 1.0 } else { 0.0 }, 0.0, 0.3), Some([0.5, 0.4]));
            }
            pool.step(FRAME);
            pool.take();
        }
        let playing = pool.uniforms([[0.9, 0.2, 0.1]; 4], [1360, 860], [0.3, 0.4, 0.2, 1.0], false);
        let paused = pool.uniforms([[0.9, 0.2, 0.1]; 4], [1360, 860], [0.3, 0.4, 0.2, 1.0], true);
        assert!(bytemuck::cast_slice::<Uniforms, f32>(&[playing]).iter().all(|value| value.is_finite()));
        assert!(paused.wave[1] < playing.wave[1] && playing.wave[1] < 1.0);
        assert!(playing.wave[0] < 0.75, "past that the nine-point scheme blows up");
        assert!((0.0..=1.0).contains(&playing.rocked[3]), "the picture falls within the last tick");
        // The cover is told in window heights: x by the aspect, the radius as it is.
        assert!((playing.cover[0] - 0.3 * 1360.0 / 860.0).abs() < 1e-5 && playing.cover[2] == 0.2 && playing.cover[3] == 1.0);
        assert!((0.3..=1.0).contains(&playing.motion[1]) && (0.5..=1.2).contains(&playing.motion[3]));
    }

    #[test]
    fn the_shader_is_never_given_a_clock_and_nothing_jumps_where_one_comes_round() {
        let numbers = |flow: f64| Pool { flow, ..playing() }.uniforms([[0.5; 3]; 4], [1360, 860], [0.0; 4], false);
        let still = numbers(0.0);
        assert_eq!((still.motion[0], still.wave[3], &still.rocked[..3], still.slid), (1.0, 0.0, &[0.0; 3][..], [0.0; 4]));
        // The room's turn is told as its cosine and its sine.
        let room = |numbers: &Uniforms| numbers.wave[3].atan2(numbers.motion[0]).rem_euclid(std::f32::consts::TAU);
        // From the start, across each one's own seam, and after four days.
        let turn = std::f64::consts::TAU;
        let seams = [0.0, turn / ROCKING[0], turn / TURNING, CELLS / SLIDING[0], CELLS / SLIDING[1], 3.5e5];
        for from in seams.map(|seam: f64| (seam - 1.0).max(0.0)) {
            for step in 0..120 {
                let (a, b) = (numbers(from + f64::from(step) / 60.0), numbers(from + f64::from(step + 1) / 60.0));
                let on = |a: f32, b: f32, round: f32| (b - a + round / 2.0).rem_euclid(round) - round / 2.0;
                let turned = [(room(&a), room(&b), TURNING), (a.rocked[0], b.rocked[0], ROCKING[0]), (a.rocked[2], b.rocked[2], ROCKING[2])];
                for (a, b, pace) in turned {
                    assert!((0.0..=turn as f32).contains(&a) && (on(a, b, turn as f32) - pace as f32 / 60.0).abs() < 1e-5, "from {a} to {b}");
                }
                for ([part, whole], pace) in [0, 2].map(|i| [[a.slid[i], b.slid[i]], [a.slid[i + 1], b.slid[i + 1]]]).into_iter().zip(SLIDING) {
                    assert!((0.0..=1.0).contains(&part[0]) && (0.0..CELLS as f32).contains(&whole[0]) && whole[0].fract() == 0.0);
                    let cells = (part[1] - part[0]) + on(whole[0], whole[1], CELLS as f32);
                    assert!((cells - pace as f32 / 60.0).abs() < 1e-5, "a field slid by {cells} cells in a frame");
                }
            }
        }
    }

    #[test]
    fn the_knobs_change_the_pool_and_never_past_what_it_stays_stable_at() {
        let with = |tuning: Tuning| {
            let mut pool = Pool { tuning, ..playing() };
            pool.hear(&hit(0.9, 0.0, 0.5), None);
            pool.step(FRAME);
            let numbers = pool.uniforms([[0.9, 0.3, 0.2]; 4], [1360, 860], [0.0; 4], false);
            (pool.fallen.first().map_or(0.0, |drop| drop[3]), numbers)
        };
        let (push, plain) = with(Tuning::default());
        let (none, _) = with(Tuning { punch: 0.0, ..Tuning::default() });
        let (hard, _) = with(Tuning { punch: 2.0, ..Tuning::default() });
        assert_eq!((none, hard), (0.0, push * 2.0));
        // A quicker pool ticks more often, and at every pace its waves go as far in a tick.
        let ticks = |speed: f32| Pool { tuning: Tuning { speed, ..Tuning::default() }, ..playing() }.ticks();
        let [slowest, quickest] = [*Tuning::SPEED.start(), *Tuning::SPEED.end()].map(ticks);
        assert!(slowest < ticks(1.0) && ticks(1.0) < quickest);
        assert!(quickest / 30.0 < 12.0, "more ticks than a picture has time for");
        for speed in [*Tuning::SPEED.start(), *Tuning::SPEED.end()] {
            let (_, numbers) = with(Tuning { speed, ..Tuning::default() });
            assert_eq!(numbers.wave[0], STRIDE);
        }
        let (_, dim) = with(Tuning { glow: 0.0, ..Tuning::default() });
        assert!(dim.motion[3] > 0.2 && dim.motion[3] < plain.motion[3]);
        // The lights wear the cover's colours at full strength, however dull it is, and less of them when asked to.
        let (_, grey) = with(Tuning { vividness: 0.5, ..Tuning::default() });
        assert_eq!((plain.colors[0][0], grey.colors[0][0]), (1.0, 1.0));
        assert!((plain.colors[0][2] - 0.2 / 0.9).abs() < 1e-5 && grey.colors[0][2] > plain.colors[0][2] + 0.2, "{:?}", grey.colors[0]);
    }

    #[test]
    fn motion_off_leaves_a_still_pool() {
        let mut pool = playing();
        pool.hear(&hit(0.9, 0.9, 0.9), None);
        pool.step(0.05);
        pool.settle();
        assert_eq!(pool.take(), (0, Vec::new()));
        assert_eq!((pool.glint, pool.swell), (0.0, SWELL));
    }

    #[test]
    fn where_a_drop_lands_is_a_share_of_the_window() {
        let numbers: Vec<f32> = (0..2000).map(scatter).collect();
        assert!(numbers.iter().all(|n| (0.0..1.0).contains(n)));
        let mean = numbers.iter().sum::<f32>() / numbers.len() as f32;
        assert!((mean - 0.5).abs() < 0.05, "spread over the window, not bunched: mean {mean}");
    }
}
