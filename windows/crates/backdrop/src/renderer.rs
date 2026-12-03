//! Draws a live background with wgpu: Direct3D 12 on Windows, Metal on a Mac.
//! The counterpart of `BackgroundRenderer.makePipelines` and `encode` in
//! Sources/Floe/Views/ReactiveBackground.swift. The window, its surface and the
//! clock that asks for frames are the app's.
//!
//! The Mac draws into a `CAMetalLayer` of `bgra8Unorm` with no colour space set,
//! not opaque: the shader's values go to the screen as they are, premultiplied
//! by an alpha of 0.9, and the system lays the layer over the cover backdrop.
//! To show the same picture the target here should be `Bgra8Unorm` (or
//! `Rgba8Unorm`), presented with premultiplied alpha. A target whose format ends
//! in `Srgb` gets the same picture, because the shader decodes what the GPU will
//! encode, but not quite the same bytes (9% of them one code value off on an
//! M3), so take the plain format where there is a choice.

use std::fmt;

use crate::animator::{BackgroundAnimator, BackgroundKind, FluidUniforms};
use crate::sand::Sand;
use crate::shader;

/// The GPU refused a shader or a pipeline. The Mac shows "live background
/// unavailable" for this and goes on without one.
#[derive(Debug, Clone)]
pub struct RendererError(pub String);

impl fmt::Display for RendererError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the live background can't be drawn: {}", self.0)
    }
}

impl std::error::Error for RendererError {}

/// One full-screen pass: its pipeline, and the uniforms it reads, made once.
struct Pass {
    pipeline: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
}

impl Pass {
    /// A triangle over the whole target that overwrites every pixel, as each of
    /// the Mac's pipelines is: no blending, no depth, one uniform block.
    fn new(device: &wgpu::Device, label: &str, source: &str, fragment: &str, format: wgpu::TextureFormat, uniform_size: u64) -> Pass {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(label),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some(label),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: wgpu::BufferSize::new(uniform_size),
                },
                count: None,
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some(label),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some(shader::VERTEX),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some(fragment),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: uniform_size,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(label),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniforms.as_entire_binding() }],
        });
        Pass { pipeline, uniforms, bind_group }
    }

    fn encode(&self, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView, label: &str) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some(label),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                // The triangle covers every pixel; clearing first costs nothing
                // and leaves no stale frame behind if a driver disagrees.
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.draw(0..3, 0..1);
    }
}

/// Pipelines built once for one target format. Chladni is compiled the first
/// time it is selected, and allocates grain and light storage on selection or resize.
/// Steady-state frames reuse that storage.
pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    format: wgpu::TextureFormat,
    fluid: Pass,
    scenes: Option<Result<Pass, RendererError>>,
    sand: Option<Result<Sand, RendererError>>,
}

fn checked_pipeline<T>(device: &wgpu::Device, create: impl FnOnce() -> T) -> Result<T, RendererError> {
    let internal = device.push_error_scope(wgpu::ErrorFilter::Internal);
    let memory = device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
    let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let pipeline = create();
    let mut error = None;
    for scope in [validation, memory, internal] {
        let reported = pollster::block_on(scope.pop());
        error = error.or(reported);
    }
    match error {
        Some(error) => Err(RendererError(error.to_string())),
        None => Ok(pipeline),
    }
}

impl Renderer {
    /// Compiles Fluid for a target of `format` without requiring Chladni support.
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Result<Renderer, RendererError> {
        let fragment = if format.is_srgb() { shader::FLUID_FRAGMENT_SRGB } else { shader::FLUID_FRAGMENT };
        let fluid = checked_pipeline(device, || Pass::new(device, "fluid", &shader::fluid(), fragment, format, size_of::<FluidUniforms>() as u64))?;
        Ok(Renderer { device: device.clone(), queue: queue.clone(), format, fluid, scenes: None, sand: None })
    }

    /// Compiles Chladni on first use; remember a driver failure for this device.
    pub fn prepare_chladni(&mut self) -> Result<(), &RendererError> {
        self.sand.get_or_insert_with(|| checked_pipeline(&self.device, || Sand::new(&self.device, self.format)))
            .as_ref().map(|_| ())
    }

    pub fn prepare_scenes(&mut self) -> Result<(), &RendererError> {
        self.scenes.get_or_insert_with(|| checked_pipeline(&self.device, || {
            let fragment = if self.format.is_srgb() { "scene_srgb" } else { "scene_fragment" };
            Pass::new(&self.device, "scenes", &shader::scenes(), fragment, self.format, size_of::<[[f32; 4]; 7]>() as u64)
        })).as_ref().map(|_| ())
    }

    /// The format the pipelines were built for; a target of another one needs another renderer.
    pub fn format(&self) -> wgpu::TextureFormat {
        self.format
    }

    /// Encodes one frame of the animator's current state into `target`, which
    /// is `width` by `height` pixels (`BackgroundRenderer.encode`).
    ///
    /// The uniforms reach the GPU with the next `Queue::submit`, so encode one
    /// frame, submit, then encode the next: two frames in one submission would
    /// both be drawn with the second one's uniforms.
    pub fn encode(&mut self, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView, animator: &BackgroundAnimator, width: f32, height: f32) {
        let chladni = animator.configuration().kind == BackgroundKind::Chladni && self.prepare_chladni().is_ok();
        if let Some(Ok(sand)) = &mut self.sand {
            if chladni {
                sand.encode(&self.device, &self.queue, encoder, target, animator, width, height);
                return;
            }
            sand.release();
        }
        if matches!(animator.configuration().kind, BackgroundKind::Beams | BackgroundKind::Rain | BackgroundKind::Highway)
            && self.prepare_scenes().is_ok() && let Some(Ok(pass)) = &self.scenes {
            self.queue.write_buffer(&pass.uniforms, 0, bytemuck::bytes_of(&animator.scene_uniforms(width, height)));
            pass.encode(encoder, target, "scene");
            return;
        }
        self.encode_fluid(encoder, target, &animator.fluid_uniforms(width, height));
    }

    /// One frame of Fluid from uniforms as given, for holding the picture to the Mac's.
    pub fn encode_fluid(&self, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView, uniforms: &FluidUniforms) {
        self.queue.write_buffer(&self.fluid.uniforms, 0, bytemuck::bytes_of(uniforms));
        self.fluid.encode(encoder, target, "fluid");
    }

    /// Encodes and submits one frame. The app presents its surface afterwards.
    pub fn draw(&mut self, target: &wgpu::TextureView, animator: &BackgroundAnimator, width: f32, height: f32) -> wgpu::SubmissionIndex {
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("live background") });
        self.encode(&mut encoder, target, animator, width, height);
        self.queue.submit([encoder.finish()])
    }
}
