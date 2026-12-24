//! The Mac's live backgrounds. Their motion and their shaders are the Mac's own
//! (`tint-song`, held to its numbers by a test there): they go by the beat, the
//! melody and the chords, by the phrases that come back in a song and by its
//! changes of instruments. Only the passes that run the shaders are Rune's.
//! Fluid and Beams are drawn here. Chladni, Prism, Train and Car have files of
//! their own, for what they show moves by itself.

use super::car::Car;
use super::chladni::{Plate, Sand};
use super::gpu::{self, Canvas, Card, Gone, Pass, Reads};
use super::murmur;
use super::prism::{self, Glass};
use super::rough::{Rough, Sheet};
use super::train::Train;
use super::{Cover, Feed, HOUR};
use crate::app::Tint;
use crate::settings::Background;
use rune::compose::Frame;
use rune_gpu as g;
use tint_song::car::Drive;
use tint_song::train::Ride;
use tint_song::{BackgroundAnimator, BackgroundConfiguration, BackgroundKind, BeamUniforms, FluidUniforms, SpectrumFrame, shader};

/// One background's motion between frames.
pub(crate) struct Motion {
    kind: BackgroundKind,
    pub(super) animator: BackgroundAnimator,
    dressed: Option<BackgroundConfiguration>,
    /// What Chladni's sand lies on. The animator beside it only keeps the clock, the colours and the beat.
    pub(super) plate: Option<Plate>,
    /// What Prism's lamp is seen through, in the same way.
    pub(super) glass: Option<Box<Glass>>,
    /// Where the train is and what goes by, in the same way. It sets out when somebody first looks.
    ride: Option<Box<Ride>>,
    /// And where the car is.
    drive: Option<Box<Drive>>,
}

/// The listener's knobs and the cover's colours, as the animator takes them.
fn configuration(kind: BackgroundKind, background: &Background, colors: [[f32; 3]; 4], neutral: bool) -> BackgroundConfiguration {
    let tuning = background.now.tuning;
    BackgroundConfiguration {
        kind,
        colors: colors.to_vec(),
        neutral,
        reactivity: tuning.reactivity,
        speed: tuning.speed,
        glow: tuning.glow,
        punch: tuning.punch,
        vividness: tuning.vividness,
        beam_count: usize::from(tuning.beams),
        strobe: background.strobe && kind == BackgroundKind::Beams,
        blur: background.blur,
        figure_size: background.figures,
        night: background.night,
    }
}

impl Motion {
    /// At rest, as a window that opens with nothing playing shows it, and the picker: in the light
    /// a quiet song leaves behind. From nothing at all Beams' lamps were out, and it was a black window.
    pub fn new(kind: BackgroundKind) -> Motion {
        let mut animator = BackgroundAnimator::new();
        animator.configure(BackgroundConfiguration { kind, ..Default::default() }, false);
        // Out of four seconds of silence, as far back as the detector listens. Without them it takes no
        // opening for a step up, and the lamps on the floor, which come on with one, were left at 0.30
        // where they had 0.52. Silence itself moves nothing.
        for _ in 0..120 {
            animator.receive(&SpectrumFrame::QUIET);
        }
        for frame in murmur::opening() {
            animator.receive(&frame);
            animator.step(BackgroundAnimator::ANALYSIS_INTERVAL);
        }
        while !animator.is_at_rest() {
            animator.coast(0.1);
        }
        let plate = (kind == BackgroundKind::Chladni).then(Plate::default);
        let glass = (kind == BackgroundKind::Prism).then(Box::default);
        Motion { kind, animator, dressed: None, plate, glass, ride: None, drive: None }
    }

