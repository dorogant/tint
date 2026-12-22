//! The plate as the song's own instrument: a square of metal with free edges,
//! shaken at its centre, as wide as the window and cut off above and below.
//!
//! Such a plate has its own ways of ringing, each at its own pitch. `p` and `q`
//! whole waves across it one way and the other give the shape
//!
//! ```text
//! cos(p·π·u)·cos(q·π·v) + cos(q·π·u)·cos(p·π·v)        u, v from -1 to 1
//! ```
//!
//! at a pitch that goes with p² + q². A tone near one of these pitches sets its
//! shape ringing; one between two rings both, pulling against each other, and
//! the lines where the plate stays still bend from the one figure to the next as
//! the tone climbs. Sand is thrown about wherever the plate moves and comes to
//! rest on those lines.
//!
//! | Music                               | Plate and sand                                          |
//! |-------------------------------------|---------------------------------------------------------|
//! | Sustained tones and their harmonics | which figures ring: a higher note is a finer figure     |
//! | Noise, drums, a dense mix           | the whole plate shivers, and the figure loses its edge  |
//! | Loudness                            | how hard it shakes; in silence the last figure stays    |
//! | Bass and kick                       | the field flexes, and a kick lifts the whole bed        |
//! | Snare and cymbals                   | a travelling ring of scatter, a wash of fine grains     |
//! | A build and the drums coming back   | the sand trembles, breaks outward and gathers again     |
//! | Hats                                | single grains catch the light                           |
//!
//! This is the Mac's plate (`Sources/Floe/Visualization/ChladniPlate.swift`),
//! where its constants were chosen by looking at it under real songs. The sand
//! itself lives on the GPU (`sand.wgsl`), and this is what the plate does under it.

use tint_song::{BackgroundAnimator, BackgroundConfiguration, BeatDetector, Partials, PitchHistory, Pulse, SpectrumFrame, Spring};

/// The most waves across the plate either way: the shader keeps a cosine for each.
pub(super) const FINEST: usize = 15;
/// Hz. Below the first figure the plate moves as one piece with its driver, which
/// is the kick's part (`Musical::hop`) and has no figure.
const LOWEST: f32 = 225.0;
const HIGHEST: f32 = 7200.0;
/// How sharply the plate rings: a tone a third of a percent off a figure's pitch
/// moves it 0.7 as far. Much duller, and a tone right on one figure moves its
/// neighbours enough to slide the sand along its lines into heaps.
const QUALITY: f32 = 150.0;

/// Tones the plate follows at once. Under more the figures turn to dots, as they do
/// on a real plate under a full chord.
pub(super) const VOICES: usize = 4;
/// Seconds between two throws of the whole bed at the least.
const THROW_INTERVAL: f32 = 6.0;

/// The pitch that goes with p² + q² = 1 on a plate whose figures are `size` times
/// as large as designed. A plate rings lower the larger it is, by the square: the
/// same note on a plate half as wide draws a figure with half the lines, twice the size.
pub(super) fn fundamental(size: f32) -> f32 {
    50.0 * size * size
}

/// What brings the shape p, q to a mean square of 1 over the plate.
pub(super) fn norm(p: f32, q: f32) -> f32 {
    if p == 0.0 || p == q { 1.0 } else { std::f32::consts::SQRT_2 }
}

/// How the plate moves under one tone: the four figures that take most of it, the
/// widest first. A figure pitched above the tone swings with the driver and one
/// below against it. Only what swings in step with the widest is kept, which is one
/// shape with lines where it is still; the rest, a quarter turn out of step, is the
/// small motion that keeps a real plate's line from being quite at rest.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Answer {
    pub p: [f32; 4],
    pub q: [f32; 4],
    /// How far each swings, scaled so the whole motion has a mean square of 1.
    pub swing: [f32; 4],
    /// 1 for a tone right on a figure's pitch, falling off between figures.
    pub strength: f32,
    /// The mean square of the motion's slope, for the sand's step.
    pub steepness: f32,
}

