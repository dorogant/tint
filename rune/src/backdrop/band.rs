//! The light behind the heading of a list's page: its cover once more, as wide as the page,
//! soft, under ribbed glass, and running out into the songs. What has no picture has its mesh
//! gradient there.
//!
//! What is soft has no detail in it, so it is worked out small: a cover's once, a gradient's
//! as often as it moves. What the glass then does to a pixel is one look at that and a few
//! sums. Rune drew the cover into a layer, copied that, blurred the copy in nine passes, laid
//! `rune-fx`'s glass over it and masked the layer, for every picture of the window.
//!
//! The pointer carries a lamp along behind the glass. The ribs near it light up, each as a thin
//! light in the colour of what it shows, and the way it went stirs them (`wake`).

use super::depth;
use super::frost::{self, Window, Work};
use super::gpu::{self, Blit, Canvas};
use super::pane::{decoded, encoded};
use super::wake::{self, Wake};
use crate::fx;
use crate::model::{ArtId, Artwork};
use rune_fx::{FxRenderer, Shape};
use rune_gpu as g;
use std::hash::{DefaultHasher, Hash as _, Hasher as _};

/// The side of a cover's soft copy in pixels, its blur's sigma in those, and how many of them
/// it looks at to either side.
const SIDE: usize = 128;
const SIGMA: f32 = 2.1;
const TAPS: isize = 6;

/// How strongly the light shows, and how bright it may get. White words lie on it, so a pale
/// cover is let through less than a dark one.
const STRENGTH: f32 = 0.64;
const BRIGHTEST: f32 = 0.36;
/// The lamp makes that brighter up to here on the whole. From a brighter ground the smallest words of the
/// heading stand out less than 4.5 to 1 where the window's glass is as thin as it can be set.
const FULL: f32 = 0.25;

/// The width of one rib of the glass, in Compact points. Narrow enough to read as glass: from
/// twice as wide on, a busy cover breaks into bars.
pub(crate) const RIB: f32 = 7.0;

/// Points to a pixel of a gradient's picture.
const COARSE: f32 = 4.0;

/// How many pictures are kept: the open page's, that of the page it was turned from, and two
/// to go back to.
const KEPT: usize = 4;

/// What a band shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Of {
    /// The cover that has this `number`.
    Cover([f32; 2]),
    /// A gradient in these colours, and what arranges them.
    Mesh([u32; 4], u32),
}

/// A cover's name as numbers an effect slot has room for: 48 bits of its hash, which no two
/// of a library's covers share.
pub(crate) fn number(id: &ArtId) -> [f32; 2] {
    let mut hasher = DefaultHasher::new();
    id.hash(&mut hasher);
    let hash = hasher.finish();
    // An `f32` holds 24 of them exactly.
    [hash >> 24, hash].map(|part| (part & 0xff_ffff) as f32)
}

/// One band, in window pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Band {
    /// Left, top, width and height.
    pub rect: [f32; 4],
    /// Left, top, right and bottom of what may be drawn, and the corner radius of that.
    pub clip: [f32; 4],
    pub cut: f32,
    /// How wide one rib of the glass is.
    pub rib: f32,
    pub of: Of,
}

/// Where the pointer is, for the glass it is over.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Lamp {
    /// In window pixels.
    pub at: [f32; 2],
    /// How brightly it is lit, 0 to 1.
    pub lit: f32,
    /// It was put there, and hasn't come from where it was.
    pub put: bool,
}

/// `Band` in band.wgsl, float for float.
type Numbers = [[f32; 4]; 7];

/// How large the picture is that the shader reads the wake from: a row for each rib, and for each place on that
/// the four cells round it.
const FOURS: [u32; 2] = [wake::ROWS as u32 + 1, wake::COLUMNS as u32];

/// That picture, from the wake's cells as it tells them. The glass is a mirror at its upper and lower edge.
fn fours(cells: &[u8]) -> Vec<u8> {
    let round = |rib: &[u8; wake::ROWS], place: usize| [0, 1, 2, 3].map(|on| rib[(place + on).saturating_sub(2).min(wake::ROWS - 1)]);
    cells.as_chunks().0.iter().flat_map(|rib| (0..=wake::ROWS).flat_map(move |place| round(rib, place))).collect()
}

