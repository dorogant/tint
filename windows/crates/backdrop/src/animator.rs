//! Port of Sources/Floe/Visualization/BackgroundMotion.swift: one frame's state
//! for the shaders. Names follow the Swift so the two can be read side by side.

use bytemuck::{Pod, Zeroable};
use tint_signal::SpectrumFrame;

pub use crate::beat::{BeatDetector, Pulse, Spring};
use crate::chladni::{PlateMotion, SandStep};

/// How many colours a live background plays with (`CoverColorExtractor.paletteSize`).
pub const PALETTE_SIZE: usize = 5;

/// A colour as red, green and blue, 0…1, encoded as the cover's pixels are (sRGB).
pub type Rgb = [f32; 3];

/// `CoverColorExtractor.shades(of: .fallback)` as the Mac computes it: Tint's own
/// blue and four neighbours, for when there is no cover to take colours from.
/// tests/animator.rs holds these to the values the Mac gave.
pub const FALLBACK_SHADES: [Rgb; PALETTE_SIZE] = [
    [0.32000005, 0.65, 0.99999994],
    [0.0, 0.5097434, 0.8428904],
    [0.605116, 0.7689908, 1.0],
    [0.37641847, 0.5672776, 0.84947467],
    [0.7241442, 0.8660436, 1.0],
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum BackgroundKind {
    #[default]
    Fluid,
    Chladni,
    Beams,
    Rain,
    Highway,
}

impl BackgroundKind {
    /// The Windows frame clock is capped at 30 Hz for both backgrounds.
    pub fn frame_rate(self) -> f32 {
        30.0
    }

    /// Pixels per frame at most. Fluid has no hard edges anywhere, so it gets by
    /// with far fewer than its window has and is filtered up.
    pub fn pixel_budget(self) -> f64 {
        match self {
            BackgroundKind::Fluid => 600_000.0,
            BackgroundKind::Chladni => 1_000_000.0,
            BackgroundKind::Beams | BackgroundKind::Rain | BackgroundKind::Highway => 600_000.0,
        }
    }

    /// The pixels to draw for a view of `points` on a display of `scale`
    /// (`BackgroundRenderer.drawableSize`).
    pub fn drawable_size(self, points: (f64, f64), scale: f64) -> (u32, u32) {
        let area = (points.0 * points.1).max(1.0);
        let minimum = if self == Self::Fluid { 0.5 } else { 0.0 };
        let s = scale.max(1.0).min((self.pixel_budget() / area).sqrt().max(minimum));
        ((points.0 * s).round().max(1.0) as u32, (points.1 * s).round().max(1.0) as u32)
    }
}

/// Everything a live background takes from settings and the cover.
#[derive(Clone, Debug, PartialEq)]
pub struct BackgroundConfiguration {
    pub kind: BackgroundKind,
    /// The cover's colours. Fewer than `PALETTE_SIZE` repeat; none means `FALLBACK_SHADES`.
    pub colors: Vec<Rgb>,
    /// A black-and-white or grey cover: its palette is silver with at most a faint
    /// cast, so Beams play it as clean white stage light on darker, untinted haze.
    pub neutral: bool,
    pub reactivity: f32,
    pub speed: f32,
    pub glow: f32,
    /// How hard kicks move things: Beams' outer beams and Fluid's breath.
    pub punch: f32,
    pub vividness: f32,
    pub beam_count: usize,
    pub strobe: bool,
    /// How soft the light is: 1 as designed, 0 the clearest, 2 a smooth wash.
    pub blur: f32,
    /// Chladni's plate: how large its figures are, 1 as designed.
    pub figure_size: f32,
}

impl Default for BackgroundConfiguration {
    fn default() -> Self {
        BackgroundConfiguration {
            kind: BackgroundKind::Fluid,
            colors: FALLBACK_SHADES.to_vec(),
            neutral: false,
            reactivity: 1.0,
            speed: 1.0,
            glow: 1.0,
            punch: 1.0,
            vividness: 1.0,
            beam_count: 6,
            strobe: false,
            blur: 1.0,
            figure_size: 1.0,
        }
    }
}

/// Matches `FluidUniforms` in shaders/fluid.wgsl, and the Mac's struct float for float.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct FluidUniforms {
    pub colors: [[f32; 4]; PALETTE_SIZE],
    /// Flow clock, energy, glow, fine detail (the highs).
    pub motion: [f32; 4],
    /// Drawable width and height, the bass breath, the ink's body (the mids).
    pub size: [f32; 4],
    /// The blur setting, then spares.
    pub look: [f32; 4],
    /// Per blob: centre x (aspect-scaled), centre y, inverse squared radius, spare.
    /// Precomputed on the CPU so the fragment shader skips 18 sines and 6 divides per pixel.
    pub blobs: [[f32; 4]; FluidUniforms::BLOBS],
}

