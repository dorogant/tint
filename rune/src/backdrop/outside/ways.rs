//! What the many things beyond a window are drawn with: shaders that place a card or a block for each of
//! a list, with what is nearer hiding what is farther.

use super::super::gpu::{self, Card, Gone, Pass, Reads, Sizes};
use crate::app::Tint;
use rune::compose::Frame;
use rune_gpu as g;
use std::ops::Range;
use tint_song::shader::train as shader;

/// How near something is is kept as one over how far, so that a hill a kilometre off is told from the
/// sky behind it as well as a mast from the bush beside it. Nearer is more, and nothing at all is 0.
const DEPTH: g::TextureFormat = g::TextureFormat::Depth32Float;

/// What a thing in a picture does with what is nearer, and with what is farther.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::backdrop) enum Depth {
    /// Nothing is nearer or farther there.
    None,
    /// What is nearer hides it; it hides nothing.
    Seen,
    /// The same, and it hides what is farther.
    Solid,
}

/// One way of drawing a list of things: with which of a module's shaders, into what, and how.
#[derive(Clone, Copy)]
pub(in crate::backdrop) struct Way {
    pub label: &'static str,
    pub shaders: [&'static str; 2],
    /// What each of the things is told: so many rows of four numbers.
    pub rows: usize,
    pub format: g::TextureFormat,
    pub blend: Option<g::BlendState>,
    pub depth: Depth,
    pub samples: u32,
}

/// The rows a thing is told in, as its shader numbers them.
const ROWS: [g::VertexAttribute; 8] = g::vertex_attr_array![
    0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4, 5 => Float32x4, 6 => Float32x4, 7 => Float32x4
];

impl Way {
    /// These of one module, which are all given the same: made at once, unless `gone` says that nobody waits for them.
    pub fn all<const N: usize>(card: &Card, gone: Gone<'_>, source: &str, given: &g::BindGroupLayout, ways: [Way; N]) -> Option<[g::RenderPipeline; N]> {
        if gone() {
            return None;
        }
        let (device, cache) = (&card.device, card.cache.as_ref());
        let module = gpu::module(device, "outside", source);
        let layout = device.create_pipeline_layout(&g::PipelineLayoutDescriptor {
            label: Some("outside"),
            bind_group_layouts: &[Some(given)],
            immediate_size: 0,
        });
        gpu::whole(gpu::at_once(ways, |way| gpu::sound(device, way.label, || (!gone()).then(|| way.make(device, cache, &module, &layout)))))
    }

