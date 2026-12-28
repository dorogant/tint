//! What every live background draws with: a shader run over the whole of a
//! texture, the textures themselves, and the one pipeline that lays a finished
//! picture into the window where a slot asks for it.
//!
//! Rune draws through its own `rune-gpu`, shaped like wgpu, and compiles WGSL
//! itself, for Metal and for Direct3D.

use crate::app::Tint;
use rune::compose::{DeviceKey, Frame};
use rune_gpu as g;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};
use std::thread;

/// What shaders are made for, and made anew for when it changes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Fit {
    pub device: DeviceKey,
    /// Of the window and of the layers in it.
    pub formats: [g::TextureFormat; 2],
    /// The window mixes colours as light, and not as the display takes them.
    pub linear: bool,
}

/// A graphics device, for what is made on it away from a frame.
#[derive(Clone)]
pub(crate) struct Card {
    pub device: g::Device,
    pub queue: g::Queue,
    /// Where its driver keeps the shaders it has made.
    pub cache: Option<g::PipelineCache>,
    pub fit: Fit,
}

impl Card {
    /// The one a frame is drawn with.
    pub fn of(f: &Frame<'_, Tint>) -> Card {
        let fit = Fit { device: f.device_key(), formats: [f.format, f.ui.layer_format()], linear: !f.srgb_blend() };
        Card { device: f.device.clone(), queue: f.queue.clone(), cache: f.pipeline_cache(), fit }
    }

    /// What `make` tells the card to do is handed over by itself.
    pub fn handing<T>(&self, make: impl FnOnce(&mut g::CommandEncoder) -> T) -> T {
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let made = make(&mut encoder);
        self.queue.submit([encoder.finish()]);
        made
    }
}

#[cfg(test)]
impl Card {
    /// A test's, which draws into `Offscreen`s.
    pub fn testing(card: &rune::render::Gpu) -> Card {
        let fit = Fit { device: DeviceKey::next(), formats: [rune::render::OFFSCREEN_FORMAT; 2], linear: false };
        Card { device: card.device.clone(), queue: card.queue.clone(), cache: None, fit }
    }
}

/// What a background's finished picture is kept in: colour as the display takes
/// it (sRGB-encoded), premultiplied, as the Mac's layer holds it.
pub(crate) const PICTURE: g::TextureFormat = g::TextureFormat::Rgba8Unorm;

/// A colour as `PICTURE` holds it, to begin one with.
pub(crate) fn shown(color: u32) -> g::Color {
    let [r, g, b] = [16, 8, 0].map(|shift| f64::from((color >> shift) & 0xff) / 255.0);
    g::Color { r, g, b, a: 1.0 }
}

thread_local! {
    /// How many shaders this thread has made: the window's own is to make none once the window is there.
    pub(crate) static MADE_HERE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub(crate) fn module(device: &g::Device, label: &str, source: &str) -> g::ShaderModule {
    MADE_HERE.set(MADE_HERE.get() + 1);
    rune::gpu::register_wgsl_compiler();
    device.create_shader_module(g::ShaderModuleDescriptor { label: Some(label), source: g::ShaderSource::Wgsl(source.into()) })
}

/// A texture a pass draws into and a later one reads.
#[derive(Clone)]
pub(crate) struct Canvas {
    pub size: [u32; 2],
    pub view: g::TextureView,
}

impl Canvas {
    pub fn new(device: &g::Device, label: &str, size: [u32; 2], format: g::TextureFormat) -> Canvas {
        Canvas { size, view: texture(device, label, size, format, 1).create_view(&Default::default()) }
    }
}

/// A picture of one pixel, in `PICTURE`'s format.
pub(crate) fn pixel(device: &g::Device, encoder: &mut g::CommandEncoder, label: &str, color: g::Color) -> g::TextureView {
    let Canvas { view, .. } = Canvas::new(device, label, [1, 1], PICTURE);
    clear(encoder, &view, color);
    view
}

/// Fills all of `view` with one colour.
pub(crate) fn clear(encoder: &mut g::CommandEncoder, view: &g::TextureView, color: g::Color) {
    begin(encoder, view, g::LoadOp::Clear(color));
}

/// A pass that draws over what `view` already holds.
pub(crate) fn onto<'a>(encoder: &'a mut g::CommandEncoder, view: &g::TextureView) -> g::RenderPass<'a> {
    begin(encoder, view, g::LoadOp::Load)
}

