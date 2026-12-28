//! What an artist put out, laid out as Spotify lays it out: a shelf on the artist's page with the
//! releases they are known for, their albums or their singles, and behind "Show all" a page of every
//! release, the newest first, each with its songs, or as covers alone.
//!
//! Spotify counts requests, tells ten releases at a time and the songs of one. Both load as far as
//! they are looked at. Finding a release and sorting by name need all of them, and ask for them.

use super::collection::{ALBUM_ROW, again, sorter, track_row};
use super::home::{all, arrows, blank, card_size, lines, play, ranks, saying, sideways};
use super::order::{natural, plain};
use super::song::way;
use super::{Action, answers, flight, flying, ghost, leads, open, picture, place, remark, remark_on, waiting};
use crate::app::{Intent, State, Tint};
use crate::components::{swapped, waits};
use crate::controls::{Kit, Segment, segmented};
use crate::form;
use crate::icons::{ALERT, GRID, MUSIC, QUEUE, SHUFFLE};
use crate::model::{Collection, Discography, Loadable, Play, Release, ReleaseKind, Releases, ShelfKind};
use crate::motion::{KICK, answers as answering};
use crate::navigation::Route;
use crate::theme::{Scale, WHITE, choice, snappy};
use crate::words::{self, fill, t};
use rune::{Curve, Easing, El, GrowthSpec, Icon, PopupMenu, TextEdit, Transition, Tx, col, el, row, spacer};
use std::cell::RefCell;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;
use std::rc::Rc;

/// A release's cover in the list, in Compact points. Its title in two lines, what it is and the
/// buttons stand beside it.
const COVER: f32 = 136.0;
/// The air over a release, and between its cover and its first song.
const OVER: f32 = 40.0;
const UNDER: f32 = 10.0;
/// The room for what a release says in place of songs that couldn't be had: two lines, which a
/// narrow page needs, under a little air.
const REFUSED: f32 = 72.0;

/// How many releases before the end of what is here the next are asked for, and how many at a time.
const AHEAD: usize = 3;
const MORE: usize = 10;

/// What the portrait of an artist flies from where nothing that was pressed opened their page.
pub(super) const PORTRAIT: &str = "portrait";

/// The glass of the two switches, one to a switch in a window.
const SHELVES: u8 = 41;
const KINDS: u8 = 42;

/// What a list of releases is sorted by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum By {
    /// The newest first.
    #[default]
    Date,
    Name,
}

impl By {
    const ALL: [By; 2] = [By::Date, By::Name];

    fn label(self) -> &'static str {
        match self {
            By::Date => "Release date",
            By::Name => "Title",
        }
    }
}

/// Where a release is among those of its kind.
type Place = (ReleaseKind, usize);

/// The releases in their order, and the kind that has more to come where that ends the list.
type Listed = (Rc<[Place]>, Option<ReleaseKind>);

/// How one artist's releases are looked through. Kept while other pages are visited.
#[derive(Default)]
pub(crate) struct Browse {
    /// What the shelf on the artist's page shows: one kind, or those the artist is known for.
    shelf: Option<ReleaseKind>,
    /// The one kind that the page of all of them lists, or every kind.
    kind: Option<ReleaseKind>,
    by: By,
    find: TextEdit,
    /// The releases that were in sight when their songs were last asked for.
    sight: Vec<String>,
    worked_out: RefCell<Option<Order>>,
}

struct Order {
    /// What it was worked out from: the releases' `revision`, and how they are looked through.
    from: (u64, Option<ReleaseKind>, By, String),
    listed: Listed,
}

impl Browse {
    /// A name can't be looked for among the half of them that is here, nor can they be sorted by it.
    fn needs_all(&self) -> bool {
        self.by == By::Name || !self.find.text.trim().is_empty()
    }

    /// Worked out again only when a release has come or a setting has changed: a page is built
    /// far more often than that.
    fn listed(&self, all: &Discography) -> Listed {
        let from = (all.revision, self.kind, self.by, plain(&self.find.text));
        let mut worked_out = self.worked_out.borrow_mut();
        if let Some(known) = worked_out.as_ref().filter(|known| known.from == from) {
            return known.listed.clone();
        }
        let listed = if self.needs_all() { self.found(all, &from.3) } else { all.listed(self.kind) };
        let listed: Listed = (listed.0.into(), listed.1);
        *worked_out = Some(Order { from, listed: listed.clone() });
        listed
    }

    /// Those of all that is here whose name, or whose maker's, holds `wanted`.
    fn found(&self, all: &Discography, wanted: &str) -> (Vec<Place>, Option<ReleaseKind>) {
        let kinds = ReleaseKind::ALL.into_iter().filter(|kind| self.kind.is_none_or(|only| only == *kind));
        let places = kinds.clone().flat_map(|kind| (0..all.of(kind).items.len()).map(move |place| (kind, place)));
        let holds = |text: &str| plain(text).contains(wanted);
        let mut found: Vec<(Place, &Release)> = places
            .filter_map(|place| Some((place, all.get(place)?)))
            .filter(|(_, release)| wanted.is_empty() || holds(&release.card.title) || release.card.subtitle.as_deref().is_some_and(holds))
            .collect();
        match self.by {
            By::Date => found.sort_by(|(_, one), (_, other)| other.date.cmp(&one.date)),
            By::Name => found.sort_by(|(_, one), (_, other)| natural(&one.card.title, &other.card.title)),
        }
        (found.into_iter().map(|(place, _)| place).collect(), kinds.into_iter().find(|kind| all.of(*kind).more))
    }
}

/// How `artist`'s releases are looked through, if the listener has said.
fn browse<'a>(app: &'a State, artist: &str) -> Option<&'a Browse> {
    app.browse.releases.get(artist)
}

fn browse_mut<'a>(app: &'a mut State, artist: &str) -> &'a mut Browse {
    if !app.browse.releases.contains_key(artist) {
        app.browse.releases.insert(artist.to_owned(), Browse::default());
    }
    app.browse.releases.get_mut(artist).expect("it was just put there")
}

fn discography<'a>(app: &'a State, artist: &str) -> Option<&'a Discography> {
    app.library.collection(artist).ready().map(|page| &page.releases)
}

/// Whether there is anything of this kind to show, or something may yet come.
fn has(all: &Discography, kind: ReleaseKind) -> bool {
    !all.of(kind).items.is_empty() || all.of(kind).more
}

