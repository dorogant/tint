//! A mesh gradient: four colours, each at a place it drifts round, that run into each other. The window has one
//! behind it, and what has no picture has one in its place.
//!
//! `rune-fx` draws the same, with the one shader it has for its eleven fills. Intel's driver takes 1.3 to 1.5 s over
//! that whenever it is new to it: at the first start of all, after a new driver and with each new Rune. Direct3D makes
//! one shader at a time, so all of the window's glass waited for this one: at that first start it was there 1.9 s after
//! the program began, where it takes 0.3 otherwise. Here are the same sums and nothing else.

use super::frost::{LIGHT, Window, Work};
use super::gpu::{self, Blit, Canvas, Later, Part};
use super::pane::{Cut, decoded};
use crate::fx::channels;
use rune_gpu as g;
use std::f32::consts::TAU;

/// Where each colour is at rest, as shares of the width and of the height.
const AT_REST: [[f32; 2]; 4] = [[0.12, 0.18], [0.86, 0.12], [0.5, 0.55], [0.14, 0.9]];

/// How far it drifts from there, as such a share, and how fast it all flows.
const DRIFT: f32 = 0.16;
const SPEED: f32 = 0.12;

/// Its colours as 0xRRGGBB, what arranges them, and for how many seconds it has flowed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Flow {
    pub colors: [u32; 4],
    pub seed: u32,
    pub phase: f32,
}

/// One gradient in the window, in its pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Mesh {
    /// Left, top, width and height.
    pub rect: [f32; 4],
    pub radius: f32,
    /// Left, top, right and bottom of what may be drawn, and how that ends.
    pub clip: [f32; 4],
    pub cut: Cut,
    pub flow: Flow,
}

/// `Mesh` in mesh.wgsl, float for float.
type Numbers = [[f32; 4]; 11];

fn stirred(number: u32) -> u32 {
    let state = number.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
    let word = ((state >> ((state >> 28) + 4)) ^ state).wrapping_mul(277_803_737);
    (word >> 22) ^ word
}

/// The shader's noise.
fn noise(x: f32, y: f32, seed: u32) -> f32 {
    let (left, top) = (x.floor(), y.floor());
    let (across, down) = (x - left, y - top);
    let slope = |right: i32, below: i32| {
        let number = stirred((left as i32 + right) as u32 ^ stirred((top as i32 + below) as u32 ^ stirred(seed)));
        let (sin, cos) = ((number >> 8) as f32 / 16_777_216.0 * TAU).sin_cos();
        cos * (across - right as f32) + sin * (down - below as f32)
    };
    let ease = |f: f32| f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let mix = |from: f32, to: f32, share: f32| from + (to - from) * share;
    mix(mix(slope(0, 0), slope(1, 0), ease(across)), mix(slope(0, 1), slope(1, 1), ease(across)), ease(down)) * std::f32::consts::SQRT_2
}

