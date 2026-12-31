//! Search: the field in the toolbar, the page of what was found for it, and what
//! was searched for before, which is that page until something is typed.

mod history;

pub use history::{History, Past};

use crate::app::{Intent, State, Tint, is_space, play_or_pause};
use crate::backdrop::tiles::Cast;
use crate::components::{note, pill, waits};
use crate::controls::PRESSED;
use crate::form;
use crate::fx::On;
use crate::icons::{ALERT, CLOSE, SEARCH};
use crate::library::song::answering;
use crate::library::{answers, badge, collection, failed, flight, flying, ghost, gleam, home, is_artist, leads, open, picture, standin, waiting};
use crate::model::{Account, ArtistRef, Card, Entry, Loadable, Play, Shelf, Track};
use crate::navigation::{Arrival, Route, Service, Surface};
use crate::stats::Stats;
use crate::theme::{WHITE, accent};
use crate::toolbar::WORDS;
use crate::transport::Playback;
use crate::words::{fill, relay, t};
use rune::{Curve, Easing, El, Key, KeyEvent, TextEdit, Transition, Tx, col, el, row, spacer};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Something was typed, and more may be on its way.
    Changed,
    /// The words are whole as they are: Return was pressed, or they were picked.
    Whole,
    Retry,
    More,
}

#[derive(Clone, Default)]
pub struct Results {
    pub songs: Vec<Entry>,
    pub shelves: Vec<Shelf>,
    pub can_load_more: bool,
    pub loading_more: bool,
    pub error: Option<String>,
}

impl Results {
    fn is_empty(&self) -> bool {
        self.songs.is_empty() && self.shelves.is_empty()
    }
}

pub struct Search {
    pub field: TextEdit,
    /// Another number whenever `results` are others, which start at the top of the page.
    pub revision: u64,
    pub results: Loadable<Results>,
    /// Something else has been typed since, and is being looked for. Until there is an
    /// answer `results` are the ones for what was typed before.
    pub looking: bool,
    /// What was searched for before. It changes here, as the settings do, and the host keeps it.
    pub history: History,
    focus_handled: u64,
    fade_more: bool,
    /// A letter was the key that opened the field last, and has been held down since for all anybody knows.
    pub(crate) by_letter: bool,
}

impl Default for Search {
    fn default() -> Self {
        let (field, history) = (TextEdit::new(""), History::default());
        let (results, looking) = (Loadable::Idle, false);
        Self { field, revision: 0, results, looking, history, focus_handled: 0, fade_more: false, by_letter: false }
    }
}

impl Search {
    pub const SONGS: &'static str = "tint:search";

    /// Something was typed that will be looked for. What was found before it stays in
    /// sight: a page that empties at every letter can't be read while typing.
    pub fn begin(&mut self) {
        self.fade_more = false;
        self.looking = self.results.ready().is_some();
        if !self.looking {
            self.results = Loadable::Loading;
        }
    }

    /// What came of it, or `Idle` once nothing is typed.
    pub fn settle(&mut self, results: Loadable<Results>) {
        self.fade_more = false;
        match &results {
            Loadable::Idle => self.history.emptied(),
            // Nobody comes back for words that find nothing.
            Loadable::Ready(found) if found.is_empty() => {}
            _ => self.history.answered(self.field.text.trim()),
        }
        self.looking = false;
        self.results = results;
        self.revision += 1;
    }

    /// The playlist, album or artist at `uri`, if it is among what was found.
    fn card(&self, uri: &str) -> Option<&Card> {
        self.results.ready()?.shelves.iter().flat_map(|shelf| &shelf.cards).find(|card| card.uri == uri)
    }

    fn pick(&mut self, past: Past) {
        self.history.pick(past, self.field.text.trim());
    }

    /// An answer is on its way.
    fn waits(&self) -> bool {
        self.looking || matches!(self.results, Loadable::Loading)
    }
}

impl State {
    /// The songs of a list a row can be pressed in: a page of the library, or one
    /// of Tint's own, which Spotify knows nothing of.
    pub fn entries(&self, context: &str) -> Option<&[Entry]> {
        match context {
            Search::SONGS => self.search.results.ready().map(|results| results.songs.as_slice()),
            Stats::OWN => self.stats.own.as_ref().map(|own| own.songs(self.settings.stats_period)),
            Stats::SPOTIFY => self.stats.ranking(self.settings.stats_range).ready().map(|ranking| ranking.songs.as_slice()),
            _ => self.library.collection(context).ready().map(|collection| collection.entries.as_slice()),
        }
    }

