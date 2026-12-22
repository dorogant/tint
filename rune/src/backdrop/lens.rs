//! The loupe that lies on a chosen word. It shows what is drawn under it, letters and all, a
//! little larger, and bends it toward its rim.

use super::frost::{Window, Work};
use super::gpu::Blit;
use rune_gpu as g;

/// How much larger what lies under its middle is seen.
const LARGER: f32 = 0.26;
/// How far red and blue part from green on the way to its sides.
const PARTED: f32 = 0.012;

/// One loupe, in window pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Lens {
    /// Left, top, width and height.
    pub rect: [f32; 4],
    pub radius: f32,
}

/// `Lens` in lens.wgsl, float for float.
type Numbers = [[f32; 4]; 3];

/// The loupes of a frame, and what draws them.
pub(crate) struct Lenses {
    quads: Blit,
    /// What lies under each of this frame's, once it is drawn that far.
    under: Vec<Option<g::BindGroup>>,
}

impl Lenses {
    pub fn new(device: &g::Device) -> Lenses {
        Lenses { quads: Blit::shaded(device, "lens", include_str!("lens.wgsl"), size_of::<Numbers>() as u64), under: Vec::new() }
    }

    /// Makes the shaders for passes of these formats.
    pub fn ready(&mut self, device: &g::Device, formats: [g::TextureFormat; 2], cache: Option<&g::PipelineCache>) {
        for format in formats {
            self.quads.ready(device, format, cache);
        }
    }

    /// Before the window is drawn: this frame's loupes.
    pub fn prepare(&mut self, f: &mut Work<'_>, window: Window, linear: bool, lenses: &[Lens]) {
        let [width, height] = window.size.map(|side| side as f32);
        self.quads.set_window([width, height]);
        self.under.clear();
        self.under.resize(lenses.len(), None);
        for (number, lens) in lenses.iter().enumerate() {
            let glass = [LARGER, PARTED, 1.0, f32::from(u8::from(linear))];
            let numbers: Numbers = [lens.rect, [width, height, window.scale, lens.radius], glass];
            f.queue.write_buffer(self.quads.slot(f.device, number), 0, bytemuck::cast_slice(&numbers));
        }
    }

    /// Gives one of them what is drawn under it to look at, `drawn` being as large as the window.
    pub fn look(&mut self, device: &g::Device, number: usize, drawn: &g::TextureView) {
        self.under[number] = Some(self.quads.picture(device, drawn));
    }

    /// Draws one into a pass whose target has `format` and starts at `origin` in the window.
    pub fn draw(&self, pass: &mut g::RenderPass<'_>, format: g::TextureFormat, origin: [f32; 2], number: usize) {
        if let Some(under) = &self.under[number] {
            self.quads.draw(pass, format, origin, number, under);
        }
    }

    /// Once the window is drawn: lets go of what lay under them. It is a picture as large as the window,
    /// and a window that is hidden would keep it.
    pub fn done(&mut self) {
        self.under.clear();
    }
}
