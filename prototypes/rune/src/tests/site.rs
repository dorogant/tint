//! The window around YouTube Music's site, as the site draws itself and in Tint's look. The site is an
//! empty slot here: what is in it is tried in `rune/host/tests/youtube.rs`.

use super::*;
use crate::SCENES;
use rune::NativeView;
use tint_ui::preferences::Section;
use tint_ui::settings::Language;
use tint_ui::youtube::{Action, Place, Stage, YouTube};

const SITE: &str = "youtube-site";

pub(super) fn at_the_site(size: (f32, f32), original: bool) -> Runtime<Tint> {
    let mut runtime = open(size, 1.0);
    let slot = NativeView::new();
    slot.set_occupied(true);
    runtime.update(|app, _| {
        (app.settings.youtube_original, app.settings.youtube_look_asked) = (original, true);
        app.youtube = YouTube { stage: Stage::Ready, slot: Some(slot), host: Some("music.youtube.com".into()), ..YouTube::default() };
        // A song of Spotify's keeps Tint's bar under the site in either look.
        app.player.clear();
    });
    settle(&mut runtime);
    turn(&mut runtime, "service-youtube");
    settle(&mut runtime);
    log(&mut runtime);
    runtime
}

/// What the host has to say of the site.
fn changed(runtime: &mut Runtime<Tint>, change: impl FnOnce(&mut YouTube)) {
    runtime.update(|app, _| change(&mut app.youtube));
    settle(runtime);
}

fn there(runtime: &Runtime<Tint>, key: &str) -> bool {
    runtime.find(key).is_some()
}

#[test]
fn feedback_on_the_way_in_follows_the_press_without_opening_the_site() {
    let mut runtime = open(SIZE, 1.0);
    turn(&mut runtime, "service-youtube");
    log(&mut runtime);
    for reduced in [false, true] {
        runtime.update(|app, _| app.settings.reduce_motion = reduced);
        settle(&mut runtime);
        for key in ["youtube-signin", "youtube-open"] {
            let [left, top, width, height] = rect(&runtime, key);
            runtime.pointer_down(left + width / 2.0, top + height / 2.0);
            run(&mut runtime, 0.2);
            assert!(close(rect(&runtime, key)[2], if reduced { width } else { width * 0.97 }));
            runtime.pointer_move(1.0, 1.0);
            runtime.pointer_up(1.0, 1.0);
            run(&mut runtime, 0.2);
            assert!(close(rect(&runtime, key)[2], width));
        }
    }
    assert!(log(&mut runtime).is_empty());
}

/// By the sidebar, as somebody comes who chose Spotify first: to Google's page and back, on without an
/// account, and to Tint's look. Each of them is one press, and what comes after it is asked for by itself.
#[test]
fn the_way_in_is_one_press_after_another() {
    let mut runtime = open(SIZE, 1.0);
    runtime.update(|app, _| app.player.clear());
    settle(&mut runtime);
    turn(&mut runtime, "service-youtube");
    log(&mut runtime);
    turn(&mut runtime, "youtube-signin");
    assert!(there(&runtime, "youtube-title") && there(&runtime, "youtube-host") && !there(&runtime, "sidebar"));
    turn(&mut runtime, "youtube-signin-back");
    assert!(there(&runtime, "youtube-card") && there(&runtime, "sidebar") && !there(&runtime, "youtube-title"));
    turn(&mut runtime, "youtube-open");
    assert!(there(&runtime, "youtube-title") && there(&runtime, "youtube-keep"));
    turn(&mut runtime, "youtube-redraw");
    assert!(there(&runtime, "youtube-explore") && !there(&runtime, "youtube-title"));
    assert_eq!(log(&mut runtime), [Action::SignIn, Action::Leave, Action::Open].map(Intent::YouTube));
    // Nothing is asked again, on this run or after a sign-in later on.
    runtime.update(|app, _| (app.youtube.came_in, app.youtube.signed_in) = (true, Some(true)));
    settle(&mut runtime);
    assert!(there(&runtime, "youtube-explore") && !there(&runtime, "youtube-title"));
}

