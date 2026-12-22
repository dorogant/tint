//! The Mac's Sources/Floe/Visualization/BeamRig.swift, name for name and in its
//! order of arithmetic, so that tests/swift.rs can hold every float to Swift's.
//!
//! Beams: a lighting rig that plays along with the song. Moving heads hang on a
//! truss along the top edge, uplights stand along the floor in two wings, and
//! each layer of the music has its own job:
//!
//! | Music                                | Light                                                         |
//! |--------------------------------------|---------------------------------------------------------------|
//! | Bass envelope (kick body, bassline)  | the outer beams' brightness and width                         |
//! | Kick                                 | the outer beams punch outward and wobble back; their lenses flare |
//! | Snare, clap (hits in the mids)       | the inner beams flick across each other, alternating sides    |
//! | Highs envelope (hats, cymbals, air)  | the inner beams' brightness                                   |
//! | Hat                                  | motes drifting down the inner beams catch the light           |
//! | The lead (a voice, a solo)           | the haze fills with the cover's colour                        |
//! | Loudness                             | the floor beams: the corner pair first, the next as it builds |
//! | Loudness against the last seconds    | overall level and sweep size                                  |
//! | Phrasing and beat phase              | changes of instrumentation cue a new look on the beat, with a 32-beat fallback; the opt-in strobe flashes on the beat |
//! | A phrase that comes back             | the pose the heads swing about, the same one each time        |
//!
//! The rig is mirrored about the centre line: a head and its twin on the other
//! side always point opposite ways with the same light (the owner's call on the
//! Mac, 2026-11-27: lopsided looks read as a mistake).

use bytemuck::{Pod, Zeroable};

use crate::animator::{BackgroundAnimator, BackgroundConfiguration, PALETTE_SIZE, Rgb};
use crate::beat::{BeatDetector, Change, Pulse, SWIFT_PI as PI, Spring};

/// Matches `BeamUniforms` in shaders/beams.wgsl, and the Mac's struct float for float.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct BeamUniforms {
    pub colors: [[f32; 4]; PALETTE_SIZE],
    /// Haze clock, the haze fill (the mids), strobe flash, glow.
    pub motion: [f32; 4],
    /// Drawable width and height, head count, floor head count.
    pub size: [f32; 4],
    /// The haze's colour, then 1 for a neutral cover.
    pub haze: [f32; 4],
    /// Average palette colour, then the blur setting.
    pub average: [f32; 4],
    /// Per head: angle from straight down, intensity, spread, glint.
    pub heads: [[f32; 4]; BeamRig::MAXIMUM_HEADS],
    /// Per head: colour, then the sine of its angle.
    pub tints: [[f32; 4]; BeamRig::MAXIMUM_HEADS],
    /// Per head: source x (aspect-scaled), direction x, direction y, spare.
    pub geometry: [[f32; 4]; BeamRig::MAXIMUM_HEADS],
    /// Per floor head: source x (aspect-scaled), direction x, direction y, intensity.
    pub floor_heads: [[f32; 4]; BeamRig::FLOOR_HEADS],
    /// Per floor head: colour, then spread.
    pub floor_tints: [[f32; 4]; BeamRig::FLOOR_HEADS],
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pattern {
    #[default]
    Fan,
    Wave,
    Scissors,
    Converge,
}

impl Pattern {
    fn next(self) -> Pattern {
        match self {
            Pattern::Fan => Pattern::Wave,
            Pattern::Wave => Pattern::Scissors,
            Pattern::Scissors => Pattern::Converge,
            Pattern::Converge => Pattern::Fan,
        }
    }
}

