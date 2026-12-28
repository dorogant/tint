//! The equalizer's page over the made-up session: pulled at, pressed, typed into and looked at in
//! every size and state it has.

use super::{FRAME, builds, close, counting, key, offered, open, pick, rect, right, settle, tap};
use rune::{Key, Runtime};
use tint_ui::app::{MIN_SIZE, SIZE, Tint};
use tint_ui::model::Shaping;
use tint_ui::preferences::Section;
use tint_ui::settings::{Curve, Effect, Equalizer, Language, Size, Tone};

/// The page with the equalizer on, and `change` made to what is set.
fn page(change: impl FnOnce(&mut Equalizer) + 'static) -> Runtime<Tint> {
    let mut runtime = open(SIZE, 1.0);
    runtime.update(|app, tx| {
        app.settings.equalizer.on = true;
        change(&mut app.settings.equalizer);
        app.open_settings(Some(Section::Equalizer), tx);
    });
    settle(&mut runtime);
    runtime
}

fn equalizer(runtime: &Runtime<Tint>) -> &Equalizer {
    &runtime.state.settings.equalizer
}

fn gain(runtime: &Runtime<Tint>, band: usize) -> f32 {
    equalizer(runtime).tone.gains[band]
}

fn write(runtime: &mut Runtime<Tint>, text: &str) {
    for letter in text.chars() {
        key(runtime, Key::Text(letter.to_string()));
    }
}

/// Where the hand has to be over a band for a gain.
fn place(runtime: &Runtime<Tint>, band: usize, gain: f32) -> (f32, f32) {
    let ([x, y, w, h], [_, _, _, over]) = (rect(runtime, &format!("band-{band}")), rect(runtime, "equalizer-chart"));
    // The chart is 212 points high, and the most and the least are 132 of them apart.
    let tall = over * 132.0 / 212.0;
    (x + w / 2.0, y + h / 2.0 - gain / 12.0 * tall)
}

fn press(runtime: &mut Runtime<Tint>, band: usize, gain: f32) {
    let (x, y) = place(runtime, band, gain);
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.frame(FRAME);
}

/// Long enough for the next press to be the first of its own.
fn wait(runtime: &mut Runtime<Tint>) {
    for _ in 0..45 {
        runtime.frame(FRAME);
    }
}

#[test]
fn a_band_goes_where_the_hand_does_in_halves_of_a_decibel() {
    let mut runtime = page(|_| {});
    // Taken a little beside its middle a point stays, and then goes as far as the hand does.
    let (x, y) = place(&runtime, 3, -0.4);
    runtime.pointer_down(x, y);
    runtime.frame(FRAME);
    assert_eq!(gain(&runtime, 3), 0.0);
    for (hand, comes_to) in [(2.0, 2.5), (2.7, 3.0), (30.0, 6.0), (-30.0, -6.0), (-1.9, -1.5)] {
        let (x, y) = place(&runtime, 3, hand);
        // How far aside it is makes no difference.
        runtime.pointer_move(x + 60.0, y);
        runtime.frame(FRAME);
        assert_eq!(gain(&runtime, 3), comes_to, "with the hand at {hand}");
    }
    runtime.pointer_up(x, y);
    runtime.frame(FRAME);
    let moved = Tone { gains: std::array::from_fn(|band| if band == 3 { 0.0 } else { gain(&runtime, band) }), ..equalizer(&runtime).tone };
    assert_eq!(moved, Tone::default(), "nothing else moved");
    // Pressed anywhere else in its column it comes there.
    wait(&mut runtime);
    press(&mut runtime, 7, 4.5);
    assert_eq!(gain(&runtime, 7), 4.5);
    // Twelve bands stand closer, and each is still under its own numbers.
    tap(&mut runtime, "equalizer-pro");
    settle(&mut runtime);
    assert_eq!(gain(&runtime, 7), 4.5);
    press(&mut runtime, 9, -3.0);
    press(&mut runtime, 0, 2.0);
    assert_eq!((gain(&runtime, 9), gain(&runtime, 0)), (-3.0, 2.0));
}

