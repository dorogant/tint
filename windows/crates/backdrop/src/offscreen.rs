//! A GPU with no window, and a texture whose pixels can be read back: what the
//! tests and examples/render_png.rs draw into, here and on GitHub's Windows
//! machine. The counterpart of `OffscreenRenderer` in Tests/BackgroundTestSupport.swift.
//! The app has no use for this; it draws into its window's surface.

use crate::animator::{BackgroundAnimator, BeamUniforms, FluidUniforms, HighwayScene, RainUniforms};
use crate::renderer::Renderer;

/// A device with no surface to present to.
pub struct Gpu {
    pub info: wgpu::AdapterInfo,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

impl Gpu {
    /// The machine's GPU, or the software one when there is none: GitHub's
    /// Windows machines have only Direct3D's WARP. `TINT_BACKDROP_SOFTWARE=1`
    /// asks for the software one even where there is a GPU. wgpu's own
    /// variables apply too (`WGPU_BACKEND`, `WGPU_DX12_COMPILER`).
    pub fn request() -> Result<Gpu, String> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let software_only = std::env::var_os("TINT_BACKDROP_SOFTWARE").is_some_and(|value| value != "0");
        let adapter = |force_fallback_adapter: bool| {
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                force_fallback_adapter,
                ..Default::default()
            }))
        };
        let adapter = match if software_only { adapter(true) } else { adapter(false).or_else(|_| adapter(true)) } {
            Ok(adapter) => adapter,
            Err(error) => return Err(format!("no GPU and no software adapter: {error}")),
        };
        let info = adapter.get_info();
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("tint-backdrop offscreen"),
            ..Default::default()
        }))
        .map_err(|error| format!("{} gave no device: {error}", info.name))?;
        Ok(Gpu { info, device, queue })
    }

    /// One line for a log: which adapter drew, and through what.
    pub fn description(&self) -> String {
        format!("{} ({:?}, {:?}, driver {} {})", self.info.name, self.info.device_type, self.info.backend, self.info.driver, self.info.driver_info)
    }
}

/// A picture read back from the GPU: four bytes a pixel in the texture's own
/// order (B G R A for `Bgra8Unorm`, as the Mac's tests read theirs), rows top down.
pub struct Offscreen {
    pub width: u32,
    pub height: u32,
    device: wgpu::Device,
    queue: wgpu::Queue,
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    readback: wgpu::Buffer,
    padded_row: u32,
    pixels: Vec<u8>,
}

