//! What is behind frosted glass, small and blurred.
//!
//! `rune-fx` can blur for a pane by itself, in nine passes or eleven. With a
//! sidebar, a page, the toolbar's pills and the bar that came to sixty passes a
//! frame, and was two thirds of what drawing a frame cost. So the window's
//! background is blurred once, in three passes over pictures a quarter of the
//! window's points a side, and everything that stands on it looks through that
//! one. What floats over a page (the bar) has what is under it blurred the same
//! way, for itself alone.
//!
//! On an M3, 60 frames a second of a 1360×860 window at two pixels to the point:
//! Home with a song playing went from 728 to 203 million instructions a second,
//! Now Playing from 682 to 275. In eighteen pictures of the window before and
//! after, a channel differs by 0.5 to 2.3 of 255 on average.

use super::depth::{self, Depth};
use super::Backdrop;
use super::gpu::{self, Blit, Canvas, Part, Pass, Place, Reads};
use super::mesh::{Flow, Meshes};
use crate::model::ArtId;
use rune_gpu as g;

/// Points to a pixel of the small pictures. The blur leaves nothing finer to see.
const COARSE: f32 = 4.0;

/// The blur's sigma in points, which is `rune-fx`'s own.
const BLUR: f32 = 18.0;

/// How many pixels of the small pictures the blur looks at to either side.
const TAPS: usize = 14;

/// How far past a pane's edge its glass looks, in points.
pub(crate) const REACH: f32 = (TAPS as f32 + 1.0) * COARSE;

/// Seconds between two pictures of a background that moves. Blurred this far,
/// nothing in it has gone anywhere in less.
const PACE: f32 = 1.0 / 30.0;

/// Seconds one background takes to give way to another here, about as long as
/// the window fades them for.
const TURN: f32 = 0.4;

/// How much of a new picture is laid over the last one, `step` seconds after that, in a `TURN`.
fn turned(step: f32) -> f32 {
    1.0 - (-10.0 * step).exp()
}

/// What little light comes through is dark, and eight bits leave steps in it.
pub(super) const LIGHT: g::TextureFormat = g::TextureFormat::Rgba16Float;

/// Which background, and which picture of it: it is blurred again when either changes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Of {
    pub kind: Backdrop,
    pub version: u64,
}

/// A window and the glass in it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Window {
    pub size: [u32; 2],
    /// Pixels to the point.
    pub scale: f32,
}

impl Window {
    /// The small pictures' size.
    fn small(self) -> [u32; 2] {
        self.size.map(|side| (side as f32 / (COARSE * self.scale.max(0.5))).ceil().max(1.0) as u32)
    }
}

pub(crate) struct Frost {
    shrink: Pass,
    across: Pass,
    down: Pass,
    soften: Pass,
    /// The window's background, blurred.
    background: Option<Pane>,
    /// And half as blurred, while a page of words shows it, with what it is made from.
    sheer: Option<(Canvas, g::BindGroup)>,
    of: Option<Of>,
    /// Seconds since it was last made, and how many are left of a change of background.
    waited: f32,
    turning: f32,
    under: Vec<Under>,
    gradient: Option<Gradient>,
    /// What lays that over the window, first, and the playing cover's copy over each page that shows it. It is there
    /// before the gradient is: made as somebody chose that, its shaders had the window stand still for 0.4 s.
    quads: Blit,
}

impl Part for Frost {
    fn blit(&mut self) -> &mut Blit {
        &mut self.quads
    }
}

/// What is under a pane that floats, blurred, and where in the window that pane was last.
struct Under {
    pane: Pane,
    rect: [f32; 4],
    /// Nothing has been drawn in it yet: its pane is on its way in and shows the window's
    /// background.
    empty: bool,
    /// Its pane has come to stand on the window's background, with nothing in between.
    level: bool,
    /// How many seconds are left of the turn from the one to the other.
    turning: f32,
    /// A pane of the frame that is being drawn has it.
    taken: bool,
}

