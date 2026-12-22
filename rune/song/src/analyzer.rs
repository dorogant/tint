//! The Mac app's `SpectrumAnalyzer` (Sources/Floe/Visualization/SpectrumAnalyzer.swift),
//! statement for statement: the same window, the same scaling, the same order of
//! arithmetic, so a frame here is the frame the Mac would have made of the same
//! samples. `tests/swift.rs` holds it to the Swift code itself.
//!
//! Everything is tuned to 44.1 kHz and 30 frames a second and none of it is
//! derived from a rate: a 2048-sample window is 46 ms and a bin 21.5 Hz, which is
//! what makes the lowest bass bands one bin each, and the hit and tempo followers
//! count frames. Sound at another rate goes through a resampler first.

// Indexed loops over several arrays at once keep each line next to the Swift one it is a
// copy of.
#![allow(clippy::needless_range_loop)]

use std::ops::Range;
use std::sync::Arc;

use realfft::num_complex::Complex32;
use realfft::{RealFftPlanner, RealToComplex};

use crate::frame::{BANDS, MusicLayers, Partials, SpectrumFrame};
use crate::memory::SongMemory;
use crate::pitch::PitchHistory;

/// Samples in the rolling window that is transformed for every frame.
pub const SIZE: usize = 2048;
/// The only rate the analysis is right at, in Hz.
pub const SAMPLE_RATE: u32 = 44_100;
/// Frames a second the hit and tempo followers assume.
pub const FRAME_RATE: f32 = 30.0;

const HALF: usize = SIZE / 2;
const RATE: f32 = SAMPLE_RATE as f32;
const FIRST_MID: usize = MusicLayers::MID_BANDS.start;
const MIDS: usize = MusicLayers::MID_BANDS.end - MusicLayers::MID_BANDS.start;
const HIGHS: usize = MusicLayers::HIGH_BANDS.end - MusicLayers::HIGH_BANDS.start;
const BASSES: usize = MusicLayers::BASS_BANDS.end - MusicLayers::BASS_BANDS.start;
/// The bands whose level between the peaks is taken: the mids and the highs.
const FLOORS: usize = BANDS - FIRST_MID;
/// vDSP's packed real transform returns twice the sum the textbook defines, and
/// the Swift code scales its power by (2 / size)² on top of that.
const SCALE: f32 = (2.0 / SIZE as f32) * (2.0 / SIZE as f32);
/// Frames without sound after which every tail has died away and the tempo is forgotten.
const TAIL_FRAMES: u32 = 90;
/// The loud end of the last phrase falls 2.5 dB a second: it holds the gain steady between
/// hits, and lets go after a change of dynamics.
const PEAK_RELEASE: f32 = 0.99045;
/// A side 14 dB below the centre halves what a bin has of the centre.
const SIDE_PENALTY: f32 = 25.0;

/// The transform's bins each band takes, as the Swift code computes them:
/// 40 Hz × 400^(i / 48) at 21.5 Hz a bin. Written out so that a maths library
/// whose `powf` rounds the other way can't move an edge; a test holds the table
/// to the formula.
const BAND_BINS: [(u16, u16); BANDS] = [
    (1, 2), (2, 3), (2, 3), (2, 3), (3, 4), (3, 4), (3, 4), (4, 5),
    (5, 6), (5, 6), (6, 7), (7, 8), (8, 9), (9, 10), (10, 12), (12, 13),
    (13, 15), (15, 17), (17, 19), (19, 22), (22, 25), (25, 28), (28, 32), (32, 37),
    (37, 42), (42, 47), (47, 54), (54, 61), (61, 69), (69, 78), (78, 89), (89, 100),
    (100, 114), (114, 129), (129, 146), (146, 166), (166, 188), (188, 213), (213, 241), (241, 273),
    (273, 310), (310, 351), (351, 398), (398, 450), (450, 510), (510, 578), (578, 655), (655, 743),
];

fn bins(band: usize) -> Range<usize> {
    BAND_BINS[band].0 as usize..BAND_BINS[band].1 as usize
}

/// A band's centre in Hz.
pub fn band_frequency(index: usize) -> f32 {
    40.0 * 400.0_f32.powf((index as f32 + 0.5) / BANDS as f32)
}

/// Turns stereo sound into the frames the visuals read. One per analysis thread;
/// every buffer is made here and nothing is allocated afterwards.
pub struct Analyzer {
    fft: Arc<dyn RealToComplex<f32>>,
    scratch: Box<[Complex32]>,
    spectrum: Box<[Complex32]>,
    window: Box<[f32]>,
    left: Box<[f32]>,
    right: Box<[f32]>,
    /// The window holds sound, and isn't clear already.
    has_samples: bool,
    weighted: Box<[f32]>,
    /// The power of the channels' half sum, bin by bin, and of their half difference.
    sum_power: Box<[f32]>,
    difference_power: Box<[f32]>,
    sorted: Box<[f32]>,
    smoothed: [f32; BANDS],
    average: [f32; BANDS],
    spread: [f32; BANDS],
    levels: [f32; BANDS],
    adapted: u32,
    level: f32,
    /// Frames since the last sound.
    empty_frames: u32,
    recent_peak: f32,
    last_treble: f32,
    /// Each band's unsmoothed level this frame, for onsets.
    raw: [f32; BANDS],
    /// The mids' power band by band, 1 being full scale: all of it, and the
    /// part the two channels share.
    mid_power: [f32; MIDS],
    shared_power: [f32; MIDS],
    /// Each band's level between its peaks, in the mids and highs (see `process`).
    raw_floor: [f32; FLOORS],
    layers: LayerAnalyzer,
    memory: SongMemory,
}

impl Default for Analyzer {
    fn default() -> Self {
        Self::new()
    }
}

