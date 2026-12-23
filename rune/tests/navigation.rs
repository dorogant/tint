//! Back, the pages of the two services, and what lies over them.

use tint_ui::navigation::{Arrival, Navigator, Route, Service, Surface};

#[test]
fn back_unwinds_surfaces_then_links_then_sidebar_picks() {
    let mut nav = Navigator::default();
    nav.select(Route::Home);
    assert!(!nav.can_go_back());
    nav.push(Route::Artist("one".into()));
    nav.push(Route::Artist("one".into()));
    nav.select(Route::Albums);
    nav.select(Route::Albums);
    nav.show(Surface::NowPlaying);
    nav.set_controls_hidden(true);
    nav.show(Surface::NowPlaying);
    assert!(nav.controls_hidden());
    nav.show(Surface::Lyrics);
    assert!(!nav.controls_hidden());
    nav.back();
    assert_eq!(nav.surface(), Surface::NowPlaying);
    nav.back();
    assert_eq!(nav.surface(), Surface::Library);
    assert_eq!(nav.current(), &Route::Albums);
    nav.set_controls_hidden(true);
    assert!(!nav.controls_hidden());
    nav.back();
    assert_eq!(nav.current(), &Route::Artist("one".into()));
    assert_eq!(nav.section(), &Route::Home);
    assert_eq!(nav.arrival(), Arrival::Instant);
    nav.back();
    assert!(!nav.can_go_back());
}

#[test]
fn reentering_a_surface_drops_the_detour() {
    let mut nav = Navigator::default();
    nav.show(Surface::Lyrics);
    nav.show(Surface::NowPlaying);
    nav.show(Surface::Lyrics);
    nav.back();
    assert!(!nav.can_go_back());
}

#[test]
fn explicit_search_refocuses_but_back_does_not() {
    let mut nav = Navigator::default();
    nav.select(Route::Songs);
    nav.show(Surface::Lyrics);
    nav.select(Route::Search);
    nav.select(Route::Search);
    assert_eq!(nav.search_focus_request(), 2);
    assert_eq!(nav.surface(), Surface::Library);
    nav.push(Route::Artist("two".into()));
    assert_eq!(nav.section(), &Route::Search);
    nav.show_search();
    nav.push(Route::Album("three".into()));
    nav.back();
    assert_eq!(nav.current(), &Route::Search);
    assert_eq!(nav.search_focus_request(), 2);
    nav.close_search();
    assert_eq!(nav.current(), &Route::Songs);
    assert_eq!(nav.arrival(), Arrival::Instant);
}

#[test]
fn switching_services_preserves_both_histories_and_rejects_bad_links() {
    let mut nav = Navigator::default();
    nav.select(Route::Stats);
    assert!(nav.open("spotify:album:one"));
    assert!(nav.open("ytmusic:playlist:two"));
    assert!(nav.web_library());
    for bad in ["other:album:id", "spotify:track:x", "spotify:artist:", "spotify:artist:x:y"] {
        assert!(!nav.open(bad));
        assert!(nav.web_library());
    }
    nav.show_service(Service::Spotify);
    assert_eq!(nav.current(), &Route::Album("one".into()));
    assert_eq!(nav.arrival(), Arrival::Instant);
    nav.back();
    assert_eq!(nav.current(), &Route::Stats);
    nav.back();
    assert!(!nav.can_go_back());
    nav.show_service(Service::YouTubeMusic);
    assert_eq!(nav.current(), &Route::Playlist("two".into()));
    nav.back();
    assert!(!nav.can_go_back());
}

#[test]
fn deep_histories_are_bounded_and_keep_their_section() {
    let mut nav = Navigator::default();
    for index in 0..80 {
        nav.select(Route::Playlist(index.to_string()));
    }
    for index in 0..100 {
        nav.push(Route::Album(index.to_string()));
    }
    for _ in 0..63 {
        assert_eq!(nav.section(), &Route::Playlist("79".into()));
        nav.back();
    }
    assert_eq!(nav.current(), &Route::Playlist("79".into()));
    for _ in 0..32 {
        nav.back();
    }
    assert_eq!(nav.current(), &Route::Playlist("47".into()));
    assert!(!nav.can_go_back());
}