    pub(crate) fn can_search(&self) -> bool {
        self.nav.service() == Service::Spotify && self.library.account == Some(Account::Connected)
    }

    fn showing_search(&self) -> bool {
        self.nav.surface() == Surface::Library && self.nav.current() == &Route::Search
    }
}

/// Goes to Search, to type there. Its field is asked for with the key itself and not with the picture after it: a computer
/// that is busy hears the letters behind that key together with it, and they went nowhere.
pub(crate) fn begin(app: &mut Tint, tx: &mut Tx) {
    app.nav.select(Route::Search);
    let field = &mut app.search.field;
    if field.focused {
        field.set_selection(0, field.text.len());
    } else {
        tx.focus("search", false);
    }
}

/// Search has been opened to type in: its field takes the keyboard.
pub(crate) fn takes_the_keyboard(state: &State) -> bool {
    state.search.focus_handled != state.nav.search_focus_request()
}

pub(crate) fn sync(state: &mut State, tx: &mut Tx) -> bool {
    if state.search.fade_more && let Some(results) = state.search.results.ready() && !results.loading_more {
        state.search.fade_more = false;
        if results.can_load_more && state.showing_search() {
            tx.animated();
        }
    }
    if takes_the_keyboard(state) {
        state.search.focus_handled = state.nav.search_focus_request();
        if state.can_search() && state.showing_search() {
            if !state.search.field.focused {
                tx.focus("search", false);
            }
            return true;
        }
    }
    if state.search.field.focused && !(state.can_search() && state.showing_search()) {
        if state.can_search() && state.nav.surface() == Surface::Library {
            tx.blur();
        } else {
            // A field that has left the window is told nothing any more.
            state.search.field.focused = false;
            // Rune would hand its keyboard on to the button beside it, unless somebody else has it by now.
            if tx.focused() == Some("search") {
                tx.blur();
            }
        }
    }
    false
}

/// The letter that opened the field is still down. The field has the keyboard by now, and would have it typed over and
/// over. Asked of every key, for any other one says that it was let go.
pub(crate) fn still_held(app: &mut Tint, tx: &Tx) -> bool {
    app.search.by_letter &= tx.key_repeat();
    app.search.by_letter
}

/// Searches for `name`, as if it had been typed.
pub(crate) fn look_up(app: &mut Tint, name: &str, tx: &mut Tx) {
    app.search.field = TextEdit::new(name);
    app.nav.show_search();
    app.send(tx, Intent::Search(Action::Whole));
    app.search.history.enter(name.trim());
}

/// Something is started. Out of what was found, it is what was looked for.
pub(crate) fn started(state: &mut State, play: &Play) {
    let past = match play {
        Play::InContext { context, track, .. } if context == Search::SONGS => Past::Song(track.clone()),
        Play::Context { uri, .. } if state.showing_search() => match state.search.card(uri) {
            Some(card) => Past::Card(card.clone()),
            None => return,
        },
        _ => return,
    };
    state.search.pick(past);
}

/// The library shows another page than `before`. One that was found and opened from Search is
/// what was looked for; otherwise what was found has been left as it was.
pub(crate) fn turned(state: &mut State, before: Option<&(Service, Route)>) {
    if before != Some(&(Service::Spotify, Route::Search)) {
        return;
    }
    let opened = state.nav.current().uri(state.nav.service()).filter(|_| state.nav.arrival() == Arrival::Fresh);
    match opened.and_then(|uri| state.search.card(&uri).cloned()) {
        Some(card) => state.search.pick(Past::Card(card)),
        None => state.search.history.leave(),
    }
}

/// Escape: done with searching, and back to the page it was over.
fn close(app: &mut Tint, tx: &mut Tx) {
    app.search.field = TextEdit::new("");
    app.send(tx, Intent::Search(Action::Changed));
    app.nav.close_search();
    tx.blur();
}

/// The cross in the field: something else is to be looked for, and what was searched for before
/// is up until it is typed.
fn clear(app: &mut Tint, tx: &mut Tx) {
    app.search.field = TextEdit::new("");
    app.send(tx, Intent::Search(Action::Changed));
    if app.showing_search() {
        tx.focus("search", false);
    }
}

pub(crate) fn on_key(app: &mut Tint, event: &KeyEvent, tx: &mut Tx) -> bool {
    if !app.can_search() || app.search.field.is_composing() || app.toolbar.is_open() {
        return false;
    }
    // Nothing is looked for that begins with a space: until there are words it is the music's.
    if app.search.field.focused && app.search.field.text.is_empty() && is_space(event) {
        return play_or_pause(app, tx);
    }
    if event.key == Key::Escape && app.showing_search() {
        close(app, tx);
        return true;
    }
    false
}