/// A pass that draws over what `load` leaves in `view`.
pub(crate) fn begin<'a>(encoder: &'a mut g::CommandEncoder, view: &g::TextureView, load: g::LoadOp<g::Color>) -> g::RenderPass<'a> {
    encoder.begin_render_pass(&g::RenderPassDescriptor {
        label: None,
        color_attachments: &[Some(g::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: g::Operations { load, store: g::StoreOp::Store },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    })
}

/// A texture kept at several sizes, each half the one before. A blur whose taps
/// are far apart reads a smaller one, so that nothing falls between two of them.
pub(crate) struct Sizes {
    /// All of them, as a shader reads them.
    pub every: g::TextureView,
    /// One at a time, the largest first, to draw into or to halve.
    pub each: Vec<g::TextureView>,
}

impl Sizes {
    /// Up to `most` sizes, fewer for a texture that comes down to one pixel sooner.
    pub fn new(device: &g::Device, label: &str, size: [u32; 2], format: g::TextureFormat, most: u32) -> Sizes {
        let count = (u32::BITS - size[0].max(size[1]).leading_zeros()).clamp(1, most);
        let texture = texture(device, label, size, format, count);
        let one = |level| texture.create_view(&g::TextureViewDescriptor { base_mip_level: level, mip_level_count: Some(1), ..Default::default() });
        Sizes { every: texture.create_view(&Default::default()), each: (0..count).map(one).collect() }
    }
}

fn texture(device: &g::Device, label: &str, size: [u32; 2], format: g::TextureFormat, sizes: u32) -> g::Texture {
    made(device, label, size, format, sizes, g::TextureUsages::RENDER_ATTACHMENT)
}

/// A texture in `PICTURE`'s format whose pixels are worked out here and not by a pass.
pub(crate) fn written(device: &g::Device, label: &str, size: [u32; 2]) -> g::Texture {
    written_as(device, label, size, PICTURE)
}

/// The same in another format.
pub(crate) fn written_as(device: &g::Device, label: &str, size: [u32; 2], format: g::TextureFormat) -> g::Texture {
    made(device, label, size, format, 1, g::TextureUsages::COPY_DST)
}

/// `pixels` for so much of a `written` texture, from its upper left corner, row by row, in the texture's format.
pub(crate) fn write(queue: &g::Queue, texture: &g::Texture, size: [u32; 2], pixels: &[u8]) {
    write_from(queue, texture, 0, size, pixels);
}

/// The same from the row `first` on.
pub(crate) fn write_from(queue: &g::Queue, texture: &g::Texture, first: u32, size: [u32; 2], pixels: &[u8]) {
    let [width, height] = size;
    queue.write_texture(
        g::TexelCopyTextureInfo { texture, mip_level: 0, origin: g::Origin3d { x: 0, y: first, z: 0 }, aspect: g::TextureAspect::All },
        pixels,
        g::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(pixels.len() as u32 / height.max(1)), rows_per_image: Some(height) },
        g::Extent3d { width, height, depth_or_array_layers: 1 },
    );
}

fn made(device: &g::Device, label: &str, size: [u32; 2], format: g::TextureFormat, sizes: u32, filled: g::TextureUsages) -> g::Texture {
    device.create_texture(&g::TextureDescriptor {
        label: Some(label),
        size: g::Extent3d { width: size[0].max(1), height: size[1].max(1), depth_or_array_layers: 1 },
        mip_level_count: sizes,
        sample_count: 1,
        dimension: g::TextureDimension::D2,
        format,
        usage: filled | g::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    })
}

pub(crate) fn uniforms(device: &g::Device, label: &str, bytes: u64) -> g::Buffer {
    device.create_buffer(&g::BufferDescriptor {
        label: Some(label),
        size: bytes,
        usage: g::BufferUsages::UNIFORM | g::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

pub(crate) fn uniform_entry(binding: u32, visibility: g::ShaderStages) -> g::BindGroupLayoutEntry {
    let ty = g::BindingType::Buffer { ty: g::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None };
    g::BindGroupLayoutEntry { binding, visibility, ty, count: None }
}

pub(crate) fn texture_entry(binding: u32, filterable: bool) -> g::BindGroupLayoutEntry {
    let ty = g::BindingType::Texture {
        sample_type: g::TextureSampleType::Float { filterable },
        view_dimension: g::TextureViewDimension::D2,
        multisampled: false,
    };
    g::BindGroupLayoutEntry { binding, visibility: g::ShaderStages::FRAGMENT, ty, count: None }
}

pub(crate) fn sampler_entry(binding: u32, smooth: bool) -> g::BindGroupLayoutEntry {
    let ty = g::BindingType::Sampler(if smooth { g::SamplerBindingType::Filtering } else { g::SamplerBindingType::NonFiltering });
    g::BindGroupLayoutEntry { binding, visibility: g::ShaderStages::FRAGMENT, ty, count: None }
}

/// Smooth within a texture and between its sizes, holding its edge past the end.
pub(crate) fn smooth_sampler(device: &g::Device) -> g::Sampler {
    device.create_sampler(&g::SamplerDescriptor {
        mag_filter: g::FilterMode::Linear,
        min_filter: g::FilterMode::Linear,
        mipmap_filter: g::MipmapFilterMode::Linear,
        ..Default::default()
    })
}

/// The texture's pixels as they are, for a shader that takes four of them at a time.
pub(crate) fn exact_sampler(device: &g::Device) -> g::Sampler {
    device.create_sampler(&g::SamplerDescriptor::default())
}

/// A texture and a sampler as `Pass::with` takes them.
pub(crate) fn seen(view: &g::TextureView) -> g::BindingResource<'_> {
    g::BindingResource::TextureView(view)
}

pub(crate) fn through(sampler: &g::Sampler) -> g::BindingResource<'_> {
    g::BindingResource::Sampler(sampler)
}

/// Whether nobody waits any more for what shaders are made for. Each of the threads that make them asks.
pub(crate) type Gone<'a> = &'a (dyn Fn() -> bool + Sync);

/// What `make` makes of each of these, each on a thread of its own.
///
/// Direct3D ends one pipeline at a time, though most of the work before that goes on side by side, and Rune has
/// a thread that makes ten of its own as the window opens, up to half a second each. Of shaders that are asked for one after the other every one waits for
/// one of those: Mercury was there 2.9 s after Tint began on it, on an i7-10510U that had never seen it.
/// Asked for together they wait once.
pub fn at_once<W: Send, T: Send, const N: usize>(wanted: [W; N], make: impl Fn(W) -> T + Sync) -> [T; N] {
    let make = &make;
    thread::scope(|threads| wanted.map(|one| threads.spawn(move || make(one))).map(|made| made.join().expect("a shader")))
}

/// All of them, or nothing if one is missing.
pub fn whole<T, const N: usize>(made: [Option<T>; N]) -> Option<[T; N]> {
    made.iter().all(Option::is_some).then(|| made.map(|one| one.expect("it is there")))
}

/// What `make` makes, and nothing if this device can't draw with it. What it has against a shader it tells
/// the thread that asked for it. That is said here, once, and not in every frame that would draw with it.
pub fn sound<T>(device: &g::Device, what: &str, make: impl FnOnce() -> Option<T>) -> Option<T> {
    let (made, errors) = g::health::with_error_scopes(device, make);
    let Some(error) = errors.validation.or(errors.internal).or(errors.memory) else { return made };
    eprintln!("tint: {what} can't be drawn on this graphics card: {error}");
    None
}

/// What a fragment shader is given at one of its bindings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Given {
    Numbers,
    /// A texture read cell by cell (`textureLoad`), which any float format allows.
    Cells,
    /// A texture read through a sampler.
    Picture,
    Sampler,
    /// The sampler that `Cells` are read four at a time through.
    Exact,
}