/// Asks for releases until the newest `upto` of a kind, or of all, can be listed.
fn load(artist: &str, of: Option<ReleaseKind>, upto: usize) -> Intent {
    Intent::Library(Action::Releases { artist: artist.to_owned(), of, upto })
}

// MARK: On the artist's page

/// The names of what the shelf and the page can be narrowed down to, whole and as short as a
/// narrow page wants them.
fn names(kind: ReleaseKind) -> [&'static str; 2] {
    match kind {
        ReleaseKind::Album => ["Albums"; 2],
        ReleaseKind::Single => ["Singles and EPs", "Singles"],
        ReleaseKind::Compilation => ["Compilations"; 2],
    }
}

/// What a switch does with the kind that was pressed, or with every kind.
type Set = fn(&mut Tint, &mut Tx, Option<ReleaseKind>);

/// A switch between `first`, which is all of them in some way, and each kind there is. None where
/// that leaves nothing to choose from.
fn switch(app: &Tint, blob: u8, all: &Discography, first: [&'static str; 2], chosen: Option<ReleaseKind>, width: f32, set: Set) -> Option<El> {
    let s = app.scale();
    let kinds: Vec<ReleaseKind> = ReleaseKind::ALL.into_iter().filter(|kind| has(all, *kind)).collect();
    if kinds.len() < 2 {
        return None;
    }
    let choices = |form: usize| -> Vec<Segment<Option<ReleaseKind>>> {
        let named = [(None, first[form])].into_iter().chain(kinds.iter().map(|kind| (Some(*kind), names(*kind)[form])));
        let segment = |(index, (kind, name))| Segment::new(kind, format!("releases-{blob}-{index}"), t(name), form::segment(s, t(name)));
        named.enumerate().map(segment).collect()
    };
    let wide = |choices: &[Segment<Option<ReleaseKind>>]| choices.iter().map(|choice| choice.width).sum::<f32>();
    let (whole, short) = (choices(0), choices(1));
    let choices = if wide(&whole) <= width { whole } else { short };
    Some(segmented(Kit::of(app), blob, s.px(30.0), &choices, chosen, move |app: &mut Tint, kind, tx: &mut Tx| set(app, tx, kind)))
}

/// The shelf's strips by their keys: another strip starts at its own first card.
fn strip_key(shelf: Option<ReleaseKind>) -> &'static str {
    match shelf {
        None => "releases-popular",
        Some(ReleaseKind::Album) => "releases-albums",
        Some(ReleaseKind::Single) => "releases-singles",
        Some(ReleaseKind::Compilation) => "releases-compilations",
    }
}

/// What the shelf shows: what was chosen, if there still is such a thing.
fn shelved(all: &Discography, wanted: Option<ReleaseKind>) -> Option<ReleaseKind> {
    let mut kinds = ReleaseKind::ALL.into_iter().filter(|kind| has(all, *kind));
    let first = kinds.next();
    // Of one kind alone, those the artist is known for are the same ones in another order.
    let only = first.filter(|_| kinds.next().is_none());
    only.or(wanted.filter(|kind| has(all, *kind))).or(first.filter(|_| all.popular.is_empty()))
}

/// The shelf on the page of the artist at `uri`.
pub(super) fn shelf(app: &Tint, artist: &Collection, uri: &str, width: f32) -> El {
    let s = app.scale();
    let releases = &artist.releases;
    let shown = shelved(releases, browse(app, uri).and_then(|browse| browse.shelf));
    let key = strip_key(shown);
    let (side, height) = card_size(s, ShelfKind::Covers);
    let pitch = side + s.plate * 2.0;
    let more = shown.is_some_and(|kind| releases.of(kind).more);
    let here = shown.map_or(releases.popular.len(), |kind| releases.of(kind).items.len());
    let trouble = shown.and_then(|kind| releases.of(kind).note.as_deref());
    // The next ones have a place at the end while they are on their way.
    let count = here + usize::from(more && trouble.is_none());
    let strip = format!("{} {key}", place(app));

    let title = s.label(t("Discography"), 20.0, 700.0, 0.88).role("heading");
    let mut header = row().size(width, s.px(25.0)).center_y().gap(s.px(16.0)).child(title).child(spacer());
    let whose = uri.to_owned();
    header = header.child(all_of(app, &whose, shown)).children(arrows(app, key, &strip, count, pitch, width));
    let mut shelf = col().gap(s.header_gap).child(header);
    let set = |app: &mut Tint, _: &mut Tx, kind| {
        if let Some(artist) = app.nav.current().source(app.nav.service()) {
            browse_mut(app, &artist).shelf = kind;
            // Chosen, a kind starts at its newest.
            let strip = format!("{} {}", place(app), strip_key(kind));
            app.browse.strips.remove(&strip);
        }
    };
    if let Some(switch) = switch(app, SHELVES, releases, ["Popular releases", "Popular"], shown, width, set) {
        shelf = shelf.child(row().key("releases-kinds").child(switch));
    }
    if here > 0 || trouble.is_none() {
        let whose = uri.to_owned();
        let cards = row().key(format!("{key}-cards")).h(height).gap(s.plate * 2.0).virtual_cols(
            count,
            side,
            move |_: &Tint, index| format!("{key}-place-{index}").into(),
            move |app: &Tint, index| {
                let all = discography(app, &whose);
                let release = all.and_then(|all| match shown {
                    Some(kind) => all.of(kind).items.get(index),
                    None => all.popular.get(index),
                });
                match (release, all) {
                    (Some(release), Some(all)) => {
                        let newest = shown.is_none() && all.latest().is_some_and(|latest| latest.card.uri == release.card.uri);
                        let (words, card, play) = (under(release, newest), format!("{key}-card-{index}"), format!("{key}-play-{index}"));
                        saying(app, &release.card, Some(words), ShelfKind::Covers, card, play)
                    }
                    _ => blank(app.scale(), ShelfKind::Covers),
                }
            },
        );
        let whose = uri.to_owned();
        let cards = cards.on_visible_rows(move |app: &mut Tint, seen| {
            let near = shown.is_some() && seen.end + AHEAD > here;
            near && ask(app, &whose, shown, here)
        });
        let strip = sideways(app, key.to_owned(), strip, width, height, |_, _| false).child(cards);
        // Another strip comes in its place: by a press, and as one section for another does.
        let strip = swapped(app, el().key(format!("{key}-strip")).size(width, height).child(strip));
        shelf = shelf.child(el().key("releases-shelf").size(width, height).mount_whole().child(strip));
    }
    if let (Some(words), Some(kind)) = (trouble, shown) {
        shelf = shelf.child(remark_on(app, "releases", &ALERT, words, Some(load(uri, Some(kind), here + MORE)), width));
    }
    shelf
}

