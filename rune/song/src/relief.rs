//! How loud each part of a song was, for as much of it as has been heard here. The playhead
//! on Now Playing is drawn from it (rune/src/backdrop/playhead.rs), and the host keeps it from
//! one listening to the next.
//!
//! ```text
//! the player's sound as it comes, and where in the song it is -> Listener -> Relief -> shape
//! ```
//!
//! No service hands this out for its songs, so Tint finds it out by listening. That costs
//! next to nothing: two filters and a few sums, and no analysis.

use crate::analyzer::SAMPLE_RATE;
use std::collections::VecDeque;
use std::f64::consts::{PI, SQRT_2};
use std::mem::take;

/// A song is looked at in so many steps, however long it is. In one of three minutes each is a
/// third of a second, and on Now Playing less than two points of the line.
pub const STEPS: usize = 640;

/// How loud the bass, the voices and the treble are, in decibels.
pub type Levels = [f32; 3];

/// Where the bass ends and where the treble begins, in Hz.
const RANGES: (f64, f64) = (160.0, 4_000.0);

/// What a level is kept as: one of these two, or from 2 on so many units over the lowest.
const UNHEARD: u8 = 0;
const SILENT: u8 = 1;
const LOWEST: f32 = -90.0;
const UNIT: f32 = 0.375;

/// Less than this in all three ranges is silence.
const SILENCE: f32 = -84.0;

fn kept(decibels: f32) -> u8 {
    if decibels < LOWEST { SILENT } else { (2.0 + (decibels - LOWEST) / UNIT).round().min(255.0) as u8 }
}

fn decibels(kept: u8) -> f32 {
    LOWEST + (f32::from(kept) - 2.0) * UNIT
}

/// The three ranges together.
fn loudness(levels: &Levels) -> f32 {
    10.0 * levels.iter().map(|level| 10f32.powf(level / 10.0)).sum::<f32>().log10()
}

/// The value in the middle of them.
fn middle(values: &mut [f32]) -> f32 {
    let at = values.len() / 2;
    *values.select_nth_unstable_by(at, f32::total_cmp).1
}

/// How tall a level is, as a share of what is as loud as sound gets.
fn height(decibels: f32) -> f32 {
    10f32.powf(decibels / 20.0)
}

/// How loud the loudest tenth of these is, and how tall the quieter half stands against that, both taken
/// together. Any single one of them would do for a song that is known. In one that is being heard for the
/// first time the line would jump whenever the next took its place.
fn span(levels: &mut [f32]) -> (f32, f32) {
    levels.sort_unstable_by(f32::total_cmp);
    let mean = |levels: &[f32]| levels.iter().map(|level| height(*level)).sum::<f32>() / levels.len() as f32;
    let loud = mean(&levels[(levels.len() * 9 / 10).min(levels.len() - 1)..]);
    (20.0 * loud.log10(), mean(&levels[..levels.len().div_ceil(2)]) / loud)
}

/// What is known of a song.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Relief {
    steps: Box<[[u8; 3]; STEPS]>,
    /// How loud the song before it got at the same volume, as a level is kept. Until this one
    /// has been heard for a while nothing else says whether its beginning is a quiet one.
    usual: [u8; 3],
}

impl Default for Relief {
    fn default() -> Relief {
        Relief { steps: Box::new([[UNHEARD; 3]; STEPS]), usual: [UNHEARD; 3] }
    }
}

/// How long a stretch nobody has heard may be, in milliseconds, before it is drawn as one. A
/// pause leaves a shorter one, and so does the start of every song.
const BRIDGED_MS: f64 = 1_200.0;

/// Over how many steps the line comes out of nothing where a stretch that is known begins, and goes
/// back into it where it ends.
pub const ENDS: usize = 5;

/// `BRIDGED_MS` in steps of a song this long.
pub fn bridged(length_ms: f64) -> usize {
    let steps = BRIDGED_MS * STEPS as f64 / length_ms;
    if steps.is_finite() { (steps.ceil() as usize).clamp(3, STEPS / 8) } else { 3 }
}

/// As tall as a step ever is, where 1 is as tall as the loudest tenth of the song. What is louder than nearly
/// all the rest leans against a ceiling and isn't cut off by it.
pub const CEILING: f32 = 1.18;
/// A range that stays this far under the whole of the song is no taller for being the loudest
/// of its own: rumble under a voice is no bass.
const UNDER: Levels = [13.0, 10.0, 30.0];

/// How tall the quieter half of a song is drawn. As tall as it is loud, it makes a slab of most songs of
/// today, with a verse like a chorus, and of a symphony a hair with two towers on it.
const QUIET: f32 = 0.42;
/// But no song is drawn with less contrast than the one of these, nor with more than the other.
const CONTRAST: [f32; 2] = [0.5, 2.5];
/// How much of a song has to be known to say how much contrast there is in it.
const TELLS: f32 = 0.3;
/// So many steps before a step and after it belong to the same part of the song.
const PART: usize = 10;
/// How much of its neighbours each step takes on, so that it has no corners. The last is too little to be
/// seen: it is there for the steps past an end, which the picture is drawn a little way into.
const CORNERS: [f32; 3] = [1.0, 0.2, 0.001];

impl Relief {
    /// One that is known from elsewhere, step by step.
    pub fn of(level: impl Fn(usize) -> Option<Levels>) -> Relief {
        let mut relief = Relief::default();
        for step in 0..STEPS {
            if let Some(levels) = level(step) {
                relief.write(step, levels);
            }
        }
        relief
    }

    fn knows(&self, step: usize) -> bool {
        self.steps[step][0] != UNHEARD
    }

