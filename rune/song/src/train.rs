//! The train: a compartment window an hour after sunset, and the land that goes by beyond it under a sky
//! in the cover's colours. While a song is quiet it is woods, fields and lakes; when it opens up the train
//! is faster and comes through villages and past a town across a river. A mast goes by with the bar, rain
//! runs along the pane, and a kick sets its drops trembling. At night the same land goes by a misted pane,
//! in the light of its own lamps and of the train's windows.
//!
//! All of it is in metres and seconds, and none of it is kept in a picture: whatever is drawn is drawn
//! from here alone. A window that was away shows the same picture again, and the passes
//! (rune/src/backdrop/train.rs) can let go of everything meanwhile.

pub(crate) mod country;
pub(crate) mod dice;
mod masts;
pub(crate) mod town;
pub(crate) mod trees;
pub(crate) mod water;

use bytemuck::{Pod, Zeroable};

pub use country::{Layer, Leafy, Sight};
pub use town::{Lamp, Thing};
pub use trees::{Grown, SHEET, TILES, Tile, Tree, grow};
pub use water::Wet;

use crate::animator::{BackgroundAnimator, BackgroundConfiguration, Rgb};
use crate::beat::Pulse;
use country::{Country, Look};
use masts::Masts;
use water::{Habits, Water, Weather};

/// Which way we look: to the side, and a little ahead.
const YAW: f32 = -1.30;
/// How high our eyes are over the rails, in metres.
const HIGH: f32 = 2.55;
/// One over the tangent of half the angle that two heights of the window take up.
const LONG: f32 = 0.98;
/// How far below the middle of the window the horizon is, in heights of it.
const HORIZON: f32 = 0.045;
/// The widest a window is against its height with that lens. One wider still gets a longer lens, or its
/// ends would look along the line.
const WIDEST: f32 = 2.4;
/// How much more of the place than the window shows a drop on it sees, to every side, in heights of the window.
const AROUND: f32 = 0.8;

/// Metres a second: while nothing is to be heard, and how much more at the loudest.
const SLOW: f64 = 15.0;
const FASTER: f64 = 17.0;
/// How loud a song is that the ride comes through villages for.
const OPEN: f32 = 0.5;

/// How much light a sky gives a picture at most. All of the picture comes to about 0.11 of what is low in the sky
/// and 0.37 of what is higher up, and with so much it is 0.17 bright on average, whatever the cover's colours.
const DUSK: f32 = 0.0205;
/// How light the sky is at night: low over the land, higher up, and overhead.
const NIGHT: [f32; 3] = [0.022, 0.0070, 0.0028];
/// How bright the picture comes out and how bright its drops are, in the evening and at night.
const OPENED: [[f32; 2]; 2] = [[0.95, 1.1], [1.25, 2.0]];
/// What the pane leaves of the place beyond (`Pane::misted`), in the evening and at night.
const MISTED: [[f32; 4]; 2] = [[0.82, 0.0, 0.0, 0.18], [0.0, 0.50, 0.32, 0.18]];
/// Lamps and an evening's colours, as light.
const WARM: Rgb = [1.0, 0.60, 0.26];
/// What a cover without a colour is played in: four whites, from a candle's to the moon's.
const SILVER: [Rgb; 4] = [[1.0, 0.93, 0.84], [0.80, 0.90, 1.0], [1.0, 0.97, 0.92], [0.70, 0.80, 0.95]];

/// Matches `Eye` in shaders/train/place.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct Eye {
    /// How high it is; 1, or -1 to see the world as still water has it; the sine and cosine of where it looks.
    pub at: [f32; 4],
    /// One over the tangents of half the view, across and up; how far the horizon is from its middle; one
    /// over how many pixels high it is.
    pub lens: [f32; 4],
}

/// Matches `Place` in shaders/train/place.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct Place {
    /// The haze in the air and the one that lies on the ground: a colour, and how much of it a metre holds.
    pub air: [f32; 4],
    pub lying: [f32; 4],
    /// The light low over the roofs, and how high the haze lies.
    pub sky: [f32; 4],
    /// The evening's light low down, and where the sun went; higher up; and overhead.
    pub low: [f32; 4],
    pub middle: [f32; 4],
    pub high: [f32; 4],
    /// How strongly signs shine, shops, and lamps; seconds that went by.
    pub beat: [f32; 4],
    /// How far we have come: in whole stretches of 5000 metres, how far into this one, and in all. Last how
    /// late it is: 0 in the evening, 1 at night, when the train's own windows shine out.
    pub way: [f32; 4],
    /// The lens still water is seen through.
    pub mirror: [f32; 4],
    /// The cover's colours, and that of the lamps.
    pub tint: [[f32; 4]; 5],
    /// The land's own (`Told`).
    pub rows: [[f32; 4]; 4],
    pub stands: [[f32; 4]; 4],
    pub waters: [[f32; 4]; 4],
    pub shores: [[f32; 4]; 4],
    pub roads: [[f32; 4]; 4],
    pub floors: [[f32; 4]; 4],
}

