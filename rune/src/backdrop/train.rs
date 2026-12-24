//! The evening train: a compartment window with the land going by beyond it. What there is, and where, is
//! worked out in `tint_song::train`; here it is drawn.
//!
//! The land is drawn three times a picture: as the glass shows it, wide for the drops on the glass, each of
//! which holds all of it upside down, and as still water has it. Then come the lights' glow, the water on
//! the pane, and the pane itself over all of that. None of it is carried over from one picture to the next.

mod forest;
mod ways;

use super::gpu::{self, Canvas, Card, Given, Gone, PICTURE, Pass, Sizes, seen, through};
use crate::app::Tint;
use rune::compose::Frame;
use rune_gpu as g;
use std::thread;
use tint_song::BackgroundAnimator;
use tint_song::shader::train as shader;
use tint_song::train::{Eye, Layer, Pane, Place, Ride, Scene, Sight, Wet, around};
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
const ON_THE_PANE: [u32; 2] = [1440, 600];

/// As it hangs in the pane: what each of four lights does there, side by side. It was traced once
/// (a ray a pixel for each of 900 rounds), for no graphics chip has the time while a song plays.
const COMPARTMENT: &[u8] = include_bytes!("../../assets/compartment.png");

/// Which of the three views of the land.
#[derive(Clone, Copy)]
enum From {
    Glass,
    Drop,
    Water,
}

/// What is done to a view as a whole.
#[derive(Clone, Copy)]
enum Lens {
    /// Half as large.
    Halved,
    Blurred,
    DrawnOut,
    /// As the ride smears it.
    Moved,
}