impl FluidUniforms {
    pub const BLOBS: usize = 6;

    /// Where the blobs are at `flow` on the flow clock, for a picture `aspect` wide to its height.
    pub fn blobs(flow: f32, aspect: f32) -> [[f32; 4]; Self::BLOBS] {
        let t = flow;
        std::array::from_fn(|i| {
            let fi = i as f32;
            let cx = (0.5 + 0.4 * (t * (0.21 + 0.037 * fi) + fi * 2.39).sin()) * aspect;
            let cy = 0.5 + 0.38 * (t * (0.17 + 0.045 * fi) + fi * 1.31 + 1.6).sin();
            let radius = 0.2 + 0.05 * (t * 0.4 + fi * 1.9).sin();
            [cx, cy, 1.0 / (radius * radius), 0.0]
        })
    }

    /// The same moment drawn at another size: the blobs' places depend on the picture's shape.
    pub fn resized(mut self, width: f32, height: f32) -> FluidUniforms {
        self.size[0] = width;
        self.size[1] = height;
        self.blobs = Self::blobs(self.motion[0], width / height.max(1.0));
        self
    }
}

/// The live background's state between frames, apart from the GPU so tests can
/// step it frame by frame: the beat detector, the palette crossfade and each
/// kind's motion. Analysis frames arrive at 30 Hz through `receive`; `step`
/// moves the motion on at whatever rate the display draws. Its clock only
/// moves while it's stepped, so it stops on pause, once `coast` has brought
/// everything to rest.
#[derive(Clone, Debug)]
pub struct BackgroundAnimator {
    configuration: BackgroundConfiguration,
    pulse: Pulse,
    detector: BeatDetector,
    from: [Rgb; PALETTE_SIZE],
    to: [Rgb; PALETTE_SIZE],
    fade: f32,
    /// The palette as drawn now, eased between the old cover's colours and the new.
    colors: [Rgb; PALETTE_SIZE],
    fluid: FluidMotion,
    plate: PlateMotion,
    /// Unscaled display time. f64 keeps it accurate after hours of playback.
    elapsed: f64,
    momentum: f32,
    scene_time: f64,
    /// Seconds into coasting to rest, and the momentum it began with.
    coasted: Option<f32>,
    carried: f32,
}

impl Default for BackgroundAnimator {
    fn default() -> Self {
        BackgroundAnimator {
            configuration: BackgroundConfiguration::default(),
            pulse: Pulse::default(),
            detector: BeatDetector::new(),
            from: [[0.0; 3]; PALETTE_SIZE],
            to: [[0.0; 3]; PALETTE_SIZE],
            fade: 1.0,
            colors: [[0.0; 3]; PALETTE_SIZE],
            fluid: FluidMotion::default(),
            plate: PlateMotion::default(),
            elapsed: 0.0,
            momentum: 1.0,
            scene_time: 0.0,
            coasted: None,
            carried: 1.0,
        }
    }
}

impl BackgroundAnimator {
    pub const CROSSFADE: f32 = 1.6;
    /// How long what drifts takes to stop after a pause. Its pace falls as the
    /// square of the time left, so it covers a third of what it would have and
    /// arrives without a jolt.
    pub const GLIDE: f32 = 1.4;
    /// How long a pause is given before the clock stops: the glide, and then
    /// the slowest of what is still settling in any kind (Beams' heads swinging
    /// in on their springs, 0.8 s; the afterglow of a lightning strike, 1.5 s).
    pub const WIND_DOWN: f32 = 2.2;
    /// The analysis rate, which is the detector's time step whatever the display does.
    pub const ANALYSIS_INTERVAL: f32 = 1.0 / 30.0;

    pub fn new() -> Self {
        Self::default()
    }

    pub fn configuration(&self) -> &BackgroundConfiguration {
        &self.configuration
    }

    pub fn pulse(&self) -> Pulse {
        self.pulse
    }

    /// The palette as drawn now.
    pub fn colors(&self) -> &[Rgb; PALETTE_SIZE] {
        &self.colors
    }

    pub fn fluid(&self) -> &FluidMotion {
        &self.fluid
    }

    pub fn elapsed(&self) -> f64 {
        self.elapsed
    }

    /// The share of its pace everything that travels keeps: 1 while a song
    /// plays, running out to 0 after a pause, and back within half a second of
    /// the song going on.
    pub fn momentum(&self) -> f32 {
        self.momentum
    }

