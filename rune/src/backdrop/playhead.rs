//! The playhead's line on Now Playing, in the design the listener chose (`settings::Playhead`): bars where
//! the song is and dots elsewhere, sand that it pours, a string that it plucks, a beam and a prism, the song's
//! own shape, a thread of liquid metal. Each hears what sounds (`ear`), and two of them know how loud the
//! song was from its beginning to its end as well (`known`, from `tint_song::relief`).
//!
//! It is laid over the window and looks at none of it. The caret that was here at first was a lens, and
//! had the window drawn up to it, copied, and gone on with.
//!
//! The caret is drawn here too, at the place the song has in the picture. As an element of the page that is
//! moved it had Rune go over all of the page sixty times a second. Where the visualizer's strip is the line, it
//! is all there is to draw.
//!
//! Every design is a small shader of its own, and only those are made that are looked at: the chosen one with
//! all that the window opens with, another when it is chosen or shown in Settings, and then on a thread, for
//! Direct3D may take a second over one. Until it is there the last one stays, or where there was none a plain
//! line and the caret, and it comes in over that. The plain line's own shader is made once a line is in sight.

use super::SpectrumFrame;
use super::frost::{Window, Work};
use super::gpu::{self, Blit, Card, Gone};
use super::making::Making;
use crate::fx::channels;
use crate::relief::SharedRelief;
use crate::settings::Playhead;
use ear::{Ear, Sound};
use known::{HEAP, Known, OWN, SAMPLE, Steps};
use rune_gpu as g;
use sand::{Course, Heap};
use std::array::from_fn;
use tint_song::BANDS;
use tint_song::relief::STEPS;

mod ear;
mod known;
mod sand;
#[cfg(test)]
mod tests;

/// How tall the playhead's slot is, and how far down in it the thin line is, in points: in the middle, or lower where
/// something stands on it.
pub(crate) const TALL: f32 = 46.0;
const MIDDLE: f32 = 23.0;
const FOOT: f32 = 33.0;
/// The key of what stands for the caret on the page: Rune says how large it is and how high it is, and where
/// while it glides.
pub(crate) const CARET: &str = "wave-mark";
/// How wide a caret is, in points.
pub(crate) const THIN: f32 = 2.1;
/// How far past the line's ends its caret's light goes, in points: line.wgsl's.
pub(crate) const REACH: f32 = 26.0;

/// What marks the place of the song in a design, in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Mark {
    /// How tall it is, and how far down in the slot its middle is.
    pub tall: f32,
    pub middle: f32,
    /// How tall the hairline is that says where a press would take the song.
    pub aim: f32,
}

/// The prism's side and the drop of mercury, from the middle to the edge, in points.
const PRISM: f32 = 9.4;
const DROP: f32 = 6.9;

pub(crate) fn mark(design: Playhead) -> Mark {
    let (tall, middle, aim) = match design {
        Playhead::Dots => (28.0, MIDDLE, 14.0),
        Playhead::String => (17.0, MIDDLE, 14.0),
        Playhead::Prism => (2.0 * PRISM, MIDDLE, 14.0),
        Playhead::Mercury => (2.0 * DROP, MIDDLE, 14.0),
        // More of it stands over the thin line than under that.
        Playhead::Sand | Playhead::Ridge => (31.0, 19.5, 27.0),
    };
    Mark { tall, middle, aim }
}

/// What a line shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Of {
    /// The playing song.
    Song(Playhead),
    /// Only the caret, on a line that is there without it.
    Caret,
    /// A song that was made up, with its caret at this share of the line: what a design looks like, in Settings.
    Sample(Playhead, f32),
}

impl Of {
    /// In a slot's mark, whose first eight bits aren't free.
    pub fn number(self) -> u32 {
        match self {
            Of::Caret => 0,
            Of::Song(design) => 1 + design as u32,
            Of::Sample(design, _) => 17 + design as u32,
        }
    }