/// Every moment of the way in, in the smallest window, the usual one and a large one.
#[test]
fn whatever_is_asked_for_on_the_way_in_fits_and_has_a_name() {
    let scenes: Vec<_> = SCENES.iter().filter(|(name, _)| name.starts_with("youtube-")).collect();
    assert!(scenes.len() >= 14);
    for size in [MIN_SIZE, SIZE, (1800.0, 1100.0)] {
        for interface in Size::ALL {
            for language in [Language::English, Language::Ukrainian] {
                let mut runtime = open(size, 1.0);
                for (name, scene) in &scenes {
                    runtime.update(|app, tx| {
                        app.settings = Default::default();
                        (app.settings.size, app.settings.language, app.settings.reduce_motion) = (*interface, language, true);
                        scene(app);
                        tx.instant();
                    });
                    runtime.frame(FRAME);
                    runtime.frame(FRAME);
                    let case = format!("{name}, {interface:?} {language:?} at {size:?}");
                    let mut over = runtime.overflow_warnings();
                    over.retain(|warning| format!("{warning:?}").contains("youtube"));
                    assert!(over.is_empty(), "{case}: {over:#?}");
                    let mut issues = runtime.a11y_audit();
                    issues.retain(|issue| issue.key.as_deref().is_some_and(|key| key.starts_with("youtube-")));
                    assert!(issues.is_empty(), "{case}: {issues:#?}");
                    if !there(&runtime, "youtube-title") {
                        continue;
                    }
                    // What to do on one line and what there is to know under it, whole, and clear of what stands beside them.
                    let ([left, top, width, height], strip) = (rect(&runtime, "youtube-title"), rect(&runtime, "youtube-step"));
                    let about = runtime.presented("youtube-about").map_or([left, top + height, width, 0.0], |(about, _)| about);
                    assert!(top >= strip[1] + 2.0 && about[1] >= top + height && about[1] + about[3] <= strip[1] + strip[3] - 2.0, "{case}: {top} {height} {about:?} in {strip:?}");
                    assert!(height < runtime.state.scale().px(24.0) && left + width < strip[0] + strip[2], "{case}: {width} by {height}");
                }
            }
        }
    }
}

#[test]
fn as_the_site_draws_it_it_has_the_window_and_its_own_bar() {
    let runtime = at_the_site(SIZE, true);
    assert!(there(&runtime, "youtube-host") && !there(&runtime, "sidebar") && !there(&runtime, "bar"));
}

#[test]
fn in_tints_look_it_stands_between_tints_sidebar_and_bar() {
    for size in [SIZE, MIN_SIZE] {
        let runtime = at_the_site(size, false);
        let ([left, top, width, height], side) = (rect(&runtime, SITE), rect(&runtime, "sidebar"));
        assert!(!there(&runtime, "youtube-host") && there(&runtime, "youtube-explore") && !there(&runtime, "songs-link"));
        assert!(left >= side[0] + side[2] && left + width <= size.0, "beside the sidebar at {size:?}");
        // Lying over the web view the bar would have a hole cut in it.
        assert!(top + height <= rect(&runtime, "bar")[1], "clear of the bar at {size:?}");
    }
}

#[test]
fn the_sidebar_leads_to_the_sites_places_and_lights_the_one_that_shows() {
    let mut runtime = at_the_site(SIZE, false);
    let lit = |runtime: &Runtime<Tint>, key: &str| {
        let (plate, row) = (rect(runtime, "library-selection"), rect(runtime, key));
        assert!((plate[1] - row[1]).abs() < 1.0, "{key}: {plate:?} {row:?}");
    };
    assert!(!there(&runtime, "library-selection"));
    for (key, place) in [("youtube-home", Place::Home), ("youtube-explore", Place::Explore), ("youtube-library", Place::Library)] {
        tap(&mut runtime, key);
        assert_eq!(log(&mut runtime), [Intent::YouTube(Action::Go(place))]);
        settle(&mut runtime);
        lit(&runtime, key);
    }
    // Not the one that was pressed last: the site goes from place to place by itself too.
    changed(&mut runtime, |site| site.place = Some(Place::Explore));
    lit(&runtime, "youtube-explore");
}

