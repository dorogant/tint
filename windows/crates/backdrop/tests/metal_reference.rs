//! Holds the picture wgpu draws to the one the Mac app's Metal renderer drew
//! from the same uniforms (tests/reference, written by the Mac's own code).

mod common;

use common::{REFERENCE_HEIGHT, REFERENCE_WIDTH, SCENES, STATES, Stage, distance, gpu, scene, state};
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

/// Beams, Rain and Highway on an Apple GPU, where again only `half` against
/// `f32` is left. Measured on an M3 over four pictures of each (a soft pad; just
/// after a kick; blur 0 with every setting up and the strobe or the lightning
/// at its brightest; blur 2, a pause and a cover change under way):
///
/// - Beams: 2.4% to 4.3% of bytes one code value off (mean 0.024 to 0.043), none further.
/// - Rain: 0.7% to 2.8% (mean 0.007 to 0.028), none further.
/// - Highway: 0.8% to 2.2% (mean 0.008 to 0.022); in two of the four pictures
///   2 bytes and 1 byte of 2.4 million are two off.
///
/// Highway's figure is for all seven of its passes: the street in 16-bit
/// floats, each blur's two smaller copies made by `halve_fragment` where the
/// Mac has Metal make them, and the pane. The limits are twice the worst mean,
/// and 24 bytes of a picture two off. Tried against these pictures, a slip in
/// the second digit of one number:
///
/// - a beam's cone 0.57 wide for 0.58: mean up to 0.21, 1.4% of bytes two off, some three. Caught.
/// - a beam's core 0.18 wide for 0.17: 0.45% of bytes two off. Caught.
/// - Rain's lamps spread by 0.076 for 0.075: mean 0.060 to 0.081 in three of the four. Caught, by the mean alone.
/// - Rain's glint to the power 5.1 for 5: 77 bytes two off under lightning. Caught.
/// - Highway's streaks 0.034 for 0.033: mean 0.085 to 0.13. Caught.
/// - Highway's drops reading the street at size 1.3 for 1.2: bytes 34 off. Caught.
/// - Highway's far blur fading from 0.56 of its radius for 0.55: mean 0.015 to
///   0.028 and 4 bytes two off. Not told from rounding: the far blur is a
///   sixteenth of the pixels, spread wide.
const APPLE_BEAMS: Limits = Limits { mean: 0.09, largest: 2, over_one: 0.00001 };
const APPLE_RAIN: Limits = Limits { mean: 0.056, largest: 2, over_one: 0.00001 };
const APPLE_HIGHWAY: Limits = Limits { mean: 0.045, largest: 2, over_one: 0.00001 };

/// Away from an Apple GPU, measured on GitHub's Windows machine (Direct3D's
/// software adapter) over the four pictures. Beams: mean 0.024 to 0.042, never
/// more than one off. Rain: mean 0.34 to 1.29, 3.4% to 11.1% of bytes more than
/// one off. Highway: mean 0.18 to 2.96, 1.9% to 14.6%. Rain's and Highway's
/// differences are all in the running drops: where one starts comes from
/// `fract(sin(x) * 43758)` in the shader, and every GPU's `sin` has its own last
/// place, which that turns into a drop somewhere else. The pane, the lamps and
/// the still drops match. The limits are a little over what was measured, and
/// below a wrong picture: Highway without its far blur is 4.4 to 12.4 off in the mean.
const OTHER_BEAMS: Limits = Limits { mean: 0.2, largest: 4, over_one: 0.001 };
const OTHER_RAIN: Limits = Limits { mean: 2.0, largest: 255, over_one: 0.17 };
const OTHER_HIGHWAY: Limits = Limits { mean: 3.6, largest: 255, over_one: 0.22 };

