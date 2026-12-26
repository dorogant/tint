//! The first run (`OnboardingView` on the Mac): what stands in the library's place until there is
//! an account to show. It asks one thing at a time, with one thing to press: where the music is,
//! then the sign-in, and then the library opens by itself. Playing on this computer comes later,
//! when it is needed, and is set up in the same place and the same way.
//!
//! One thing on the page is made of liquid metal: what to press next. Rings leave it for as long
//! as Tint waits for the browser or the player.

use crate::app::{Intent, State, Tint};
use crate::backdrop::band::Of;
use crate::backdrop::tiles::Cast;
use crate::components::{coin, swapped};
use crate::form::{self, push};
use crate::fx;
use crate::icons::{ALERT, CLOSE, FORWARD, SCREEN};
use crate::library::gleam;
use crate::model::{Account, Link, Secret, Stage};
use crate::navigation::{Arrival, Route, Service, Surface};
use crate::player::Notice;
use crate::preferences::{choose, is_client_id};
use crate::theme::{BLACK, SECONDARY, TERTIARY, TROUBLE, WHITE, accent, accent_hex, hairline, ink, smooth};
use crate::words::{fill, relay, t};
use rune::{Align, Color, El, Live, Spring, TextEdit, TextStyle, Transition, Tx, WakeKey, col, el, icon, row, text};
use std::cell::Cell;

/// The page's scroll view.
pub(crate) const PAGE: &str = "page:welcome";
/// What is said of an account that isn't among those Spotify lets in through a developer app, and of an app whose
/// owner has let Premium go. Spotify signs them in all the same, and then answers nothing.
pub const NOT_LISTED: &str = "Spotify doesn't let this account in yet. Ask the app's owner to add your email under User Management.";
pub const OWNER_WITHOUT_PREMIUM: &str = "Spotify doesn't let this app in. Its owner needs Spotify Premium.";
/// How long "Copied" stands in for the button's words, in seconds, as on the Mac.
const COPIED: f64 = 1.5;
const COPIED_WAKE: WakeKey = WakeKey::new(0x7469_6e74_0008);

/// What the page asks, one of them at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Where the music is.
    Where,
    /// A developer app of the listener's own: made on Spotify's site, given Tint's address, and
    /// its Client ID brought back.
    Make,
    Address,
    Client,
    /// What Spotify said no with, and whether to try again.
    Refused,
    /// The browser has the listener.
    Browser,
    Opening,
    /// Whether Spotify's player is on this computer is being found out.
    Look,
    /// The three parts of playing here: the player, its key, and Tint picked in Spotify's own menu.
    Player,
    Key,
    Device,
}

impl Ask {
    /// Which of three it is, for those that come in threes.
    fn part(self) -> Option<usize> {
        match self {
            Ask::Make | Ask::Player => Some(1),
            Ask::Address | Ask::Key => Some(2),
            Ask::Client | Ask::Device => Some(3),
            _ => None,
        }
    }
}

/// What the page keeps between view builds.
pub struct Welcome {
    /// How far the listener is with an app of their own: `Make`, `Address` or `Client`.
    pub own_app: Option<Ask>,
    /// Playing on this computer is being set up.
    pub here: bool,
    /// The page that is set up over, and how often the search had been asked for by then: with another page, or
    /// another search, they have gone on.
    over: Option<(Route, u64)>,
    /// Nobody was signed in when anyone last looked.
    up: bool,
    /// What the last sign-in was refused with has been read, and they went back.
    read: bool,
    /// Whether the player is here is known by now. Looked for again, nothing on the page changes.
    looked: bool,
    /// Spotify's page with the player, or with the key, has been opened: the next thing is to come back with it.
    pub fetched: Option<Ask>,
    /// The key the player was refused with is to be typed over.
    another: bool,
    /// With all of it there, playing here was asked for.
    begun: bool,
    /// The player that is too old to be started. Another in its place is tried by itself.
    old: Option<String>,
    /// A Client ID and a Soloist key as they are typed. Emptied once used and when the page goes.
    client: TextEdit,
    key: TextEdit,
    /// When the address was copied, on the app clock.
    copied: Option<f64>,
    /// What was asked at the last look.
    asked: Option<Ask>,
    doors: Doors,
}

/// The two services to choose from: the one the pointer is on opens wider, and the other steps back.
struct Doors {
    wide: [Live<f32>; 2],
    /// What the two share, and which is open.
    room: Cell<f32>,
    open: Cell<Option<usize>>,
}

/// The share of the open one, and of the other.
const OPENS: [f32; 2] = [0.56, 0.44];

impl Default for Doors {
    fn default() -> Doors {
        Doors { wide: [Live::new(0.0), Live::new(0.0)], room: Cell::default(), open: Cell::default() }
    }
}

impl Doors {
    fn widths(&self) -> [f32; 2] {
        let room = self.room.get();
        [0, 1].map(|door| self.open.get().map_or(0.5, |open| OPENS[usize::from(open != door)]) * room)
    }

    /// The two have `room` points. When that changes they are at once as wide as it makes them.
    fn stand_in(&self, room: f32) {
        if self.room.replace(room) != room {
            self.wide.iter().zip(self.widths()).for_each(|(wide, width)| _ = wide.snap(width));
        }
    }

    /// They have come: a pointer that was on one when they went didn't leave it.
    fn close(&self) {
        self.open.set(None);
        self.wide.iter().zip(self.widths()).for_each(|(wide, width)| _ = wide.snap(width));
    }

    fn is_over(&self, door: usize, over: bool) {
        // From one to the other it may have come before it is gone.
        if over || self.open.get() == Some(door) {
            self.open.set(over.then_some(door));
            self.wide.iter().zip(self.widths()).for_each(|(wide, width)| _ = wide.set(width));
        }
    }
}