#[test]
fn a_whole_drag_is_one_change_and_can_be_taken_back() {
    let mut runtime = page(|equalizer| equalizer.tone.set(5, 4.0));
    // There is nothing to take back yet.
    tap(&mut runtime, "equalizer-undo");
    assert_eq!(gain(&runtime, 5), 4.0);
    let (x, y) = place(&runtime, 5, 4.0);
    runtime.pointer_down(x, y);
    for step in 1..=20 {
        let (x, y) = place(&runtime, 5, 4.0 - step as f32 / 4.0);
        runtime.pointer_move(x, y);
        runtime.frame(FRAME);
    }
    runtime.pointer_up(x, place(&runtime, 5, -1.0).1);
    runtime.frame(FRAME);
    assert_eq!(gain(&runtime, 5), -1.0);
    tap(&mut runtime, "equalizer-undo");
    assert_eq!(gain(&runtime, 5), 4.0);
    // The same button does it again.
    tap(&mut runtime, "equalizer-undo");
    assert_eq!(gain(&runtime, 5), -1.0);
    tap(&mut runtime, "equalizer-undo");
    // One that is given up in the middle leaves everything as it was, what there is to undo too.
    let (x, y) = place(&runtime, 5, 4.0);
    runtime.pointer_down(x, y);
    runtime.pointer_move(x, y + 30.0);
    runtime.frame(FRAME);
    assert_ne!(gain(&runtime, 5), 4.0);
    runtime.cancel_pointer();
    runtime.frame(FRAME);
    assert_eq!(gain(&runtime, 5), 4.0);
    tap(&mut runtime, "equalizer-undo");
    assert_eq!(gain(&runtime, 5), -1.0);
}

#[test]
fn a_double_click_puts_a_band_back_in_the_middle() {
    let mut runtime = page(|equalizer| equalizer.tone.set(5, 4.0));
    press(&mut runtime, 5, 4.0);
    assert_eq!(gain(&runtime, 5), 4.0);
    press(&mut runtime, 5, 4.0);
    assert_eq!(gain(&runtime, 5), 0.0);
    tap(&mut runtime, "equalizer-undo");
    assert_eq!(gain(&runtime, 5), 4.0);
    // The first of the two moves it, when it is beside the point. Both are one change.
    wait(&mut runtime);
    press(&mut runtime, 5, -3.0);
    assert_eq!(gain(&runtime, 5), -3.0);
    press(&mut runtime, 5, -3.0);
    assert_eq!(gain(&runtime, 5), 0.0);
    tap(&mut runtime, "equalizer-undo");
    assert_eq!(gain(&runtime, 5), 4.0);
    // As a right click does.
    right(&mut runtime, "band-5");
    assert_eq!(gain(&runtime, 5), 0.0);
    tap(&mut runtime, "equalizer-undo");
    assert_eq!(gain(&runtime, 5), 4.0);
}

#[test]
fn a_band_is_a_slider_to_the_keyboard() {
    let mut runtime = page(|_| {});
    runtime.update(|_, tx| tx.focus("band-8", true));
    runtime.frame(FRAME);
    for (pressed, comes_to) in [
        (Key::Up, 0.5),
        (Key::Right, 1.0),
        (Key::Down, 0.5),
        (Key::Left, 0.0),
        (Key::Left, -0.5),
        (Key::Home, -6.0),
        (Key::Down, -6.0),
        (Key::End, 6.0),
        (Key::Delete, 0.0),
    ] {
        key(&mut runtime, pressed.clone());
        assert_eq!(gain(&runtime, 8), comes_to, "{pressed:?}");
    }
    // The sheet has not taken any of it for itself.
    assert_eq!(runtime.state.preferences.open, Some(Section::Equalizer));
}