struct Shaders {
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
    trees: g::RenderPipeline,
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

pub(crate) struct Train {
    shaders: Shaders,
    sampler: g::Sampler,
    /// The trees' pictures, and the compartment's.
    sheet: Sizes,
    room: g::TextureView,
    once: Once,
    eyes: [g::Buffer; 3],
    place: g::Buffer,
    pane: g::Buffer,
    size: g::Buffer,
    moves: g::Buffer,
    sight: Sight,
    wet: Wet,
    told: Told,
    views: Option<Views>,
}

/// One view of the land.
struct View {
    into: g::TextureView,
    depth: g::TextureView,
    /// Whether it has the ground under the sky: still water mirrors none.
    grounded: bool,
    behind: g::BindGroup,
    things: g::BindGroup,
    trees: g::BindGroup,
}

/// Something done to a view as a whole: what it is done to comes with what it is given.
struct Step(Lens, g::TextureView, g::BindGroup);

/// What a picture of one size is drawn by way of: 30 MB of it in a window of 1360x860 points. It goes when
/// nothing shows the train.
struct Views {
    picture: [u32; 2],
    mirrored: View,
    drawn_out: Vec<Step>,
    wide: View,
    direct: View,
    after: Vec<Step>,
    water: Canvas,
    ran: Canvas,
    size: g::BindGroup,
    glass: g::BindGroup,
}

/// How many pixels high the land is drawn as the glass shows it, and as a drop and still water see it.
fn high(picture: [u32; 2]) -> [u32; 2] {
    let high = picture[1] as f32;
    // Beyond a pane and a moving train nothing is sharp to the pixel.
    [(high * 0.85).clamp(1.0, 1000.0) as u32, (high * 0.42).clamp(240.0, 420.0) as u32]
}

impl Shaders {
    fn new(card: &Card, gone: Gone<'_>) -> Option<Shaders> {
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
        let (one_each, water, lenses, glass) = thread::scope(|threads| {
            let one_each = threads.spawn(|| {
                gpu::whole(gpu::at_once([
                    (shader::land(), &pictured, lit("train sky", [whole, shader::SKY_FRAGMENT], 0, None, Depth::Seen)),
                    (shader::land(), &land, lit("train land", [whole, shader::LAND_FRAGMENT], 0, None, Depth::Seen)),
                    (shader::things(), &place, lit("train things", shader::THING, 4, None, Depth::Solid)),
                    (shader::cutouts(), &place, lit("train cutouts", shader::CUTOUT, 4, None, Depth::Solid)),
                    (shader::trees(), &pictured, lit("train trees", shader::TREE, 4, ways::OVER, Depth::Seen)),
                    (shader::lamps(), &place, lit("train lamps", shader::LAMP, 2, ways::ADDED, Depth::Seen)),
                ], |(source, given, way)| one(source, given, way)))
            });
            let water = threads.spawn(|| {
                Way::all(card, gone, &shader::drops(), &pane, [
                    wet("train still drops", shader::DROP, 2, WATER, ways::MOST),
                    wet("train drops", shader::DROP, 2, WATER, ways::ADDED),
                    wet("train runners", shader::RUNNER, 8, WATER, ways::ADDED),
                    wet("train tracks", shader::TRACK, 2, RAN, ways::MOST),
                ])
            });
            let lenses = threads.spawn(|| {
                let module = gpu::module(device, "train lenses", &shader::lens());
                let given: &[(u32, Given)] = &[(0, Given::Numbers), (1, Given::Picture), (2, Given::Sampler)];
                Pass::all(device, cache, &module, [
                    ("train halved", shader::TAKEN_FRAGMENT, LIGHT, given),
                    ("train blurred", shader::LENS_FRAGMENT, LIGHT, given),
                    ("train drawn out", shader::TAIL_FRAGMENT, LIGHT, given),
                    ("train moved", shader::MOVED_FRAGMENT, LIGHT, given),
                ], gone)
            });
            let module = gpu::module(device, "train glass", &shader::glass());
            let mut given = vec![(0, Given::Numbers), (1, Given::Sampler)];
            given.extend((2..=10).map(|binding| (binding, Given::Picture)));
            let glass = Pass::all(device, cache, &module, [("train glass", shader::GLASS_FRAGMENT, PICTURE, &given)], gone);
            (one_each.join().ok().flatten(), water.join().ok().flatten(), lenses.join().ok().flatten(), glass)
        });
        let ([sky, ground, things, cutouts, trees, lamps], [still, drops, runners, tracks], lenses, [glass]) = (one_each?, water?, lenses?, glass?);
        Some(Shaders { place, pictured, land, pane, sky, ground, things, cutouts, trees, lamps, still, drops, runners, tracks, lenses, glass })
    }
}

/// The compartment as the glass shader reads it: the four lights in the four channels of a pixel.
fn compartment(card: &Card) -> Option<g::TextureView> {
    let [width, height] = ON_THE_PANE;
    let (wide, tall, pixels) = rune::raster_rgba_contain(COMPARTMENT, width, height, rune::ImageLimits::new()).ok()?;
    if [wide, tall] != ON_THE_PANE {
        return None;
    }
    let size = [width / 2, height / 2];
    let at = |x: u32, y: u32| pixels[((y * width + x) * 4) as usize];
    let regrouped: Vec<u8> = (0..size[1])
        .flat_map(|y| (0..size[0]).flat_map(move |x| [(x, y), (x + size[0], y), (x, y + size[1]), (x + size[0], y + size[1])]))
        .map(|(x, y)| at(x, y))
        .collect();
    let texture = gpu::written(&card.device, "train compartment", size);
    gpu::write(&card.queue, &texture, size, &regrouped);
    Some(texture.create_view(&Default::default()))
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
        let module = gpu::module(device, "train once", &shader::once());
        let [marking, clouding, grain] = Pass::all(device, cache, &module, [
            ("train marks", shader::MARKS_FRAGMENT, MARKS, &[]),
            ("train clouds", shader::CLOUDS_FRAGMENT, CLOUDS, &[]),
            ("train grain", shader::GRAIN_FRAGMENT, MARKS, &[]),
        ], gone)?;
        let halving = ways::halving(card, CLOUDS, gone)?;
        let marks = Canvas::new(device, "train marks", ON_THE_PANE, MARKS);
        let clouds = Sizes::new(device, "train clouds", shader::CLOUDS, CLOUDS, 5);
        card.handing(|encoder| {
            marking.draw(encoder, &marks.view, &marking.with(device, []));
            clouding.draw(encoder, &clouds.each[0], &clouding.with(device, []));
            ways::halve(encoder, device, &halving, &clouds);
        });
        Some(Once { marks, clouds, grain })
    }
}