    /// How loud a step is that has been heard, and isn't silent.
    fn loudness(&self, step: usize) -> Option<f32> {
        let loud = self.knows(step).then(|| loudness(&self.steps[step].map(decibels)))?;
        (loud > SILENCE).then_some(loud)
    }

    /// How loud every step is that isn't silent.
    fn sounding(&self) -> Vec<f32> {
        (0..STEPS).filter_map(|step| self.loudness(step)).collect()
    }

    /// Whether more than `bridged` steps in a row have not been heard, from this one on.
    pub fn lacks(&self, from: usize, bridged: usize) -> bool {
        let mut missing = 0;
        (from..STEPS).any(|step| {
            missing = if self.knows(step) { 0 } else { missing + 1 };
            missing > bridged
        })
    }

    /// Writes down what isn't known yet, and says whether that was so. What is known stays, or the
    /// line would change under the playhead every time a song is heard. Silence is no knowledge to
    /// hold on to: the player may have been turned down.
    pub fn write(&mut self, step: usize, levels: Levels) -> bool {
        if self.loudness(step).is_some() {
            return false;
        }
        let levels = levels.map(kept);
        std::mem::replace(&mut self.steps[step], levels) != levels
    }

    /// How tall the line stands at every step, for the bass, the voices and the treble (up to
    /// `CEILING`), and how much of it there is: 1, less near its `ENDS`, and 0 for a step nobody
    /// has heard.
    ///
    /// Each range stands against its own loudest, and all of it against this song's: what is seen is
    /// how a song is built, whatever the volume it was heard at.
    pub fn shape(&self, bridged: usize) -> Box<[[f32; 4]; STEPS]> {
        let mut shape = Box::new([[0.0; 4]; STEPS]);
        let known: Vec<usize> = (0..STEPS).filter(|step| self.knows(*step)).collect();
        let mut sounding = self.sounding();
        if sounding.is_empty() {
            return shape;
        }
        let loud = span(&mut sounding).0;
        let ranges = [0, 1, 2].map(|range| self.heights(range, &known, loud));
        let mut raw: Vec<[f32; 3]> = (0..STEPS).map(|step| std::array::from_fn(|range| ranges[range][step])).collect();
        let mut there: Vec<bool> = (0..STEPS).map(|step| self.knows(step)).collect();
        let mut before: Option<usize> = None;
        for next in known.into_iter().map(Some).chain([None]) {
            let (from, to) = (before.map_or(0, |before| before + 1), next.unwrap_or(STEPS));
            if to - from <= bridged {
                for step in from..to {
                    let along = (step + 1 - from) as f32 / (to + 1 - from) as f32;
                    let [left, right] = [before.or(next), next.or(before)].map(|end| end.map_or([0.0; 3], |end| raw[end]));
                    raw[step] = std::array::from_fn(|range| left[range] + (right[range] - left[range]) * along);
                    there[step] = true;
                }
            }
            before = next;
        }
        // How many steps in from the nearest end of its stretch each is.
        let mut within = [0; STEPS];
        let mut count = |step: usize, so_far: usize| {
            let inside = if there[step] { so_far + 1 } else { 0 };
            within[step] = if within[step] == 0 { inside } else { inside.min(within[step]) };
            inside
        };
        (0..STEPS).fold(0, |so_far, step| count(step, so_far));
        (0..STEPS).rev().fold(0, |so_far, step| count(step, so_far));
        for step in 0..STEPS {
            let (mut sum, mut weight) = ([0.0; 3], 0.0);
            for near in step.saturating_sub(2)..(step + 3).min(STEPS) {
                if there[near] {
                    let share = CORNERS[near.abs_diff(step)];
                    weight += share;
                    (0..3).for_each(|range| sum[range] += raw[near][range] * share);
                }
            }
            if weight > 0.0 {
                let [bass, voices, treble] = sum.map(|sum| sum / weight);
                shape[step] = [bass, voices, treble, within[step].min(ENDS) as f32 / ENDS as f32];
            }
        }
        shape
    }

    /// How tall one of the ranges stands at the steps that are known, in a song that is this loud.
    fn heights(&self, range: usize, known: &[usize], loud: f32) -> [f32; STEPS] {
        let mut levels: Vec<f32> = known.iter().map(|step| decibels(self.steps[*step][range])).collect();
        let share = known.len() as f32 / STEPS as f32;
        // The more is known of this song, the less the one before it says.
        let less = 3.0 + 45.0 * (share - 0.35).max(0.0);
        let (own, quiet) = span(&mut levels);
        let usual = own.max(decibels(self.usual[range]) - less);
        let quiet = (quiet * height(own - usual)).clamp(0.01, 0.99);
        let contrast = 1.0 + ((QUIET.ln() / quiet.ln()).clamp(CONTRAST[0], CONTRAST[1]) - 1.0) * (share / TELLS).min(1.0);
        let top = usual.max(loud - UNDER[range]);
        let mut heard = [0.0; STEPS];
        for step in known {
            let level = self.steps[*step][range];
            heard[*step] = if level == SILENT { 0.0 } else { height(decibels(level) - top) };
        }
        // The contrast is for the parts of the song. What goes on within one gets its square root: with all
        // of it every beat was a tooth of a comb.
        let within = contrast.sqrt();
        let mut heights = [0.0; STEPS];
        for step in known {
            let (mut sum, mut weight) = (0.0, 0.0);
            for (near, tall) in heard.iter().enumerate().take(step + PART + 1).skip(step.saturating_sub(PART)) {
                if self.knows(near) {
                    let share = (PART + 1 - near.abs_diff(*step)) as f32;
                    sum += tall * share;
                    weight += share;
                }
            }
            let part: f32 = (sum / weight).max(0.001);
            let tall = heard[*step].powf(within) * part.powf(contrast - within);
            heights[*step] = if tall > 1.0 { 1.0 + (CEILING - 1.0) * (1.0 - (1.0 - tall).exp()) } else { tall };
        }
        heights
    }