#[test]
fn beams_rain_and_highway_draw_the_pictures_metal_drew() {
    let mut stage = Stage::new(REFERENCE_WIDTH, REFERENCE_HEIGHT);
    let info = &gpu().info;
    let apple = info.backend == wgpu::Backend::Metal && info.name.starts_with("Apple");
    let mut failures = Vec::new();
    let limits = if apple { [APPLE_BEAMS, APPLE_RAIN, APPLE_HIGHWAY] } else { [OTHER_BEAMS, OTHER_RAIN, OTHER_HIGHWAY] };
    for ((kind_name, kind), limits) in SCENES.into_iter().zip(limits) {
        for name in STATES {
            let scene = scene(kind_name, name);
            let ours = scene.draw(kind, &mut stage.offscreen, &mut stage.renderer);
            let d = distance(&ours, &scene.metal);
            let two_off = ours.iter().zip(&scene.metal).filter(|(a, b)| a.abs_diff(**b) > 1).count();
            println!("{kind:?} against Metal, {name}: {d} ({two_off} bytes)");
            if d.mean > limits.mean || d.largest > limits.largest || d.over_one > limits.over_one {
                let path = std::env::temp_dir().join(format!("tint-backdrop-{kind_name}-{name}.png"));
                common::write_png(&path, &ours, REFERENCE_WIDTH, REFERENCE_HEIGHT);
                failures.push(format!(
                    "{}: {d}, over the limits of mean {}, largest {}, {}% more than one off (drawn picture at {})",
                    scene.name,
                    limits.mean,
                    limits.largest,
                    limits.over_one * 100.0,
                    path.display()
                ));
            }
        }
    }
    assert!(failures.is_empty(), "wgpu's pictures on {} are not the Mac's:\n{}", info.name, failures.join("\n"));
}

/// The same for the three kinds' sRGB pipelines: every one decodes what the GPU will encode.
#[test]
fn an_srgb_target_holds_the_same_picture_of_every_kind() {
    let gpu = gpu();
    let format = wgpu::TextureFormat::Bgra8UnormSrgb;
    let mut plain = Stage::new(REFERENCE_WIDTH, REFERENCE_HEIGHT);
    let mut renderer = Renderer::new(&gpu.device, &gpu.queue, format).expect("the shaders must compile");
    let mut offscreen = Offscreen::new(gpu, REFERENCE_WIDTH, REFERENCE_HEIGHT, format);
    for (kind_name, kind) in SCENES {
        let scene = scene(kind_name, "2-loud-sunset");
        let expected = scene.draw(kind, &mut plain.offscreen, &mut plain.renderer);
        let d = distance(&scene.draw(kind, &mut offscreen, &mut renderer), &expected);
        println!("{kind:?} into an sRGB target against a plain one: {d}");
        // As Fluid: a value decoded here and encoded again by the GPU comes back
        // to within the GPU's accuracy. On an M3 5.5% to 10.8% of bytes are one off.
        // Beams and Rain have none further off. Highway has 3 to 6 pixels of
        // 599,368 that are, by up to 10: each is a drop looking at a lamp, where
        // the street's light is hundreds of times white from one pixel of it to
        // the next, and the two pipelines are two compilations of the pane that
        // don't round the drop's bend the same way in its last place. (The plain
        // one is the one held to Metal's picture above.)
        assert!(d.mean < 0.2, "{kind:?}: {d}");
        if kind == tint_backdrop::BackgroundKind::Highway {
            assert!(d.over_one < 0.00002, "{kind:?}: {d}");
        } else {
            assert!(d.largest <= 1, "{kind:?}: {d}");
        }
    }
}

/// The same uniforms give the same bytes for the kinds with passes of their own
/// too, with another kind and another moment drawn in between: nothing of an
/// earlier frame is left in the smoke or in the street.
#[test]
fn the_same_uniforms_draw_the_same_bytes_of_every_kind() {
    let mut stage = Stage::new(REFERENCE_WIDTH, REFERENCE_HEIGHT);
    for (kind_name, kind) in SCENES {
        let scene = scene(kind_name, "3-clear-neutral");
        let first = scene.draw(kind, &mut stage.offscreen, &mut stage.renderer);
        let (other_name, other_kind) = SCENES[(SCENES.iter().position(|(name, _)| *name == kind_name).unwrap() + 1) % SCENES.len()];
        common::scene(other_name, "1-quiet-ocean").draw(other_kind, &mut stage.offscreen, &mut stage.renderer);
        common::scene(kind_name, "1-quiet-ocean").draw(kind, &mut stage.offscreen, &mut stage.renderer);
        let again = scene.draw(kind, &mut stage.offscreen, &mut stage.renderer);
        assert!(first == again, "two frames of {kind:?} from the same uniforms differ");
    }
}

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
