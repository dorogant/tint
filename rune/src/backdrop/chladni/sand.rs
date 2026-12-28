//! The sand itself, which lives on the GPU: what moves it, what draws it, and
//! what both keep between frames. `sand.wgsl` beside this holds the shaders.

use super::musical::{self, Musical};
use super::physical::{self, GRID, Moment};
use super::{Plate, Way};
use crate::app::Tint;
use crate::backdrop::gpu::{self, Canvas, Given, Gone, Pass, Sizes, seen, through};
use rune::compose::Frame;
use rune::gpu::util::{BufferInitDescriptor, DeviceExt};
use rune_gpu as g;
use std::thread;
use tint_song::{BackgroundAnimator, shader};

/// How many grains there can be: a full screen's worth.
const CAPACITY: u32 = 180_000;
/// What the grains' light is gathered in. With eight bits a streak would never fade out: near black, less than half a step taken off is nothing.
const LIGHT: g::TextureFormat = g::TextureFormat::Rgba16Float;
/// The sizes that light is kept at. The widest glow reads between the fourth and the fifth.
const SIZES: u32 = 5;
/// Seconds a grain's light stays in the picture: a grain in flight draws a streak three frames long.
const TRAIL: f32 = 0.047;
/// Steps of a twentieth of a second, the longest a step may be, that lay new sand on a figure.
const SETTLING: u32 = 50;
/// The note a plate opens with: the figure on it before anything has been played.
const OPENING: f32 = 1020.0;
/// The shaders' `@workgroup_size`.
const GROUP: u32 = 64;

/// One grain, as the shaders keep it.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
struct Grain {
    /// Across and up the picture, -1 to 1.
    position: [f32; 2],
    heat: f32,
    random: u32,
}

/// `Shake` in the shader, float for float: one step of the musical plate.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
struct Shake {
    modes: [[f32; 4]; 16],
    plate: [f32; 4],
    motion: [f32; 4],
    state: [f32; 4],
    accents: [f32; 4],
}

/// `Look` in the shader: drawing the grains, and the light they give.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
struct Look {
    colors: [[f32; 4]; 4],
    grain: [f32; 4],
    frame: [f32; 4],
    light: [f32; 4],
}

/// One compute shader and the buffers it is given.
struct Step {
    pipeline: g::ComputePipeline,
    layout: g::BindGroupLayout,
}

/// What a step may do with one of its buffers.
#[derive(Clone, Copy)]
enum Held {
    Numbers,
    Changed,
    Read,
}

impl Step {
    fn new(device: &g::Device, cache: Option<&g::PipelineCache>, module: &g::ShaderModule, entry: &'static str, held: &[(u32, Held)]) -> Step {
        let entries: Vec<_> = held
            .iter()
            .map(|&(binding, held)| {
                let read_only = match held {
                    Held::Numbers => return gpu::uniform_entry(binding, g::ShaderStages::COMPUTE),
                    Held::Changed => false,
                    Held::Read => true,
                };
                let ty = g::BindingType::Buffer { ty: g::BufferBindingType::Storage { read_only }, has_dynamic_offset: false, min_binding_size: None };
                g::BindGroupLayoutEntry { binding, visibility: g::ShaderStages::COMPUTE, ty, count: None }
            })
            .collect();
        let layout = device.create_bind_group_layout(&g::BindGroupLayoutDescriptor { label: Some(entry), entries: &entries });
        let pipeline = device.create_compute_pipeline(&g::ComputePipelineDescriptor {
            label: Some(entry),
            layout: Some(&device.create_pipeline_layout(&g::PipelineLayoutDescriptor {
                label: Some(entry),
                bind_group_layouts: &[Some(&layout)],
                immediate_size: 0,
            })),
            module,
            entry_point: Some(entry),
            compilation_options: Default::default(),
            cache,
        });
        Step { pipeline, layout }
    }

    fn with<const N: usize>(&self, device: &g::Device, held: [(u32, &g::Buffer); N]) -> g::BindGroup {
        let entries = held.map(|(binding, buffer)| g::BindGroupEntry { binding, resource: buffer.as_entire_binding() });
        device.create_bind_group(&g::BindGroupDescriptor { label: None, layout: &self.layout, entries: &entries })
    }

    /// Runs it for `threads` grains, `times` over, each time on what the last left.
    fn run(&self, encoder: &mut g::CommandEncoder, group: &g::BindGroup, threads: u32, times: u32) {
        let mut pass = encoder.begin_compute_pass(&g::ComputePassDescriptor { label: None, timestamp_writes: None });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, group, &[]);
        for _ in 0..times {
            pass.dispatch_workgroups(threads.div_ceil(GROUP), 1, 1);
        }
    }
}

/// The shaders and their numbers, which outlive the sand.
pub(crate) struct Sand {
    shake: Step,
    count: Step,
    fly: Step,
    fade: g::RenderPipeline,
    splat: g::RenderPipeline,
    halve: Pass,
    composite: Pass,
    /// The numbers of new sand settling, of a step of the musical plate, of one of the aluminium plate, and of the picture.
    settling: g::Buffer,
    shaking: g::Buffer,
    metal: g::Buffer,
    look: g::Buffer,
    looked: g::BindGroup,
    sampler: g::Sampler,
    bed: Option<Bed>,
}

/// The sand on the plate. It outlives a change of the picture's size.
struct Bed {
    grains: g::Buffer,
    settle: g::BindGroup,
    shake: g::BindGroup,
    /// Kept only over the aluminium plate, where a grain is in the air for several frames.
    air: Option<Air>,
    light: Option<Light>,
    /// The first of the grains have been on the plate since it was made; the rest are still in the hand.
    strewn: u32,
    /// How large the figures were when the sand was last shaken.
    size: f32,
    /// The plate's clock when they were last moved, and when anything last shook them.
    moved: f64,
    stirred: f64,
    /// Pictures of its light so far, for the glints.
    pictures: u32,
}

struct Air {
    counting: g::Buffer,
    count: g::BindGroup,
    fly: g::BindGroup,
    /// The first of the grains have a flight over the plate that began at `began`.
    flying: u32,
    began: u32,
}

/// The light the grains leave, for a picture of one size.
struct Light {
    of: [u32; 2],
    sizes: Sizes,
    /// What halves each size into the next.
    halved: Vec<g::BindGroup>,
    composite: g::BindGroup,
    /// What the picture was last drawn from, but for the frame's own numbers.
    drawn: Option<Look>,
}

/// What one frame does to the sand, settled before any of it is encoded.
#[derive(Clone, Copy, Debug)]
struct Plan {
    grains: u32,
    /// New sand to lay on a figure, from this grain on.
    settle: Option<(u32, Shake)>,
    shake: Option<Shake>,
    metal: Option<physical::Uniforms>,
    /// The light of the frames before is kept, and fades.
    trail: bool,
    look: Look,
}

