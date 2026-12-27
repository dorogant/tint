//! The artists that another's listeners play too: a shelf on the page of that artist, and behind
//! "Show all" a page of them. Whoever nobody is like, as far as anyone knows, has neither.

use super::collection::again;
use super::home::{blank, card, lines, ranks, shelf as strip};
use super::{failed, title, waiting};
use crate::app::{State, Tint};
use crate::model::{Loadable, Shelf, ShelfKind};
use crate::words::t;
use rune::{El, col, el, row};

fn found<'a>(app: &'a State, artist: &str) -> Option<&'a Shelf> {
    app.library.alike.get(artist)?.ready()
}

/// The shelf on the page of the artist at `artist`. It is the last thing there, so nothing moves when it comes.
pub(super) fn shelf(app: &Tint, artist: &str, width: f32) -> Option<El> {
    found(app, artist).filter(|shelf| !shelf.cards.is_empty()).map(|shelf| strip(app, shelf, 0, width))
}

/// All of them.
pub(super) fn page(app: &Tint, artist: &str, width: f32) -> El {
    let s = app.scale();
    let kind = ShelfKind::Artists;
    if let Some(Loadable::Failed(message)) = app.library.alike.get(artist) {
        return failed(app, t("Couldn't load this page"), message, again(app));
    }
    let whose = title(app, artist).unwrap_or_default();
    let heading = s.label(t("Fans also like"), 32.0, 800.0, 0.94).role("heading").h(s.px(38.0));
    let heading = col().key("alike-heading").gap(s.px(6.0)).child(heading).child(s.line(whose, 13.0, 400.0, 0.62, width).h(s.px(17.0)));
    let page = col().key("alike-page").gap(s.section_gap).child(heading);
    let Some(shelf) = found(app, artist) else {
        let (columns, pitch, line) = ranks(s, kind, width);
        let line = |_| (0..columns).fold(row().h(line), |line, _| line.child(el().w(pitch).child(blank(s, kind))));
        return page.child(waiting((0..2).map(line).fold(col(), |lines, line| lines.child(line))));
    };
    let (whose, pictured) = (artist.to_owned(), artist.to_owned());
    let art = move |app: &Tint, index: usize| found(app, &pictured)?.cards.get(index)?.art.clone();
    page.child(lines(app, "alike", "alike", kind, width, shelf.cards.len(), art, move |app: &Tint, index| {
        let shown = found(app, &whose).and_then(|shelf| shelf.cards.get(index));
        shown.map_or_else(el, |shown| card(app, shown, kind, format!("alike-{index}"), format!("alike-play-{index}")))
    }))
}
