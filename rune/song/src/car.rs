//! The side window: a car's door in the rain at night, and the other side of the street beyond it, in the light
//! of its shops and in the cover's colours. While a song is quiet the car goes from one red light to the next, and
//! others cross in front of it; once it opens up every light is green. The water on the pane runs with the wind of
//! the drive, a kick sets it trembling, and in the wing mirror is the street that lies behind.
//!
//! All of it is in metres and seconds, and none of it is kept in a picture, as with the train (`train.rs`), whose
//! houses, lamps and rain these are.

mod houses;
mod street;

use bytemuck::{Pod, Zeroable};

use crate::animator::{BackgroundAnimator, BackgroundConfiguration, Rgb};
use crate::beat::Pulse;
use crate::train::country::Look;
use crate::train::water::{Habits, Water, Weather};
use crate::train::{Eye, Place, Sight, Wet, blend, hues, lamps_of, luma, stretched, times, with};
use street::Street;

/// Which way we look: to the side, and a little ahead.
const YAW: f32 = -1.32;
/// How high our eyes are over the street, in metres.
const HIGH: f32 = 1.22;
/// One over the tangent of half the angle that two heights of the window take up.
const LONG: f32 = 1.0;
/// How far below the middle of the window the horizon is, in heights of it.
const HORIZON: f32 = 0.02;
/// The widest a window is against its height with that lens (`train::WIDEST`).
const WIDEST: f32 = 2.4;
/// How much more of the place than the window shows a drop on it sees, to the sides and up, in heights of the window.
const AROUND: [f32; 2] = [1.05, 0.95];

/// Where the wing mirror is: how far from the right end of the window and below its middle, and half its size.
const MIRROR: [f32; 4] = [0.215, 0.295, 0.150, 0.094];
/// Which way one looks in it: back, and a little to the side; how far the horizon is from its middle; its lens; and
/// half the view it has, in the same measure.
const BACK_YAW: f32 = std::f32::consts::PI + 0.16;
const BACK_HORIZON: f32 = -0.03;
const BACK_LONG: f32 = 1.05;
const BACK_HALF: [f32; 2] = [0.45, 0.282];

/// Metres a second: while nothing is to be heard, and how much more at the loudest.
const SLOW: f64 = 4.0;
const FASTER: f64 = 5.5;
/// How loud a song is that every light is green for.
const OPEN: f32 = 0.5;

/// How bright the picture comes out, and how bright its drops are: white text needs it under 0.2 on average, and a grey cover is
/// the brightest.
const OPENED: [f32; 2] = [1.12, 1.65];

/// Matches `Pane` in shaders/car/glass.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct Door {
    /// How wide the window is against its height, how high a pixel is, how bright all of it comes out, and
    /// how bright the drops are.
    pub size: [f32; 4],
    /// How long the lens is; the sine of the angle water stands on glass at; half the view a drop sees.
    pub lens: [f32; 4],
    /// How much breath is on it, how dirty the glass is, how much of the light all round lies over everything,
    /// and how much of what is beyond comes as the glow about its lamps.
    pub look: [f32; 4],
    /// The middle of the wing mirror, and half its size.
    pub mirror: [f32; 4],
}

/// What the passes are told for one picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scene {
    /// The street as the glass shows it, as a drop sees it and as wet ground mirrors it; as the wing mirror shows it, and as
    /// the wet ground in that one does.
    pub eyes: [Eye; 5],
    /// The street, for the first three of them and for the mirror's.
    pub places: [Place; 2],
    pub door: Door,
    /// How far wet ground draws a light out, as a share of the mirrored view's height: ours, and the mirror's.
    pub drawn_out: [f32; 2],
}

pub struct Drive {
    street: Street,
    water: Water,
    /// How far silver has come in for the cover's colours, 0 to 1.
    silver: f32,
    /// A kick the drops haven't felt yet.
    jolt: f64,
}

