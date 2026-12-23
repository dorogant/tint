//! The sand that the song pours: how high it lies along the line, and the few grains of it that are in the air.
//! What lies still is drawn by a shader from how high it is (sand.wgsl). A line is thirty thousand grains long,
//! and only those that move are worth counting one by one.

use super::chance;
use super::ear::Sound;
use super::known::Steps;
use crate::backdrop::gpu::{self, Strewn};
use rune_gpu as g;
use tint_song::relief::STEPS;

/// What 65535 in the texture stands for, in points (sand.wgsl's own).
const HIGHEST: f32 = 32.0;
/// How high it lies where the song is as loud as it gets, over the point or so that is everywhere, and how
/// steep it can lie.
const HIGH: f32 = 25.0;
const STEEP: f32 = 0.8;
/// How fast it falls, in points a second a second.
const FALL: f32 = 300.0;
/// How far back from the caret it was poured so lately that it still hops.
const FRESH: f32 = 70.0;
/// How many grains there are in the air at the most.
const MOST: usize = 900;

struct Grain {
    /// Along the line and over it, and how fast it goes both ways, in points.
    at: [f32; 2],
    way: [f32; 2],
    /// How much light it gets and what it is like, 0 to 1.
    light: f32,
    like: f32,
}

/// Where the line is in the song: the step it begins with, how many there are in a point, and the step the
/// caret is at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Course {
    pub first: f32,
    pub steps: f32,
    pub at: f32,
}

impl Course {
    /// The step at a place so many points along.
    fn step(self, x: f32) -> f32 {
        self.first + x * self.steps
    }

    fn caret(self) -> f32 {
        (self.at - self.first) / self.steps
    }
}

pub(super) struct Heap {
    /// How high it is to lie at each step once the song has been there, and how high it lies.
    high: Box<[f32; STEPS]>,
    lies: Box<[f32; STEPS]>,
    /// What `high` was worked out for.
    of: Option<(usize, u32)>,
    air: Vec<Grain>,
    buffer: g::Buffer,
    /// The kick that made it hop the last time, on its way down.
    kicked: f32,
    /// The share of a grain that is still to be poured, and of one that is to hop.
    owed: [f32; 2],
    dice: u32,
}

