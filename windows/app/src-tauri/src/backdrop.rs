//! The picture behind the page. It is a wgpu surface on the window itself, with the
//! web view, whose page has no background, lying over it. The picture is drawn on
//! its own thread, so a busy page can't hold a frame back and a frame never waits
//! for the page.
//!
//! For now it draws a slow two-colour wave, enough to see on a screenshot from
//! GitHub's Windows machine that the page really is composed over a live surface.
//! The Fluid background (`tint-backdrop`) takes its place.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::journal;

pub struct Backdrop {
    shared: Arc<Shared>,
    thread: Mutex<Option<JoinHandle<()>>>,
    adapter: String,
    backend: String,
}

struct Shared {
    frames: AtomicU64,
    stopped: AtomicBool,
    /// The window's size in pixels as it last reported it: zero while minimised.
    size: Mutex<(u32, u32)>,
    resized: AtomicBool,
}

type Failure = Box<dyn std::error::Error>;

impl Backdrop {
    /// Call on the main thread: on macOS a surface can only be made there.
    pub fn start(window: tauri::WebviewWindow) -> Result<Backdrop, Failure> {
        let size = window.inner_size()?;
        let instance = wgpu::Instance::new(instance_descriptor());
        let surface = instance.create_surface(window)?;
        let adapter = adapter(&instance, &surface)?;
        let info = adapter.get_info();
        journal::note(&format!("backdrop: adapter {} ({:?}, {:?})", info.name, info.backend, info.device_type));

        let (device, queue) = tauri::async_runtime::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("backdrop"),
            required_limits: wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
            memory_hints: wgpu::MemoryHints::MemoryUsage,
            ..Default::default()
        }))?;

        let capabilities = surface.get_capabilities(&adapter);
        journal::note(&format!(
            "backdrop: formats {:?}, alpha {:?}, present {:?}",
            capabilities.formats, capabilities.alpha_modes, capabilities.present_modes
        ));
        // The shader writes display-encoded colour, so the surface must not encode it again.
        let format = capabilities
            .formats
            .iter()
            .copied()
            .find(|format| !format.is_srgb())
            .or(capabilities.formats.first().copied())
            .ok_or("the window offers no surface format")?;
        let configuration = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            color_space: wgpu::SurfaceColorSpace::Auto,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::Fifo,
            desired_maximum_frame_latency: 2,
            alpha_mode: capabilities.alpha_modes.first().copied().unwrap_or(wgpu::CompositeAlphaMode::Auto),
            view_formats: Vec::new(),
        };
        surface.configure(&device, &configuration);

        let shared = Arc::new(Shared {
            frames: AtomicU64::new(0),
            stopped: AtomicBool::new(false),
            size: Mutex::new((size.width, size.height)),
            resized: AtomicBool::new(false),
        });
        let painter = Painter::new(device, queue, surface, configuration, shared.clone());
        let thread = thread::Builder::new().name("backdrop".into()).spawn(move || painter.run())?;

        Ok(Backdrop {
            shared,
            thread: Mutex::new(Some(thread)),
            adapter: info.name,
            backend: format!("{:?}", info.backend),
        })
    }

    pub fn adapter(&self) -> &str {
        &self.adapter
    }

    pub fn backend(&self) -> &str {
        &self.backend
    }

    pub fn frames(&self) -> u64 {
        self.shared.frames.load(Ordering::Relaxed)
    }

    pub fn resize(&self, width: u32, height: u32) {
        if let Ok(mut size) = self.shared.size.lock() {
            *size = (width, height);
        }
        self.shared.resized.store(true, Ordering::Release);
        self.wake();
    }

    pub fn stop(&self) {
        self.shared.stopped.store(true, Ordering::Release);
        self.wake();
        if let Ok(mut thread) = self.thread.lock()
            && let Some(thread) = thread.take()
        {
            let _ = thread.join();
        }
    }

    fn wake(&self) {
        if let Ok(thread) = self.thread.lock()
            && let Some(thread) = thread.as_ref()
        {
            thread.thread().unpark();
        }
    }
}

