//! What clear glass looks through where the window has a live background: the same picture, as
//! dark as the window has it, held back where it is bright.
//!
//! The backgrounds keep their light under what white words can stand on by themselves, and
//! the toolbar's words don't: they are small, some are at four fifths of white, and a lamp of
//! Beams stands just behind them. Glass dark enough for a lamp would be dark everywhere else,
//! so it is given a picture without one.

use super::frost::{Window, Work};
use super::gpu::{self, Canvas, Given, Pass};
use rune_gpu as g;

/// How far past its edge a piece of glass looks, in points: as far as its rim bends what is
/// behind, and a little for the light it splits.
const REACH: f32 = 20.0;

/// How near to each other two shapes of one piece of glass begin to run together, in points.
pub(crate) const MERGE: f32 = 22.0;

/// The pieces of glass whose outline the shader is told: the toolbar's five and a page's few,
/// twice while one page leaves for another.
const MOST: usize = 12;

/// A piece of clear glass, in the window's pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Glass {
    /// Left, top, width and height.
    pub rect: [f32; 4],
    pub radius: f32,
    /// The pill it runs together with, if there is one.
    pub second: Option<[f32; 4]>,
}

/// `Numbers` in clear.wgsl, float for float.
type Numbers = [[f32; 4]; 3 + 3 * MOST];

/// A picture of a background, which one it is (the number changes when it is drawn again), and
/// its size in pixels.
pub(crate) type Picture<'a> = (&'a g::TextureView, u64, [u32; 2]);

pub(crate) struct Clear {
    pass: Pass,
    held: Option<Held>,
}

/// The picture as it was last held back.
struct Held {
    canvas: Canvas,
    /// Which picture of which background it is and which of the last one, and what it was held
    /// back for.
    of: [(g::TextureView, u64); 2],
    parts: Vec<[u32; 4]>,
    numbers: Numbers,
    buffer: g::Buffer,
    given: g::BindGroup,
}

/// The part of a picture `size` pixels large that a piece of glass at `rect` of the window
/// (left, top, width and height in its pixels) can look at.
fn part(rect: [f32; 4], window: Window, size: [u32; 2]) -> [u32; 4] {
    let span = |side: usize| {
        let (scale, reach) = (size[side] as f32 / window.size[side].max(1) as f32, REACH * window.scale);
        let from = ((rect[side] - reach) * scale).floor().clamp(0.0, size[side] as f32);
        let to = ((rect[side] + rect[side + 2] + reach) * scale).ceil().clamp(from, size[side] as f32);
        (from as u32, (to - from) as u32)
    };
    let ((x, width), (y, height)) = (span(0), span(1));
    [x, y, width, height]
}

fn numbers(glass: &[Glass], window: Window, size: [u32; 2], last: ([u32; 2], f32), dusk: [f32; 4]) -> Numbers {
    let of = |whole: [u32; 2]| [0, 1].map(|side| whole[side] as f32 / size[side].max(1) as f32);
    let ([across, down], [wide, high]) = (of(window.size), of(last.0));
    let mut numbers = [[0.0; 4]; 3 + 3 * MOST];
    numbers[0] = dusk;
    // At an edge the light is let go over a pixel, or over one of the picture's where those are larger.
    numbers[1] = [across, down, glass.len().min(MOST) as f32, across.max(down).max(1.0)];
    numbers[2] = [last.1, wide, high, 0.0];
    for (one, glass) in numbers[3..].as_chunks_mut::<3>().0.iter_mut().zip(glass) {
        let merge = if glass.second.is_some() { MERGE * window.scale } else { 0.0 };
        *one = [glass.rect, glass.second.unwrap_or_default(), [glass.radius, merge, 0.0, 0.0]];
    }
    numbers
}

impl Clear {
    pub fn new(device: &g::Device, cache: Option<&g::PipelineCache>) -> Clear {
        let source = format!("{}\n{}", tint_song::shader::PRELUDE, include_str!("clear.wgsl"));
        let module = gpu::module(device, "clear", &source);
        let given = [(0, Given::Numbers), (1, Given::Cells), (2, Given::Cells)];
        let pass = Pass::given(device, cache, "clear", &module, "clear_fragment", gpu::PICTURE, &given);
        Clear { pass, held: None }
    }

