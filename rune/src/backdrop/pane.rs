//! The plain glass of a window's large panes: its page, its sidebar, its bar.
//!
//! `rune-fx`'s lens draws glass of any kind: it bends, splits and lights what is behind it,
//! and works all of that out for every pixel, also where nothing is bent, split or lit. The
//! panes cover nine tenths of a window, and as lenses they were a third of what a picture of
//! Home cost the graphics chip. Here each pixel is one look at the picture behind, which is
//! blurred already, and three multiplications a channel.

use super::frost::Window;
use super::gpu::{self, Blit};
use rune::render::unpack_fade;
use rune_gpu as g;

/// The least and the most a channel can be in a blurred picture: `down_fragment` in
/// frost.wgsl keeps 0.68 of what is there and adds 0.11, `sheer_fragment` begins at 0.07.
const BEHIND: (f32, f32) = (0.06, 0.80);

/// How much of the light glass lets through, which is `rune-fx`'s too.
const THROUGH: f32 = 0.96;

/// How dark the shadow round a pane is.
pub(crate) const SHADOW: f32 = 0.25;

/// One pane, in window pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Pane {
    /// Left, top, width and height.
    pub rect: [f32; 4],
    pub radius: f32,
    /// Left, top, right and bottom of what may be drawn, and the corner radius of that.
    pub clip: [f32; 4],
    pub cut: f32,
    /// The colour it is veiled with, as the display takes it, and how much of that there is.
    pub color: [f32; 3],
    pub veil: f32,
    /// It looks through nothing: it only darkens what it is drawn over.
    pub film: bool,
    /// How dark the shadow round it is (`SHADOW`).
    pub shadow: f32,
}

/// `Pane` in pane.wgsl, float for float.
type Numbers = [[f32; 4]; 7];

/// How the rectangle ends that something is cut to.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Cut {
    /// Its corner radius in pixels.
    pub round: f32,
    /// Over how many pixels it fades out toward its left, top, right and bottom, none where that edge is sharp,
    /// and how many of those lie past the edge.
    pub soft: [f32; 4],
    pub past: [f32; 4],
}

impl Cut {
    /// From the four words Rune tells it with (`fade` in its `clip.wgsl`). None where its corners differ from each
    /// other, or an edge fades by another curve than Rune's own: no shader here draws that.
    pub fn of(fade: [u32; 4]) -> Option<Cut> {
        /// Set in the last word when it holds the four corners one by one, and in the third for each edge that has a
        /// curve of its own.
        const EACH: u32 = 0x6000_0000;
        const CURVED: u32 = 0x8080_8080;
        let round = f32::from_bits(fade[3]);
        let (wide, past) = unpack_fade(fade);
        // A straight ramp is told as less than nothing, and so is Apple's continuous corner.
        let plain = fade[3] & EACH != EACH && round >= 0.0 && fade[2] & CURVED == 0 && wide.iter().all(|wide| *wide >= 0.0);
        // An edge that has all of it past itself is a sharp one.
        let soft = [0, 1, 2, 3].map(|edge| if past[edge] < 1.0 { wide[edge] } else { 0.0 });
        plain.then(|| Cut { round, soft, past: [0, 1, 2, 3].map(|edge| soft[edge] * past[edge]) })
    }

    /// The corner radius, if no edge of it fades.
    pub fn sharp(self) -> Option<f32> {
        (self.soft == [0.0; 4]).then_some(self.round)
    }
}

/// A channel as the display takes it, from 0 to 1, as light.
pub(super) fn decoded(channel: f32) -> f32 {
    if channel <= 0.04045 { channel / 12.92 } else { ((channel + 0.055) / 1.055).powf(2.4) }
}

pub(super) fn encoded(light: f32) -> f32 {
    if light <= 0.003_130_8 { light * 12.92 } else { 1.055 * light.powf(1.0 / 2.4) - 0.055 }
}

/// What a pane of `veil` makes of a channel behind it, as the frame blends it: the two are
/// mixed as light. `linear` when the frame blends in light too.
fn made(behind: f32, color: f32, veil: f32, linear: bool) -> f32 {
    let light = (decoded(behind) * (1.0 - veil) + decoded(color) * veil) * THROUGH;
    if linear { light } else { encoded(light) }
}