impl Sand {
    pub fn new(device: &g::Device, cache: Option<&g::PipelineCache>, gone: Gone<'_>) -> Option<Sand> {
        let module = gpu::module(device, "chladni", &format!("{}\n{}", shader::PRELUDE, include_str!("sand.wgsl")));
        let looks = device.create_bind_group_layout(&g::BindGroupLayoutDescriptor {
            label: Some("chladni look"),
            entries: &[gpu::uniform_entry(2, g::ShaderStages::VERTEX_FRAGMENT)],
        });
        let layout = device.create_pipeline_layout(&g::PipelineLayoutDescriptor {
            label: Some("chladni grains"),
            bind_group_layouts: &[Some(&looks)],
            immediate_size: 0,
        });
        // Both draw over what the frames before left: one takes a share of it away, the other adds each grain's light.
        type Over<'a> = (&'static str, &'a str, &'a [Option<g::VertexBufferLayout<'a>>], &'a str, g::PrimitiveTopology, g::BlendComponent);
        let over = |(label, vertex, buffers, fragment, topology, color): Over<'_>| {
            let made = || device.create_render_pipeline(&g::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: g::VertexState { module: &module, entry_point: Some(vertex), compilation_options: Default::default(), buffers },
                fragment: Some(g::FragmentState {
                    module: &module,
                    entry_point: Some(fragment),
                    compilation_options: Default::default(),
                    targets: &[Some(g::ColorTargetState {
                        format: LIGHT,
                        blend: Some(g::BlendState { color, alpha: color }),
                        write_mask: g::ColorWrites::COLOR,
                    })],
                }),
                primitive: g::PrimitiveState { topology, ..Default::default() },
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache,
            });
            gpu::sound(device, label, || (!gone()).then(made))
        };
        let blend = |src_factor, dst_factor| g::BlendComponent { src_factor, dst_factor, operation: g::BlendOperation::Add };
        let fading = blend(g::BlendFactor::Zero, g::BlendFactor::OneMinusSrcAlpha);
        let adding = blend(g::BlendFactor::One, g::BlendFactor::One);
        let grains = g::VertexBufferLayout {
            array_stride: size_of::<Grain>() as u64,
            step_mode: g::VertexStepMode::Instance,
            attributes: &g::vertex_attr_array![0 => Float32x2, 1 => Float32],
        };
        let numbers = |label, bytes: usize| gpu::uniforms(device, label, bytes as u64);
        let look = numbers("chladni look", size_of::<Look>());
        let looked = device.create_bind_group(&g::BindGroupDescriptor {
            label: None,
            layout: &looks,
            entries: &[g::BindGroupEntry { binding: 2, resource: look.as_entire_binding() }],
        });
        let step = |(entry, held): (&'static str, &[(u32, Held)])| {
            gpu::sound(device, entry, || (!gone()).then(|| Step::new(device, cache, &module, entry, held)))
        };
        let (steps, drawn, passes) = thread::scope(|threads| {
            let steps = threads.spawn(|| {
                gpu::at_once([
                    ("sand_shake", &[(0, Held::Numbers), (1, Held::Changed)][..]),
                    ("sand_count", &[(1, Held::Changed), (5, Held::Numbers), (7, Held::Changed)]),
                    ("sand_fly", &[(1, Held::Changed), (5, Held::Numbers), (6, Held::Changed), (8, Held::Read)]),
                ], step)
            });
            let drawn = threads.spawn(|| {
                gpu::at_once([
                    ("chladni fade", shader::VERTEX, &[][..], "fade_fragment", g::PrimitiveTopology::TriangleList, fading),
                    ("chladni grains", "grain_vertex", &[Some(grains)], "grain_fragment", g::PrimitiveTopology::TriangleStrip, adding),
                ], over)
            });
            let passes = Pass::all(device, cache, &module, [
                ("chladni halve", "halve_fragment", LIGHT, &[(3, Given::Picture), (4, Given::Sampler)]),
                ("chladni", "sand_fragment", gpu::PICTURE, &[(2, Given::Numbers), (3, Given::Picture), (4, Given::Sampler)]),
            ], gone);
            (steps.join().expect("the sand's steps"), drawn.join().expect("the sand's light"), passes)
        });
        let ([shake, count, fly], [fade, splat], [halve, composite]) = (gpu::whole(steps)?, gpu::whole(drawn)?, passes?);
        Some(Sand {
            shake,
            count,
            fly,
            fade,
            splat,
            halve,
            composite,
            settling: numbers("chladni settling", size_of::<Shake>()),
            shaking: numbers("chladni shake", size_of::<Shake>()),
            metal: numbers("chladni metal", size_of::<physical::Uniforms>()),
            look,
            looked,
            sampler: gpu::smooth_sampler(device),
            bed: None,
        })
    }

    /// Nothing shows it: the sand goes. A plate come back to starts from fresh sand.
    pub fn release(&mut self) {
        self.bed = None;
    }

    pub fn holds(&self) -> bool {
        self.bed.is_some()
    }

    /// Sand shaken evenly over the plate, each grain with its own run of chances. All
    /// there can ever be, so that a window made larger only takes more from the hand.
    fn strew(&self, device: &g::Device, physical: bool, at: f64) -> Bed {
        let grains = scatter(CAPACITY);
        let grains = device.create_buffer_init(&BufferInitDescriptor {
            label: Some("chladni grains"),
            contents: bytemuck::cast_slice(&grains),
            usage: g::BufferUsages::STORAGE | g::BufferUsages::VERTEX | if cfg!(test) { g::BufferUsages::COPY_SRC } else { g::BufferUsages::empty() },
        });
        let shaken = |numbers| self.shake.with(device, [(0, numbers), (1, &grains)]);
        let air = physical.then(|| {
            let buffer = |label, bytes: usize, usage| {
                let usage = g::BufferUsages::STORAGE | usage;
                device.create_buffer(&g::BufferDescriptor { label: Some(label), size: bytes as u64, usage, mapped_at_creation: false })
            };
            let flights = buffer("chladni flights", CAPACITY as usize * size_of::<[f32; 4]>(), g::BufferUsages::empty());
            let counting = buffer("chladni thickness", (GRID * GRID) as usize * size_of::<u32>(), g::BufferUsages::COPY_DST);
            Air {
                count: self.count.with(device, [(1, &grains), (5, &self.metal), (7, &counting)]),
                fly: self.fly.with(device, [(1, &grains), (5, &self.metal), (6, &flights), (8, &counting)]),
                counting,
                flying: 0,
                began: 0,
            }
        });
        Bed {
            settle: shaken(&self.settling),
            shake: shaken(&self.shaking),
            grains,
            air,
            light: None,
            strewn: 0,
            size: 0.0,
            moved: at,
            stirred: at,
            pictures: 0,
        }
    }

    fn light(&self, device: &g::Device, of: [u32; 2]) -> Light {
        let sizes = Sizes::new(device, "chladni light", of, LIGHT, SIZES);
        let sampler = || (4, through(&self.sampler));
        let halved = sizes.each.iter().take(sizes.each.len() - 1).map(|larger| self.halve.with(device, [(3, seen(larger)), sampler()])).collect();
        let composite = self.composite.with(device, [(2, self.look.as_entire_binding()), (3, seen(&sizes.every)), sampler()]);
        Light { of, sizes, halved, composite, drawn: None }
    }

    pub fn draw(&mut self, f: &mut Frame<'_, Tint>, animator: &BackgroundAnimator, plate: &Plate, picture: &Canvas, scale: f32) {
        let Some(plan) = self.plan(f.device, animator, plate, picture.size, scale) else { return };
        for (numbers, bytes) in self.numbers(&plan) {
            f.write_buffer(numbers, 0, bytes);
        }
        self.run(f.encoder, &plan, &picture.view);
    }

    /// What this frame does: which grains move and how, and what their light is drawn with.
    /// None when the picture is already what it would draw: nothing has shaken the sand for a while.
    fn plan(&mut self, device: &g::Device, animator: &BackgroundAnimator, plate: &Plate, size: [u32; 2], scale: f32) -> Option<Plan> {
        let now = animator.elapsed();
        let tuning = animator.configuration();
        let shown = size.map(|side| side as f32);
        // About one grain to every 16 square points, which leaves a settled line grainy.
        let grains = ((shown[0] * shown[1] / (scale * scale).max(0.01) / 16.0) as u32).clamp(4_000, CAPACITY);
        let mut bed = match self.bed.take() {
            Some(bed) if bed.air.is_some() == plate.is_physical() => bed,
            _ => self.strew(device, plate.is_physical(), now),
        };
        if bed.light.as_ref().is_none_or(|light| light.of != size) {
            bed.light = Some(self.light(device, size));
        }
        let bed = self.bed.insert(bed);
        let passed = ((now - std::mem::replace(&mut bed.moved, now)) as f32).clamp(0.0, 0.1);

        // Sand that has never been on the plate is laid on the figure the rest lies on,
        // or on the one a plate opens with: at the start, and when a window grows. On a plate at
        // rest all of it is, when the figures change size, or that knob would do nothing until the song goes on.
        let resized = std::mem::replace(&mut bed.size, tuning.figure_size) != tuning.figure_size;
        let from = if resized && animator.momentum() == 0.0 && !plate.is_physical() { 0 } else { bed.strewn };
        // Grains that are left out don't move with the figure, so they are laid anew when they are back.
        // The metal's own stay where they are: they would be laid on the figure it opened with.
        bed.strewn = if plate.is_physical() { bed.strewn.max(grains) } else { grains };
        let settle = (from < grains).then(|| (from, settling(plate, animator, shown, from, grains)));

        let mut shaken = None;
        let mut metal = None;
        if passed > 0.0 {
            match (&plate.way, &mut bed.air) {
                (Way::Musical(plate), _) => shaken = Some(shake(plate, animator, shown, passed, grains)),
                (Way::Physical(metalwork), Some(air)) if animator.momentum() > 0.0 => {
                    if std::mem::replace(&mut air.began, plate.began) != plate.began {
                        air.flying = 0;
                    }
                    let flying = std::mem::replace(&mut air.flying, grains).min(grains);
                    let moment = Moment { size: shown, dt: passed, grains, flying, elapsed: now, momentum: animator.momentum() };
                    metal = Some(metalwork.uniforms(tuning, &moment));
                }
                _ => {}
            }
        }
        if plate.moves() || settle.is_some() {
            bed.stirred = now;
        }

        let light = bed.light.as_mut()?;
        let mut look = look(plate, animator, shown, scale);
        // Nothing has shaken it for a second: every streak has faded, every grain has cooled.
        if now - bed.stirred > 1.0 && light.drawn == Some(look) {
            return None;
        }
        let trail = passed > 0.0 && settle.is_none() && light.drawn.is_some();
        light.drawn = Some(look);
        bed.pictures = bed.pictures.wrapping_add(1);
        look.frame[2] = (bed.pictures % 4096) as f32;
        if trail {
            look.grain[1] = 1.0 - (-passed / TRAIL).exp();
        }
        Some(Plan { grains, settle, shake: shaken, metal, trail, look })
    }

    /// The numbers a frame's passes read, and where they go.
    fn numbers<'a>(&'a self, plan: &'a Plan) -> impl Iterator<Item = (&'a g::Buffer, &'a [u8])> {
        let settle = plan.settle.as_ref().map(|(_, settle)| (&self.settling, bytemuck::bytes_of(settle)));
        let shake = plan.shake.as_ref().map(|shake| (&self.shaking, bytemuck::bytes_of(shake)));
        let metal = plan.metal.as_ref().map(|metal| (&self.metal, bytemuck::bytes_of(metal)));
        [settle, shake, metal, Some((&self.look, bytemuck::bytes_of(&plan.look)))].into_iter().flatten()
    }

    fn run(&self, encoder: &mut g::CommandEncoder, plan: &Plan, picture: &g::TextureView) {
        let Some(bed) = &self.bed else { return };
        let Some(light) = &bed.light else { return };
        if let Some((from, _)) = plan.settle {
            self.shake.run(encoder, &bed.settle, plan.grains - from, SETTLING);
        }
        if plan.shake.is_some() {
            self.shake.run(encoder, &bed.shake, plan.grains, 1);
        }
        if let (Some(_), Some(air)) = (&plan.metal, &bed.air) {
            encoder.clear_buffer(&air.counting, 0, None);
            self.count.run(encoder, &air.count, plan.grains, 1);
            self.fly.run(encoder, &air.fly, plan.grains, 1);
        }
        {
            let load = if plan.trail { g::LoadOp::Load } else { g::LoadOp::Clear(g::Color::TRANSPARENT) };
            let mut pass = gpu::begin(encoder, &light.sizes.each[0], load);
            pass.set_bind_group(0, &self.looked, &[]);
            if plan.trail {
                pass.set_pipeline(&self.fade);
                pass.draw(0..3, 0..1);
            }
            pass.set_pipeline(&self.splat);
            pass.set_vertex_buffer(0, bed.grains.slice(..));
            pass.draw(0..4, 0..plan.grains);
        }
        for (smaller, larger) in light.sizes.each[1..].iter().zip(&light.halved) {
            self.halve.draw(encoder, smaller, larger);
        }
        self.composite.draw(encoder, picture, &light.composite);
    }
}