    /// The cover's colours and the listener's knobs. New colours crossfade over
    /// `BackgroundAnimator::CROSSFADE` while the background moves, and apply at
    /// once while it doesn't; a knob answers at once either way.
    pub fn dress(&mut self, feed: &Feed, moving: bool) {
        let wanted = configuration(self.kind, &feed.background, feed.wanted, feed.neutral);
        if self.dressed.as_ref() != Some(&wanted) {
            // The first colours are simply what it is; there is nothing to fade from.
            let animated = moving && self.dressed.as_ref().is_some_and(|worn| worn.colors != wanted.colors);
            self.dressed = Some(wanted.clone());
            self.animator.configure(wanted, animated);
        } else if !moving {
            self.animator.settle();
        }
        if let Some(plate) = &mut self.plate {
            plate.set_up(feed.background.physical, feed.background.off_center, feed.background.figures);
        }
        if self.kind == BackgroundKind::Train {
            let sets_out = self.ride.is_none();
            let ride = self.ride.get_or_insert_default();
            if sets_out || !moving {
                ride.settle(self.animator.configuration());
            }
        }
        if self.kind == BackgroundKind::Car {
            let sets_out = self.drive.is_none();
            let drive = self.drive.get_or_insert_default();
            if sets_out || !moving {
                drive.settle(self.animator.configuration());
            }
        }
    }

    /// Starts over if it has run for long, while nobody can see that it does. The shared clocks count
    /// in 32 bits: after a day and a half of music everything goes in steps.
    pub fn rewind(&mut self) {
        if self.animator.elapsed() > HOUR {
            *self = Motion::new(self.kind);
        }
    }

    /// Another song is playing. The first frame that is heard of one says so itself (`SpectrumFrame::cut`);
    /// this is for the songs nobody hears, where the last tone of the one before would ring on in the plate.
    pub fn new_song(&mut self) {
        if let Some(plate) = &mut self.plate {
            plate.restart();
        }
    }

    pub fn hear(&mut self, frame: &SpectrumFrame) {
        // The sand stays where it lies, as the rest of the picture does; the plate under it begins anew.
        if frame.cut {
            self.new_song();
        }
        self.animator.receive(frame);
        if let Some(plate) = &mut self.plate {
            plate.receive(frame, &self.animator.pulse(), self.animator.configuration());
        }
        if let Some(glass) = &mut self.glass {
            glass.receive(frame, &self.animator.pulse(), self.animator.configuration());
        }
        if let Some(ride) = &mut self.ride {
            ride.receive(&self.animator.pulse(), self.animator.configuration());
        }
        if let Some(drive) = &mut self.drive {
            drive.receive(&self.animator.pulse(), self.animator.configuration());
        }
    }

    pub fn step(&mut self, dt: f32) {
        self.animator.step(dt);
        self.shake(dt);
    }

    pub fn coast(&mut self, dt: f32) {
        self.animator.coast(dt);
        self.shake(dt);
    }

    fn shake(&mut self, dt: f32) {
        if let Some(plate) = &mut self.plate {
            plate.step(dt, &self.animator.pulse(), self.animator.configuration(), self.animator.momentum());
        }
        if let Some(glass) = &mut self.glass {
            glass.step(dt, &self.animator.pulse(), self.animator.configuration(), self.animator.momentum());
        }
        if let Some(ride) = &mut self.ride {
            ride.step(dt, &self.animator.pulse(), self.animator.configuration(), self.animator.momentum());
        }
        if let Some(drive) = &mut self.drive {
            drive.step(dt, &self.animator.pulse(), self.animator.configuration(), self.animator.momentum());
        }
    }

    pub fn is_at_rest(&self) -> bool {
        self.animator.is_at_rest()
    }

    /// Prism's lamp goes and stands behind the playing cover, in a `window` of so many pixels, or
    /// back to where it was. A page comes and goes while a song is paused as well. True while it is
    /// still on its way. And it rains on as much of the train's window, or the car's, as there is.
    pub fn gather(&mut self, cover: Option<Cover>, window: [f32; 2], still: bool, dt: f32) -> bool {
        let at = cover.filter(|cover| cover.large).map(|cover| cover.at);
        let aspect = window[0] / window[1].max(1.0);
        if let Some(ride) = &mut self.ride {
            ride.widen(aspect);
        }
        if let Some(drive) = &mut self.drive {
            drive.widen(aspect);
        }
        self.glass.as_mut().is_some_and(|glass| glass.gather(at, aspect, still, dt))
    }

    /// Where that has it now, and how far it is with it.
    pub fn gathered(&self) -> [f32; 3] {
        self.glass.as_ref().map_or([0.0; 3], |glass| glass.gathered())
    }

