//! The equalizer itself, run by the thread that plays: twelve peaking filters, the effect,
//! the level that pays for the boosts, and a limiter for what the level can't promise. The
//! filters' formulas are Bristow-Johnson's, the ones `Tone::sweep` promises by, so the
//! headroom worked out from that promise holds.

use super::effects::{Effects, Limiter};
use std::f64::consts::TAU;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use tint_ui::settings::{Effect, Tone, Voice};

const BANDS: usize = Tone::BANDS.len();
/// Frames between two steps of a gain on its way to where it was set, and the most an
/// effect is given at once.
pub const STEP: usize = 32;
/// Seconds a gain takes to cover most of the way: a slider being dragged is
/// heard at once, and no step of it as a click.
const GLIDE: f64 = 0.04;

/// What the listener set, on its way to the thread that plays: decibels a band, the level
/// that goes with them, and the effect by its place in `Effect::ALL`.
#[derive(Default)]
pub struct Curve {
    gains: [AtomicU32; BANDS],
    level: AtomicU32,
    effect: AtomicU32,
}

impl Curve {
    /// `rate` is the one it will be played at: the bands' reach depends on it a little.
    pub fn set(&self, voice: &Voice, rate: f64) {
        for (held, gain) in self.gains.iter().zip(voice.tone.heard()) {
            held.store(gain.to_bits(), Ordering::Relaxed);
        }
        self.level.store(voice.tone.level(rate as f32).to_bits(), Ordering::Relaxed);
        self.effect.store(voice.effect as u32, Ordering::Relaxed);
    }

    fn get(&self) -> ([f64; BANDS], f64, Effect) {
        let read = |held: &AtomicU32| f64::from(f32::from_bits(held.load(Ordering::Relaxed)));
        let effect = Effect::ALL.get(self.effect.load(Ordering::Relaxed) as usize).copied().unwrap_or_default();
        (std::array::from_fn(|band| read(&self.gains[band])), read(&self.level), effect)
    }
}

/// A filter of the second order: b0, b1 and b2, then a1 and a2, all over a0. What it
/// remembers of a channel is two numbers, kept by whoever runs it.
#[derive(Clone, Copy)]
pub struct Biquad([f64; 3], [f64; 2]);

/// Lets everything through as it is.
impl Default for Biquad {
    fn default() -> Biquad {
        Biquad([1.0, 0.0, 0.0], [0.0; 2])
    }
}

impl Biquad {
    /// Raises or lowers what is round `centre`.
    fn peaking(centre: f64, gain: f64, rate: f64) -> Biquad {
        let (sine, cosine) = angle(centre, rate);
        let (alpha, a) = (sine / (2.0 * Tone::Q), 10f64.powf(gain / 40.0));
        let over = 1.0 / (1.0 + alpha / a);
        let middle = -2.0 * cosine * over;
        Biquad([(1.0 + alpha * a) * over, middle, (1.0 - alpha * a) * over], [middle, (1.0 - alpha / a) * over])
    }

    pub fn low_pass(corner: f64, q: f64, rate: f64) -> Biquad {
        let (sine, cosine) = angle(corner, rate);
        Biquad::pass(sine / (2.0 * q), cosine, [0.5 * (1.0 - cosine), 1.0 - cosine])
    }

    pub fn high_pass(corner: f64, q: f64, rate: f64) -> Biquad {
        let (sine, cosine) = angle(corner, rate);
        Biquad::pass(sine / (2.0 * q), cosine, [0.5 * (1.0 + cosine), -1.0 - cosine])
    }

    fn pass(alpha: f64, cosine: f64, [outer, middle]: [f64; 2]) -> Biquad {
        let over = 1.0 / (1.0 + alpha);
        Biquad([outer * over, middle * over, outer * over], [-2.0 * cosine * over, (1.0 - alpha) * over])
    }

    #[inline]
    pub fn run(&self, past: &mut [f64; 2], x: f64) -> f64 {
        let Biquad([b0, b1, b2], [a1, a2]) = self;
        let y = b0 * x + past[0];
        past[0] = b1 * x - a1 * y + past[1];
        past[1] = b2 * x - a2 * y;
        y
    }
}