    fn make(self, device: &g::Device, cache: Option<&g::PipelineCache>, module: &g::ShaderModule, layout: &g::PipelineLayout) -> g::RenderPipeline {
        let Way { label, shaders: [vertex, fragment], rows, format, blend, depth, samples } = self;
        let each = [Some(g::VertexBufferLayout {
            array_stride: (rows * size_of::<[f32; 4]>()) as u64,
            step_mode: g::VertexStepMode::Instance,
            attributes: &ROWS[..rows],
        })];
        device.create_render_pipeline(&g::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(layout),
            vertex: g::VertexState {
                module,
                entry_point: Some(vertex),
                compilation_options: Default::default(),
                buffers: if rows > 0 { &each } else { &[] },
            },
            fragment: Some(g::FragmentState {
                module,
                entry_point: Some(fragment),
                compilation_options: Default::default(),
                targets: &[Some(g::ColorTargetState { format, blend, write_mask: g::ColorWrites::ALL })],
            }),
            primitive: Default::default(),
            depth_stencil: (depth != Depth::None).then(|| g::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(depth == Depth::Solid),
                depth_compare: Some(g::CompareFunction::GreaterEqual),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: g::MultisampleState { count: samples, ..Default::default() },
            multiview_mask: None,
            cache,
        })
    }
}

const fn part(src_factor: g::BlendFactor, dst_factor: g::BlendFactor, operation: g::BlendOperation) -> g::BlendComponent {
    g::BlendComponent { src_factor, dst_factor, operation }
}

const fn alike(part: g::BlendComponent) -> Option<g::BlendState> {
    Some(g::BlendState { color: part, alpha: part })
}

/// Light upon light.
pub(in crate::backdrop) const ADDED: Option<g::BlendState> = alike(part(g::BlendFactor::One, g::BlendFactor::One, g::BlendOperation::Add));
/// The more of the two.
pub(in crate::backdrop) const MOST: Option<g::BlendState> = alike(part(g::BlendFactor::One, g::BlendFactor::One, g::BlendOperation::Max));
/// Over what is there. A picture's fourth number is how near a pixel is: for these the pass says that.
pub(in crate::backdrop) const OVER: Option<g::BlendState> = Some(g::BlendState {
    color: part(g::BlendFactor::One, g::BlendFactor::OneMinusSrcAlpha, g::BlendOperation::Add),
    alpha: part(g::BlendFactor::Constant, g::BlendFactor::OneMinusSrcAlpha, g::BlendOperation::Add),
});

/// Where a pass keeps how near things are, for as long as it takes.
pub(in crate::backdrop) fn depth(device: &g::Device, size: [u32; 2], samples: u32) -> g::TextureView {
    canvas(device, "outside depth", size, DEPTH, samples)
}

/// A texture that nothing reads but the pass that draws into it.
pub(in crate::backdrop) fn canvas(device: &g::Device, label: &str, size: [u32; 2], format: g::TextureFormat, samples: u32) -> g::TextureView {
    let texture = device.create_texture(&g::TextureDescriptor {
        label: Some(label),
        size: g::Extent3d { width: size[0].max(1), height: size[1].max(1), depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: samples,
        dimension: g::TextureDimension::D2,
        format,
        usage: g::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    texture.create_view(&Default::default())
}

/// A pass that begins with nothing in `view`, and everything as far off as can be.
pub(in crate::backdrop) fn begin<'a>(encoder: &'a mut g::CommandEncoder, view: &g::TextureView, depth: &g::TextureView) -> g::RenderPass<'a> {
    let clear = g::Operations { load: g::LoadOp::Clear(g::Color::TRANSPARENT), store: g::StoreOp::Store };
    pass(encoder, view, None, clear, depth, g::Operations { load: g::LoadOp::Clear(0.0), store: g::StoreOp::Discard })
}

/// One of several passes that draw the same picture with several samples a pixel. The first begins with
/// nothing, and the last ends with one of each in `into`.
pub(in crate::backdrop) fn one_of_many<'a>(
    encoder: &'a mut g::CommandEncoder,
    view: &g::TextureView,
    into: &g::TextureView,
    depth: &g::TextureView,
    [first, last]: [bool; 2],
) -> g::RenderPass<'a> {
    let store = if last { g::StoreOp::Discard } else { g::StoreOp::Store };
    let color = if first { g::LoadOp::Clear(g::Color::TRANSPARENT) } else { g::LoadOp::Load };
    let near = if first { g::LoadOp::Clear(0.0) } else { g::LoadOp::Load };
    pass(encoder, view, last.then_some(into), g::Operations { load: color, store }, depth, g::Operations { load: near, store })
}

fn pass<'a>(
    encoder: &'a mut g::CommandEncoder,
    view: &g::TextureView,
    into: Option<&g::TextureView>,
    color: g::Operations<g::Color>,
    depth: &g::TextureView,
    near: g::Operations<f32>,
) -> g::RenderPass<'a> {
    encoder.begin_render_pass(&g::RenderPassDescriptor {
        label: None,
        color_attachments: &[Some(g::RenderPassColorAttachment { view, depth_slice: None, resolve_target: into, ops: color })],
        depth_stencil_attachment: Some(g::RenderPassDepthStencilAttachment { view: depth, depth_ops: Some(near), stencil_ops: None }),
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    })
}

