//! Rough glass in front of a live background: a sheet of slats over the whole window, each of whose
//! grains shows another place of the picture than its own. Prism's lamp is seen through it.
//!
//! It is laid in the window's own pixels, by the pass that shows the picture there, for a grain as large
//! as one of the picture's would be coarse and swim. What other glass looks through (a page's pane, the
//! player's bar) is the picture without it.

use super::gpu::{self, Blit, covering};
use rune_gpu as g;

/// How rough it is, and how its slats lie. As it is by default it is smooth.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Rough {
    /// How far a grain looks along its slat, right and down, as shares of the picture, and across it, in
    /// halves of a slat.
    pub along: [f32; 2],
    pub across: f32,
    /// Which slat a place of the picture is on: its shares right and down times the first two, and the third.
    pub slats: [f32; 3],
    /// How much of the glass has grains two pixels wide, and how much lighter or darker than its place one may be.
    pub large: f32,
    pub light: f32,
}

/// How many pixels of the window the grains are different for before they come again, right and down.
const SIDE: u32 = 256;

/// What each grain does, a pixel for a pixel of the window, as rough.wgsl reads it. How far it throws light
/// is near nothing more often than not. Every pixel has a grain of its own, and on them lie those that are two
/// pixels wide, wherever they fell, until `large` of the glass is under one: in rows, as they were at
/// first, they made squares of the light.
fn grains(large: f32) -> Vec<u8> {
    // Marsaglia's xorshift: numbers from 0 to 1, and the same ones every time.
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    let mut chance = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 40) as f32 / 16_777_216.0
    };
    let grain = |chance: &mut dyn FnMut() -> f32| {
        let [a, b, light] = [chance(), chance(), chance()].map(|chance| 2.0 * chance - 1.0);
        [0.5 * (a + b), 0.5 * (a - b), light, 0.0].map(|part| (127.0 * part).round() as i8 as u8)
    };
    let mut pixels: Vec<[u8; 4]> = (0..SIDE * SIDE).map(|_| grain(&mut chance)).collect();
    // They fall on each other as well: of all of it, so many leave the wanted share free.
    let fallen = -(1.0 - large.clamp(0.0, 0.95)).ln() * (SIDE * SIDE) as f32 / 4.0;
    for _ in 0..fallen as usize {
        let [right, down] = [chance(), chance()].map(|at| (at * SIDE as f32) as u32);
        let wide = grain(&mut chance);
        for (x, y) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            pixels[((down + y) % SIDE * SIDE + (right + x) % SIDE) as usize] = wide;
        }
    }
    pixels.into_flattened()
}

impl Rough {
    /// The block as the shader reads it, for a picture of `size` in a `window`, darkened with `dusk`.
    fn floats(self, size: [u32; 2], window: [f32; 2], dusk: [f32; 4]) -> [f32; 16] {
        let Rough { along, across, slats: [right, down, from], light, .. } = self;
        let aside = [right, down].map(|slats| if slats == 0.0 { 0.0 } else { 0.25 * across / slats });
        let [r, g, b, much] = dusk;
        let left = 1.0 - much;
        let share = covering(size, window);
        [along[0], along[1], aside[0], aside[1], right, down, from + 0.5 * (right + down), light * left, r * much, g * much, b * much, left, share[0], share[1], 0.0, 0.0]
    }
}

/// The glass on the graphics card.
pub(crate) struct Sheet {
    quads: Blit,
    grains: g::Texture,
    /// How much of what is in there is under large ones.
    large: Option<f32>,
    /// The picture behind it.
    behind: Option<g::BindGroup>,
}

impl Sheet {
    pub fn new(device: &g::Device) -> Sheet {
        let grains = gpu::written_as(device, "grains", [SIDE; 2], g::TextureFormat::Rgba8Snorm);
        let beside = Some(grains.create_view(&Default::default()));
        let quads = Blit::beside(device, "rough glass", include_str!("rough.wgsl"), size_of::<[f32; 16]>() as u64, beside);
        Sheet { quads, grains, large: None, behind: None }
    }

    /// Makes its shader for what it is drawn into: the window and the layers in it.
    pub fn ready(&mut self, device: &g::Device, formats: [g::TextureFormat; 2], cache: Option<&g::PipelineCache>) {
        self.quads.all_whole_ready(device, formats, cache);
    }

