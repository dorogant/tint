//! GPU storage for the moving grains and a light buffer for their additive splats.

use std::mem::size_of;

use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;

use crate::{BackgroundAnimator, SandStep, shader};

const LIGHT_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Grain {
    position: [f32; 2],
    heat: f32,
    seed: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniforms {
    step: SandStep,
    colors: [[f32; 4]; 4],
    frame: [f32; 4],
    light: [f32; 4],
}

pub(crate) struct Sand {
    step: wgpu::ComputePipeline,
    splat: wgpu::RenderPipeline,
    composite: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
    surface: Option<Surface>,
}

struct Surface {
    size: (u32, u32),
    time: f64,
    count: u32,
    grains: wgpu::Buffer,
    uniforms: wgpu::Buffer,
    light: wgpu::TextureView,
    step: wgpu::BindGroup,
    splat: wgpu::BindGroup,
    composite: wgpu::BindGroup,
}

impl Sand {
    pub(crate) fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Chladni sand"),
            source: wgpu::ShaderSource::Wgsl(shader::chladni().into()),
        });
        let step = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("Chladni step"),
            layout: None,
            module: &module,
            entry_point: Some("sand_step"),
            compilation_options: Default::default(),
            cache: None,
        });
        let add = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add };
        let splat = Self::pipeline(device, &module, "Chladni grains",
            wgpu::VertexState {
                module: &module,
                entry_point: Some("sand_vertex"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: size_of::<Grain>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32],
                })],
            },
            "sand_grain", wgpu::PrimitiveTopology::TriangleStrip,
            wgpu::ColorTargetState { format: LIGHT_FORMAT, blend: Some(wgpu::BlendState { color: add, alpha: add }), write_mask: wgpu::ColorWrites::COLOR },
        );
        let composite = Self::pipeline(device, &module, "Chladni light",
            wgpu::VertexState { module: &module, entry_point: Some(shader::VERTEX), compilation_options: Default::default(), buffers: &[] },
            if format.is_srgb() { "sand_composite_srgb" } else { "sand_composite" }, wgpu::PrimitiveTopology::TriangleList,
            wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL },
        );
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Self { step, splat, composite, sampler, surface: None }
    }

    fn pipeline(device: &wgpu::Device, module: &wgpu::ShaderModule, label: &str, vertex: wgpu::VertexState<'_>, fragment: &str,
                topology: wgpu::PrimitiveTopology, target: wgpu::ColorTargetState) -> wgpu::RenderPipeline {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: None,
            vertex,
            primitive: wgpu::PrimitiveState { topology, ..Default::default() },
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState { module, entry_point: Some(fragment), compilation_options: Default::default(), targets: &[Some(target)] }),
            multiview_mask: None,
            cache: None,
        })
    }

    pub(crate) fn release(&mut self) {
        self.surface = None;
    }

    /// The light buffer's bytes, for the renderer's count of what it holds.
    pub(crate) fn texture_bytes(&self) -> u64 {
        self.surface.as_ref().map_or(0, |surface| u64::from(surface.size.0) * u64::from(surface.size.1) * 4)
    }

    fn prepare(&self, device: &wgpu::Device, size: (u32, u32), time: f64) -> Surface {
        let count = (size.0.saturating_mul(size.1) / 32).clamp(2_000, 28_000);
        let aspect = size.0 as f32 / size.1 as f32;
        let initial: Vec<_> = (0..count).map(|id| seed_grain(id, aspect)).collect();
        let grains = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Chladni grains"),
            contents: bytemuck::cast_slice(&initial),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::VERTEX,
        });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Chladni uniforms"),
            size: size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let light = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Chladni light"),
            size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: LIGHT_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        }).create_view(&Default::default());
        let uniform = wgpu::BindGroupEntry { binding: 0, resource: uniforms.as_entire_binding() };
        let step = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Chladni step"), layout: &self.step.get_bind_group_layout(0),
            entries: &[uniform.clone(), wgpu::BindGroupEntry { binding: 1, resource: grains.as_entire_binding() }],
        });
        let splat = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Chladni grains"), layout: &self.splat.get_bind_group_layout(0), entries: &[uniform.clone()],
        });
        let composite = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Chladni light"), layout: &self.composite.get_bind_group_layout(0),
            entries: &[uniform, wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&light) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&self.sampler) }],
        });
        Surface { size, time, count, grains, uniforms, light, step, splat, composite }
    }

    pub(crate) fn encode(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder,
                         target: &wgpu::TextureView, animator: &BackgroundAnimator, width: f32, height: f32) {
        let size = (width.max(1.0) as u32, height.max(1.0) as u32);
        let time = animator.elapsed();
        if self.surface.as_ref().is_none_or(|surface| surface.size != size || surface.time > time) {
            self.surface = Some(self.prepare(device, size, time));
        }
        let surface = self.surface.as_mut().unwrap();
        let dt = (time - surface.time) as f32;
        surface.time = time;
        let configuration = animator.configuration();
        let palette = animator.colors();
        let pale = std::array::from_fn(|channel| 0.7 + 0.3 * palette.iter().map(|color| color[channel]).sum::<f32>() / palette.len() as f32);
        let (energy, glint) = animator.sand_light();
        let uniforms = Uniforms {
            step: animator.sand_step(width, height, dt, surface.count),
            colors: [palette[0], palette[1], pale, palette[2]].map(|color| {
                let [red, green, blue] = color.map(|channel| channel.max(0.06).powf(1.6));
                [red, green, blue, 1.0]
            }),
            frame: [width, height, ((time * 30.0) % 4096.0) as f32, (height / 480.0).clamp(0.0, 0.9) + 1.35],
            light: [configuration.glow, configuration.blur, energy, glint],
        };
        queue.write_buffer(&surface.uniforms, 0, bytemuck::bytes_of(&uniforms));
        if dt > 0.0 && uniforms.step.state[2] > 0.0 && (uniforms.step.plate[3] > 0.0 || uniforms.step.motion[2] > 0.001) {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("Chladni step"), timestamp_writes: None });
            pass.set_pipeline(&self.step);
            pass.set_bind_group(0, &surface.step, &[]);
            pass.dispatch_workgroups(surface.count.div_ceil(64), 1, 1);
        }
        {
            let mut pass = render_pass(encoder, &surface.light, "Chladni grains");
            pass.set_pipeline(&self.splat);
            pass.set_bind_group(0, &surface.splat, &[]);
            pass.set_vertex_buffer(0, surface.grains.slice(..));
            pass.draw(0..4, 0..surface.count);
        }
        let mut pass = render_pass(encoder, target, "Chladni light");
        pass.set_pipeline(&self.composite);
        pass.set_bind_group(0, &surface.composite, &[]);
        pass.draw(0..3, 0..1);
    }
}