impl Default for Drive {
    fn default() -> Drive {
        Drive::new()
    }
}

/// How long the lens is for a window so wide against its height.
fn lens(aspect: f32) -> f32 {
    LONG * (aspect / WIDEST).max(1.0)
}

/// Half the view a drop sees, and so does wet ground, across and up, in heights of the window.
pub fn around(aspect: f32) -> [f32; 2] {
    [aspect / 2.0 + AROUND[0], 0.5 + AROUND[1]]
}

/// How wide the wing mirror's view is against its height.
pub fn mirror_aspect() -> f32 {
    BACK_HALF[0] / BACK_HALF[1]
}

/// What the drive does to the water: rain as hard as the song is loud, and wind that grows with the square of the pace.
fn weather(loud: f64, speed: f64, shake: f64) -> Weather {
    let v = speed / 11.0;
    Weather { rain: 0.30 + 0.45 * loud, weight: 1.0, wind: [-1.05 * v * v, -0.12 * v], shake }
}

impl Drive {
    pub fn new() -> Drive {
        Drive { street: Street::new(), water: Water::new(Habits::CAR, &weather(0.3, 2.0, 0.0)), silver: 0.0, jolt: 0.0 }
    }

    /// How wide against its height the largest picture of it is: it rains on all of that.
    pub fn widen(&mut self, aspect: f32) {
        self.water.widen(f64::from(aspect), &weather(0.3, 0.0, 0.0));
    }

    /// One new analysis frame. Its kick is read here, exactly once.
    pub fn receive(&mut self, pulse: &Pulse, configuration: &BackgroundConfiguration) {
        self.jolt = self.jolt.max(f64::from(pulse.kick * configuration.reactivity * configuration.punch) * 0.4);
    }

    /// The colours it has now are the ones it is meant to have: nothing moves that they could fade with.
    pub fn settle(&mut self, configuration: &BackgroundConfiguration) {
        self.silver = f32::from(u8::from(configuration.neutral));
    }

    /// `dt` seconds on, at the share of its pace that `momentum` leaves it.
    pub fn step(&mut self, dt: f32, pulse: &Pulse, configuration: &BackgroundConfiguration, momentum: f32) {
        let share = dt / BackgroundAnimator::CROSSFADE;
        self.silver += (f32::from(u8::from(configuration.neutral)) - self.silver).max(-share).min(share);
        let dt = f64::from(dt.max(0.0).min(0.1) * momentum);
        if dt <= 0.0 {
            return;
        }
        let loud = f64::from((pulse.energy * configuration.reactivity).min(1.0));
        self.street.go(dt, (SLOW + FASTER * loud) * f64::from(configuration.speed), pulse.energy >= OPEN);
        // The same jolt whatever the display does.
        let shake = std::mem::take(&mut self.jolt) / (60.0 * dt);
        self.water.step(dt, &weather(loud, self.street.speed(), shake));
    }

    /// Everything beyond the glass in sight of a window so wide against its height, of the drops on it, or in the mirror.
    pub fn gather(&self, aspect: f32, sight: &mut Sight) {
        let ahead = Look { sin: YAW.sin(), cos: YAW.cos(), wide: around(aspect)[0] / lens(aspect) };
        let back = Look { sin: BACK_YAW.sin(), cos: BACK_YAW.cos(), wide: BACK_HALF[0] / BACK_LONG };
        self.street.gather(&[ahead, back], sight);
    }

    /// The water on it.
    pub fn wet(&self, aspect: f32, wet: &mut Wet) {
        self.water.tell(f64::from(aspect), wet);
    }