impl Default for Welcome {
    fn default() -> Welcome {
        Welcome {
            own_app: None,
            here: false,
            over: None,
            up: false,
            read: false,
            looked: false,
            fetched: None,
            another: false,
            begun: false,
            old: None,
            client: TextEdit::new(""),
            key: TextEdit::new("").secure(),
            copied: None,
            asked: None,
            doors: Doors::default(),
        }
    }
}

/// Whether the page stands in the library's place.
pub(crate) fn shows(app: &State) -> bool {
    match app.library.account {
        Some(Account::SignedOut(_) | Account::Authorizing | Account::Restoring) => true,
        Some(Account::Connected) | None => app.welcome.here,
    }
}

/// What the page asks now. None while the program has just started and finds out whether somebody
/// is signed in: it is a moment, too short for a welcome they may not need or for the outline of a
/// library they may not have, and the page is empty for it.
pub fn ask(app: &State) -> Option<Ask> {
    let page = &app.welcome;
    match &app.library.account {
        Some(Account::Restoring) => page.up.then_some(Ask::Opening),
        Some(Account::Authorizing) => Some(Ask::Browser),
        Some(Account::SignedOut(refused)) => Some(match page.own_app {
            Some(ask) => ask,
            None if refused.is_some() && !page.read => Ask::Refused,
            None => Ask::Where,
        }),
        Some(Account::Connected) | None => page.here.then(|| part(app)),
    }
}

/// Which part of playing here comes next. Those before it are there.
fn part(app: &State) -> Ask {
    let engine = &app.engine;
    match engine.stage {
        _ if app.welcome.another => Ask::Key,
        Stage::Expired => Ask::Player,
        Stage::Starting | Stage::Pairing(_) | Stage::Ready | Stage::Failed(_) => Ask::Device,
        _ if engine.found.is_none() && !app.welcome.looked => Ask::Look,
        _ if engine.found.is_none() => Ask::Player,
        Stage::NoKey => Ask::Key,
        _ if !engine.has_key => Ask::Key,
        _ => Ask::Device,
    }
}

/// Follows the account and the player at the start of a frame. True when the page changed.
pub(crate) fn follow(app: &mut Tint, now: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    match app.library.account {
        Some(Account::SignedOut(_)) if !app.welcome.up => {
            app.welcome = Welcome { up: true, own_app: app.welcome.own_app, ..Welcome::default() };
            changed = true;
        }
        Some(Account::SignedOut(_)) => {}
        // What comes of this one hasn't been read.
        Some(Account::Authorizing | Account::Restoring) => app.welcome.read = false,
        // The library opens by itself.
        Some(Account::Connected) | None if app.welcome.up => {
            app.welcome = Welcome::default();
            changed = true;
        }
        Some(Account::Connected) | None => {}
    }
    changed |= set_forth(app, now);
    if app.welcome.copied.is_some_and(|at| now - at >= COPIED) {
        app.welcome.copied = None;
        changed = true;
    }
    let ask = ask(app);
    if app.welcome.asked != ask {
        // It was the browser or the player that brought it, and it is meant to be seen coming.
        if app.welcome.asked.is_some() && ask.is_some() {
            tx.animated();
        }
        app.welcome.asked = ask;
        changed = true;
        tx.scroll_to_instant(PAGE, 0.0, 0.0);
        listen(ask, tx);
    }
    changed
}

/// Gives the keyboard to the field of what is asked for. That is on the clipboard mostly, and can be
/// pasted without a press.
fn listen(ask: Option<Ask>, tx: &mut Tx) {
    match ask {
        Some(Ask::Client) => tx.focus("welcome-client", false),
        Some(Ask::Key) => tx.focus("welcome-key", false),
        _ => {}
    }
}

/// Goes on with playing here as its parts turn up.
fn set_forth(app: &mut Tint, now: f64) -> bool {
    // Whoever has played here once knows where it is.
    let plays = app.engine.stage == Stage::Ready;
    let offered = plays && std::mem::take(&mut app.settings.offers_here);
    if !app.welcome.here {
        return offered;
    }
    if plays {
        app.welcome = Welcome::default();
        app.say(t("Songs play here."), false);
        return true;
    }
    // Whatever they choose elsewhere is a way on, Home included, which may be the page they are on already, and so
    // is a search. And playing here can be called off among the devices.
    let gone = app.nav.current() == &Route::Stats || app.welcome.over.as_ref().is_some_and(|over| *over != beneath(app));
    let elsewhere = gone || app.nav.arrival() == Arrival::Fresh || app.nav.service() != Service::Spotify;
    if elsewhere || (app.welcome.begun && !app.settings.plays_here) {
        app.welcome = Welcome::default();
        return true;
    }
    let looked = app.welcome.looked;
    app.welcome.looked |= !app.engine.looking;
    let there = app.engine.found.is_some() && app.engine.has_key;
    if there && app.engine.stage == Stage::Off && !app.welcome.begun {
        app.welcome.begun = true;
        app.send_at(now, Intent::PlayHere(true));
        return true;
    }
    if app.engine.stage == Stage::Expired && app.welcome.old != app.engine.found {
        let found = app.engine.found.clone();
        let newer = found.is_some();
        if std::mem::replace(&mut app.welcome.old, found).is_some() && newer {
            app.send_at(now, Intent::Reconnect);
            return true;
        }
    }
    looked != app.welcome.looked
}

/// The window is in front again. What was installed meanwhile is found without being asked for, and what
/// was copied can be pasted at once, unless they were typing somewhere else.
pub(crate) fn came_back(app: &mut Tint, tx: &mut Tx) {
    let ask = ask(app);
    if ask == Some(Ask::Player) && !app.engine.installing {
        app.send(tx, Intent::FindEngine);
    }
    if app.preferences.open.is_none() && tx.focused().is_none_or(|key| key.starts_with("welcome")) {
        listen(ask, tx);
    }
}

// MARK: What a press does

