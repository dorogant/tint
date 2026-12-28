//! The live backgrounds: what moves behind the window's glass while a song plays.
//!
//! A view asks for one with `fx::backdrop(kind)`, a slot like every other
//! material's, so a background is laid out, clipped and faded by Rune, in the
//! window as in a corner of it. The stage here, which the compositor in
//! `fx` owns, draws each kind that has a slot once a frame into a picture of its
//! own (never larger than the kind's pixel budget, never more often than its
//! frame rate) and lays that picture into every slot that asked for it.
//!
//! The rules are the Mac's. A background moves only while a song plays in a
//! window somebody can see with motion allowed. Paused, it glides to rest and
//! its clock stops; with motion off it is one still picture. Nothing it does
//! reaches a view build: what the analyzer hears goes from `Hearing` straight
//! to the stage.

pub(crate) mod band;
pub(crate) mod bars;
mod behind;
mod car;
mod chladni;
pub(crate) mod clear;
pub(crate) mod coin;
pub(crate) mod crystal;
mod depth;
pub(crate) mod flip;
pub(crate) mod frost;
pub(crate) mod gloss;
pub(crate) mod gpu;
pub(crate) mod halo;
pub(crate) mod making;
mod mercury;
pub(crate) mod mesh;
mod murmur;
mod outside;
pub(crate) mod pane;
pub(crate) mod pill;
pub(crate) mod playhead;
mod ported;
mod prism;
mod rough;
pub(crate) mod shed;
pub(crate) mod tiles;
mod train;

use crate::app::Tint;
use crate::looks::sound::{Features, Listener};
use crate::settings::Background;
use gpu::{Blit, Canvas, Place};
use making::{Make, Making, Painter};
use rune::compose::{DeviceKey, Frame};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tint_song::BackgroundKind;

/// One analysis frame and the music's layers in it, as the analyzer gives them.
pub use tint_song::{MusicLayers, MusicalTheme, Partials, Section, SpectrumFrame};

/// The window's own dark, under whatever it has behind its glass.
pub(crate) const GROUND: u32 = 0x090b0f;

/// Seconds after which a clock that a picture is drawn from starts over, once nobody can see it do so.
pub(crate) const HOUR: f64 = 3600.0;

/// What the window has behind its glass. `Settings::background` holds the one chosen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Backdrop {
    /// The slow mesh of the cover's colours the port began with. Not a live
    /// background: it hears nothing, and costs the least.
    Gradient,
    #[default]
    Mercury,
    Fluid,
    Beams,
    /// The side window of a car. It took the place of the Mac's Rain, and whoever had chosen that has this now.
    #[serde(alias = "rain")]
    Car,
    /// It took the place of the Mac's Highway, in the same way.
    #[serde(alias = "highway")]
    Train,
    Chladni,
    Prism,
}

impl Backdrop {
    /// In the order the picker lists them.
    pub const ALL: [Backdrop; 8] = [
        Backdrop::Mercury,
        Backdrop::Prism,
        Backdrop::Fluid,
        Backdrop::Beams,
        Backdrop::Car,
        Backdrop::Train,
        Backdrop::Chladni,
        Backdrop::Gradient,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Backdrop::Gradient => "Gradient",
            Backdrop::Mercury => "Mercury",
            Backdrop::Fluid => "Fluid",
            Backdrop::Beams => "Beams",
            Backdrop::Car => "Side window",
            Backdrop::Train => "Train",
            Backdrop::Chladni => "Chladni",
            Backdrop::Prism => "Prism",
        }
    }

    /// What it looks like, in a few words, for those the picker is read out to.
    pub fn about(self) -> &'static str {
        match self {
            Backdrop::Gradient => "Soft colours of the cover",
            Backdrop::Mercury => "A slow swell of liquid metal",
            Backdrop::Fluid => "Ink swirling in water",
            Backdrop::Beams => "Stage lights in haze",
            Backdrop::Car => "A rainy street from a car window",
            Backdrop::Train => "The land from a train window",
            Backdrop::Chladni => "Sand dancing on a plate",
            Backdrop::Prism => "A lamp behind glass slats",
        }
    }

    /// True for a background that moves with the song and is worth a clear view.
    pub fn is_live(self) -> bool {
        self.live().is_some()
    }

    /// Which of the stage's pictures this is, for the kinds the stage draws.
    pub(crate) fn live(self) -> Option<usize> {
        match self {
            Backdrop::Gradient => None,
            Backdrop::Mercury => Some(MERCURY),
            Backdrop::Fluid => Some(1),
            Backdrop::Beams => Some(2),
            Backdrop::Car => Some(3),
            Backdrop::Train => Some(4),
            Backdrop::Chladni => Some(5),
            Backdrop::Prism => Some(6),
        }
    }

    pub(crate) fn of(number: f32) -> Backdrop {
        Backdrop::ALL.into_iter().find(|kind| kind.number() == number).unwrap_or(Backdrop::Gradient)
    }

    pub(crate) fn number(self) -> f32 {
        self.live().map_or(0.0, |at| at as f32 + 1.0)
    }
}

/// The pictures the stage keeps, by `Backdrop::live`: Mercury, then the others in the order of `PORTED`.
const LIVE: usize = 7;
const MERCURY: usize = 0;
const PORTED: [BackgroundKind; LIVE - 1] = [
    BackgroundKind::Fluid,
    BackgroundKind::Beams,
    BackgroundKind::Car,
    BackgroundKind::Train,
    BackgroundKind::Chladni,
    BackgroundKind::Prism,
];

/// Frames a second at the most. The Mac's kinds keep the Mac's rates. Mercury's lights end in
/// edges that travel, so it draws at every refresh up to 60, as Beams does.
fn frame_rate(kind: usize) -> f32 {
    if kind == MERCURY { 60.0 } else { PORTED[kind - 1].frame_rate() }
}

/// Pixels a frame at the most: the Mac's budgets, and Beams' for Mercury.
fn pixel_budget(kind: usize) -> f64 {
    if kind == MERCURY { 1_600_000.0 } else { PORTED[kind - 1].pixel_budget() }
}

/// Seconds panes have lain over a window before what is behind them is drawn with fewer
/// pixels. A page that comes in shows its background on the way, through panes that are
/// still clear.
const LANDED: f32 = 0.6;

/// Seconds after which a large painter whose kind is out of sight goes as a whole, shaders and all. Whoever looks
/// through the picker comes back to it sooner than that.
const FORGOTTEN: f32 = 25.0;

/// The pixels a kind's picture gets at the most, and how often in a second it is drawn.
///
/// Behind frosted panes only a strip round them is seen as it is, and the least there is,
/// half a pixel a point, can't be told from all of them there: a picture of Home over Beams
/// went from 2.0 to 1.1 ms of an M3's graphics chip, over Mercury from 1.5 to 1.1. Slow
/// graphics get a third of them even where all of it is seen, for smoke, light and metal are
/// soft at any size. Sand is not, and keeps more.
///
/// Through `clear` glass on such a pane it is seen as it is again, and larger: stripes, drops,
/// lamps and sand are blurred there at half a pixel a point, and get more, for 0.1 to 0.3 ms.
/// The soft ones look the same with it, and slow graphics have none to spare.
fn allowance(kind: usize, covered: bool, clear: bool, slow: bool) -> (f64, f32) {
    let (budget, rate) = (pixel_budget(kind), frame_rate(kind));
    let ported = (kind != MERCURY).then(|| PORTED[kind - 1]);
    let is_sand = ported == Some(BackgroundKind::Chladni);
    let is_soft = matches!(ported, None | Some(BackgroundKind::Fluid | BackgroundKind::Beams));
    let kept = match (covered, slow) {
        (false, false) => return (budget, rate),
        (false, true) => if is_sand { 0.75 } else { 0.35 },
        (true, false) if clear && !is_soft => 0.6,
        (true, _) => if is_sand { 0.35 } else { 0.0 },
    };
    (budget * kept, rate.min(30.0))
}

/// Whether a picture made `rate` times a second is made with this frame, `waited` seconds after
/// the last and `step` after the frame before: at the refresh nearest to when it is due. Those
/// that waited for the next one had 48 a second in place of 60 on a display of 144, and 37 on one
/// of 75. A little sooner than half-way: on displays of 90 and 165 two refreshes are as near, and
/// it would take now the one and now the other. No sooner than that, or it does so on those of 48 and 96.
///
/// Where it is known how long a `refresh` takes, they are counted. The window is drawn up to a
/// millisecond and a half late there, now more and now less: going by the time that passed, one in
/// thirteen of Fluid's pictures was gone after two refreshes on a display of 100, the others after four.
fn is_due(waited: f32, step: f32, rate: f32, refresh: Option<f32>) -> bool {
    let seen = |time: f32| refresh.map_or(time, |every| (time / every).round() * every);
    seen(waited) + 0.55 * seen(step) >= 1.0 / rate
}

/// The pixels to draw for a slot of `points` on a display of `scale`
/// (`BackgroundRenderer.drawableSize` on the Mac).
fn drawable_size(points: [f32; 2], scale: f32, budget: f64) -> [u32; 2] {
    let area = f64::from(points[0] * points[1]).max(1.0);
    let s = f64::from(scale.max(1.0)).min((budget / area).sqrt().max(0.5));
    [points[0], points[1]].map(|side| (f64::from(side) * s).round().max(1.0) as u32)
}

/// What the backgrounds hear: the analyzer's frames, on their way to the stage.
/// A host whose playback can be analysed hands a clone to that thread and calls
/// `hear` thirty times a second while a song plays; nothing else is needed. A
/// host that hears nothing (a song playing on a phone or a speaker) never calls
/// it, and the backgrounds breathe in a time of their own (`murmur`).
#[derive(Clone, Default)]
pub struct Hearing(Arc<Mutex<Heard>>);

#[derive(Default)]
struct Heard {
    /// What the stage hasn't taken yet.
    waiting: VecDeque<SpectrumFrame>,
    /// The sound was cut on a frame that never got as far as `waiting`; the next one says so.
    cut: bool,
    /// The other one that hears it: the look that picks itself, while it goes by the sound.
    /// It listens here, on the analyzer's thread, for a window can rest for longer than it waits.
    listener: Option<Listener>,
    found: Option<Features>,
    wake: Option<rune::Waker>,
}

