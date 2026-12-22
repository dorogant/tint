//! What the equalizer can do to the sound besides its bands: an underwater filter, an old
//! sampler, a telephone, an echo, a chorus and a cavern.
//!
//! The effects, their numbers and the limiter are Rustify's (crates/rustify-audio/src/eq.rs
//! in https://github.com/Davidonchik/rustify), written anew for the way sound comes here.
//! Copyright (c) 2026 Rustify contributors. MIT licence: THIRD_PARTY_LICENSES.md has it.

use super::filter::Biquad;
use std::f64::consts::TAU;
use tint_ui::settings::Effect;

/// Seconds the sound takes for most of the way from one effect to none, and from none to the next.
const BLEND: f64 = 0.045;
/// The rate an old sampler had.
const SAMPLER: f64 = 11_025.0;
/// Times a second that the water drifts and the chorus sways.
const DRIFT: f64 = 0.27;
const SWAY: f64 = 0.55;
/// Seconds the three walls of the cavern are away, and how much of a sound each gives back.
const WALLS: [(f64, f64); 3] = [(0.0297, 0.72), (0.0371, 0.70), (0.0411, 0.68)];
/// Seconds between a sound and its echo.
const ECHO: f64 = 0.24;

/// The last of a sound, a ring as long as the longest look back into it.
struct Past {
    ring: Vec<f64>,
    at: usize,
}

impl Past {
    fn new(frames: f64) -> Past {
        Past { ring: vec![0.0; frames.ceil() as usize + 4], at: 0 }
    }

    /// The sound `frames` ago, which needn't be a whole number.
    fn ago(&self, frames: f64) -> f64 {
        let whole = frames as usize;
        let one = |back: usize| self.ring[(self.at + self.ring.len() - back) % self.ring.len()];
        one(whole) + (one(whole + 1) - one(whole)) * (frames - whole as f64)
    }

    fn put(&mut self, sample: f64) {
        self.ring[self.at] = sample;
        self.at = (self.at + 1) % self.ring.len();
    }
}

/// One channel's.
struct Room {
    past: [[f64; 2]; 2],
    echo: Past,
    chorus: Past,
    walls: [Past; WALLS.len()],
    /// What the sampler holds until its next sample, and the frames until then.
    sample: f64,
    left: u32,
}

/// The effect that is on. Everything it needs is there from the start: the thread that plays
/// may not ask for memory.
pub struct Effects {
    rate: f64,
    now: Effect,
    /// How much of the sound is the effect's: 0 is none.
    share: f64,
    pace: f64,
    /// Where the slow swing of the drift or the sway is, in turns.
    swing: f64,
    filters: [Biquad; 2],
    rooms: [Room; 2],
    /// Frames the sampler holds a sample for.
    hold: u32,
    /// Nothing is remembered of any sound.
    blank: bool,
}

impl Effects {
    pub fn new(effect: Effect, rate: f64) -> Effects {
        let room = || Room {
            past: Default::default(),
            echo: Past::new(ECHO * rate),
            chorus: Past::new(0.02 * rate),
            walls: WALLS.map(|(away, _)| Past::new(away * rate)),
            sample: 0.0,
            left: 0,
        };
        let mut effects = Effects {
            rate,
            now: effect,
            share: if effect == Effect::None { 0.0 } else { 1.0 },
            pace: 1.0 - (-1.0 / (BLEND * rate)).exp(),
            swing: 0.0,
            filters: Default::default(),
            rooms: [room(), room()],
            hold: ((rate / SAMPLER).round() as u32).max(1),
            blank: true,
        };
        effects.tune();
        effects
    }

    /// Sets the filters for the effect and where its swing is.
    fn tune(&mut self) {
        let water = |centre: f64| [Biquad::low_pass(centre, 1.08, self.rate), Biquad::low_pass(centre * 1.45, 0.72, self.rate)];
        self.filters = match self.now {
            Effect::Underwater => water(480.0),
            Effect::UnderwaterWave => water(560.0 * (1.0 + 0.24 * (TAU * self.swing).sin())),
            Effect::Telephone => [Biquad::high_pass(320.0, 0.75, self.rate), Biquad::low_pass(3200.0, 0.70, self.rate)],
            Effect::LoFi => [Biquad::low_pass(3400.0, 0.70, self.rate), Biquad::default()],
            Effect::None | Effect::Echo | Effect::Chorus | Effect::Reverb => Default::default(),
        };
    }

