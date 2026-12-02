//! Holds the picture wgpu draws to the one the Mac app's Metal renderer drew
//! from the same uniforms (tests/reference, written by the Mac's own code).

mod common;

use common::{REFERENCE_HEIGHT, REFERENCE_WIDTH, STATES, Stage, distance, gpu, state};
use tint_backdrop::Renderer;
use tint_backdrop::offscreen::Offscreen;

/// How far a picture may be from Metal's, in code values of the 8 bits.
struct Limits {
    mean: f64,
    largest: u8,
    /// The share of bytes that may be more than one off.
    over_one: f64,
}

/// On an Apple GPU the only difference from the Mac app is `half` against
/// `f32` (the same GPU, the same Metal compiler, the same dither). Measured on
/// an M3 over the four pictures: 2.0% to 4.8% of bytes one code value off (mean
/// 0.020 to 0.048), and in the fully clear picture alone 0.004% two off. The
/// limits are twice that, and they tell a slip from a rounding: tried against
/// these pictures, 0.39 for 0.40 in the fill gave a mean of 0.30 to 0.53, the
/// alpha 0.902 for 0.9 gave 0.31 to 0.38, the warp 2.81 for 2.8 gave up to
/// 0.27 with bytes 14 off, the breath 0.036 for 0.035 gave 0.14 with bytes 5
/// off, and the luma limit 0.61 for 0.6 gave 0.10 with 0.18% two off.
const APPLE: Limits = Limits { mean: 0.1, largest: 2, over_one: 0.0002 };

/// Any other GPU also does its own arithmetic: no fused multiply-adds where
/// Metal's fast math may fuse them, its own `exp2` and `pow`, its own rounding to
/// 8 bits. Measured on Direct3D 12's software adapter (GitHub's Windows machine)
/// over the four pictures: 27% to 30% of bytes one code value off, nearly all of
/// them one higher (mean 0.27 to 0.30, bias +0.27 to +0.28), at most 0.0045% two
/// off and none more than three. The limits are twice that. They still tell a
/// slip in the fill, the alpha or the warp from rounding (see above: those gave
/// bytes 5 to 14 off, or 0.18% two off), though no longer by the mean alone.
const OTHER: Limits = Limits { mean: 0.6, largest: 6, over_one: 0.0001 };

#[test]
fn fluid_draws_the_picture_metal_drew() {
    let mut stage = Stage::new(REFERENCE_WIDTH, REFERENCE_HEIGHT);
    let info = &gpu().info;
    let limits = if info.backend == wgpu::Backend::Metal && info.name.starts_with("Apple") { APPLE } else { OTHER };
    let mut failures = Vec::new();
    for name in STATES {
        let state = state(name);
        let ours = stage.offscreen.render_fluid(&stage.renderer, &state.uniforms).to_vec();
        let d = distance(&ours, &state.metal);
        println!("Fluid against Metal, {name}: {d}");
        if d.mean > limits.mean || d.largest > limits.largest || d.over_one > limits.over_one {
            // What was drawn, for looking at: the reference is beside it in tests/reference.
            let path = std::env::temp_dir().join(format!("tint-backdrop-{name}.png"));
            common::write_png(&path, &ours, REFERENCE_WIDTH, REFERENCE_HEIGHT);
            failures.push(format!("{name}: {d} (drawn picture at {})", path.display()));
        }
    }
    assert!(
        failures.is_empty(),
        "wgpu's Fluid on {} is not the Mac's (limits: mean {}, largest {}, {}% more than one off):\n{}",
        info.name,
        limits.mean,
        limits.largest,
        limits.over_one * 100.0,
        failures.join("\n")
    );
}

/// An sRGB target must end up holding the same picture: the shader undoes the
/// encoding the GPU adds. Windows offers `Bgra8UnormSrgb` first for a surface,
/// and taking it would otherwise draw the whole background too light.
#[test]
fn an_srgb_target_holds_the_same_picture() {
    let gpu = gpu();
    let state = state("2-loud-sunset");
    let mut plain = Stage::new(REFERENCE_WIDTH, REFERENCE_HEIGHT);
    let expected = plain.offscreen.render_fluid(&plain.renderer, &state.uniforms).to_vec();
    let format = wgpu::TextureFormat::Bgra8UnormSrgb;
    let renderer = Renderer::new(&gpu.device, &gpu.queue, format).expect("the shaders must compile");
    let mut offscreen = Offscreen::new(gpu, REFERENCE_WIDTH, REFERENCE_HEIGHT, format);
    let d = distance(offscreen.render_fluid(&renderer, &state.uniforms), &expected);
    // What the target would hold had the shader not decoded: every colour encoded a second time.
    let twice: Vec<u8> = expected
        .iter()
        .enumerate()
        .map(|(i, byte)| {
            let v = f32::from(*byte) / 255.0;
            let encoded = if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
            if i % 4 == 3 { *byte } else { (encoded * 255.0).round() as u8 }
        })
        .collect();
    let undone = distance(&twice, &expected);
    println!("Fluid into an sRGB target against a plain one: {d}");
    println!("Encoded twice it would be: {undone}");
    // Decoded here and encoded again by the GPU, a value comes back to within
    // the GPU's own accuracy, which decides the byte where it sat near a
    // rounding edge: 9.0% of bytes are one off on an M3, none by more.
    assert!(d.largest <= 1 && d.mean < 0.2, "{d}");
    assert!(undone.mean > 20.0, "the check must be able to tell: {undone}");
}

/// The same uniforms must give the same bytes every time, or no comparison means anything.
#[test]
fn the_same_uniforms_draw_the_same_bytes() {
    let mut stage = Stage::new(REFERENCE_WIDTH, REFERENCE_HEIGHT);
    let state = state("3-clear-neutral");
    let first = stage.offscreen.render_fluid(&stage.renderer, &state.uniforms).to_vec();
    let other = common::state("1-quiet-ocean");
    stage.offscreen.render_fluid(&stage.renderer, &other.uniforms);
    let again = stage.offscreen.render_fluid(&stage.renderer, &state.uniforms);
    assert!(first == again, "two frames from the same uniforms differ");
}