#[derive(Clone, Debug)]
pub struct BeamRig {
    pattern: Pattern,
    /// The rig's beat clock: runs at the song's tempo, nudged into phase with it.
    clock: f32,
    haze: f32,
    /// Overall brightness. Starts dim rather than dark, so a paused frame shows the rig.
    level: f32,
    flash: f32,
    flashes: u32,
    /// The floor beams: about a half in a loud passage, 1 on a drop.
    floor_level: f32,
    /// How much of the vocal/lead layer fills the haze.
    haze_fill: f32,
    /// Smoothed layers, at display rate.
    bass: f32,
    high: f32,
    energy: f32,
    /// Decaying after each kick and each hat.
    kick_glow: f32,
    sparkle: f32,
    /// How far the choreography swings: small in a quiet passage.
    reach: f32,
    latest: Pulse,
    rate: f32,
    confidence: f32,
    /// Each head's choreographed aim, and the hits riding on it.
    aim: [Spring; Self::MAXIMUM_HEADS],
    swing: [Spring; Self::MAXIMUM_HEADS],
    /// How far the melody's height bends the inner heads.
    pitch_bend: Spring,
    /// Each floor pair's lean toward the centre; the right wing mirrors the left.
    floor_aim: [Spring; Self::MAXIMUM_FLOOR_PAIRS],
    floor_swing: Spring,
    snare_side: f32,
    /// A new strobe flash is drawn at full strength before it starts to fade.
    flash_held: bool,
    since_pattern: f32,
    /// A new look waits for the next beat.
    pending_look: bool,
    /// 1 as the drums drop out, dying away over a couple of seconds.
    breakdown: f32,
    since_flash: f32,
    /// Seconds since a kick counted as a beat: the strobe needs drums playing.
    since_beat: f32,
    /// The strobe's last beat of the clock, so each beat flashes once, and
    /// how many beats of the clock it takes as one.
    strobe_beat: f32,
    strobe_stride: f32,
    scheme: usize,
    heads: usize,
    /// Until the music first moves it, the rig stands in its resting fan (what
    /// a paused or reduced-motion frame shows).
    started: bool,
}

impl Default for BeamRig {
    fn default() -> Self {
        BeamRig {
            pattern: Pattern::Fan,
            clock: 0.0,
            haze: 0.0,
            level: 0.1,
            flash: 0.0,
            flashes: 0,
            floor_level: 0.0,
            haze_fill: 0.0,
            bass: 0.0,
            high: 0.0,
            energy: 0.0,
            kick_glow: 0.0,
            sparkle: 0.0,
            reach: 0.4,
            latest: Pulse::default(),
            rate: 1.5,
            confidence: 0.0,
            aim: [Spring::default(); Self::MAXIMUM_HEADS],
            swing: [Spring::default(); Self::MAXIMUM_HEADS],
            pitch_bend: Spring::default(),
            floor_aim: [Spring::default(); Self::MAXIMUM_FLOOR_PAIRS],
            floor_swing: Spring::default(),
            snare_side: 1.0,
            flash_held: false,
            since_pattern: 0.0,
            pending_look: false,
            breakdown: 0.0,
            since_flash: 10.0,
            since_beat: 10.0,
            strobe_beat: 0.0,
            strobe_stride: 1.0,
            scheme: 0,
            heads: 6,
            started: false,
        }
    }
}

impl BeamRig {
    /// The uniforms carry one slot per head, eight in all.
    pub const MAXIMUM_HEADS: usize = 8;
    /// Floor heads come in mirrored pairs, three at most: the corners, then inward.
    pub const MAXIMUM_FLOOR_PAIRS: usize = 3;
    pub const FLOOR_HEADS: usize = 2 * Self::MAXIMUM_FLOOR_PAIRS;
    /// Strobe flashes stay at three a second or fewer (WCAG 2.3.1), like beats.
    pub const FLASH_INTERVAL: f32 = BeatDetector::MINIMUM_INTERVAL;
    /// Beats between looks when the tempo is known: eight bars of four.
    pub const PHRASE: f32 = 32.0;

    pub fn pattern(&self) -> Pattern {
        self.pattern
    }

    pub fn clock(&self) -> f32 {
        self.clock
    }

    pub fn haze(&self) -> f32 {
        self.haze
    }

    pub fn level(&self) -> f32 {
        self.level
    }

    pub fn flash(&self) -> f32 {
        self.flash
    }

    /// Strobe flashes so far.
    pub fn flashes(&self) -> u32 {
        self.flashes
    }

    pub fn floor_level(&self) -> f32 {
        self.floor_level
    }

    pub fn haze_fill(&self) -> f32 {
        self.haze_fill
    }

    pub fn kick_glow(&self) -> f32 {
        self.kick_glow
    }