pub(crate) fn field(app: &Tint, width: f32, height: f32) -> El {
    let scale = app.scale();
    let mut capsule = pill(On::BACKGROUND, height).key("search-field").w(width);
    let mark = if app.search.waits() { waits(app) } else { scale.symbol(&SEARCH, 15.0, 0.65) };
    let icon = el().size(height, height).center().child(mark);
    if !app.can_search() {
        return capsule.disabled(true).child(icon).child(scale.label(t("Search"), WORDS, 500.0, 0.5));
    }
    let field = &app.search.field;
    if field.focused {
        // Over the glass, which would hide a border of the capsule's own.
        capsule = capsule.child(el().absolute(0.0, 0.0).size(width, height).radius(height / 2.0).border(1.5, accent().alpha(0.75)));
    } else {
        capsule = capsule.help(t("Search (F)"));
    }
    let input = form::typed(app, field, WORDS, height)
        .key("search").label(t("Search")).max_len(256).placeholder(t("Search"), WHITE.alpha(0.72))
        .on_edit(|app: &mut Tint| &mut app.search.field)
        .on_key_preview(on_key)
        // Having the keyboard opens Search, so on its way through any other page Tab passes it by:
        // it would never reach the page. The button in front of it leads here.
        .tab_index(if app.showing_search() { 0 } else { -1 })
        .on_focus_change(|app: &mut Tint, focused, _| {
            if focused { app.nav.show_search(); }
        })
        .on_input_change(|app: &mut Tint, tx| {
            crate::welcome::step_aside(app);
            app.nav.show_search();
            app.send(tx, Intent::Search(Action::Changed));
            // What is typed lands at once, and whatever goes with it.
            if app.search.looking {
                tx.animated();
            }
        })
        .on_submit(|app: &mut Tint, tx| {
            crate::welcome::step_aside(app);
            app.nav.show_search();
            let words = app.search.field.text.trim().to_owned();
            app.search.history.enter(&words);
            let failed = matches!(app.search.results, Loadable::Failed(_));
            app.send(tx, Intent::Search(if failed { Action::Retry } else { Action::Whole }));
        });
    let icon = icon.radius(height / 2.0).key("search-focus").role("button").label(t("Focus search")).focusable(true)
        .hover_fill(WHITE.alpha(0.09)).on_press(begin);
    capsule = capsule.child(icon).child(input);
    if !field.text.is_empty() {
        let close = el().size(scale.px(24.0), scale.px(24.0)).mr(scale.px(6.0)).radius(scale.px(12.0)).center()
            .key("search-clear").role("button").label(t("Clear search")).focusable(true)
            .hover_fill(WHITE.alpha(0.1)).on_press(clear)
            .child(scale.label("×", 17.0, 500.0, 0.8));
        capsule = capsule.child(close);
    }
    capsule
}

/// How far the last results are dimmed while the next are on their way.
const STALE: f32 = 0.45;

pub(crate) fn page(app: &Tint, width: f32) -> El {
    let scale = app.scale();
    let mark = |stamp: &str| badge(stamp, &SEARCH, scale.px(72.0), scale.px(20.0));
    let results = match &app.search.results {
        Loadable::Idle if !app.search.history.past().is_empty() => return recent(app, width),
        Loadable::Idle => {
            let words = t("Search for songs, artists, albums and playlists.");
            return standin(app, "search-idle", mark("search"), t("Search"), words);
        }
        Loadable::Loading => return waiting(outline(app, width)),
        Loadable::Failed(message) => return failed(app, t("Couldn't search"), message, Intent::Search(Action::Retry)),
        Loadable::Ready(results) => results,
    };
    let page = if results.is_empty() {
        standin(app, "search-nothing", mark("nothing"), t("Nothing found"), t("Try a different search."))
    } else {
        found(app, results, width)
    };
    // Not at a stroke: at every letter that was a page going dark, and bright again with what was found.
    page.opacity(if app.search.looking { STALE } else { 1.0 }).opacity_motion(Curve::tween(0.25, Easing::EASE_IN_OUT))
}