/// A colour as the eye tells it from another: OKLab.
fn seen(color: u32) -> [f32; 3] {
    let [r, g, b] = channels(color).map(|channel| decoded(channel / 255.0));
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

/// The seconds a gradient is drawn at: they turn round now and then, as large ones are too coarse to flow by.
fn folded(seconds: f32) -> f32 {
    let turns = (f64::from(seconds) / 1024.0).rem_euclid(1.0);
    (turns.min(1.0 - turns) * 1024.0) as f32
}

impl Mesh {
    fn numbers(&self, window: [f32; 2], linear: bool, grain: f32) -> Numbers {
        let Flow { colors, seed, phase } = self.flow;
        let (seed, phase) = (seed + 1, folded(phase));
        let drifted = |number: usize, side: usize| {
            let (at, apart) = (folded(phase * SPEED * 0.5) + number as f32 * 13.1, seed + number as u32 * 31 + side as u32 * 97);
            AT_REST[number][side] + DRIFT * 1.4 * noise(at, [0.5, 7.5][side], apart)
        };
        let color = |number: usize| {
            let [l, a, b] = seen(colors[number]);
            [l, a, b, drifted(number, 0)]
        };
        [
            self.rect,
            [window[0], window[1], self.cut.round, f32::from(u8::from(linear))],
            self.clip,
            [self.radius, grain / 255.0, seed as f32, phase * SPEED],
            [0, 1, 2, 3].map(|number| drifted(number, 1)),
            color(0),
            color(1),
            color(2),
            color(3),
            self.cut.soft,
            self.cut.past,
        ]
    }
}

/// The gradients of a frame, in the window and in the small pictures that others read, and what draws them.
pub(crate) struct Meshes {
    quads: Blit,
    /// They have no picture to look at.
    nothing: g::BindGroup,
    /// So many are drawn with the numbers they were told this frame.
    told: usize,
}

impl Part for Meshes {
    fn blit(&mut self) -> &mut Blit {
        &mut self.quads
    }
}

impl Meshes {
    pub fn new(device: &g::Device, encoder: &mut g::CommandEncoder) -> Meshes {
        let quads = Blit::shaded(device, "mesh", include_str!("mesh.wgsl"), size_of::<Numbers>() as u64);
        let nothing = quads.picture(device, &gpu::pixel(device, encoder, "nothing", g::Color::TRANSPARENT));
        Meshes { quads, nothing, told: 0 }
    }

    /// The one for the small pictures, for whoever has the time. A `fill` before it is there waits for it.
    pub fn later(&mut self) -> Option<Later> {
        self.quads.later(LIGHT)
    }

    /// Before the window is drawn, and before any `fill`: this frame's gradients in it.
    pub fn prepare(&mut self, f: &mut Work<'_>, window: Window, linear: bool, meshes: &[Mesh]) {
        let size = window.size.map(|side| side as f32);
        self.quads.set_window(size);
        self.told = 0;
        for mesh in meshes {
            self.tell(f, &mesh.numbers(size, linear, 1.0));
        }
    }

    fn tell(&mut self, f: &mut Work<'_>, numbers: &Numbers) -> usize {
        f.queue.write_buffer(self.quads.slot(f.device, self.told), 0, bytemuck::cast_slice(numbers));
        self.told += 1;
        self.told - 1
    }

    /// Draws one into a pass whose target has `format` and starts at `origin` in the window.
    pub fn draw(&self, pass: &mut g::RenderPass<'_>, format: g::TextureFormat, origin: [f32; 2], number: usize) {
        self.quads.draw(pass, format, origin, number, &self.nothing);
    }

    /// Draws one that is `size` pixels large into a small picture from its upper left corner, in display values.
    pub fn fill(&mut self, f: &mut Work<'_>, canvas: &Canvas, size: [f32; 2], flow: Flow) {
        // What is filled is kept, so it can't be left empty for as long as the shader takes.
        self.quads.ready(f.device, LIGHT, f.cache);
        let small = canvas.size.map(|side| side as f32);
        let mesh = Mesh { rect: [0.0, 0.0, size[0], size[1]], radius: 0.0, clip: [0.0, 0.0, small[0], small[1]], cut: Cut::default(), flow };
        let number = self.tell(f, &mesh.numbers(small, false, 0.0));
        let mut pass = gpu::begin(f.encoder, &canvas.view, g::LoadOp::Clear(gpu::shown(super::GROUND)));
        self.quads.draw(&mut pass, LIGHT, [0.0; 2], number, &self.nothing);
    }
}

#[cfg(test)]
impl Meshes {
    /// Ready for the pictures tests draw.
    pub fn made(card: &rune::render::Gpu) -> Meshes {
        let mut encoder = card.device.create_command_encoder(&Default::default());
        let mut meshes = Meshes::new(&card.device, &mut encoder);
        card.queue.submit([encoder.finish()]);
        Part::ready(&mut meshes, &card.device, [rune::render::OFFSCREEN_FORMAT; 2], None);
        meshes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fx;
    use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, pack_fade};
    use rune_fx::{FxFrame, FxOptions, FxRenderer, FxSlot, Shape};

    const WINDOW: Window = Window { size: [360, 240], scale: 1.0 };
    const WHOLE: [f32; 4] = [0.0, 0.0, 360.0, 240.0];
    const NIGHT: [u32; 4] = [0x0b1626, 0x1d4f8f, 0x56aaff, 0x101a2c];
    const FRUIT: [u32; 4] = [0xe8452c, 0xf6c945, 0x2fa36b, 0x7a2fd0];

    fn drawn(card: &Gpu, draw: impl FnOnce(&mut Work<'_>, &g::TextureView)) -> Vec<[f32; 3]> {
        let off = Offscreen::new(&card.device, WINDOW.size[0], WINDOW.size[1]);
        let mut encoder = card.device.create_command_encoder(&Default::default());
        draw(&mut Work { device: &card.device, queue: &card.queue, encoder: &mut encoder, cache: None }, &off.view);
        off.copy(&mut encoder);
        card.queue.submit([encoder.finish()]);
        off.read(&card.device).as_chunks::<4>().0.iter().map(|[r, g, b, _]| [r, g, b].map(|channel| f32::from(*channel))).collect()
    }

    fn own(card: &Gpu, mesh: Mesh, linear: bool) -> Vec<[f32; 3]> {
        let mut meshes = Meshes::made(card);
        drawn(card, |work, view| {
            meshes.prepare(work, WINDOW, linear, &[mesh]);
            meshes.draw(&mut gpu::begin(work.encoder, view, g::LoadOp::Clear(g::Color::BLACK)), OFFSCREEN_FORMAT, [0.0; 2], 0);
        })
    }

    /// `fade` is what Rune says how `mesh.clip` ends with.
    fn theirs(card: &Gpu, mesh: Mesh, fade: [u32; 4], linear: bool) -> Vec<[f32; 3]> {
        // Its own grain is twice as coarse, and lies otherwise.
        let mut fx = FxRenderer::with_pipeline_cache(&card.device, OFFSCREEN_FORMAT, FxOptions { dither: false }, None);
        fx.set_srgb_blend(!linear);
        let [x, y, width, height] = mesh.rect;
        let layers = [fx::gradient(mesh.flow, Shape::rounded(x, y, width, height, mesh.radius))];
        let slot = FxSlot::default().scale(1.0).clip(mesh.clip, fade);
        drawn(card, |work, view| {
            let frame = FxFrame { viewport: WINDOW.size, scale: 1.0, layers: &layers, backdrop: None, sources: &[] };
            fx.prepare_with_encoder(work.device, work.queue, work.encoder, &frame, &[slot]);
            fx.draw_layer_in(&mut gpu::begin(work.encoder, view, g::LoadOp::Clear(g::Color::BLACK)), OFFSCREEN_FORMAT, [0.0; 2], 0);
        })
    }

    /// By how much a channel differs at most and on average, of 255.
    fn apart(one: &[[f32; 3]], other: &[[f32; 3]]) -> (f32, f32) {
        let each = one.iter().flatten().zip(other.iter().flatten()).map(|(one, other)| (one - other).abs());
        let (most, sum) = each.fold((0.0f32, 0.0), |(most, sum), by| (most.max(by), sum + by));
        (most, sum / (one.len() * 3) as f32)
    }

    #[test]
    fn it_is_the_gradient_that_rune_fx_draws() {
        let Some(card) = Gpu::test_headless() else { return };
        let mut seen = Vec::new();
        for (colors, seed, phase) in [(NIGHT, 0, 0.0), (FRUIT, 3, 12.5), (FRUIT, 117, 700.0), ([0xffffff, 0x000000, 0xff0000, 0x00ff00], 255, 1500.25)] {
            for (rect, radius) in [(WHOLE, 0.0), ([24.0, 18.0, 180.0, 180.0], 20.0), ([40.5, 30.25, 260.0, 60.0], 30.0)] {
                for linear in [false, true] {
                    let mesh = Mesh { rect, radius, clip: WHOLE, cut: Cut::default(), flow: Flow { colors, seed, phase } };
                    let (own, theirs) = (own(&card, mesh, linear), theirs(&card, mesh, [0; 4], linear));
                    let (most, mean) = apart(&own, &theirs);
                    seen.push(format!("{seed} {phase} {rect:?} {linear}: {most} {mean:.3}"));
                    assert!(most <= 2.0 && mean < 0.3, "{mesh:?}, in linear light {linear}: {most} at most and {mean} on average");
                }
            }
        }
        println!("{seen:#?}");
    }

    #[test]
    fn a_small_picture_waits_for_its_shader() {
        let Some(card) = Gpu::test_headless() else { return };
        let mut encoder = card.device.create_command_encoder(&Default::default());
        let mut meshes = Meshes::new(&card.device, &mut encoder);
        let later = meshes.later();
        assert!(later.is_some());
        let canvas = Canvas::new(&card.device, "small", [16, 16], LIGHT);
        let mut work = Work { device: &card.device, queue: &card.queue, encoder: &mut encoder, cache: None };
        meshes.fill(&mut work, &canvas, [360.0, 240.0], Flow { colors: FRUIT, seed: 1, phase: 4.0 });
        assert!(meshes.later().is_none(), "it was filled without its shader");
        card.queue.submit([encoder.finish()]);
        // Whoever was asked for it before finds it made.
        later.unwrap()(&gpu::Card::testing(&card));
    }

    #[test]
    fn it_is_cut_as_rune_cuts_it() {
        let Some(card) = Gpu::test_headless() else { return };
        let flow = Flow { colors: FRUIT, seed: 1, phase: 40.0 };
        let part = [60.0, 40.0, 200.0, 170.0];
        let sharp = [(part, 0.0), (part, 18.0), ([100.0, 0.0, 360.0, 240.0], 8.0), ([0.0, 0.0, 10.0, 240.0], 0.0)];
        // A strip of cards fades out at both ends, or at the one there is more behind. Then one that has the first 30 of
        // 48 pixels past the edge of the page it lies in, one with all 24 there, and one that fades up and down.
        let soft = [
            ([48.0, 0.0, 48.0, 0.0], part, 0.0),
            ([0.0, 0.0, 32.0, 0.0], part, 18.0),
            ([48.0, 0.0, 0.0, 0.0], [30.0, 40.0, 200.0, 170.0], 0.0),
            ([24.0, 0.0, 0.0, 0.0], [30.0, 40.0, 200.0, 170.0], 0.0),
            ([0.0, 40.0, 0.0, 60.5], [60.0, 25.0, 200.0, 170.0], 6.0),
        ];
        let sharp = sharp.map(|(clip, round)| (clip, [0; 4], round));
        for (clip, words, round) in sharp.into_iter().chain(soft.map(|(wide, from, round)| (part, pack_fade(wide, from, part), round))) {
            let fade = [words[0], words[1], words[2], f32::to_bits(round)];
            let cut = Cut::of(fade).expect("one that is drawn here");
            let mesh = Mesh { rect: [24.0, 18.0, 220.0, 190.0], radius: 20.0, clip, cut, flow };
            let (own, theirs) = (own(&card, mesh, false), theirs(&card, mesh, fade, false));
            let (most, mean) = apart(&own, &theirs);
            println!("{clip:?} {cut:?}: {most} {mean:.3}");
            assert!(most <= 3.0 && mean < 0.3, "cut to {clip:?} by {cut:?}: {most} at most and {mean} on average");
        }
    }
}