impl Train {
    /// Nothing if `gone` says that nobody waits for it.
    pub fn new(card: &Card, gone: Gone<'_>) -> Option<Train> {
        let (shaders, sheet, once) = thread::scope(|threads| {
            let sheet = threads.spawn(|| forest::plant(card, gone));
            let once = threads.spawn(|| Once::new(card, gone));
            (Shaders::new(card, gone), sheet.join().ok().flatten(), once.join().ok().flatten())
        });
        let numbers = |label, bytes: usize| gpu::uniforms(&card.device, label, bytes as u64);
        Some(Train {
            shaders: shaders?,
            sampler: gpu::smooth_sampler(&card.device),
            sheet: sheet?,
            room: compartment(card)?,
            once: once?,
            eyes: [(); 3].map(|()| numbers("train eye", size_of::<Eye>())),
            place: numbers("train place", size_of::<Place>()),
            pane: numbers("train pane", size_of::<Pane>()),
            size: numbers("train size", size_of::<[f32; 4]>()),
            moves: numbers("train moves", size_of::<[f32; 4]>()),
            sight: Sight::default(),
            wet: Wet::default(),
            told: Told::default(),
            views: None,
        })
    }

    pub fn holds(&self) -> bool {
        self.views.is_some()
    }

    /// Nothing shows it: what it draws by way of goes, and so do the lists. The shaders and the trees stay.
    pub fn release(&mut self) {
        (self.views, self.told, self.sight, self.wet) = Default::default();
    }

    pub fn draw(&mut self, f: &mut Frame<'_, Tint>, ride: &Ride, animator: &BackgroundAnimator, picture: &Canvas) {
        let [width, height] = picture.size.map(|side| side.max(1) as f32);
        let aspect = width / height;
        ride.gather(aspect, &mut self.sight);
        ride.wet(aspect, &mut self.wet);
        let scene = ride.scene(animator, picture.size, high(picture.size));
        if self.views.as_ref().is_none_or(|views| views.picture != picture.size) {
            self.views = Some(self.views(f, picture.size, &scene));
        }
        for (buffer, eye) in self.eyes.iter().zip(&scene.eyes) {
            f.write_buffer(buffer, 0, bytemuck::bytes_of(eye));
        }
        f.write_buffer(&self.place, 0, bytemuck::bytes_of(&scene.place));
        f.write_buffer(&self.pane, 0, bytemuck::bytes_of(&scene.pane));
        f.write_buffer(&self.size, 0, bytemuck::bytes_of(&[aspect, 1.0 / height, 0.0, 0.0]));
        let (sight, wet, told) = (&self.sight, &self.wet, &mut self.told);
        told.solid.tell(f, &sight.solid);
        told.cut.tell(f, &sight.cut);
        told.trees.tell(f, &sight.trees);
        told.lamps.tell(f, &sight.lamps);
        told.drops.tell(f, &wet.drops);
        told.runners.tell(f, &wet.runners);
        told.tracks.tell(f, &wet.tracks);
        let Some(views) = &self.views else { return };
        f.write_buffer(&self.moves, 0, bytemuck::bytes_of(&[scene.moves, views.pixel(), 0.0, 0.0]));

        let encoder = &mut *f.encoder;
        self.look(encoder, &views.mirrored);
        self.through(encoder, &views.drawn_out);
        self.look(encoder, &views.wide);
        self.look(encoder, &views.direct);
        self.through(encoder, &views.after);
        let shaders = &self.shaders;
        {
            let mut pass = gpu::begin(encoder, &views.water.view, g::LoadOp::Clear(g::Color::TRANSPARENT));
            pass.set_bind_group(0, &views.size, &[]);
            let still = wet.still as u32;
            pass.set_pipeline(&shaders.still);
            self.told.drops.draw_some(&mut pass, shader::CARD_CORNERS, 0..still);
            pass.set_pipeline(&shaders.drops);
            self.told.drops.draw_some(&mut pass, shader::CARD_CORNERS, still..self.told.drops.count());
            pass.set_pipeline(&shaders.runners);
            self.told.runners.draw(&mut pass, shader::CARD_CORNERS);
        }
        {
            let mut pass = gpu::begin(encoder, &views.ran.view, g::LoadOp::Clear(g::Color::TRANSPARENT));
            pass.set_bind_group(0, &views.size, &[]);
            pass.set_pipeline(&shaders.tracks);
            self.told.tracks.draw(&mut pass, shader::CARD_CORNERS);
        }
        shaders.glass.draw(encoder, &picture.view, &views.glass);
    }

