//! Made-up songs for the tests of the look that picks itself, heard through the
//! real analyzer (`Tests/AutoPresetSongs.swift` on the Mac). Each is a caricature
//! of its kind: what has to be told apart, and no likely mix.

use std::f32::consts::TAU;
use tint_song::{Analyzer, SpectrumFrame, analyzer::SAMPLE_RATE};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Kind {
    /// 120 beats a minute: a kick on each, hats between, a snare on two and four.
    Groove,
    /// House at 124: a kick on every beat, open hats off it, claps, a pumping bass.
    Club,
    /// Trap at 140 in half time: long 808s off the beat, a snare a bar, rolling hats.
    Trap,
    /// 90 beats a minute: a kick on one and after three, a snare on two and four, heavy bass.
    BoomBap,
    /// Rock at 120: a loud backbeat, a ringing ride, distorted chords.
    Rock,
    /// A slow pad that swells over a soft held bass.
    Pad,
    QuietPad,
    /// Plucked chords and a voice, no drums.
    Acoustic,
    Silence,
}

struct Band {
    random: u64,
    hiss: [f32; 2],
    rattle: f32,
}

/// Seconds since the last of `hits`, which are in beats and repeat every `length` of them. None before the first.
fn since(t: f32, tempo: f32, hits: &[f32], length: f32) -> Option<f32> {
    let beat = 60.0 / tempo;
    let position = t / beat;
    let ago = |hit: &f32| {
        let ago = position % length - hit;
        if ago < 0.0 { ago + length } else { ago }
    };
    hits.iter().map(ago).filter(|ago| position - ago >= 0.0).reduce(f32::min).map(|ago| ago * beat)
}

fn kick(s: f32, low: f32, decay: f32) -> f32 {
    (TAU * (low * s + 3.0 * (1.0 - (-s / 0.03).exp()))).sin() * (-s / decay).exp()
}

fn chord(t: f32, notes: &[f32]) -> f32 {
    notes.iter().map(|note| (TAU * note * t).sin()).sum::<f32>() / notes.len() as f32
}

fn voice(t: f32) -> f32 {
    let phase = TAU * 440.0 * t - 8.0 / 5.0 * (TAU * 5.0 * t).cos();
    let syllable = 0.5 + 0.5 * (TAU * 1.3 * t).sin();
    syllable * (phase.sin() + 0.5 * (2.0 * phase).sin() + 0.3 * (3.0 * phase).sin()) / 1.8
}