/// Opens the page to set up playing on this computer, over whatever the listener was at.
pub fn set_up(app: &mut Tint, tx: &mut Tx) {
    open(app);
    // It said that there is nothing to play on, and this is the answer.
    if matches!(app.player.notice, Some(Notice::Message(_))) {
        app.send(tx, Intent::DismissNotice);
    }
    look(app, tx);
}

/// Looks for Spotify's player for somebody who asks for it. Where the last one was too old to be started, another may
/// have come in its place since, and what is there is tried.
pub(crate) fn look(app: &mut Tint, tx: &mut Tx) {
    app.send(tx, Intent::FindEngine);
    if app.engine.stage == Stage::Expired {
        app.send(tx, Intent::Reconnect);
    }
}

/// The page itself, in the place of the library's.
pub fn open(app: &mut State) {
    app.toolbar.close();
    app.nav.show(Surface::Library);
    app.nav.show_service(Service::Spotify);
    if app.nav.current() == &Route::Stats {
        app.nav.select(Route::Home);
    }
    // What they choose in the sidebar next is told by its fresh arrival, Home included.
    app.nav.rest();
    app.welcome = Welcome { here: true, over: Some(beneath(app)), asked: app.welcome.asked, ..Welcome::default() };
}

fn beneath(app: &State) -> (Route, u64) {
    (app.nav.current().clone(), app.nav.search_focus_request())
}

/// The page to set up playing here is what they look at. Back leads from it to the one it lies over.
pub(crate) fn lies_over(app: &State) -> bool {
    let library = app.nav.surface() == Surface::Library && app.nav.service() == Service::Spotify;
    app.welcome.here && library && matches!(app.library.account, Some(Account::Connected) | None)
}

/// Puts that page away, for whoever has gone on. What was set up stays, and playing here with it.
pub(crate) fn step_aside(app: &mut State) {
    if app.welcome.here {
        app.welcome = Welcome::default();
    }
}

/// Playing here is left for another day, also when it waits to be picked by now. Whoever played here
/// before and has to renew the player goes on doing so.
fn not_now(app: &mut Tint, tx: &mut Tx) {
    if app.welcome.begun && app.settings.plays_here {
        app.send(tx, Intent::PlayHere(false));
    }
    app.welcome = Welcome::default();
}

fn typed(edit: &TextEdit) -> &str {
    edit.text.trim()
}

/// Signs in through the app there is.
fn connect(app: &mut Tint, tx: &mut Tx) {
    // Return in the Client ID's field asks too, and the browser may have it already.
    if app.developer.id.is_none() || !matches!(app.library.account, Some(Account::SignedOut(_))) {
        return;
    }
    app.ripple(tx, "welcome-coin");
    app.send(tx, Intent::GrantConnect);
}

fn choose_spotify(app: &mut Tint, tx: &mut Tx) {
    // Spotify lets nobody sign in through an app but its owner and the people they add, so a copy of Tint
    // may have none in it.
    if app.developer.id.is_none() { use_own_app(app) } else { connect(app, tx) }
}

/// To the first of its three parts, or to the last for somebody who has one already.
fn use_own_app(app: &mut Tint) {
    let kept = app.settings.client_id.clone().unwrap_or_default();
    app.welcome.own_app = Some(if kept.is_empty() { Ask::Make } else { Ask::Client });
    app.welcome.client = TextEdit::new(kept);
    // What was refused went through another app.
    app.welcome.read = true;
}

fn go_back(app: &mut Tint, _: &mut Tx) {
    app.welcome.own_app = match app.welcome.own_app {
        Some(Ask::Client) => Some(Ask::Address),
        Some(Ask::Address) => Some(Ask::Make),
        _ => None,
    };
    app.welcome.read = true;
}

/// Signs in through the app whose Client ID was typed.
fn connect_own(app: &mut Tint, tx: &mut Tx) {
    let typed = typed(&app.welcome.client).to_ascii_lowercase();
    if !is_client_id(&typed) {
        return;
    }
    if app.developer.id.as_ref() != Some(&typed) {
        app.send(tx, Intent::ClientId(Some(typed)));
    }
    connect(app, tx);
}

/// Takes a Client ID that came whole, and what goes with it. False for anything else.
fn take_client(app: &mut Tint, pasted: &str, tx: &mut Tx) -> bool {
    let whole = is_client_id(pasted.trim());
    if whole {
        app.welcome.client = TextEdit::new(pasted.trim());
        connect_own(app, tx);
    }
    whole
}

fn save_key(app: &mut Tint, tx: &mut Tx) {
    let key = typed(&app.welcome.key).to_owned();
    if key.is_empty() {
        return;
    }
    app.welcome.key = TextEdit::new("").secure();
    (app.welcome.another, app.welcome.begun) = (false, true);
    app.ripple(tx, "welcome-coin");
    app.send(tx, Intent::SoloistKey(Some(Secret(key))));
}

/// The same of a key. Spotify doesn't say what one looks like: a long word is taken for one.
fn take_key(app: &mut Tint, pasted: &str, tx: &mut Tx) -> bool {
    let key = pasted.trim();
    let whole = key.len() >= 16 && !key.contains(char::is_whitespace);
    if whole {
        app.welcome.key = TextEdit::new(key).secure();
        save_key(app, tx);
    }
    whole
}

type Take = fn(&mut Tint, &str, &mut Tx) -> bool;

/// The button that pastes. What isn't taken whole stands in the field, to be seen for what it is.
fn paste(tx: &mut Tx, field: fn(&mut Tint) -> &mut TextEdit, take: Take) {
    tx.read_clipboard(move |app: &mut Tint, content, tx| {
        let pasted = content.text().trim();
        if pasted.is_empty() {
            app.say(t("There is nothing to paste yet."), true);
        } else if !take(app, pasted, tx) {
            let field = field(app);
            field.set_selection(0, field.text.len());
            field.paste(pasted);
        }
    });
}

// MARK: The page