/// What a pass reads besides its numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reads {
    Nothing,
    /// An earlier pass's texture through a smoothing sampler.
    Smoothed,
}

/// One fragment shader over the whole of its target. The vertex stage is the
/// shared prelude's full-screen triangle.
pub(crate) struct Pass {
    pipeline: g::RenderPipeline,
    layout: g::BindGroupLayout,
    sampler: Option<g::Sampler>,
}

/// A pass that is asked for: its label, its shader's entry point, what it draws into and what it is given.
pub(crate) type Wanted<'a> = (&'static str, &'a str, g::TextureFormat, &'a [(u32, Given)]);

impl Pass {
    /// These of one module, made at once, unless `gone` says that nobody waits for them.
    pub fn all<const N: usize>(
        device: &g::Device,
        cache: Option<&g::PipelineCache>,
        module: &g::ShaderModule,
        wanted: [Wanted<'_>; N],
        gone: Gone<'_>,
    ) -> Option<[Pass; N]> {
        whole(at_once(wanted, |(label, fragment, format, given)| {
            sound(device, label, || (!gone()).then(|| Pass::given(device, cache, label, module, fragment, format, given)))
        }))
    }

    /// A shader given one block of numbers at binding 0 and, when it reads an earlier pass,
    /// that pass's texture at binding 1 with a smoothing sampler at binding 2.
    pub fn new(
        device: &g::Device,
        cache: Option<&g::PipelineCache>,
        label: &'static str,
        module: &g::ShaderModule,
        fragment: &str,
        format: g::TextureFormat,
        reads: Reads,
    ) -> Pass {
        Pass::reading(device, cache, label, module, fragment, format, reads, None)
    }

    /// As `new`, for a shader whose colour lets what its target holds show through:
    /// `draw_on` says what that is.
    pub fn over(
        device: &g::Device,
        cache: Option<&g::PipelineCache>,
        label: &'static str,
        module: &g::ShaderModule,
        fragment: &str,
        format: g::TextureFormat,
        reads: Reads,
    ) -> Pass {
        Pass::reading(device, cache, label, module, fragment, format, reads, Some(g::BlendState::PREMULTIPLIED_ALPHA_BLENDING))
    }

    #[allow(clippy::too_many_arguments)]
    fn reading(
        device: &g::Device,
        cache: Option<&g::PipelineCache>,
        label: &'static str,
        module: &g::ShaderModule,
        fragment: &str,
        format: g::TextureFormat,
        reads: Reads,
        blend: Option<g::BlendState>,
    ) -> Pass {
        let given: &[(u32, Given)] = match reads {
            Reads::Nothing => &[(0, Given::Numbers)],
            Reads::Smoothed => &[(0, Given::Numbers), (1, Given::Picture), (2, Given::Sampler)],
        };
        let pass = Pass::made(device, cache, label, module, fragment, format, given, blend);
        Pass { sampler: (reads == Reads::Smoothed).then(|| smooth_sampler(device)), ..pass }
    }

    /// A shader given exactly these bindings, for one whose module numbers them
    /// its own way. What fills them comes with `with`.
    pub fn given(
        device: &g::Device,
        cache: Option<&g::PipelineCache>,
        label: &'static str,
        module: &g::ShaderModule,
        fragment: &str,
        format: g::TextureFormat,
        given: &[(u32, Given)],
    ) -> Pass {
        Pass::made(device, cache, label, module, fragment, format, given, None)
    }

    #[allow(clippy::too_many_arguments)]
    fn made(
        device: &g::Device,
        cache: Option<&g::PipelineCache>,
        label: &'static str,
        module: &g::ShaderModule,
        fragment: &str,
        format: g::TextureFormat,
        given: &[(u32, Given)],
        blend: Option<g::BlendState>,
    ) -> Pass {
        let entry = |&(binding, given): &(u32, Given)| match given {
            Given::Numbers => uniform_entry(binding, g::ShaderStages::FRAGMENT),
            Given::Cells => texture_entry(binding, false),
            Given::Picture => texture_entry(binding, true),
            Given::Sampler => sampler_entry(binding, true),
            Given::Exact => sampler_entry(binding, false),
        };
        MADE_HERE.set(MADE_HERE.get() + 1);
        let entries: Vec<_> = given.iter().map(entry).collect();
        let layout = device.create_bind_group_layout(&g::BindGroupLayoutDescriptor { label: Some(label), entries: &entries });
        let pipeline_layout = device.create_pipeline_layout(&g::PipelineLayoutDescriptor {
            label: Some(label),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&g::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(&pipeline_layout),
            vertex: g::VertexState {
                module,
                entry_point: Some(tint_song::shader::VERTEX),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(g::FragmentState {
                module,
                entry_point: Some(fragment),
                compilation_options: Default::default(),
                targets: &[Some(g::ColorTargetState { format, blend, write_mask: g::ColorWrites::ALL })],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache,
        });
        Pass { pipeline, layout, sampler: None }
    }

    /// What one run of a pass made with `given` is given, binding by binding.
    pub fn with<'a>(&self, device: &g::Device, given: impl IntoIterator<Item = (u32, g::BindingResource<'a>)>) -> g::BindGroup {
        let entries: Vec<_> = given.into_iter().map(|(binding, resource)| g::BindGroupEntry { binding, resource }).collect();
        device.create_bind_group(&g::BindGroupDescriptor { label: None, layout: &self.layout, entries: &entries })
    }

    /// What one run of the pass is given: its numbers, and the texture it reads if it reads one.
    pub fn group(&self, device: &g::Device, numbers: &g::Buffer, reads: Option<&g::TextureView>) -> g::BindGroup {
        let mut entries = vec![g::BindGroupEntry { binding: 0, resource: numbers.as_entire_binding() }];
        if let Some(view) = reads {
            entries.push(g::BindGroupEntry { binding: 1, resource: seen(view) });
        }
        if let Some(sampler) = &self.sampler {
            entries.push(g::BindGroupEntry { binding: 2, resource: through(sampler) });
        }
        device.create_bind_group(&g::BindGroupDescriptor { label: None, layout: &self.layout, entries: &entries })
    }

    /// Runs the pass over all of `target`, replacing what was there.
    pub fn draw(&self, encoder: &mut g::CommandEncoder, target: &g::TextureView, group: &g::BindGroup) {
        self.draw_on(encoder, target, group, g::LoadOp::Clear(g::Color::TRANSPARENT), None);
    }

    /// Runs the pass over `part` of `target` (left, top, width and height in its pixels),
    /// or all of it, on top of what `load` leaves there.
    pub fn draw_on(
        &self,
        encoder: &mut g::CommandEncoder,
        target: &g::TextureView,
        group: &g::BindGroup,
        load: g::LoadOp<g::Color>,
        part: Option<[u32; 4]>,
    ) {
        self.draw_parts(encoder, target, group, load, part.as_slice());
    }

    /// Runs the pass over several parts of `target`, or with none over all of it.
    pub fn draw_parts(
        &self,
        encoder: &mut g::CommandEncoder,
        target: &g::TextureView,
        group: &g::BindGroup,
        load: g::LoadOp<g::Color>,
        parts: &[[u32; 4]],
    ) {
        let mut pass = begin(encoder, target, load);
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, group, &[]);
        if parts.is_empty() {
            pass.draw(0..3, 0..1);
        }
        for &[x, y, width, height] in parts {
            pass.set_scissor_rect(x, y, width, height);
            pass.draw(0..3, 0..1);
        }
    }
}

/// Where one slot puts a picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Place {
    /// Left, top, width and height in the window's pixels.
    pub rect: [f32; 4],
    /// The window's size in pixels.
    pub window: [f32; 2],
    /// The slot's corner radius in pixels.
    pub radius: f32,
    /// How much of the picture covers what is under it, 0 to 1.
    pub strength: f32,
    /// How many of eight bits' steps a grain of noise moves a channel by: some for a picture
    /// that holds more than eight, so that a gradient doesn't come out in bands.
    pub grain: f32,
    /// The colour it is darkened with, as the display takes it, and how much of that.
    pub dusk: [f32; 4],
}