#[test]
fn every_curve_can_be_chosen_and_stays_what_it_is_in_pro() {
    let mut runtime = page(|_| {});
    for &curve in Curve::ALL {
        tap(&mut runtime, "equalizer-preset");
        pick(&mut runtime, curve.label());
        assert_eq!(equalizer(&runtime).curve(), Some(curve));
        for mode in ["equalizer-pro", "equalizer-basic"] {
            tap(&mut runtime, mode);
            assert_eq!(equalizer(&runtime).curve(), Some(curve), "after {mode}");
        }
        // It has a name, so there is nothing to save.
        assert!(runtime.find("equalizer-save").is_none());
    }
    tap(&mut runtime, "equalizer-preset");
    pick(&mut runtime, "Rock");
    tap(&mut runtime, "equalizer-reset");
    assert_eq!(equalizer(&runtime).curve(), Some(Curve::Flat));
    tap(&mut runtime, "equalizer-undo");
    assert_eq!(equalizer(&runtime).curve(), Some(Curve::Rock));
}

#[test]
fn a_sound_of_ones_own_is_kept_under_a_name_changed_and_thrown_away() {
    let mut runtime = page(|equalizer| equalizer.tone.set(5, 3.0));
    let names = |runtime: &Runtime<Tint>| equalizer(runtime).saved.iter().map(|saved| saved.name.clone()).collect::<Vec<_>>();
    tap(&mut runtime, "equalizer-save");
    assert_eq!(runtime.presented_focus_key(), Some("equalizer-name"));
    // Without a name there is nothing to keep.
    key(&mut runtime, Key::Enter);
    tap(&mut runtime, "equalizer-keep");
    assert!(names(&runtime).is_empty() && runtime.find("equalizer-naming").is_some());
    tap(&mut runtime, "equalizer-name");
    write(&mut runtime, "Late at night, and in no hurry at all");
    key(&mut runtime, Key::Enter);
    assert_eq!(names(&runtime), ["Late at night, and in no"]);
    settle(&mut runtime);
    assert!(runtime.find("equalizer-naming").is_none() && runtime.find("equalizer-save").is_none());

    // Escape gives up the name and nothing more.
    press(&mut runtime, 1, 5.0);
    tap(&mut runtime, "equalizer-save");
    key(&mut runtime, Key::Escape);
    settle(&mut runtime);
    assert!(runtime.find("equalizer-naming").is_none());
    assert_eq!((runtime.state.preferences.open, names(&runtime).len()), (Some(Section::Equalizer), 1));
    // The one it was made from is offered to be replaced: it takes no more than Enter.
    tap(&mut runtime, "equalizer-save");
    key(&mut runtime, Key::Enter);
    assert_eq!(names(&runtime), ["Late at night, and in no"]);
    assert_eq!(equalizer(&runtime).saved[0].tone.gains[1], 5.0);

    // It is the first of the menu, above the ready-made ones, and marked.
    tap(&mut runtime, "equalizer-preset");
    let offers = offered(&runtime);
    assert_eq!((offers[0].as_str(), offers[1].as_str(), offers.last().unwrap().as_str()), ("own Late at night, and in no", "Flat", "delete"));
    pick(&mut runtime, "Jazz");
    tap(&mut runtime, "equalizer-preset");
    assert!(!offered(&runtime).contains(&"delete".to_owned()), "only what is chosen can be thrown away");
    pick(&mut runtime, "own Late at night, and in no");
    assert_eq!((gain(&runtime, 5), gain(&runtime, 1)), (3.0, 5.0));
    // Thrown away, it still sounds until something else is chosen.
    tap(&mut runtime, "equalizer-preset");
    pick(&mut runtime, "delete");
    assert!(names(&runtime).is_empty());
    assert_eq!((gain(&runtime, 5), gain(&runtime, 1)), (3.0, 5.0));
    tap(&mut runtime, "equalizer-save");
    assert!(runtime.find("equalizer-keep").is_some());
    // A name half typed is gone with the sheet.
    tap(&mut runtime, "settings-close");
    runtime.update(|app, tx| app.open_settings(Some(Section::Equalizer), tx));
    settle(&mut runtime);
    assert!(runtime.find("equalizer-naming").is_none());
}

