//! The shaders, as WGSL ported from `ReactiveShader` in the Mac app. Each kind
//! is its own module: the prelude every kind shares, then its own source.
//!
//! Metal's `half` (16 bits, 11 of them mantissa) is `f32` throughout. On the
//! Mac's own GPU that leaves 2.0% to 4.8% of a 973x616 picture's bytes one code
//! value from Metal's, and in the fully clear picture 0.004% two away
//! (tests/metal_reference.rs measures it). What `half` rounded and `f32` doesn't:
//! - `noise`: its four corners and the blend between them, to 1/2048 at the coarsest;
//! - the ink, its fill, the strands and every product of them, to about a
//!   sixteenth of a code value at the brightness Fluid has;
//! - the last sum of colour and dither, which decides the byte.
//!
//! Where the two differ Metal's byte is mostly the lower one: this picture is
//! 0.016 to 0.033 of a code value lighter on average. Metal's alpha, 0.9 as a
//! `half`, is 0.89990, and that accounts for a tenth of it (tried: 0.0158 to
//! 0.0137 with the same alpha here); the rest is rounding along the way.

/// What every kind's shader begins with.
pub const PRELUDE: &str = include_str!("shaders/prelude.wgsl");

/// Fluid's uniforms and fragment shader; `PRELUDE` goes before it.
pub const FLUID: &str = include_str!("shaders/fluid.wgsl");

/// The vertex entry point every kind draws its full-screen triangle with.
pub const VERTEX: &str = "background_vertex";

/// Fluid's fragment entry point, and the one for a target whose format is sRGB.
pub const FLUID_FRAGMENT: &str = "fluid_fragment";
pub const FLUID_FRAGMENT_SRGB: &str = "fluid_fragment_srgb";

/// Fluid's whole module.
pub fn fluid() -> String {
    [PRELUDE, FLUID].concat()
}

pub fn chladni() -> String {
    [PRELUDE, include_str!("shaders/chladni.wgsl")].concat()
}

pub fn scenes() -> String {
    [PRELUDE, include_str!("shaders/scenes.wgsl")].concat()
}