/// Lays a picture down in such a format, as large as one likes.
pub(in crate::backdrop) fn halving(card: &Card, format: g::TextureFormat, gone: Gone<'_>) -> Option<Pass> {
    let module = gpu::module(&card.device, "outside halved", &shader::lens());
    gpu::sound(&card.device, "outside halved", || {
        (!gone()).then(|| Pass::new(&card.device, card.cache.as_ref(), "outside halved", &module, shader::TAKEN_FRAGMENT, format, Reads::Smoothed))
    })
}

/// Makes the smaller sizes, each of the one before it.
pub(in crate::backdrop) fn halve(encoder: &mut g::CommandEncoder, device: &g::Device, halving: &Pass, sizes: &Sizes) {
    let all = told(device, &[1.0, 1.0, 0.0, 0.0]);
    for pair in sizes.each.windows(2) {
        halving.draw(encoder, &pair[1], &halving.group(device, &all, Some(&pair[0])));
    }
}

/// A list of things as the shaders read it. It keeps the room of the longest it has been.
#[derive(Default)]
pub(in crate::backdrop) struct Many {
    list: Option<(g::Buffer, usize)>,
    count: u32,
}

impl Many {
    pub fn tell<T: bytemuck::Pod>(&mut self, f: &mut Frame<'_, Tint>, things: &[T]) {
        let bytes: &[u8] = bytemuck::cast_slice(things);
        self.count = things.len() as u32;
        if bytes.is_empty() {
            return;
        }
        if self.list.as_ref().is_none_or(|(_, room)| *room < bytes.len()) {
            // Half as much again: a town comes into sight house by house, and each would want a new one.
            let room = (bytes.len() * 3 / 2).next_multiple_of(256);
            let buffer = f.device.create_buffer(&g::BufferDescriptor {
                label: Some("outside things"),
                size: room as u64,
                usage: g::BufferUsages::VERTEX | g::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.list = Some((buffer, room));
        }
        if let Some((buffer, _)) = &self.list {
            f.write_buffer(buffer, 0, bytes);
        }
    }

    /// Draws all of them, each with so many corners.
    pub fn draw(&self, pass: &mut g::RenderPass<'_>, corners: u32) {
        self.draw_some(pass, corners, 0..self.count);
    }

    pub fn draw_some(&self, pass: &mut g::RenderPass<'_>, corners: u32, which: Range<u32>) {
        if let Some((buffer, _)) = self.list.as_ref().filter(|_| !which.is_empty()) {
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.draw(0..corners, which);
        }
    }

    pub fn count(&self) -> u32 {
        self.count
    }
}

/// What a module's shaders are given, in the order they number it.
pub(in crate::backdrop) fn layout(device: &g::Device, entries: &[g::BindGroupLayoutEntry]) -> g::BindGroupLayout {
    device.create_bind_group_layout(&g::BindGroupLayoutDescriptor { label: Some("outside"), entries })
}

/// Numbers that place the things as well as colour them.
pub(in crate::backdrop) fn numbers(binding: u32) -> g::BindGroupLayoutEntry {
    gpu::uniform_entry(binding, g::ShaderStages::VERTEX_FRAGMENT)
}

pub(in crate::backdrop) fn group<const N: usize>(device: &g::Device, layout: &g::BindGroupLayout, given: [g::BindingResource<'_>; N]) -> g::BindGroup {
    let mut binding = 0..;
    let entries = given.map(|resource| g::BindGroupEntry { binding: binding.next().unwrap_or(0), resource });
    device.create_bind_group(&g::BindGroupDescriptor { label: None, layout, entries: &entries })
}

/// Numbers that never change.
pub(in crate::backdrop) fn told(device: &g::Device, numbers: &[f32]) -> g::Buffer {
    use rune_gpu::util::{BufferInitDescriptor, DeviceExt};
    device.create_buffer_init(&BufferInitDescriptor { label: Some("outside numbers"), contents: bytemuck::cast_slice(numbers), usage: g::BufferUsages::UNIFORM })
}
