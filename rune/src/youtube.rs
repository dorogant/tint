//! YouTube Music's page: the site itself, in a web view this computer has
//! already (`YouTubeConnectView` on the Mac). The host makes the web view and
//! puts it in a slot. Here are the card that offers to sign in, the line of
//! controls above the site, and what stands in its place when there is nothing to show.
//!
//! From the first press to the music there are two things to do: sign in on Google's page, and say
//! whether Tint shall redraw the site. While one of them is open, a strip above the page asks for it,
//! for it and nothing else, and has the way back.
//!
//! The site brings its own library, search and player bar, so its page takes the
//! sidebar's room as well, and Tint's bar leaves it alone.
//!
//! A listener who has asked for it (Settings) sees it in Tint's look instead: the host has the page put
//! on Tint's colours and leave its menu and its bar out, and the window has its own sidebar and bar
//! around it, as beside Spotify's pages. The site's name, its search and its sign-in stay the site's.

use crate::app::{Intent, State, Tint};
use crate::components::waits;
use crate::icons::{BACK, LOCK, UP};
use crate::navigation::{Service, Surface};
use crate::settings::Size;
use crate::theme::{BLACK, SECONDARY, TERTIARY, TROUBLE, WHITE, accent, accent_hover};
use crate::words::{fill, t};
use rune::{Color, Curve, Easing, El, Icon, Key, KeyEvent, NativeView, PopupItem, PopupMenu, Tx, col, el, icon, row, spacer};

/// What the listener asks of the site's page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Bring the site into Tint, with nobody signed in. It comes by itself on every later run.
    Open,
    /// To Google's own page for signing in, which leads on to the site.
    SignIn,
    /// Away from Google's pages again, with nothing signed in to.
    Leave,
    /// To one of the site's own places, by its menu.
    Go(Place),
    /// Load the page again, or try once more after it couldn't be.
    Reload,
    /// To the site's page before this one.
    Back,
    /// To the site's own search field.
    Search,
    /// To the site's page of the song that is on, which lists what comes next.
    Queue,
    /// Forget the sign-in and everything else the site keeps in Tint.
    SignOut,
    /// Show where the web view this computer lacks can be had.
    GetWebView,
}

/// What the site's own menu leads to, in its order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Home,
    Explore,
    Library,
}

impl Place {
    pub const ALL: [Place; 3] = [Place::Home, Place::Explore, Place::Library];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stage {
    /// The listener hasn't asked for the site here.
    #[default]
    Unopened,
    /// Signed out, and what the site kept here is still being removed.
    Clearing,
    /// This computer has no web view to show the site in.
    NoWebView,
    Loading,
    Ready,
    /// The last page asked for couldn't be loaded. One loaded before it may still be there.
    Failed,
}

/// The site as the host has it.
#[derive(Default)]
pub struct YouTube {
    pub stage: Stage,
    /// Where the host puts the web view: made when the site is first opened and
    /// kept as long as the window, so the music goes on while another page shows.
    pub slot: Option<NativeView>,
    /// The name of the host whose page is showing, for the listener to see whose
    /// page asks for a password. None until one has loaded, and after one is gone.
    pub host: Option<String>,
    /// Somebody is signed in there, by the site's own word. None until it has said.
    pub signed_in: Option<bool>,
    /// Google's pages were asked for or have come up, and the site hasn't come after them yet.
    pub signing_in: bool,
    /// The site was reached through Google's pages: somebody has just signed in.
    pub came_in: bool,
    /// Google's page asks for a passkey. A Mac gives those to browsers, and not to a page in Tint.
    pub passkey: bool,
    /// There is a page to go back to: on the site one of its own, and never Google's.
    pub can_go_back: bool,
    /// The site isn't what Tint's look was made for: it has changed, and stands as it is.
    pub strange: bool,
    /// The site has come, and Tint's look isn't on it yet.
    pub bare: bool,
    /// Which of its places the site shows in Tint's look. None on any other page of it.
    pub place: Option<Place>,
    /// An advertisement sounds. The site's own bar has what belongs to it.
    pub advert: bool,
    pub site_bar: bool,
    /// Google's page was given the keyboard when it came (`hand_over`).
    pub handed: bool,
}

impl YouTube {
    /// The site's page has the place of the library, whatever became of it.
    pub fn opened(&self) -> bool {
        matches!(self.stage, Stage::Loading | Stage::Ready | Stage::Failed)
    }

