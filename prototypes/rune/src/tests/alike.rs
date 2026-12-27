//! Others that an artist's listeners play: the shelf at the end of the artist's page, the page of all
//! of them, and the way through both.

use super::library::{flight, near};
use super::*;
use tint_ui::navigation::Route;

const ARTIST: &str = "spotify:artist:0";

fn artist() -> Runtime<Tint> {
    let mut runtime = open(SIZE, 1.0);
    runtime.state.nav.select(Route::Artist("0".into()));
    run(&mut runtime, 1.0);
    runtime
}

fn to_shelf(runtime: &mut Runtime<Tint>) {
    runtime.update(|_, tx| tx.scroll_center("shelf-0"));
    settle(runtime);
}

#[test]
fn a_portrait_on_the_shelf_flies_to_that_artists_page() {
    let mut runtime = artist();
    to_shelf(&mut runtime);
    let from = rect(&runtime, "shelf-0-card-1-cover");
    let way = flight(&mut runtime, "shelf-0-card-1", "library-cover");
    assert_eq!(runtime.state.nav.current(), &Route::Artist("2".into()));
    assert!(near(way[0], from, 24.0), "it left {:?} and not {from:?}", way[0]);
}

#[test]
fn all_of_them_are_a_page_that_leads_on_and_back() {
    let mut runtime = artist();
    to_shelf(&mut runtime);
    turn(&mut runtime, "shelf-0-all");
    assert_eq!(runtime.state.nav.current(), &Route::Alike("0".into()));
    run(&mut runtime, 1.0);
    let count = runtime.state.library.alike[ARTIST].ready().unwrap().cards.len();
    assert!((0..count).all(|index| runtime.find(&format!("alike-{index}")).is_some()), "all {count}");
    turn(&mut runtime, "alike-0");
    assert_eq!(runtime.state.nav.current(), &Route::Artist("1".into()));
    runtime.state.nav.back();
    runtime.state.nav.back();
    assert_eq!(runtime.state.nav.current(), &Route::Artist("0".into()));
}

/// Nobody may be known, or nobody may answer: neither is worth a word on a page that has everything else.
#[test]
fn an_artist_whom_nobody_is_like_has_no_shelf_of_them() {
    let mut runtime = artist();
    assert!(runtime.find("shelf-0").is_some());
    let nobody = tint_ui::model::Shelf { cards: Vec::new(), ..crate::fixture::alike(0) };
    for others in [Loadable::Ready(nobody), Loadable::Loading, Loadable::Failed("Similar artists couldn't be loaded. Try again later.".into())] {
        runtime.update(|app, _| _ = app.library.alike.insert(ARTIST.into(), others));
        run(&mut runtime, 0.5);
        assert!(runtime.find("shelf-0").is_none() && runtime.find("collection-releases").is_some());
    }
}
