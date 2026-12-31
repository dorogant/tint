//! What a window with rain on it is drawn with, the train's and the car's alike: the place beyond it from
//! several points of view, what a lens, wet ground and the ride make of such a view, and the water on the pane.
//! None of it is carried over from one picture to the next.

pub(super) mod ways;

use super::gpu::{self, Canvas, Card, Given, Gone, PICTURE, Pass, Sizes, seen, through};
use crate::app::Tint;
use rune::compose::Frame;
use rune_gpu as g;
use std::ops::RangeInclusive;
use std::thread;
use tint_song::shader::train as shader;
use tint_song::train::{Layer, Sight, Wet};
use ways::{Depth, Many, Way};

/// Light, far above white where a lamp is. The fourth number is how near a pixel is.
const LIGHT: g::TextureFormat = g::TextureFormat::Rgba16Float;
/// The water on the pane: how much of it is at a pixel, and that times how large the drop is.
const WATER: g::TextureFormat = g::TextureFormat::Rg16Float;
/// Where a drop ran, and took the breath off the pane.
const RAN: g::TextureFormat = g::TextureFormat::R16Float;
const MARKS: g::TextureFormat = g::TextureFormat::Rg8Unorm;
const CLOUDS: g::TextureFormat = g::TextureFormat::R8Unorm;

/// What hangs in the pane and lies on it is drawn for the widest window there is, 2.4 times as wide as high.
pub(super) const ON_THE_PANE: [u32; 2] = [1440, 600];

/// What is done to a view as a whole.
#[derive(Clone, Copy)]
pub(super) enum Lens {
    /// Half as large.
    Halved,
    Blurred,
    DrawnOut,
    /// As the ride smears it.
    Moved,
}

/// What one of the two windows has that the other hasn't.
pub(super) struct Own {
    /// The sky and the ground beyond it, and the pane itself with all that lies on it.
    pub land: String,
    pub glass: String,
    /// The pictures the pane's shader is given.
    pub pictures: RangeInclusive<u32>,
    /// Whether trees go by.
    pub trees: bool,
}

pub(super) struct Shaders {
    /// By what they are given: the place, that and one picture (the clouds or the trees), that and what water
    /// mirrors as well, and the pane's size.
    place: g::BindGroupLayout,
    pictured: g::BindGroupLayout,
    land: g::BindGroupLayout,
    pane: g::BindGroupLayout,
    sky: g::RenderPipeline,
    ground: g::RenderPipeline,
    things: g::RenderPipeline,
    cutouts: g::RenderPipeline,
    trees: Option<g::RenderPipeline>,
    lamps: g::RenderPipeline,
    /// Drops that stand by themselves, those that flow together, those that run, and their tracks.
    still: g::RenderPipeline,
    drops: g::RenderPipeline,
    runners: g::RenderPipeline,
    tracks: g::RenderPipeline,
    lenses: [Pass; 4],
    glass: Pass,
}

/// The lists as the graphics chip has them.
#[derive(Default)]
struct Told {
    solid: Many,
    cut: Many,
    trees: Many,
    lamps: Many,
    drops: Many,
    runners: Many,
    tracks: Many,
}

/// All of it but the views a picture is drawn by way of, whose size and number are each window's own.
pub(super) struct Outside {
    shaders: Shaders,
    sampler: g::Sampler,
    once: Once,
    size: g::Buffer,
    /// What is in sight, and what water is on the pane.
    pub sight: Sight,
    pub wet: Wet,
    told: Told,
}

/// One view of the place.
pub(super) struct View {
    into: g::TextureView,
    depth: g::TextureView,
    /// Whether it has the ground under the sky: still water mirrors none.
    grounded: bool,
    behind: g::BindGroup,
    things: g::BindGroup,
    trees: Option<g::BindGroup>,
}

/// Something done to a view as a whole: what it is done to comes with what it is given.
pub(super) struct Step(Lens, g::TextureView, g::BindGroup);

