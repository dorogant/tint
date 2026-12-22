//! The Mac's Sources/Floe/Visualization/BackgroundMotion.swift: one frame's state
//! for the shaders. Names follow the Swift so the two can be read side by side.

use bytemuck::{Pod, Zeroable};

use crate::beams::{BeamRig, BeamUniforms};
use crate::beat::{BeatDetector, Pulse, SWIFT_PI, Spring};
use crate::frame::{MusicalTheme, Section, SpectrumFrame};
use crate::rain::{DefocusUniforms, HighwayMotion, HighwayScene, HighwayUniforms, LAMPS, RainMotion, RainPaneUniforms, RainUniforms};

/// How many colours a live background plays with (`CoverColorExtractor.paletteSize`).
pub const PALETTE_SIZE: usize = 5;

/// A colour as red, green and blue, 0…1, encoded as the cover's pixels are (sRGB).
pub type Rgb = [f32; 3];

/// `CoverColorExtractor.shades(of: .fallback)` as the Mac computes it: Tint's own
/// blue and four neighbours, for when there is no cover to take colours from.
pub const FALLBACK_SHADES: [Rgb; PALETTE_SIZE] = [
    [0.32000005, 0.65, 0.99999994],
    [0.0, 0.5097434, 0.8428904],
    [0.605116, 0.7689908, 1.0],
    [0.37641847, 0.5672776, 0.84947467],
    [0.7241442, 0.8660436, 1.0],
];

/// The backgrounds that came from the Mac, and Prism. Of that one and of Chladni only the clock, the
/// colours and the beat are kept here; the glass and the plate are with the passes that draw them
/// (rune/src/backdrop).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BackgroundKind {
    #[default]
    Fluid,
    Chladni,
    Beams,
    Rain,
    Highway,
    Prism,
}

impl BackgroundKind {
    /// Frames a second (`BackgroundRenderer.frameRate`). Beams' punches and
    /// wobbles need every refresh up to 60 Hz; Fluid only drifts and swells, so
    /// half that looks the same at half the cost. A drop running down Rain's
    /// pane covers a cell (0.45 of the height) in as little as half a second:
    /// 28 points a frame at 30 Hz in a 950-point window. Highway's pane is
    /// Rain's; its street is drawn at every other frame.
    pub fn frame_rate(self) -> f32 {
        if self == BackgroundKind::Fluid { 30.0 } else { 60.0 }
    }