/// A name was asked for, and the sound went to the speakers before it was typed: what was kept under it was theirs.
#[test]
fn a_preset_is_what_was_set_as_its_name_was_asked_for() {
    let mut runtime = page(|equalizer| equalizer.go_to("speakers"));
    press(&mut runtime, 5, 3.0);
    runtime.update(|app, _| app.settings.equalizer.go_to("headphones"));
    settle(&mut runtime);
    press(&mut runtime, 5, -6.0);
    tap(&mut runtime, "equalizer-save");
    runtime.update(|app, _| app.settings.equalizer.go_to("speakers"));
    settle(&mut runtime);
    write(&mut runtime, "Mine");
    tap(&mut runtime, "equalizer-keep");
    assert_eq!((equalizer(&runtime).saved[0].name.as_str(), equalizer(&runtime).saved[0].tone.gains[5]), ("Mine", -6.0));
    // What the speakers have stays theirs.
    assert_eq!(gain(&runtime, 5), 3.0);
}

#[test]
fn what_was_set_for_other_headphones_is_not_taken_back_to_these() {
    let mut runtime = page(|equalizer| equalizer.go_to("speakers"));
    press(&mut runtime, 5, 3.0);
    runtime.update(|app, _| app.settings.equalizer.go_to("headphones"));
    runtime.frame(FRAME);
    tap(&mut runtime, "equalizer-undo");
    assert_eq!(gain(&runtime, 5), 3.0, "new ones begin with it, and it is all they ever had");
    runtime.update(|app, _| app.settings.equalizer.go_to("speakers"));
    runtime.frame(FRAME);
    tap(&mut runtime, "equalizer-undo");
    assert_eq!(gain(&runtime, 5), 0.0);
}

#[test]
fn an_effect_is_chosen_and_taken_off_again() {
    let mut runtime = page(|_| {});
    for &effect in Effect::ALL.iter().rev() {
        tap(&mut runtime, "equalizer-effect");
        pick(&mut runtime, effect.label());
        assert_eq!(equalizer(&runtime).effect, effect);
    }
    tap(&mut runtime, "equalizer-undo");
    assert_eq!(equalizer(&runtime).effect, Effect::Underwater);
    // Reset is for the bands. What is on top of them stays.
    press(&mut runtime, 1, 2.0);
    tap(&mut runtime, "equalizer-reset");
    assert_eq!((equalizer(&runtime).effect, equalizer(&runtime).curve()), (Effect::Underwater, Some(Curve::Flat)));
}

#[test]
fn the_level_is_worked_out_until_a_hand_takes_it() {
    let mut runtime = page(|equalizer| equalizer.tone = Curve::BassBoost.tone(false));
    assert!(runtime.find("equalizer-preamp").is_none());
    let worked_out = equalizer(&runtime).tone.level(48_000.0);
    assert!(worked_out < -5.0);
    tap(&mut runtime, "equalizer-auto");
    settle(&mut runtime);
    // It begins where it was, on the nearest half.
    let level = |runtime: &Runtime<Tint>| equalizer(runtime).tone.preamp.expect("set by hand");
    assert!((level(&runtime) - worked_out).abs() <= 0.25, "{} for {worked_out}", level(&runtime));
    let before = level(&runtime);
    let [x, y, w, h] = rect(&runtime, "equalizer-preamp");
    runtime.pointer_down(x + w * 0.5, y + h / 2.0);
    for share in [0.6, 0.8, 1.0, 1.4] {
        runtime.pointer_move(x + w * share, y + h / 2.0);
        runtime.frame(FRAME);
    }
    assert_eq!(level(&runtime), 6.0);
    runtime.pointer_up(x + w * 1.4, y + h / 2.0);
    runtime.frame(FRAME);
    tap(&mut runtime, "equalizer-undo");
    assert_eq!(level(&runtime), before, "the drag was one change");
    runtime.update(|_, tx| tx.focus("equalizer-preamp", true));
    key(&mut runtime, Key::Left);
    assert_eq!(level(&runtime), before - 0.5);
    tap(&mut runtime, "equalizer-auto");
    assert_eq!((equalizer(&runtime).tone.preamp, equalizer(&runtime).curve()), (None, Some(Curve::BassBoost)));
}