    /// Each head's choreographed aim, and the hits riding on it.
    pub fn aim_springs(&self) -> &[Spring; Self::MAXIMUM_HEADS] {
        &self.aim
    }

    pub fn swing_springs(&self) -> &[Spring; Self::MAXIMUM_HEADS] {
        &self.swing
    }

    /// Each floor pair's lean toward the centre; the right wing mirrors the left.
    pub fn floor_aim_springs(&self) -> &[Spring; Self::MAXIMUM_FLOOR_PAIRS] {
        &self.floor_aim
    }

    pub fn reach(&self) -> f32 {
        self.reach
    }

    /// The sound was cut: what it was building up to is over, and the beat has to be found again.
    pub fn forget_phrase(&mut self) {
        self.pending_look = false;
        self.breakdown = 0.0;
        self.confidence = 0.0;
        self.since_beat = 10.0;
    }

    /// One analysis frame: hits land here, once each, as impulses on the springs.
    pub fn receive(&mut self, pulse: &Pulse, configuration: &BackgroundConfiguration) {
        self.latest = *pulse;
        self.heads = configuration.beam_count.max(1).min(Self::MAXIMUM_HEADS);
        let react = configuration.reactivity;
        let punch = configuration.punch * react;
        if pulse.kick > 0.0 {
            // Outward, strongest on the end heads, like a punch from below.
            for i in 0..self.heads {
                let s = Self::position(i, self.heads);
                self.swing[i].velocity += pulse.kick * punch * Self::outer(s) * Self::side(s) * 1.9;
            }
            self.floor_swing.velocity += pulse.kick * punch * 1.2;
            self.kick_glow = self.kick_glow.max((pulse.kick * react).min(1.2));
        }
        if pulse.snare > 0.0 {
            // The inner pairs cross on one hit and open on the next.
            for i in 0..self.heads {
                let s = Self::position(i, self.heads);
                self.swing[i].velocity += pulse.snare * punch * (1.0 - Self::outer(s)) * -Self::side(s) * self.snare_side * 1.3;
            }
            self.snare_side = -self.snare_side;
        }
        if pulse.hat > 0.0 {
            self.sparkle = self.sparkle.max((pulse.hat * react).min(1.2));
        }
        if pulse.tempo > 0.0 && pulse.confidence > 0.1 {
            // Slew into phase with the song instead of jumping to it.
            let mut error = (pulse.beats - pulse.beats.floor()) - (self.clock - self.clock.floor());
            error -= error.round();
            self.clock += error * 0.2 * (pulse.confidence * 1.5).min(1.0);
        }
        // Let the instrumentation cue wait for the next beat if the
        // clock is reliable. A drumless passage can change without it.
        match pulse.change {
            Change::Breakdown => {
                self.breakdown = 1.0;
                self.pending_look = false;
            }
            Change::Drop => {
                self.breakdown = 0.0;
                if self.since_pattern >= 4.0 - BackgroundAnimator::ANALYSIS_INTERVAL {
                    self.change();
                }
            }
            Change::Instrumentation => self.pending_look = self.since_pattern > 4.0,
            Change::None => {}
        }
        if self.pending_look && (!self.locked() || pulse.beat > 0.0 || (pulse.beats - pulse.beats.round()).abs() < 0.08) {
            self.change();
        }
        if pulse.beat > 0.0 {
            self.since_beat = 0.0;
            // With no tempo to follow, the strobe takes the kicks as they come.
            if !self.locked() && pulse.beat > 0.5 {
                self.strobe(configuration);
            }
        }
    }

    /// The tempo is steady enough for the beat clock to place the strobe.
    fn locked(&self) -> bool {
        self.latest.tempo > 0.0 && self.confidence > 0.3
    }

    /// One strobe flash, if the strobe is on, the music is loud and the last
    /// flash is far enough back: brighter when the song has just stepped up.
    fn strobe(&mut self, configuration: &BackgroundConfiguration) {
        let due = configuration.strobe && self.latest.energy > 0.35 && self.since_flash >= Self::FLASH_INTERVAL;
        if !due {
            return;
        }
        self.flash = 0.75 + 0.25 * BeatDetector::smoothstep(0.5, 0.85, self.latest.lift);
        self.flash_held = true;
        self.flashes += 1;
        self.since_flash = 0.0;
    }

