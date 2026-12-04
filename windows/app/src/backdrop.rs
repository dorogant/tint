//! The live background behind the interface. It is drawn into a texture on the
//! device the interface itself is drawn with, and the interface shows that texture
//! as its bottom layer, so both arrive in one frame.
//!
//! It costs GPU time only while there is something to see move: a song playing in
//! a window that can be seen. After a pause it glides to a stop and the clock
//! stops with it; minimised or covered, the clock stops at once. The interface
//! redrawing for its own reasons (a button under the pointer) doesn't draw the
//! background again: the texture keeps its last picture. With the live background
//! turned off in Settings nothing is drawn at all and the texture is given back.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use slint::wgpu_30::wgpu;
use slint::{ComponentHandle, GraphicsAPI, RenderingState, Timer, TimerMode};
use tint_backdrop::{BackgroundAnimator, BackgroundConfiguration, BackgroundKind, Renderer};

use crate::sound::Sound;
use crate::app::VisualPrefs;
use crate::{MainWindow, Shell, Visuals, journal};

pub struct Backdrop {
    state: Rc<State>,
    window: slint::Weak<MainWindow>,
}

struct State {
    clock: Timer,
    playing: Cell<bool>,
    visible: Cell<bool>,
    /// Settings' Live background is on.
    live: Cell<bool>,
    animated: Cell<bool>,
    restart: Cell<bool>,
    /// The glide after a pause has finished: nothing is moving.
    rested: Cell<bool>,
    /// The clock ticked since the last draw.
    due: Cell<bool>,
    kind: Cell<BackgroundKind>,
    /// The cover's colours.
    palette: RefCell<BackgroundConfiguration>,
    /// Everything else, from the settings.
    look: RefCell<BackgroundConfiguration>,
    palette_changed: Cell<bool>,
    fade_palette: Cell<bool>,
    /// The scale the app laid on the window; a frame drawn at another wants it again.
    scale: Cell<f32>,
    /// A frame has been drawn: the native window exists.
    framed: Cell<bool>,
}