fn instance_descriptor() -> wgpu::InstanceDescriptor {
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    // Which kind of swapchain lets the web view show through over it is not known
    // yet; `TINT_SWAPCHAIN=visual` asks for the DirectComposition one so the build
    // on GitHub can photograph both.
    if std::env::var("TINT_SWAPCHAIN").as_deref() == Ok("visual") {
        descriptor.backend_options.dx12.presentation_system = wgpu::Dx12SwapchainKind::DxgiFromVisual;
    }
    descriptor
}

/// The GPU that can draw to the window, or the software one where there is none
/// (GitHub's machines).
fn adapter(instance: &wgpu::Instance, surface: &wgpu::Surface<'_>) -> Result<wgpu::Adapter, Failure> {
    let mut options = wgpu::RequestAdapterOptions {
        // The integrated GPU: this picture costs well under a millisecond a frame,
        // and waking a laptop's second GPU for it would cost battery all day.
        power_preference: wgpu::PowerPreference::LowPower,
        force_fallback_adapter: false,
        compatible_surface: Some(surface),
        apply_limit_buckets: false,
    };
    match tauri::async_runtime::block_on(instance.request_adapter(&options)) {
        Ok(adapter) => Ok(adapter),
        Err(first) => {
            journal::note(&format!("backdrop: no GPU adapter ({first}); trying the software one"));
            options.force_fallback_adapter = true;
            Ok(tauri::async_runtime::block_on(instance.request_adapter(&options))?)
        }
    }
}

struct Painter {
    device: wgpu::Device,
    queue: wgpu::Queue,
    surface: wgpu::Surface<'static>,
    configuration: wgpu::SurfaceConfiguration,
    pipeline: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    bindings: wgpu::BindGroup,
    shared: Arc<Shared>,
}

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
    fn new(
        device: wgpu::Device,
        queue: wgpu::Queue,
        surface: wgpu::Surface<'static>,
        configuration: wgpu::SurfaceConfiguration,
        shared: Arc<Shared>,
    ) -> Painter {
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
                targets: &[Some(configuration.format.into())],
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
        Painter { device, queue, surface, configuration, pipeline, uniforms, bindings, shared }
    }

    fn run(mut self) {
        // 30 frames a second, as Fluid runs on the Mac.
        let interval = Duration::from_secs_f64(1.0 / 30.0);
        let started = Instant::now();
        let mut next = Instant::now();
        let mut reported = 0;
        while !self.shared.stopped.load(Ordering::Acquire) {
            let (width, height) = self.shared.size.lock().map(|size| *size).unwrap_or((0, 0));
            if width == 0 || height == 0 {
                // Minimised: nothing to draw until a size comes back.
                thread::park_timeout(Duration::from_millis(500));
                next = Instant::now();
                continue;
            }
            if self.shared.resized.swap(false, Ordering::AcqRel) {
                self.configuration.width = width;
                self.configuration.height = height;
                self.surface.configure(&self.device, &self.configuration);
            }
            self.draw(started.elapsed().as_secs_f32());

            let frames = self.shared.frames.load(Ordering::Relaxed);
            let second = started.elapsed().as_secs();
            if second > reported && second <= 10 {
                reported = second;
                journal::note(&format!("backdrop: {frames} frames after {second} s at {width}x{height}"));
            }

            next += interval;
            let now = Instant::now();
            if next > now {
                thread::park_timeout(next - now);
            } else {
                next = now;
            }
        }
    }

    fn draw(&mut self, time: f32) {
        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
            wgpu::CurrentSurfaceTexture::Outdated => {
                self.shared.resized.store(true, Ordering::Release);
                return;
            }
            // Covered, or the compositor is busy: this frame is skipped and the next tick tries again.
            _ => return,
        };
        self.queue.write_buffer(&self.uniforms, 0, &time.to_ne_bytes());
        let view = frame.texture.create_view(&Default::default());
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("backdrop"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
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
        self.queue.present(frame);
        self.shared.frames.fetch_add(1, Ordering::Relaxed);
    }
}
