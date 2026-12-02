//! The sounds the tests analyse. They are computed with nothing but additions,
//! multiplications, divisions and `floor`, in double precision, so every system
//! makes the same samples to the last bit: the fixtures were made from these on
//! a Mac and are compared on whatever machine runs the tests.

#![allow(dead_code)]

pub const RATE: f64 = 44_100.0;
/// What the analysis receives per frame at thirty frames a second.
pub const BLOCK: usize = 1470;

/// The sine of `turns` whole turns, good to 1e-11.
pub fn sine(turns: f64) -> f64 {
    let mut t = turns - turns.floor();
    let mut sign = 1.0;
    if t >= 0.5 {
        t -= 0.5;
        sign = -1.0;
    }
    if t > 0.25 {
        t = 0.5 - t;
    }
    let x = t * std::f64::consts::TAU;
    let x2 = x * x;
    let series = 1.0
        + x2 * (-1.0 / 6.0
            + x2 * (1.0 / 120.0
                + x2 * (-1.0 / 5040.0
                    + x2 * (1.0 / 362880.0 + x2 * (-1.0 / 39916800.0 + x2 * (1.0 / 6227020800.0 + x2 * (-1.0 / 1307674368000.0)))))));
    sign * x * series
}

/// White noise in -1…1 from a linear congruential generator.
pub struct Noise(u32);

impl Noise {
    pub fn new(seed: u32) -> Self {
        Self(seed)
    }

    pub fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 8) as f64 / 8_388_608.0 - 1.0
    }
}

pub enum Step {
    /// Analyse the next so many samples of the sound.
    Block(usize),
    /// Reset the analyzer, as at a new song.
    Reset,
}

pub struct Scenario {
    pub name: &'static str,
    pub left: Vec<f32>,
    pub right: Vec<f32>,
    pub steps: Vec<Step>,
}

impl Scenario {
    fn evenly(name: &'static str, left: Vec<f32>, right: Vec<f32>) -> Self {
        let steps = (0..left.len() / BLOCK).map(|_| Step::Block(BLOCK)).collect();
        Self { name, left, right, steps }
    }

    /// Runs `each` over the blocks in turn; `None` stands for a reset.
    pub fn play(&self, mut each: impl FnMut(Option<(&[f32], &[f32])>)) {
        let mut at = 0;
        for step in &self.steps {
            match *step {
                Step::Block(count) => {
                    each(Some((&self.left[at..at + count], &self.right[at..at + count])));
                    at += count;
                }
                Step::Reset => each(None),
            }
        }
    }
}

pub fn all() -> Vec<Scenario> {
    vec![sweep(), groove(), noise(), tones(), silence(), irregular()]
}

/// A sine rising from 40 Hz to 16 kHz in five seconds, the right channel a
/// quarter turn behind and quieter.
pub fn sweep() -> Scenario {
    let frames = 150 * BLOCK;
    let (mut left, mut right) = (Vec::with_capacity(frames), Vec::with_capacity(frames));
    let (mut frequency, mut phase) = (40.0_f64, 0.0_f64);
    for _ in 0..frames {
        left.push((0.5 * sine(phase)) as f32);
        right.push((0.3 * sine(phase - 0.25)) as f32);
        phase += frequency / RATE;
        // 400^(1 / 220500): the whole range in the whole length.
        frequency *= 1.0000271725;
    }
    Scenario::evenly("sweep", left, right)
}