impl Offscreen {
    pub fn new(gpu: &Gpu, width: u32, height: u32, format: wgpu::TextureFormat) -> Offscreen {
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("offscreen"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        // A copy's rows must start on multiples of 256 bytes.
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_row = (width * 4).div_ceil(align) * align;
        let readback = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("offscreen readback"),
            size: u64::from(padded_row) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        Offscreen {
            width,
            height,
            device: gpu.device.clone(),
            queue: gpu.queue.clone(),
            texture,
            view,
            readback,
            padded_row,
            pixels: vec![0; (width * height * 4) as usize],
        }
    }

    pub fn view(&self) -> &wgpu::TextureView {
        &self.view
    }

    /// Draws the animator's current state and returns the picture.
    pub fn render(&mut self, renderer: &mut Renderer, animator: &BackgroundAnimator) -> &[u8] {
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        renderer.encode(&mut encoder, &self.view, animator, self.width as f32, self.height as f32);
        self.read(encoder)
    }

    /// Draws Fluid from uniforms as given and returns the picture.
    pub fn render_fluid(&mut self, renderer: &Renderer, uniforms: &FluidUniforms) -> &[u8] {
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        renderer.encode_fluid(&mut encoder, &self.view, uniforms);
        self.read(encoder)
    }

    /// Draws Beams from uniforms as given, at the size in them, and returns the picture.
    pub fn render_beams(&mut self, renderer: &mut Renderer, uniforms: &BeamUniforms) -> &[u8] {
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        renderer.encode_beams(&mut encoder, &self.view, uniforms);
        self.read(encoder)
    }

    /// Draws Rain from uniforms as given and returns the picture.
    pub fn render_rain(&mut self, renderer: &mut Renderer, uniforms: &RainUniforms) -> &[u8] {
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        renderer.encode_rain(&mut encoder, &self.view, uniforms);
        self.read(encoder)
    }

    /// Draws Highway's every pass from uniforms as given and returns the picture.
    pub fn render_highway(&mut self, renderer: &mut Renderer, scene: &HighwayScene) -> &[u8] {
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        renderer.encode_highway(&mut encoder, &self.view, scene);
        self.read(encoder)
    }

    /// Milliseconds a frame of the animator's kind while it plays: as
    /// `milliseconds_per_frame`, but each frame is a sixtieth of a second after
    /// the one before, as `gpuMilliseconds(_:playing:)` steps the Mac's. That
    /// is what Highway costs in use, its street drawn at every other frame.
    pub fn milliseconds_per_frame_playing(&mut self, renderer: &mut Renderer, animator: &BackgroundAnimator, frames: u32, runs: u32) -> f64 {
        let mut animator = animator.clone();
        let (width, height) = (self.width as f32, self.height as f32);
        let mut run = |count: u32| {
            let start = std::time::Instant::now();
            for _ in 0..count {
                animator.step(1.0 / 60.0);
                renderer.draw(&self.view, &animator, width, height);
            }
            self.device.poll(wgpu::PollType::wait_indefinitely()).expect("the GPU must finish its frames");
            start.elapsed().as_secs_f64() * 1000.0 / f64::from(count)
        };
        run(frames.min(30));
        (0..runs.max(1)).map(|_| run(frames)).fold(f64::INFINITY, f64::min)
    }

    /// Milliseconds a frame while drawing continuously: `frames` submitted back
    /// to back, as a running display does, from the first one's submission to
    /// the last one's end, and the least of `runs` such runs, so that another
    /// process taking the machine for a moment isn't counted. Wall time: it
    /// holds what wgpu and the driver's queue cost too, which the Mac's figure
    /// (the GPU's own start and end times) does not.
    pub fn milliseconds_per_frame(&mut self, renderer: &Renderer, uniforms: &FluidUniforms, frames: u32, runs: u32) -> f64 {
        let run = |count: u32| {
            let start = std::time::Instant::now();
            for _ in 0..count {
                let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
                renderer.encode_fluid(&mut encoder, &self.view, uniforms);
                self.queue.submit([encoder.finish()]);
            }
            self.device.poll(wgpu::PollType::wait_indefinitely()).expect("the GPU must finish its frames");
            start.elapsed().as_secs_f64() * 1000.0 / f64::from(count)
        };
        // The first frames pay for the GPU waking up and the pipeline's first use.
        run(frames.min(30));
        (0..runs.max(1)).map(|_| run(frames)).fold(f64::INFINITY, f64::min)
    }

    fn read(&mut self, mut encoder: wgpu::CommandEncoder) -> &[u8] {
        encoder.copy_texture_to_buffer(
            self.texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &self.readback,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(self.padded_row), rows_per_image: Some(self.height) },
            },
            wgpu::Extent3d { width: self.width, height: self.height, depth_or_array_layers: 1 },
        );
        self.queue.submit([encoder.finish()]);
        self.readback.map_async(wgpu::MapMode::Read, .., |result| result.expect("the readback buffer must map"));
        self.device.poll(wgpu::PollType::wait_indefinitely()).expect("the GPU must finish the frame");
        {
            let mapped = self.readback.get_mapped_range(..).expect("the readback buffer is mapped");
            let row = (self.width * 4) as usize;
            for (y, line) in self.pixels.chunks_exact_mut(row).enumerate() {
                let start = y * self.padded_row as usize;
                line.copy_from_slice(&mapped[start..start + row]);
            }
        }
        self.readback.unmap();
        &self.pixels
    }
}