/// The way from the shelf to all the releases, narrowed down as the shelf is.
fn all_of(app: &Tint, artist: &str, shown: Option<ReleaseKind>) -> El {
    let artist = artist.to_owned();
    all(app, "releases-all".into(), move |app: &mut Tint, _: &mut Tx| {
        let Some((_, Route::Artist(id))) = Route::of(&artist) else { return };
        // What was typed there the last time was for then.
        let browse = browse_mut(app, &artist);
        *browse = Browse { shelf: browse.shelf, kind: shown, by: browse.by, ..Browse::default() };
        app.nav.push(Route::Releases(id));
    })
}

/// The line under a release's name.
fn under(release: &Release, newest: bool) -> String {
    let first = if newest { t("Latest release") } else { release.year() };
    if first.is_empty() { t(release.noun()).to_owned() } else { format!("{first} · {}", t(release.noun())) }
}

/// Asks for the next releases, unless they are on their way or couldn't be had: then it is the
/// listener who asks again, and not the wheel.
fn ask(app: &mut Tint, artist: &str, of: Option<ReleaseKind>, here: usize) -> bool {
    let Some(all) = discography(app, artist) else { return false };
    let waits = match of {
        Some(kind) => Some(kind),
        None => all.listed(None).1,
    };
    let wanted = waits.map(|kind| all.of(kind)).is_some_and(|releases| releases.more && !releases.loading && releases.note.is_none());
    if wanted {
        app.send_at(app.now, load(artist, of, here + MORE));
    }
    wanted
}

// MARK: The page of all of them

/// Everything the artist at `artist` put out.
pub(super) fn page(app: &Tint, artist: &str, width: f32) -> El {
    let s = app.scale();
    let data = app.library.collection(artist);
    let blank = Browse::default();
    let browse = browse(app, artist).unwrap_or(&blank);
    let covers = app.settings.releases_as_covers;
    let page = col().key("releases-page").gap(s.px(20.0)).child(heading(app, artist, data, browse, width));
    let loaded = match data {
        Loadable::Ready(loaded) => &loaded.releases,
        Loadable::Failed(words) => return page.child(remark(app, &ALERT, words, Some(again(app)), width)),
        Loadable::Idle | Loadable::Loading => return page.child(waiting(outline(app, covers, width))),
    };
    let (listed, waits) = browse.listed(loaded);
    let halt = halt(loaded, browse, waits);
    let on = |halt| halted(app, artist, loaded, browse, halt, listed.len(), width);
    if listed.is_empty() && (waits.is_none() || halt.is_some() || browse.needs_all()) {
        let nothing = |words: String| s.line(&words, 13.0, 400.0, 0.62, width).key("releases-nothing");
        // While the rest loads nobody can say yet that it isn't there.
        return page.child(match (halt, waits) {
            (Some(halt), _) => on(halt),
            (None, Some(_)) => nothing(t("Looking through the rest of the list…").to_owned()),
            (None, None) if browse.needs_all() => nothing(fill("No releases match “%@”.", &[browse.find.text.trim()])),
            (None, None) => remark(app, &MUSIC, "No songs here yet.", None, width),
        });
    }
    let more = waits.is_some() && halt.is_none();
    let list = if covers { grid(app, artist, &listed, more, width) } else { list(app, artist, loaded, &listed, more, width) };
    let page = page.child(list);
    match halt {
        Some(halt) => page.child(on(halt)),
        None => page,
    }
}

/// How many have to be here for what the listener does, with `here` of them listed.
fn wanted(browse: &Browse, here: usize) -> usize {
    if browse.needs_all() { usize::MAX } else { here + MORE }
}

/// Why the list goes no further though there is more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Halt<'a> {
    /// Spotify didn't answer, and this is why.
    Refused(&'a str),
    /// So many have been looked through that the listener says whether to go on.
    Held,
}

fn halt<'a>(all: &'a Discography, browse: &Browse, waits: Option<ReleaseKind>) -> Option<Halt<'a>> {
    let wanted = |kind: &ReleaseKind| if browse.needs_all() { browse.kind.is_none_or(|only| only == *kind) } else { waits == Some(*kind) };
    let more = || ReleaseKind::ALL.into_iter().filter(wanted).map(|kind| all.of(kind)).filter(|releases| releases.more);
    // What is still on its way comes first: then the listener can say about all of the rest at once.
    let held = browse.needs_all() && more().any(|releases| releases.held) && more().all(|releases| releases.held);
    more().find_map(|releases| releases.note.as_deref()).map(Halt::Refused).or(held.then_some(Halt::Held))
}

/// Says why, and is the way to go on. `here` of them are listed.
fn halted(app: &Tint, artist: &str, all: &Discography, browse: &Browse, halt: Halt, here: usize, width: f32) -> El {
    let on = load(artist, browse.kind, wanted(browse, here));
    match halt {
        Halt::Refused(words) => remark(app, &ALERT, words, Some(on), width),
        Halt::Held => {
            let (here, count) = far(all, browse.kind);
            let words = fill("Looked through %@ of %@.", &[&words::number(here as i64), &words::number(count.unwrap_or(here) as i64)]);
            let more = form::push(app, "page-again", "Show more", true, move |app: &mut Tint, tx: &mut Tx| app.send(tx, on.clone()));
            remark(app, &MUSIC, &words, None, width).child(more)
        }
    }
}