    /// Nothing of the site is there to be seen.
    fn blank(&self) -> bool {
        self.slot.is_none() || self.stage == Stage::Failed && self.host.is_none()
    }

    /// The page that is there, or the one on its way, is one of Google's and not the site.
    fn at_google(&self) -> bool {
        self.host.as_deref().map_or(self.signing_in, |host| host != HOST)
    }
}

/// The site's page is the one showing.
pub fn in_view(state: &State) -> bool {
    chosen(state) && state.nav.web_library()
}

/// How many times as large as by itself the site's page is drawn: as the interface round it, against the size it
/// was made for. In Compact it stays as the site has it.
pub fn zoom(state: &State) -> f32 {
    (state.scale().factor / Size::Standard.scale().factor).max(1.0)
}

/// The site has Tint's look on. A sign-in on Google's page never has, nor has a site that has changed.
pub fn dressed(state: &State) -> bool {
    let site = &state.youtube;
    let there = matches!(site.stage, Stage::Loading | Stage::Ready) && site.slot.is_some();
    there && !state.settings.youtube_original && !site.strange && !site.at_google()
}

/// Has the site wear Tint's look or its own from now on. Who has said so once isn't asked about it.
pub fn redraw(state: &mut State, on: bool) {
    (state.settings.youtube_original, state.settings.youtube_look_asked) = (!on, true);
}

/// Nobody has said yet whether Tint shall redraw the site.
fn undecided(state: &State) -> bool {
    state.settings.youtube_original && !state.settings.youtube_look_asked
}

/// What the listener is asked for above the page: one thing at a time.
#[derive(Clone, Copy, PartialEq)]
enum Step {
    /// To sign in, for as long as Google's pages have the room.
    SignIn,
    /// To say how the site shall look, once it is there.
    Look,
}

fn step(state: &State) -> Option<Step> {
    let site = &state.youtube;
    if site.at_google() {
        return Some(Step::SignIn);
    }
    // A site that couldn't be loaded has that to say first, and one that has changed can't be redrawn.
    (site.host.is_some() && site.stage != Stage::Failed && !site.strange && undecided(state)).then_some(Step::Look)
}

/// The site shows under a bar of its own, with more on it than Tint's, and two
/// bars stacked read as a mistake. Tint's stays under that page only for a
/// Spotify song, which the site's bar can't control. In Tint's look it is the other way round, but for
/// an advertisement, whose links and marks are on the site's bar.
pub(crate) fn has_the_bar(state: &State) -> bool {
    in_view(state) && (!dressed(state) || state.youtube.advert || state.youtube.site_bar) && (state.player.track.is_none() || state.player.service != Service::Spotify)
}

/// The site has been opened, and its side of the window is the one chosen.
pub(crate) fn chosen(state: &State) -> bool {
    state.nav.service() == Service::YouTubeMusic && state.youtube.opened()
}

/// The first run's way to this service: its page, with Google's sign-in asked for at once.
pub fn begin(app: &mut Tint, tx: &mut Tx) {
    app.nav.show(Surface::Library);
    app.nav.show_service(Service::YouTubeMusic);
    app.send(tx, Intent::YouTube(Action::SignIn));
}

/// To the site's own search field, from wherever the listener is.
pub(crate) fn search(app: &mut Tint, tx: &mut Tx) {
    app.nav.show(Surface::Library);
    // The site puts the caret in its field; the keyboard has to be the web view's for it to be typed in.
    tx.focus(SITE, false);
    app.send(tx, Intent::YouTube(Action::Search));
}

/// Google's pages have the room, with nothing in them for a search to find.
pub(crate) fn signing_in(state: &State) -> bool {
    in_view(state) && state.youtube.at_google()
}

/// Google's page has the keyboard as soon as it is there: it puts the caret in its own field, and whoever was
/// sent to it types at once.
pub(crate) fn hand_over(state: &mut State, tx: &mut Tx) {
    let there = signing_in(state) && state.youtube.host.is_some() && state.preferences.open.is_none();
    if !std::mem::replace(&mut state.youtube.handed, there) && there {
        tx.focus(SITE, false);
    }
}

/// The site has it once it was clicked or its search was asked for, and Google's page from the start.
pub(crate) fn has_the_keyboard(tx: &Tx) -> bool {
    tx.focus_within(SITE)
}

/// Space plays and pauses in the site by itself, and what a web view didn't use comes to the window
/// after it. True when it was that.
pub(crate) fn on_key(event: &KeyEvent, tx: &Tx) -> bool {
    has_the_keyboard(tx) && matches!(&event.key, Key::Text(text) if text == " ") && !event.mods.cmd
}

/// The site itself, as opposed to the pages of a sign-in.
const HOST: &str = "music.youtube.com";
const SITE: &str = "youtube-site";
const ACCOUNT_BUTTON: &str = "youtube-account";
const SIGN_IN: &str = "sign-in";
const SIGN_OUT: &str = "sign-out";

static RELOAD: Icon = Icon {
    name: "RELOAD",
    view: 24.0,
    body: r#"<path fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M20 12a8 8 0 1 1-2.4-5.7M20 3v5h-5"/>"#,
};
static ACCOUNT: Icon = Icon {
    name: "ACCOUNT",
    view: 24.0,
    body: r#"<path fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M8 12h.1m3.9 0h.1m3.9 0h.1"/>"#,
};

/// The site across the whole of the library's room. `under` is what Tint's bar
/// covers when it is there: a web view is a view of the system's, and one that
/// ran on beneath the bar would have a hole cut in it instead of showing through.
/// Its size changes in one step, whatever else moves: a site is laid out again at
/// every size it is given.
pub(crate) fn page(app: &Tint, width: f32, height: f32, under: f32) -> El {
    let s = app.scale();
    let step = step(app);
    // The strip's room is there before it is, or the site would be laid out twice as it comes.
    let head = s.px(if step.is_some() || undecided(app) { 56.0 } else { 40.0 });
    let top = step.map_or_else(|| header(app, width, head), |step| strip(app, step, width, head));
    let room = height - head - under;
    let body = match &app.youtube.slot {
        Some(slot) if !app.youtube.blank() => site(app, slot, width, room),
        _ => couldnt(app).size(width, room),
    };
    s.panel().key("youtube").instant_changes().size(width, height).child(top).child(body)
}

/// The site in Tint's look, on the panel any other page stands on.
pub(crate) fn plain(app: &Tint, width: f32, height: f32, under: f32) -> El {
    let slot = app.youtube.slot.as_ref().expect("a site that is dressed has a slot");
    app.scale().panel().key("youtube").instant_changes().size(width, height).child(site(app, slot, width, height - under))
}

/// The web view's place. Until its first page has come, and any after it has Tint's look on, the middle of it says what is on
/// its way: a Mac's shows nothing before that, and Windows' is a dark plate, out of which whatever stands over it is cut.
fn site(app: &Tint, slot: &NativeView, width: f32, height: f32) -> El {
    let s = app.scale();
    let nothing = match app.youtube.stage {
        Stage::Loading => app.youtube.host.is_none(),
        Stage::Ready => app.youtube.bare && !app.settings.youtube_original,
        _ => false,
    };
    let coming = nothing.then(|| {
        let what = if app.youtube.at_google() { t("Opening Google’s sign-in page…") } else { t("Opening YouTube Music…") };
        let height = s.px(48.0);
        row()
            .key("youtube-coming")
            .h(height)
            .pl(s.px(22.0))
            .pr(s.px(24.0))
            .gap(s.px(16.0))
            .center_y()
            .radius(height / 2.0)
            .fill(WHITE.alpha(0.07))
            .child(waits(app))
            .child(s.label(what, 14.0, 600.0, 0.92))
    });
    // Keyed: it stands under the strip or by itself, and whoever types there goes on typing.
    let place = col().key("youtube-room").size(width, height).center();
    place.child(el().key(SITE).absolute(0.0, 0.0).size(width, height).native_view(slot)).children(coming)
}

/// What can be done about the page, for the row of the service in the sidebar.
pub(crate) fn menu(app: &Tint, tx: &mut Tx, at: impl Into<rune::PopupAnchor>) {
    let look = if app.settings.youtube_original { t("Use Tint’s look") } else { t("Use YouTube’s look") };
    let menu = PopupMenu::new().item(PopupItem::new("reload", t("Reload"))).item(PopupItem::new("look", look)).separator().item(account(app));
    tx.popup_menu(menu, at, picked);
}

/// The way in where the site says that nobody is signed in, and else the way out.
fn account(state: &State) -> PopupItem {
    if state.youtube.signed_in == Some(false) { PopupItem::new(SIGN_IN, t("Sign In")) } else { PopupItem::new(SIGN_OUT, t("Sign Out of YouTube Music")) }
}

fn picked(app: &mut Tint, picked: Option<&str>, tx: &mut Tx) {
    let action = match picked {
        Some("reload") => Action::Reload,
        Some("look") => {
            let on = app.settings.youtube_original;
            return redraw(app, on);
        }
        Some(SIGN_IN) => Action::SignIn,
        Some(SIGN_OUT) => Action::SignOut,
        _ => return,
    };
    app.send(tx, Intent::YouTube(action));
}

/// What is wanted of the listener right now, where it can't be missed: over the page that it is about.
fn strip(app: &Tint, step: Step, width: f32, height: f32) -> El {
    let s = app.scale();
    let site = &app.youtube;
    let words = |title: El, about: Option<El>| {
        let words = col().key("youtube-words").grow(1.0).shrink().min_w(0.0).gap(s.px(2.0));
        words.child(title.key("youtube-title").wrap()).children(about.map(|about| about.key("youtube-about").wrap()))
    };
    let (loud, quiet) = (|title: &str| s.label(title, 14.0, 700.0, 0.98), |about: &str| s.label(about, 12.0, 400.0, 0.72));
    let line = row().key("youtube-step").size(width, height).px(s.px(12.0)).gap(s.px(12.0)).center_y().fill(accent().alpha(0.16));
    if step == Step::Look {
        // Nobody is told that they are in who isn't, nor who has been for weeks.
        let came_in = site.came_in && site.signed_in != Some(false);
        let (title, about) = if came_in {
            (t("Step 2 of 2 · Let Tint redraw YouTube Music"), t("You’re in. You can switch back at any time."))
        } else {
            (t("Let Tint redraw YouTube Music"), t("You can switch back at any time."))
        };
        let number = came_in.then(|| number(app, "2"));
        let keep = button(app, "youtube-keep", t("Keep YouTube’s look"), Look::Plain, true, |app, _| redraw(app, false));
        let redraw = button(app, "youtube-redraw", t("Redraw it"), Look::Main, true, |app, _| redraw(app, true));
        return line.child(to_spotify(app)).children(number).child(words(loud(title), Some(quiet(about)))).child(row().key("youtube-answers").gap(s.px(8.0)).child(keep).child(redraw));
    }
    let host = site.host.as_deref();
    let cookies = host.is_some_and(|host| host.starts_with("consent."));
    let failed = site.stage == Stage::Failed;
    // The page before the one that didn't come is still there, so it can only be said up here.
    let stuck = failed && !site.blank();
    let (title, about) = if stuck {
        (t("Couldn’t load the page"), t("Check your connection, then try again."))
    } else if cookies {
        // Its two buttons are at the end of a long text, and below the edge of a small window.
        (t("Google asks about cookies"), t("Choose either one at the bottom of the page: the music comes next."))
    } else if site.passkey {
        (t("Passkeys don’t work here"), t("Press “Try another way” on the page, then use your password or a code."))
    } else {
        // Two steps are counted only where the second one comes.
        let title = if undecided(app) { t("Step 1 of 2 · Sign in with your Google account") } else { t("Sign in with your Google account") };
        (title, t("This is Google’s own page. Tint never sees your password."))
    };
    // With nothing of the page there, the middle of the empty room says what there is to say.
    let about = (stuck || !failed).then(|| quiet(about));
    let title = if stuck { loud(title).color(Color::srgb(TROUBLE)) } else { loud(title) };
    let again = stuck.then(|| button(app, "youtube-reload", t("Try again"), Look::Main, true, ask(Action::Reload)));
    // Whose page asks for a password is for the listener to see.
    let whose = host.map(|host| row().key("youtube-whose").gap(s.px(4.0)).center_y().child(s.symbol(&LOCK, 11.0, TERTIARY)).child(s.label(host, 11.5, 400.0, TERTIARY).key("youtube-host")));
    line.child(way(app, "youtube-signin-back", &BACK, t("Back")).on_press(ask(Action::Leave)))
        .children((!stuck && !cookies && undecided(app)).then(|| number(app, "1")))
        .child(words(title, about))
        .children(again)
        .children(whose)
}

/// Which step it is, as a round mark before its words.
fn number(app: &Tint, digit: &'static str) -> El {
    let s = app.scale();
    let side = s.px(26.0);
    el().key("youtube-number").size(side, side).center().radius(side / 2.0).fill(accent()).child(s.label(digit, 14.0, 800.0, 1.0).color(BLACK))
}

fn header(app: &Tint, width: f32, height: f32) -> El {
    let s = app.scale();
    let site = &app.youtube;
    // Everywhere else that is what Tint's bar is for.
    let player = has_the_bar(app).then(|| {
        way(app, "youtube-player", &UP, t("Now Playing")).on_press(|app: &mut Tint, tx: &mut Tx| app.open_player(tx))
    });
    // The window's own Back walks Tint's pages; the site's pages have their own way back.
    let back = glyph(app, "youtube-back", t("Back"), &BACK, site.can_go_back, ask(Action::Back));
    let said = match site.stage {
        // With nothing of the site left to see, the page says it at length.
        Stage::Failed if !site.blank() => Some(s.label(t("Couldn’t load YouTube Music."), 12.0, 500.0, 1.0).color(Color::srgb(TROUBLE))),
        Stage::Loading if site.host.is_some() => Some(s.label(t("Loading…"), 12.0, 400.0, SECONDARY)),
        // Or it looks as if nothing had come of the press on "Redraw it".
        Stage::Ready if site.strange && !app.settings.youtube_original => {
            Some(s.label(t("Using YouTube Music’s original look for now."), 12.0, 500.0, 0.8).shrink().truncate())
        }
        _ => None,
    };
    let mut line = row()
        .size(width, height)
        .px(s.px(12.0))
        .gap(s.px(10.0))
        .center_y()
        .child(to_spotify(app))
        .child(back)
        .child(s.label(site.host.as_deref().unwrap_or_default(), 12.0, 400.0, SECONDARY).key("youtube-host").shrink().truncate())
        .child(spacer());
    if let Some(said) = said {
        line = line.child(said.key("youtube-said"));
    }
    // A site that has changed can't wear Tint's look, though it was asked to.
    let look = app.settings.youtube_original.then(|| button(app, "youtube-look", t("Tint’s look"), Look::Small, true, |app, _| redraw(app, true)));
    line.child(glyph(app, "youtube-reload", t("Reload"), &RELOAD, true, ask(Action::Reload)))
        .children(look)
        .child(glyph(app, ACCOUNT_BUTTON, t("Account"), &ACCOUNT, true, |app, tx| tx.popup_menu(PopupMenu::new().item(account(app)), ACCOUNT_BUTTON, picked)))
        .children(player)
}

/// The site has the sidebar's room, and with it the place where the services are chosen.
fn to_spotify(app: &Tint) -> El {
    let shortcut = if cfg!(target_os = "macos") { fill("Show the %@ library (⌘%lld)", &["Spotify", "1"]) } else { fill("Show the %@ library (Ctrl+%lld)", &["Spotify", "1"]) };
    way(app, "youtube-leave", &BACK, "Spotify").help(shortcut).help_above().on_press(|app: &mut Tint| app.nav.show_service(Service::Spotify))
}

/// A way from the site's page to another of Tint's, at one end of the line above it. The caller says
/// what a press does.
fn way(app: &Tint, key: &'static str, arrow: &'static Icon, place: &str) -> El {
    let s = app.scale();
    // No lower than a finger or a hand that shakes can hit, however small all else is drawn.
    row()
        .key(key)
        .h(s.px(24.0).max(24.0))
        .pl(s.px(6.0))
        .pr(s.px(11.0))
        .gap(s.px(3.0))
        .center_y()
        .radius(s.px(12.0))
        .role("button")
        .label(place)
        .focusable(true)
        .fill(WHITE.alpha(0.1))
        .hover_fill(WHITE.alpha(0.16))
        .child(s.symbol(arrow, 14.0, 0.9))
        .child(s.label(place, 12.0, 600.0, 0.95))
}

/// Nothing of the page is there: a computer with no connection, or a page whose process ended.
fn couldnt(app: &Tint) -> El {
    let s = app.scale();
    let what = if app.youtube.at_google() { t("Couldn’t load Google’s sign-in page.") } else { t("Couldn’t load YouTube Music.") };
    col()
        .key("youtube-failed")
        .center()
        .gap(s.px(10.0))
        .child(s.label(what, 18.0, 700.0, 0.92).role("heading"))
        .child(s.label(t("Check your connection, then try again."), 13.0, 400.0, SECONDARY))
        .child(button(app, "youtube-retry", t("Try again"), Look::Main, true, ask(Action::Reload)).mt(s.px(6.0)))
}

/// What YouTube Music's page is until the site is there: what there is to do, and the one button that
/// begins it. It stands where any other page does, beside the sidebar.
pub(crate) fn card(app: &Tint) -> El {
    let s = app.scale();
    let clearing = app.youtube.stage == Stage::Clearing;
    let card = |steps: Vec<El>, actions: El| {
        let title = s.label("YouTube Music", 32.0, 800.0, 0.94).role("heading");
        col().key("youtube-card").max_w(s.px(540.0)).gap(s.px(26.0)).child(title).child(col().gap(s.px(16.0)).children(steps)).child(actions)
    };
    let actions = row().gap(s.px(8.0)).center_y();
    if app.youtube.stage == Stage::NoWebView {
        let steps = vec![
            todo(app, Some("1"), t("Get Microsoft’s free WebView2."), t("Tint needs it to show YouTube Music.")),
            todo(app, Some("2"), t("Come back here and press “Try again”."), ""),
        ];
        let get = button(app, "youtube-get", t("Get WebView2"), Look::Main, true, ask(Action::GetWebView));
        return card(steps, actions.child(get).child(button(app, "youtube-retry", t("Try again"), Look::Plain, true, ask(Action::Reload))));
    }
    // Who has chosen a look before has only the one thing to do.
    let both = undecided(app);
    let mut steps = vec![todo(app, both.then_some("1"), t("Sign in to YouTube Music."), t("It’s Google’s own page, and Tint never sees your password."))];
    if both {
        steps.push(todo(app, Some("2"), t("Press one button, and Tint redraws it for you."), ""));
    }
    let sign_in = button(app, "youtube-signin", t("Sign in to YouTube Music"), Look::Main, !clearing, ask(Action::SignIn));
    let open = button(app, "youtube-open", t("Listen without an account"), Look::Plain, !clearing, ask(Action::Open));
    // Beside the buttons there isn't the room for it in every size, and under them it moves nothing.
    let signing_out = clearing.then(|| s.label(t("Signing out…"), 12.0, 400.0, SECONDARY).key("youtube-clearing"));
    card(steps, col().gap(s.px(12.0)).child(actions.child(sign_in).child(open)).children(signing_out))
}

/// One thing to do, with its number where it isn't the only one.
fn todo(app: &Tint, digit: Option<&'static str>, what: &str, about: &str) -> El {
    let s = app.scale();
    let mut words = col().shrink().min_w(0.0).gap(s.px(3.0)).child(s.label(what, 15.0, 600.0, 0.94).wrap());
    if !about.is_empty() {
        words = words.child(s.label(about, 13.0, 400.0, SECONDARY).wrap());
    }
    // The number stands beside the first line, however many come after it.
    let digit = digit.map(|digit| {
        let side = s.px(24.0);
        el().size(side, side).mt(s.px(-2.0)).center().radius(side / 2.0).fill(WHITE.alpha(0.12)).child(s.label(digit, 13.0, 700.0, 0.95))
    });
    row().items_start().gap(s.px(12.0)).children(digit).child(words.key("todo-words"))
}

fn ask(action: Action) -> impl Fn(&mut Tint, &mut Tx) + 'static {
    move |app, tx| app.send(tx, Intent::YouTube(action))
}