/// The window's gradient, in a picture as small as the blurred ones. It has nothing finer
/// in it, and each of its pixels is dear: drawn at the window's own size it cost the
/// graphics chip more than any of the live backgrounds but one.
struct Gradient {
    canvas: Canvas,
    window: Window,
    /// What it was last drawn for, the seconds since, and how many times it has been.
    of: Option<Flow>,
    waited: f32,
    drawn: u64,
    /// How strong it was last said to be laid, 0 to 1. No number until it has been.
    strength: f32,
    /// It and the playing cover's copy, as `Frost::quads` lays them.
    given: g::BindGroup,
    depth: Depth,
}

/// A page the playing cover's copy lies on: left, top, width and height in the window's
/// pixels, and the corner radius.
pub(crate) type Page = ([f32; 4], f32);

/// The three pictures of one blur.
struct Pane {
    window: Window,
    small: Canvas,
    half: Canvas,
    done: Canvas,
    told: g::Buffer,
    written: [f32; 8],
    across: g::BindGroup,
    down: g::BindGroup,
    /// What was read last, as the first pass takes it.
    read: Option<(g::TextureView, g::BindGroup)>,
}

/// The blur's lines in the shader. Each look falls between two pixels and weighs both.
fn taps() -> String {
    let sigma = BLUR / COARSE;
    let weight = |at: usize| (-((at * at) as f32) / (2.0 * sigma * sigma)).exp();
    let pairs = (1..=TAPS).step_by(2).map(|at| {
        let (near, far) = (weight(at), weight(at + 1));
        (at as f32 + far / (near + far), near + far)
    });
    let total = 1.0 + 2.0 * pairs.clone().map(|(_, weight)| weight).sum::<f32>();
    let mut lines = format!("var sum = seen(at) * {:.6};\n", 1.0 / total);
    for (away, weight) in pairs {
        lines += &format!("    sum += (seen(at + along * {away:.6}) + seen(at - along * {away:.6})) * {:.6};\n", weight / total);
    }
    lines + "    return sum;"
}

impl Pane {
    fn new(device: &g::Device, frost: (&Pass, &Pass), window: Window) -> Pane {
        let [small, half, done] = ["frost small", "frost across", "frost"].map(|label| Canvas::new(device, label, window.small(), LIGHT));
        let told = gpu::uniforms(device, "frost", 32);
        let across = frost.0.group(device, &told, Some(&small.view));
        let down = frost.1.group(device, &told, Some(&half.view));
        Pane { window, small, half, done, told, written: [0.0; 8], across, down, read: None }
    }

    /// `held` is the part there is of the picture to be read: left, top, width and height,
    /// in the window's pixels.
    fn numbers(&self, share: f32, linear: bool, held: [u32; 4]) -> [f32; 8] {
        let texel = self.small.size.map(|side| 1.0 / side as f32);
        // To the middle of the last small pixel, for each look weighs two.
        let within = [0, 1].map(|side| {
            let long = self.window.size[side].max(1) as f32;
            let (from, to) = (held[side] as f32 / long, (held[side] + held[side + 2]) as f32 / long);
            let inset = (texel[side] * 0.5).min((to - from) * 0.5);
            (from + inset, to - inset)
        });
        let [(left, right), (top, bottom)] = within;
        [texel[0], texel[1], share, if linear { 1.0 } else { 0.0 }, left, top, right, bottom]
    }

    fn tell(&mut self, queue: &g::Queue, share: f32, linear: bool, held: [u32; 4]) {
        let numbers = self.numbers(share, linear, held);
        if self.written != numbers {
            self.written = numbers;
            queue.write_buffer(&self.told, 0, bytemuck::cast_slice(&numbers));
        }
    }

