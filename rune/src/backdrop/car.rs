//! The side window: a car's door in the rain at night, and the other side of the street beyond it. What there is, and
//! where, is worked out in `tint_song::car`; here it is drawn, with what the train's window is drawn with (`outside`).
//!
//! The street is drawn three times a picture: as wet ground mirrors it, wide for the drops on the glass, each of which
//! holds all of it upside down, and as the glass shows it. The wing mirror has a street of its own, the one that lies
//! behind us, and that one's wet ground mirrors it too. Then everything beyond the glass goes out of focus, for the eye
//! is on the drops, and last come the water on the pane and the door round it.

use super::gpu::{self, Canvas, Card, Gone};
use super::outside::{Bench, Glazed, Lens, Outside, Own, Step, View, ways};
use crate::app::Tint;
use rune::compose::Frame;
use rune_gpu as g;
use tint_song::BackgroundAnimator;
use tint_song::car::{Door, Drive, Scene, around, mirror_aspect};
use tint_song::shader::car as shader;
use tint_song::train::{Eye, Place};

/// Which of the five views of the street, in the order of `Scene::eyes`.
#[derive(Clone, Copy)]
enum From {
    Glass,
    Drop,
    Ground,
    Mirror,
    GroundBehind,
}

pub(crate) struct Car {
    outside: Outside,
    eyes: [g::Buffer; 5],
    /// The street before us, and the one behind us.
    places: [g::Buffer; 2],
    door: g::Buffer,
    views: Option<Views>,
}

/// What a picture of one size is drawn by way of. It goes when nothing shows the car.
struct Views {
    picture: [u32; 2],
    mirrored: View,
    drawn_out: Vec<Step>,
    mirrored_behind: View,
    drawn_out_behind: Vec<Step>,
    behind: View,
    wide: View,
    direct: View,
    after: Vec<Step>,
    pane: Glazed,
}

/// How many pixels high the street is drawn, in the order of `Scene::eyes`: a share of the picture's, and the least and the most.
/// All of it is out of focus, and the largest drop is a twelfth of the window: nobody can tell how fine it was before that. The
/// mirror is sharp, and has a pixel or a little more for each it takes up: with many more, lamps in it would come and go.
fn high(picture: [u32; 2]) -> [u32; 5] {
    let shares = [(0.50, 220.0, 540.0), (0.21, 130.0, 200.0), (0.42, 240.0, 400.0), (0.23, 60.0, 200.0), (0.14, 40.0, 120.0)];
    shares.map(|(share, least, most)| (picture[1] as f32 * share).clamp(least, most) as u32)
}

impl Car {
    /// Nothing if `gone` says that nobody waits for it.
    pub fn new(card: &Card, gone: Gone<'_>) -> Option<Car> {
        let own = Own { land: shader::street(), glass: shader::glass(), pictures: 2..=10, trees: false };
        let outside = Outside::new(card, gone, &own)?;
        let numbers = |label, bytes: usize| gpu::uniforms(&card.device, label, bytes as u64);
        Some(Car {
            outside,
            eyes: [(); 5].map(|()| numbers("car eye", size_of::<Eye>())),
            places: [(); 2].map(|()| numbers("car place", size_of::<Place>())),
            door: numbers("car door", size_of::<Door>()),
            views: None,
        })
    }

    pub fn holds(&self) -> bool {
        self.views.is_some()
    }

    /// Nothing shows it: what it draws by way of goes, and so do the lists. The shaders stay.
    pub fn release(&mut self) {
        self.views = None;
        self.outside.release();
    }

    pub fn draw(&mut self, f: &mut Frame<'_, Tint>, drive: &Drive, animator: &BackgroundAnimator, picture: &Canvas) {
        let [width, height] = picture.size.map(|side| side.max(1) as f32);
        let aspect = width / height;
        drive.gather(aspect, &mut self.outside.sight);
        drive.wet(aspect, &mut self.outside.wet);
        let scene = drive.scene(animator, picture.size, high(picture.size));
        if self.views.as_ref().is_none_or(|views| views.picture != picture.size) {
            self.views = Some(self.views(f, picture.size, &scene));
        }
        for (buffer, eye) in self.eyes.iter().zip(&scene.eyes) {
            f.write_buffer(buffer, 0, bytemuck::bytes_of(eye));
        }
        for (buffer, place) in self.places.iter().zip(&scene.places) {
            f.write_buffer(buffer, 0, bytemuck::bytes_of(place));
        }
        f.write_buffer(&self.door, 0, bytemuck::bytes_of(&scene.door));
        self.outside.tell(f, [width, height]);

        let Some(views) = &self.views else { return };
        let (encoder, outside) = (&mut *f.encoder, &self.outside);
        outside.look(encoder, &views.mirrored);
        outside.through(encoder, &views.drawn_out);
        outside.look(encoder, &views.mirrored_behind);
        outside.through(encoder, &views.drawn_out_behind);
        outside.look(encoder, &views.behind);
        outside.look(encoder, &views.wide);
        outside.look(encoder, &views.direct);
        outside.through(encoder, &views.after);
        outside.glaze(encoder, &views.pane, picture);
    }