impl Hearing {
    /// More than this many unread frames (a window that is hidden draws none)
    /// and the oldest goes, leaving its hits with the next.
    const KEPT: usize = 6;

    pub fn hear(&self, mut frame: SpectrumFrame) {
        let mut heard = self.heard();
        // One that isn't a number would stay in all that is added up from it, and leave the window
        // black until Tint is opened again. If they go on, it is as if nothing were heard.
        if !is_all_numbers(&frame) {
            heard.cut |= frame.cut;
            return;
        }
        frame.cut |= std::mem::take(&mut heard.cut);
        let found = heard.listener.as_mut().and_then(|listener| listener.hear(&frame));
        let waiting = &mut heard.waiting;
        if frame.cut {
            // What nobody has read yet was before the cut (`BackgroundFeed.clear` on the Mac).
            waiting.clear();
        }
        waiting.push_back(frame);
        if waiting.len() > Self::KEPT
            && let Some(lost) = waiting.pop_front()
            && let Some(next) = waiting.front_mut()
        {
            *next = next.folding(&lost);
        }
        if found.is_some() {
            heard.found = found;
            let wake = heard.wake.clone();
            drop(heard);
            if let Some(wake) = wake {
                wake();
            }
        }
    }

    fn heard(&self) -> MutexGuard<'_, Heard> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Everything heard since the last call, oldest first. The compositor's, once a frame.
    pub(crate) fn take(&self) -> Vec<SpectrumFrame> {
        self.heard().waiting.drain(..).collect()
    }

    pub(crate) fn set_waker(&self, wake: rune::Waker) {
        self.heard().wake = Some(wake);
    }

    /// Has the sound listened to from now on for what kind of song it is, or no longer.
    pub(crate) fn listen(&self, on: bool) {
        let mut heard = self.heard();
        (heard.listener, heard.found) = (on.then(Listener::default), None);
    }

    /// What the latest ten seconds of it were like, once.
    pub(crate) fn found(&self) -> Option<Features> {
        self.heard().found.take()
    }

    /// True once whoever listens has heard anything but silence.
    pub(crate) fn hears(&self) -> bool {
        self.heard().listener.as_ref().is_some_and(Listener::hears)
    }
}

/// The analyzer takes a sample that is no number for silence. One so large that its square is
/// endless gets through, and every loudness after it is none.
fn is_all_numbers(frame: &SpectrumFrame) -> bool {
    let SpectrumFrame { bands, levels, rms, layers, partials: p, cut: _ } = frame;
    // Taken apart to the last field, so that one added later can't be forgotten here.
    let MusicLayers {
        bass, low_mid, mid, high, lead, contour, harmony, theme: _, edge, width, activity,
        kick, snare, hat, beats, tempo, confidence,
    } = layers;
    let single = [
        rms, bass, low_mid, mid, high, lead, contour, harmony, edge, width, activity,
        kick, snare, hat, beats, tempo, confidence, &p.rest,
    ];
    let many = [&bands[..], levels, &p.frequency, &p.amplitude];
    many.into_iter().flatten().chain(single).all(|number| number.is_finite())
}

/// One slot that asked for a background, as painted this frame.
pub(crate) struct Slot {
    /// Its place in the frame's paint order, which is how the draw finds it again.
    pub index: u32,
    pub kind: Backdrop,
    /// Left, top, width, height in the window's pixels, and the corner radius.
    pub rect: [f32; 4],
    pub radius: f32,
    /// How much of it is there. A slot that comes or goes fades as it is laid: Rune would give each a layer as large as
    /// itself for it, and two of the window's size are 57 MB at 3420x2146.
    pub share: f32,
}

impl Slot {
    /// It is what the window has behind its glass, and not a smaller picture somewhere on it.
    fn fills(&self, window: [f32; 2]) -> bool {
        self.rect[2] >= window[0] - 1.0 && self.rect[3] >= window[1] - 1.0
    }

    fn area(&self) -> f32 {
        self.rect[2] * self.rect[3]
    }
}

/// The playing cover as drawn in the window: where a kick lands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Cover {
    /// Its centre from the window's top left, as shares of the window's width and height.
    pub at: [f32; 2],
    /// Its radius as a share of the window's height; 0 for one that isn't round.
    pub radius: f32,
    /// It is Now Playing's, and not the small one in the bar.
    pub large: bool,
}

/// The dent a round cover makes in the pool. It sinks in and comes up over a moment: the
/// page the cover lies on goes from one frame to the next, and its dent was seen to go with it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Dent {
    /// The centre and the radius as shares of the window's width, height and height, and how
    /// deep it is, 0 to 1. It fades where the cover last lay.
    place: [f32; 4],
}

impl Dent {
    /// The share of a second in which two thirds of the way is gone.
    const LAG: f32 = 0.12;

    /// Moves it on by a frame. True while it is still on its way.
    fn follow(&mut self, cover: Option<Cover>, still: bool, dt: f32) -> bool {
        let depth = self.place[3];
        let wanted = match cover {
            Some(Cover { at: [x, y], radius, .. }) if radius > 0.0 => {
                self.place = [x, y, radius, depth];
                1.0
            }
            _ => 0.0,
        };
        let left = (depth - wanted) * (-dt / Self::LAG).exp();
        self.place[3] = if still || left.abs() < 0.01 { wanted } else { wanted + left };
        self.place[3] != wanted
    }
}

/// How much the window's background is darkened for the page on it, 0 to 1. A page asks for it
/// at once, and comes and goes in a moment.
#[derive(Debug, Default)]
pub(crate) struct Dusk(Option<f32>);

impl Dusk {
    /// The share of a second in which two thirds of the way is gone.
    const LAG: f32 = 0.09;

    /// Moves it on by a frame toward what is `wanted`, which is nothing where the window has no live
    /// background. How dark it is now, and whether it is still on its way.
    pub fn follow(&mut self, wanted: Option<f32>, still: bool, dt: f32) -> (f32, bool) {
        let to = wanted.unwrap_or(0.0);
        let left = self.0.map_or(0.0, |dark| (dark - to) * (-dt / Self::LAG).exp());
        let left = if still || wanted.is_none() || left.abs() < 0.002 { 0.0 } else { left };
        self.0 = wanted.map(|to| to + left);
        (to + left, left != 0.0)
    }
}

/// What the stage needs from outside itself, once a frame.
pub(crate) struct Feed {
    pub dt: f32,
    /// Seconds from one refresh of the display to the next, where a woken window is drawn at once (`Pace`).
    pub refresh: Option<f32>,
    /// Whether this picture is one that `Pace` asked for, where the window goes by that.
    pub asked: Option<bool>,
    /// A song is playing in a window somebody can see, with motion allowed.
    pub alive: bool,
    /// Motion is off: one still picture.
    pub still: bool,
    /// The cover's colours, 0 to 1 as the cover's pixels are: where they are
    /// heading, and as the window shows them now on the way there.
    pub wanted: [[f32; 3]; 4],
    pub colors: [[f32; 3]; 4],
    /// The cover has no colour of its own.
    pub neutral: bool,
    /// How the listener has tuned it.
    pub background: Background,
    pub cover: Option<Cover>,
    /// Which song is playing: `Player::generation`.
    pub song: u64,
    /// Pixels to the point, and the window's size in pixels.
    pub scale: f32,
    pub window: [f32; 2],
    /// Frosted panes lie over nearly all of the window.
    pub covered: bool,
    /// On one of them lies clear glass, and shows what is behind them all.
    pub clear: bool,
    /// What the window's own is darkened with, as the display takes it, and how much of that.
    pub dusk: [f32; 4],
    /// The graphics here are slow ones (`is_slow` in `fx`).
    pub slow: bool,
    /// The window's gradient as it was last drawn, while that gives way to a live kind, and how much of it has gone, 0 to 1.
    pub gradient: Option<(Canvas, f32)>,
}

/// What a picture at rest was drawn from. It is drawn again only when this changes.
#[derive(Clone, PartialEq)]
struct Drawn {
    size: [u32; 2],
    colors: [[f32; 3]; 4],
    background: Background,
    dent: Dent,
    lamp: [f32; 3],
    still: bool,
    veil: f32,
}

/// Whether a kind can be drawn on this device.
enum Made {
    NotYet,
    Ready(Painter),
    /// Its shaders don't compile here. It isn't waited for, and the window keeps what it had.
    Never,
}

/// A kind that was waited for, coming in over what the window had meanwhile: another kind, or its own dark.
#[derive(Clone, Copy)]
struct Fade {
    over: Option<usize>,
    /// Seconds of it left.
    left: f32,
}

impl Fade {
    const LONG: f32 = 0.4;

    /// How much of what was there still covers the new one, 0 to 1.
    fn veil(self) -> f32 {
        let left = (self.left / Fade::LONG).clamp(0.0, 1.0);
        left * left * (3.0 - 2.0 * left)
    }
}

/// What a kind is drawn into, as a slot samples it, and as rough glass does once it is seen through some.
type Picture = (Canvas, rune_gpu::BindGroup, Option<rune_gpu::BindGroup>);

/// How a slot's picture is laid into the window.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Way {
    /// Cut to the slot's corners, and over what is under it.
    Cut,
    /// Over all of the window, which is less work: this share of it, of one that comes or goes.
    Whole(f32),
    /// The same through the rough glass of this kind.
    Rough(usize, f32),
}

pub(crate) struct Gpu {
    key: DeviceKey,
    blit: Blit,
    /// What there is where there is no picture yet: the gradient the window had until now, or a pixel of its own dark.
    ground: Picture,
    painters: [Made; LIVE],
    pictures: [Option<Picture>; LIVE],
}

impl Gpu {
    fn new(device: &rune_gpu::Device, encoder: &mut rune_gpu::CommandEncoder, key: DeviceKey, blit: Blit, gradient: Option<Canvas>) -> Gpu {
        let ground = gradient.unwrap_or_else(|| Canvas { size: [1, 1], view: gpu::pixel(device, encoder, "ground", gpu::shown(GROUND)) });
        let given = blit.picture(device, &ground.view);
        Gpu { key, blit, ground: (ground, given, None), painters: [const { Made::NotYet }; LIVE], pictures: Default::default() }
    }