/// `count` grains anywhere on the plate. No number a grain's chances start from is 0,
/// which is where chances of this kind stay for good.
fn scatter(count: u32) -> Vec<Grain> {
    let mut state = 0x9E37_79B9u32;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state
    };
    let place = |random: u32| (random >> 8) as f32 / (1 << 23) as f32 - 1.0;
    (0..count).map(|_| Grain { position: [place(next()), place(next())], heat: 0.0, random: next() | 1 }).collect()
}

/// The figures of the tones ringing, as the shader adds them up, and the whole motion's mean square slope.
fn figures(pitch: [f32; musical::VOICES], shares: [f32; musical::VOICES], size: f32) -> ([[f32; 4]; 16], f32) {
    let mut modes = [[0.0; 4]; 16];
    let mut steepness = 0.0;
    for (voice, (&pitch, &share)) in pitch.iter().zip(&shares).enumerate().filter(|(_, (_, share))| **share > 0.0) {
        let answer = musical::answer(pitch, musical::fundamental(size));
        for i in 0..4 {
            let (p, q) = (answer.p[i], answer.q[i]);
            // The shader's shapes aren't scaled to a mean square of 1; the scale goes in here.
            modes[voice * 4 + i] = [p, q, answer.swing[i] * share.sqrt() * musical::norm(p, q), 0.0];
        }
        steepness += share * answer.steepness;
    }
    (modes, steepness)
}

