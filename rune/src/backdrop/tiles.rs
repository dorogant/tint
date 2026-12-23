//! Home's tiles under the pointer: the light of the cover comes out into its tile, behind the ribbed glass that is
//! behind the cover on its own page (`band`), and goes back as the pointer leaves.
//!
//! Which tile that is, the compositor sees from where the pointer is, so no view is built for it. A tile nobody points at
//! draws nothing, and its cover isn't even softened before somebody does.

use super::band::{Lamp, Of, toned};
use super::depth;
use super::frost::{Window, Work};
use super::gpu::{self, Blit, Part};
use crate::fx;
use crate::model::Artwork;
use rune_gpu as g;

/// Seconds the light takes to come out, and to go back.
const COMES: f32 = 0.22;
const GOES: f32 = 0.3;

/// The side of a cover's soft copy in pixels, its blur's sigma in those, and how many it looks at to either side.
const SIDE: usize = 48;
const SIGMA: f32 = 1.6;
const TAPS: isize = 4;

/// How strongly the light shows at the most, and how bright it may get: a white name of 13 points is read on it.
const STRENGTH: f32 = 0.84;
const BRIGHTEST: f32 = 0.34;

/// One tile, in window pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Tile {
    /// Left, top, width and height, and left, top, right and bottom of what may be drawn.
    pub rect: [f32; 4],
    pub clip: [f32; 4],
    pub radius: f32,
    /// How wide one rib is, and a point of the smallest interface.
    pub rib: f32,
    pub unit: f32,
    pub of: Of,
}

impl Tile {
    fn holds(&self, [x, y]: [f32; 2]) -> bool {
        let ([left, top, width, height], [from, above, to, below]) = (self.rect, self.clip);
        x >= left.max(from) && x < (left + width).min(to) && y >= top.max(above) && y < (top + height).min(below)
    }
}

/// `Tile` in tiles.wgsl, float for float.
type Numbers = [[f32; 4]; 5];

/// A tile's light, for as long as the tile is in the window.
struct Light {
    of: Of,
    /// How far it has come out, 0 to 1.
    out: f32,
    /// What it is drawn with, and how strongly. None before it came out for the first time.
    picture: Option<(g::BindGroup, f32)>,
}

/// The tiles of a frame, and what lights them.
pub(crate) struct Tiles {
    quads: Blit,
    /// One for each of this frame's.
    lights: Vec<Light>,
}

impl Part for Tiles {
    fn blit(&mut self) -> &mut Blit {
        &mut self.quads
    }
}

impl Tiles {
    pub fn new(device: &g::Device) -> Tiles {
        Tiles { quads: Blit::shaded(device, "tiles", include_str!("tiles.wgsl"), size_of::<Numbers>() as u64), lights: Vec::new() }
    }

    /// Before `prepare`: `dt` seconds went by, and the pointer is there now, in window pixels, if it is over the
    /// tiles. True while the light of one comes or goes.
    pub fn follow(&mut self, tiles: &[Tile], pointer: Option<[f32; 2]>, dt: f32) -> bool {
        let mut were = std::mem::take(&mut self.lights);
        let mut moves = false;
        for tile in tiles {
            let found = were.iter().position(|light| light.of == tile.of);
            let mut light = found.map_or(Light { of: tile.of, out: 0.0, picture: None }, |found| were.swap_remove(found));
            let wanted = f32::from(u8::from(pointer.is_some_and(|at| tile.holds(at))));
            let step = dt / if wanted > light.out { COMES } else { GOES };
            light.out += (wanted - light.out).clamp(-step, step);
            moves |= light.out != wanted;
            self.lights.push(light);
        }
        moves
    }

    /// Before the window is drawn: this frame's tiles, which `follow` was told of.
    pub fn prepare(&mut self, f: &mut Work<'_>, window: Window, linear: bool, tiles: &[Tile], lamp: Option<Lamp>, art: &Artwork) {
        let [width, height] = window.size.map(|side| side as f32);
        self.quads.set_window([width, height]);
        for (number, (tile, light)) in tiles.iter().zip(&mut self.lights).enumerate() {
            if light.out <= 0.0 {
                continue;
            }
            if light.picture.is_none() {
                light.picture = softened(tile.of, art).map(|(pixels, strength)| {
                    let texture = gpu::written(f.device, "tile", [SIDE as u32; 2]);
                    gpu::write(f.queue, &texture, [SIDE as u32; 2], &pixels);
                    (self.quads.picture(f.device, &texture.create_view(&Default::default())), strength)
                });
            }
            let Some((_, strength)) = light.picture else { continue };
            let lamp = lamp.unwrap_or_default();
            let out = light.out * light.out * (3.0 - 2.0 * light.out);
            let numbers: Numbers = [
                tile.rect,
                [width, height, tile.radius, f32::from(u8::from(linear))],
                tile.clip,
                [lamp.at[0], lamp.at[1], lamp.lit, out],
                [tile.rib, strength, tile.unit, 0.0],
            ];
            f.queue.write_buffer(self.quads.slot(f.device, number), 0, bytemuck::cast_slice(&numbers));
        }
    }

