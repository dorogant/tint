//! How Tint hears a song, and what its live backgrounds make of it: the Mac app's own
//! (Sources/Floe/Visualization), name for name and in its order of arithmetic, so that the
//! two can be read side by side and give the same numbers. `tests/swift.rs` holds them to it.
//!
//! ```text
//! sound, 30 blocks a second -> Analyzer -> SpectrumFrame -> BackgroundAnimator::receive
//!                              the window's frame clock  -> BackgroundAnimator::step, or coast after a pause
//!                                                        -> the numbers each background's shader is given
//! ```
//!
//! Nothing here plays, records or draws: the host brings the sound, and the passes that run
//! the shaders are the views' (rune/src/backdrop).
//!
//! `relief` is this app's own: how loud each part of a song was, for the playhead.

// `x.max(0.0).min(1.0)` is Swift's `min(1, max(0, x))`, which takes what isn't a number to
// 0. `clamp` hands it on, and from there it would reach the shader.
#![allow(clippy::manual_clamp)]

pub mod analyzer;
pub mod animator;
pub mod beams;
pub mod beat;
mod frame;
mod memory;
mod pitch;
pub mod rain;
pub mod relief;
pub mod shader;

pub use analyzer::Analyzer;
pub use animator::{BackgroundAnimator, BackgroundConfiguration, BackgroundKind, FluidMotion, FluidUniforms, PALETTE_SIZE, Rgb};
pub use beams::{BeamRig, BeamUniforms, Pattern};
pub use beat::{BeatDetector, Change, Pulse, Spring};
pub use frame::{BANDS, MusicLayers, MusicalTheme, Partials, Section, SpectrumFrame};
pub use pitch::PitchHistory;
pub use rain::{DefocusUniforms, HighwayMotion, HighwayScene, HighwayUniforms, RainMotion, RainPaneUniforms, RainUniforms};
