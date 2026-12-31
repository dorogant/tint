//! What the interface says fits where it says it, in a language with longer words than English.

use super::*;
use rune::ElementInfo;
use tint_ui::settings::{Language, Size};

/// Whether it is wider than the button it stands on.
fn sticks_out(all: &[ElementInfo], words: &ElementInfo) -> bool {
    let above = std::iter::successors(words.parent, |&at| all[at].parent).map(|at| &all[at]);
    let button = above.take_while(|holder| !holder.clips).find(|holder| matches!(holder.role, "button" | "radio" | "switch" | "tab" | "menuitem"));
    button.is_some_and(|button| words.rect[0] < button.rect[0] - 0.5 || words.rect[0] + words.rect[2] > button.rect[0] + button.rect[2] + 0.5)
}

/// Every scene in the smallest window. The made-up songs and playlists are named in Latin letters, so what is cut
/// and written in Cyrillic is Tint's own.
fn cut(size: Size) -> Vec<String> {
    let mut cut = Vec::new();
    for (scene, set) in crate::SCENES {
        let mut runtime = open(MIN_SIZE, 1.0);
        runtime.state.settings.language = Language::Ukrainian;
        runtime.state.settings.size = size;
        set(&mut runtime.state);
        for _ in 0..12 {
            runtime.frame(0.1);
        }
        let all = runtime.elements();
        for element in &all {
            let Some(text) = element.text.as_ref().filter(|text| text.chars().any(|letter| ('а'..='я').contains(&letter))) else { continue };
            let runs_out = !element.wrap && element.text_size.is_some_and(|[width, _]| width > element.rect[2] + 1.0);
            if element.text_cut || runs_out || sticks_out(&all, element) {
                cut.push(format!("{scene}: {text}"));
            }
        }
    }
    cut.sort();
    cut.dedup();
    cut
}

#[test]
fn nothing_the_interface_says_is_cut_or_runs_out_of_its_place() {
    assert_eq!(cut(Size::Large), [""; 0]);
}

/// Where there is no room for so large a page some of it is laid out another way.
#[test]
fn nor_is_it_at_the_largest_size() {
    assert_eq!(cut(Size::Huge), [""; 0]);
}
