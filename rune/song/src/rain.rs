//! `RainMotion` and `HighwayMotion` of the Mac's
//! Sources/Floe/Visualization/BackgroundMotion.swift, name for name and in
//! their order of arithmetic, with the uniform blocks their shaders read.

use bytemuck::{Pod, Zeroable};

use crate::animator::{BackgroundConfiguration, PALETTE_SIZE};
use crate::beat::{BeatDetector, Pulse, Spring};

/// The wet pane shared by Rain and Highway; matches `RainPaneUniforms` in shaders/pane.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct RainPaneUniforms {
    /// The clock, the running drops' clock, how hard it rains, the pane's jolt.
    pub motion: [f32; 4],
    /// Drawable width and height, the haze's level, a spare.
    pub size: [f32; 4],
    /// The glint on the drops (the hats), the lightning, the blur setting, a spare.
    pub light: [f32; 4],
    /// Per heavy drop landing: age, seed, strength, spare.
    pub kicks: [[f32; 4]; RainMotion::KICKS],
}

/// Matches `RainUniforms` in shaders/rain.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct RainUniforms {
    pub pane: RainPaneUniforms,
    /// The cover's colours as linear light: the shader adds lamps up before it tone-maps.
    pub colors: [[f32; 4]; PALETTE_SIZE],
    /// The glints' colour.
    pub pale: [f32; 4],
    /// Per lamp beyond the glass: x (aspect-scaled), y, half height, spare.
    /// Placed on the CPU so the fragment shader skips fifty hashes per pixel.
    pub lamps: [[f32; 4]; RainMotion::LAMPS],
    /// Per lamp: its light, already scaled by the music and the glow setting.
    pub tints: [[f32; 4]; RainMotion::LAMPS],
}

/// Matches `HighwayUniforms` in shaders/highway.wgsl: the street beyond the pane.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct HighwayUniforms {
    /// Head lamps, tail lamps, the road's lamps, indicators, the hoarding's two colours, all as linear light.
    pub colors: [[f32; 4]; 6],
    /// The clock, the lamps' level, the tail lamps' flare (1 at rest), the beacons.
    pub motion: [f32; 4],
    /// The picture's width and height, the glow setting, a spare.
    pub size: [f32; 4],
    /// Per car: x (aspect-scaled), lane (0 nearest), kind (0 saloon, 1 estate, 2 van, 3 lorry), seed.
    pub cars: [[f32; 4]; HighwayMotion::CARS],
}

/// Matches `DefocusUniforms` in shaders/highway.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct DefocusUniforms {
    /// The disc's radius as a share of the height, the aspect, how many taps,
    /// which size of the picture to read (0 the full one).
    pub spread: [f32; 4],
    /// 1 for a spread that fades out toward its rim, 0 for a lens's even disc; spares.
    pub shape: [f32; 4],
}

/// Everything Highway's four passes are drawn from, for a drawable of one size:
/// what `encodeHighway` and `encodeStreet` in Views/ReactiveBackground.swift
/// put together on the Mac. The street is drawn at half the drawable's size.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct HighwayScene {
    pub street: HighwayUniforms,
    pub pane: RainPaneUniforms,
    /// A little out of focus, so a car is still a car: 32 taps of the sharp street.
    pub near: DefocusUniforms,
    /// Far out of focus, for the glow wet glass spreads: 64 taps of the soft one.
    pub far: DefocusUniforms,
}

impl HighwayScene {
    /// The street's and the near blur's pictures, for a drawable of this size.
    pub fn street_size(width: u32, height: u32) -> (u32, u32) {
        ((width / 2).max(1), (height / 2).max(1))
    }

    /// The far blur's picture.
    pub fn bloom_size(width: u32, height: u32) -> (u32, u32) {
        ((width / 4).max(1), (height / 4).max(1))
    }
}

/// Where a lamp beyond Rain's glass stands (as a share of the street, and of the
/// height), its half height, how fast it drives, how bright it is and how fast it wavers.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Lamp {
    pub x: f32,
    pub y: f32,
    pub tall: f32,
    pub drive: f32,
    pub level: f32,
    pub rate: f32,
}

