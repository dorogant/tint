//! What the interface says fits where it says it, in a language with longer words than English.

use super::*;
use tint_ui::settings::{Language, Size};

/// Every scene in the smallest window and the largest size. The made-up songs and
/// playlists are named in Latin letters, so what is cut and written in Cyrillic is Tint's own.
#[test]
fn nothing_the_interface_says_is_cut_or_runs_out_of_its_place() {
    let mut cut = Vec::new();
    for (scene, set) in crate::SCENES {
        let mut runtime = open((940.0, 600.0), 1.0);
        runtime.state.settings.language = Language::Ukrainian;
        runtime.state.settings.size = Size::Large;
        set(&mut runtime.state);
        for _ in 0..12 {
            runtime.frame(0.1);
        }
        for element in runtime.elements() {
            let Some(text) = element.text.as_ref().filter(|text| text.chars().any(|letter| ('а'..='я').contains(&letter))) else { continue };
            let runs_out = !element.wrap && element.text_size.is_some_and(|[width, _]| width > element.rect[2] + 1.0);
            if element.text_cut || runs_out {
                cut.push(format!("{scene}: {text}"));
            }
        }
    }
    cut.sort();
    cut.dedup();
    assert!(cut.is_empty(), "{cut:#?}");
}
