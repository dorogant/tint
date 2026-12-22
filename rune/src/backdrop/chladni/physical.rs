//! The plate as a real one: a square of aluminium 0.8 mm thick, held at its edges
//! and driven by the song at its centre or off it. Nothing here follows the beat.
//! Every tone the analyzer names drives the plate as hard as it is loud, the plate
//! answers by its own mass, stiffness and damping, and the sand (`sand.wgsl`) leaves
//! it where it is thrown harder than it falls, so it settles where the plate
//! vibrates least.
//!
//! Such a plate rings as `sin(m·π·x)·sin(n·π·y)`, at a pitch that goes with m² + n².
//! A driver in the middle can't reach a shape that stands still there, which is
//! every one with an even count either way; one off the centre reaches them all.
//!
//! Ported from the Mac's `Sources/Floe/Visualization/PhysicalPlate.swift`.

use std::f32::consts::PI;
use tint_song::{BackgroundConfiguration, BeatDetector, Partials};

/// Metres, kilograms a cubic metre, pascals: aluminium sheet.
const THICKNESS: f32 = 0.0008;
const DENSITY: f32 = 2700.0;
const STIFFNESS: f32 = 69e9;
const POISSON: f32 = 0.33;
/// How long it rings, in turns of a tone over π. Clamped and covered in sand, a plate loses its sound quickly.
pub(super) const QUALITY: f32 = 60.0;
pub(super) const GRAVITY: f32 = 9.81;
/// Newtons a tone at full scale drives the plate with.
const FORCE: f32 = 12.0;
/// Cells each way of the grid that says how thick the sand lies, so grains can push each other off a heap.
pub(super) const GRID: u32 = 192;
/// Tones that drive the plate at once: as many as the analyzer names.
const WAVES: usize = Partials::COUNT;
/// Shapes that answer one tone; the rest move too little to show.
const MODES: usize = 3;
/// The most half waves across the plate either way, and one.
const REACH: usize = 35;

/// The plate's side in metres. Larger figures are a smaller plate seen as large as before.
fn side(size: f32) -> f32 {
    0.40 / size
}

/// The pitch that goes with m² + n² = 1.
pub(super) fn unit(size: f32) -> f32 {
    let length = side(size);
    let rigidity = STIFFNESS * THICKNESS * THICKNESS * THICKNESS / (12.0 * (1.0 - POISSON * POISSON));
    PI / (2.0 * length * length) * (rigidity / (DENSITY * THICKNESS)).sqrt()
}

/// One shape that answers a tone, with its twin turned a quarter about (`m` and `n` changed over).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(super) struct Mode {
    /// Half waves one way and the other, and how well the driver reaches the shape and its twin.
    pub shape: [f32; 4],
    /// How it moves with the driver and a quarter turn behind it, the power of that, and its own pitch.
    pub response: [f32; 4],
}

/// One tone in the plate.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(super) struct Wave {
    pub modes: [Mode; MODES],
    /// The drive now (a turning arrow, metres a second squared), 1 over its angular speed, and its pitch.
    pub drive: [f32; 4],
}

/// `Metal` in `sand.wgsl`, float for float.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(super) struct Uniforms {
    waves: [Wave; WAVES],
    /// The share of the plate the window shows, across and up; its side; gravity.
    plate: [f32; 4],
    /// Grains, the seconds to move them by, the listener's reactivity, and how many were already flying.
    state: [f32; 4],
    /// The grid's side, what makes its count a thickness, and how far it is turned.
    contacts: [f32; 4],
}

/// How the uniforms' numbers come about besides the plate itself.
pub(super) struct Moment {
    pub size: [f32; 2],
    pub dt: f32,
    pub grains: u32,
    /// The first of the grains have been in the air over this plate; the rest lie on it.
    pub flying: u32,
    pub elapsed: f64,
    pub momentum: f32,
}

/// The aluminium plate as the song has it ringing.
#[derive(Clone, Debug)]
pub(crate) struct Physical {
    size: f32,
    off_center: bool,
    pub waves: [Wave; WAVES],
    target: [f32; WAVES],
    amplitude: [f32; WAVES],
    phase: [f32; WAVES],
    pub energy: f32,
}

impl Physical {
    pub fn new(size: f32, off_center: bool) -> Physical {
        Physical {
            size,
            off_center,
            waves: Default::default(),
            target: [0.0; WAVES],
            amplitude: [0.0; WAVES],
            phase: [0.0; WAVES],
            energy: 0.0,
        }
    }

    /// True for the plate the listener has set up; any other is another plate.
    pub fn is(&self, size: f32, off_center: bool) -> bool {
        self.size == size && self.off_center == off_center
    }

    /// The same plate with nothing ringing in it.
    pub fn still(&self) -> Physical {
        Physical::new(self.size, self.off_center)
    }

    pub fn rings(&self) -> bool {
        self.waves.iter().any(|wave| wave.drive[3] > 0.0)
    }