/// How a `Blit` draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Way {
    /// Cut to its slot, over what is there.
    Cut,
    /// All over the window, in the place of what was there.
    Whole,
    /// The same at a share of its strength, which the pass says, over what is there.
    Share,
    /// Many small things, each at a place of its own.
    Strewn,
}

/// What a small thing that is `strewn` is told: four numbers, which its shader takes two at a time.
pub(crate) type Strewn = [f32; 4];

/// Rectangles of the window, each drawn from a picture and a block of numbers of its own.
/// As `new` makes it, it lays finished pictures at slots: scaled to cover them without
/// stretching, cut to their rounded corners, and decoded where the frame blends in linear light.
///
/// A picture without a gap in it that fills a window which doesn't blend in linear light can be laid
/// `whole`, by a shader with a fraction of the work. For every live background that is each frame.
pub(crate) struct Blit {
    /// The bytes in a slot's block of numbers.
    numbers: u64,
    recipe: Recipe,
    sampler: g::Sampler,
    /// What its shader reads besides, whichever picture it lays.
    beside: Option<g::TextureView>,
    /// By what they draw into, and how. One that isn't there yet draws nothing (`later`).
    pipelines: HashMap<(g::TextureFormat, Way), Arc<OnceLock<g::RenderPipeline>>>,
    /// One block of numbers per slot drawn in a frame, kept from frame to frame.
    slots: Vec<(g::Buffer, g::BindGroup)>,
    window: [f32; 2],
    /// The corners of what it draws, a strip of triangles.
    corners: u32,
}

/// What a `Blit`'s shaders are made from, which a thread can take along.
#[derive(Clone)]
struct Recipe {
    label: &'static str,
    module: g::ShaderModule,
    places: g::BindGroupLayout,
    pictures: g::BindGroupLayout,
    blend: g::BlendState,
}