impl Analyzer {
    pub fn new() -> Self {
        let fft = RealFftPlanner::<f32>::new().plan_fft_forward(SIZE);
        let scratch = fft.make_scratch_vec().into_boxed_slice();
        let spectrum = fft.make_output_vec().into_boxed_slice();
        // vDSP's normalised Hann window: √(2/3) (1 − cos 2πn/N), which has a mean
        // square of one. The Swift code's scaling takes that gain as given.
        let window = (0..SIZE)
            .map(|n| {
                let turn = n as f64 / SIZE as f64;
                ((2.0_f64 / 3.0).sqrt() * (1.0 - (std::f64::consts::TAU * turn).cos())) as f32
            })
            .collect();
        let zeros = |count: usize| vec![0.0_f32; count].into_boxed_slice();
        Self {
            fft,
            scratch,
            spectrum,
            window,
            left: zeros(SIZE),
            right: zeros(SIZE),
            has_samples: false,
            weighted: zeros(SIZE),
            sum_power: zeros(HALF),
            difference_power: zeros(HALF),
            sorted: zeros(HALF),
            smoothed: [0.0; BANDS],
            average: [0.0; BANDS],
            spread: [0.0; BANDS],
            levels: [0.0; BANDS],
            adapted: 0,
            level: 0.0,
            empty_frames: TAIL_FRAMES,
            recent_peak: 0.0,
            last_treble: 0.0,
            raw: [0.0; BANDS],
            mid_power: [0.0; MIDS],
            shared_power: [0.0; MIDS],
            raw_floor: [0.0; FLOORS],
            layers: LayerAnalyzer::new(),
            memory: SongMemory::new(),
        }
    }

    /// Starts afresh, for the sound that comes isn't what followed the last. With `keeping_themes`
    /// it is still the same song (a pause, a window nobody could see), and the phrases it has
    /// played may come back; without, it is another one, or another place in this one.
    pub fn reset(&mut self, keeping_themes: bool) {
        self.clear_window();
        self.empty_frames = TAIL_FRAMES;
        self.smoothed = [0.0; BANDS];
        self.average = [0.0; BANDS];
        self.spread = [0.0; BANDS];
        self.levels = [0.0; BANDS];
        self.adapted = 0;
        self.level = 0.0;
        self.recent_peak = 0.0;
        self.layers = LayerAnalyzer::new();
        if keeping_themes {
            self.memory.interrupt();
        } else {
            self.memory.forget();
        }
    }

    fn clear_window(&mut self) {
        self.last_treble = 0.0;
        if std::mem::take(&mut self.has_samples) {
            self.left.fill(0.0);
            self.right.fill(0.0);
        }
    }

    /// Missing input breaks the continuity of the FFT window. Fade the
    /// displayed envelopes, but never feed the old spectrum back as new sound.
    fn decay(&mut self) -> SpectrumFrame {
        // Once the tails and the tempo lock have expired, further decay only
        // multiplies subnormal floats. Keep the thread cheap through long gaps.
        if self.empty_frames >= TAIL_FRAMES {
            return SpectrumFrame::QUIET;
        }
        self.empty_frames += 1;
        self.recent_peak = if self.empty_frames == TAIL_FRAMES { 0.0 } else { self.recent_peak * PEAK_RELEASE };
        for value in &mut self.smoothed {
            *value *= 0.78;
        }
        self.level *= 0.78;
        self.adapt();
        let nothing = Sound {
            raw: &[0.0; BANDS],
            mids: &[0.0; MIDS],
            shared: &[0.0; MIDS],
            floor: &[0.0; FLOORS],
            rms: 0.0,
            stereo: 0.0,
            tones: &Partials::NONE,
            common: 0.0,
            edge: 0.0,
            centre: &[0.0; 8],
            gain: 0.0,
        };
        let layers = self.layers.update(&nothing, &mut self.memory);
        SpectrumFrame { bands: self.smoothed, levels: self.levels, rms: self.level, layers, partials: Partials::NONE, cut: false }
    }