    /// Pixels per frame at most (`BackgroundRenderer.pixelBudget`): a large
    /// window draws Beams at about one pixel per point, a small one at full
    /// scale. The shaders pre-filter every line for the pixel size they get, so
    /// the upscale stays smooth. Fluid has no hard edges anywhere, so it gets by
    /// with far fewer. Rain's drops are small and round, and their rims are a
    /// few pixels wide.
    pub fn pixel_budget(self) -> f64 {
        match self {
            BackgroundKind::Fluid => 600_000.0,
            BackgroundKind::Chladni => 1_500_000.0,
            BackgroundKind::Beams => 1_600_000.0,
            BackgroundKind::Rain => 1_000_000.0,
            BackgroundKind::Highway => 750_000.0,
            // Enough under its rough glass: with 1.3 million its seams were no sharper and it took a third longer.
            BackgroundKind::Prism => 1_000_000.0,
        }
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
    /// How hard kicks move things: Beams' outer beams, Fluid's breath, Rain's
    /// heavy drops and the pane's shiver, Highway's tail lamps.
    pub punch: f32,
    pub vividness: f32,
    /// Heads on Beams' truss, 4 to 8 in the Mac's settings; 1 to 8 are drawn.
    pub beam_count: usize,
    /// Opt-in: Beams' beat-synced flashes, never more than three a second; for
    /// Rain and Highway, lightning, which strikes far less often.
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
    theme: MusicalTheme,
    /// Where the phrase that plays takes every picture, and how far it has got.
    destination: [f32; 4],
    motif: [f32; 4],
    from: [Rgb; PALETTE_SIZE],
    to: [Rgb; PALETTE_SIZE],
    fade: f32,
    /// The palette as drawn now, eased between the old cover's colours and the new.
    colors: [Rgb; PALETTE_SIZE],
    fluid: FluidMotion,
    beams: BeamRig,
    rain: RainMotion,
    highway: HighwayMotion,
    /// Unscaled display time. f64 keeps the street's 25 ms reuse window
    /// accurate after hours of playback.
    elapsed: f64,
    momentum: f32,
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
            theme: MusicalTheme::NONE,
            destination: [0.0; 4],
            motif: [0.0; 4],
            from: [[0.0; 3]; PALETTE_SIZE],
            to: [[0.0; 3]; PALETTE_SIZE],
            fade: 1.0,
            colors: [[0.0; 3]; PALETTE_SIZE],
            fluid: FluidMotion::default(),
            beams: BeamRig::default(),
            rain: RainMotion::default(),
            highway: HighwayMotion::default(),
            elapsed: 0.0,
            momentum: 1.0,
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

    /// The phrase that is playing, eased in: a direction (x and y, one of twelve round a circle),
    /// how sure it is (0 for none, 0.36 for one heard for the first time, 0.85 for one that came
    /// back) and that much of 1 in a chorus, -1 in a verse. A phrase has the same every time it
    /// comes, so each picture takes its pose and its colours from it.
    pub fn motif(&self) -> [f32; 4] {
        self.motif
    }

    /// The palette as drawn now.
    pub fn colors(&self) -> &[Rgb; PALETTE_SIZE] {
        &self.colors
    }

    pub fn fluid(&self) -> &FluidMotion {
        &self.fluid
    }

    pub fn beams(&self) -> &BeamRig {
        &self.beams
    }

    /// Rain's pane, which Highway has too.
    pub fn rain(&self) -> &RainMotion {
        &self.rain
    }

    pub fn highway(&self) -> &HighwayMotion {
        &self.highway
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
        if frame.cut {
            // Keep the scene in place. A new song or seek must earn its
            // own contrast, rhythm and pitch history.
            self.detector = BeatDetector::new();
            self.motif = [0.0; 4];
            if self.configuration.kind == BackgroundKind::Beams {
                self.beams.forget_phrase();
            }
        }
        self.pulse = self.detector.update(frame, Self::ANALYSIS_INTERVAL);
        let theme = frame.layers.theme;
        if self.theme != theme {
            self.theme = theme;
            let (sine, cosine) = ((f32::from(theme.motif) - 1.0) * (SWIFT_PI / 6.0)).sin_cos();
            let strength = match (theme.motif, theme.lag_blocks) {
                (0, _) => 0.0,
                (_, 0) => 0.36,
                _ => 0.85,
            };
            let opening = match theme.section {
                Section::Chorus => 1.0,
                Section::Verse => -1.0,
                Section::Unknown => 0.0,
            };
            self.destination = [cosine, sine, 1.0, opening].map(|part| part * strength);
        }
        match self.configuration.kind {
            BackgroundKind::Fluid => self.fluid.receive(&self.pulse, &self.configuration),
            BackgroundKind::Beams => self.beams.receive(&self.pulse, &self.configuration),
            BackgroundKind::Rain => self.rain.receive(&self.pulse, &self.configuration),
            BackgroundKind::Highway => {
                // The same pane as Rain, with a road beyond it.
                self.rain.receive(&self.pulse, &self.configuration);
                self.highway.receive(&self.pulse, &self.configuration);
            }
            BackgroundKind::Chladni | BackgroundKind::Prism => {}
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
    /// `momentum`: the ink, the rain and the traffic glide to a stop, the beams'
    /// clock runs out and their heads swing in on their springs. What a hit had
    /// started (a flash, a kick's glow, the pane shaking) dies away in its own
    /// time, and no new one starts. `is_at_rest` says when it is over.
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
        let (react, share) = (self.configuration.reactivity.min(1.0), BeatDetector::rate(dt * self.momentum, 0.85));
        for (now, target) in self.motif.iter_mut().zip(self.destination) {
            *now += (target * react - *now) * share;
        }
        if self.fade < 1.0 {
            self.fade = (self.fade + dt / Self::CROSSFADE).min(1.0);
            self.blend();
        }
        match self.configuration.kind {
            BackgroundKind::Fluid => self.fluid.step(dt, &self.pulse, &self.configuration, self.momentum),
            BackgroundKind::Chladni | BackgroundKind::Prism => {}
            BackgroundKind::Beams => self.beams.step(dt, &self.configuration, self.momentum, self.motif),
            BackgroundKind::Rain => self.rain.step(dt, &self.pulse, &self.configuration, self.momentum),
            BackgroundKind::Highway => {
                self.rain.step(dt, &self.pulse, &self.configuration, self.momentum);
                self.highway.step(dt, &self.pulse, &self.configuration, self.rain.clock(), self.momentum);
            }
        }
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

    /// A colour turned toward the ones the phrase that is playing goes by, so that it comes back in its own.
    pub fn theme_tint(&self, color: Rgb) -> Rgb {
        let [x, y, z, w] = self.motif;
        let first = (z + x) / 3.0;
        let second = (z - 0.5 * x + 0.8660254 * y) / 3.0;
        let third = z - first - second;
        let share = 0.72 + 0.2 * w;
        std::array::from_fn(|c| {
            let tint = first * self.colors[0][c] + second * self.colors[1][c] + third * self.colors[2][c];
            color[c] + (tint - color[c] * z) * share
        })
    }

    pub fn fluid_uniforms(&self, width: f32, height: f32) -> FluidUniforms {
        let t = self.fluid.flow;
        let aspect = width / height.max(1.0);
        let [x, y, known, chorus] = self.motif;
        let blobs = std::array::from_fn(|i| {
            let fi = i as f32;
            let cx = (0.5 + (0.4 + 0.055 * self.fluid.width) * (t * (0.21 + 0.037 * fi) + fi * 2.39).sin()) * aspect;
            // Opposing currents follow a rising and falling line. A chord
            // opens the pools into one another without speeding up time.
            let bend = if i % 2 == 0 { self.fluid.contour } else { -self.fluid.contour };
            let cy = 0.5 + 0.38 * (t * (0.17 + 0.045 * fi) + fi * 1.31 + 1.6 + 0.45 * bend).sin();
            let radius = 0.2 + 0.05 * (t * 0.4 + fi * 1.9).sin() + 0.04 * self.fluid.harmony + 0.026 * chorus;
            let (sine, cosine) = (fi * 2.39).sin_cos();
            let turn = [x * cosine - y * sine, y * cosine + x * sine];
            let reach = 0.32 + 0.06 * chorus;
            let anchor = [(0.5 * known + turn[0] * reach) * aspect, 0.5 * known + turn[1] * reach];
            let free = 1.0 - 0.63 * known;
            [cx * free + 0.63 * anchor[0], cy * free + 0.63 * anchor[1], 1.0 / (radius * radius), 0.0]
        });
        FluidUniforms {
            colors: self.colors.map(|c| [c[0], c[1], c[2], 1.0]),
            motion: [t, (self.pulse.energy * self.configuration.reactivity).min(1.0), self.fluid.glow, self.fluid.detail],
            size: [width, height, self.fluid.breath.position, self.fluid.body],
            look: [self.configuration.blur, 0.0, 0.0, 0.0],
            blobs,
        }
    }

    pub fn beam_uniforms(&self, width: f32, height: f32) -> BeamUniforms {
        let configuration = &self.configuration;
        let count = configuration.beam_count.max(1).min(BeamRig::MAXIMUM_HEADS);
        let palette = &self.colors;
        // Paired from the palette being faded to, so a crossfade can't swap a pair midway.
        let pair = self.beams.color_pair(&self.to);
        let (heads, tints) = self.beams.heads(count, palette, pair);
        let average = Self::average(palette);
        // The vocal colour: the cover's accent, softened toward the whole palette;
        // nearly grey for a neutral cover, so silver light isn't muddied.
        let mut haze: Rgb = std::array::from_fn(|c| palette[0][c] * 0.6 + average[c] * 0.4);
        if configuration.neutral {
            let grey = Self::luma(haze);
            haze = haze.map(|c| c * 0.3 + grey * 0.7);
        }
        let fill = (self.beams.haze_fill() * configuration.reactivity).min(1.2) * if configuration.neutral { 0.7 } else { 1.0 };
        let aspect = width / height.max(1.0);
        let inv_count = aspect / count as f32;
        let geometry = std::array::from_fn(|i| {
            let s = tints[i][3];
            [(i as f32 + 0.5) * inv_count, s, -(1.0 - s * s).max(0.0).sqrt(), 0.0]
        });
        let (floor_heads, floor_tints) = self.beams.floor_heads(count, palette, pair, aspect);
        BeamUniforms {
            colors: palette.map(|c| [c[0], c[1], c[2], 1.0]),
            motion: [self.beams.haze(), fill, if configuration.strobe { self.beams.flash() } else { 0.0 }, configuration.glow],
            size: [width, height, count as f32, (2 * BeamRig::floor_pairs(count)) as f32],
            haze: [haze[0], haze[1], haze[2], if configuration.neutral { 1.0 } else { 0.0 }],
            average: [average[0], average[1], average[2], configuration.blur],
            heads,
            tints,
            geometry,
            floor_heads,
            floor_tints,
        }
    }

    pub fn rain_pane_uniforms(&self, width: f32, height: f32) -> RainPaneUniforms {
        let (rain, configuration) = (&self.rain, &self.configuration);
        RainPaneUniforms {
            motion: [rain.clock(), rain.running(), rain.amount(), rain.jolt().position],
            size: [width, height, configuration.glow * (0.035 + 0.05 * rain.lead() + 0.03 * rain.thump()), 0.0],
            light: [rain.glint(), if configuration.strobe { rain.flash() } else { 0.0 }, configuration.blur, 0.0],
            kicks: *rain.kicks(),
        }
    }

    pub fn rain_uniforms(&self, width: f32, height: f32) -> RainUniforms {
        let rain = &self.rain;
        let aspect = width / height.max(1.0);
        // Pale covers keep their hue but not their lightness, or ten lamps of them wash the pane out
        // (on the Mac a sea-blue cover averaged 0.23 in luma, over the 0.2 that keeps text readable).
        let light: [Rgb; PALETTE_SIZE] = std::array::from_fn(|i| {
            let color = self.colors[i];
            Self::linear_light(if i % 2 == 0 { self.theme_tint(color) } else { color }, 0.25)
        });
        let mut average = light[0];
        for color in &light[1..] {
            average = [average[0] + color[0], average[1] + color[1], average[2] + color[2]];
        }
        let average = average.map(|c| c / 5.0);
        let glow = self.configuration.glow;
        let lamps = std::array::from_fn(|i| {
            let l = LAMPS[i];
            // A few of them are cars: they cross the street and come round again.
            let span = aspect * 1.2;
            let mut x = (l.x * span + rain.clock() * l.drive) % span;
            if x < 0.0 {
                x += span;
            }
            [x - 0.1 * aspect, l.y, l.tall, 0.0]
        });
        let tints = std::array::from_fn(|i| {
            let l = LAMPS[i];
            let color = light[i % 5];
            // Let the distant lamps follow stereo backing while the nearer
            // ones answer the kick. One in five still follows the lead.
            let pitch = if i < 5 { -rain.contour() } else { rain.contour() };
            let level = 0.5 + rain.lead() * (if i % 5 == 2 { 0.8 } else { 0.35 }) + 0.22 * pitch
                + (if i < 5 { 0.7 * rain.thump() } else { 0.14 * rain.width() })
                + 0.2 * (rain.clock() * l.rate + i as f32).sin();
            let scale = level * l.level * glow;
            [color[0] * scale, color[1] * scale, color[2] * scale, 0.0]
        });
        RainUniforms {
            pane: self.rain_pane_uniforms(width, height),
            colors: light.map(|c| [c[0], c[1], c[2], 1.0]),
            pale: [average[0] * 0.5 + 0.5, average[1] * 0.5 + 0.5, average[2] * 0.5 + 0.5, 0.0],
            lamps,
            tints,
        }
    }

    pub fn highway_uniforms(&self, width: f32, height: f32) -> HighwayUniforms {
        let light = |c: Rgb, cap: f32| {
            let l = Self::linear_light(c, cap);
            [l[0], l[1], l[2], 1.0]
        };
        let blend = |a: Rgb, b: Rgb, share: f32| -> Rgb { std::array::from_fn(|c| a[c] + (b[c] - a[c]) * share) };
        // A poster's ink: the colour pushed well away from its own grey, so a pale cover's hoarding isn't a grey box.
        let vivid = |c: Rgb| -> Rgb {
            let grey = Self::luma(c);
            c.map(|channel| (grey + (channel - grey) * 2.4).max(0.0).min(1.0))
        };
        let accent = self.theme_tint(self.colors[0]);
        let average = Self::average(&self.colors);
        // Head lamps stay white and tail lamps red, or it stops being a road. The
        // road's own lamps are sodium, a third turned to the cover's colour, and the
        // sky takes its glow from them; the hoarding is the cover's colours alone.
        HighwayUniforms {
            colors: [
                light(blend([1.0, 0.97, 0.9], average, 0.12), 1.0),
                light(blend([1.0, 0.1, 0.05], accent, 0.15), 1.0),
                light(blend([1.0, 0.68, 0.36], accent, 0.35), 0.8),
                light([1.0, 0.6, 0.1], 1.0),
                light(vivid(accent), 0.4),
                light(vivid(self.colors[1]), 0.4),
            ],
            motion: [self.rain.clock(), self.highway.level(), self.highway.brake(), self.highway.beacon()],
            // The root of the glow setting: taken whole, 200% put so much light in the lamps that
            // what the wet glass spread of it lay over the whole frame as a brown haze.
            size: [width, height, self.configuration.glow.sqrt(), 0.0],
            cars: *self.highway.cars(),
        }
    }

    /// How far out of focus the street is drawn, as a share of the picture's
    /// height: the blur setting, where 1 is a car that is still a car.
    /// Never quite sharp: with the pane clear a lamp still wants a little body, or it is a dot.
    pub fn defocus(&self) -> f32 {
        0.0045 + 0.0065 * self.configuration.blur.powf(1.4)
    }

    /// Highway's four passes for a drawable of `width` by `height`, as
    /// `encodeHighway` and `encodeStreet` put them together on the Mac.
    pub fn highway_scene(&self, width: f32, height: f32) -> HighwayScene {
        let (street_width, street_height) = HighwayScene::street_size(width as u32, height as u32);
        let aspect = width / height.max(1.0);
        HighwayScene {
            street: self.highway_uniforms(street_width as f32, street_height as f32),
            pane: self.rain_pane_uniforms(width, height),
            // The near blur reads a smaller copy the more it spreads: its taps stand further apart then,
            // and must each take in the ground up to the next. With the pane clear they are close, and
            // a copy that small would only blunt the street.
            near: DefocusUniforms {
                spread: [self.defocus(), aspect, 32.0, (0.3 + 0.7 * self.configuration.blur).min(1.0)],
                shape: [0.0; 4],
            },
            // The far one is a sixteenth of the pixels, so it can afford every tap. It reads the picture
            // at a quarter of its size: with the pane clear (Blur at 0) a lamp is still a point in the
            // soft picture, and read at full size the far one drew it 64 times over, a disc of dots.
            far: DefocusUniforms { spread: [0.085, aspect, 64.0, 2.0], shape: [1.0, 0.0, 0.0, 0.0] },
        }
    }

    /// Swift's `palette.reduce(.zero, +) / Float(palette.count)`, added up in its order.
    fn average(palette: &[Rgb; PALETTE_SIZE]) -> Rgb {
        let mut sum = [0.0f32; 3];
        for color in palette {
            sum = [sum[0] + color[0], sum[1] + color[1], sum[2] + color[2]];
        }
        sum.map(|c| c / PALETTE_SIZE as f32)
    }

    fn luma(c: Rgb) -> f32 {
        c[0] * 0.2126 + c[1] * 0.7152 + c[2] * 0.0722
    }

    /// As linear light, and no brighter than `cap`: a pale cover keeps its hue, not its lightness.
    fn linear_light(c: Rgb, cap: f32) -> Rgb {
        let l = c.map(|channel| channel.powf(2.2));
        let scale = (cap / Self::luma(l).max(0.01)).min(1.0);
        l.map(|channel| channel * scale)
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
    contour: f32,
    harmony: f32,
    width: f32,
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

    /// The melody's height and the chords under it.
    pub fn contour(&self) -> f32 {
        self.contour
    }

    pub fn harmony(&self) -> f32 {
        self.harmony
    }

    /// Stereo spread moves the pools apart without changing the flow clock.
    pub fn width(&self) -> f32 {
        self.width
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
        self.body += ((pulse.lead * react).min(1.0) - self.body) * BeatDetector::rate(dt, 0.2);
        self.contour += (pulse.contour * react.min(1.0) - self.contour) * BeatDetector::rate(dt * momentum, 0.08);
        self.harmony += ((pulse.harmony * react).min(1.0) - self.harmony) * BeatDetector::rate(dt * momentum, 0.42);
        self.width += ((pulse.width * react).min(1.0) - self.width) * BeatDetector::rate(dt, 0.45);
        self.detail += ((pulse.high * react).min(1.0) - self.detail) * BeatDetector::rate(dt, 0.3);
    }
}