/// What the glass makes of a colour behind it, in display values from 0 to 1: deeper, and its
/// dark lifted. `rune-fx`'s, for ribs that are frosted (`fluted` in its fill.wgsl).
fn toned(color: [f32; 3]) -> [f32; 3] {
    let light = color.map(decoded);
    let grey = 0.2126 * light[0] + 0.7152 * light[1] + 0.0722 * light[2];
    light.map(|channel| encoded((grey + (channel - grey) * 1.5).max(0.0)) * 0.8 + 0.07)
}

/// `strength` of a light that gets as bright as `light`.
fn strength(light: f32) -> f32 {
    STRENGTH.min(BRIGHTEST / light.max(0.01))
}

/// How much of a picture's width and height shows where it covers a rectangle without being
/// stretched, both told as width over height.
fn shown(picture: f32, rect: f32) -> [f32; 2] {
    if picture > rect { [rect / picture, 1.0] } else { [1.0, picture / rect] }
}

/// How many ribs there are on either side of a band's middle, where two of them meet.
fn half(band: &Band) -> f32 {
    (band.rect[2] * 0.5 / band.rib.max(1.0)).ceil()
}

/// A picture as the bands show it.
struct Kept {
    of: Of,
    given: g::BindGroup,
    strength: f32,
    /// A cover's, and its width over its height. What isn't one is drawn to fit.
    cover: Option<(g::TextureView, f32)>,
    /// A gradient's, and when in its flow it was drawn last.
    flows: Option<(Canvas, f32)>,
}

/// The bands of a frame, and what draws them.
pub(crate) struct Bands {
    quads: Blit,
    /// What draws the gradients, once there was one.
    fx: Option<FxRenderer>,
    /// The latest last.
    kept: Vec<Kept>,
    /// Which of `kept` each band of this frame shows. None until its cover is there.
    shows: Vec<Option<usize>>,
    lamp: Lamp,
    /// What the lamp stirred up on the band that is painted last, as the shader reads it, and what that band shows.
    wake: Wake,
    cells: g::Texture,
    on: Option<Of>,
}

impl Bands {
    pub fn new(device: &g::Device) -> Bands {
        let cells = gpu::written(device, "wake", FOURS);
        let beside = Some(cells.create_view(&Default::default()));
        let quads = Blit::beside(device, "band", include_str!("band.wgsl"), size_of::<Numbers>() as u64, beside);
        Bands { quads, fx: None, kept: Vec::new(), shows: Vec::new(), lamp: Lamp::default(), wake: Wake::default(), cells, on: None }
    }

    /// Makes the shaders for passes of these formats.
    pub fn ready(&mut self, device: &g::Device, formats: [g::TextureFormat; 2], cache: Option<&g::PipelineCache>) {
        for format in formats {
            self.quads.ready(device, format, cache);
        }
    }

    /// Before `prepare`: `dt` seconds went by, and the pointer's lamp is there now. True while the ribs
    /// still move from what it stirred up.
    pub fn stir(&mut self, bands: &[Band], lamp: Option<Lamp>, dt: f32, still: bool) -> bool {
        let lamp = lamp.unwrap_or(Lamp { lit: 0.0, put: true, ..self.lamp });
        let was = std::mem::replace(&mut self.lamp, lamp);
        let band = bands.last();
        let on = band.map(|band| band.of);
        if self.on != on || still {
            self.on = on;
            self.wake.calm();
        }
        let Some(band) = band.filter(|_| !still) else { return false };
        self.wake.span(2 * half(band) as usize);
        if !lamp.put {
            let [left, top, width, _] = band.rect;
            // The page may have been scrolled meanwhile. That alone stirs nothing.
            let cell = |[x, y]: [f32; 2]| [(x - left - width * 0.5) / band.rib + half(band), (y - top) / band.rib];
            self.wake.stir(cell(was.at), cell(lamp.at));
        }
        self.wake.step(dt);
        self.wake.runs()
    }

    /// The lamp as `stir` was told of it last.
    pub fn lamp(&self) -> Lamp {
        self.lamp
    }