impl Shaders {
    fn new(card: &Card, gone: Gone<'_>, own: &Own) -> Option<Shaders> {
        let (device, cache) = (&card.device, card.cache.as_ref());
        let (smooth, texture) = (|binding| gpu::sampler_entry(binding, true), |binding| gpu::texture_entry(binding, true));
        let [eye, there] = [ways::numbers(0), ways::numbers(1)];
        let place = ways::layout(device, &[eye, there]);
        let pictured = ways::layout(device, &[eye, there, smooth(2), texture(3)]);
        let land = ways::layout(device, &[eye, there, smooth(2), texture(3), texture(4), texture(5)]);
        let pane = ways::layout(device, &[eye]);
        let lit = |label, shaders, rows, blend, depth| Way { label, shaders, rows, format: LIGHT, blend, depth, samples: 1 };
        let wet = |label, shaders, rows, format, blend| Way { label, shaders, rows, format, blend, depth: Depth::None, samples: 1 };
        let one = |source: String, given: &g::BindGroupLayout, way: Way| Way::all(card, gone, &source, given, [way]).map(|[made]| made);
        let whole = tint_song::shader::VERTEX;
        // Direct3D takes seconds for some of them, so each module's are made beside the others'.
        let (one_each, trees, water, lenses, glass) = thread::scope(|threads| {
            let one_each = threads.spawn(|| {
                gpu::whole(gpu::at_once([
                    (own.land.clone(), &pictured, lit("outside sky", [whole, shader::SKY_FRAGMENT], 0, None, Depth::Seen)),
                    (own.land.clone(), &land, lit("outside land", [whole, shader::LAND_FRAGMENT], 0, None, Depth::Seen)),
                    (shader::things(), &place, lit("outside things", shader::THING, 4, None, Depth::Solid)),
                    (shader::cutouts(), &place, lit("outside cutouts", shader::CUTOUT, 4, None, Depth::Solid)),
                    (shader::lamps(), &place, lit("outside lamps", shader::LAMP, 2, ways::ADDED, Depth::Seen)),
                ], |(source, given, way)| one(source, given, way)))
            });
            let trees = threads.spawn(|| own.trees.then(|| one(shader::trees(), &pictured, lit("outside trees", shader::TREE, 4, ways::OVER, Depth::Seen))));
            let water = threads.spawn(|| {
                Way::all(card, gone, &shader::drops(), &pane, [
                    wet("outside still drops", shader::DROP, 2, WATER, ways::MOST),
                    wet("outside drops", shader::DROP, 2, WATER, ways::ADDED),
                    wet("outside runners", shader::RUNNER, 8, WATER, ways::ADDED),
                    wet("outside tracks", shader::TRACK, 2, RAN, ways::MOST),
                ])
            });
            let lenses = threads.spawn(|| {
                let module = gpu::module(device, "outside lenses", &shader::lens());
                let given: &[(u32, Given)] = &[(0, Given::Numbers), (1, Given::Picture), (2, Given::Sampler)];
                Pass::all(device, cache, &module, [
                    ("outside halved", shader::TAKEN_FRAGMENT, LIGHT, given),
                    ("outside blurred", shader::LENS_FRAGMENT, LIGHT, given),
                    ("outside drawn out", shader::TAIL_FRAGMENT, LIGHT, given),
                    ("outside moved", shader::MOVED_FRAGMENT, LIGHT, given),
                ], gone)
            });
            let module = gpu::module(device, "outside glass", &own.glass);
            let mut given = vec![(0, Given::Numbers), (1, Given::Sampler)];
            given.extend(own.pictures.clone().map(|binding| (binding, Given::Picture)));
            let glass = Pass::all(device, cache, &module, [("outside glass", shader::GLASS_FRAGMENT, PICTURE, &given)], gone);
            (one_each.join().ok().flatten(), trees.join().ok(), water.join().ok().flatten(), lenses.join().ok().flatten(), glass)
        });
        // None that are wanted for nothing, and not some that couldn't be made.
        let trees = match trees? {
            None => None,
            Some(made) => Some(made?),
        };
        let ([sky, ground, things, cutouts, lamps], [still, drops, runners, tracks], lenses, [glass]) = (one_each?, water?, lenses?, glass?);
        Some(Shaders { place, pictured, land, pane, sky, ground, things, cutouts, trees, lamps, still, drops, runners, tracks, lenses, glass })
    }
}