    /// The numbers for a picture so many pixels large, whose views of the street are so many pixels high, in the order of
    /// `Scene::eyes`.
    pub fn scene(&self, animator: &BackgroundAnimator, size: [u32; 2], high: [u32; 5]) -> Scene {
        let (configuration, pulse) = (animator.configuration(), animator.pulse());
        let aspect = size[0] as f32 / size[1].max(1) as f32;
        let (long, [half_wide, half_high]) = (lens(aspect), around(aspect));
        let v = self.street.speed() as f32 / 11.0 * animator.momentum();
        let rocking = |pace: f64| (self.street.time() * pace).sin() as f32 * v;
        let horizon = HORIZON + 0.0014 * rocking(7.3) + 0.0008 * rocking(17.9);
        let eye = |yaw: f32, long: f32, horizon: f32, upright: f32, [wide, tall]: [f32; 2], high: u32| Eye {
            at: [HIGH, upright, yaw.sin(), yaw.cos()],
            lens: [long / wide, long / tall, -horizon / tall, 1.0 / high.max(1) as f32],
        };
        let ours = |upright, half, high| eye(YAW, long, horizon, upright, half, high);
        let back = |upright, high| eye(BACK_YAW, BACK_LONG, BACK_HORIZON, upright, BACK_HALF, high);
        let eyes = [
            ours(1.0, [aspect / 2.0, 0.5], high[0]),
            ours(1.0, [half_wide, half_high], high[1]),
            ours(-1.0, [half_wide, half_high], high[2]),
            back(1.0, high[3]),
            back(-1.0, high[4]),
        ];
        let place = self.place(&hues(animator, self.silver), configuration, &pulse, eyes[2].lens);
        Scene {
            eyes,
            // The street ends somewhere behind us: long before that the rain has taken it.
            places: [place, Place { mirror: eyes[4].lens, air: with([place.air[0], place.air[1], place.air[2]], 0.0095), ..place }],
            door: Door {
                size: [aspect, 1.0 / size[1].max(1) as f32, OPENED[0], OPENED[1]],
                lens: [long, 0.88, half_wide, half_high],
                look: [0.15 * configuration.blur, 0.55, 0.055, 0.22],
                mirror: [aspect / 2.0 - MIRROR[0], MIRROR[1], MIRROR[2], MIRROR[3]],
            },
            drawn_out: [0.013 * long / (2.0 * half_high), 0.013 * BACK_LONG / (2.0 * BACK_HALF[1])],
        }
    }