/// `made` as a polynomial of `behind`: through it at the four places in `BEHIND` that leave the
/// least between them, which is a third of one of eight bits' steps.
fn fitted(color: f32, veil: f32, linear: bool) -> [f32; 4] {
    let (from, to) = BEHIND;
    let at = [1.0f32, 3.0, 5.0, 7.0].map(|eighth| (from + to) / 2.0 + (to - from) / 2.0 * (eighth * std::f32::consts::FRAC_PI_8).cos());
    let mut rise = at.map(|behind| made(behind, color, veil, linear));
    // Newton's differences, then the same curve by the powers of `behind`.
    for order in 1..4 {
        for one in (order..4).rev() {
            rise[one] = (rise[one] - rise[one - 1]) / (at[one] - at[one - order]);
        }
    }
    let mut powers = [rise[3], 0.0, 0.0, 0.0];
    for one in (0..3).rev() {
        for power in (1..4).rev() {
            powers[power] = powers[power - 1] - powers[power] * at[one];
        }
        powers[0] = rise[one] - powers[0] * at[one];
    }
    powers
}

impl Pane {
    /// The pixels of it that are drawn.
    pub fn area(&self) -> f32 {
        let span = |side: usize| ((self.rect[side] + self.rect[side + 2]).min(self.clip[side + 2]) - self.rect[side].max(self.clip[side])).max(0.0);
        span(0) * span(1)
    }

    /// The part of the window, in whole pixels, of which nothing shows through it: left, top,
    /// right and bottom. Its rounded corners are left out, and with them a little of each side.
    pub fn hides(&self) -> Option<[u32; 4]> {
        let corner = self.radius.max(self.cut) * (1.0 - std::f32::consts::FRAC_1_SQRT_2) + 1.0;
        let from = [0, 1].map(|side| (self.rect[side].max(self.clip[side]) + corner).ceil().max(0.0) as u32);
        let to = [0, 1].map(|side| ((self.rect[side] + self.rect[side + 2]).min(self.clip[side + 2]) - corner).floor().max(0.0) as u32);
        (!self.film && from[0] < to[0] && from[1] < to[1]).then_some([from[0], from[1], to[0], to[1]])
    }

    fn numbers(self, window: Window, linear: bool) -> Numbers {
        let [width, height] = window.size.map(|side| side as f32);
        let mut shown = [[0.0; 4]; 4];
        for (channel, color) in self.color.into_iter().enumerate() {
            let powers = if self.film { [if linear { decoded(color) } else { color }, 0.0, 0.0, 0.0] } else { fitted(color, self.veil, linear) };
            for (row, power) in shown.iter_mut().zip(powers) {
                row[channel] = power;
            }
        }
        (shown[0][3], shown[1][3], shown[2][3]) = (if self.film { self.veil } else { 1.0 }, self.shadow, self.cut);
        let [a, b, c, d] = shown;
        [self.rect, [width, height, self.radius, window.scale], self.clip, a, b, c, d]
    }
}

/// What is left of a window of `size` pixels round `hidden` parts of it (left, top, right and
/// bottom), as rectangles that don't overlap: left, top, width and height.
pub(crate) fn round(size: [u32; 2], hidden: &[[u32; 4]]) -> Vec<[u32; 4]> {
    let mut rows: Vec<u32> = hidden.iter().flat_map(|part| [part[1], part[3]]).chain([0, size[1]]).map(|y| y.min(size[1])).collect();
    rows.sort_unstable();
    rows.dedup();
    let mut left = Vec::new();
    for row in rows.windows(2) {
        let mut across: Vec<[u32; 2]> = hidden.iter().filter(|part| part[1] <= row[0] && part[3] >= row[1]).map(|part| [part[0], part[2]]).collect();
        across.sort_unstable();
        let mut from = 0;
        for [start, end] in across.into_iter().chain([[size[0]; 2]]) {
            if start.min(size[0]) > from {
                left.push([from, row[0], start.min(size[0]) - from, row[1] - row[0]]);
            }
            from = from.max(end);
        }
    }
    left
}

/// What two rectangles have in common, each left, top, width and height.
pub(crate) fn shared(a: [u32; 4], b: [u32; 4]) -> Option<[u32; 4]> {
    let [x, y] = [0, 1].map(|side| a[side].max(b[side]));
    let [right, bottom] = [0, 1].map(|side| (a[side] + a[side + 2]).min(b[side] + b[side + 2]));
    (right > x && bottom > y).then(|| [x, y, right - x, bottom - y])
}