    /// `view` as the first pass reads it. The one before goes: as large as the window, it would stay for as long as
    /// something here can read it.
    fn reading(&mut self, device: &g::Device, shrink: &Pass, view: &g::TextureView) -> g::BindGroup {
        if let Some((_, given)) = self.read.as_ref().filter(|(known, _)| known == view) {
            return given.clone();
        }
        let given = shrink.group(device, &self.told, Some(view));
        self.read = Some((view.clone(), given.clone()));
        given
    }

    /// The part of the small pictures over `rect` of the window (left, top, width and
    /// height in its pixels), and `more` pixels round that, across and down.
    fn part(&self, rect: [f32; 4], more: [f32; 2]) -> [u32; 4] {
        let [width, height] = self.small.size;
        let (across, down) = (width as f32 / self.window.size[0].max(1) as f32, height as f32 / self.window.size[1].max(1) as f32);
        // One more all round, for the glass reads between pixels.
        let span = |from: f32, long: f32, scale: f32, more: f32, most: u32| {
            let first = (from * scale - more - 1.0).floor().clamp(0.0, most as f32 - 1.0) as u32;
            let last = ((from + long) * scale + more + 1.0).ceil().clamp(first as f32 + 1.0, most as f32) as u32;
            (first, last - first)
        };
        let ((x, w), (y, h)) = (span(rect[0], rect[2], across, more[0], width), span(rect[1], rect[3], down, more[1], height));
        [x, y, w, h]
    }
}

impl Frost {
    pub fn new(device: &g::Device, cache: Option<&g::PipelineCache>) -> Frost {
        let module = gpu::module(device, "frost", &include_str!("frost.wgsl").replace("// TAPS", &taps()));
        // The last is laid over what was there, to come in slowly.
        let wanted = [("shrink_fragment", false), ("across_fragment", false), ("down_fragment", true), ("sheer_fragment", true)];
        let [shrink, across, down, soften] = gpu::at_once(wanted, |(fragment, over)| {
            let made = if over { Pass::over } else { Pass::new };
            made(device, cache, "frost", &module, fragment, LIGHT, Reads::Smoothed)
        });
        Frost {
            shrink,
            across,
            down,
            soften,
            background: None,
            sheer: None,
            of: None,
            waited: 0.0,
            turning: 0.0,
            under: Vec::new(),
            gradient: None,
            quads: Blit::new(device),
        }
    }

    /// The window's background as frosted glass shows it, once there is one.
    pub fn background(&self) -> Option<&g::TextureView> {
        self.background.as_ref().map(|pane| &pane.done.view)
    }

    /// The same half as blurred, for a page of words that asked `follow` for it.
    pub fn sheer(&self) -> Option<&g::TextureView> {
        self.sheer.as_ref().map(|(canvas, _)| &canvas.view)
    }

    /// The window's gradient, which picture of it this is, and its size.
    pub fn gradient(&self) -> Option<(&g::TextureView, u64, [u32; 2])> {
        self.gradient.as_ref().map(|gradient| (&gradient.canvas.view, gradient.drawn, gradient.canvas.size))
    }

    /// `step` seconds on, draws the window's gradient again if it has flowed on and it is time to, to be laid as strong
    /// as is said with it. True while what there is is behind.
    pub fn mesh(
        &mut self,
        f: &mut Work<'_>,
        window: Window,
        (linear, formats): (bool, [g::TextureFormat; 2]),
        (flow, strength): (Flow, f32),
        meshes: &mut Meshes,
        step: f32,
    ) -> bool {
        let new = self.gradient.as_ref().is_none_or(|gradient| gradient.window != window);
        if new {
            let last = self.gradient.take();
            self.gradient = Some(Gradient::new(f, &mut self.quads, last, window, formats));
        }
        let gradient = self.gradient.as_mut().expect("made above");
        if gradient.strength != strength {
            gradient.strength = strength;
            let place = gradient.place().floats(gradient.canvas.size, linear);
            f.queue.write_buffer(self.quads.slot(f.device, 0), 0, bytemuck::cast_slice(&place));
        }
        gradient.waited += step;
        if gradient.of == Some(flow) {
            return false;
        }
        if !new && gradient.waited < PACE - 0.002 {
            return true;
        }
        (gradient.of, gradient.waited) = (Some(flow), 0.0);
        gradient.drawn += 1;
        let [width, height] = window.size.map(|side| side.max(1) as f32);
        let across = gradient.canvas.size[0] as f32;
        meshes.fill(f, &gradient.canvas, [across, height * across / width], flow);
        false
    }

