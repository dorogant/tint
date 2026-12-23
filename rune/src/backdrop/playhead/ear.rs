//! What sounds now, as the playhead's line shows it: how loud every band is, how hard the last kick was,
//! which tones the string swings in. The analyzer says thirty times a second what it heard, and in between
//! this is on its way there. A song that plays where nobody hears it, on a phone or a speaker, has a slow
//! swell of its own, as the visualizer gives it one.

use crate::backdrop::SpectrumFrame;
use std::array::from_fn;
use tint_song::{BANDS, Partials};

/// How near a value has to be to where it is going to be there.
pub(super) const THERE: f32 = 0.002;
/// How long without a frame counts as hearing nothing.
const HUSH: f32 = 0.5;
/// How many rays the prism has (`RAYS` in prism.wgsl), and what 1 in a ray's colour stands for there.
const RAYS: usize = 18;
const RAY: f32 = 2.6;

/// The rows of the levels' texture that one line has, and how wide each is.
pub(super) const ROWS: usize = 2;
pub(super) type Rows = [[[u8; 4]; BANDS]; ROWS];

/// One of the tones the string swings in: half a wave of it, how far it swings, and how far back from the
/// caret that reaches, in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Tone {
    pub half: f32,
    pub swing: f32,
    pub reach: f32,
}

/// Half a wave of a tone, in points: a higher one has more of them on the same string.
fn half(hertz: f32) -> f32 {
    118.0 * (110.0 / hertz).powf(0.62)
}

/// As a line shows it at one moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Sound {
    /// By band, bass first, 0 to 1.
    pub levels: [f32; BANDS],
    /// How loud the song is and how hard the last kick was, 0 to 1.
    pub loud: f32,
    pub kick: f32,
    /// Seconds that what flows has flowed for. It goes faster when the song is louder, and stops with it.
    pub flow: f64,
    /// 0 at rest to 1 while a song plays.
    pub awake: f32,
    /// The bass, and three over it.
    pub tones: [Tone; 4],
}

impl Sound {
    pub const REST: Sound = Sound {
        levels: [0.0; BANDS],
        loud: 0.0,
        kick: 0.0,
        flow: 0.0,
        awake: 0.0,
        tones: [
            Tone { half: 110.0, swing: 0.0, reach: 300.0 },
            Tone { half: 70.0, swing: 0.0, reach: 190.0 },
            Tone { half: 46.0, swing: 0.0, reach: 130.0 },
            Tone { half: 26.0, swing: 0.0, reach: 80.0 },
        ],
    };

    /// A moment of a song that was made up, for the samples in Settings while nothing plays: a kick, a chord
    /// and somebody who sings.
    const POSED: Sound = Sound {
        levels: [
            0.34, 0.46, 0.60, 0.72, 0.78, 0.74, 0.83, 0.88, 0.70, 0.44, 0.27, 0.22, 0.38, 0.55, 0.47, 0.30, //
            0.24, 0.33, 0.52, 0.61, 0.46, 0.31, 0.42, 0.66, 0.80, 0.68, 0.45, 0.34, 0.47, 0.60, 0.51, 0.36, //
            0.28, 0.35, 0.44, 0.37, 0.27, 0.22, 0.26, 0.33, 0.41, 0.50, 0.55, 0.52, 0.44, 0.35, 0.26, 0.18,
        ],
        loud: 0.70,
        kick: 0.36,
        flow: 7.3,
        awake: 1.0,
        tones: [
            Tone { half: 104.0, swing: 7.6, reach: 300.0 },
            Tone { half: 63.0, swing: 4.0, reach: 190.0 },
            Tone { half: 37.0, swing: 4.4, reach: 130.0 },
            Tone { half: 23.0, swing: 2.0, reach: 80.0 },
        ],
    };

    /// `share` of the way from this to `other`, for all but the clock and how far it is awake.
    fn toward(&self, other: &Sound, share: f32) -> Sound {
        let mix = |from: f32, to: f32| from + (to - from) * share;
        Sound {
            levels: from_fn(|band| mix(self.levels[band], other.levels[band])),
            loud: mix(self.loud, other.loud),
            kick: mix(self.kick, other.kick),
            // Half a wave on its way from one to another would drag every knot of the string along. It is
            // the one that swings further.
            tones: from_fn(|tone| {
                let (from, to) = (self.tones[tone], other.tones[tone]);
                let nearer = if share < 0.5 { from } else { to };
                Tone { swing: mix(from.swing, to.swing), ..nearer }
            }),
            ..*self
        }
    }