/// The plate's answer to a tone. Every figure in range is tried, 135 at the most:
/// there is no table of them, since the plate's size is a setting.
pub(super) fn answer(pitch: f32, fundamental: f32) -> Answer {
    #[derive(Clone, Copy, Default)]
    struct Figure {
        p: f32,
        q: f32,
        with: f32,
        behind: f32,
        size: f32,
    }
    if pitch <= 0.0 || fundamental <= 0.0 {
        return Answer::default();
    }
    let mut widest = [Figure::default(); 4];
    let mut strength = 0.0;
    // Large figures stand far apart in pitch. A note between two of them borrows the
    // lines of its own third harmonic, so that a tune still draws one shape a note.
    let borrowed = 0.4 * BeatDetector::smoothstep(80.0, 160.0, fundamental) * (1.0 - BeatDetector::smoothstep(800.0, 1600.0, pitch));
    for q in 1..=FINEST {
        for p in 0..=q {
            let own = fundamental * (p * p + q * q) as f32;
            if !(LOWEST..=HIGHEST).contains(&own) {
                continue;
            }
            let (p, q) = (p as f32, q as f32);
            let norm = norm(p, q);
            // A driven resonator, 1 / (f₀² - f² + i·f·f₀/Q), in units of f². The driver is
            // at the centre, where every shape here is at its largest: 2.
            let x = own / pitch;
            let (real, lag) = (x * x - 1.0, x / QUALITY);
            let reach = 2.0 * norm / (real * real + lag * lag);
            let (mut with, mut behind) = (reach * real, -reach * lag);
            if borrowed > 0.0 && x > 2.0 && x < 4.0 {
                let (over, lag) = (x * x / 9.0 - 1.0, lag / 3.0);
                let coupling = borrowed * BeatDetector::smoothstep(0.0, 1.0, 1.0 - (x - 3.0).abs());
                let response = 2.0 * norm * coupling / (over * over + lag * lag);
                with += response * over;
                behind -= response * lag;
            }
            let size = with * with + behind * behind;
            let Some(slot) = widest.iter().position(|figure| size > figure.size) else { continue };
            widest.copy_within(slot..3, slot + 1);
            widest[slot] = Figure { p, q, with, behind, size };
            if slot == 0 {
                strength = size.sqrt() / (2.0 * norm * QUALITY);
            }
        }
    }
    let first = widest[0];
    if first.size <= 0.0 {
        return Answer::default();
    }
    let along = widest.map(|figure| (figure.with * first.with + figure.behind * first.behind) / first.size.sqrt());
    let whole = along.iter().map(|swing| swing * swing).sum::<f32>().sqrt();
    let swing = along.map(|swing| swing / whole);
    let waves: f32 = widest.iter().zip(swing).map(|(figure, swing)| (figure.p * figure.p + figure.q * figure.q) * swing * swing).sum();
    Answer {
        p: widest.map(|figure| figure.p),
        q: widest.map(|figure| figure.q),
        swing,
        strength: strength.min(1.0),
        steepness: std::f32::consts::PI * std::f32::consts::PI * waves,
    }
}

/// Which of `others` is `pitch` again, moved a little: the nearest within `PitchHistory::GLIDE`. 0 is no tone.
fn same_tone(pitch: f32, others: &[f32], free: impl Fn(usize) -> bool) -> Option<usize> {
    let off = |i: usize| (others[i] / pitch - 1.0).abs();
    let near = |i: &usize| others[*i] > 0.0 && free(*i) && off(*i) < PitchHistory::GLIDE;
    (0..others.len()).filter(near).min_by(|&a, &b| off(a).total_cmp(&off(b)))
}

/// How the song's loudness is going. A crescendo can loosen the sand, but only a
/// hit that comes back with enough contrast to change the passage clears the whole bed.
#[derive(Clone, Debug, Default)]
struct Dynamics {
    age: f32,
    silence: f32,
    recent: f32,
    baseline: f32,
    since_kick: f32,
    impact: f32,
    tension: f32,
}