impl Band {
    fn noise(&mut self) -> f32 {
        self.random = self.random.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.random >> 40) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0
    }

    /// Noise that rises 12 dB an octave: hats and cymbals.
    fn hiss(&mut self) -> f32 {
        let x = self.noise();
        let [last, before] = self.hiss;
        self.hiss = [x, last];
        (x - 2.0 * last + before) * 0.5
    }

    /// Noise that rises 6 dB an octave: the rattle of a snare, a clap.
    fn rattle(&mut self) -> f32 {
        let x = self.noise();
        (x - std::mem::replace(&mut self.rattle, x)) * 0.7
    }

    fn snare(&mut self, s: f32, tone: f32, pitch: f32, decay: f32) -> f32 {
        (s / 0.002).min(1.0) * (self.rattle() + tone * (TAU * pitch * s).sin()) * (-s / decay).exp()
    }

    fn sample(&mut self, kind: Kind, t: f32) -> f32 {
        match kind {
            Kind::Silence => 0.0,
            Kind::QuietPad => 0.1 * chord(t, &[220.0, 277.2, 329.6]),
            Kind::Groove => {
                let mut v = 0.1 * chord(t, &[220.0, 277.2, 329.6]) + 0.15 * (TAU * 55.0 * t).sin();
                v += since(t, 120.0, &[0.0], 1.0).map_or(0.0, |s| 0.8 * kick(s, 50.0, 0.1));
                v += 0.08 * self.hiss() * (-(t % 0.125) / 0.02).exp();
                v + since(t, 120.0, &[1.0, 3.0], 4.0).map_or(0.0, |s| 0.3 * self.snare(s, 0.3, 200.0, 0.06))
            }
            Kind::Club => {
                let mut v = 0.12 * chord(t, &[261.6, 311.1, 392.0]);
                v += since(t, 124.0, &[0.0], 1.0).map_or(0.0, |s| 0.9 * kick(s, 50.0, 0.11));
                if let Some(s) = since(t, 124.0, &[0.5], 1.0) {
                    v += 0.25 * (TAU * 55.0 * t).sin() * (-s / 0.18).exp();
                    v += 0.12 * self.hiss() * (-s / 0.06).exp();
                }
                v += since(t, 124.0, &[0.0, 0.25, 0.5, 0.75], 1.0).map_or(0.0, |s| 0.04 * self.hiss() * (-s / 0.015).exp());
                v + since(t, 124.0, &[1.0, 3.0], 4.0).map_or(0.0, |s| 0.3 * self.snare(s, 0.0, 0.0, 0.05))
            }
            Kind::Trap => {
                let mut v = 0.06 * chord(t, &[233.1, 277.2, 349.2]) + 0.08 * voice(t);
                // The bass line is the kick: long 808s that drop in pitch.
                v += since(t, 140.0, &[0.0, 1.5, 2.75, 4.0, 5.5], 8.0)
                    .map_or(0.0, |s| 0.9 * (TAU * (48.0 * s + 1.5 * (1.0 - (-s / 0.04).exp()))).sin() * (-s / 0.55).exp());
                v += since(t, 140.0, &[2.0, 6.0], 8.0).map_or(0.0, |s| 0.35 * self.snare(s, 0.3, 190.0, 0.07));
                // On the eighths, and in triplets at the end of every other bar.
                let hats: Vec<f32> = (0..16).map(|hat| hat as f32 / 2.0).chain((0..9).map(|hat| 6.5 + hat as f32 / 6.0)).collect();
                v + since(t, 140.0, &hats, 8.0).map_or(0.0, |s| 0.06 * self.hiss() * (-s / 0.015).exp())
            }
            Kind::BoomBap => {
                let mut v = 0.08 * chord(t, &[196.0, 233.1, 293.7]) + 0.1 * voice(t);
                v += since(t, 90.0, &[0.0, 2.5], 4.0).map_or(0.0, |s| 0.9 * kick(s, 45.0, 0.25) + 0.4 * (TAU * 45.0 * t).sin() * (-s / 0.4).exp());
                v += since(t, 90.0, &[1.0, 3.0], 4.0).map_or(0.0, |s| 0.4 * self.snare(s, 0.3, 200.0, 0.08));
                v + since(t, 90.0, &[0.0, 0.5], 1.0).map_or(0.0, |s| 0.04 * self.hiss() * (-s / 0.02).exp())
            }
            Kind::Rock => {
                // Chords on the eighths, clipped hard.
                let struck = since(t, 120.0, &[0.0, 0.5], 1.0).map_or(0.0, |s| (-s / 0.2).exp());
                let saw = |note: f32| 2.0 * (note * t - (note * t + 0.5).floor());
                let mut v = 0.22 * (4.0 * (saw(82.4) + saw(123.5) + saw(164.8)) / 3.0).tanh() * (0.5 + 0.5 * struck);
                v += 0.2 * (TAU * 82.4 * t).sin() * (0.6 + 0.4 * struck);
                v += since(t, 120.0, &[0.0, 2.0, 2.5], 4.0).map_or(0.0, |s| 0.7 * kick(s, 60.0, 0.08));
                v += since(t, 120.0, &[1.0, 3.0], 4.0).map_or(0.0, |s| 0.6 * self.snare(s, 0.4, 220.0, 0.1));
                // A ride that rings on the eighths, and a crash every other bar.
                v += since(t, 120.0, &[0.0, 0.5], 1.0).map_or(0.0, |s| 0.1 * self.hiss() * (-s / 0.25).exp());
                v + since(t, 120.0, &[0.0], 8.0).map_or(0.0, |s| 0.15 * self.hiss() * (-s / 1.2).exp())
            }
            Kind::Pad => {
                let swell = 0.6 + 0.4 * (TAU * 0.1 * t).sin();
                0.15 * swell * chord(t, &[174.6, 220.0, 261.6, 329.6]) + 0.12 * (TAU * 43.7 * t).sin() * swell
            }
            Kind::Acoustic => {
                let mut v = 0.12 * voice(t);
                if let Some(s) = since(t, 96.0, &[0.0, 1.0, 1.5, 2.5, 3.0, 3.5], 4.0) {
                    // Each string a little after the one before, ringing out with its overtones.
                    for (index, note) in [110.0f32, 164.8, 220.0, 277.2, 329.6].into_iter().enumerate() {
                        let d = (s - index as f32 * 0.012).max(0.0);
                        let string: f32 = (1..=6).map(|h| h as f32).map(|h| (TAU * note * h * d).sin() / (h * h)).sum();
                        v += 0.07 * string * (-d / 0.45).exp();
                    }
                }
                v
            }
        }
    }
}

/// The analysis frames of these songs one after another, each for its seconds.
pub(crate) fn frames(songs: &[(Kind, f32)]) -> Vec<SpectrumFrame> {
    mastered(songs, 1.0, false)
}

/// The same louder or quieter, and squashed as a loud master is.
pub(crate) fn mastered(songs: &[(Kind, f32)], gain: f32, squashed: bool) -> Vec<SpectrumFrame> {
    let mut analyzer = Analyzer::new();
    let mut band = Band { random: 0x2545_f491_4f6c_dd1d, hiss: [0.0; 2], rattle: 0.0 };
    let block = SAMPLE_RATE as usize / 30;
    let mut start = 0;
    let mut frames = Vec::new();
    for (kind, seconds) in songs {
        for _ in 0..(seconds * 30.0) as usize {
            let samples: Vec<f32> = (start..start + block)
                .map(|at| gain * band.sample(*kind, at as f32 / SAMPLE_RATE as f32))
                .map(|sample| if squashed { sample.tanh() } else { sample })
                .collect();
            frames.push(analyzer.process(&samples, &samples));
            start += block;
        }
    }
    frames
}