    /// How loud it is at a share of the way from bass to treble.
    pub fn level(&self, along: f32) -> f32 {
        let at = along.clamp(0.0, 1.0) * (BANDS - 1) as f32;
        let first = (at as usize).min(BANDS - 2);
        self.levels[first] + (self.levels[first + 1] - self.levels[first]) * (at - first as f32)
    }

    /// As the shaders read it: each band as loud as it is, and as it is with a little of its neighbours, and
    /// the prism's rays under them.
    pub fn rows(&self) -> Rows {
        let byte = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
        let bands = from_fn(|band| {
            let along = |more: f32| (band as f32 / (BANDS - 1) as f32) + more;
            let soft = 0.5 * self.levels[band] + 0.25 * (self.level(along(-0.03)) + self.level(along(0.03)));
            [byte(self.levels[band]), byte(soft), 0, 255]
        });
        let rays = from_fn(|ray| {
            if ray >= RAYS {
                return [0; 4];
            }
            let along = (ray as f32 + 0.5) / RAYS as f32;
            // A prism that nothing comes through is hardly lit.
            let loud = 0.10 + (self.level(along).powf(1.35) - 0.10) * self.awake;
            let [r, g, b] = spectrum(along).map(|channel| byte(channel * (0.05 + 2.5 * loud) / RAY));
            [r, g, b, byte(loud)]
        });
        [bands, rays]
    }
}

/// Red at 0, over gold and green, to violet at 1: as in prism.wgsl.
fn spectrum(along: f32) -> [f32; 3] {
    const COLORS: [[f32; 3]; 6] =
        [[0.90, 0.10, 0.26], [1.0, 0.45, 0.20], [0.98, 0.84, 0.50], [0.30, 0.93, 0.74], [0.20, 0.56, 1.0], [0.56, 0.30, 1.0]];
    let at = along.clamp(0.0, 1.0) * 5.0;
    let first = (at as usize).min(4);
    from_fn(|channel| COLORS[first][channel] + (COLORS[first + 1][channel] - COLORS[first][channel]) * (at - first as f32))
}

/// Where each of the string's three upper tones is listened for, in Hz, and how far it swings at its loudest.
const VOICES: [(f32, f32, f32); 3] = [(Partials::LOWEST, 420.0, 6.4), (420.0, 1100.0, 5.8), (1100.0, 2800.0, 3.2)];
/// A swing nobody sees, in points. A tone only gives way to another when it has come down to this: the knots
/// of the string would jump otherwise.
const STILL: f32 = 0.6;
/// How far from the last a tone may be and still be the same, sung with a tremble: a little over a semitone.
const SAME: f32 = 1.07;
/// How far one swings depends on the loudest there was of late where it is listened for, and on the loudest anywhere,
/// which counts for so much of that. A melody would hardly be seen beside a loud bass note otherwise.
const ANYWHERE: f32 = 0.35;
/// That loudest is no less than this, or the string would swing for what nobody hears.
const FAINT: f32 = 0.04;
/// By how much of itself it goes down in a second.
const FORGETS: f32 = 0.3;

/// What is heard, on its way into what is shown.
pub(super) struct Ear {
    pub now: Sound,
    /// What the last frame said. Its kick and its clock aren't used.
    said: Sound,
    /// The tones that are followed, in Hz, and how loud the loudest was of late where each is listened for.
    followed: [f32; 3],
    loudest: [f32; 3],
    /// Seconds since anything was heard.
    silence: f32,
}

impl Default for Ear {
    fn default() -> Ear {
        Ear { now: Sound::REST, said: Sound::REST, followed: [0.0; 3], loudest: [FAINT; 3], silence: 0.0 }
    }
}

