//! A newer Tint, pressed through over the made-up session: its line in the sidebar, what
//! Settings says of it, and the moment Tint ends to come back as it.

use super::{FRAME, arrives, builds, counting, log, open, rect, settle, tap};
use crate::SCENES;
use crate::fixture;
use rune::{ForegroundRequest, Runtime, Shell};
use tint_ui::app::{Intent, MIN_SIZE, SIZE, Tint};
use tint_ui::preferences::Section;
use tint_ui::settings::{Language, Size};
use tint_ui::updates::{Action, Activity, Updates};

/// Everything there may be to press, or to read, in the group in Settings.
const PARTS: [&str; 9] = [
    "updates-check",
    "updates-page",
    "updates-notes",
    "updates-install",
    "updates-cancel",
    "updates-progress",
    "updates-working",
    "updates-problem",
    "updates-automatic",
];

/// The ones of those there are.
fn parts(runtime: &Runtime<Tint>) -> Vec<&'static str> {
    PARTS.into_iter().filter(|key| runtime.find(key).is_some()).collect()
}

/// Settings at About, in a copy that knows of 0.5.0, but for `change`.
fn about(size: (f32, f32), change: fn(&mut Updates)) -> Runtime<Tint> {
    let mut runtime = open(size, 1.0);
    runtime.update(|app, tx| {
        fixture::release(&mut app.updates);
        change(&mut app.updates);
        app.open_settings(Some(Section::About), tx);
    });
    for _ in 0..90 {
        runtime.frame(FRAME);
    }
    log(&mut runtime);
    runtime
}

fn says(runtime: &mut Runtime<Tint>, words: &str) -> bool {
    let tree = runtime.accessibility_tree();
    tree.nodes.iter().any(|(_, node)| [node.label(), node.value()].into_iter().flatten().any(|said| said.contains(words)))
}

/// As it is in every build that wasn't told where its releases are.
#[test]
fn a_copy_that_knows_of_no_releases_says_nothing_of_them() {
    let mut runtime = about(SIZE, |updates| updates.on = false);
    assert!(runtime.find("updates-automatic").is_none() && runtime.find("update").is_none());
    assert_eq!(parts(&runtime), [""; 0]);
    assert!(!says(&mut runtime, "0.5.0"));
}

/// It vanished and faded in again when a group came to stand over it.
#[test]
fn what_stands_under_the_updates_is_the_same_with_them_and_without() {
    let mut runtime = about(SIZE, |updates| updates.on = false);
    let place = |runtime: &Runtime<Tint>| {
        let elements = runtime.elements();
        elements.iter().find(|element| element.text.as_deref().is_some_and(|text| text.starts_with("Offline downloads"))).expect("the last of the page").path.clone()
    };
    let before = place(&runtime);
    runtime.update(|app, _| app.updates.on = true);
    runtime.frame(FRAME);
    assert_eq!(place(&runtime), before);
}

#[test]
fn the_line_in_the_sidebar_makes_its_own_room_and_leads_to_settings() {
    for size in [MIN_SIZE, SIZE] {
        for interface in Size::ALL {
            let mut runtime = open(size, 1.0);
            runtime.update(|app, _| app.settings.size = *interface);
            settle(&mut runtime);
            let services = rect(&runtime, "service-spotify");
            arrives(&mut runtime, |state| fixture::release(&mut state.updates));
            settle(&mut runtime);
            let ([_, list, _, tall], [left, top, width, height]) = (rect(&runtime, "sidebar"), rect(&runtime, "update"));
            assert!(list + tall <= top && top + height <= services[1], "{interface:?} at {size:?}");
            assert!(left >= 0.0 && width > 0.0);
            assert_eq!(rect(&runtime, "service-spotify"), services, "it pushed the services away");
            log(&mut runtime);
            tap(&mut runtime, "update");
            assert_eq!(runtime.state.preferences.open, Some(Section::About));
            assert_eq!(log(&mut runtime), [], "it only shows where to press");
        }
    }
}

#[test]
fn every_press_asks_for_what_it_says_and_nothing_can_be_pressed_twice() {
    let mut runtime = about(SIZE, |updates| updates.offer = None);
    assert_eq!(parts(&runtime), ["updates-check", "updates-automatic"]);
    assert!(says(&mut runtime, "Tint is up to date"));
    tap(&mut runtime, "updates-check");
    assert_eq!(log(&mut runtime), [Intent::Updates(Action::Check)]);
    assert_eq!(parts(&runtime), ["updates-working", "updates-automatic"]);

    arrives(&mut runtime, |state| {
        state.updates.activity = Activity::Idle;
        fixture::release(&mut state.updates);
    });
    settle(&mut runtime);
    assert!(says(&mut runtime, "Tint 0.5.0 is available"));
    assert_eq!(parts(&runtime), ["updates-notes", "updates-install", "updates-automatic"]);
    tap(&mut runtime, "updates-notes");
    tap(&mut runtime, "updates-automatic");
    tap(&mut runtime, "updates-install");
    assert_eq!(log(&mut runtime), [Action::Page, Action::Automatic(false), Action::Install].map(Intent::Updates));
    assert_eq!(parts(&runtime), ["updates-cancel", "updates-progress", "updates-automatic"]);

    // A download can be called off, and asked for again. Once it is here it can't.
    tap(&mut runtime, "updates-cancel");
    assert_eq!(log(&mut runtime), [Intent::Updates(Action::Cancel)]);
    settle(&mut runtime);
    assert_eq!(parts(&runtime), ["updates-notes", "updates-install", "updates-automatic"]);
    tap(&mut runtime, "updates-install");
    assert_eq!(log(&mut runtime), [Intent::Updates(Action::Install)]);
    arrives(&mut runtime, |state| state.updates.activity = Activity::Installing);
    assert_eq!(parts(&runtime), ["updates-working", "updates-automatic"]);

    // What went wrong is said beside another try.
    arrives(&mut runtime, |state| {
        state.updates.activity = Activity::Idle;
        state.updates.problem = Some("The download is damaged, so it wasn't installed. Try again.".into());
    });
    settle(&mut runtime);
    assert_eq!(parts(&runtime), ["updates-notes", "updates-install", "updates-problem", "updates-automatic"]);
    assert!(says(&mut runtime, "The download is damaged"));
}

