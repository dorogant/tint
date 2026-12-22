//! The equalizer itself: ten peaking filters, an octave apart and an octave
//! wide, run by the thread that plays. The formulas are Bristow-Johnson's, the
//! ones `Equalizer::response` promises by, so the headroom worked out from that
//! promise holds.

use std::f64::consts::{LN_2, PI};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use tint_ui::settings::Equalizer;

const BANDS: usize = Equalizer::BANDS.len();
/// Frames between two steps of a gain on its way to where it was set.
const STEP: usize = 32;
/// Seconds a gain takes to cover most of the way: a slider being dragged is
/// heard at once, and no step of it as a click.
const GLIDE: f64 = 0.04;

/// What the listener set, on its way to the thread that plays: decibels a band,
/// and the headroom that pays for them.
#[derive(Default)]
pub struct Curve {
    gains: [AtomicU32; BANDS],
    headroom: AtomicU32,
}

impl Curve {
    /// `rate` is the one it will be played at: the bands' reach depends on it a little.
    pub fn set(&self, equalizer: &Equalizer, rate: f64) {
        for (held, gain) in self.gains.iter().zip(equalizer.gains) {
            held.store(gain.to_bits(), Ordering::Relaxed);
        }
        self.headroom.store(equalizer.headroom(rate as f32).to_bits(), Ordering::Relaxed);
    }

    fn get(&self) -> ([f64; BANDS], f64) {
        let read = |held: &AtomicU32| f64::from(f32::from_bits(held.load(Ordering::Relaxed)));
        (std::array::from_fn(|band| read(&self.gains[band])), read(&self.headroom))
    }
}

/// One filter. Its coefficients are worked out again only while its gain moves.
#[derive(Clone, Copy, Default)]
struct Band {
    /// Half its width and its place, as the formulas take them. 0 for a band the rate can't carry.
    alpha: f64,
    cosine: f64,
    gain: f64,
    /// b0, b1 (which is also a1), b2 and a2, over a0.
    b: [f64; 3],
    a2: f64,
    /// What it remembers of the sound: two numbers a channel.
    past: [[f64; 2]; 2],
}

impl Band {
    fn new(centre: f64, rate: f64) -> Band {
        if centre >= rate / 2.0 {
            return Band::default();
        }
        let w = 2.0 * PI * centre / rate;
        let mut band = Band { alpha: w.sin() * (LN_2 / 2.0 * w / w.sin()).sinh(), cosine: -2.0 * w.cos(), ..Band::default() };
        band.tune(0.0);
        band
    }

    fn tune(&mut self, gain: f64) {
        let a = 10f64.powf(gain / 40.0);
        let over = 1.0 / (1.0 + self.alpha / a);
        self.gain = gain;
        self.b = [(1.0 + self.alpha * a) * over, self.cosine * over, (1.0 - self.alpha * a) * over];
        self.a2 = (1.0 - self.alpha / a) * over;
    }

    /// Flat, and with nothing left of the sound it shaped before.
    fn is_idle(&self) -> bool {
        self.alpha == 0.0 || (self.gain == 0.0 && self.past.iter().flatten().all(|past| past.abs() < 1e-9))
    }

    fn run(&mut self, sound: &mut [f64]) {
        let ([b0, b1, b2], a2) = (self.b, self.a2);
        for frame in sound.as_chunks_mut::<2>().0 {
            for (sample, past) in frame.iter_mut().zip(&mut self.past) {
                let x = *sample;
                let y = b0 * x + past[0];
                past[0] = b1 * (x - y) + past[1];
                past[1] = b2 * x - a2 * y;
                *sample = y;
            }
        }
    }
}

pub struct Filter {
    curve: Arc<Curve>,
    bands: [Band; BANDS],
    /// The headroom now, in decibels, and as what the sound is multiplied by.
    headroom: f64,
    level: f64,
    /// The share of what is left that a gain goes in one step.
    pace: f64,
}

impl Filter {
    /// It opens with the curve as it is set, not on its way there.
    pub fn new(curve: Arc<Curve>, rate: f64) -> Filter {
        let mut bands = Equalizer::BANDS.map(|centre| Band::new(f64::from(centre), rate));
        let (gains, headroom) = curve.get();
        for (band, gain) in bands.iter_mut().zip(gains) {
            band.tune(gain);
        }
        Filter { curve, bands, headroom, level: decibels(headroom), pace: 1.0 - (-(STEP as f64) / (GLIDE * rate)).exp() }
    }

    /// Shapes interleaved stereo in place. No allocation, no lock, no wait.
    pub fn process(&mut self, sound: &mut [f32]) {
        let (gains, headroom) = self.curve.get();
        let mut wide = [0.0f64; STEP * 2];
        for part in sound.chunks_mut(STEP * 2) {
            let wide = &mut wide[..part.len()];
            for (wide, sample) in wide.iter_mut().zip(&*part) {
                *wide = f64::from(*sample);
            }
            for (band, goal) in self.bands.iter_mut().zip(gains) {
                if band.gain != goal {
                    band.tune(toward(band.gain, goal, self.pace));
                }
                if !band.is_idle() {
                    band.run(wide);
                }
            }
            // The level goes in a straight line from one step to the next.
            self.headroom = toward(self.headroom, headroom, self.pace);
            let (from, to) = (self.level, decibels(self.headroom));
            self.level = to;
            let frames = (part.len() / 2).max(1) as f64;
            for (index, (sample, wide)) in part.iter_mut().zip(&*wide).enumerate() {
                let level = from + (to - from) * ((index / 2 + 1) as f64 / frames);
                *sample = (wide * level) as f32;
            }
        }
    }