/// How wide the page is at most, in Compact points, and how wide its words and its field are.
const WIDE: f32 = 620.0;
const WORDS: f32 = 460.0;
const FIELD: f32 = 380.0;
/// With less of the page in sight than this, everything on it stands closer together: in the
/// smallest window at the largest size the button was under the bar.
const LOW: f32 = 400.0;
/// The face of liquid metal, and the room its rings have before they reach a word.
const COIN: f32 = 56.0;
const RINGS: f32 = 16.0;

/// What one screen is made of, from its top to its foot. All but the title can be missing.
#[derive(Default)]
struct Sheet {
    over: Option<El>,
    title: String,
    words: Option<String>,
    trouble: Option<String>,
    middle: Option<El>,
    main: Option<El>,
    /// Ways that aren't the one most take.
    quiet: Vec<El>,
}

/// `width` is the content's, `height` all the page has, with the `under` points of it that the bar covers.
pub(crate) fn page(app: &Tint, width: f32, height: f32, under: f32) -> El {
    let Some(ask) = ask(app) else { return el() };
    let s = app.scale();
    let room = height - under - s.gutter * 2.0;
    let low = room < s.px(LOW);
    let width = width.min(s.px(WIDE));
    let sheet = match ask {
        Ask::Where => place(app, width, low),
        Ask::Make | Ask::Address | Ask::Client => own_app(app, ask),
        Ask::Refused => refused(app),
        Ask::Browser => browser(app),
        Ask::Opening | Ask::Look => wait(app, ask),
        Ask::Player => player(app),
        Ask::Key => key(app),
        Ask::Device => device(app),
    };
    let over = ask.part().map(|part| parts(app, part)).or(sheet.over);
    let size = if low { 24.0 } else { 32.0 };
    let wide = evenly(&sheet.title, crate::faces::title(s.type_size(size)), width);
    let title = s.label(sheet.title, size, 750.0, 0.95).key("welcome-title").role("heading").max_w(wide);
    let words = sheet.words.map(|words| paragraph(app, &words, width).key("welcome-words"));
    let said = col().w_full().items_center().gap(s.px(if low { 6.0 } else { 10.0 })).children(over).child(title.align(Align::Center).wrap()).children(words);
    let quiet = (!sheet.quiet.is_empty()).then(|| row().w_full().flex_wrap().justify_center().gaps(s.px(2.0), s.px(26.0)).children(sheet.quiet));
    let body = col()
        .key(format!("welcome-{ask:?}"))
        .w(width)
        .items_center()
        .gap(s.px(if low { 14.0 } else { 28.0 }))
        .child(said)
        .children(sheet.trouble.map(|words| trouble(app, &words, width)))
        .children(sheet.middle)
        .children(sheet.main)
        .children(quiet);
    // It stands a little over the middle of what can be seen, and the page scrolls only where that is too low for it.
    col().key("welcome").w_full().min_h(room).items_center().child(el().grow(1.0)).child(swapped(app, body)).child(el().grow(1.35))
}

fn paragraph(app: &Tint, words: &str, width: f32) -> El {
    let s = app.scale();
    let size = s.type_size(15.0);
    let font = TextStyle::new(size, 400.0).lh((size * 1.45).round());
    let width = evenly(words, font, width.min(s.px(WORDS)));
    text(words).font(font).color(ink(SECONDARY)).max_w(width).align(Align::Center).wrap()
}

/// What went wrong, in words that are already in the window's language.
fn trouble(app: &Tint, words: &str, width: f32) -> El {
    let s = app.scale();
    let color = Color::srgb(TROUBLE);
    let (mark, gap) = (s.px(16.0), s.px(8.0));
    let font = TextStyle::new(s.type_size(13.0), 500.0);
    let width = evenly(words, font, width.min(s.px(WORDS)) - mark - gap);
    let said = text(words).font(font).color(color).max_w(width).wrap();
    row().key("welcome-trouble").role("alert").items_start().gap(gap).child(icon(&ALERT, mark).color(color)).child(said)
}

/// How narrow `words` can stand, of `most`, without another line for it: no word is left alone on the last.
fn evenly(words: &str, font: TextStyle, most: f32) -> f32 {
    let height = |width: f32| rune::text::measure(words, &[], font, Some(width)).1;
    let (whole, step) = (height(most), most / 24.0);
    let mut width = most;
    while width > step * 8.0 && height(width - step) <= whole {
        width -= step;
    }
    width
}

/// Which of three parts this is: what there is of it in light, and in words.
fn parts(app: &Tint, part: usize) -> El {
    let s = app.scale();
    let mut line = row().key("welcome-parts").center_y().gap(s.px(5.0));
    for at in 1..=3 {
        let fill = if at <= part { accent() } else { WHITE.alpha(0.16) };
        line = line.child(el().size(s.px(22.0), s.px(4.0)).radius(s.px(2.0)).fill(fill));
    }
    line.child(s.label(fill("%@ of %@", &[&part.to_string(), "3"]), 12.5, 600.0, SECONDARY).key("welcome-part").ml(s.px(7.0)))
}

/// A way that isn't the one most take: words alone, brighter under the pointer.
fn link(app: &Tint, key: &'static str, name: &str, press: impl Fn(&mut Tint, &mut Tx) + 'static) -> El {
    let s = app.scale();
    let words = s.label(t(name), 13.0, 600.0, 0.6).shrink().min_w(0.0).wrap().group_color(WHITE);
    let link = row().key(key).min_h(s.px(28.0)).shrink().min_w(0.0).center_y().role("button").label(t(name));
    link.focusable(true).hover_group_pointer().on_press(press).child(words)
}

/// The face of liquid metal, in the one place the page has it. Waited for, rings leave it.
fn droplet(app: &Tint, waiting: bool) -> El {
    let s = app.scale();
    let side = s.px(COIN);
    let mut face = coin(app, &FORWARD, side, (side * 0.42).round()).key("welcome-coin").shadow(s.px(2.0), s.px(8.0), BLACK.alpha(0.4));
    if waiting {
        face = face.child(fx::under(fx::radar(accent_hex(), s.px(RINGS), 2.0), side / 2.0));
    }
    if app.still.get() { face } else { face.matched("welcome-coin").matched_motion(smooth()) }
}

