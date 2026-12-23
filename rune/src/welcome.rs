//! The first run (`OnboardingView` on the Mac): what stands in the library's
//! place until there is an account to show. Two steps, each with everything it
//! takes. The listener's library is the first. Playing on this computer is theirs
//! to skip, or to get ready before there is an account to play for.
//!
//! One thing on the page is made of liquid metal: the button to press next. It
//! waits on "Connect Spotify", sends out rings while the browser has the
//! listener, and falls to the way into the library once there is one.

use crate::app::{Intent, State, Tint};
use crate::components::coin;
use crate::form::{chief, field, push, trouble};
use crate::fx;
use crate::icons::{CHECK, FORWARD, SCREEN};
use crate::model::{Account, Link, Secret, Stage};
use crate::navigation::{Arrival, Route, Service};
use crate::preferences::{choose, is_client_id, standing};
use crate::theme::{BLACK, INK, SECONDARY, TERTIARY, TROUBLE, WHITE, accent, accent_hex, bouncy, ink, smooth};
use crate::words::{fill, relay, t};
use rune::{Color, Curve, Easing, El, Icon, Spring, TextEdit, TextStyle, Transition, Tx, WakeKey, col, el, icon, row, text};
use std::mem::{Discriminant, discriminant};

/// The page's scroll view.
pub(crate) const PAGE: &str = "page:welcome";
/// How long "Copied" stands in for "Copy", in seconds, as on the Mac.
const COPIED: f64 = 1.5;
const COPIED_WAKE: WakeKey = WakeKey::new(0x7469_6e74_0008);

/// What the page keeps between view builds.
pub struct Welcome {
    /// The how-to for a developer app of the listener's own is open. With no app
    /// built in it always is.
    pub own_app: bool,
    /// The second step was opened before its turn.
    pub ahead: bool,
    /// Nobody was signed in when anyone last looked.
    up: bool,
    /// The sign-in under way was asked for on this page.
    asked: bool,
    /// There is an account, and the page stays for the second step.
    stays: bool,
    /// Playing here was set up on this page, and not some other day.
    chosen: bool,
    /// A Client ID and a Soloist key as they are typed. Emptied once used and
    /// when the page goes.
    client: TextEdit,
    key: TextEdit,
    /// When the address was copied, on the app clock.
    copied: Option<f64>,
    /// What the page said at the last look.
    said: Option<Said>,
}

impl Default for Welcome {
    fn default() -> Welcome {
        Welcome {
            own_app: false,
            ahead: false,
            up: false,
            asked: false,
            stays: false,
            chosen: false,
            client: TextEdit::new(""),
            key: TextEdit::new("").secure(),
            copied: None,
            said: None,
        }
    }
}

/// Everything on the page that changes without a press.
type Said = (Option<Discriminant<Account>>, Discriminant<Stage>, [bool; 5]);

fn said(app: &State) -> Said {
    let engine = &app.engine;
    let small = [engine.found.is_some(), engine.looking, engine.installing, engine.trouble.is_some(), engine.has_key];
    (app.library.account.as_ref().map(discriminant), discriminant(&engine.stage), small)
}

/// Whether the page stands in the library's place.
pub(crate) fn shows(app: &State) -> bool {
    match app.library.account {
        Some(Account::SignedOut(_) | Account::Authorizing | Account::Restoring) => true,
        Some(Account::Connected) | None => app.welcome.stays,
    }
}

/// The program has just started and is finding out whether somebody is signed in.
/// It is a moment, too short for a welcome they may not need or for the outline
/// of a library they may not have: the page is empty for it.
fn undecided(app: &State) -> bool {
    app.library.account == Some(Account::Restoring) && !app.welcome.up
}

/// Keeps the page up though there is an account, until the listener goes on.
pub fn stay(app: &mut State) {
    // What it said last is kept: what it says now is seen to come from it.
    app.welcome = Welcome { stays: true, said: app.welcome.said.take(), ..Welcome::default() };
    // Whatever they choose in the sidebar next is a way on, Home included, which
    // is the page they are on already.
    app.nav.rest();
}

/// Takes the page to `y` points from its top, or to its end if that is nearer.
fn turn(app: &State, tx: &mut Tx, y: f32) {
    if app.still.get() { tx.scroll_to_instant(PAGE, 0.0, y) } else { tx.scroll_to(PAGE, 0.0, y) }
}

