//! The live background behind the interface. It is drawn into a texture on the
//! device the interface itself is drawn with, and the interface shows that texture
//! as its bottom layer, so both arrive in one frame.
//!
//! It costs GPU time only while there is something to see move: a song playing in
//! a window that can be seen. After a pause it glides to a stop and the clock
//! stops with it; minimised or covered, the clock stops at once. The interface
//! redrawing for its own reasons (a button under the pointer) doesn't draw the
//! background again: the texture keeps its last picture.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use slint::wgpu_30::wgpu;
use slint::{ComponentHandle, GraphicsAPI, RenderingState, Timer, TimerMode};
use tint_backdrop::{BackgroundAnimator, BackgroundConfiguration, BackgroundKind, Renderer};

use crate::sound::Sound;
use crate::{MainWindow, journal};

pub struct Backdrop {
    state: Rc<State>,
    window: slint::Weak<MainWindow>,
}

struct State {
    /// The frame clock: 30 a second, as Fluid runs on the Mac.
    clock: Timer,
    playing: Cell<bool>,
    visible: Cell<bool>,
    /// The glide after a pause has finished: nothing is moving.
    rested: Cell<bool>,
    /// The clock ticked since the last draw.
    due: Cell<bool>,
    /// Colours to take up at the next draw, and whether to fade to them.
    palette: RefCell<Option<(BackgroundConfiguration, bool)>>,
}

impl Backdrop {
    /// Starts drawing behind `window`, moved by what `sound` hears.
    pub fn attach(window: &MainWindow, sound: Rc<Sound>) -> Result<Backdrop, slint::SetRenderingNotifierError> {
        let state = Rc::new(State {
            clock: Timer::default(),
            playing: Cell::new(false),
            visible: Cell::new(true),
            rested: Cell::new(true),
            due: Cell::new(true),
            palette: RefCell::new(None),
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
                    let mut stale = shared.due.take();
                    if let Some(image) = painter.fit(size.width, size.height, scale) {
                        window.set_backdrop(image);
                        stale = true;
                    }
                    if let Some((palette, faded)) = shared.palette.take() {
                        painter.animator.configure(palette, faded && shared.playing.get());
                        stale = true;
                    }
                    if !stale {
                        return;
                    }
                    if !shared.visible.get() {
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

    /// Whether a song is playing: the picture moves with it, and glides to a stop
    /// when it pauses.
    pub fn set_playing(&self, playing: bool) {
        if self.state.playing.replace(playing) != playing {
            self.state.rested.set(false);
            self.pace();
        }
    }

    /// Whether the window can be seen at all.
    pub fn set_visible(&self, visible: bool) {
        if self.state.visible.replace(visible) != visible {
            self.pace();
            if visible && self.state.palette.borrow().is_some() && let Some(window) = self.window.upgrade() {
                window.window().request_redraw();
            }
        }
    }

    /// The colours to draw with, `faded` in over a moment or at once.
    pub fn set_palette(&self, palette: BackgroundConfiguration, faded: bool) {
        *self.state.palette.borrow_mut() = Some((palette, faded));
        if self.state.visible.get() && let Some(window) = self.window.upgrade() {
            window.window().request_redraw();
        }
    }

    /// Runs the clock exactly while there is movement someone can see.
    fn pace(&self) {
        let state = &self.state;
        let wanted = state.visible.get() && (state.playing.get() || !state.rested.get());
        if !wanted {
            state.clock.stop();
        } else if !state.clock.running() {
            let weak = self.window.clone();
            let shared = Rc::downgrade(state);
            state.clock.start(TimerMode::Repeated, Duration::from_millis(33), move || {
                if let (Some(window), Some(state)) = (weak.upgrade(), shared.upgrade()) {
                    state.due.set(true);
                    window.window().request_redraw();
                }
            });
        }
    }
}

enum Motion {
    Playing,
    Gliding,
    Still,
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
        let mut animator = BackgroundAnimator::new();
        // An animator has no colours until it is given some, and draws black.
        animator.configure(BackgroundConfiguration::default(), false);
        Ok(Painter {
            device,
            renderer,
            animator,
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
            Motion::Still => {}
        }
        self.renderer.draw(target, &self.animator, self.width as f32, self.height as f32);
        self.frames += 1;
    }
}
