//! The faces Tint brings with it. Rune's own is Inter, in three weights drawn for small text and none
//! over SemiBold: right for a row of a list, loose and thin as a title or a sung line. These are cut for
//! that size by `scripts/cut-faces.py`, which also settles how large and how tight each is set, so that
//! any of them takes the place of any other without a line moving.

use crate::settings::choices;
use rune::{Family, TextStyle};
use serde::{Deserialize, Serialize};
use std::sync::Once;

/// One weight each. What has no letter in them (Greek, Japanese, Arabic, emoji) comes from the system,
/// as it does everywhere.
static FILES: [&[u8]; 5] = [
    include_bytes!("../assets/modern.ttf"),
    include_bytes!("../assets/display.ttf"),
    include_bytes!("../assets/rounded.ttf"),
    include_bytes!("../assets/serif.ttf"),
    include_bytes!("../assets/wide.ttf"),
];

choices! {
    /// What the words of a song are set in.
    Face { Modern => "Modern", Classic => "Classic", #[default] Rounded => "Rounded", Serif => "Serif", Wide => "Wide" }
}

impl Face {
    fn family(self) -> Family {
        Family::Named(match self {
            Face::Modern => "Tint Modern",
            Face::Classic => "Tint Display",
            Face::Rounded => "Tint Rounded",
            Face::Serif => "Tint Serif",
            Face::Wide => "Tint Wide",
        })
    }

    /// The words of a song at `size` points.
    pub(crate) fn words(self, size: f32) -> TextStyle {
        TextStyle { family: self.family(), ..TextStyle::new(size, 700.0) }
    }
}

/// A title at `size` points: Inter as it is drawn for one.
pub(crate) fn title(size: f32) -> TextStyle {
    Face::Classic.words(size)
}

/// Makes them known to Rune, once. They stay where they are in the program's file and are read from
/// there. Before anything is laid out: a face that came later would have all of it laid out again.
pub(crate) fn load() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        for file in FILES {
            rune::text::add_static_font(file);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wide(words: &str, style: TextStyle) -> f32 {
        rune::text::measure(words, &[], style, None).0
    }

    /// Each is found by its name, and by no other's: a name that isn't known falls back to Inter
    /// without a word, and all five would be the same.
    #[test]
    fn every_face_is_there_and_is_its_own() {
        load();
        let mut widths: Vec<f32> = Face::ALL.iter().map(|face| wide("Хай нас знайде світанок, find us", face.words(30.0))).collect();
        widths.push(wide("Хай нас знайде світанок, find us", TextStyle::new(30.0, 700.0)));
        widths.sort_by(f32::total_cmp);
        assert!(widths.windows(2).all(|pair| pair[1] - pair[0] > 0.5), "{widths:?}");
    }

    /// A line is as tall in one as in another, and its words are as large: the page of lyrics keeps its
    /// height, and the glass round the sung line its place, when another is chosen.
    #[test]
    fn a_line_is_as_tall_in_every_face() {
        load();
        let tall = |style| rune::text::measure("Hx", &[], style, None).1;
        for face in Face::ALL {
            assert_eq!(tall(face.words(30.0)), tall(TextStyle::new(30.0, 700.0)), "{face:?}");
        }
    }
}