    /// `step` seconds on, gets the copy of the playing cover ready for the pages it lies on.
    /// True while it moves. Without the gradient behind the window there is none.
    pub fn deepen(&mut self, f: &mut Work<'_>, linear: bool, pages: &[Page], playing: Option<(&ArtId, depth::Cover)>, step: f32, still: bool) -> bool {
        let Frost { quads, gradient: Some(Gradient { depth, window, .. }), .. } = self else { return false };
        if pages.is_empty() {
            depth.rest();
            return false;
        }
        for (number, (rect, radius)) in pages.iter().enumerate() {
            let place = Place { rect: *rect, window: window.size.map(|side| side as f32), radius: *radius, strength: 1.0, grain: 1.0, dusk: [0.0; 4] };
            f.queue.write_buffer(quads.slot(f.device, 1 + number), 0, bytemuck::cast_slice(&place.floats(Depth::SIZE, linear)));
        }
        depth.follow(f.queue, playing, step, still)
    }

    /// Fills the window with its gradient, in a pass whose target has `format` and starts at
    /// `origin` in the window.
    pub fn fill(&self, pass: &mut g::RenderPass<'_>, format: g::TextureFormat, origin: [f32; 2]) {
        if let Some(gradient) = &self.gradient {
            self.quads.draw(pass, format, origin, 0, &gradient.given);
        }
    }

    /// Lays the playing cover's copy over a page, by its number, in such a pass.
    pub fn lay(&self, pass: &mut g::RenderPass<'_>, format: g::TextureFormat, origin: [f32; 2], page: usize) {
        if let Some(gradient) = &self.gradient {
            self.quads.draw(pass, format, origin, 1 + page, &gradient.depth.given);
        }
    }

    /// `step` seconds on, blurs the window's background again if it has changed and it is
    /// time to: `view` is its picture, whole and in display values. True while what there is
    /// is behind: one more frame is wanted. `sheer` asks for the one that is half as blurred too.
    #[allow(clippy::too_many_arguments)]
    pub fn follow(&mut self, f: &mut Work<'_>, window: Window, of: Of, view: &g::TextureView, step: f32, still: bool, sheer: bool) -> bool {
        let new = self.background.as_ref().is_none_or(|pane| pane.window != window);
        if new || !sheer {
            self.sheer = None;
        }
        let lacks = sheer && self.sheer.is_none();
        self.waited += step;
        if new || still {
            self.turning = 0.0;
        } else if self.of.is_some_and(|last| last.kind != of.kind) {
            // However long the last one has stood there for.
            (self.turning, self.waited) = (TURN, self.waited.min(PACE));
        }
        if !new && !lacks && self.turning <= 0.0 && self.of == Some(of) {
            return false;
        }
        if !new && !lacks && self.waited < PACE - 0.002 {
            return true;
        }
        // A turn ends with whole pictures. What moves is a tenth of a second behind until then, and a background whose
        // shaders had to be made first is still on its way in: it catches up over the last few and not in one.
        self.turning = (self.turning - self.waited).max(0.0);
        let share = turned(self.waited).max((1.0 - self.turning / TURN).powi(3));
        (self.waited, self.of) = (0.0, Some(of));
        let Frost { shrink, across, down, soften, background, sheer: softened, .. } = self;
        if new {
            *background = Some(Pane::new(f.device, (&*across, &*down), window));
        }
        let pane = background.as_mut().expect("made above");
        let held = [0, 0, window.size[0], window.size[1]];
        if lacks {
            // It goes on from the last background, which `small` still has, as the rest of the glass does. Out of
            // nothing the pane that words lie on was black for a moment when a live background followed the gradient.
            let (canvas, told) = (Canvas::new(f.device, "sheer", pane.small.size, LIGHT), gpu::uniforms(f.device, "frost", 32));
            f.queue.write_buffer(&told, 0, bytemuck::cast_slice(&pane.numbers(1.0, false, held)));
            let last = soften.group(f.device, &told, Some(&pane.small.view));
            soften.draw_on(f.encoder, &canvas.view, &last, g::LoadOp::Clear(g::Color::BLACK), None);
            *softened = Some((canvas, soften.group(f.device, &pane.told, Some(&pane.small.view))));
        }
        pane.tell(f.queue, share, false, held);
        let read = pane.reading(f.device, shrink, view);
        shrink.draw(f.encoder, &pane.small.view, &read);
        across.draw(f.encoder, &pane.half.view, &pane.across);
        let load = if new { g::LoadOp::Clear(g::Color::BLACK) } else { g::LoadOp::Load };
        down.draw_on(f.encoder, &pane.done.view, &pane.down, load, None);
        if let Some((canvas, given)) = softened {
            soften.draw_on(f.encoder, &canvas.view, given, g::LoadOp::Load, None);
        }
        self.turning > 0.0
    }

