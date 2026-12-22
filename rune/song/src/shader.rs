//! The shaders, as WGSL written after `ReactiveShader` in the Mac app, whose own of these
//! kinds haven't changed since. Each kind is its own module: the prelude every kind shares,
//! then its own source.
//!
//! Metal's `half` (16 bits, 11 of them mantissa) is `f32` throughout. On the
//! Mac's own GPU that leaves 2.0% to 4.8% of a 973x616 picture's bytes one code
//! value from Metal's, and in the fully clear picture 0.004% two away, as measured with
//! the crate these came from. What `half` rounded and `f32` doesn't:
//! - `noise`: its four corners and the blend between them, to 1/2048 at the coarsest;
//! - the ink, its fill, the strands and every product of them, to about a
//!   sixteenth of a code value at the brightness Fluid has;
//! - the last sum of colour and dither, which decides the byte.

/// What every kind's shader begins with.
pub const PRELUDE: &str = include_str!("shaders/prelude.wgsl");
/// The vertex entry point every kind draws its full-screen triangle with.
pub const VERTEX: &str = "background_vertex";
/// The wet pane Rain and Highway share; it goes between the prelude and the kind's own source.
const PANE: &str = include_str!("shaders/pane.wgsl");

pub const FLUID_FRAGMENT: &str = "fluid_fragment";

pub fn fluid() -> String {
    [PRELUDE, include_str!("shaders/fluid.wgsl")].concat()
}

/// Beams' two passes: the smoke into a small texture, then the light over it.
pub const HAZE_FRAGMENT: &str = "haze_fragment";
pub const BEAMS_FRAGMENT: &str = "beams_fragment";

pub fn beams() -> String {
    [PRELUDE, include_str!("shaders/beams.wgsl")].concat()
}

pub const RAIN_FRAGMENT: &str = "rain_fragment";

pub fn rain() -> String {
    [PRELUDE, PANE, include_str!("shaders/rain.wgsl")].concat()
}

/// Highway's passes: the street, a blur used twice, the step that halves a
/// picture between them, and the pane over all of it.
pub const HIGHWAY_FRAGMENT: &str = "highway_fragment";
pub const DEFOCUS_FRAGMENT: &str = "defocus_fragment";
pub const HALVE_FRAGMENT: &str = "halve_fragment";
pub const HIGHWAY_PANE_FRAGMENT: &str = "highway_pane_fragment";

pub fn highway() -> String {
    [PRELUDE, PANE, include_str!("shaders/highway.wgsl")].concat()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BeamUniforms, DefocusUniforms, FluidUniforms, HighwayUniforms, RainPaneUniforms, RainUniforms};

    /// How many floats a struct of a shader's has.
    fn floats(source: &str, name: &str) -> usize {
        let start = source.find(&format!("struct {name} {{")).unwrap_or_else(|| panic!("{name} is no struct of the shader's"));
        let body = source[start..].split(['{', '}']).nth(1).unwrap();
        let fields = body.lines().map(|line| line.split("//").next().unwrap().trim()).filter_map(|line| line.split_once(": "));
        fields
            .map(|(field, kind)| match kind.trim_end_matches(',') {
                "vec4<f32>" => 4,
                kind if kind.starts_with("array<vec4<f32>, ") => {
                    4 * kind["array<vec4<f32>, ".len()..].trim_end_matches('>').parse::<usize>().unwrap()
                }
                "RainPaneUniforms" => floats(source, "RainPaneUniforms"),
                other => panic!("{name}.{field} is {other}, whose place in memory nobody has thought of"),
            })
            .sum()
    }

    /// What a shader reads is what it is handed: the numbers go to the graphics chip as they lie in memory.
    #[test]
    fn the_shaders_read_as_many_numbers_as_they_are_given() {
        assert_eq!(floats(&fluid(), "FluidUniforms") * 4, size_of::<FluidUniforms>());
        assert_eq!(floats(&beams(), "BeamUniforms") * 4, size_of::<BeamUniforms>());
        assert_eq!(floats(&rain(), "RainUniforms") * 4, size_of::<RainUniforms>());
        assert_eq!(floats(&highway(), "RainPaneUniforms") * 4, size_of::<RainPaneUniforms>());
        assert_eq!(floats(&highway(), "HighwayUniforms") * 4, size_of::<HighwayUniforms>());
        assert_eq!(floats(&highway(), "DefocusUniforms") * 4, size_of::<DefocusUniforms>());
    }
}