    /// How well the driver reaches the shape with this many half waves, across and up.
    fn reach(&self, waves: usize) -> [f32; 2] {
        if self.off_center {
            let angle = waves as f32 * PI;
            [(0.37 * angle).sin(), (0.43 * angle).sin()]
        } else if waves.is_multiple_of(2) {
            [0.0; 2]
        } else {
            [if waves % 4 == 1 { 1.0 } else { -1.0 }; 2]
        }
    }

    /// The shapes that answer a tone most, the strongest first.
    fn answer(&self, pitch: f32) -> Wave {
        let unit = unit(self.size);
        let mut wave = Wave { drive: [0.0, 0.0, 1.0 / (2.0 * PI * pitch), pitch], ..Wave::default() };
        let last = (REACH - 1).min((pitch / unit).sqrt() as usize + 4);
        for upper in 1..=last {
            let first = self.reach(upper);
            if first == [0.0; 2] {
                continue;
            }
            for lower in 1..=upper {
                let second = self.reach(lower);
                if second == [0.0; 2] {
                    continue;
                }
                let natural = unit * (lower * lower + upper * upper) as f32;
                let ratio = natural / pitch;
                let (stiffness, loss) = (ratio * ratio - 1.0, ratio / QUALITY);
                let inverse = 1.0 / (stiffness * stiffness + loss * loss);
                let direct = second[0] * first[1];
                let swapped = if lower == upper { 0.0 } else { first[0] * second[1] };
                let power = (direct * direct + swapped * swapped) * inverse;
                let Some(slot) = wave.modes.iter().position(|mode| power > mode.response[2]) else { continue };
                wave.modes.copy_within(slot..MODES - 1, slot + 1);
                wave.modes[slot] = Mode {
                    shape: [lower as f32, upper as f32, direct, swapped],
                    response: [stiffness * inverse, -loss * inverse, power, natural],
                };
            }
        }
        wave
    }

    /// One analysis frame: the tones in it are what drives the plate from now on.
    pub fn receive(&mut self, partials: &Partials) {
        let length = side(self.size);
        let mass = DENSITY * THICKNESS * length * length / 4.0;
        let audible = |i: usize| (Partials::LOWEST..=Partials::HIGHEST).contains(&partials.frequency[i]) && partials.amplitude[i] > 0.0;
        let mut taken = [false; WAVES];
        let mut slots = [None; WAVES];
        self.target = [0.0; WAVES];
        // A tone keeps the wave it had, whatever order the analyzer names them in: two
        // tones close together beat against each other, and would jump if they changed places.
        for i in (0..WAVES).filter(|&i| audible(i)) {
            let pitch = partials.frequency[i];
            let off = |slot: usize| (self.waves[slot].drive[3] - pitch).abs();
            let near = (pitch * 0.015).max(4.0);
            slots[i] = (0..WAVES).filter(|&slot| !taken[slot] && off(slot) < near).min_by(|&a, &b| off(a).total_cmp(&off(b)));
            if let Some(slot) = slots[i] {
                taken[slot] = true;
            }
        }
        for i in (0..WAVES).filter(|&i| audible(i)) {
            let pitch = partials.frequency[i];
            // A new one takes the wave that has died away the furthest.
            let faintest = || (0..WAVES).filter(|&slot| !taken[slot]).min_by(|&a, &b| self.amplitude[a].total_cmp(&self.amplitude[b]));
            let slot = match slots[i] {
                Some(slot) => slot,
                None => {
                    let Some(slot) = faintest() else { continue };
                    (taken[slot], self.amplitude[slot], self.phase[slot]) = (true, 0.0, 0.0);
                    slot
                }
            };
            // The analyzer tilts what it hears towards the highs; the plate is driven by what was played.
            let level = (partials.amplitude[i] * (1000.0 / pitch).sqrt()).min(1.0);
            self.target[slot] = level * FORCE / mass;
            self.waves[slot] = self.answer(pitch);
        }
    }

    /// Rings on by `dt`. Each tone's drive grows and dies away as fast as the plate can follow it.
    pub fn step(&mut self, dt: f32) {
        let mut power = 0.0;
        for slot in 0..WAVES {
            let pitch = self.waves[slot].drive[3];
            if pitch <= 0.0 {
                continue;
            }
            let strongest = self.waves[slot].modes[0].response;
            let decay = (-PI * strongest[3] * dt / QUALITY).exp();
            self.amplitude[slot] = self.target[slot] + (self.amplitude[slot] - self.target[slot]) * decay;
            if self.target[slot] == 0.0 && self.amplitude[slot] < 0.0001 {
                (self.waves[slot], self.amplitude[slot]) = (Wave::default(), 0.0);
                continue;
            }
            self.phase[slot] = (self.phase[slot] + pitch * dt) % 1.0;
            let (sin, cos) = (2.0 * PI * self.phase[slot]).sin_cos();
            let amplitude = self.amplitude[slot];
            (self.waves[slot].drive[0], self.waves[slot].drive[1]) = (amplitude * cos, amplitude * sin);
            power += amplitude * amplitude * strongest[2];
        }
        // How hard it is thrown against how hard it falls, for how brightly the sand is lit.
        let strength = power.sqrt() / GRAVITY;
        self.energy += (strength / (strength + 8.0) - self.energy) * BeatDetector::rate(dt, 0.15);
    }