/// What was before a band moved is kept for a second press on it. The slider, taken right after,
/// begins a change of its own.
#[test]
fn the_slider_taken_after_a_band_is_another_change() {
    let mut runtime = page(|equalizer| equalizer.tone.trim(-3.0));
    let set = |runtime: &Runtime<Tint>| (gain(runtime, 5), equalizer(runtime).tone.preamp);
    press(&mut runtime, 5, 4.0);
    for (share, comes_to) in [(1.0, 6.0), (0.0, -18.0)] {
        let before = set(&runtime);
        let [x, y, w, h] = rect(&runtime, "equalizer-preamp");
        runtime.pointer_down(x + w * 0.5, y + h / 2.0);
        runtime.pointer_move(x + w * share, y + h / 2.0);
        runtime.frame(FRAME);
        runtime.pointer_up(x + w * share, y + h / 2.0);
        runtime.frame(FRAME);
        assert_eq!(set(&runtime), (4.0, Some(comes_to)));
        tap(&mut runtime, "equalizer-undo");
        assert_eq!(set(&runtime), before);
        tap(&mut runtime, "equalizer-undo");
        assert_eq!(set(&runtime), (4.0, Some(comes_to)));
    }
}

#[test]
fn the_line_as_it_comes_out_is_read_under_the_pointer() {
    let mut runtime = page(|equalizer| {
        equalizer.tone.set(7, 4.0);
        equalizer.tone.trim(-2.0);
    });
    tap(&mut runtime, "equalizer-view");
    settle(&mut runtime);
    assert!(runtime.find("equalizer-bands").is_none());
    let said = |runtime: &Runtime<Tint>| runtime.element_details("equalizer-said").unwrap().displayed_text().unwrap_or_default().to_owned();
    let [x, y, w, h] = rect(&runtime, "equalizer-gauge");
    // From 20 Hz to 20 kHz: a thousand hertz is log(50) of log(1000) along.
    runtime.pointer_move(x + w * 50f32.ln() / 1000f32.ln(), y + h * 0.8);
    runtime.frame(FRAME);
    assert_eq!(said(&runtime), "1.0 kHz \u{b7} +2 dB");
    runtime.pointer_move(x + 1.0, y + h * 0.2);
    runtime.frame(FRAME);
    assert_eq!(said(&runtime), "20 Hz \u{b7} \u{2212}2 dB");
    tap(&mut runtime, "equalizer-view");
    settle(&mut runtime);
    assert!(runtime.find("equalizer-response").is_none() && runtime.find("band-7").is_some());
}

/// The line is drawn anew in every picture through where the points are in that picture. Nothing
/// else would keep them together while the bands are on their way somewhere.
#[test]
fn the_line_and_its_points_go_together() {
    let mut runtime = page(|_| {});
    tap(&mut runtime, "equalizer-preset");
    pick(&mut runtime, "Loudness");
    let middle = |runtime: &Runtime<Tint>, key: String| {
        let [x, y, w, h] = rect(runtime, &key);
        (x + w / 2.0, y + h / 2.0)
    };
    let together = |runtime: &Runtime<Tint>| {
        for &band in equalizer(runtime).tone.bands() {
            let (point, line) = (middle(runtime, format!("band-point-{band}")), middle(runtime, format!("band-at-{band}")));
            assert!(close(point.0, line.0) && close(point.1, line.1), "band {band}: {point:?} and {line:?}");
        }
    };
    let (start, end) = (place(&runtime, 1, 0.0).1, place(&runtime, 1, 5.0).1);
    let mut between = 0;
    for _ in 0..90 {
        together(&runtime);
        let now = middle(&runtime, "band-point-1".into()).1;
        between += usize::from(now < start - 3.0 && now > end + 3.0);
        runtime.frame(FRAME);
    }
    assert!(between > 3, "it went there and didn't jump: {between} pictures on the way");
    assert!(close(middle(&runtime, "band-point-1".into()).1, end));
    // The hand is followed at once.
    let (x, y) = place(&runtime, 1, 5.0);
    runtime.pointer_down(x, y);
    runtime.pointer_move(x, place(&runtime, 1, -4.0).1);
    runtime.frame(FRAME);
    together(&runtime);
    assert!(close(middle(&runtime, "band-point-1".into()).1, place(&runtime, 1, -4.0).1));
}