    /// Forgets the sound so far, as after a gap in it.
    pub fn rest(&mut self) {
        for band in &mut self.bands {
            band.past = Default::default();
        }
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
                let sample = (amplitude * (2.0 * PI * tone * frame as f64 / rate).sin()) as f32;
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

    fn playing(equalizer: &Equalizer, rate: f64) -> Filter {
        let curve = Arc::new(Curve::default());
        curve.set(equalizer, rate);
        Filter::new(curve, rate)
    }

    fn set(gains: impl Fn(usize) -> f32) -> Equalizer {
        Equalizer { on: true, gains: std::array::from_fn(gains) }
    }

    /// Band centres and the points between them, where neighbours add up.
    fn tones() -> Vec<f64> {
        let mut tones = vec![22.0];
        tones.extend(Equalizer::BANDS.iter().flat_map(|centre| [f64::from(*centre), f64::from(*centre) * 1.41]).filter(|tone| *tone < 20_000.0));
        tones
    }

    #[test]
    fn every_curve_does_what_settings_promise_and_no_tone_leaves_louder_than_it_came() {
        let mut curves: Vec<Equalizer> = Ready::ALL.iter().map(|curve| Equalizer { on: true, gains: curve.gains() }).collect();
        curves.push(set(|_| 12.0));
        curves.push(set(|band| if band % 2 == 0 { 12.0 } else { -12.0 }));
        let check = |rate: f64| {
            for equalizer in &curves {
                let headroom = f64::from(equalizer.headroom(rate as f32));
                let mut filter = playing(equalizer, rate);
                let mut loudest = f64::MIN;
                for tone in tones() {
                    let (level, peak) = measure(&mut filter, tone, rate, 0.25);
                    let promised = f64::from(equalizer.response(tone as f32, rate as f32)) + headroom;
                    assert!((level - promised).abs() < 0.2, "{tone} Hz at {rate}: {level:.2} dB for {promised:.2}, {:?}", equalizer.gains);
                    assert!(peak <= 0.25 * 1.06, "{tone} Hz at {rate} came out {:.2} times as loud", peak / 0.25);
                    loudest = loudest.max(level);
                }
                assert!(loudest < 0.1, "{loudest:.2} dB");
                // Headroom beyond what the boost needs would make it quiet for nothing.
                assert!(loudest > -1.5 || headroom == 0.0, "{loudest:.2} dB with {headroom:.2} of headroom");
            }
        };
        std::thread::scope(|scope| [44_100.0, 48_000.0, 96_000.0].map(|rate| scope.spawn(move || check(rate))).map(|thread| thread.join().unwrap()));
    }

    #[test]
    fn flat_changes_nothing_and_a_full_scale_bass_note_does_not_clip() {
        let mut filter = playing(&set(|_| 0.0), 48_000.0);
        let mut sound: Vec<f32> = (0..2048).map(|index| (index as f32 * 0.37).sin()).collect();
        let before = sound.clone();
        filter.process(&mut sound);
        assert_eq!(sound, before);
        let boost = Equalizer { on: true, gains: Ready::BassBoost.gains() };
        let (_, peak) = measure(&mut playing(&boost, 48_000.0), 50.0, 48_000.0, 1.0);
        assert!(peak <= 1.03, "{peak}");
    }

    /// As it is when a slider is dragged: the sound follows, without a jump.
    #[test]
    fn a_change_while_playing_takes_hold_without_a_click() {
        let rate = 48_000.0;
        let curve = Arc::new(Curve::default());
        let mut filter = Filter::new(curve.clone(), rate);
        let tone = |frame: usize| (0.5 * (2.0 * PI * 200.0 * frame as f64 / rate).sin()) as f32;
        let mut sound: Vec<f32> = (0..9600).flat_map(|frame| [tone(frame); 2]).collect();
        for (index, block) in sound.chunks_mut(1024).enumerate() {
            if index == 4 {
                curve.set(&set(|_| -12.0), rate);
            }
            filter.process(block);
        }
        // Between two frames a 200 Hz tone at this level moves 0.0131 at the most.
        let steepest = sound.as_chunks::<2>().0.windows(2).map(|frames| (frames[0][0] - frames[1][0]).abs()).fold(0.0f32, f32::max);
        assert!(steepest < 0.02, "a step of {steepest}");
        curve.set(&set(|_| 0.0), rate);
        let (level, _) = measure(&mut filter, 200.0, rate, 0.25);
        assert!(level.abs() < 0.1, "{level} dB after going back to flat");
    }
}
