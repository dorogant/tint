//! Made-up sound: the tracks and tones the Mac's own checks play (Tests/BackgroundTestSupport.swift), with
//! its arithmetic, so that what is asked of a frame there can be asked of one here, and a whole song for
//! the comparison with Swift.
#![allow(dead_code)]

use tint_song::beat::SWIFT_PI as PI;
use tint_song::{Analyzer, SpectrumFrame};

pub const RATE: f32 = 44_100.0;
/// Samples to an analysis frame.
pub const BLOCK: usize = 1470;

/// Noise for the drums: a snare's rattle has little bass, a hat's hiss almost nothing below 3 kHz.
pub struct Noise {
    state: u64,
    last: [f32; 2],
    before: f32,
}

impl Default for Noise {
    fn default() -> Noise {
        Noise { state: 11, last: [0.0; 2], before: 0.0 }
    }
}

impl Noise {
    fn next(&mut self) -> f32 {
        self.state = self.state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.state >> 40) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0
    }

    fn rattle(&mut self) -> f32 {
        let x = self.next();
        (x - std::mem::replace(&mut self.before, x)) * 0.7
    }

    fn hiss(&mut self) -> f32 {
        let (x, [a, b]) = (self.next(), self.last);
        self.last = [x, a];
        (x - 2.0 * a + b) * 0.5
    }
}

/// Kicks on every beat, a bassline, a soft chord, hats on the sixteenths, a snare on two and four and a sung
/// vowel with vibrato, all in the centre, and a chord spread wide to the sides.
#[derive(Clone, Copy)]
pub struct Track {
    pub kicks_per_second: f32,
    pub kick: f32,
    pub bass: f32,
    pub pad: f32,
    pub hats: f32,
    pub snare: f32,
    pub vocal: f32,
    pub spread: f32,
    /// Seconds before the first kick.
    pub kick_offset: f32,
    pub gain: f32,
    /// The master clips softly, like a loud mastered track.
    pub clip: bool,
}

impl Track {
    pub const NONE: Track = Track {
        kicks_per_second: 2.0,
        kick: 0.0,
        bass: 0.0,
        pad: 0.0,
        hats: 0.0,
        snare: 0.0,
        vocal: 0.0,
        spread: 0.0,
        kick_offset: 0.25,
        gain: 1.0,
        clip: false,
    };

    fn centre(&self, t: f32, noise: &mut Noise) -> f32 {
        let tone = |hz: f32| (2.0 * PI * hz * t).sin();
        let beat = 1.0 / self.kicks_per_second;
        let mut value = self.pad * (tone(220.0) + tone(277.2) + tone(329.6)) / 3.0 + self.bass * tone(55.0);
        if self.kick > 0.0 && t >= self.kick_offset {
            let since = (t - self.kick_offset) % beat;
            let phase = 2.0 * PI * (50.0 * since + 3.0 * (1.0 - (-since / 0.03).exp()));
            value += self.kick * phase.sin() * (-since / 0.1).exp();
        }
        if self.hats > 0.0 {
            value += self.hats * noise.hiss() * (-(t % 0.125) / 0.02).exp();
        }
        if self.snare > 0.0 && t >= self.kick_offset + beat {
            let since = (t - self.kick_offset - beat) % (2.0 * beat);
            let attack = (since / 0.002).min(1.0);
            value += self.snare * attack * (noise.rattle() + 0.3 * (2.0 * PI * 200.0 * since).sin()) * (-since / 0.06).exp();
        }
        if self.vocal > 0.0 {
            let phase = 2.0 * PI * 440.0 * t - 8.0 / 5.0 * (2.0 * PI * 5.0 * t).cos();
            let syllable = 0.5 + 0.5 * tone(1.3);
            value += self.vocal * syllable * (phase.sin() + 0.5 * (2.0 * phase).sin() + 0.3 * (3.0 * phase).sin()) / 1.8;
        }
        if self.clip { (value * self.gain).tanh() } else { value * self.gain }
    }

    /// Both channels `t` seconds in.
    pub fn at(&self, t: f32, noise: &mut Noise) -> [f32; 2] {
        let centre = self.centre(t, noise);
        if self.spread <= 0.0 {
            return [centre; 2];
        }
        [0.985, 1.015].map(|tuning| {
            let mut value = 0.0;
            for note in [523.3, 659.3, 784.0_f32] {
                for overtone in 1..=4 {
                    value += (2.0 * PI * note * tuning * overtone as f32 * t).sin() / overtone as f32;
                }
            }
            centre + self.spread * self.gain * value / 6.0
        })
    }
}

/// What the analyzer makes of tracks played one after another, each for so many seconds.
pub fn play(sections: &[(Track, f32)]) -> Vec<SpectrumFrame> {
    let (mut analyzer, mut noise, mut start) = (Analyzer::new(), Noise::default(), 0);
    let mut frames = Vec::new();
    for (track, seconds) in sections {
        for _ in 0..(seconds * 30.0) as usize {
            let sound = (start..start + BLOCK).map(|sample| track.at(sample as f32 / RATE, &mut noise));
            let (left, right): (Vec<f32>, Vec<f32>) = sound.map(|[left, right]| (left, right)).unzip();
            frames.push(analyzer.process(&left, &right));
            start += BLOCK;
        }
    }
    frames
}

