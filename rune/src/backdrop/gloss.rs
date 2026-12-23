//! The pointer's lamp (`band`) on the cover that heads a list's page: the picture is brighter near it, in its own
//! colours, and a little darker away from it. White laid over it was a haze on a dark cover, and any edge in that
//! a stripe painted on it.
//!
//! What is drawn there is multiplied, so nothing is copied for it, and a picture, a gradient and the star on that are
//! lit alike. Rune can lay a picture over itself as light, too. For the layers that takes a driver makes Rune's
//! largest shader twice more, on the first picture that has them: the window of a new install stood still for 0.7 s on
//! an M3 when the pointer came to its first cover.

use super::band::{Bands, Lamp};
use super::frost::{Window, Work};
use super::gpu::{self, Blit, Part};
use rune_gpu as g;

/// How far past the cover's edge the lamp still lights it, in halves of the cover's side.
const REACH: f32 = 0.6;

/// One cover, in window pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Gloss {
    /// Left, top, width and height.
    pub rect: [f32; 4],
    pub radius: f32,
    /// The cover's `band::number`. None for the gradient of what has no picture.
    pub of: Option<[f32; 2]>,
}

/// `Gloss` in gloss.wgsl, float for float.
type Numbers = [[f32; 4]; 4];

impl Gloss {
    /// How much of the lamp's light falls on it, 0 to 1: all of it while the lamp is over it.
    fn lit(&self, lamp: Lamp) -> f32 {
        let [x, y, width, height] = self.rect;
        let past = |at: f32, from: f32, long: f32| (from - at).max(at - from - long).max(0.0) * 2.0 / long.max(1.0);
        let near = (1.0 - past(lamp.at[0], x, width).hypot(past(lamp.at[1], y, height)) / REACH).max(0.0);
        lamp.lit * near * near * (3.0 - 2.0 * near)
    }
}

/// The covers of a frame, and what lights them.
pub(crate) struct Glosses {
    quads: Blit,
    /// What one is given to look at that has no picture.
    nothing: g::TextureView,
    /// The soft picture of each of this frame's that the lamp lights.
    soft: Vec<Option<g::BindGroup>>,
}

impl Part for Glosses {
    fn blit(&mut self) -> &mut Blit {
        &mut self.quads
    }
}

impl Glosses {
    pub fn new(device: &g::Device, encoder: &mut g::CommandEncoder) -> Glosses {
        let quads = Blit::shaded(device, "gloss", include_str!("gloss.wgsl"), size_of::<Numbers>() as u64).doubling();
        Glosses { quads, nothing: gpu::pixel(device, encoder, "nothing", g::Color::TRANSPARENT), soft: Vec::new() }
    }

    /// Before the window is drawn: this frame's covers. `bands` has the lamp and the soft pictures.
    pub fn prepare(&mut self, f: &mut Work<'_>, window: Window, linear: bool, covers: &[Gloss], bands: &Bands) {
        let [width, height] = window.size.map(|side| side as f32);
        self.quads.set_window([width, height]);
        self.soft.clear();
        for (number, cover) in covers.iter().enumerate() {
            let (lamp, lit) = (bands.lamp(), cover.lit(bands.lamp()));
            if lit < 0.002 {
                self.soft.push(None);
                continue;
            }
            let soft = cover.of.and_then(|of| bands.soft(of));
            let [across, down] = soft.map_or([1.0; 2], |(_, shown)| shown);
            let flag = |is: bool| f32::from(u8::from(is));
            let numbers: Numbers =
                [cover.rect, [width, height, cover.radius, flag(linear)], [lamp.at[0], lamp.at[1], lit, 0.0], [across, down, flag(soft.is_some()), 0.0]];
            f.queue.write_buffer(self.quads.slot(f.device, number), 0, bytemuck::cast_slice(&numbers));
            self.soft.push(Some(self.quads.picture(f.device, soft.map_or(&self.nothing, |(picture, _)| picture))));
        }
    }