/// Whose releases these are, how many there are, and what they are looked through by.
fn heading(app: &Tint, artist: &str, data: &Loadable<Collection>, browse: &Browse, width: f32) -> El {
    let s = app.scale();
    let side = s.px(64.0);
    let shown = super::collection::art(app, artist);
    let known = super::known(app, artist);
    let title = data.ready().map(|page| page.title.as_str()).or(known.map(|card| card.title.as_str()));

    // The artist's portrait, grown small on the way from their page, and the way back to it.
    let portrait = match shown {
        Some(art) => picture(app, art, artist, side, side / 2.0),
        None => crate::components::cover(app, None, side, side / 2.0),
    }
    .key("releases-portrait");
    let portrait = flying(app, portrait, flight(app.browse.origin(artist).unwrap_or(PORTRAIT), artist));
    let (home, from) = (artist.to_owned(), artist.to_owned());
    let portrait = el()
        .key("releases-artist")
        .size(side, side)
        .radius(side / 2.0)
        .role("button")
        .label(title.unwrap_or_default())
        .focusable(true)
        .on_press(move |app: &mut Tint| {
            app.nav.open(&home);
        })
        .child(portrait);
    let portrait = portrait.press_scale(0.96);

    let narrow = width < s.px(620.0);
    let tools = row().gap(s.px(8.0)).center_y().child(sorting(app, artist, browse)).child(views(app));
    let name = match title {
        Some(title) => {
            let name = s.label(title, 28.0, 800.0, 0.94).role("heading").shrink().min_w(0.0).truncate().help_when_truncated(title);
            let name = name.focusable(false).link(way(title, &from, 0, title.len())).link_menu(false);
            name.on_link(|app: &mut Tint, uri: &str, _: &mut Tx| {
                app.nav.open(uri);
            })
        }
        None => ghost(s.px(220.0), s.px(24.0), s.px(8.0)),
    };
    let count = match data {
        Loadable::Idle | Loadable::Loading => ghost(s.px(84.0), s.px(9.0), s.px(4.5)),
        _ => {
            let count = data.ready().and_then(|page| count(&page.releases, browse.kind));
            let words = count.map_or_else(|| t("Discography").to_owned(), |count| words::releases(count as u64));
            s.label(words, 13.0, 400.0, 0.62)
        }
    };
    let count = row().key("releases-count").h(s.px(17.0)).center_y().child(count);
    let words = col().grow(1.0).shrink().min_w(0.0).gap(s.px(2.0)).child(row().w_full().child(name)).child(count);
    let mut top = row().key("releases-heading").w(width).gap(s.px(16.0)).center_y().child(portrait).child(words);
    let all = col().gap(s.px(18.0));
    let Some(page) = data.ready() else { return all.child(top) };
    if !narrow {
        top = top.child(tools);
    }

    // What they are narrowed down by on one side, what is looked for on the other.
    let set = |app: &mut Tint, tx: &mut Tx, kind| {
        if let Some(artist) = app.nav.current().source(app.nav.service()) {
            browse_mut(app, &artist).kind = kind;
            looked(app, tx, &artist);
        }
    };
    let kinds = switch(app, KINDS, &page.releases, ["All"; 2], browse.kind, width, set).map(|switch| row().child(switch));
    let find = finder(app, artist, browse, if narrow { width * 0.4 } else { s.px(220.0) });
    let far = row().key("releases-far").gap(s.px(8.0)).center_y().children(progress(app, &page.releases, browse));
    let below = if narrow {
        let looking = row().key("releases-looking").w(width).center_y().gap(s.px(12.0)).child(find).child(far).child(spacer());
        col().gap(s.px(12.0)).children(kinds).child(looking.child(sorting(app, artist, browse)).child(views(app)))
    } else {
        row().w(width).center_y().gap(s.px(12.0)).children(kinds).child(spacer()).child(far).child(find)
    };
    let back = artist.to_owned();
    // The artist's page is let go once enough others have been opened, and comes back with the
    // first releases alone. What they are looked through for is still there, and wants the rest.
    let below = below.key("releases-tools").on_mount(move |app: &mut Tint, tx: &mut Tx| {
        if self::browse(app, &back).is_some_and(Browse::needs_all) { looked(app, tx, &back) } else { tx.live_only() }
    });
    all.child(top).child(below)
}

/// How many releases the service says there are of a kind, or of every kind. None while it hasn't
/// said so of all of those.
fn count(all: &Discography, kind: Option<ReleaseKind>) -> Option<usize> {
    let mut kinds = ReleaseKind::ALL.into_iter().filter(|each| kind.is_none_or(|kind| kind == *each)).map(|kind| all.of(kind));
    let known = |releases: &Releases| (!releases.more || !releases.items.is_empty()).then(|| releases.total.max(releases.items.len()));
    kinds.try_fold(0, |count, releases| Some(count + known(releases)?))
}

/// How many of a kind, or of every kind, are here, and how many there are.
fn far(all: &Discography, kind: Option<ReleaseKind>) -> (usize, Option<usize>) {
    let here = ReleaseKind::ALL.into_iter().filter(|each| kind.is_none_or(|kind| kind == *each)).map(|kind| all.of(kind).items.len()).sum();
    (here, count(all, kind))
}

/// How far they have loaded, while all of them have to.
fn progress(app: &Tint, all: &Discography, browse: &Browse) -> Vec<El> {
    let s = app.scale();
    let mut kinds = ReleaseKind::ALL.into_iter().filter(|kind| browse.kind.is_none_or(|only| only == *kind)).map(|kind| all.of(kind));
    if !browse.needs_all() || !kinds.any(|releases| releases.more && releases.note.is_none() && !releases.held) {
        return Vec::new();
    }
    let mut parts = vec![waits(app).key("releases-reading").mx(s.px(6.0))];
    if let (here, Some(count)) = far(all, browse.kind) {
        let far = fill("%@ of %@", &[&words::number(here as i64), &words::number(count as i64)]);
        parts.push(s.digits(far, 12.0, 500.0, 0.6));
    }
    parts
}

fn finder(app: &Tint, artist: &str, browse: &Browse, width: f32) -> El {
    let (edited, narrowed) = (artist.to_owned(), artist.to_owned());
    form::finder(
        app,
        "releases-find",
        t("Find a release"),
        &browse.find,
        width,
        move |app: &mut Tint| &mut browse_mut(app, &edited).find,
        move |app: &mut Tint, tx: &mut Tx| looked(app, tx, &narrowed),
        |_: &mut Tint, tx: &mut Tx| tx.blur(),
    )
}