    /// The grain of the glass in front of a picture `aspect` as wide as it is high, in a window with `scale`
    /// pixels to a point, with `share` of its strength: Prism's is rough, and no other has any.
    pub fn rough(&self, aspect: f32, scale: f32, share: f32) -> Rough {
        self.glass.as_ref().map_or(Rough::default(), |glass| glass.rough(aspect, scale, share * (0.55 + 0.45 * self.animator.configuration().blur)))
    }
}

/// Beams' smoke: how thick the fog is and how it billows, two numbers a pixel.
const HAZE: g::TextureFormat = g::TextureFormat::Rg16Float;

/// Beams draws its smoke small first and the light over it.
struct Smoke {
    pass: Pass,
    group: g::BindGroup,
    /// The smoke for a picture of one size, and the light pass's view of it.
    haze: Option<([u32; 2], Canvas, g::BindGroup)>,
}

/// The passes that draw one of the Mac's backgrounds into its picture.
pub(crate) enum Painter {
    Plain(Plain),
    Chladni(Box<Sand>),
    Car(Box<Car>),
    Train(Box<Train>),
    Prism(prism::Renderer),
}

impl Painter {
    /// Nothing if `gone` says that nobody waits for it, asked before each shader.
    pub fn new(card: &Card, kind: BackgroundKind, gone: Gone<'_>) -> Option<Painter> {
        let (device, cache) = (&card.device, card.cache.as_ref());
        Some(match kind {
            BackgroundKind::Chladni => Painter::Chladni(Box::new(Sand::new(device, cache, gone)?)),
            BackgroundKind::Car => Painter::Car(Box::new(Car::new(card, gone)?)),
            BackgroundKind::Train => Painter::Train(Box::new(Train::new(card, gone)?)),
            BackgroundKind::Prism => Painter::Prism(prism::Renderer::new(card, gone)?),
            _ => Painter::Plain(Plain::new(device, cache, kind, gone)?),
        })
    }

    /// `scale` is the picture's pixels to the point.
    pub fn draw(&mut self, f: &mut Frame<'_, Tint>, motion: &Motion, picture: &Canvas, scale: f32) {
        match self {
            Painter::Plain(plain) => plain.draw(f, &motion.animator, picture),
            Painter::Chladni(sand) => {
                if let Some(plate) = &motion.plate {
                    sand.draw(f, &motion.animator, plate, picture, scale);
                }
            }
            Painter::Car(car) => {
                if let Some(drive) = &motion.drive {
                    car.draw(f, drive, &motion.animator, picture);
                }
            }
            Painter::Train(train) => {
                if let Some(ride) = &motion.ride {
                    train.draw(f, ride, &motion.animator, picture);
                }
            }
            Painter::Prism(prism) => {
                if let Some(glass) = &motion.glass {
                    prism.draw(f, glass, &motion.animator, picture);
                }
            }
        }
    }

    /// The rough glass in front of its picture, where it has any.
    pub fn sheet(&self) -> Option<&Sheet> {
        if let Painter::Prism(prism) = self { Some(&prism.sheet) } else { None }
    }

    pub fn sheet_mut(&mut self) -> Option<&mut Sheet> {
        if let Painter::Prism(prism) = self { Some(&mut prism.sheet) } else { None }
    }

    /// True while it keeps something it drew into on the way to its picture, or the picture itself.
    pub fn holds(&self) -> bool {
        match self {
            Painter::Plain(plain) => plain.smoke.as_ref().is_some_and(|smoke| smoke.haze.is_some()),
            Painter::Chladni(sand) => sand.holds(),
            Painter::Car(car) => car.holds(),
            Painter::Train(train) => train.holds(),
            Painter::Prism(prism) => prism.sheet.is_over_a_picture(),
        }
    }

    /// True for one that keeps much besides: the train's trees, its clouds and the marks on its glass are 24 MB.
    pub fn is_large(&self) -> bool {
        matches!(self, Painter::Train(_))
    }

    /// Nothing shows the kind now: what it drew into goes, the shaders stay.
    pub fn release(&mut self) {
        match self {
            Painter::Plain(plain) => plain.release(),
            Painter::Chladni(sand) => sand.release(),
            Painter::Car(car) => car.release(),
            Painter::Train(train) => train.release(),
            Painter::Prism(prism) => prism.sheet.release(),
        }
    }
}