/// What it makes of plain tones in both channels, one after another: a pitch in Hz, how loud and for how many
/// seconds. The phase runs on through a change of pitch, as a singer's does.
pub fn tones(notes: &[(f32, f32, f32)], analyzer: &mut Analyzer) -> Vec<SpectrumFrame> {
    let (mut frames, mut phase, mut samples) = (Vec::new(), 0.0_f32, vec![0.0; BLOCK]);
    for (pitch, level, seconds) in notes {
        for _ in 0..(seconds * 30.0) as usize {
            for sample in &mut samples {
                phase += 2.0 * PI * pitch / RATE;
                if phase > 2.0 * PI {
                    phase -= 2.0 * PI;
                }
                *sample = level * phase.sin();
            }
            frames.push(analyzer.process(&samples, &samples));
        }
    }
    frames
}

pub const VERSE: [f32; 12] = [440.0, 554.0, 659.0, 494.0, 554.0, 440.0, 659.0, 554.0, 494.0, 440.0, 554.0, 659.0];
pub const HOOK: [f32; 12] = [784.0, 1047.0, 932.0, 698.0, 784.0, 932.0, 1047.0, 698.0, 932.0, 1047.0, 784.0, 698.0];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    /// So many samples are analysed.
    Block(usize),
    /// The listener jumps in the song.
    Jump,
    /// The song is paused until everything rests, and goes on.
    Pause,
    /// Another cover: the colours cross over.
    Cover,
}

pub struct Score {
    pub sound: [Vec<f32>; 2],
    pub steps: Vec<Step>,
}

impl Score {
    /// `track` with a tune over it, two notes a second. `sizes`: of the blocks it comes in, one after another.
    fn add(&mut self, noise: &mut Noise, track: Track, tune: (&[f32], f32), seconds: f32, sizes: &[usize]) {
        let (length, began) = ((seconds * RATE) as usize, self.sound[0].len());
        let mut phase = 0.0_f32;
        for sample in 0..length {
            let mut at = track.at((began + sample) as f32 / RATE, noise);
            if let Some(pitch) = tune.0.get(sample / 22_050 % tune.0.len().max(1)) {
                phase = (phase + pitch / RATE).fract();
                let voice = (2.0 * PI * phase).sin() + 0.4 * (4.0 * PI * phase).sin() + 0.2 * (6.0 * PI * phase).sin();
                at = at.map(|channel| channel + tune.1 * voice);
            }
            self.sound[0].push(at[0]);
            self.sound[1].push(at[1]);
        }
        let mut left = length;
        for size in sizes.iter().cycle() {
            let size = (*size).min(left);
            self.steps.push(Step::Block(size));
            left -= size;
            if left == 0 {
                break;
            }
        }
    }
}

/// A song of a verse, a chorus and both again, a break with a voice over wide chords, the drums coming back,
/// silence, a jump, a pause, late and early blocks, sound that is all in the sides and a very quiet end.
pub fn score() -> Score {
    let mut song = Score { sound: [Vec::new(), Vec::new()], steps: Vec::new() };
    let mut noise = Noise::default();
    let steady = [BLOCK];
    let verse = Track { kick: 0.4, bass: 0.1, hats: 0.03, snare: 0.1, ..Track::NONE };
    let chorus = Track { kick: 0.7, bass: 0.2, hats: 0.06, snare: 0.2, spread: 0.05, ..Track::NONE };
    let (soft, loud) = ((&VERSE[..], 0.06), (&HOOK[..], 0.2));
    let part = |song: &mut Score, noise: &mut Noise, full: bool| {
        let (track, tune) = if full { (chorus, loud) } else { (verse, soft) };
        song.add(noise, track, tune, 6.0, &steady);
    };
    for full in [false, true, false, true] {
        part(&mut song, &mut noise, full);
        if song.steps.len() == 360 {
            song.steps.push(Step::Cover);
        }
    }
    song.add(&mut noise, Track { spread: 0.25, vocal: 0.15, ..Track::NONE }, (&[], 0.0), 5.0, &steady);
    song.add(&mut noise, Track { kick: 0.9, bass: 0.25, hats: 0.1, snare: 0.3, pad: 0.1, ..Track::NONE }, (&[], 0.0), 4.0, &steady);
    song.add(&mut noise, Track::NONE, (&[], 0.0), 3.0, &steady);
    song.steps.extend([Step::Block(0); 15]);
    part(&mut song, &mut noise, false);
    song.steps.push(Step::Jump);
    // The feed throws away what it held at a jump, so nothing comes on the first tick after one.
    song.steps.push(Step::Block(0));
    for full in [true, false, true] {
        part(&mut song, &mut noise, full);
    }
    song.steps.extend([Step::Pause, Step::Block(0)]);
    part(&mut song, &mut noise, false);
    song.add(&mut noise, chorus, loud, 2.0, &[512, 2048, 1470, 1024, 0, 1470, 2048, 256, 1470, 1470]);
    let from = song.sound[1].len();
    song.add(&mut noise, Track { pad: 0.2, ..Track::NONE }, (&HOOK, 0.1), 2.0, &steady);
    song.sound[1][from..].iter_mut().for_each(|sample| *sample = -*sample);
    song.add(&mut noise, Track { gain: 0.03, vocal: 0.1, ..chorus }, (&VERSE, 0.002), 4.0, &steady);
    song
}
