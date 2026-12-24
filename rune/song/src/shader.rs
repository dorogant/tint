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

/// The train's shaders, each a module of its own: what a computer has to translate for one of them is only
/// what that one needs.
pub mod train {
    use super::PRELUDE;

    pub(super) const COMMON: &str = include_str!("shaders/train/common.wgsl");
    /// The place beyond the glass, and the numbers it is told in.
    pub(super) const PLACE: &str = include_str!("shaders/train/place.wgsl");
    /// The sky over it, and what the ground is told apart by.
    pub(super) const SKY: &str = include_str!("shaders/train/sky.wgsl");
    /// The water on a pane, and how light becomes a picture.
    pub(super) const PANE: &str = include_str!("shaders/train/pane.wgsl");
    const HOUSES: &str = concat!(
        include_str!("shaders/train/letters.wgsl"),
        include_str!("shaders/train/facades.wgsl"),
        include_str!("shaders/train/things.wgsl")
    );

    /// The sky, the hills and the ground, with its roads and its water.
    pub const SKY_FRAGMENT: &str = "sky_fragment";
    pub const LAND_FRAGMENT: &str = "land_fragment";

    pub fn land() -> String {
        [PRELUDE, COMMON, PLACE, SKY, include_str!("shaders/train/land.wgsl")].concat()
    }

    /// Whatever is a block, a wall or a roof (`Sight::solid`), 18 corners each.
    pub const THING: [&str; 2] = ["thing_vertex", "thing_fragment"];
    pub const THING_CORNERS: u32 = 18;

    pub fn things() -> String {
        [PRELUDE, COMMON, PLACE, HOUSES].concat()
    }

    /// Whatever has a shape of its own in such a block (`Sight::cut`), as many corners.
    pub const CUTOUT: [&str; 2] = ["cutout_vertex", "cutout_fragment"];

    pub fn cutouts() -> String {
        [PRELUDE, COMMON, PLACE, HOUSES, include_str!("shaders/train/cutouts.wgsl")].concat()
    }

    pub const TREE: [&str; 2] = ["tree_vertex", "tree_fragment"];
    /// Of a tree, a lamp and a drop.
    pub const CARD_CORNERS: u32 = 6;

    pub fn trees() -> String {
        [PRELUDE, COMMON, PLACE, include_str!("shaders/train/trees.wgsl")].concat()
    }

    pub const LAMP: [&str; 2] = ["lamp_vertex", "lamp_fragment"];

    pub fn lamps() -> String {
        [PRELUDE, COMMON, PLACE, include_str!("shaders/train/lamps.wgsl")].concat()
    }

    /// A tree's own picture: its limbs, and the leaves at their ends.
    pub const LIMB: [&str; 2] = ["limb_vertex", "grown_fragment"];
    pub const LEAF: [&str; 2] = ["leaf_vertex", "grown_fragment"];
    pub const LEAF_CORNERS: u32 = 84;

    pub fn grow() -> String {
        [PRELUDE, COMMON, include_str!("shaders/train/grow.wgsl")].concat()
    }

    /// The water on the pane.
    pub const DROP: [&str; 2] = ["drop_vertex", "drop_fragment"];
    pub const RUNNER: [&str; 2] = ["runner_vertex", "runner_fragment"];
    pub const TRACK: [&str; 2] = ["track_vertex", "track_fragment"];

    pub fn drops() -> String {
        [PRELUDE, COMMON, include_str!("shaders/train/drops.wgsl")].concat()
    }

    /// What is done to a whole picture: taken as it is, put out of focus, drawn out by wet ground, or by the ride.
    pub const TAKEN_FRAGMENT: &str = "taken_fragment";
    pub const LENS_FRAGMENT: &str = "lens_fragment";
    pub const TAIL_FRAGMENT: &str = "tail_fragment";
    pub const MOVED_FRAGMENT: &str = "moved_fragment";

    pub fn lens() -> String {
        [PRELUDE, COMMON, include_str!("shaders/train/lens.wgsl")].concat()
    }

    /// The pane, with all that lies on it.
    pub const GLASS_FRAGMENT: &str = "glass_fragment";

    pub fn glass() -> String {
        [PRELUDE, COMMON, PANE, include_str!("shaders/train/glass.wgsl")].concat()
    }

    /// What never changes: the marks on the glass, the breath's grain, and the clouds, on a sheet so large.
    pub const MARKS_FRAGMENT: &str = "marks_fragment";
    pub const GRAIN_FRAGMENT: &str = "grain_fragment";
    pub const CLOUDS_FRAGMENT: &str = "clouds_fragment";
    pub const CLOUDS: [u32; 2] = [2048, 768];

    pub fn once() -> String {
        [PRELUDE, COMMON, include_str!("shaders/train/once.wgsl")].concat()
    }
}

/// What the car has of its own: the ground of a street, and the door with its window. All else is the train's, and so
/// are the names of what is called.
pub mod car {
    use super::PRELUDE;
    use super::train::{COMMON, PANE, PLACE, SKY};

    pub fn street() -> String {
        [PRELUDE, COMMON, PLACE, SKY, include_str!("shaders/car/street.wgsl")].concat()
    }

    pub fn glass() -> String {
        [PRELUDE, COMMON, PANE, include_str!("shaders/car/glass.wgsl")].concat()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::car::Door;
    use crate::train::{Eye, Pane, Place, SHEET};
    use crate::{BeamUniforms, FluidUniforms};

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
                other => panic!("{name}.{field} is {other}, whose place in memory nobody has thought of"),
            })
            .sum()
    }

    /// What a shader reads is what it is handed: the numbers go to the graphics chip as they lie in memory.
    #[test]
    fn the_shaders_read_as_many_numbers_as_they_are_given() {
        assert_eq!(floats(&fluid(), "FluidUniforms") * 4, size_of::<FluidUniforms>());
        assert_eq!(floats(&beams(), "BeamUniforms") * 4, size_of::<BeamUniforms>());
        assert_eq!(floats(&train::land(), "Eye") * 4, size_of::<Eye>());
        assert_eq!(floats(&train::land(), "Place") * 4, size_of::<Place>());
        assert_eq!(floats(&train::glass(), "Pane") * 4, size_of::<Pane>());
        assert_eq!(floats(&car::glass(), "Pane") * 4, size_of::<Door>());
        assert!(train::trees().contains(&format!("SHEET_HIGH: f32 = {}.0", SHEET[1])));
        assert!(train::once().contains(&format!("CLOUD_ROWS: f32 = {}.0", train::CLOUDS[1] / 12)) && train::once().contains("CLOUDS_HIGH: f32 = 12.0"));
    }
}
