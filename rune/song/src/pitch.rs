//! `PitchHistory` of the Mac's `SpectrumAnalyzer.swift`: which of the loudest tones is the
//! note that is played, and which are its overtones. The melody and Chladni's musical plate
//! each keep one of their own.

use crate::frame::Partials;

/// The loudest FFT peak can be an overtone. Follow frequencies, not their
/// rank. An octave duet alone isn't enough to group two different pitches.
#[derive(Clone, Debug, Default)]
pub struct PitchHistory {
    previous: [f32; 8],
    age: [f32; 8],
}

impl PitchHistory {
    /// How far a tone may slide from one frame to the next and still be the same one, as a share of its pitch.
    pub const GLIDE: f32 = 0.045;

    /// Each tone's power, most of its overtones' given to the note under them. `minimum`: the
    /// lowest pitch taken for a note, in Hz. `ringing`: a tone counts in full only once it has
    /// lasted three frames, so that a hit isn't one.
    pub fn powers(&mut self, tones: &Partials, minimum: f32, ringing: bool) -> [f32; 8] {
        let mut power = tones.amplitude.map(|amplitude| amplitude * amplitude);
        let mut next_age = [0.0_f32; 8];
        for i in 0..Partials::COUNT {
            let pitch = tones.frequency[i];
            if pitch <= 0.0 {
                continue;
            }
            let (mut nearest, mut distance) = (None, Self::GLIDE);
            for j in 0..Partials::COUNT {
                if self.previous[j] > 0.0 {
                    let off = (self.previous[j] / pitch - 1.0).abs();
                    if off < distance {
                        (nearest, distance) = (Some(j), off);
                    }
                }
            }
            if let Some(nearest) = nearest {
                next_age[i] = (self.age[nearest] + 1.0).min(5.0);
                self.previous[nearest] = 0.0;
            }
            if ringing {
                let trust = (next_age[i] / 3.0).min(1.0);
                power[i] *= 0.035 + 0.965 * trust * trust;
            }
        }
        self.previous = tones.frequency;
        self.age = next_age;

        // Lowest supported root first. Leave a little of each overtone
        // for the finer nodal lines of the plate.
        let mut used = [false; Partials::COUNT];
        for _ in 0..Partials::COUNT {
            let (mut root, mut lowest) = (None, f32::INFINITY);
            for (i, used) in used.iter().enumerate() {
                let hz = tones.frequency[i];
                if !used && hz >= minimum && hz < lowest {
                    (root, lowest) = (Some(i), hz);
                }
            }
            let Some(root) = root else { break };
            used[root] = true;
            let (mut members, mut orders) = ([false; Partials::COUNT], 0_u32);
            for j in 0..Partials::COUNT {
                if used[j] {
                    continue;
                }
                let ratio = tones.frequency[j] / lowest;
                let order = ratio.round();
                let fits = (2.0..=6.0).contains(&order) && (ratio - order).abs() < 0.014 * order;
                if fits && power[j] > 0.015 * power[root] && power[root] > 0.08 * power[j] {
                    members[j] = true;
                    orders |= 1 << order as u32;
                }
            }
            if orders.count_ones() < 2 {
                continue;
            }
            for j in 0..Partials::COUNT {
                if members[j] {
                    used[j] = true;
                    power[root] += 0.9 * power[j];
                    power[j] *= 0.1;
                }
            }
        }
        power
    }
}