/// What never changes and is drawn once: what hands and brushes left on the glass, and the clouds. Worked out anew
/// for each picture, the clouds took a quarter of the time that all the sky and the ground take.
struct Once {
    marks: Canvas,
    clouds: Sizes,
    /// This one is drawn anew for a picture of another size: the drops of the breath on the pane.
    grain: Pass,
}

impl Once {
    fn new(card: &Card, gone: Gone<'_>) -> Option<Once> {
        let (device, cache) = (&card.device, card.cache.as_ref());
        let module = gpu::module(device, "outside once", &shader::once());
        let [marking, clouding, grain] = Pass::all(device, cache, &module, [
            ("outside marks", shader::MARKS_FRAGMENT, MARKS, &[]),
            ("outside clouds", shader::CLOUDS_FRAGMENT, CLOUDS, &[]),
            ("outside grain", shader::GRAIN_FRAGMENT, MARKS, &[]),
        ], gone)?;
        let halving = ways::halving(card, CLOUDS, gone)?;
        let marks = Canvas::new(device, "outside marks", ON_THE_PANE, MARKS);
        let clouds = Sizes::new(device, "outside clouds", shader::CLOUDS, CLOUDS, 5);
        card.handing(|encoder| {
            marking.draw(encoder, &marks.view, &marking.with(device, []));
            clouding.draw(encoder, &clouds.each[0], &clouding.with(device, []));
            ways::halve(encoder, device, &halving, &clouds);
        });
        Some(Once { marks, clouds, grain })
    }
}

impl Outside {
    /// Nothing if `gone` says that nobody waits for it.
    pub fn new(card: &Card, gone: Gone<'_>, own: &Own) -> Option<Outside> {
        let (shaders, once) = thread::scope(|threads| {
            let once = threads.spawn(|| Once::new(card, gone));
            (Shaders::new(card, gone, own), once.join().ok().flatten())
        });
        Some(Outside {
            shaders: shaders?,
            sampler: gpu::smooth_sampler(&card.device),
            once: once?,
            size: gpu::uniforms(&card.device, "outside size", size_of::<[f32; 4]>() as u64),
            sight: Sight::default(),
            wet: Wet::default(),
            told: Told::default(),
        })
    }

    /// Nothing shows it: the lists go, the shaders stay.
    pub fn release(&mut self) {
        (self.told, self.sight, self.wet) = Default::default();
    }

    /// Hands over what is in sight and what is on the pane, for a picture so many pixels large.
    pub fn tell(&mut self, f: &mut Frame<'_, Tint>, [width, height]: [f32; 2]) {
        f.write_buffer(&self.size, 0, bytemuck::bytes_of(&[width / height, 1.0 / height, 0.0, 0.0]));
        let (sight, wet, told) = (&self.sight, &self.wet, &mut self.told);
        told.solid.tell(f, &sight.solid);
        told.cut.tell(f, &sight.cut);
        told.trees.tell(f, &sight.trees);
        told.lamps.tell(f, &sight.lamps);
        told.drops.tell(f, &wet.drops);
        told.runners.tell(f, &wet.runners);
        told.tracks.tell(f, &wet.tracks);
    }