impl Recipe {
    fn make(&self, device: &g::Device, format: g::TextureFormat, cache: Option<&g::PipelineCache>, way: Way) -> g::RenderPipeline {
        let Recipe { label, module, places, pictures, blend } = self;
        MADE_HERE.set(MADE_HERE.get() + 1);
        let (vertex, fragment) = match way {
            Way::Cut => ("quad_vertex", "quad_fragment"),
            Way::Whole | Way::Share => ("quad_vertex", "whole_fragment"),
            Way::Strewn => ("grain_vertex", "grain_fragment"),
        };
        let strewn = [Some(g::VertexBufferLayout {
            array_stride: size_of::<Strewn>() as u64,
            step_mode: g::VertexStepMode::Instance,
            attributes: &g::vertex_attr_array![0 => Float32x2, 1 => Float32x2],
        })];
        let layout = device.create_pipeline_layout(&g::PipelineLayoutDescriptor {
            label: Some(label),
            bind_group_layouts: &[Some(places), Some(pictures)],
            immediate_size: 0,
        });
        let share = g::BlendComponent {
            src_factor: g::BlendFactor::Constant,
            dst_factor: g::BlendFactor::OneMinusConstant,
            operation: g::BlendOperation::Add,
        };
        let blend = match way {
            Way::Cut | Way::Strewn => Some(*blend),
            Way::Share => Some(g::BlendState { color: share, alpha: share }),
            Way::Whole => None,
        };
        let target = g::ColorTargetState { format, blend, write_mask: g::ColorWrites::ALL };
        device.create_render_pipeline(&g::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(&layout),
            vertex: g::VertexState {
                module,
                entry_point: Some(vertex),
                compilation_options: Default::default(),
                buffers: if way == Way::Strewn { &strewn } else { &[] },
            },
            fragment: Some(g::FragmentState {
                module,
                entry_point: Some(fragment),
                compilation_options: Default::default(),
                targets: &[Some(target)],
            }),
            primitive: g::PrimitiveState { topology: g::PrimitiveTopology::TriangleStrip, ..Default::default() },
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache,
        })
    }
}

/// Something that is drawn with one `Blit`.
pub(crate) trait Part {
    fn blit(&mut self) -> &mut Blit;

    /// Makes the shaders for passes of these formats.
    fn ready(&mut self, device: &g::Device, formats: [g::TextureFormat; 2], cache: Option<&g::PipelineCache>) {
        self.blit().all_ready(device, formats, cache);
    }

    /// What is left to do for that, for whoever has the time. Until it is done the part draws nothing.
    fn later(&mut self, formats: [g::TextureFormat; 2]) -> Vec<Later> {
        let once = if formats[0] == formats[1] { &formats[..1] } else { &formats[..] };
        once.iter().filter_map(|format| self.blit().later(*format)).collect()
    }
}

/// A shader that is still to be made.
pub(crate) type Later = Box<dyn FnOnce(&Card) + Send>;

impl Blit {
    pub fn new(device: &g::Device) -> Blit {
        Blit::shaded(device, "backdrop place", include_str!("place.wgsl"), size_of::<[f32; 16]>() as u64)
    }

    /// Another with the same shaders, those that are still being made as well, and places of its own.
    pub fn twin(&self) -> Blit {
        let (recipe, sampler, beside) = (self.recipe.clone(), self.sampler.clone(), self.beside.clone());
        Blit { recipe, sampler, beside, pipelines: self.pipelines.clone(), slots: Vec::new(), ..*self }
    }

    /// As it is, but what its shader gives is no picture: it says how bright what is there comes out, twice as
    /// bright at 1 and as it is at a half.
    pub fn doubling(self) -> Blit {
        let color = g::BlendComponent { src_factor: g::BlendFactor::Dst, dst_factor: g::BlendFactor::Src, operation: g::BlendOperation::Add };
        let alpha = g::BlendComponent { src_factor: g::BlendFactor::Zero, dst_factor: g::BlendFactor::One, operation: g::BlendOperation::Add };
        Blit { recipe: Recipe { blend: g::BlendState { color, alpha }, ..self.recipe }, ..self }
    }

    /// As it is, but what it draws isn't a rectangle: its `quad_vertex` places so many corners.
    pub fn with_corners(self, corners: u32) -> Blit {
        Blit { corners, ..self }
    }

    /// One whose `quad_vertex` and `quad_fragment` are in `source`: the numbers come at
    /// binding 0 of group 0, the picture and its sampler at 0 and 1 of group 1.
    pub fn shaded(device: &g::Device, label: &'static str, source: &str, numbers: u64) -> Blit {
        Blit::beside(device, label, source, numbers, None)
    }

    /// The same for a shader that reads a texture of its own besides, at binding 2 of group 1.
    pub fn beside(device: &g::Device, label: &'static str, source: &str, numbers: u64, beside: Option<g::TextureView>) -> Blit {
        let more = beside.is_some().then(|| texture_entry(2, false));
        Blit { beside, ..Blit::reading(device, label, source, numbers, more) }
    }

    /// The same for a shader that reads so many `more` textures with each picture, from binding 2 of group 1 on,
    /// and through its sampler if it likes. They come with that (`pictures`).
    pub fn among(device: &g::Device, label: &'static str, source: &str, numbers: u64, more: u32) -> Blit {
        Blit::reading(device, label, source, numbers, (2..2 + more).map(|binding| texture_entry(binding, true)))
    }

