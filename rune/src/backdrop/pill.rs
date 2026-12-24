//! The clear glass of a small control: a group of the toolbar's buttons, the field to search in, a
//! button on a page of words.
//!
//! It is the window's background blurred, which the panes have made already, a little lighter. Its rim
//! is all that looks at the background as it is, and bends it. `rune-fx`'s lens looked at that for every
//! pixel, up to twelve times, and at a copy of the whole picture that was made for it.

use super::frost::{Window, Work};
use super::gpu::{self, Blit};
use rune_gpu as g;

/// One control's glass, in window pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Pill {
    /// Left, top, width and height.
    pub rect: [f32; 4],
    pub radius: f32,
    /// Left, top, right and bottom of what may be drawn, and the corner radius of that.
    pub clip: [f32; 4],
    pub cut: f32,
    pub on: Ground,
}

/// What a pill stands on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Ground {
    /// The window's background.
    Background,
    /// A pane on that which is veiled so much, and only half as blurred where words are read on it (`sheer`).
    Pane { veil: f32, sheer: bool },
    /// Something soft that is drawn there. The glass doesn't look at it, it is only laid over it.
    Drawn,
}

/// What there is to look through behind a pill.
#[derive(Clone, Copy)]
pub(crate) struct Through<'a> {
    /// What is behind it, blurred.
    pub soft: &'a g::TextureView,
    /// The same as it is, and how much of that the rim shows, 0 to 1.
    pub sharp: (&'a g::TextureView, f32),
}

/// `Pill` in pill.wgsl, float for float.
type Numbers = [[f32; 4]; 6];

/// The pills of a frame, and what draws them.
pub(crate) struct Pills {
    quads: Blit,
    /// What one is given to look at that looks at nothing.
    nothing: g::TextureView,
    /// The pictures lately looked through, as the shader takes them.
    known: Vec<([g::TextureView; 2], g::BindGroup)>,
    /// What each pill of this frame looks through, one of `known`.
    through: Vec<usize>,
    written: Vec<Numbers>,
}

/// How much of what is behind it the glass keeps, and how much light it adds: a little lighter than any
/// ground as dark as a window's is, and what is as light as a cover can be is held back in pill.wgsl.
fn tone(on: Ground) -> [f32; 2] {
    match on {
        Ground::Background => [0.72, 0.125],
        Ground::Pane { .. } => [0.8, 0.08],
        Ground::Drawn => [0.72, 0.115],
    }
}

impl Pill {
    /// `dusk` is what the window darkens its background with, which is what a pane is veiled with, and how much.
    fn numbers(self, window: Window, linear: bool, dusk: [f32; 4], sharp: Option<f32>) -> Numbers {
        let [width, height] = window.size.map(|side| side as f32);
        let [keeps, adds] = tone(self.on);
        let [r, g, b, much] = dusk;
        let much = if let Ground::Pane { veil, .. } = self.on { 1.0 - (1.0 - veil) * (1.0 - much) } else { much };
        let looks = if sharp.is_some() { 1.0 } else { 0.0 };
        // A pane shows the blurred background as it is.
        let deeper = if self.on == Ground::Background { 1.0 } else { 0.0 };
        let linear = if linear { 1.0 } else { 0.0 };
        [
            self.rect,
            [width, height, window.scale, self.cut],
            self.clip,
            [self.radius, keeps, adds, linear],
            [r, g, b, much],
            [looks, sharp.unwrap_or(0.0), deeper, 0.0],
        ]
    }
}

impl Pills {
    pub fn new(device: &g::Device, encoder: &mut g::CommandEncoder) -> Pills {
        let quads = Blit::among(device, "pill", include_str!("pill.wgsl"), size_of::<Numbers>() as u64, 1);
        let nothing = gpu::pixel(device, encoder, "nothing", g::Color::TRANSPARENT);
        Pills { quads, nothing, known: Vec::new(), through: Vec::new(), written: Vec::new() }
    }

    /// Makes the shaders for passes of these formats.
    pub fn ready(&mut self, device: &g::Device, formats: [g::TextureFormat; 2], cache: Option<&g::PipelineCache>) {
        self.quads.all_ready(device, formats, cache);
    }