    /// The other way round, with the first of the slot's own numbers.
    pub fn numbered(number: u32, share: f32) -> Of {
        let design = |number: u32| Playhead::ALL.get(number as usize).copied().unwrap_or_default();
        match number {
            0 => Of::Caret,
            1..17 => Of::Song(design(number - 1)),
            _ => Of::Sample(design(number - 17), share),
        }
    }

    /// Which of the shaders it takes.
    fn look(self) -> usize {
        match self {
            Of::Caret => PLAIN,
            Of::Song(design) | Of::Sample(design, _) => 1 + design as usize,
        }
    }

    fn design(self) -> Option<Playhead> {
        match self {
            Of::Caret => None,
            Of::Song(design) | Of::Sample(design, _) => Some(design),
        }
    }

    fn is_sample(self) -> bool {
        matches!(self, Of::Sample(..))
    }
}

/// One line, in window pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Line {
    /// Left, top, width and height of its slot: from where the song begins to where it ends.
    pub rect: [f32; 4],
    /// How many pixels a point of the playhead has.
    pub unit: f32,
    pub of: Of,
}

/// What the lines of a frame are of, and when that is.
pub(crate) struct Song<'a> {
    pub relief: &'a SharedRelief,
    /// The address of the song that is on, and how long it is.
    pub uri: Option<&'a str>,
    pub length_ms: f64,
    /// The caret: left, top, width and height in window pixels. None without a song to have one.
    pub caret: Option<[f32; 4]>,
    /// What was heard since the last frame.
    pub heard: &'a [SpectrumFrame],
    pub alive: bool,
    /// The cover's colours as the window shows them now.
    pub palette: [u32; 4],
    /// Seconds since the last frame, and whether nothing is to move by itself.
    pub step: f32,
    pub still: bool,
}

/// `Line` in line.wgsl, float for float.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
struct Numbers {
    rect: [f32; 4],
    window: [f32; 4],
    base: [f32; 4],
    caret: [f32; 4],
    sound: [f32; 4],
    song: [f32; 4],
    own: [f32; 4],
    inks: [[f32; 4]; 4],
    tones: [[f32; 4]; 4],
}

/// The shaders by number: what stands in for a design, and the designs in the order of `Playhead::ALL`.
const PLAIN: usize = 0;
const LOOKS: usize = 7;
const DOTS: usize = 1 + Playhead::Dots as usize;
const SAND: usize = 1 + Playhead::Sand as usize;

fn source(look: usize) -> (&'static str, &'static str) {
    match look.checked_sub(1).map(|design| Playhead::ALL[design]) {
        None => ("playhead", include_str!("playhead/plain.wgsl")),
        Some(Playhead::Dots) => ("dots", include_str!("playhead/dots.wgsl")),
        Some(Playhead::Sand) => ("sand", include_str!("playhead/sand.wgsl")),
        Some(Playhead::String) => ("string", include_str!("playhead/string.wgsl")),
        Some(Playhead::Prism) => ("prism line", include_str!("playhead/prism.wgsl")),
        Some(Playhead::Ridge) => ("ridge", include_str!("playhead/ridge.wgsl")),
        Some(Playhead::Mercury) => ("mercury line", include_str!("playhead/mercury.wgsl")),
    }
}

/// What draws one look.
struct Painter {
    quads: Blit,
    picture: g::BindGroup,
    /// Seconds it has been there for.
    age: f32,
}

impl Painter {
    /// `None` as well on a card that can't draw it.
    fn new(card: &Card, look: usize, views: &[g::TextureView; 2], gone: Gone<'_>) -> Option<Painter> {
        let (label, own) = source(look);
        let (device, cache) = (&card.device, card.cache.as_ref());
        gpu::sound(device, label, || {
            let source = [include_str!("playhead/line.wgsl"), own].concat();
            let mut quads = (!gone()).then(|| Blit::beside(device, label, &source, size_of::<Numbers>() as u64, Some(views[1].clone())))?;
            for format in card.fit.formats {
                quads.ready(device, format, cache);
                if look == SAND {
                    quads.strewn_ready(device, format, cache);
                }
            }
            let picture = quads.picture(device, &views[0]);
            Some(Painter { quads, picture, age: 0.0 })
        })
    }
}

