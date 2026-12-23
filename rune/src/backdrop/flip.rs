//! The playing disc as a coin that turns over (`playing::turn`): a cover on either side of it, a rim that catches the
//! light, and the light round it as narrow as it stands.

use super::frost::{Window, Work};
use super::gpu::{self, Blit, Part};
use crate::fx::channels;
use crate::model::{ArtId, Artwork};
use crate::playing::turn::Side;
use rune_gpu as g;

/// How far past the disc's square the coin may be drawn, as a share of its side: what is nearer looks larger.
const PAST: f32 = 0.06;

/// The least of its width that the light round it keeps as it stands on edge.
const NARROW: f32 = 0.14;

/// `Coin` in flip.wgsl, float for float.
type Numbers = [[f32; 4]; 6];

/// What is on a side: whose cover, in what size it was decoded.
type Struck = (ArtId, [u32; 2]);

pub(crate) struct Flips {
    quads: Blit,
    /// The two sides as they were last given to the graphics card.
    sides: [Option<(Struck, g::TextureView)>; 2],
    pictures: Option<g::BindGroup>,
    /// There is one to be drawn in this frame.
    shown: bool,
}

/// How wide the coin is seen, as a share of the disc, for what goes round it.
pub(crate) fn wide(coin: &Side) -> f32 {
    coin.round.cos().abs().max(NARROW)
}

impl Part for Flips {
    fn blit(&mut self) -> &mut Blit {
        &mut self.quads
    }
}

impl Flips {
    pub fn new(device: &g::Device) -> Flips {
        let quads = Blit::among(device, "flip", include_str!("flip.wgsl"), size_of::<Numbers>() as u64, 1);
        Flips { quads, sides: [None, None], pictures: None, shown: false }
    }

    /// Before the window is drawn: the coin where the disc is, `rect` in window pixels, cut to `clip`. Its rim takes on a
    /// little of `ink`. Its pictures are let go of once there is none.
    pub fn prepare(&mut self, f: &mut Work<'_>, window: Window, linear: bool, coin: Option<(&Side, [f32; 4], [f32; 4])>, ink: u32, art: &Artwork) {
        self.shown = false;
        let Some((coin, rect, clip)) = coin else {
            (self.sides, self.pictures) = ([None, None], None);
            return;
        };
        for (side, id) in self.sides.iter_mut().zip(&coin.faces) {
            let Some((pixels, _)) = art.held(id) else { continue };
            let (width, height) = pixels.size();
            let struck = (id.clone(), [width, height]);
            if side.as_ref().is_some_and(|(before, _)| *before == struck) {
                continue;
            }
            let texture = gpu::written(f.device, "flip", struck.1);
            if pixels.with_rgba(|_, _, rgba| gpu::write(f.queue, &texture, struck.1, rgba)).is_some() {
                *side = Some((struck, texture.create_view(&Default::default())));
                self.pictures = None;
            }
        }
        let [Some(((_, one), front)), Some(((_, two), back))] = &self.sides else { return };
        if self.pictures.is_none() {
            self.pictures = Some(self.quads.pictures(f.device, front, std::slice::from_ref(back)));
        }
        let [width, height] = window.size.map(|side| side as f32);
        self.quads.set_window([width, height]);
        let (sine, cosine) = coin.round.sin_cos();
        let shares = [*one, *two].map(|size| gpu::covering(size, [rect[2], rect[3]]));
        let [r, g, b] = channels(ink).map(|channel| channel / 255.0);
        let numbers: Numbers = [
            rect,
            [width, height, PAST, f32::from(u8::from(linear))],
            clip,
            [cosine, sine, coin.left.max(0.0), 0.0],
            [shares[0][0], shares[0][1], shares[1][0], shares[1][1]],
            [r, g, b, 0.0],
        ];
        f.queue.write_buffer(self.quads.slot(f.device, 0), 0, bytemuck::cast_slice(&numbers));
        self.shown = true;
    }

    /// Draws it into a pass whose target has `format` and starts at `origin` in the window.
    pub fn draw(&self, pass: &mut g::RenderPass<'_>, format: g::TextureFormat, origin: [f32; 2]) {
        if let Some(pictures) = self.pictures.as_ref().filter(|_| self.shown) {
            self.quads.draw(pass, format, origin, 0, pictures);
        }
    }
}