/// Follows the account at the start of a frame. True when the page changed.
pub(crate) fn follow(app: &mut Tint, now: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    match app.library.account {
        Some(Account::SignedOut(_)) => {
            if !app.welcome.up {
                (app.welcome.up, app.welcome.stays) = (true, false);
                // What the second step says depends on what this computer has.
                app.send_at(now, Intent::FindEngine);
                changed = true;
            }
            app.welcome.asked = false;
        }
        // Asked for elsewhere (Queue and Devices ask for more than an old sign-in
        // allows), it ends where it was asked for and not on this page.
        Some(Account::Authorizing) => app.welcome.asked = app.welcome.up,
        Some(Account::Restoring) => app.welcome.asked = false,
        Some(Account::Connected) | None if app.welcome.up => {
            // Somebody back after signing out has it all set up already.
            let set_up = app.settings.plays_here && !app.welcome.chosen;
            if app.welcome.asked && !set_up && app.engine.stage != Stage::Unsupported {
                stay(app);
                // They may be far down a how-to that has just gone.
                turn(app, tx, 0.0);
            } else {
                app.welcome = Welcome::default();
            }
            changed = true;
        }
        Some(Account::Connected) | None => {}
    }
    let gone_on = app.nav.arrival() == Arrival::Fresh || app.nav.current() != &Route::Home || app.nav.service() != Service::Spotify;
    if app.welcome.stays && gone_on {
        app.welcome = Welcome::default();
        changed = true;
    }
    if app.welcome.copied.is_some_and(|at| now - at >= COPIED) {
        app.welcome.copied = None;
        changed = true;
    }
    // A tick that lands and a button that moves on are meant to be seen, though
    // it was the browser or the player that brought them.
    let said = said(app);
    if app.welcome.said.replace(said).is_some_and(|before| before != said) && shows(app) {
        tx.animated();
    }
    changed
}

// MARK: What a press does

/// The how-to is there to be followed.
fn shows_how(app: &State) -> bool {
    app.welcome.own_app || app.developer.id.is_none()
}

fn typed(edit: &TextEdit) -> &str {
    edit.text.trim()
}

/// There is an app to sign in through: the one typed, or else the one there is.
fn can_connect(app: &State) -> bool {
    let typed = typed(&app.welcome.client);
    if shows_how(app) && !typed.is_empty() { is_client_id(typed) } else { app.developer.id.is_some() }
}

fn connect(app: &mut Tint, tx: &mut Tx) {
    // Return in the Client ID's field asks too, and the browser may have it already.
    if !can_connect(app) || !matches!(app.library.account, Some(Account::SignedOut(_))) {
        return;
    }
    if shows_how(app) {
        // With an app to use it would fold, and an address that isn't the one in it
        // fails in the browser: they come back for it.
        app.welcome.own_app = true;
        let typed = typed(&app.welcome.client).to_ascii_lowercase();
        if typed.is_empty() {
            // The field was emptied to go back to the app this copy came with.
            if app.developer.built_in && app.settings.client_id.is_some() {
                app.send(tx, Intent::ClientId(None));
            }
        } else if app.developer.id.as_ref() != Some(&typed) {
            app.send(tx, Intent::ClientId(Some(typed)));
        }
    }
    app.ripple(tx, "welcome-coin");
    app.send(tx, Intent::GrantConnect);
}

fn use_own_app(app: &mut Tint) {
    app.welcome.own_app = true;
    app.welcome.client = TextEdit::new(app.settings.client_id.as_deref().unwrap_or_default());
}

fn go_ahead(app: &mut Tint, tx: &mut Tx) {
    app.welcome.ahead = true;
    // What opens is the end of the page, and in a low window it opens out of sight.
    turn(app, tx, f32::MAX);
}

fn save_key(app: &mut Tint, tx: &mut Tx) {
    let key = typed(&app.welcome.key).to_owned();
    if key.is_empty() || app.engine.found.is_none() {
        return;
    }
    app.welcome.key = TextEdit::new("").secure();
    app.welcome.chosen = true;
    app.send(tx, Intent::SoloistKey(Some(Secret(key))));
}

fn play_here(app: &mut Tint, tx: &mut Tx) {
    app.welcome.chosen = true;
    app.send(tx, Intent::PlayHere(true));
}

// MARK: The page