/// Matches `Pane` in shaders/train/glass.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct Pane {
    /// How wide the window is against its height, how high a pixel is, how bright all of it comes out, and
    /// how bright the drops are.
    pub size: [f32; 4],
    /// How long the lens is; the sine of the angle water stands on glass at; half the view a drop sees.
    pub lens: [f32; 4],
    /// How much breath is on it, how lit the compartment is, how dirty the glass, and how much of the light
    /// all round lies over everything.
    pub look: [f32; 4],
    /// The seats' cloth, and how late it is.
    pub seats: [f32; 4],
    /// The sine and cosine of where we look, how far the horizon is from the middle, and how high we are.
    pub eye: [f32; 4],
    /// Where the nearest masts stand.
    pub masts: [f32; 4],
    /// What the glass leaves of the place beyond it: as it is, a little and further out of focus, and as a glow.
    /// They come to one.
    pub misted: [f32; 4],
}

/// What the passes are told for one picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scene {
    /// The place as the glass shows it, as a drop sees it, and as still water mirrors it.
    pub eyes: [Eye; 3],
    pub place: Place,
    pub pane: Pane,
    /// How far something a metre off goes by while the shutter is open, in widths of the picture.
    pub moves: f32,
    /// How far wet ground draws a light out, as a share of the mirrored view's height.
    pub drawn_out: f32,
}

pub struct Ride {
    country: Country,
    masts: Masts,
    water: Water,
    /// Metres a second.
    speed: f64,
    /// Seconds of it, and the horizon's rocking.
    time: f64,
    /// How far silver has come in for the cover's colours, 0 to 1.
    silver: f32,
    /// A kick the drops haven't felt yet.
    jolt: f64,
    /// How far the night has come in, 0 an hour after sunset to 1.
    late: f32,
}

impl Default for Ride {
    fn default() -> Ride {
        Ride::new()
    }
}

/// How wide the picture is that a window so wide against its height gets, and how long the lens is.
fn lens(aspect: f32) -> f32 {
    LONG * (aspect / WIDEST).max(1.0)
}

/// Half the view a drop sees, and so does still water, across and up, in heights of the window.
pub fn around(aspect: f32) -> [f32; 2] {
    [aspect / 2.0 + AROUND, 0.5 + AROUND]
}

impl Ride {
    pub fn new() -> Ride {
        let country = Country::new();
        let masts = Masts::new(country.gone());
        let water = Water::new(Habits::TRAIN, &Weather { rain: 0.15, weight: 0.7, wind: [-1.5, 0.0], shake: 0.0 });
        Ride { country, masts, water, speed: 24.0, time: 0.0, silver: 0.0, jolt: 0.0, late: 0.0 }
    }

    /// How wide against its height the largest picture of it is: it rains on all of that.
    pub fn widen(&mut self, aspect: f32) {
        self.water.widen(f64::from(aspect), &Weather { rain: 0.15, weight: 0.8, wind: [0.0; 2], shake: 0.0 });
    }

    /// One new analysis frame. Its kick is read here, exactly once.
    pub fn receive(&mut self, pulse: &Pulse, configuration: &BackgroundConfiguration) {
        self.jolt = self.jolt.max(f64::from(pulse.kick * configuration.reactivity * configuration.punch) * 0.4);
    }

    /// The colours it has now are the ones it is meant to have, and so is the time of day: nothing moves that
    /// they could fade with.
    pub fn settle(&mut self, configuration: &BackgroundConfiguration) {
        (self.silver, self.late) = (f32::from(u8::from(configuration.neutral)), f32::from(u8::from(configuration.night)));
    }

    /// How late it is, 0 in the evening and 1 at night. Between the two it gets dark as it gets light, slowly
    /// at first and at the end, in the time a cover's colours take.
    pub fn late(&self) -> f32 {
        self.late * self.late * (3.0 - 2.0 * self.late)
    }

