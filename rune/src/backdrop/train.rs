//! The train: a compartment window with the land going by beyond it. What there is, and where, is worked out
//! in `tint_song::train`; here it is drawn.
//!
//! The land is drawn three times a picture: as the glass shows it, wide for the drops on the glass, each of
//! which holds all of it upside down, and as still water has it. Then come the lights' glow, the water on
//! the pane, and the pane itself over all of that.

mod forest;

use super::gpu::{self, Canvas, Card, Gone, Sizes};
use super::outside::{Bench, Glazed, Lens, ON_THE_PANE, Outside, Own, Step, View, ways};
use crate::app::Tint;
use rune::compose::Frame;
use rune_gpu as g;
use std::thread;
use tint_song::BackgroundAnimator;
use tint_song::shader::train as shader;
use tint_song::train::{Eye, Pane, Place, Ride, Scene, around};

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

pub(crate) struct Train {
    outside: Outside,
    /// The trees' pictures, and the compartment's, as it is and out of focus.
    sheet: Sizes,
    room: [g::TextureView; 2],
    eyes: [g::Buffer; 3],
    place: g::Buffer,
    pane: g::Buffer,
    moves: g::Buffer,
    views: Option<Views>,
}

/// What a picture of one size is drawn by way of: 30 MB of it in a window of 1360x860 points. It goes when
/// nothing shows the train.
struct Views {
    picture: [u32; 2],
    /// It has what a night is seen through as well.
    late: bool,
    mirrored: View,
    drawn_out: Vec<Step>,
    wide: View,
    direct: View,
    after: Vec<Step>,
    pane: Glazed,
}

/// How many pixels high the land is drawn as the glass shows it, and as a drop and still water see it.
fn high(picture: [u32; 2]) -> [u32; 2] {
    let high = picture[1] as f32;
    // Beyond a pane and a moving train nothing is sharp to the pixel.
    [(high * 0.85).clamp(1.0, 1000.0) as u32, (high * 0.42).clamp(240.0, 420.0) as u32]
}

/// The compartment as the glass shader reads it: the four lights in the four channels of a pixel.
fn compartment(card: &Card) -> Option<[g::TextureView; 2]> {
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
    // At night the eye is on the drops, and the compartment in the glass is as far out of focus as the land.
    let blurred = softened(&regrouped, size, 5);
    Some([regrouped, blurred].map(|pixels| {
        let texture = gpu::written(&card.device, "train compartment", size);
        gpu::write(&card.queue, &texture, size, &pixels);
        texture.create_view(&Default::default())
    }))
}

/// The compartment out of focus: three times the mean of `2 * by + 1` pixels each way, of the light and not of its root.
fn softened(pixels: &[u8], size: [u32; 2], by: usize) -> Vec<u8> {
    let (w, h) = (size[0] as usize, size[1] as usize);
    let mut light: Vec<f32> = pixels.iter().map(|&p| (p as f32 / 255.0).powi(2)).collect();
    let mut line = vec![0.0f32; w.max(h)];
    for _ in 0..3 {
        for (many, long, step, next) in [(h, w, 4, 4 * w), (w, h, 4 * w, 4)] {
            for row in 0..many {
                for channel in 0..4 {
                    let start = row * next + channel;
                    let read = |light: &[f32], i: isize| light[start + i.clamp(0, long as isize - 1) as usize * step];
                    let mut sum: f32 = (-(by as isize)..=by as isize).map(|i| read(&light, i)).sum();
                    for (i, mean) in line[..long].iter_mut().enumerate() {
                        *mean = sum / (2 * by + 1) as f32;
                        sum += read(&light, (i + by + 1) as isize) - read(&light, i as isize - by as isize);
                    }
                    for (i, mean) in line[..long].iter().enumerate() {
                        light[start + i * step] = *mean;
                    }
                }
            }
        }
    }
    light.iter().map(|&l| (l.max(0.0).sqrt() * 255.0).round() as u8).collect()
}

impl Train {
    /// Nothing if `gone` says that nobody waits for it.
    pub fn new(card: &Card, gone: Gone<'_>) -> Option<Train> {
        let own = Own { land: shader::land(), glass: shader::glass(), pictures: 2..=13, trees: true };
        let (outside, sheet) = thread::scope(|threads| {
            let sheet = threads.spawn(|| forest::plant(card, gone));
            (Outside::new(card, gone, &own), sheet.join().ok().flatten())
        });
        let numbers = |label, bytes: usize| gpu::uniforms(&card.device, label, bytes as u64);
        Some(Train {
            outside: outside?,
            sheet: sheet?,
            room: compartment(card)?,
            eyes: [(); 3].map(|()| numbers("train eye", size_of::<Eye>())),
            place: numbers("train place", size_of::<Place>()),
            pane: numbers("train pane", size_of::<Pane>()),
            moves: numbers("train moves", size_of::<[f32; 4]>()),
            views: None,
        })
    }

    pub fn holds(&self) -> bool {
        self.views.is_some()
    }

    /// Nothing shows it: what it draws by way of goes, and so do the lists. The shaders and the trees stay.
    pub fn release(&mut self) {
        self.views = None;
        self.outside.release();
    }