    /// One that has the shaders of the kind behind the window, for `Stage::take`.
    pub(crate) fn ready(card: &gpu::Card, kind: usize) -> Gpu {
        let (device, cache) = (&card.device, card.cache.as_ref());
        let mut made = card.handing(|encoder| Gpu::new(device, encoder, card.fit.device, Blit::new(device), None));
        // Beside each other: Mercury's five waited 0.8 to 1 s at a first start on Windows for the one that lays its picture.
        let painter = std::thread::scope(|threads| {
            let painter = threads.spawn(|| making::painter(card, kind, &|| false));
            made.blit.whole_ready(device, card.fit.formats[0], cache);
            painter.join().ok().flatten()
        });
        made.painters[kind] = painter.map_or(Made::Never, Made::Ready);
        made
    }

    fn can_draw(&self, kind: usize) -> bool {
        matches!(self.painters[kind], Made::Ready(_))
    }

    /// The rough glass in front of a kind's picture, where it has any.
    fn sheet(&self, kind: usize) -> Option<&rough::Sheet> {
        if let Made::Ready(Painter::Ported(painter)) = &self.painters[kind] { painter.sheet() } else { None }
    }

    fn sheet_mut(&mut self, kind: usize) -> Option<&mut rough::Sheet> {
        if let Made::Ready(Painter::Ported(painter)) = &mut self.painters[kind] { painter.sheet_mut() } else { None }
    }

    /// The rough glass of one kind, for the picture of another or its own to be seen through.
    fn sheet_over(&mut self, device: &rune_gpu::Device, of: usize, shown: usize) -> Option<&mut rough::Sheet> {
        let Made::Ready(Painter::Ported(painter)) = &mut self.painters[of] else { return None };
        let (sheet, (canvas, _, behind)) = (painter.sheet_mut()?, self.pictures[shown].as_mut()?);
        behind.get_or_insert_with(|| sheet.behind(device, &canvas.view));
        Some(sheet)
    }

    /// The picture of a kind, or what there is without one, as a slot samples it, and its size.
    fn shown(&self, kind: Option<usize>) -> (&rune_gpu::BindGroup, [u32; 2]) {
        let (canvas, given, _) = kind.and_then(|kind| self.pictures[kind].as_ref()).unwrap_or(&self.ground);
        (given, canvas.size)
    }

    /// Lays what the window had before over a new kind's picture, so that whatever shows
    /// it (the window, the glass on it) sees the one come out of the other.
    fn veil(&mut self, f: &mut Frame<'_, Tint>, number: usize, kind: usize, over: Option<usize>, strength: f32) {
        let Some((canvas, ..)) = &self.pictures[kind] else { return };
        let (view, size) = (canvas.view.clone(), canvas.size.map(|side| side as f32));
        self.blit.ready(f.device, gpu::PICTURE, f.pipeline_cache().as_ref());
        let (_, covering) = self.shown(over);
        let rect = [0.0, 0.0, size[0], size[1]];
        let place = Place { rect, window: size, radius: 0.0, strength, grain: 0.0, dusk: [0.0; 4] };
        let buffer = self.blit.slot(f.device, number).clone();
        f.write_buffer(&buffer, 0, bytemuck::cast_slice(&place.floats(covering, false)));
        let mut pass = gpu::onto(f.encoder, &view);
        self.blit.draw(&mut pass, gpu::PICTURE, [0.0; 2], number, self.shown(over).0);
    }
}

/// The backgrounds' motion and their pictures. One per window, inside its compositor.
pub(crate) struct Stage {
    gpu: Option<Gpu>,
    /// What they follow while nobody here hears the song.
    murmur: murmur::Murmur,
    make: Make,
    making: Option<Making<Painter>>,
    /// A frame has been drawn, or the window has been seen without one. It waits for no kind after that.
    open: bool,
    /// The kind whose picture fills the window, which stands in for one that isn't made yet.
    behind: Option<usize>,
    /// Seconds panes have lain over it.
    covered: f32,
    fades: [Option<Fade>; LIVE],
    /// Seconds each kind has been out of sight in a window that showed something else.
    away: [f32; LIVE],
    pool: mercury::Pool,
    dent: Dent,
    motions: [ported::Motion; LIVE - 1],
    /// Seconds since each kind's picture was drawn.
    waited: [f32; LIVE],
    /// Seconds that pictures nobody asked for have taken since the last one that was (`Feed::asked`).
    passed: f32,
    drawn: [Option<Drawn>; LIVE],
    /// Pictures drawn so far, and which of them each kind's is.
    version: u64,
    versions: [u64; LIVE],
    /// This frame's slots: paint index, the kind that is laid there or the window's own dark,
    /// which place of the blit's it took, and how it is laid.
    placed: Vec<(u32, Option<usize>, usize, Way)>,
    song: Option<u64>,
}

impl Default for Stage {
    fn default() -> Stage {
        Stage {
            gpu: None,
            murmur: murmur::Murmur::default(),
            make: making::painter,
            making: None,
            open: false,
            behind: None,
            covered: 0.0,
            fades: [None; LIVE],
            away: [0.0; LIVE],
            pool: mercury::Pool::default(),
            dent: Dent::default(),
            motions: PORTED.map(ported::Motion::new),
            waited: [0.0; LIVE],
            passed: 0.0,
            drawn: Default::default(),
            version: 0,
            versions: [0; LIVE],
            placed: Vec::new(),
            song: None,
        }
    }
}

impl Stage {
    /// The device went away, or will: everything made on it goes with it, and what is being
    /// made on it is waited for, for as long as the shader it is at takes.
    pub(crate) fn release(&mut self) {
        self.making = None;
        self.forget();
    }

    /// The window can be seen, though the stage has drawn nothing for it: it waits for no kind, not even its first.
    pub(crate) fn open(&mut self) {
        self.open = true;
    }

    /// Draws with what was made ready for it away from a frame.
    pub(crate) fn take(&mut self, gpu: Gpu) {
        self.release();
        self.gpu = Some(gpu);
    }

    /// Nothing asks for a kind: a window on Gradient keeps no pictures and no pool.
    fn forget(&mut self) {
        if let Some(making) = self.making.take_if(|making| making.is_finished()) {
            drop(making);
        } else if let Some(making) = &self.making {
            making.let_go();
        }
        self.gpu = None;
        self.drawn = Default::default();
        (self.behind, self.fades) = (None, [None; LIVE]);
    }

    /// Nobody can see the window: the pictures go, with what they are drawn from on the way, and come
    /// back with the first frame that is seen. The shaders stay, for Windows takes a second to make them.
    pub(crate) fn rest(&mut self) {
        let Some(gpu) = &mut self.gpu else { return };
        gpu.pictures = Default::default();
        for painter in &mut gpu.painters {
            if let Made::Ready(Painter::Ported(painter)) = painter {
                painter.release();
            }
        }
        self.drawn = Default::default();
        self.motions.iter_mut().for_each(ported::Motion::rewind);
    }

    /// The kinds something is kept on the GPU for, besides their shaders.
    pub(crate) fn kept(&self) -> Vec<Backdrop> {
        let Some(gpu) = &self.gpu else { return Vec::new() };
        let holds = |kind: usize| {
            let drawn_from = matches!(&gpu.painters[kind], Made::Ready(Painter::Ported(painter)) if painter.holds());
            gpu.pictures[kind].is_some() || drawn_from
        };
        Backdrop::ALL.into_iter().filter(|kind| kind.live().is_some_and(holds)).collect()
    }

    /// Moves one kind on by this frame: on with the song, gliding to rest
    /// without it, not at all with motion off. True while it still moves.
    fn advance(&mut self, kind: usize, feed: &Feed, heard: &[SpectrumFrame], new_song: bool) -> bool {
        let at = feed.cover.map(|cover| cover.at);
        if kind == MERCURY {
            let pool = &mut self.pool;
            pool.tuning = feed.background.now.tuning;
            if feed.still {
                pool.settle();
            } else if feed.alive {
                if new_song {
                    pool.splash(at);
                }
                heard.iter().for_each(|frame| pool.hear(frame, at));
                pool.step(feed.dt);
            } else if !pool.is_at_rest() {
                pool.coast(feed.dt);
            }
            let sinking = self.dent.follow(feed.cover, feed.still, feed.dt);
            return !feed.still && (feed.alive || sinking || !self.pool.is_at_rest());
        }
        let motion = &mut self.motions[kind - 1];
        motion.dress(feed, feed.alive);
        if new_song {
            motion.new_song();
        }
        let drawn_in = motion.gather(feed.cover, feed.window, feed.still, feed.dt);
        if feed.still {
            return false;
        }
        if feed.alive {
            heard.iter().for_each(|frame| motion.hear(frame));
            motion.step(feed.dt);
        } else if !motion.is_at_rest() {
            motion.coast(feed.dt);
        }
        feed.alive || drawn_in || !motion.is_at_rest()
    }