    /// The soft picture of the cover that has this number, `toned`, where one of these shows it, and how much of its
    /// width and height a square has room for.
    pub fn soft(&self, number: [f32; 2]) -> Option<(&g::TextureView, [f32; 2])> {
        let (picture, shape) = self.kept.iter().find(|kept| kept.of == Of::Cover(number))?.cover.as_ref()?;
        Some((picture, shown(*shape, 1.0)))
    }

    /// As `stir` said last.
    pub fn stirred(&self) -> bool {
        self.wake.runs()
    }

    /// Before the window is drawn: this frame's bands. `linear` is whether the window mixes colours
    /// in linear light, `phase` how long the gradients have flowed for. True when one of the bands
    /// is a gradient's.
    pub fn prepare(&mut self, f: &mut Work<'_>, window: Window, linear: bool, bands: &[Band], phase: f32, art: &Artwork) -> bool {
        self.shows.clear();
        if bands.is_empty() {
            return false;
        }
        self.quads.set_window(window.size.map(|side| side as f32));
        // The ones this frame shows go to the end, so that what is let go of is the oldest.
        for band in bands {
            match self.kept.iter().position(|kept| kept.of == band.of) {
                Some(found) => {
                    let kept = self.kept.remove(found);
                    self.kept.push(kept);
                }
                None => self.kept.extend(self.make(f, band, art)),
            }
        }
        let spare = self.kept.len().saturating_sub(KEPT.max(bands.len()));
        self.kept.drain(..spare);
        let mut flows = false;
        let lamp = self.lamp;
        for (at, band) in bands.iter().enumerate() {
            let found = self.kept.iter().position(|kept| kept.of == band.of);
            self.shows.push(found);
            let Some(kept) = found.map(|found| &mut self.kept[found]) else { continue };
            let [_, _, width, height] = band.rect;
            if let (Of::Mesh(colors, seed), Some((canvas, drawn))) = (band.of, &mut kept.flows) {
                flows = true;
                let size = small(band.rect, window.scale);
                if canvas.size != size {
                    (*canvas, *drawn) = (Canvas::new(f.device, "band", size, frost::LIGHT), f32::NAN);
                    kept.given = self.quads.picture(f.device, &canvas.view);
                }
                if *drawn != phase {
                    *drawn = phase;
                    let fx = self.fx.get_or_insert_with(|| frost::mesher(f.device, f.cache));
                    let shape = Shape::rounded(0.0, 0.0, size[0] as f32, size[1] as f32, 0.0);
                    frost::flow(fx, f, canvas, &fx::gradient(colors.map(glazed), seed, phase, shape), 1.0);
                }
            }
            let [across, down] = kept.cover.as_ref().map_or([1.0; 2], |(_, shape)| shown(*shape, width / height.max(1.0)));
            let (first, cells) = if at + 1 == bands.len() { self.wake.told() } else { (0, Vec::new()) };
            let ribs = (cells.len() / wake::ROWS) as u32;
            let numbers: Numbers = [
                band.rect,
                [window.size[0] as f32, window.size[1] as f32, window.scale, band.cut],
                band.clip,
                [across, down, kept.strength, if linear { 1.0 } else { 0.0 }],
                [band.rib, 0.6 * band.rib, 1.0 / 255.0, FULL],
                [lamp.at[0], lamp.at[1], lamp.lit, 0.0],
                [first as f32 - half(band), ribs as f32, 0.0, 0.0],
            ];
            f.queue.write_buffer(self.quads.slot(f.device, at), 0, bytemuck::cast_slice(&numbers));
            if ribs > 0 {
                gpu::write(f.queue, &self.cells, [FOURS[0], ribs], &fours(&cells));
            }
        }
        flows
    }