/// One step of `dt` seconds of the musical plate.
fn shake(plate: &Musical, animator: &BackgroundAnimator, size: [f32; 2], dt: f32, grains: u32) -> Shake {
    let tuning = animator.configuration();
    let (shares, rest) = plate.shares();
    let (modes, steepness) = figures(plate.pitch, shares, tuning.figure_size);
    let aspect = size[0] / size[1].max(1.0);
    let side = aspect.max(1.0);
    let drive = plate.drive;
    // Louder, the plate is above what lifts a grain nearer to its still lines, so the sand
    // draws in thinner. The blur widens or narrows the same band.
    let tension = plate.tension() * drive.min(1.0);
    let lane = (0.1 / drive.max(0.05)).min(0.4) * (0.35 + 0.65 * tuning.blur) * (1.0 - 0.35 * tension);
    let pace = 0.14 * tuning.speed * (drive * 1.4).min(1.0);
    let accents = [plate.pressure.velocity * 0.00038, plate.scatter, plate.wash, plate.burst];
    Shake {
        modes,
        plate: [aspect, side, rest, drive * tuning.figure_size.max(1.0)],
        motion: [pace, lane, 0.02 * plate.hop, (dt * 60.0).clamp(0.0, 3.0)],
        state: [grains as f32, (steepness / (side * side)).max(0.5), animator.momentum(), tension],
        accents: if drive == 0.0 { [0.0; 4] } else { accents },
    }
}

/// One steady note under sand that has never been shaken: the plate's last, or the one it opens with.
fn settling(plate: &Plate, animator: &BackgroundAnimator, size: [f32; 2], from: u32, grains: u32) -> Shake {
    let tuning = animator.configuration();
    let last = match &plate.way {
        Way::Musical(plate) => Some((plate.pitch, plate.shares().0)).filter(|(_, shares)| *shares != [0.0; musical::VOICES]),
        Way::Physical(_) => None,
    };
    let (pitch, shares) = last.unwrap_or(([OPENING, 0.0, 0.0, 0.0], [1.0, 0.0, 0.0, 0.0]));
    let (mut modes, steepness) = figures(pitch, shares, tuning.figure_size);
    modes[0][3] = from as f32;
    let aspect = size[0] / size[1].max(1.0);
    let side = aspect.max(1.0);
    Shake {
        modes,
        plate: [aspect, side, 0.0, tuning.figure_size.max(1.0)],
        motion: [0.14, 0.1 * (0.35 + 0.65 * tuning.blur), 0.0, 3.0],
        state: [grains as f32, (steepness / (side * side)).max(0.5), 1.0, 0.0],
        accents: [0.0; 4],
    }
}

/// What the light is drawn with, but for the frame's own numbers: a frame that changes none of these draws the same picture.
fn look(plate: &Plate, animator: &BackgroundAnimator, size: [f32; 2], scale: f32) -> Look {
    let tuning = animator.configuration();
    let palette = animator.colors();
    // Sand is lit, not painted: a cover's colour as light, the darker ones kept from going out.
    let lit = |color: [f32; 3]| {
        let [red, green, blue] = color.map(|channel| channel.max(0.06).powf(1.6));
        [red, green, blue, 1.0]
    };
    let mean = |channel: usize| palette.iter().map(|color| color[channel]).sum::<f32>() / palette.len() as f32;
    let pale = std::array::from_fn(|channel| 0.7 + 0.3 * mean(channel));
    // In steps too small to see, so that what eases to rest gets there.
    let eased = |value: f32| (value * 512.0).round() / 512.0;
    let (level, glint, melody, harmony) = match &plate.way {
        Way::Musical(plate) => (plate.energy, plate.glint, plate.melody, plate.harmony),
        Way::Physical(plate) => (0.65 + 0.35 * (plate.energy * tuning.reactivity).min(1.0), 0.0, 0.0, 0.0),
    };
    // A phrase that comes back in the song has its colours on the musical plate too. Metal knows no phrases.
    let [accent, backing] = match &plate.way {
        Way::Musical(_) => [palette[0], palette[2]].map(|color| animator.theme_tint(color).map(eased)),
        Way::Physical(_) => [palette[0], palette[2]],
    };
    Look {
        colors: [lit(accent), lit(palette[1]), lit(pale), lit(backing)],
        grain: [1.7 * scale * (0.85 + 0.15 * tuning.blur), 1.0, eased(level), eased(glint)],
        frame: [size[0], size[1], 0.0, size[0] / size[1].max(1.0)],
        light: [tuning.glow, tuning.blur, eased(melody), eased(harmony)],
    }
}

/// The Mac's measures of this picture (`Tests/BackgroundTests.swift`), on this machine's
/// GPU and with nothing on the screen: where the light gathers, which grains move and how
/// far, and that text can still be read over all of it.
#[cfg(test)]
mod tests {
    use super::super::musical::tests::{FINE, held, phrase};
    use super::super::physical::{tests::note, unit};
    use super::super::song::{GROOVE, tone};
    use super::*;
    use crate::backdrop::Feed;
    use crate::backdrop::ported::Motion;
    use crate::settings::Background;
    use rune::render::{Gpu, Offscreen};
    use std::collections::HashMap;
    use std::f32::consts::PI;
    use tint_song::{BackgroundKind, MusicalTheme, Section, SpectrumFrame};

