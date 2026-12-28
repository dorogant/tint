//! The light behind the heading of a list's page: its cover once more, as wide as the page,
//! soft, under ribbed glass, and running out into the songs. What has no picture has its mesh
//! gradient there.
//!
//! What is soft has no detail in it, so it is worked out small: a cover's once, a gradient's
//! as often as it moves. What the glass then does to a pixel is one look at that and a few
//! sums. Rune drew the cover into a layer, copied that, blurred the copy in nine passes, laid
//! `rune-fx`'s glass over it and masked the layer, for every picture of the window.
//!
//! The pointer carries a lamp along behind the glass, and what that does to it is up to the version the listener
//! chose (`behind`).

use super::behind::{self, Glass, Hand, Play, Told};
use super::depth;
use super::frost::{self, Window, Work};
use super::gpu::{self, Blit, Canvas, Card, Gone};
use super::making::Making;
use super::mesh::{Flow, Meshes};
use super::pane::{decoded, encoded};
use crate::fx;
use crate::model::{ArtId, Artwork};
use crate::settings::{Behind, Heading};
use rune_gpu as g;
use std::array::from_fn;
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
    /// How wide one rib of the glass is, and a point of the smallest interface.
    pub rib: f32,
    pub unit: f32,
    pub of: Of,
}

impl Band {
    fn glass(&self) -> Glass {
        Glass { size: [self.rect[2] / self.unit, self.rect[3] / self.unit], rib: self.rib / self.unit }
    }

