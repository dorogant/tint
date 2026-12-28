//! "Add to playlist": where one song is kept, and ticks that change it
//! (`AddToPlaylistSheet` on the Mac). The ticks are only gathered here. Done
//! sends them; Cancel, Escape or a press outside drops them.

use super::order::plain;
use super::{Action, name, picture};
use crate::app::{Intent, State, Tint};
use crate::components::waits;
use crate::form;
use crate::icons::{CHECK, PLUS};
use crate::model::{Library, Place, Places, Track};
use crate::theme::{BLACK, SECONDARY, Scale, TERTIARY, WHITE, accent, hover, snappy};
use crate::words::{self, t};
use rune::{Align, Curve, Easing, El, ScrollSpec, Side, TextEdit, Transition, Tx, col, el, icon, row, spacer};
use std::collections::HashMap;

pub(crate) struct Sheet {
    song: Track,
    /// Where what it hangs from stood when it opened. That can go while it is
    /// open, as a row of the queue does when its song comes on, and Rune draws
    /// nothing beside an element that is gone.
    at: Option<[f32; 4]>,
    /// The places that were ticked or unticked since it opened, by address.
    changed: HashMap<String, bool>,
    /// A playlist was made in it, which leaving doesn't take back.
    made: bool,
}

impl Sheet {
    fn is_ticked(&self, place: &Place) -> bool {
        self.changed.get(&place.uri).copied().unwrap_or(place.holds == Some(true))
    }

    /// Ticked back to what it was, a place is no change any more.
    fn toggle(&mut self, place: &Place) {
        let ticked = !self.is_ticked(place);
        if place.holds == Some(ticked) {
            self.changed.remove(&place.uri);
        } else {
            self.changed.insert(place.uri.clone(), ticked);
        }
    }
}

/// Opens the sheet for `song`, hanging from the element keyed `anchor`.
pub(crate) fn open(app: &mut Tint, tx: &mut Tx, song: Track, anchor: &str) {
    let uri = song.uri.clone();
    // What was listed for the last song is not true of this one.
    app.library.places = Places { song: uri.clone(), ..Places::default() };
    app.browse.sheet = Some(Sheet { song, at: None, changed: HashMap::new(), made: false });
    app.browse.sheet_find = TextEdit::default();
    // Read before the window is next built, so it is never seen elsewhere.
    tx.read_layout(anchor, |app: &mut Tint, at, _| {
        if let Some(sheet) = &mut app.browse.sheet {
            sheet.at = at;
        }
    });
    app.send(tx, Intent::Library(Action::Locate { song: uri }));
    tx.focus("save-find", false);
}

fn close(app: &mut Tint) {
    app.browse.sheet = None;
    // The host stops reading playlists for a sheet nobody is looking at.
    app.library.places = Places::default();
}

fn done(app: &mut Tint, tx: &mut Tx) {
    let Some(sheet) = app.browse.sheet.take_if(|sheet| !sheet.changed.is_empty()) else { return };
    // In the order they are listed, so what is sent doesn't depend on a hash.
    let places = std::mem::take(&mut app.library.places).list;
    let places = places.into_iter().filter_map(|place| sheet.changed.get(&place.uri).map(|ticked| (place.uri, *ticked))).collect();
    app.send(tx, Intent::Library(Action::Keep { song: sheet.song.uri, places }));
}