    pub fn put_over(&mut self, device: &g::Device, picture: &g::TextureView) {
        self.behind = Some(self.quads.picture(device, picture));
    }

    pub fn is_over_a_picture(&self) -> bool {
        self.behind.is_some()
    }

    /// Lets the picture go.
    pub fn release(&mut self) {
        self.behind = None;
    }

    /// Before it is drawn: how rough it is over that picture, which is `size` pixels large, in a `window`
    /// that darkens it with `dusk`.
    pub fn tell(&mut self, device: &g::Device, queue: &g::Queue, rough: Rough, size: [u32; 2], window: [f32; 2], dusk: [f32; 4]) {
        if self.large != Some(rough.large) {
            gpu::write(queue, &self.grains, [SIDE; 2], &grains(rough.large));
            self.large = Some(rough.large);
        }
        self.quads.set_window(window);
        queue.write_buffer(self.quads.slot(device, 0), 0, bytemuck::cast_slice(&rough.floats(size, window, dusk)));
    }

    pub fn draw(&self, pass: &mut g::RenderPass<'_>, format: g::TextureFormat, origin: [f32; 2]) {
        if let Some(behind) = &self.behind {
            self.quads.lay(pass, format, origin, 0, behind);
        }
    }
}

/// What `pass` draws, `size` pixels large, as a window of that size shows it through glass as `rough`.
#[cfg(test)]
pub(crate) fn seen_through(card: &rune::render::Gpu, pass: &gpu::Pass, group: &g::BindGroup, size: [u32; 2], rough: Rough) -> Vec<u8> {
    use rune::render::{OFFSCREEN_FORMAT, Offscreen};
    let picture = gpu::Canvas::new(&card.device, "test", size, gpu::PICTURE);
    let mut sheet = Sheet::new(&card.device);
    sheet.ready(&card.device, [OFFSCREEN_FORMAT; 2], None);
    sheet.put_over(&card.device, &picture.view);
    sheet.tell(&card.device, &card.queue, rough, size, size.map(|side| side as f32), [0.0; 4]);
    let off = Offscreen::new(&card.device, size[0], size[1]);
    let mut encoder = card.device.create_command_encoder(&Default::default());
    pass.draw(&mut encoder, &picture.view, group);
    sheet.draw(&mut gpu::begin(&mut encoder, &off.view, g::LoadOp::Clear(g::Color::BLACK)), OFFSCREEN_FORMAT, [0.0; 2]);
    off.copy(&mut encoder);
    card.queue.submit([encoder.finish()]);
    off.read(&card.device)
}

#[cfg(test)]
mod tests {
    use super::gpu::{PICTURE, Pass, Reads};
    use super::*;

    #[test]
    fn the_grains_are_even_and_as_many_of_them_large_as_they_should_be() {
        for large in [0.0, 0.2, 0.45, 0.6] {
            let pixels = grains(large);
            let grain = |right: u32, down: u32| pixels.as_chunks::<4>().0[(down * SIDE + right) as usize];
            let count = (SIDE * SIDE) as f32;
            for part in 0..3 {
                let all = pixels.iter().skip(part).step_by(4).map(|byte| f32::from(*byte as i8) / 127.0);
                let (mean, spread) = (all.clone().sum::<f32>() / count, (all.map(|one| one * one).sum::<f32>() / count).sqrt());
                // Thrown as far one way as the other, and near more often than far.
                let wanted = if part == 2 { 0.577 } else { 0.408 };
                assert!(mean.abs() < 0.015 && (spread - wanted).abs() < 0.012, "{part}: {mean} on average and {spread} from it, {large} of them large");
            }
            // One is large where a pixel beside it is just like it. Some have others on them and show too little.
            let at = |right: u32, down: u32| grain(right % SIDE, down % SIDE);
            let all = || (0..SIDE).flat_map(|down| (0..SIDE).map(move |right| (right, down)));
            let beside = [(1, 0), (SIDE - 1, 0), (0, 1), (0, SIDE - 1)];
            let share = all().filter(|(x, y)| beside.iter().any(|(a, b)| at(x + a, y + b) == at(*x, *y))).count() as f32 / count;
            assert!((share - large).abs() < 0.035, "{share} of the glass is under large grains, not {large}");
            // As many of them begin at an odd place as at an even one.
            let whole: Vec<_> = all().filter(|(x, y)| [(1, 0), (0, 1), (1, 1)].iter().all(|(a, b)| at(x + a, y + b) == at(*x, *y))).collect();
            let even = whole.iter().filter(|(x, y)| x % 2 == 0 && y % 2 == 0).count() as f32 / whole.len().max(1) as f32;
            assert!(large == 0.0 || (0.2..0.3).contains(&even), "{even} of the large grains lie in rows of two");
        }
        assert!(include_str!("rough.wgsl").contains(&format!("const SIDE: u32 = {SIDE}u;")), "the shader has another size for them");
    }