    /// Lights one in a pass whose target has `format` and starts at `origin` in the window.
    pub fn draw(&self, pass: &mut g::RenderPass<'_>, format: g::TextureFormat, origin: [f32; 2], number: usize) {
        if let Some(Light { out, picture: Some((picture, _)), .. }) = self.lights.get(number)
            && *out > 0.0
        {
            self.quads.draw(pass, format, origin, number, picture);
        }
    }
}

/// The soft picture of what a tile shows, in the glass's tones, and how strongly it may be laid there. None until
/// the cover has been decoded.
fn softened(of: Of, art: &Artwork) -> Option<(Vec<u8>, f32)> {
    let colors: Vec<[f32; 3]> = match of {
        Of::Cover(number) => depth::soft(art.numbered(number)?.0, SIDE, SIGMA, TAPS)?.into_iter().map(|color| color.map(|channel| channel / 255.0)).collect(),
        // Its badge goes from the second of these to the third.
        Of::Mesh([_, from, to, _], _) => {
            let [from, to] = [from, to].map(|color| fx::channels(color).map(|channel| channel / 255.0));
            let part = |at: usize| (at % SIDE + at / SIDE) as f32 / (2 * SIDE - 2) as f32;
            (0..SIDE * SIDE).map(|at| [0, 1, 2].map(|channel| from[channel] + (to[channel] - from[channel]) * part(at))).collect()
        }
    };
    let toned: Vec<[f32; 3]> = colors.into_iter().map(toned).collect();
    let light = toned.iter().map(|[r, g, b]| 0.2126 * r + 0.7152 * g + 0.0722 * b).fold(0.0, f32::max);
    let pixels = toned.iter().flat_map(|[r, g, b]| [*r, *g, *b, 1.0].map(|channel| (channel * 255.0).round() as u8)).collect();
    Some((pixels, STRENGTH.min(BRIGHTEST / light.max(0.01))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backdrop::band;
    use crate::model::ArtId;
    use rune::Pixels;
    use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen};

    const WINDOW: [u32; 2] = [320, 100];
    const RECT: [f32; 4] = [20.0, 20.0, 280.0, 56.0];
    const FRAME: f32 = 1.0 / 60.0;

    fn tile(of: Of) -> Tile {
        Tile { rect: RECT, clip: [0.0, 0.0, 320.0, 100.0], radius: 8.0, rib: 7.0, unit: 1.0, of }
    }

    /// A black window with a tile in it `seconds` after the pointer came there. None without a graphics chip.
    fn drawn(cover: Option<[u8; 3]>, at: [f32; 2], seconds: f32) -> Option<Vec<[f32; 3]>> {
        let card = Gpu::test_headless()?;
        let (id, mut art): (ArtId, _) = ("plain".into(), Artwork::default());
        if let Some([r, g, b]) = cover {
            art.insert(id.clone(), Pixels::from_rgba(64, 64, [r, g, b, 255].repeat(64 * 64)));
        }
        let shown = [tile(if cover.is_some() { Of::Cover(band::number(&id)) } else { Of::Mesh([0x103060, 0x2060c0, 0x4080ff, 0x102040], 3) })];
        let off = Offscreen::new(&card.device, WINDOW[0], WINDOW[1]);
        let mut encoder = card.device.create_command_encoder(&Default::default());
        let mut tiles = Tiles::new(&card.device);
        tiles.ready(&card.device, [OFFSCREEN_FORMAT; 2], None);
        tiles.follow(&shown, Some(at), seconds);
        let mut work = Work { device: &card.device, queue: &card.queue, encoder: &mut encoder, cache: None };
        tiles.prepare(&mut work, Window { size: WINDOW, scale: 1.0 }, false, &shown, Some(Lamp { at, lit: 1.0, put: false }), &art);
        tiles.draw(&mut gpu::begin(&mut encoder, &off.view, g::LoadOp::Clear(g::Color::BLACK)), OFFSCREEN_FORMAT, [0.0; 2], 0);
        off.copy(&mut encoder);
        card.queue.submit([encoder.finish()]);
        Some(off.read(&card.device).as_chunks::<4>().0.iter().map(|[r, g, b, _]| [r, g, b].map(|channel| f32::from(*channel) / 255.0)).collect())
    }

    fn light(picture: &[[f32; 3]], [x, y, wide, high]: [usize; 4]) -> f32 {
        let all = (y..y + high).flat_map(|row| (x..x + wide).map(move |column| row * WINDOW[0] as usize + column));
        all.map(|at| { let [r, g, b] = picture[at]; 0.2126 * r + 0.7152 * g + 0.0722 * b }).sum::<f32>() / (wide * high) as f32
    }

    #[test]
    fn the_light_comes_out_of_the_cover_under_the_pointer_and_nowhere_else() {
        let middle = [180.0, 48.0];
        for cover in [Some([200, 60, 30]), None] {
            let Some(whole) = drawn(cover, middle, 1.0) else { return };
            let (near, far) = (light(&whole, [80, 30, 28, 36]), light(&whole, [262, 30, 28, 36]));
            assert!(near > 0.08 && far < near && far > 0.01, "{cover:?}: {near} beside the cover, {far} at the end");
            assert_eq!([light(&whole, [0, 0, 320, 20]), light(&whole, [0, 77, 320, 23]), light(&whole, [301, 0, 19, 100])], [0.0; 3], "it shows past the tile");
            // On its way it has come past the cover and not to the end.
            let half = drawn(cover, middle, 0.5 * COMES).unwrap();
            assert!(light(&half, [80, 30, 14, 36]) > 0.05 && light(&half, [262, 30, 28, 36]) < 0.004);
        }
        let away = drawn(Some([200, 60, 30]), [180.0, 90.0], 1.0).unwrap();
        assert_eq!(light(&away, [0, 0, 320, 100]), 0.0, "it is lit with the pointer beside it");
    }

    /// Over the brightest covers as well. The tile under it is the page and an eighth of white.
    #[test]
    fn a_name_is_read_on_it() {
        for cover in [[255; 3], [143; 3], [250, 220, 60], [90, 200, 240], [30, 30, 34]] {
            let Some(lit) = drawn(Some(cover), [110.0, 48.0], 1.0) else { return };
            let most = (76..250).step_by(7).map(|x| light(&lit, [x, 40, 14, 16])).fold(0.0, f32::max);
            // What of the plate comes through beside the light.
            let ground = most + 0.17 * (1.0 - most);
            let linear = ((ground + 0.055) / 1.055).powf(2.4);
            let stands = 1.05 / (linear + 0.05);
            println!("{cover:?}: {stands:.2} to 1 on {most:.2}");
            assert!(stands >= 4.5, "a white name stands out {stands} to 1 from the light of {cover:?}");
        }
    }

    #[test]
    fn it_can_be_turned_back_on_its_way_and_then_nothing_moves() {
        let Some(card) = Gpu::test_headless() else { return };
        let mut tiles = Tiles::new(&card.device);
        let shown = [tile(Of::Cover([1.0, 2.0])), Tile { rect: [20.0, 120.0, 280.0, 56.0], clip: [0.0, 0.0, 320.0, 300.0], ..tile(Of::Cover([3.0, 4.0])) }];
        let [first, second] = [Some([180.0, 48.0]), Some([180.0, 148.0])];
        assert!(!tiles.follow(&shown, None, FRAME) && tiles.follow(&shown, first, FRAME));
        (0..5).for_each(|_| _ = tiles.follow(&shown, first, FRAME));
        let came = tiles.lights[0].out;
        assert!(tiles.follow(&shown, second, FRAME) && tiles.lights[0].out < came && tiles.lights[0].out > 0.0, "it jumps");
        let frames = (1..100).find(|_| !tiles.follow(&shown, second, FRAME)).expect("it never rests");
        assert!((12..20).contains(&frames) && tiles.lights[0].out == 0.0 && tiles.lights[1].out == 1.0, "{frames}");
        // The tiles change places, and the light stays with what it is of.
        tiles.follow(&[shown[1], shown[0]], second, FRAME);
        assert_eq!(tiles.lights[0].out, 1.0);
    }
}
