//! Chladni: sand on a metal plate that the song shakes. The grains run off what
//! moves on it and gather on the lines that stand still, which is how Ernst
//! Chladni made the shapes of sound visible.
//!
//! There are two plates to choose from, as on the Mac. The musical one is played:
//! its figure follows the leading note, the drums kick the sand about, and a drop
//! throws it. The physical one is only shaken: it is aluminium, every tone drives
//! it as hard as it is loud, and what the sand does then is up to the metal. Their
//! motion, the shaders and the passes are all here.

mod musical;
mod physical;
mod sand;

pub(crate) use sand::Sand;

use musical::Musical;
use physical::Physical;
use tint_song::{BackgroundConfiguration, Pulse, SpectrumFrame};

#[derive(Clone, Debug)]
enum Way {
    Musical(Box<Musical>),
    Physical(Box<Physical>),
}

/// The plate the listener chose, as the song has it moving.
#[derive(Clone, Debug)]
pub(crate) struct Plate {
    way: Way,
    /// Counted up each time the plate starts over: sand that was in the air over the last one has landed.
    began: u32,
}

impl Default for Plate {
    fn default() -> Plate {
        Plate { way: Way::Musical(Box::default()), began: 0 }
    }
}

impl Plate {
    /// The listener's choice of plate. Another plate is a new one, at rest. The musical
    /// one is the same at any size, for its figure is looked up anew for each note.
    pub fn set_up(&mut self, physical: bool, off_center: bool, size: f32) {
        let same = match &self.way {
            Way::Musical(_) => !physical,
            Way::Physical(plate) => physical && plate.is(size, off_center),
        };
        if !same {
            self.start(if physical { Way::Physical(Box::new(Physical::new(size, off_center))) } else { Way::Musical(Box::default()) });
        }
    }

    /// Another song: it earns its own contrast, notes and builds. The sand stays where the last one left it.
    pub fn restart(&mut self) {
        self.start(match &self.way {
            Way::Musical(_) => Way::Musical(Box::default()),
            Way::Physical(plate) => Way::Physical(Box::new(plate.still())),
        });
    }

    fn start(&mut self, way: Way) {
        self.way = way;
        self.began = self.began.wrapping_add(1);
    }

    /// One analysis frame, with the beat found in it.
    pub fn receive(&mut self, frame: &SpectrumFrame, pulse: &Pulse, tuning: &BackgroundConfiguration) {
        match &mut self.way {
            Way::Musical(plate) => {
                plate.receive(frame, pulse, tuning);
            }
            Way::Physical(plate) => plate.receive(&frame.partials),
        }
    }

    /// On by `dt`. After a pause the metal's time runs out with `momentum`; the musical
    /// plate goes on as it was, and it is the sand's own time that ends.
    pub fn step(&mut self, dt: f32, pulse: &Pulse, tuning: &BackgroundConfiguration, momentum: f32) {
        let dt = dt.clamp(0.0, 0.1);
        match &mut self.way {
            Way::Musical(plate) => plate.step(dt, pulse, tuning),
            Way::Physical(plate) => plate.step(dt * momentum),
        }
    }

    fn is_physical(&self) -> bool {
        matches!(self.way, Way::Physical(_))
    }

    /// False once nothing shakes the sand any more: in silence, or with a song nobody can hear from here.
    fn moves(&self) -> bool {
        match &self.way {
            Way::Musical(plate) => plate.drive > 0.0 || plate.hop > 0.001,
            Way::Physical(plate) => plate.rings(),
        }
    }
}

/// Made-up sound for the plate's tests, through the analyzer that hears the player's: the Mac's own test tracks.
#[cfg(test)]
mod song {
    use std::f32::consts::PI;
    use tint_song::{Analyzer, SpectrumFrame, analyzer::SAMPLE_RATE};

    /// Analysis frames of sound made sample by sample.
    fn heard(seconds: f32, mut sample: impl FnMut(f32) -> f32) -> Vec<SpectrumFrame> {
        let mut analyzer = Analyzer::new();
        let block = SAMPLE_RATE as usize / 30;
        let frame = |tick: usize| {
            let samples: Vec<f32> = (0..block).map(|i| sample((tick * block + i) as f32 / SAMPLE_RATE as f32)).collect();
            analyzer.process(&samples, &samples)
        };
        (0..(seconds * 30.0) as usize).map(frame).collect()
    }

