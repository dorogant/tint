//! The small faces of liquid metal: the coin with Play on it, a slider's knob.
//!
//! `rune-fx` draws metal of any size, looking once at each pixel, and on a face this small the
//! horizon of the studio reflected in it was a staircase. Four of its looks for every pixel made
//! that smooth and a picture of Home a tenth dearer. This one works out what is dear about a
//! pixel once and what is sharp four times.

use super::frost::{Window, Work};
use super::gpu::{self, Blit};
use super::pane::Cut;
use rune_fx::LiquidMetalParams;
use rune_gpu as g;

/// One face, in window pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Coin {
    /// Left, top, width and height.
    pub rect: [f32; 4],
    pub radius: f32,
    /// Left, top, right and bottom of what may be drawn, and how that ends.
    pub clip: [f32; 4],
    pub cut: Cut,
    /// Pixels to the point.
    pub scale: f32,
    /// Its ripples are its own, wherever it is in the window.
    pub metal: LiquidMetalParams,
}

/// `Coin` in coin.wgsl, float for float.
type Numbers = [[f32; 4]; 10];

impl Coin {
    /// `phase` is how many seconds its ripples have flowed for.
    fn numbers(self, window: Window, linear: bool, phase: f32) -> Numbers {
        let [width, height] = window.size.map(|side| side as f32);
        let LiquidMetalParams { tint, light, flow, scale, speed, bevel, dome, angle, iridescence, contrast, .. } = self.metal;
        let ([r, g, b], [red, green, blue]) = (tint.0, light.0);
        [
            self.rect,
            [width, height, self.scale, self.cut.round],
            self.clip,
            [r, g, b, flow],
            [red, green, blue, contrast],
            [self.radius, bevel, dome, iridescence],
            [scale, phase * speed, angle.cos(), angle.sin()],
            [if linear { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0],
            self.cut.soft,
            self.cut.past,
        ]
    }
}

/// Rune's translation for Metal knows no `dpdxFine`. Metal's plain one is as fine.
fn source() -> String {
    let source = include_str!("coin.wgsl");
    if cfg!(target_vendor = "apple") { source.replace("Fine(", "(") } else { source.to_owned() }
}

/// The faces of a frame, and what draws them.
pub(crate) struct Coins {
    quads: Blit,
    /// `Blit` gives each quad a picture, and this one looks at none.
    nothing: g::BindGroup,
}

impl Coins {
    pub fn new(device: &g::Device, encoder: &mut g::CommandEncoder) -> Coins {
        let quads = Blit::shaded(device, "coin", &source(), size_of::<Numbers>() as u64);
        let nothing = quads.picture(device, &gpu::pixel(device, encoder, "nothing", g::Color::TRANSPARENT));
        Coins { quads, nothing }
    }

    /// Makes the shaders for passes of these formats.
    pub fn ready(&mut self, device: &g::Device, formats: [g::TextureFormat; 2], cache: Option<&g::PipelineCache>) {
        self.quads.all_ready(device, formats, cache);
    }

    /// Before the window is drawn: this frame's faces.
    pub fn prepare(&mut self, f: &mut Work<'_>, window: Window, linear: bool, coins: &[Coin], phase: f32) {
        self.quads.set_window(window.size.map(|side| side as f32));
        for (number, coin) in coins.iter().enumerate() {
            let numbers = coin.numbers(window, linear, phase);
            f.queue.write_buffer(self.quads.slot(f.device, number), 0, bytemuck::cast_slice(&numbers));
        }
    }

    /// Draws a face into a pass whose target has `format` and starts at `origin` in the window.
    pub fn draw(&self, pass: &mut g::RenderPass<'_>, format: g::TextureFormat, origin: [f32; 2], number: usize) {
        self.quads.draw(pass, format, origin, number, &self.nothing);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backdrop::mesh::Flow;
    use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, pack_fade};
    use rune_fx::{FillAnchor, Fx, FxFrame, FxOptions, FxRenderer, FxSlot, Shape};

    /// The face in the middle of a square of so many points.
    const SQUARE: f32 = 51.2;

    /// A picture of the square, `scale` pixels to the point, with what `draw` puts there.
    fn picture(card: &Gpu, scale: f32, draw: impl FnOnce(&mut g::CommandEncoder, &g::TextureView, u32)) -> Vec<u8> {
        let side = (SQUARE * scale).round() as u32;
        let off = Offscreen::new(&card.device, side, side);
        let mut encoder = card.device.create_command_encoder(&Default::default());
        draw(&mut encoder, &off.view, side);
        off.copy(&mut encoder);
        card.queue.submit([encoder.finish()]);
        off.read(&card.device)
    }

    fn at(side: f32) -> [f32; 4] {
        [(SQUARE - side) / 2.0, (SQUARE - side) / 2.0, side, side]
    }

    /// As `rune-fx` draws it, one look at a pixel.
    fn theirs(card: &Gpu, metal: LiquidMetalParams, side: f32, phase: f32, scale: f32) -> Vec<u8> {
        picture(card, scale, |encoder, view, pixels| {
            let mut fx = FxRenderer::with_pipeline_cache(&card.device, OFFSCREEN_FORMAT, FxOptions { dither: false }, None);
            fx.set_srgb_blend(true);
            let [x, y, w, h] = at(side);
            let layers = [Fx::fill(metal.anchor(FillAnchor::Element)).on(Shape::rounded(x, y, w, h, side / 2.0)).at(phase)];
            fx.prepare(&card.device, &card.queue, &FxFrame { viewport: [pixels; 2], scale, layers: &layers, backdrop: None, sources: &[] });
            fx.draw_layer(&mut gpu::begin(encoder, view, g::LoadOp::Clear(g::Color::BLACK)), 0);
        })
    }