#[derive(Clone, Copy, PartialEq)]
enum Look {
    /// The one thing to press on a page.
    Main,
    Plain,
    /// In the line above the site.
    Small,
}

fn button(app: &Tint, key: &'static str, title: &str, look: Look, enabled: bool, press: impl Fn(&mut Tint, &mut Tx) + 'static) -> El {
    let s = app.scale();
    let (height, inset) = if look == Look::Small { (24.0, 11.0) } else { (28.0, 13.0) };
    let (fill, hover, ink) = if look == Look::Main { (accent(), accent_hover(), BLACK) } else { (WHITE.alpha(0.1), WHITE.alpha(0.16), WHITE.alpha(0.95)) };
    let mut body = el()
        .key(key)
        .h(s.px(height).max(24.0))
        .px(s.px(inset))
        .center()
        .radius(s.px(height / 2.0))
        .fill(fill)
        .role("button")
        .label(title);
    let mut label = s.label(title, 12.0, 600.0, 1.0).color(ink);
    if enabled && look != Look::Small {
        if app.still.get() {
            let fade = Curve::tween(0.1, Easing::EASE_OUT);
            body = body.press_group().press_fill(fill.alpha(fill.a * 0.78)).press_motion(fade, fade);
            label = label.group_press().press_color(ink.alpha(ink.a * 0.78)).press_motion(fade, fade);
        } else {
            let press = Curve::tween(0.14, Easing::EASE_OUT);
            body = body.press_scale(0.97).press_motion(press, press);
        }
    }
    let body = body.child(label);
    if enabled {
        body.focusable(true).hover_fill(hover).on_press(press)
    } else {
        body.disabled(true).opacity(0.45)
    }
}

/// A round button with a picture for its name, which a hint spells out: over it, for under it
/// lies the site, and a web view would have a hole cut in it for the words.
fn glyph(app: &Tint, key: &'static str, name: &str, picture: &'static Icon, enabled: bool, press: impl Fn(&mut Tint, &mut Tx) + 'static) -> El {
    let s = app.scale();
    let side = s.px(26.0).max(24.0);
    let body = el().key(key).size(side, side).center().radius(side / 2.0).role("button").label(name);
    let face = |opacity: f32| icon(picture, s.px(16.0)).color(WHITE.alpha(opacity));
    if enabled {
        body.focusable(true).help(name).help_above().hover_fill(WHITE.alpha(0.09)).press_scale(0.94).on_press(press).child(face(0.85))
    } else {
        body.disabled(true).child(face(0.3))
    }
}
