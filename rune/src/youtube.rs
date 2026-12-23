//! YouTube Music's page: the site itself, in a web view this computer has
//! already (`YouTubeConnectView` on the Mac). The host makes the web view and
//! puts it in a slot. Here are the card that offers to open it, the line of
//! controls above it, and what stands in its place when there is nothing to show.
//!
//! The site brings its own library, search and player bar, so its page takes the
//! sidebar's room as well, and Tint's bar leaves it alone.
//!
//! A listener who has asked for it (Settings) sees it in Tint's look instead: the host has the page put
//! on Tint's colours and leave its menu and its bar out, and the window has its own sidebar and bar
//! around it, as beside Spotify's pages. The site's name, its search and its sign-in stay the site's.

use crate::app::{Intent, State, Tint};
use crate::icons::{BACK, UP};
use crate::navigation::{Service, Surface};
use crate::theme::{BLACK, SECONDARY, TROUBLE, WHITE, accent, accent_hover};
use crate::words::{fill, t};
use rune::{Color, El, Icon, Key, KeyEvent, NativeView, PopupItem, PopupMenu, Tx, col, el, icon, row, spacer};

/// What the listener asks of the site's page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Bring the site into Tint, on this run and on every later one.
    Open,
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
    /// Open the site in the listener's browser, which has nothing to do with the page here.
    Browser,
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
    /// The site has a page before this one.
    pub can_go_back: bool,
    /// The site isn't what Tint's look was made for: it has changed, and stands as it is.
    pub strange: bool,
    /// Which of its places the site shows in Tint's look. None on any other page of it.
    pub place: Option<Place>,
    /// An advertisement sounds. The site's own bar has what belongs to it.
    pub advert: bool,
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
}

/// The site's page is the one showing.
pub fn in_view(state: &State) -> bool {
    chosen(state) && state.nav.web_library()
}

/// The site has Tint's look on. A sign-in on Google's page never has, nor has a site that has changed.
pub fn dressed(state: &State) -> bool {
    let site = &state.youtube;
    let there = matches!(site.stage, Stage::Loading | Stage::Ready) && site.slot.is_some();
    there && !state.settings.youtube_original && !site.strange && site.host.as_deref().is_none_or(|host| host == HOST)
}

/// The site shows under a bar of its own, with more on it than Tint's, and two
/// bars stacked read as a mistake. Tint's stays under that page only for a
/// Spotify song, which the site's bar can't control. In Tint's look it is the other way round, but for
/// an advertisement, whose links and marks are on the site's bar.
pub(crate) fn has_the_bar(state: &State) -> bool {
    in_view(state) && (!dressed(state) || state.youtube.advert) && (state.player.track.is_none() || state.player.service != Service::Spotify)
}

/// The site has been opened, and its side of the window is the one chosen.
pub(crate) fn chosen(state: &State) -> bool {
    state.nav.service() == Service::YouTubeMusic && state.youtube.opened()
}

/// To the site's own search field, from wherever the listener is.
pub(crate) fn search(app: &mut Tint, tx: &mut Tx) {
    app.nav.show(Surface::Library);
    // The site puts the caret in its field; the keyboard has to be the web view's for it to be typed in.
    tx.focus(SITE, false);
    app.send(tx, Intent::YouTube(Action::Search));
}

/// The site has it once it was clicked or its search was asked for.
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
    let head = s.px(40.0);
    let room = height - head - under;
    let body = match &app.youtube.slot {
        Some(slot) if !app.youtube.blank() => el().key(SITE).size(width, room).native_view(slot),
        _ => couldnt(app).size(width, room),
    };
    s.panel().key("youtube").instant_changes().size(width, height).child(header(app, width, head)).child(body)
}

/// The site in Tint's look, on the panel any other page stands on.
pub(crate) fn plain(app: &Tint, width: f32, height: f32, under: f32) -> El {
    let slot = app.youtube.slot.as_ref().expect("a site that is dressed has a slot");
    let site = el().key(SITE).size(width, height - under).native_view(slot);
    app.scale().panel().key("youtube").instant_changes().size(width, height).child(site)
}