    /// Which pictures are those of the floating pane at `rect`: the ones it had in the last frame,
    /// there or wherever it was then, or new ones. Each has its own: what the passes are told is
    /// told before the first of the frame's, and would be told over.
    fn floating(&mut self, device: &g::Device, window: Window, rect: [f32; 4]) -> usize {
        let Frost { across, down, under, .. } = self;
        let free = |one: &Under| !one.taken && one.pane.window == window;
        let as_large = |one: &Under| (2..4).all(|side| (one.rect[side] - rect[side]).abs() < 1.0);
        let same = under.iter().position(|one| free(one) && one.rect == rect);
        let at = same.or_else(|| under.iter().position(|one| free(one) && as_large(one))).unwrap_or_else(|| {
            let pane = Pane::new(device, (&*across, &*down), window);
            under.push(Under { pane, rect, empty: true, level: false, turning: 0.0, taken: false });
            under.len() - 1
        });
        (under[at].rect, under[at].taken) = (rect, true);
        at
    }

    /// What is drawn in the window so far, blurred under a pane that floats at `rect` of it.
    /// Called between passes, `step` seconds after the last frame's. With motion off (`still`)
    /// it is all there at once.
    pub fn under(&mut self, f: &mut Work<'_>, window: Window, drawn: &Drawn<'_>, rect: [f32; 4], step: f32, still: bool) -> &g::TextureView {
        let own = self.floating(f.device, window, rect);
        let Frost { shrink, across, down, under, background, .. } = self;
        let Under { pane, empty, level, turning, .. } = &mut under[own];
        let (clear, load, reach) = (g::LoadOp::Clear(g::Color::BLACK), g::LoadOp::Load, TAPS as f32);
        let part = pane.part(rect, [0.0; 2]);
        if std::mem::take(level) {
            *turning = TURN;
        }
        // One that has faded in goes on from the window's background, which it showed until now.
        if std::mem::take(empty) && *turning > 0.0 && let Some(background) = background {
            down.draw_on(f.encoder, &pane.done.view, &background.down, clear, Some(part));
        }
        *turning = if still { 0.0 } else { (*turning - step).max(0.0) };
        pane.tell(f.queue, if *turning > 0.0 { turned(step) } else { 1.0 }, drawn.linear, drawn.held);
        let read = pane.reading(f.device, shrink, drawn.view);
        shrink.draw_on(f.encoder, &pane.small.view, &read, clear, Some(pane.part(rect, [reach, reach])));
        across.draw_on(f.encoder, &pane.half.view, &pane.across, clear, Some(pane.part(rect, [0.0, reach])));
        down.draw_on(f.encoder, &pane.done.view, &pane.down, load, Some(part));
        &pane.done.view
    }