    /// Appends the newest block to the rolling 46 ms window and analyses the
    /// window. Call it thirty times a second with what arrived since the last
    /// call, at 44.1 kHz; an empty block lets the frame fall away.
    ///
    /// Of a block longer than the window the newest `SIZE` samples are used (the
    /// Swift code would take the oldest, and is never handed one), and a sample
    /// that isn't a number counts as silence, where Swift takes its whole block for it.
    pub fn process(&mut self, left: &[f32], right: &[f32]) -> SpectrumFrame {
        let count = left.len().min(right.len());
        if count == 0 {
            self.clear_window();
            return self.decay();
        }
        let used = count.min(SIZE);
        self.has_samples = true;
        append(&left[count - used..count], &mut self.left);
        append(&right[count - used..count], &mut self.right);
        let rms = ((mean_square(&self.left) + mean_square(&self.right)) * 0.5).sqrt();
        if !(rms.is_finite() && rms > 0.0) {
            self.clear_window();
            return self.decay();
        }
        self.recent_peak = rms.max(self.recent_peak * PEAK_RELEASE);
        let peak_db = 20.0 * self.recent_peak.max(0.00001).log10();
        // Lift quiet recordings before the layer detector's −65 dB cutoff.
        // Taper back to zero near silence. Absolute bands, plate amplitudes
        // and visualizer levels keep their original scale.
        let gate = ((peak_db + 64.0) / 14.0).max(0.0).min(1.0);
        let gain = ((-19.0 - peak_db) * 1.45).max(0.0).min(30.0) * gate;
        let power_gain = 10.0_f32.powf(gain / 10.0);
        self.empty_frames = 0;
        self.level += (rms - self.level) * if rms > self.level { 0.8 } else { 0.18 };
        // The channels' half sum and half difference are transformed in place of
        // the channels: the two powers add up to the same total (L² + R² is
        // 2(M² + S²)), for the same two transforms, and their difference is the
        // power the channels share. A part mixed dead centre has all its power
        // there; one panned hard to a side, or spread wide, has none.
        for i in 0..SIZE {
            self.weighted[i] = (self.left[i] + self.right[i]) * 0.5 * self.window[i];
        }
        transform(&*self.fft, &mut self.weighted, &mut self.spectrum, &mut self.scratch, &mut self.sum_power);
        for i in 0..SIZE {
            self.weighted[i] = (self.left[i] - self.right[i]) * 0.5 * self.window[i];
        }
        transform(&*self.fft, &mut self.weighted, &mut self.spectrum, &mut self.scratch, &mut self.difference_power);
        let (mut side_power, mut total) = (0.0_f32, 0.0_f32);
        for i in 0..BANDS {
            let mut maximum = 0.0_f32;
            for bin in bins(i) {
                maximum = maximum.max(self.sum_power[bin] + self.difference_power[bin]);
            }
            let db = 10.0 * (maximum * SCALE).max(1e-12).log10();
            let target = ((db + 65.0) / 65.0).max(0.0).min(1.0);
            self.raw[i] = ((db + 65.0 + gain) / 65.0).max(0.0).min(1.0);
            self.smoothed[i] += (target - self.smoothed[i]) * if target > self.smoothed[i] { 0.82 } else { 0.18 };
            if !MusicLayers::MID_BANDS.contains(&i) {
                continue;
            }
            // Soft centre mask for each bin. A side component 14 dB below
            // the centre halves its weight. A solo can still get through
            // when a different note in the very same band is spread wide.
            let (mut energy, mut shared) = (0.0_f32, 0.0_f32);
            for bin in bins(i) {
                let (m, s) = (self.sum_power[bin], self.difference_power[bin]);
                energy += m + s;
                side_power += s;
                shared += m * (m / (m + SIDE_PENALTY * s + 1e-16));
            }
            total += energy;
            self.mid_power[i - FIRST_MID] = energy * SCALE * power_gain;
            self.shared_power[i - FIRST_MID] = shared * SCALE * power_gain;
        }
        // Each band's level between its peaks, from the mids up: the bin three
        // tenths of the way up the band's bins in order of power. A band's
        // level is its loudest bin, so a held note's partial decides it and a
        // drum's noise arriving in the twenty bins around that partial changes
        // nothing. Between the peaks it changes everything: this level jumps
        // with a hit and sits still through a note.
        let mut noise_floor = 0.0_f32;
        for i in FIRST_MID..BANDS {
            let range = bins(i);
            let (count, first) = (range.len(), range.start);
            for (k, bin) in range.enumerate() {
                self.sorted[k] = self.sum_power[bin] + self.difference_power[bin];
            }
            let third = (count - 1) * 3 / 10;
            let (_, value, _) = self.sorted[..count].select_nth_unstable_by(third, f32::total_cmp);
            let floor = *value * SCALE;
            if MusicLayers::MID_BANDS.contains(&i) {
                let mut lead_floor = floor;
                if count == 3 {
                    let peak_share = self.sum_power[first + 1] / (total + SIDE_PENALTY * side_power).max(1e-14);
                    lead_floor *= ((0.55 - peak_share) / 0.15).max(0.0).min(1.0);
                }
                noise_floor += count as f32 * lead_floor;
            }
            let db = 10.0 * floor.max(1e-12).log10() + gain;
            self.raw_floor[i - FIRST_MID] = ((db + 65.0) / 65.0).max(0.0).min(1.0);
        }
        self.adapt();
        // A centred drum roll can last as long as a note. Where the power
        // between peaks accounts for much of the mids, attenuate the lead
        // evidence before taking its temporal median. Use all the mids here.
        // Subtracting noise per narrow band also erased a voice over chords.
        let mid_energy = total * SCALE;
        let clarity = ((0.38 - noise_floor / mid_energy.max(1e-14)) * 6.0).max(0.0).min(1.0);
        for shared in &mut self.shared_power {
            *shared *= clarity;
        }
        let width = (2.0 * side_power / total.max(1e-12)).min(1.0) * (mid_energy * power_gain * 2500.0).min(1.0);
        let partials = self.tones();
        let mut centre = [0.0_f32; 8];
        for index in 0..Partials::COUNT {
            if partials.frequency[index] > 0.0 {
                let bin = (partials.frequency[index] * SIZE as f32 / RATE).round() as usize;
                let power = self.sum_power[bin];
                centre[index] = power / (power + SIDE_PENALTY * self.difference_power[bin]).max(1e-14);
            }
        }
        let edge = self.short_attack(used, power_gain);
        let sound = Sound {
            raw: &self.raw,
            mids: &self.mid_power,
            shared: &self.shared_power,
            floor: &self.raw_floor,
            rms: rms * power_gain.sqrt(),
            stereo: width,
            tones: &partials,
            common: 1.0 - side_power / total.max(1e-12),
            edge,
            centre: &centre,
            gain,
        };
        let layers = self.layers.update(&sound, &mut self.memory);
        SpectrumFrame { bands: self.smoothed, levels: self.levels, rms: self.level, layers, partials, cut: false }
    }

    /// A hat can start and decay inside the 46 ms bass window. Measure
    /// rises in the second difference (a high-pass) in ~11 ms slices of
    /// the new audio. Both stereo channels count, even in opposite phase.
    fn short_attack(&mut self, count: usize, gain: f32) -> f32 {
        if count < 32 {
            return 0.0;
        }
        let slices = ((count + 245) / 490).max(1);
        let mut attack = 0.0_f32;
        for i in 0..slices {
            let (from, to) = (i * count / slices, (i + 1) * count / slices);
            let slice = SIZE - count + from..SIZE - count + to;
            let energy = (treble(&self.left[slice.clone()]) + treble(&self.right[slice])) * 0.5;
            let ratio = energy / (self.last_treble + 1e-5 / gain).max(1e-12);
            attack = attack.max(((ratio - 1.8) / 6.0).min(1.0));
            self.last_treble = energy;
        }
        attack
    }