impl Dynamics {
    /// One analysis frame. True when the song has just come back with a hit.
    fn update(&mut self, pulse: &Pulse, loudness: f32) -> bool {
        let dt = BackgroundAnimator::ANALYSIS_INTERVAL;
        let level = 0.55 * loudness.min(1.0) + 0.3 * pulse.energy + 0.15 * pulse.high;
        if self.age == 0.0 {
            (self.recent, self.baseline) = (level, level);
        }
        if loudness > 0.0 {
            self.silence = 0.0;
            self.age = (self.age + dt).min(3.0);
        } else {
            // A short stop can be part of a build. A long rest starts afresh.
            self.silence += dt;
            if self.silence >= 2.5 {
                *self = Dynamics::default();
                return false;
            }
        }
        self.recent += (level - self.recent) * BeatDetector::rate(dt, 0.18);
        self.baseline += (self.recent - self.baseline) * BeatDetector::rate(dt, self.age);
        let rise = self.recent - self.baseline;
        let build = BeatDetector::smoothstep(0.04, 0.19, rise);
        self.tension += (build - self.tension) * BeatDetector::rate(dt, if build > self.tension { 0.65 } else { 0.85 });

        // The fast follower is given a moment to catch up with the downbeat, and the next
        // kick of a steady groove is not another one.
        self.impact = (self.impact - dt).max(0.0);
        self.since_kick += dt;
        if pulse.kick > 0.35 {
            if self.since_kick > 0.95 || self.tension > 0.48 {
                self.impact = 0.2;
            }
            self.since_kick = 0.0;
        }
        let risen = rise > 0.13 || (rise > 0.07 && self.tension > 0.48);
        if self.age < 1.5 || self.impact <= 0.0 || loudness <= 0.6 || pulse.lift <= 0.7 || !risen {
            return false;
        }
        (self.impact, self.tension) = (0.0, 0.0);
        true
    }
}

fn sum(of: &[f32]) -> f32 {
    of.iter().sum()
}

fn largest(of: &[f32]) -> f32 {
    of.iter().copied().fold(0.0, f32::max)
}

/// What a tone does to the plate: its power, times how near it is to a figure's
/// pitch. On a real plate the tone nearest a figure owns it; the floor keeps this one
/// answering a tune whose notes fall between its figures.
fn weight(power: f32, pitch: f32, fundamental: f32) -> f32 {
    if !(LOWEST * 0.9..=HIGHEST).contains(&pitch) {
        return 0.0;
    }
    let strength = answer(pitch, fundamental).strength;
    power * (0.1 + 0.9 * strength * strength)
}

/// The plate as the song has it moving.
#[derive(Clone, Debug)]
pub(crate) struct Musical {
    /// The tones ringing now, in Hz, and how much of the plate's motion each has.
    pub pitch: [f32; VOICES],
    pub power: [f32; VOICES],
    notes: PitchHistory,
    focus: [f32; VOICES],
    heard: [f32; VOICES],
    /// The motion that belongs to no tone.
    rest: f32,
    rest_heard: f32,
    /// How hard the plate shakes: 0 in silence, about 1 in a loud passage.
    pub drive: f32,
    /// The plate jumping whole: 1 on a full kick, more when the sand is thrown.
    pub hop: f32,
    pub pressure: Spring,
    pub scatter: f32,
    pub wash: f32,
    hiss: f32,
    dynamics: Dynamics,
    pub burst: f32,
    pub melody: f32,
    pub harmony: f32,
    /// The hats, on single grains.
    pub glint: f32,
    pub energy: f32,
    loudness: f32,
    since_throw: f32,
}