/// What can be done about the page, for the row of the service in the sidebar.
pub(crate) fn menu(tx: &mut Tx, at: impl Into<rune::PopupAnchor>) {
    let menu = PopupMenu::new()
        .item(PopupItem::new("reload", t("Reload")))
        .item(PopupItem::new("browser", t("Open in Browser")))
        .separator()
        .item(PopupItem::new(SIGN_OUT, t("Sign Out of YouTube Music")));
    tx.popup_menu(menu, at, |app: &mut Tint, picked: Option<&str>, tx: &mut Tx| {
        let action = match picked {
            Some("reload") => Action::Reload,
            Some("browser") => Action::Browser,
            Some(SIGN_OUT) => Action::SignOut,
            _ => return,
        };
        app.send(tx, Intent::YouTube(action));
    });
}

fn header(app: &Tint, width: f32, height: f32) -> El {
    let s = app.scale();
    let site = &app.youtube;
    let shortcut = if cfg!(target_os = "macos") { fill("Show the %@ library (⌘%lld)", &["Spotify", "1"]) } else { fill("Show the %@ library (Ctrl+%lld)", &["Spotify", "1"]) };
    let spotify = way(app, "youtube-leave", &BACK, "Spotify")
        .help(shortcut)
        .help_above()
        .on_press(|app: &mut Tint| app.nav.show_service(Service::Spotify));
    // Everywhere else that is what Tint's bar is for.
    let player = has_the_bar(app).then(|| {
        way(app, "youtube-player", &UP, t("Now Playing")).on_press(|app: &mut Tint, tx: &mut Tx| app.open_player(tx))
    });
    // The window's own Back walks Tint's pages; the site's pages have their own way back.
    let back = glyph(app, "youtube-back", t("Back"), &BACK, site.can_go_back, |app, tx| app.send(tx, Intent::YouTube(Action::Back)));
    let said = match site.stage {
        // With nothing of the site left to see, the page says it at length.
        Stage::Failed if !site.blank() => Some(s.label(t("Couldn’t load YouTube Music."), 12.0, 500.0, 1.0).color(Color::srgb(TROUBLE))),
        Stage::Loading => Some(s.label(t("Loading…"), 12.0, 400.0, SECONDARY)),
        _ => None,
    };
    let mut line = row()
        .size(width, height)
        .px(s.px(12.0))
        .gap(s.px(10.0))
        .center_y()
        .child(spotify)
        .child(back)
        .child(s.label(site.host.as_deref().unwrap_or_default(), 12.0, 400.0, SECONDARY).key("youtube-host").shrink().truncate())
        .child(spacer());
    if let Some(said) = said {
        line = line.child(said.key("youtube-said"));
    }
    line.child(glyph(app, "youtube-reload", t("Reload"), &RELOAD, true, |app, tx| app.send(tx, Intent::YouTube(Action::Reload))))
        .child(button(app, "youtube-browser", t("Open in Browser"), Look::Small, true, Action::Browser))
        .child(glyph(app, ACCOUNT_BUTTON, t("Account"), &ACCOUNT, true, |_, tx| {
            let menu = PopupMenu::new().item(PopupItem::new(SIGN_OUT, t("Sign Out of YouTube Music")));
            tx.popup_menu(menu, ACCOUNT_BUTTON, |app: &mut Tint, picked, tx| {
                if picked == Some(SIGN_OUT) {
                    app.send(tx, Intent::YouTube(Action::SignOut));
                }
            });
        }))
        .children(player)
}

