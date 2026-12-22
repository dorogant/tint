//! Highway: a road across the back of a rainy night, seen through the same wet
//! pane as Rain. The street is drawn sharp, in light far above white, then put
//! out of focus twice over, and the pane goes over the three: mist shows the
//! soft picture and each drop the sharp one, upside down. Its motion and its
//! shaders are in `tint-song`; the passes and what they keep are here.

use super::gpu::{self, Canvas, Given, Gone, Pass, Sizes, seen, through};
use crate::app::Tint;
use rune::compose::Frame;
use rune_gpu as g;
use tint_song::{BackgroundAnimator, BackgroundConfiguration, DefocusUniforms, HighwayScene, HighwayUniforms, RainPaneUniforms, shader};

/// The street's pictures hold light far above white: a head lamp is 22 where a wall is 0.01.
const LIGHT: g::TextureFormat = g::TextureFormat::Rgba16Float;
/// The street sharp and out of focus are each kept at three sizes, as on the Mac.
const SIZES: u32 = 3;
/// A street this many seconds old still does: it is drawn for every other frame
/// of 60 while the pane over it moves in each, as on the Mac.
const FRESH: f64 = 0.025;

/// Which of the street's three shaders a step runs.
#[derive(Clone, Copy)]
enum Step {
    Street,
    Halve,
    Defocus,
}

pub(crate) struct Highway {
    street: Pass,
    halve: Pass,
    defocus: Pass,
    pane: Pass,
    /// The numbers of the street, the near blur, the far blur and the pane.
    numbers: [g::Buffer; 4],
    sampler: g::Sampler,
    kept: Option<Street>,
}

/// The street's pictures for a finished picture of one size: 8.6 MB of light in
/// a window of 1539x975, so they go when nothing shows the kind.
struct Street {
    picture: [u32; 2],
    /// What draws the street, in order: the shader, what it draws into, what it is given.
    steps: Vec<(Step, g::TextureView, g::BindGroup)>,
    pane: g::BindGroup,
    /// The moment and the settings it was last drawn for.
    drawn: Option<(f64, BackgroundConfiguration)>,
}

impl Highway {
    pub fn new(device: &g::Device, cache: Option<&g::PipelineCache>, gone: Gone<'_>) -> Option<Highway> {
        let module = gpu::module(device, "highway", &shader::highway());
        // The shader's own numbering: the street's numbers at 0, a blur's at 1 with
        // the picture it reads at 2, the sampler at 3, the pane's numbers at 4 and
        // the street sharp, soft and as a glow after them.
        let through_drops = &[(3, Given::Sampler), (4, Given::Numbers), (5, Given::Picture), (6, Given::Picture), (7, Given::Picture)];
        let [street, halve, defocus, pane] = Pass::all(device, cache, &module, [
            ("highway street", shader::HIGHWAY_FRAGMENT, LIGHT, &[(0, Given::Numbers)]),
            ("highway halve", shader::HALVE_FRAGMENT, LIGHT, &[(2, Given::Picture), (3, Given::Sampler)]),
            ("highway defocus", shader::DEFOCUS_FRAGMENT, LIGHT, &[(1, Given::Numbers), (2, Given::Picture), (3, Given::Sampler)]),
            ("highway pane", shader::HIGHWAY_PANE_FRAGMENT, gpu::PICTURE, through_drops),
        ], gone)?;
        let numbers = |label, bytes: usize| gpu::uniforms(device, label, bytes as u64);
        Some(Highway {
            street,
            halve,
            defocus,
            pane,
            numbers: [
                numbers("highway street", size_of::<HighwayUniforms>()),
                numbers("highway near blur", size_of::<DefocusUniforms>()),
                numbers("highway far blur", size_of::<DefocusUniforms>()),
                numbers("highway pane", size_of::<RainPaneUniforms>()),
            ],
            sampler: gpu::smooth_sampler(device),
            kept: None,
        })
    }

    /// Nothing shows it: the street goes, the shaders stay.
    pub fn release(&mut self) {
        self.kept = None;
    }

    pub fn holds(&self) -> bool {
        self.kept.is_some()
    }

    fn street(&self, device: &g::Device, picture: [u32; 2]) -> Street {
        // The street and its near blur at half size, the glow at a quarter. The
        // drops shrink it further; more detail isn't visible through them.
        let half = HighwayScene::street_size(picture[0], picture[1]).into();
        let quarter = HighwayScene::bloom_size(picture[0], picture[1]).into();
        let sharp = Sizes::new(device, "highway street", half, LIGHT, SIZES);
        let soft = Sizes::new(device, "highway near blur", half, LIGHT, SIZES);
        let glow = Canvas::new(device, "highway far blur", quarter, LIGHT);
        let sampler = || (3, through(&self.sampler));
        let [street, near, far, pane] = &self.numbers;
        let mut steps = Vec::new();
        // Each blur reads its picture smaller, so each picture is halved once it is drawn.
        let mut halved = |of: &Sizes, step: Step, given: g::BindGroup| {
            steps.push((step, of.each[0].clone(), given));
            for pair in of.each.windows(2) {
                steps.push((Step::Halve, pair[1].clone(), self.halve.with(device, [(2, seen(&pair[0])), sampler()])));
            }
        };
        let blur = |numbers: &g::Buffer, of: &Sizes| self.defocus.with(device, [(1, numbers.as_entire_binding()), (2, seen(&of.every)), sampler()]);
        halved(&sharp, Step::Street, self.street.with(device, [(0, street.as_entire_binding())]));
        halved(&soft, Step::Defocus, blur(near, &sharp));
        steps.push((Step::Defocus, glow.view.clone(), blur(far, &soft)));
        let pane = self.pane.with(
            device,
            [sampler(), (4, pane.as_entire_binding()), (5, seen(&sharp.every)), (6, seen(&soft.every)), (7, seen(&glow.view))],
        );
        Street { picture, steps, pane, drawn: None }
    }

    pub fn draw(&mut self, f: &mut Frame<'_, Tint>, animator: &BackgroundAnimator, picture: &Canvas) {
        let (width, height) = (picture.size[0] as f32, picture.size[1] as f32);
        if self.kept.as_ref().is_none_or(|kept| kept.picture != picture.size) {
            self.kept = Some(self.street(f.device, picture.size));
        }
        let Some(kept) = &mut self.kept else { return };
        // A picture drawn again at the same moment (paused, or changed by a knob) is always drawn whole.
        let fresh = kept.drawn.as_ref().is_some_and(|(at, worn)| {
            let since = animator.elapsed() - at;
            since > 0.0 && since < FRESH && worn == animator.configuration()
        });
        if !fresh {
            let scene = animator.highway_scene(width, height);
            f.write_buffer(&self.numbers[0], 0, bytemuck::bytes_of(&scene.street));
            f.write_buffer(&self.numbers[1], 0, bytemuck::bytes_of(&scene.near));
            f.write_buffer(&self.numbers[2], 0, bytemuck::bytes_of(&scene.far));
            for (step, into, given) in &kept.steps {
                let pass = match step {
                    Step::Street => &self.street,
                    Step::Halve => &self.halve,
                    Step::Defocus => &self.defocus,
                };
                pass.draw(f.encoder, into, given);
            }
            kept.drawn = Some((animator.elapsed(), animator.configuration().clone()));
        }
        f.write_buffer(&self.numbers[3], 0, bytemuck::bytes_of(&animator.rain_pane_uniforms(width, height)));
        self.pane.draw(f.encoder, &picture.view, &kept.pane);
    }
}