enum Made {
    NotYet,
    Ready(Painter),
    /// Its shader can't be made on this card, and the plain line is there for good.
    Never,
}

/// What is drawn at one of a frame's lines: with which shader, and by the numbers in which of its slots.
#[derive(Clone, Copy)]
struct Laid {
    line: usize,
    look: usize,
    slot: usize,
    sample: bool,
}

/// The song that was made up, while Settings shows what the designs look like.
struct Sampled {
    steps: Steps,
    heap: Heap,
    /// Its sand lies as it is to.
    settled: bool,
}

/// The lines of a frame, what draws them, and what is seen of the song.
pub(crate) struct Playheads {
    card: Card,
    /// `known::ROWS` rows of the song, and the bands and the rays of the song's own line and of the samples.
    steps: g::Texture,
    levels: g::Texture,
    views: [g::TextureView; 2],
    looks: [Made; LOOKS],
    making: Option<Making<Painter>>,
    /// A shader was made since the compositor asked.
    fresh: bool,
    laid: Vec<Laid>,
    ear: Ear,
    known: Known,
    heap: Option<Heap>,
    sampled: Option<Sampled>,
    /// How much of the song's own line each look is, 0 to 1: one gives way to the next. And which it is to be.
    shares: [f32; LOOKS],
    look: usize,
    /// There was a line in the last frame, and whether that of the playing song was its caret alone.
    there: bool,
    bare: Option<bool>,
    /// Where the middle of its caret was, in window pixels.
    pub(crate) caret: Option<f32>,
}

/// Seconds one look takes to come in over another.
const COMING: f32 = 0.28;

impl Playheads {
    pub fn new(card: &Card) -> Playheads {
        let steps = gpu::written(&card.device, "song", [STEPS as u32, known::ROWS]);
        let levels = gpu::written(&card.device, "levels", [BANDS as u32, 2 * ear::ROWS as u32]);
        let views = [&steps, &levels].map(|texture| texture.create_view(&Default::default()));
        Playheads {
            card: card.clone(),
            steps,
            levels,
            views,
            looks: from_fn(|_| Made::NotYet),
            making: None,
            fresh: false,
            laid: Vec::new(),
            ear: Ear::default(),
            known: Known::default(),
            heap: None,
            sampled: None,
            shares: [0.0; LOOKS],
            look: PLAIN,
            there: false,
            bare: None,
            caret: None,
        }
    }

    /// Makes the shader of the playing song's line at once.
    pub fn ready(&mut self, line: Of) {
        let made = Painter::new(&self.card, line.look(), &self.views, &|| false);
        self.looks[line.look()] = made.map_or(Made::Never, |painter| Made::Ready(Painter { age: COMING, ..painter }));
    }

    /// Has that shader made on a thread, for a page nobody has opened yet.
    pub fn soon(&mut self, line: Of) {
        let (look, views) = (line.look(), self.views.clone());
        self.making = Making::start(self.card.clone(), look, move |card, gone| Painter::new(card, look, &views, gone));
    }

    /// Whether a shader was made since this was last asked.
    pub fn is_fresh(&mut self) -> bool {
        std::mem::take(&mut self.fresh)
    }

    /// Nobody can see the window. What flows starts over once it has done so for long.
    pub fn rest(&mut self) {
        if self.ear.now.flow > super::HOUR {
            self.ear.now.flow = 0.0;
        }
    }