    /// What a pane at `rect` that stands on the window's background shows: that, and where it
    /// floated until now what was under it then, which turns to that.
    pub fn level(&mut self, f: &mut Work<'_>, rect: [f32; 4], step: f32, still: bool) -> Option<&g::TextureView> {
        let Frost { down, under, background, .. } = self;
        let background = background.as_ref()?;
        let own = under.iter_mut().find(|one| !one.taken && !one.empty && one.rect == rect && one.pane.window == background.window);
        let Some(Under { pane, level, turning, taken, .. }) = own.filter(|_| !still) else { return Some(&background.done.view) };
        *turning = if std::mem::replace(level, true) { *turning - step } else { TURN };
        if *turning <= 0.0 {
            return Some(&background.done.view);
        }
        *taken = true;
        let ([width, height], part) = (pane.window.size, pane.part(rect, [0.0; 2]));
        pane.tell(f.queue, turned(step), false, [0, 0, width, height]);
        let given = down.group(f.device, &pane.told, Some(&background.half.view));
        down.draw_on(f.encoder, &pane.done.view, &given, g::LoadOp::Load, Some(part));
        Some(&pane.done.view)
    }

    /// What a pane that floats at `rect` shows while it fades: it is drawn apart from the window
    /// then, and has nothing under it. On its way out that is what was under it last, and on its
    /// way in the window's background. It was the background both ways, and where covers lay
    /// under the bar its glass changed colour in one frame as Now Playing opened, and again
    /// two thirds of a second after it was closed.
    pub fn apart(&mut self, device: &g::Device, window: Window, rect: [f32; 4]) -> Option<&g::TextureView> {
        let own = self.floating(device, window, rect);
        if self.under[own].empty {
            self.under[own].turning = TURN;
            return self.background();
        }
        Some(&self.under[own].pane.done.view)
    }

    /// The window rests: whoever drew what was read here is letting go of it, and so must this.
    /// The small pictures made from it stay, and are what a window that comes back has behind
    /// its panes at once.
    pub fn rest(&mut self) {
        let floating = self.under.iter_mut().map(|one| &mut one.pane);
        self.background.iter_mut().chain(floating).for_each(|pane| pane.read = None);
    }

    /// The frame is drawn, with the window's gradient behind it or not. True while a pane that
    /// has landed still turns to what is under it.
    pub fn done(&mut self, gradient: bool) -> bool {
        self.under.retain_mut(|one| std::mem::take(&mut one.taken));
        if !gradient {
            self.gradient = None;
        }
        self.under.iter().any(|one| !one.empty && one.turning > 0.0)
    }
}

/// The window as far as it is drawn, in a picture of its size.
pub(crate) struct Drawn<'a> {
    pub view: &'a g::TextureView,
    /// It holds linear light, not display values.
    pub linear: bool,
    /// The part of it that was copied: left, top, width and height. The rest is some
    /// other frame's.
    pub held: [u32; 4],
}

/// What a frame draws with.
pub(crate) struct Work<'a> {
    pub device: &'a g::Device,
    pub queue: &'a g::Queue,
    pub encoder: &'a mut g::CommandEncoder,
    pub cache: Option<&'a g::PipelineCache>,
}