    /// As it is kept in a file.
    pub fn to_bytes(&self) -> Vec<u8> {
        [&[VERSION], &self.usual[..], self.steps.as_flattened()].concat()
    }

    /// None for a file that something else wrote, or only a part of one.
    pub fn from_bytes(bytes: &[u8]) -> Option<Relief> {
        let (&[version, usual @ ..], steps) = bytes.split_first_chunk::<4>()?;
        let (steps, rest) = steps.as_chunks::<3>();
        let steps = Box::<[[u8; 3]; STEPS]>::try_from(steps.to_vec().into_boxed_slice()).ok()?;
        let whole = steps.iter().all(|step| step.contains(&UNHEARD) == (*step == [UNHEARD; 3]));
        (version == VERSION && rest.is_empty() && whole).then_some(Relief { steps, usual })
    }
}

const VERSION: u8 = 1;

/// Where a block of sound belongs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    /// Where in the song its end is, and how long the song is, in milliseconds.
    pub end_ms: f64,
    pub length_ms: f64,
    /// How far up the player is turned, in percent: it is heard after its own volume.
    pub volume: u8,
}

/// Samples that go by after a start or a jump before anything is written down. The player may still
/// sound as it did before, or not yet, and says where it is a little early or late.
const LET_BY: usize = SAMPLE_RATE as usize * 9 / 20;
/// How long the player takes to be as loud as it is told to be.
const TURNING: usize = SAMPLE_RATE as usize / 2;
/// How much of a step has to be heard for it to count.
const ENOUGH: f64 = 0.4;
/// How long a stretch is taken for as loud as the one before it, in seconds.
const ALIKE: f64 = 2.0;

/// The step that is being heard: how loud each range was for the ear, summed up over its samples, and
/// their count.
struct Step {
    at: usize,
    power: [f64; 3],
    samples: usize,
    volume: u8,
    /// Somebody turned the volume in it, or just before.
    turned: bool,
}

/// What has to be added to what is heard at a volume to have it as loud as the relief says the song is.
struct Gain {
    volume: u8,
    guess: f32,
    /// What it was for the last steps heard at this volume that were known already. The one in their
    /// middle counts, whatever a few of them say that begin or end with a sound.
    known: Vec<f32>,
}

impl Gain {
    fn decibels(&self) -> f32 {
        if self.known.is_empty() { self.guess } else { middle(&mut self.known.clone()) }
    }
}

/// Sound is heard in moments this long, in samples: two hundred a second. In longer ones the same beat was
/// louder or quieter by where in one it fell, which made slow waves of a steady song.
const MOMENT: usize = SAMPLE_RATE as usize / 200;
/// So many of them an ear takes in as one.
const TAKES_IN: f64 = 20.0;
/// For so many of them what was loud stays: half a second, or a beat of all but the slow songs.
const STAYS: usize = 100;
/// How fast it fades after that, in decibels a second.
const FADES: f64 = 20.0;

/// How loud it is to an ear, which doesn't hear music get quieter between two beats. A step holds one beat,
/// two, or none, and drawn as loud as they are, those of a steady song stand like a row of beads.
#[derive(Default)]
struct Ear {
    /// The moment that is being heard: the sum of its samples' squares in each range, and their count.
    power: [f64; 3],
    samples: usize,
    /// What it takes in now, and what it did for as long as that stays.
    now: [f64; 3],
    lately: VecDeque<[f64; 3]>,
    loud: [f64; 3],
    /// How many moments in a row there was no sound in.
    silent: usize,
}

impl Ear {
    /// How many more samples the moment takes.
    fn room(&self) -> usize {
        MOMENT - self.samples
    }

    fn hear(&mut self, power: [f64; 3], samples: usize) {
        (0..3).for_each(|range| self.power[range] += power[range]);
        self.samples += samples;
        if self.samples < MOMENT {
            return;
        }
        let moment = take(&mut self.power).map(|power| power / MOMENT as f64);
        self.samples = 0;
        let sounds = moment.iter().sum::<f64>() > 10f64.powf(f64::from(SILENCE) / 10.0);
        self.silent = if sounds { 0 } else { self.silent + 1 };
        if self.silent >= STAYS {
            // That is no beat's end: the music has stopped, or it isn't heard any more.
            *self = Ear { silent: self.silent, ..Ear::default() };
            return;
        }
        let share = 1.0 - (-1.0 / TAKES_IN).exp();
        (0..3).for_each(|range| self.now[range] += (moment[range] - self.now[range]) * share);
        if self.lately.len() == STAYS {
            self.lately.pop_front();
        }
        self.lately.push_back(self.now);
        let left = 10f64.powf(-FADES * MOMENT as f64 / f64::from(SAMPLE_RATE) / 10.0);
        self.loud = std::array::from_fn(|range| self.lately.iter().fold(self.loud[range] * left, |loud, now| loud.max(now[range])));
    }
}