    /// `dt` seconds on, at the share of its pace that `momentum` leaves it.
    pub fn step(&mut self, dt: f32, pulse: &Pulse, configuration: &BackgroundConfiguration, momentum: f32) {
        let share = dt / BackgroundAnimator::CROSSFADE;
        let toward = |now: f32, there: bool| now + (f32::from(u8::from(there)) - now).max(-share).min(share);
        (self.silver, self.late) = (toward(self.silver, configuration.neutral), toward(self.late, configuration.night));
        let dt = f64::from(dt.max(0.0).min(0.1) * momentum);
        if dt <= 0.0 {
            return;
        }
        let loud = f64::from((pulse.energy * configuration.reactivity).min(1.0));
        let wanted = (SLOW + FASTER * loud) * f64::from(configuration.speed);
        self.speed += (wanted - self.speed) * (1.0 - (-dt / 3.0).exp());
        self.time += dt;
        self.country.go(self.speed * dt, dt, pulse.energy >= OPEN);
        self.masts.go(self.country.gone(), self.speed, pulse);
        // As the wind of the ride has it: at twice the pace four times as hard.
        let v = self.speed / 30.0;
        let weather = Weather {
            rain: (0.25 + 0.75 * loud) * 0.25,
            weight: 0.8,
            wind: [-2.5 * v * v, 0.15 * v],
            // The same jolt whatever the display does.
            shake: std::mem::take(&mut self.jolt) / (60.0 * dt),
        };
        self.water.step(dt, &weather);
    }

    /// Everything beyond the glass in sight of a window so wide against its height, or of the drops on it.
    pub fn gather(&self, aspect: f32, sight: &mut Sight) {
        let look = Look { sin: YAW.sin(), cos: YAW.cos(), wide: around(aspect)[0] / lens(aspect) };
        self.country.gather(&look, sight);
        self.masts.gather(self.country.gone(), &look, sight);
        sight.sort();
    }

    /// The water on it.
    pub fn wet(&self, aspect: f32, wet: &mut Wet) {
        self.water.tell(f64::from(aspect), wet);
    }

    /// The numbers for a picture so many pixels large, whose views of the place are so many pixels high: as
    /// the glass shows it, and as drops and still water do.
    pub fn scene(&self, animator: &BackgroundAnimator, size: [u32; 2], high: [u32; 2]) -> Scene {
        let (configuration, pulse) = (animator.configuration(), animator.pulse());
        let aspect = size[0] as f32 / size[1].max(1) as f32;
        let (long, [half_wide, half_high]) = (lens(aspect), around(aspect));
        let v = (self.speed / 30.0) as f32 * animator.momentum();
        let rocking = |pace: f64| (self.time * pace).sin() as f32 * v;
        let horizon = HORIZON + 0.0009 * rocking(5.1) + 0.0005 * rocking(13.7);
        let eye = |upright: f32, [wide, tall]: [f32; 2], high: u32| Eye {
            at: [HIGH, upright, YAW.sin(), YAW.cos()],
            lens: [long / wide, long / tall, -horizon / tall, 1.0 / high.max(1) as f32],
        };
        let mirror = eye(-1.0, [half_wide, half_high], high[1]);
        let colors = hues(animator, self.silver);
        let late = self.late();
        let by_night = |evening: f32, night: f32| evening + (night - evening) * late;
        Scene {
            eyes: [eye(1.0, [aspect / 2.0, 0.5], high[0]), eye(1.0, [half_wide, half_high], high[1]), mirror],
            place: self.place(&colors, configuration, &pulse, mirror.lens),
            pane: Pane {
                size: [aspect, 1.0 / size[1].max(1) as f32, by_night(OPENED[0][0], OPENED[1][0]), by_night(OPENED[0][1], OPENED[1][1])],
                lens: [long, 0.88, half_wide, half_high],
                look: [0.10 * configuration.blur, 0.013, 0.8, 0.05],
                seats: with(blend(colors[1], [0.55, 0.16, 0.12], 0.30), late),
                eye: [YAW.sin(), YAW.cos(), horizon, HIGH],
                masts: self.masts.near(self.country.gone()),
                misted: std::array::from_fn(|i| by_night(MISTED[0][i], MISTED[1][i])),
            },
            moves: v * 30.0 / 60.0 * 0.30 * long / aspect,
            drawn_out: 0.009 * long / (2.0 * half_high),
        }
    }