    /// Before the window is drawn. True while a line still moves, or waits for its shader.
    pub fn prepare(&mut self, f: &mut Work<'_>, window: Window, linear: bool, lines: &[Line], song: &Song<'_>) -> bool {
        self.laid.clear();
        let own = lines.iter().find(|line| !line.of.is_sample());
        // What a page opens with is there at once, and so is the line that takes the place of the visualizer's strip.
        let first = !std::mem::replace(&mut self.there, !lines.is_empty());
        let bare = own.map(|line| line.of == Of::Caret);
        let opens = std::mem::replace(&mut self.bare, bare) != bare;
        self.caret = song.caret.filter(|_| own.is_some()).map(|[x, _, w, _]| x + w / 2.0);
        if !lines.iter().any(|line| line.of.is_sample()) {
            self.sampled = None;
        }
        if lines.is_empty() {
            return false;
        }
        let mut moving = self.make_ready(lines, song);
        moving |= self.ear.step(song.heard, song.step, song.alive, song.still, first);
        let ease = |rate: f32, at_once: bool| if at_once || song.still { 1.0 } else { 1.0 - (-song.step * rate).exp() };
        if let Some(line) = own {
            moving |= self.turn(line.of.look(), song, opens);
            moving |= self.follow(f, line, song, ease(8.0, opens), opens);
        }
        if let Some(line) = lines.iter().find(|line| matches!(line.of, Of::Sample(Playhead::Sand | Playhead::Ridge, _))) {
            moving |= self.pose(f, line, song);
        }
        let sounds = [self.ear.now, self.ear.posed()];
        let rows = sounds.map(|sound| sound.rows());
        gpu::write(f.queue, &self.levels, [BANDS as u32, 2 * ear::ROWS as u32], rows.as_flattened().as_flattened().as_flattened());
        let size = window.size.map(|side| side as f32);
        let inks = from_fn(|place| ink(song.palette[place], SILVER[place]));
        let mut slots = [0; LOOKS];
        for (number, line) in lines.iter().enumerate() {
            let sample = line.of.is_sample();
            for (look, share) in self.drawn(line) {
                let numbers = self.numbers(line, (look, share), song, &sounds[usize::from(sample)], (size, linear), inks);
                let Made::Ready(painter) = &mut self.looks[look] else { continue };
                let slot = slots[look];
                slots[look] += 1;
                painter.quads.set_window(size);
                f.queue.write_buffer(painter.quads.slot(f.device, slot), 0, bytemuck::bytes_of(&numbers));
                self.laid.push(Laid { line: number, look, slot, sample });
            }
        }
        moving
    }

    /// Takes in the shader that was being made and has the next one made that a line asks for: the song's own
    /// line first, then what stands in for the rest. True while one is waited for, as nothing but a frame looks
    /// whether it is through, and while a sample comes in.
    fn make_ready(&mut self, lines: &[Line], song: &Song<'_>) -> bool {
        let mut comes = false;
        for (look, made) in self.looks.iter_mut().enumerate() {
            if let Made::Ready(painter) = made {
                painter.age += if song.still { COMING } else { song.step };
                comes |= painter.age < COMING && lines.iter().any(|line| line.of.is_sample() && line.of.look() == look);
            }
        }
        if let Some(made) = self.making.take_if(|making| making.is_through(song.step)) {
            let look = made.kind;
            self.looks[look] = made.take().map_or(Made::Never, Made::Ready);
            self.fresh = true;
            comes |= lines.iter().any(|line| line.of.look() == look);
        }
        let missing = |look: &usize| matches!(self.looks[*look], Made::NotYet);
        let looks = |sample: bool| lines.iter().filter(move |line| line.of.is_sample() == sample).map(|line| line.of.look());
        let Some(look) = looks(false).chain([PLAIN]).chain(looks(true)).find(missing) else { return comes };
        // Nobody waits for the plain line where every other is there.
        let waits = lines.iter().map(|line| line.of.look()).any(|look| !matches!(self.looks[look], Made::Ready(_)));
        if self.making.is_none() {
            let views = self.views.clone();
            self.making = Making::start(self.card.clone(), look, move |card, gone| Painter::new(card, look, &views, gone));
            if self.making.is_none() {
                // There is no thread to be had.
                self.looks[look] = Painter::new(&self.card, look, &self.views, &|| false).map_or(Made::Never, Made::Ready);
                self.fresh = true;
            }
        }
        comes || waits
    }