/// Hears a song and writes down how loud it is, step by step.
pub struct Listener {
    split: Split,
    ear: Ear,
    step: Option<Step>,
    let_by: usize,
    volume: u8,
    /// Samples since the volume was turned.
    steady: usize,
    gains: Vec<Gain>,
    /// Steps heard at a volume of which it isn't known yet what it does to the sound, and that volume.
    waiting: Vec<(usize, Levels)>,
    waits: u8,
    /// Silent steps, until something is heard in this song. A tap that the system gave no permission
    /// delivers silence too, and of that a song must not be written down as silent.
    silent: Vec<usize>,
    /// How loud every step was that was heard in this song, in the relief's terms, and how many of
    /// them were before the last jump.
    heard: Vec<Levels>,
    jumped: usize,
    /// How loud the last song got, and at which volume.
    usual: Option<(u8, Levels)>,
}

impl Default for Listener {
    fn default() -> Listener {
        Listener {
            split: Split::new(),
            ear: Ear::default(),
            step: None,
            let_by: LET_BY,
            volume: 0,
            steady: 0,
            gains: Vec::new(),
            waiting: Vec::new(),
            waits: 0,
            silent: Vec::new(),
            heard: Vec::new(),
            jumped: 0,
            usual: None,
        }
    }
}

impl Listener {
    /// What comes next doesn't go on from what was heard last: a jump, or a pause.
    pub fn cut(&mut self) {
        (self.step, self.let_by, self.jumped) = (None, LET_BY, self.heard.len());
        self.ear = Ear::default();
    }

    /// What comes next is another song, or the same from the start.
    pub fn begin(&mut self) {
        if self.heard.len() >= STEPS / 4 && let Some(gain) = self.gain(self.volume) {
            let loud = |range: usize| span(&mut self.heard.iter().map(|levels| levels[range]).collect::<Vec<_>>()).0;
            self.usual = Some((self.volume, std::array::from_fn(|range| loud(range) - gain)));
        }
        self.gains.clear();
        self.waiting.clear();
        self.silent.clear();
        self.heard.clear();
        self.cut();
    }

    /// Hears a block of sound, 44,100 samples a second, of the song that `relief` is of. True if
    /// something was written down.
    pub fn hear(&mut self, left: &[f32], right: &[f32], place: Place, relief: &mut Relief) -> bool {
        let count = left.len().min(right.len());
        if place.volume != self.volume {
            (self.volume, self.steady) = (place.volume, 0);
            self.ear = Ear::default();
        }
        let rate = f64::from(SAMPLE_RATE) / 1_000.0;
        let long = place.length_ms * rate / STEPS as f64;
        if long < 1.0 || !long.is_finite() || !place.end_ms.is_finite() {
            return false;
        }
        let first = place.end_ms * rate - count as f64;
        let (mut from, mut wrote) = (0, false);
        while from < count {
            let step = ((first + from as f64) / long).floor();
            let to = (((step + 1.0) * long - first).ceil() as usize).clamp(from + 1, count).min(from + self.ear.room());
            let samples = to - from;
            let mut power = self.split.power(&left[from..to], &right[from..to]);
            // A sample that is no number stays in the filters for good, and nothing after it is heard.
            if !power.iter().all(|power| power.is_finite()) {
                (self.split, power) = (Split::new(), [0.0; 3]);
            }
            self.ear.hear(power, samples);
            from = to;
            self.steady = (self.steady + samples).min(TURNING);
            if self.let_by > 0 {
                self.let_by = self.let_by.saturating_sub(samples);
                continue;
            }
            if !(0.0..STEPS as f64).contains(&step) {
                wrote |= self.finish(long, relief);
                continue;
            }
            // The player says a little early or late where it is. A step that is over stays over.
            let mut at = step as usize;
            if let Some(now) = &self.step && now.at == at + 1 {
                at += 1;
            }
            if self.step.as_ref().is_none_or(|now| now.at != at) {
                wrote |= self.finish(long, relief);
            }
            let turned = self.steady < TURNING && !self.heard.is_empty();
            let now = self.step.get_or_insert(Step { at, power: [0.0; 3], samples: 0, volume: place.volume, turned });
            (0..3).for_each(|range| now.power[range] += self.ear.loud[range] * samples as f64);
            now.samples += samples;
            now.turned |= turned;
        }
        wrote
    }

    fn gain(&self, volume: u8) -> Option<f32> {
        self.gains.iter().find(|gain| gain.volume == volume).map(Gain::decibels)
    }

    /// Notes what a volume does to the sound, from a step that was known already.
    fn learn(&mut self, volume: u8, decibels: f32) {
        let at = self.gains.iter().position(|gain| gain.volume == volume).unwrap_or_else(|| {
            self.gains.push(Gain { volume, guess: 0.0, known: Vec::new() });
            self.gains.len() - 1
        });
        let known = &mut self.gains[at].known;
        if known.len() == 15 {
            known.remove(0);
        }
        known.push(decibels);
    }

    /// How loud the song was just now, or for all that is known of it.
    fn before(&self, long: f64, relief: &Relief) -> Option<f32> {
        let steps = (ALIKE * f64::from(SAMPLE_RATE) / long).ceil() as usize;
        let recent = &self.heard[self.jumped.max(self.heard.len().saturating_sub(steps))..];
        if !recent.is_empty() {
            return Some(recent.iter().map(loudness).sum::<f32>() / recent.len() as f32);
        }
        let mut sounding = relief.sounding();
        (!sounding.is_empty()).then(|| middle(&mut sounding))
    }