/// Half a decibel is five and a half points, so most of what a hand does changes nothing. Nor does
/// reading the line.
#[test]
fn a_hand_that_changes_nothing_builds_nothing() {
    let mut runtime = counting(SIZE);
    runtime.update(|app, tx| {
        app.settings.equalizer.on = true;
        app.open_settings(Some(Section::Equalizer), tx);
    });
    settle(&mut runtime);
    let (x, y) = place(&runtime, 5, 0.0);
    runtime.pointer_down(x, y);
    runtime.frame(FRAME);
    let before = builds();
    for step in 1..=50 {
        runtime.pointer_move(x, y - step as f32 * 0.5);
        runtime.frame(FRAME);
    }
    // 25 points up are two decibels and a bit: four steps, and the hover's own at most.
    assert!(builds() - before <= 6, "{} views built", builds() - before);
    runtime.pointer_up(x, y - 25.0);
    settle(&mut runtime);
    tap(&mut runtime, "equalizer-view");
    settle(&mut runtime);
    let [x, y, w, h] = rect(&runtime, "equalizer-gauge");
    runtime.pointer_move(x + 4.0, y + h / 2.0);
    settle(&mut runtime);
    let before = builds();
    for step in 0..60 {
        runtime.pointer_move(x + 5.0 + w * 0.9 * step as f32 / 60.0, y + h / 2.0);
        runtime.frame(FRAME);
    }
    assert_eq!(builds() - before, 0);
}

/// The figures beside the bands vanished and faded in again as the song's spectrum behind them was switched off or on.
#[test]
fn the_spectrum_behind_the_bands_comes_and_goes_alone() {
    let mut runtime = page(|_| ());
    let figures = |runtime: &Runtime<Tint>| -> Vec<(String, String)> {
        let elements = runtime.elements();
        let chart = elements.iter().filter(|element| element.path.contains("/equalizer-chart/"));
        chart.filter_map(|element| Some((element.text.as_ref()?.to_string(), element.path.clone()))).collect()
    };
    for view in ["equalizer-bands", "equalizer-response"] {
        assert!(runtime.find(view).is_some());
        let before = figures(&runtime);
        assert!(before.len() > 10, "{before:?}");
        for shows in [false, true] {
            tap(&mut runtime, "equalizer-spectrum");
            assert_eq!(runtime.find("equalizer-spectrum-bars").is_some(), shows);
            assert_eq!(figures(&runtime), before, "in {view}, with the spectrum: {shows}");
        }
        tap(&mut runtime, "equalizer-view");
        settle(&mut runtime);
    }
}

#[test]
fn a_computer_without_an_equalizer_has_no_page_for_one() {
    let mut runtime = page(|_| {});
    assert!(runtime.find("settings-equalizer").is_some());
    runtime.update(|app, tx| {
        app.engine.equalizer = false;
        app.open_settings(Some(Section::About), tx);
    });
    settle(&mut runtime);
    assert!(runtime.find("settings-equalizer").is_none() && runtime.find("about-equalizer").is_none());
}