    /// Goes on from one look of the song's own line to the one it is to have. True while it isn't there.
    fn turn(&mut self, wanted: usize, song: &Song<'_>, opens: bool) -> bool {
        self.look = match self.looks[wanted] {
            Made::Ready(_) => wanted,
            // What is there stays until the other one can be.
            Made::NotYet if !opens => self.look,
            _ => PLAIN,
        };
        let step = if opens || song.still { 1.0 } else { song.step / COMING };
        let mut moving = false;
        for (look, share) in self.shares.iter_mut().enumerate() {
            let goal = f32::from(u8::from(look == self.look));
            *share = if *share < goal { (*share + step).min(goal) } else { (*share - step).max(goal) };
            moving |= *share != goal;
        }
        moving
    }

    /// The looks a line is drawn with, one over the other, and how much there is of each.
    fn drawn(&self, line: &Line) -> Vec<(usize, f32)> {
        let come = |share: f32| share * share * (3.0 - 2.0 * share);
        // What it comes in over goes last of all, or the caret, which both have, would go dim for a moment.
        let left = |share: f32| 1.0 - (1.0 - come(share)).powi(3);
        if line.of.is_sample() {
            let wanted = line.of.look();
            let share = if let Made::Ready(painter) = &self.looks[wanted] { (painter.age / COMING).min(1.0) } else { 0.0 };
            return [(PLAIN, left(1.0 - share)), (wanted, come(share))].into_iter().filter(|(_, share)| *share > 0.0).collect();
        }
        let others = (0..LOOKS).filter(|look| *look != self.look).map(|look| (look, left(self.shares[look])));
        others.chain([(self.look, come(self.shares[self.look]))]).filter(|(_, share)| *share > 0.0).collect()
    }

    /// Goes on with what is known of the song, for a line that shows it. True while that isn't there yet, or there is
    /// sand in the air.
    fn follow(&mut self, f: &Work<'_>, line: &Line, song: &Song<'_>, ease: f32, opens: bool) -> bool {
        let shown = |design: Playhead| self.shares[Of::Song(design).look()] > 0.0;
        let (ridge, sand) = (shown(Playhead::Ridge), shown(Playhead::Sand));
        if !sand {
            self.heap = None;
        }
        if !ridge && !sand {
            self.known = Known::default();
            return false;
        }
        let mut moving = self.known.stand(f.queue, &self.steps, song, ease);
        if sand {
            let new = self.heap.is_none();
            let heap = self.heap.get_or_insert_with(|| Heap::new(f.device));
            let course = course(line, song);
            let run = known::run(&self.known.goal, course.at, self.known.bridged());
            if self.known.is_new() {
                heap.changed();
            }
            moving |= heap.lie(f.queue, (&self.steps, HEAP + OWN), &self.known.goal, run, course, if new { 1.0 } else { ease });
            if opens || song.still {
                heap.rest();
            } else {
                moving |= heap.fly(&self.ear.now, course, song.step);
            }
            heap.strewn(f.queue);
        }
        moving
    }

    /// Goes on with the samples that show how loud a song is. While nothing plays theirs stands still, with some of
    /// its sand in the air.
    fn pose(&mut self, f: &Work<'_>, line: &Line, song: &Song<'_>) -> bool {
        let (Playheads { sampled, steps: texture, ear, .. }, queue) = (self, f.queue);
        let sampled = sampled.get_or_insert_with(|| {
            let steps = known::made_up();
            known::write(queue, texture, SAMPLE, &steps);
            Sampled { steps, heap: Heap::new(f.device), settled: false }
        });
        if !matches!(line.of, Of::Sample(Playhead::Sand, _)) {
            return false;
        }
        let course = course(line, song);
        let sound = ear.posed();
        let run = known::run(&sampled.steps, course.at, 3);
        sampled.heap.lie(queue, (texture, HEAP + SAMPLE), &sampled.steps, run, course, 1.0);
        if !std::mem::replace(&mut sampled.settled, true) {
            // As if it had been going on for a while, and a beat has just landed.
            for step in 0..40 {
                let kick = if step < 34 { 0.2 } else { 0.8 };
                sampled.heap.fly(&Sound { kick, ..sound }, course, 1.0 / 60.0);
            }
        } else if ear.now.awake > 0.0 {
            sampled.heap.fly(&sound, course, song.step);
        }
        sampled.heap.strewn(queue);
        false
    }