impl Backdrop {
    /// Starts drawing behind `window`, moved by what `sound` hears.
    pub fn attach(window: &MainWindow, sound: Rc<Sound>) -> Result<Backdrop, slint::SetRenderingNotifierError> {
        let state = Rc::new(State {
            clock: Timer::default(),
            playing: Cell::new(false),
            visible: Cell::new(true),
            live: Cell::new(true),
            animated: Cell::new(true),
            restart: Cell::new(false),
            rested: Cell::new(true),
            due: Cell::new(true),
            kind: Cell::new(BackgroundKind::default()),
            palette: RefCell::new(BackgroundConfiguration::default()),
            look: RefCell::new(BackgroundConfiguration::default()),
            palette_changed: Cell::new(true),
            fade_palette: Cell::new(false),
            scale: Cell::new(0.0),
            framed: Cell::new(false),
        });
        let weak = window.as_weak();
        let shared = state.clone();
        let started = Instant::now();
        let mut painter: Option<Painter> = None;
        let mut reported = 0;
        window.window().set_rendering_notifier(move |rendering, graphics| {
            let Some(window) = weak.upgrade() else { return };
            match rendering {
                RenderingState::RenderingSetup => {
                    if let GraphicsAPI::WGPU30 { device, queue, .. } = graphics {
                        match Painter::new(device.clone(), queue) {
                            Ok(ready) => {
                                painter = Some(ready);
                                shared.due.set(true);
                                shared.palette_changed.set(true);
                            }
                            Err(error) => journal::note(&format!("backdrop: no renderer: {error}")),
                        }
                        journal::note("backdrop: the interface's device is ready");
                    }
                }
                RenderingState::BeforeRendering => {
                    // The first frame comes at Windows' scale, as does every frame after
                    // Windows changes it: the interface size is laid over it again
                    // right after, not when the app next happens to look.
                    let drawn_at = window.window().scale_factor();
                    let first = !shared.framed.replace(true);
                    if first || (drawn_at - shared.scale.get()).abs() >= 1e-3 {
                        shared.scale.set(drawn_at);
                        Timer::single_shot(Duration::ZERO, crate::app::rescale);
                    }
                    // The native window exists by its first frame. It doesn't yet when
                    // the event loop's first timer runs: an icon and a dark title bar
                    // given then found no window, and it kept Windows' plain icon and
                    // a white bar.
                    if first {
                        let weak = window.as_weak();
                        Timer::single_shot(Duration::ZERO, move || {
                            if let Some(window) = weak.upgrade() {
                                crate::icon::show(window.window());
                                crate::app::window_made(window.window());
                            }
                        });
                    }
                    if !shared.visible.get() {
                        return;
                    }
                    let Some(painter) = painter.as_mut() else { return };
                    if painter.gpu_report && painter.reported_gpu.is_none_or(|at| at.elapsed() >= Duration::from_secs(10)) {
                        painter.reported_gpu = Some(Instant::now());
                        report_gpu(&painter.device);
                    }
                    // Turned off, the background used to go on animating under the
                    // window: Beams playing still took 71% of an Intel UHD 620.
                    // Now its texture goes too, and the interface
                    // shows the still cover backdrop instead.
                    if !shared.live.get() {
                        if painter.target.take().is_some() {
                            painter.fitted = (0, 0, 0.0, BackgroundKind::default());
                            painter.drawn = None;
                            window.global::<Shell>().set_backdrop(slint::Image::default());
                        }
                        return;
                    }
                    if shared.restart.take() {
                        painter.drawn = None;
                    }
                    let size = window.window().size();
                    let scale = f64::from(window.window().scale_factor());
                    let mut stale = shared.due.take();
                    let mut kind = shared.kind.get();
                    if kind == BackgroundKind::Chladni && let Err(error) = painter.renderer.prepare_chladni() {
                        journal::note(&format!("backdrop: Chladni unavailable: {error}"));
                        let visuals = window.global::<Visuals>();
                        visuals.set_kind(crate::BackgroundKind::Fluid);
                        visuals.set_chladni_available(false);
                        visuals.set_chladni_reason(unavailable_reason(&error.to_string()).into());
                        kind = shared.fail(kind);
                    } else if matches!(kind, BackgroundKind::Beams | BackgroundKind::Rain | BackgroundKind::Highway)
                        && let Err(error) = painter.renderer.prepare(kind) {
                        journal::note(&format!("backdrop: {kind:?} unavailable: {error}"));
                        let visuals = window.global::<Visuals>();
                        visuals.set_kind(crate::BackgroundKind::Fluid);
                        visuals.set_scenes_available(false);
                        visuals.set_scenes_reason(unavailable_reason(&error.to_string()).into());
                        kind = shared.fail(kind);
                    }
                    let switched = painter.animator.configuration().kind != kind;
                    if shared.palette_changed.take() || switched {
                        let colours = shared.palette.borrow();
                        let palette = BackgroundConfiguration { kind, colors: colours.colors.clone(), neutral: colours.neutral, ..shared.look.borrow().clone() };
                        let fade = !switched && shared.fade_palette.get() && shared.playing.get() && shared.animated.get();
                        painter.animator.configure(palette, fade);
                        stale = true;
                    }
                    if let Some(image) = painter.fit(size.width, size.height, scale) {
                        window.global::<Shell>().set_backdrop(image);
                        stale = true;
                    }
                    if !stale {
                        return;
                    }
                    if !shared.animated.get() {
                        painter.draw(Motion::Still);
                    } else if shared.playing.get() {
                        if let Some(frame) = sound.take() {
                            painter.animator.receive(&frame);
                        }
                        painter.draw(Motion::Playing);
                    } else if shared.rested.get() {
                        painter.draw(Motion::Still);
                    } else {
                        painter.draw(Motion::Gliding);
                        if painter.animator.is_at_rest() {
                            shared.rested.set(true);
                            shared.clock.stop();
                        }
                    }

                    // The first seconds go in the log: how fast a machine nobody
                    // here has seen draws.
                    let second = started.elapsed().as_secs();
                    if second > reported && second <= 10 {
                        reported = second;
                        journal::note(&format!(
                            "backdrop: {} frames after {second} s, window {}x{}, picture {}x{}",
                            painter.frames, size.width, size.height, painter.width, painter.height
                        ));
                    }
                }
                RenderingState::RenderingTeardown => painter = None,
                _ => {}
            }
        })?;
        Ok(Backdrop { state, window: window.as_weak() })
    }