    fn ours(card: &Gpu, metal: LiquidMetalParams, side: f32, phase: f32, scale: f32) -> Vec<u8> {
        within(card, metal, side, phase, scale, ([0.0, 0.0, 1024.0, 1024.0], Cut::default()))
    }

    /// The same, cut to a part of the picture that ends like that.
    fn within(card: &Gpu, metal: LiquidMetalParams, side: f32, phase: f32, scale: f32, (clip, cut): ([f32; 4], Cut)) -> Vec<u8> {
        picture(card, scale, |encoder, view, pixels| {
            let mut coins = Coins::new(&card.device, encoder);
            coins.ready(&card.device, [OFFSCREEN_FORMAT; 2], None);
            let coin = Coin { rect: at(side).map(|value| value * scale), radius: side / 2.0 * scale, clip, cut, scale, metal };
            let mut work = Work { device: &card.device, queue: &card.queue, encoder, cache: None };
            coins.prepare(&mut work, Window { size: [pixels; 2], scale }, false, &[coin], phase);
            coins.draw(&mut gpu::begin(work.encoder, view, g::LoadOp::Clear(g::Color::BLACK)), OFFSCREEN_FORMAT, [0.0; 2], 0);
        })
    }

    /// `pixels`, a square, at a quarter of its size.
    fn quartered(pixels: &[u8]) -> Vec<u8> {
        let side = ((pixels.len() / 4) as f64).sqrt() as usize;
        let one = |row: usize, column: usize, channel: usize| {
            let sum: u32 = (0..16).map(|part| u32::from(pixels[((row * 4 + part / 4) * side + column * 4 + part % 4) * 4 + channel])).sum();
            (sum / 16) as u8
        };
        (0..(side / 4).pow(2) * 4).map(|at| one(at / 4 / (side / 4), at / 4 % (side / 4), at % 4)).collect()
    }

    /// How far apart two pictures are: the root of the mean square of a channel, of 255.
    fn apart(a: &[u8], b: &[u8]) -> f32 {
        assert_eq!(a.len(), b.len());
        (a.iter().zip(b).map(|(a, b)| f32::from(a.abs_diff(*b)).powi(2)).sum::<f32>() / a.len() as f32).sqrt()
    }

    #[test]
    fn a_face_fades_out_with_the_strip_it_lies_in() {
        let Some(card) = Gpu::test_headless() else { return };
        // The strip ends a little way into the face at both sides, over 20 pixels at one and over 12 at the other.
        let clip = [10.0, 0.0, 54.0, 64.0];
        let [wide, past, more, _] = pack_fade([20.0, 0.0, 12.0, 0.0], clip, clip);
        let fade = [wide, past, more, 0];
        let metal = LiquidMetalParams { scale: 64.0, bevel: 6.0, ..LiquidMetalParams::chrome() };
        let whole = ours(&card, metal, 48.0, 3.0, 1.25);
        let faded = within(&card, metal, 48.0, 3.0, 1.25, (clip, Cut::of(fade).expect("one that is drawn here")));
        // What Rune leaves of anything in that strip, told by something white over black.
        let left = picture(&card, 1.25, |encoder, view, pixels| {
            let mut fx = FxRenderer::with_pipeline_cache(&card.device, OFFSCREEN_FORMAT, FxOptions { dither: false }, None);
            fx.set_srgb_blend(true);
            let white = Flow { colors: [0xffffff; 4], seed: 0, phase: 0.0 };
            let layers = [crate::fx::gradient(white, Shape::rounded(0.0, 0.0, pixels as f32, pixels as f32, 0.0))];
            let frame = FxFrame { viewport: [pixels; 2], scale: 1.0, layers: &layers, backdrop: None, sources: &[] };
            fx.prepare_with_slots(&card.device, &card.queue, &frame, &[FxSlot::default().clip(clip, fade)]);
            fx.draw_layer(&mut gpu::begin(encoder, view, g::LoadOp::Clear(g::Color::BLACK)), 0);
        });
        let wanted = whole.iter().zip(&left).map(|(whole, left)| f32::from(*whole) * f32::from(*left) / 255.0);
        let most = wanted.zip(&faded).map(|(wanted, faded)| (wanted - f32::from(*faded)).abs()).fold(0.0, f32::max);
        assert!(most <= 2.0, "a pixel is {most} of 255 from what Rune leaves there");
    }

    #[test]
    fn a_face_is_rune_s_metal_and_as_smooth_as_one_drawn_large_and_made_small() {
        let Some(card) = Gpu::test_headless() else { return };
        for (which, metal) in [LiquidMetalParams::chrome(), LiquidMetalParams::gunmetal()].into_iter().enumerate() {
            for (side, bevel) in [(48.0, 6.0), (24.0, 4.8)] {
                let (metal, phase) = (LiquidMetalParams { scale: 64.0, bevel, ..metal }, 3.0 + 7.0 * which as f32);
                // Drawn four times as large as on a laptop with Windows, and made small.
                let [own, runes] = [ours, theirs].map(|draw| quartered(&draw(&card, metal, side, phase, 5.0)));
                let four = apart(&ours(&card, metal, side, phase, 1.25), &own);
                let one = apart(&theirs(&card, metal, side, phase, 1.25), &runes);
                // Rune takes the ripples' slope from two points a point and a half apart, so its
                // edges lie a little beside these. From further away the two are one.
                let same = apart(&quartered(&quartered(&own)), &quartered(&quartered(&runes)));
                println!("metal {which}, {side} points: one look is {one:.2} off, these {four:.2}; {same:.2} between the two");
                assert!(four < 0.7 * one, "metal {which} at {side} points is {four} off, one look {one}");
                assert!(same < 8.0, "metal {which} at {side} points is {same} from Rune's");
            }
        }
    }
}
