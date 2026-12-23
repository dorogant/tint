//! The window around YouTube Music's site, as the site draws itself and in Tint's look. The site is an
//! empty slot here: what is in it is tried in `rune/host/tests/youtube.rs`.

use super::*;
use rune::NativeView;
use tint_ui::preferences::Section;
use tint_ui::youtube::{Action, Place, Stage, YouTube};

const SITE: &str = "youtube-site";

fn at_the_site(size: (f32, f32), original: bool) -> Runtime<Tint> {
    let mut runtime = open(size, 1.0);
    let slot = NativeView::new();
    slot.set_occupied(true);
    runtime.update(|app, _| {
        app.settings.youtube_original = original;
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
    for (key, place) in [("youtube-home", Place::Home), ("youtube-explore", Place::Explore), ("youtube-library", Place::Library)] {
        tap(&mut runtime, key);
        assert_eq!(log(&mut runtime), [Intent::YouTube(Action::Go(place))]);
    }
    assert!(!there(&runtime, "library-selection"));
    changed(&mut runtime, |site| site.place = Some(Place::Explore));
    let (plate, row) = (rect(&runtime, "library-selection"), rect(&runtime, "youtube-explore"));
    assert!((plate[1] - row[1]).abs() < 1.0, "{plate:?} {row:?}");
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