impl Default for Musical {
    fn default() -> Musical {
        Musical {
            pitch: [0.0; VOICES],
            power: [0.0; VOICES],
            notes: PitchHistory::default(),
            focus: [0.0; VOICES],
            heard: [0.0; VOICES],
            rest: 0.0,
            rest_heard: 0.0,
            drive: 0.0,
            hop: 0.0,
            pressure: Spring::default(),
            scatter: 0.0,
            wash: 0.0,
            hiss: 0.0,
            dynamics: Dynamics::default(),
            burst: 0.0,
            melody: 0.0,
            harmony: 0.0,
            glint: 0.0,
            energy: 0.0,
            loudness: 0.0,
            since_throw: 10.0,
        }
    }
}

impl Musical {
    pub fn tension(&self) -> f32 {
        self.dynamics.tension
    }

    /// One analysis frame. True when it threw the whole bed of sand.
    pub fn receive(&mut self, frame: &SpectrumFrame, pulse: &Pulse, tuning: &BackgroundConfiguration) -> bool {
        let (react, punch) = (tuning.reactivity, tuning.punch);
        let fundamental = fundamental(tuning.figure_size);
        let partials = &frame.partials;
        // From the level itself, not the bands' mean the other kinds go by: one held note
        // fills two bands of 48 and would count as silence. 0 below -48 dB, 1 at -12.
        self.loudness = ((20.0 * frame.rms.max(1e-6).log10() + 48.0) / 36.0).clamp(0.0, 1.25);
        let weights = self.notes.powers(partials, LOWEST * 0.9, largest(&self.power) > 1e-8);
        let mut free = [true; Partials::COUNT];
        self.heard = [0.0; VOICES];
        // A ringing tone keeps to the partial nearest it, so a held note that wavers is
        // one figure bending, not two taking turns.
        for voice in 0..VOICES {
            if self.pitch[voice] <= 0.0 {
                continue;
            }
            let Some(i) = same_tone(self.pitch[voice], &partials.frequency[..Partials::COUNT], |i| free[i]) else { continue };
            free[i] = false;
            self.heard[voice] = weight(weights[i], partials.frequency[i], fundamental);
            self.pitch[voice] += (partials.frequency[i] - self.pitch[voice]) * 0.7;
        }
        // The others may take a voice from a fainter one: a faint but steady tone doesn't
        // hold its place for ever against a new note that clearly overtakes it.
        let mut waiting: [f32; Partials::COUNT] =
            std::array::from_fn(|i| if free[i] && weights[i] > 0.0 { weight(weights[i], partials.frequency[i], fundamental) } else { 0.0 });
        for _ in 0..VOICES {
            let loudest = largest(&waiting);
            let Some(i) = waiting.iter().position(|weight| loudest > 0.0 && *weight == loudest) else { break };
            let all = sum(&self.power);
            let hold: [f32; VOICES] = std::array::from_fn(|v| (self.power[v] * 1.5).max(self.heard[v] * 2.0) + self.focus[v] * all * 0.2);
            let faintest = (0..VOICES).min_by(|&a, &b| hold[a].total_cmp(&hold[b])).unwrap_or(0);
            if loudest <= hold[faintest] {
                break;
            }
            waiting[i] = 0.0;
            self.pitch[faintest] = partials.frequency[i];
            self.heard[faintest] = loudest;
            self.focus[faintest] = 0.0;
            // What was left of the old tone goes on shaking the plate, without a figure.
            self.rest += self.power[faintest];
            self.power[faintest] = 0.0;
        }
        // Noise reaches the plate only where it has a figure to ring, and those take about
        // an eighth of what isn't a tone, to all the figures alike.
        self.rest_heard = partials.rest * partials.rest * 0.12 + sum(&waiting);

        // A break freezes the sand at once, while the level is still fading.
        if frame.layers.activity == 0.0 && largest(&partials.amplitude) == 0.0 && partials.rest == 0.0 {
            (self.loudness, self.drive, self.hop, self.scatter) = (0.0, 0.0, 0.0, 0.0);
            (self.glint, self.burst, self.wash, self.hiss) = (0.0, 0.0, 0.0, 0.0);
            self.dynamics.update(pulse, 0.0);
            return false;
        }
        if pulse.kick > 0.0 {
            self.hop = self.hop.max((pulse.kick * react).min(1.2) * punch);
        }
        if pulse.snare > 0.0 {
            self.scatter = self.scatter.max((pulse.snare * react * punch).min(1.0));
        }
        if pulse.hat > 0.0 {
            self.glint = self.glint.max((pulse.hat * react).min(1.0));
        }
        // A bright pitched note isn't a cymbal: that is a sustained high with most of its
        // power outside the tones, and a hat is told apart by being short.
        let noise = partials.rest * partials.rest;
        let tones: f32 = partials.amplitude.iter().map(|amplitude| amplitude * amplitude).sum();
        self.hiss = BeatDetector::smoothstep(0.25, 0.85, pulse.high) * noise / (noise + tones).max(1e-10) * react.min(1.0);
        let returned = self.dynamics.update(pulse, self.loudness);
        let thrown = returned && react > 0.0 && self.since_throw >= THROW_INTERVAL;
        if thrown {
            self.since_throw = 0.0;
            self.burst = react.min(1.5);
            self.hop = self.hop.max(1.8 * self.burst);
        }
        thrown
    }