/// The room, in Compact points, from which the greeting stands beside the steps,
/// how wide it is there, and how far from them.
const WIDE: f32 = 880.0;
const ASIDE: f32 = 296.0;
const BESIDE: f32 = 44.0;
/// With less of the page in sight than this, over the steps the greeting is a single line:
/// all of it, in the smallest window at the largest size, put the button under the bar.
const LOW: f32 = 400.0;
/// From the panel's edge to what it holds, the column its numbers stand in, and
/// the room between them and the words.
const INSET: f32 = 30.0;
const MARK: f32 = 34.0;
const AFTER_MARK: f32 = 18.0;
/// The face of liquid metal, and the room its rings have before they reach a word.
const COIN: f32 = 56.0;
const RINGS: f32 = 16.0;

/// `width` is the content's, `height` all the page has, with the `under` points of it that
/// the bar covers.
pub(crate) fn page(app: &Tint, width: f32, height: f32, under: f32) -> El {
    if undecided(app) {
        return el();
    }
    let s = app.scale();
    let wide = width >= s.px(WIDE);
    let low = !wide && height - under < s.px(LOW);
    let (aside, gap) = (s.px(ASIDE), s.px(BESIDE));
    let inset = s.px(if low { 16.0 } else { INSET });
    let hairline = || el().w_full().h(1.0).fill(WHITE.alpha(0.07));
    // Once there is a library the liquid button goes down to a line of its own,
    // unless the window is too low for the whole panel: it would land out of sight.
    let falls = height >= s.px(if wide { 765.0 } else { 880.0 });
    let mut steps = col()
        .key("welcome-steps")
        .w(if wide { width - aside - gap } else { width })
        // What comes into it is seen as it makes room, and not before.
        .clip_rounded(s.px(22.0))
        .fill(WHITE.alpha(0.05))
        .child(library_step(app, falls).py(inset))
        .child(hairline())
        .child(player_step(app).py(inset));
    if app.welcome.stays && falls {
        let line = row().key("welcome-last").w_full().py(s.px(22.0)).pr(s.px(INSET)).pl(s.px(INSET + MARK + AFTER_MARK));
        steps = steps.child(hairline()).child(line.child(way_in(app)));
    }
    let greeting = greeting(app, if wide { aside } else { width }, if low { 30.0 } else if wide { 64.0 } else { 42.0 }, low);
    // Somebody who has just connected Spotify is past the other way in.
    let elsewhere = (!app.welcome.stays).then(|| elsewhere(app));
    let body = if wide {
        let greeting = greeting.pt(s.px(12.0)).children(elsewhere.map(|link| link.mt(s.px(14.0))));
        row().w(width).gap(gap).items_start().child(greeting).child(steps)
    } else {
        col().w(width).gap(s.px(if low { 10.0 } else { 26.0 })).child(greeting).child(steps).children(elsewhere)
    };
    // It stands a third of the way down the room it leaves, and grows both ways
    // from there until it takes the page's whole height.
    let page = col().key("welcome").min_h(height).child(el().grow(1.0)).child(body).child(el().grow(2.0));
    // Rune knows the system's own setting; the app's stops here.
    if app.still.get() { page.motion(Spring::NONE) } else { page }
}

/// The name in type of `size` Compact points, and, unless it stands `alone`, what comes next.
/// Beside the steps it is so large that its first word has a line of its own, in both
/// languages and at every size.
fn greeting(app: &Tint, width: f32, size: f32, alone: bool) -> El {
    let s = app.scale();
    let size = s.type_size(size);
    let words = if app.welcome.stays && app.engine.stage == Stage::Ready {
        t("Your music is here, and Tint plays it on this computer.")
    } else if app.welcome.stays {
        t("Your music is here. Play it where you do now, or on this computer too.")
    } else {
        t("Connect Spotify and your music is here. The second step can wait.")
    };
    // The name never has a line to itself.
    let title = text(t("Welcome to Tint").replace(" Tint", "\u{a0}Tint"))
        .font(TextStyle::new(size, 750.0).tracking(-0.036 * size).lh((size * 1.02).round()))
        .color(WHITE.alpha(0.95))
        .role("heading")
        .w(width)
        .wrap();
    let words = (!alone).then(|| paragraph(app, words, 16.0).key("welcome-words"));
    col().key("welcome-greeting").w(width).gap(s.px(18.0)).child(title).children(words)
}

/// Words with room between their lines, and no line too long to come back from.
fn paragraph(app: &Tint, words: &str, size: f32) -> El {
    let s = app.scale();
    let size = s.type_size(size);
    text(words).font(TextStyle::new(size, 400.0).lh((size * 1.48).round())).color(ink(SECONDARY)).w_full().max_w(s.px(580.0)).wrap()
}