    fn place(&self, colors: &[Rgb; 4], configuration: &BackgroundConfiguration, pulse: &Pulse, mirror: [f32; 4]) -> Place {
        let glow = configuration.glow;
        // The sky is no lamp: without any glow it is still evening, only later.
        let day = 0.5 + 0.5 * glow;
        let (low, middle) = (times(blend(colors[0], [1.0, 0.52, 0.25], 0.38), 0.50), times(blend(colors[1], [0.55, 0.42, 0.75], 0.35), 0.125));
        // White text lies on it: the brighter the cover's hues are, the later in the evening it is.
        let day = day * (DUSK / (0.11 * luma(low) + 0.37 * luma(middle))).min(1.0);
        let (low, middle) = (times(low, day), times(middle, day));
        let high = times(blend(colors[2], [0.12, 0.22, 0.60], 0.62), 0.040 * day);
        // At night the sky has what a town far off gives it, and what is left of the blue.
        let late = self.late();
        let dark = |light: Rgb, i: usize, own: Rgb, share: f32| {
            let color = blend(colors[i], own, share);
            blend(light, times(color, NIGHT[i] / luma(color).max(1e-4)), late)
        };
        let low = dark(low, 0, [1.0, 0.62, 0.34], 0.45);
        let middle = dark(middle, 1, [0.20, 0.30, 0.75], 0.60);
        let high = dark(high, 2, [0.10, 0.18, 0.60], 0.70);
        let gone = self.country.gone();
        let mut told = self.country.told();
        told.stands.iter_mut().for_each(|stand| stand[2] *= glow);
        Place {
            air: with(blend(times(low, 0.34), middle, 0.4), 0.0013),
            lying: with(blend(times(low, 0.55), middle, 0.45), 0.0042),
            sky: with(blend(times(middle, 0.30), times(low, 0.07), 0.5), 4.5),
            low: with(low, -1.02),
            middle: with(middle, 0.0),
            high: with(high, 0.0),
            beat: [(0.95 + 0.5 * pulse.lead * configuration.reactivity) * glow, 1.75 * glow, glow, self.time as f32],
            way: stretched(gone, late),
            mirror,
            tint: lamps_of(colors, 0.18),
            rows: told.rows,
            stands: told.stands,
            waters: told.waters,
            shores: told.shores,
            roads: told.roads,
            floors: told.floors,
        }
    }
}

/// How long the stretches are the ground's way is told in: a shader's numbers are exact to a millimetre up to there.
const STRETCH: f64 = 5000.0;

/// `Place::way`.
pub(crate) fn stretched(gone: f64, late: f32) -> [f32; 4] {
    [(gone / STRETCH).floor() as f32, gone.rem_euclid(STRETCH) as f32, gone as f32, late]
}

/// The cover's four colours as lamps have them, each as strong as the others. The phrase that plays turns
/// the first two, the sky's, a little towards its own. `silver`: how far whites have come in for them.
pub(crate) fn hues(animator: &BackgroundAnimator, silver: f32) -> [Rgb; 4] {
    std::array::from_fn(|i| {
        let own = animator.colors()[i];
        let own = if i < 2 { blend(own, animator.theme_tint(own), 0.4) } else { own };
        blend(lit(own.map(linear)), SILVER[i], silver)
    })
}

/// `Place::tint`: those, and the street lamps' with so much of the first in it.
pub(crate) fn lamps_of(colors: &[Rgb; 4], share: f32) -> [[f32; 4]; 5] {
    let mut tint = [[0.0; 4]; 5];
    for (tint, color) in tint.iter_mut().zip(colors.iter().copied().chain([blend(WARM, colors[0], share)])) {
        *tint = with(color, 0.0);
    }
    tint
}

pub(crate) fn with(color: Rgb, fourth: f32) -> [f32; 4] {
    [color[0], color[1], color[2], fourth]
}

pub(crate) fn times(color: Rgb, by: f32) -> Rgb {
    color.map(|c| c * by)
}

pub(crate) fn blend(a: Rgb, b: Rgb, share: f32) -> Rgb {
    std::array::from_fn(|c| a[c] + (b[c] - a[c]) * share)
}

/// A display's value as light.
fn linear(value: f32) -> f32 {
    if value <= 0.04045 { value / 12.92 } else { ((value.max(0.0) + 0.055) / 1.055).powf(2.4) }
}

pub(crate) fn luma(color: Rgb) -> f32 {
    0.2126 * color[0] + 0.7152 * color[1] + 0.0722 * color[2]
}

/// The hue as it is, driven away from grey, with its strongest channel at 1.
fn lit(color: Rgb) -> Rgb {
    let grey = luma(color);
    let full = color.map(|c| (grey + (c - grey) * 1.5).max(0.012));
    let most = full[0].max(full[1]).max(full[2]);
    full.map(|c| c / most)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn night_falls_in_a_moment_while_a_song_plays_and_at_once_while_none_does() {
        let [evening, night] = [false, true].map(|night| BackgroundConfiguration { night, ..Default::default() });
        let mut ride = Ride::new();
        let mut last = ride.late();
        assert_eq!(last, 0.0);
        for _ in 0..(BackgroundAnimator::CROSSFADE * 60.0) as usize + 1 {
            ride.step(1.0 / 60.0, &Pulse::default(), &night, 1.0);
            let late = ride.late();
            assert!((0.0..0.02).contains(&(late - last)), "from {last} to {late} in one picture");
            last = late;
        }
        assert_eq!(last, 1.0);
        ride.settle(&evening);
        assert_eq!(ride.late(), 0.0);
    }
}