    /// `picture` as this `glass` is given it in a window that darkens it with `dusk`
    /// (`Feed::dusk`). While it takes the place of another, `last` is that one's and how much of
    /// it is still seen. Each picture is held back once.
    pub fn through(
        &mut self,
        f: &mut Work<'_>,
        window: Window,
        picture: Picture<'_>,
        last: Option<(Picture<'_>, f32)>,
        dusk: [f32; 4],
        glass: &[Glass],
    ) -> &g::TextureView {
        let (last, left) = last.unwrap_or((picture, 0.0));
        let size = picture.2;
        let parts: Vec<_> = glass.iter().map(|glass| part(glass.rect, window, size)).filter(|[_, _, width, height]| width * height > 0).collect();
        let numbers = numbers(glass, window, size, (last.2, left), dusk);
        let Clear { pass, held } = self;
        if held.as_ref().is_none_or(|held| held.of[0].0 != *picture.0 || held.of[1].0 != *last.0 || held.canvas.size != size) {
            let canvas = Canvas::new(f.device, "clear", size, gpu::PICTURE);
            let buffer = gpu::uniforms(f.device, "clear", size_of::<Numbers>() as u64);
            let given = pass.with(f.device, [(0, buffer.as_entire_binding()), (1, gpu::seen(picture.0)), (2, gpu::seen(last.0))]);
            let of = [picture, last].map(|(view, ..)| (view.clone(), u64::MAX));
            *held = Some(Held { canvas, of, parts: Vec::new(), numbers: [[f32::NAN; 4]; 3 + 3 * MOST], buffer, given });
        }
        let held = held.as_mut().expect("made above");
        let versions = [picture.1, last.1];
        if [held.of[0].1, held.of[1].1] != versions || held.parts != parts || held.numbers != numbers {
            if held.numbers != numbers {
                f.queue.write_buffer(&held.buffer, 0, bytemuck::cast_slice(&numbers));
            }
            ([held.of[0].1, held.of[1].1], held.parts, held.numbers) = (versions, parts, numbers);
            pass.draw_parts(f.encoder, &held.canvas.view, &held.given, g::LoadOp::Clear(g::Color::BLACK), &held.parts);
        }
        &held.canvas.view
    }

    /// No glass in the window looks at a live background as it is.
    pub fn rest(&mut self) {
        self.held = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_is_the_glass_and_what_its_rim_bends_and_ends_with_the_picture() {
        let window = Window { size: [2000, 1000], scale: 2.0 };
        // A picture with fewer pixels than the window: half of them each way.
        assert_eq!(part([400.0, 200.0, 300.0, 72.0], window, [1000, 500]), [180, 80, 190, 76]);
        assert_eq!(part([0.0, 10.0, 300.0, 72.0], window, [1000, 500]), [0, 0, 170, 61]);
        assert_eq!(part([1900.0, 960.0, 90.0, 40.0], window, [1000, 500]), [930, 460, 70, 40]);
        // One that isn't in the window at all, as in a page that slides away.
        let [.., width, height] = part([2100.0, 200.0, 300.0, 72.0], window, [1000, 500]);
        assert_eq!(width * height, 0);
    }

    #[test]
    fn the_shader_is_told_each_outline_in_the_windows_pixels() {
        let window = Window { size: [2000, 1000], scale: 2.0 };
        let alone = Glass { rect: [20.0, 16.0, 72.0, 72.0], radius: 36.0, second: None };
        let merged = Glass { rect: [800.0, 16.0, 500.0, 72.0], radius: 36.0, second: Some([806.0, 22.0, 160.0, 60.0]) };
        let dusk = [0.1, 0.1, 0.2, 0.3];
        // A third is left of the last background, whose picture is a quarter as large.
        let told = numbers(&[alone, merged], window, [1000, 500], ([250, 125], 0.3), dusk);
        assert_eq!(told[..3], [dusk, [2.0, 2.0, 2.0, 2.0], [0.3, 0.25, 0.25, 0.0]]);
        assert_eq!(told[3..6], [alone.rect, [0.0; 4], [36.0, 0.0, 0.0, 0.0]]);
        assert_eq!(told[6..9], [merged.rect, [806.0, 22.0, 160.0, 60.0], [36.0, 44.0, 0.0, 0.0]]);
        assert_eq!(told[9..], [[0.0; 4]; 3 * (MOST - 2)]);
        // More glass than the shader has room for is left out, not written past its end.
        let many = numbers(&[alone; MOST + 3], window, [2000, 1000], ([2000, 1000], 0.0), dusk);
        assert_eq!(many[1..3], [[1.0, 1.0, MOST as f32, 1.0], [0.0, 1.0, 1.0, 0.0]]);
    }
}
