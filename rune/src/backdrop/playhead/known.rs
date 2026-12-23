//! How loud the song was from its beginning to its end, as the lines that show it have it (`Ridge` and
//! `Sand`): on its way from one song's shape to the next one's.

use super::{Song, chance};
use super::ear::THERE;
use crate::backdrop::gpu;
use crate::relief::Look;
use rune_gpu as g;
use tint_song::relief::{CEILING, STEPS};

/// For each step how tall the bass, the voices and the treble stand, and how much of it there is.
pub(super) type Steps = Box<[[f32; 4]; STEPS]>;

/// The rows of the song's texture: how loud the playing song was, and one that was made up, and how high the sand
/// lies on the one and on the other (sand.wgsl counts on that).
pub(super) const ROWS: u32 = 4;
pub(super) const OWN: u32 = 0;
pub(super) const SAMPLE: u32 = 1;
pub(super) const HEAP: u32 = 2;

pub(super) struct Known {
    /// How tall each step stands in the picture, and how tall it is going to.
    shown: Steps,
    pub goal: Steps,
    /// Which relief `goal` is of, and whether it is since anyone asked.
    seen: Option<Look>,
    new: bool,
    /// The texture has it. It may hold what was known before another design was looked at for a while.
    there: bool,
}

impl Default for Known {
    fn default() -> Known {
        let flat = || Box::new([[0.0; 4]; STEPS]);
        Known { shown: flat(), goal: flat(), seen: None, new: false, there: false }
    }
}

impl Known {
    /// Goes on by `ease` toward what is known of the song that is on. True if it isn't there yet.
    pub fn stand(&mut self, queue: &g::Queue, texture: &g::Texture, song: &Song<'_>, ease: f32) -> bool {
        if let Some((look, relief)) = song.relief.look(self.seen, song.uri, song.length_ms) {
            (self.seen, self.new) = (Some(look), true);
            self.goal = relief.shape(look.bridged);
        }
        let (mut moving, mut changed) = (false, !std::mem::replace(&mut self.there, true));
        for (shown, goal) in self.shown.as_flattened_mut().iter_mut().zip(self.goal.as_flattened()) {
            let left = goal - *shown;
            if left == 0.0 {
                continue;
            }
            let there = ease >= 1.0 || left.abs() < THERE;
            *shown = if there { *goal } else { *shown + left * ease };
            (moving, changed) = (moving || !there, true);
        }
        if changed {
            write(queue, texture, OWN, &self.shown);
        }
        moving
    }

    /// Whether there is another shape since this was last asked.
    pub fn is_new(&mut self) -> bool {
        std::mem::take(&mut self.new)
    }

    /// How many steps without a sound are no hole in this song.
    pub fn bridged(&self) -> usize {
        self.seen.map_or(0, |seen| seen.bridged)
    }
}

/// Puts these into a row of the texture.
pub(super) fn write(queue: &g::Queue, texture: &g::Texture, row: u32, steps: &Steps) {
    let bytes = |step: &[f32; 4]| {
        let [bass, voices, treble, known] = *step;
        [bass / CEILING, voices / CEILING, treble / CEILING, known].map(|value| (value * 255.0).round() as u8)
    };
    let pixels: Vec<u8> = steps.iter().flat_map(bytes).collect();
    gpu::write_from(queue, texture, row, [STEPS as u32, 1], &pixels);
}

/// The stretch that is known up to a caret `at` so many steps, without a hole in it: where it begins and
/// where it ends, and how much of the line there is between its end and the caret. That is all of it for
/// a step that isn't over, and for as long after a pause as nothing is written down (`bridged`), and none
/// where the song goes on and nobody hears it.
pub(super) fn run(goal: &Steps, at: f32, bridged: usize) -> [f32; 3] {
    let known = |step: &usize| goal[*step][3] > 0.0;
    let now = (at.max(0.0) as usize).min(STEPS - 1);
    let Some(last) = (now.saturating_sub(bridged + 3)..=now).rev().find(known) else { return [1e6, 1e6, 0.0] };
    let from = (0..last).rev().find(|step| !known(step)).map_or(0, |hole| hole + 1);
    let end = last as f32 + 1.0;
    [from as f32, end, ((bridged as f32 + 3.0 - (at - end)) / 2.0).clamp(0.0, 1.0)]
}

/// The step at which the song that was made up goes from a verse to its chorus.
pub(super) const CHORUS: f32 = 160.0;

/// A song for the samples in Settings, all of it known: a verse, a chorus and what comes after, four minutes in all.
pub(super) fn made_up() -> Steps {
    let dice = |number: usize| chance(number as u32);
    // Rises and falls by itself, as somebody who sings does.
    let slow = |at: f32| {
        let (first, f) = (at as usize, at.fract());
        dice(first) + (dice(first + 1) - dice(first)) * f * f * (3.0 - 2.0 * f)
    };
    let mut steps = Box::new([[0.0; 4]; STEPS]);
    for (step, tall) in steps.iter_mut().enumerate() {
        let since = step as f32 - CHORUS;
        let (loud, drums, voice) = match since {
            ..0.0 => (0.62, 0.62, 0.9),
            ..74.0 => (1.0, 1.0, 1.0),
            _ => (0.44, 0.3, 0.2),
        };
        // Two thirds of a beat to a step.
        let beat = step * 2 / 3;
        let (bar, last) = (beat / 4, beat % 16 == 15);
        let hit = (0.80 + 0.20 * dice(beat + 5)) * if last { 0.74 } else { 1.0 };
        let sung = 0.62 + 0.38 * slow(step as f32 * 0.35);
        *tall = [
            loud * (0.30 + 0.62 * drums + 0.12 * dice(bar + 900)) * hit,
            loud * (0.36 + 0.60 * voice * sung) * (0.84 + 0.16 * slow(step as f32 * 0.2 + 40.0)),
            loud * (0.24 + 0.72 * drums * (0.70 + 0.30 * dice(step + 300))) * hit,
            1.0,
        ];
    }
    steps
}

#[cfg(test)]
mod tests {
    use super::*;
    use tint_song::relief::Relief;

    #[test]
    fn a_stretch_is_known_up_to_the_caret() {
        let loud = |step: usize| (step < 160 || (320..480).contains(&step)).then_some([-12.0, -14.0, -30.0]);
        let goal = Relief::of(loud).shape(5);
        assert_eq!(run(&goal, 100.4, 5), [0.0, 101.0, 1.0]);
        // Past its end by a step that isn't over or a pause, by more, and by far too much.
        assert_eq!(run(&goal, 163.0, 5), [0.0, 160.0, 1.0]);
        assert!((0.3..0.7).contains(&run(&goal, 167.0, 5)[2]));
        assert_eq!(run(&goal, 200.0, 5)[2], 0.0);
        assert_eq!(run(&goal, 400.0, 5), [320.0, 401.0, 1.0]);
        assert_eq!(run(&goal, -1e6, 5)[0], 0.0);
    }

    #[test]
    fn the_song_that_was_made_up_is_louder_in_its_chorus_and_the_same_every_time() {
        let steps = made_up();
        assert_eq!(steps, made_up());
        assert!(steps.as_flattened().iter().all(|value| (0.0..=CEILING).contains(value)));
        let at = CHORUS as usize;
        for range in 0..3 {
            let mean = |part: std::ops::Range<usize>| steps[part.clone()].iter().map(|step| step[range]).sum::<f32>() / part.len() as f32;
            assert!(mean(at..at + 74) > 1.4 * mean(at - 100..at) && mean(at - 100..at) > 1.2 * mean(at + 80..at + 160), "range {range}");
        }
    }
}