/// The other service, which asks for neither step.
fn elsewhere(app: &Tint) -> El {
    let s = app.scale();
    let go = link(app, "welcome-youtube", "Go to YouTube Music", 0.82, true, |app, _| app.nav.show_service(Service::YouTubeMusic)).gap(s.px(5.0));
    col()
        .key("welcome-elsewhere")
        .w_full()
        .gap(s.px(2.0))
        .child(s.label(t("YouTube Music needs neither step."), 13.0, 400.0, TERTIARY).w_full().wrap())
        .child(go.self_start().child(s.symbol(&FORWARD, 12.0, 0.6)))
}

/// A way that isn't the one most take: words alone, brighter under the pointer.
fn link(app: &Tint, key: &'static str, name: &str, opacity: f32, enabled: bool, press: impl Fn(&mut Tint, &mut Tx) + 'static) -> El {
    let s = app.scale();
    let words = s.label(t(name), 13.0, 600.0, opacity).shrink().min_w(0.0).wrap();
    let link = row().key(key).min_h(s.px(28.0)).shrink().min_w(0.0).center_y().role("button").label(t(name));
    if enabled {
        link.focusable(true).hover_group_pointer().on_press(press).child(words.group_color(WHITE))
    } else {
        link.disabled(true).opacity(0.42).child(words)
    }
}

/// One step: its number, which turns into a tick, its name and what it is for,
/// and under them what it takes.
fn step(app: &Tint, number: u8, title: &str, aside: Option<&str>, about: String, done: bool, body: El) -> El {
    let s = app.scale();
    let mark = s.px(MARK);
    let size = s.type_size(MARK);
    let face = if done {
        let side = s.px(30.0);
        el().key(format!("welcome-done-{number}"))
            .size(side, side)
            .radius(side / 2.0)
            .center()
            .fill(accent())
            .transition(arrival(app))
            .transition_motion(bouncy(), smooth())
            .child(icon(&CHECK, s.px(17.0)).color(Color::srgb(INK)))
    } else {
        text(number.to_string())
            .font(TextStyle::new(size, 300.0).lh(mark))
            .color(ink(0.34))
            .key(format!("welcome-number-{number}"))
    };
    let title = s.label(t(title), 21.0, 700.0, 0.95).role("heading").shrink().wrap();
    let mut name = row().w_full().flex_wrap().items_baseline().gaps(s.px(1.0), s.px(10.0)).child(title);
    if let Some(aside) = aside {
        name = name.child(s.label(t(aside), 12.5, 500.0, TERTIARY));
    }
    row()
        .key(format!("welcome-step-{number}"))
        .w_full()
        .items_start()
        .px(s.px(INSET))
        .gap(s.px(AFTER_MARK))
        .child(el().size(mark, mark).center().child(face))
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .pt(s.px(4.0))
                .gap(s.px(8.0))
                .child(name)
                .child(paragraph(app, &about, 14.0).key(format!("welcome-about-{number}")))
                .child(body),
        )
}

/// The liquid button once there is a library to go to.
fn way_in(app: &Tint) -> El {
    pressed(app, "welcome-open", "Open your library", true, |app, _| app.nav.select(Route::Home))
}

/// How a tick lands. Rune keeps to nine tenths what isn't said to be small.
fn arrival(app: &Tint) -> Transition {
    let lands = Transition::scale(0.5).allow_small_scale().combined(Transition::opacity());
    if app.still.get() { Transition::opacity() } else { lands }
}

fn glide(app: &Tint) -> Spring {
    if app.still.get() { Spring::NONE } else { smooth() }
}

// MARK: The first step

fn library_step(app: &Tint, falls: bool) -> El {
    let s = app.scale();
    if app.welcome.stays {
        let who = app.library.profile.as_ref().map_or_else(|| t("Connected").to_owned(), |profile| fill("Signed in as %@.", &[&profile.name]));
        let body = if falls { el() } else { row().mt(s.px(14.0)).child(way_in(app)) };
        return step(app, 1, "Your library", None, who, true, body);
    }
    let about = t("Playlists, saved music and history, and the devices you play on. You sign in on Spotify's own page, so Tint never sees your password.");
    let mut body = col().w_full();
    if let Some(Account::SignedOut(Some(error))) = &app.library.account {
        body = body.child(trouble(app, "welcome-error", &relay(error)).mt(s.px(8.0)));
    }
    let how = shows_how(app);
    body = body
        .child(col().key("welcome-how").w_full().animated_height_auto(how, glide(app)).child(if how { how_to(app) } else { el() }))
        .child(row().key("welcome-next").w_full().flex_wrap().center_y().gaps(s.px(6.0), s.px(16.0)).mt(s.px(18.0)).children(next(app)));
    step(app, 1, "Your library", None, about.to_owned(), false, body)
}