    /// The scale the app has laid on the window, Windows' times the interface size.
    pub fn expect_scale(&self, scale: f32) {
        self.state.scale.set(scale);
    }

    /// Whether a song is playing: the picture moves with it, and glides to a stop
    /// when it pauses.
    pub fn set_playing(&self, playing: bool) {
        if self.state.playing.replace(playing) != playing {
            self.state.rested.set(!self.state.visible.get() || !self.state.animated.get());
            self.pace();
        }
    }

    /// Whether the window can be seen at all.
    pub fn set_visible(&self, visible: bool) {
        if self.state.visible.replace(visible) != visible {
            if !visible && !self.state.playing.get() {
                self.state.rested.set(true);
            }
            self.state.restart.set(true);
            self.pace();
            if visible {
                self.redraw();
            }
        }
    }

    pub fn set_motion_enabled(&self, enabled: bool) {
        if self.state.animated.replace(enabled) != enabled {
            self.state.rested.set(true);
            self.state.restart.set(true);
            self.pace();
            self.redraw();
        }
    }

    /// The kind and its dials, as the settings have them.
    pub fn set_settings(&self, prefs: &VisualPrefs) {
        let live = prefs.live_background;
        if self.state.live.replace(live) != live {
            self.state.rested.set(true);
            self.state.restart.set(true);
            self.pace();
            self.redraw();
        }
        let mut look = BackgroundConfiguration::default();
        prefs.configure(&mut look);
        if *self.state.look.borrow() == look {
            return;
        }
        let kind = look.kind;
        self.state.look.replace(look);
        self.state.palette_changed.set(true);
        self.state.fade_palette.set(false);
        let before = self.state.kind.replace(kind);
        // The kinds don't share a frame rate (Fluid 30, Beams 60): a clock
        // that is running goes on at the new kind's.
        if before.frame_rate() != kind.frame_rate() && self.state.clock.running() {
            self.state.clock.stop();
            self.pace();
        }
        self.redraw();
    }

    /// The colours to draw with, `faded` in over a moment or at once.
    pub fn set_palette(&self, palette: BackgroundConfiguration, faded: bool) {
        self.state.palette.replace(palette);
        self.state.palette_changed.set(true);
        self.state.fade_palette.set(faded);
        self.redraw();
    }

    fn redraw(&self) {
        if self.state.visible.get() && let Some(window) = self.window.upgrade() {
            self.state.due.set(true);
            window.window().request_redraw();
        }
    }

    /// Runs the clock exactly while there is movement someone can see.
    fn pace(&self) {
        let state = &self.state;
        let wanted = state.live.get() && state.visible.get() && state.animated.get() && (state.playing.get() || !state.rested.get());
        if !wanted {
            state.clock.stop();
        } else if !state.clock.running() {
            let weak = self.window.clone();
            let shared = Rc::downgrade(state);
            let interval = Duration::from_secs_f32(1.0 / state.kind.get().frame_rate());
            state.clock.start(TimerMode::Repeated, interval, move || {
                if let (Some(window), Some(state)) = (weak.upgrade(), shared.upgrade()) {
                    state.due.set(true);
                    window.window().request_redraw();
                }
            });
        }
    }
}