/// What Beams' lamps give together before they are held back, and the most they are let go past it.
const FREE: f32 = 7.0;
const PAST: f32 = 2.0;

/// Every other kind's shader keeps its light to what white text can sit on. This one adds its
/// beams up, and a pale cover's went past it with the knobs of Intense and Club: at a kick a tenth
/// of the window was over 0.77, where 0.62 is the most. All lamps are held back alike, so that the
/// beams keep their white cores, and hardly at all with the knobs as they come.
fn held(mut light: BeamUniforms) -> BeamUniforms {
    let luma = |color: &[f32; 4]| 0.2126 * color[0] + 0.7152 * color[1] + 0.0722 * color[2];
    let truss: f32 = light.heads.iter().zip(&light.tints).map(|(head, tint)| head[1] * luma(tint)).sum();
    let floor: f32 = light.floor_heads.iter().zip(&light.floor_tints).map(|(head, tint)| head[3] * luma(tint)).sum();
    // The floor's stand further apart. A cover without a colour has its beams drawn an eighth brighter.
    let all = (truss + 0.5 * floor) * (1.0 + 0.12 * light.haze[3]);
    if all > FREE {
        let kept = (FREE + PAST * (1.0 - ((FREE - all) / PAST).exp())) / all;
        light.heads.iter_mut().for_each(|head| head[1] *= kept);
        light.floor_heads.iter_mut().for_each(|head| head[3] *= kept);
    }
    light
}

/// A background whose shader needs nothing but its numbers, and Beams, which draws its smoke before the light.
pub(crate) struct Plain {
    kind: BackgroundKind,
    pass: Pass,
    numbers: g::Buffer,
    /// What the pass is given when its numbers are all it reads.
    group: Option<g::BindGroup>,
    smoke: Option<Smoke>,
}

impl Plain {
    fn new(device: &g::Device, cache: Option<&g::PipelineCache>, kind: BackgroundKind, gone: Gone<'_>) -> Option<Plain> {
        // The picture is kept as the display takes it, so each kind's entry point
        // for a target that doesn't encode is the right one.
        let (label, source, fragment, bytes) = match kind {
            BackgroundKind::Beams => ("beams", shader::beams(), shader::BEAMS_FRAGMENT, size_of::<BeamUniforms>()),
            _ => ("fluid", shader::fluid(), shader::FLUID_FRAGMENT, size_of::<FluidUniforms>()),
        };
        let module = gpu::module(device, label, &source);
        let numbers = gpu::uniforms(device, label, bytes as u64);
        if gone() {
            return None;
        }
        if kind != BackgroundKind::Beams {
            let pass = Pass::over(device, cache, label, &module, fragment, gpu::PICTURE, Reads::Nothing);
            let group = Some(pass.group(device, &numbers, None));
            return Some(Plain { kind, pass, numbers, group, smoke: None });
        }
        let [pass, small] = gpu::whole(gpu::at_once([false, true], |smoke| {
            gpu::sound(device, label, || {
                Some(if smoke {
                    Pass::new(device, cache, "beams smoke", &module, shader::HAZE_FRAGMENT, HAZE, Reads::Nothing)
                } else {
                    Pass::over(device, cache, label, &module, fragment, gpu::PICTURE, Reads::Smoothed)
                })
            })
        }))?;
        let group = small.group(device, &numbers, None);
        Some(Plain { kind, pass, numbers, group: None, smoke: Some(Smoke { pass: small, group, haze: None }) })
    }

    fn release(&mut self) {
        if let Some(smoke) = &mut self.smoke {
            smoke.haze = None;
        }
    }