    /// The loudest peaks of the spectrum just transformed. A peak's bin is
    /// 21.5 Hz wide; a parabola through it and its two neighbours, in decibels,
    /// places a steady tone within a hertz or two (a 440 Hz sine reads 440.2).
    fn tones(&self) -> Partials {
        let bin_width = RATE / SIZE as f32;
        let first = ((Partials::LOWEST / bin_width) as usize).max(2);
        let last = ((Partials::HIGHEST / bin_width) as usize).min(HALF - 2);
        let power = |bin: usize| self.sum_power[bin] + self.difference_power[bin];
        let mut found = Partials::NONE;
        let (mut total, mut taken) = (0.0_f32, 0.0_f32);
        let (mut below, mut here) = (power(first - 1), power(first));
        for bin in first..=last {
            let above = power(bin + 1);
            let (lower, peak) = (below, here);
            below = here;
            here = above;
            let tilt = bin as f32 * bin_width / 1000.0;
            total += peak * tilt;
            if peak > lower && peak >= above && peak * SCALE > 1e-9 {
                // A Hann window spreads a tone over three bins; their sum is its power.
                let weight = (lower + peak + above) * tilt;
                let mut slot = Partials::COUNT - 1;
                if weight > found.amplitude[slot] {
                    while slot > 0 && weight > found.amplitude[slot - 1] {
                        found.amplitude[slot] = found.amplitude[slot - 1];
                        found.frequency[slot] = found.frequency[slot - 1];
                        slot -= 1;
                    }
                    let (a, b, c) = (lower.max(1e-20).log10(), peak.log10(), above.max(1e-20).log10());
                    let curve = a - 2.0 * b + c;
                    let offset = if curve < 0.0 { (0.5 * (a - c) / curve).max(-0.5).min(0.5) } else { 0.0 };
                    found.amplitude[slot] = weight;
                    found.frequency[slot] = (bin as f32 + offset) * bin_width;
                }
            }
        }
        // Powers until here, for the sorting; amplitudes from here on.
        for i in 0..Partials::COUNT {
            taken += found.amplitude[i];
            found.amplitude[i] = (found.amplitude[i] * SCALE).sqrt();
        }
        found.rest = ((total - taken).max(0.0) * SCALE).sqrt();
        found
    }

    /// Shows each band against its own last couple of seconds: hits stand out
    /// wherever they land in the spectrum, and a band that's simply always loud
    /// settles mid-way. A share of absolute energy keeps quiet bands low, and
    /// silence stays flat.
    fn adapt(&mut self) {
        self.adapted = self.adapted.saturating_add(1);
        let rate = (1.0 / self.adapted as f32).max(0.02); // learn quickly after a reset
        for i in 0..BANDS {
            let value = self.smoothed[i];
            self.average[i] += (value - self.average[i]) * rate;
            self.spread[i] += ((value - self.average[i]).abs() - self.spread[i]) * rate;
            let relative = 0.5 + (value - self.average[i]) / self.spread[i].max(0.03) * 0.22;
            let presence = ((value - 0.12) / 0.3).max(0.0).min(1.0);
            self.levels[i] = (0.75 * relative + 0.25 * value).max(0.0).min(1.0) * presence;
        }
    }
}

/// The mean square of the samples' second difference: what is left above a few kilohertz.
fn treble(samples: &[f32]) -> f32 {
    let sum = samples.windows(3).fold(0.0_f32, |sum, x| {
        let bend = (x[2] - x[1]) - (x[1] - x[0]);
        sum + bend * bend
    });
    sum / (samples.len() - 2) as f32
}

fn mean_square(samples: &[f32]) -> f32 {
    samples.iter().map(|sample| sample * sample).sum::<f32>() / samples.len() as f32
}

fn append(input: &[f32], buffer: &mut [f32]) {
    let kept = buffer.len() - input.len();
    buffer.copy_within(input.len().., 0);
    for (slot, &sample) in buffer[kept..].iter_mut().zip(input) {
        *slot = if sample.is_finite() { sample } else { 0.0 };
    }
}

/// The power of each bin of `samples`, which the transform uses up, on vDSP's
/// scale: its packed real transform gives twice the textbook sum, and the bin it
/// keeps Nyquist in is left out as the Swift code leaves it out.
fn transform(fft: &dyn RealToComplex<f32>, samples: &mut [f32], spectrum: &mut [Complex32], scratch: &mut [Complex32], power: &mut [f32]) {
    // The lengths are fixed when the analyzer is made, so this cannot fail; a
    // spectrum of silence is the harmless answer if it ever did.
    if fft.process_with_scratch(samples, spectrum, scratch).is_err() {
        power.fill(0.0);
        return;
    }
    for (value, bin) in power.iter_mut().zip(spectrum.iter()) {
        let (re, im) = (2.0 * bin.re, 2.0 * bin.im);
        *value = re * re + im * im;
    }
}

const LAYERS: [Range<usize>; 4] = [MusicLayers::BASS_BANDS, MusicLayers::LOW_MID_BANDS, MusicLayers::MID_BANDS, MusicLayers::HIGH_BANDS];
/// Each envelope's attack and release per frame: the bass and highs jump and
/// let go quickly so kicks and hats stay distinct; the mids swell over a
/// few frames, so they follow voices and leads rather than a kick's click.
const ATTACK: [f32; 4] = [1.0, 0.6, 0.35, 1.0];
const RELEASE: [f32; 4] = [0.24, 0.28, 0.16, 0.34];
/// Frames a sound has to last, more than half of these, to count as held:
/// seven frames are 233 ms, so a snare's crack and its ring (three frames,
/// four at most) fall out and a sung note is in after 133 ms.
const HELD: usize = 7;

/// Panning can hide a solo from the centre mask. Give a single held line
/// a second way through without letting a whole stereo pad fill the haze.
#[derive(Default)]
struct MelodicLine {
    history: PitchHistory,
    pitch: f32,
    prominence: f32,
    contour: f32,
    harmony: f32,
}