/// The order they are in, which opens a menu of the two there are.
fn sorting(app: &Tint, artist: &str, browse: &Browse) -> El {
    let artist = artist.to_owned();
    sorter(app, "releases-sort", browse.by.label(), browse.by != By::Date).on_press(move |app: &mut Tint, tx: &mut Tx| {
        let now = self::browse(app, &artist).map_or(By::Date, |browse| browse.by);
        let artist = artist.clone();
        let orders = By::ALL.map(|by| (by.label(), t(by.label())));
        tx.popup_menu(PopupMenu::picker(orders, now.label()), "releases-sort", move |app: &mut Tint, picked: Option<&str>, tx: &mut Tx| {
            let Some(by) = By::ALL.into_iter().find(|by| picked == Some(by.label())) else { return };
            browse_mut(app, &artist).by = by;
            looked(app, tx, &artist);
        });
    })
}

/// With their songs, or as covers alone.
fn views(app: &Tint) -> El {
    let s = app.scale();
    let side = s.px(28.0);
    let gap = s.px(2.0);
    let still = app.still.get();
    let plate = || el().key("releases-selection").size(side, side).radius(side / 2.0).fill(choice()).inert();
    let mut buttons = row().gap(gap).center_y();
    if !still {
        let left = if app.settings.releases_as_covers { side + gap } else { 0.0 };
        buttons = buttons.child(plate().absolute(left, 0.0).motion(snappy()));
    }
    let view = |key: &'static str, name: &'static str, glyph: &'static Icon, covers: bool| {
        let chosen = app.settings.releases_as_covers == covers;
        let view = el().key(key).size(side, side).radius(side / 2.0).center().role("button").label(t(name)).help(t(name));
        let mut view = view.focusable(true).checked(chosen);
        if chosen && still {
            let fade = Curve::tween(0.1, Easing::EASE_OUT);
            view = view.child(plate().absolute(0.0, 0.0).transition(Transition::opacity()).transition_motion(fade, fade));
        } else if !chosen {
            view = view.hover_fill(WHITE.alpha(0.08));
        }
        view.press_scale(0.93).child(s.symbol(glyph, 15.0, if chosen { 1.0 } else { 0.62 })).on_press(move |app: &mut Tint, tx: &mut Tx| {
            if tx.by_keys() {
                tx.instant();
            }
            app.settings.releases_as_covers = covers;
            let artist = app.nav.current().source(app.nav.service());
            if let Some(artist) = artist.filter(|_| covers) {
                // Covers alone want no songs.
                browse_mut(app, &artist).sight.clear();
                app.send(tx, Intent::Library(Action::Songs { artist, of: Vec::new(), again: false }));
            }
        })
    };
    let (list, covers) = (view("releases-list", "With songs", &QUEUE, false), view("releases-covers", "Covers only", &GRID, true));
    buttons.child(list).child(covers)
}

/// The listener changed how the releases are looked through, or came back to them so.
fn looked(app: &mut Tint, tx: &mut Tx, artist: &str) {
    let Some(all) = discography(app, artist) else { return };
    let Some(browse) = browse(app, artist) else { return };
    let kinds = ReleaseKind::ALL.into_iter().filter(|kind| browse.kind.is_none_or(|only| only == *kind));
    // What isn't needed any more is called off by asking for no more than is here.
    let upto = if browse.needs_all() { usize::MAX } else { browse.listed(all).0.len() };
    if kinds.into_iter().any(|kind| all.of(kind).more) {
        app.send(tx, load(artist, browse.kind, upto));
    }
}

/// What the page shows while the artist loads.
fn outline(app: &Tint, covers: bool, width: f32) -> El {
    let s = app.scale();
    if covers {
        let (columns, pitch, line) = ranks(s, ShelfKind::Covers, width);
        let line = || row().h(line).children((0..columns).map(|_| el().w(pitch).child(blank(s, ShelfKind::Covers))));
        return col().child(line()).child(line());
    }
    (0..5).fold(col().child(outlined(app, width, true)), |list, number| list.child(song_to_come(app, number, width)))
}

// MARK: As covers

fn grid(app: &Tint, artist: &str, listed: &Rc<[Place]>, more: bool, width: f32) -> El {
    let (columns, ..) = ranks(app.scale(), ShelfKind::Covers, width);
    let here = listed.len();
    // The last line is filled up with the places of what is to come.
    let count = if more { (here + 1).next_multiple_of(columns) } else { here };
    let (whose, places) = (artist.to_owned(), listed.clone());
    let art = {
        let (whose, places) = (whose.clone(), places.clone());
        move |app: &Tint, index: usize| discography(app, &whose)?.get(*places.get(index)?)?.card.art.clone()
    };
    let grid = lines(app, "releases-grid", "release-cover", ShelfKind::Covers, width, count, art, move |app: &Tint, index| {
        let release = places.get(index).and_then(|place| discography(app, &whose)?.get(*place));
        let Some(release) = release else { return blank(app.scale(), ShelfKind::Covers) };
        let (words, card, play) = (under(release, false), format!("release-cover-{index}"), format!("release-cover-play-{index}"));
        saying(app, &release.card, Some(words), ShelfKind::Covers, card, play)
    });
    let whose = artist.to_owned();
    grid.on_visible_rows(move |app: &mut Tint, seen: Range<usize>| seen.end * columns > here && next(app, &whose, here))
}

/// Asks for the releases after the `here` that are listed, as far as this way of looking at them goes.
fn next(app: &mut Tint, artist: &str, here: usize) -> bool {
    let kind = browse(app, artist).filter(|browse| !browse.needs_all()).map(|browse| browse.kind);
    // With all of them wanted, they are on their way.
    kind.is_some_and(|kind| ask(app, artist, kind, here))
}

// MARK: With their songs

/// A release in the list: how many rows stand above it, and what stands under its cover.
struct Block {
    release: Place,
    first: usize,
    songs: usize,
    /// They couldn't be had, and one row says so.
    refused: bool,
}

impl Block {
    fn rows(&self) -> usize {
        1 + if self.refused { 1 } else { self.songs }
    }
}