    /// All that the shader of a look is told that draws a line, and of which there is this much.
    fn numbers(
        &self,
        line: &Line,
        (look, share): (usize, f32),
        song: &Song<'_>,
        sound: &Sound,
        (window, linear): ([f32; 2], bool),
        inks: [[f32; 4]; 4],
    ) -> Numbers {
        let Line { rect, unit, of } = *line;
        let design = of.design();
        let stands = matches!(design, Some(Playhead::Sand | Playhead::Ridge));
        let mark = mark(design.unwrap_or_default());
        // On whole pixels, or a thin line of one would be a smear on two. A dot is several wide.
        let dot = dots(rect, unit);
        let thick = if look == DOTS { 2.0 * dot[3] * unit } else { unit.round().max(1.0) };
        let down = if stands { FOOT } else { MIDDLE };
        let base = (rect[1] + down * unit - thick / 2.0).round() + thick / 2.0;
        // Far away where there is none.
        let [x, y, w, h] = match of {
            Of::Sample(design, at) => {
                let (thin, tall) = (THIN * unit, mark.tall * unit);
                let mut at = at * rect[2] / unit;
                if design == Playhead::Dots {
                    // On one of them, and not wherever between two the width of the sample has it.
                    at = dot[0] + ((at - dot[0]) / dot[1]).round() * dot[1];
                }
                [rect[0] + at * unit - thin / 2.0, rect[1] + mark.middle * unit - tall / 2.0, thin, tall]
            }
            _ => song.caret.unwrap_or([-1e6, rect[1], 0.0, 0.0]),
        };
        // Under the pointer it is a little larger, and in the hand once more.
        let swell = if h > 0.0 { (h / (mark.tall * unit)).clamp(1.0, 1.3) - 1.0 } else { 0.0 };
        let course = course(line, song);
        let own = match design {
            Some(Playhead::Dots) => dot,
            Some(Playhead::Ridge) => {
                let known = || known::run(&self.known.goal, course.at, self.known.bridged());
                let [from, to, held] = if of.is_sample() { [0.0, course.at.floor() + 1.0, 1.0] } else { known() };
                [from, to, held, 0.0]
            }
            Some(Playhead::Sand) => {
                // A grain is no smaller than a display can show it.
                let side = (1.15 / unit).clamp(0.577, 1.2);
                [side, side / 0.577, 0.0, 0.0]
            }
            Some(Playhead::Prism) => [PRISM * (1.0 + 0.7 * swell), 0.0, 0.0, 0.0],
            Some(Playhead::Mercury) => [DROP * (1.0 + 1.15 * swell), 0.0, 0.0, 0.0],
            Some(Playhead::String) | None => [0.0; 4],
        };
        let row = u32::from(of.is_sample());
        Numbers {
            rect,
            window: [window[0], window[1], unit, f32::from(u8::from(linear))],
            base: [base, thick / 2.0, share, f32::from(u8::from(of == Of::Caret))],
            caret: [
                (x + w / 2.0 - rect[0]) / unit,
                h / 2.0 / unit,
                // On a line in the middle of the slot the caret is as long over it as under it, to the pixel.
                if stands || of == Of::Caret { (base - y - h / 2.0) / unit } else { 0.0 },
                w / 2.0 / unit,
            ],
            sound: [sound.loud, sound.kick, sound.flow as f32, sound.awake],
            song: [course.first, course.steps, if row == 0 { OWN } else { SAMPLE } as f32, (row * ear::ROWS as u32) as f32],
            own,
            inks,
            tones: sound.tones.map(|tone| [tone.half, tone.swing, tone.reach, 0.0]),
        }
    }