impl Heap {
    pub fn new(device: &g::Device) -> Heap {
        let buffer = device.create_buffer(&g::BufferDescriptor {
            label: Some("sand"),
            size: (MOST * size_of::<Strewn>()) as u64,
            usage: g::BufferUsages::VERTEX | g::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let flat = || Box::new([0.0; STEPS]);
        Heap { high: flat(), lies: flat(), of: None, air: Vec::new(), buffer, kicked: 0.0, owed: [0.0; 2], dice: 0 }
    }

    /// What is known of the song has changed.
    pub fn changed(&mut self) {
        self.of = None;
    }

    /// Goes on by `ease` toward how high it has to lie, up to the caret, and puts that into a row of the texture.
    /// `run` is the stretch up to the caret that is known (`known::run`). True if it isn't there yet.
    pub fn lie(&mut self, queue: &g::Queue, (texture, row): (&g::Texture, u32), steps: &Steps, run: [f32; 3], course: Course, ease: f32) -> bool {
        let of = (course.at.max(0.0) as usize, course.steps.to_bits());
        if self.of.replace(of) != Some(of) {
            self.high = high(steps, run, course);
        }
        let (mut moving, mut changed) = (false, false);
        for (step, (lies, high)) in self.lies.iter_mut().zip(self.high.iter()).enumerate() {
            // It is there a little before the caret is, which hides how it rises.
            let goal = if step as f32 <= course.at + 2.0 { *high } else { 0.0 };
            let left = goal - *lies;
            if left == 0.0 {
                continue;
            }
            let there = ease >= 1.0 || left.abs() < 0.02;
            *lies = if there { goal } else { *lies + left * ease };
            (moving, changed) = (moving || !there, true);
        }
        if changed {
            let bytes = |lies: &f32| {
                let [high, low] = (((lies / HIGHEST).clamp(0.0, 1.0) * 65535.0).round() as u16).to_be_bytes();
                [high, low, 0, 255]
            };
            let pixels: Vec<u8> = self.lies.iter().flat_map(bytes).collect();
            gpu::write_from(queue, texture, row, [STEPS as u32, 1], &pixels);
        }
        moving
    }

    /// How high it lies so many steps into the song.
    fn at(&self, step: f32) -> f32 {
        let at = (step - 0.5).clamp(0.0, (STEPS - 1) as f32);
        let first = (at as usize).min(STEPS - 2);
        self.lies[first] + (self.lies[first + 1] - self.lies[first]) * (at - first as f32)
    }

    fn dice(&mut self) -> f32 {
        self.dice = self.dice.wrapping_add(1);
        chance(self.dice)
    }

    /// How many of what comes `often` a second come now.
    fn owes(&mut self, of: usize, often: f32, step: f32) -> usize {
        self.owed[of] += often * step;
        let now = self.owed[of].floor();
        self.owed[of] -= now;
        now as usize
    }

    /// Goes on by `step` seconds with what is in the air. True while there is any.
    pub fn fly(&mut self, sound: &Sound, course: Course, step: f32) -> bool {
        let caret = course.caret();
        // A beat is felt once, when it lands.
        let beat = sound.kick > self.kicked + 0.06 && sound.kick > 0.28;
        self.kicked = if beat { sound.kick + 0.25 } else { sound.kick.max(self.kicked - step * 2.4) };
        if sound.awake > 0.3 && caret > 0.0 {
            // The song pours it, from the head of the caret.
            for _ in 0..self.owes(0, 230.0 * (0.35 + 0.65 * sound.loud), step) {
                self.pour(caret, course);
            }
            // The skin of what has just come down hops: all of it with a beat, and here and there with whatever
            // sounds, the bass beside the caret.
            for _ in 0..self.owes(1, 900.0, step) {
                let back = -30.0 * self.dice().max(1e-3).ln();
                let part = sound.level(back * 1.1 / 47.0);
                if self.dice() < part {
                    let high = 0.6 + 9.0 * part * self.dice().powi(2);
                    self.hop(caret - back, course, high, 6.0);
                }
            }
            if beat {
                for _ in 0..(430.0 * sound.kick) as usize {
                    let back = -30.0 * self.dice().max(1e-3).ln();
                    let high = 1.2 + 21.0 * sound.kick * (-back / 30.0).exp() * self.dice().powi(2);
                    self.hop(caret - back, course, high, 11.0);
                }
            }
        }
        let mut air = std::mem::take(&mut self.air);
        air.retain_mut(|grain| {
            grain.way[1] -= FALL * step;
            grain.at = [0, 1].map(|side| grain.at[side] + grain.way[side] * step);
            // The caret may be taken away from over it.
            if grain.at[0] > caret + 2.0 || grain.at[1] < 0.0 {
                return false;
            }
            let ground = self.at(course.step(grain.at[0]));
            if grain.at[1] > ground || grain.way[1] > 0.0 {
                return true;
            }
            // One that comes down hard hops once more. The others are part of the heap from then on.
            grain.at[1] = ground;
            let hard = grain.way[1] < -46.0;
            grain.way = [grain.way[0] * 0.5, grain.way[1] * -0.24];
            hard
        });
        self.air = air;
        !self.air.is_empty()
    }

    fn pour(&mut self, caret: f32, course: Course) {
        if self.air.len() >= MOST {
            return;
        }
        let to = caret - 5.0 * self.dice();
        let ground = self.at(course.step(to));
        let from = [caret + (self.dice() - 0.5) * 1.6, (22.0 + 5.0 * self.dice()).max(ground + 2.0)];
        let down = -10.0 - 30.0 * self.dice();
        // As far to the side as it has to go in the time it takes to fall.
        let drop = from[1] - ground;
        let takes = (down + (down * down + 2.0 * FALL * drop).sqrt()) / FALL;
        let (light, like) = (0.55 + 0.35 * self.dice(), self.dice());
        self.air.push(Grain { at: from, way: [(to - from[0]) / takes.max(0.05), down], light, like });
    }

    /// One at `x` jumps so many points high, and up to `aside` a second to a side. There are fewer where little lies.
    fn hop(&mut self, x: f32, course: Course, high: f32, aside: f32) {
        let ground = self.at(course.step(x));
        if x <= 0.0 || self.air.len() >= MOST || course.caret() - x > FRESH || self.dice() > ground / 14.0 {
            return;
        }
        let way = [(self.dice() - 0.5) * aside, (2.0 * FALL * high).sqrt()];
        let (deep, light, like) = (self.dice(), 0.70 + 0.30 * self.dice(), self.dice());
        self.air.push(Grain { at: [x, ground - 0.8 * deep], way, light, like });
    }

    /// Nothing is in the air any more.
    pub fn rest(&mut self) {
        self.air.clear();
        (self.owed, self.kicked) = ([0.0; 2], 0.0);
    }

    /// What is in the air, as the shader is told of it.
    pub fn strewn(&self, queue: &g::Queue) -> (&g::Buffer, u32) {
        let things: Vec<Strewn> = self.air.iter().map(|grain| [grain.at[0], grain.at[1] + 0.3, grain.light, grain.like]).collect();
        if !things.is_empty() {
            queue.write_buffer(&self.buffer, 0, bytemuck::cast_slice(&things));
        }
        (&self.buffer, things.len() as u32)
    }

    /// The same as it was handed over last.
    pub fn flying(&self) -> (&g::Buffer, u32) {
        (&self.buffer, self.air.len() as u32)
    }
}

/// How high it is to lie: the louder the song was the higher, and no steeper than sand can. A point of it lies
/// where the song has been and nobody heard it.
fn high(steps: &Steps, [_, end, held]: [f32; 3], course: Course) -> Box<[f32; STEPS]> {
    const FLAT: f32 = 1.0;
    let loud = |[bass, voices, treble, _]: [f32; 4]| (0.40 * bass + 0.36 * voices + 0.24 * treble).min(1.0);
    let last = steps.get((end - 1.0).max(0.0) as usize).copied().unwrap_or_default();
    let points = 1.0 / course.steps;
    let most = STEEP * points;
    let wide = (5.0 / points).ceil().min(12.0) as usize;
    let raw: Vec<f32> = (0..STEPS).map(|step| {
        // What sounds now isn't known before the step is over. Up to the caret, and as far past it as a slope could
        // begin that reaches back to there, it goes on as it was.
        let now = step as f32 >= end && step as f32 <= course.at + (3 + wide) as f32 + (FLAT + HIGH) / most;
        let (loud, much) = if steps[step][3] > 0.0 { (loud(steps[step]), 1.0) } else if now { (loud(last), held) } else { (0.0, 0.0) };
        FLAT + HIGH * loud.powf(1.35) * much
    }).collect();
    let mut high = Box::new([0.0; STEPS]);
    for (step, high) in high.iter_mut().enumerate() {
        let (mut sum, mut all) = (0.0, 0.0);
        for (near, raw) in raw.iter().enumerate().take(step + wide + 1).skip(step.saturating_sub(wide)) {
            let share = (-((near as f32 - step as f32) * points).powi(2) / 7.0).exp();
            (sum, all) = (sum + share * raw, all + share);
        }
        *high = sum / all;
    }
    // It leans on the caret, and at the other end on nothing.
    high[0] = high[0].min(FLAT + most);
    for step in 1..STEPS {
        high[step] = high[step].min(high[step - 1] + most);
    }
    for step in (0..STEPS - 1).rev() {
        high[step] = high[step].min(high[step + 1] + most);
    }
    high
}

#[cfg(test)]
mod tests {
    use super::super::known::{CHORUS, made_up, run};
    use super::*;
    use rune::render::Gpu;
    use tint_song::relief::Relief;

    /// A window in which one step is a point and a quarter wide.
    const COURSE: Course = Course { first: 0.0, steps: 0.8, at: 400.0 };

    /// A heap that lies as a song of this loudness has it, and the card it is on.
    fn heap(steps: &Steps, course: Course) -> Option<(Heap, Gpu, g::Texture)> {
        let card = Gpu::test_headless()?;
        let texture = gpu::written(&card.device, "song", [STEPS as u32, 1]);
        let mut heap = Heap::new(&card.device);
        assert!(!heap.lie(&card.queue, (&texture, 0), steps, run(steps, course.at, 5), course, 1.0));
        Some((heap, card, texture))
    }

    /// As loud as this says, 0 to 1 of the loudest.
    fn song(loud: impl Fn(usize) -> f32) -> Steps {
        Relief::of(|step| Some([-12.0, -14.0, -30.0].map(|level| level + 20.0 * loud(step).log10()))).shape(5)
    }

    #[test]
    fn it_lies_no_steeper_than_sand_does_and_none_of_it_is_past_the_caret() {
        // A jump from quiet to loud, and back.
        let steps = song(|step| if (200..300).contains(&step) { 1.0 } else { 0.7 });
        let Some((heap, ..)) = heap(&steps, COURSE) else { return };
        let point = 1.0 / COURSE.steps;
        for step in 1..STEPS {
            let slope = (heap.high[step] - heap.high[step - 1]) / point;
            assert!(slope.abs() <= STEEP + 1e-3, "{slope} at {step}");
        }
        assert!(heap.lies[250] > 1.6 * heap.lies[150] && heap.lies[250] <= HIGH + 2.0, "{} and {}", heap.lies[250], heap.lies[150]);
        assert!(heap.lies[390] > 5.0 && heap.lies[405..].iter().all(|lies| *lies == 0.0));
    }

    #[test]
    fn what_nobody_heard_has_a_thin_layer_and_the_step_that_sounds_goes_on_as_it_was() {
        let mut steps = song(|_| 1.0);
        // A hole in the middle, and nothing is known of what is still sounding.
        steps[100..200].fill([0.0; 4]);
        steps[398..].fill([0.0; 4]);
        let Some((heap, ..)) = heap(&steps, COURSE) else { return };
        assert!((0.5..1.5).contains(&heap.lies[150]) && heap.lies[50] > 20.0, "{} and {}", heap.lies[150], heap.lies[50]);
        assert!(heap.lies[400] > 0.9 * heap.lies[380], "{} at the caret and {} before it", heap.lies[400], heap.lies[380]);
    }

    #[test]
    fn a_beat_makes_it_hop_and_all_of_it_comes_down_again() {
        let Some((mut heap, ..)) = heap(&song(|_| 1.0), COURSE) else { return };
        let quiet = Sound { awake: 1.0, loud: 0.5, kick: 0.0, ..Sound::REST };
        for _ in 0..60 {
            heap.fly(&quiet, COURSE, 1.0 / 60.0);
        }
        // What the caret pours is on its way down for a tenth of a second or two.
        let poured = heap.air.len();
        assert!((5..80).contains(&poured), "{poured} in the air");
        heap.fly(&Sound { kick: 1.0, ..quiet }, COURSE, 1.0 / 60.0);
        let hops = heap.air.len();
        assert!(hops > poured + 200, "{hops} after a beat");
        // Felt once, and not in every picture until it has gone.
        for picture in 0..12 {
            heap.fly(&Sound { kick: (-(picture as f32) * 0.15).exp(), ..quiet }, COURSE, 1.0 / 60.0);
        }
        assert!(heap.air.len() < hops + 40, "{}", heap.air.len());
        let caret = COURSE.caret();
        assert!(heap.air.iter().all(|grain| grain.at[0] > caret - FRESH - 20.0 && grain.at[0] < caret + 3.0 && grain.at[1] < 60.0));
        // Paused, nothing more is poured.
        let rests = (0..600).take_while(|_| heap.fly(&Sound::REST, COURSE, 1.0 / 60.0)).count();
        assert!((10..90).contains(&rests), "it took {rests} pictures");
    }

    #[test]
    fn there_are_never_more_than_there_is_room_for() {
        let Some((mut heap, card, _)) = heap(&song(|_| 1.0), COURSE) else { return };
        let mut wild = Sound { awake: 1.0, loud: 1.0, ..Sound::REST };
        wild.levels.fill(1.0);
        for picture in 0..300 {
            // A beat every twentieth of a second, and pictures far apart.
            heap.fly(&Sound { kick: f32::from(u8::from(picture % 2 == 0)), ..wild }, COURSE, 0.1);
            heap.fly(&Sound { kick: 0.0, ..wild }, COURSE, 0.5);
            assert!(heap.air.len() <= MOST);
            assert_eq!(heap.strewn(&card.queue).1 as usize, heap.air.len());
        }
    }

    #[test]
    fn the_song_that_was_made_up_has_a_chorus_to_pour() {
        let steps = made_up();
        let course = Course { first: CHORUS - 100.0, steps: 0.667, at: CHORUS + 40.0 };
        let Some((heap, ..)) = heap(&steps, course) else { return };
        let mean = |part: std::ops::Range<usize>| heap.lies[part.clone()].iter().sum::<f32>() / part.len() as f32;
        let (verse, chorus) = (mean(60..140), mean(175..198));
        assert!(chorus > 1.6 * verse && verse > 4.0, "{verse} and {chorus}");
    }
}