    /// Slats from the upper left to the lower right, every other one green, and a line of red light across
    /// all of them: what is left of both behind rough glass. A seam has to stay as sharp as it was, and the
    /// light has to come out in single specks far from where it is, as far as the glass says and no further.
    #[test]
    fn a_grain_throws_light_along_its_slat_and_never_over_a_seam() {
        let Some(card) = rune::render::Gpu::test_headless() else { return };
        const SIDE: u32 = 512;
        const SLATS: f32 = 4.0;
        // The seams run between the picture's pixels.
        const FROM: f32 = 0.5 + 0.5 * SLATS / SIDE as f32;
        const FAR: f32 = 0.12;
        const LINE: f32 = 0.02;
        let slats = format!(
            "@fragment fn slats(in: Vertex) -> @location(0) vec4f {{
                let at = in.position.xy / {SIDE}.0;
                let odd = abs(floor((at.x - at.y) * {SLATS:?} + {FROM:?})) % 2.0;
                return vec4f(select(0.0, 1.0, abs(at.x + at.y - 1.0) < {LINE:?}), odd, 0.0, 1.0);
            }}"
        );
        let module = gpu::module(&card.device, "test", &[tint_song::shader::PRELUDE, &slats].concat());
        let pass = Pass::new(&card.device, None, "test", &module, "slats", PICTURE, Reads::Nothing);
        let group = pass.group(&card.device, &gpu::uniforms(&card.device, "test", 256), None);
        for large in [0.0, 0.5, 1.0] {
            let rough = Rough { along: [0.5 * FAR; 2], across: 0.45, slats: [SLATS, -SLATS, FROM], large, light: 0.0 };
            let pixels = seen_through(&card, &pass, &group, [SIDE; 2], rough);
            let lit = |x: u32, y: u32| pixels[4 * (y * SIDE + x) as usize] > 127;
            let (mut over, mut beyond, mut thrown, mut far, mut alone) = (0, 0, 0, 0, 0);
            for (x, y) in (0..SIDE).flat_map(|y| (0..SIDE - 1).map(move |x| (x, y))) {
                let [right, down] = [x, y].map(|at| (at as f32 + 0.5) / SIDE as f32);
                let place = (right - down) * SLATS + FROM;
                // The two pixels at a seam may show some of both.
                let seam = (place - place.round()).abs() * SIDE as f32 / SLATS < 1.0;
                // In two of the window's corners a slat is so short that a grain looks past both its ends.
                let short = right.max(1.0 - down).min(down.max(1.0 - right)) < 0.5 * FAR;
                let green = pixels[4 * (y * SIDE + x) as usize + 1] > 127;
                over += usize::from(!seam && !short && green != (place.floor() as i32 % 2 != 0));
                let from = (right + down - 1.0).abs();
                beyond += usize::from(from > FAR + LINE + 0.004 && lit(x, y));
                if (0.5 * FAR + LINE..FAR).contains(&from) {
                    thrown += 1;
                    far += usize::from(lit(x, y));
                    alone += usize::from(lit(x, y) && !lit(x + 1, y));
                }
            }
            assert_eq!((over, beyond), (0, 0), "of {} pixels over a seam, and too far from the light, with {large} of them large", SIDE * SIDE);
            let (share, single) = (far as f32 / thrown as f32, alone as f32 / far as f32);
            assert!(share > 0.04, "{share} of what is far from the light shows some, with {large} of the grains large");
            // Two pixels wide every second has a dark one on its right, and a single one nearly always.
            assert!(single > 0.85 - 0.45 * large, "{single} of those are specks, with {large} of the grains large");
        }
    }

}