    /// Writes down what was heard of a step, if it was enough of it.
    fn finish(&mut self, long: f64, relief: &mut Relief) -> bool {
        let Some(step) = self.step.take().filter(|step| step.samples as f64 >= long * ENOUGH) else { return false };
        let levels = step.power.map(|power| (10.0 * (power / step.samples as f64).max(1e-12).log10()) as f32);
        let loud = loudness(&levels);
        if loud < SILENCE {
            self.silent.push(step.at);
            return !self.heard.is_empty() && self.write_silent(relief);
        }
        let mut wrote = self.write_silent(relief);
        if step.turned || step.volume != self.waits {
            wrote |= self.settle(long, relief);
        }
        let known = relief.loudness(step.at);
        if step.turned {
            // Turned while it was heard: how it sounded stands, and for how loud it was the last seconds do.
            if known.is_none() && let Some(before) = self.before(long, relief) {
                let levels = levels.map(|level| level + before - loud);
                wrote |= relief.write(step.at, levels);
                self.heard.push(levels);
            }
            return wrote;
        }
        if let Some(known) = known {
            self.learn(step.volume, known - loud);
        } else if self.gain(step.volume).is_none() && relief.sounding().is_empty() {
            // The first that is heard of a song says how loud it is.
            self.gains.push(Gain { volume: step.volume, guess: 0.0, known: vec![0.0; 15] });
            relief.usual = self.usual.filter(|usual| usual.0 == step.volume).map_or([UNHEARD; 3], |usual| usual.1.map(kept));
        }
        self.waits = step.volume;
        self.waiting.push((step.at, levels));
        if self.gain(step.volume).is_some() || self.waiting.len() as f64 * long >= ALIKE * f64::from(SAMPLE_RATE) {
            wrote |= self.settle(long, relief);
        }
        wrote
    }

    /// Writes down what waits. Where nothing else says what that volume does to the sound, this does: a song
    /// seldom gets louder in the very moment that somebody turns it.
    fn settle(&mut self, long: f64, relief: &mut Relief) -> bool {
        let waiting = take(&mut self.waiting);
        if waiting.is_empty() {
            return false;
        }
        let gain = self.gain(self.waits).unwrap_or_else(|| {
            let now = waiting.iter().map(|(_, levels)| loudness(levels)).sum::<f32>() / waiting.len() as f32;
            let guess = self.before(long, relief).map_or(0.0, |before| before - now);
            self.gains.push(Gain { volume: self.waits, guess, known: Vec::new() });
            guess
        });
        waiting.into_iter().fold(false, |wrote, (at, levels)| {
            let levels = levels.map(|level| level + gain);
            self.heard.push(levels);
            wrote | relief.write(at, levels)
        })
    }

    fn write_silent(&mut self, relief: &mut Relief) -> bool {
        take(&mut self.silent).into_iter().fold(false, |wrote, at| wrote | relief.write(at, [f32::NEG_INFINITY; 3]))
    }
}

/// Parts the sound in its three ranges.
struct Split {
    bass: Filter,
    treble: Filter,
}

impl Split {
    fn new() -> Split {
        Split { bass: Filter::new(RANGES.0), treble: Filter::new(RANGES.1) }
    }

    /// The mean of both channels' samples squared, summed up, in each range.
    fn power(&mut self, left: &[f32], right: &[f32]) -> [f64; 3] {
        let mut sums = [[0.0f32; 2]; 3];
        for (left, right) in left.iter().zip(right) {
            let (bass, rest) = self.bass.pass([*left, *right]);
            let (voices, treble) = self.treble.pass(rest);
            for (sum, range) in sums.iter_mut().zip([bass, voices, treble]) {
                (0..2).for_each(|side| sum[side] += range[side] * range[side]);
            }
        }
        sums.map(|[left, right]| f64::from(left + right) / 2.0)
    }
}

/// Parts the sound in two at a frequency, 12 dB an octave, both channels at once: a state variable
/// filter (Andrew Simper's), which is exact down to the bass in single precision.
struct Filter {
    damping: f32,
    share: [f32; 3],
    held: [[f32; 2]; 2],
}

impl Filter {
    fn new(hertz: f64) -> Filter {
        let g = (PI * hertz / f64::from(SAMPLE_RATE)).tan();
        let first = 1.0 / (1.0 + g * (g + SQRT_2));
        Filter { damping: SQRT_2 as f32, share: [first, g * first, g * g * first].map(|share| share as f32), held: [[0.0; 2]; 2] }
    }

    /// What lies under the frequency, and what lies over it.
    #[inline(always)]
    fn pass(&mut self, sound: [f32; 2]) -> ([f32; 2], [f32; 2]) {
        let (mut under, mut over) = ([0.0; 2], [0.0; 2]);
        for side in 0..2 {
            // Too little to be heard or kept, and enough that no number here ever gets so small that a
            // processor takes a hundred times as long with it.
            let sound = sound[side] + 1e-15;
            let [one, two] = [self.held[0][side], self.held[1][side]];
            let rest = sound - two;
            let band = self.share[0] * one + self.share[1] * rest;
            let low = two + self.share[1] * one + self.share[2] * rest;
            self.held[0][side] = 2.0 * band - one;
            self.held[1][side] = 2.0 * low - two;
            (under[side], over[side]) = (low, sound - self.damping * band - low);
        }
        (under, over)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLOCK: usize = 1_470;
    /// A step of a song this long is a tenth of a second.
    const LENGTH: f64 = 64_000.0;

    /// What a player plays, moment by moment, at a volume.
    struct Desk<'a> {
        listener: Listener,
        relief: Relief,
        song: &'a dyn Fn(f64) -> f32,
        length: f64,
        volume: u8,
    }

    /// What a player's volume does to its sound, in this made-up one.
    fn turned(volume: u8) -> f32 {
        (f32::from(volume) / 100.0).powi(3)
    }