/// A few words for the dimmed tile. The sand is moved by a compute shader, which
/// some old or software drivers don't offer; anything else is the driver
/// refusing a shader, which the listener can only fix by updating it.
fn unavailable_reason(error: &str) -> &'static str {
    let error = error.to_ascii_lowercase();
    if error.contains("compute") || error.contains("workgroup") {
        "Needs compute shaders, which this graphics driver doesn't offer."
    } else {
        "This graphics driver can't draw it. Updating the driver may help."
    }
}

impl State {
    /// `kind` can't be drawn here: Fluid takes its place now, and the settings
    /// are told once this frame is done, so the failed kind isn't the saved one.
    fn fail(&self, kind: BackgroundKind) -> BackgroundKind {
        self.kind.set(BackgroundKind::Fluid);
        Timer::single_shot(Duration::ZERO, move || crate::app::background_failed(kind));
        BackgroundKind::Fluid
    }
}

enum Motion {
    Playing,
    Gliding,
    Still,
}

struct Painter {
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: Renderer,
    opaque: wgpu::RenderPipeline,
    animator: BackgroundAnimator,
    target: Option<wgpu::TextureView>,
    /// The window's size the picture was last fitted to, in pixels, and its scale.
    fitted: (u32, u32, f64, BackgroundKind),
    width: u32,
    height: u32,
    drawn: Option<Instant>,
    frames: u64,
    /// `TINT_GPU_REPORT` is set: what the device holds goes in the log every 10 s.
    gpu_report: bool,
    reported_gpu: Option<Instant>,
}

/// What the device's allocator holds, by label, largest first: how memory on a
/// GPU nobody here can see is found. Swap chains aren't in it; Windows makes those.
fn report_gpu(device: &wgpu::Device) {
    let Some(report) = device.generate_allocator_report() else {
        journal::note("gpu: this backend gives no allocator report");
        return;
    };
    let mut named: Vec<(String, u64, usize)> = Vec::new();
    for allocation in &report.allocations {
        let name = if allocation.name.is_empty() { "(unnamed)" } else { allocation.name.as_str() };
        match named.iter_mut().find(|(seen, ..)| seen == name) {
            Some((_, size, count)) => {
                *size += allocation.size;
                *count += 1;
            }
            None => named.push((name.to_owned(), allocation.size, 1)),
        }
    }
    named.sort_by(|a, b| b.1.cmp(&a.1));
    let megabytes = |bytes: u64| bytes as f64 / 1_048_576.0;
    let largest: Vec<String> = named.iter().take(14).map(|(name, size, count)| format!("{name} {:.1} MB x{count}", megabytes(*size))).collect();
    journal::note(&format!(
        "gpu: {:.1} MB in {} allocations, {:.1} MB reserved in {} blocks; {}",
        megabytes(report.total_allocated_bytes),
        report.allocations.len(),
        megabytes(report.total_reserved_bytes),
        report.blocks.len(),
        largest.join(", ")
    ));
}

/// Every background writes its colour already multiplied by its alpha (about
/// 0.9, as the Mac's Metal views present it), but the interface's renderer takes
/// a texture's alpha as straight and multiplies again: Fluid came out at 81% of
/// its brightness. Setting the alpha to one after each frame makes both readings
/// agree. What the 10% left uncovered would have let through is the window's
/// own near-black (#0c0d0f), under one code value. Measured on an M3 at
/// 1752x913, back to back with its own submit: 0.10 ms a frame, against 0.49 ms
/// for Fluid itself. Folding it into the backgrounds' own last passes would save
/// that, at the price of changing the passes held to the Mac's pictures.
const OPAQUE_SHADER: &str = "
@vertex fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let corner = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4<f32>(corner * 2.0 - 1.0, 0.0, 1.0);
}
@fragment fn fragment() -> @location(0) vec4<f32> { return vec4<f32>(0.0, 0.0, 0.0, 1.0); }
";

