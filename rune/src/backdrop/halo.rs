//! The light round the playing disc on Now Playing: the cover's own colours, travelling round its rim.
//!
//! `rune-fx` has such a light (`Glow::Aura`), for a box of any shape, and draws it over the whole square round that:
//! most of it lay under the cover. The window's own pass of a picture of Now Playing took an M3 1.44 ms with it and
//! takes 1.10 with this one. What changes along the rim is worked out here at the corners of a ring, and only what changes away from it at a pixel.

use super::frost::{Window, Work};
use super::gpu::{self, Blit, Part};
use rune_gpu as g;

/// The light round one disc, in window pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Halo {
    /// Left, top, width and height of the disc.
    pub rect: [f32; 4],
    /// Left, top, right and bottom of what may be drawn, and how round the corners of that are.
    pub clip: [f32; 4],
    pub cut: f32,
    /// Pixels to the point.
    pub scale: f32,
    /// How wide it is seen, as a share of that, while the disc turns over: 1 when it doesn't.
    pub wide: f32,
    pub strength: f32,
    /// The bloom is gone at three times so many points.
    pub reach: f32,
    /// Towards where from its middle the light gathers, and how much of it does, 0 to 1: a hand is there.
    pub side: [f32; 3],
}

/// How many times a second the colours go round.
pub(crate) const ROUNDS: f32 = 0.3;
/// `PARTS` in halo.wgsl, how many the ring is made of.
const PARTS: u32 = 192;

/// `Halo` in halo.wgsl, float for float.
type Numbers = [[f32; 4]; 8];

impl Halo {
    /// `rounds` is how many times the colours have been round, and `grain` how many of eight bits' steps noise moves
    /// a channel by.
    fn numbers(self, window: Window, linear: bool, colors: [[f32; 3]; 3], rounds: f32, grain: f32) -> Numbers {
        let [width, height] = window.size.map(|side| side as f32);
        let light = [self.strength, self.reach.max(1.0), rounds, grain / 255.0];
        let [[r, g, b], two, three] = colors;
        let after = |[r, g, b]: [f32; 3], last: f32| [r, g, b, last];
        let linear = f32::from(u8::from(linear));
        [self.rect, [width, height, self.scale, linear], light, self.clip, [r, g, b, self.cut], after(two, 0.0), after(three, self.wide), after(self.side, 0.0)]
    }
}

/// What a frame has round its discs, and what draws it.
pub(crate) struct Halos {
    rings: Blit,
    /// `Blit` gives each of its shapes a picture, and this one looks at none.
    nothing: g::BindGroup,
}

impl Part for Halos {
    fn blit(&mut self) -> &mut Blit {
        &mut self.rings
    }
}

impl Halos {
    pub fn new(device: &g::Device, encoder: &mut g::CommandEncoder) -> Halos {
        let rings = Blit::shaded(device, "halo", include_str!("halo.wgsl"), size_of::<Numbers>() as u64).with_corners(2 * (PARTS + 1));
        let nothing = rings.picture(device, &gpu::pixel(device, encoder, "nothing", g::Color::TRANSPARENT));
        Halos { rings, nothing }
    }

    /// Before the window is drawn: what this frame has. The `colors` are light, and have been round so many times.
    pub fn prepare(&mut self, f: &mut Work<'_>, window: Window, linear: bool, halos: &[Halo], colors: [[f32; 3]; 3], rounds: f32) {
        self.write(f, window, linear, halos, colors, rounds, 1.0);
    }

    #[allow(clippy::too_many_arguments)]
    fn write(&mut self, f: &mut Work<'_>, window: Window, linear: bool, halos: &[Halo], colors: [[f32; 3]; 3], rounds: f32, grain: f32) {
        self.rings.set_window(window.size.map(|side| side as f32));
        for (number, halo) in halos.iter().enumerate() {
            let numbers = halo.numbers(window, linear, colors, rounds, grain);
            f.queue.write_buffer(self.rings.slot(f.device, number), 0, bytemuck::cast_slice(&numbers));
        }
    }

    /// Draws one into a pass whose target has `format` and starts at `origin` in the window.
    pub fn draw(&self, pass: &mut g::RenderPass<'_>, format: g::TextureFormat, origin: [f32; 2], number: usize) {
        self.rings.draw(pass, format, origin, number, &self.nothing);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen};
    use rune_fx::{Fx, FxFrame, FxOptions, FxRenderer, GlowParams, GlowStyle, Shape, rgb};

    /// A disc of so many points in the middle of a square of so many.
    const SQUARE: f32 = 240.0;
    const DISC: f32 = 150.0;
    const COLORS: [u32; 3] = [0xff5a36, 0x38b6ff, 0xa1ff4a];
    const ALL: [f32; 4] = [-1e6, -1e6, 1e6, 1e6];