    impl Desk<'_> {
        fn new(song: &dyn Fn(f64) -> f32) -> Desk<'_> {
            Desk { listener: Listener::default(), relief: Relief::default(), song, length: LENGTH, volume: 100 }
        }

        /// Plays from one second to another.
        fn play(&mut self, from: f64, to: f64) -> bool {
            let rate = f64::from(SAMPLE_RATE);
            let mut wrote = false;
            for block in 0..((to - from) * rate / BLOCK as f64) as usize {
                let at = from + (block * BLOCK) as f64 / rate;
                let sound: Vec<f32> = (0..BLOCK).map(|sample| (self.song)(at + sample as f64 / rate) * turned(self.volume)).collect();
                let place = Place { end_ms: (at + BLOCK as f64 / rate) * 1000.0, length_ms: self.length, volume: self.volume };
                wrote |= self.listener.hear(&sound, &sound, place, &mut self.relief);
            }
            wrote
        }

        fn loud(&self, step: usize) -> f32 {
            self.relief.loudness(step).unwrap_or(f32::NAN)
        }
    }

    fn tone(hertz: f64, at: f64) -> f32 {
        (at * hertz * 2.0 * PI).sin() as f32
    }

    #[test]
    fn a_sample_that_is_no_number_leaves_it_hearing_the_rest() {
        for odd in [f32::NAN, f32::INFINITY] {
            let song = |at: f64| if (at * f64::from(SAMPLE_RATE)).round() == 88_200.0 { odd } else { 0.3 * tone(440.0, at) };
            let mut desk = Desk::new(&song);
            desk.play(0.0, 6.0);
            let (before, after) = (desk.loud(15), desk.loud(50));
            assert!((after - before).abs() < 0.5, "{before} dB before {odd} and {after} after it");
        }
    }

    #[test]
    fn bass_voices_and_treble_are_told_apart() {
        for (hertz, range) in [(55.0, 0), (800.0, 1), (9_000.0, 2)] {
            let song = |at: f64| 0.5 * tone(hertz, at);
            let mut desk = Desk::new(&song);
            assert!(desk.play(0.0, 5.0));
            let levels = desk.relief.steps[30].map(decibels);
            // A sine of a half is 9 dB under the loudest there is.
            assert!((levels[range] + 9.03).abs() < 0.6, "{hertz} Hz: {levels:?}");
            assert!((0..3).all(|other| other == range || levels[other] < levels[range] - 13.0), "{hertz} Hz: {levels:?}");
        }
    }

    #[test]
    fn what_is_heard_is_put_where_it_was_in_the_song() {
        let song = |at: f64| tone(500.0, at) * if (20.0..30.0).contains(&at) { 0.5 } else { 0.05 };
        let mut desk = Desk::new(&song);
        desk.play(10.0, 40.0);
        // Nothing before it, and the first half second is let by.
        assert!((0..104).all(|step| !desk.relief.knows(step)) && desk.relief.knows(106));
        assert!((106..199).all(|step| (desk.loud(step) + 29.0).abs() < 1.0), "{}", desk.loud(150));
        assert!((202..299).all(|step| (desk.loud(step) + 9.0).abs() < 1.0), "{}", desk.loud(250));
        // What was loud stays in the ear for half a second, and is gone after a second and a half.
        assert!((desk.loud(303) + 9.0).abs() < 1.0 && (-24.0..-14.0).contains(&desk.loud(310)), "{}", desk.loud(310));
        assert!((317..399).all(|step| (desk.loud(step) + 29.0).abs() < 1.0));
        assert!((401..STEPS).all(|step| !desk.relief.knows(step)));
        assert!(desk.relief.lacks(0, 5) && desk.relief.lacks(300, 5) && !desk.relief.lacks(630, 12));
        // A jump leaves a hole, and what comes after it is let by for a moment too.
        desk.listener.cut();
        desk.play(50.0, 64.0);
        assert!(!desk.relief.knows(450) && !desk.relief.knows(503) && desk.relief.knows(506) && desk.relief.knows(638));
        assert!(!desk.relief.lacks(505, 5) && desk.relief.lacks(390, 5));
    }

    #[test]
    fn what_is_known_stays_as_it_is() {
        let song = |at: f64| 0.2 * tone(500.0, at);
        let mut desk = Desk::new(&song);
        desk.play(0.0, 64.0);
        let known = desk.relief.clone();
        assert!(!known.lacks(0, bridged(LENGTH)), "the start of a song is short enough to be bridged");
        let other = |at: f64| 0.6 * tone(100.0, at);
        let mut again = Desk { relief: known.clone(), ..Desk::new(&other) };
        assert!(!again.play(10.0, 60.0));
        assert_eq!(again.relief, known);
    }

    #[test]
    fn a_player_that_is_not_heard_writes_nothing_down_and_a_quiet_part_of_a_song_does() {
        let silence = |_: f64| 0.0;
        let mut deaf = Desk::new(&silence);
        assert!(!deaf.play(0.0, 30.0));
        assert_eq!(deaf.relief, Relief::default());
        // Silence before the first note is known to be that once there is one.
        let song = |at: f64| if (5.0..10.0).contains(&at) { 0.5 * tone(500.0, at) } else { 0.0 };
        let mut desk = Desk::new(&song);
        assert!(!desk.play(0.0, 4.9));
        desk.play(4.9, 15.0);
        assert!((6..49).chain(106..149).all(|step| desk.relief.steps[step] == [SILENT; 3]), "{:?}", desk.relief.steps[106]);
        assert!(desk.relief.loudness(70).is_some());
        // And makes room for sound, should there be some after all.
        let louder = |at: f64| 0.5 * tone(500.0, at);
        let mut again = Desk { relief: desk.relief, ..Desk::new(&louder) };
        again.play(9.0, 15.0);
        assert!((again.loud(120) + 9.0).abs() < 1.0, "{}", again.loud(120));
    }

    #[test]
    fn turning_the_volume_is_not_the_song_getting_louder() {
        let song = |at: f64| 0.5 * tone(500.0, at);
        let mut desk = Desk::new(&song);
        desk.play(0.0, 10.0);
        // Down in a drag, on for a while, up again, and back to where it was.
        for volume in (40..100).rev().step_by(6) {
            desk.volume = volume;
            let at = 10.0 + f64::from(100 - volume) / 60.0;
            desk.play(at, at + 0.1);
        }
        desk.play(11.0, 25.0);
        desk.volume = 75;
        desk.play(25.0, 40.0);
        desk.volume = 100;
        desk.play(40.0, 64.0);
        let off = |step: usize| (desk.loud(step) + 9.0).abs();
        for (from, to, most) in [(10, 95, 0.5), (100, 595, 2.5)] {
            let worst = (from..to).filter(|step| desk.relief.knows(*step)).map(off).fold(0.0, f32::max);
            assert!(worst < most, "{worst} dB off between {from} and {to}");
        }
        assert!(!desk.relief.lacks(0, bridged(LENGTH)), "turning it left a hole");
        // Back where it was at first it is as exact as at first.
        assert!((420..590).all(|step| off(step) < 0.5), "{}", desk.loud(500));
    }

    #[test]
    fn a_song_heard_again_at_another_volume_goes_on_as_loud_as_it_was() {
        let song = |at: f64| tone(500.0, at) * if at < 30.0 { 0.5 } else { 0.1 };
        let mut desk = Desk::new(&song);
        desk.play(0.0, 20.0);
        let mut again = Desk { relief: desk.relief, volume: 45, ..Desk::new(&song) };
        again.play(10.0, 40.0);
        assert!((210..299).all(|step| (again.loud(step) + 9.0).abs() < 0.8), "{}", again.loud(250));
        assert!((314..395).all(|step| (again.loud(step) + 23.0).abs() < 0.8), "{}", again.loud(350));
    }

    #[test]
    fn the_song_before_says_how_quiet_a_beginning_is() {
        let loud = |at: f64| 0.5 * tone(500.0, at);
        let mut desk = Desk::new(&loud);
        desk.play(0.0, 64.0);
        let quiet = |at: f64| tone(500.0, at) * if at < 40.0 { 0.05 } else { 0.5 };
        let tall = |relief: &Relief, step: usize| relief.shape(5)[step][1];
        // Nothing to go by: what is heard first is the loudest so far.
        let mut alone = Desk::new(&quiet);
        alone.play(0.0, 10.0);
        assert!(tall(&alone.relief, 60) > 0.9);
        desk.listener.begin();
        let mut next = Desk { listener: desk.listener, ..Desk::new(&quiet) };
        next.play(0.0, 10.0);
        assert!(tall(&next.relief, 60) < 0.3, "{}", tall(&next.relief, 60));
        next.play(10.0, 64.0);
        assert!((0.2..0.4).contains(&tall(&next.relief, 60)) && tall(&next.relief, 500) > 0.95, "{}", tall(&next.relief, 60));
        // It says nothing about a song that is known as a whole: a quiet one is drawn as tall as any.
        let ballad = |at: f64| 0.04 * tone(500.0, at);
        next.listener.begin();
        let mut last = Desk { listener: next.listener, ..Desk::new(&ballad) };
        last.play(0.0, 64.0);
        assert!(tall(&last.relief, 300) > 0.95, "{}", tall(&last.relief, 300));
    }

    #[test]
    fn a_pause_leaves_no_hole_in_the_line_and_a_skipped_part_does() {
        let level = |step: usize| (!(200..204).contains(&step) && !(300..340).contains(&step)).then_some([-12.0, -14.0, -30.0]);
        let shape = Relief::of(level).shape(5);
        assert!((198..206).all(|step| shape[step][3] == 1.0 && (shape[step][0] - 1.0).abs() < 0.05), "{:?}", shape[201]);
        assert!((300..340).all(|step| shape[step][3] == 0.0));
        // It fades out there as tall as it is, and doesn't slope away.
        assert_eq!([294, 295, 297, 299].map(|step| shape[step][3]), [1.0, 1.0, 0.6, 0.2]);
        assert_eq!([340, 342, 344, 345].map(|step| shape[step][3]), [0.2, 0.6, 1.0, 1.0]);
        assert!(shape[300][0] > 0.95 && shape[339][0] > 0.95 && shape[320][0] == 0.0);
        // Neither the start nor the end of a song has to be heard to the last step.
        let shape = Relief::of(|step| (4..636).contains(&step).then_some([-12.0, -14.0, -30.0])).shape(5);
        assert!(shape.iter().all(|step| step[1] > 0.95) && (4..636).all(|step| shape[step][3] == 1.0));
        assert_eq!([0, 639].map(|step| shape[step][3]), [0.2; 2]);
    }

    #[test]
    fn each_range_stands_against_its_own_loudest_unless_there_is_none_of_it() {
        // A loud half and a quiet half, with the treble far under the rest as it always is.
        let song = Relief::of(|step| Some(if step < 320 { [-26.0, -27.0, -45.0] } else { [-14.0, -15.0, -33.0] }));
        let shape = song.shape(5);
        for range in 0..3 {
            assert!((shape[500][range] - 1.0).abs() < 0.03 && (shape[100][range] - 0.42).abs() < 0.03, "{range}: {:?}", shape[100]);
        }
        // The rumble under a voice is no bass.
        let voice = Relief::of(|_| Some([-50.0, -20.0, -46.0])).shape(5);
        assert!(voice[300][0] < 0.2 && voice[300][1] > 0.95 && voice[300][2] > 0.4, "{:?}", voice[300]);
        // Never more than a little over the top, however loud one moment is.
        let bang = Relief::of(|step| Some([if step == 300 { -1.0 } else { -20.0 }; 3])).shape(5);
        assert!(bang.iter().flatten().all(|tall| (0.0..=1.18).contains(tall)));
        assert!(Relief::default().shape(5).iter().flatten().all(|tall| *tall == 0.0));
    }

    #[test]
    fn a_song_shows_its_parts_whether_they_are_nearly_as_loud_as_each_other_or_far_from_it() {
        // Two verses and two choruses, so many decibels apart, of which this much was heard.
        let verse = |apart: f32, heard: usize| {
            let level = |step: usize| [-12.0, -14.0, -30.0].map(|level| level - if step % 320 < 160 { apart } else { 0.0 });
            Relief::of(|step| (step < heard).then(|| level(step))).shape(5)[80]
        };
        for apart in [3.5, 6.0, 12.0] {
            assert!(verse(apart, STEPS)[..3].iter().all(|tall| (tall - 0.42).abs() < 0.02), "{apart} dB: {:?}", verse(apart, STEPS));
        }
        // One that is as loud from its beginning to its end isn't drawn as if it weren't, nor one that starts
        // out of nothing as if it did not.
        assert!(verse(1.0, STEPS)[0] > 0.7 && verse(30.0, STEPS)[0] < 0.2, "{:?} and {:?}", verse(1.0, STEPS), verse(30.0, STEPS));
        // While one is heard for the first time its chorus makes less of the verse before it, and not at once.
        let sinks: Vec<f32> = (160..200).map(|heard| verse(6.0, heard)[0]).collect();
        assert!(sinks[0] == 1.0 && sinks[39] < 0.43 && sinks.windows(2).all(|two| (0.0..0.13).contains(&(two[0] - two[1]))), "{sinks:?}");
    }

    #[test]
    fn a_steady_beat_is_no_row_of_beads() {
        // A kick 124 times a minute, and a step is three quarters of the time between two of them.
        let beat = 60.0 / 124.0;
        let song = |at: f64| tone(55.0, at) * (-(at % beat) / 0.09).exp() as f32 + 0.02 * tone(900.0, at);
        let mut desk = Desk { length: 240_000.0, ..Desk::new(&song) };
        desk.play(0.0, 240.0);
        let shape = desk.relief.shape(bridged(desk.length));
        let spread = |tall: &mut dyn Iterator<Item = f32>| tall.fold([f32::MAX, 0.0], |[least, most], tall| [least.min(tall), most.max(tall)]);
        // As loud as each step is by itself, half of them are much louder than the other half.
        let step = desk.length / 1_000.0 / STEPS as f64;
        let alone = |at: usize| (0..200).map(|part| song((at as f64 + f64::from(part) / 200.0) * step).powi(2)).sum::<f32>().sqrt();
        let [least, most] = spread(&mut (20..620).map(alone));
        assert!(least < most * 0.5, "{least} to {most}");
        let [least, most] = spread(&mut shape[20..620].iter().map(|step| step[0]));
        assert!(least > most * 0.8, "{least} to {most}");
    }

    #[test]
    fn it_is_the_same_after_it_was_kept() {
        let song = |at: f64| 0.3 * tone(300.0, at);
        let mut desk = Desk::new(&song);
        desk.play(3.0, 20.0);
        let bytes = desk.relief.to_bytes();
        assert_eq!(bytes.len(), 4 + 3 * STEPS);
        assert_eq!(Relief::from_bytes(&bytes).as_ref(), Some(&desk.relief));
        // Neither part of one nor another program's file is.
        assert!(Relief::from_bytes(&bytes[..bytes.len() - 1]).is_none() && Relief::from_bytes(&[]).is_none());
        assert!(Relief::from_bytes(&[&bytes[..], &[0]].concat()).is_none());
        assert!(Relief::from_bytes(&[&[9], &bytes[1..]].concat()).is_none());
        let mut torn = bytes.clone();
        torn[4 + 3 * 100] = 0;
        assert!(Relief::from_bytes(&torn).is_none());
    }

    /// What it costs the sound's thread to listen: run with `--release --ignored --nocapture`.
    #[test]
    #[ignore = "a measurement"]
    fn listening_costs() {
        let mut noise = 1u32;
        let sound: Vec<f32> = (0..BLOCK * 30).map(|_| {
            noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (noise >> 16) as f32 / 65_536.0 - 0.5
        }).collect();
        let (mut listener, mut relief) = (Listener::default(), Relief::default());
        let began = std::time::Instant::now();
        const SECONDS: usize = 200;
        for second in 0..SECONDS {
            for (block, sound) in sound.as_chunks::<BLOCK>().0.iter().enumerate() {
                let end_ms = (second * 1000) as f64 + (block + 1) as f64 * 1000.0 / 30.0;
                listener.hear(sound, sound, Place { end_ms, length_ms: 200_000.0, volume: 50 }, &mut relief);
            }
        }
        let each = began.elapsed().as_secs_f64() / SECONDS as f64;
        let began = std::time::Instant::now();
        let tall: f32 = (0..200).map(|_| relief.shape(5)[300][0]).sum();
        println!("a second of sound: {:.0} us, {:.3} % of a core; its shape: {:.0} us ({tall})", each * 1e6, each * 100.0, began.elapsed().as_secs_f64() * 5e3);
    }
}