    pub fn step(&mut self, dt: f32, pulse: &Pulse, tuning: &BackgroundConfiguration) {
        let react = tuning.reactivity;
        // A plate takes its sharpness in turns of the tone to ring up, and as many to ring
        // down. So a low note has to be held to draw its figure, and a click draws none.
        // A note rings on through a gap, but another one that takes over damps it.
        let replaced = largest(&self.heard) > 1e-8;
        for voice in 0..VOICES {
            let ring = (QUALITY / (std::f32::consts::PI * self.pitch[voice].max(100.0))).max(0.03);
            let release = if self.heard[voice] == 0.0 && replaced { 0.048 } else { ring.max(0.12) };
            let pace = if self.heard[voice] > self.power[voice] { ring } else { release };
            self.power[voice] += (self.heard[voice] - self.power[voice]) * BeatDetector::rate(dt, pace);
        }
        // A note that wants the figure must hold its ground to take it. The balance is
        // followed smoothly, rather than snapping between two notes beating against each other.
        let all = sum(&self.power);
        let supported: [f32; VOICES] = std::array::from_fn(|v| self.heard[v] * (0.35 + self.focus[v]));
        let support = sum(&supported).max(1e-10);
        let pace = BeatDetector::rate(dt, 0.22);
        for (focus, supported) in self.focus.iter_mut().zip(supported) {
            *focus += (supported / support - *focus) * pace;
        }
        self.rest += (self.rest_heard - self.rest) * BeatDetector::rate(dt, 0.1);
        // When the grains freeze they keep their colours too: the last resonances can go
        // on trading places below anything that can be heard.
        if self.loudness > 0.0 {
            let tonal = all / (all + self.rest).max(1e-10);
            let lead = pulse.lead.max(largest(&self.focus) * tonal);
            let others = (all - largest(&self.power)) / all.max(1e-10);
            let chord = (2.0 * others).min(1.0) * tonal;
            self.melody += ((lead * react).min(1.0) - self.melody) * BeatDetector::rate(dt, 0.22);
            self.harmony += ((chord * react).min(1.0) - self.harmony) * BeatDetector::rate(dt, 0.3);
        }
        self.energy += (self.loudness.min(1.0) - self.energy) * BeatDetector::rate(dt, 0.15);
        self.drive += ((react * self.loudness).min(1.6) - self.drive) * BeatDetector::rate(dt, 0.12);
        // Nothing at all in silence: sand lies where it is until the plate moves again.
        if self.loudness == 0.0 && self.drive < 0.01 {
            self.drive = 0.0;
        }
        // Only the *change* in flex displaces the grains: a held bass note mustn't keep
        // pushing them off the edges.
        let bass = if self.loudness > 0.0 { (pulse.bass * react).min(1.0) * tuning.punch } else { 0.0 };
        self.pressure.step(bass, 1.9, 0.7, dt, f32::INFINITY);
        self.scatter *= (-dt / 0.16).exp();
        self.burst *= (-dt / 0.09).exp();
        self.wash += (self.hiss - self.wash) * BeatDetector::rate(dt, if self.hiss > self.wash { 0.11 } else { 0.32 });
        self.hop *= (-dt / 0.07).exp();
        self.glint *= (-dt / 0.06).exp();
        self.since_throw += dt;
    }

