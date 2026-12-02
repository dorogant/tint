//! The live background behind the interface. It is drawn into a texture on the
//! device the interface itself is drawn with, and the interface shows that texture
//! as its bottom layer, so both arrive in one frame.

use std::time::{Duration, Instant};

use slint::wgpu_30::wgpu;
use slint::{ComponentHandle, GraphicsAPI, RenderingState, Timer, TimerMode};
use tint_backdrop::{BackgroundAnimator, BackgroundKind, Renderer};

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
                    match Painter::new(device.clone(), queue) {
                        Ok(ready) => painter = Some(ready),
                        Err(error) => journal::note(&format!("backdrop: no renderer: {error}")),
                    }
                    journal::note("backdrop: the interface's device is ready");
                }
            }
            RenderingState::BeforeRendering => {
                let Some(painter) = painter.as_mut() else { return };
                let size = window.window().size();
                let scale = f64::from(window.window().scale_factor());
                if let Some(image) = painter.fit(size.width, size.height, scale) {
                    window.set_backdrop(image);
                }
                painter.draw();

                let second = started.elapsed().as_secs();
                if second > reported {
                    reported = second;
                    window.set_status(format!("{} frames drawn", painter.frames).into());
                    if second <= 10 {
                        journal::note(&format!(
                            "backdrop: {} frames after {second} s, window {}x{}, picture {}x{}",
                            painter.frames, size.width, size.height, painter.width, painter.height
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
    renderer: Renderer,
    animator: BackgroundAnimator,
    target: Option<wgpu::TextureView>,
    /// The window's size the picture was last fitted to, in pixels, and its scale.
    fitted: (u32, u32, f64),
    width: u32,
    height: u32,
    drawn: Option<Instant>,
    frames: u64,
}

/// The only format the interface accepts for a texture it is handed.
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

impl Painter {
    fn new(device: wgpu::Device, queue: &wgpu::Queue) -> Result<Painter, tint_backdrop::RendererError> {
        let renderer = Renderer::new(&device, queue, FORMAT)?;
        Ok(Painter {
            device,
            renderer,
            animator: BackgroundAnimator::new(),
            target: None,
            fitted: (0, 0, 0.0),
            width: 0,
            height: 0,
            drawn: None,
            frames: 0,
        })
    }

    /// Sizes the texture for the window. Fluid has no hard edges, so it is drawn
    /// with at most 600,000 pixels and the interface filters it up. Returns the
    /// texture as an image for the interface when it had to be made anew.
    fn fit(&mut self, window_width: u32, window_height: u32, scale: f64) -> Option<slint::Image> {
        if self.fitted == (window_width, window_height, scale) {
            return None;
        }
        self.fitted = (window_width, window_height, scale);
        let scale = scale.max(0.1);
        let points = (f64::from(window_width.max(1)) / scale, f64::from(window_height.max(1)) / scale);
        let (width, height) = BackgroundKind::Fluid.drawable_size(points, scale);
        if self.target.is_some() && (width, height) == (self.width, self.height) {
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
        self.target = Some(texture.create_view(&Default::default()));
        (self.width, self.height) = (width, height);
        match slint::Image::try_from(texture) {
            Ok(image) => Some(image),
            Err(error) => {
                journal::note(&format!("backdrop: the interface refused the texture: {error:?}"));
                None
            }
        }
    }

    fn draw(&mut self) {
        let Some(target) = &self.target else { return };
        let now = Instant::now();
        let dt = self.drawn.map_or(0.0, |before| now.duration_since(before).as_secs_f32());
        self.drawn = Some(now);
        self.animator.step(dt);
        self.renderer.draw(target, &self.animator, self.width as f32, self.height as f32);
        self.frames += 1;
    }
}