    /// The square, `scale` pixels to the point, over a ground of one grey, with what `draw` puts there.
    fn picture(card: &Gpu, scale: f32, ground: f64, draw: impl FnOnce(&mut g::CommandEncoder, &g::TextureView, u32)) -> Vec<u8> {
        let side = (SQUARE * scale).round() as u32;
        let off = Offscreen::new(&card.device, side, side);
        let mut encoder = card.device.create_command_encoder(&Default::default());
        gpu::clear(&mut encoder, &off.view, g::Color { r: ground, g: ground, b: ground, a: 1.0 });
        draw(&mut encoder, &off.view, side);
        off.copy(&mut encoder);
        card.queue.submit([encoder.finish()]);
        off.read(&card.device)
    }

    /// As `rune-fx` draws it.
    fn theirs(card: &Gpu, scale: f32, ground: f64, seconds: f32, linear: bool) -> Vec<u8> {
        picture(card, scale, ground, |encoder, view, side| {
            let mut fx = FxRenderer::with_pipeline_cache(&card.device, OFFSCREEN_FORMAT, FxOptions { dither: false }, None);
            fx.set_srgb_blend(!linear);
            let at = (SQUARE - DISC) / 2.0;
            let [color, core, third] = COLORS.map(rgb);
            let glow = GlowParams { style: GlowStyle::Aura, intensity: 0.9, radius: 9.0, aura_speed: ROUNDS, color, core, third, ..GlowParams::default() };
            let layers = [Fx::glow(glow).on(Shape::rounded(at, at, DISC, DISC, DISC / 2.0)).at(seconds)];
            fx.prepare(&card.device, &card.queue, &FxFrame { viewport: [side; 2], scale, layers: &layers, backdrop: None, sources: &[] });
            fx.draw_layer_in(&mut gpu::onto(encoder, view), OFFSCREEN_FORMAT, [0.0; 2], 0);
        })
    }

    fn ours(card: &Gpu, scale: f32, ground: f64, seconds: f32, linear: bool, (clip, cut): ([f32; 4], f32)) -> Vec<u8> {
        picture(card, scale, ground, |encoder, view, side| {
            let mut halos = Halos::new(&card.device, encoder);
            halos.ready(&card.device, [OFFSCREEN_FORMAT; 2], None);
            let at = (SQUARE - DISC) / 2.0 * scale;
            let halo = Halo { rect: [at, at, DISC * scale, DISC * scale], clip: clip.map(|side| side * scale), cut: cut * scale, scale, wide: 1.0, strength: 0.9, reach: 9.0, side: [0.0; 3] };
            let mut work = Work { device: &card.device, queue: &card.queue, encoder, cache: None };
            halos.write(&mut work, Window { size: [side; 2], scale }, linear, &[halo], COLORS.map(|color| rgb(color).0), seconds * ROUNDS, 0.0);
            halos.draw(&mut gpu::onto(work.encoder, view), OFFSCREEN_FORMAT, [0.0; 2], 0);
        })
    }

    #[test]
    fn it_is_the_light_rune_draws_and_none_of_it_is_cut_off() {
        let Some(card) = Gpu::test_headless() else { return };
        for (scale, ground, seconds, linear) in
            [(1.0, 0.0, 0.0, false), (1.25, 0.12, 3.3, false), (2.0, 0.04, 101.7, false), (2.0, 0.3, 9.1, false), (2.0, 0.04, 3.3, true)]
        {
            let (own, runes) = (ours(&card, scale, ground, seconds, linear, (ALL, 0.0)), theirs(&card, scale, ground, seconds, linear));
            let most = own.iter().zip(&runes).map(|(own, runes)| own.abs_diff(*runes)).max().expect("it has pixels");
            let brightest = own.iter().enumerate().filter(|(at, _)| at % 4 != 3).map(|(_, channel)| *channel).max();
            assert!(most <= 2 && brightest > Some(150), "at {scale}, over {ground}, {seconds} s, linear {linear}: {most} of 255 apart, {brightest:?} at the brightest");
        }
    }

    #[test]
    fn nothing_of_it_lies_outside_the_page() {
        let Some(card) = Gpu::test_headless() else { return };
        // The page ends in the middle of the light above and to the left, with a corner that goes into it.
        let page = [40.0, 38.0, 400.0, 400.0];
        let (whole, cut) = (ours(&card, 2.0, 0.5, 0.0, false, (ALL, 0.0)), ours(&card, 2.0, 0.5, 0.0, false, (page, 90.0)));
        let nothing = picture(&card, 2.0, 0.5, |_, _, _| {});
        let side = (SQUARE * 2.0) as usize;
        let pixel = |of: &[u8], [x, y]: [usize; 2]| <[u8; 4]>::try_from(&of[(y * side + x) * 4..][..4]).expect("four channels");
        // Over the page, beside it, past its corner, and well inside.
        for at in [[240, 70], [74, 240], [126, 124]] {
            assert!(pixel(&whole, at) != pixel(&nothing, at) && pixel(&cut, at) == pixel(&nothing, at), "at {at:?}");
        }
        assert_eq!(pixel(&whole, [404, 300]), pixel(&cut, [404, 300]));
    }
}