    pub fn draw(&mut self, f: &mut Frame<'_, Tint>, ride: &Ride, animator: &BackgroundAnimator, picture: &Canvas) {
        let [width, height] = picture.size.map(|side| side.max(1) as f32);
        let aspect = width / height;
        ride.gather(aspect, &mut self.outside.sight);
        ride.wet(aspect, &mut self.outside.wet);
        let scene = ride.scene(animator, picture.size, high(picture.size));
        let late = ride.late() > 0.0;
        if self.views.as_ref().is_none_or(|views| (views.picture, views.late) != (picture.size, late)) {
            self.views = Some(self.views(f, picture.size, late, &scene));
        }
        for (buffer, eye) in self.eyes.iter().zip(&scene.eyes) {
            f.write_buffer(buffer, 0, bytemuck::bytes_of(eye));
        }
        f.write_buffer(&self.place, 0, bytemuck::bytes_of(&scene.place));
        f.write_buffer(&self.pane, 0, bytemuck::bytes_of(&scene.pane));
        self.outside.tell(f, [width, height]);
        let Some(views) = &self.views else { return };
        f.write_buffer(&self.moves, 0, bytemuck::bytes_of(&[scene.moves, views.pixel(), 0.0, 0.0]));

        let (encoder, outside) = (&mut *f.encoder, &self.outside);
        outside.look(encoder, &views.mirrored);
        outside.through(encoder, &views.drawn_out);
        outside.look(encoder, &views.wide);
        outside.look(encoder, &views.direct);
        outside.through(encoder, &views.after);
        outside.glaze(encoder, &views.pane, picture);
    }

    fn views(&self, f: &mut Frame<'_, Tint>, picture: [u32; 2], late: bool, scene: &Scene) -> Views {
        let bench = Bench { device: f.device, outside: &self.outside };
        let aspect = picture[0] as f32 / picture[1].max(1) as f32;
        let [fine, coarse] = high(picture);
        let direct = bench.canvas("train view", aspect, fine);
        let [half_wide, half_high] = around(aspect);
        let widely = half_wide / half_high;
        let mirrored = bench.canvas("train mirrored", widely, coarse);
        // The smallest drop, two pixels wide, holds a sixth of its height in a pixel.
        let wide = bench.sizes("train wide view", mirrored.size, 7);
        // The two that are as large as each other are drawn one after the other.
        let depth = ways::depth(f.device, mirrored.size, 1);

        let small = ["train drawn out", "train drawn out further"].map(|label| bench.canvas(label, widely, coarse / 2));
        let reach = scene.drawn_out;
        let drawn_out = vec![
            bench.step(Lens::Blurred, [0.0, reach * 0.14, 0.05, 0.0], &mirrored.view, &small[0].view),
            bench.step(Lens::DrawnOut, [0.0, reach, 0.085, 0.0], &small[0].view, &small[1].view),
        ];
        let view = |from: From, into: &g::TextureView, depth: &g::TextureView| {
            let shines = (!matches!(from, From::Water)).then_some([&mirrored.view, &small[1].view]);
            bench.view([&self.eyes[from as usize], &self.place], into, depth, shines, Some(&self.sheet))
        };
        let from_water = view(From::Water, &mirrored.view, &depth);
        let from_drop = view(From::Drop, &wide.each[0], &depth);
        let from_glass = view(From::Glass, &direct.view, &ways::depth(f.device, direct.size, 1));

        let mut after = Vec::new();
        bench.halved(&mut after, &wide);
        let moved = bench.canvas("train moved", aspect, fine);
        after.push(bench.given(Lens::Moved, &self.moves, &direct.view, &moved.view));
        // The glow about each lamp, and the light all round.
        let glow = bench.bell(&mut after, &moved.view, aspect, 150, 0.017);
        let haze = bench.bell(&mut after, &glow.view, aspect, 90, 0.060);
        // Nobody looks through these in the evening.
        let [misted, soft] =
            [((fine as f32 * 0.8) as u32, 0.0028), (300, 0.0085)].map(|(high, wide)| late.then(|| bench.bell(&mut after, &moved.view, aspect, high, wide)));
        let [misted, soft] = [&misted, &soft].map(|at_night| at_night.as_ref().map_or(&glow.view, |canvas| &canvas.view));
        let beyond = [
            (4, &moved.view),
            (5, &wide.every),
            (6, &glow.view),
            (7, &haze.view),
            (8, &self.room[0]),
            (11, misted),
            (12, soft),
            (13, &self.room[1]),
        ];
        let pane = bench.glazed(f.encoder, picture, &self.pane, &beyond);
        Views { picture, late, mirrored: from_water, drawn_out, wide: from_drop, direct: from_glass, after, pane }
    }
}

impl Views {
    /// How wide a pixel of the direct view is, as a share of it.
    fn pixel(&self) -> f32 {
        let aspect = self.picture[0] as f32 / self.picture[1].max(1) as f32;
        1.0 / (high(self.picture)[0] as f32 * aspect).round().max(1.0)
    }
}
