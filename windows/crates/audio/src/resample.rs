//! Brings sound captured at another rate to the 44.1 kHz the analysis is tuned
//! to. The tap asks Windows for 44.1 kHz and normally gets it, so this is for
//! the day it doesn't, and for sound that comes from anywhere else.
//!
//! A windowed-sinc filter, a table of it at 256 positions between two samples
//! and a straight line between neighbouring positions. Only the analysis reads
//! the result: what matters is that everything up to 16 kHz, where the bands
//! end, arrives at its own level and that nothing folds down into them.

use crate::analyzer::SAMPLE_RATE;

/// Filter positions tabulated between two input samples.
const PHASES: usize = 256;
/// Filter taps at rates up to 44.1 kHz; above, as many more as the rate is higher.
const TAPS: usize = 32;
/// The Kaiser window's shape: side lobes about 90 dB down.
const BETA: f64 = 9.0;
/// Stereo frames handed on at a time.
const BLOCK: usize = 512;

/// A stream of interleaved stereo at one rate turned into the same at 44.1 kHz.
/// Everything is allocated in `new`; `process` allocates nothing.
pub struct Resampler {
    from: u32,
    taps: usize,
    /// `PHASES + 1` rows of `taps` coefficients; row `p` places the output
    /// `p / PHASES` of a sample past the window's middle.
    table: Box<[f32]>,
    /// The last `taps` input frames, written twice over so that they can always
    /// be read as one run.
    history: Box<[f32]>,
    write: usize,
    /// Where the next output falls after the newest input frame, in output
    /// periods (1 / 44100 of an input frame's share of the ratio).
    position: u64,
    block: Box<[f32]>,
}

impl Resampler {
    /// For input at `from` Hz, which must be between 8 kHz and 384 kHz.
    pub fn new(from: u32) -> Option<Self> {
        if !(8_000..=384_000).contains(&from) {
            return None;
        }
        let to = SAMPLE_RATE;
        let ratio = (from as f64 / to as f64).max(1.0);
        let taps = ((TAPS as f64 * ratio).ceil() as usize).next_multiple_of(2);
        // Half the level at 0.475 of the lower rate: 20.9 kHz when coming down
        // from 48 kHz. With these taps the filter is flat to 17 kHz and shut by
        // 25 kHz, so nothing that could fold under 16 kHz gets through.
        let cutoff = 0.475 * from.min(to) as f64 / from as f64;
        let middle = (taps / 2 - 1) as f64;
        let mut table = vec![0.0_f32; (PHASES + 1) * taps].into_boxed_slice();
        for (phase, row) in table.chunks_exact_mut(taps).enumerate() {
            let fraction = phase as f64 / PHASES as f64;
            let mut coefficients = [0.0_f64; 512];
            let mut sum = 0.0;
            for (tap, value) in coefficients[..taps].iter_mut().enumerate() {
                let x = tap as f64 - middle - fraction;
                let edge = x / (taps / 2) as f64;
                let window = if edge.abs() < 1.0 { bessel(BETA * (1.0 - edge * edge).sqrt()) / bessel(BETA) } else { 0.0 };
                let angle = std::f64::consts::TAU * cutoff * x;
                let sinc = if angle.abs() < 1e-9 { 1.0 } else { angle.sin() / angle };
                *value = 2.0 * cutoff * sinc * window;
                sum += *value;
            }
            // Each row adds up to one, so a steady level comes through as it
            // went in wherever between two samples the output falls.
            for (slot, value) in row.iter_mut().zip(&coefficients[..taps]) {
                *slot = (value / sum) as f32;
            }
        }
        Some(Self {
            from,
            taps,
            table,
            history: vec![0.0; taps * 4].into_boxed_slice(),
            write: 0,
            position: 0,
            block: vec![0.0; BLOCK * 2].into_boxed_slice(),
        })
    }

    /// The rate of the input, in Hz.
    pub fn input_rate(&self) -> u32 {
        self.from
    }

    /// How far the output lags the input, in seconds: half the filter's length.
    pub fn delay(&self) -> f64 {
        (self.taps / 2) as f64 / self.from as f64
    }

    /// Forgets the sound so far, as after a gap in the capture.
    pub fn reset(&mut self) {
        self.history.fill(0.0);
        self.write = 0;
        self.position = 0;
    }

    /// Takes interleaved stereo at the input rate and hands the same sound at
    /// 44.1 kHz to `output`, interleaved, in blocks of up to 512 frames.
    pub fn process(&mut self, input: &[f32], mut output: impl FnMut(&[f32])) {
        let (from, to) = (self.from as u64, SAMPLE_RATE as u64);
        let taps = self.taps;
        let mut filled = 0;
        for frame in input.chunks_exact(2) {
            for copy in [self.write, self.write + taps] {
                self.history[copy * 2] = frame[0];
                self.history[copy * 2 + 1] = frame[1];
            }
            self.write = (self.write + 1) % taps;
            // The last `taps` frames, oldest first, in one run.
            let window = &self.history[self.write * 2..(self.write + taps) * 2];
            while self.position < to {
                let place = self.position as f64 / to as f64 * PHASES as f64;
                let phase = (place as usize).min(PHASES - 1);
                let blend = (place - phase as f64) as f32;
                let near = &self.table[phase * taps..(phase + 1) * taps];
                let far = &self.table[(phase + 1) * taps..(phase + 2) * taps];
                let (mut left, mut right) = ([0.0_f32; 2], [0.0_f32; 2]);
                for ((pair, a), b) in window.chunks_exact(2).zip(near).zip(far) {
                    left[0] += pair[0] * a;
                    left[1] += pair[0] * b;
                    right[0] += pair[1] * a;
                    right[1] += pair[1] * b;
                }
                self.block[filled * 2] = left[0] + (left[1] - left[0]) * blend;
                self.block[filled * 2 + 1] = right[0] + (right[1] - right[0]) * blend;
                filled += 1;
                if filled == BLOCK {
                    output(&self.block);
                    filled = 0;
                }
                self.position += from;
            }
            self.position -= to;
        }
        if filled > 0 {
            output(&self.block[..filled * 2]);
        }
    }
}