/// What the row at a place of the list is.
enum Row<'a> {
    Head(&'a Block),
    Song(&'a Block, usize),
    Refused(&'a Block),
    /// The next release is on its way.
    Next,
}

fn at(blocks: &[Block], index: usize) -> Row<'_> {
    let begun = &blocks[..blocks.partition_point(|block| block.first <= index)];
    let Some(block) = begun.last().filter(|block| index < block.first + block.rows()) else { return Row::Next };
    match index - block.first {
        0 => Row::Head(block),
        _ if block.refused => Row::Refused(block),
        song => Row::Song(block, song - 1),
    }
}

/// How tall the head of a release is: the first one stands right under the page's own.
fn head_height(s: Scale, first: bool) -> f32 {
    s.px(COVER) + s.px(UNDER) + if first { 0.0 } else { s.px(OVER) }
}

/// The releases one under another, each with its songs. Every song is a row of this one list and
/// not of its album's, so that five discs of outtakes cost what a single does when they pass by.
/// With `more` to come there is a place for the next.
fn list(app: &Tint, artist: &str, all: &Discography, listed: &Rc<[Place]>, more: bool, width: f32) -> El {
    let s = app.scale();
    let mut rows = 0;
    let mut stamp = DefaultHasher::new();
    let blocks: Rc<[Block]> = listed
        .iter()
        .filter_map(|place| Some((*place, all.get(*place)?)))
        .map(|(place, release)| {
            let (songs, refused) = match app.library.collection(&release.card.uri) {
                Loadable::Ready(album) => (album.entries.len(), false),
                Loadable::Failed(_) => (0, true),
                Loadable::Idle | Loadable::Loading => (release.songs, false),
            };
            let block = Block { release: place, first: rows, songs, refused };
            rows += block.rows();
            (songs, refused).hash(&mut stamp);
            block
        })
        .collect();
    // A row's key and height are the same for as long as these are.
    let look = browse(app, artist).map(|browse| (browse.kind, browse.by, browse.find.text.clone()));
    let kind = look.as_ref().and_then(|look| look.0.map(|kind| kind as u8));
    let version = (all.revision, kind, look.map(|look| (look.1 == By::Name, look.2)), stamp.finish());
    let (keys, tall, drawn, seen_of) = (blocks.clone(), blocks.clone(), blocks.clone(), blocks);
    let (named, whose, sight) = (artist.to_owned(), artist.to_owned(), artist.to_owned());
    let list = col().key("releases").w(width).growth(GrowthSpec::default()).virtual_rows(
        rows + usize::from(more),
        s.px(ALBUM_ROW),
        move |app: &Tint, index| {
            let release = |block: &Block| discography(app, &named).and_then(|all| all.get(block.release));
            let name = |block: &Block| release(block).map_or("gone", |release| release.card.uri.as_str());
            match at(&keys, index) {
                Row::Head(block) => head_key(name(block)).into(),
                Row::Song(block, song) => song_key(name(block), song).into(),
                Row::Refused(block) => format!("{}-refused", head_key(name(block))).into(),
                Row::Next => "release-next".into(),
            }
        },
        move |app: &Tint, index| {
            let release = |block: &Block| discography(app, &whose).and_then(|all| all.get(block.release));
            match at(&drawn, index) {
                Row::Head(block) => release(block).map(|release| head(app, release, block.first == 0, width)),
                Row::Song(block, song) => release(block).map(|release| match app.library.collection(&release.card.uri) {
                    Loadable::Ready(_) => track_row(app, song_key(&release.card.uri, song), &release.card.uri, song, song, width),
                    _ => song_to_come(app, song, width),
                }),
                Row::Refused(block) => release(block).map(|release| refused(app, &whose, release, width)),
                Row::Next => Some(outlined(app, width, drawn.is_empty())),
            }
            .unwrap_or_else(el)
        },
    );
    let list = list.virtual_rows_version(&version).virtual_row_heights_version((&version, width.to_bits()));
    list.virtual_row_heights(move |app: &Tint, index| {
        let s = app.scale();
        match at(&tall, index) {
            Row::Head(block) => head_height(s, block.first == 0),
            Row::Song(..) => s.px(ALBUM_ROW),
            Row::Refused(_) => s.px(REFUSED),
            Row::Next => head_height(s, tall.is_empty()),
        }
    })
    // A release over what is being read may turn out to have fewer songs than was said.
    .scroll_anchor_off_top()
    .on_mount({
        let artist = artist.to_owned();
        move |app: &mut Tint, tx: &mut Tx| {
            // Come back to, the page asks for the songs in sight as if it were new.
            browse_mut(app, &artist).sight.clear();
            tx.live_only();
        }
    })
    .on_visible_rows(move |app: &mut Tint, seen| look_at(app, &sight, &seen_of, seen))
}

fn head_key(uri: &str) -> String {
    format!("release-{uri}")
}

fn song_key(uri: &str, song: usize) -> String {
    format!("release-{uri}-{song}")
}

/// These rows are in sight: their releases' songs are wanted, and near the end the next releases.
fn look_at(app: &mut Tint, artist: &str, blocks: &[Block], seen: Range<usize>) -> bool {
    let from = blocks.partition_point(|block| block.first + block.rows() <= seen.start);
    let to = blocks.partition_point(|block| block.first < seen.end);
    let all = discography(app, artist);
    let sight: Vec<String> = blocks[from..to].iter().filter_map(|block| Some(all?.get(block.release)?.card.uri.clone())).collect();
    let mut news = false;
    if browse(app, artist).is_none_or(|browse| browse.sight != sight) {
        browse_mut(app, artist).sight.clone_from(&sight);
        app.send_at(app.now, Intent::Library(Action::Songs { artist: artist.to_owned(), of: sight, again: false }));
        news = true;
    }
    if to + AHEAD > blocks.len() {
        news |= next(app, artist, blocks.len());
    }
    news
}

/// The cover of a release and what it is, over its songs. The cover and the title lead to its page.
fn head(app: &Tint, release: &Release, first: bool, width: f32) -> El {
    let s = app.scale();
    let uri = &release.card.uri;
    let key = head_key(uri);
    let side = s.px(COVER);
    let source = format!("{:?} {key}", app.nav.current());
    let art = picture(app, release.card.art.as_ref(), uri, side, s.px(8.0)).key(format!("{key}-cover"));
    let art = flying(app, art, flight(&source, uri));
    let opens = |source: String| {
        let uri = uri.clone();
        move |app: &mut Tint| open(app, &uri, &source)
    };
    let art = el().size(side, side).group_scale(1.02).child(art);
    let cover = el()
        .key(format!("{key}-open"))
        .size(side, side)
        .radius(s.px(8.0))
        .hover_group()
        .role("button")
        .label(release.card.title.clone())
        .focusable(true)
        .on_press(opens(source.clone()))
        .child(art);
    let cover = leads(cover, uri).press_scale(0.97);

    let room = width - side - s.px(22.0);
    let (name, size, weight, lines) = (&release.card.title, 24.0, 800.0, 2);
    let title = s.lines(name, size, weight, 0.94, room, lines).focusable(false).link_menu(false);
    let title = title.link(way(name, uri, 0, s.end_of(name, size, weight, room, lines)));
    let title = title.on_link(move |app: &mut Tint, uri: &str, _: &mut Tx| open(app, uri, &source));
    let songs = if release.songs == 0 { String::new() } else { words::songs(release.songs as u64) };
    let facts = [t(release.noun()).to_owned(), release.year().to_owned(), songs];
    let facts = facts.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" · ");

    let shuffle = format!("{key}-shuffle");
    let (shuffled, own) = (uri.clone(), shuffle.clone());
    let round = el().key(shuffle.clone()).size(s.px(36.0), s.px(36.0)).center().radius(s.px(18.0)).hover_fill(WHITE.alpha(0.09));
    let round = round.role("button").label(t("Shuffle")).help(t("Shuffle")).focusable(true);
    let round = round.child(answering(app, &shuffle, KICK, s.symbol(&SHUFFLE, 18.0, 0.78))).on_press(move |app: &mut Tint, tx: &mut Tx| {
        app.answer(tx, &own);
        app.send(tx, Intent::Play(Play::Context { uri: shuffled.clone(), shuffled: true }));
    });
    let start = play(app, format!("{key}-play"), &release.card, s.px(38.0));
    let buttons = row().gap(s.px(8.0)).center_y().mt(s.px(14.0)).child(start).child(round.press_scale(0.93));

    // As tall as the cover and no taller: the buttons stand on its lower edge.
    let facts = s.label(facts, 12.5, 500.0, 0.68).mt(s.px(5.0)).truncate();
    let words = col().self_start().w(room).min_h(side).child(spacer()).child(title.w_full()).child(facts).child(buttons);
    let menu = uri.clone();
    row()
        .key(key)
        .h(head_height(s, first))
        .w(width)
        .pt(if first { 0.0 } else { s.px(OVER) })
        .gap(s.px(22.0))
        .on_secondary_press(move |app: &mut Tint, press, tx: &mut Tx| answers(app, tx, &menu, press))
        .child(cover)
        .child(words)
}