impl Ear {
    /// Goes on by `step` seconds. `first`: there was no line in the last frame, and what a page opens with is
    /// there at once. True while it may move.
    pub fn step(&mut self, heard: &[SpectrumFrame], step: f32, alive: bool, still: bool, first: bool) -> bool {
        let awake = f32::from(u8::from(alive && !still));
        if first || still {
            // Until something is heard, or has not been for a while, it waits as if nothing sounded.
            (self.now, self.said) = (Sound { flow: self.now.flow, awake, ..Sound::REST }, Sound::REST);
            self.silence = 0.0;
        }
        if still {
            return false;
        }
        let ease = |rate: f32| 1.0 - (-step * rate).exp();
        self.now.kick *= 1.0 - ease(9.0);
        self.silence += step;
        self.loudest = self.loudest.map(|loudest| (loudest * (-FORGETS * step).exp()).max(FAINT));
        for frame in heard {
            self.hear(frame);
        }
        let hears = self.silence < HUSH;
        let goal = match (alive, hears) {
            (false, _) => Sound::REST,
            (true, true) => self.said,
            (true, false) => swell(self.now.flow as f32),
        };
        // A band jumps up with a beat and sinks at leisure, or its bar would only flicker.
        let [rise, fall] = if hears { [30.0, 9.0] } else { [6.0; 2] }.map(ease);
        for (level, goal) in self.now.levels.iter_mut().zip(goal.levels) {
            *level += (goal - *level) * if goal > *level { rise } else { fall };
        }
        self.now.loud += (goal.loud - self.now.loud) * ease(if goal.loud > self.now.loud { 14.0 } else { 5.0 });
        for (number, (tone, goal)) in self.now.tones.iter_mut().zip(goal.tones).enumerate() {
            if alive && hears {
                // The bass slides from note to note, for it is heard all the time.
                tone.half = if number == 0 { tone.half + (goal.half - tone.half) * ease(4.0 * goal.swing.min(5.0) / 5.0) } else { goal.half };
            }
            tone.swing += (goal.swing - tone.swing) * ease(if goal.swing > tone.swing { 26.0 } else { 6.0 });
        }
        self.now.awake += (awake - self.now.awake) * ease(5.0);
        self.now.flow += f64::from(step * self.now.awake * (0.5 + 1.2 * self.now.loud));
        if !alive && self.now.awake < THERE {
            // To the exact value, so that a line at rest is the same every time it is looked at.
            self.now = Sound { flow: self.now.flow, ..Sound::REST };
        }
        alive || self.now.awake > 0.0
    }

    fn hear(&mut self, frame: &SpectrumFrame) {
        let layers = &frame.layers;
        let kick = layers.kick.clamp(0.0, 1.0);
        self.now.kick = self.now.kick.max(kick);
        self.silence = 0.0;
        self.said.levels = frame.levels;
        self.said.loud = (0.6 * layers.bass + 0.4 * layers.mid).clamp(0.0, 1.0);
        let bass = &mut self.said.tones[0];
        // An octave up, where two or three halves of a wave fit between the caret and where they are gone.
        bass.half = half(2.0 * lowest(&frame.bands));
        bass.swing = 9.5 * layers.bass.clamp(0.0, 1.0) * (0.75 + 0.35 * self.now.kick);
        let tones: Vec<(f32, f32)> = (0..Partials::COUNT).map(|at| (frame.partials.frequency[at], frame.partials.amplitude[at])).collect();
        for (number, (low, high, most)) in VOICES.into_iter().enumerate() {
            let there = || tones.iter().filter(move |(hertz, loud)| (low..high).contains(hertz) && *loud > 0.0);
            let loud = there().copied().reduce(|a, b| if b.1 > a.1 { b } else { a });
            self.loudest[number] = loud.map_or(0.0, |(_, loud)| loud).max(self.loudest[number]);
            let loudest = self.loudest.iter().fold(self.loudest[number], |own, other| own.max(ANYWHERE * other));
            let last = self.followed[number];
            let same = there().find(|(hertz, _)| (hertz / last).max(last / hertz) < SAME).copied();
            let (tone, shown) = (&mut self.said.tones[number + 1], self.now.tones[number + 1].swing);
            tone.swing = 0.0;
            let taken = match (same, loud) {
                // It goes on, unless there is a much louder one, which waits for its end.
                (Some(same), Some(loud)) if loud.1 < 1.8 * same.1 => Some((last + (same.0 - last) * 0.5, same.1)),
                (_, Some(loud)) if shown < STILL || last <= 0.0 => Some(loud),
                _ => None,
            };
            if let Some((hertz, loud)) = taken {
                self.followed[number] = hertz;
                (tone.half, tone.swing) = (half(hertz), most * (loud / loudest).min(1.0).sqrt());
            }
        }
    }

