//! The Mac's center-driven square plate model, separate from the GPU sand.

use std::f32::consts::{PI, SQRT_2};

use bytemuck::{Pod, Zeroable};
use tint_signal::{Partials, SpectrumFrame};

use crate::{BackgroundConfiguration, BeatDetector, Pulse};

const LOWEST: f32 = 225.0;
const HIGHEST: f32 = 7200.0;
const QUALITY: f32 = 150.0;
const VOICES: usize = 4;
const MODES: usize = 4;

#[derive(Clone, Copy, Debug, Default)]
struct Mode {
    p: f32,
    q: f32,
    norm: f32,
    power: f32,
    in_phase: f32,
    lagging: f32,
}

fn resonances(pitch: f32, fundamental: f32) -> [Mode; MODES] {
    let mut modes = [Mode::default(); MODES];
    for q in 1..=15 {
        for p in 0..=q {
            let own = fundamental * (p * p + q * q) as f32;
            if !(LOWEST..=HIGHEST).contains(&own) {
                continue;
            }
            let norm = if p == 0 || p == q { 1.0 } else { SQRT_2 };
            let ratio = own / pitch;
            let real = ratio * ratio - 1.0;
            let lag = ratio / QUALITY;
            let denominator = real * real + lag * lag;
            let power = 4.0 * norm * norm / denominator;
            if let Some(slot) = modes.iter().position(|mode| power > mode.power) {
                modes.copy_within(slot..MODES - 1, slot + 1);
                let reach = 2.0 * norm / denominator;
                modes[slot] = Mode { p: p as f32, q: q as f32, norm, power, in_phase: reach * real, lagging: -reach * lag };
            }
        }
    }
    modes
}

fn weight(pitch: f32, amplitude: f32, fundamental: f32) -> f32 {
    if !(LOWEST * 0.9..=HIGHEST).contains(&pitch) || amplitude <= 0.0 || !amplitude.is_finite() {
        return 0.0;
    }
    let lead = resonances(pitch, fundamental)[0];
    let strength = if lead.power > 0.0 { (lead.power.sqrt() / (2.0 * lead.norm * QUALITY)).min(1.0) } else { 0.0 };
    amplitude * amplitude * (0.03 + 0.97 * strength * strength)
}

#[derive(Clone, Debug)]
pub(crate) struct PlateMotion {
    pitch: [f32; VOICES],
    power: [f32; VOICES],
    heard: [f32; VOICES],
    rest: f32,
    rest_heard: f32,
    drive: f32,
    loudness: f32,
    pub(crate) energy: f32,
    pub(crate) glint: f32,
    hop: f32,
    since_throw: f32,
}

impl Default for PlateMotion {
    fn default() -> Self {
        Self { pitch: [0.0; VOICES], power: [0.0; VOICES], heard: [0.0; VOICES], rest: 0.0, rest_heard: 0.0,
            drive: 0.0, loudness: 0.0, energy: 0.0, glint: 0.0, hop: 0.0, since_throw: 6.0 }
    }
}

impl PlateMotion {
    pub(crate) fn receive(&mut self, frame: &SpectrumFrame, pulse: Pulse, configuration: &BackgroundConfiguration) {
        let fundamental = 50.0 * configuration.figure_size.powi(2);
        let partials = &frame.partials;
        let frequency = &partials.frequency;
        let mut available: [f32; Partials::COUNT] =
            std::array::from_fn(|index| weight(frequency[index], partials.amplitude[index], fundamental));
        self.loudness = ((20.0 * frame.rms.max(1e-6).log10() + 48.0) / 36.0).clamp(0.0, 1.25);
        self.heard.fill(0.0);
        for voice in 0..VOICES {
            if self.pitch[voice] == 0.0 {
                continue;
            }
            let mut nearest = None;
            let mut distance = 0.045;
            for (index, &power) in available.iter().enumerate() {
                let off = (frequency[index] / self.pitch[voice] - 1.0).abs();
                if power > 0.0 && off < distance {
                    nearest = Some(index);
                    distance = off;
                }
            }
            if let Some(index) = nearest {
                self.heard[voice] = std::mem::take(&mut available[index]);
                self.pitch[voice] += 0.7 * (frequency[index] - self.pitch[voice]);
            }
        }
        let mut unplaced = 0.0;
        while let Some((index, power)) = available.iter().copied().enumerate().filter(|(_, power)| *power > 0.0)
            .max_by(|first, second| first.1.total_cmp(&second.1)) {
            available[index] = 0.0;
            let faintest = (0..VOICES).filter(|&voice| self.heard[voice] == 0.0)
                .min_by(|&first, &second| self.power[first].total_cmp(&self.power[second]));
            if let Some(voice) = faintest.filter(|&voice| power > self.power[voice] * 1.5) {
                self.pitch[voice] = frequency[index];
                self.heard[voice] = power;
                self.rest += std::mem::take(&mut self.power[voice]);
            } else {
                unplaced += power;
            }
        }
        self.rest_heard = partials.rest.powi(2) * 0.12 + unplaced;

        let react = configuration.reactivity;
        self.hop = self.hop.max((pulse.kick * react).min(1.2) * configuration.punch);
        self.hop = self.hop.max(0.45 * (pulse.snare * react).min(1.0) * configuration.punch);
        self.glint = self.glint.max((pulse.hat * react).min(1.0));
        if pulse.lift > 0.72 && self.loudness > 0.6 && self.since_throw >= 6.0 {
            self.since_throw = 0.0;
            self.hop = self.hop.max(3.0 * react.min(1.5));
        }
    }