/// The panes of a frame, and what draws them.
pub(crate) struct Panes {
    quads: Blit,
    /// What a film is given to look at, since the shader looks.
    nothing: g::TextureView,
    /// The pictures lately looked through, as the shader takes them.
    known: Vec<(g::TextureView, g::BindGroup)>,
    /// What each pane of this frame looks through, one of `known`.
    through: Vec<usize>,
    written: Vec<Numbers>,
}

impl Panes {
    pub fn new(device: &g::Device, encoder: &mut g::CommandEncoder) -> Panes {
        let quads = Blit::shaded(device, "pane", include_str!("pane.wgsl"), size_of::<Numbers>() as u64);
        let nothing = gpu::pixel(device, encoder, "nothing", g::Color::TRANSPARENT);
        Panes { quads, nothing, known: Vec::new(), through: Vec::new(), written: Vec::new() }
    }

    /// Makes the shaders for passes of these formats.
    pub fn ready(&mut self, device: &g::Device, formats: [g::TextureFormat; 2], cache: Option<&g::PipelineCache>) {
        self.quads.all_ready(device, formats, cache);
    }

    /// Before the window is drawn: this frame's panes.
    pub fn prepare(&mut self, f: &mut super::frost::Work<'_>, window: Window, linear: bool, panes: &[Pane]) {
        self.quads.set_window(window.size.map(|side| side as f32));
        // Each picture that is drawn again and again stays known; ones of a window that has
        // been given new ones don't pile up.
        if self.known.len() > 8 {
            self.known.clear();
        }
        self.through.clear();
        if panes.is_empty() {
            return;
        }
        self.written.resize(self.written.len().max(panes.len()), [[f32::NAN; 4]; 7]);
        for (number, pane) in panes.iter().enumerate() {
            let numbers = pane.numbers(window, linear);
            if self.written[number] != numbers {
                self.written[number] = numbers;
                f.queue.write_buffer(self.quads.slot(f.device, number), 0, bytemuck::cast_slice(&numbers));
            }
            let nothing = self.nothing.clone();
            self.through.push(0);
            self.look(f.device, number, &nothing);
        }
    }

    /// Gives a pane of this frame what is behind it, blurred, to look through.
    pub fn look(&mut self, device: &g::Device, number: usize, through: &g::TextureView) {
        let Panes { quads, known, .. } = self;
        let found = known.iter().position(|(view, _)| view == through).unwrap_or_else(|| {
            known.push((through.clone(), quads.picture(device, through)));
            known.len() - 1
        });
        self.through[number] = found;
    }