/// The open sheet, over a window of this size.
pub(crate) fn sheet(app: &Tint, width: f32, height: f32) -> Option<El> {
    let s = app.scale();
    let sheet = app.browse.sheet.as_ref()?;
    let places = &app.library.places;
    let wanted = plain(&app.browse.sheet_find.text);
    let shown = |place: &&Place| wanted.is_empty() || plain(name(&place.uri, &place.title)).contains(&wanted);
    // Liked Songs is where a song goes first, so it stands first, ticked or not.
    let (here, others): (Vec<_>, Vec<_>) =
        places.list.iter().filter(shown).partition(|place| place.uri == Library::SONGS || place.holds == Some(true));
    let titled = |words: &str| {
        let title = s.label(t(words), 11.0, 600.0, TERTIARY).role("heading");
        row().h(s.px(24.0)).px(s.px(8.0)).gap(s.px(14.0)).center_y().child(title)
    };
    let nothing = |key: &str, words: &str| s.label(t(words), 12.5, 400.0, SECONDARY).key(key).px(s.px(8.0)).py(s.px(8.0));
    let mut list = col().gap(s.px(2.0));
    if places.list.is_empty() {
        list = list.child(nothing("save-loading", "Loading…"));
    } else if here.is_empty() && others.is_empty() {
        list = list.child(nothing("save-none", "No playlist has that name."));
    }
    if !here.is_empty() {
        let mut title = titled("Saved in");
        // One mark for all that are being read: a column of dots each sending out rings is a rash.
        if places.list.iter().any(|place| place.holds.is_none()) {
            title = title.child(waits(app).key("save-reading"));
        }
        list = list.child(title.key("save-here")).children(here.into_iter().map(|place| choice(app, sheet, place)));
    }
    if !others.is_empty() {
        let title = titled("Recently updated").key("save-others").mt(s.px(6.0));
        list = list.child(title).children(others.into_iter().map(|place| choice(app, sheet, place)));
    }
    let rule = || el().w_full().h(1.0).my(s.px(8.0)).fill(WHITE.alpha(0.08));
    let mut foot = row().w_full().h(s.px(28.0)).center_y().gap(s.px(8.0)).child(spacer());
    let finished = sheet.made && sheet.changed.is_empty();
    let leave = if finished { "Done" } else { "Cancel" };
    foot = foot.child(form::push(app, "save-cancel", leave, true, |app: &mut Tint, _: &mut Tx| close(app)));
    if !finished {
        let width = s.wide(t("Done"), 12.0, 700.0).ceil() + 2.0 * s.px(14.0);
        let mut slot = el().w(width).h_full();
        if !sheet.changed.is_empty() {
            let (turn, arrive) = if app.still.get() { (Transition::opacity(), 0.1) } else { (Transition::scale(0.97), 0.16) };
            let button = form::chief(app, "save-done", "Done", true, done).w_full().justify_center().transition(turn);
            slot = slot.child(button.transition_motion(Curve::tween(arrive, Easing::EASE_OUT), Curve::tween(0.1, Easing::EASE_IN)));
        }
        foot = foot.child(slot);
    }
    let find = form::finder(
        app,
        "save-find",
        t("Find a playlist"),
        &app.browse.sheet_find,
        wide(s),
        |app: &mut Tint| &mut app.browse.sheet_find,
        |_: &mut Tint, _: &mut Tx| {},
        done,
    );
    let (at, align) = match sheet.at {
        Some(at) => (at, Align::End),
        None => ([width / 2.0, height * 0.14, 0.0, 0.0], Align::Center),
    };
    Some(
        s.popover()
            .key("save-sheet")
            .role("dialog")
            .label(t("Add to playlist"))
            .w(wide(s) + s.px(16.0) * 2.0)
            .px(s.px(16.0))
            .py(s.px(16.0))
            .child(s.label(t("Add to playlist"), 16.0, 700.0, 1.0).role("heading"))
            .child(s.line(&sheet.song.name, 12.0, 400.0, SECONDARY, wide(s)).mt(s.px(2.0)).mb(s.px(12.0)))
            .child(find)
            .child(new(app, &sheet.song, places.making).mt(s.px(8.0)))
            .child(rule())
            .child(col().key("save-places").h(s.px(300.0)).shrink().min_h(s.px(100.0)).scroll(ScrollSpec::default()).child(list))
            .child(rule())
            .child(foot)
            .anchored_rect_fit(at, Side::Bottom, align, s.px(8.0))
            .modal(true, close),
    )
}

/// Makes a playlist with the song in it, named after the song.
fn new(app: &Tint, song: &Track, making: bool) -> El {
    let s = app.scale();
    let side = s.px(36.0);
    let face = el().size(side, side).radius(s.px(5.0)).center().fill(WHITE.alpha(0.1));
    let face = face.child(if making { waits(app) } else { s.symbol(&PLUS, 16.0, 0.9) });
    let line = plate(app, "save-new".to_owned()).role("button").label(t("New playlist"));
    let line = line.child(face).child(s.label(t("New playlist"), 13.0, 500.0, 0.95));
    if making {
        return line.disabled(true);
    }
    let (name, song) = (song.name.clone(), song.uri.clone());
    line.focusable(true).hover_fill(hover()).press_scale(0.985).on_press(move |app: &mut Tint, tx: &mut Tx| {
        app.send(tx, Intent::Library(Action::Create { name: name.clone(), song: Some(song.clone()) }));
        // It would not be listed under what is looked for.
        app.browse.sheet_find = TextEdit::default();
        if let Some(sheet) = &mut app.browse.sheet {
            sheet.made = true;
        }
    })
}

/// How wide what is in the sheet is.
fn wide(s: Scale) -> f32 {
    s.px(288.0)
}