// The Mac works these out with `fract(sinf(n * 127.1) * 43758.5453)`, which turns
// a last digit of the sine into a lamp somewhere else. Neither Windows' `sinf` nor
// a rounded double sine gives Apple's last digit every time (they differ on 724
// of 4200 inputs), so the Mac's ten lamps are written out as it makes them.
const fn lamp(x: f32, y: f32, tall: f32, drive: f32, level: f32, rate: f32) -> Lamp {
    Lamp { x, y, tall, drive, level, rate }
}

pub(crate) static LAMPS: [Lamp; RainMotion::LAMPS] = [
    lamp(0.84375, 0.4988281, 0.1, 0.0, 0.5, 0.6),
    lamp(0.93847656, 0.48388672, 0.16662109, 0.0, 0.55, 1.240625),
    lamp(0.84765625, 0.53046876, 0.13186035, 0.0, 1.159375, 2.476953),
    lamp(0.2109375, 0.24833985, 0.102329105, 0.0, 1.0093751, 2.475),
    lamp(0.44921875, 0.27998048, 0.16398439, 0.0, 1.1125, 1.928125),
    lamp(0.75, 0.40214843, 0.12030274, 0.0, 1.2761719, 1.6390625),
    lamp(0.140625, 0.28173828, 0.15326172, 0.0, 0.56875, 1.1664063),
    lamp(0.40625, 0.47993165, 0.16978516, 0.028359374, 0.83125, 2.4984374),
    lamp(0.1484375, 0.4513672, 0.18876953, -0.022734374, 0.96875, 2.50625),
    lamp(0.41796875, 0.63417965, 0.17804688, 0.008305664, 1.00625, 1.0667969),
];

fn xorshift(state: &mut u32) -> f32 {
    *state ^= *state << 13;
    *state ^= *state >> 17;
    *state ^= *state << 5;
    (*state & 0xFFFF) as f32 / 65536.0
}

/// Rain on a window: how hard it rains follows the song's loudness over a
/// second or so, and the drops run faster with it. A kick lands a few heavy
/// drops and shakes the pane, the voice swells the lamps beyond the glass, and
/// the hats glint on the drops. Nothing here flashes unless the strobe setting
/// is on, which for rain means lightning: a long way off, at once where the
/// song steps up, and otherwise every ten seconds or so, on a hit if the
/// music offers one.
#[derive(Clone, Debug)]
pub struct RainMotion {
    /// Seconds of rain so far, at the speed setting: the sitting drops' lives,
    /// the lamps' drift and the haze's.
    clock: f32,
    /// The running drops' clock, in cells fallen.
    running: f32,
    /// 0.38 in silence: a quiet song is what this is for, and it should still
    /// be raining on it. 1 is a downpour.
    amount: f32,
    /// The pane, as a share of its height: a kick knocks it and it rings out.
    jolt: Spring,
    lead: f32,
    contour: f32,
    width: f32,
    /// The kick, on the lamps and the haze. It swells in over a few frames:
    /// taken at once it stepped the whole frame's light by 0.022 on a kick.
    thump: f32,
    struck: f32,
    /// The hats, on the drops.
    glint: f32,
    /// Lightning as drawn now: two strokes a tenth of a second apart, then an
    /// afterglow. Two flashes a strike, so strikes five seconds apart stay far
    /// inside three flashes a second (WCAG 2.3.1).
    flash: f32,
    strikes: u32,
    since_strike: f32,
    strength: f32,
    /// How long the storm waits for its next strike: about 14 s through a
    /// quiet passage, about 8 through a loud one, never the same twice.
    wanted: f32,
    state: u32,
    /// The last three heavy drops' landings: age, seed, strength, spare.
    kicks: [[f32; 4]; Self::KICKS],
    pace: f32,
    landed: u32,
}