    const SIZE: [u32; 2] = [768, 480];
    const FRAME: f32 = 1.0 / 60.0;
    const SUNSET: [[f32; 3]; 4] = [[0.93, 0.42, 0.24], [0.98, 0.7, 0.36], [0.55, 0.2, 0.42], [0.3, 0.14, 0.36]];
    /// The lightest cover there could be.
    const PAPER: [[f32; 3]; 4] = [[1.0, 0.97, 0.9], [0.9, 0.95, 1.0], [1.0, 1.0, 0.85], [1.0, 1.0, 1.0]];
    /// Nothing broad may be brighter than this, or white text over it can't be read.
    const LEGIBLE: f32 = 0.6;

    /// A picture's brightness, pixel by pixel, 0 to 1 as the display shows it.
    struct Picture(Vec<f32>);

    impl Picture {
        fn mean(&self) -> f32 {
            self.0.iter().sum::<f32>() / self.0.len() as f32
        }

        fn brightest(&self) -> f32 {
            self.0.iter().copied().fold(0.0, f32::max)
        }

        /// How far two pictures are apart, pixel for pixel, on average.
        fn apart(&self, other: &Picture) -> f32 {
            self.0.iter().zip(&other.0).map(|(a, b)| (a - b).abs()).sum::<f32>() / self.0.len() as f32
        }

        /// How much more light lies where `shape` is still than where it swings widest: 1 for sand spread evenly.
        fn contrast(&self, still: f32, wide: f32, shape: impl Fn(f32, f32) -> f32) -> f32 {
            let (mut lines, mut line_count, mut fields, mut field_count) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
            for (index, luma) in self.0.iter().enumerate() {
                let (column, row) = (index % SIZE[0] as usize, index / SIZE[0] as usize);
                let swing = shape(column as f32 + 0.5, row as f32 + 0.5).abs();
                if swing < still {
                    lines += luma;
                    line_count += 1.0;
                } else if swing > wide {
                    fields += luma;
                    field_count += 1.0;
                }
            }
            (lines / line_count.max(1.0)) / (fields / field_count.max(1.0)).max(1e-4)
        }

        /// The same on the lines of one figure of the musical plate.
        fn gathered(&self, p: u32, q: u32) -> f32 {
            let (p, q) = (p as f32, q as f32);
            let (width, height) = (SIZE[0] as f32, SIZE[1] as f32);
            let side = width / height;
            let wave = |waves: f32, at: f32| (waves * PI * at).cos();
            self.contrast(0.12, 0.9, |x, y| {
                let (u, v) = (x / width * 2.0 - 1.0, (1.0 - y / height * 2.0) / side);
                musical::norm(p, q) * (wave(p, u) * wave(q, v) + wave(q, u) * wave(p, v))
            })
        }

        /// The same on the lines of one shape of the aluminium plate.
        fn settled(&self, lower: u32, upper: u32, driver: [f32; 2]) -> f32 {
            let (lower, upper) = (lower as f32 * PI, upper as f32 * PI);
            let direct = (lower * driver[0]).sin() * (upper * driver[1]).sin();
            let swapped = (upper * driver[0]).sin() * (lower * driver[1]).sin();
            let span = 0.94 / SIZE[0].max(SIZE[1]) as f32;
            let place = |at: f32, side: u32| (at - side as f32 * 0.5) * span;
            self.contrast(0.07, 0.45, |x, y| {
                let (x, y) = (0.5 + place(x, SIZE[0]), 0.5 - place(y, SIZE[1]));
                let shape = direct * (lower * x).sin() * (upper * y).sin() + swapped * (upper * x).sin() * (lower * y).sin();
                shape / (direct.abs() + swapped.abs())
            })
        }
    }

    /// A plate, its sand and the picture of it: what a window has, without the window.
    struct Rig {
        gpu: Gpu,
        sand: Sand,
        motion: Motion,
        background: Background,
        colors: [[f32; 3]; 4],
        screen: Offscreen,
    }

    impl Rig {
        fn new(background: Background) -> Option<Rig> {
            Rig::lit(background, SUNSET)
        }

        fn lit(background: Background, colors: [[f32; 3]; 4]) -> Option<Rig> {
            let gpu = Gpu::test_headless()?;
            let sand = Sand::new(&gpu.device, None, &|| false).expect("nobody lets it go");
            let screen = Offscreen::new(&gpu.device, SIZE[0], SIZE[1]);
            let mut rig = Rig { gpu, sand, motion: Motion::new(BackgroundKind::Chladni), background, colors, screen };
            rig.set_up(|_| {});
            Some(rig)
        }

        /// The listener changes something.
        fn set_up(&mut self, change: impl FnOnce(&mut Background)) {
            change(&mut self.background);
            let feed = Feed {
                dt: FRAME,
                refresh: None,
                asked: None,
                alive: true,
                still: false,
                wanted: self.colors,
                colors: self.colors,
                neutral: false,
                background: self.background.clone(),
                cover: None,
                song: 0,
                scale: 1.0,
                window: SIZE.map(|side| side as f32),
                covered: false,
                clear: false,
                dusk: [0.0; 4],
                slow: false,
                gradient: None,
            };
            self.motion.dress(&feed, false);
        }

        fn plate(&self) -> &Plate {
            self.motion.plate.as_ref().expect("Chladni has a plate")
        }

        fn musical(&self) -> &Musical {
            match &self.plate().way {
                Way::Musical(plate) => plate,
                Way::Physical(_) => panic!("the aluminium plate is set up"),
            }
        }

        fn metal(&self) -> &super::super::Physical {
            match &self.plate().way {
                Way::Physical(plate) => plate,
                Way::Musical(_) => panic!("the musical plate is set up"),
            }
        }

        fn bed(&self) -> &Bed {
            self.sand.bed.as_ref().expect("no sand yet")
        }

        /// The next picture, as the window draws it.
        fn draw(&mut self) {
            self.draw_at(SIZE);
        }

        /// The sand alone when the picture is another size than the screen's.
        fn draw_at(&mut self, size: [u32; 2]) {
            let Rig { gpu, sand, motion, screen, .. } = self;
            let plate = motion.plate.as_ref().expect("Chladni has a plate");
            let Some(plan) = sand.plan(&gpu.device, &motion.animator, plate, size, 1.0) else { return };
            for (numbers, bytes) in sand.numbers(&plan) {
                gpu.queue.write_buffer(numbers, 0, bytes);
            }
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            if size == SIZE {
                sand.run(&mut encoder, &plan, &screen.view);
            } else {
                let picture = Offscreen::new(&gpu.device, size[0], size[1]);
                sand.run(&mut encoder, &plan, &picture.view);
            }
            gpu.queue.submit([encoder.finish()]);
        }

        fn step(&mut self) {
            self.motion.step(FRAME);
            self.draw();
        }

        /// One analysis frame and the two pictures that follow it.
        fn hear(&mut self, frame: &SpectrumFrame) {
            self.motion.hear(frame);
            self.step();
            self.step();
        }