impl Gradient {
    /// `last` is the one of a window of another size.
    fn new(f: &mut Work<'_>, quads: &mut Blit, last: Option<Gradient>, window: Window, formats: [g::TextureFormat; 2]) -> Gradient {
        let (depth, drawn) = last.map_or_else(|| (Depth::new(f.device, quads), 0), |last| (last.depth, last.drawn));
        let canvas = Canvas::new(f.device, "gradient", window.small(), LIGHT);
        // They are on their way for as long as the window is new. Laid without them it would have nothing behind it.
        quads.all_ready(f.device, formats, f.cache);
        quads.set_window(window.size.map(|side| side.max(1) as f32));
        let given = quads.picture(f.device, &canvas.view);
        Gradient { canvas, window, of: None, waited: 0.0, drawn, strength: f32::NAN, given, depth }
    }

    /// All over the window. Its last row of pixels may reach past the window's end.
    fn place(&self) -> Place {
        let window = self.window.size.map(|side| side.max(1) as f32);
        let [across, down] = self.canvas.size.map(|side| side as f32);
        let rect = [0.0, 0.0, window[0], down * window[0] / across];
        Place { rect, window, radius: 0.0, strength: self.strength, grain: 1.0, dusk: [0.0; 4] }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_blur_keeps_the_light_it_is_given_and_ends_where_it_says() {
        let lines = taps();
        // The last number of each line is a weight; all but the first count twice.
        let weights: Vec<f32> = lines
            .lines()
            .filter_map(|line| line.trim_end_matches(';').rsplit_once("* "))
            .map(|(_, weight)| weight.parse().expect("a weight"))
            .collect();
        assert_eq!(weights.len(), 1 + TAPS / 2);
        let sum = weights[0] + 2.0 * weights[1..].iter().sum::<f32>();
        assert!((sum - 1.0).abs() < 1e-4, "{sum}");
        assert!(weights[1..].windows(2).all(|pair| pair[0] > pair[1]), "nearer weighs more: {weights:?}");
        // What is past its reach would have weighed next to nothing.
        assert!(weights[TAPS / 2] < 0.005);
        let furthest = lines.lines().rev().find(|line| line.contains("along")).expect("a look away");
        assert!(furthest.contains("along * 13."), "{furthest}");
    }

    /// The background gets another picture with every size of the window, every page that covers
    /// it and every kind. Up to eight that had gone were kept by what had read them, 30 MB on a
    /// Retina display after three visits to Now Playing.
    #[test]
    fn a_picture_is_kept_no_longer_than_it_is_behind_the_window() {
        let Some(card) = rune::render::Gpu::test_headless() else { return };
        let (device, queue) = (&card.device, &card.queue);
        let (mut frost, window) = (Frost::new(device, None), Window { size: [64, 48], scale: 1.0 });
        for version in 0..3 {
            let picture = Canvas::new(device, "background", [64, 48], gpu::PICTURE);
            let mut encoder = device.create_command_encoder(&Default::default());
            let mut work = Work { device, queue, encoder: &mut encoder, cache: None };
            frost.follow(&mut work, window, Of { kind: Backdrop::Fluid, version }, &picture.view, 1.0, false, version == 1);
            assert_eq!(frost.sheer().is_some(), version == 1, "the one for a page of words is there while one is");
            queue.submit([encoder.finish()]);
            let read = &frost.background.as_ref().expect("it was blurred").read;
            assert!(read.as_ref().is_some_and(|(known, _)| *known == picture.view), "an older picture is kept");
        }
        frost.rest();
        assert!(frost.background.as_ref().is_some_and(|pane| pane.read.is_none()), "one is kept for a window that rests");
    }

    #[test]
    fn a_small_picture_covers_its_window_at_every_scale() {
        assert_eq!(Window { size: [2720, 1720], scale: 2.0 }.small(), [340, 215]);
        assert_eq!(Window { size: [1360, 860], scale: 1.0 }.small(), [340, 215]);
        assert_eq!(Window { size: [1700, 1075], scale: 1.25 }.small(), [340, 215]);
        assert_eq!(Window { size: [1, 1], scale: 2.0 }.small(), [1, 1]);
    }
}