    fn views(&self, f: &mut Frame<'_, Tint>, picture: [u32; 2], scene: &Scene) -> Views {
        let bench = Bench { device: f.device, outside: &self.outside };
        let aspect = picture[0] as f32 / picture[1].max(1) as f32;
        let [fine, small, coarse, back, coarse_back] = high(picture);
        let [half_wide, half_high] = around(aspect);
        let depth = |size| ways::depth(f.device, size, 1);
        // What its wet ground mirrors, as it is and drawn out downwards, with a long tail.
        let drawn_out = |of: &Canvas, reach: f32| {
            let small = ["car drawn out", "car drawn out further"].map(|label| bench.canvas(label, of.size[0] as f32 / of.size[1] as f32, of.size[1] / 2));
            let steps = vec![
                bench.step(Lens::Blurred, [0.0, reach * 0.14, 0.05, 0.0], &of.view, &small[0].view),
                bench.step(Lens::DrawnOut, [0.0, reach, 0.085, 0.0], &small[0].view, &small[1].view),
            ];
            let [_, long] = small;
            (steps, long)
        };
        let view = |from: From, into: &g::TextureView, depth: &g::TextureView, mirrored: Option<[&g::TextureView; 2]>| {
            let place = &self.places[usize::from(matches!(from, From::Mirror | From::GroundBehind))];
            bench.view([&self.eyes[from as usize], place], into, depth, mirrored, None)
        };

        let mirrored = bench.canvas("car mirrored", half_wide / half_high, coarse);
        let (drawn, long) = drawn_out(&mirrored, scene.drawn_out[0]);
        // The smallest drop, two pixels wide, holds a sixth of its height in a pixel.
        let as_a_drop_sees = [(small as f32 * half_wide / half_high).round() as u32, small];
        let wide = bench.sizes("car wide view", as_a_drop_sees, 6);
        let direct = bench.canvas("car view", aspect, fine);
        let shines = Some([&mirrored.view, &long.view]);
        let from_ground = view(From::Ground, &mirrored.view, &depth(mirrored.size), None);
        let from_drop = view(From::Drop, &wide.each[0], &depth(as_a_drop_sees), shines);
        let from_glass = view(From::Glass, &direct.view, &depth(direct.size), shines);

        let [behind, mirrored_behind] = [("car mirror", back), ("car mirror's ground", coarse_back)].map(|(label, high)| bench.canvas(label, mirror_aspect(), high));
        let (drawn_behind, long_behind) = drawn_out(&mirrored_behind, scene.drawn_out[1]);
        let from_ground_behind = view(From::GroundBehind, &mirrored_behind.view, &depth(mirrored_behind.size), None);
        let from_mirror = view(From::Mirror, &behind.view, &depth(behind.size), Some([&mirrored_behind.view, &long_behind.view]));

        let mut after = Vec::new();
        bench.halved(&mut after, &wide);
        // The street out of focus, the glow about each lamp, and the light all round. What goes by is not smeared: at the pace
        // of a street that is less than it is out of focus.
        let soft = bench.bell(&mut after, &direct.view, aspect, (fine as f32 * 0.8) as u32, 0.0072);
        let glow = bench.bell(&mut after, &direct.view, aspect, 150, 0.017);
        let haze = bench.bell(&mut after, &glow.view, aspect, 90, 0.060);
        let beyond = [(4, &soft.view), (5, &wide.every), (6, &glow.view), (7, &haze.view), (8, &behind.view)];
        let pane = bench.glazed(f.encoder, picture, &self.door, &beyond);
        Views {
            picture,
            mirrored: from_ground,
            drawn_out: drawn,
            mirrored_behind: from_ground_behind,
            drawn_out_behind: drawn_behind,
            behind: from_mirror,
            wide: from_drop,
            direct: from_glass,
            after,
            pane,
        }
    }
}