    fn make(&self, f: &mut Work<'_>, band: &Band, art: &Artwork) -> Option<Kept> {
        match band.of {
            Of::Cover(number) => {
                let (pixels, light) = art.numbered(number)?;
                let soft = depth::soft(pixels, SIDE, SIGMA, TAPS)?;
                let glazed: Vec<u8> = soft
                    .into_iter()
                    .flat_map(|color| {
                        let [r, g, b] = toned(color.map(|channel| channel / 255.0)).map(|channel| (channel * 255.0).round() as u8);
                        [r, g, b, 255]
                    })
                    .collect();
                let texture = gpu::written(f.device, "band", [SIDE as u32; 2]);
                gpu::write(f.queue, &texture, [SIDE as u32; 2], &glazed);
                let view = texture.create_view(&Default::default());
                let given = self.quads.picture(f.device, &view);
                let (width, height) = pixels.size();
                Some(Kept { of: band.of, given, strength: strength(light), cover: Some((view, width as f32 / height.max(1) as f32)), flows: None })
            }
            Of::Mesh(colors, _) => {
                let light = colors.map(|color| fx::luma(fx::channels(color))).into_iter().fold(0.0, f32::max);
                let canvas = Canvas::new(f.device, "band", [1, 1], frost::LIGHT);
                let given = self.quads.picture(f.device, &canvas.view);
                Some(Kept { of: band.of, given, strength: strength(light), cover: None, flows: Some((canvas, f32::NAN)) })
            }
        }
    }

    /// Draws a band into a pass whose target has `format` and starts at `origin` in the window.
    pub fn draw(&self, pass: &mut g::RenderPass<'_>, format: g::TextureFormat, origin: [f32; 2], number: usize) {
        if let Some(kept) = self.shows.get(number).copied().flatten() {
            self.quads.draw(pass, format, origin, number, &self.kept[kept].given);
        }
    }
}

/// The size of the picture a gradient is drawn in for a band there.
fn small([_, _, width, height]: [f32; 4], scale: f32) -> [u32; 2] {
    [width, height].map(|side| (side / (COARSE * scale.max(0.5))).ceil().max(1.0) as u32)
}