    /// Every one of these shaders begins with `quad.wgsl`.
    fn reading(
        device: &g::Device,
        label: &'static str,
        source: &str,
        numbers: u64,
        more: impl IntoIterator<Item = g::BindGroupLayoutEntry>,
    ) -> Blit {
        let places = device.create_bind_group_layout(&g::BindGroupLayoutDescriptor {
            label: Some(label),
            entries: &[uniform_entry(0, g::ShaderStages::VERTEX_FRAGMENT)],
        });
        let entries: Vec<_> = [texture_entry(0, true), sampler_entry(1, true)].into_iter().chain(more).collect();
        let pictures = device.create_bind_group_layout(&g::BindGroupLayoutDescriptor { label: Some(label), entries: &entries });
        let blend = g::BlendState::PREMULTIPLIED_ALPHA_BLENDING;
        let source = [include_str!("quad.wgsl"), source].concat();
        Blit {
            numbers,
            recipe: Recipe { label, module: module(device, label, &source), places, pictures, blend },
            sampler: smooth_sampler(device),
            beside: None,
            pipelines: HashMap::new(),
            slots: Vec::new(),
            window: [1.0; 2],
            corners: 4,
        }
    }

    /// The pipeline for a pass whose target has `format`: the window's, or a
    /// layer's when Rune fades or blurs the slot in one.
    pub fn ready(&mut self, device: &g::Device, format: g::TextureFormat, cache: Option<&g::PipelineCache>) {
        self.make(device, format, cache, Way::Cut);
    }

    /// The pipelines for passes of all these formats.
    pub fn all_ready(&mut self, device: &g::Device, formats: [g::TextureFormat; 2], cache: Option<&g::PipelineCache>) {
        self.make_all(device, formats.map(|format| (format, Way::Cut)), cache);
    }

    /// The pipelines for what `lay` draws, with the `whole_fragment` of its source.
    pub fn whole_ready(&mut self, device: &g::Device, format: g::TextureFormat, cache: Option<&g::PipelineCache>) {
        self.make_all(device, [(format, Way::Whole), (format, Way::Share)], cache);
    }

    /// The same for what `strew` draws, with the `grain_vertex` and `grain_fragment` of its source.
    pub fn strewn_ready(&mut self, device: &g::Device, format: g::TextureFormat, cache: Option<&g::PipelineCache>) {
        self.make(device, format, cache, Way::Strewn);
    }

    /// What `ready` would do for that format, unless it is done.
    pub fn later(&mut self, format: g::TextureFormat) -> Option<Later> {
        self.make_later(format, Way::Cut)
    }

    /// The same of `whole_ready`.
    pub fn whole_later(&mut self, format: g::TextureFormat) -> Vec<Later> {
        [Way::Whole, Way::Share].into_iter().filter_map(|way| self.make_later(format, way)).collect()
    }

    fn make_later(&mut self, format: g::TextureFormat, way: Way) -> Option<Later> {
        let made = self.pipelines.entry((format, way)).or_default().clone();
        let recipe = self.recipe.clone();
        made.get().is_none().then(|| Box::new(move |card: &Card| _ = made.get_or_init(|| recipe.make(&card.device, format, card.cache.as_ref(), way))) as Later)
    }

    fn make(&mut self, device: &g::Device, format: g::TextureFormat, cache: Option<&g::PipelineCache>, way: Way) {
        self.pipelines.entry((format, way)).or_default().get_or_init(|| self.recipe.make(device, format, cache, way));
    }

    /// Asked for together, as in `at_once`. Asked every frame, it starts a thread only for what isn't there.
    fn make_all(&mut self, device: &g::Device, wanted: [(g::TextureFormat, Way); 2], cache: Option<&g::PipelineCache>) {
        let [first, second] = wanted;
        let other = self.pipelines.entry(second).or_default().clone();
        if first == second || other.get().is_some() {
            return self.make(device, first.0, cache, first.1);
        }
        let recipe = self.recipe.clone();
        thread::scope(|threads| {
            threads.spawn(|| _ = other.get_or_init(|| recipe.make(device, second.0, cache, second.1)));
            self.make(device, first.0, cache, first.1);
        });
    }

    /// A picture as a slot samples it.
    pub fn picture(&self, device: &g::Device, view: &g::TextureView) -> g::BindGroup {
        self.pictures(device, view, self.beside.as_slice())
    }

    /// The same with the textures its shader reads besides.
    pub fn pictures(&self, device: &g::Device, view: &g::TextureView, more: &[g::TextureView]) -> g::BindGroup {
        let given = [seen(view), through(&self.sampler)].into_iter().chain(more.iter().map(seen));
        let entries: Vec<_> = (0..).zip(given).map(|(binding, resource)| g::BindGroupEntry { binding, resource }).collect();
        device.create_bind_group(&g::BindGroupDescriptor { label: None, layout: &self.recipe.pictures, entries: &entries })
    }

