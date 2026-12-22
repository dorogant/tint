//! A bar of clear glass on a page of frosted glass, for the one thing there to look at: the line
//! being sung. It shows the window's background sharp where the page has it blurred.

use super::frost::{Window, Work};
use super::gpu::{self, Blit};
use rune_gpu as g;

/// One bar, in window pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Crystal {
    /// Left, top, width and height.
    pub rect: [f32; 4],
    pub radius: f32,
    /// Left, top, right and bottom of what may be drawn, and the corner radius of that.
    pub clip: [f32; 4],
    pub cut: f32,
    /// It looks through at the window's background. On a page that has a picture of its own,
    /// soft already, it only catches the light.
    pub looks: bool,
}

/// `Crystal` in crystal.wgsl, float for float.
type Numbers = [[f32; 4]; 4];

/// The bars of a frame, and what draws them.
pub(crate) struct Crystals {
    quads: Blit,
    /// What one is given to look at that looks at nothing.
    nothing: g::BindGroup,
    /// The background as clear glass is given it, and the shader's hold on it.
    behind: Option<(g::TextureView, g::BindGroup)>,
}

impl Crystals {
    pub fn new(device: &g::Device, encoder: &mut g::CommandEncoder) -> Crystals {
        let quads = Blit::shaded(device, "crystal", include_str!("crystal.wgsl"), size_of::<Numbers>() as u64);
        let nothing = quads.picture(device, &gpu::pixel(device, encoder, "nothing", g::Color::TRANSPARENT));
        Crystals { quads, nothing, behind: None }
    }

    /// Makes the shaders for passes of these formats.
    pub fn ready(&mut self, device: &g::Device, formats: [g::TextureFormat; 2], cache: Option<&g::PipelineCache>) {
        for format in formats {
            self.quads.ready(device, format, cache);
        }
    }

    /// Before the window is drawn: this frame's bars, and the background they look at, if it has one.
    pub fn prepare(&mut self, f: &mut Work<'_>, window: Window, linear: bool, bars: &[Crystal], behind: Option<&g::TextureView>) {
        let [width, height] = window.size.map(|side| side as f32);
        self.quads.set_window([width, height]);
        let behind = behind.filter(|_| bars.iter().any(|bar| bar.looks));
        if self.behind.as_ref().map(|(view, _)| view) != behind {
            self.behind = behind.map(|view| (view.clone(), self.quads.picture(f.device, view)));
        }
        for (number, bar) in bars.iter().enumerate() {
            let flag = |is: bool| f32::from(u8::from(is));
            let looks = flag(bar.looks && behind.is_some());
            let numbers: Numbers = [bar.rect, [width, height, window.scale, bar.cut], bar.clip, [bar.radius, looks, flag(linear), 0.0]];
            f.queue.write_buffer(self.quads.slot(f.device, number), 0, bytemuck::cast_slice(&numbers));
        }
    }

    /// Draws one into a pass whose target has `format` and starts at `origin` in the window.
    pub fn draw(&self, pass: &mut g::RenderPass<'_>, format: g::TextureFormat, origin: [f32; 2], number: usize) {
        let behind = self.behind.as_ref().map_or(&self.nothing, |(_, picture)| picture);
        self.quads.draw(pass, format, origin, number, behind);
    }

    /// Nobody sees the window: lets go of the picture.
    pub fn rest(&mut self) {
        self.behind = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backdrop::pane::decoded;
    use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen};

    /// The window, in pixels, two to a point, and the bar in its middle.
    const WINDOW: [u32; 2] = [800, 240];
    const SCALE: f32 = 2.0;
    const RECT: [f32; 4] = [100.0, 60.0, 600.0, 120.0];

    /// The window over `ground` with a bar on it that looks at `behind`, where a place's color is told by how far
    /// right and down it is. The picture has half a pixel a point, as one behind a page does.
    fn window(card: &Gpu, bar: Crystal, ground: g::Color, behind: impl Fn(f32, f32) -> [f32; 3]) -> Vec<[f32; 3]> {
        let size = WINDOW.map(|side| side / 4);
        let pixels: Vec<u8> = (0..size[0] * size[1])
            .flat_map(|at| {
                let [r, g, b] = behind((at % size[0]) as f32 * 4.0 + 2.0, (at / size[0]) as f32 * 4.0 + 2.0);
                [r, g, b, 1.0].map(|channel| (channel * 255.0).round() as u8)
            })
            .collect();
        let picture = gpu::written(&card.device, "picture", size);
        gpu::write(&card.queue, &picture, size, &pixels);
        let off = Offscreen::new(&card.device, WINDOW[0], WINDOW[1]);
        let mut encoder = card.device.create_command_encoder(&Default::default());
        let mut bars = Crystals::new(&card.device, &mut encoder);
        bars.ready(&card.device, [OFFSCREEN_FORMAT; 2], None);
        let mut work = Work { device: &card.device, queue: &card.queue, encoder: &mut encoder, cache: None };
        bars.prepare(&mut work, Window { size: WINDOW, scale: SCALE }, false, &[bar], Some(&picture.create_view(&Default::default())));
        bars.draw(&mut gpu::begin(&mut encoder, &off.view, g::LoadOp::Clear(ground)), OFFSCREEN_FORMAT, [0.0; 2], 0);
        off.copy(&mut encoder);
        card.queue.submit([encoder.finish()]);
        off.read(&card.device).as_chunks::<4>().0.iter().map(|[r, g, b, _]| [r, g, b].map(|channel| f32::from(*channel) / 255.0)).collect()
    }

    fn bar() -> Crystal {
        Crystal { rect: RECT, radius: 40.0, clip: [0.0, 0.0, WINDOW[0] as f32, WINDOW[1] as f32], cut: 0.0, looks: true }
    }

