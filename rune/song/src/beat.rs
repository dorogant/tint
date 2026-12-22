//! The Mac's Sources/Floe/Visualization/BeatDetector.swift, name for name.

use crate::frame::{BANDS, SpectrumFrame};

/// What a phrase turned into on this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Change {
    #[default]
    None,
    Breakdown,
    Drop,
    Instrumentation,
}

/// What the backgrounds react to, all 0…1 unless noted.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pulse {
    /// A kick strong enough to count as a beat, at most three a second, so
    /// beat-synced flashes stay within WCAG 2.3.1; otherwise 0.
    pub beat: f32,
    /// This frame's hits, 0 when none: in the bass, the mids and the highs.
    pub kick: f32,
    pub snare: f32,
    pub hat: f32,
    /// Smoothed loudness.
    pub energy: f32,
    /// Loudness against the last few seconds: low in a breakdown, high on a drop.
    pub lift: f32,
    /// Each layer's envelope (see `MusicLayers`).
    pub bass: f32,
    pub low_mid: f32,
    pub mid: f32,
    pub high: f32,
    pub lead: f32,
    pub width: f32,
    /// Its height, -1 to 1.
    pub contour: f32,
    pub harmony: f32,
    /// How grainy the sound is, how busy the drums are, and how far it has built up.
    pub texture: f32,
    pub groove: f32,
    pub build: f32,
    /// One analysis tick, not a persistent label for a verse or chorus.
    pub change: Change,
    /// The song's beat clock (beats; the fraction is the phase), its tempo in
    /// BPM (0 until locked) and how steady the pulse is.
    pub beats: f32,
    pub tempo: f32,
    pub confidence: f32,
}

impl Default for Pulse {
    fn default() -> Self {
        Pulse {
            beat: 0.0,
            kick: 0.0,
            snare: 0.0,
            hat: 0.0,
            energy: 0.0,
            lift: 0.5,
            bass: 0.0,
            low_mid: 0.0,
            mid: 0.0,
            high: 0.0,
            lead: 0.0,
            width: 0.0,
            contour: 0.0,
            harmony: 0.0,
            texture: 0.0,
            groove: 0.0,
            build: 0.0,
            change: Change::None,
            beats: 0.0,
            tempo: 0.0,
            confidence: 0.0,
        }
    }
}

/// Turns analysis frames into what the live backgrounds react to. Fed once per
/// analysis frame (30 Hz), never per drawn frame, so no hit counts twice.
#[derive(Clone, Debug)]
pub struct BeatDetector {
    pulse: Pulse,
    since_beat: f32,
    fast: f32,
    slow: f32,
    rhythm: f32,
    age: f32,
    phrasing: Phrasing,
}

impl Default for BeatDetector {
    fn default() -> Self {
        BeatDetector { pulse: Pulse::default(), since_beat: 1.0, fast: 0.0, slow: 0.0, rhythm: 0.0, age: 0.0, phrasing: Phrasing::NEW }
    }
}

impl BeatDetector {
    /// At most three beats a second, so beat-synced flashes stay within WCAG 2.3.1.
    pub const MINIMUM_INTERVAL: f32 = 0.34;

    pub fn new() -> Self {
        Self::default()
    }

    pub fn pulse(&self) -> Pulse {
        self.pulse
    }