    /// Draws the place from one point of view: what hides something, the sky and the ground where nothing does, and
    /// then the trees and the lamps, the farthest first.
    pub fn look(&self, encoder: &mut g::CommandEncoder, view: &View) {
        let (shaders, told) = (&self.shaders, &self.told);
        let mut pass = ways::begin(encoder, &view.into, &view.depth);
        pass.set_bind_group(0, &view.things, &[]);
        pass.set_pipeline(&shaders.things);
        told.solid.draw(&mut pass, shader::THING_CORNERS);
        pass.set_pipeline(&shaders.cutouts);
        told.cut.draw(&mut pass, shader::THING_CORNERS);
        pass.set_bind_group(0, &view.behind, &[]);
        pass.set_pipeline(if view.grounded { &shaders.ground } else { &shaders.sky });
        pass.draw(0..3, 0..1);
        for Layer { trees, lamps, near } in &self.sight.layers {
            if let (false, Some(pipeline), Some(sheet)) = (trees.is_empty(), &shaders.trees, &view.trees) {
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, sheet, &[]);
                pass.set_blend_constant(g::Color { r: 0.0, g: 0.0, b: 0.0, a: f64::from(*near) });
                told.trees.draw_some(&mut pass, shader::CARD_CORNERS, trees.clone());
            }
            if !lamps.is_empty() {
                pass.set_pipeline(&shaders.lamps);
                pass.set_bind_group(0, &view.things, &[]);
                told.lamps.draw_some(&mut pass, shader::CARD_CORNERS, lamps.clone());
            }
        }
    }

    pub fn through(&self, encoder: &mut g::CommandEncoder, steps: &[Step]) {
        for Step(lens, into, given) in steps {
            self.shaders.lenses[*lens as usize].draw(encoder, into, given);
        }
    }

    /// Draws the pane into its picture: the water on it, where that ran, and then all of it.
    pub fn glaze(&self, encoder: &mut g::CommandEncoder, pane: &Glazed, picture: &Canvas) {
        let (shaders, told) = (&self.shaders, &self.told);
        {
            let mut pass = gpu::begin(encoder, &pane.water.view, g::LoadOp::Clear(g::Color::TRANSPARENT));
            pass.set_bind_group(0, &pane.size, &[]);
            let still = self.wet.still as u32;
            pass.set_pipeline(&shaders.still);
            told.drops.draw_some(&mut pass, shader::CARD_CORNERS, 0..still);
            pass.set_pipeline(&shaders.drops);
            told.drops.draw_some(&mut pass, shader::CARD_CORNERS, still..told.drops.count());
            pass.set_pipeline(&shaders.runners);
            told.runners.draw(&mut pass, shader::CARD_CORNERS);
        }
        {
            let mut pass = gpu::begin(encoder, &pane.ran.view, g::LoadOp::Clear(g::Color::TRANSPARENT));
            pass.set_bind_group(0, &pane.size, &[]);
            pass.set_pipeline(&shaders.tracks);
            told.tracks.draw(&mut pass, shader::CARD_CORNERS);
        }
        shaders.glass.draw(encoder, &picture.view, &pane.glass);
    }
}

/// What the pane is drawn by way of, and what its shader is given.
pub(super) struct Glazed {
    water: Canvas,
    ran: Canvas,
    size: g::BindGroup,
    glass: g::BindGroup,
}

/// What the views of a picture are put together with.
#[derive(Clone, Copy)]
pub(super) struct Bench<'a> {
    pub device: &'a g::Device,
    pub outside: &'a Outside,
}

