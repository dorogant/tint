//! What the pointer is on, lit behind ribbed glass: the light of a cover comes out into its tile on Home, into its song's
//! row or its playlist's, or falls round it on a shelf, and goes back as the pointer leaves. The numbers on Stats and the
//! two services at the first start stand on such light as well. It is the glass behind a cover on its own page (`band`).
//!
//! What that is, the compositor sees from where the pointer is, so no view is built for it. What nobody points at draws
//! nothing, and its cover isn't even softened before somebody does.

use super::band::{Lamp, Of, toned};
use super::depth;
use super::frost::{self, Window, Work};
use super::gpu::{self, Blit, Canvas, Part};
use super::mesh::{Flow, Meshes};
use crate::fx;
use crate::model::Artwork;
use crate::theme::Scale;
use rune_gpu as g;

/// The side of a cover's soft copy in pixels, its blur's sigma in those, and how many it looks at to either side.
const SIDE: usize = 48;
const SIGMA: f32 = 1.6;
const TAPS: isize = 4;

/// How many of the window's pixels a gradient of its own has one for, to either side.
const COARSE: f32 = 4.0;

/// How the light of a thing lies on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cast {
    /// A tile on Home, whose cover stands at its left edge and is as wide as the tile is high.
    Tile,
    /// A song's row, whose cover begins `from` points right of its edge and is `side` wide. The light has gone before
    /// what stands at the row's end.
    Row { from: u8, side: u8 },
    /// The same for a playlist in the sidebar, whose row it fills.
    Side { from: u8, side: u8 },
    /// A cover on a shelf, square or `round`, on a plate that reaches `past` it by as many points.
    Spill { round: bool, past: u8 },
    /// One of the numbers on Stats, on a gradient that is there anyway.
    Card,
    /// A service at the first start. The light comes from its left edge.
    Door,
}

impl Cast {
    /// A song's row whose cover is `side` wide and begins `from` right of its edge, both as they are laid out in `s`.
    pub fn row(s: Scale, from: f32, side: f32) -> Cast {
        Cast::Row { from: points(s, from), side: points(s, side) }
    }

    pub fn side(s: Scale, from: f32, side: f32) -> Cast {
        Cast::Side { from: points(s, from), side: points(s, side) }
    }

    /// A cover on a shelf.
    pub fn spill(s: Scale, round: bool) -> Cast {
        Cast::Spill { round, past: points(s, s.plate) }
    }

    /// As fifteen bits: three for which, and six each for the two lengths.
    pub fn number(self) -> u32 {
        let of = |which: u32, a: u8, b: u8| which | u32::from(a.min(63)) << 3 | u32::from(b.min(63)) << 9;
        match self {
            Cast::Tile => 0,
            Cast::Row { from, side } => of(1, from, side),
            Cast::Side { from, side } => of(2, from, side),
            Cast::Spill { round, past } => of(3, u8::from(round), past),
            Cast::Card => 4,
            Cast::Door => 5,
        }
    }

    pub fn numbered(number: u32) -> Cast {
        let [a, b] = [3, 9].map(|shift| (number >> shift & 63) as u8);
        match number & 7 {
            1 => Cast::Row { from: a, side: b },
            2 => Cast::Side { from: a, side: b },
            3 => Cast::Spill { round: a == 1, past: b },
            4 => Cast::Card,
            5 => Cast::Door,
            _ => Cast::Tile,
        }
    }

    /// Seconds the light takes to come out, and to go back. A hand goes over many rows on its way to one.
    fn takes(self) -> [f32; 2] {
        match self {
            Cast::Tile => [0.22, 0.3],
            Cast::Row { .. } | Cast::Side { .. } => [0.15, 0.24],
            Cast::Spill { .. } => [0.2, 0.34],
            Cast::Card => [0.24, 0.36],
            Cast::Door => [0.32, 0.42],
        }
    }

    /// How strongly the light shows at the most, and how bright it may get: what is written there in white is read on it,
    /// and the names under a song's are grey.
    fn shows(self) -> [f32; 2] {
        match self {
            Cast::Tile => [0.84, 0.34],
            Cast::Row { .. } | Cast::Side { .. } => [0.8, 0.27],
            Cast::Spill { .. } => [1.0, 0.39],
            Cast::Card => [1.0, 1.0],
            Cast::Door => [0.74, 0.34],
        }
    }

    /// Whether it lies on a gradient that is drawn there as well, and has to be the same.
    fn flows(self) -> bool {
        matches!(self, Cast::Card | Cast::Door)
    }
}