    fn at(picture: &[[f32; 3]], x: f32, y: f32) -> [f32; 3] {
        picture[y as usize * WINDOW[0] as usize + x as usize]
    }

    /// The words lie this far in from its ends and from its top and bottom, in pixels.
    fn under_words(picture: &[[f32; 3]]) -> Vec<[f32; 3]> {
        let [x, y, w, h] = RECT;
        let rows = (y + 22.0) as usize..(y + h - 22.0) as usize;
        rows.flat_map(|row| ((x + 36.0) as usize..(x + w - 36.0) as usize).map(move |column| (column, row))).map(|(column, row)| at(picture, column as f32, row as f32)).collect()
    }

    #[test]
    fn it_shows_an_edge_behind_it_as_an_edge() {
        let Some(card) = Gpu::test_headless() else { return };
        let picture = window(&card, bar(), g::Color::BLACK, |x, _| if x < 400.0 { [0.05; 3] } else { [0.4; 3] });
        let row: Vec<f32> = (300..500).map(|x| at(&picture, x as f32, 120.0)[1]).collect();
        let (dark, light) = (row[0], row[199]);
        assert!(light - dark > 0.25, "from {dark} to {light}");
        // The page beside it has the same edge a hundred pixels wide.
        let wide = row.iter().filter(|shade| (0.1..0.9).contains(&((**shade - dark) / (light - dark)))).count();
        assert!(wide <= 8, "the edge is {wide} pixels wide");
        // Smooth, too: each pixel is no darker than the last, and no step is most of the way.
        let steps: Vec<f32> = row.windows(2).map(|two| two[1] - two[0]).collect();
        assert!(steps.iter().all(|step| *step > -0.005 && *step < 0.45 * (light - dark)), "{steps:?}");
    }

    #[test]
    fn it_bends_what_is_behind_it_along_its_edge() {
        let Some(card) = Gpu::test_headless() else { return };
        // Red over a line twenty points down in the glass, and green under it.
        let line = RECT[1] + 40.0;
        let picture = window(&card, bar(), g::Color::BLACK, |_, y| if y < line { [0.4, 0.0, 0.0] } else { [0.0, 0.4, 0.0] });
        let green = |down: f32| {
            let [r, g, _] = at(&picture, 400.0, RECT[1] + down);
            g > r
        };
        assert!(green(0.0), "its rim shows what lies deeper in the glass");
        assert!((8..24).all(|down| !green(down as f32)), "and nothing further in is bent as far");
        assert!(green(60.0), "its middle is where it is");
    }

    #[test]
    fn white_words_stand_out_on_it_and_it_is_no_hole_in_the_dark() {
        let Some(card) = Gpu::test_headless() else { return };
        // As light as clear glass is ever given anything (`limit_luma` in clear.wgsl), and as dark.
        for (behind, page) in [(0.46, 0.4), (0.0, 0.09)] {
            let ground = g::Color { r: page, g: page, b: page, a: 1.0 };
            let picture = window(&card, bar(), ground, |_, _| [behind; 3]);
            let lights = under_words(&picture).into_iter().map(|[r, g, b]| 0.2126 * decoded(r) + 0.7152 * decoded(g) + 0.0722 * decoded(b));
            let (least, most) = lights.fold((1.0f32, 0.0f32), |(least, most), light| (least.min(light), most.max(light)));
            assert!(1.05 / (most + 0.05) >= 4.5, "white stands out {} to 1 over {behind}", 1.05 / (most + 0.05));
            assert!(least >= decoded(0.045), "over {behind} it is as dark as {least}");
        }
    }

    #[test]
    fn it_ends_where_it_ends_and_with_its_page() {
        let Some(card) = Gpu::test_headless() else { return };
        let ground = g::Color { r: 0.2, g: 0.2, b: 0.2, a: 1.0 };
        let white = |_: f32, _: f32| [0.46; 3];
        let page = 0.2;
        let whole = window(&card, bar(), ground, white);
        let [x, y, w, h] = RECT;
        // Round corners: the page is seen there, a little darker for the shadow, and never lighter.
        for corner in [[x, y], [x + w - 1.0, y], [x, y + h - 1.0], [x + w - 1.0, y + h - 1.0]] {
            let shade = at(&whole, corner[0], corner[1])[1];
            assert!(shade <= page + 0.004 && shade > page * 0.6, "a corner is {shade}");
        }
        assert_eq!(at(&whole, 20.0, 20.0), at(&whole, 780.0, 20.0), "its shadow is as far to the left as to the right");
        // Cut to the left half of the window, the other is the page's own.
        let half = window(&card, Crystal { clip: [0.0, 0.0, 400.0, 240.0], ..bar() }, ground, white);
        assert!(at(&half, 390.0, 120.0)[1] > 0.4 && (at(&half, 410.0, 120.0)[1] - page).abs() < 0.004);
    }

    #[test]
    fn on_a_page_with_a_picture_of_its_own_it_only_catches_the_light() {
        let Some(card) = Gpu::test_headless() else { return };
        for page in [0.1, 0.3] {
            let ground = g::Color { r: page, g: page, b: page, a: 1.0 };
            // It isn't told what is behind the window, which isn't what is behind the page.
            let picture = window(&card, Crystal { looks: false, ..bar() }, ground, |_, _| [1.0, 0.0, 0.0]);
            let [r, _, b] = at(&picture, 400.0, 130.0);
            assert!(r <= b && r >= page as f32, "red shows through: {r}, {b}");
            assert!(b < page as f32 + 0.06, "on {page} it is {b}");
            assert!(at(&picture, 260.0, RECT[1] + 1.0)[1] > page as f32 + 0.15, "its rim isn't lit");
        }
    }
}