/// The liquid button in the state it is in, and what stands beside it.
fn next(app: &Tint) -> Vec<El> {
    let s = app.scale();
    if let Some(Account::SignedOut(refused)) = &app.library.account {
        let name = if refused.is_some() { "Try again" } else { "Connect Spotify" };
        let mut ready = vec![pressed(app, "welcome-connect", name, can_connect(app), connect)];
        if !shows_how(app) {
            ready.push(link(app, "welcome-own-app", "Use your own Spotify developer app", 0.56, true, |app, _| use_own_app(app)));
        }
        return ready;
    }
    let browser = app.library.account == Some(Account::Authorizing);
    let said = |words: &str| s.label(words, 15.0, 600.0, 0.92).role("status").shrink().min_w(0.0).wrap();
    let words = if browser {
        said(t("Finish signing in to Spotify in your browser.")).key("welcome-browser")
    } else {
        // Every sign-in that is given up passes through here on its way back to
        // the button, for a frame or two: that is not worth a word.
        said(t("Opening your library…")).key("welcome-opening").transition(Transition::opacity()).enter_delay(0.3)
    };
    let mut told = col().shrink().min_w(0.0).items_start().gap(s.px(6.0)).child(words);
    if browser {
        // Under the words, where the rings don't reach it at any size: together they are as tall as the coin.
        told = told.child(push(app, "welcome-cancel", "Cancel", true, |app, tx| app.send(tx, Intent::DisconnectAccount)));
    }
    let waiting = row().key("welcome-waiting").center_y().gap(s.px(RINGS + 6.0)).shrink().min_w(0.0);
    vec![waiting.child(droplet(app, true)).child(told)]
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

fn pressed(app: &Tint, key: &'static str, name: &'static str, enabled: bool, press: impl Fn(&mut Tint, &mut Tx) + 'static) -> El {
    let s = app.scale();
    let button = row()
        .key(key)
        .h(s.px(COIN))
        .center_y()
        .gap(s.px(RINGS + 6.0))
        .pr(s.px(14.0))
        .role("button")
        .label(t(name))
        .child(droplet(app, false).group_scale(1.06))
        .child(s.label(t(name), 17.0, 700.0, 0.96));
    if enabled {
        button.focusable(true).hover_group_pointer().press_scale(0.97).on_press(press)
    } else {
        button.disabled(true).opacity(0.4)
    }
}

/// How to make a developer app. Spotify lets nobody sign in through one but its
/// owner and the people they add, so a shared copy of Tint may need another.
fn how_to(app: &Tint) -> El {
    let s = app.scale();
    let mut list = col().w_full().pt(s.px(14.0)).gap(s.px(14.0));
    if app.developer.id.is_none() {
        list = list.child(paragraph(app, t("This copy of Tint signs in through a Spotify developer app of yours. Making one is free."), 13.0));
    }
    let redirect = app.developer.redirect.clone();
    let copied = app.welcome.copied.is_some();
    let address = row()
        .center_y()
        .flex_wrap()
        .gap(s.px(8.0))
        .child(
            row().h(s.px(28.0)).px(s.px(11.0)).center_y().radius(s.px(8.0)).fill(Color::srgb(0x05070b).alpha(0.4)).child(
                text(redirect.clone())
                    .font(TextStyle::new(s.type_size(12.0), 500.0).mono())
                    .color(WHITE.alpha(0.86))
                    .key("welcome-address")
                    .selectable(true),
            ),
        )
        .child(push(app, "welcome-copy", if copied { "Copied" } else { "Copy" }, true, move |app, tx| {
            tx.copy(redirect.clone());
            app.welcome.copied = Some(tx.clock());
            tx.wake_at_key(COPIED_WAKE, tx.clock() + COPIED);
        }));
    let text = typed(&app.welcome.client);
    let typed_in = field(app, "welcome-client", "Client ID", false, |app| &mut app.welcome.client, &app.welcome.client, connect);
    let mut id = col().w_full().gap(s.px(6.0)).child(row().w_full().max_w(s.px(360.0)).child(typed_in));
    if !text.is_empty() && !is_client_id(text) {
        id = id.child(s.label(t("A Client ID is 32 letters and digits."), 12.0, 500.0, 1.0).key("welcome-client-wrong").color(Color::srgb(TROUBLE)));
    }
    let open = push(app, "welcome-dashboard", "Open the dashboard", true, |app, tx| app.send(tx, Intent::Open(Link::SpotifyDashboard)));
    list.child(instruction(app, 1, "In Spotify's developer dashboard, choose Create app. Any name and description will do.", Some(row().child(open))))
        .child(instruction(app, 2, "Under Redirect URIs, add exactly this address:", Some(address)))
        .child(instruction(app, 3, "Tick Web API, accept the terms and save.", None))
        .child(instruction(app, 4, "Paste the Client ID from the app's Basic Information:", Some(id)))
        .child(s.label(t("Only you and people you add under User Management can sign in through your app."), 12.0, 400.0, TERTIARY).w_full().wrap())
}

/// One line of the how-to, with what it needs under it.
fn instruction(app: &Tint, number: u8, words: &str, under: Option<El>) -> El {
    let s = app.scale();
    let mut said = col().grow(1.0).shrink().min_w(0.0).gap(s.px(8.0)).child(s.label(t(words), 13.0, 400.0, 0.85).w_full().wrap());
    if let Some(under) = under {
        said = said.child(under);
    }
    row().w_full().items_start().gap(s.px(10.0)).child(s.digits(number.to_string(), 13.0, 600.0, TERTIARY).w(s.px(12.0))).child(said)
}

// MARK: The second step

/// What playing here waits for. The parts before it are there.
enum Need {
    Look,
    Soloist,
    Key,
    /// It is all here, and playing here is off.
    Choice,
    /// It is all here and chosen, and waits for the account.
    Account,
    Player,
}

fn need(app: &State) -> Need {
    let engine = &app.engine;
    match engine.stage {
        Stage::Starting | Stage::Pairing(_) | Stage::Ready | Stage::Failed(_) | Stage::Expired => Need::Player,
        _ if engine.found.is_none() => if engine.looking { Need::Look } else { Need::Soloist },
        _ if !engine.has_key => Need::Key,
        _ if app.settings.plays_here => Need::Account,
        _ => Need::Choice,
    }
}

fn player_step(app: &Tint) -> El {
    let s = app.scale();
    let engine = &app.engine;
    let need = need(app);
    let plays = engine.stage == Stage::Ready;
    let set = matches!(need, Need::Account);
    let done = plays || set;
    let about = if plays {
        standing(engine)
    } else if set {
        t("Songs will play here once Spotify is connected.").to_owned()
    } else {
        t("Tint steers whatever Spotify already plays on: a phone, a speaker, another computer. To play here it takes Soloist, Spotify's own player, and a key.").to_owned()
    };
    let body = if set {
        row().child(link(app, "welcome-key-forget", "Forget the key", 0.56, true, |app, tx| app.send(tx, Intent::SoloistKey(None))))
    } else if plays {
        el()
    } else if app.welcome.stays || app.welcome.ahead {
        col().key("welcome-parts").w_full().mt(s.px(14.0)).gap(s.px(16.0)).children(parts(app, &need))
    } else {
        // Gone before the words that take its place are up.
        let gone = Curve::tween(0.08, Easing::EASE_OUT);
        let open = push(app, "welcome-ahead", "Set up", true, go_ahead);
        row().mt(s.px(12.0)).child(open.transition(Transition::opacity()).transition_motion(smooth(), gone))
    };
    step(app, 2, "Playing on this computer", (!done).then_some("Optional"), about, done, body)
}

fn parts(app: &Tint, need: &Need) -> Vec<El> {
    let s = app.scale();
    let engine = &app.engine;
    let mut parts = vec![soloist(app, need)];
    if !matches!(need, Need::Look) {
        parts.push(key(app));
    }
    match (&engine.stage, need) {
        (Stage::Starting, _) => parts.push(waiting(app, standing(engine), &SCREEN, None)),
        (Stage::Pairing(name), _) => parts.push(waiting(app, standing(engine), &SCREEN, Some(name))),
        (Stage::Failed(_) | Stage::Expired, _) => parts.push(
            col()
                .w_full()
                .gap(s.px(10.0))
                .child(trouble(app, "welcome-player-trouble", &standing(engine)))
                .child(row().child(push(app, "welcome-again", "Try again", true, |app, tx| app.send(tx, Intent::Reconnect)))),
        ),
        (_, Need::Choice) => parts.push(row().child(chief(app, "welcome-play-here", "Play here", true, play_here))),
        _ => {}
    }
    parts
}

/// One thing playing here takes: whether it is there, and where to get it.
fn part(app: &Tint, key: &'static str, there: bool, name: &str, about: String, under: Option<El>) -> El {
    let s = app.scale();
    let side = s.px(18.0);
    let mark = if there {
        el().key(format!("{key}-there"))
            .size(side, side)
            .radius(side / 2.0)
            .center()
            .fill(accent().alpha(0.22))
            .transition(arrival(app))
            .transition_motion(bouncy(), smooth())
            .child(icon(&CHECK, s.px(12.0)).color(accent()))
    } else {
        el().key(format!("{key}-missing")).size(side, side).radius(side / 2.0).border(1.5, WHITE.alpha(0.24))
    };
    let mut words = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(s.px(3.0))
        .child(s.label(t(name), 13.5, 600.0, 0.95))
        .child(s.label(about, 12.5, 400.0, SECONDARY).w_full().wrap());
    if let Some(under) = under {
        words = words.child(under.mt(s.px(8.0)));
    }
    row().key(key).w_full().items_start().gap(s.px(12.0)).child(mark).child(words)
}

fn soloist(app: &Tint, need: &Need) -> El {
    let s = app.scale();
    let engine = &app.engine;
    if let Some(found) = engine.found.as_ref().filter(|_| engine.stage != Stage::Expired) {
        return part(app, "welcome-soloist", true, "Spotify Soloist", found.clone(), None);
    }
    if matches!(need, Need::Look) {
        return part(app, "welcome-soloist", false, "Spotify Soloist", t("Looking for it on this computer…").to_owned(), None);
    }
    // The download is the main way where there is no Homebrew to do it.
    let fetch = |app: &mut Tint, tx: &mut Tx| app.send(tx, Intent::Open(Link::SoloistDownloads));
    let mut ways = row().w_full().flex_wrap().center_y().gaps(s.px(6.0), s.px(12.0));
    if engine.homebrew {
        let name = if engine.installing {
            "Working…"
        } else if engine.found.is_none() {
            "Install with Homebrew"
        } else {
            "Update with Homebrew"
        };
        ways = ways
            .child(chief(app, "welcome-install", name, !engine.installing, |app, tx| app.send(tx, Intent::InstallEngine)))
            .child(push(app, "welcome-download", "Download from Spotify", true, fetch));
    } else {
        ways = ways.child(chief(app, "welcome-download", "Download from Spotify", true, fetch));
    }
    let aside = row()
        .center_y()
        .gap(s.px(16.0))
        .child(link(app, "welcome-look", "Check Again", 0.6, !engine.looking, |app, tx| app.send(tx, Intent::FindEngine)))
        .child(link(app, "welcome-choose", "Choose…", 0.6, true, choose));
    let ways = ways.child(aside);
    let mut under = col().w_full().gap(s.px(10.0)).child(ways);
    if let Some(why) = &engine.trouble {
        under = under.child(trouble(app, "welcome-install-trouble", &relay(why)));
    }
    let about = if engine.found.is_some() {
        standing(engine)
    } else if cfg!(windows) {
        // There is no installer for it.
        t("Not found. Download it from Spotify, extract the ZIP in Downloads and press Check Again.").to_owned()
    } else {
        t("Not installed").to_owned()
    };
    part(app, "welcome-soloist", false, "Spotify Soloist", about, Some(under))
}

/// The key: kept already, or a place to paste it. One the player was refused
/// with can be typed over.
fn key(app: &Tint) -> El {
    let s = app.scale();
    let engine = &app.engine;
    let refused = matches!(engine.stage, Stage::Failed(_));
    if engine.has_key && !refused {
        return part(app, "welcome-key-part", true, "API key", t("Kept on this computer, for this app alone.").to_owned(), None);
    }
    let ready = engine.found.is_some() && !typed(&app.welcome.key).is_empty();
    let prompt = if engine.has_key { "New Soloist API Key" } else { "Soloist API Key" };
    let typed_in = field(app, "welcome-key", prompt, true, |app| &mut app.welcome.key, &app.welcome.key, save_key);
    let entry = row()
        .w_full()
        .flex_wrap()
        .center_y()
        .gap(s.px(8.0))
        // On a line of its own before it is too short to paste into.
        .child(row().grow(1.0).min_w(s.px(190.0)).child(typed_in))
        .child(chief(app, "welcome-key-save", if app.welcome.stays { "Save & Connect" } else { "Keep the key" }, ready, save_key))
        .child(push(app, "welcome-key-get", "Get a key", true, |app, tx| app.send(tx, Intent::Open(Link::SpotifyDashboard))));
    let about = t("Generate one under Spotify Soloist API Key in Spotify's developer dashboard.").to_owned();
    part(app, "welcome-key-part", engine.has_key, "API key", about, Some(entry))
}

/// The player is on its way, or waits to be picked in Spotify's own menu, under
/// the name it has there.
fn waiting(app: &Tint, words: String, glyph: &'static Icon, name: Option<&str>) -> El {
    let s = app.scale();
    let side = s.px(36.0);
    let light = el()
        .size(side, side)
        .radius(side / 2.0)
        .center()
        .fill(accent().alpha(0.18))
        .child(fx::under(fx::radar(accent_hex(), s.px(12.0), 2.0), side / 2.0))
        .child(icon(glyph, s.px(18.0)).color(accent()));
    let mut said = col().grow(1.0).shrink().min_w(0.0).gap(s.px(2.0));
    if let Some(name) = name {
        said = said.child(s.label(name, 14.0, 700.0, 0.96).key("welcome-device").truncate());
    }
    said = said.child(s.label(words, 12.5, 400.0, 0.78).role("status").w_full().wrap());
    row()
        .key("welcome-player")
        .w_full()
        .center_y()
        .gap(s.px(20.0))
        .px(s.px(16.0))
        .py(s.px(14.0))
        .radius(s.px(14.0))
        .fill(accent().alpha(0.08))
        .child(light)
        .child(said)
        .child(push(app, "welcome-player-cancel", "Cancel", true, |app, tx| app.send(tx, Intent::PlayHere(false))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Backend;
    use crate::model::{DeveloperApp, Engine, Profile};

    struct Nobody;

    impl Backend for Nobody {
        fn send(&mut self, _: &mut State, _: Intent) {}
    }

    /// The page in every state it can be in, asked for in Ukrainian.
    #[test]
    fn every_sentence_of_the_first_run_has_a_translation() {
        let mut app = Tint::new(Nobody);
        let stages = [
            Stage::Off,
            Stage::NoEngine,
            Stage::NoKey,
            Stage::Starting,
            Stage::Pairing("Made Up".into()),
            Stage::Ready,
            Stage::Failed("Playback failed".into()),
            Stage::Expired,
        ];
        let accounts = [Account::SignedOut(None), Account::SignedOut(Some("Playback failed".into())), Account::Authorizing, Account::Restoring, Account::Connected];
        let mut missed = crate::words::untranslated(|| {
            for account in accounts {
                for stage in &stages {
                    // Each of these is there or not by itself, so every pair of them is met.
                    for bits in 0..32 {
                        let is = |bit: u32| bits & (1 << bit) != 0;
                        app.library.account = Some(account.clone());
                        app.library.profile = is(0).then(|| Profile { name: "Made Up".into(), art: None });
                        app.engine = Engine {
                            stage: stage.clone(),
                            has_key: is(0),
                            found: is(1).then(|| "1.0 (made up)".into()),
                            looking: is(2),
                            homebrew: is(3),
                            installing: is(4),
                            trouble: is(4).then(|| "Playback failed".into()),
                            ..Engine::default()
                        };
                        app.settings.plays_here = is(2);
                        app.developer = DeveloperApp { id: is(3).then(|| "made up".into()), built_in: is(3), redirect: String::new() };
                        app.welcome = Welcome {
                            up: true,
                            stays: account == Account::Connected,
                            ahead: is(1),
                            own_app: is(2),
                            client: TextEdit::new("made up"),
                            copied: is(4).then_some(0.0),
                            ..Welcome::default()
                        };
                        for (width, height) in [(600.0, 700.0), (1100.0, 900.0)] {
                            drop(page(&app, width, height, 100.0));
                        }
                    }
                }
            }
        });
        // The one sentence that came from the engine and not from here.
        missed.retain(|words| words != "Playback failed");
        assert!(missed.is_empty(), "not in Ukrainian: {missed:#?}");
    }
}