    /// Takes in the kind that was being made and has the next made that a slot asks for, the
    /// largest slot's first. True while one is waited for: nothing but a frame looks whether it
    /// is through, for a wake that changes no view draws none.
    fn make_ready(&mut self, f: &Frame<'_, Tint>, slots: &[Slot], feed: &Feed, first: bool) -> bool {
        let Stage { gpu, make, making, behind, fades, .. } = self;
        let gpu = gpu.as_mut().expect("made before");
        let asks = |kind: usize| slots.iter().filter(move |slot| slot.kind.live() == Some(kind));
        if let Some(making) = making.as_ref().filter(|making| asks(making.kind).next().is_none()) {
            making.let_go();
        }
        if let Some(made) = making.take_if(|making| making.is_through(feed.dt)) {
            let (kind, here, let_go) = (made.kind, made.key == gpu.key, made.is_let_go());
            let painter = made.take();
            // One that was let go may have come to nothing for that. It is made again when it is asked for.
            if here && (painter.is_some() || !let_go) {
                gpu.painters[kind] = painter.map_or(Made::Never, Made::Ready);
                f.note_pipeline_compiled();
                let over = behind.filter(|_| asks(kind).any(|slot| slot.fills(feed.window)));
                // The chosen one, there before the gradient has begun to go, comes in under it, as fast as that goes.
                let chosen = feed.background.now.kind.live() == Some(kind);
                let soon = chosen && feed.gradient.as_ref().is_some_and(|(_, gone)| *gone < 0.2);
                fades[kind] = (!feed.still && !soon).then_some(Fade { over, left: Fade::LONG });
            }
        }
        let next = |gpu: &Gpu| {
            let unmade = slots.iter().rev().filter(|slot| slot.kind.live().is_some_and(|kind| matches!(gpu.painters[kind], Made::NotYet)));
            unmade.max_by(|a, b| a.area().total_cmp(&b.area())).and_then(|slot| Some((slot.kind.live()?, slot.fills(feed.window))))
        };
        let here = |gpu: &mut Gpu, kind: usize| {
            gpu.painters[kind] = make(&gpu::Card::of(f), kind, &|| false).map_or(Made::Never, Made::Ready);
            f.note_pipeline_compiled();
        };
        // The window isn't there before its first frame, so nobody sees that one wait, and with it
        // comes the background it opens with.
        if first && let Some((kind, true)) = next(gpu) {
            here(gpu, kind);
        }
        let Some((kind, _)) = next(gpu) else { return false };
        if making.is_none() {
            let make = *make;
            // With what lays the window's old background over the new one (`veil`): the window made that itself as
            // the first one faded in, and stood still for it, where Direct3D takes a third of a second to a second.
            let veil = gpu.blit.later(gpu::PICTURE);
            *making = Making::start(gpu::Card::of(f), kind, move |card, gone| {
                std::thread::scope(|threads| {
                    veil.map(|veil| threads.spawn(|| veil(card)));
                    make(card, kind, gone)
                })
            });
            if making.is_none() {
                here(gpu, kind);
            }
        }
        true
    }

    /// Before the window is drawn: moves each kind that has a slot on by this
    /// frame and draws its picture if one is due. True while anything still
    /// moves, which is the compositor's reason to ask for another frame.
    ///
    /// `whole` is what the window lays its own pictures with. After Gradient nothing is left here of what lays a
    /// background's, and the window stood still for the shaders of that.
    pub(crate) fn prepare(&mut self, f: &mut Frame<'_, Tint>, whole: &Blit, slots: &[Slot], feed: &Feed, heard: &[SpectrumFrame]) -> bool {
        self.placed.clear();
        let first = !std::mem::replace(&mut self.open, true);
        if slots.is_empty() {
            self.forget();
            return false;
        }
        let key = f.device_key();
        // Only a device that went away has the window wait for what is being made on it: after Gradient there is nothing
        // here either, and Direct3D may be at the shader of the kind before that for seconds.
        if self.gpu.as_ref().is_some_and(|gpu| gpu.key != key) || self.making.as_ref().is_some_and(|making| making.key != key) {
            self.release();
        }
        if self.gpu.is_none() {
            self.gpu = Some(Gpu::new(f.device, f.encoder, key, whole.twin(), feed.gradient.as_ref().map(|(last, _)| last.clone())));
        }
        let cache = f.pipeline_cache();
        let (device, linear) = (f.device, !f.srgb_blend());
        let new_song = self.song.replace(feed.song).is_some_and(|song| song != feed.song);
        let mut moving = self.make_ready(f, slots, feed, first);
        if feed.still {
            self.fades = [None; LIVE];
        }

        // What each kind is drawn for, by the largest: its own slots, the window while the kind
        // chosen for it is made, and then what that one comes in over.
        let mut asked: [Option<[f32; 2]>; LIVE] = [None; LIVE];
        {
            let gpu = self.gpu.as_mut().expect("made above");
            gpu.blit.set_window(feed.window);
            // What the app itself asks for is whole. The rest is made for the first slot that isn't.
            let cut = linear || slots.iter().any(|slot| !slot.fills(feed.window));
            gpu.blit.whole_ready(device, f.format, cache.as_ref());
            if cut {
                gpu.blit.all_ready(device, [f.format, f.ui.layer_format()], cache.as_ref());
            }
            for kind in 0..LIVE {
                if let Some(sheet) = gpu.sheet_mut(kind) {
                    sheet.ready(device, f.format, cache.as_ref());
                }
            }
            let mut ask = |kind: usize, [width, height]: [f32; 2]| {
                if asked[kind].is_none_or(|most| most[0] * most[1] < width * height) {
                    asked[kind] = Some([width, height]);
                }
            };
            for slot in slots {
                let Some(kind) = slot.kind.live() else { continue };
                let size = [slot.rect[2], slot.rect[3]];
                if gpu.can_draw(kind) {
                    ask(kind, size);
                    if let Some(under) = self.fades[kind].and_then(|fade| fade.over) {
                        ask(under, size);
                    }
                } else if let Some(behind) = self.behind.filter(|_| slot.fills(feed.window)) {
                    ask(behind, size);
                }
            }
        }

        // The pictures that weren't asked for are no part of how often there is one.
        let passed = if feed.asked == Some(false) { self.passed + feed.dt } else { 0.0 };

        self.covered = if feed.covered { self.covered + feed.dt } else { 0.0 };
        // Mercury has a time of its own for that, with a wave now and then from where it likes.
        let murmur = if feed.alive { self.murmur.instead(heard, feed.dt) } else { None };
        for (kind, asked) in asked.into_iter().enumerate() {
            let Some(largest) = asked else {
                // Not on screen: its picture is let go, with whatever it is drawn
                // from on the way (a street, a plate's sand), and its motion waits where it was.
                let gpu = self.gpu.as_mut().expect("made above");
                if gpu.pictures[kind].take().is_some() && let Made::Ready(Painter::Ported(painter)) = &mut gpu.painters[kind] {
                    painter.release();
                }
                self.away[kind] += feed.dt;
                if self.away[kind] > FORGOTTEN && matches!(&gpu.painters[kind], Made::Ready(Painter::Ported(painter)) if painter.is_large()) {
                    gpu.painters[kind] = Made::NotYet;
                }
                (self.drawn[kind], self.fades[kind]) = (None, None);
                continue;
            };
            self.away[kind] = 0.0;
            let points = largest.map(|side| side / feed.scale);
            let fills = largest.iter().zip(&feed.window).all(|(side, whole)| side + 1.0 >= *whole);
            let (budget, rate) = allowance(kind, fills && self.covered > LANDED, feed.clear, feed.slow);
            let size = drawable_size(points, feed.scale, budget);
            let followed: &[SpectrumFrame] = match &murmur {
                Some(_) if kind == MERCURY => &[],
                Some(murmur) => murmur.as_slice(),
                None => heard,
            };
            let flowing = self.advance(kind, feed, followed, new_song);
            let fade = self.fades[kind].map(|fade| Fade { left: fade.left - feed.dt, ..fade }).filter(|fade| fade.left > 0.0);
            self.fades[kind] = fade;
            moving |= flowing || fade.is_some();
            let gpu = self.gpu.as_mut().expect("made above");
            if gpu.pictures[kind].as_ref().is_none_or(|(canvas, ..)| canvas.size != size) {
                let canvas = Canvas::new(device, "backdrop", size, gpu::PICTURE);
                let picture = gpu.blit.picture(device, &canvas.view);
                gpu.pictures[kind] = Some((canvas, picture, None));
                self.drawn[kind] = None;
            }
            // The picture: at the kind's own rate while it moves, once more whenever what a
            // resting one shows has changed, and at once where there is nothing in it yet.
            let drawn = Drawn {
                size,
                colors: if kind == MERCURY { feed.colors } else { feed.wanted },
                background: feed.background.clone(),
                // Of a cover on the page only its dent is in the picture, and only in the pool's.
                dent: if kind == MERCURY { self.dent } else { Dent::default() },
                lamp: if kind == MERCURY { [0.0; 3] } else { self.motions[kind - 1].gathered() },
                still: feed.still,
                veil: fade.map_or(0.0, Fade::veil),
            };
            self.waited[kind] += feed.dt;
            // At the window's own pace it takes those pictures alone. Between them there are others, for a pointer that
            // moves, a button that lights up, a caret: drawn with one of those, it was early once and late the next time.
            let is_time = flowing && feed.asked.unwrap_or(true) && is_due(self.waited[kind], self.passed + feed.dt, rate, feed.refresh);
            let due = is_time || self.drawn[kind].as_ref().is_none_or(|last| !flowing && *last != drawn);
            if !due {
                continue;
            }
            self.waited[kind] = 0.0;
            self.drawn[kind] = Some(drawn);
            self.version += 1;
            self.versions[kind] = self.version;
            let (Some((canvas, ..)), Made::Ready(painter)) = (&gpu.pictures[kind], &mut gpu.painters[kind]) else { continue };
            let scale = size[1] as f32 / points[1].max(1.0);
            match painter {
                Painter::Mercury(renderer) => {
                    if feed.still {
                        renderer.flatten();
                    }
                    let uniforms = self.pool.uniforms(feed.colors, size, self.dent.place, !feed.alive);
                    renderer.draw(f, &mut self.pool, uniforms, canvas);
                }
                Painter::Ported(painter) => painter.draw(f, &self.motions[kind - 1], canvas, scale),
            }
            if let Some(fade) = fade {
                gpu.veil(f, slots.len() + kind, kind, fade.over, fade.veil());
            }
        }

        let gpu = self.gpu.as_mut().expect("made above");
        for (number, slot) in slots.iter().enumerate() {
            let Some(kind) = slot.kind.live() else { continue };
            let fills = slot.fills(feed.window);
            // A slot smaller than the window shows its own kind or nothing, and that one comes in over the slot's own colour.
            let (shown, strength) = match self.fades[kind] {
                _ if !gpu.can_draw(kind) && !fills => continue,
                _ if !gpu.can_draw(kind) => (self.behind, 1.0),
                Some(fade) if !fills => (Some(kind), 1.0 - fade.veil()),
                _ => (Some(kind), 1.0),
            };
            let dusk = if fills { feed.dusk } else { [0.0; 4] };
            let size = gpu.shown(shown).1;
            // Whatever fills the window is at its full strength, and no picture has a gap in it.
            // Rough glass comes with its own kind, and goes with it under the next one.
            let glass = shown.filter(|_| fills && !linear).and_then(|kind| {
                let under = self.fades[kind].and_then(|fade| Some((fade.over?, fade.veil())));
                let (of, share) = [Some((kind, 1.0)), under].into_iter().flatten().find(|(of, _)| gpu.sheet(*of).is_some())?;
                Some((kind, of, share * (1.0 - self.fades[of].map_or(0.0, Fade::veil))))
            });
            let way = match glass {
                Some((kind, of, share)) => {
                    let rough = self.motions[of - 1].rough(feed.window[0] / feed.window[1].max(1.0), feed.scale, share);
                    if let Some(sheet) = gpu.sheet_over(device, of, kind) {
                        sheet.tell(device, f.queue, number, rough, size, feed.window, dusk);
                    }
                    Way::Rough(of, slot.share)
                }
                None if fills && !linear => Way::Whole(slot.share),
                None => Way::Cut,
            };
            if !matches!(way, Way::Rough(..)) {
                let strength = strength * slot.share;
                let place = Place { rect: slot.rect, window: feed.window, radius: slot.radius, strength, grain: 0.0, dusk };
                let buffer = gpu.blit.slot(device, number).clone();
                f.write_buffer(&buffer, 0, bytemuck::cast_slice(&place.floats(size, linear)));
            }
            self.placed.push((slot.index, shown, number, way));
        }
        self.passed = passed;
        // While one kind fades into the next both fill the window, and the one that leaves is the last.
        match slots.iter().filter(|slot| slot.fills(feed.window)).find_map(|slot| slot.kind.live()) {
            None => self.behind = None,
            Some(kind) if gpu.can_draw(kind) => self.behind = Some(kind),
            Some(_) => {}
        }
        moving
    }