    pub(crate) fn step(&mut self, dt: f32, react: f32) {
        for voice in 0..VOICES {
            let ring = (QUALITY / (PI * self.pitch[voice].max(100.0))).max(0.03);
            let release = if self.heard[voice] > self.power[voice] { ring } else { ring.max(0.12) };
            self.power[voice] += (self.heard[voice] - self.power[voice]) * BeatDetector::rate(dt, release);
        }
        self.rest += (self.rest_heard - self.rest) * BeatDetector::rate(dt, 0.1);
        self.energy += (self.loudness.min(1.0) - self.energy) * BeatDetector::rate(dt, 0.15);
        self.drive += ((react * self.loudness).min(1.6) - self.drive) * BeatDetector::rate(dt, 0.12);
        if self.loudness == 0.0 && self.drive < 0.01 {
            self.drive = 0.0;
        }
        self.hop *= (-dt / 0.07).exp();
        self.glint *= (-dt / 0.06).exp();
        self.since_throw += dt;
    }

    fn shares(&self) -> ([f32; VOICES], f32) {
        let tones = self.power.iter().sum::<f32>();
        let total = tones + self.rest;
        if total <= 1e-12 || tones <= 0.0 {
            return ([0.0; VOICES], if total > 1e-12 { 1.0 } else { 0.0 });
        }
        let squared = self.power.map(|power| power * power);
        let norm = squared.iter().sum::<f32>().sqrt();
        let shares = squared.map(|square| square / (norm * total));
        (shares, 1.0 - shares.iter().sum::<f32>())
    }

    pub(crate) fn uniforms(&self, configuration: &BackgroundConfiguration, aspect: f32, dt: f32, count: u32, momentum: f32) -> SandStep {
        let (shares, rest) = self.shares();
        let fundamental = 50.0 * configuration.figure_size.powi(2);
        let side = aspect.max(1.0);
        let mut modes = [[0.0; 4]; VOICES * MODES];
        let mut steepness = 0.0;
        for (voice, share) in shares.into_iter().enumerate().filter(|&(_, share)| share > 0.0) {
            let answer = resonances(self.pitch[voice], fundamental);
            let lead = answer[0];
            let projection = answer.map(|mode| mode.in_phase * lead.in_phase + mode.lagging * lead.lagging);
            let norm = projection.iter().map(|value| value * value).sum::<f32>().sqrt();
            if norm == 0.0 {
                continue;
            }
            for (index, mode) in answer.into_iter().enumerate() {
                let swing = projection[index] / norm * share.sqrt();
                modes[voice * MODES + index] = [mode.p, mode.q, swing * mode.norm, 0.0];
                steepness += PI * PI * (mode.p * mode.p + mode.q * mode.q) * swing * swing;
            }
        }
        let lane = (0.1 / self.drive.max(0.05)).min(0.4) * (0.35 + 0.65 * configuration.blur);
        SandStep {
            modes,
            plate: [aspect, side, rest, self.drive],
            motion: [0.14 * configuration.speed * (self.drive * 1.4).min(1.0), lane, 0.02 * self.hop, (dt * 60.0).clamp(0.0, 3.0)],
            state: [count as f32, (steepness / (side * side)).max(0.5), momentum, 0.0],
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct SandStep {
    pub modes: [[f32; 4]; VOICES * MODES],
    pub plate: [f32; 4],
    pub motion: [f32; 4],
    pub state: [f32; 4],
}