/// Kicks at 120 beats a minute over a bassline, a snare on every other beat,
/// hats between the beats, a pad spread to the sides and, after `voice_from`
/// seconds, a voice in the centre with vibrato.
fn band(seconds: usize, seed: u32, voice_from: f64, gain: f64) -> (Vec<f32>, Vec<f32>) {
    const BEAT: usize = 22_050;
    const BASS: [f64; 4] = [55.0, 55.0, 65.41, 49.0];
    let frames = seconds * 30 * BLOCK;
    let (mut left, mut right) = (Vec::with_capacity(frames), Vec::with_capacity(frames));
    let mut noise = Noise::new(seed);
    let (mut kick_level, mut kick_pitch, mut kick_phase) = (0.0_f64, 48.0_f64, 0.0_f64);
    let (mut snare_level, mut hat_level, mut hiss) = (0.0_f64, 0.0_f64, 0.0_f64);
    let (mut bass_phase, mut voice_phase) = (0.0_f64, 0.0_f64);
    for n in 0..frames {
        let time = n as f64 / RATE;
        let (beat, within) = (n / BEAT, n % BEAT);
        if within == 0 {
            kick_level = 1.0;
            kick_pitch = 150.0;
            kick_phase = 0.0;
            if beat % 2 == 1 {
                snare_level = 1.0;
            }
        }
        if within == BEAT / 2 {
            hat_level = 1.0;
        }
        let kick = sine(kick_phase) * kick_level;
        kick_phase += kick_pitch / RATE;
        kick_pitch = 48.0 + (kick_pitch - 48.0) * 0.9992;
        kick_level *= 0.99965;
        let bass = sine(bass_phase);
        bass_phase += BASS[(beat / 2) % 4] / RATE;
        let white = noise.next();
        let snare = (0.8 * white + 0.2 * sine(185.0 * time)) * snare_level;
        snare_level *= 0.9992;
        // The difference of two noise samples has most of its power at the top.
        let hat = 0.5 * (white - hiss) * hat_level;
        hiss = white;
        hat_level *= 0.996;
        let voice = if time >= voice_from { sine(voice_phase) } else { 0.0 };
        voice_phase += (660.0 + 8.0 * sine(5.5 * time)) / RATE;
        let centre = 0.8 * kick + 0.15 * bass + 0.3 * snare + 0.1 * voice;
        left.push((gain * (centre + 0.06 * hat + 0.05 * sine(330.0 * time))) as f32);
        right.push((gain * (centre + 0.08 * hat + 0.05 * sine(415.3 * time))) as f32);
    }
    (left, right)
}

/// Twelve seconds of the band, the voice coming in after four.
pub fn groove() -> Scenario {
    let (left, right) = band(12, 1, 4.0, 0.6);
    Scenario::evenly("groove", left, right)
}

/// Two seconds of noise, the channels unrelated.
pub fn noise() -> Scenario {
    let frames = 60 * BLOCK;
    let (mut a, mut b) = (Noise::new(12345), Noise::new(67890));
    let left = (0..frames).map(|_| (0.25 * a.next()) as f32).collect();
    let right = (0..frames).map(|_| (0.25 * b.next()) as f32).collect();
    Scenario::evenly("noise", left, right)
}

/// Steady tones for the partials: four at once, some to one side, and then
/// another four, a chord with a tone high above it.
pub fn tones() -> Scenario {
    let frames = 90 * BLOCK;
    let (mut left, mut right) = (Vec::with_capacity(frames), Vec::with_capacity(frames));
    for n in 0..frames {
        let time = n as f64 / RATE;
        let (l, r) = if n < frames / 2 {
            let centre = 0.3 * sine(440.0 * time) + 0.1 * sine(2500.0 * time);
            (centre + 0.2 * sine(1000.0 * time), centre + 0.05 * sine(5200.0 * time))
        } else {
            let chord = 0.3 * sine(261.63 * time) + 0.25 * sine(329.63 * time) + 0.2 * sine(392.0 * time) + 0.1 * sine(3000.0 * time);
            (chord, chord)
        };
        left.push(l as f32);
        right.push(r as f32);
    }
    Scenario::evenly("tones", left, right)
}

/// A tone, then blocks of zeros, then no blocks at all (a paused player), then
/// the tone again and nothing again.
pub fn silence() -> Scenario {
    let tone = |frames: usize| -> Vec<f32> { (0..frames).map(|n| (0.5 * sine(220.0 * n as f64 / RATE)) as f32).collect() };
    let mut left = tone(30 * BLOCK);
    left.extend(std::iter::repeat_n(0.0, 20 * BLOCK));
    left.extend(tone(10 * BLOCK));
    let right = left.clone();
    let mut steps: Vec<Step> = (0..50).map(|_| Step::Block(BLOCK)).collect();
    steps.extend((0..20).map(|_| Step::Block(0)));
    steps.extend((0..10).map(|_| Step::Block(BLOCK)));
    steps.extend((0..10).map(|_| Step::Block(0)));
    Scenario { name: "silence", left, right, steps }
}

/// The band in blocks of every size a late or early tick can read, with a
/// reset in the middle followed at once by an empty read.
pub fn irregular() -> Scenario {
    const SIZES: [usize; 10] = [512, 2048, 1470, 1024, 0, 1470, 2048, 256, 1470, 1470];
    let (left, right) = band(3, 7, 0.5, 0.4);
    let mut steps = Vec::new();
    let mut used = 0;
    for i in 0..60 {
        if i == 30 {
            steps.push(Step::Reset);
            steps.push(Step::Block(0));
        }
        steps.push(Step::Block(SIZES[i % SIZES.len()]));
        used += SIZES[i % SIZES.len()];
    }
    assert!(used <= left.len());
    Scenario { name: "irregular", left, right, steps }
}