impl MelodicLine {
    /// Each tone's power, with its overtones', which the song's memory goes by too.
    fn update(&mut self, tones: &Partials, common: f32, centre: &[f32; 8]) -> [f32; 8] {
        let powers = self.history.powers(tones, 220.0, true);
        let (mut best, mut strongest, mut note, mut sum) = (0.0_f32, 0.0_f32, 0.0_f32, 0.0_f32);
        let mut harmonic = false;
        for i in 0..Partials::COUNT {
            let hz = tones.frequency[i];
            if !(220.0..=3000.0).contains(&hz) {
                continue;
            }
            // Lower partials of a bass line mustn't automatically win.
            let weight = powers[i] * ((hz - 200.0) / 200.0).min(1.0);
            sum += weight;
            let matches = self.pitch > 0.0 && (hz / self.pitch - 1.0).abs() < PitchHistory::GLIDE;
            let score = weight * if matches { 1.35 } else { 1.0 } * (1.0 + 0.5 * centre[i]);
            if score > best {
                best = score;
                strongest = weight;
                note = hz;
                harmonic = powers[i] > 1.25 * tones.amplitude[i] * tones.amplitude[i];
            }
        }
        self.pitch = note;
        let held = (sum / tones.power().max(1e-10) * 2.0).min(1.0);
        let dominance = strongest / sum.max(1e-10);
        let solo = ((dominance - 0.4) / 0.4).max(0.0).min(1.0) * held;
        // Keep the centre detector in charge of mono material. A hard
        // pan has equal mid and side power, a phase inversion has no mid.
        let pan = (common.min(1.0 - common) * 3.2).max(0.0).min(1.0);
        // A lower solo can still carry much of its energy above the
        // low mids. Count it when two overtones support the same root.
        let register = if harmonic { 1.0 } else { ((note - 350.0) / 350.0).max(0.0).min(1.0) };
        let exposed = register * solo * pan;
        self.prominence += (exposed - self.prominence) * if exposed > self.prominence { 0.45 } else { 0.22 };
        let height = if note > 0.0 { ((note / 660.0).log2() * 0.65).max(-1.0).min(1.0) } else { 0.0 };
        self.contour += (height * solo - self.contour) * 0.24;
        self.harmony += (held * ((1.0 - dominance) * 2.0).min(1.0) - self.harmony) * 0.18;
        powers
    }
}

/// What one block of sound came to, as the layers take it.
struct Sound<'a> {
    /// Each band's unsmoothed level, 0…1 across 65 dB.
    raw: &'a [f32; BANDS],
    /// The mid bands' power, and the part of it both channels have.
    mids: &'a [f32; MIDS],
    shared: &'a [f32; MIDS],
    /// The level between the peaks from the mids up.
    floor: &'a [f32; FLOORS],
    /// The window's loudness.
    rms: f32,
    /// How wide it is, and how much of the mids the channels have in common.
    stereo: f32,
    common: f32,
    tones: &'a Partials,
    /// How much of each tone is in the centre.
    centre: &'a [f32; 8],
    edge: f32,
    /// How far a quiet recording was lifted, in dB.
    gain: f32,
}

/// Follows each layer's loudness, finds the hits in it and tracks the tempo
/// from them. Runs once per analysis frame, so every frame is seen exactly
/// once, however the renderer happens to be timed.
struct LayerAnalyzer {
    previous: [f32; BANDS],
    /// The bass bands two frames back.
    older: [f32; BASSES],
    envelope: [f32; 4],
    average: [f32; 4],
    spread: [f32; 4],
    frames: f32,
    loudness: [f32; 2],
    /// The mids' power over the last frames, all of it and the shared part,
    /// band by band with the newest frame at `lead_write - 1`.
    mid_history: [f32; MIDS * HELD],
    shared_history: [f32; MIDS * HELD],
    lead_write: usize,
    lead_peak: f32,
    width: f32,
    lead_envelope: f32,
    line: MelodicLine,
    previous_edge: f32,
    previous_floor: [f32; FLOORS],
    kick: OnsetFollower,
    snare: OnsetFollower,
    hat: OnsetFollower,
    tempo: TempoTracker,
}

impl LayerAnalyzer {
    fn new() -> Self {
        Self {
            previous: [0.0; BANDS],
            older: [0.0; BASSES],
            envelope: [0.0; 4],
            average: [0.0; 4],
            spread: [0.0; 4],
            // Seed the followers with a short rest so the first note has an attack
            // even when the tap opened in silence and the FFT was idle.
            frames: 10.0,
            loudness: [0.0; 2],
            mid_history: [0.0; MIDS * HELD],
            shared_history: [0.0; MIDS * HELD],
            lead_write: 0,
            lead_peak: -65.0,
            width: 0.0,
            lead_envelope: 0.0,
            line: MelodicLine::default(),
            previous_edge: 0.0,
            previous_floor: [0.0; FLOORS],
            kick: OnsetFollower::new(4),
            snare: OnsetFollower::new(3),
            hat: OnsetFollower::new(2),
            tempo: TempoTracker::new(),
        }
    }