    /// Moves the rig on by `dt` seconds of display time. `motif`: the phrase that is playing (`BackgroundAnimator::motif`).
    pub fn step(&mut self, dt: f32, configuration: &BackgroundConfiguration, momentum: f32, motif: [f32; 4]) {
        let react = configuration.reactivity;
        if !self.started {
            self.started = true;
            for i in 0..self.heads {
                self.aim[i].position = Self::aim(Pattern::Fan, i, self.heads, 0.0, 8.0, self.reach);
            }
            for k in 0..Self::MAXIMUM_FLOOR_PAIRS {
                self.floor_aim[k].position = Self::floor_aim(Pattern::Fan, k, 0.0, 8.0, self.reach);
            }
        }
        self.since_pattern += dt;
        self.since_flash += dt;
        self.since_beat += dt;
        self.breakdown *= (-dt / 2.0).exp();
        self.haze += dt * momentum * configuration.speed * (0.4 + 0.5 * self.energy);

        // The clock runs at the song's tempo when there is one; otherwise at an
        // easy pace that slows down in quiet music and stops in silence, so the
        // rig comes to rest.
        self.confidence += (self.latest.confidence - self.confidence) * BeatDetector::rate(dt, 0.6);
        let free: f32 = 1.6 * (0.35 + 0.65 * self.energy);
        let song = if self.latest.tempo > 0.0 { self.latest.tempo / 60.0 } else { free };
        let sounding = BeatDetector::smoothstep(0.0, 0.12, self.energy);
        self.rate += ((free + (song - free) * (self.confidence * 1.5).min(1.0)) * sounding - self.rate) * BeatDetector::rate(dt, 0.5);
        let previous = self.clock;
        self.clock += dt * momentum * self.rate;
        // Paused and running out, the rig neither changes its look nor strobes: the
        // clock can still pass a beat or a phrase on its way to a stop.
        let playing = momentum >= 1.0;
        if (previous / Self::PHRASE).floor() != (self.clock / Self::PHRASE).floor() && self.since_pattern > 6.0 && playing {
            self.change();
        }
        // The strobe flashes as the clock passes a beat, so it keeps even time
        // through kicks the detector misses and ignores the stray ones between
        // beats. It stops within a second of the drums stopping. Every other beat
        // above 165 BPM, where each beat would pass three flashes a second.
        let stride: f32 = if self.rate > 2.75 { 2.0 } else { 1.0 };
        let beat = (self.clock / stride).floor();
        if stride != self.strobe_stride {
            // Counting beats differently isn't a beat passing.
            self.strobe_stride = stride;
        } else if beat > self.strobe_beat && self.locked() && self.since_beat < 1.2 && playing {
            self.strobe(configuration);
        }
        self.strobe_beat = beat;

        let follow = |value: &mut f32, target: f32, attack: f32, release: f32| {
            *value += (target - *value) * BeatDetector::rate(dt, if target > *value { attack } else { release });
        };
        follow(&mut self.bass, self.latest.bass, 0.03, 0.14);
        follow(&mut self.high, self.latest.high, 0.03, 0.1);
        follow(&mut self.energy, self.latest.energy, 0.15, 0.4);
        // The analyzer already rejects short attacks. Another long fade here
        // used to hide most of the first syllable of a sustained lead.
        follow(&mut self.haze_fill, self.latest.lead * (0.6 + 0.4 * self.latest.energy), 0.24, 0.25);
        self.pitch_bend.step(0.24 * self.latest.contour * react.min(1.0), 3.5, 1.0, dt * momentum, 1.2);
        self.kick_glow *= (-dt / 0.16).exp();
        self.sparkle *= (-dt / 0.07).exp();
        if self.flash_held {
            self.flash_held = false;
        } else {
            self.flash *= (-dt / 0.045).exp();
        }

        let target = (0.06 + react * (0.15 + 0.55 * self.latest.energy) * (0.35 + 1.05 * self.latest.lift)).min(1.3);
        follow(&mut self.level, target, 0.1, 0.5);
        let calm = BeatDetector::smoothstep(0.08, 0.55, self.latest.energy) * (0.45 + 0.55 * self.latest.lift);
        // The sweeps widen and narrow over seconds, which is longer than a pause
        // waits: with the clock running out they stay as wide as they are, or every
        // head would still be creeping when the frames stop.
        // A wider stereo image opens both halves of the rig equally.
        let phrase = react.min(1.0) * (0.16 * self.latest.build - 0.18 * self.breakdown);
        let wide = (0.3 + 0.7 * calm * 1.4 + 0.22 * (self.latest.width * react).min(1.0) + phrase).min(1.0);
        self.reach += (wide - self.reach) * BeatDetector::rate(dt * momentum, if wide > self.reach { 0.6 } else { 1.2 });
        // The floor holds about half its light through a loud passage, a little
        // more or less as the song swells and eases, and takes the rest on a drop.
        let drop = BeatDetector::smoothstep(0.62, 0.92, self.latest.lift) * (self.latest.energy * react * 1.4).min(1.0);
        let loud = BeatDetector::smoothstep(0.3, 0.65, self.latest.energy) * react.min(1.0) * (0.3 + 0.4 * self.latest.lift);
        let build = 0.45 * self.latest.build * (self.latest.energy * react).min(1.0);
        follow(&mut self.floor_level, drop.max(loud.max(build)).min(1.0), 0.15, 0.6);

        // Heavy fixtures: the choreography pulls each head on a soft spring with
        // a top speed; hits ride on a quicker, looser spring around it.
        let period = Self::period(self.pattern, configuration.speed);
        for i in 0..Self::MAXIMUM_HEADS {
            if i >= self.heads {
                self.aim[i] = Spring::default();
                self.swing[i] = Spring::default();
                continue;
            }
            let sweep = Self::aim(self.pattern, i, self.heads, self.clock, period, self.reach);
            let position = Self::position(i, self.heads);
            let [x, y, known, chorus] = motif;
            let direction = x * position.abs() + y * (1.0 - position.abs());
            let pose = Self::side(position) * (0.34 * direction + 0.12 * chorus);
            let goal = sweep * (1.0 - 0.55 * known) + pose * self.reach;
            self.aim[i].step(goal, 0.9, 0.8, dt, 2.2);
            self.swing[i].step(0.0, 2.4, 0.3, dt, f32::INFINITY);
        }
        for k in 0..Self::MAXIMUM_FLOOR_PAIRS {
            let goal = Self::floor_aim(self.pattern, k, self.clock, period, self.reach);
            self.floor_aim[k].step(goal, 0.9, 0.8, dt, 2.2);
        }
        self.floor_swing.step(0.0, 2.0, 0.35, dt, f32::INFINITY);
    }