/// What was searched for before, laid out as Home's songs are.
fn recent(app: &Tint, width: f32) -> El {
    let s = app.scale();
    let (columns, cell) = home::columns(s, width);
    let clear = form::push(app, "search-past-clear", "Clear", true, |app: &mut Tint, _: &mut Tx| app.search.history.clear());
    let heading = s.label(t("Recent searches"), 20.0, 700.0, 0.88).role("heading");
    let header = row().w(width).h(s.px(25.0)).center_y().child(heading).child(spacer()).child(clear);
    let cells = app.search.history.past().iter().map(|past| (format!("search-place:{}", past.key()), self::past(app, past, cell)));
    let cells = home::grid(app, columns, (cell, s.px(ART)), (s.px(12.0), s.px(16.0)), s.px(REACH), cells.collect());
    col().key("search-recent").w(width).gap(s.header_gap).child(header).child(cells)
}

/// The picture beside each, and how far its plate goes past it on every side.
const ART: f32 = 40.0;
const REACH: f32 = 6.0;

/// One of them. A press opens it, plays it or searches for it again, and the cross that comes
/// up under the pointer takes it out of the list.
fn past(app: &Tint, past: &Past, width: f32) -> El {
    let s = app.scale();
    let (art, reach, side) = (s.px(ART), s.px(REACH), s.px(24.0));
    let source = format!("search-past:{}", past.key());
    // Room for the cross, so the name never runs under it.
    let room = width - side - s.px(6.0);
    let titled = |picture: El, name: &str, about: Option<&str>| {
        let line = (room - art - s.px(12.0)).max(0.0);
        let mut names = col().w(line).gap(1.0).child(s.line(name, 13.0, 600.0, 0.98, line));
        if let Some(about) = about {
            names = names.child(s.line(about, 12.5, 400.0, 0.63, line));
        }
        row().size(room, art).gap(s.px(12.0)).center_y().child(picture).child(names)
    };
    let (name, about, body) = match past {
        Past::Words(words) => {
            let glass = el().size(art, art).radius(s.px(6.0)).center().fill(WHITE.alpha(0.07)).child(s.symbol(&SEARCH, 17.0, 0.7));
            (words, None, titled(glass, words, None))
        }
        Past::Card(card) => {
            let about = kind(card);
            let corner = if is_artist(&card.uri) { art / 2.0 } else { s.px(6.0) };
            // It flies to the heading of its page and back, as Home's do.
            let cover = flying(app, picture(app, card.art.as_ref(), &card.uri, art, corner), flight(&source, &card.uri));
            let body = titled(cover, &card.title, Some(&about));
            (&card.title, Some(about), body)
        }
        Past::Song(track) => {
            let about = format!("{} · {}", t("Song"), track.artist_line());
            let lit = app.player.track.as_ref().is_some_and(|playing| playing.uri == track.uri);
            let sounds = lit && app.player.transport.playback == Playback::Playing;
            // Among albums and artists the line under its name says what it is as well.
            let said = Track { artists: vec![ArtistRef { name: about.clone(), uri: None }], ..track.clone() };
            (&track.name, Some(about), home::song(app, &said, room, lit, sounds, format!("{source}-cover"), true))
        }
    };
    let light = match past {
        Past::Words(_) => None,
        Past::Card(Card { art, uri, .. }) | Past::Song(Track { art, uri, .. }) => Some((art.as_ref(), uri)),
    };
    let light = light.and_then(|(picture, uri)| gleam::ribs(app, picture, uri, Cast::row(s, reach, art), s.px(6.0) + reach));
    let (again, from) = (past.clone(), source.clone());
    let plate = row()
        .key(source.clone())
        .size(width + reach * 2.0, art + reach * 2.0)
        .px(reach)
        .center_y()
        .radius(s.px(6.0) + reach)
        .role("button")
        .label(about.map_or_else(|| name.clone(), |about| format!("{name}, {about}")))
        .focusable(true)
        .group_fill(WHITE.alpha(0.07))
        .on_press(move |app: &mut Tint, tx: &mut Tx| repeat(app, tx, &again, &from))
        .children(light)
        .child(body.key("past-body"));
    let plate = match past {
        Past::Words(_) => plate,
        Past::Song(track) => answering(plate, track, source.clone()),
        Past::Card(card) => {
            let uri = card.uri.clone();
            leads(plate, &card.uri).on_secondary_press(move |app: &mut Tint, press, tx: &mut Tx| answers(app, tx, &uri, press))
        }
    };
    let (key, said) = (past.key(), fill("Remove %@ from recent searches", &[name]));
    let cross = el()
        .key(format!("search-forget:{key}"))
        .absolute(width + reach - side, reach + (art - side) / 2.0)
        .size(side, side)
        .radius(side / 2.0)
        .center()
        .role("button")
        .label(said)
        .focusable(true)
        .hover_fill(WHITE.alpha(0.12))
        .press_scale(PRESSED)
        .group_opacity(0.0, 1.0)
        .child(s.symbol(&CLOSE, 11.0, 0.85))
        .on_press(move |app: &mut Tint, _: &mut Tx| app.search.history.forget(&key));
    el().size(width + reach * 2.0, art + reach * 2.0).hover_group().child(plate.press_scale(0.98)).child(cross)
}