    fn update(&mut self, sound: &Sound<'_>, memory: &mut SongMemory) -> MusicLayers {
        let Sound { raw, mids, shared, floor, rms, stereo, common, tones, centre, edge, gain } = *sound;
        self.width += (stereo - self.width) * if stereo > self.width { 0.17 } else { 0.095 };
        self.frames += 1.0;
        // A kick is the loudest thing in most mixes, so a jump in overall
        // loudness confirms one even over a bassline that's already loud.
        let level = ((20.0 * rms.max(1e-6).log10() + 65.0) / 65.0).max(0.0).min(1.0);
        let jump = (level - self.loudness[0].max(self.loudness[1])).max(0.0);
        self.loudness = [level, self.loudness[0]];
        let (mut value, mut flux, mut loudest) = ([0.0_f32; 4], [0.0_f32; 4], [0.0_f32; 4]);
        let mut band_sum = 0.0_f32;
        for (j, range) in LAYERS.iter().enumerate() {
            let (mut sum, mut rise) = (0.0_f32, 0.0_f32);
            for i in range.clone() {
                sum += raw[i];
                loudest[j] = loudest[j].max(raw[i]);
                // Rises against the neighbours' last level too, so a vocal's
                // vibrato sliding between bands doesn't read as a hit.
                let mut before = self.previous[i].max(self.previous[i.saturating_sub(1)]).max(self.previous[(i + 1).min(BANDS - 1)]);
                // The bass must also beat its level two frames back: a kick tail
                // beating against the bassline dips and recovers, a kick doesn't.
                if j == 0 {
                    before = before.max(self.older[i]);
                }
                rise += (raw[i] - before).max(0.0);
            }
            // Half the loudest band: a voice or a lead fills only a few bands of
            // its layer, and shouldn't read as quiet for it.
            band_sum += sum;
            value[j] = 0.5 * sum / range.len() as f32 + 0.5 * loudest[j];
            flux[j] = rise / range.len() as f32;
        }
        self.older.copy_from_slice(&self.previous[MusicLayers::BASS_BANDS]);
        self.previous = *raw;
        // A hit under a chord changes the floor more reliably than the
        // loudest bin. Weight that rise three times as much, while keeping
        // some peak evidence for quieter recordings.
        let mut percussive = [0.0_f32; 4];
        for (i, (now, before)) in floor.iter().zip(&mut self.previous_floor).enumerate() {
            let layer = if i + FIRST_MID < MusicLayers::HIGH_BANDS.start { 2 } else { 3 };
            percussive[layer] += (now - *before).max(0.0);
            *before = *now;
        }
        flux[2] = 0.5 * flux[2] + 1.5 * percussive[2] / MIDS as f32;
        flux[3] = 0.5 * flux[3] + 1.5 * percussive[3] / HIGHS as f32;
        // Like `levels`: each layer against its own last few seconds, so a mix's
        // tilt doesn't decide which layer leads, gated by its absolute level.
        let learn = (1.0_f32 / 90.0).max(1.0 / self.frames);
        for j in 0..4 {
            self.average[j] += (value[j] - self.average[j]) * learn;
            self.spread[j] += ((value[j] - self.average[j]).abs() - self.spread[j]) * learn;
            let relative = 0.5 + (value[j] - self.average[j]) / self.spread[j].max(0.03) * 0.25;
            let presence = ((value[j] - 0.12) / 0.25).max(0.0).min(1.0);
            let target = (0.7 * relative + 0.3 * value[j]).max(0.0).min(1.0) * presence;
            // Swift moves the ones that fall first and then those still below their target, but a
            // release is never whole, so none is moved twice.
            let pace = if target > self.envelope[j] { ATTACK[j] } else { RELEASE[j] };
            self.envelope[j] += (target - self.envelope[j]) * pace;
        }

        // A hit counts in a layer only if that layer is really sounding, not just
        // catching what leaks from a louder one: its loudest band within about
        // 13 dB of the frame's loudest for the bass, 29 dB for the mids and 33 dB
        // for the highs (more with a sharp edge). A hit at the edge of the
        // window smears across the whole spectrum, so a kick also has to stand
        // well clear of the highs (a snare's smear doesn't), and a snare has to
        // crack in the highs too (a kick's click doesn't). The loudness jump only
        // confirms a rise in the bass, since a snare jumps too.
        let top = loudest[0].max(loudest[1]).max(loudest[2]).max(loudest[3]);
        // Narrow bass notes need corroboration above the bass. Conversely,
        // a hiss with little energy below the hats lacks a snare's body.
        let impact = loudest[0] - value[0] < 0.075 || flux[3] > 0.08 || flux[2] > 0.15;
        let kick_present = loudest[0] > (top - 0.2).max(0.12) && loudest[0] > loudest[3] + 0.15 && flux[0] > 0.03;
        let body = loudest[2] > loudest[3] - 0.12 || (flux[1] > 0.02 && loudest[1] > loudest[3] - 0.12);
        let kick = self.kick.update(flux[0] + jump.min(flux[0]), kick_present && impact);
        let snare = self.snare.update(flux[2], body && loudest[2] > (top - 0.45).max(0.1) && flux[3] > 0.04);
        // The Hann window may not show a late edge until the next tick.
        // Relax presence only; lowering the flux threshold doubled extras.
        let allowance = if body { 0.14 * edge.max(0.5 * self.previous_edge) } else { 0.3 * edge.max(self.previous_edge) };
        let hat = self.hat.update(flux[3], loudest[3] > (top - 0.5 - allowance).max(0.1));
        self.previous_edge = edge;
        // Kicks carry the pulse; snares and hats sharpen it.
        self.tempo.update(kick.novelty + 0.5 * snare.novelty + 0.25 * hat.novelty);
        let powers = self.line.update(tones, common, centre);
        memory.listen(tones, &powers, centre, level, level - gain / 65.0 + 0.4 * band_sum / BANDS as f32);
        let lead = self.envelope[2] * self.centred(shared, mids).max(0.24 + 0.42 * self.line.prominence);
        // Temper a coincident snare when the only evidence above a kick is a weak click.
        let crack = if kick.onset > 0.0 { (3.0 * flux[2].max(flux[3])).min(1.0) } else { 1.0 };
        MusicLayers {
            bass: self.envelope[0],
            low_mid: self.envelope[1],
            mid: self.envelope[2],
            high: self.envelope[3],
            lead,
            contour: self.line.contour * self.envelope[2],
            harmony: self.line.harmony * self.envelope[2],
            theme: memory.theme(),
            edge,
            width: self.width,
            activity: (0.8 * band_sum / BANDS as f32).max(0.40 * (level - 0.24).max(0.0)),
            kick: kick.onset,
            snare: snare.onset * crack,
            hat: hat.onset,
            beats: self.tempo.beats,
            tempo: self.tempo.tempo,
            confidence: self.tempo.confidence,
        }
    }