/// What `laid` points are in the smallest interface.
fn points(s: Scale, laid: f32) -> u8 {
    (laid / s.factor).round() as u8
}

/// One thing the pointer may light, in window pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Tile {
    /// Left, top, width and height, and left, top, right and bottom of what may be drawn.
    pub rect: [f32; 4],
    pub clip: [f32; 4],
    pub radius: f32,
    /// How wide one rib is, and a point of the smallest interface.
    pub rib: f32,
    pub unit: f32,
    pub cast: Cast,
    pub of: Of,
}

/// `Tile` in tiles.wgsl, float for float.
type Numbers = [[f32; 4]; 7];

impl Tile {
    fn holds(&self, [x, y]: [f32; 2]) -> bool {
        let [left, top, right, bottom] = self.seen();
        x >= left && x < right && y >= top && y < bottom
    }

    /// Left, top, right and bottom of what of it is in sight.
    pub fn seen(&self) -> [f32; 4] {
        let ([left, top, width, height], [from, above, to, below]) = (self.rect, self.clip);
        [left.max(from), top.max(above), (left + width).min(to), (top + height).min(below)]
    }

    /// How far it is from where another is.
    fn from(&self, [left, top, ..]: [f32; 4]) -> f32 {
        (self.rect[0] - left).hypot(self.rect[1] - top)
    }

    fn numbers(&self, window: [f32; 2], linear: bool, strength: f32, lamp: Lamp, out: f32) -> Numbers {
        let ([left, top, width, height], unit) = (self.rect, self.unit);
        let (mut rect, mut radius) = (self.rect, self.radius);
        let points = |points: u8| f32::from(points) * unit;
        // It begins two points behind a cover's edge and is there by the other one, so that nothing stands out beside
        // the cover's round corners.
        let behind = |from, side, reach: f32| [points(from) + 2.0 * unit, reach.max(1.0), points(side) * 1.1, 0.0];
        let (lit, runs, part) = match self.cast {
            Cast::Tile => (0.0, [height, width - height, 0.0, 0.36], [0.12, 0.88]),
            Cast::Row { from, side } => {
                let long = width - points(from) - points(side);
                (0.0, behind(from, side, (long * 0.72).min(330.0 * unit)), [0.2, 0.8])
            }
            Cast::Side { from, side } => {
                let long = width - points(from) - points(side);
                (0.0, behind(from, side, long + 14.0 * unit), [0.2, 0.8])
            }
            Cast::Door => (0.0, [0.0, width, 0.0, 0.34], [0.08, 0.92]),
            Cast::Card => (2.0, [0.0; 4], [0.0; 2]),
            Cast::Spill { round, past } => {
                let past = points(past);
                let half = (width - past * 2.0) / 2.0;
                // As far as the next cover, whose light isn't out.
                rect = [left - past, top, width + past * 2.0, height];
                radius = 0.0;
                (1.0, [half + past * 2.0, half + past, half, if round { half } else { 8.0 * unit }], [half + past * 2.0, height - half - past])
            }
        };
        [
            rect,
            [window[0], window[1], radius, f32::from(u8::from(linear))],
            self.clip,
            [lamp.at[0], lamp.at[1], lamp.lit, out],
            [self.rib, strength, unit, lit],
            runs,
            [part[0], part[1], 0.0, 0.0],
        ]
    }
}

/// A thing's light, for as long as that is in the window.
struct Light {
    cast: Cast,
    of: Of,
    at: [f32; 4],
    /// How far it has come out, 0 to 1.
    out: f32,
    /// What it is drawn with. None before it came out for the first time.
    picture: Option<Picture>,
}

struct Picture {
    group: g::BindGroup,
    strength: f32,
    /// What a gradient that flows is drawn in, and as it was when.
    canvas: Option<(Canvas, f32)>,
}

