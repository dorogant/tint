//! Port of Sources/Floe/Visualization/BeatDetector.swift, name for name.

use tint_signal::{BANDS, SpectrumFrame};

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
    /// Each layer's envelope (see `tint_signal::MusicLayers`).
    pub bass: f32,
    pub low_mid: f32,
    pub mid: f32,
    pub high: f32,
    pub lead: f32,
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
}

impl Default for BeatDetector {
    fn default() -> Self {
        BeatDetector { pulse: Pulse::default(), since_beat: 1.0, fast: 0.0, slow: 0.0 }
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
        // On a steady groove, kicks on the beat grid count fully and stray bass
        // swells between them (a bassline beating against a kick's tail) hardly
        // at all. Looser grooves keep their off-beat kicks.
        let mut kick = layers.kick;
        if kick > 0.0 && layers.tempo > 0.0 {
            let offset = (layers.beats - layers.beats.round()).abs();
            kick *= 1.0 - 0.85 * layers.confidence * Self::smoothstep(0.12, 0.3, offset);
        }
        self.pulse.kick = kick;
        self.pulse.snare = layers.snare;
        self.pulse.hat = layers.hat;
        self.pulse.beat = 0.0;
        if kick > 0.3 && self.since_beat >= Self::MINIMUM_INTERVAL {
            self.pulse.beat = kick;
            self.since_beat = 0.0;
        }

        // Added up in band order, as Swift's `reduce(0, +)` does, so both get the same sum.
        let loudness = frame.bands.iter().fold(0.0f32, |sum, band| sum + band) / BANDS as f32;
        self.fast += (loudness - self.fast) * Self::rate(dt, 0.25);
        self.slow += (loudness - self.slow) * Self::rate(dt, 4.0);
        self.pulse.energy = ((self.fast - 0.12) * 1.9).max(0.0).min(1.0);
        self.pulse.lift = (0.5 + (self.fast - self.slow) * 3.5).max(0.0).min(1.0);
        self.pulse.bass = layers.bass;
        self.pulse.low_mid = layers.low_mid;
        self.pulse.mid = layers.mid;
        self.pulse.lead = layers.lead;
        self.pulse.high = layers.high;
        self.pulse.beats = layers.beats;
        self.pulse.tempo = layers.tempo;
        self.pulse.confidence = layers.confidence;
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
    fn a_kick_off_a_steady_grid_hardly_counts() {
        let mut frame = SpectrumFrame::QUIET;
        frame.layers.kick = 0.8;
        frame.layers.tempo = 120.0;
        frame.layers.confidence = 1.0;
        frame.layers.beats = 8.02;
        assert_eq!(BeatDetector::new().update(&frame, 1.0 / 30.0).kick, 0.8);
        frame.layers.beats = 8.5;
        let off = BeatDetector::new().update(&frame, 1.0 / 30.0);
        assert!((off.kick - 0.8 * 0.15).abs() < 1e-6 && off.beat == 0.0, "{off:?}");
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