    /// How much of what holds in the mids is in the centre, 0…1. Each band's
    /// median over the last `HELD` frames keeps what holds and drops what only
    /// flashes by; of that, the shared power against all of it. A voice alone
    /// is all shared, and with a band spread around it it's still within a few
    /// dB of the whole; what a chord spread wide leaves in the centre is 10 dB
    /// or more down, and counts for nothing.
    ///
    /// This favours a lead mixed to the centre. Wide leads can fall into the
    /// backing, while a sustained mono instrument can still pass as the lead.
    fn centred(&mut self, shared: &[f32; MIDS], mids: &[f32; MIDS]) -> f32 {
        let at = self.lead_write * MIDS;
        self.mid_history[at..at + MIDS].copy_from_slice(mids);
        self.shared_history[at..at + MIDS].copy_from_slice(shared);
        self.lead_write = (self.lead_write + 1) % HELD;
        let (mut all, mut centre) = (0.0_f32, 0.0_f32);
        for i in 0..MIDS {
            all += median(&self.mid_history, i);
            centre += median(&self.shared_history, i);
        }
        // It also has to be about as loud as the mids have lately been at
        // their loudest: what drums and a bass leave held in the centre of the
        // mids (a ring, an overtone) is all shared too, but 20 dB under a
        // singer. The mark it's held to falls 1 dB a second, so a quiet verse
        // after a loud chorus finds its own level.
        let centre_level = 10.0 * centre.max(1e-12).log10();
        let all_level = 10.0 * all.max(1e-12).log10();
        self.lead_peak = (self.lead_peak - 1.0_f32 / 30.0).max(all_level).max(-65.0);
        let loud = if centre_level > -57.0 { 1.0 } else { 0.0 };
        let presence = ((centre_level - self.lead_peak + 22.0) / 12.0).max(0.0).min(1.0) * loud;
        // From 10 dB under the whole (nothing) to 3 dB under (all of it).
        let near = ((centre_level - all_level + 10.0) / 7.0).max(0.0).min(1.0);
        let target = near * near * (3.0 - 2.0 * near) * presence;
        self.lead_envelope += (target - self.lead_envelope) * if target > self.lead_envelope { 0.55 } else { 0.22 };
        self.lead_envelope
    }
}

/// One band's median over the `HELD` frames kept in `history`.
fn median(history: &[f32; MIDS * HELD], band: usize) -> f32 {
    let mut values = [0.0_f32; HELD];
    for (frame, value) in values.iter_mut().enumerate() {
        *value = history[frame * MIDS + band];
    }
    // Seven values: an insertion sort is all a median takes.
    for a in 1..HELD {
        let x = values[a];
        let mut b = a;
        while b > 0 && values[b - 1] > x {
            values[b] = values[b - 1];
            b -= 1;
        }
        values[b] = x;
    }
    values[HELD / 2]
}

struct Onset {
    /// The hit's strength, 0 when there was none.
    onset: f32,
    /// How far the flux stands above the floor, which feeds the tempo whether
    /// or not it counts as a hit.
    novelty: f32,
}

/// Finds hits in one layer's spectral flux, measured against that layer's own
/// recent floor and peaks: quiet songs still register hits, dense hats don't
/// raise the bar so far that they vanish, and loud masters don't fire on
/// everything.
struct OnsetFollower {
    /// Frames before another hit can land.
    refractory: u32,
    floor: f32,
    peak: f32,
    last: f32,
    since: u32,
}

impl OnsetFollower {
    fn new(refractory: u32) -> Self {
        Self { refractory, floor: 0.0, peak: 0.05, last: 0.0, since: 99 }
    }

    fn update(&mut self, flux: f32, present: bool) -> Onset {
        self.since = self.since.saturating_add(1);
        self.floor += (flux - self.floor) * if flux < self.floor { 0.3 } else { 0.03 };
        // The peak can at most double per hit, so a song starting out of silence
        // doesn't set a bar the next few seconds of hits can't reach.
        self.peak = (self.peak * 0.975).max(flux.min(self.peak * 2.0 + 0.05));
        let range = (self.peak - self.floor).max(0.02);
        let novelty = ((flux - self.floor).max(0.0) / range).min(1.5);
        // A hit is sudden: a level that swells over several frames (a bass
        // pumping back after a sidechained kick, two tones beating) isn't one.
        let sudden = flux > self.last * 1.4;
        self.last = flux;
        if present && sudden && flux > self.floor + 0.3 * range + 0.015 && self.since >= self.refractory {
            self.since = 0;
            Onset { onset: ((flux - self.floor) / range).max(0.25).min(1.0), novelty }
        } else {
            Onset { onset: 0.0, novelty }
        }
    }
}

const HISTORY: usize = 256;
const MAXIMUM_LAG: usize = 106;

/// Estimates the tempo from the autocorrelation of the last 8.5 s of hits and
/// keeps a beat clock in phase with them. One estimate every eight frames.
struct TempoTracker {
    novelty: [f32; HISTORY],
    ordered: [f32; HISTORY],
    correlation: [f32; MAXIMUM_LAG + 2],
    write: usize,
    filled: usize,
    countdown: i32,
    quiet_frames: u32,
    challenger: f32,
    votes: u32,
    tempo: f32,
    confidence: f32,
    beats: f32,
}

impl TempoTracker {
    fn new() -> Self {
        Self {
            novelty: [0.0; HISTORY],
            ordered: [0.0; HISTORY],
            correlation: [0.0; MAXIMUM_LAG + 2],
            write: 0,
            filled: 0,
            countdown: 8,
            quiet_frames: 0,
            challenger: 0.0,
            votes: 0,
            tempo: 0.0,
            confidence: 0.0,
            beats: 0.0,
        }
    }