/// The one thing to press.
fn main(app: &Tint, key: &'static str, name: &str, press: impl Fn(&mut Tint, &mut Tx) + 'static) -> El {
    let s = app.scale();
    row()
        .key(key)
        .h(s.px(COIN))
        .center_y()
        .gap(s.px(RINGS))
        .pr(s.px(14.0))
        .role("button")
        .label(t(name))
        .focusable(true)
        .hover_group_pointer()
        .press_scale(0.97)
        .on_press(press)
        .child(droplet(app, false).group_scale(1.06))
        .child(s.label(t(name), 17.0, 700.0, 0.96))
}

/// What stands in its place while Tint waits, and beside it what for. Around it there is room for its rings.
fn waits(app: &Tint, words: Option<El>) -> El {
    let s = app.scale();
    let said = words.map(|words| words.shrink().min_w(0.0).wrap());
    row().key("welcome-waiting").my(s.px(6.0)).center_y().gap(s.px(RINGS + 6.0)).child(droplet(app, true)).children(said)
}

/// A field for the one thing a page asks for. What is pasted into it whole is taken at once.
fn entry(app: &Tint, key: &'static str, prompt: &str, edit: fn(&mut Tint) -> &mut TextEdit, text: &TextEdit, submit: fn(&mut Tint, &mut Tx), take: Take) -> El {
    let s = app.scale();
    let height = s.px(42.0);
    let mut input = form::typed(app, text, 14.0)
        .key(key)
        .label(t(prompt))
        .single_line()
        .max_len(512)
        .placeholder(t(prompt), WHITE.alpha(0.45))
        .color(WHITE)
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h(height)
        .align_y(Align::Center)
        .on_edit(edit)
        .on_submit(submit)
        .on_input_paste(move |app: &mut Tint, content, tx: &mut Tx| take(app, content.text(), tx));
    if text.is_secure() {
        input = input.secure();
    }
    let well = row().w_full().max_w(s.px(FIELD)).h(height).center_y().px(s.px(15.0)).radius(s.px(12.0)).fill(Color::srgb(0x05070b).alpha(0.4));
    well.border(1.0, if text.focused { accent().alpha(0.75) } else { hairline(0.08) }).child(input)
}

// MARK: Where the music is

fn place(app: &Tint, width: f32, low: bool) -> Sheet {
    let s = app.scale();
    let gap = s.px(14.0);
    let side = ((width - gap) / 2.0).floor();
    app.welcome.doors.stand_in(side * 2.0);
    let once = if app.developer.id.is_none() { "Set it up once, in your browser." } else { "Sign in once, in your browser." };
    let arrow = el().size(s.px(COIN), s.px(COIN)).radius(s.px(COIN) / 2.0).center().fill(WHITE.alpha(0.09)).child(s.symbol(&FORWARD, 23.0, 0.8));
    let choices = row()
        .w(width)
        .gap(gap)
        .items_stretch()
        .on_mount(|app: &mut Tint, tx: &mut Tx| {
            app.welcome.doors.close();
            tx.live_only();
        })
        .child(choice(app, "welcome-spotify", "Spotify", once, droplet(app, false), (side, 0), low, choose_spotify))
        .child(choice(app, "welcome-youtube", "YouTube Music", "Sign in with Google, right here.", arrow, (side, 1), low, crate::youtube::begin));
    let own = link(app, "welcome-own-app", "Use your own Spotify developer app", |app, _| use_own_app(app));
    Sheet {
        over: Some(s.label(t("Welcome to Tint"), 14.0, 600.0, SECONDARY).key("welcome-hello")),
        title: t("Where is your music?").into(),
        middle: Some(choices),
        // With no app in this copy, that is where Spotify leads.
        quiet: app.developer.id.is_some().then_some(own).into_iter().collect(),
        ..Sheet::default()
    }
}

/// The light behind Spotify's card and behind YouTube Music's: dark, bright on the side it comes from, and between.
const ROOMS: [[u32; 4]; 2] = [[0x0c3f22, 0x2fd06c, 0x0e7a5e, 0x0c3f22], [0x45101a, 0xff4a4f, 0xa01c58, 0x45101a]];

#[allow(clippy::too_many_arguments)]
fn choice(app: &Tint, key: &'static str, name: &'static str, about: &str, mark: El, (width, door): (f32, usize), low: bool, press: fn(&mut Tint, &mut Tx)) -> El {
    let s = app.scale();
    let pad = s.px(if low { 16.0 } else { 22.0 });
    // Beside the other one open its words still have the room they are set in, and don't break anew.
    let stands = app.still.get() || !app.settings.pointer.services;
    let least = if stands { width } else { (width * 2.0 * OPENS[1]).floor() };
    let wide = evenly(t(about), TextStyle::new(s.type_size(13.0), 400.0), least - pad * 2.0);
    let words = col()
        .shrink()
        .min_w(0.0)
        .gap(s.px(4.0))
        .child(s.label(name, 20.0, 700.0, 0.96))
        .child(s.label(t(about), 13.0, 400.0, SECONDARY).max_w(wide).wrap());
    let card = col().key(key).w(width);
    let card = if stands {
        card
    } else {
        let gives = app.welcome.doors.wide[door].smooth(Spring::new(0.42, 0.12));
        card.live_width(gives).on_hover_change(move |app: &mut Tint, over: bool, tx: &mut Tx| {
            tx.live_only();
            app.welcome.doors.is_over(door, over);
        })
    };
    // Its colour comes through ribbed glass from the side its mark is on, as if there were light in there.
    let light = gleam::lights(app, Cast::Door).then(|| fx::under(fx::ribs(Of::Mesh(ROOMS[door], door as u32), Cast::Door), s.px(22.0)));
    card.items_start()
        .gap(s.px(if low { 10.0 } else { 30.0 }))
        .px(pad)
        .py(s.px(if low { 14.0 } else { 22.0 }))
        .radius(s.px(22.0))
        .fill(WHITE.alpha(0.06))
        .role("button")
        .label(format!("{name}. {}", t(about)))
        .focusable(true)
        .hover_group_pointer()
        .hover_fill(WHITE.alpha(0.1))
        .press_scale(0.985)
        .on_press(press)
        .children(light)
        .child(mark.group_scale(1.06))
        .child(words)
}