    /// Before the window is drawn: this frame's pills, each with what `behind` finds there for it.
    pub fn prepare<'a>(
        &mut self,
        f: &mut Work<'_>,
        window: Window,
        linear: bool,
        dusk: [f32; 4],
        pills: &[Pill],
        behind: impl Fn(Ground) -> Option<Through<'a>>,
    ) {
        self.quads.set_window(window.size.map(|side| side as f32));
        self.through.clear();
        self.written.resize(self.written.len().max(pills.len()), [[f32::NAN; 4]; 6]);
        for (number, pill) in pills.iter().enumerate() {
            let through = behind(pill.on);
            let numbers = pill.numbers(window, linear, dusk, through.map(|through| through.sharp.1));
            if self.written[number] != numbers {
                self.written[number] = numbers;
                f.queue.write_buffer(self.quads.slot(f.device, number), 0, bytemuck::cast_slice(&numbers));
            }
            let views = match through {
                Some(Through { soft, sharp: (sharp, _) }) => [soft.clone(), sharp.clone()],
                None => [self.nothing.clone(), self.nothing.clone()],
            };
            let Pills { quads, known, .. } = self;
            let found = known.iter().position(|(seen, _)| *seen == views).unwrap_or_else(|| {
                let group = quads.pictures(f.device, &views[0], &views[1..]);
                known.push((views, group));
                known.len() - 1
            });
            self.through.push(found);
        }
        // None is kept that nothing looks through any more: a background's picture is 20 MB.
        for old in (0..self.known.len()).rev().filter(|old| !self.through.contains(old)).collect::<Vec<_>>() {
            self.known.remove(old);
            self.through.iter_mut().filter(|at| **at > old).for_each(|at| *at -= 1);
        }
    }

    /// Draws one into a pass whose target has `format` and starts at `origin` in the window.
    pub fn draw(&self, pass: &mut g::RenderPass<'_>, format: g::TextureFormat, origin: [f32; 2], number: usize) {
        self.quads.draw(pass, format, origin, number, &self.known[self.through[number]].1);
    }

    /// Nobody sees the window: lets go of the pictures.
    pub fn rest(&mut self) {
        self.known.clear();
        self.through.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backdrop::pane::{decoded, encoded};
    use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen};

    /// The window, in pixels, two to a point, and the glass in its middle: 36 points high, as over a page.
    const WINDOW: [u32; 2] = [560, 200];
    const RECT: [f32; 4] = [100.0, 64.0, 360.0, 72.0];

    fn pill(on: Ground) -> Pill {
        Pill { rect: RECT, radius: 36.0, clip: [0.0, 0.0, WINDOW[0] as f32, WINDOW[1] as f32], cut: 0.0, on }
    }

    /// The window over `ground` with a pill on it. What is behind it, sharp, is as `behind` says of a place told
    /// by how far right and down it is, and the blurred one is `ground` as the panes' blur makes it.
    fn window(card: &Gpu, pill: Pill, ground: [f32; 3], behind: impl Fn(f32, f32) -> [f32; 3]) -> Vec<[f32; 3]> {
        let picture = |name, color: &dyn Fn(f32, f32) -> [f32; 3]| {
            let pixels: Vec<u8> = (0..WINDOW[0] * WINDOW[1])
                .flat_map(|at| {
                    let [r, g, b] = color((at % WINDOW[0]) as f32 + 0.5, (at / WINDOW[0]) as f32 + 0.5);
                    [r, g, b, 1.0].map(|channel| (channel * 255.0).round() as u8)
                })
                .collect();
            let picture = gpu::written(&card.device, name, WINDOW);
            gpu::write(&card.queue, &picture, WINDOW, &pixels);
            picture.create_view(&Default::default())
        };
        // `down_fragment` in frost.wgsl, of an even picture.
        let light = ground.map(decoded);
        let grey = 0.2126 * light[0] + 0.7152 * light[1] + 0.0722 * light[2];
        let blurred = light.map(|channel| encoded((grey + (channel - grey) * 1.9).max(0.0)) * 0.68 + 0.11);
        let (soft, sharp) = (picture("soft", &|_, _| blurred), picture("sharp", &behind));

        let off = Offscreen::new(&card.device, WINDOW[0], WINDOW[1]);
        let mut encoder = card.device.create_command_encoder(&Default::default());
        let mut pills = Pills::new(&card.device, &mut encoder);
        pills.ready(&card.device, [OFFSCREEN_FORMAT; 2], None);
        let mut work = Work { device: &card.device, queue: &card.queue, encoder: &mut encoder, cache: None };
        pills.prepare(&mut work, Window { size: WINDOW, scale: 2.0 }, false, [0.0; 4], &[pill], |on| {
            (on != Ground::Drawn).then_some(Through { soft: &soft, sharp: (&sharp, 1.0) })
        });
        let [r, g, b] = ground.map(f64::from);
        pills.draw(&mut gpu::begin(&mut encoder, &off.view, g::LoadOp::Clear(g::Color { r, g, b, a: 1.0 })), OFFSCREEN_FORMAT, [0.0; 2], 0);
        off.copy(&mut encoder);
        card.queue.submit([encoder.finish()]);
        off.read(&card.device).as_chunks::<4>().0.iter().map(|[r, g, b, _]| [r, g, b].map(|channel| f32::from(*channel) / 255.0)).collect()
    }

    /// The same over a ground that is one colour.
    fn even(card: &Gpu, on: Ground, ground: [f32; 3]) -> Vec<[f32; 3]> {
        window(card, pill(on), ground, move |_, _| ground)
    }

    fn at(picture: &[[f32; 3]], x: f32, y: f32) -> [f32; 3] {
        picture[y as usize * WINDOW[0] as usize + x as usize]
    }

    /// Where its words and glyphs are.
    fn under_words(picture: &[[f32; 3]]) -> impl Iterator<Item = [f32; 3]> {
        let [x, y, w, h] = RECT;
        let rows = (y + 14.0) as usize..(y + h - 14.0) as usize;
        rows.flat_map(move |row| ((x + 20.0) as usize..(x + w - 20.0) as usize).map(move |column| at(picture, column as f32, row as f32)))
    }

    /// The brightest pixel of its rim, going in from the edge along a line from its middle at that angle, over
    /// what is further in along it. At its round ends, where nothing is behind it but one grey.
    fn lit(picture: &[[f32; 3]], angle: f32) -> f32 {
        let [x, y, w, h] = RECT;
        let (cos, sin) = (angle.to_radians().cos(), angle.to_radians().sin());
        let end = if cos > 0.0 { x + w - h / 2.0 } else { x + h / 2.0 };
        let place = |out: f32| at(picture, end + cos * out, y + h / 2.0 - sin * out)[1];
        (0..5).map(|step| place(35.5 - step as f32)).fold(0.0, f32::max) - place(24.0)
    }

    #[test]
    fn it_is_a_little_lighter_than_a_dark_ground_and_words_stand_out_on_it_over_any() {
        let Some(card) = Gpu::test_headless() else { return };
        for on in [Ground::Background, Ground::Drawn] {
            for ground in [0.0, 0.1, 0.2, 0.3, 0.5, 0.75, 1.0] {
                let picture = even(&card, on, [ground; 3]);
                let shades = || under_words(&picture).map(|[_, shade, _]| shade);
                let (least, most) = shades().fold((1.0f32, 0.0f32), |(least, most), shade| (least.min(shade), most.max(shade)));
                if ground <= 0.3 {
                    assert!(least > ground + 0.015 && most < ground + 0.16, "on {on:?} it is {least} to {most} over {ground}");
                }
                assert!(most - least < 0.05, "it is one calm shade over {ground}, not {least} to {most}");
                // Some of the toolbar's words are only four fifths of white.
                let words = (decoded(most + (1.0 - most) * 0.78) + 0.05) / (decoded(most) + 0.05);
                assert!(words >= 4.5 || on == Ground::Drawn, "words stand out {words} to 1 over {ground}");
            }
        }
    }

    /// The owner's rule: no lit and no silver edges. All of it was lit, and shaded inside: a frame of metal.
    #[test]
    fn a_hair_of_light_lies_on_two_of_its_corners_and_the_rest_of_its_edge_is_hardly_there() {
        let Some(card) = Gpu::test_headless() else { return };
        for ground in [0.02, 0.3] {
            let picture = even(&card, Ground::Background, [ground; 3]);
            let [near, far] = [115.0, 295.0].map(|angle| lit(&picture, angle));
            assert!((0.12..0.4).contains(&near), "over {ground} its upper left is lit by {near}");
            assert!((0.06..near).contains(&far), "over {ground} its lower right is lit by {far}");
            for angle in [0.0, 40.0, 65.0, 180.0, 215.0, 245.0] {
                let light = lit(&picture, angle);
                assert!(light < near * 0.4, "over {ground} its edge at {angle} degrees is lit by {light}, and its upper left by {near}");
            }
            // Nor is there a second line further in, or a shade that would make a frame of the first.
            let down: Vec<f32> = (6..66).map(|down| at(&picture, 280.0, RECT[1] + down as f32)[1]).collect();
            assert!(down.windows(2).all(|two| (two[0] - two[1]).abs() < 0.008), "over {ground}: {down:?}");
        }
    }

    /// Its middle shows the blurred background and its rim the one that is there. In the panes' colours, which
    /// are deeper, the first was teal in a blue window, and the second a frame round it.
    #[test]
    fn its_rim_and_its_middle_have_one_colour_and_it_is_that_of_the_ground() {
        let Some(card) = Gpu::test_headless() else { return };
        // How far each channel is from the grey between them, for as much colour as there is.
        let hue = |[r, g, b]: [f32; 3]| {
            let grey = (r + g + b) / 3.0;
            let much = (r - grey).abs() + (g - grey).abs() + (b - grey).abs();
            [r, g, b].map(|channel| (channel - grey) / much)
        };
        let apart = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        for ground in [[0.18, 0.3, 0.5], [0.4, 0.2, 0.1], [0.1, 0.35, 0.3]] {
            let picture = even(&card, Ground::Background, ground);
            let [middle, rim] = [100.0, RECT[1] + 5.0].map(|y| at(&picture, 280.0, y));
            assert!(apart(middle, rim) < 0.016, "over {ground:?} its middle is {middle:?} and its rim {rim:?}");
            assert!(apart(hue(middle), hue(ground)) < 0.12, "over {ground:?} its middle is {middle:?}");
        }
    }

    #[test]
    fn it_bends_what_is_behind_it_along_its_edge() {
        let Some(card) = Gpu::test_headless() else { return };
        // Dark down to eight points in the glass, and light under that.
        let line = RECT[1] + 16.0;
        let picture = window(&card, pill(Ground::Background), [0.1; 3], |_, y| if y < line { [0.0; 3] } else { [0.4; 3] });
        let shade = |down: f32| at(&picture, 280.0, RECT[1] + down)[1];
        assert!(shade(3.0) > shade(12.0) + 0.1, "its rim shows what lies deeper in the glass: {} and {}", shade(3.0), shade(12.0));
    }

    #[test]
    fn it_ends_where_it_ends_and_with_what_it_is_in() {
        let Some(card) = Gpu::test_headless() else { return };
        let ground = [0.2; 3];
        let whole = even(&card, Ground::Background, ground);
        let [x, y, w, h] = RECT;
        // The ground is seen at its corners, a little darker for the shadow, which is wide and has no line by the edge.
        for corner in [[x, y], [x + w - 1.0, y], [x, y + h - 1.0], [x + w - 1.0, y + h - 1.0]] {
            let shade = at(&whole, corner[0], corner[1])[1];
            assert!((0.15..=0.204).contains(&shade), "a corner is {shade}");
        }
        assert!((at(&whole, 280.0, 2.0)[1] - 0.2).abs() < 0.01, "its shadow ends inside its slot");
        // Cut to the left half of the window, the other is the ground's own.
        let half = window(&card, Pill { clip: [0.0, 0.0, 280.0, 200.0], ..pill(Ground::Background) }, ground, |_, _| ground);
        assert!(at(&half, 270.0, 100.0)[1] > 0.23 && (at(&half, 290.0, 100.0)[1] - 0.2).abs() < 0.004);
    }

    /// A window's background gets another picture with every size of it and every kind, 20 MB of one on a
    /// Retina display.
    #[test]
    fn a_picture_is_kept_no_longer_than_a_pill_looks_through_it() {
        let Some(card) = Gpu::test_headless() else { return };
        let mut encoder = card.device.create_command_encoder(&Default::default());
        let mut pills = Pills::new(&card.device, &mut encoder);
        let places = [Ground::Background, Ground::Drawn, Ground::Background, Ground::Pane { veil: 0.3, sheer: true }];
        let view = || gpu::written(&card.device, "picture", [8, 8]).create_view(&Default::default());
        for _ in 0..3 {
            let (soft, sheer, sharp) = (view(), view(), view());
            let mut work = Work { device: &card.device, queue: &card.queue, encoder: &mut encoder, cache: None };
            pills.prepare(&mut work, Window { size: WINDOW, scale: 2.0 }, false, [0.0; 4], &places.map(pill), |on| match on {
                Ground::Background => Some(Through { soft: &soft, sharp: (&sharp, 1.0) }),
                Ground::Pane { .. } => Some(Through { soft: &sheer, sharp: (&sheer, 0.0) }),
                Ground::Drawn => None,
            });
            let through: Vec<_> = pills.through.iter().map(|at| pills.known[*at].0.clone()).collect();
            let nothing = [pills.nothing.clone(), pills.nothing.clone()];
            assert_eq!(through, [[soft.clone(), sharp.clone()], nothing, [soft, sharp], [sheer.clone(), sheer]]);
            assert_eq!(pills.known.len(), 3, "it keeps what nothing looks through any more");
        }
        pills.rest();
        assert!(pills.known.is_empty(), "one is kept for a window nobody sees");
    }
}