    fn update(&mut self, value: f32) {
        // A breakdown can outlast the lock. Stop extrapolating the previous
        // groove and let the next phrase earn its own tempo and downbeat.
        self.quiet_frames = if value < 0.01 { self.quiet_frames.saturating_add(1) } else { 0 };
        if self.quiet_frames >= 75 {
            self.tempo = 0.0;
            self.confidence = 0.0;
            self.beats = 0.0;
            self.challenger = 0.0;
            self.votes = 0;
            self.filled = 0;
            self.countdown = 8;
            return;
        }
        self.novelty[self.write] = value;
        self.write = (self.write + 1) % HISTORY;
        self.filled = (self.filled + 1).min(HISTORY);
        if self.tempo > 0.0 {
            self.beats += self.tempo / 60.0 / FRAME_RATE;
        }
        self.countdown -= 1;
        if self.countdown <= 0 && self.filled >= 120 {
            self.countdown = 8;
            self.estimate();
        }
    }

    fn estimate(&mut self) {
        let n = self.filled;
        let mut mean = 0.0_f32;
        for i in 0..n {
            self.ordered[i] = self.novelty[(self.write + HISTORY - n + i) % HISTORY];
            mean += self.ordered[i];
        }
        mean /= n as f32;
        // Hits in the last two seconds, against the whole window: when the drums
        // stop, the pulse fades with them instead of living on in the history.
        let mut recent = 0.0_f32;
        for i in n - 60..n {
            recent += self.ordered[i];
        }
        let activity = (recent / 60.0 / (0.35 * mean).max(0.001)).min(1.0);
        let mut energy = 0.0_f32;
        for i in 0..n {
            self.ordered[i] -= mean;
            energy += self.ordered[i] * self.ordered[i];
        }
        // No pulse to follow (a pad, a breakdown, silence): let confidence fade.
        if energy <= 0.002 * n as f32 {
            self.confidence *= 0.7;
            return;
        }
        for lag in 0..=MAXIMUM_LAG {
            let mut sum = 0.0_f32;
            for i in lag..n {
                sum += self.ordered[i] * self.ordered[i - lag];
            }
            self.correlation[lag] = sum / (n - lag) as f32 / (energy / n as f32);
        }
        // A comb over each candidate's first four multiples, leaning toward ~120 BPM
        // so a steady kick doesn't read as half or double time.
        let (mut best, mut best_score) = (0.0_f32, f32::NEG_INFINITY);
        let mut bpm = 70.0_f32;
        while bpm <= 175.0 {
            let lag = 60.0 * FRAME_RATE / bpm;
            let octave = (bpm / 120.0).log2();
            let score = self.correlation_at(lag) + 0.6 * self.correlation_at(2.0 * lag) + 0.4 * self.correlation_at(3.0 * lag)
                + 0.25 * self.correlation_at(4.0 * lag)
                + 0.3 * (-octave * octave / 0.5).exp();
            if score > best_score {
                best_score = score;
                best = bpm;
            }
            bpm += 0.5;
        }
        let periodicity = self.correlation_at(60.0 * FRAME_RATE / best);
        let target = ((periodicity - 0.12) / 0.4).max(0.0).min(1.0) * activity;
        self.confidence += (target - self.confidence) * 0.35;
        if self.tempo == 0.0 {
            if target <= 0.25 {
                return;
            }
            self.tempo = best;
        } else if (best - self.tempo).abs() / self.tempo < 0.04 {
            self.tempo += (best - self.tempo) * 0.25;
            self.votes = 0;
        } else if self.challenger > 0.0 && (best - self.challenger).abs() / self.challenger < 0.04 {
            self.votes += 1;
            // A new tempo has to win for about a second before the clock follows it.
            if self.votes >= 4 {
                self.tempo = best;
                self.votes = 0;
            }
        } else {
            self.challenger = best;
            self.votes = 1;
        }
        // The phase that lines a beat grid up with the most recent hits.
        let period = 60.0 * FRAME_RATE / self.tempo;
        let (mut phase, mut phase_score) = (0.0_f32, f32::NEG_INFINITY);
        let mut offset = 0.0_f32;
        while offset < period {
            let (mut score, mut weight) = (0.0_f32, 1.0_f32);
            for k in 0..8 {
                let position = (n - 1) as f32 - offset - k as f32 * period;
                if position < 0.0 {
                    break;
                }
                score += weight * self.sample(position);
                weight *= 0.85;
            }
            if score > phase_score {
                phase_score = score;
                phase = offset / period;
            }
            offset += 0.5;
        }
        if self.beats == 0.0 {
            self.beats = phase;
        } else {
            let mut error = phase - (self.beats - self.beats.floor());
            error -= error.round();
            self.beats += error * 0.35;
        }
    }

    fn correlation_at(&self, lag: f32) -> f32 {
        let i = (lag as usize).min(MAXIMUM_LAG);
        let t = (lag - i as f32).min(1.0);
        self.correlation[i] + (self.correlation[(i + 1).min(MAXIMUM_LAG)] - self.correlation[i]) * t
    }

    fn sample(&self, position: f32) -> f32 {
        let i = position as usize;
        let t = position - i as f32;
        self.ordered[i] + (self.ordered[(i + 1).min(self.filled - 1)] - self.ordered[i]) * t
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_band_table_is_the_formula() {
        for i in 0..BANDS {
            let edge = |step: usize| 40.0 * 400.0_f64.powf(step as f64 / BANDS as f64) * SIZE as f64 / SAMPLE_RATE as f64;
            let start = (edge(i) as usize).max(1);
            let end = (edge(i + 1) as usize).max(start + 1).min(HALF);
            assert_eq!(bins(i), start..end, "band {i}");
            // No edge may sit so close to a whole bin that single precision,
            // which the Swift code uses, could land on the other side of it.
            let fraction = edge(i).fract();
            assert!(fraction > 1e-3 && fraction < 1.0 - 1e-3, "band {i} starts {fraction} into a bin");
        }
    }

    #[test]
    fn the_window_has_a_mean_square_of_one() {
        let analyzer = Analyzer::new();
        assert!((mean_square(&analyzer.window) - 1.0).abs() < 1e-5);
        assert_eq!(analyzer.window[0], 0.0);
        assert!((analyzer.window[HALF] - 2.0 * (2.0_f32 / 3.0).sqrt()).abs() < 1e-6);
    }
}
