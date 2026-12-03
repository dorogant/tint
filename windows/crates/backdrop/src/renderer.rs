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

use crate::animator::{BackgroundAnimator, BackgroundConfiguration, BackgroundKind, BeamUniforms, FluidUniforms, HighwayScene, RainUniforms};
use crate::sand::Sand;
use crate::shader;
use crate::stages::{Beams, Highway, Rain};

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

/// A kind's pipelines once it has been chosen, or why the GPU refused them.
type Stage<T> = Option<Result<T, RendererError>>;

/// The moment and the settings of Highway's street as last drawn (`Targets.streetDrawn`).
struct StreetDrawn {
    elapsed: f64,
    configuration: BackgroundConfiguration,
}

/// Fluid's pipeline is built with the renderer. Every other kind's are
/// compiled the first time it is chosen (`prepare`), and kept. What a kind
/// draws into on the way to the target is made when it is first drawn at a
/// size and given back when another kind is drawn; a steady frame makes nothing.
pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    format: wgpu::TextureFormat,
    fluid: Pass,
    beams: Stage<Beams>,
    rain: Stage<Rain>,
    highway: Stage<Highway>,
    sand: Stage<Sand>,
    street_drawn: Option<StreetDrawn>,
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

fn prepared<T>(stage: &Result<T, RendererError>) -> Result<(), &RendererError> {
    stage.as_ref().map(|_| ())
}

impl Renderer {
    /// Compiles Fluid for a target of `format`; the other kinds wait until they are chosen.
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Result<Renderer, RendererError> {
        let fragment = if format.is_srgb() { shader::FLUID_FRAGMENT_SRGB } else { shader::FLUID_FRAGMENT };
        let fluid = checked_pipeline(device, || Pass::new(device, "fluid", &shader::fluid(), fragment, format, size_of::<FluidUniforms>() as u64))?;
        Ok(Renderer {
            device: device.clone(),
            queue: queue.clone(),
            format,
            fluid,
            beams: None,
            rain: None,
            highway: None,
            sand: None,
            street_drawn: None,
        })
    }

    /// Compiles a kind's pipelines the first time it is asked for, and
    /// remembers a refusal for this device: a kind the driver won't compile is
    /// drawn as Fluid from then on, and this says why.
    ///
    /// On an M3 through Metal the first call takes 4 ms for Beams, 3 ms for
    /// Rain and 9 ms for Highway (`render_png` prints it); Direct3D's compiler
    /// is slower, and only a Windows machine can say by how much.
    pub fn prepare(&mut self, kind: BackgroundKind) -> Result<(), &RendererError> {
        let (device, format) = (&self.device, self.format);
        match kind {
            BackgroundKind::Fluid => Ok(()),
            BackgroundKind::Chladni => prepared(self.sand.get_or_insert_with(|| checked_pipeline(device, || Sand::new(device, format)))),
            BackgroundKind::Beams => prepared(self.beams.get_or_insert_with(|| checked_pipeline(device, || Beams::new(device, format)))),
            BackgroundKind::Rain => prepared(self.rain.get_or_insert_with(|| checked_pipeline(device, || Rain::new(device, format)))),
            BackgroundKind::Highway => prepared(self.highway.get_or_insert_with(|| checked_pipeline(device, || Highway::new(device, format)))),
        }
    }

    /// Compiles Chladni on first use; remember a driver failure for this device.
    pub fn prepare_chladni(&mut self) -> Result<(), &RendererError> {
        self.prepare(BackgroundKind::Chladni)
    }

    /// The format the pipelines were built for; a target of another one needs another renderer.
    pub fn format(&self) -> wgpu::TextureFormat {
        self.format
    }

    /// Bytes of the pictures the kinds draw into on the way to the target:
    /// Beams' smoke, Highway's street three times over, Chladni's light. None
    /// under Fluid and Rain, which draw straight into the target.
    pub fn texture_bytes(&self) -> u64 {
        let beams = self.beams.as_ref().and_then(|stage| stage.as_ref().ok()).map_or(0, Beams::texture_bytes);
        let highway = self.highway.as_ref().and_then(|stage| stage.as_ref().ok()).map_or(0, Highway::texture_bytes);
        let sand = self.sand.as_ref().and_then(|stage| stage.as_ref().ok()).map_or(0, Sand::texture_bytes);
        beams + highway + sand
    }

    /// Lets go of what the other kinds drew into (`Targets.keep(only:)`). A
    /// plate come back to starts from fresh sand, a street is drawn afresh.
    fn keep_only(&mut self, kind: BackgroundKind) {
        if kind != BackgroundKind::Beams && let Some(Ok(beams)) = &mut self.beams {
            beams.release();
        }
        if kind != BackgroundKind::Highway && let Some(Ok(highway)) = &mut self.highway {
            highway.release();
            self.street_drawn = None;
        }
        if kind != BackgroundKind::Chladni && let Some(Ok(sand)) = &mut self.sand {
            sand.release();
        }
    }