    /// The same as a sample in Settings shows it: what sounds, or while nothing does a moment that was made up.
    pub fn posed(&self) -> Sound {
        let posed = Sound::POSED.toward(&self.now, self.now.awake);
        Sound { flow: Sound::POSED.flow + self.now.flow, ..posed }
    }
}

/// The note the bass is on: the middle of its bands, by what each holds.
fn lowest(bands: &[f32; BANDS]) -> f32 {
    // They are decibels, 65 of them from 0 to 1, and the loudest is to count for nearly all.
    let (mut held, mut all) = (0.0, 0.0);
    for (band, loud) in bands.iter().enumerate().take(tint_song::MusicLayers::BASS_BANDS.end) {
        let power = 10f32.powf(loud * 6.5);
        (held, all) = (held + power * band as f32, all + power);
    }
    // The bands go from 40 Hz to four hundred times that.
    40.0 * 400f32.powf((held / all + 0.5) / BANDS as f32)
}

/// A song nobody hears: a slow swell along all of it.
fn swell(flow: f32) -> Sound {
    let mut sound = Sound::REST;
    for (band, level) in sound.levels.iter_mut().enumerate() {
        let along = band as f32 / (BANDS - 1) as f32;
        *level = 0.30 + (flow - along * 5.0).sin() * 0.16 + (flow * 1.9 + along * 11.0).sin() * 0.07;
    }
    sound.loud = 0.34 + 0.10 * (flow * 0.7).sin();
    for (number, (tone, swing)) in sound.tones.iter_mut().zip([4.4, 2.6, 2.0, 0.9]).enumerate() {
        tone.swing = swing * (0.7 + 0.3 * (flow * (0.8 + 0.3 * number as f32)).sin());
    }
    sound
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(change: impl FnOnce(&mut SpectrumFrame)) -> SpectrumFrame {
        let mut frame = SpectrumFrame::QUIET;
        (frame.layers.bass, frame.layers.mid, frame.levels) = (0.6, 0.5, [0.5; BANDS]);
        change(&mut frame);
        frame
    }

    /// `seconds` of the same sound, which comes thirty times in each and is drawn twice as often.
    fn listen(ear: &mut Ear, frame: &SpectrumFrame, seconds: f32) {
        for picture in 0..(seconds * 60.0) as usize {
            let heard = if picture % 2 == 0 { std::slice::from_ref(frame) } else { &[] };
            ear.step(heard, 1.0 / 60.0, true, false, false);
        }
    }

    #[test]
    fn it_follows_what_is_heard_and_comes_to_rest() {
        let mut ear = Ear::default();
        assert!(ear.step(&[], 0.016, true, false, true), "a song plays");
        assert_eq!((ear.now.awake, ear.now.levels), (1.0, [0.0; BANDS]), "nothing was heard yet");
        listen(&mut ear, &frame(|frame| frame.layers.kick = 0.9), 0.5);
        assert!((ear.now.levels[20] - 0.5).abs() < 0.01 && (ear.now.loud - 0.56).abs() < 0.02 && ear.now.kick > 0.7, "{:?}", ear.now);
        // Paused it goes down to nothing, and there it stands.
        let rests = (0..600).take_while(|_| ear.step(&[], 1.0 / 60.0, false, false, false)).count();
        assert!((40..150).contains(&rests), "it took {rests} pictures");
        assert_eq!(ear.now, Sound { flow: ear.now.flow, ..Sound::REST });
        // With motion off nothing moves, whatever plays.
        assert!(!ear.step(&[frame(|_| ())], 0.016, true, true, false));
        assert_eq!(ear.now, Sound { flow: ear.now.flow, ..Sound::REST });
    }

    #[test]
    fn a_song_nobody_hears_swells_by_itself() {
        let mut ear = Ear::default();
        ear.step(&[], 0.016, true, false, true);
        for _ in 0..240 {
            ear.step(&[], 1.0 / 60.0, true, false, false);
        }
        let before = ear.now;
        assert!(before.levels.iter().all(|level| (0.03..0.6).contains(level)) && before.tones[0].swing > 1.0, "{before:?}");
        (0..30).for_each(|_| _ = ear.step(&[], 1.0 / 60.0, true, false, false));
        let moved = before.levels.iter().zip(ear.now.levels).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        assert!((0.02..0.3).contains(&moved), "{moved} in half a second");
    }

    #[test]
    fn the_string_swings_in_a_tone_as_long_as_that_sounds() {
        let note = |hertz: f32, loud: f32| frame(|frame| (frame.partials.frequency[0], frame.partials.amplitude[0]) = (hertz, loud));
        let mut ear = Ear::default();
        ear.step(&[], 0.016, true, false, true);
        listen(&mut ear, &note(220.0, 0.2), 0.6);
        let low = ear.now.tones[1];
        assert!((low.half - half(220.0)).abs() < 0.5 && low.swing > 4.5, "{low:?}");
        assert!(ear.now.tones[2].swing < 0.1 && ear.now.tones[3].swing < 0.1);
        // The next note begins when the last has died away: until then its knots stay where they are.
        let next = note(330.0, 0.2);
        let (mut knots, mut least) = (Vec::new(), f32::MAX);
        for picture in 0..60 {
            ear.step(if picture % 2 == 0 { std::slice::from_ref(&next) } else { &[] }, 1.0 / 60.0, true, false, false);
            let tone = ear.now.tones[1];
            if knots.last().is_none_or(|last: &f32| (last - tone.half).abs() > 0.5) {
                knots.push(tone.half);
                least = least.min(tone.swing);
            }
        }
        assert_eq!(knots.len(), 2, "{knots:?}");
        assert!((knots[1] - half(330.0)).abs() < 0.5 && ear.now.tones[1].swing > 4.0);
        // One that is much louder than the rest swings furthest, and one that is ten times fainter half as far.
        listen(&mut ear, &frame(|frame| {
            (frame.partials.frequency[0], frame.partials.amplitude[0]) = (220.0, 0.3);
            (frame.partials.frequency[1], frame.partials.amplitude[1]) = (880.0, 0.03);
        }), 1.5);
        assert!(ear.now.tones[1].swing > 6.0 && (2.5..3.5).contains(&ear.now.tones[2].swing), "{:?}", ear.now.tones);
    }

    #[test]
    fn a_low_bass_has_the_longer_waves() {
        let bass = |band: usize| lowest(&from_fn(|at| if at == band { 0.8 } else { 0.4 }));
        assert!((40.0..60.0).contains(&bass(1)) && (110.0..150.0).contains(&bass(9)), "{} and {}", bass(1), bass(9));
        assert!(half(2.0 * bass(1)) > 1.4 * half(2.0 * bass(9)));
    }

    #[test]
    fn a_sample_shows_a_moment_until_a_song_plays_and_that_song_then() {
        let mut ear = Ear::default();
        ear.step(&[], 0.016, false, false, true);
        assert_eq!(ear.posed(), Sound::POSED);
        ear.step(&[], 0.016, true, false, true);
        listen(&mut ear, &frame(|_| ()), 1.0);
        let shown = ear.posed();
        assert!(shown.awake == 1.0 && (shown.levels[8] - 0.5).abs() < 0.01 && shown.flow > Sound::POSED.flow);
    }

    #[test]
    fn a_ray_is_as_bright_as_its_part_of_the_sound_is_loud() {
        let mut sound = Sound { awake: 1.0, ..Sound::REST };
        sound.levels[..8].fill(1.0);
        let [bands, rays] = sound.rows();
        assert_eq!((bands[0][0], bands[30][0]), (255, 0));
        assert!((1..255).contains(&bands[8][1]), "its neighbours reach over the edge: {:?}", bands[8]);
        let bright = |ray: usize| rays[ray][..3].iter().map(|channel| u32::from(*channel)).sum::<u32>();
        assert!(bright(0) > 20 * bright(12) && rays[0][0] > rays[0][2] && rays[RAYS] == [0; 4], "{rays:?}");
    }
}