    /// The buffer the `slot`th place of this frame is written to.
    pub fn slot(&mut self, device: &g::Device, slot: usize) -> &g::Buffer {
        while self.slots.len() <= slot {
            let buffer = uniforms(device, self.recipe.label, self.numbers);
            let group = device.create_bind_group(&g::BindGroupDescriptor {
                label: None,
                layout: &self.recipe.places,
                entries: &[g::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() }],
            });
            self.slots.push((buffer, group));
        }
        &self.slots[slot].0
    }

    pub fn set_window(&mut self, window: [f32; 2]) {
        self.window = window;
    }

    /// Draws `picture` at the `slot`th place into a pass whose target has
    /// `format` and whose top-left pixel is `origin` in the window: places are
    /// in window pixels, so inside a layer the viewport is moved to match, the
    /// way `rune-fx` places its own.
    pub fn draw(&self, pass: &mut g::RenderPass<'_>, format: g::TextureFormat, origin: [f32; 2], slot: usize, picture: &g::BindGroup) {
        self.put(pass, (format, Way::Cut), origin, slot, picture, None);
    }

    /// As `draw`, for a picture that is laid `whole`. Of one that comes or goes there is a `share`.
    pub fn lay(
        &self,
        pass: &mut g::RenderPass<'_>,
        format: g::TextureFormat,
        origin: [f32; 2],
        slot: usize,
        picture: &g::BindGroup,
        share: f32,
    ) {
        let share = f64::from(share);
        if share < 1.0 {
            pass.set_blend_constant(g::Color { r: share, g: share, b: share, a: share });
        }
        self.put(pass, (format, if share < 1.0 { Way::Share } else { Way::Whole }), origin, slot, picture, None);
    }

    /// Draws the first `count` of `things`, each where it says it is, by the numbers of the `slot`th place.
    pub fn strew(
        &self,
        pass: &mut g::RenderPass<'_>,
        format: g::TextureFormat,
        origin: [f32; 2],
        slot: usize,
        picture: &g::BindGroup,
        things: (&g::Buffer, u32),
    ) {
        self.put(pass, (format, Way::Strewn), origin, slot, picture, Some(things));
    }

    fn put(
        &self,
        pass: &mut g::RenderPass<'_>,
        way: (g::TextureFormat, Way),
        origin: [f32; 2],
        slot: usize,
        picture: &g::BindGroup,
        strewn: Option<(&g::Buffer, u32)>,
    ) {
        let (Some(pipeline), Some((_, place))) = (self.pipelines.get(&way).and_then(|made| made.get()), self.slots.get(slot)) else { return };
        if !origin[0].is_finite() || !origin[1].is_finite() {
            return;
        }
        let shifted = origin != [0.0; 2];
        if shifted {
            pass.set_viewport(-origin[0], -origin[1], self.window[0], self.window[1], 0.0, 1.0);
        }
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, place, &[]);
        pass.set_bind_group(1, picture, &[]);
        // What is strewn is a square each, whatever the shape of the rest.
        let corners = if strewn.is_some() { 4 } else { self.corners };
        if let Some((things, _)) = strewn {
            pass.set_vertex_buffer(0, things.slice(..));
        }
        pass.draw(0..corners, 0..strewn.map_or(1, |(_, count)| count));
        if shifted {
            pass.set_viewport(0.0, 0.0, self.window[0], self.window[1], 0.0, 1.0);
        }
    }
}

/// What share of a picture's width and of its height shows, so that it covers what is `width` by `height`
/// without stretching: it keeps its shape and loses what overhangs.
pub(crate) fn covering(picture: [u32; 2], [width, height]: [f32; 2]) -> [f32; 2] {
    let (own, wanted) = (picture[0] as f32 / picture[1].max(1) as f32, width / height.max(1.0));
    if own > wanted { [wanted / own, 1.0] } else { [1.0, own / wanted] }
}