/// What the page can be: with six bands or twelve, by hand, named, and as it comes out.
type State = (&'static str, fn(&mut Tint));

const STATES: [State; 7] = [
    ("flat", |_| {}),
    ("by hand", |app| app.settings.equalizer.tone.set(1, 2.5)),
    ("twelve", |app| {
        app.settings.equalizer.tone.pro = true;
        (0..12).for_each(|band| app.settings.equalizer.tone.set(band, if band % 2 == 0 { -5.5 } else { 5.5 }));
        app.settings.equalizer.tone.trim(-17.5);
        app.settings.equalizer.effect = Effect::Telephone;
    }),
    ("waiting", |app| {
        app.engine.shaping = Shaping::Waiting;
        app.engine.output = Some("A pair of headphones with a very long name, second generation".into());
        app.settings.equalizer.effect = Effect::UnderwaterWave;
    }),
    ("its own", |app| {
        app.settings.equalizer.tone.set(5, 1.0);
        let equalizer = &mut app.settings.equalizer;
        equalizer.save("WWWWWWWWWWWWWWWWWWWWWWWW", equalizer.tone);
    }),
    ("naming", |app| app.pose_equalizer(false, Some("WWWWWWWWWWWWWWWWWWWWWWWW"))),
    ("as it comes out", |app| app.pose_equalizer(true, None)),
];

#[test]
fn it_fits_in_every_window_size_language_and_state() {
    let check = |size: (f32, f32), interface: Size| {
        for language in [Language::English, Language::Ukrainian] {
            let mut runtime = open(size, 1.0);
            for (name, state) in STATES {
                runtime.update(|app, tx| {
                    let fresh = crate::fixture::app();
                    (app.settings, app.engine) = (fresh.settings.clone(), fresh.engine.clone());
                    (app.settings.size, app.settings.language, app.settings.reduce_motion) = (interface, language, true);
                    app.settings.equalizer.on = true;
                    app.pose_equalizer(false, None);
                    state(app);
                    app.open_settings(Some(Section::Equalizer), tx);
                    tx.instant();
                });
                settle(&mut runtime);
                let at = format!("{name}, {interface:?} {language:?} at {size:?}");
                let mut over = runtime.overflow_warnings();
                over.retain(|warning| format!("{warning:?}").contains("equalizer") || format!("{warning:?}").contains("band-"));
                assert!(over.is_empty(), "{at}: {over:#?}");
                let mut issues = runtime.a11y_audit();
                issues.retain(|issue| issue.key.as_deref().is_some_and(|key| key.contains("equalizer") || key.contains("band-")));
                assert!(issues.is_empty(), "{at}: {issues:#?}");
                // Side by side, one after another and inside the card.
                let [left, _, width, _] = rect(&runtime, "equalizer-chart");
                for line in [
                    &["equalizer-output", "equalizer-basic", "equalizer-pro", "equalizer-on"][..],
                    &["equalizer-preset", "equalizer-save", "equalizer-spectrum", "equalizer-undo", "equalizer-reset"],
                    &["equalizer-name", "equalizer-keep", "equalizer-forget"],
                    &["equalizer-auto", "equalizer-preamp"],
                    &["equalizer-effect"],
                    &["equalizer-view"],
                ] {
                    let mut from = left;
                    let there = line.iter().filter_map(|key| Some((key, runtime.presented(key)?.0)));
                    // By hand and in a small window the level has a line of its own.
                    let there: Vec<_> = there.filter(|(key, _)| line.len() != 2 || **key == "equalizer-auto" || rect(&runtime, "equalizer-preamp")[1] < rect(&runtime, "equalizer-auto")[1] + rect(&runtime, "equalizer-auto")[3]).collect();
                    for (key, [x, _, w, _]) in there {
                        assert!(x >= from - 0.5 && w > 20.0, "{at}: {key} begins at {x}, and before it is something until {from}");
                        from = x + w;
                    }
                    assert!(from <= left + width + 0.5, "{at}: {line:?} ends at {from}, past {}", left + width);
                }
            }
        }
    };
    std::thread::scope(|scope| {
        for size in [MIN_SIZE, SIZE] {
            for &interface in Size::ALL {
                scope.spawn(move || check(size, interface));
            }
        }
    });
}