/// The things of a frame that can be lit, and what lights them.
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

    /// Before `prepare`: `dt` seconds went by, and the pointer is there now, in window pixels, if it is over any
    /// of them. True while the light of one comes or goes.
    pub fn follow(&mut self, tiles: &[Tile], pointer: Option<[f32; 2]>, dt: f32) -> bool {
        let mut were = std::mem::take(&mut self.lights);
        let mut moves = false;
        for tile in tiles {
            // An album's songs have one cover, and a playlist can have a song twice: the one that was nearest is meant.
            let same = were.iter().enumerate().filter(|(_, light)| light.of == tile.of && light.cast == tile.cast);
            let found = same.map(|(at, light)| (at, tile.from(light.at))).min_by(|a, b| a.1.total_cmp(&b.1));
            let mut light = found.map_or(Light { cast: tile.cast, of: tile.of, at: tile.rect, out: 0.0, picture: None }, |(at, _)| were.swap_remove(at));
            light.at = tile.rect;
            let wanted = f32::from(u8::from(pointer.is_some_and(|at| tile.holds(at))));
            let [comes, goes] = tile.cast.takes();
            let step = dt / if wanted > light.out { comes } else { goes };
            light.out += (wanted - light.out).clamp(-step, step);
            moves |= light.out != wanted;
            self.lights.push(light);
        }
        moves
    }

    /// Before the window is drawn: this frame's, which `follow` was told of. `phase` is how long the gradients have
    /// flowed for, which `meshes` draws. True while one of those is lit.
    #[allow(clippy::too_many_arguments)]
    pub fn prepare(&mut self, f: &mut Work<'_>, window: Window, linear: bool, tiles: &[Tile], lamp: Option<Lamp>, phase: f32, art: &Artwork, meshes: &mut Meshes) -> bool {
        let size = window.size.map(|side| side as f32);
        self.quads.set_window(size);
        let mut flows = false;
        for (number, (tile, light)) in tiles.iter().zip(&mut self.lights).enumerate() {
            if light.out <= 0.0 {
                continue;
            }
            if let (Of::Mesh(colors, seed), true) = (tile.of, tile.cast.flows()) {
                flows = true;
                self.quads.flow(f, tile, light, Flow { colors, seed, phase }, meshes);
            } else if light.picture.is_none() {
                light.picture = softened(tile, art).map(|(pixels, strength)| {
                    let texture = gpu::written(f.device, "tile", [SIDE as u32; 2]);
                    gpu::write(f.queue, &texture, [SIDE as u32; 2], &pixels);
                    Picture { group: self.quads.picture(f.device, &texture.create_view(&Default::default())), strength, canvas: None }
                });
            }
            let Some(Picture { strength, .. }) = light.picture else { continue };
            let out = light.out * light.out * (3.0 - 2.0 * light.out);
            let numbers = tile.numbers(size, linear, strength, lamp.unwrap_or_default(), out);
            f.queue.write_buffer(self.quads.slot(f.device, number), 0, bytemuck::cast_slice(&numbers));
        }
        flows
    }

    /// Lights one in a pass whose target has `format` and starts at `origin` in the window.
    pub fn draw(&self, pass: &mut g::RenderPass<'_>, format: g::TextureFormat, origin: [f32; 2], number: usize) {
        if let Some(Light { out, picture: Some(Picture { group, .. }), .. }) = self.lights.get(number)
            && *out > 0.0
        {
            self.quads.draw(pass, format, origin, number, group);
        }
    }
}

impl Blit {
    /// Sees to it that `light` has the gradient as it is now.
    fn flow(&self, f: &mut Work<'_>, tile: &Tile, light: &mut Light, flow: Flow, meshes: &mut Meshes) {
        let size = [tile.rect[2], tile.rect[3]].map(|side| (side / COARSE).ceil().max(1.0) as u32);
        let kept = light.picture.take().filter(|picture| picture.canvas.as_ref().is_some_and(|(canvas, _)| canvas.size == size));
        let picture = light.picture.insert(kept.unwrap_or_else(|| {
            let canvas = Canvas::new(f.device, "tile", size, frost::LIGHT);
            let [strength, brightest] = tile.cast.shows();
            let most = flow.colors.map(|color| fx::luma(fx::channels(color))).into_iter().fold(0.0, f32::max);
            let strength = strength.min(brightest / most.max(0.01));
            Picture { group: self.picture(f.device, &canvas.view), strength, canvas: Some((canvas, f32::NAN)) }
        }));
        if let Some((canvas, drawn)) = &mut picture.canvas
            && *drawn != flow.phase
        {
            *drawn = flow.phase;
            meshes.fill(f, canvas, size.map(|side| side as f32), flow);
        }
    }
}