/// A gradient's colour, 0xRRGGBB, under the glass.
fn glazed(color: u32) -> u32 {
    fx::packed(toned(fx::channels(color).map(|channel| channel / 255.0)).map(|channel| channel * 255.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::Pixels;
    use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen};

    const SIZE: [u32; 2] = [400, 240];

    /// A black window of `SIZE`, and what lays bands over it.
    struct Rig {
        card: Gpu,
        off: Offscreen,
        lights: Bands,
        art: Artwork,
    }

    impl Rig {
        fn new() -> Option<Rig> {
            let card = Gpu::test_headless()?;
            let off = Offscreen::new(&card.device, SIZE[0], SIZE[1]);
            let mut lights = Bands::new(&card.device);
            lights.ready(&card.device, [OFFSCREEN_FORMAT; 2], None);
            Some(Rig { card, off, lights, art: Artwork::default() })
        }

        /// The window with these bands in it, and whether one of them flows.
        fn draw(&mut self, bands: &[Band], phase: f32) -> (Vec<u8>, bool) {
            let mut encoder = self.card.device.create_command_encoder(&Default::default());
            let mut work = Work { device: &self.card.device, queue: &self.card.queue, encoder: &mut encoder, cache: None };
            let window = Window { size: SIZE, scale: 1.0 };
            let flows = self.lights.prepare(&mut work, window, false, bands, phase, &self.art);
            {
                let mut pass = gpu::begin(&mut encoder, &self.off.view, g::LoadOp::Clear(g::Color::BLACK));
                for number in 0..bands.len() {
                    self.lights.draw(&mut pass, OFFSCREEN_FORMAT, [0.0; 2], number);
                }
            }
            self.off.copy(&mut encoder);
            self.card.queue.submit([encoder.finish()]);
            (self.off.read(&self.card.device), flows)
        }

        fn cover(&mut self, name: &str, paint: impl Fn(u32, u32) -> [u8; 3]) -> Of {
            let id: ArtId = name.into();
            let rgba = (0..64 * 64).flat_map(|at| { let [r, g, b] = paint(at % 64, at / 64); [r, g, b, 255] }).collect();
            self.art.insert(id.clone(), Pixels::from_rgba(64, 64, rgba));
            Of::Cover(number(&id))
        }
    }

    const BAND: [f32; 4] = [20.0, 30.0, 360.0, 180.0];

    fn band(of: Of) -> Band {
        Band { rect: BAND, clip: [0.0, 0.0, 400.0, 240.0], cut: 0.0, rib: 9.0, of }
    }

    /// The mean colour of a part of the window, `[x, y, width, height]`.
    fn mean(pixels: &[u8], [x, y, width, height]: [usize; 4]) -> [f32; 3] {
        let mut sum = [0.0; 3];
        for at in (y..y + height).flat_map(|row| (x..x + width).map(move |column| row * SIZE[0] as usize + column)) {
            for (sum, channel) in sum.iter_mut().zip(&pixels[at * 4..]) {
                *sum += f32::from(*channel) / (width * height) as f32;
            }
        }
        sum
    }

    #[test]
    fn a_cover_s_number_is_its_own_and_fits_a_slot() {
        let numbers: Vec<[f32; 2]> = (0..500).map(|n| number(&format!("https://i.scdn.co/image/{n}").as_str().into())).collect();
        for (at, one) in numbers.iter().enumerate() {
            assert!(one.iter().all(|part| (0.0..16_777_216.0).contains(part) && part.fract() == 0.0), "{one:?}");
            assert!(!numbers[..at].contains(one));
        }
        assert_eq!(numbers[7], number(&"https://i.scdn.co/image/7".into()));
    }

    #[test]
    fn a_place_on_a_rib_has_the_four_cells_round_it() {
        let two: Vec<u8> = (0..2 * wake::ROWS as u8).collect();
        let fours = fours(&two);
        let ribs: Vec<_> = fours.as_chunks::<4>().0.chunks(FOURS[0] as usize).collect();
        assert!(ribs.len() == 2 && ribs.iter().all(|rib| rib.len() == wake::ROWS + 1));
        assert_eq!([ribs[0][0], ribs[0][1], ribs[0][2], ribs[0][7]], [[0, 0, 0, 1], [0, 0, 1, 2], [0, 1, 2, 3], [5, 6, 7, 8]]);
        assert_eq!([ribs[0][43], ribs[0][44], ribs[1][0]], [[41, 42, 43, 43], [42, 43, 43, 43], [44, 44, 44, 45]]);
        let last = format!("const LAST: vec2<i32> = vec2<i32>({}, {});", FOURS[0] - 1, FOURS[1] - 1);
        assert!(include_str!("band.wgsl").contains(&last), "the shader looks for them elsewhere");
    }

    #[test]
    fn the_glass_lifts_the_dark_and_deepens_a_colour() {
        let grey = |level: f32| toned([level; 3]);
        assert!((grey(0.0)[0] - 0.07).abs() < 1e-3 && (grey(1.0)[0] - 0.87).abs() < 1e-3);
        assert!(grey(0.5).iter().all(|channel| (channel - (0.5 * 0.8 + 0.07)).abs() < 1e-3), "{:?}", grey(0.5));
        let [r, g, b] = toned([0.6, 0.4, 0.3]);
        let plain = [0.6, 0.4, 0.3].map(|channel: f32| channel * 0.8 + 0.07);
        assert!(r > plain[0] && b < plain[2] && r > g && g > b, "{r} {g} {b}");
    }

    #[test]
    fn it_is_the_cover_s_light_strongest_at_the_top_and_gone_at_the_bottom() {
        let Some(mut rig) = Rig::new() else { return };
        // Red on the left and blue on the right.
        let of = rig.cover("two", |x, _| if x < 32 { [150, 30, 30] } else { [30, 40, 150] });
        let (pixels, flows) = rig.draw(&[band(of)], 0.0);
        assert!(!flows, "a cover stands still");
        let red = mean(&pixels, [60, 34, 90, 6]);
        let wanted = toned([150.0, 30.0, 30.0].map(|channel| channel / 255.0)).map(|channel| channel * STRENGTH * 255.0);
        assert!(red.iter().zip(wanted).all(|(is, wanted)| (is - wanted).abs() < 6.0), "{red:?} for {wanted:?}");
        let blue = mean(&pixels, [250, 34, 90, 6]);
        assert!(blue[2] > 2.0 * blue[0] && red[0] > 2.0 * red[2], "{red:?} {blue:?}");
        let down: Vec<f32> = [34, 70, 110, 150, 190, 206].map(|y| mean(&pixels, [60, y, 90, 4])[0]).to_vec();
        assert!(down.windows(2).all(|pair| pair[1] < pair[0]) && down[5] < 3.0, "{down:?}");
        for outside in [[0, 0, 400, 29], [0, 31, 19, 170], [381, 31, 19, 170], [0, 211, 400, 29]] {
            assert_eq!(mean(&pixels, outside), [0.0; 3], "it shows at {outside:?}");
        }
    }

    #[test]
    fn a_page_cuts_it_and_a_pale_cover_is_let_through_less() {
        let Some(mut rig) = Rig::new() else { return };
        let of = rig.cover("white", |_, _| [255; 3]);
        let page = Band { clip: [60.0, 50.0, 340.0, 220.0], cut: 24.0, ..band(of) };
        let (pixels, _) = rig.draw(&[page], 0.0);
        assert_eq!(mean(&pixels, [0, 0, 400, 50]), [0.0; 3], "it shows over the page's top");
        assert_eq!(mean(&pixels, [60, 50, 4, 4]), [0.0; 3], "its corner isn't round");
        let lit = mean(&pixels, [100, 52, 200, 4])[0] / 255.0;
        assert!((0.2..BRIGHTEST).contains(&lit), "{lit} bright");
    }

    #[test]
    fn what_has_no_picture_has_its_gradient_which_flows() {
        let Some(mut rig) = Rig::new() else { return };
        let of = Of::Mesh([0x103060, 0x2060c0, 0x4080ff, 0x102040], 3);
        let (first, flows) = rig.draw(&[band(of)], 1.0);
        let top = mean(&first, [60, 34, 280, 6]);
        assert!(flows && top[2] > 60.0 && top[2] > 2.0 * top[0], "{top:?}");
        assert!(rig.draw(&[band(of)], 1.0).0 == first, "it is drawn again at the same moment");
        assert!(rig.draw(&[band(of)], 9.0).0 != first, "it stands still");
    }

    #[test]
    fn a_cover_shows_once_it_is_there_and_only_the_latest_are_kept() {
        let Some(mut rig) = Rig::new() else { return };
        let late = Of::Cover(number(&"late".into()));
        assert_eq!(mean(&rig.draw(&[band(late)], 0.0).0, [0, 0, 400, 240]), [0.0; 3]);
        assert_eq!(rig.cover("late", |_, _| [90; 3]), late);
        assert!(mean(&rig.draw(&[band(late)], 0.0).0, [60, 34, 280, 6])[0] > 40.0);
        // Two at once, as while one page gives way to another.
        for name in ["a", "b", "c", "d", "e", "f"] {
            let of = rig.cover(name, |_, _| [60; 3]);
            rig.draw(&[band(late), band(of)], 0.0);
        }
        assert_eq!(rig.lights.kept.len(), KEPT);
        assert!(rig.lights.kept.iter().any(|kept| kept.of == late), "what is on screen was let go of");
        rig.draw(&[], 0.0);
        assert!(rig.lights.shows.is_empty());
    }

    const FRAME: f32 = 1.0 / 60.0;

    fn lamp(at: [f32; 2], put: bool) -> Option<Lamp> {
        Some(Lamp { at, lit: 1.0, put })
    }

    #[test]
    fn the_ribs_near_the_lamp_light_up_and_no_others() {
        let Some(mut rig) = Rig::new() else { return };
        let of = rig.cover("dark", |_, _| [60, 40, 90]);
        let band = Band { rib: 4.0, ..band(of) };
        let dark = rig.draw(&[band], 0.0).0;
        assert!(!rig.lights.stir(&[band], lamp([90.0, 100.0], true), FRAME, false), "a lamp that is put there stirs the glass");
        let lit = rig.draw(&[band], 0.0).0;
        let more = |part| mean(&lit, part)[2] - mean(&dark, part)[2];
        assert!(more([74, 84, 32, 32]) > 15.0, "{} brighter at the lamp", more([74, 84, 32, 32]));
        assert_eq!(mean(&lit, [320, 34, 56, 160]), mean(&dark, [320, 34, 56, 160]), "sixty ribs away");
        // No lamp is told while its element isn't in the window.
        rig.lights.stir(&[band], None, FRAME, false);
        assert!(rig.draw(&[band], 0.0).0 == dark, "it is still lit with no lamp");
    }

    #[test]
    fn a_lamp_that_moves_leaves_a_wake_and_the_picture_is_as_it_was_once_that_has_gone() {
        let Some(mut rig) = Rig::new() else { return };
        let glass = [band(rig.cover("dark", |_, _| [60, 40, 90]))];
        rig.lights.stir(&glass, lamp([240.0, 120.0], true), FRAME, false);
        let calm = rig.draw(&glass, 0.0).0;
        rig.lights.stir(&glass, lamp([120.0, 120.0], true), FRAME, false);
        assert!(rig.lights.stir(&glass, lamp([240.0, 120.0], false), FRAME, false), "nothing is stirred up");
        // It is on the way the lamp came, which the lamp itself doesn't light any more.
        let way = [110, 100, 40, 40];
        let mut most = 0.0f32;
        let mut pictures = 1;
        while rig.lights.stir(&glass, lamp([240.0, 120.0], false), FRAME, false) {
            pictures += 1;
            assert!(pictures < 150, "it never goes");
            if pictures % 4 == 0 {
                most = most.max((mean(&rig.draw(&glass, 0.0).0, way)[2] - mean(&calm, way)[2]).abs());
            }
        }
        println!("{most} of 255 brighter, for {pictures} pictures");
        assert!(most > 10.0 && pictures > 24, "{most} of 255 brighter, for {pictures} pictures");
        assert!(rig.draw(&glass, 0.0).0 == calm, "something is left of it");
    }

    #[test]
    fn only_a_lamp_that_moves_over_the_glass_stirs_it() {
        let Some(mut rig) = Rig::new() else { return };
        let (one, other) = (band(rig.cover("one", |_, _| [60; 3])), band(rig.cover("other", |_, _| [60; 3])));
        let scrolled = Band { rect: [BAND[0], BAND[1] - 70.0, BAND[2], BAND[3]], ..one };
        let stir = |rig: &mut Rig, bands: &[Band], lamp, still| rig.lights.stir(bands, lamp, FRAME, still);
        let near = || lamp([120.0, 120.0], false);
        assert!(!stir(&mut rig, &[one], lamp([120.0, 120.0], true), false));
        assert!(!stir(&mut rig, &[one], near(), false), "it stands still");
        assert!(!stir(&mut rig, &[scrolled], near(), false), "the page went by under it");
        assert!(!stir(&mut rig, &[one], lamp([300.0, 60.0], true), false), "it was put elsewhere");
        for (calms, still, why) in [(&[other][..], false, "another page came"), (&[], false, "the page went"), (&[one], true, "motion is off")] {
            stir(&mut rig, &[one], lamp([300.0, 60.0], true), false);
            assert!(stir(&mut rig, &[one], near(), false) && rig.lights.stirred());
            assert!(!stir(&mut rig, calms, near(), still) && !rig.lights.stirred(), "{why}, and it goes on");
            assert!(!stir(&mut rig, &[one], near(), false), "{why}, and it was there again afterwards");
        }
    }

    /// A page is seen going as the next one comes.
    #[test]
    fn a_wake_is_on_the_page_in_front() {
        let Some(mut rig) = Rig::new() else { return };
        let (back, front) = (rig.cover("back", |_, _| [60; 3]), rig.cover("front", |_, _| [60; 3]));
        let bands = [Band { rect: [20.0, 10.0, 360.0, 100.0], ..band(back) }, Band { rect: [20.0, 120.0, 360.0, 100.0], ..band(front) }];
        let dark = |at| Some(Lamp { at, lit: 0.0, put: false });
        rig.lights.stir(&bands, dark([60.0, 150.0]), FRAME, false);
        while rig.lights.stir(&bands, dark([60.0, 150.0]), FRAME, false) {}
        let calm = rig.draw(&bands, 0.0).0;
        rig.lights.stir(&bands, dark([300.0, 150.0]), FRAME, false);
        (0..4).for_each(|_| _ = rig.lights.stir(&bands, dark([300.0, 150.0]), FRAME, false));
        let stirred = rig.draw(&bands, 0.0).0;
        let row = |pictures: &[u8], y: usize| pictures[y * SIZE[0] as usize * 4..][..SIZE[0] as usize * 4].to_vec();
        assert!((10..110).all(|y| row(&stirred, y) == row(&calm, y)), "it shows on the page behind");
        assert!((130..170).any(|y| row(&stirred, y) != row(&calm, y)), "it shows nowhere");
    }
}