/// Where on the circle a frequency is, as its sine and cosine.
fn angle(frequency: f64, rate: f64) -> (f64, f64) {
    (TAU * (frequency / rate).min(f64::from(Tone::HIGHEST))).sin_cos()
}

/// One of the equalizer's. Its filter is worked out again only while its gain moves.
#[derive(Clone, Copy, Default)]
struct Band {
    /// 0 for one that the rate can't carry.
    centre: f64,
    gain: f64,
    filter: Biquad,
    past: [[f64; 2]; 2],
}

impl Band {
    fn tune(&mut self, gain: f64, rate: f64) {
        self.gain = gain;
        self.filter = Biquad::peaking(self.centre, gain, rate);
    }

    /// Flat, and with nothing left of the sound it shaped before.
    fn is_idle(&self) -> bool {
        self.centre == 0.0 || (self.gain == 0.0 && self.past.iter().flatten().all(|past| past.abs() < 1e-9))
    }

    fn run(&mut self, sound: &mut [f64]) {
        let filter = self.filter;
        for frame in sound.as_chunks_mut::<2>().0 {
            for (sample, past) in frame.iter_mut().zip(&mut self.past) {
                *sample = filter.run(past, *sample);
            }
        }
    }
}

pub struct Filter {
    curve: Arc<Curve>,
    rate: f64,
    bands: [Band; BANDS],
    effects: Effects,
    limiter: Limiter,
    /// The level now, in decibels, and as what the sound is multiplied by.
    level: f64,
    factor: f64,
    /// The share of what is left that a gain goes in one step.
    pace: f64,
}

impl Filter {
    /// It opens with the curve as it is set, not on its way there.
    pub fn new(curve: Arc<Curve>, rate: f64) -> Filter {
        let (gains, level, effect) = curve.get();
        let band = |band: usize| {
            let centre = f64::from(Tone::BANDS[band]);
            let mut made = Band { centre: if centre < rate / 2.0 { centre } else { 0.0 }, ..Band::default() };
            made.tune(gains[band], rate);
            made
        };
        Filter {
            curve,
            rate,
            bands: std::array::from_fn(band),
            effects: Effects::new(effect, rate),
            limiter: Limiter::new(rate),
            level,
            factor: decibels(level),
            pace: 1.0 - (-(STEP as f64) / (GLIDE * rate)).exp(),
        }
    }

    /// Shapes interleaved stereo in place. No allocation, no lock, no wait.
    pub fn process(&mut self, sound: &mut [f32]) {
        let (gains, level, effect) = self.curve.get();
        let mut wide = [0.0f64; STEP * 2];
        for part in sound.chunks_mut(STEP * 2) {
            let wide = &mut wide[..part.len()];
            for (wide, sample) in wide.iter_mut().zip(&*part) {
                // One that is no number would stay in the filters for good, and nothing after it be one.
                *wide = if sample.is_finite() { f64::from(*sample) } else { 0.0 };
            }
            for (band, goal) in self.bands.iter_mut().zip(gains) {
                if band.gain != goal {
                    band.tune(toward(band.gain, goal, self.pace), self.rate);
                }
                if !band.is_idle() {
                    band.run(wide);
                }
            }
            self.effects.run(effect, wide);
            // The level goes in a straight line from one step to the next.
            self.level = toward(self.level, level, self.pace);
            let (from, to) = (self.factor, decibels(self.level));
            self.factor = to;
            let frames = (part.len() / 2).max(1) as f64;
            for (index, sample) in wide.iter_mut().enumerate() {
                *sample *= from + (to - from) * ((index / 2 + 1) as f64 / frames);
            }
            self.limiter.hold(wide);
            for (sample, wide) in part.iter_mut().zip(&*wide) {
                *sample = *wide as f32;
            }
        }
    }

    /// Forgets the sound so far, as after a gap in it.
    pub fn rest(&mut self) {
        for band in &mut self.bands {
            band.past = Default::default();
        }
        self.effects.rest();
        self.limiter.rest();
    }
}

fn decibels(gain: f64) -> f64 {
    10f64.powf(gain / 20.0)
}