// MARK: Signing in

fn back(app: &Tint) -> El {
    link(app, "welcome-back", "Back", go_back)
}

/// What was said the last time, if it is still of use. "Try again" is on the button.
fn refusal(app: &State) -> Option<String> {
    let Some(Account::SignedOut(Some(why))) = &app.library.account else { return None };
    let why = why.strip_suffix(" Try again.").unwrap_or(why);
    (!app.welcome.read).then(|| relay(why))
}

fn refused(app: &Tint) -> Sheet {
    let own = link(app, "welcome-own-app", "Use your own Spotify developer app", |app, _| use_own_app(app));
    Sheet {
        title: t("Spotify isn't connected").into(),
        trouble: refusal(app),
        main: Some(main(app, "welcome-again", "Try again", choose_spotify)),
        quiet: vec![own, back(app)],
        ..Sheet::default()
    }
}

fn browser(app: &Tint) -> Sheet {
    let mut quiet = vec![link(app, "welcome-browser", "Open the browser again", |app, tx| app.send(tx, Intent::GrantConnect))];
    // An app without Tint's address stops them over there, and nothing comes back from the browser.
    let own = app.welcome.own_app.is_some();
    if own {
        quiet.push(link(app, "welcome-missed", "Show Tint's address", |app, tx| {
            app.welcome.own_app = Some(Ask::Address);
            app.send(tx, Intent::DisconnectAccount);
        }));
    }
    quiet.push(link(app, "welcome-cancel", "Cancel", |app, tx| app.send(tx, Intent::DisconnectAccount)));
    Sheet {
        over: Some(waits(app, None)),
        title: t("Finish signing in to Spotify in your browser.").into(),
        words: own.then(|| t("If Spotify speaks of a redirect URI there, Tint's address isn't in your app yet.").into()),
        quiet,
        ..Sheet::default()
    }
}

/// Every sign-in that is given up passes through here on its way back to the question, for a frame
/// or two, and so does every look for the player: that is not worth a word.
fn wait(app: &Tint, ask: Ask) -> Sheet {
    let words = if ask == Ask::Look { "Looking for Spotify's player on this computer…" } else { "Opening your library…" };
    let said = app.scale().label(t(words), 17.0, 700.0, 0.9).role("status");
    let waits = waits(app, Some(said)).key("welcome-opening").transition(Transition::opacity()).enter_delay(0.3);
    Sheet { main: Some(waits), ..Sheet::default() }
}

// MARK: An app of the listener's own

fn own_app(app: &Tint, ask: Ask) -> Sheet {
    let s = app.scale();
    let trouble = refusal(app);
    match ask {
        Ask::Make => Sheet {
            title: t("Make an app on Spotify's site").into(),
            words: Some(t("Spotify lets Tint in through an app of your own. It is free: sign in there and press Create app.").into()),
            main: Some(main(app, "welcome-dashboard", "Open Spotify's site", |app, tx| {
                app.welcome.own_app = Some(Ask::Address);
                app.send(tx, Intent::Open(Link::SpotifyDashboard));
            })),
            quiet: vec![link(app, "welcome-have", "I have one already", |app, _| app.welcome.own_app = Some(Ask::Client)), back(app)],
            ..Sheet::default()
        },
        Ask::Address => {
            let redirect = app.developer.redirect.clone();
            let address = text(redirect.clone())
                .font(TextStyle::new(s.type_size(14.0), 500.0).mono())
                .color(WHITE.alpha(0.9))
                .key("welcome-address")
                .selectable(true);
            let well = row().min_h(s.px(42.0)).px(s.px(16.0)).center_y().radius(s.px(12.0)).fill(Color::srgb(0x05070b).alpha(0.4)).child(address);
            Sheet {
                title: t("Give it Tint's address").into(),
                words: Some(t("Any name and description will do. This goes under Redirect URIs:").into()),
                middle: Some(well),
                main: Some(main(app, "welcome-copy", "Copy the address", move |app, tx| {
                    tx.copy(redirect.clone());
                    app.welcome.own_app = Some(Ask::Client);
                    app.welcome.copied = Some(tx.clock());
                    tx.wake_at_key(COPIED_WAKE, tx.clock() + COPIED);
                })),
                quiet: vec![back(app)],
                ..Sheet::default()
            }
        }
        _ => {
            let typed = typed(&app.welcome.client);
            let wrong = !typed.is_empty() && !is_client_id(typed);
            let field = entry(app, "welcome-client", "Client ID", |app| &mut app.welcome.client, &app.welcome.client, connect_own, take_client);
            let hint = s.label(t("A Client ID is 32 letters and digits."), 12.5, 500.0, 1.0).key("welcome-client-wrong").color(Color::srgb(TROUBLE));
            let press = if typed.is_empty() || wrong {
                main(app, "welcome-paste", "Paste", |_, tx| paste(tx, |app| &mut app.welcome.client, take_client))
            } else {
                main(app, "welcome-connect", if trouble.is_some() { "Try again" } else { "Connect Spotify" }, connect_own)
            };
            Sheet {
                title: t("Paste its Client ID").into(),
                words: Some(t(if app.welcome.copied.is_some() { "Copied. Tick Web API there too, and save." } else { "Tick Web API there and save. The Client ID is on the app's page." }).into()),
                trouble,
                middle: Some(col().w_full().items_center().gap(s.px(8.0)).child(field).children(wrong.then_some(hint))),
                main: Some(press),
                quiet: vec![back(app)],
                ..Sheet::default()
            }
        }
    }
}