    /// Forgets the sound so far. Cheap to ask for again, as an output does that has nothing to play.
    pub fn rest(&mut self) {
        if std::mem::replace(&mut self.blank, true) {
            return;
        }
        for room in &mut self.rooms {
            room.past = Default::default();
            for past in [&mut room.echo, &mut room.chorus].into_iter().chain(&mut room.walls) {
                past.ring.fill(0.0);
            }
            (room.sample, room.left) = (0.0, 0);
        }
    }

    /// Puts `effect` on a few frames of interleaved stereo: a drifting filter is set anew once
    /// a call. One effect goes before the next comes: two at once would be a third.
    pub fn run(&mut self, effect: Effect, sound: &mut [f64]) {
        if self.now == Effect::None && effect == Effect::None {
            return;
        }
        for frame in sound.as_chunks_mut::<2>().0 {
            let goal = if self.now == effect { 1.0 } else { 0.0 };
            self.share += (goal - self.share) * self.pace;
            if (goal - self.share).abs() < 0.001 {
                self.share = goal;
                if self.now != effect {
                    self.now = effect;
                    self.swing = 0.0;
                    self.rest();
                    self.tune();
                    if effect == Effect::None {
                        return;
                    }
                }
            }
            self.blank = false;
            for (channel, sample) in frame.iter_mut().enumerate() {
                *sample += (self.wet(channel, *sample, self.share) - *sample) * self.share;
            }
            let speed = match self.now {
                Effect::UnderwaterWave => DRIFT,
                Effect::Chorus => SWAY,
                _ => 0.0,
            };
            self.swing = (self.swing + speed / self.rate).fract();
        }
        if self.now == Effect::UnderwaterWave {
            self.tune();
        }
    }

    /// The effect's own sound. What it remembers comes in as gently as it does itself, by `share`,
    /// or an echo would begin with a click: in the middle of whatever played as it was chosen.
    fn wet(&mut self, channel: usize, dry: f64, share: f64) -> f64 {
        let Room { past: [first, second], echo, chorus, walls, sample, left } = &mut self.rooms[channel];
        let [one, two] = self.filters;
        match self.now {
            Effect::None => dry,
            Effect::Underwater | Effect::UnderwaterWave => two.run(second, one.run(first, dry)),
            // The small speaker is pushed further than it goes.
            Effect::Telephone => (two.run(second, one.run(first, dry)) * 1.7).tanh() * 0.78,
            Effect::LoFi => {
                let soft = one.run(first, dry);
                if *left == 0 {
                    (*sample, *left) = ((soft * 96.0).round() / 96.0, self.hold);
                }
                *left -= 1;
                *sample
            }
            Effect::Echo => {
                let back = echo.ago(ECHO * self.rate);
                echo.put(dry * share + back * 0.32);
                dry + back * 0.48
            }
            Effect::Chorus => {
                // The two ears hear the other player at different moments.
                let away = 0.014 + 0.003 * (TAU * self.swing + channel as f64 * 0.9).sin();
                let back = chorus.ago(away * self.rate);
                chorus.put(dry * share);
                dry * 0.72 + back * 0.55
            }
            Effect::Reverb => {
                let mut back = 0.0;
                for (wall, (away, gives)) in walls.iter_mut().zip(WALLS) {
                    let one = wall.ago(away * self.rate);
                    wall.put(dry * share + one * gives);
                    back += one;
                }
                dry * 0.80 + back / WALLS.len() as f64 * 1.15
            }
        }
    }
}

/// Keeps what leaves within full scale, by turning everything down for a moment and not by
/// cutting the tops off. It needs no look ahead and so adds no delay, and both channels go down
/// together, or what is in the middle would jump aside.
pub struct Limiter {
    level: f64,
    release: f64,
}

impl Limiter {
    pub fn new(rate: f64) -> Limiter {
        Limiter { level: 1.0, release: 1.0 - (-1.0 / (0.1 * rate)).exp() }
    }

    pub fn rest(&mut self) {
        self.level = 1.0;
    }

    pub fn hold(&mut self, sound: &mut [f64]) {
        for frame in sound.as_chunks_mut::<2>().0 {
            self.level += (1.0 - self.level) * self.release;
            if self.level > 0.9998 {
                self.level = 1.0;
            }
            let peak = frame[0].abs().max(frame[1].abs());
            if peak * self.level > 1.0 {
                self.level = 1.0 / peak;
            }
            if self.level < 1.0 {
                *frame = frame.map(|sample| (sample * self.level).clamp(-1.0, 1.0));
            }
        }
    }
}