    /// Lights one in a pass whose target has `format` and starts at `origin` in the window, and has the cover.
    pub fn draw(&self, pass: &mut g::RenderPass<'_>, format: g::TextureFormat, origin: [f32; 2], number: usize) {
        if let Some(soft) = &self.soft[number] {
            self.quads.draw(pass, format, origin, number, soft);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backdrop::band::{self, Band, Of};
    use crate::backdrop::mesh::Meshes;
    use crate::backdrop::pane::{decoded, encoded};
    use crate::model::{ArtId, Artwork};
    use crate::settings::{Behind, Heading};
    use rune::Pixels;
    use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen};

    /// The window in pixels, and the cover in it.
    const WINDOW: [u32; 2] = [320, 280];
    const RECT: [f32; 4] = [60.0, 40.0, 200.0, 200.0];
    const MIDDLE: [f32; 2] = [160.0, 140.0];

    fn cover(of: Option<[f32; 2]>) -> Gloss {
        Gloss { rect: RECT, radius: 24.0, of }
    }

    fn lamp(at: [f32; 2]) -> Lamp {
        Lamp { at, lit: 1.0, put: true }
    }

    /// A window that is all `color` with a cover of that colour in it, which has a picture or hasn't, and a lamp there.
    /// `None` without a graphics chip.
    fn window(color: [u8; 3], pictured: bool, lamp: Lamp, linear: bool) -> Option<Vec<[f32; 3]>> {
        let card = Gpu::test_headless()?;
        let id: ArtId = "plain".into();
        let mut art = Artwork::default();
        let [r, g, b] = color;
        art.insert(id.clone(), Pixels::from_rgba(64, 64, [r, g, b, 255].repeat(64 * 64)));
        let of = band::number(&id);
        let off = Offscreen::new(&card.device, WINDOW[0], WINDOW[1]);
        let mut encoder = card.device.create_command_encoder(&Default::default());
        let (mut bands, mut glosses) = (Bands::new(&gpu::Card::testing(&card)), Glosses::new(&card.device, &mut encoder));
        glosses.ready(&card.device, [OFFSCREEN_FORMAT; 2], None);
        bands.ready(Behind::Wave);
        let shown = [Band { rect: [0.0, 0.0, 320.0, 280.0], clip: [0.0, 0.0, 320.0, 280.0], cut: 0.0, rib: 9.0, unit: 1.0, of: Of::Cover(of) }];
        bands.stir(&shown, Heading::default(), Some(lamp), None, 0.0, false);
        let (mut work, window) = (Work { device: &card.device, queue: &card.queue, encoder: &mut encoder, cache: None }, Window { size: WINDOW, scale: 1.0 });
        bands.prepare(&mut work, window, linear, &shown, 0.0, &art, &mut Meshes::made(&card));
        glosses.prepare(&mut work, window, linear, &[cover(pictured.then_some(of))], &bands);
        let [r, g, b] = color.map(|channel| { let shown = f32::from(channel) / 255.0; f64::from(if linear { decoded(shown) } else { shown }) });
        glosses.draw(&mut gpu::begin(&mut encoder, &off.view, g::LoadOp::Clear(g::Color { r, g, b, a: 1.0 })), OFFSCREEN_FORMAT, [0.0; 2], 0);
        off.copy(&mut encoder);
        card.queue.submit([encoder.finish()]);
        Some(off.read(&card.device).as_chunks::<4>().0.iter().map(|[r, g, b, _]| [r, g, b].map(|channel| f32::from(*channel) / 255.0)).collect())
    }

    fn at(picture: &[[f32; 3]], [x, y]: [f32; 2]) -> [f32; 3] {
        picture[y as usize * WINDOW[0] as usize + x as usize]
    }

    #[test]
    fn a_colour_under_the_lamp_is_as_bright_as_if_it_were_laid_over_itself() {
        for color in [[0, 0, 0], [24, 20, 40], [120, 120, 120], [200, 60, 30], [30, 90, 200], [250, 210, 40], [255, 255, 255]] {
            let Some(lit) = window(color, true, lamp(MIDDLE), false) else { return };
            let wanted = color.map(|channel| 1.0 - (1.0 - f32::from(channel) / 255.0).powi(2));
            let is = at(&lit, MIDDLE);
            // The ribs' picture has none left of the weakest channel of a strong colour, which gets less light for that.
            assert!(is.iter().zip(wanted).all(|(is, wanted)| (-0.06..0.03).contains(&(is - wanted))), "{color:?} is {is:?} and not {wanted:?}");
        }
    }

    #[test]
    fn it_is_darker_away_from_the_lamp_with_no_edge_in_between() {
        let Some(lit) = window([150, 150, 150], true, lamp([80.0, 140.0]), false) else { return };
        let row: Vec<f32> = (62..258).map(|x| at(&lit, [x as f32, 140.0])[0]).collect();
        let (most, least) = (row[18], row[195]);
        assert!(most > 0.75 && (0.45..0.56).contains(&least), "from {most} to {least}, of 0.588");
        assert!(row.windows(2).all(|two| (two[1] - two[0]).abs() < 0.012), "{row:?}");
        assert!(row[20..].windows(2).all(|two| two[1] <= two[0] + 0.004), "it gets brighter again: {row:?}");
    }

    #[test]
    fn what_is_round_the_cover_is_left_as_it_is_and_so_is_a_cover_far_from_the_lamp() {
        let own = 150.0 / 255.0;
        let Some(lit) = window([150, 150, 150], true, lamp(MIDDLE), false) else { return };
        let [x, y, w, h] = RECT;
        for out in [[x - 2.0, 140.0], [x + w + 1.0, 140.0], [160.0, y - 2.0], [160.0, y + h + 1.0], [x + 3.0, y + 3.0], [x + w - 4.0, y + h - 4.0]] {
            assert!((at(&lit, out)[0] - own).abs() < 0.003, "it is lit at {out:?}: {:?}", at(&lit, out));
        }
        for lamp in [lamp([x + w + 0.7 * w / 2.0, 140.0]), Lamp { lit: 0.0, ..lamp(MIDDLE) }] {
            assert!(window([150, 150, 150], true, lamp, false).unwrap().iter().all(|color| (color[0] - own).abs() < 0.003), "{lamp:?} lights it");
        }
    }

    /// The lamp comes to the cover from beside it, and its light with it.
    #[test]
    fn the_light_comes_and_goes_with_the_lamp_and_not_at_once() {
        let falls = |x: f32| cover(None).lit(lamp([x, 140.0]));
        assert_eq!((falls(61.0), falls(259.0), falls(260.0 + 61.0)), (1.0, 1.0, 0.0));
        let way: Vec<f32> = (0..70).map(|x| falls(258.0 + x as f32)).collect();
        assert!(way.windows(2).all(|two| two[1] <= two[0] && two[0] - two[1] < 0.03), "{way:?}");
    }

    #[test]
    fn a_gradient_is_lit_without_a_picture_and_in_linear_light_a_colour_is_too() {
        let Some(plain) = window([60, 90, 140], false, lamp(MIDDLE), false) else { return };
        let more = at(&plain, MIDDLE);
        assert!([60.0, 90.0, 140.0].iter().zip(more).all(|(own, is)| (is / (own / 255.0) - 1.35).abs() < 0.04), "{more:?}");
        // The window holds light there, and not what is shown.
        let linear = at(&window([120, 120, 120], true, lamp(MIDDLE), true).unwrap(), MIDDLE)[0];
        assert!((encoded(linear) - 0.47 * 1.37).abs() < 0.04, "{}", encoded(linear));
    }
}