// MARK: Playing on this computer

fn later(app: &Tint) -> El {
    link(app, "welcome-later", "Not now", not_now)
}

fn player(app: &Tint) -> Sheet {
    let engine = &app.engine;
    let fetch = |app: &mut Tint, tx: &mut Tx| {
        app.welcome.fetched = Some(Ask::Player);
        app.send(tx, Intent::Open(Link::SoloistDownloads));
    };
    let old = engine.stage == Stage::Expired;
    let words = if app.welcome.fetched == Some(Ask::Player) {
        // There is no installer for it on Windows.
        if cfg!(windows) { "Extract the ZIP in Downloads, then come back here. Tint finds it by itself." } else { "Install it, then come back here. Tint finds it by itself." }
    } else if old {
        "This Soloist is past the 90 days Spotify lets one run. Get a newer one."
    } else {
        "It is called Soloist, and plays your songs on this computer."
    };
    let mut quiet = vec![link(app, "welcome-choose", "Choose…", choose), later(app)];
    let press = if engine.installing {
        quiet.remove(0);
        waits(app, Some(app.scale().label(t("Installing…"), 17.0, 700.0, 0.9).role("status")))
    } else if engine.homebrew {
        // Where that fails, the download is there.
        if engine.trouble.is_some() {
            quiet.insert(0, link(app, "welcome-download", "Download from Spotify", fetch));
        }
        main(app, "welcome-install", if old { "Update with Homebrew" } else { "Install with Homebrew" }, |app, tx| app.send(tx, Intent::InstallEngine))
    } else {
        main(app, "welcome-download", "Download from Spotify", fetch)
    };
    Sheet {
        title: t(if old { "Update Spotify's player" } else { "Install Spotify's player" }).into(),
        words: Some(t(words).into()),
        trouble: engine.trouble.as_deref().map(relay),
        main: Some(press),
        quiet,
        ..Sheet::default()
    }
}

fn key(app: &Tint) -> Sheet {
    let get = |app: &mut Tint, tx: &mut Tx| {
        app.welcome.fetched = Some(Ask::Key);
        app.send(tx, Intent::Open(Link::SpotifyDashboard));
    };
    let mut quiet = vec![later(app)];
    let been = app.welcome.fetched == Some(Ask::Key);
    let press = if !typed(&app.welcome.key).is_empty() {
        main(app, "welcome-key-save", "Use this key", save_key)
    } else if been {
        main(app, "welcome-paste", "Paste", |_, tx| paste(tx, |app| &mut app.welcome.key, take_key))
    } else {
        main(app, "welcome-key-get", "Get a key", get)
    };
    if been {
        quiet.insert(0, link(app, "welcome-key-get", "Open Spotify's site", get));
    }
    if app.welcome.another {
        quiet.insert(0, link(app, "welcome-back", "Back", |app, _| app.welcome.another = false));
    }
    let (title, words) = if been {
        ("Paste your key", "Copy it on Spotify's site, under Spotify Soloist API Key, then come back here.")
    } else {
        ("Get a key for the player", "Spotify gives you one on its site for developers, under Spotify Soloist API Key.")
    };
    Sheet {
        title: t(title).into(),
        words: Some(t(words).into()),
        middle: Some(entry(app, "welcome-key", "Soloist API Key", |app| &mut app.welcome.key, &app.welcome.key, save_key, take_key)),
        main: Some(press),
        quiet,
        ..Sheet::default()
    }
}

fn device(app: &Tint) -> Sheet {
    let s = app.scale();
    let name = match &app.engine.stage {
        Stage::Pairing(name) => name,
        Stage::Failed(why) => {
            return Sheet {
                title: t("Spotify's player didn't start").into(),
                trouble: Some(relay(why)),
                main: Some(main(app, "welcome-again", "Try again", |app, tx| app.send(tx, Intent::Reconnect))),
                quiet: vec![link(app, "welcome-key-another", "Use another key", |app, _| app.welcome.another = true), later(app)],
                ..Sheet::default()
            };
        }
        _ => {
            return Sheet { title: t("Starting Spotify's player…").into(), main: Some(waits(app, None)), quiet: vec![later(app)], ..Sheet::default() };
        }
    };
    // The first time, Windows asks whether Soloist may be heard on the network. Without that no Spotify sees it.
    let absent = if cfg!(windows) {
        "Not there? Both have to be on the same network, and Windows Firewall has to let soloist.exe through."
    } else {
        "Not there? Both have to be on the same network."
    };
    Sheet {
        title: t("Choose this computer in Spotify").into(),
        words: Some(t("Open Spotify on your phone or computer, press its devices button and pick:").into()),
        middle: Some(waits(app, Some(s.label(name, 20.0, 700.0, 0.96).key("welcome-device")))),
        main: Some(s.label(t(absent), 12.5, 400.0, TERTIARY).max_w(s.px(WORDS)).align(Align::Center).wrap()),
        quiet: vec![later(app)],
        ..Sheet::default()
    }
}

/// What a listener is told whose player is past the days Spotify gives one.
pub const EXPIRED: &str = "Spotify's player needs an update.";