/// A way from the site's page to another of Tint's, at one end of the line above it. The caller says
/// what a press does.
fn way(app: &Tint, key: &'static str, arrow: &'static Icon, place: &str) -> El {
    let s = app.scale();
    row()
        .key(key)
        .h(s.px(24.0))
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

/// Nothing of the site is there: a computer with no connection, or a page whose process ended.
fn couldnt(app: &Tint) -> El {
    let s = app.scale();
    col()
        .key("youtube-failed")
        .center()
        .gap(s.px(10.0))
        .child(s.label(t("Couldn’t load YouTube Music."), 18.0, 700.0, 0.92).role("heading"))
        .child(s.label(t("Check your connection, then try again."), 13.0, 400.0, SECONDARY))
        .child(button(app, "youtube-retry", t("Try again"), Look::Main, true, Action::Reload).mt(s.px(6.0)))
}

/// What YouTube Music's page is until the site is there: an offer to open it, or
/// what this computer lacks for it. It stands where any other page does, beside the sidebar.
pub(crate) fn card(app: &Tint) -> El {
    let s = app.scale();
    let words = |text: &str, size: f32| s.label(text, size, 400.0, SECONDARY).wrap();
    let clearing = app.youtube.stage == Stage::Clearing;
    let browser = button(app, "youtube-browser", t("Open in Browser"), Look::Plain, true, Action::Browser);
    let card = col().key("youtube-card").max_w(s.px(540.0)).gap(s.px(18.0)).child(s.label("YouTube Music", 32.0, 800.0, 0.94).role("heading"));
    if app.youtube.stage == Stage::NoWebView {
        return card
            .child(words(t("Tint shows YouTube Music’s own site in the system’s web view, and this computer doesn’t have one. Microsoft’s free WebView2 Runtime adds it."), 13.0))
            .child(
                row()
                    .gap(s.px(8.0))
                    .child(button(app, "youtube-get", t("Get WebView2"), Look::Main, true, Action::GetWebView))
                    .child(button(app, "youtube-retry", t("Try again"), Look::Plain, true, Action::Open))
                    .child(browser),
            );
    }
    let mut actions = row().gap(s.px(8.0)).center_y().child(button(app, "youtube-open", t("Open YouTube Music"), Look::Main, !clearing, Action::Open)).child(browser);
    if clearing {
        actions = actions.child(s.label(t("Signing out…"), 12.0, 400.0, SECONDARY).key("youtube-clearing"));
    }
    card.child(words(t("Browse and play music on YouTube Music’s own site inside Tint. No extra software or browser import needed."), 13.0))
        .child(words(t("Open the player and sign in on Google’s page to see your library. Older Tint logins don’t carry over."), 13.0))
        // Windows lets a program hear another without asking.
        .children(cfg!(target_os = "macos").then(|| words(t("For live visuals and EQ, allow System Audio Recording when macOS asks. Music still plays without it."), 13.0)))
        .child(actions)
        .child(words(t("If Google won’t sign in here, use your browser. Browser playback is separate from Tint."), 12.0))
}

#[derive(Clone, Copy, PartialEq)]
enum Look {
    /// The one thing to press on a page.
    Main,
    Plain,
    /// In the line above the site.
    Small,
}

fn button(app: &Tint, key: &'static str, title: &str, look: Look, enabled: bool, action: Action) -> El {
    let s = app.scale();
    let (height, inset) = if look == Look::Small { (24.0, 11.0) } else { (28.0, 13.0) };
    let (fill, hover, ink) = if look == Look::Main { (accent(), accent_hover(), BLACK) } else { (WHITE.alpha(0.1), WHITE.alpha(0.16), WHITE.alpha(0.95)) };
    let body = el()
        .key(key)
        .h(s.px(height))
        .px(s.px(inset))
        .center()
        .radius(s.px(height / 2.0))
        .fill(fill)
        .role("button")
        .label(title)
        .child(s.label(title, 12.0, 600.0, 1.0).color(ink));
    if enabled {
        body.focusable(true).hover_fill(hover).on_press(move |app: &mut Tint, tx: &mut Tx| app.send(tx, Intent::YouTube(action)))
    } else {
        body.disabled(true).opacity(0.45)
    }
}

/// A round button with a picture for its name, which a hint spells out: over it, for under it
/// lies the site, and a web view would have a hole cut in it for the words.
fn glyph(app: &Tint, key: &'static str, name: &str, picture: &'static Icon, enabled: bool, press: impl Fn(&mut Tint, &mut Tx) + 'static) -> El {
    let s = app.scale();
    let side = s.px(26.0);
    let body = el().key(key).size(side, side).center().radius(side / 2.0).role("button").label(name);
    let face = |opacity: f32| icon(picture, s.px(16.0)).color(WHITE.alpha(opacity));
    if enabled {
        body.focusable(true).help(name).help_above().hover_fill(WHITE.alpha(0.09)).press_scale(0.94).on_press(press).child(face(0.85))
    } else {
        body.disabled(true).child(face(0.3))
    }
}