fn seed_grain(id: u32, aspect: f32) -> Grain {
    let mut seed = id.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
    let mut sample = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as f32 / 16_777_216.0
    };
    let x = 2.0 * sample() - 1.0;
    let loose_y = 2.0 * sample() - 1.0;
    let scatter = sample();
    let jitter = (sample() - 0.5) * 0.032;
    let side = aspect.max(1.0);
    let plate_x = x * aspect / side;
    let mut y = loose_y;
    if scatter < 0.78 {
        let mut distance = f32::INFINITY;
        for offset in [-5.0, -3.0, -1.0, 1.0, 3.0, 5.0] {
            for direction in [-1.0, 1.0] {
                let node = (offset / 3.0 + direction * plate_x) * side;
                if node.abs() <= 1.0 && (node - loose_y).abs() < distance {
                    distance = (node - loose_y).abs();
                    y = node;
                }
            }
        }
    }
    Grain { position: [x, (y + jitter).clamp(-1.0, 1.0)], heat: 0.0, seed }
}

fn render_pass<'a>(encoder: &'a mut wgpu::CommandEncoder, target: &wgpu::TextureView, label: &str) -> wgpu::RenderPass<'a> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target, depth_slice: None, resolve_target: None,
            ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
        })],
        depth_stencil_attachment: None, timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
    })
}