/// Six megabytes in sixty pieces: the bar grows and the words beside it count, for no view build.
#[test]
fn a_download_moves_its_bar_without_building_the_view() {
    let mut runtime = counting(SIZE);
    runtime.update(|app, tx| {
        fixture::release(&mut app.updates);
        app.updates.activity = Activity::Downloading;
        app.open_settings(Some(Section::About), tx);
    });
    settle(&mut runtime);
    let [_, _, whole, _] = rect(&runtime, "updates-progress");
    assert!(whole > 100.0 && rect(&runtime, "updates-here")[2] < 0.5, "nothing is here yet");
    let before = builds();
    let mut last = 0.0;
    for piece in 1..=60 {
        runtime.state.updates.progress.set(piece * 100_000, Some(6_000_000));
        for _ in 0..6 {
            runtime.frame(FRAME);
        }
        let here = rect(&runtime, "updates-here")[2];
        assert!(here > last, "piece {piece}: the bar went from {last} to {here}");
        last = here;
        if piece == 30 {
            assert!(says(&mut runtime, "3.0 of 6.0 MB"));
        }
    }
    settle(&mut runtime);
    assert!((rect(&runtime, "updates-here")[2] - whole).abs() < 0.5, "all of it is here and the bar isn't full");
    assert_eq!(builds(), before, "a piece of the download built the view");

    // Another begins at the start again, and not by running back.
    runtime.state.updates.progress.clear();
    runtime.frame(FRAME);
    assert!(rect(&runtime, "updates-here")[2] < 0.5);
}

/// What it says is in the window's language, also when that changes in the middle of a stall.
#[test]
fn a_download_speaks_the_window_s_language() {
    let mut runtime = about(SIZE, |updates| {
        updates.activity = Activity::Downloading;
        updates.progress.set(3_900_000, Some(6_059_807));
    });
    assert!(says(&mut runtime, "3.9 of 6.1 MB") && says(&mut runtime, "Downloading the update…"));
    runtime.update(|app, _| app.settings.language = Language::Ukrainian);
    runtime.frame(FRAME);
    assert!(says(&mut runtime, "3,9 із 6,1 МБ") && says(&mut runtime, "Завантаження оновлення…"));
    assert!(!says(&mut runtime, "MB"));
}

/// On Windows, and with a release that has nothing to install in it.
#[test]
fn what_cant_be_installed_from_here_is_downloaded_from_its_page() {
    let mut runtime = about(SIZE, |updates| {
        updates.installs = false;
        updates.offer.as_mut().expect("the made-up release").installs = false;
    });
    assert_eq!(parts(&runtime), ["updates-page", "updates-automatic"]);
    tap(&mut runtime, "updates-page");
    assert_eq!(log(&mut runtime), [Intent::Updates(Action::Page)]);
}

#[test]
fn tint_ends_and_comes_back_once_the_new_copy_is_in_place() {
    let mut runtime = about(SIZE, |_| {});
    for activity in [Activity::Checking, Activity::Downloading, Activity::Installing] {
        arrives(&mut runtime, move |state| state.updates.activity = activity);
        assert_eq!(runtime.shell_request, None, "{activity:?}");
        assert_eq!(runtime.take_foreground_requests(), [], "{activity:?}");
    }
    arrives(&mut runtime, |state| state.updates.activity = Activity::Reopening);
    assert_eq!(runtime.shell_request.take(), Some(Shell::Relaunch));
    // Or Windows would open it behind the window that lies under this one.
    assert_eq!(runtime.take_foreground_requests(), [ForegroundRequest::AllowProcess(None)]);
    // Once: whatever is still drawn on the way out asks for nothing more.
    arrives(&mut runtime, |_| {});
    assert_eq!(runtime.shell_request, None);
    assert_eq!(runtime.take_foreground_requests(), []);
}

#[test]
fn every_state_fits_and_is_named_in_both_languages() {
    let scenes: Vec<_> = SCENES.iter().filter(|(name, _)| name.starts_with("update")).collect();
    assert!(scenes.len() >= 9);
    for size in [MIN_SIZE, SIZE] {
        for interface in Size::ALL {
            for language in [Language::English, Language::Ukrainian] {
                let mut runtime = open(size, 1.0);
                for (name, scene) in &scenes {
                    runtime.update(|app, tx| {
                        (app.updates, app.settings) = Default::default();
                        (app.settings.size, app.settings.language, app.settings.reduce_motion) = (*interface, language, true);
                        scene(app);
                        tx.instant();
                    });
                    runtime.frame(FRAME);
                    runtime.frame(FRAME);
                    let mut over = runtime.overflow_warnings();
                    over.retain(|warning| format!("{warning:?}").contains("update"));
                    assert!(over.is_empty(), "{name}, {interface:?} {language:?} at {size:?}: {over:#?}");
                    let mut issues = runtime.a11y_audit();
                    issues.retain(|issue| issue.key.as_deref().is_some_and(|key| key.contains("update")));
                    assert!(issues.is_empty(), "{name}: {issues:#?}");
                }
            }
        }
    }
}