        fn play(&mut self, frames: &[SpectrumFrame]) {
            frames.iter().for_each(|frame| self.hear(frame));
        }

        fn hold(&mut self, frame: &SpectrumFrame, frames: usize) {
            (0..frames).for_each(|_| self.hear(frame));
        }

        fn submit(&self, encode: impl FnOnce(&mut g::CommandEncoder)) {
            let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
            encode(&mut encoder);
            self.gpu.queue.submit([encoder.finish()]);
        }

        /// What the window shows now.
        fn picture(&self) -> Picture {
            self.submit(|encoder| self.screen.copy(encoder));
            let pixels = self.screen.read(&self.gpu.device);
            let luma = |p: &[u8; 4]| (0.2126 * f32::from(p[0]) + 0.7152 * f32::from(p[1]) + 0.0722 * f32::from(p[2])) / 255.0;
            Picture(pixels.as_chunks::<4>().0.iter().map(luma).collect())
        }

        /// Where the first four thousand grains are, which every plate has.
        fn grains(&self) -> Vec<[f32; 2]> {
            const COUNT: usize = 4_000;
            let bytes = (COUNT * size_of::<Grain>()) as u64;
            let copy = self.gpu.device.create_buffer(&g::BufferDescriptor {
                label: Some("grains read back"),
                size: bytes,
                usage: g::BufferUsages::COPY_DST | g::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            self.submit(|encoder| encoder.copy_buffer_to_buffer(&self.bed().grains, 0, &copy, 0, bytes));
            copy.slice(..).map_async(g::MapMode::Read, |_| {});
            self.gpu.device.poll(g::PollType::wait_indefinitely()).expect("the GPU answers");
            let mapped = copy.slice(..).get_mapped_range().expect("the copy is mapped");
            let grains = mapped.as_chunks::<{ size_of::<Grain>() }>().0;
            grains.iter().map(|grain| bytemuck::pod_read_unaligned::<Grain>(grain).position).collect()
        }
    }

    fn sized(figures: f32) -> Background {
        Background { figures, ..Background::default() }
    }

    fn aluminium(off_center: bool) -> Background {
        Background { physical: true, off_center, ..Background::default() }
    }

    #[test]
    fn a_plate_nobody_has_played_shows_a_figure_and_stays_as_it_is() {
        let Some(mut rig) = Rig::new(sized(FINE)) else { return };
        rig.draw();
        let (opening, grains) = (rig.picture(), rig.grains());
        assert!(opening.gathered(3, 5) > 3.0, "it opens on spilt sand: {}", opening.gathered(3, 5));
        rig.draw();
        assert!(opening.0 == rig.picture().0, "the picture changed");
        assert!(grains == rig.grains(), "the grains moved");
        // Its figures' size can still be seen to change, with nothing playing.
        rig.set_up(|background| background.figures = 1.0);
        rig.draw();
        let larger = rig.picture();
        assert!(larger.gathered(2, 4) > 3.0 && larger.gathered(3, 5) < 0.8 * larger.gathered(2, 4), "the size does nothing while nothing plays");
    }

    #[test]
    fn a_phrase_has_its_colours_on_the_musical_plate_and_none_on_the_metal() {
        let mut verse = held(500.0);
        verse.layers.theme = MusicalTheme { motif: 4, lag_blocks: 36, section: Section::Verse };
        for physical in [false, true] {
            let mut motion = Motion::new(BackgroundKind::Chladni);
            motion.plate.as_mut().unwrap().set_up(physical, false, 1.0);
            let colors = |motion: &Motion| look(motion.plate.as_ref().unwrap(), &motion.animator, [768.0, 480.0], 1.0).colors;
            let before = colors(&motion);
            for _ in 0..240 {
                motion.hear(&verse);
                motion.step(1.0 / 30.0);
            }
            let [accent, second, pale, backing] = colors(&motion);
            assert_eq!([second, pale], [before[1], before[2]]);
            assert_eq!([accent != before[0], backing != before[3]], [!physical; 2]);
            // It gets there: a picture that changes nothing is not drawn again.
            motion.step(1.0 / 30.0);
            assert_eq!(colors(&motion), [accent, second, pale, backing]);
        }
    }

    #[test]
    fn a_held_tone_gathers_the_sand_on_its_own_figure_and_no_other() {
        // Each beside a figure it shares no line with (two with odd counts both ways share four).
        for (size, pitch, own, other) in [
            (FINE, 390.0, (2, 3), (3, 5)),
            (FINE, 1020.0, (3, 5), (2, 6)),
            (FINE, 2160.0, (6, 6), (4, 7)),
            (FINE, 3180.0, (5, 9), (4, 8)),
            (1.0, 1000.0, (2, 4), (3, 5)),
            (2.0, 1000.0, (1, 2), (2, 4)),
        ] {
            let Some(mut rig) = Rig::new(sized(size)) else { return };
            rig.play(&tone(pitch, 0.4, 3.0));
            let picture = rig.picture();
            let (here, elsewhere) = (picture.gathered(own.0, own.1), picture.gathered(other.0, other.1));
            println!("{pitch} Hz at size {size:.2}: {here:.1} times the light on the still lines of {own:?}, {elsewhere:.1} on {other:?}, mean {:.3}", picture.mean());
            assert!(here > 3.0, "{pitch} Hz at size {size}: {here} times the light on {own:?}");
            assert!(elsewhere < here * 0.8, "{pitch} Hz at size {size}: {elsewhere} on {other:?} against {here}");
            assert!(picture.brightest() <= LEGIBLE && picture.mean() < 0.2, "{} at its brightest, {} on average", picture.brightest(), picture.mean());
        }
        // Between two large figures a note draws the lines of its own third harmonic.
        let Some(mut rig) = Rig::new(Background { blur: 0.0, ..sized(2.0) }) else { return };
        rig.play(&tone(600.0, 0.4, 3.0));
        let picture = rig.picture();
        let (third, beside) = (picture.gathered(0, 3), picture.gathered(1, 1).max(picture.gathered(0, 2)));
        assert!(third > 3.0 && beside < third * 0.8, "{third} on its third harmonic's lines, {beside} beside them");
    }

    #[test]
    fn a_note_s_lines_stay_clear_among_its_harmonics_and_the_drums() {
        let Some(mut rig) = Rig::new(sized(1.0)) else { return };
        rig.play(&phrase()[..90]);
        let lines = rig.picture().gathered(1, 3);
        assert!(lines > 2.0, "{lines}");
    }

    #[test]
    fn a_loud_tone_draws_its_figure_sooner_and_silence_keeps_it() {
        let after = |level: f32| {
            let mut rig = Rig::new(sized(FINE))?;
            rig.play(&tone(2160.0, level, 0.4));
            Some(rig.picture().gathered(6, 6))
        };
        let (Some(loud), Some(quiet)) = (after(0.5), after(0.012)) else { return };
        assert!(loud > quiet * 1.3, "{loud} loud, {quiet} quiet, after 0.4 s");

        let Some(mut rig) = Rig::new(sized(FINE)) else { return };
        rig.play(&tone(1020.0, 0.4, 3.0));
        rig.hold(&SpectrumFrame::QUIET, 45);
        let (settled, grains) = (rig.picture(), rig.grains());
        rig.hold(&SpectrumFrame::QUIET, 60);
        assert!(grains == rig.grains(), "in silence the sand lies where it is");
        assert!(rig.picture().apart(&settled) < 0.0005);
        assert!(rig.picture().gathered(3, 5) > 3.0, "and keeps the last figure");
        // Nothing moves and nothing fades any more: there is nothing to draw.
        rig.motion.step(FRAME);
        let Rig { gpu, sand, motion, .. } = &mut rig;
        assert!(sand.plan(&gpu.device, &motion.animator, motion.plate.as_ref().unwrap(), SIZE, 1.0).is_none(), "it is still drawn in silence");
    }

    #[test]
    fn a_kick_lifts_fine_sand_farther_than_heavy_and_a_break_drops_it_at_once() {
        let Some(mut rig) = Rig::new(sized(1.0)) else { return };
        rig.hold(&held(500.0), 60);
        let before = rig.grains();
        let mut kick = held(500.0);
        kick.layers.kick = 1.0;
        rig.motion.hear(&kick);
        rig.step();
        // The shader's own number for a grain says how heavy it is.
        let sort = |id: usize| {
            let n = (id as u32).wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
            let n = ((n >> ((n >> 28) + 4)) ^ n).wrapping_mul(277_803_737);
            let kind = ((n ^ (n >> 22)) >> 8) as f32 / 16_777_216.0 * 47.0 % 1.0;
            usize::from(kind >= 0.3) + usize::from(kind >= 0.8)
        };
        let (mut moved, mut count) = ([0.0f32; 3], [0.0f32; 3]);
        for (id, (from, to)) in before.iter().zip(rig.grains()).enumerate() {
            moved[sort(id)] += (from[0] - to[0]).hypot(from[1] - to[1]).min(0.05);
            count[sort(id)] += 1.0;
        }
        let [heavy, ordinary, fine] = [0, 1, 2].map(|sort| moved[sort] / count[sort]);
        println!("a kick moves heavy, ordinary and fine grains by {heavy:.4}, {ordinary:.4} and {fine:.4}");
        assert!(heavy > 0.0 && ordinary > 1.3 * heavy && fine > 1.3 * ordinary, "{heavy} {ordinary} {fine}");
        // And a break in the music freezes every one of them where it is.
        rig.hear(&SpectrumFrame::QUIET);
        let frozen = rig.grains();
        rig.hold(&SpectrumFrame::QUIET, 10);
        assert!(frozen == rig.grains(), "the grains moved");
    }

    #[test]
    fn a_steady_beat_throws_nothing_and_a_kick_s_hop_settles_again() {
        let quiet = tone(220.0, 0.1, 6.0);
        let (Some(mut struck), Some(mut calm)) = (Rig::new(sized(FINE)), Rig::new(sized(FINE))) else { return };
        let (mut hop, mut jumped) = (0.0f32, 0.0f32);
        for (tick, frame) in quiet.iter().enumerate() {
            let mut hit = *frame;
            if tick == 90 {
                (hit.layers.kick, hit.layers.bass) = (1.0, 0.8);
            }
            struck.hear(&hit);
            calm.hear(frame);
            if (90..110).contains(&tick) {
                hop = hop.max(struck.musical().hop);
                jumped = jumped.max(struck.picture().apart(&calm.picture()));
            }
        }
        assert!(hop > 0.5 && jumped > 0.004, "a kick makes the plate jump by {hop}, and the picture by {jumped}");
        let (after, never) = (struck.picture().mean(), calm.picture().mean());
        assert!((after - never).abs() < 0.01, "and the sand settles again: {never} without it, {after} with it");
    }

    #[test]
    fn no_cover_glow_or_softness_makes_the_plate_too_bright_for_text() {
        let song = GROOVE.play(5.0);
        for (name, colors) in [("sunset", SUNSET), ("paper", PAPER)] {
            for (glow, blur) in [(1.0, 1.0), (2.0, 2.0), (2.0, 0.0)] {
                let mut background = Background { blur, ..sized(FINE) };
                (background.now.tuning.glow, background.now.tuning.reactivity) = (glow, glow);
                let Some(mut rig) = Rig::lit(background, colors) else { return };
                let (mut brightest, mut lightest) = (0.0f32, 0.0f32);
                for (tick, frame) in song.iter().enumerate() {
                    rig.hear(frame);
                    if tick >= 30 && tick % 5 == 0 {
                        let picture = rig.picture();
                        (brightest, lightest) = (brightest.max(picture.brightest()), lightest.max(picture.mean()));
                    }
                }
                println!("{name}, glow {glow}, blur {blur}: {brightest:.3} at its brightest, {lightest:.3} on average");
                assert!(brightest <= LEGIBLE + 0.02, "{name}, glow {glow}, blur {blur}: {brightest}");
                assert!(lightest < 0.2, "{name}, glow {glow}, blur {blur}: {lightest} on average");
            }
        }
    }

    #[test]
    fn a_window_made_larger_keeps_its_sand_and_lays_more_on_the_same_figure() {
        let Some(mut rig) = Rig::new(sized(1.0)) else { return };
        rig.draw_at([192, 120]);
        assert_eq!(rig.bed().strewn, 4_000, "a small slot takes a handful");
        for frame in tone(1300.0, 0.4, 2.0) {
            rig.motion.hear(&frame);
            for _ in 0..2 {
                rig.motion.step(FRAME);
                rig.draw_at([192, 120]);
            }
        }
        // Paused, and then shown as large as the window.
        while !rig.motion.is_at_rest() {
            rig.motion.coast(FRAME);
            rig.draw_at([192, 120]);
        }
        let grains = rig.grains();
        rig.draw();
        assert_eq!(rig.bed().strewn, SIZE[0] * SIZE[1] / 16);
        assert!(grains == rig.grains(), "the sand that was there stays where it was");
        // 1300 Hz is the figure 1, 5 on this plate: 50 Hz for each of p² + q².
        let picture = rig.picture();
        assert!(picture.gathered(1, 5) > 3.0, "what was added lies anywhere: {}", picture.gathered(1, 5));
    }

    /// What a small window leaves out doesn't move with the song, and has another figure when it is back.
    #[test]
    fn a_window_made_small_for_a_while_has_all_its_sand_on_one_figure_again() {
        let Some(mut rig) = Rig::new(sized(1.0)) else { return };
        // 1300 Hz is the figure 1, 5 and 1700 Hz the figure 3, 5.
        rig.play(&tone(1300.0, 0.4, 2.0));
        for frame in tone(1700.0, 0.4, 3.0) {
            rig.motion.hear(&frame);
            for _ in 0..2 {
                rig.motion.step(FRAME);
                rig.draw_at([192, 120]);
            }
        }
        while !rig.motion.is_at_rest() {
            rig.motion.coast(FRAME);
            rig.draw_at([192, 120]);
        }
        rig.draw();
        let picture = rig.picture();
        let (now, before) = (picture.gathered(3, 5), picture.gathered(1, 5));
        println!("{now:.1} on the figure of now, {before:.1} on the one before");
        assert!(now > 1.2 * before, "{now} on the figure of now, {before} on the one before");
    }

    #[test]
    fn the_aluminium_plate_gathers_sand_where_its_metal_stands_still() {
        for (lower, upper, off_center) in [(1, 5, false), (3, 5, false), (5, 7, false), (2, 5, true)] {
            let Some(mut rig) = Rig::new(aluminium(off_center)) else { return };
            rig.draw();
            let opening = rig.picture();
            let pitch = unit(1.0) * (lower * lower + upper * upper) as f32;
            rig.play(&tone(pitch, 0.18, 3.0));
            let picture = rig.picture();
            let lines = picture.settled(lower, upper, if off_center { [0.37, 0.43] } else { [0.5; 2] });
            println!("({lower}, {upper}) at {pitch:.1} Hz: {lines:.2} times the light on its still lines, mean {:.3}", picture.mean());
            assert!(lines > 2.0, "({lower}, {upper}) at {pitch} Hz: {lines}");
            assert!(picture.brightest() <= LEGIBLE && picture.mean() > 0.01 && picture.apart(&opening) > 0.01, "mean {}", picture.mean());
        }
    }

    #[test]
    fn only_a_plate_that_throws_harder_than_sand_falls_moves_it() {
        let Some(mut rig) = Rig::new(aluminium(false)) else { return };
        // The figure it opens with runs off the window's edges; the metal's frame turns those few grains back.
        rig.hear(&SpectrumFrame::QUIET);
        let opening = rig.grains();
        let frame = |pitch: f32, level: f32| SpectrumFrame { partials: note(pitch, level), ..SpectrumFrame::QUIET };
        let mut tap = frame(unit(1.0) * 34.0, 0.0001);
        (tap.layers.kick, tap.layers.snare, tap.layers.hat) = (1.0, 1.0, 1.0);
        rig.hold(&tap, 15);
        assert!(opening == rig.grains(), "below gravity neither a tone nor the drums move it");
        rig.set_up(|background| background.now.tuning.reactivity = 0.0);
        rig.hold(&frame(unit(1.0) * 34.0, 0.2), 30);
        assert!(opening == rig.grains(), "and with no reactivity nothing does");
        rig.set_up(|background| background.now.tuning.reactivity = 1.0);
        rig.hold(&frame(unit(1.0) * 34.0, 0.2), 45);
        let moving = rig.grains();
        assert!(opening != moving, "a resonance above gravity lifts it");
        // Another song: the metal stops, and what was in the air is on the plate, where it was.
        rig.motion.new_song();
        rig.motion.hear(&SpectrumFrame::QUIET);
        rig.step();
        assert!(moving == rig.grains(), "the grains moved");
        assert_eq!(rig.metal().energy, 0.0);
        // Silence lets it land and leaves it there.
        rig.hold(&frame(unit(1.0) * 26.0, 0.2), 30);
        rig.hold(&SpectrumFrame::QUIET, 30);
        let landed = rig.grains();
        rig.hold(&SpectrumFrame::QUIET, 15);
        assert!(landed == rig.grains(), "the grains moved");
    }

    #[test]
    fn a_pause_brings_either_plate_to_rest_where_it_was() {
        for background in [sized(1.0), aluminium(false)] {
            let Some(mut rig) = Rig::new(background) else { return };
            // Up to where the note is held, not into the next one: sand on its way to another figure is brighter than sand at rest.
            rig.play(&phrase()[..90]);
            let playing = rig.picture().mean();
            while !rig.motion.is_at_rest() {
                rig.motion.coast(FRAME);
                rig.draw();
            }
            let (paused, stopped) = (rig.picture(), rig.grains());
            println!("physical: {}, playing {playing:.3}, paused {:.3}", rig.plate().is_physical(), paused.mean());
            assert!(paused.mean() > 0.6 * playing, "a paused plate looks switched off: {} against {playing}", paused.mean());
            rig.motion.coast(FRAME);
            rig.draw();
            assert!(stopped == rig.grains(), "the grains moved");
            assert!(paused.apart(&rig.picture()) < 0.0001);
        }
    }

    #[test]
    fn a_change_of_plate_strews_fresh_sand_and_a_change_of_window_keeps_it() {
        let Some(mut rig) = Rig::new(aluminium(false)) else { return };
        rig.play(&tone(unit(1.0) * 34.0, 0.18, 1.0));
        let (grains, flying) = (rig.grains(), rig.bed().air.as_ref().map(|air| air.flying));
        assert_eq!(flying, Some(SIZE[0] * SIZE[1] / 16));
        rig.draw_at([720, 520]);
        assert!(grains == rig.grains(), "the grains moved");
        assert_eq!(rig.bed().air.as_ref().map(|air| air.flying), flying, "what is in the air stays there");
        rig.set_up(|background| background.physical = false);
        rig.draw();
        assert!(rig.bed().air.is_none(), "the musical plate needs no flights");
        let musical = rig.grains();
        assert!(grains != musical, "it is the same sand");
        rig.set_up(|background| background.physical = true);
        rig.draw();
        assert_eq!(rig.bed().air.as_ref().map(|air| air.flying), Some(0));
        assert!(musical == rig.grains(), "either plate opens with the same sand on the same figure");
    }

    #[test]
    fn half_a_minute_of_music_doesn_t_drive_the_sand_to_the_frame() {
        let Some(mut rig) = Rig::new(aluminium(false)) else { return };
        let song = GROOVE.play(10.0);
        (0..3).for_each(|_| rig.play(&song));
        let edge = rig.grains().iter().filter(|[x, y]| x.abs().max(y.abs()) > 0.96).count();
        println!("{edge} of 4000 grains at the edge after half a minute");
        assert!(edge < 600, "{edge} of 4000 grains lie in the outer twelfth of the plate");
        let cells = rig.grains().iter().fold(HashMap::new(), |mut cells: HashMap<[i32; 2], usize>, at| {
            *cells.entry(at.map(|side| (side * 20.0) as i32)).or_default() += 1;
            cells
        });
        assert!(cells.values().all(|count| *count < 400), "and it lies in no heap");
    }
}