impl Place {
    /// The block as the shader reads it. `linear` when the frame blends in
    /// linear light and the picture must be decoded on the way in.
    pub fn floats(self, picture: [u32; 2], linear: bool) -> [f32; 16] {
        let [x, y, width, height] = self.rect;
        let [right, down] = covering(picture, [width, height]);
        let [across, below] = self.window;
        let [r, g, b, much] = self.dusk;
        let [r, g, b] = [r, g, b].map(|channel| if linear { super::pane::decoded(channel) } else { channel });
        let linear = f32::from(u8::from(linear));
        [x, y, width, height, across, below, self.radius, linear, self.strength, self.grain / 255.0, right, down, r, g, b, much]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::render::{OFFSCREEN_FORMAT, Offscreen};

    #[test]
    fn a_picture_covers_its_slot_without_stretching() {
        // The same shape: all of it shows.
        assert_eq!(covering([1360, 860], [1360.0, 860.0]), [1.0; 2]);
        // A slot narrower than the picture shows a share of its width, and one wider than it a share of its height.
        let [narrow, wide] = [[430.0, 860.0], [1360.0, 430.0]].map(|slot| covering([1360, 860], slot));
        assert!((narrow[0] - 430.0 / 1360.0).abs() < 1e-5 && narrow[1] == 1.0, "{narrow:?}");
        assert!(wide[0] == 1.0 && (wide[1] - 0.5).abs() < 1e-5, "{wide:?}");
        let place = Place { rect: [10.0, 20.0, 96.0, 58.0], window: [940.0, 600.0], radius: 9.0, strength: 0.4, grain: 1.0, dusk: [0.0, 0.5, 1.0, 0.2] };
        assert_eq!(place.floats([96, 58], false), [10.0, 20.0, 96.0, 58.0, 940.0, 600.0, 9.0, 0.0, 0.4, 1.0 / 255.0, 1.0, 1.0, 0.0, 0.5, 1.0, 0.2]);
        // A frame that blends in linear light says so, and so does what darkens it blend there.
        let light = place.floats([96, 58], true);
        assert!(light[7] == 1.0 && (light[13] - 0.214).abs() < 0.001, "{light:?}");
    }

    /// A picture over the whole window looks the same whichever way it is laid.
    #[test]
    fn a_whole_picture_is_what_the_slower_way_shows() {
        let Some(card) = rune::render::Gpu::test_headless() else { return };
        const SIZE: [u32; 2] = [320, 200];
        let pixels: Vec<u8> = (0..SIZE[0] * SIZE[1]).flat_map(|at| [at % 251, at / 320, at % 7 * 36, 255].map(|channel| channel as u8)).collect();
        // A window of the picture's shape, and one that shows a part of it, larger.
        for window in [SIZE, [400, 300]] {
            let picture = written(&card.device, "picture", SIZE);
            write(&card.queue, &picture, SIZE, &pixels);
            let [across, down] = window.map(|side| side as f32);
            let place = Place { rect: [0.0, 0.0, across, down], window: [across, down], radius: 0.0, strength: 1.0, grain: 0.0, dusk: [0.1, 0.05, 0.2, 0.3] };
            let mut blit = Blit::new(&card.device);
            blit.ready(&card.device, OFFSCREEN_FORMAT, None);
            blit.whole_ready(&card.device, OFFSCREEN_FORMAT, None);
            card.queue.write_buffer(blit.slot(&card.device, 0), 0, bytemuck::cast_slice(&place.floats(SIZE, false)));
            let seen = blit.picture(&card.device, &picture.create_view(&Default::default()));
            let [slow, whole] = [false, true].map(|whole| {
                let off = Offscreen::new(&card.device, window[0], window[1]);
                let mut encoder = card.device.create_command_encoder(&Default::default());
                let mut pass = begin(&mut encoder, &off.view, g::LoadOp::Clear(g::Color::WHITE));
                if whole {
                    blit.lay(&mut pass, OFFSCREEN_FORMAT, [0.0; 2], 0, &seen, 1.0)
                } else {
                    blit.draw(&mut pass, OFFSCREEN_FORMAT, [0.0; 2], 0, &seen)
                }
                drop(pass);
                off.copy(&mut encoder);
                card.queue.submit([encoder.finish()]);
                off.read(&card.device)
            });
            let apart = slow.iter().zip(&whole).map(|(a, b)| a.abs_diff(*b)).max();
            assert!(apart <= Some(1) && slow.iter().any(|channel| *channel > 150), "{apart:?} in a window of {window:?}");
        }
    }

    #[test]
    fn passes_made_at_once_are_all_there_or_none_is_and_what_a_card_has_against_one_ends_nothing() {
        let Some(gpu) = rune::render::Gpu::test_headless() else { return };
        let shader = "@fragment fn whole() -> @location(0) vec4f { return vec4f(1.0); }";
        let module = module(&gpu.device, "test", &format!("{}\n{shader}", tint_song::shader::PRELUDE));
        let asked = |second, gone| {
            let wanted: [Wanted<'_>; 2] = [("one", "whole", PICTURE, &[]), ("two", second, PICTURE, &[])];
            Pass::all(&gpu.device, None, &module, wanted, &move || gone).is_some()
        };
        assert!(asked("whole", false));
        // The thread that made it is told, not the one that asked for all of them.
        assert!(!asked("there_is_none", false));
        assert!(!asked("whole", true));
    }

    /// Two cells side by side work out the corners they share each for itself, and what a compiler makes of
    /// that may round one way here and another there. A thousandth before a line of the grid and on it both
    /// noises have to say the same, or what is drawn with them has an edge there. Each is drawn by a shader
    /// of its own: Intel's driver only takes a sum apart that is used once, and two noises at the same places
    /// share theirs, so side by side they look faultless.
    #[test]
    fn no_noise_has_an_edge_between_its_cells() {
        let Some(card) = rune::render::Gpu::test_headless() else { return };
        let steps = [
            ("across, the ink's", "noise(vec2f(near, along)) - noise(vec2f(at.x, along))"),
            ("down, the ink's", "noise(vec2f(along, near)) - noise(vec2f(along, at.x))"),
            ("across, the metal's", "soft(vec2f(near, along), still).x - soft(vec2f(at.x, along), still).x"),
            ("down, the metal's", "soft(vec2f(along, near), still).x - soft(vec2f(along, at.x), still).x"),
        ];
        for (noise, step) in steps {
            // Each pixel is a line of the grid, and a cell along it.
            let edges = "
                @fragment fn edges(in: Vertex) -> @location(0) vec4f {
                    let at = floor(in.position.xy) - vec2f(96.0, 32.0);
                    let near = at.x - 1.0 / 1024.0;
                    let along = at.y + 0.37;
                    let still = vec2f(0.0);
                    return vec4f(abs(STEP));
                }";
            let source = [tint_song::shader::PRELUDE, include_str!("mercury.wgsl"), &edges.replace("STEP", step)].concat();
            let module = module(&card.device, "test", &source);
            let pass = Pass::new(&card.device, None, "test", &module, "edges", OFFSCREEN_FORMAT, Reads::Nothing);
            let group = pass.group(&card.device, &uniforms(&card.device, "test", 256), None);
            let off = Offscreen::new(&card.device, 256, 64);
            let mut encoder = card.device.create_command_encoder(&Default::default());
            pass.draw(&mut encoder, &off.view, &group);
            off.copy(&mut encoder);
            card.queue.submit([encoder.finish()]);
            let pixels = off.read(&card.device);
            let most = pixels.iter().step_by(4).max().expect("pixels");
            let steps = pixels.iter().step_by(4).filter(|step| **step > 1).count();
            assert_eq!(steps, 0, "{noise} noise has a step at {steps} of 16384 places, up to {most} of 255");
        }
    }
}
