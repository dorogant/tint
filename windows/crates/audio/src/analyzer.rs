//! The Mac app's `SpectrumAnalyzer` (Sources/Floe/Visualization/SpectrumAnalyzer.swift),
//! statement for statement: the same window, the same scaling, the same order of
//! arithmetic, so a frame here is the frame the Mac would have made of the same
//! samples. `tests/swift_parity.rs` holds it to frames dumped from the Swift code.
//!
//! Everything is tuned to 44.1 kHz and 30 frames a second and none of it is
//! derived from a rate: a 2048-sample window is 46 ms and a bin 21.5 Hz, which is
//! what makes the lowest bass bands one bin each, and the hit and tempo followers
//! count frames. Sound at another rate goes through `Resampler` first.

// `max` then `min` in place of `clamp`, and indexed loops over several arrays at
// once, keep each line next to the Swift one it is a copy of; `max` and `min`
// also turn a value that isn't a number into a bound, where `clamp` passes it on.
#![allow(clippy::manual_clamp, clippy::needless_range_loop)]

use std::ops::Range;
use std::sync::Arc;

use realfft::num_complex::Complex32;
use realfft::{RealFftPlanner, RealToComplex};
use tint_signal::{BANDS, MusicLayers, Partials, SpectrumFrame};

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
    /// Each band's unsmoothed level this frame, for onsets.
    raw: [f32; BANDS],
    /// The mids' power band by band, 1 being full scale: all of it, and the
    /// part the two channels share.
    mid_power: [f32; MIDS],
    shared_power: [f32; MIDS],
    /// Each band's level between its peaks, in the mids and highs (see `process`).
    raw_floor: [f32; FLOORS],
    layers: LayerAnalyzer,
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
            raw: [0.0; BANDS],
            mid_power: [0.0; MIDS],
            shared_power: [0.0; MIDS],
            raw_floor: [0.0; FLOORS],
            layers: LayerAnalyzer::new(),
        }
    }

    /// Forgets the song so far. What the last frame measured (`raw`, the mids'
    /// power, the floors) is left as the Swift code leaves it: the next frame
    /// with sound in it writes all of it again.
    pub fn reset(&mut self) {
        self.left.fill(0.0);
        self.right.fill(0.0);
        self.smoothed = [0.0; BANDS];
        self.average = [0.0; BANDS];
        self.spread = [0.0; BANDS];
        self.levels = [0.0; BANDS];
        self.adapted = 0;
        self.level = 0.0;
        self.layers = LayerAnalyzer::new();
    }

    /// Appends the newest block to the rolling 46 ms window and analyses the
    /// window. Call it thirty times a second with what arrived since the last
    /// call, at 44.1 kHz; an empty block lets the frame fall away.
    ///
    /// Of a block longer than the window the newest `SIZE` samples are used (the
    /// Swift code would take the oldest, and is never handed one), and a sample
    /// that isn't a number counts as silence: one would otherwise stay in `rms`
    /// until the next reset.
    pub fn process(&mut self, left: &[f32], right: &[f32]) -> SpectrumFrame {
        let count = left.len().min(right.len());
        if count == 0 {
            for value in &mut self.smoothed {
                *value *= 0.78;
            }
            self.level *= 0.78;
            self.adapt();
            for value in &mut self.raw {
                *value *= 0.78;
            }
            for i in 0..MIDS {
                self.mid_power[i] *= 0.3;
                self.shared_power[i] *= 0.3;
            }
            for value in &mut self.raw_floor {
                *value *= 0.78;
            }
            let layers = self.layers.update(&self.raw, &self.mid_power, &self.shared_power, &self.raw_floor, 0.0);
            return SpectrumFrame { bands: self.smoothed, levels: self.levels, rms: self.level, layers, partials: Partials::NONE };
        }
        let used = count.min(SIZE);
        append(&left[count - used..count], &mut self.left);
        append(&right[count - used..count], &mut self.right);
        let rms = ((mean_square(&self.left) + mean_square(&self.right)) * 0.5).sqrt();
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
        for i in 0..BANDS {
            let mut maximum = 0.0_f32;
            for bin in bins(i) {
                maximum = maximum.max(self.sum_power[bin] + self.difference_power[bin]);
            }
            let target = level_of(maximum);
            self.raw[i] = target;
            self.smoothed[i] += (target - self.smoothed[i]) * if target > self.smoothed[i] { 0.82 } else { 0.18 };
            if !MusicLayers::MID_BANDS.contains(&i) {
                continue;
            }
            // The band's power, and how much of it the channels have in common.
            // Summed over the band before the difference is taken: bin by bin,
            // two unrelated channels differ by chance, and the largest of those
            // chances read as a centre part only 3 dB down.
            let (mut middle, mut side) = (0.0_f32, 0.0_f32);
            for bin in bins(i) {
                middle += self.sum_power[bin];
                side += self.difference_power[bin];
            }
            self.mid_power[i - FIRST_MID] = (middle + side) * SCALE;
            self.shared_power[i - FIRST_MID] = (middle - side).max(0.0) * SCALE;
        }
        // Each band's level between its peaks, from the mids up: the bin three
        // tenths of the way up the band's bins in order of power. A band's
        // level is its loudest bin, so a held note's partial decides it and a
        // drum's noise arriving in the twenty bins around that partial changes
        // nothing. Between the peaks it changes everything: this level jumps
        // with a hit and sits still through a note.
        for i in FIRST_MID..BANDS {
            let range = bins(i);
            let count = range.len();
            for (k, bin) in range.enumerate() {
                self.sorted[k] = self.sum_power[bin] + self.difference_power[bin];
            }
            let third = (count - 1) * 3 / 10;
            let (_, value, _) = self.sorted[..count].select_nth_unstable_by(third, f32::total_cmp);
            self.raw_floor[i - FIRST_MID] = level_of(*value);
        }
        self.adapt();
        let layers = self.layers.update(&self.raw, &self.mid_power, &self.shared_power, &self.raw_floor, rms);
        SpectrumFrame { bands: self.smoothed, levels: self.levels, rms: self.level, layers, partials: self.tones() }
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

/// A power as the Swift code draws it: 0…1 across the 65 dB under full scale.
fn level_of(power: f32) -> f32 {
    let db = 10.0 * (power * SCALE).max(1e-12).log10();
    ((db + 65.0) / 65.0).max(0.0).min(1.0)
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
    lead_envelope: f32,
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
            frames: 0.0,
            loudness: [0.0; 2],
            mid_history: [0.0; MIDS * HELD],
            shared_history: [0.0; MIDS * HELD],
            lead_write: 0,
            lead_peak: -65.0,
            lead_envelope: 0.0,
            previous_floor: [0.0; FLOORS],
            kick: OnsetFollower::new(4),
            snare: OnsetFollower::new(3),
            hat: OnsetFollower::new(2),
            tempo: TempoTracker::new(),
        }
    }

    /// `raw` is each band's unsmoothed level, 0…1 across 65 dB; `mids` and
    /// `shared` the mid bands' power and the part of it both channels have;
    /// `floor` the level between the peaks from the mids up; `rms` the window's.
    fn update(&mut self, raw: &[f32; BANDS], mids: &[f32; MIDS], shared: &[f32; MIDS], floor: &[f32; FLOORS], rms: f32) -> MusicLayers {
        self.frames += 1.0;
        // A kick is the loudest thing in most mixes, so a jump in overall
        // loudness confirms one even over a bassline that's already loud.
        let level = ((20.0 * rms.max(1e-6).log10() + 65.0) / 65.0).max(0.0).min(1.0);
        let jump = (level - self.loudness[0].max(self.loudness[1])).max(0.0);
        self.loudness = [level, self.loudness[0]];
        let (mut value, mut flux, mut loudest) = ([0.0_f32; 4], [0.0_f32; 4], [0.0_f32; 4]);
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
            value[j] = 0.5 * sum / range.len() as f32 + 0.5 * loudest[j];
            flux[j] = rise / range.len() as f32;
        }
        self.older.copy_from_slice(&self.previous[MusicLayers::BASS_BANDS]);
        self.previous = *raw;
        // What rose between the peaks, in the mids and the highs: drums, and
        // nothing a held note does. Added to the rise of the peaks, so a hit
        // that a loud chord hides from the one still shows in the other. On
        // real drum loops mixed with their songs' other parts (the Mac's
        // `scripts/score-layers.sh`, 14 songs), the snares missed fell from
        // 191 of 678 to 89 of 704 and the hats from 308 of 1063 to 256 of 1094.
        let mut percussive = [0.0_f32; 4];
        for (i, (now, before)) in floor.iter().zip(&mut self.previous_floor).enumerate() {
            let layer = if i + FIRST_MID < MusicLayers::HIGH_BANDS.start { 2 } else { 3 };
            percussive[layer] += (now - *before).max(0.0);
            *before = *now;
        }
        flux[2] += percussive[2] / MIDS as f32;
        flux[3] += percussive[3] / HIGHS as f32;
        // Like `levels`: each layer against its own last few seconds, so a mix's
        // tilt doesn't decide which layer leads, gated by its absolute level.
        let learn = (1.0_f32 / 90.0).max(1.0 / self.frames);
        for j in 0..4 {
            self.average[j] += (value[j] - self.average[j]) * learn;
            self.spread[j] += ((value[j] - self.average[j]).abs() - self.spread[j]) * learn;
            let relative = 0.5 + (value[j] - self.average[j]) / self.spread[j].max(0.03) * 0.25;
            let presence = ((value[j] - 0.12) / 0.25).max(0.0).min(1.0);
            let target = (0.7 * relative + 0.3 * value[j]).max(0.0).min(1.0) * presence;
            let pace = if target > self.envelope[j] { ATTACK[j] } else { RELEASE[j] };
            self.envelope[j] += (target - self.envelope[j]) * pace;
        }

        // A hit counts in a layer only if that layer is really sounding, not just
        // catching what leaks from a louder one: its loudest band within about
        // 13 dB of the frame's loudest for the bass, 29 dB for the mids and 33 dB
        // for the highs, which sit lower in any mix. A hit at the edge of the
        // window smears across the whole spectrum, so a kick also has to stand
        // well clear of the highs (a snare's smear doesn't), and a snare has to
        // crack in the highs too (a kick's click doesn't). The loudness jump only
        // confirms a rise in the bass, since a snare jumps too.
        let top = loudest[0].max(loudest[1]).max(loudest[2]).max(loudest[3]);
        let kick_present = loudest[0] > (top - 0.2).max(0.12) && loudest[0] > loudest[3] + 0.15 && flux[0] > 0.03;
        let kick = self.kick.update(flux[0] + jump.min(flux[0]), kick_present);
        let snare = self.snare.update(flux[2], loudest[2] > (top - 0.45).max(0.1) && flux[3] > 0.04);
        let hat = self.hat.update(flux[3], loudest[3] > (top - 0.5).max(0.1));
        // Kicks carry the pulse; snares and hats sharpen it.
        self.tempo.update(kick.novelty + 0.5 * snare.novelty + 0.25 * hat.novelty);
        // The lead is the mids as far as they're centred and held. What isn't
        // still counts for a third: on a record with the singer panned to one
        // side (early stereo), or with none at all, the layer follows the mids
        // faintly rather than going dead.
        let lead = self.envelope[2] * self.centred(shared, mids).max(0.35);
        MusicLayers {
            bass: self.envelope[0],
            low_mid: self.envelope[1],
            mid: self.envelope[2],
            high: self.envelope[3],
            lead,
            kick: kick.onset,
            snare: snare.onset,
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
    /// Measured on real parts on the Mac (`scripts/score-layers.sh`: 14 songs
    /// from GarageBand's loops, the lead folded to the centre as a singer is):
    /// with only the lead playing over drums and bass the layer averages 0.40,
    /// with only the backing 0.31, with neither 0.11.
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
        self.lead_envelope += (target - self.lead_envelope) * if target > self.lead_envelope { 0.35 } else { 0.16 };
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
            challenger: 0.0,
            votes: 0,
            tempo: 0.0,
            confidence: 0.0,
            beats: 0.0,
        }
    }

    fn update(&mut self, value: f32) {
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