impl Default for RainMotion {
    fn default() -> Self {
        RainMotion {
            clock: 0.0,
            running: 0.0,
            amount: 0.4,
            jolt: Spring::default(),
            lead: 0.0,
            contour: 0.0,
            width: 0.0,
            thump: 0.0,
            struck: 0.0,
            glint: 0.0,
            flash: 0.0,
            strikes: 0,
            since_strike: 0.0,
            strength: 0.0,
            wanted: 8.0,
            state: 0x2545_F491,
            kicks: [[0.0; 4]; Self::KICKS],
            pace: 0.0,
            landed: 0,
        }
    }
}

impl RainMotion {
    pub const KICKS: usize = 3;
    pub const LAMPS: usize = 10;
    /// Seconds between strikes at the least.
    pub const STRIKE_INTERVAL: f32 = 5.0;
    /// How long a strike that is due waits for a hit in the music to land on.
    pub const PATIENCE: f32 = 3.0;

    pub fn clock(&self) -> f32 {
        self.clock
    }

    pub fn running(&self) -> f32 {
        self.running
    }

    pub fn amount(&self) -> f32 {
        self.amount
    }

    pub fn jolt(&self) -> Spring {
        self.jolt
    }

    pub fn lead(&self) -> f32 {
        self.lead
    }

    pub fn contour(&self) -> f32 {
        self.contour
    }

    pub fn width(&self) -> f32 {
        self.width
    }

    pub fn thump(&self) -> f32 {
        self.thump
    }

    pub fn glint(&self) -> f32 {
        self.glint
    }

    pub fn flash(&self) -> f32 {
        self.flash
    }

    /// Strikes so far.
    pub fn strikes(&self) -> u32 {
        self.strikes
    }

    pub fn kicks(&self) -> &[[f32; 4]; Self::KICKS] {
        &self.kicks
    }

    pub fn receive(&mut self, pulse: &Pulse, configuration: &BackgroundConfiguration) {
        let react = configuration.reactivity;
        if pulse.kick > 0.0 {
            let strength = (pulse.kick * react).min(1.2);
            self.struck = self.struck.max(strength);
            // 0.09 of the height a second is a pane that shivers by a point or two, not one that moves.
            self.jolt.velocity -= 0.09 * strength * configuration.punch;
            if strength * configuration.punch > 0.35 {
                self.landed += 1;
                self.kicks = [[0.0, (self.landed % 97) as f32, (strength * configuration.punch).min(1.2), 0.0], self.kicks[0], self.kicks[1]];
            }
        }
        if pulse.hat > 0.0 {
            self.glint = self.glint.max((pulse.hat * react).min(1.0));
        }
        // The storm keeps its own time, and the music says when within it: at once where the
        // song steps up (a chorus coming in, a drop), otherwise on the next hit once a strike is
        // due, and without one after a few seconds more.
        // Patience can place lightning over a drumless phrase, never in silence.
        if !configuration.strobe || !(pulse.energy > 0.005 || pulse.mid > 0.03 || pulse.bass > 0.03) {
            return;
        }
        let stepped_up = pulse.lift > 0.68 && self.since_strike >= Self::STRIKE_INTERVAL;
        let hit = pulse.beat > 0.0 || pulse.kick > 0.2 || pulse.snare > 0.3;
        if stepped_up || (self.since_strike >= self.wanted && (hit || self.since_strike >= self.wanted + Self::PATIENCE)) {
            self.since_strike = 0.0;
            self.strikes += 1;
            self.strength = 0.7 + 0.3 * BeatDetector::smoothstep(0.5, 0.9, pulse.lift);
            let chance = xorshift(&mut self.state);
            self.wanted = (Self::STRIKE_INTERVAL + 0.5).max((14.0 - 6.0 * (self.pace * react).min(1.0)) * (0.7 + 0.6 * chance));
        }
    }