/// What a release says in place of its songs when they couldn't be had.
fn refused(app: &Tint, artist: &str, release: &Release, width: f32) -> El {
    let uri = &release.card.uri;
    let words = match app.library.collection(uri) {
        Loadable::Failed(words) => words.as_str(),
        _ => "",
    };
    let again = Intent::Library(Action::Songs { artist: artist.to_owned(), of: vec![uri.clone()], again: true });
    let s = app.scale();
    row().h(s.px(REFUSED)).pt(s.px(4.0)).child(remark_on(app, &head_key(uri), &ALERT, words, Some(again), width))
}

/// The place of a release that is on its way.
fn outlined(app: &Tint, width: f32, first: bool) -> El {
    let s = app.scale();
    let side = s.px(COVER);
    let words = col().gap(s.px(10.0)).child(ghost(s.px(230.0), s.px(22.0), s.px(8.0))).child(ghost(s.px(150.0), s.px(10.0), s.px(5.0)));
    let place = row().w(width).h(head_height(s, first)).pt(if first { 0.0 } else { s.px(OVER) }).gap(s.px(22.0));
    place.child(ghost(side, side, s.px(8.0))).child(col().h(side).justify_center().child(words))
}

/// The place of a song that is on its way.
fn song_to_come(app: &Tint, number: usize, width: f32) -> El {
    let s = app.scale();
    // Names are of different lengths, and the same one every time this is drawn.
    let long = [168.0, 124.0, 210.0, 146.0, 190.0][number % 5];
    let words = col().gap(s.px(7.0)).child(ghost(s.px(long), s.px(9.0), s.px(4.5))).child(ghost(s.px(long * 0.55), s.px(8.0), s.px(4.0)));
    row().size(width, s.px(ALBUM_ROW)).center_y().pl(s.px(40.0)).child(words)
}

/// Every way there is to look an artist's releases through, for the tests that draw them all.
#[cfg(test)]
pub(super) fn every_look() -> Vec<Browse> {
    let mut looks = Vec::new();
    for kind in [None].into_iter().chain(ReleaseKind::ALL.map(Some)) {
        for by in By::ALL {
            for find in ["", "rain", "no such record"] {
                // Twice each: with their songs and as covers.
                looks.extend((0..2).map(|_| Browse { shelf: kind, kind, by, find: TextEdit::new(find), ..Browse::default() }));
            }
        }
    }
    looks
}

