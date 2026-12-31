//! The bars that rise and fall beside what plays (`visualizer::sounding`).
//!
//! They were a shape of Rune's first. On a page that scrolls Rune can't draw one shape again by itself and goes over
//! the whole page instead, thirty times a second while a song played on Home. Drawn here nothing of the page is asked.

use super::frost::{Window, Work};
use super::gpu::{self, Blit, Part};
use super::pane::decoded;
use rune_gpu as g;

/// The bars in one slot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Bars {
    /// Left, top, width and height in window pixels.
    pub rect: [f32; 4],
    /// The colour, 0 to 1 a channel.
    pub ink: [f32; 3],
}

/// `Bars` in bars.wgsl, float for float.
type Numbers = [[f32; 4]; 5];

impl Bars {
    fn numbers(self, window: Window, linear: bool, [a, b, c, d, e, f]: [f32; 6]) -> Numbers {
        let [width, height] = window.size.map(|side| side as f32);
        let [red, green, blue] = if linear { self.ink.map(decoded) } else { self.ink };
        [self.rect, [width, height, self.rect[2] / 24.0, 0.0], [red, green, blue, 1.0], [a, b, c, d], [e, f, 0.0, 0.0]]
    }
}

/// What draws them.
pub(crate) struct Sounds {
    bars: Blit,
    /// `Blit` gives each of its shapes a picture, and this one looks at none.
    nothing: g::BindGroup,
}

impl Part for Sounds {
    fn blit(&mut self) -> &mut Blit {
        &mut self.bars
    }
}

impl Sounds {
    pub fn new(device: &g::Device, encoder: &mut g::CommandEncoder) -> Sounds {
        let bars = Blit::shaded(device, "bars", include_str!("bars.wgsl"), size_of::<Numbers>() as u64);
        let nothing = bars.picture(device, &gpu::pixel(device, encoder, "nothing", g::Color::TRANSPARENT));
        Sounds { bars, nothing }
    }

    /// Before the window is drawn: what this frame has, all as `tall` as each other.
    pub fn prepare(&mut self, f: &mut Work<'_>, window: Window, linear: bool, bars: &[Bars], tall: [f32; 6]) {
        self.bars.set_window(window.size.map(|side| side as f32));
        for (number, bars) in bars.iter().enumerate() {
            let numbers = bars.numbers(window, linear, tall);
            f.queue.write_buffer(self.bars.slot(f.device, number), 0, bytemuck::cast_slice(&numbers));
        }
    }

    /// Draws one into a pass whose target has `format` and starts at `origin` in the window.
    pub fn draw(&self, pass: &mut g::RenderPass<'_>, format: g::TextureFormat, origin: [f32; 2], number: usize) {
        self.bars.draw(pass, format, origin, number, &self.nothing);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen};

    #[test]
    fn each_stands_where_the_glyph_has_it_and_as_tall_as_it_is_told() {
        let Some(card) = Gpu::test_headless() else { return };
        // 24 parts of four pixels each, 8 pixels into the picture.
        let (side, tall) = (112, [1.5, 6.0, 9.0, 5.0, 7.0, 3.0]);
        let off = Offscreen::new(&card.device, side, side);
        let mut encoder = card.device.create_command_encoder(&Default::default());
        gpu::clear(&mut encoder, &off.view, g::Color::BLACK);
        let mut sounds = Sounds::new(&card.device, &mut encoder);
        sounds.ready(&card.device, [OFFSCREEN_FORMAT; 2], None);
        let mut work = Work { device: &card.device, queue: &card.queue, encoder: &mut encoder, cache: None };
        let bars = Bars { rect: [8.0, 8.0, 96.0, 96.0], ink: [1.0; 3] };
        sounds.prepare(&mut work, Window { size: [side; 2], scale: 1.0 }, false, &[bars], tall);
        sounds.draw(&mut gpu::onto(&mut encoder, &off.view), OFFSCREEN_FORMAT, [0.0; 2], 0);
        off.copy(&mut encoder);
        card.queue.submit([encoder.finish()]);
        let picture = off.read(&card.device);
        let lit = |x: u32| (0..side).filter(|y| picture[((y * side + x) * 4) as usize] > 127).count();
        for (bar, tall) in tall.into_iter().enumerate() {
            let middle = 16 + 16 * bar as u32;
            // Its ends are round, a part past the height it is told.
            let high = lit(middle) as f32;
            assert!((high - (tall + 1.0) * 8.0).abs() <= 1.0, "bar {bar} is {high} pixels high");
            assert_eq!(lit(middle + 8), 0, "something stands after bar {bar}");
        }
    }
}