/// The modified Bessel function of the first kind and order zero, by its series.
fn bessel(x: f64) -> f64 {
    let quarter = x * x / 4.0;
    let (mut sum, mut term) = (1.0, 1.0);
    for k in 1..64 {
        term *= quarter / (k * k) as f64;
        sum += term;
        if term < sum * 1e-17 {
            break;
        }
    }
    sum
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(rate: u32, frequency: f64, frames: usize) -> Vec<f32> {
        (0..frames)
            .flat_map(|n| {
                let value = (std::f64::consts::TAU * frequency * n as f64 / rate as f64).sin() as f32;
                [0.5 * value, -0.25 * value]
            })
            .collect()
    }

    fn resampled(rate: u32, input: &[f32]) -> (Vec<f32>, f64) {
        let mut resampler = Resampler::new(rate).unwrap();
        let mut out = Vec::new();
        // In uneven pieces, as a capture delivers them.
        for piece in input.chunks(2 * 441) {
            resampler.process(piece, |block| out.extend_from_slice(block));
        }
        (out, resampler.delay())
    }

    /// The largest difference between a resampled tone and the same tone
    /// computed at 44.1 kHz, as a share of its amplitude, once the filter is full.
    fn error(rate: u32, frequency: f64) -> f64 {
        let (out, delay) = resampled(rate, &tone(rate, frequency, rate as usize / 2));
        let mut worst = 0.0_f64;
        for (n, frame) in out.chunks_exact(2).enumerate().skip(1000) {
            let time = n as f64 / SAMPLE_RATE as f64 - delay;
            let ideal = (std::f64::consts::TAU * frequency * time).sin();
            worst = worst.max((frame[0] as f64 - 0.5 * ideal).abs() / 0.5).max((frame[1] as f64 + 0.25 * ideal).abs() / 0.25);
        }
        worst
    }

    #[test]
    fn a_tone_arrives_at_its_pitch_and_level() {
        for rate in [48_000, 96_000, 192_000, 32_000, 22_050] {
            for frequency in [100.0, 1000.0, 5000.0] {
                let worst = error(rate, frequency);
                println!("{rate} Hz, a {frequency} Hz tone: off by at most {:.1} dB", 20.0 * worst.log10());
                assert!(worst < 1e-3, "{frequency} Hz from {rate} Hz is off by {worst}");
            }
        }
    }

    #[test]
    fn the_top_of_the_bands_keeps_its_level() {
        for rate in [48_000, 96_000, 192_000] {
            let worst = error(rate, 16_000.0);
            assert!(worst < 0.012, "16 kHz from {rate} Hz is off by {worst} (0.1 dB is 0.012)");
        }
    }

    #[test]
    fn what_would_fold_into_the_bands_is_shut_out() {
        // 30 kHz at 96 kHz would land on 14.1 kHz at 44.1 kHz.
        for (rate, frequency) in [(96_000, 30_000.0), (192_000, 30_000.0), (192_000, 60_000.0)] {
            let (out, _) = resampled(rate, &tone(rate, frequency, rate as usize / 2));
            let peak = out[2000..].iter().fold(0.0_f32, |peak, value| peak.max(value.abs()));
            println!("{frequency} Hz at {rate} Hz leaves {:.1} dB", 20.0 * (peak / 0.5).log10());
            assert!(peak < 0.5e-3, "{frequency} Hz at {rate} Hz leaves {peak}");
        }
    }

    #[test]
    fn the_same_rate_passes_through_and_lengths_follow_the_ratio() {
        let input = tone(44_100, 440.0, 4410);
        let (out, delay) = resampled(44_100, &input);
        assert_eq!(out.len(), input.len());
        let lag = (delay * 44_100.0).round() as usize;
        for n in 100..4000 {
            assert!((out[(n + lag) * 2] - input[n * 2]).abs() < 1e-4);
        }
        for rate in [48_000_u32, 96_000, 32_000] {
            let (out, _) = resampled(rate, &tone(rate, 440.0, rate as usize));
            let frames = out.len() as i64 / 2;
            assert!((frames - 44_100).abs() <= 1, "a second at {rate} Hz became {frames} frames");
        }
    }

    #[test]
    fn rates_nobody_captures_at_are_refused() {
        assert!(Resampler::new(0).is_none());
        assert!(Resampler::new(4_000).is_none());
        assert!(Resampler::new(768_000).is_none());
    }
}