/// The soft picture of what a thing shows, in the glass's tones, and how strongly it may be laid there. None until
/// the cover has been decoded.
fn softened(tile: &Tile, art: &Artwork) -> Option<(Vec<u8>, f32)> {
    let colors: Vec<[f32; 3]> = match tile.of {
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
    let [strength, brightest] = tile.cast.shows();
    // What falls round a cover is held to its brightness place by place, by the shader.
    let strength = if let Cast::Spill { .. } = tile.cast { brightest } else { strength.min(brightest / light.max(0.01)) };
    Some((pixels, strength))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backdrop::band;
    use crate::model::ArtId;
    use crate::settings::Size;
    use rune::Pixels;
    use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen};

    const WINDOW: [u32; 2] = [320, 100];
    const RECT: [f32; 4] = [20.0, 20.0, 280.0, 56.0];
    const FRAME: f32 = 1.0 / 60.0;

    /// A cover of 40 points with two lines under it, on its plate.
    const ON_A_SHELF: Cast = Cast::Spill { round: false, past: 8 };
    const SHELVED: [f32; 4] = [130.0, 0.0, 56.0, 100.0];

    fn tile(of: Of) -> Tile {
        Tile { rect: RECT, clip: [0.0, 0.0, 320.0, 100.0], radius: 8.0, rib: 7.0, unit: 1.0, cast: Cast::Tile, of }
    }

    /// A black window with a tile in it `seconds` after the pointer came there. None without a graphics chip.
    fn drawn(cast: Cast, cover: Option<[u8; 3]>, at: [f32; 2], seconds: f32) -> Option<Vec<[f32; 3]>> {
        let card = Gpu::test_headless()?;
        let (id, mut art): (ArtId, _) = ("plain".into(), Artwork::default());
        if let Some([r, g, b]) = cover {
            art.insert(id.clone(), Pixels::from_rgba(64, 64, [r, g, b, 255].repeat(64 * 64)));
        }
        let rect = if cast == ON_A_SHELF { SHELVED } else { RECT };
        let shown = [Tile { cast, rect, ..tile(if cover.is_some() { Of::Cover(band::number(&id)) } else { Of::Mesh([0x103060, 0x2060c0, 0x4080ff, 0x102040], 3) }) }];
        let off = Offscreen::new(&card.device, WINDOW[0], WINDOW[1]);
        let mut encoder = card.device.create_command_encoder(&Default::default());
        let (mut tiles, mut meshes) = (Tiles::new(&card.device), Meshes::made(&card));
        tiles.ready(&card.device, [OFFSCREEN_FORMAT; 2], None);
        tiles.follow(&shown, Some(at), seconds);
        let mut work = Work { device: &card.device, queue: &card.queue, encoder: &mut encoder, cache: None };
        tiles.prepare(&mut work, Window { size: WINDOW, scale: 1.0 }, false, &shown, Some(Lamp { at, lit: 1.0, put: false }), 0.0, &art, &mut meshes);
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
            let Some(whole) = drawn(Cast::Tile, cover, middle, 1.0) else { return };
            let (near, far) = (light(&whole, [80, 30, 28, 36]), light(&whole, [262, 30, 28, 36]));
            assert!(near > 0.08 && far < near && far > 0.01, "{cover:?}: {near} beside the cover, {far} at the end");
            assert_eq!([light(&whole, [0, 0, 320, 20]), light(&whole, [0, 77, 320, 23]), light(&whole, [301, 0, 19, 100])], [0.0; 3], "it shows past the tile");
            // On its way it has come past the cover and not to the end.
            let half = drawn(Cast::Tile, cover, middle, 0.11).unwrap();
            assert!(light(&half, [80, 30, 14, 36]) > 0.05 && light(&half, [262, 30, 28, 36]) < 0.004);
        }
        let away = drawn(Cast::Tile, Some([200, 60, 30]), [180.0, 90.0], 1.0).unwrap();
        assert_eq!(light(&away, [0, 0, 320, 100]), 0.0, "it is lit with the pointer beside it");
    }

    /// How `ink` of white stands out from a ground that bright, as WCAG counts it.
    fn stands_out(ground: f32, ink: f32) -> f32 {
        let linear = |shown: f32| ((shown + 0.055) / 1.055).powf(2.4) + 0.05;
        linear(ground + (1.0 - ground) * ink) / linear(ground)
    }

    /// Over the brightest covers as well. What is under it is the page and a plate, of which some comes through.
    #[test]
    fn what_is_written_there_is_read_on_it() {
        // How a thing is lit, where its words are, how much of white the plate under them is and how much they are, and how
        // little they may stand out: names in full, and the smaller line under them no less than it does on a plain plate.
        let whole = [76, 250, 40, 16];
        let below = [138, 170, 58, 12];
        for (cast, words, plate, ink, least) in [
            (Cast::Tile, whole, 0.17, 1.0, 4.5),
            (Cast::Row { from: 8, side: 40 }, whole, 0.1, 0.95, 4.5),
            (Cast::Row { from: 8, side: 40 }, whole, 0.1, 0.63, 3.6),
            (Cast::Side { from: 4, side: 40 }, whole, 0.12, 0.7, 4.0),
            (ON_A_SHELF, below, 0.05, 0.92, 4.5),
            (ON_A_SHELF, [138, 170, 78, 10], 0.05, 0.63, 4.0),
            (Cast::Door, whole, 0.15, 0.96, 4.5),
        ] {
            let mut worst = f32::INFINITY;
            for cover in [[255; 3], [143; 3], [250, 220, 60], [90, 200, 240], [30, 30, 34]] {
                let Some(lit) = drawn(cast, Some(cover), if cast == ON_A_SHELF { [158.0, 48.0] } else { [110.0, 48.0] }, 1.0) else { return };
                let [from, to, top, tall] = words;
                let most = (from..to).step_by(7).map(|x| light(&lit, [x, top, 14, tall])).fold(0.0, f32::max);
                let stands = stands_out(most + plate * (1.0 - most), ink);
                println!("{cast:?}, {cover:?}: {stands:.2} to 1 on {most:.2}");
                worst = worst.min(stands);
            }
            assert!(worst >= least, "{ink} of white stands out {worst} to 1 from {cast:?}");
        }
    }

    #[test]
    fn how_a_thing_is_lit_goes_into_its_mark_and_comes_out_again() {
        for cast in [Cast::Tile, Cast::Row { from: 40, side: 40 }, Cast::Side { from: 4, side: 28 }, Cast::Spill { round: true, past: 8 }, Cast::Spill { round: false, past: 10 }, Cast::Card, Cast::Door] {
            assert!(cast.number() < 1 << 15);
            assert_eq!(Cast::numbered(cast.number()), cast);
        }
        // At every size of the interface they are the points of the smallest.
        for size in Size::ALL {
            let s = size.scale();
            assert_eq!(Cast::row(s, s.px(40.0), s.px(36.0)), Cast::Row { from: 40, side: 36 });
        }
    }

    /// The songs of an album share its cover.
    #[test]
    fn of_two_with_one_cover_the_one_under_the_pointer_is_lit() {
        let Some(card) = Gpu::test_headless() else { return };
        let mut tiles = Tiles::new(&card.device);
        let row = |top: f32| Tile { rect: [20.0, top, 280.0, 56.0], clip: [0.0, 0.0, 320.0, 300.0], cast: Cast::Row { from: 40, side: 40 }, ..tile(Of::Cover([1.0, 2.0])) };
        let rows = |down: f32| [row(20.0 - down), row(76.0 - down), row(132.0 - down)];
        let at = Some([180.0, 120.0]);
        (0..20).for_each(|_| _ = tiles.follow(&rows(0.0), at, FRAME));
        assert_eq!(tiles.lights.iter().map(|light| light.out).collect::<Vec<_>>(), [0.0, 1.0, 0.0]);
        // The list goes by under the pointer, and the light of each stays with it.
        assert!(tiles.follow(&rows(20.0), at, FRAME));
        assert!(tiles.lights[1].out < 1.0 && tiles.lights[1].out > 0.8 && tiles.lights[2].out > 0.0 && tiles.lights[0].out == 0.0);
    }

    /// Of a shelf: past the cover to all sides, furthest down, and nothing where the next cover and the strip's edge are.
    #[test]
    fn a_covers_light_falls_round_it_and_ends_before_the_next() {
        let Some(lit) = drawn(ON_A_SHELF, Some([200, 60, 30]), [158.0, 48.0], 1.0) else { return };
        let [beside, under, over, further] = [[132, 20, 4, 20], [142, 52, 32, 10], [142, 2, 32, 4], [142, 80, 32, 8]].map(|part| light(&lit, part));
        println!("{beside:.3} beside it, {under:.3} under it, {over:.3} over it and {further:.3} further down");
        assert!(under > beside && beside > 0.02 && over > 0.01 && further < under * 0.6);
        assert_eq!([light(&lit, [0, 0, 122, 100]), light(&lit, [194, 0, 126, 100])], [0.0; 2], "it reaches the next cover");
        assert!(light(&lit, [122, 98, 72, 2]) < 0.01, "it is cut off");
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