    pub fn step(&mut self, dt: f32, pulse: &Pulse, configuration: &BackgroundConfiguration, momentum: f32) {
        let react = configuration.reactivity;
        self.pace += (pulse.energy - self.pace) * BeatDetector::rate(dt, 1.5);
        let loud = (self.pace * react).min(1.0);
        let rain = (0.88 * loud + 0.26 * (pulse.texture * react).min(1.0)).min(1.0);
        self.amount += (0.38 + 0.62 * rain - self.amount) * BeatDetector::rate(dt, 0.8);
        self.clock += dt * momentum * configuration.speed;
        self.running += dt * momentum * configuration.speed * (0.1 + 0.5 * loud);
        self.jolt.step(0.0, 4.8, 0.57, dt, f32::INFINITY);
        self.struck *= (-dt / 0.15).exp();
        self.thump += (self.struck - self.thump) * BeatDetector::rate(dt, if self.struck > self.thump { 0.05 } else { 0.12 });
        self.glint *= (-dt / 0.06).exp();
        self.lead += ((pulse.lead * react).min(1.0) - self.lead) * BeatDetector::rate(dt, 0.25);
        self.contour += (pulse.contour * react.min(1.0) - self.contour) * BeatDetector::rate(dt, 0.32);
        self.width += ((pulse.width * react).min(1.0) - self.width) * BeatDetector::rate(dt, 0.35);
        self.since_strike += dt;
        self.flash = if self.since_strike < 1.5 {
            let second_stroke: f32 = if self.since_strike > 0.09 && self.since_strike < 0.16 { 0.25 } else { 1.0 };
            self.strength * (-self.since_strike / 0.28).exp() * second_stroke
        } else {
            0.0
        };
        self.kicks[0][0] += dt;
        self.kicks[1][0] += dt;
        self.kicks[2][0] += dt;
    }
}

/// Highway: the road beyond Rain's pane. Four lanes of traffic that thickens
/// and speeds up with the song's loudness; every tail lamp flares on a kick,
/// as a queue brakes together; the road's lamps rise a little with the voice;
/// and the red lamps on the masts behind keep the beat. The pane itself is
/// `RainMotion`, unchanged.
#[derive(Clone, Debug)]
pub struct HighwayMotion {
    /// Per car: x along the road in picture heights (0 is the window's left
    /// edge), lane (0 nearest), kind (0 saloon, 1 estate, 2 van, 3 lorry), seed.
    /// Far lanes first, which is the order they are drawn in.
    cars: [[f32; 4]; Self::CARS],
    /// 1 at rest, up to 2.2 on a full kick with the punch setting at 1.
    brake: f32,
    level: f32,
    beacon: f32,
    struck: f32,
    flare: f32,
    pace: f32,
    state: u32,
}

impl Default for HighwayMotion {
    fn default() -> Self {
        const LANES: [f32; HighwayMotion::CARS] = [3.0, 3.0, 2.0, 2.0, 2.0, 1.0, 1.0, 1.0, 0.0, 0.0];
        let mut cars = [[0.0; 4]; Self::CARS];
        let mut in_lane: [Option<f32>; 4] = [None; 4];
        let mut state: u32 = 0x1234_5678;
        for (i, lane) in LANES.into_iter().enumerate() {
            // Spread along the road, a headway and more apart; a lorry in each slow lane.
            // Each chance is drawn in Swift's order: the lane's first place, then the gap.
            let from = match in_lane[lane as usize] {
                Some(x) => x,
                None => -Self::MARGIN + xorshift(&mut state),
            };
            let x = from + Self::HEADWAY + xorshift(&mut state) * 0.9;
            in_lane[lane as usize] = Some(x);
            let kind = if i == 1 || i == 8 { 3.0 } else { (xorshift(&mut state) * 3.0) as i32 as f32 };
            cars[i] = [x, lane, kind, xorshift(&mut state)];
        }
        HighwayMotion { cars, brake: 1.0, level: 0.8, beacon: 0.0, struck: 0.0, flare: 0.0, pace: 0.0, state: 0x9E37_79B9 }
    }
}