/// What the thing on `card` is, and whose.
fn kind(card: &Card) -> String {
    let kind = t(match Route::of(&card.uri) {
        Some((_, Route::Artist(_))) => "Artist",
        Some((_, Route::Album(_))) => "Album",
        _ => "Playlist",
    });
    card.subtitle.as_ref().filter(|by| !by.is_empty()).map_or_else(|| kind.to_owned(), |by| format!("{kind} · {by}"))
}

/// Goes back to what was searched for, from the element keyed `source`.
fn repeat(app: &mut Tint, tx: &mut Tx, past: &Past, source: &str) {
    match past {
        Past::Words(words) => look_up(app, words, tx),
        Past::Card(card) => {
            app.search.pick(past.clone());
            open(app, &card.uri, source);
        }
        // It goes on with the rest of its album. It keeps its place in the list, or the second
        // press of a double click would fall on another song.
        Past::Song(track) => {
            if home::toggles(app, tx, &track.uri) {
                return;
            }
            let album = track.album.as_ref().and_then(|album| album.uri.clone());
            let play = album.map_or_else(|| Play::Track(track.clone()), |context| Play::InContext { context, track: track.clone(), index: None });
            app.ripple(tx, &format!("{source}-cover"));
            app.send(tx, Intent::Play(play));
        }
    }
}

fn more(app: &Tint, loading: bool) -> El {
    let s = app.scale();
    let (key, name) = if loading { ("search-loading-more", "Loading…") } else { ("search-next", "Show more") };
    let width = s.wide(t("Show more"), 12.0, 600.0).max(s.wide(t("Loading…"), 12.0, 600.0)).ceil();
    let fade = Curve::tween(0.1, Easing::EASE_OUT);
    let label = s.label(t(name), 12.0, 600.0, 0.95).key(key).transition(Transition::opacity()).transition_motion(fade, fade);
    form::push_body(app, "search-more", name, !loading, |app, tx| {
        app.send(tx, Intent::Search(Action::More));
        if tx.by_keys() {
            tx.instant();
        } else {
            app.search.fade_more = app.search.results.ready().is_some_and(|results| results.loading_more);
        }
    }).w(width + 2.0 * s.px(13.0)).justify_center().opacity_motion(fade).child(label)
}

fn found(app: &Tint, results: &Results, width: f32) -> El {
    let scale = app.scale();
    let mut page = col().w(width).gap(scale.section_gap);
    if !results.songs.is_empty() {
        let mut header = row().w(width).h(scale.px(25.0)).center_y().child(scale.label(t("Songs"), 20.0, 700.0, 0.88).role("heading")).child(spacer());
        if results.can_load_more {
            header = header.child(more(app, results.loading_more));
        }
        let mut songs = col().gap(scale.header_gap).child(header);
        if let Some(message) = &results.error {
            songs = songs.child(note(app, &ALERT, relay(message)).key("search-trouble").self_start().max_w(width));
        }
        page = page.child(songs.child(collection::tracks(app, Search::SONGS, width)).key("search-songs"));
    }
    for (index, shelf) in results.shelves.iter().enumerate() {
        page = page.child(home::shelf(app, shelf, index, width).key(format!("search-shelf-{index}")));
    }
    page
}

/// Where the songs and the artists will be.
fn outline(app: &Tint, width: f32) -> El {
    let s = app.scale();
    let heading = |width: f32| ghost(s.px(width), s.px(16.0), s.px(6.0)).my(s.px(4.0));
    let songs = (0..5).fold(col(), |lines, _| lines.child(collection::outlined(app, width)));
    let side = s.px(128.0);
    let count = (width / (side + s.px(16.0))) as usize;
    let artists = (0..count).fold(row().gap(s.px(16.0)), |line, _| line.child(ghost(side, side, side / 2.0)));
    let under = |title: f32, rows: El| col().gap(s.header_gap).child(heading(title)).child(rows);
    col().gap(s.section_gap).child(under(84.0, songs)).child(under(96.0, artists))
}