    fn place(&self, colors: &[Rgb; 4], configuration: &BackgroundConfiguration, pulse: &Pulse, mirror: [f32; 4]) -> Place {
        let glow = configuration.glow;
        // A town's own light in the clouds over it, in the cover's colours, whatever these are as bright as ever.
        let mean = std::array::from_fn(|c| colors.iter().map(|color| color[c]).sum::<f32>() / 4.0);
        let town = |own: Rgb, share: f32, bright: f32| {
            let color = blend(mean, own, share);
            times(color, bright / luma(color).max(1e-4))
        };
        let low = town([1.0, 0.62, 0.34], 0.40, 0.030);
        let middle = town([0.30, 0.36, 0.75], 0.45, 0.013);
        let high = town([0.12, 0.20, 0.60], 0.60, 0.006);
        let lamps = self.street.lamps(34.0 * glow);
        let gone = self.street.gone();
        Place {
            air: with(blend(times(low, 0.6), middle, 0.5), 0.0050),
            lying: with(blend(times(low, 0.8), middle, 0.4), 0.0022),
            sky: with(blend(times(low, 0.25), middle, 0.6), 3.5),
            low: with(low, -1.02),
            middle: with(middle, 0.0),
            high: with(high, 0.0),
            beat: [(1.25 + 0.55 * pulse.lead * configuration.reactivity) * glow, 0.85 * glow, glow, self.street.time() as f32],
            way: stretched(gone, 0.0),
            mirror,
            tint: lamps_of(colors, 0.25),
            rows: lamps[0],
            stands: lamps[1],
            waters: [[0.0; 4]; 4],
            shores: [[0.0; 4]; 4],
            roads: self.street.mouths(),
            floors: [[0.0; 4]; 4],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A song that is quiet for half a minute and then loud, over and over, with a kick twice a second: thirty pictures of each.
    fn plays(drive: &mut Drive, frame: usize) {
        let configuration = BackgroundConfiguration::default();
        let pulse = Pulse { energy: if (frame / 900).is_multiple_of(2) { 0.2 } else { 0.95 }, kick: if frame.is_multiple_of(15) { 1.0 } else { 0.0 }, ..Pulse::default() };
        drive.receive(&pulse, &configuration);
        drive.step(1.0 / 30.0, &pulse, &configuration, 1.0);
    }

    /// What is in sight goes to the graphics chip as lists, each as a card with corners of its own.
    #[test]
    fn a_picture_is_never_made_of_more_than_so_many_things() {
        let (mut drive, mut sight, mut wet) = (Drive::new(), Sight::default(), Wet::default());
        drive.widen(3.6);
        let mut most = [0; 7];
        for frame in 0..5 * 1800 {
            if frame % 60 == 0 {
                drive.gather(WIDEST, &mut sight);
                drive.wet(3.6, &mut wet);
                let now = [sight.solid.len(), sight.cut.len(), sight.lamps.len(), sight.layers.len(), wet.drops.len(), wet.runners.len(), wet.tracks.len()];
                most = std::array::from_fn(|i| most[i].max(now[i]));
                assert!(sight.trees.is_empty(), "nobody has a sheet with trees for this street");
                let numbers = sight.lamps.iter().flat_map(|lamp| lamp.at.into_iter().chain(lamp.color)).chain(sight.solid.iter().chain(&sight.cut).flat_map(|thing| thing.at));
                assert!(numbers.chain(wet.drops.iter().flatten().copied()).all(f32::is_finite), "what is no number after {} s", frame / 30);
            }
            plays(&mut drive, frame);
        }
        println!("{most:?} houses' parts, cut-outs, lamps, layers, drops, runners and pieces of tracks at the most");
        for (nth, (most, may)) in most.into_iter().zip([1100, 320, 450, 24, 10_000, 60, 3000]).enumerate() {
            assert!(most > 0 && most <= may, "{most} of the list {nth}, and {may} is what was reckoned with");
        }
    }

    #[test]
    fn a_kick_shakes_the_water_once_and_a_pause_holds_all_of_it() {
        let configuration = BackgroundConfiguration::default();
        let mut drive = Drive::new();
        drive.receive(&Pulse { kick: 1.0, ..Pulse::default() }, &configuration);
        assert!(drive.jolt > 0.1);
        plays(&mut drive, 1);
        assert_eq!(drive.jolt, 0.0);
        let told = |drive: &Drive| {
            let (mut sight, mut wet) = (Sight::default(), Wet::default());
            drive.gather(1.58, &mut sight);
            drive.wet(1.58, &mut wet);
            (sight.solid, sight.cut, sight.lamps, wet.drops, wet.runners, wet.tracks, drive.street.time())
        };
        let before = told(&drive);
        (0..60).for_each(|_| drive.step(1.0 / 60.0, &Pulse::default(), &configuration, 0.0));
        assert!(before == told(&drive), "it goes on while the song is paused");
    }

    #[test]
    fn a_window_of_any_shape_is_told_numbers() {
        let (drive, animator) = (Drive::new(), BackgroundAnimator::default());
        for size in [[1, 1], [40, 3000], [1360, 860], [5120, 1440], [6000, 20]] {
            let scene = drive.scene(&animator, size, [430, 180, 360, 200, 120]);
            let told = [bytemuck::bytes_of(&scene.eyes), bytemuck::bytes_of(&scene.places), bytemuck::bytes_of(&scene.door)];
            let mut numbers = told.iter().flat_map(|bytes| bytemuck::cast_slice::<u8, f32>(bytes));
            assert!(numbers.all(|x| x.is_finite()), "{size:?}: {scene:?}");
        }
    }
}