    pub fn update(&mut self, frame: &SpectrumFrame, dt: f32) -> Pulse {
        let dt = dt.max(0.001).min(0.25);
        let layers = &frame.layers;
        self.since_beat += dt;
        // A syncopated kick can move the picture without shifting the
        // beat clock or stealing the next on-grid flash.
        let offset = (layers.beats - layers.beats.round()).abs();
        let offbeat = if layers.tempo > 0.0 { layers.confidence * Self::smoothstep(0.12, 0.3, offset) } else { 0.0 };
        let grid_kick = layers.kick * (1.0 - 0.85 * offbeat);
        let accent = Self::smoothstep(0.32, 0.8, layers.kick);
        self.pulse.kick = layers.kick * (1.0 - offbeat * (0.65 - 0.55 * accent));
        self.pulse.snare = layers.snare;
        self.pulse.hat = layers.hat;
        self.pulse.beat = 0.0;
        if grid_kick > 0.3 && self.since_beat >= Self::MINIMUM_INTERVAL {
            self.pulse.beat = grid_kick;
            self.since_beat = 0.0;
        }

        // Preserve the difference between quiet and loud. Give sparse solos
        // and quieter masters a little motion even when few bands light up.
        // Added up in band order, as Swift's `reduce(0, +)` does, so both get the same sum.
        let absolute = frame.bands.iter().fold(0.0f32, |sum, band| sum + band) / BANDS as f32;
        let loudness = absolute.max(0.7 * layers.activity);
        self.fast += (loudness - self.fast) * Self::rate(dt, 0.25);
        self.pulse.energy = ((self.fast - 0.12) * 1.9).max(0.0).min(1.0);

        // A drum return can lift a passage even at the same mastering level.
        // Learn the opening quickly so the start of every song isn't a drop.
        self.rhythm = (self.rhythm * (-dt / 0.45).exp()).max(grid_kick.max(0.65 * layers.snare));
        self.age = (self.age + dt).min(4.0);
        let drive = self.fast + 0.075 * self.rhythm;
        self.slow += (drive - self.slow) * Self::rate(dt, self.age);
        self.pulse.lift = (0.5 + (drive - self.slow) * 3.5 * (self.age / 2.0).min(1.0)).max(0.0).min(1.0);
        self.pulse.bass = layers.bass;
        self.pulse.low_mid = layers.low_mid;
        self.pulse.mid = layers.mid;
        self.pulse.lead = layers.lead;
        self.pulse.width = layers.width;
        self.pulse.contour = layers.contour;
        self.pulse.harmony = layers.harmony;
        self.pulse.high = layers.high;
        self.pulse.beats = layers.beats;
        self.pulse.tempo = layers.tempo;
        self.pulse.confidence = layers.confidence;
        self.phrasing.update(&mut self.pulse, frame, dt);
        self.pulse
    }

    /// The share of the way an exponential follower moves in `dt` with time constant `tau`.
    pub fn rate(dt: f32, tau: f32) -> f32 {
        1.0 - (-dt / tau).exp()
    }

    pub fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
        let t = ((x - a) / (b - a)).max(0.0).min(1.0);
        t * t * (3.0 - 2.0 * t)
    }
}

/// Compare the last beat or so with several seconds of context. Rhythm
/// disappearing and returning is a different event from a change of tone
/// colour at the same loudness. No assumption about metre or bar one.
#[derive(Clone, Debug)]
struct Phrasing {
    recent: [f32; 8],
    reference: [f32; 8],
    age: f32,
    silent: f32,
    since_hit: f32,
    since_change: f32,
    since_drop: f32,
    different: f32,
    established: bool,
    resting: bool,
}

impl Phrasing {
    const NEW: Phrasing = Phrasing {
        recent: [0.0; 8],
        reference: [0.0; 8],
        age: 0.0,
        silent: 0.0,
        since_hit: 0.0,
        since_change: 0.0,
        since_drop: 4.0,
        different: 0.0,
        established: false,
        resting: false,
    };