    pub fn uniforms(&self, tuning: &BackgroundConfiguration, now: &Moment) -> Uniforms {
        let [width, height] = now.size;
        // The window's longer side shows nearly the whole plate.
        let span = [width, height].map(|side| side / width.max(height) * 0.94);
        let grid = GRID as f32;
        let thickness = grid * grid * span[0] * span[1] / (2.0 * 256.0 * now.grains.max(1) as f32);
        // The grid turns from frame to frame, or the sand would show its cells.
        let turn = (now.elapsed % 1024.0) as f32 * 58.25;
        Uniforms {
            waves: self.waves,
            plate: [span[0], span[1], side(self.size), GRAVITY],
            state: [now.grains as f32, (now.dt * tuning.speed).min(0.05) * now.momentum, tuning.reactivity, now.flying as f32],
            contacts: [grid, thickness, turn.cos(), turn.sin()],
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// A pure tone as the analyzer names it.
    pub(in crate::backdrop::chladni) fn note(pitch: f32, level: f32) -> Partials {
        let mut partials = Partials::NONE;
        (partials.frequency[0], partials.amplitude[0]) = (pitch, level * (pitch / 1000.0).sqrt());
        partials
    }

    fn strength(drive: [f32; 4]) -> f32 {
        drive[0].hypot(drive[1])
    }

    #[test]
    fn the_plate_is_aluminium_and_rings_lower_the_larger_it_is() {
        assert!((unit(1.0) - 12.1417).abs() < 0.001, "{}", unit(1.0));
        assert_eq!(unit(2.0), 4.0 * unit(1.0));
        // What the shader is told: six tones of three shapes each, and three rows of numbers.
        assert_eq!(size_of::<Uniforms>(), 720);
    }

    #[test]
    fn a_driver_in_the_middle_can_t_reach_a_shape_that_stands_still_there() {
        let pitch = 13.0 * unit(1.0);
        let (mut centered, mut offset) = (Physical::new(1.0, false), Physical::new(1.0, true));
        centered.receive(&note(pitch, 0.2));
        offset.receive(&note(pitch, 0.2));
        let (centered, offset) = (centered.waves[0].modes[0], offset.waves[0].modes[0]);
        assert_eq!(centered.shape[..2], [1.0, 3.0]);
        assert_eq!(offset.shape[..2], [2.0, 3.0]);
        // Right on a shape's pitch it lags the driver by a quarter turn, `QUALITY` times as far.
        assert!((offset.response[1] + QUALITY).abs() < 0.001 && offset.response[0].abs() < 0.001, "{offset:?}");
        assert!(offset.response[2] > 10.0 * centered.response[2], "a shape off its pitch must move less, not be scaled up");
    }

    #[test]
    fn a_tone_takes_time_to_ring_the_plate_and_to_die_away() {
        let pitch = 13.0 * unit(1.0);
        let mut plate = Physical::new(1.0, true);
        plate.receive(&note(pitch, 0.2));
        plate.step(1.0 / 60.0);
        let first = strength(plate.waves[0].drive);
        plate.step(1.0 / 60.0);
        let second = strength(plate.waves[0].drive);
        plate.receive(&Partials::NONE);
        plate.step(1.0 / 60.0);
        let third = strength(plate.waves[0].drive);
        assert!(first < second && third > 0.0 && third < second, "{first} {second} {third}");
        let decay = (-PI * pitch / (60.0 * QUALITY)).exp();
        assert!((third / second - decay).abs() < 0.0001, "it dies away at its own pitch and damping");
        // And is gone in the end, with nothing left to add up.
        (0..600).for_each(|_| plate.step(1.0 / 60.0));
        assert!(plate.waves.iter().all(|wave| *wave == Wave::default()) && plate.energy < 0.001);
    }

    #[test]
    fn two_close_tones_keep_beating_when_the_analyzer_names_them_the_other_way_round() {
        let mut plate = Physical::new(1.0, false);
        let mut pair = note(410.8, 0.2);
        (pair.frequency[1], pair.amplitude[1]) = (414.8, pair.amplitude[0]);
        plate.receive(&pair);
        plate.step(1.0 / 60.0);
        pair.frequency.swap(0, 1);
        plate.receive(&pair);
        plate.step(1.0 / 60.0);
        let (low, high) = (plate.waves[0].drive, plate.waves[1].drive);
        assert_eq!((low[3], high[3]), (410.8, 414.8));
        let apart = (low[0] * high[0] + low[1] * high[1]) / (strength(low) * strength(high));
        assert!((apart - (2.0 * PI * 4.0 / 30.0).cos()).abs() < 0.0001, "{apart}");
    }
}