    fn turn(pitch: f32, t: f32) -> f32 {
        (2.0 * PI * ((pitch * t) % 1.0)).sin()
    }

    /// A plain tone.
    pub fn tone(pitch: f32, level: f32, seconds: f32) -> Vec<SpectrumFrame> {
        let mut phase = 0.0f32;
        heard(seconds, |_| {
            phase = (phase + pitch / SAMPLE_RATE as f32) % 1.0;
            level * (2.0 * PI * phase).sin()
        })
    }

    /// A band at 120 beats a minute, and how loud each of it is: a kick on every beat, a snare on every
    /// other, hats four to the beat, a bass and a chord held, and a voice with a vibrato.
    pub struct Band {
        pub kick: f32,
        pub bass: f32,
        pub chord: f32,
        pub hats: f32,
        pub snare: f32,
        pub voice: f32,
    }

    pub const GROOVE: Band = Band { kick: 0.9, bass: 0.2, chord: 0.15, hats: 0.08, snare: 0.25, voice: 0.2 };
    pub const DRUMS: Band = Band { kick: 0.95, bass: 0.3, chord: 0.25, hats: 0.12, snare: 0.3, voice: 0.0 };

    impl Band {
        pub fn play(&self, seconds: f32) -> Vec<SpectrumFrame> {
            let mut state = 0x1234_5678u32;
            let mut noise = move || {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                (state >> 8) as f32 / (1 << 23) as f32 - 1.0
            };
            heard(seconds, move |t| {
                let mut value = self.chord * (turn(220.0, t) + turn(277.2, t) + turn(329.6, t)) / 3.0 + self.bass * turn(55.0, t);
                if t >= 0.25 {
                    // A drum's pitch falls as it rings: 150 Hz to 50.
                    let since = (t - 0.25) % 0.5;
                    value += self.kick * (2.0 * PI * (50.0 * since + 3.0 * (1.0 - (-since / 0.03).exp()))).sin() * (-since / 0.1).exp();
                }
                value += self.hats * noise() * (-(t % 0.125) / 0.02).exp();
                if t >= 0.75 {
                    // Two thousandths of a second to its loudest, as a stick hits: at once would splatter into the bass.
                    let since = (t - 0.75) % 1.0;
                    value += self.snare * (since / 0.002).min(1.0) * (noise() + 0.3 * turn(200.0, since)) * (-since / 0.06).exp();
                }
                let phase = 2.0 * PI * ((440.0 * t) % 1.0) - 1.6 * (2.0 * PI * 5.0 * t).cos();
                let sung = (phase.sin() + 0.5 * (2.0 * phase).sin() + 0.3 * (3.0 * phase).sin()) / 1.8;
                value + self.voice * (0.5 + 0.5 * turn(1.3, t)) * sung
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_plate_starts_over_and_the_same_one_goes_on() {
        let mut plate = Plate::default();
        let tuning = BackgroundConfiguration::default();
        let hear = |plate: &mut Plate| {
            for _ in 0..30 {
                plate.receive(&musical::tests::held(500.0), &Pulse::default(), &tuning);
                plate.step(1.0 / 30.0, &Pulse::default(), &tuning, 1.0);
            }
        };
        hear(&mut plate);
        assert!(plate.moves() && !plate.is_physical() && plate.began == 0);
        // Its size is only which figures it has.
        plate.set_up(false, true, 1.5);
        assert!(plate.moves() && plate.began == 0, "the same plate goes on ringing");
        plate.set_up(true, false, 1.0);
        assert!(plate.is_physical() && !plate.moves() && plate.began == 1);
        hear(&mut plate);
        plate.set_up(true, false, 1.0);
        assert!(plate.moves() && plate.began == 1);
        // A real plate of another size, or driven elsewhere, is another plate.
        plate.set_up(true, true, 1.0);
        assert!(!plate.moves() && plate.began == 2);
        hear(&mut plate);
        plate.set_up(true, true, 2.0);
        assert!(!plate.moves() && plate.began == 3);
        // Another song starts either of them over, on the same plate.
        hear(&mut plate);
        plate.restart();
        assert!(plate.is_physical() && !plate.moves() && plate.began == 4);
        plate.set_up(true, true, 2.0);
        assert_eq!(plate.began, 4);
        plate.set_up(false, true, 2.0);
        hear(&mut plate);
        plate.restart();
        assert!(!plate.is_physical() && !plate.moves() && plate.began == 6);
    }
}