    fn update(&mut self, pulse: &mut Pulse, frame: &SpectrumFrame, dt: f32) {
        pulse.change = Change::None;
        let audible = frame.layers.activity > 0.015 || frame.rms > 0.003;
        self.silent = if audible { 0.0 } else { self.silent + dt };
        if self.silent > 2.5 {
            *self = Phrasing::NEW;
            pulse.build = 0.0;
            pulse.texture = 0.0;
            pulse.groove = 0.0;
            return;
        }
        let beat = if pulse.confidence > 0.4 && pulse.tempo > 0.0 { 60.0 / pulse.tempo } else { 0.5 };
        let hit = pulse.kick.max(0.7 * pulse.snare);
        let density = hit + 0.22 * pulse.hat;
        pulse.groove *= (-dt / (beat * 1.8)).exp();
        pulse.groove = (pulse.groove + density * 0.34).min(1.0);
        let grain = (0.55 * pulse.high + 0.45 * frame.layers.edge + 0.25 * pulse.hat).min(1.0);
        pulse.texture += (grain - pulse.texture) * BeatDetector::rate(dt, 0.26);
        self.since_change += dt;
        self.since_drop += dt;
        self.since_hit += dt;
        if !audible {
            pulse.build *= (-dt / 0.4).exp();
            return;
        }

        // Normalize spectral shape separately from level. A sustained
        // piano-to-strings change needn't get louder to earn a new look.
        let mut shape = [0.0_f32; 4];
        for (i, band) in frame.bands.iter().enumerate() {
            shape[i / 12] += band;
        }
        let whole = shape.iter().fold(0.0_f32, |sum, part| sum + part).max(0.001);
        let [a, b, c, d] = shape.map(|part| part / whole);
        let now = [a, b, c, d, pulse.width, pulse.harmony, pulse.energy, pulse.texture];
        if self.age == 0.0 {
            (self.recent, self.reference) = (now, now);
        }
        self.age = (self.age + dt).min(5.0);
        let (quick, slow) = (BeatDetector::rate(dt, beat.max(0.33)), BeatDetector::rate(dt, self.age));
        let mut delta = [0.0_f32; 8];
        for i in 0..8 {
            self.recent[i] += (now[i] - self.recent[i]) * quick;
            self.reference[i] += (self.recent[i] - self.reference[i]) * slow;
            delta[i] = self.recent[i] - self.reference[i];
        }
        let rise = delta[6] + 0.4 * delta[7];
        let building = BeatDetector::smoothstep(0.055, 0.26, rise);
        pulse.build += (building - pulse.build) * BeatDetector::rate(dt, 0.65);
        let novelty = delta[..4].iter().fold(0.0_f32, |sum, part| sum + part.abs()) + 0.5 * delta[4].abs() + 0.4 * delta[5].abs();
        self.different = if novelty > 0.32 { self.different + dt } else { (self.different - 2.0 * dt).max(0.0) };

        if hit > 0.3 {
            let entry = self.since_hit > 2.0 * beat && pulse.lift > 0.78;
            let surge = pulse.beat > 0.0 && pulse.lift > 0.85 && rise > 0.065;
            if self.age > 2.0 && self.since_drop > 4.0 && (self.resting || entry || surge) {
                pulse.change = Change::Drop;
                self.since_drop = 0.0;
            }
            self.resting = false;
            self.since_hit = 0.0;
        }
        if pulse.groove > 0.48 {
            self.established = true;
        }
        if self.established && self.since_hit > (2.5 * beat).max(1.25) && pulse.groove < 0.25 {
            self.established = false;
            self.resting = true;
            pulse.change = Change::Breakdown;
        } else if pulse.change == Change::None && self.different > beat && self.age > 2.0 && self.since_change > 4.0 {
            pulse.change = Change::Instrumentation;
        }
        if pulse.change != Change::None {
            self.since_change = 0.0;
            self.different = 0.0;
            self.reference = self.recent;
        }
    }
}

/// Swift's `Float.pi`: 3.1415925, the float just under π, where Rust's `PI`
/// is the one nearest it, 3.1415927. Swift rounds its constant toward zero so
/// that an angle never lands in the wrong quadrant. With Rust's, a spring at
/// 0.9 or 2.4 Hz came out a bit off Swift's in its last place at every step
/// (12% of Beams' uniform floats over the recorded sequence, by up to 1.8e-6
/// of the value); with this every one of them is Swift's to the bit.
pub const SWIFT_PI: f32 = f32::from_bits(0x4049_0FDA);

