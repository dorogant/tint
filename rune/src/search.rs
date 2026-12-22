//! Search: the field in the toolbar, and the page of what was found for it.

use crate::app::{Intent, State, Tint, is_space, play_or_pause};
use crate::components::{button, note, pill, waits};
use crate::form;
use crate::fx::On;
use crate::icons::{ALERT, SEARCH};
use crate::library::{badge, collection, failed, ghost, home, standin, waiting};
use crate::model::{Account, Entry, Loadable, Shelf};
use crate::navigation::{Route, Service, Surface};
use crate::stats::Stats;
use crate::theme::{WHITE, accent};
use crate::words::{relay, t};
use rune::{Align, El, Key, KeyEvent, TextEdit, TextStyle, Tx, col, el, row, spacer, text_input};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Changed,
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

pub struct Search {
    pub field: TextEdit,
    /// Another number whenever `results` are others, which start at the top of the page.
    pub revision: u64,
    pub results: Loadable<Results>,
    /// Something else has been typed since, and is being looked for. Until there is an
    /// answer `results` are the ones for what was typed before.
    pub looking: bool,
    focus_handled: u64,
}

impl Default for Search {
    fn default() -> Self {
        Self { field: TextEdit::new(""), revision: 0, results: Loadable::Idle, looking: false, focus_handled: 0 }
    }
}

impl Search {
    pub const SONGS: &'static str = "tint:search";

    /// Something was typed that will be looked for. What was found before it stays in
    /// sight: a page that empties at every letter can't be read while typing.
    pub fn begin(&mut self) {
        self.looking = self.results.ready().is_some();
        if !self.looking {
            self.results = Loadable::Loading;
        }
    }

    /// What came of it, or `Idle` once nothing is typed.
    pub fn settle(&mut self, results: Loadable<Results>) {
        self.looking = false;
        self.results = results;
        self.revision += 1;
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

pub(crate) fn sync_focus(state: &mut State, tx: &mut Tx) -> bool {
    let request = state.nav.search_focus_request();
    if state.search.focus_handled != request {
        state.search.focus_handled = request;
        if state.can_search() && state.showing_search() {
            let field = &mut state.search.field;
            if field.focused {
                field.set_selection(0, field.text.len());
            } else {
                tx.focus("search", false);
            }
            return true;
        }
    }
    if state.search.field.focused && !(state.can_search() && state.showing_search()) {
        tx.blur();
    }
    false
}

/// Searches for `name`, as if it had been typed.
pub(crate) fn look_up(app: &mut Tint, name: &str, tx: &mut Tx) {
    app.search.field = TextEdit::new(name);
    app.nav.show_search();
    app.send(tx, Intent::Search(Action::Changed));
}

fn clear(app: &mut Tint, tx: &mut Tx) {
    app.search.field = TextEdit::new("");
    app.send(tx, Intent::Search(Action::Changed));
    app.nav.close_search();
    tx.blur();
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
        clear(app, tx);
        return true;
    }
    false
}

pub(crate) fn field(app: &Tint, width: f32, height: f32) -> El {
    let scale = app.scale();
    let mut capsule = pill(On::BACKGROUND, height).key("search-field").w(width);
    let mark = if app.search.waits() { waits(app) } else { scale.symbol(&SEARCH, 15.0, 0.65) };
    let icon = el().size(scale.px(32.0), height).center().child(mark);
    if !app.can_search() {
        if app.nav.service() != Service::Spotify { return el().w(width); }
        return capsule.disabled(true).child(icon).child(scale.label(t("Search"), 12.5, 500.0, 0.5));
    }
    let field = &app.search.field;
    if field.focused {
        // Over the glass, which would hide a border of the capsule's own.
        capsule = capsule.child(el().absolute(0.0, 0.0).size(width, height).radius(height / 2.0).border(1.5, accent().alpha(0.75)));
    }
    let input = text_input(field, TextStyle::new(scale.type_size(12.5), 500.0))
        .key("search").label(t("Search")).single_line().max_len(256)
        .placeholder(t("Search"), WHITE.alpha(0.72)).color(WHITE)
        .grow(1.0).shrink().min_w(0.0).h(height).align_y(Align::Center)
        .on_edit(|app: &mut Tint| &mut app.search.field)
        .on_key_preview(on_key)
        // Having the keyboard opens Search, so on its way through any other page Tab passes it by:
        // it would never reach the page. The button in front of it leads here.
        .tab_index(if app.showing_search() { 0 } else { -1 })
        .on_focus_change(|app: &mut Tint, focused, _| {
            if focused { app.nav.show_search(); }
        })
        .on_input_change(|app: &mut Tint, tx| {
            app.nav.show_search();
            app.send(tx, Intent::Search(Action::Changed));
        })
        .on_submit(|app: &mut Tint, tx| {
            app.nav.show_search();
            if matches!(app.search.results, Loadable::Failed(_)) {
                app.send(tx, Intent::Search(Action::Retry));
            }
        });
    let icon = button("search-focus", t("Focus search"), icon.radius(height / 2.0), |app: &mut Tint| app.nav.select(Route::Search));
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
        Loadable::Idle => {
            let words = t("Search for songs, artists, albums and playlists.");
            return standin(app, "search-idle", mark("search"), t("Search"), words);
        }
        Loadable::Loading => return waiting(outline(app, width)),
        Loadable::Failed(message) => return failed(app, t("Couldn't search"), message, Intent::Search(Action::Retry)),
        Loadable::Ready(results) => results,
    };
    let page = if results.songs.is_empty() && results.shelves.is_empty() {
        standin(app, "search-nothing", mark("nothing"), t("Nothing found"), t("Try a different search."))
    } else {
        found(app, results, width)
    };
    if app.search.looking { page.opacity(STALE) } else { page }
}

fn found(app: &Tint, results: &Results, width: f32) -> El {
    let scale = app.scale();
    let mut page = col().w(width).gap(scale.section_gap);
    if !results.songs.is_empty() {
        let mut header = row().w(width).h(scale.px(25.0)).center_y().child(scale.label(t("Songs"), 20.0, 700.0, 0.88).role("heading")).child(spacer());
        if results.can_load_more {
            let name = if results.loading_more { "Loading…" } else { "Show more" };
            header = header.child(form::push(app, "search-more", name, !results.loading_more, |app: &mut Tint, tx: &mut Tx| {
                app.send(tx, Intent::Search(Action::More));
            }));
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