    /// Running changes crossfade the palette; paused ones (and reduced motion) apply at once.
    pub fn configure(&mut self, configuration: BackgroundConfiguration, animated: bool) {
        let target = Self::prepare(&configuration.colors, configuration.vividness);
        if self.configuration.kind != configuration.kind {
            self.plate = PlateMotion::default();
        }
        self.configuration = configuration;
        if target == self.to {
            if !animated {
                self.settle();
            }
            return;
        }
        self.from = if animated { self.colors } else { target };
        self.to = target;
        self.fade = if animated { 0.0 } else { 1.0 };
        self.blend();
    }

    /// Finishes a crossfade at once; true if one was under way.
    pub fn settle(&mut self) -> bool {
        if self.fade >= 1.0 {
            return false;
        }
        self.fade = 1.0;
        self.blend();
        true
    }

    /// True once `coast` has run its course: nothing is moving and the clock can stop.
    pub fn is_at_rest(&self) -> bool {
        self.coasted.unwrap_or(0.0) >= Self::WIND_DOWN
    }

    /// One new analysis frame. Hits are read here, exactly once each.
    pub fn receive(&mut self, frame: &SpectrumFrame) {
        self.coasted = None;
        self.pulse = self.detector.update(frame, Self::ANALYSIS_INTERVAL);
        match self.configuration.kind {
            BackgroundKind::Fluid => self.fluid.receive(&self.pulse, &self.configuration),
            BackgroundKind::Chladni => self.plate.receive(frame, self.pulse, &self.configuration),
            _ => (),
        }
    }

    /// Moves everything on by `dt` seconds of display time, with the song playing.
    pub fn step(&mut self, dt: f32) {
        let dt = dt.max(0.0).min(0.1);
        self.coasted = None;
        // After a pause the drift picks up at once and is at full pace in half a second.
        if self.momentum < 1.0 {
            self.momentum += (1.0 - self.momentum) * BeatDetector::rate(dt, 0.15);
            if self.momentum > 0.995 {
                self.momentum = 1.0;
            }
        }
        self.advance_motion(dt);
    }

    /// Moves everything on by `dt` seconds after the song was paused. Stopping
    /// the clock where it stood froze the picture in the middle of a movement.
    /// Now it keeps the light the song had given it and loses its pace with
    /// `momentum`: the ink glides to a stop, and what a hit had started dies
    /// away in its own time. `is_at_rest` says when it is over.
    pub fn coast(&mut self, dt: f32) {
        let dt = dt.max(0.0).min(0.1);
        if self.coasted.is_none() {
            self.carried = self.momentum;
        }
        let coasted = (self.coasted.unwrap_or(0.0) + dt).min(Self::WIND_DOWN);
        self.coasted = Some(coasted);
        let left = (1.0 - coasted / Self::GLIDE).max(0.0);
        self.momentum = self.carried * left * left;
        self.advance_motion(dt);
    }

    /// Swift's private `move(by:)`; `move` is a keyword here.
    fn advance_motion(&mut self, dt: f32) {
        self.elapsed += f64::from(dt);
        if self.fade < 1.0 {
            self.fade = (self.fade + dt / Self::CROSSFADE).min(1.0);
            self.blend();
        }
        match self.configuration.kind {
            BackgroundKind::Fluid => self.fluid.step(dt, &self.pulse, &self.configuration, self.momentum),
            BackgroundKind::Chladni if self.coasted.is_none() => self.plate.step(dt, self.configuration.reactivity),
            BackgroundKind::Chladni => {}
            _ => self.scene_time += f64::from(dt * self.configuration.speed * self.momentum * (0.65 + self.pulse.bass * self.configuration.reactivity)),
        }
    }

    pub(crate) fn scene_uniforms(&self, width: f32, height: f32) -> [[f32; 4]; 7] {
        let mut data = [[0.0; 4]; 7];
        data[..5].copy_from_slice(&self.colors.map(|[red, green, blue]| [red, green, blue, 1.0]));
        let gain = self.configuration.reactivity;
        data[5] = [self.scene_time as f32, self.pulse.bass * gain, self.pulse.mid * gain, self.pulse.high * gain];
        data[6] = [width / height.max(1.0), self.configuration.glow, self.configuration.beam_count.clamp(2, 12) as f32,
            match self.configuration.kind { BackgroundKind::Beams => 0.0, BackgroundKind::Rain => 1.0, _ => 2.0 }];
        data
    }

    /// One analysis frame and `dt` of motion, as tests and a 30 Hz display see it.
    pub fn advance(&mut self, dt: f32, frame: &SpectrumFrame) {
        self.receive(frame);
        self.step(dt);
    }