/// A damped spring: chases its target with inertia, so whatever rides on it
/// swings, overshoots a little if underdamped, and never jumps.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spring {
    pub position: f32,
    pub velocity: f32,
}

impl Spring {
    /// `frequency` in Hz; `damping` 1 settles without overshoot, lower wobbles.
    /// Sub-stepped, so a long frame after a stall can't blow it up.
    /// `maximum_speed` is `f32::INFINITY` where Swift leaves its default.
    pub fn step(&mut self, target: f32, frequency: f32, damping: f32, dt: f32, maximum_speed: f32) {
        let omega = 2.0 * SWIFT_PI * frequency;
        let mut remaining = dt.max(0.0).min(0.25);
        while remaining > 0.0 {
            let h = remaining.min(1.0 / 240.0);
            self.velocity += (omega * omega * (target - self.position) - 2.0 * damping * omega * self.velocity) * h;
            self.velocity = self.velocity.max(-maximum_speed).min(maximum_speed);
            self.position += self.velocity * h;
            remaining -= h;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silence_never_beats() {
        let mut detector = BeatDetector::new();
        for _ in 0..120 {
            let pulse = detector.update(&SpectrumFrame::QUIET, 1.0 / 30.0);
            assert_eq!(pulse.beat, 0.0);
            assert_eq!(pulse.energy, 0.0);
        }
    }

    #[test]
    fn beats_keep_their_distance() {
        // A kick on every frame: still no more than three beats a second.
        let mut frame = SpectrumFrame::QUIET;
        frame.layers.kick = 0.9;
        let mut detector = BeatDetector::new();
        let beats: Vec<usize> = (0..90).filter(|_| detector.update(&frame, 1.0 / 30.0).beat > 0.0).collect();
        assert!(beats.len() >= 6 && beats.len() <= 9, "{beats:?}");
        assert!(beats.windows(2).all(|pair| pair[1] - pair[0] >= 10), "{beats:?}");
    }

    #[test]
    fn a_kick_off_a_steady_grid_is_no_beat() {
        let mut frame = SpectrumFrame::QUIET;
        frame.layers.kick = 0.8;
        frame.layers.tempo = 120.0;
        frame.layers.confidence = 1.0;
        frame.layers.beats = 8.02;
        let on = BeatDetector::new().update(&frame, 1.0 / 30.0);
        assert_eq!([on.kick, on.beat], [0.8, 0.8]);
        // A hard one still moves the picture by most of its strength, and is no beat to flash on.
        frame.layers.beats = 8.5;
        let off = BeatDetector::new().update(&frame, 1.0 / 30.0);
        assert!((off.kick - 0.72).abs() < 1e-6 && off.beat == 0.0, "{off:?}");
        frame.layers.kick = 0.3;
        let soft = BeatDetector::new().update(&frame, 1.0 / 30.0);
        assert!((soft.kick - 0.3 * 0.35).abs() < 1e-6 && soft.beat == 0.0, "{soft:?}");
    }

    #[test]
    fn a_critically_damped_spring_settles_without_passing_its_target() {
        let mut spring = Spring::default();
        let mut peak = 0.0f32;
        for _ in 0..120 {
            spring.step(1.0, 1.3, 1.0, 1.0 / 60.0, f32::INFINITY);
            peak = peak.max(spring.position);
        }
        assert!(peak <= 1.0 && (spring.position - 1.0).abs() < 0.001, "{peak} {spring:?}");
    }

    #[test]
    fn a_stalled_frame_cannot_blow_the_spring_up() {
        let mut spring = Spring::default();
        spring.step(1.0, 4.8, 0.57, 30.0, f32::INFINITY);
        assert!(spring.position.is_finite() && spring.position.abs() < 2.0, "{spring:?}");
    }
}
