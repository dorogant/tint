//! Tint's live backgrounds for Windows: the motion, the shaders and a renderer,
//! ported from the Mac app's Swift and Metal (Sources/Floe/Visualization and
//! Views/ReactiveBackground.swift) and drawn with wgpu, so the same code draws
//! on a Mac, where tests/metal_reference.rs holds it to the pictures Metal drew.
//!
//! ```text
//! tint_signal::SpectrumFrame (30 Hz) -> BackgroundAnimator::receive
//! the app's frame clock               -> BackgroundAnimator::step, or coast after a pause
//!                                     -> Renderer::encode into the window's texture
//! ```
//!
//! Window surfaces, presentation and the frame clock belong to the app.

// `x.max(0.0).min(1.0)` is Swift's `min(1, max(0, x))`, which takes a NaN to 0.
// `clamp` hands the NaN on, and from there it would reach the shader.
#![allow(clippy::manual_clamp)]

pub mod animator;
pub mod beams;
pub mod beat;
mod chladni;
pub mod offscreen;
pub mod rain;
pub mod renderer;
mod sand;
pub mod shader;
mod stages;

pub use animator::{
    BackgroundAnimator, BackgroundConfiguration, BackgroundKind, FALLBACK_SHADES, FluidMotion, FluidUniforms, PALETTE_SIZE, Rgb,
};
pub use beams::{BeamRig, BeamUniforms, Pattern};
pub use rain::{DefocusUniforms, HighwayMotion, HighwayScene, HighwayUniforms, RainMotion, RainPaneUniforms, RainUniforms};
pub use beat::{BeatDetector, Pulse, Spring};
pub use chladni::SandStep;
pub use renderer::{Renderer, RendererError};