impl Bench<'_> {
    /// Light, in a picture so many times as wide as it is high.
    pub fn canvas(&self, label: &str, aspect: f32, high: u32) -> Canvas {
        Canvas::new(self.device, label, [(high as f32 * aspect).round().max(1.0) as u32, high.max(1)], LIGHT)
    }

    /// The same at up to so many sizes.
    pub fn sizes(&self, label: &str, size: [u32; 2], most: u32) -> Sizes {
        Sizes::new(self.device, label, size, LIGHT, most)
    }

    /// Something that never changes, done to a view.
    pub fn step(&self, lens: Lens, way: [f32; 4], of: &g::TextureView, into: &g::TextureView) -> Step {
        self.given(lens, &ways::told(self.device, &way), of, into)
    }

    /// The same by numbers that do.
    pub fn given(&self, lens: Lens, numbers: &g::Buffer, of: &g::TextureView, into: &g::TextureView) -> Step {
        let given = [(0, numbers.as_entire_binding()), (1, seen(of)), (2, through(&self.outside.sampler))];
        Step(lens, into.clone(), self.outside.shaders.lenses[lens as usize].with(self.device, given))
    }

    /// A picture out of focus by so much of its height, across and then down.
    pub fn bell(&self, steps: &mut Vec<Step>, of: &g::TextureView, aspect: f32, high: u32, wide: f32) -> Canvas {
        let [across, down] = ["outside light across", "outside light"].map(|label| self.canvas(label, aspect, high));
        let k = 0.22 * wide;
        steps.push(self.step(Lens::Blurred, [k / aspect, 0.0, 0.0242, 0.0], of, &across.view));
        steps.push(self.step(Lens::Blurred, [0.0, k, 0.0242, 0.0], &across.view, &down.view));
        down
    }

    /// Every size of a view, each made of the one before it.
    pub fn halved(&self, steps: &mut Vec<Step>, sizes: &Sizes) {
        steps.extend(sizes.each.windows(2).map(|pair| self.step(Lens::Halved, [1.0, 1.0, 0.0, 0.0], &pair[0], &pair[1])));
    }

    /// The place as `eye` has it. `mirrored`: what its wet ground mirrors, as it is and drawn out; without them it has the sky
    /// alone and no ground, as still water does. `sheet`: the trees' pictures.
    pub fn view(&self, [eye, place]: [&g::Buffer; 2], into: &g::TextureView, depth: &g::TextureView, mirrored: Option<[&g::TextureView; 2]>, sheet: Option<&Sizes>) -> View {
        let Outside { shaders, sampler, once, .. } = self.outside;
        let (eye, place) = (eye.as_entire_binding(), place.as_entire_binding());
        let pictured = |sheet: &Sizes| ways::group(self.device, &shaders.pictured, [eye.clone(), place.clone(), through(sampler), seen(&sheet.every)]);
        let behind = match mirrored {
            Some([sharp, drawn_out]) => {
                let given = [eye.clone(), place.clone(), through(sampler), seen(&once.clouds.every), seen(sharp), seen(drawn_out)];
                ways::group(self.device, &shaders.land, given)
            }
            None => pictured(&once.clouds),
        };
        View {
            into: into.clone(),
            depth: depth.clone(),
            grounded: mirrored.is_some(),
            behind,
            things: ways::group(self.device, &shaders.place, [eye.clone(), place.clone()]),
            trees: sheet.map(pictured),
        }
    }

    /// The pane over a picture so large. `beyond`: what its shader is given besides the water, the marks and the breath.
    pub fn glazed(&self, encoder: &mut g::CommandEncoder, picture: [u32; 2], pane: &g::Buffer, beyond: &[(u32, &g::TextureView)]) -> Glazed {
        let (device, Outside { shaders, sampler, once, size, .. }) = (self.device, self.outside);
        let water = Canvas::new(device, "outside water", picture, WATER);
        let ran = Canvas::new(device, "outside tracks", picture.map(|side| side.div_ceil(2)), RAN);
        let grain = Canvas::new(device, "outside grain", picture, MARKS);
        once.grain.draw(encoder, &grain.view, &once.grain.with(device, []));
        let on_it = [(2, &water.view), (3, &ran.view), (9, &once.marks.view), (10, &grain.view)];
        let mut given = vec![(0, pane.as_entire_binding()), (1, through(sampler))];
        given.extend(on_it.iter().chain(beyond).map(|&(binding, view)| (binding, seen(view))));
        let glass = shaders.glass.with(device, given);
        Glazed { size: ways::group(device, &shaders.pane, [size.as_entire_binding()]), water, ran, glass }
    }
}