    /// Two contrasting palette slots per look: the bass colour (outer beams) leads
    /// with the next colour each time the look changes, and the treble colour
    /// (inner beams) is the one least like it.
    pub fn color_pair(&self, palette: &[Rgb; PALETTE_SIZE]) -> (usize, usize) {
        let first = self.scheme % PALETTE_SIZE;
        let distance = |i: usize| {
            let d = [palette[i][0] - palette[first][0], palette[i][1] - palette[first][1], palette[i][2] - palette[first][2]];
            (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
        };
        // Swift's `max(by:)` keeps the first of equals, where Rust's `max_by` keeps the last.
        let mut second = 0;
        for i in 1..PALETTE_SIZE {
            if distance(second) < distance(i) {
                second = i;
            }
        }
        (first, second)
    }

    /// Each head's angle, intensity, spread and glint, and its colour and the
    /// angle's sine; unused heads are zero.
    pub fn heads(
        &self,
        count: usize,
        palette: &[Rgb; PALETTE_SIZE],
        pair: (usize, usize),
    ) -> ([[f32; 4]; Self::MAXIMUM_HEADS], [[f32; 4]; Self::MAXIMUM_HEADS]) {
        let (bass_slot, treble_slot) = pair;
        let mut heads = [[0.0; 4]; Self::MAXIMUM_HEADS];
        let mut tints = [[0.0; 4]; Self::MAXIMUM_HEADS];
        for i in 0..count.min(Self::MAXIMUM_HEADS) {
            let s = Self::position(i, count);
            let outer = Self::outer(s);
            let inner = 1.0 - outer;
            let low = 0.4 + 0.7 * self.bass + 1.3 * self.kick_glow;
            let top = 0.4 + 0.7 * self.high + 0.9 * self.sparkle;
            // The truss gives up some light as the floor comes on: with nothing
            // held back, the floor took Intense past the brightness white text can
            // stand (the Mac measured a mean luma of 0.204 just after a kick,
            // against a limit of 0.2; 0.194 with this).
            let intensity = self.level * (outer * low + inner * top) * (1.0 - 0.15 * self.floor_level);
            let spread = 0.042 * (0.8 + 0.2 * outer) * (1.0 + outer * (0.35 * self.bass + 0.5 * self.kick_glow));
            let glint = inner * (0.4 * self.high + self.sparkle).min(1.2);
            let bend = Self::side(s) * inner * self.pitch_bend.position;
            let angle = if self.started {
                self.aim[i].position + self.swing[i].position + bend
            } else {
                Self::aim(Pattern::Fan, i, count, 0.0, 8.0, self.reach)
            };
            heads[i] = [angle, intensity, spread, glint];
            let (treble, bass) = (palette[treble_slot], palette[bass_slot]);
            // The sine rides along, so the shader needn't take one per pixel per beam.
            tints[i] = [
                treble[0] + (bass[0] - treble[0]) * outer,
                treble[1] + (bass[1] - treble[1]) * outer,
                treble[2] + (bass[2] - treble[2]) * outer,
                angle.sin(),
            ];
        }
        (heads, tints)
    }

    /// The floor heads, a pair to every two slots (left, then right): source x
    /// (aspect-scaled), direction x and y, intensity; then colour and spread.
    /// They lean in toward the centre, move with the look and kick further in
    /// with the bass. The corner pair lights first and the others join as the
    /// floor level rises. Their colours run the other way from the truss's,
    /// treble at the corners, so both colours show on each side.
    pub fn floor_heads(
        &self,
        count: usize,
        palette: &[Rgb; PALETTE_SIZE],
        pair: (usize, usize),
        aspect: f32,
    ) -> ([[f32; 4]; Self::FLOOR_HEADS], [[f32; 4]; Self::FLOOR_HEADS]) {
        let (bass_slot, treble_slot) = pair;
        let pairs = Self::floor_pairs(count);
        let spread = 0.042 * (1.0 + 0.5 * self.kick_glow);
        let mut heads = [[0.0; 4]; Self::FLOOR_HEADS];
        let mut tints = [[0.0; 4]; Self::FLOOR_HEADS];
        for slot in 0..Self::FLOOR_HEADS {
            let k = slot / 2;
            if k >= pairs {
                continue;
            }
            let fk = k as f32;
            let joined = BeatDetector::smoothstep(0.22 * fk, 0.22 * fk + 0.25, self.floor_level);
            // Each pair inward is dimmer, so a full floor doesn't outshine the truss.
            let intensity = self.floor_level * joined * (0.55 + 0.5 * self.kick_glow) * (1.0 - 0.22 * fk);
            let lean = (self.floor_aim[k].position + self.floor_swing.position * (1.0 - 0.2 * fk)).max(0.05).min(1.15);
            let left = slot % 2 == 0;
            let x = Self::floor_position(k);
            let share = if pairs > 1 { fk / (pairs - 1) as f32 } else { 0.0 };
            let (treble, bass) = (palette[treble_slot], palette[bass_slot]);
            let (sine, cosine) = lean.sin_cos();
            heads[slot] = [(if left { x } else { 1.0 - x }) * aspect, (if left { 1.0 } else { -1.0 }) * sine, cosine, intensity];
            tints[slot] = [
                treble[0] + (bass[0] - treble[0]) * share,
                treble[1] + (bass[1] - treble[1]) * share,
                treble[2] + (bass[2] - treble[2]) * share,
                spread,
            ];
        }
        (heads, tints)
    }

    /// Floor pairs for a truss of `heads`: a small rig keeps a small floor.
    pub fn floor_pairs(heads: usize) -> usize {
        Self::MAXIMUM_FLOOR_PAIRS.min(heads / 2)
    }

    /// Where a floor pair's left head stands, as a share of the width: the
    /// corner, then inward. The middle of the floor stays clear for the truss.
    pub fn floor_position(pair: usize) -> f32 {
        0.13 * pair as f32
    }

    /// Where a head sits on the truss, -1 (left) to 1 (right).
    pub fn position(i: usize, count: usize) -> f32 {
        if count > 1 { i as f32 / (count - 1) as f32 * 2.0 - 1.0 } else { 0.0 }
    }

    /// Which half of the truss a head is on: -1, 1, or 0 for one in the middle,
    /// which has no twin and so may only point straight down.
    pub fn side(s: f32) -> f32 {
        if s < 0.0 {
            -1.0
        } else if s > 0.0 {
            1.0
        } else {
            0.0
        }
    }

    /// How much a head at `s` belongs to the bass: 1 at the ends, near 0 in the middle.
    pub fn outer(s: f32) -> f32 {
        s.abs().powf(1.4)
    }

    /// Beats per cycle. Speed picks the musical subdivision (half time, normal,
    /// double), so sweeps keep turning on the beat at any setting.
    pub fn period(pattern: Pattern, speed: f32) -> f32 {
        let multiple = 2.0f32.powf(speed.max(0.01).log2().round().max(-2.0).min(1.0));
        let beats: f32 = if pattern == Pattern::Scissors { 4.0 } else { 8.0 };
        beats / multiple
    }

    /// Where a pattern points a head, in radians from straight down (positive to
    /// the right), `beats` into the song. Every turning point lands on a beat,
    /// and a head's twin across the centre always gets the opposite angle.
    pub fn aim(pattern: Pattern, i: usize, count: usize, beats: f32, period: f32, reach: f32) -> f32 {
        let s = Self::position(i, count);
        let t = 2.0 * PI * beats / period;
        match pattern {
            Pattern::Fan => s * (0.1 + 0.45 * reach * (0.5 - 0.5 * t.cos())),
            // Each pair opens and crosses in turn, a ripple running out from the middle.
            Pattern::Wave => Self::side(s) * (0.1 * s.abs() + 0.34 * reach * (t - 0.8 * PI * s.abs()).sin()),
            // Neighbours swing against each other, counted in from the ends so the two halves match.
            Pattern::Scissors => {
                let turn: f32 = if i.min(count - 1 - i).is_multiple_of(2) { 1.0 } else { -1.0 };
                Self::side(s) * turn * 0.38 * reach * t.sin() + s * 0.1
            }
            // Every head aims at one spot on the centre line, which rises and sinks.
            Pattern::Converge => ((0.5 - (i as f32 + 0.5) / count as f32) * 1.6 / Self::focus_distance(t, reach)).atan(),
        }
    }

    /// How far a floor head of pair `pair` leans toward the centre, in radians
    /// from straight up. The floor answers the truss: its fan opens as the
    /// truss's closes, the wave runs on into it, and its heads converge on a
    /// spot as high above the floor as the truss's is below the truss, so at
    /// full reach the two meet mid-air.
    pub fn floor_aim(pattern: Pattern, pair: usize, beats: f32, period: f32, reach: f32) -> f32 {
        let t = 2.0 * PI * beats / period;
        let k = pair as f32;
        match pattern {
            Pattern::Fan => 0.5 + (k - 1.0) * (0.03 + 0.13 * reach * (0.5 + 0.5 * t.cos())),
            Pattern::Wave => 0.5 + 0.05 * (k - 1.0) + 0.17 * reach * (t - PI * (1.0 + 0.2 * k)).sin(),
            Pattern::Scissors => 0.5 + (if pair.is_multiple_of(2) { 1.0 } else { -1.0 }) * 0.2 * reach * t.sin(),
            Pattern::Converge => ((0.5 - Self::floor_position(pair)) * 1.6 / Self::focus_distance(t, reach)).atan(),
        }
    }

    /// How far from its heads a converging rig's spot is, in frame heights.
    fn focus_distance(t: f32, reach: f32) -> f32 {
        0.9 + 0.38 * reach * t.sin()
    }

    fn change(&mut self) {
        self.pattern = self.pattern.next();
        self.scheme += 1;
        self.since_pattern = 0.0;
        self.pending_look = false;
    }
}