    /// What the window has behind it where `kind` fills it, whole and in display values, which
    /// picture it is (the number changes when it is drawn again), and its size.
    pub(crate) fn picture(&self, kind: Backdrop) -> Option<(&rune_gpu::TextureView, u64, [u32; 2])> {
        let (gpu, kind) = (self.gpu.as_ref()?, kind.live()?);
        let shown = if gpu.can_draw(kind) { Some(kind) } else { self.behind };
        let picture = shown.and_then(|kind| gpu.pictures[kind].as_ref().map(|(canvas, ..)| (&canvas.view, self.versions[kind], canvas.size)));
        Some(picture.unwrap_or((&gpu.ground.0.view, 0, gpu.ground.0.size)))
    }

    /// Seconds since what fills the window was drawn.
    pub(crate) fn since(&self) -> f32 {
        self.behind.map_or(0.0, |kind| self.waited[kind])
    }

    pub(crate) fn drawn_so_far(&self) -> u64 {
        self.version
    }

    /// The size of that picture for the kind that fills the window now.
    pub(crate) fn behind_size(&self) -> Option<[u32; 2]> {
        Some(self.gpu.as_ref()?.pictures[self.behind?].as_ref()?.0.size)
    }

    /// Draws the slot painted `index`th, one of those `prepare` was given, into a pass
    /// whose target has `format` and starts at `origin` in the window.
    pub(crate) fn draw(&self, pass: &mut rune_gpu::RenderPass<'_>, index: u32, format: rune_gpu::TextureFormat, origin: [f32; 2]) {
        let Some(gpu) = &self.gpu else { return };
        let Ok(found) = self.placed.binary_search_by_key(&index, |placed| placed.0) else { return };
        let (_, shown, number, way) = self.placed[found];
        let picture = gpu.shown(shown).0;
        match way {
            Way::Cut => gpu.blit.draw(pass, format, origin, number, picture),
            Way::Whole(share) => gpu.blit.lay(pass, format, origin, number, picture, share),
            Way::Rough(of, share) => {
                if let (Some(sheet), Some((.., Some(behind)))) = (gpu.sheet(of), shown.and_then(|kind| gpu.pictures[kind].as_ref())) {
                    sheet.draw(pass, format, origin, number, behind, share);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::gpu::Gone;
    use super::*;
    use crate::app::{self, tests::Nobody};
    use crate::settings::Preset;
    use rune::render::{Gpu as Card, OFFSCREEN_FORMAT, Offscreen, Renderer};
    use rune::{App, AppSpec, Env, Runtime, col};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    /// A stage on this machine's GPU, in a window that is never shown.
    struct Rig {
        card: Card,
        ui: Renderer,
        off: Offscreen,
        runtime: Runtime<Tint>,
        /// The window's own.
        whole: Blit,
        stage: Stage,
        playing: bool,
        look: Background,
        /// The playing cover's colours.
        cover: [[f32; 3]; 4],
        /// What the analyzer says in every frame.
        heard: Vec<SpectrumFrame>,
        /// The window's gradient on its way out, and how much of it has gone.
        gradient: Option<(Canvas, f32)>,
        /// The last frame, read back.
        pixels: Vec<u8>,
    }

    impl Rig {
        const FRAME: f32 = 1.0 / 60.0;

        fn new(make: Make) -> Option<Rig> {
            let card = Card::test_headless()?;
            let spec = AppSpec::new("test", app::SIZE, || Tint::new(Nobody), |_, _| col());
            let mut runtime = App::new(spec).headless_runtime(app::SIZE, Env { system_dark: true, scale: 1.0 });
            runtime.frame(0.0);
            let (ui, off) = (Renderer::new(&card.device, OFFSCREEN_FORMAT), Offscreen::new(&card.device, 320, 200));
            let stage = Stage { make, ..Stage::default() };
            let mut whole = Blit::new(&card.device);
            whole.whole_ready(&card.device, OFFSCREEN_FORMAT, None);
            let (look, cover) = (Background::default(), [[0.3, 0.4, 0.8]; 4]);
            Some(Rig { card, ui, off, runtime, whole, stage, playing: true, look, cover, heard: Vec::new(), gradient: None, pixels: Vec::new() })
        }

        /// One frame with this kind behind the window: whether the stage asks for another,
        /// how bright it is, and how far from the one before.
        fn frame(&mut self, kind: Backdrop) -> (bool, f32, f32) {
            let mut encoder = self.card.device.create_command_encoder(&Default::default());
            let size = (self.off.width, self.off.height);
            let window = [size.0 as f32, size.1 as f32];
            let slots = [Slot { index: 0, kind, rect: [0.0, 0.0, window[0], window[1]], radius: 0.0, share: 1.0 }];
            let feed = Feed {
                dt: Rig::FRAME,
                refresh: None,
                asked: None,
                alive: self.playing,
                still: false,
                wanted: self.cover,
                colors: self.cover,
                // As the palette of a cover without a colour is told from the rest.
                neutral: self.cover.iter().all(|[r, g, b]| r == g && g == b),
                background: self.look.clone(),
                cover: None,
                song: 1,
                scale: 1.0,
                window,
                covered: false,
                clear: false,
                dusk: [0.0; 4],
                slow: false,
                gradient: self.gradient.clone(),
            };
            let mut frame = Frame {
                device: &self.card.device,
                queue: &self.card.queue,
                encoder: &mut encoder,
                target: &self.off.view,
                format: OFFSCREEN_FORMAT,
                size,
                dt: Rig::FRAME.into(),
                update_ms: 0.0,
                rt: &mut self.runtime,
                ui: &mut self.ui,
            };
            let more = self.stage.prepare(&mut frame, &self.whole, &slots, &feed, &self.heard);
            {
                let mut pass = gpu::onto(frame.encoder, frame.target);
                self.stage.draw(&mut pass, 0, OFFSCREEN_FORMAT, [0.0; 2]);
            }
            self.off.copy(&mut encoder);
            self.ui.submit(&self.card.queue, encoder);
            let last = std::mem::replace(&mut self.pixels, self.off.read(&self.card.device));
            let light: f32 = self.pixels.as_chunks::<4>().0.iter().map(|p| f32::from(p[0]) + f32::from(p[1]) + f32::from(p[2])).sum();
            (more, light / (3.0 * 255.0 * window[0] * window[1]), apart(&last, &self.pixels))
        }

        /// The kind the window shows, whichever it asked for.
        fn shown(&self) -> Option<Backdrop> {
            let shown = self.stage.placed.first()?.1?;
            Backdrop::ALL.into_iter().find(|kind| kind.live() == Some(shown))
        }

        /// One at a display's pace, so that a thread has the time it would have beside a window.
        fn paced(&mut self, kind: Backdrop) -> (bool, f32, f32) {
            let next = Instant::now() + Duration::from_secs_f32(Rig::FRAME);
            let frame = self.frame(kind);
            std::thread::sleep(next.saturating_duration_since(Instant::now()));
            frame
        }

        /// Such frames until this kind is there. What each was like.
        fn until(&mut self, kind: Backdrop) -> Vec<(bool, f32, f32)> {
            let began = Instant::now();
            let mut frames = Vec::new();
            while self.shown() != Some(kind) || self.stage.fades.iter().any(Option::is_some) {
                assert!(began.elapsed() < Duration::from_secs(20), "{kind:?} is still waited for");
                frames.push(self.paced(kind));
            }
            frames
        }
    }

    /// How far one frame is from another, from 0 to 1.
    fn apart(one: &[u8], other: &[u8]) -> f32 {
        let sum: u64 = one.iter().zip(other).map(|(a, b)| u64::from(a.abs_diff(*b))).sum();
        sum as f32 / 255.0 / one.len() as f32
    }

    /// Beams isn't made before somebody lets it go, and counted if that is why nothing came of it.
    fn waiting(let_go: &AtomicUsize, card: &gpu::Card, kind: usize, gone: Gone<'_>) -> Option<Painter> {
        let began = Instant::now();
        while Some(kind) == Backdrop::Beams.live() && let_go.load(Ordering::Relaxed) == 0 && !gone() && began.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(1));
        }
        let made = making::painter(card, kind, gone);
        let_go.fetch_add(usize::from(gone() && made.is_none()), Ordering::Relaxed);
        made
    }

    #[test]
    fn the_window_goes_on_with_what_it_had_until_a_kind_s_shaders_are_there() {
        static LET_ON: AtomicUsize = AtomicUsize::new(0);
        /// Beams' shaders take as long as the test wants, on a computer that is busy as well.
        fn held(card: &gpu::Card, kind: usize, gone: Gone<'_>) -> Option<Painter> {
            let began = Instant::now();
            while Some(kind) == Backdrop::Beams.live() && LET_ON.load(Ordering::Relaxed) == 0 && began.elapsed() < Duration::from_secs(20) {
                std::thread::sleep(Duration::from_millis(1));
            }
            making::painter(card, kind, gone)
        }
        for playing in [true, false] {
            LET_ON.store(0, Ordering::Relaxed);
            let Some(mut rig) = Rig::new(held) else { return };
            // The one the window opens with is there with its first frame, however long it takes.
            assert!(rig.frame(Backdrop::Mercury).1 > 0.05 && rig.shown() == Some(Backdrop::Mercury));
            rig.until(Backdrop::Mercury);
            rig.playing = playing;
            for _ in 0..180 {
                rig.frame(Backdrop::Mercury);
            }
            assert_eq!(rig.frame(Backdrop::Mercury).0, playing, "a song that is paused leaves nothing to draw");

            let before = rig.pixels.clone();
            // One that waited for the shaders would come back with them.
            let mut frames: Vec<_> = (0..30).map(|_| rig.paced(Backdrop::Beams)).collect();
            assert!(rig.shown() == Some(Backdrop::Mercury) && rig.stage.making.as_ref().is_some_and(|making| !making.is_finished()), "a frame waited");
            LET_ON.store(1, Ordering::Relaxed);
            frames.extend(rig.until(Backdrop::Beams));
            // Nothing tells the window that a shader is there: it has to ask for its frames meanwhile.
            assert!(frames[..frames.len() - 1].iter().all(|frame| frame.0), "the window stopped before the kind was there");
            // It comes out of what was there, not in one frame. While a song plays its lamps have a beat,
            // which is no part of that and falls wherever the shaders' time puts it.
            let steps: Vec<f32> = frames.iter().map(|frame| frame.2).collect();
            let (step, whole) = (steps.iter().copied().fold(0.0, f32::max), apart(&before, &rig.pixels));
            let beat = (0..120).map(|_| rig.frame(Backdrop::Beams).2).fold(0.0, f32::max);
            assert!(whole > 0.02 && step < 0.3 * whole + beat, "the window changes by {step} of {whole} in one frame, and by {beat} on a beat: {steps:.3?}");
        }
    }

    /// Somebody goes through the picker quickly, from Gradient: the second background is there when the third has begun
    /// to come. It took the gradient's place in its slot, which was still most of the window, from one picture to the next.
    #[test]
    fn a_kind_that_is_there_when_the_next_has_been_chosen_comes_as_softly() {
        let Some(mut rig) = Rig::new(making::painter) else { return };
        rig.stage.open();
        let card = gpu::Card::testing(&rig.card);
        let view = card.handing(|encoder| gpu::pixel(&card.device, encoder, "gradient", rune_gpu::Color::BLACK));
        rig.gradient = Some((Canvas { size: [1, 1], view }, 0.1));
        rig.look.now.kind = Backdrop::Fluid;
        rig.frame(Backdrop::Prism);
        let before = rig.pixels.clone();
        let steps: Vec<f32> = rig.until(Backdrop::Prism).iter().map(|frame| frame.2).collect();
        let (step, whole) = (steps.iter().copied().fold(0.0, f32::max), apart(&before, &rig.pixels));
        assert!(whole > 0.02 && step < 0.3 * whole, "the slot changes by {step} of {whole} in one frame: {steps:.3?}");
    }

    /// The dust on Prism's light is in the glass before its picture. The next background faded in out of the picture alone,
    /// if its shaders took longer than its slot to come in, and the dust was gone at once from all of the window.
    #[test]
    fn rough_glass_goes_as_softly_as_the_background_behind_it() {
        let Some(mut rig) = Rig::new(making::painter) else { return };
        // How far a pixel is from the one beside it, on average: Fluid has nothing small in it.
        let grain = |rig: &Rig| {
            let green: Vec<f32> = rig.pixels.as_chunks::<4>().0.iter().map(|p| f32::from(p[1])).collect();
            green.chunks(rig.off.width as usize).flat_map(|row| row.windows(2).map(|two| (two[0] - two[1]).abs())).sum::<f32>() / green.len() as f32
        };
        rig.until(Backdrop::Prism);
        (0..60).for_each(|_| _ = rig.frame(Backdrop::Prism));
        let mut seen = vec![grain(&rig)];
        while rig.shown() != Some(Backdrop::Fluid) || rig.stage.fades.iter().any(Option::is_some) {
            rig.paced(Backdrop::Fluid);
            seen.push(grain(&rig));
        }
        let (all, step) = (seen[0] - seen[seen.len() - 1], seen.windows(2).map(|two| two[0] - two[1]).fold(0.0, f32::max));
        assert!(all > 1.0 && step < 0.3 * all, "{step} of {all} goes in one frame: {seen:.2?}");
    }

    #[test]
    fn no_other_background_has_the_window_make_a_shader() {
        let Some(mut rig) = Rig::new(making::painter) else { return };
        rig.until(Backdrop::Mercury);
        let before = gpu::MADE_HERE.get();
        for kind in Backdrop::ALL.into_iter().filter(|kind| kind.is_live()) {
            rig.until(kind);
            assert_eq!(gpu::MADE_HERE.get(), before, "the window stood still for one of {kind:?}'s");
        }
        // A window on Gradient has let all of them go.
        rig.stage.forget();
        rig.until(Backdrop::Mercury);
        assert_eq!(gpu::MADE_HERE.get(), before, "the window stood still after Gradient");
    }

    #[test]
    fn a_large_kind_goes_as_a_whole_once_the_window_has_had_another_for_a_while_and_comes_back() {
        let Some(mut rig) = Rig::new(making::painter) else { return };
        let [train, beams] = [Backdrop::Train, Backdrop::Beams].map(|kind| kind.live().expect("both are live"));
        let is_there = |rig: &Rig, kind: usize| rig.stage.gpu.as_ref().is_some_and(|gpu| gpu.can_draw(kind));
        rig.until(Backdrop::Beams);
        rig.until(Backdrop::Train);
        rig.until(Backdrop::Fluid);
        rig.stage.away.iter_mut().for_each(|away| *away += FORGOTTEN - 1.0);
        rig.frame(Backdrop::Fluid);
        assert!(is_there(&rig, train), "it went before anybody could have come back to it");
        for _ in 0..70 {
            rig.frame(Backdrop::Fluid);
        }
        assert!(!is_there(&rig, train), "its trees are kept for nobody");
        assert!(is_there(&rig, beams), "a small one was thrown away and has to be made again");
        rig.until(Backdrop::Train);
    }

    #[test]
    fn a_kind_that_cannot_be_drawn_is_waited_for_once_and_leaves_the_window_what_it_had() {
        fn broken(card: &gpu::Card, kind: usize, gone: Gone<'_>) -> Option<Painter> {
            // One that is told of, and one that takes its thread with it.
            assert!(Some(kind) != Backdrop::Car.live(), "as a driver that gives up would have it");
            if Some(kind) == Backdrop::Beams.live() { None } else { making::painter(card, kind, gone) }
        }
        let Some(mut rig) = Rig::new(broken) else { return };
        rig.until(Backdrop::Mercury);
        rig.playing = false;
        for kind in [Backdrop::Beams, Backdrop::Car] {
            for _ in 0..200 {
                rig.frame(kind);
            }
            let (more, light, _) = rig.frame(kind);
            assert!(!more && rig.stage.making.is_none(), "{kind:?} is waited for again and again");
            assert!(rig.shown() == Some(Backdrop::Mercury) && light > 0.03, "{kind:?} took the window's background away");
        }
        // Another one can still be chosen.
        rig.until(Backdrop::Fluid);
        // And a window that opens with such a kind has its own quiet dark.
        let mut rig = Rig::new(broken).expect("there was one before");
        let (more, light, _) = rig.frame(Backdrop::Beams);
        assert!(!more && rig.shown().is_none() && (0.005..0.1).contains(&light), "the window is {light} bright");
    }

    #[test]
    fn a_kind_nobody_wants_any_more_is_let_go_and_made_when_it_is_asked_for_again() {
        static LET_GO: AtomicUsize = AtomicUsize::new(0);
        let Some(mut rig) = Rig::new(|card, kind, gone| waiting(&LET_GO, card, kind, gone)) else { return };
        rig.until(Backdrop::Mercury);
        rig.frame(Backdrop::Beams);
        assert!(rig.stage.making.is_some());
        // Another choice before it is through. It waits its turn: one is made at a time.
        rig.until(Backdrop::Fluid);
        assert_eq!(LET_GO.load(Ordering::Relaxed), 1, "Beams was made to its end for nobody");
        rig.until(Backdrop::Beams);
        // A window that wants none keeps nothing, not even what comes too late.
        rig.frame(Backdrop::Car);
        rig.stage.forget();
        // It ends with the shader it is at, which Direct3D may take a second for.
        let began = Instant::now();
        while rig.stage.making.as_ref().is_some_and(|making| !making.is_finished()) {
            assert!(began.elapsed() < Duration::from_secs(20), "the car is made for nobody");
            std::thread::sleep(Duration::from_millis(5));
        }
        rig.stage.forget();
        assert!(rig.stage.making.is_none() && rig.stage.gpu.is_none());
    }

    /// On Gradient the window keeps nothing, for there is nothing to draw. What was being made before it is at its
    /// shader yet, for which Direct3D may take seconds, and the next choice stood still until that was through.
    #[test]
    fn a_choice_after_gradient_does_not_wait_for_what_was_being_made_before_it() {
        static LET_ON: AtomicUsize = AtomicUsize::new(0);
        /// Beams is at a shader for as long as the test wants, and nobody can stop it there.
        fn held(card: &gpu::Card, kind: usize, gone: Gone<'_>) -> Option<Painter> {
            let began = Instant::now();
            while Some(kind) == Backdrop::Beams.live() && LET_ON.load(Ordering::Relaxed) == 0 && began.elapsed() < Duration::from_secs(8) {
                std::thread::sleep(Duration::from_millis(1));
            }
            making::painter(card, kind, gone)
        }
        let Some(mut rig) = Rig::new(held) else { return };
        rig.until(Backdrop::Mercury);
        rig.frame(Backdrop::Beams);
        assert!(rig.stage.making.is_some());
        rig.stage.forget();
        let began = Instant::now();
        rig.frame(Backdrop::Fluid);
        let stood = began.elapsed();
        LET_ON.store(1, Ordering::Relaxed);
        assert!(stood < Duration::from_secs(4), "the window stood still for {stood:?}");
        rig.until(Backdrop::Fluid);
    }

    #[test]
    fn a_device_that_goes_while_a_kind_is_made_leaves_nothing_behind_and_the_next_one_starts_afresh() {
        static LET_GO: AtomicUsize = AtomicUsize::new(0);
        let Some(mut rig) = Rig::new(|card, kind, gone| waiting(&LET_GO, card, kind, gone)) else { return };
        rig.until(Backdrop::Mercury);
        rig.frame(Backdrop::Beams);
        assert!(rig.stage.making.is_some());
        // Direct3D gives no new device while anything on the old one is kept, the thread's share as well.
        rig.stage.release();
        assert!(rig.stage.making.is_none() && rig.stage.gpu.is_none());
        assert_eq!(LET_GO.load(Ordering::Relaxed), 1, "it was made to its end");

        rig.card = Card::test_headless().expect("there was one before");
        (rig.ui, rig.off) = (Renderer::new(&rig.card.device, OFFSCREEN_FORMAT), Offscreen::new(&rig.card.device, 320, 200));
        let frames = rig.until(Backdrop::Beams);
        assert!(frames[0].1 < 0.1, "there is nothing to go on with but the dark");
        // Without a word as well: the key alone says that it is another one.
        rig.card = Card::test_headless().expect("there was one before");
        (rig.ui, rig.off) = (Renderer::new(&rig.card.device, OFFSCREEN_FORMAT), Offscreen::new(&rig.card.device, 320, 200));
        rig.until(Backdrop::Beams);
    }

    #[test]
    fn the_window_darkens_for_a_page_over_a_moment_and_then_rests() {
        let (mut dusk, frame) = (Dusk::default(), 1.0 / 30.0);
        assert_eq!(dusk.follow(Some(0.2), false, frame), (0.2, false), "a window opens as dark as its page wants it");
        let mut way = vec![(0.2, true)];
        while way[way.len() - 1].1 {
            way.push(dusk.follow(Some(0.0), false, frame));
            assert!(way.len() < 30 && way[way.len() - 1].0 < way[way.len() - 2].0, "{way:?}");
        }
        assert!(way.len() > 6 && way[way.len() - 1] == (0.0, false), "{way:?}");
        assert_eq!(dusk.follow(Some(0.2), true, frame), (0.2, false), "nothing moves with motion off");
        // On the gradient there is nothing to darken, and what comes after it is as its page wants it.
        assert_eq!(dusk.follow(None, false, frame), (0.0, false));
        assert_eq!(dusk.follow(Some(0.2), false, frame), (0.2, false));
    }

    /// The Mac's limit: no more than a tenth of the window over 0.62, or white words on it can't be read.
    /// Every other kind's shader sees to that itself.
    #[test]
    fn beams_leave_white_text_readable_at_the_loudest_whatever_the_cover() {
        // What a white cover gives, and a black one, and the palest there is.
        let silver = [0.87, 0.72, 0.79, 0.66].map(|grey| [grey; 3]);
        let pastel = [[0.78, 0.87, 0.99], [0.98, 0.82, 0.87], [0.95, 0.87, 0.61], [0.62, 0.72, 0.84]];
        for (preset, cover) in [Preset::Intense, Preset::Club].into_iter().flat_map(|preset| [(preset, silver), (preset, pastel)]) {
            let Some(mut rig) = Rig::new(making::painter) else { return };
            rig.look.choose(preset);
            rig.cover = cover;
            rig.until(Backdrop::Beams);
            let mut broadest = 0.0f32;
            // Six seconds of a loud song at 120 beats a minute, whose first second the lamps take to come up.
            for frame in 0..360 {
                let (tick, [kick, snare, hat]) = (frame / 2, if frame % 30 == 0 { [0.9, 0.75, 0.6] } else { [0.0; 3] });
                let bass = 0.25 + 0.6 * (-((tick % 15) as f32) / 5.0).exp();
                let beat = MusicLayers { kick, snare, hat, beats: tick as f32 / 15.0, tempo: 120.0, confidence: 0.9, ..MusicLayers::SILENT };
                let layers = MusicLayers { bass, low_mid: 0.45, mid: 0.55, high: 0.4, lead: 0.6, ..beat };
                let sound = SpectrumFrame { bands: [0.6; 48], levels: [0.6; 48], rms: 0.5, layers, ..SpectrumFrame::QUIET };
                rig.heard = if frame % 2 == 0 { vec![sound] } else { Vec::new() };
                rig.frame(Backdrop::Beams);
                if frame > 60 && frame % 3 == 0 {
                    let luma = |p: &[u8; 4]| 0.2126 * f32::from(p[0]) + 0.7152 * f32::from(p[1]) + 0.0722 * f32::from(p[2]);
                    let mut light: Vec<f32> = rig.pixels.as_chunks().0.iter().map(|p| luma(p) / 255.0).collect();
                    let tenth = light.len() * 9 / 10;
                    broadest = broadest.max(*light.select_nth_unstable_by(tenth, f32::total_cmp).1);
                }
            }
            assert!((0.45..=0.62).contains(&broadest), "{preset:?}: a tenth of the window is over {broadest}");
        }
    }

    /// The shaders add no clock to a place: after ten hours of it the metal's edges were ragged, and after forty torn.
    #[test]
    fn mercury_is_as_smooth_after_days_of_music_as_at_first() {
        // How far each pixel is from the middle of the two beside it, on average: a line is little of it, grain is a lot.
        let mut ragged = [0.0f32; 2];
        for (ragged, hours) in ragged.iter_mut().zip([0, 100]) {
            let Some(mut rig) = Rig::new(making::painter) else { return };
            rig.until(Backdrop::Mercury);
            (0..hours * 36_000).for_each(|_| rig.stage.pool.step(0.1));
            // Over some seconds of the swell, since one moment has more edges than another. No drop falls while it is heard.
            rig.heard = vec![SpectrumFrame { bands: [0.5; 48], ..SpectrumFrame::QUIET }];
            for frame in 1..=420 {
                rig.frame(Backdrop::Mercury);
                if frame > 60 && frame % 36 == 0 {
                    let light: Vec<f32> = rig.pixels.as_chunks::<4>().0.iter().map(|p| f32::from(p[2])).collect();
                    let rows = light.chunks(rig.off.width as usize);
                    let bent: f32 = rows.flat_map(|row| row.windows(3).map(|p| (p[0] + p[2] - 2.0 * p[1]).abs())).sum();
                    *ragged += bent / light.len() as f32 / 10.0;
                }
            }
        }
        println!("ragged by {ragged:.3?} at first and after a hundred hours");
        assert!(ragged[1] < 1.4 * ragged[0], "{ragged:?}");
    }

    #[test]
    fn frames_that_are_no_numbers_leave_no_background_dark_for_good() {
        let layers = MusicLayers { bass: 0.8, mid: 0.6, ..MusicLayers::SILENT };
        let loud = SpectrumFrame { bands: [0.7; 48], levels: [0.7; 48], rms: 0.2, layers, ..SpectrumFrame::QUIET };
        let (none, endless) = (f32::NAN, f32::INFINITY);
        let broken = [
            SpectrumFrame { bands: [none; 48], ..loud },
            SpectrumFrame { bands: [endless; 48], levels: [endless; 48], ..loud },
            SpectrumFrame { rms: none, ..loud },
            SpectrumFrame { layers: MusicLayers { bass: none, kick: endless, beats: none, ..layers }, ..loud },
            SpectrumFrame { layers: MusicLayers { contour: none, harmony: endless, ..layers }, ..loud },
            SpectrumFrame { layers: MusicLayers { width: none, ..layers }, ..loud },
            SpectrumFrame { layers: MusicLayers { edge: none, activity: endless, ..layers }, ..loud },
            SpectrumFrame { partials: Partials { frequency: [none; 8], amplitude: [endless; 8], rest: none }, ..loud },
        ];
        for kind in Backdrop::ALL.into_iter().filter(|kind| kind.is_live()) {
            // Two windows hear the same song, and one of them these in the middle of it.
            let light = [false, true].map(|spoilt| {
                let mut rig = Rig::new(making::painter)?;
                let hearing = Hearing::default();
                rig.until(kind);
                let mut light = 0.0;
                for frame in 0..300 {
                    if spoilt && (90..100).contains(&frame) {
                        broken.iter().for_each(|broken| hearing.hear(*broken));
                    }
                    hearing.hear(loud);
                    rig.heard = hearing.take();
                    light = rig.frame(kind).1;
                }
                Some(light)
            });
            let [Some(whole), Some(spoilt)] = light else { return };
            assert!((spoilt / whole - 1.0).abs() < 0.1, "{kind:?} is {spoilt} bright and not {whole}");
        }
    }

    fn kick(strength: f32) -> SpectrumFrame {
        SpectrumFrame { layers: MusicLayers { kick: strength, ..SpectrumFrame::QUIET.layers }, ..SpectrumFrame::QUIET }
    }

    #[test]
    fn every_live_kind_has_a_picture_of_its_own_and_survives_the_trip_through_a_slot() {
        let mut seen = [false; LIVE];
        for kind in Backdrop::ALL {
            assert_eq!(Backdrop::of(kind.number()), kind);
            assert_eq!(kind.is_live(), kind != Backdrop::Gradient);
            if let Some(index) = kind.live() {
                assert!(!std::mem::replace(&mut seen[index], true), "{kind:?} shares a picture");
            }
            assert!(!kind.name().is_empty() && !kind.about().is_empty());
        }
        assert_eq!(seen, [true; LIVE]);
        assert_eq!(Backdrop::Mercury.live(), Some(MERCURY));
        // The Mac's kinds keep the Mac's rates and budgets, and the car and the train have their own.
        assert_eq!((frame_rate(1), pixel_budget(1)), (30.0, 600_000.0));
        assert_eq!((frame_rate(2), pixel_budget(2)), (60.0, 1_600_000.0));
        assert_eq!((frame_rate(3), pixel_budget(3)), (60.0, 1_200_000.0));
        assert_eq!((frame_rate(4), pixel_budget(4)), (60.0, 1_200_000.0));
        assert_eq!((frame_rate(5), pixel_budget(5)), (60.0, 1_500_000.0));
    }

    #[test]
    fn a_background_moves_as_often_as_it_should_on_every_display_and_evenly() {
        for (display, rate, wanted) in [
            (60.0, 60.0, 60.0), (75.0, 60.0, 75.0), (90.0, 60.0, 90.0), (100.0, 60.0, 50.0), (120.0, 60.0, 60.0),
            (144.0, 60.0, 72.0), (165.0, 60.0, 55.0), (240.0, 60.0, 60.0), (30.0, 60.0, 30.0), (96.0, 60.0, 48.0),
            (60.0, 30.0, 30.0), (75.0, 30.0, 37.5), (120.0, 30.0, 30.0), (144.0, 30.0, 28.8), (30.0, 30.0, 30.0),
            (48.0, 30.0, 24.0), (165.0, 30.0, 33.0),
        ] {
            let (mut waited, mut frames, mut between) = (0.0, 0, Vec::new());
            for frame in 0..display as usize * 10 {
                // No two frames are the same time apart.
                let step = (1.0 + [0.03, -0.02, 0.0, -0.03, 0.02][frame % 5]) / display;
                (waited, frames) = (waited + step, frames + 1);
                if is_due(waited, step, rate, None) {
                    between.push(std::mem::take(&mut frames));
                    waited = 0.0;
                }
            }
            let made = between.len() as f32 / 10.0;
            assert!((made - wanted).abs() < 0.2, "{made} a second of {rate} on a display of {display}");
            assert!(between.iter().all(|frames| *frames == between[0]), "unevenly on a display of {display}");
        }
    }

    /// On Windows Now Playing is drawn every so many refreshes, each time up to a millisecond and a half late.
    #[test]
    fn a_background_is_as_even_in_a_window_that_is_drawn_late() {
        for (display, refreshes) in [(48, 1), (60, 1), (75, 1), (90, 1), (96, 2), (100, 2), (120, 2), (144, 2), (165, 3), (240, 4)] {
            let every = 1.0 / display as f32;
            for rate in [30.0, 60.0] {
                let (mut random, mut late, mut waited, mut frames, mut between) = (1_u32, 0.0, 0.0, 0, Vec::new());
                for _ in 0..2000 {
                    random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    let later = 0.0015 * (random >> 16) as f32 / 65_536.0;
                    let step = refreshes as f32 * every + later - std::mem::replace(&mut late, later);
                    (waited, frames) = (waited + step, frames + refreshes);
                    if is_due(waited, step, rate, Some(every)) {
                        between.push(std::mem::take(&mut frames));
                        waited = 0.0;
                    }
                }
                let odd = between.iter().filter(|frames| **frames != between[0]).count();
                assert_eq!(odd, 0, "of {} pictures at {rate} a second on a display of {display}", between.len());
            }
        }
    }

    #[test]
    fn a_picture_is_never_larger_than_its_budget_allows() {
        // A small window on a Retina display is drawn at full scale.
        assert_eq!(drawable_size([640.0, 400.0], 2.0, 1_600_000.0), [1280, 800]);
        // A large one is held to the budget, keeping its shape.
        let [width, height] = drawable_size([1720.0, 1080.0], 2.0, 1_600_000.0);
        assert!(f64::from(width * height) <= 1_600_000.0 * 1.01);
        assert!((width as f32 / height as f32 - 1720.0 / 1080.0).abs() < 0.01);
        // Never under half a pixel a point, however large the window.
        assert_eq!(drawable_size([4000.0, 2000.0], 1.0, 600_000.0), [2000, 1000]);
        // A small slot's picture is as small as it is, and nothing is ever empty.
        assert_eq!(drawable_size([96.0, 58.0], 1.0, 600_000.0), [96, 58]);
        assert_eq!(drawable_size([0.0, 0.0], 2.0, 600_000.0), [1, 1]);
    }

    #[test]
    fn a_picture_behind_panes_or_on_slow_graphics_is_smaller_and_no_kind_is_drawn_faster_for_it() {
        let window = [1360.0, 860.0];
        let through = |kind: usize, covered: bool, clear: bool, slow: bool| {
            let (budget, rate) = allowance(kind, covered, clear, slow);
            let [width, height] = drawable_size(window, 1.25, budget);
            (width * height, rate)
        };
        let pixels = |kind: usize, covered: bool, slow: bool| through(kind, covered, false, slow);
        for kind in 0..LIVE {
            let (whole, rate) = pixels(kind, false, false);
            let (slowly, behind) = (pixels(kind, false, true), pixels(kind, true, false));
            assert!(behind.0 <= slowly.0 && slowly.0 < whole, "{kind}: {whole}, {slowly:?}, {behind:?}");
            assert!(slowly.1 <= 30.0 && slowly.1 <= rate && behind.1 == slowly.1, "{kind}");
            // What lies behind panes is the same on every machine.
            assert_eq!(behind, pixels(kind, true, true));
            // Clear glass on one of them shows what has edges as it is, where the graphics have
            // the time for it, and nowhere is it drawn more often or larger than with no pane.
            let (clear, has_edges) = (through(kind, true, true, false), ![MERCURY, 1, 2].contains(&kind));
            assert_eq!(clear.0 > behind.0, has_edges, "{kind}: {behind:?}, {clear:?}");
            assert!(clear.0 < whole && clear.1 == behind.1, "{kind}: {whole}, {clear:?}");
            assert_eq!(through(kind, true, true, true), behind, "{kind}");
            assert_eq!(through(kind, false, true, false), (whole, rate), "{kind}");
        }
        // Half a pixel a point. A grain of sand is two points across, and stays more than a pixel.
        assert_eq!(pixels(2, true, false).0, 680 * 430);
        assert!(2.0 * (pixels(5, true, false).0 as f32 / (window[0] * window[1])).sqrt() > 1.2);
    }

    #[test]
    fn a_dent_sinks_in_and_comes_up_where_the_cover_last_lay() {
        const FRAME: f32 = 1.0 / 30.0;
        let mut dent = Dent::default();
        assert!(!dent.follow(None, false, FRAME), "without a cover there is none");
        let disc = Some(Cover { at: [0.3, 0.4], radius: 0.2, large: true });
        assert!(dent.follow(disc, false, FRAME) && dent.place[3] > 0.0 && dent.place[3] < 0.5);
        let sinking = (0..30).take_while(|_| dent.follow(disc, false, FRAME)).count();
        assert!((8..25).contains(&sinking), "it takes about half a second: {sinking} frames");
        assert_eq!(dent.place, [0.3, 0.4, 0.2, 1.0]);
        // The page is gone, and the bar's cover makes no dent: it lies on glass.
        let tile = Some(Cover { at: [0.05, 0.95], radius: 0.0, large: false });
        assert!(dent.follow(tile, false, FRAME));
        assert_eq!(dent.place[..3], [0.3, 0.4, 0.2]);
        assert!(dent.place[3] > 0.5 && dent.place[3] < 1.0);
        while dent.follow(tile, false, FRAME) {}
        assert_eq!(dent.place[3], 0.0);
        // With motion off it is there or it isn't.
        assert!(!dent.follow(disc, true, FRAME) && dent.place[3] == 1.0);
        assert!(!dent.follow(None, true, FRAME) && dent.place[3] == 0.0);
    }

    #[test]
    fn a_window_that_draws_nothing_loses_no_kick() {
        let hearing = Hearing::default();
        hearing.hear(kick(0.8));
        for _ in 0..20 {
            hearing.hear(SpectrumFrame::QUIET);
        }
        let waiting = hearing.take();
        assert_eq!(waiting.len(), Hearing::KEPT);
        assert_eq!(waiting[0].layers.kick, 0.8, "the dropped frames' kick is in the oldest one kept");
        assert!(waiting[1..].iter().all(|frame| frame.layers.kick == 0.0), "and only there");
        assert!(hearing.take().is_empty(), "a frame is read once");
        // The clone the analyzer's thread holds feeds the same queue.
        hearing.clone().hear(kick(0.3));
        assert_eq!(hearing.take().len(), 1);
    }

    #[test]
    fn a_cut_takes_what_nobody_read_with_it_and_reaches_the_stage_however_late_that_looks() {
        let hearing = Hearing::default();
        let after = SpectrumFrame { cut: true, ..SpectrumFrame::QUIET };
        hearing.hear(kick(0.8));
        hearing.hear(after);
        // The last song's kick is no beat of this one.
        assert_eq!(hearing.take(), [after]);
        // A window that draws nothing for a second still learns of it, on the first frame it is given.
        hearing.hear(after);
        (0..30).for_each(|_| hearing.hear(SpectrumFrame::QUIET));
        let waiting = hearing.take();
        assert!(waiting[0].cut && waiting[1..].iter().all(|frame| !frame.cut), "{waiting:?}");
        // So it does when the frame that brought it is thrown away.
        hearing.hear(SpectrumFrame { rms: f32::NAN, ..after });
        assert!(hearing.take().is_empty());
        (0..2).for_each(|_| hearing.hear(SpectrumFrame::QUIET));
        assert_eq!(hearing.take().iter().map(|frame| frame.cut).collect::<Vec<_>>(), [true, false]);
    }
}