    /// Draws a pane into a pass whose target has `format` and starts at `origin` in the window.
    pub fn draw(&self, pass: &mut g::RenderPass<'_>, format: g::TextureFormat, origin: [f32; 2], number: usize) {
        self.quads.draw(pass, format, origin, number, &self.known[self.through[number]].1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::render::pack_fade;

    #[test]
    fn a_pane_shows_what_the_lens_would() {
        let mut most = 0.0f32;
        for veil in (0..=19).map(|part| part as f32 * 0.05) {
            for color in [0x10, 0x13, 0x1a].map(|channel| channel as f32 / 255.0) {
                for linear in [false, true] {
                    let powers = fitted(color, veil, linear);
                    for behind in (0..=68).map(|step| 0.11 + step as f32 * 0.01) {
                        let shown = powers.iter().rev().fold(0.0, |sum, power| sum * behind + power);
                        // In light, a step is as wide as the eye takes it to be there.
                        let wanted = made(behind, color, veil, false);
                        let shown = if linear { encoded(shown) } else { shown };
                        most = most.max((shown - wanted).abs());
                    }
                }
            }
        }
        assert!(most * 255.0 < 0.75, "a channel is off by {} steps", most * 255.0);
    }

    #[test]
    fn a_cut_is_read_from_rune_s_words_unless_its_corners_differ() {
        assert_eq!(Cut::of([0; 4]), Some(Cut::default()));
        let round = Cut { round: 22.5, ..Cut::default() };
        assert_eq!(Cut::of([0, 0, 0, 22.5f32.to_bits()]), Some(round));
        assert_eq!(round.sharp(), Some(22.5));
        // A strip that fades over 24 pixels to its left, a third of which the page it lies in cuts off, and over 32 to
        // its right. The page ends it before it would begin to fade below.
        let words = pack_fade([24.0, 0.0, 32.0, 8.0], [10.0, 0.0, 410.0, 300.0], [18.0, 0.0, 410.0, 260.0]);
        let strip = Cut::of([words[0], words[1], words[2], 12.0f32.to_bits()]).expect("nothing in it is odd");
        assert_eq!((strip.round, strip.soft), (12.0, [24.0, 0.0, 32.0, 0.0]));
        assert!((strip.past[0] - 8.0).abs() < 0.1 && strip.past[1..] == [0.0; 3], "{strip:?}");
        assert_eq!(strip.sharp(), None);
        // Apple's continuous corner, four corners by their sevens of bits, a straight ramp, and an edge with a curve
        // of its own.
        let ramp = pack_fade([-24.0, 0.0, 0.0, 0.0], [0.0; 4], [0.0; 4]);
        for other in [[0, 0, 0, (-22.5f32).to_bits()], [0, 0, 0, 0x6000_0000 | 0x2d], ramp, [words[0], words[1], 0x80, 0]] {
            assert_eq!(Cut::of(other), None, "{other:x?}");
        }
    }

    #[test]
    fn a_window_is_whole_round_what_its_panes_hide() {
        let size = [48u32, 30];
        let some = [[2, 4, 12, 26], [14, 4, 46, 26], [4, 22, 40, 28], [0, 0, 48, 3], [10, 10, 60, 40]];
        for which in 0..1u32 << some.len() {
            let hidden: Vec<_> = (0..some.len()).filter(|at| which >> at & 1 == 1).map(|at| some[at]).collect();
            let mut drawn = vec![0; (size[0] * size[1]) as usize];
            for [x, y, width, height] in round(size, &hidden) {
                assert!(width > 0 && height > 0 && x + width <= size[0] && y + height <= size[1]);
                (y..y + height).for_each(|y| (x..x + width).for_each(|x| drawn[(y * size[0] + x) as usize] += 1));
            }
            for (at, times) in drawn.into_iter().enumerate() {
                let (x, y) = (at as u32 % size[0], at as u32 / size[0]);
                let under = hidden.iter().any(|&[left, top, right, bottom]| (left..right).contains(&x) && (top..bottom).contains(&y));
                assert_eq!(times, u32::from(!under), "at {x}, {y} round {hidden:?}");
            }
        }
        assert_eq!(shared([2, 4, 10, 10], [8, 0, 40, 9]), Some([8, 4, 4, 5]));
        assert_eq!(shared([2, 4, 10, 10], [12, 4, 40, 9]), None);
        assert_eq!(round(size, &[]), [[0, 0, 48, 30]]);
        assert_eq!(round(size, &[[0, 0, 48, 30]]), Vec::<[u32; 4]>::new());
    }

    #[test]
    fn a_pane_hides_what_is_inside_its_corners_and_a_film_nothing() {
        let pane = Pane { rect: [10.5, 20.0, 300.0, 200.0], radius: 20.0, clip: [0.0, 0.0, 200.0, 600.0], cut: 0.0, color: [0.1; 3], veil: 0.2, film: false, shadow: SHADOW };
        // A corner of 20 pixels reaches 5.9 of them in from both its sides.
        assert_eq!(pane.hides(), Some([18, 27, 193, 213]));
        assert_eq!(Pane { film: true, ..pane }.hides(), None);
        assert_eq!(Pane { clip: [0.0, 0.0, 5.0, 5.0], ..pane }.hides(), None);
    }

    #[test]
    fn a_film_is_its_veil_and_looks_through_nothing() {
        let window = Window { size: [1000, 600], scale: 2.0 };
        let pane = Pane { rect: [10.0, 20.0, 300.0, 200.0], radius: 24.0, clip: [0.0, 0.0, 1000.0, 600.0], cut: 12.0, color: [0.1, 0.2, 0.3], veil: 0.2, film: true, shadow: 0.1 };
        let numbers = pane.numbers(window, false);
        assert_eq!(numbers[..3], [[10.0, 20.0, 300.0, 200.0], [1000.0, 600.0, 24.0, 2.0], [0.0, 0.0, 1000.0, 600.0]]);
        assert_eq!(numbers[3], [0.1, 0.2, 0.3, 0.2]);
        assert_eq!(numbers[4..], [[0.0, 0.0, 0.0, 0.1], [0.0, 0.0, 0.0, 12.0], [0.0; 4]]);
        // A pane that looks through something hides all of what it is drawn over.
        assert_eq!(Pane { film: false, ..pane }.numbers(window, false)[3][3], 1.0);
    }
}