/// Builds each row that the list of these releases can have. The list builds a row when it is laid
/// out, and a test that asks for its words lays nothing out.
#[cfg(test)]
pub(super) fn every_row(app: &Tint, artist: &str) {
    let all = discography(app, artist).expect("the artist is here");
    for release in all.all() {
        drop((under(release, false), under(release, true)));
        drop((head(app, release, true, 800.0), refused(app, artist, release, 800.0)));
    }
    // A narrow page has shorter names for them.
    for name in ReleaseKind::ALL.into_iter().flat_map(names).chain(["Popular"]) {
        t(name);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Card;
    use ReleaseKind::{Album, Compilation, Single};

    fn release(kind: ReleaseKind, date: &str, title: &str, by: &str) -> Release {
        let card = Card { uri: format!("spotify:album:{title}"), title: title.into(), subtitle: Some(by.into()), art: None };
        Release { card, kind, date: date.into(), songs: 1 }
    }

    fn put_out(kind: ReleaseKind, more: bool, named: &[(&str, &str)]) -> Releases {
        let items: Vec<Release> = named.iter().map(|(date, title)| release(kind, date, title, "Björk")).collect();
        Releases { total: items.len() + if more { 30 } else { 0 }, items, more, ..Releases::default() }
    }

    fn all() -> Discography {
        Discography {
            kinds: [
                put_out(Album, false, &[("2022", "Fossora"), ("2015", "Vulnicura"), ("1995", "Post")]),
                put_out(Single, true, &[("2023", "Oral"), ("2017", "Árbol 10"), ("2016", "arbol 2")]),
                Releases::default(),
            ],
            popular: Vec::new(),
            revision: 1,
        }
    }

    fn titles(browse: &Browse, all: &Discography) -> (Vec<String>, Option<ReleaseKind>) {
        let (listed, waits) = browse.listed(all);
        (listed.iter().map(|place| all.get(*place).unwrap().card.title.clone()).collect(), waits)
    }

    /// By their day, the list ends where a single still to come may be newer. Looked through for
    /// a name or sorted by one, everything that is here is listed, and the rest is waited for.
    #[test]
    fn releases_are_found_by_name_and_sorted_by_it_among_all_that_is_here() {
        let (mut browse, mut all) = (Browse::default(), all());
        assert_eq!(titles(&browse, &all), (["Oral", "Fossora", "Árbol 10", "arbol 2"].map(String::from).into(), Some(Single)));
        assert!(!browse.needs_all());

        // Small letters, no accents, and the makers' names count as well.
        browse.find = TextEdit::new(" ARBOL ");
        assert!(browse.needs_all());
        assert_eq!(titles(&browse, &all), (["Árbol 10", "arbol 2"].map(String::from).into(), Some(Single)));
        browse.find = TextEdit::new("bjork");
        assert_eq!(titles(&browse, &all).0.len(), 6);
        browse.find = TextEdit::new("no such record");
        assert_eq!(titles(&browse, &all), (Vec::new(), Some(Single)));

        // By name, as people count: the second before the tenth.
        browse = Browse { by: By::Name, ..Browse::default() };
        assert_eq!(titles(&browse, &all).0, ["arbol 2", "Árbol 10", "Fossora", "Oral", "Post", "Vulnicura"]);
        browse.kind = Some(Album);
        assert_eq!(titles(&browse, &all), (["Fossora", "Post", "Vulnicura"].map(String::from).into(), None));

        // Worked out once, and again when more has come.
        browse.kind = None;
        let (before, again) = (browse.listed(&all).0, browse.listed(&all).0);
        assert!(Rc::ptr_eq(&before, &again));
        all.kinds[Single as usize].items.push(release(Single, "1993", "Human Behaviour", "Björk"));
        all.revision += 1;
        assert_eq!(titles(&browse, &all).0[3], "Human Behaviour");
    }

    /// One list out of releases with one song, with none yet, with a refusal, and what comes next.
    #[test]
    fn every_row_of_the_list_belongs_to_its_release() {
        let mut first = 0;
        let blocks: Vec<Block> = [(2, false), (0, false), (0, true), (1, false)]
            .into_iter()
            .enumerate()
            .map(|(place, (songs, refused))| {
                let block = Block { release: (Album, place), first, songs, refused };
                first += block.rows();
                block
            })
            .collect();
        let row = |index| match at(&blocks, index) {
            Row::Head(block) => format!("{} head", block.release.1),
            Row::Song(block, song) => format!("{} song {song}", block.release.1),
            Row::Refused(block) => format!("{} refused", block.release.1),
            Row::Next => "next".into(),
        };
        let rows: Vec<String> = (0..first + 1).map(row).collect();
        assert_eq!(rows, ["0 head", "0 song 0", "0 song 1", "1 head", "2 head", "2 refused", "3 head", "3 song 0", "next"]);
        assert!(matches!(at(&[], 0), Row::Next));
    }

    #[test]
    fn a_kind_is_offered_only_where_there_is_something_of_it() {
        let mut all = all();
        assert_eq!([Album, Single, Compilation].map(|kind| has(&all, kind)), [true, true, false]);
        // Nothing was ever chosen, and nobody knows what this artist is known for: their albums then.
        assert_eq!(shelved(&all, None), Some(Album));
        all.popular = vec![all.kinds[1].items[0].clone()];
        assert_eq!([None, Some(Single), Some(Compilation)].map(|wanted| shelved(&all, wanted)), [None, Some(Single), None]);
        // Singles and nothing else: there is nothing to choose from.
        all.kinds[Album as usize] = Releases::default();
        assert_eq!([None, Some(Album)].map(|wanted| shelved(&all, wanted)), [Some(Single); 2]);
    }

    #[test]
    fn how_many_there_are_is_said_once_every_kind_has_answered() {
        let mut all = all();
        assert_eq!([None, Some(Album), Some(Single)].map(|kind| count(&all, kind)), [Some(36), Some(3), Some(33)]);
        // The singles couldn't be had at all.
        all.kinds[Single as usize] = Releases { more: true, note: Some("Refused.".into()), ..Releases::default() };
        assert_eq!([None, Some(Album), Some(Single)].map(|kind| count(&all, kind)), [None, Some(3), None]);
        // More came than was promised.
        all.kinds[Album as usize].total = 1;
        assert_eq!(count(&all, Some(Album)), Some(3));
    }

    /// The listener asks again after a refusal, and scrolling past it doesn't.
    #[test]
    fn a_list_says_why_it_goes_no_further_only_where_that_is_the_end_of_it() {
        let mut all = all();
        all.kinds[Single as usize].note = Some("Refused.".into());
        let halt = |all: &Discography, browse: &Browse| halt(all, browse, browse.listed(all).1).map(|halt| format!("{halt:?}"));
        let refused = Some(r#"Refused("Refused.")"#.to_owned());
        assert_eq!(halt(&all, &Browse::default()), refused);
        assert_eq!(halt(&all, &Browse { kind: Some(Album), ..Browse::default() }), None);
        assert_eq!(halt(&all, &Browse { kind: Some(Album), by: By::Name, ..Browse::default() }), None);
        assert_eq!(halt(&all, &Browse { find: TextEdit::new("post"), ..Browse::default() }), refused);

        // Three hundred singles have been looked through for a name, and the compilations still are.
        all.kinds[Single as usize] = Releases { held: true, note: None, ..all.kinds[Single as usize].clone() };
        all.kinds[Compilation as usize].more = true;
        let find = |kind| Browse { kind, find: TextEdit::new("post"), ..Browse::default() };
        assert_eq!((halt(&all, &find(None)), halt(&all, &find(Some(Single)))), (None, Some("Held".into())));
        all.kinds[Compilation as usize].more = false;
        assert_eq!((halt(&all, &find(None)), far(&all, None)), (Some("Held".into()), (6, Some(36))));
        // By their day the next ones come as they are looked at.
        assert_eq!(halt(&all, &Browse::default()), None);
    }
}