fn plate(app: &Tint, key: String) -> El {
    let s = app.scale();
    row().key(key).w_full().h(s.px(48.0)).px(s.px(PAD)).gap(s.px(GAP)).center_y().radius(s.px(8.0))
}

/// Of a row there: from its edges to what is in it, and from one part to the next.
const PAD: f32 = 8.0;
const GAP: f32 = 10.0;

/// A playlist and whether the song is in it. While its songs are being read it
/// can't be ticked: nobody knows yet which way.
fn choice(app: &Tint, sheet: &Sheet, place: &Place) -> El {
    let s = app.scale();
    let title = name(&place.uri, &place.title);
    let ticked = sheet.is_ticked(place);
    let (side, art) = (s.px(20.0), s.px(36.0));
    let room = wide(s) - s.px(PAD) * 2.0 - art - side - s.px(GAP) * 2.0;
    let mut words = col().gap(s.px(2.0)).grow(1.0).shrink().min_w(0.0).child(s.line(title, 13.0, 500.0, 0.95, room));
    if let Some(count) = place.count {
        words = words.child(s.label(words::songs(u64::from(count)), 11.0, 400.0, SECONDARY));
    }
    let mark = el().size(side, side).radius(side / 2.0).center();
    let mark = match (place.holds, ticked) {
        (None, _) => mark.fill(WHITE.alpha(0.08)),
        (_, true) => mark.fill(accent()).child(icon(&CHECK, s.px(13.0)).color(BLACK)),
        (_, false) => mark.border(1.5, WHITE.alpha(0.34)),
    };
    let line = plate(app, format!("save-{}", place.uri))
        .motion(super::settle(app, snappy()))
        .role("checkbox")
        .label(title)
        .checked(ticked)
        .child(picture(app, place.art.as_ref(), &place.uri, art, s.px(5.0)))
        .child(words)
        .child(mark);
    if place.holds.is_none() {
        return line.disabled(true).opacity(0.6);
    }
    let uri = place.uri.clone();
    line.focusable(true).hover_fill(hover()).press_scale(0.985).on_press(move |app: &mut Tint, tx: &mut Tx| {
        let state: &mut State = app;
        let Some(place) = state.library.places.list.iter().find(|place| place.uri == uri) else { return };
        if let Some(sheet) = &mut state.browse.sheet {
            sheet.toggle(place);
            if tx.by_keys() {
                tx.instant();
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::Nobody;
    use crate::words::untranslated;

    fn place(uri: &str, holds: Option<bool>) -> Place {
        Place { uri: uri.into(), title: "Rain".into(), art: None, count: Some(3), holds }
    }

    fn opened() -> Sheet {
        let song = Track { uri: "spotify:track:1".into(), name: "Rain".into(), artists: Vec::new(), album: None, duration_ms: 1000.0, explicit: false, art: None, playable: true };
        Sheet { song, at: None, changed: HashMap::new(), made: false }
    }

    #[test]
    fn a_place_ticked_back_to_what_it_was_is_no_change() {
        let (mut sheet, kept) = (opened(), place("spotify:playlist:1", Some(true)));
        assert!(sheet.is_ticked(&kept));
        sheet.toggle(&kept);
        assert_eq!((sheet.is_ticked(&kept), sheet.changed.len()), (false, 1));
        sheet.toggle(&kept);
        assert_eq!((sheet.is_ticked(&kept), sheet.changed.len()), (true, 0));
    }

    #[test]
    fn every_sentence_of_the_sheet_has_a_translation() {
        let mut app = Tint::new(Nobody);
        app.browse.sheet = Some(opened());
        let liked = Place { title: "Liked Songs".into(), count: None, ..place(Library::SONGS, Some(true)) };
        let read = vec![liked, place("spotify:playlist:1", Some(false)), place("spotify:playlist:2", None)];
        let missed = untranslated(|| {
            for (list, making) in [(Vec::new(), false), (read.clone(), false), (read.clone(), true)] {
                app.library.places = Places { song: "spotify:track:1".into(), list, making };
                for text in ["", "no such playlist"] {
                    app.browse.sheet_find = TextEdit::new(text);
                    drop(sheet(&app, 940.0, 600.0));
                }
            }
            let changed = &mut app.browse.sheet.as_mut().expect("it is open").changed;
            changed.insert("spotify:playlist:1".into(), true);
            drop(sheet(&app, 940.0, 600.0));
        });
        assert!(missed.is_empty(), "not in Ukrainian: {missed:#?}");
    }
}