/// A Mac's web view shows nothing of the site before Tint's look is on it, a second after the page has come.
#[test]
fn the_site_is_on_its_way_until_there_is_something_to_see_of_it() {
    let mut runtime = at_the_site(SIZE, false);
    changed(&mut runtime, |site| (site.stage, site.host) = (Stage::Loading, None));
    assert!(there(&runtime, "youtube-coming"));
    changed(&mut runtime, |site| (site.stage, site.host, site.bare) = (Stage::Ready, Some("music.youtube.com".into()), true));
    assert!(there(&runtime, "youtube-coming"));
    changed(&mut runtime, |site| site.bare = false);
    assert!(!there(&runtime, "youtube-coming"));
    // The listener has taken Tint's look off while it was on its way.
    changed(&mut runtime, |site| site.bare = true);
    runtime.update(|app, _| app.settings.youtube_original = true);
    settle(&mut runtime);
    assert!(!there(&runtime, "youtube-coming"));
}

/// One page whoever's it shows and whatever it wears. A page that waits for its turn is out of the picture until then,
/// and the web view in it out of the window: Windows had given the keyboard to Tint's own by the time it was back, and
/// what was typed at Google's page went nowhere.
#[test]
fn the_site_stays_in_sight_and_keeps_the_keyboard_as_its_page_changes() {
    let mut runtime = at_the_site(SIZE, false);
    runtime.update(|app, _| (app.player.service, app.player.track) = (Service::YouTubeMusic, Some(crate::fixture::track(0))));
    settle(&mut runtime);
    type Change = fn(&mut State);
    // The song goes with its page, and is seen to go: without one the other page lands at once.
    let to_google: Change = |state| {
        state.youtube.host = Some("accounts.google.com".into());
        state.player.clear();
    };
    let and_back: Change = |state| {
        state.youtube.host = Some("music.youtube.com".into());
        state.player.track = Some(crate::fixture::track(1));
    };
    let (its_own, in_tints): (Change, Change) = (|state| tint_ui::youtube::redraw(state, false), |state| tint_ui::youtube::redraw(state, true));
    let changes = [("Google's page", false, to_google), ("the site again", false, and_back), ("its own look", true, its_own), ("Tint's look", true, in_tints)];
    let mut without = Vec::new();
    for (what, pressed, change) in changes {
        runtime.update(|_, tx| tx.focus(SITE, false));
        if pressed {
            runtime.update(|app, tx| {
                change(app);
                tx.animated();
            });
        } else {
            runtime.state.backend::<Fixture>().expect("the fixture").arrives = Some(Box::new(change));
        }
        for picture in 1..=30 {
            runtime.frame(FRAME);
            let mut at = None;
            runtime.update(|_, tx| at = tx.focused().map(str::to_owned));
            if runtime.core().native_views().len() != 1 || at.as_deref() != Some(SITE) {
                without.push((what, picture));
            }
        }
    }
    assert!(without.is_empty(), "the site was out of the window, or the keyboard out of the site: {without:?}");
}

#[test]
fn back_walks_the_sites_pages_while_it_has_any() {
    let mut runtime = at_the_site(SIZE, false);
    changed(&mut runtime, |site| site.can_go_back = true);
    tap(&mut runtime, "back");
    assert_eq!(log(&mut runtime), [Intent::YouTube(Action::Back)]);
}

#[test]
fn a_sign_in_a_changed_site_and_an_advertisement_have_what_is_theirs() {
    let mut runtime = at_the_site(SIZE, false);
    changed(&mut runtime, |site| site.advert = true);
    assert!(there(&runtime, "youtube-explore") && !there(&runtime, "bar"), "the site's bar has the advertisement's links");
    changed(&mut runtime, |site| (site.advert, site.host) = (false, Some("accounts.google.com".into())));
    assert!(there(&runtime, "youtube-host") && !there(&runtime, "youtube-explore"), "whose page asks for a password is to be seen");
    changed(&mut runtime, |site| (site.strange, site.host) = (true, Some("music.youtube.com".into())));
    assert!(there(&runtime, "youtube-host") && !there(&runtime, "bar"));
}

/// It is under the edge of the sheet, where e2e can't scroll to it.
#[test]
fn the_sites_own_look_is_switched_off_and_on_in_settings() {
    let mut runtime = at_the_site(SIZE, true);
    runtime.update(|app, tx| app.open_settings(Some(Section::Appearance), tx));
    settle(&mut runtime);
    for original in [false, true] {
        runtime.update(|_, tx| tx.scroll_into_view("youtube-original"));
        settle(&mut runtime);
        tap(&mut runtime, "youtube-original");
        settle(&mut runtime);
        assert_eq!(runtime.state.settings.youtube_original, original);
        assert_eq!(tint_ui::youtube::dressed(&runtime.state), !original);
    }
}