fn opaque_pipeline(device: &wgpu::Device) -> wgpu::RenderPipeline {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("backdrop opaque"),
        source: wgpu::ShaderSource::Wgsl(OPAQUE_SHADER.into()),
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("backdrop opaque"),
        layout: None,
        vertex: wgpu::VertexState { module: &module, entry_point: Some("vertex"), compilation_options: Default::default(), buffers: &[] },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fragment"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState { format: FORMAT, blend: None, write_mask: wgpu::ColorWrites::ALPHA })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

/// The only format the interface accepts for a texture it is handed.
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

#[cfg(test)]
mod tests {
    use std::f32::consts::TAU;

    use tint_audio::analyzer::{Analyzer, SAMPLE_RATE};

    use super::{BackgroundAnimator, BackgroundConfiguration, BackgroundKind};

    #[test]
    fn pcm_tones_drive_different_plate_modes() {
        for (pitch, mode) in [(250.0, [1.0, 2.0]), (1000.0, [2.0, 4.0])] {
            let mut analyzer = Analyzer::new();
            let mut animator = BackgroundAnimator::new();
            animator.configure(BackgroundConfiguration { kind: BackgroundKind::Chladni, ..Default::default() }, false);
            let mut phase = 0.0f32;
            let mut samples = [0.0; SAMPLE_RATE as usize / 30];
            for _ in 0..60 {
                for sample in &mut samples {
                    phase = (phase + TAU * pitch / SAMPLE_RATE as f32) % TAU;
                    *sample = 0.45 * phase.sin();
                }
                let frame = analyzer.process(&samples, &samples);
                animator.advance(BackgroundAnimator::ANALYSIS_INTERVAL, &frame);
            }
            let sand = animator.sand_step(512.0, 320.0, BackgroundAnimator::ANALYSIS_INTERVAL, 5000);
            let strongest = sand.modes.iter().max_by(|first, second| first[2].abs().total_cmp(&second[2].abs())).unwrap();
            assert_eq!(strongest[..2], mode);
        }
    }
}

impl Painter {
    fn new(device: wgpu::Device, queue: &wgpu::Queue) -> Result<Painter, tint_backdrop::RendererError> {
        let renderer = Renderer::new(&device, queue, FORMAT)?;
        let mut animator = BackgroundAnimator::new();
        // An animator has no colours until it is given some, and draws black.
        animator.configure(BackgroundConfiguration::default(), false);
        let opaque = opaque_pipeline(&device);
        Ok(Painter {
            queue: queue.clone(),
            opaque,
            device,
            renderer,
            animator,
            target: None,
            fitted: (0, 0, 0.0, BackgroundKind::default()),
            width: 0,
            height: 0,
            drawn: None,
            frames: 0,
            gpu_report: std::env::var_os("TINT_GPU_REPORT").is_some(),
            reported_gpu: None,
        })
    }

    /// Returns a new interface image when the background needs a different texture.
    fn fit(&mut self, window_width: u32, window_height: u32, scale: f64) -> Option<slint::Image> {
        let kind = self.animator.configuration().kind;
        let fitted = (window_width, window_height, scale, kind);
        if self.fitted == fitted {
            return None;
        }
        self.fitted = fitted;
        let scale = scale.max(0.1);
        let points = (f64::from(window_width.max(1)) / scale, f64::from(window_height.max(1)) / scale);
        let (width, height) = kind.drawable_size(points, scale);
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

    fn make_opaque(&self, target: &wgpu::TextureView) {
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("backdrop opaque") });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("backdrop opaque"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.opaque);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit([encoder.finish()]);
    }

    fn draw(&mut self, motion: Motion) {
        let Some(target) = &self.target else { return };
        let now = Instant::now();
        // The animator takes at most a tenth of a second at once, so the first
        // frame after the clock was stopped doesn't jump.
        let dt = self.drawn.map_or(0.0, |before| now.duration_since(before).as_secs_f32());
        self.drawn = Some(now);
        match motion {
            Motion::Playing => self.animator.step(dt),
            Motion::Gliding => self.animator.coast(dt),
            Motion::Still => {
                self.animator.settle();
                self.drawn = None;
            }
        }
        self.renderer.draw(target, &self.animator, self.width as f32, self.height as f32);
        self.make_opaque(target);
        self.frames += 1;
    }
}
