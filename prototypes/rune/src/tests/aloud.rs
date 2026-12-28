//! What a screen reader is told, and what it and somebody who steers by voice can do.

use super::{SCENES, open, settle};
use rune::Runtime;
use rune::a11y::{Action, ActionData};
use tint_ui::app::{SIZE, Tint};
use tint_ui::preferences::Section;

/// Tells the slider with this key a number, as Windows' `RangeValue.SetValue` does and `AXValue`
/// on a Mac. Whether it was taken.
fn tell(runtime: &mut Runtime<Tint>, key: &str, number: f64) -> bool {
    let taken = runtime.accessibility_action(key, Action::SetValue, Some(ActionData::NumericValue(number)));
    settle(runtime);
    taken
}

/// The number it is known by outside.
fn number(runtime: &Runtime<Tint>, key: &str) -> f64 {
    let tree = runtime.accessibility_tree();
    let (_, node) = tree.nodes.iter().find(|(_, node)| node.author_id() == Some(key)).unwrap_or_else(|| panic!("missing {key}"));
    node.numeric_value().unwrap_or_else(|| panic!("{key} has no number"))
}

/// A slider that takes no number can only be gone along step by step.
#[test]
fn every_kind_of_slider_comes_to_the_number_it_is_told() {
    let mut refused = Vec::new();
    let mut check = |runtime: &mut Runtime<Tint>, key: &str, told: f64| {
        let before = number(runtime, key);
        assert_ne!(before.round(), told, "{key} is there already");
        let taken = tell(runtime, key, told);
        let now = number(runtime, key);
        // The song goes on by itself, so its slider may be a moment further.
        if !taken || (now - told).abs() > 1.5 {
            refused.push(format!("{key}: {before} told {told}, taken {taken}, now {now}"));
        }
    };
    let mut bar = open(SIZE, 1.0);
    settle(&mut bar);
    check(&mut bar, "volume", 41.0);
    check(&mut bar, "progress", 90.0);

    let mut looks = open(SIZE, 1.0);
    looks.update(|app, tx| app.open_settings(Some(Section::Appearance), tx));
    settle(&mut looks);
    check(&mut looks, "glass", 41.0);

    let mut equalizer = open(SIZE, 1.0);
    equalizer.update(|app, tx| {
        app.settings.equalizer.on = true;
        app.settings.equalizer.tone.trim(0.0);
        app.open_settings(Some(Section::Equalizer), tx);
    });
    settle(&mut equalizer);
    check(&mut equalizer, "equalizer-preamp", -3.0);
    check(&mut equalizer, "band-3", 4.0);
    assert!(refused.is_empty(), "{refused:#?}");
}

/// Which one plays, and which one can't be reached, is written on its row. A screen reader has to say it as well.
#[test]
fn a_device_says_what_is_written_on_its_row() {
    for (scene, key, word) in [("devices-shown", "device-tint", "Active device"), ("devices-chosen", "device-car", "Restricted"), ("devices-chosen", "device-phone", "Will play here")] {
        let mut runtime = open(SIZE, 1.0);
        let show = SCENES.iter().find(|(name, _)| *name == scene).expect("a scene").1;
        runtime.update(move |app, _| show(app));
        settle(&mut runtime);
        let tree = runtime.accessibility_tree();
        let (_, node) = tree.nodes.iter().find(|(_, node)| node.author_id() == Some(key)).unwrap_or_else(|| panic!("missing {key} in {scene}"));
        let said = [node.label(), node.value(), node.description()].into_iter().flatten().collect::<Vec<_>>().join(", ");
        assert!(said.contains(word), "{key} says {said:?} and not {word:?}");
    }
}