    /// Each voice's share of the plate's motion, and the share that has no figure.
    ///
    /// The tone the plate answers most takes the figure and the others go to the
    /// shiver. Laid over each other as they are, three tones of a chord are all still
    /// only at a few points, and a held chord heaps the sand on those: that is what a
    /// plate does under a chord, and why nobody demonstrates one with chords. Two tones
    /// that answer alike still share the figure.
    pub fn shares(&self) -> ([f32; VOICES], f32) {
        let tones = sum(&self.power);
        let total = tones + self.rest;
        if tones <= 1e-12 {
            return ([0.0; VOICES], if total > 1e-12 { 1.0 } else { 0.0 });
        }
        // The recent balance carries a note through a missing peak; the power as it is
        // still puts an edge on a piano's attack.
        let stable: [f32; VOICES] = std::array::from_fn(|v| self.power[v] * 0.12 + self.focus[v] * (0.88 * tones));
        let leading = stable.map(|share| share * share);
        let concentration = sum(&leading).sqrt() / sum(&stable);
        let figure = leading.map(|share| share / sum(&leading) * concentration * (tones / total));
        (figure, (1.0 - sum(&figure)).max(0.0))
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::song::DRUMS;
    use super::*;

    /// The size at which the plate rings from 30 Hz: the plate the Mac's checks name their figures on.
    pub(in crate::backdrop::chladni) const FINE: f32 = 0.774_596_7;

    fn tuning(reactivity: f32, size: f32) -> BackgroundConfiguration {
        BackgroundConfiguration { reactivity, figure_size: size, ..Default::default() }
    }

    /// One note held, as the analyzer reports it.
    pub(in crate::backdrop::chladni) fn held(pitch: f32) -> SpectrumFrame {
        let mut frame = SpectrumFrame { rms: 0.2, ..SpectrumFrame::QUIET };
        (frame.partials.frequency[0], frame.partials.amplitude[0]) = (pitch, 0.2);
        frame
    }

    /// The Mac's phrase: a root quieter than both its overtones among three stray tones, an
    /// unrelated loud click at tick 60, and a real change of note at tick 90.
    pub(in crate::backdrop::chladni) fn phrase() -> Vec<SpectrumFrame> {
        let tick = |tick: usize| {
            let root = if tick < 90 { 500.0 } else { 750.0 };
            let mut frame = SpectrumFrame { rms: 0.24, ..SpectrumFrame::QUIET };
            frame.partials = Partials {
                frequency: [2.0 * root, 3.0 * root, root, 654.0, 983.0, 1773.0, 0.0, 0.0],
                amplitude: [0.26, 0.22, 0.19, 0.14, 0.1, 0.08, 0.0, 0.0],
                rest: 0.22,
            };
            if tick == 60 {
                (frame.partials.frequency[0], frame.partials.amplitude[0]) = (3200.0, 0.55);
            }
            frame
        };
        (0..100).map(tick).collect()
    }

    /// A plate with the beat detector it listens beside.
    struct Player {
        plate: Musical,
        detector: BeatDetector,
        tuning: BackgroundConfiguration,
        throws: usize,
        burst: f32,
    }

    impl Player {
        fn new(tuning: BackgroundConfiguration) -> Player {
            Player { plate: Musical::default(), detector: BeatDetector::new(), tuning, throws: 0, burst: 0.0 }
        }

        /// One analysis frame and the two display frames that follow it.
        fn hear(&mut self, frame: &SpectrumFrame) {
            let pulse = self.detector.update(frame, BackgroundAnimator::ANALYSIS_INTERVAL);
            self.throws += usize::from(self.plate.receive(frame, &pulse, &self.tuning));
            for _ in 0..2 {
                self.plate.step(1.0 / 60.0, &pulse, &self.tuning);
                self.burst = self.burst.max(self.plate.burst);
            }
        }
    }

    #[test]
    fn a_tone_rings_the_figures_nearest_its_pitch() {
        // On a figure's own pitch it swings alone, at full strength.
        let on = answer(30.0 * 34.0, 30.0);
        assert_eq!((on.p[0], on.q[0]), (3.0, 5.0), "{on:?}");
        assert!(on.strength > 0.99 && on.swing[0].abs() > 0.999, "{on:?}");
        // Between two, both ring, against each other, and the plate moves less.
        let between = answer(30.0 * 35.0, 30.0);
        let mut both = [between.q[0], between.q[1]];
        both.sort_by(f32::total_cmp);
        assert_eq!(both, [5.0, 6.0], "{between:?}");
        assert!(between.swing[0] * between.swing[1] < 0.0 && between.strength < 0.5, "{between:?}");
        // No tone, no motion.
        assert_eq!(answer(0.0, 50.0), Answer::default());
    }

    #[test]
    fn the_figure_size_is_the_plate_s_own_size() {
        assert!((fundamental(1.0) - 50.0).abs() < 0.001 && (fundamental(FINE) - 30.0).abs() < 0.001);
        // One note: 2 by 4 on the plate as designed, half the lines on one twice as large in its figures.
        for (size, p, q) in [(1.0, 2.0, 4.0), (2.0, 1.0, 2.0)] {
            let figure = answer(1000.0, fundamental(size));
            assert_eq!((figure.p[0], figure.q[0]), (p, q), "at size {size}");
            assert!(figure.strength > 0.99, "at size {size}: {figure:?}");
        }
        // Even the largest figures tell the notes of one octave apart.
        let mut shapes: Vec<[u32; 2]> = (0..=12)
            .map(|semitone| answer(440.0 * (semitone as f32 / 12.0).exp2(), fundamental(2.0)))
            .map(|figure| [figure.p[0] as u32, figure.q[0] as u32])
            .collect();
        shapes.sort();
        shapes.dedup();
        assert!(shapes.len() >= 5, "only {shapes:?} from A4 to A5");
        for size in [0.75, 1.0, 2.0] {
            for pitch in [230.0, 440.0, 1000.0, 3000.0, 7000.0] {
                let figure = answer(pitch, fundamental(size));
                let drawable = figure.q.iter().all(|q| *q <= FINEST as f32);
                assert!(figure.strength > 0.0 && drawable && figure.swing[0] != 0.0, "{pitch} Hz at size {size}: {figure:?}");
            }
        }
    }

    #[test]
    fn a_click_doesn_t_steal_a_note_s_figure_and_the_next_note_takes_it_at_once() {
        let mut player = Player::new(tuning(1.0, 1.0));
        let (mut least, mut handover) = (1.0f32, usize::MAX);
        for (tick, frame) in phrase().iter().enumerate() {
            let pulse = player.detector.update(frame, BackgroundAnimator::ANALYSIS_INTERVAL);
            player.plate.receive(frame, &pulse, &player.tuning);
            for _ in 0..2 {
                player.plate.step(1.0 / 60.0, &pulse, &player.tuning);
                let (shares, _) = player.plate.shares();
                for voice in (0..VOICES).filter(|&voice| shares[voice] == largest(&shares)) {
                    let pitch = player.plate.pitch[voice];
                    if (30..90).contains(&tick) {
                        least = least.min(if pitch == 500.0 { shares[voice] } else { 0.0 });
                    } else if tick >= 90 && pitch == 750.0 {
                        handover = handover.min(tick - 90);
                    }
                }
            }
        }
        assert!(least > 0.5, "the root of a stack of overtones kept only {least} of the figure");
        assert!(handover < 7, "a new note took over after {handover} analysis frames");
    }

    #[test]
    fn a_note_is_melody_a_chord_is_harmony_and_every_accent_has_its_own_part() {
        let mut single = Player::new(tuning(1.0, 1.0));
        let mut chord = Player::new(tuning(1.0, 1.0));
        let mut octave = held(500.0);
        (octave.partials.frequency[1], octave.partials.amplitude[1]) = (1000.0, 0.2);
        for _ in 0..60 {
            single.hear(&held(500.0));
            chord.hear(&octave);
        }
        assert!(single.plate.melody > 0.9 && single.plate.harmony < 0.05, "{:?}", single.plate);
        assert!(chord.plate.harmony > 0.8, "an octave keeps both its voices: {}", chord.plate.harmony);

        let mut accent = held(500.0);
        (accent.layers.bass, accent.layers.snare, accent.layers.hat, accent.layers.high) = (1.0, 1.0, 1.0, 1.0);
        chord.hear(&accent);
        let plate = &chord.plate;
        assert!(plate.pressure.velocity > 0.0 && plate.scatter > 0.5 && plate.glint > 0.4, "{plate:?}");
        assert!(plate.hop == 0.0 && plate.wash == 0.0, "none of that is a kick or a cymbal's tail: {plate:?}");
        accent.partials.rest = 0.5;
        (0..12).for_each(|_| chord.hear(&accent));
        assert!(chord.plate.wash > 0.6, "a sustained hiss lifts the fine sand: {}", chord.plate.wash);

        // With no reactivity nothing of the song reaches the sand.
        let mut deaf = Player::new(tuning(0.0, 1.0));
        let mut kick = held(500.0);
        kick.layers.kick = 1.0;
        deaf.hear(&accent);
        deaf.hear(&kick);
        let plate = &deaf.plate;
        assert_eq!([plate.drive, plate.scatter, plate.hop, plate.glint, plate.wash], [0.0; 5]);
    }

    #[test]
    fn a_break_freezes_the_sand_even_in_the_middle_of_a_kick() {
        let mut player = Player::new(tuning(1.0, 1.0));
        let mut kick = held(500.0);
        kick.layers.kick = 1.0;
        (0..30).for_each(|_| player.hear(&held(500.0)));
        player.hear(&kick);
        assert!(player.plate.hop > 0.3 && player.plate.drive > 0.5);
        // The level fades more slowly than the tones go.
        player.hear(&SpectrumFrame { rms: 0.1, ..SpectrumFrame::QUIET });
        let plate = &player.plate;
        assert_eq!([plate.drive, plate.hop, plate.scatter, plate.burst, plate.wash], [0.0; 5]);
        let (shares, _) = plate.shares();
        assert!(largest(&shares) > 0.5, "and the plate still knows its figure: {shares:?}");
    }

    #[test]
    fn a_crescendo_tightens_the_sand_and_only_its_return_throws_it() {
        let mut build = Player::new(tuning(1.0, FINE));
        for tick in 0..150 {
            let rise = tick as f32 / 150.0;
            let mut note = held(500.0);
            note.rms = 0.008 * 24.0f32.powf(rise);
            note.layers.high = rise;
            build.hear(&note);
        }
        assert!(build.plate.tension() > 0.5, "{}", build.plate.tension());
        assert_eq!(build.throws, 0, "a build without a hit throws nothing");
        // The band stops for a moment and comes back in.
        (0..12).for_each(|_| build.hear(&SpectrumFrame::QUIET));
        build.burst = 0.0;
        DRUMS.play(4.0).iter().for_each(|frame| build.hear(frame));
        assert_eq!(build.throws, 1, "the drop throws the whole bed, once");
        assert!(build.burst > 0.5, "{}", build.burst);

        let mut steady = Player::new(tuning(1.0, FINE));
        DRUMS.play(10.0).iter().for_each(|frame| steady.hear(frame));
        assert_eq!(steady.throws, 0, "a steady beat is not a row of drops");
    }
}
