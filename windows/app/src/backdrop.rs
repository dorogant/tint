//! The picture behind the interface. It is drawn into a texture on the device the
//! interface itself is drawn with, and the interface shows that texture as its
//! bottom layer, so both arrive in one frame.
//!
//! For now it draws a slow two-colour wave, enough to see on a screenshot from
//! GitHub's Windows machine that the interface is composed over a live picture.
//! The Fluid background (`tint-backdrop`) takes its place.

use std::time::{Duration, Instant};

use slint::wgpu_30::wgpu;
use slint::{ComponentHandle, GraphicsAPI, RenderingState, Timer, TimerMode};

use crate::{MainWindow, journal};

/// Starts drawing behind `window`. The returned timer is the frame clock: drop it
/// and the picture stops.
pub fn attach(window: &MainWindow) -> Result<Timer, slint::SetRenderingNotifierError> {
    let weak = window.as_weak();
    let started = Instant::now();
    let mut painter: Option<Painter> = None;
    let mut reported = 0;
    window.window().set_rendering_notifier(move |state, graphics| {
        let Some(window) = weak.upgrade() else { return };
        match state {
            RenderingState::RenderingSetup => {
                if let GraphicsAPI::WGPU30 { device, queue, .. } = graphics {
                    journal::note("backdrop: the interface's device is ready");
                    painter = Some(Painter::new(device.clone(), queue.clone()));
                }
            }
            RenderingState::BeforeRendering => {
                let Some(painter) = painter.as_mut() else { return };
                let size = window.window().size();
                if let Some(image) = painter.fit(size.width, size.height) {
                    window.set_backdrop(image);
                }
                painter.draw(started.elapsed().as_secs_f32());

                let second = started.elapsed().as_secs();
                if second > reported {
                    reported = second;
                    window.set_status(format!("{} frames drawn", painter.frames).into());
                    if second <= 10 {
                        journal::note(&format!(
                            "backdrop: {} frames after {second} s at {}x{}",
                            painter.frames, size.width, size.height
                        ));
                    }
                }
            }
            RenderingState::RenderingTeardown => painter = None,
            _ => {}
        }
    })?;

    // 30 frames a second, as Fluid runs on the Mac. Nothing else asks the window to
    // draw while the interface is still, so this timer is the picture's whole cost.
    let weak = window.as_weak();
    let clock = Timer::default();
    clock.start(TimerMode::Repeated, Duration::from_millis(33), move || {
        if let Some(window) = weak.upgrade() {
            window.window().request_redraw();
        }
    });
    Ok(clock)
}

struct Painter {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    bindings: wgpu::BindGroup,
    target: Option<(wgpu::TextureView, u32, u32)>,
    frames: u64,
}

/// The only format the interface accepts for a texture it is handed.
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

const SHADER: &str = r#"
struct Uniforms { time: f32, spare: vec3<f32> };
@group(0) @binding(0) var<uniform> u: Uniforms;
struct Vertex { @builtin(position) position: vec4<f32>, @location(0) uv: vec2<f32> };

@vertex fn vertex(@builtin(vertex_index) id: u32) -> Vertex {
    var corners = array<vec2<f32>, 3>(vec2(-1.0, -1.0), vec2(3.0, -1.0), vec2(-1.0, 3.0));
    let p = corners[id];
    return Vertex(vec4(p, 0.0, 1.0), p * 0.5 + 0.5);
}

@fragment fn fragment(in: Vertex) -> @location(0) vec4<f32> {
    let wave = 0.5 + 0.5 * sin(in.uv.x * 6.0 + in.uv.y * 4.0 + u.time);
    return vec4(mix(vec3(0.07, 0.10, 0.22), vec3(0.45, 0.16, 0.42), wave), 1.0);
}
"#;

impl Painter {
    fn new(device: wgpu::Device, queue: wgpu::Queue) -> Painter {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("backdrop"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("backdrop uniforms"),
            size: 32,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("backdrop"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vertex"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fragment"),
                compilation_options: Default::default(),
                targets: &[Some(FORMAT.into())],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("backdrop"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniforms.as_entire_binding() }],
        });
        Painter { device, queue, pipeline, uniforms, bindings, target: None, frames: 0 }
    }

    /// Makes the texture the window's size. Returns it as an image for the
    /// interface when it had to be made anew, which is once per size.
    fn fit(&mut self, width: u32, height: u32) -> Option<slint::Image> {
        let (width, height) = (width.max(1), height.max(1));
        if matches!(self.target, Some((_, w, h)) if w == width && h == height) {
            return None;
        }
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("backdrop"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        self.target = Some((texture.create_view(&Default::default()), width, height));
        match slint::Image::try_from(texture) {
            Ok(image) => Some(image),
            Err(error) => {
                journal::note(&format!("backdrop: the interface refused the texture: {error:?}"));
                None
            }
        }
    }

    fn draw(&mut self, time: f32) {
        let Some((view, _, _)) = &self.target else { return };
        self.queue.write_buffer(&self.uniforms, 0, &time.to_ne_bytes());
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("backdrop"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bindings, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit([encoder.finish()]);
        self.frames += 1;
    }
}