    /// Draws one into a pass whose target has `format` and starts at `origin` in the window.
    pub fn draw(&self, pass: &mut g::RenderPass<'_>, format: g::TextureFormat, origin: [f32; 2], number: usize) {
        for laid in self.laid.iter().filter(|laid| laid.line == number) {
            let Made::Ready(painter) = &self.looks[laid.look] else { continue };
            painter.quads.draw(pass, format, origin, laid.slot, &painter.picture);
            let heap = if laid.sample { self.sampled.as_ref().map(|sampled| &sampled.heap) } else { self.heap.as_ref() };
            if laid.look == SAND
                && let Some(grains) = heap.map(Heap::flying).filter(|(_, count)| *count > 0)
            {
                painter.quads.strew(pass, format, origin, laid.slot, &painter.picture, grains);
            }
        }
    }
}

/// How many steps of a song that was made up there are in a point of its sample: as many as in one of the
/// playhead in a window of the usual size. And which of them its caret is at: a little into the chorus.
const SAMPLED: f32 = 0.667;
const SAMPLED_AT: f32 = known::CHORUS + 34.0;

fn course(line: &Line, song: &Song<'_>) -> Course {
    let long = (line.rect[2] / line.unit).max(1.0);
    match line.of {
        Of::Sample(_, share) => Course { first: SAMPLED_AT - share * long * SAMPLED, steps: SAMPLED, at: SAMPLED_AT },
        _ => {
            let steps = STEPS as f32 / long;
            let at = song.caret.map_or(-1e6, |[x, _, w, _]| (x + w / 2.0 - line.rect[0]) / line.unit);
            Course { first: 0.0, steps, at: at * steps }
        }
    }
}

/// Where the dots are: the middle of the first, how far it is from each to the next, the number of the last,
/// and half of how wide each is. All in points, and whole pixels, so that every one looks like the next. What
/// that leaves over is shared by the two ends.
fn dots(rect: [f32; 4], unit: f32) -> [f32; 4] {
    let wide = (2.3 * unit).round().max(2.0);
    let apart = (7.0 * unit).round().max(1.0);
    let last = (rect[2] / apart).floor().max(0.0);
    let left = (rect[0] + (rect[2] - last * apart) / 2.0 - wide / 2.0).round() + wide / 2.0 - rect[0];
    [left / unit, apart / unit, last, wide / 2.0 / unit]
}

/// A number from 0 to 1 that `seed` always gives, on every computer the same: it is counted in whole ones.
fn chance(seed: u32) -> f32 {
    let mut n = seed.wrapping_mul(1_597_334_677) ^ 0x9e37_79b9;
    n = (n ^ (n >> 15)).wrapping_mul(2_246_822_519);
    n = (n ^ (n >> 13)).wrapping_mul(3_266_489_917);
    ((n ^ (n >> 16)) >> 8) as f32 / 16_777_216.0
}

/// What the four are where a cover has no colour: silver, and not as light as each other.
const SILVER: [[f32; 3]; 4] = [[0.74, 0.78, 0.85], [0.86, 0.88, 0.92], [0.96, 0.97, 0.99], [0.78, 0.80, 0.85]];

/// A cover's colour made fit to be lit: half its grey taken out, so that the quarters of one cover differ
/// along the line, its strongest channel raised to full, then a little white, so that a deep blue still
/// shows. What has hardly a colour turns into `silver`.
fn ink(color: u32, silver: [f32; 3]) -> [f32; 4] {
    let channels = channels(color).map(|channel| channel / 255.0);
    let most = channels.iter().fold(0.0f32, |most, channel| most.max(*channel));
    let grey = channels.iter().fold(1.0f32, |least, channel| least.min(*channel));
    let colourful = ((most - grey) / most.max(0.1) / 0.2).min(1.0);
    let raised = channels.map(|channel| (channel - grey * 0.55) / (most - grey * 0.55).max(0.001));
    let [r, g, b] = [0, 1, 2].map(|at| silver[at] + (raised[at] * 0.86 + 0.14 - silver[at]) * colourful);
    [r, g, b, 1.0]
}