    /// Draws the land from one place: what hides something, the sky and the ground where nothing does, and then the
    /// trees and the lamps, the farthest first.
    fn look(&self, encoder: &mut g::CommandEncoder, view: &View) {
        let (shaders, told) = (&self.shaders, &self.told);
        let mut pass = ways::begin(encoder, &view.into, None, &view.depth);
        pass.set_bind_group(0, &view.things, &[]);
        pass.set_pipeline(&shaders.things);
        told.solid.draw(&mut pass, shader::THING_CORNERS);
        pass.set_pipeline(&shaders.cutouts);
        told.cut.draw(&mut pass, shader::THING_CORNERS);
        pass.set_bind_group(0, &view.behind, &[]);
        pass.set_pipeline(if view.grounded { &shaders.ground } else { &shaders.sky });
        pass.draw(0..3, 0..1);
        for Layer { trees, lamps, near } in &self.sight.layers {
            if !trees.is_empty() {
                pass.set_pipeline(&shaders.trees);
                pass.set_bind_group(0, &view.trees, &[]);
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

    fn through(&self, encoder: &mut g::CommandEncoder, steps: &[Step]) {
        for Step(lens, into, given) in steps {
            self.shaders.lenses[*lens as usize].draw(encoder, into, given);
        }
    }

    fn views(&self, f: &mut Frame<'_, Tint>, picture: [u32; 2], scene: &Scene) -> Views {
        let Train { shaders, sampler, once, .. } = self;
        let device = f.device;
        let aspect = picture[0] as f32 / picture[1].max(1) as f32;
        let canvas = |label, aspect: f32, high: u32| Canvas::new(device, label, [(high as f32 * aspect).round().max(1.0) as u32, high.max(1)], LIGHT);
        let [fine, coarse] = high(picture);
        let direct = canvas("train view", aspect, fine);
        let [half_wide, half_high] = around(aspect);
        let widely = half_wide / half_high;
        let mirrored = canvas("train mirrored", widely, coarse);
        // The smallest drop, two pixels wide, holds a sixth of its height in a pixel.
        let wide = Sizes::new(device, "train wide view", mirrored.size, LIGHT, 7);
        // The two that are as large as each other are drawn one after the other.
        let depth = ways::depth(device, mirrored.size, 1);

        let step = |lens: Lens, way: [f32; 4], of: &g::TextureView, into: &g::TextureView| {
            let pass = &shaders.lenses[lens as usize];
            let given = pass.with(device, [(0, ways::told(device, &way).as_entire_binding()), (1, seen(of)), (2, through(sampler))]);
            Step(lens, into.clone(), given)
        };
        let small = ["train drawn out", "train drawn out further"].map(|label| canvas(label, widely, coarse / 2));
        let reach = scene.drawn_out;
        let drawn_out = vec![
            step(Lens::Blurred, [0.0, reach * 0.14, 0.05, 0.0], &mirrored.view, &small[0].view),
            step(Lens::DrawnOut, [0.0, reach, 0.085, 0.0], &small[0].view, &small[1].view),
        ];

        let view = |from: From, into: &g::TextureView, depth: &g::TextureView| {
            let (eye, place) = (self.eyes[from as usize].as_entire_binding(), self.place.as_entire_binding());
            let pictured = |sheet: &Sizes| ways::group(device, &shaders.pictured, [eye.clone(), place.clone(), through(sampler), seen(&sheet.every)]);
            let land = [eye.clone(), place.clone(), through(sampler), seen(&once.clouds.every), seen(&mirrored.view), seen(&small[1].view)];
            let grounded = !matches!(from, From::Water);
            View {
                into: into.clone(),
                depth: depth.clone(),
                grounded,
                behind: if grounded { ways::group(device, &shaders.land, land) } else { pictured(&once.clouds) },
                things: ways::group(device, &shaders.place, [eye.clone(), place.clone()]),
                trees: pictured(&self.sheet),
            }
        };
        let from_water = view(From::Water, &mirrored.view, &depth);
        let from_drop = view(From::Drop, &wide.each[0], &depth);
        let from_glass = view(From::Glass, &direct.view, &ways::depth(device, direct.size, 1));

        let mut after: Vec<Step> = wide.each.windows(2).map(|pair| step(Lens::Halved, [1.0, 1.0, 0.0, 0.0], &pair[0], &pair[1])).collect();
        let moved = canvas("train moved", aspect, fine);
        let given = shaders.lenses[Lens::Moved as usize].with(device, [(0, self.moves.as_entire_binding()), (1, seen(&direct.view)), (2, through(sampler))]);
        after.push(Step(Lens::Moved, moved.view.clone(), given));
        // The glow about each lamp, and the light all round: a bell so wide, across and then down.
        let mut bell = |of: &g::TextureView, high: u32, wide: f32| {
            let [across, down] = ["train light across", "train light"].map(|label| canvas(label, aspect, high));
            let k = 0.22 * wide;
            after.push(step(Lens::Blurred, [k / aspect, 0.0, 0.0242, 0.0], of, &across.view));
            after.push(step(Lens::Blurred, [0.0, k, 0.0242, 0.0], &across.view, &down.view));
            down
        };
        let glow = bell(&moved.view, 150, 0.017);
        let haze = bell(&glow.view, 90, 0.060);

        let water = Canvas::new(device, "train water", picture, WATER);
        let ran = Canvas::new(device, "train tracks", picture.map(|side| side.div_ceil(2)), RAN);
        let grain = Canvas::new(device, "train grain", picture, MARKS);
        once.grain.draw(f.encoder, &grain.view, &once.grain.with(device, []));
        let glass = shaders.glass.with(device, [
            (0, self.pane.as_entire_binding()),
            (1, through(sampler)),
            (2, seen(&water.view)),
            (3, seen(&ran.view)),
            (4, seen(&moved.view)),
            (5, seen(&wide.every)),
            (6, seen(&glow.view)),
            (7, seen(&haze.view)),
            (8, seen(&self.room)),
            (9, seen(&once.marks.view)),
            (10, seen(&grain.view)),
        ]);
        Views {
            picture,
            mirrored: from_water,
            drawn_out,
            wide: from_drop,
            direct: from_glass,
            after,
            water,
            ran,
            size: ways::group(device, &shaders.pane, [self.size.as_entire_binding()]),
            glass,
        }
    }
}

impl Views {
    /// How wide a pixel of the direct view is, as a share of it.
    fn pixel(&self) -> f32 {
        let aspect = self.picture[0] as f32 / self.picture[1].max(1) as f32;
        1.0 / (high(self.picture)[0] as f32 * aspect).round().max(1.0)
    }
}