    /// A place in the window as one on the glass.
    fn place(&self, at: [f32; 2]) -> [f32; 2] {
        [(at[0] - self.rect[0]) / self.unit, (at[1] - self.rect[1]) / self.unit]
    }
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

/// `Band` in behind/glass.wgsl, float for float.
type Numbers = [[f32; 4]; 9];

/// What the glass makes of a colour behind it, in display values from 0 to 1: deeper, and its
/// dark lifted. `rune-fx`'s, for ribs that are frosted (`fluted` in its fill.wgsl).
pub(super) fn toned(color: [f32; 3]) -> [f32; 3] {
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

/// A picture as the bands show it.
struct Kept {
    of: Of,
    strength: f32,
    /// Soft, and as the glass shows it.
    soft: g::TextureView,
    /// A cover's width over its height. What isn't one is drawn to fit.
    shape: Option<f32>,
    /// A gradient's, and when in its flow it was drawn last.
    flows: Option<(Canvas, f32)>,
    /// The cover itself, and how many pixels it has. Only for a version that shows it.
    clear: Option<(g::TextureView, (u32, u32))>,
    /// Another number whenever what is seen of it comes from another texture.
    turn: u32,
}

impl Kept {
    /// Sees to it that the cover itself is there as well, with as many pixels as there are of it.
    fn uncover(&mut self, f: &Work<'_>, art: &Artwork, turns: &mut u32) {
        let Of::Cover(number) = self.of else { return };
        let Some((pixels, _)) = art.numbered(number) else { return };
        if self.clear.as_ref().is_some_and(|(_, size)| *size == pixels.size()) {
            return;
        }
        let view = pixels.with_rgba(|width, height, rgba| {
            let texture = gpu::written(f.device, "cover", [width, height]);
            gpu::write(f.queue, &texture, [width, height], rgba);
            texture.create_view(&Default::default())
        });
        if let Some(view) = view {
            *turns += 1;
            (self.clear, self.turn) = (Some((view, pixels.size())), *turns);
        }
    }
}

/// What is on a band's glass, for as long as that is in the window.
struct On {
    of: Of,
    play: Box<dyn Play>,
    told: Told,
    /// What the shader reads of the play, and how large it is.
    field: Option<(g::Texture, g::TextureView, [u32; 2])>,
    /// What the band is drawn with, and which `Kept::turn` that is of. None until its picture is there.
    given: Option<(u32, g::BindGroup)>,
    /// The middle of the page's cover and how far that is from its edges, in whole points on the glass. White words
    /// stand beside it.
    cover: [f32; 3],
    /// How far it has come in, 0 to 1, in the place of the version that was there.
    come: f32,
}

/// What draws one version.
struct Painter {
    quads: Blit,
    field: g::TextureFormat,
    /// It is given the cover itself as well.
    clear: bool,
}

impl Painter {
    /// `None` as well on a card that can't draw it.
    fn new(card: &Card, behind: Behind, gone: Gone<'_>) -> Option<Box<Painter>> {
        let (behind::Look { label, source, field }, clear) = (behind::look(behind), behind.uncovers());
        gpu::sound(&card.device, label, || {
            let mut quads = (!gone()).then(|| Blit::among(&card.device, label, &source, size_of::<Numbers>() as u64, 1 + u32::from(clear)))?;
            for format in card.fit.formats {
                quads.ready(&card.device, format, card.cache.as_ref());
            }
            Some(Box::new(Painter { quads, field, clear }))
        })
    }
}

enum Made {
    NotYet,
    Ready(Box<Painter>),
    /// Its shader can't be made on this card. The version that was there before stays.
    Never,
}

/// The cover of a page that opens, on its way to its place on the glass.
#[derive(Default)]
struct Flight {
    /// Seconds since the page came.
    waited: f32,
    /// Where it was last, how fast it went at the most, in its own widths a second, and whether it grew on the way.
    at: Option<[f32; 4]>,
    fastest: f32,
    grew: bool,
}

/// Seconds after which a cover isn't on its way any more.
const LATE: f32 = 1.0;
/// The share of its greatest pace at which a cover has come down. Its spring is within a sixteenth of the way then.
const DOWN: f32 = 0.14;

impl Flight {
    /// The cover is there now, `dt` seconds later: left, top, width and height. True once it has landed.
    fn goes(&mut self, at: [f32; 4], dt: f32) -> bool {
        self.waited += dt;
        let Some(was) = self.at.replace(at) else { return false };
        let middle = |[x, y, width, height]: [f32; 4]| [x + width / 2.0, y + height / 2.0];
        let ([x, y], [left, top], wide) = (middle(at), middle(was), at[2].max(1.0));
        let grows = (at[2] - was[2]).abs();
        let pace = (x - left).hypot(y - top).max(grows) / wide / dt;
        // A page that is only scrolled moves its cover as well.
        self.grew |= grows > 0.002 * wide;
        self.fastest = self.fastest.max(pace);
        self.grew && pace < DOWN * self.fastest
    }
}

/// Seconds a version takes to come in where another one was.
const COMING: f32 = 0.3;
/// How fast what is known of the pointer's pace follows it, as the exponent of a decay.
const KNOWN: f32 = 22.0;

/// The bands of a frame, and what draws them.
pub(crate) struct Bands {
    card: Card,
    /// By `Behind::ALL`. One is made with all that the window opens with, and the others as they are chosen.
    looks: [Made; Behind::ALL.len()],
    making: Option<Making<Box<Painter>>>,
    /// A shader was made since the compositor asked.
    fresh: bool,
    /// The one that is drawn: the chosen one as soon as its shader is there.
    shown: Behind,
    heading: Heading,
    /// The latest last.
    kept: Vec<Kept>,
    turns: u32,
    /// One for each band of this frame. The pointer is on the glass that is painted last.
    on: Vec<On>,
    lamp: Lamp,
    pace: [f32; 2],
    flight: Option<Flight>,
    stirred: bool,
}

impl Bands {
    pub fn new(card: &Card) -> Bands {
        Bands {
            card: card.clone(),
            looks: from_fn(|_| Made::NotYet),
            making: None,
            fresh: false,
            shown: Behind::default(),
            heading: Heading::default(),
            kept: Vec::new(),
            turns: 0,
            on: Vec::new(),
            lamp: Lamp::default(),
            pace: [0.0; 2],
            flight: None,
            stirred: false,
        }
    }

    /// Makes the shader of the version that was chosen, at once.
    pub fn ready(&mut self, behind: Behind) {
        self.looks[behind as usize] = Painter::new(&self.card, behind, &|| false).map_or(Made::Never, Made::Ready);
        self.shown = behind;
    }

    /// Has that shader made on a thread, for a page nobody has opened yet.
    pub fn soon(&mut self, behind: Behind) {
        self.making = Making::start(self.card.clone(), behind as usize, move |card, gone| Painter::new(card, behind, gone));
    }

    /// Whether a shader was made since this was last asked.
    pub fn is_fresh(&mut self) -> bool {
        std::mem::take(&mut self.fresh)
    }

    /// Goes over to the chosen version once its shader is there, which is made on a thread. True while that is
    /// waited for: nothing but a frame looks whether it is through.
    fn turn(&mut self, dt: f32) -> bool {
        if let Some(made) = self.making.take_if(|making| making.is_through(dt)) {
            let look = made.kind;
            self.looks[look] = made.take().map_or(Made::Never, Made::Ready);
            self.fresh = true;
        }
        let wanted = self.heading.behind;
        match self.looks[wanted as usize] {
            Made::Never => false,
            Made::Ready(_) => {
                if std::mem::replace(&mut self.shown, wanted) != wanted {
                    for on in &mut self.on {
                        *on = On { cover: on.cover, come: 0.0, ..On::new(on.of, wanted) };
                    }
                }
                false
            }
            Made::NotYet if self.making.is_some() => true,
            Made::NotYet => {
                self.soon(wanted);
                if self.making.is_none() {
                    // There is no thread to be had.
                    self.ready(wanted);
                    self.fresh = true;
                }
                true
            }
        }
    }

    /// Sees to it that each band has something on its glass. True if the last one is new.
    fn follow(&mut self, bands: &[Band]) -> bool {
        let mut were = std::mem::take(&mut self.on);
        let mut new = false;
        for band in bands {
            let found = were.iter().position(|on| on.of == band.of);
            new = found.is_none();
            self.on.push(found.map_or_else(|| On::new(band.of, self.shown), |found| were.remove(found)));
            let on = self.on.last_mut().expect("it was put there");
            on.play.fit(band.glass(), self.heading.knobs_of(self.shown));
        }
        new
    }

    /// Before `prepare`: `dt` seconds went by, the pointer's lamp is there now, and the page's cover there, left,
    /// top, width and height. True while something on the glass still moves.
    pub fn stir(&mut self, bands: &[Band], heading: Heading, lamp: Option<Lamp>, cover: Option<[f32; 4]>, dt: f32, still: bool) -> bool {
        self.heading = heading;
        let lamp = lamp.unwrap_or(Lamp { lit: 0.0, put: true, ..self.lamp });
        let was = std::mem::replace(&mut self.lamp, lamp);
        let waits = !bands.is_empty() && self.turn(dt);
        if self.follow(bands) {
            self.flight = heading.lands.then(Flight::default);
        }
        self.stirred = false;
        let there = bands.last().zip(cover).map(|(front, [x, y, width, height])| {
            let [x, y] = front.place([x + width / 2.0, y + height / 2.0]);
            [x, y, width / 2.0 / front.unit]
        });
        if let (Some(on), Some(there)) = (self.on.last_mut(), there) {
            on.cover = there.map(f32::round);
        }
        let Some(front) = bands.last().filter(|_| !still) else {
            for on in &mut self.on {
                on.play.calm();
                // Another version is there at once.
                on.come = 1.0;
            }
            (self.flight, self.pace) = (None, [0.0; 2]);
            return waits;
        };
        let went = if lamp.put || dt <= 0.0 { [0.0; 2] } else { [0, 1].map(|way| (lamp.at[way] - was.at[way]) / front.unit / dt) };
        let ease = 1.0 - (-KNOWN * dt).exp();
        self.pace = [0, 1].map(|way| self.pace[way] + (went[way] - self.pace[way]) * ease);
        let hand = Hand { at: front.place(lamp.at), lit: lamp.lit, pace: self.pace, cover: there };
        if let Some(on) = self.on.last_mut() {
            // The page may have been scrolled meanwhile. That alone stirs nothing.
            if went != [0.0; 2] {
                on.play.stir(front.place(was.at), &hand);
            }
            if let (Some(flight), Some(cover), Some([x, y, half])) = (&mut self.flight, cover, there)
                && dt > 0.0
                && flight.goes(cover, dt)
            {
                on.play.land([x, y], half);
                self.flight = None;
            }
        }
        self.flight.take_if(|flight| flight.waited > LATE);
        let last = self.on.len() - 1;
        for (at, on) in self.on.iter_mut().enumerate() {
            on.come = (on.come + dt / COMING).min(1.0);
            // A page that goes has no pointer on it any more, and comes to rest.
            let hand = if at == last { hand } else { Hand { lit: 0.0, ..Hand::default() } };
            self.stirred |= on.play.step(dt, &hand) || on.come < 1.0;
        }
        self.stirred || waits
    }

    /// The lamp as `stir` was told of it last.
    pub fn lamp(&self) -> Lamp {
        self.lamp
    }

    /// The soft picture of the cover that has this number, `toned`, where one of these shows it, and how much of its
    /// width and height a square has room for.
    pub fn soft(&self, number: [f32; 2]) -> Option<(&g::TextureView, [f32; 2])> {
        let kept = self.kept.iter().find(|kept| kept.of == Of::Cover(number))?;
        Some((&kept.soft, shown(kept.shape?, 1.0)))
    }

    /// As `stir` said last.
    pub fn stirred(&self) -> bool {
        self.stirred
    }

    /// Before the window is drawn: this frame's bands. `linear` is whether the window mixes colours
    /// in linear light, `phase` how long the gradients have flowed for, which `meshes` draws. True
    /// when one of the bands is a gradient's.
    #[allow(clippy::too_many_arguments)]
    pub fn prepare(&mut self, f: &mut Work<'_>, window: Window, linear: bool, bands: &[Band], phase: f32, art: &Artwork, meshes: &mut Meshes) -> bool {
        self.follow(bands);
        if bands.is_empty() {
            return false;
        }
        // The ones this frame shows go to the end, so that what is let go of is the oldest.
        for band in bands {
            match self.kept.iter().position(|kept| kept.of == band.of) {
                Some(found) => {
                    let kept = self.kept.remove(found);
                    self.kept.push(kept);
                }
                None => {
                    let made = self.make(f, band, art);
                    self.kept.extend(made);
                }
            }
        }
        let spare = self.kept.len().saturating_sub(KEPT.max(bands.len()));
        self.kept.drain(..spare);
        let Made::Ready(painter) = &mut self.looks[self.shown as usize] else { return false };
        painter.quads.set_window(window.size.map(|side| side as f32));
        let mut flows = false;
        let (lamp, light) = (self.lamp, self.heading.light);
        for (at, (band, on)) in bands.iter().zip(&mut self.on).enumerate() {
            let Some(kept) = self.kept.iter_mut().find(|kept| kept.of == band.of) else {
                on.given = None;
                continue;
            };
            let [_, _, width, height] = band.rect;
            if let (Of::Mesh(colors, seed), Some((canvas, drawn))) = (band.of, &mut kept.flows) {
                flows = true;
                let size = small(band.rect, window.scale);
                if canvas.size != size {
                    (*canvas, *drawn) = (Canvas::new(f.device, "band", size, frost::LIGHT), f32::NAN);
                    self.turns += 1;
                    (kept.soft, kept.turn) = (canvas.view.clone(), self.turns);
                }
                if *drawn != phase {
                    *drawn = phase;
                    meshes.fill(f, canvas, size.map(|side| side as f32), Flow { colors: colors.map(glazed), seed, phase });
                }
            }
            if painter.clear {
                kept.uncover(f, art, &mut self.turns);
            }
            on.tell(f, painter, kept);
            let [across, down] = kept.shape.map_or([1.0; 2], |shape| shown(shape, width / height.max(1.0)));
            let numbers: Numbers = [
                band.rect,
                [window.size[0] as f32, window.size[1] as f32, band.unit, band.cut],
                band.clip,
                [across, down, kept.strength, if linear { 1.0 } else { 0.0 }],
                [band.rib, 0.6 * band.rib, 1.0 / 255.0, FULL],
                [lamp.at[0], lamp.at[1], lamp.lit * light, light],
                [on.told.rows.start as f32, on.told.rows.len() as f32, on.come, f32::from(u8::from(kept.flows.is_some()))],
                [on.cover[0], on.cover[1], on.cover[2], 0.0],
                on.told.own,
            ];
            f.queue.write_buffer(painter.quads.slot(f.device, at), 0, bytemuck::cast_slice(&numbers));
        }
        flows
    }

    fn make(&mut self, f: &mut Work<'_>, band: &Band, art: &Artwork) -> Option<Kept> {
        let kept = match band.of {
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
                let (width, height) = pixels.size();
                let shape = Some(width as f32 / height.max(1) as f32);
                Kept { of: band.of, strength: strength(light), soft: texture.create_view(&Default::default()), shape, flows: None, clear: None, turn: self.turns + 1 }
            }
            Of::Mesh(colors, _) => {
                let light = colors.map(|color| fx::luma(fx::channels(color))).into_iter().fold(0.0, f32::max);
                let canvas = Canvas::new(f.device, "band", [1, 1], frost::LIGHT);
                Kept { of: band.of, strength: strength(light), soft: canvas.view.clone(), shape: None, flows: Some((canvas, f32::NAN)), clear: None, turn: self.turns + 1 }
            }
        };
        self.turns += 1;
        Some(kept)
    }

    /// Draws a band into a pass whose target has `format` and starts at `origin` in the window.
    pub fn draw(&self, pass: &mut g::RenderPass<'_>, format: g::TextureFormat, origin: [f32; 2], number: usize) {
        if let Made::Ready(painter) = &self.looks[self.shown as usize]
            && let Some((_, given)) = self.on.get(number).and_then(|on| on.given.as_ref())
        {
            painter.quads.draw(pass, format, origin, number, given);
        }
    }
}

impl On {
    fn new(of: Of, behind: Behind) -> On {
        On { of, play: behind::play(behind), told: Told::default(), field: None, given: None, cover: [0.0; 3], come: 1.0 }
    }