/// Part of the way there, and the whole of it once the rest can't be heard.
fn toward(now: f64, goal: f64, pace: f64) -> f64 {
    let next = now + (goal - now) * pace;
    if (goal - next).abs() < 0.005 { goal } else { next }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tint_ui::settings::Curve as Ready;

    /// Plays a tone and gives its level coming out against going in, in
    /// decibels, with the largest sample that came out. The first half lets the
    /// filters settle; whole periods are measured, or a low tone's level misreads.
    fn measure(filter: &mut Filter, tone: f64, rate: f64, amplitude: f64) -> (f64, f64) {
        let frames = (0.8 * rate) as usize;
        let mut sound: Vec<f32> = (0..frames)
            .flat_map(|frame| {
                let sample = (amplitude * (TAU * tone * frame as f64 / rate).sin()) as f32;
                [sample, sample]
            })
            .collect();
        sound.chunks_mut(1024).for_each(|block| filter.process(block));
        let period = rate / tone;
        let counted = ((frames / 2) as f64 / period).floor() * period;
        let heard = &sound[frames / 2 * 2..][..counted as usize * 2];
        let power = heard.iter().map(|sample| f64::from(*sample).powi(2)).sum::<f64>() / heard.len() as f64;
        let peak = heard.iter().fold(0.0f32, |peak, sample| peak.max(sample.abs()));
        (20.0 * (power.sqrt() / (amplitude / 2f64.sqrt())).max(1e-9).log10(), f64::from(peak))
    }

    fn playing(voice: Voice, rate: f64) -> Filter {
        let curve = Arc::new(Curve::default());
        curve.set(&voice, rate);
        Filter::new(curve, rate)
    }

    fn bands(gains: impl Fn(usize) -> f32) -> Voice {
        Voice { on: true, tone: Tone { gains: std::array::from_fn(gains), pro: true, preamp: None }, effect: Effect::None }
    }

    fn with(effect: Effect) -> Voice {
        Voice { on: true, effect, ..Voice::default() }
    }

    /// Band centres and the points between them, where neighbours add up.
    fn tones() -> Vec<f64> {
        let mut tones = vec![22.0];
        tones.extend(Tone::BANDS.iter().flat_map(|centre| [f64::from(*centre), f64::from(*centre) * 1.41]).filter(|tone| *tone < 20_000.0));
        tones
    }

    #[test]
    fn every_curve_does_what_settings_promise_and_no_tone_leaves_louder_than_it_came() {
        let mut voices: Vec<Voice> = Ready::ALL.iter().map(|curve| Voice { on: true, tone: curve.tone(false), effect: Effect::None }).collect();
        voices.push(bands(|_| 6.0));
        voices.push(bands(|band| if band % 2 == 0 { 6.0 } else { -6.0 }));
        let check = |rate: f64| {
            for voice in &voices {
                let level = f64::from(voice.tone.level(rate as f32));
                let sweep = voice.tone.sweep(rate as f32);
                let mut filter = playing(*voice, rate);
                let mut loudest = f64::MIN;
                for tone in tones() {
                    let (came, peak) = measure(&mut filter, tone, rate, 0.25);
                    let promised = f64::from(sweep(tone as f32)) + level;
                    assert!((came - promised).abs() < 0.2, "{tone} Hz at {rate}: {came:.2} dB for {promised:.2}, {:?}", voice.tone.gains);
                    assert!(peak <= 0.25 * 1.06, "{tone} Hz at {rate} came out {:.2} times as loud", peak / 0.25);
                    loudest = loudest.max(came);
                }
                assert!(loudest < 0.1, "{loudest:.2} dB");
                // A level lower than the boost needs would make it quiet for nothing.
                assert!(loudest > -1.5 || level == 0.0, "{loudest:.2} dB with a level of {level:.2}");
            }
        };
        std::thread::scope(|scope| [44_100.0, 48_000.0, 96_000.0].map(|rate| scope.spawn(move || check(rate))).map(|thread| thread.join().unwrap()));
    }

    #[test]
    fn flat_changes_nothing_and_a_full_scale_bass_note_does_not_clip() {
        let mut filter = playing(bands(|_| 0.0), 48_000.0);
        let mut sound: Vec<f32> = (0..2048).map(|index| (index as f32 * 0.37).sin()).collect();
        let before = sound.clone();
        filter.process(&mut sound);
        assert_eq!(sound, before);
        let boost = Voice { on: true, tone: Ready::BassBoost.tone(false), effect: Effect::None };
        let (_, peak) = measure(&mut playing(boost, 48_000.0), 50.0, 48_000.0, 1.0);
        assert!(peak <= 1.0, "{peak}");
        // Turned up by hand it would go far over, and what the limiter lets out still doesn't.
        let mut loud = boost;
        loud.tone.trim(6.0);
        let (level, peak) = measure(&mut playing(loud, 48_000.0), 50.0, 48_000.0, 1.0);
        assert!(peak <= 1.0 && level > -0.5, "{peak}, {level} dB");
    }

    /// A headset in a call runs at a rate that has no room for the highest bands.
    #[test]
    fn a_rate_too_low_for_a_band_leaves_it_out() {
        for rate in [8_000.0, 16_000.0, 24_000.0] {
            let voice = bands(|_| 6.0);
            let sweep = voice.tone.sweep(rate as f32);
            let mut filter = playing(voice, rate);
            for tone in tones().into_iter().filter(|tone| *tone < rate * 0.45) {
                let (came, _) = measure(&mut filter, tone, rate, 0.25);
                let promised = sweep(tone as f32) + voice.tone.level(rate as f32);
                assert!((came - f64::from(promised)).abs() < 0.2, "{tone} Hz at {rate}: {came:.2} dB for {promised:.2}");
            }
        }
    }

    /// As it is when a slider is dragged: the sound follows, without a jump.
    #[test]
    fn a_change_while_playing_takes_hold_without_a_click() {
        let rate = 48_000.0;
        let tone = |frame: usize| (0.5 * (TAU * 200.0 * frame as f64 / rate).sin()) as f32;
        // Between two frames a 200 Hz tone at this level moves 0.0131 at the most. An echo and a
        // cavern add to it what they give back.
        let effects = [(Effect::Underwater, 0.02), (Effect::Chorus, 0.02), (Effect::Echo, 0.03), (Effect::Reverb, 0.05)];
        for (to, most) in effects.map(|(effect, most)| (with(effect), most)).into_iter().chain([(bands(|_| -6.0), 0.02)]) {
            let curve = Arc::new(Curve::default());
            let mut filter = Filter::new(curve.clone(), rate);
            let mut sound: Vec<f32> = (0..19_200).flat_map(|frame| [tone(frame); 2]).collect();
            for (index, block) in sound.chunks_mut(1024).enumerate() {
                match index {
                    4 => curve.set(&to, rate),
                    24 => curve.set(&bands(|_| 0.0), rate),
                    _ => {}
                }
                filter.process(block);
            }
            let steepest = sound.as_chunks::<2>().0.windows(2).map(|frames| (frames[0][0] - frames[1][0]).abs()).fold(0.0f32, f32::max);
            assert!(steepest < most, "a step of {steepest} for {to:?}");
            let (level, _) = measure(&mut filter, 200.0, rate, 0.25);
            assert!(level.abs() < 0.1, "{level} dB after going back to flat from {to:?}");
        }
    }

    #[test]
    fn an_effect_is_heard_and_stays_within_full_scale() {
        for effect in &Effect::ALL[1..] {
            for rate in [44_100.0, 48_000.0, 96_000.0] {
                let mut filter = playing(with(*effect), rate);
                // Loud, and different in each ear.
                let tone = |frame: usize, pitch: f64| (0.95 * (TAU * pitch * frame as f64 / rate).sin()) as f32;
                let before: Vec<f32> = (0..rate as usize).flat_map(|frame| [tone(frame, 440.0), tone(frame, 3000.0)]).collect();
                let mut sound = before.clone();
                sound.chunks_mut(1000).for_each(|block| filter.process(block));
                assert!(sound.iter().all(|sample| sample.is_finite() && sample.abs() <= 1.0), "{effect:?}");
                let changed = sound.iter().zip(&before).map(|(after, before)| f64::from((after - before).abs())).sum::<f64>() / before.len() as f64;
                assert!(changed > 0.02, "{effect:?} at {rate} changes {changed}");
                // Nothing goes on forever: a second of silence, and it is nearly over.
                let mut rest = vec![0.0f32; rate as usize * 4];
                rest.chunks_mut(1024).for_each(|block| filter.process(block));
                let left = rest[rate as usize * 3..].iter().fold(0.0f32, |peak, sample| peak.max(sample.abs()));
                assert!(left < 0.01, "{effect:?} at {rate} leaves {left}");
            }
        }
    }

    #[test]
    fn each_effect_does_what_its_name_says() {
        let rate = 48_000.0;
        let level = |effect, tone| measure(&mut playing(with(effect), rate), tone, rate, 0.25).0;
        assert!(level(Effect::Underwater, 180.0) > -1.5 && level(Effect::Underwater, 5000.0) < -40.0);
        assert!(level(Effect::UnderwaterWave, 180.0) > -1.5 && level(Effect::UnderwaterWave, 5000.0) < -35.0);
        assert!(level(Effect::Telephone, 1000.0) > -1.0 && level(Effect::Telephone, 60.0) < -25.0 && level(Effect::Telephone, 12_000.0) < -20.0);
        assert!(level(Effect::LoFi, 500.0) > -1.0 && level(Effect::LoFi, 14_000.0) < -20.0);
        // A click comes back when it should, and as loud.
        let after = |effect, seconds: f64| {
            let mut sound = vec![0.0f32; 48_000];
            sound[..2].fill(0.5);
            playing(with(effect), rate).process(&mut sound);
            sound[(seconds * rate).round() as usize * 2] / 0.5
        };
        assert!((after(Effect::Echo, 0.24) - 0.48).abs() < 0.001 && (after(Effect::Echo, 0.48) - 0.48 * 0.32).abs() < 0.001);
        assert!((after(Effect::Reverb, 0.0) - 0.8).abs() < 0.001);
        assert!(after(Effect::Reverb, 0.0297) > 0.1 && after(Effect::Reverb, 0.0411) > 0.1);
        assert!((after(Effect::Chorus, 0.0) - 0.72).abs() < 0.001);
    }

    /// It would go round in the filters, and in an echo, until Tint is closed.
    #[test]
    fn a_sample_that_is_no_number_is_silence_and_the_music_goes_on() {
        let rate = 48_000.0;
        for voice in Effect::ALL.iter().map(|effect| with(*effect)).chain([bands(|_| 3.0)]) {
            let mut filter = playing(voice, rate);
            let (before, _) = measure(&mut filter, 1000.0, rate, 0.25);
            let mut odd = [0.1f32; 512];
            (odd[200], odd[301]) = (f32::NAN, f32::INFINITY);
            filter.process(&mut odd);
            assert!(odd.iter().all(|sample| sample.is_finite()), "{voice:?} lets it through");
            let (after, _) = measure(&mut filter, 1000.0, rate, 0.25);
            // Some effects come and go by a decibel.
            assert!((after - before).abs() < 2.0, "{voice:?}: {before} dB before, {after} after");
        }
    }

    #[test]
    fn the_limiter_turns_both_ears_down_together_and_lets_go() {
        let mut limiter = Limiter::new(48_000.0);
        let mut sound = [2.0, -0.8, 0.5, 0.5];
        limiter.hold(&mut sound);
        assert_eq!(sound[..2], [1.0, -0.4]);
        assert!((0.25..0.26).contains(&sound[2]) && sound[2] == sound[3]);
        limiter.hold(&mut [0.0; 96_000]);
        let mut after = [0.9, -0.3];
        limiter.hold(&mut after);
        assert_eq!(after, [0.9, -0.3]);
    }

    /// It runs in the thread that plays, which has no time to spare.
    #[test]
    #[ignore = "a benchmark, for a release build: --ignored --nocapture"]
    fn how_long_a_second_of_sound_takes() {
        for (name, voice) in [("twelve bands", bands(|_| 3.0)), ("a wave", with(Effect::UnderwaterWave)), ("a cavern", with(Effect::Reverb))] {
            let mut filter = playing(voice, 48_000.0);
            let mut sound: Vec<f32> = (0..96_000).map(|index| (index as f32 * 0.037).sin() * 0.5).collect();
            let began = std::time::Instant::now();
            for _ in 0..20 {
                sound.chunks_mut(1024).for_each(|block| filter.process(block));
            }
            println!("{name}: {:.2} ms", began.elapsed().as_secs_f64() * 1000.0 / 20.0);
        }
    }
}