    fn draw(&mut self, f: &mut Frame<'_, Tint>, animator: &BackgroundAnimator, picture: &Canvas) {
        let (width, height) = (picture.size[0] as f32, picture.size[1] as f32);
        match self.kind {
            BackgroundKind::Beams => {
                f.write_buffer(&self.numbers, 0, bytemuck::bytes_of(&held(animator.beam_uniforms(width, height))));
            }
            _ => f.write_buffer(&self.numbers, 0, bytemuck::bytes_of(&animator.fluid_uniforms(width, height))),
        }
        // Fluid and Beams let a tenth of what is behind them through. On the Mac that is the
        // layer under theirs; here it is laid in, for the window's glass looks through a
        // picture that is whole.
        let ground = rune_gpu::LoadOp::Clear(gpu::shown(super::GROUND));
        if let Some(group) = &self.group {
            self.pass.draw_on(f.encoder, &picture.view, group, ground, None);
        }
        let Some(smoke) = &mut self.smoke else { return };
        if smoke.haze.as_ref().is_none_or(|(size, ..)| *size != picture.size) {
            // A quarter of the picture each way, as on the Mac: the smoke has no
            // detail finer than that, and the light reads it through a smooth filter.
            let canvas = Canvas::new(f.device, "beams smoke", picture.size.map(|side| side.div_ceil(4).max(1)), HAZE);
            let light = self.pass.group(f.device, &self.numbers, Some(&canvas.view));
            smoke.haze = Some((picture.size, canvas, light));
        }
        let Some((_, haze, light)) = &smoke.haze else { return };
        smoke.pass.draw(f.encoder, &haze.view, &smoke.group);
        self.pass.draw_on(f.encoder, &picture.view, light, ground, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backdrop::PORTED;
    use crate::settings::Tuning;

    #[test]
    fn a_background_nobody_has_played_is_at_rest_and_a_step_sets_it_moving() {
        for kind in PORTED {
            let mut motion = Motion::new(kind);
            assert!(motion.is_at_rest(), "{kind:?} opens moving");
            motion.step(1.0 / 60.0);
            assert!(!motion.is_at_rest(), "{kind:?} did not start");
            // Paused, it runs down over the Mac's 2.2 s and stops there.
            for _ in 0..(BackgroundAnimator::WIND_DOWN * 60.0) as usize + 2 {
                motion.coast(1.0 / 60.0);
            }
            assert!(motion.is_at_rest(), "{kind:?} is still moving {} s after the pause", BackgroundAnimator::WIND_DOWN);
        }
    }

    #[test]
    fn a_window_that_opens_on_beams_has_the_lamps_on_the_floor_lit_too() {
        let light = Motion::new(BackgroundKind::Beams).animator.beam_uniforms(16.0, 10.0);
        let truss = light.heads.iter().map(|lamp| lamp[1]).fold(0.0, f32::max);
        let floor = light.floor_heads.iter().map(|lamp| lamp[3]).fold(0.0, f32::max);
        assert!(truss > 0.5 && floor > 0.45, "{truss} above and {floor} below");
    }

    #[test]
    fn a_background_that_ran_for_an_hour_starts_over_where_nobody_can_see_it() {
        for kind in PORTED {
            let mut motion = Motion::new(kind);
            motion.step(0.1);
            let ran = motion.animator.elapsed();
            motion.rewind();
            assert_eq!(motion.animator.elapsed(), ran, "{kind:?} starts over at once");
            for _ in 0..(HOUR / 0.1) as usize {
                motion.step(0.1);
            }
            motion.rewind();
            assert!(motion.animator.elapsed() < 60.0 && motion.is_at_rest(), "{kind:?} goes on from {} s", motion.animator.elapsed());
        }
    }

    #[test]
    fn every_knob_reaches_the_animator() {
        let mut background = Background { strobe: true, blur: 0.4, figures: 1.6, ..Background::default() };
        background.tune(|look| look.tuning = Tuning { reactivity: 0.3, speed: 0.6, glow: 0.9, vividness: 1.2, punch: 1.5, beams: 8 });
        let worn = configuration(BackgroundKind::Beams, &background, [[0.5; 3]; 4], true);
        assert_eq!([worn.reactivity, worn.speed, worn.glow, worn.vividness, worn.punch], [0.3, 0.6, 0.9, 1.2, 1.5]);
        assert_eq!((worn.beam_count, worn.strobe, worn.blur, worn.figure_size, worn.neutral), (8, true, 0.4, 1.6, true));
        // Untouched, it is what the Mac draws before anything is changed.
        let plain = configuration(BackgroundKind::Fluid, &Background::default(), [[0.5; 3]; 4], false);
        assert_eq!(plain, BackgroundConfiguration { colors: vec![[0.5; 3]; 4], ..Default::default() });
    }
}