    /// Updates `colors` for the crossfade's progress. Each slot turns at its own
    /// moment, so the ink changes colour blob by blob instead of every colour
    /// passing through grey together.
    fn blend(&mut self) {
        let fade = self.fade;
        for i in 0..PALETTE_SIZE {
            let x = ((fade - i as f32 * 0.12) / 0.52).max(0.0).min(1.0);
            let share = x * x * (3.0 - 2.0 * x);
            for c in 0..3 {
                self.colors[i][c] = self.from[i][c] + (self.to[i][c] - self.from[i][c]) * share;
            }
        }
    }

    pub fn fluid_uniforms(&self, width: f32, height: f32) -> FluidUniforms {
        let t = self.fluid.flow;
        let aspect = width / height.max(1.0);
        FluidUniforms {
            colors: self.colors.map(|c| [c[0], c[1], c[2], 1.0]),
            motion: [t, (self.pulse.energy * self.configuration.reactivity).min(1.0), self.fluid.glow, self.fluid.detail],
            size: [width, height, self.fluid.breath.position, self.fluid.body],
            look: [self.configuration.blur, 0.0, 0.0, 0.0],
            blobs: FluidUniforms::blobs(t, aspect),
        }
    }

    pub fn sand_step(&self, width: f32, height: f32, dt: f32, count: u32) -> SandStep {
        self.plate.uniforms(&self.configuration, width / height.max(1.0), dt, count, self.momentum)
    }

    pub(crate) fn sand_light(&self) -> (f32, f32) {
        (self.plate.energy, if self.coasted.is_none() { self.plate.glint } else { 0.0 })
    }

    /// Vividness pushes each colour away from (or toward) its own grey.
    fn prepare(colors: &[Rgb], vividness: f32) -> [Rgb; PALETTE_SIZE] {
        let source: &[Rgb] = if colors.is_empty() { &FALLBACK_SHADES } else { colors };
        std::array::from_fn(|i| {
            let rgb = source[i % source.len()];
            let grey = rgb[0] * 0.2126 + rgb[1] * 0.7152 + rgb[2] * 0.0722;
            rgb.map(|c| (grey + (c - grey) * vividness).max(0.0).min(1.0))
        })
    }
}

/// Fluid: ink in water that moves only as the music does. The current's pace
/// follows the song's loudness over a couple of seconds, so it never lurches;
/// the bass breathes the whole field in from the centre and out again (kicks
/// make it swell, never jolt); kicks and energy brighten the glow on the
/// brightest ink; vocals fill the ink out and the highs bring up fine strands.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FluidMotion {
    flow: f32,
    glow: f32,
    breath: Spring,
    body: f32,
    detail: f32,
    pace: f32,
    swell: f32,
}

impl FluidMotion {
    pub fn flow(&self) -> f32 {
        self.flow
    }

    pub fn glow(&self) -> f32 {
        self.glow
    }

    /// The bass breath: 0 at rest, about 1 on a full kick.
    pub fn breath(&self) -> Spring {
        self.breath
    }

    /// The voice or lead, filling the ink.
    pub fn body(&self) -> f32 {
        self.body
    }

    /// The highs, sharpening the strands.
    pub fn detail(&self) -> f32 {
        self.detail
    }

    pub fn receive(&mut self, pulse: &Pulse, configuration: &BackgroundConfiguration) {
        if pulse.kick > 0.0 {
            self.swell = self.swell.max((pulse.kick * configuration.reactivity).min(1.2));
        }
    }

    pub fn step(&mut self, dt: f32, pulse: &Pulse, configuration: &BackgroundConfiguration, momentum: f32) {
        let react = configuration.reactivity;
        self.pace += (pulse.energy - self.pace) * BeatDetector::rate(dt, 1.5);
        self.flow += dt * momentum * configuration.speed * (0.35 + 0.65 * (self.pace * react).min(1.0));
        self.swell *= (-dt / 0.3).exp();
        // Critically damped: the field swells and settles without wobbling.
        let depth = configuration.punch * react * (0.45 * pulse.bass + 0.7 * self.swell);
        self.breath.step(depth.min(1.5), 1.3, 1.0, dt, f32::INFINITY);
        let target = configuration.glow * (react * (0.3 * pulse.energy + 0.45 * self.swell + 0.15 * pulse.bass)).min(1.4);
        self.glow += (target - self.glow) * BeatDetector::rate(dt, if target > self.glow { 0.08 } else { 0.4 });
        self.body += ((pulse.lead * react).min(1.0) - self.body) * BeatDetector::rate(dt, 0.4);
        self.detail += ((pulse.high * react).min(1.0) - self.detail) * BeatDetector::rate(dt, 0.3);
    }
}