    /// Hands over to the graphics card what this band is drawn with, where that is another than it was.
    fn tell(&mut self, f: &Work<'_>, painter: &Painter, kept: &Kept) {
        self.told.rows = 0..0;
        self.told.cells.clear();
        self.play.tell(&mut self.told);
        let size = self.play.field();
        if self.field.as_ref().is_none_or(|(.., was)| *was != size) {
            let texture = gpu::written_as(f.device, "behind", size, painter.field);
            let view = texture.create_view(&Default::default());
            (self.field, self.given) = (Some((texture, view, size)), None);
        }
        let Some((texture, view, _)) = &self.field else { return };
        if !self.told.rows.is_empty() {
            gpu::write_from(f.queue, texture, self.told.rows.start as u32, [size[0], self.told.rows.len() as u32], &self.told.cells);
        }
        if self.given.as_ref().is_none_or(|(turn, _)| *turn != kept.turn) {
            // A gradient is as soft as it is.
            let clear = kept.clear.as_ref().map_or(&kept.soft, |(clear, _)| clear).clone();
            let more = [view.clone(), clear];
            self.given = Some((kept.turn, painter.quads.pictures(f.device, &kept.soft, &more[..1 + usize::from(painter.clear)])));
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
        meshes: Meshes,
        art: Artwork,
    }

    impl Rig {
        fn new() -> Option<Rig> {
            let card = Gpu::test_headless()?;
            let off = Offscreen::new(&card.device, SIZE[0], SIZE[1]);
            let mut lights = Bands::new(&Card::testing(&card));
            lights.ready(Behind::Wave);
            let meshes = Meshes::made(&card);
            Some(Rig { card, off, lights, meshes, art: Artwork::default() })
        }

        /// The window with these bands in it, and whether one of them flows.
        fn draw(&mut self, bands: &[Band], phase: f32) -> (Vec<u8>, bool) {
            let mut encoder = self.card.device.create_command_encoder(&Default::default());
            let mut work = Work { device: &self.card.device, queue: &self.card.queue, encoder: &mut encoder, cache: None };
            let window = Window { size: SIZE, scale: 1.0 };
            self.meshes.prepare(&mut work, window, false, &[]);
            let flows = self.lights.prepare(&mut work, window, false, bands, phase, &self.art, &mut self.meshes);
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

        fn stir(&mut self, bands: &[Band], lamp: Option<Lamp>, still: bool) -> bool {
            self.lights.stir(bands, Heading::default(), lamp, None, FRAME, still)
        }

        /// From now on it draws this version.
        fn choose(&mut self, behind: Behind) {
            self.lights.ready(behind);
            assert!(matches!(self.lights.looks[behind as usize], Made::Ready(_)), "{behind:?} can't be drawn");
            (self.lights.heading.behind, self.lights.on, self.lights.lamp) = (behind, Vec::new(), Lamp::default());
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
        Band { rect: BAND, clip: [0.0, 0.0, 400.0, 240.0], cut: 0.0, rib: 9.0, unit: 1.0, of }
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
        assert!(rig.lights.on.is_empty());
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
        assert!(!rig.stir(&[band], lamp([90.0, 100.0], true), false), "a lamp that is put there stirs the glass");
        let lit = rig.draw(&[band], 0.0).0;
        let more = |part| mean(&lit, part)[2] - mean(&dark, part)[2];
        assert!(more([74, 84, 32, 32]) > 15.0, "{} brighter at the lamp", more([74, 84, 32, 32]));
        assert_eq!(mean(&lit, [320, 34, 56, 160]), mean(&dark, [320, 34, 56, 160]), "sixty ribs away");
        // No lamp is told while its element isn't in the window.
        rig.stir(&[band], None, false);
        assert!(rig.draw(&[band], 0.0).0 == dark, "it is still lit with no lamp");
    }

    #[test]
    fn a_lamp_that_moves_leaves_a_wake_and_the_picture_is_as_it_was_once_that_has_gone() {
        let Some(mut rig) = Rig::new() else { return };
        let glass = [band(rig.cover("dark", |_, _| [60, 40, 90]))];
        rig.stir(&glass, lamp([240.0, 120.0], true), false);
        let calm = rig.draw(&glass, 0.0).0;
        rig.stir(&glass, lamp([120.0, 120.0], true), false);
        assert!(rig.stir(&glass, lamp([240.0, 120.0], false), false), "nothing is stirred up");
        // It is on the way the lamp came, which the lamp itself doesn't light any more.
        let way = [110, 100, 40, 40];
        let mut most = 0.0f32;
        let mut pictures = 1;
        while rig.stir(&glass, lamp([240.0, 120.0], false), false) {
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
        let near = || lamp([120.0, 120.0], false);
        assert!(!rig.stir(&[one], lamp([120.0, 120.0], true), false));
        assert!(!rig.stir(&[one], near(), false), "it stands still");
        assert!(!rig.stir(&[scrolled], near(), false), "the page went by under it");
        assert!(!rig.stir(&[one], lamp([300.0, 60.0], true), false), "it was put elsewhere");
        for (calms, still, why) in [(&[other][..], false, "another page came"), (&[], false, "the page went"), (&[one], true, "motion is off")] {
            rig.stir(&[one], lamp([300.0, 60.0], true), false);
            assert!(rig.stir(&[one], near(), false) && rig.lights.stirred());
            assert!(!rig.stir(calms, near(), still) && !rig.lights.stirred(), "{why}, and it goes on");
            assert!(!rig.stir(&[one], near(), false), "{why}, and it was there again afterwards");
        }
    }

    #[test]
    fn each_version_is_the_same_glass_until_a_hand_comes_and_shows_where_that_has_been() {
        let Some(mut rig) = Rig::new() else { return };
        let covers = [rig.cover("squares", |x, y| if (x / 8 + y / 8) % 2 == 0 { [150, 60, 40] } else { [30, 60, 120] }), Of::Mesh([0x103060, 0x2060c0, 0x4080ff, 0x102040], 3)];
        for of in covers {
            let glass = [band(of)];
            rig.choose(Behind::Wave);
            let plain = rig.draw(&glass, 0.0).0;
            for behind in Behind::ALL.iter().copied() {
                rig.choose(behind);
                let mut heading = Heading::default();
                heading.behind = behind;
                // The record looks out from under it, to where the hand goes.
                let cover = (behind == Behind::Record).then_some([40.0, 60.0, 100.0, 100.0]);
                let stir = |rig: &mut Rig, x: f32, put| rig.lights.stir(&glass, heading, Some(Lamp { at: [x, 120.0], lit: 1.0, put }), cover, FRAME, false);
                let calm = rig.draw(&glass, 0.0).0;
                // Another shader may round otherwise.
                let most = calm.iter().zip(&plain).map(|(calm, plain)| calm.abs_diff(*plain)).max().unwrap_or(0);
                if behind == Behind::Blocks {
                    // Those are no ribs, and are seen before anybody comes. They let through as much light.
                    let [was, is] = [&plain, &calm].map(|pixels| mean(pixels, BAND.map(|side| side as usize)));
                    println!("{behind:?} at rest: {is:.1?} for {was:.1?}");
                    assert!(most > 1 && is.iter().zip(was).all(|(is, was)| (is - was).abs() < 0.15 * was + 1.0), "{is:?} for {was:?}");
                } else {
                    assert!(most <= 1, "{behind:?} is another glass, by {most} of 255");
                }
                stir(&mut rig, 120.0, true);
                (1..=20).for_each(|step| _ = stir(&mut rig, 120.0 + step as f32 * 4.0, false));
                let stirred = rig.draw(&glass, 0.0).0;
                let other = |[x, y, width, height]: [usize; 4]| {
                    let row = |y: usize| (y * SIZE[0] as usize + x) * 4..(y * SIZE[0] as usize + x + width) * 4;
                    let sum: u32 = (y..y + height).flat_map(row).map(|at| u32::from(stirred[at].abs_diff(calm[at]))).sum();
                    sum as f32 / (width * height * 3) as f32
                };
                let ([near, far], [left, right]) = ([other([110, 80, 110, 70]), other([366, 40, 14, 150])], [other([0, 0, 20, 240]), other([380, 0, 20, 240])]);
                println!("{behind:?}: {near:.1} of 255 another where the hand was, {far:.2} at the far end");
                assert!(near > 2.0 && far < 0.5 * near, "{behind:?}: {near} of 255 another where the hand was, {far} at the far end");
                assert_eq!([left, right], [0.0; 2], "{behind:?} shows past the glass");
            }
        }
    }

    /// Nothing comes in where nothing may move.
    #[test]
    fn a_version_chosen_with_motion_off_is_there_at_once() {
        let Some(mut rig) = Rig::new() else { return };
        let glass = [band(Of::Mesh([0x103060, 0x2060c0, 0x4080ff, 0x102040], 3))];
        rig.lights.ready(Behind::Blocks);
        let mut shown = |behind| {
            let mut heading = Heading::default();
            heading.behind = behind;
            rig.lights.stir(&glass, heading, None, None, FRAME, true);
            let first = rig.draw(&glass, 0.0).0;
            (0..60).for_each(|_| _ = rig.lights.stir(&glass, heading, None, None, FRAME, true));
            assert!(rig.draw(&glass, 0.0).0 == first, "{behind:?} is still coming in");
            first
        };
        assert!(shown(Behind::Wave) != shown(Behind::Blocks), "the version before is still there");
    }

    /// A page is seen going as the next one comes.
    #[test]
    fn a_wake_is_on_the_page_in_front() {
        let Some(mut rig) = Rig::new() else { return };
        let (back, front) = (rig.cover("back", |_, _| [60; 3]), rig.cover("front", |_, _| [60; 3]));
        let bands = [Band { rect: [20.0, 10.0, 360.0, 100.0], ..band(back) }, Band { rect: [20.0, 120.0, 360.0, 100.0], ..band(front) }];
        let dark = |at| Some(Lamp { at, lit: 0.0, put: false });
        rig.stir(&bands, dark([60.0, 150.0]), false);
        while rig.stir(&bands, dark([60.0, 150.0]), false) {}
        let calm = rig.draw(&bands, 0.0).0;
        rig.stir(&bands, dark([300.0, 150.0]), false);
        (0..4).for_each(|_| _ = rig.stir(&bands, dark([300.0, 150.0]), false));
        let stirred = rig.draw(&bands, 0.0).0;
        let row = |pictures: &[u8], y: usize| pictures[y * SIZE[0] as usize * 4..][..SIZE[0] as usize * 4].to_vec();
        assert!((10..110).all(|y| row(&stirred, y) == row(&calm, y)), "it shows on the page behind");
        assert!((130..170).any(|y| row(&stirred, y) != row(&calm, y)), "it shows nowhere");
    }
}