/// A line at the end of Home's greeting: playing on this computer, until it does or the line was put away for good.
/// Whoever plays here is told there as well that the player has to be renewed. Their songs would go to the phone
/// otherwise, and nothing would say why.
pub(crate) fn offer(app: &Tint) -> Option<El> {
    let s = app.scale();
    let old = app.engine.stage == Stage::Expired;
    let offered = match app.engine.stage {
        // Somebody who has it is waited for, for a moment, when Tint opens, and somebody who has switched it off
        // knows where that is.
        Stage::Off => !app.settings.plays_here && !app.engine.has_key,
        Stage::NoEngine | Stage::NoKey => true,
        _ => false,
    };
    if !(old || offered && app.settings.offers_here) || !matches!(app.library.account, Some(Account::Connected) | None) {
        return None;
    }
    let side = s.px(26.0);
    let close = el()
        .key("offer-close")
        .size(side, side)
        .radius(side / 2.0)
        .center()
        .role("button")
        .label(t("Put away"))
        .focusable(true)
        .hover_group_pointer()
        .hover_fill(WHITE.alpha(0.12))
        .on_press(|app: &mut Tint| app.settings.offers_here = false)
        .child(s.symbol(&CLOSE, 11.0, 0.7));
    let line = row()
        .key("offer")
        .h(s.px(38.0))
        .pl(s.px(14.0))
        .pr(s.px(6.0))
        .gap(s.px(10.0))
        .center_y()
        .radius(s.px(19.0))
        .fill(WHITE.alpha(0.06))
        .child(s.symbol(&SCREEN, 15.0, 0.7))
        .child(s.label(t(if old { EXPIRED } else { "Play on this computer too" }), 12.5, 500.0, 0.85))
        .child(push(app, "offer-set-up", if old { "Update" } else { "Set up" }, true, set_up))
        .children((!old).then_some(close));
    Some(line.transition(Transition::opacity()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Backend;
    use crate::model::{DeveloperApp, Engine};
    use crate::player::notice::{NO_DEVICE, notice};

    struct Nobody;

    impl Backend for Nobody {
        fn send(&mut self, _: &mut State, _: Intent) {}
    }

    /// Everything a sign-in is refused with.
    const REFUSALS: [&str; 10] = [
        "The Spotify callback port is in use. Finish the other sign-in and try again.",
        "Could not begin Spotify sign-in.",
        "Could not open the system browser.",
        "Spotify sign-in timed out. Try again.",
        "Spotify sign-in was cancelled.",
        "Spotify sign-in failed. Check the client ID and registered redirect URI.",
        "Spotify sign-in stopped. Try again.",
        "Spotify authorization expired. Connect again to continue.",
        NOT_LISTED,
        OWNER_WITHOUT_PREMIUM,
    ];

    /// The page in every state it can be in, asked for in Ukrainian.
    #[test]
    fn every_sentence_of_the_first_run_has_a_translation() {
        let mut app = Tint::new(Nobody);
        let mut asked = Vec::new();
        let mut missed = crate::words::untranslated(|| {
            let mut look = |app: &Tint| {
                asked.extend(ask(app));
                drop((page(app, 600.0, 700.0, 100.0), offer(app), notice(app, 900.0)));
            };
            let refused = REFUSALS.map(|why| Account::SignedOut(Some(why.into())));
            for account in [Account::SignedOut(None), Account::Authorizing, Account::Restoring].into_iter().chain(refused) {
                app.library.account = Some(account);
                for own_app in [None, Some(Ask::Make), Some(Ask::Address), Some(Ask::Client)] {
                    for (typed, id) in [("", None), ("made up", Some("made up")), ("0123456789abcdef0123456789abcdef", Some("made up"))] {
                        app.developer = DeveloperApp { id: id.map(Into::into), built_in: id.is_some(), redirect: String::new() };
                        for copied in [None, Some(0.0)] {
                            app.welcome = Welcome { up: true, own_app, client: TextEdit::new(typed), copied, ..Welcome::default() };
                            look(&app);
                        }
                    }
                }
            }
            app.library.account = Some(Account::Connected);
            app.player.notice = Some(Notice::Message(NO_DEVICE.into()));
            let stages = [
                Stage::Off,
                Stage::NoEngine,
                Stage::NoKey,
                Stage::Starting,
                Stage::Pairing("Made Up".into()),
                Stage::Failed("Playback failed".into()),
                Stage::Expired,
            ];
            for stage in &stages {
                // Each of these is there or not by itself, so every pair of them is met.
                for bits in 0..64 {
                    let is = |bit: u32| bits & (1 << bit) != 0;
                    app.engine = Engine {
                        stage: stage.clone(),
                        found: is(0).then(|| "1.0 (made up)".into()),
                        homebrew: is(1),
                        installing: is(2),
                        trouble: is(3).then(|| "Playback failed".into()),
                        ..Engine::default()
                    };
                    let fetched = is(4).then_some(if is(0) { Ask::Key } else { Ask::Player });
                    let key = TextEdit::new(if is(1) { "made up" } else { "" }).secure();
                    app.welcome = Welcome { here: true, looked: is(5), another: is(2) && is(3), fetched, key, ..Welcome::default() };
                    look(&app);
                }
            }
        });
        let all = [Ask::Where, Ask::Make, Ask::Address, Ask::Client, Ask::Refused, Ask::Browser, Ask::Opening, Ask::Look, Ask::Player, Ask::Key, Ask::Device];
        assert!(all.iter().all(|ask| asked.contains(ask)), "not every page was looked at");
        // The one sentence that came from the engine and not from here.
        missed.retain(|words| words != "Playback failed");
        assert!(missed.is_empty(), "not in Ukrainian: {missed:#?}");
    }

    /// A key is a secret: nothing half typed outlasts the account it was typed for, nor the page.
    #[test]
    fn nothing_typed_outlasts_a_sign_in_or_a_sign_out() {
        let mut app = Tint::new(Nobody);
        for (from, to) in [(Account::SignedOut(None), Account::Connected), (Account::Connected, Account::SignedOut(None))] {
            app.library.account = Some(from);
            follow(&mut app, 0.0, &mut Tx::default());
            (app.welcome.client, app.welcome.key) = (TextEdit::new("half an ID"), TextEdit::new("half a key").secure());
            app.library.account = Some(to);
            follow(&mut app, 0.0, &mut Tx::default());
            assert!(typed(&app.welcome.client).is_empty() && typed(&app.welcome.key).is_empty(), "{:?}", app.library.account);
        }
    }
}