    /// Reuse the soft street on the next 60 Hz frame, while the pane keeps
    /// moving. Still frames, rewinds and settings changes always draw afresh
    /// (`Targets.streetIsCurrent`).
    fn street_is_current(&self, animator: &BackgroundAnimator) -> bool {
        let Some(drawn) = &self.street_drawn else { return false };
        let later = animator.elapsed() - drawn.elapsed;
        later > 0.0 && later < 0.025 && drawn.configuration == *animator.configuration()
    }

    /// Encodes one frame of the animator's current state into `target`, which
    /// is `width` by `height` pixels (`BackgroundRenderer.encode`). A kind the
    /// GPU refused is drawn as Fluid.
    ///
    /// The uniforms reach the GPU with the next `Queue::submit`, so encode one
    /// frame, submit, then encode the next: two frames in one submission would
    /// both be drawn with the second one's uniforms.
    pub fn encode(&mut self, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView, animator: &BackgroundAnimator, width: f32, height: f32) {
        let wanted = animator.configuration().kind;
        let kind = if self.prepare(wanted).is_ok() { wanted } else { BackgroundKind::Fluid };
        self.keep_only(kind);
        match kind {
            BackgroundKind::Fluid => self.encode_fluid(encoder, target, &animator.fluid_uniforms(width, height)),
            BackgroundKind::Chladni => {
                if let Some(Ok(sand)) = &mut self.sand {
                    sand.encode(&self.device, &self.queue, encoder, target, animator, width, height);
                }
            }
            BackgroundKind::Beams => self.encode_beams(encoder, target, &animator.beam_uniforms(width, height)),
            BackgroundKind::Rain => self.encode_rain(encoder, target, &animator.rain_uniforms(width, height)),
            BackgroundKind::Highway => {
                let Some(Ok(highway)) = &mut self.highway else { return };
                // New pictures have no street in them yet.
                if highway.fit(&self.device, (width.max(1.0) as u32, height.max(1.0) as u32)) {
                    self.street_drawn = None;
                }
                // The street at every other frame of 60 and the pane at every one:
                // on the Mac that took a frame from 0.91 to 0.58 ms at 1088x689.
                let redraw = !self.street_is_current(animator);
                let Some(Ok(highway)) = &self.highway else { return };
                if redraw {
                    highway.encode_street(&self.queue, encoder, &animator.highway_scene(width, height));
                }
                highway.encode_pane(&self.queue, encoder, target, &animator.rain_pane_uniforms(width, height));
                if redraw {
                    // The settings are copied only when they have changed: a copy takes memory for the colours.
                    match &mut self.street_drawn {
                        Some(drawn) => {
                            drawn.elapsed = animator.elapsed();
                            if drawn.configuration != *animator.configuration() {
                                drawn.configuration.clone_from(animator.configuration());
                            }
                        }
                        None => self.street_drawn = Some(StreetDrawn { elapsed: animator.elapsed(), configuration: animator.configuration().clone() }),
                    }
                }
            }
        }
    }

    /// One frame of Fluid from uniforms as given, for holding the picture to the Mac's.
    pub fn encode_fluid(&self, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView, uniforms: &FluidUniforms) {
        self.queue.write_buffer(&self.fluid.uniforms, 0, bytemuck::bytes_of(uniforms));
        self.fluid.encode(encoder, target, "fluid");
    }

    /// One frame of Beams from uniforms as given: the smoke, then the light.
    /// The target's size is the one in the uniforms. Nothing is drawn if the GPU refused Beams.
    pub fn encode_beams(&mut self, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView, uniforms: &BeamUniforms) {
        if self.prepare(BackgroundKind::Beams).is_ok() && let Some(Ok(beams)) = &mut self.beams {
            beams.encode(&self.device, &self.queue, encoder, target, uniforms);
        }
    }

    /// One frame of Rain from uniforms as given.
    pub fn encode_rain(&mut self, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView, uniforms: &RainUniforms) {
        if self.prepare(BackgroundKind::Rain).is_ok() && let Some(Ok(rain)) = &self.rain {
            rain.encode(&self.queue, encoder, target, uniforms);
        }
    }

    /// One frame of Highway from uniforms as given, the street drawn afresh:
    /// street, its smaller copies, near blur, its smaller copies, far blur, pane.
    /// The target's size is the one in the pane's uniforms.
    pub fn encode_highway(&mut self, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView, scene: &HighwayScene) {
        if self.prepare(BackgroundKind::Highway).is_ok() && let Some(Ok(highway)) = &mut self.highway {
            highway.fit(&self.device, (scene.pane.size[0].max(1.0) as u32, scene.pane.size[1].max(1.0) as u32));
            highway.encode_street(&self.queue, encoder, scene);
            highway.encode_pane(&self.queue, encoder, target, &scene.pane);
            // This street belongs to no moment of an animator's.
            self.street_drawn = None;
        }
    }

    /// Encodes and submits one frame. The app presents its surface afterwards.
    pub fn draw(&mut self, target: &wgpu::TextureView, animator: &BackgroundAnimator, width: f32, height: f32) -> wgpu::SubmissionIndex {
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("live background") });
        self.encode(&mut encoder, target, animator, width, height);
        self.queue.submit([encoder.finish()])
    }
}