impl HighwayMotion {
    pub const CARS: usize = 10;
    /// The stretch the cars travel before they come round again: wider than any window.
    pub const SPAN: f32 = 2.6;
    pub const MARGIN: f32 = 0.5;
    /// Lanes 0 and 1 run right, 2 and 3 left. The far ones look slower because
    /// they are smaller; the two by the median are the fast lanes. One pace to
    /// a lane, so nobody drives through the car in front.
    pub const LANE_PACE: [f32; 4] = [0.9, 1.2 * 0.92, 1.15 * 0.8, 0.9 * 0.74];
    /// The least room between two cars in a lane, nose to nose.
    pub const HEADWAY: f32 = 0.45;

    pub fn cars(&self) -> &[[f32; 4]; Self::CARS] {
        &self.cars
    }

    pub fn brake(&self) -> f32 {
        self.brake
    }

    pub fn level(&self) -> f32 {
        self.level
    }

    pub fn beacon(&self) -> f32 {
        self.beacon
    }

    pub fn receive(&mut self, pulse: &Pulse, configuration: &BackgroundConfiguration) {
        if pulse.kick > 0.0 {
            self.struck = self.struck.max((pulse.kick * configuration.reactivity).min(1.2) * configuration.punch);
        }
    }

    pub fn step(&mut self, dt: f32, pulse: &Pulse, configuration: &BackgroundConfiguration, clock: f32, momentum: f32) {
        let react = configuration.reactivity;
        // A busy groove carries traffic even between kicks. All cars in
        // each lane still travel at one pace, so spacing stays intact.
        let rhythm = pulse.groove * (pulse.energy * 2.5).min(1.0);
        self.pace += ((pulse.energy * 0.92 + 0.23 * rhythm).min(1.0) - self.pace) * BeatDetector::rate(dt, 1.5);
        let loud = (self.pace * react).min(1.0);
        let speed = momentum * configuration.speed * (0.1 + 0.22 * loud);
        for i in 0..Self::CARS {
            let lane = self.cars[i][1] as usize;
            let ahead: f32 = if lane < 2 { 1.0 } else { -1.0 };
            self.cars[i][0] += ahead * speed * Self::LANE_PACE[lane] * dt;
            // Off the far end: round again, behind whoever is already waiting to come on in
            // that lane, and further back the quieter the song is, so a quiet road is an empty one.
            let gone = if ahead > 0.0 { self.cars[i][0] > Self::SPAN + Self::MARGIN } else { self.cars[i][0] < -Self::MARGIN };
            if !gone {
                continue;
            }
            let mut entry: f32 = if ahead > 0.0 { -Self::MARGIN } else { Self::SPAN + Self::MARGIN };
            for j in 0..Self::CARS {
                if j != i && self.cars[j][1] as usize == lane {
                    let there = self.cars[j][0];
                    entry = if ahead > 0.0 { entry.min(there - Self::HEADWAY) } else { entry.max(there + Self::HEADWAY) };
                }
            }
            self.cars[i][0] = entry - ahead * xorshift(&mut self.state) * (0.2 + 1.4 * (1.0 - loud));
            self.cars[i][3] = xorshift(&mut self.state);
            if self.cars[i][2] < 2.5 {
                self.cars[i][2] = (xorshift(&mut self.state) * 3.0) as i32 as f32;
            }
        }
        // The flare swells in over a few frames, as Rain's lamps do, so a kick never steps the frame's light.
        self.struck *= (-dt / 0.15).exp();
        self.flare += (self.struck - self.flare) * BeatDetector::rate(dt, if self.struck > self.flare { 0.05 } else { 0.12 });
        self.brake = 1.0 + self.flare;
        let lights = ((pulse.lead + 0.42 * pulse.harmony) * react).min(1.0);
        self.level += (0.8 + 0.3 * lights - self.level) * BeatDetector::rate(dt, 0.25);
        // A beacon is lit for a quarter of every other beat; with no tempo found, about once in two seconds.
        let turn = if pulse.tempo > 0.0 { pulse.beats / 2.0 } else { clock * 0.55 };
        let phase = turn - turn.floor();
        self.beacon = BeatDetector::smoothstep(0.0, 0.04, phase) * (1.0 - BeatDetector::smoothstep(0.2, 0.28, phase));
    }
}
