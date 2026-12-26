//! The masts of the line on the far side of the other track, one or two to a bar. They stand in the
//! ground: where the song will be by the time we get there is worked out once, as each comes into sight.

use std::collections::VecDeque;

use super::country::{Look, Sight};
use crate::beat::Pulse;

pub(crate) struct Masts {
    /// How far along the line each stands, in metres.
    stand: VecDeque<f64>,
}

/// How far ahead they are set up: nobody sees one further on, not even in a drop.
const AHEAD: f64 = 100.0;
/// The nearest and the farthest one stands from the next while a song keeps its tempo.
const APART: [f64; 2] = [40.0, 90.0];
/// Where one stands when it goes by the middle of the window: we look a little ahead.
const MIDDLE: f64 = 3.7;
/// Beats in a minute, while nobody knows them.
const TEMPO: f64 = 84.0;
const IRON: [f32; 3] = [0.030, 0.030, 0.034];
const PORCELAIN: [f32; 3] = [0.060, 0.034, 0.024];

impl Masts {
    /// The first of them, about where the ride begins.
    pub fn new(gone: f64) -> Masts {
        Masts { stand: [-76.0, -8.0, 60.0].map(|z| gone + z).into() }
    }

    /// The train is so far along the line now, and so many metres a second fast.
    pub fn go(&mut self, gone: f64, speed: f64, pulse: &Pulse) {
        let known = pulse.tempo > 0.0;
        let beat = speed.max(4.0) * 60.0 / if known { f64::from(pulse.tempo) } else { TEMPO };
        let mut beats = 4.0;
        while beats * beat > APART[1] {
            beats /= 2.0;
        }
        while beats * beat < APART[0] {
            beats *= 2.0;
        }
        let pace = beats * beat;
        while let Some(last) = self.stand.back().copied().filter(|last| *last < gone + AHEAD) {
            // One goes by with the first beat of a bar, as long as the song and the train keep their pace.
            let since = f64::from(pulse.beats).rem_euclid(beats) * beat;
            let bar = gone + MIDDLE - since;
            let least = last + 0.6 * pace;
            self.stand.push_back(if known { bar + ((least - bar) / pace).ceil() * pace } else { last + pace });
        }
        while self.stand.get(1).is_some_and(|next| next - gone < -15.0) {
            self.stand.pop_front();
        }
    }

    /// Where the last one behind us stands and the next three, in metres from us: the wires hang between them.
    pub fn near(&self, gone: f64) -> [f32; 4] {
        let mut last = -1.0;
        std::array::from_fn(|i| {
            last = self.stand.get(i).map_or(last + 60.0, |z| z - gone);
            last as f32
        })
    }

    /// The post, and what holds the two wires over the middle of the track (`wires` in shaders/train/glass.wgsl):
    /// a bar out to the upper one, a strut under that, and the arm that keeps the lower one from swinging.
    /// Porcelain keeps all of it off the post.
    pub fn gather(&self, gone: f64, look: &Look, sight: &mut Sight) {
        for z in self.stand.iter().map(|z| (z - gone) as f32).filter(|z| look.sees(-11.5, *z, 2.2)) {
            sight.block([-13.4, 4.1, z], [0.12, 4.1, 0.14], IRON);
            sight.strut([-13.3, 6.76], [-9.55, 6.76], z, 0.030, IRON);
            sight.strut([-13.3, 5.55], [-9.75, 6.73], z, 0.035, IRON);
            sight.strut([-12.4, 5.86], [-10.0, 5.86], z, 0.022, IRON);
            sight.strut([-10.5, 5.84], [-9.60, 5.43], z, 0.014, IRON);
            sight.strut([-13.2, 6.76], [-12.85, 6.76], z, 0.070, PORCELAIN);
            sight.strut([-13.2, 5.583], [-12.85, 5.70], z, 0.070, PORCELAIN);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A ride of ten minutes at one speed: where each mast stood, and how long before or after a bar it went by.
    fn ride(tempo: f32, speed: f64) -> (Vec<f64>, Vec<f64>) {
        let (mut masts, mut gone) = (Masts::new(0.0), 0.0);
        let (mut stood, mut off) = (Vec::new(), Vec::new());
        for frame in 0..36_000 {
            let beats = f64::from(frame) / 60.0 * f64::from(tempo) / 60.0;
            masts.go(gone, speed, &Pulse { tempo, beats: (beats % 32.0) as f32, ..Pulse::default() });
            let next = gone + speed / 60.0;
            for z in masts.stand.iter().filter(|z| **z - MIDDLE >= gone && **z - MIDDLE < next) {
                stood.push(*z);
                off.push((beats + 0.5).rem_euclid(1.0) - 0.5);
            }
            let near = masts.near(gone);
            assert!(near[0] < -7.0 && near.windows(2).all(|pair| pair[1] > pair[0] + 20.0), "{near:?} at {gone}");
            gone = next;
        }
        (stood, off)
    }

    #[test]
    fn a_mast_goes_by_on_a_beat_and_none_stands_close_to_the_next() {
        for (tempo, speed) in [(62.0, 21.0), (84.0, 24.0), (120.0, 28.0), (174.0, 32.0), (0.0, 24.0), (96.0, 6.0), (150.0, 64.0)] {
            let (stood, off) = ride(tempo, speed);
            let apart: Vec<f64> = stood.windows(2).map(|pair| pair[1] - pair[0]).collect();
            let (least, most) = apart.iter().skip(2).fold((f64::MAX, 0.0f64), |(least, most), x| (least.min(*x), most.max(*x)));
            assert!(least > 39.0 && most < 91.0, "{tempo} BPM at {speed} m/s: {least:.1} to {most:.1} m");
            if tempo > 0.0 {
                let late = off.iter().skip(4).fold(0.0f64, |most, x| most.max(x.abs()));
                assert!(late < 0.06, "{tempo} BPM at {speed} m/s: {late} of a beat away");
            }
        }
    }
}
