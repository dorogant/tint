//! What can be asked for from the menu bar, and with which keys (`FloeApp`'s
//! commands on the Mac). Windows has no menu bar over a window that draws its
//! own top: there the same table is only keys, those Spotify's own app has.

use crate::app::{Intent, Tint};
use crate::navigation::{Service, Surface};
use crate::player::volume::louder;
use crate::transport::Command;
use crate::words;
use crate::youtube::{self, Action};
use rune::{App, AppHandle, Key, KeyEvent, KeyPlatform, Keybind, Label, MenuItem, Mods, Shortcut, Tx};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

struct Order {
    /// In English.
    title: &'static str,
    /// What is pressed for it on a Mac, and elsewhere. Several, with commas between.
    keys: [&'static str; 2],
    act: fn(&mut Tint, &mut Tx),
}

const fn order(title: &'static str, keys: [&'static str; 2], act: fn(&mut Tint, &mut Tx)) -> Order {
    Order { title, keys, act }
}

/// Each menu with its groups. The first is the app's own, where a Mac keeps Settings.
const MENUS: [(&str, &[&[Order]]); 3] = [
    ("", &[&[order("Settings…", ["mod+comma"; 2], |app, tx| app.open_settings(None, tx))]]),
    (
        "View",
        &[
            &[
                order("Back", ["mod+[", "alt+left, mod+[, browserback"], back),
                order("Search", ["mod+f"; 2], search),
            ],
            &[
                order("Spotify Library", ["mod+1"; 2], |app, _| library(app, Service::Spotify)),
                order("YouTube Music Library", ["mod+2"; 2], |app, _| library(app, Service::YouTubeMusic)),
                order("Now Playing", ["mod+3"; 2], |app, tx| over(app, Surface::NowPlaying, tx)),
                order("Lyrics", ["mod+4"; 2], |app, tx| over(app, Surface::Lyrics, tx)),
            ],
            &[order("Queue", ["mod+u"; 2], queue)],
        ],
    ),
    (
        "Playback",
        &[
            &[
                order("Play/Pause (Space)", [""; 2], |app, tx| transport(app, Command::TogglePlayPause, tx)),
                order("Next", ["mod+right"; 2], |app, tx| transport(app, Command::Next, tx)),
                order("Previous", ["mod+left"; 2], |app, tx| transport(app, Command::Previous, tx)),
            ],
            &[
                order("Volume Up", ["mod+up"; 2], |app, tx| louder(app, 0.1, tx)),
                order("Volume Down", ["mod+down"; 2], |app, tx| louder(app, -0.1, tx)),
            ],
            &[
                order("Shuffle", ["mod+alt+s", "mod+s"], |app, tx| transport(app, Command::Shuffle, tx)),
                order("Repeat", ["mod+alt+r", "mod+r"], |app, tx| transport(app, Command::CycleRepeat, tx)),
            ],
        ],
    ),
];

/// First in the app's own menu, under About, in a build that knows where its releases are.
const UPDATES: Order = order("Check for Updates…", [""; 2], crate::updates::look);

/// This is such a build.
static UPDATES_ON: AtomicBool = AtomicBool::new(false);

// The menu bar can be reached over an open Settings sheet, which keys can't.
fn back(app: &mut Tint, tx: &mut Tx) {
    if app.preferences.open.is_some() {
        app.close_settings();
    } else if youtube::in_view(app) {
        // The site's pages have a way back of their own.
        app.send(tx, Intent::YouTube(Action::Back));
    } else {
        app.go_back(tx);
    }
}

/// Goes to Search with its field ready, where there is one to go to: on YouTube
/// Music's side that is the site's own.
fn search(app: &mut Tint, tx: &mut Tx) {
    if youtube::chosen(app) {
        uncover(app);
        youtube::search(app, tx);
    } else if app.can_search() {
        uncover(app);
        crate::search::begin(app, tx);
    }
}

fn library(app: &mut Tint, service: Service) {
    uncover(app);
    app.nav.show(Surface::Library);
    app.nav.show_service(service);
}

fn over(app: &mut Tint, surface: Surface, tx: &mut Tx) {
    uncover(app);
    app.show_over(surface, tx);
}

fn queue(app: &mut Tint, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    app.close_settings();
    crate::connect::show_queue(app, tx);
}

/// Closes what stands over the page.
fn uncover(app: &mut Tint) {
    app.close_settings();
    app.toolbar.close();
}

fn transport(app: &mut Tint, command: Command, tx: &mut Tx) {
    // Keys held down ask once. Those for the volume go on asking.
    if !tx.key_repeat() {
        app.send(tx, Intent::Transport(command));
    }
}

impl Order {
    fn is(&self, event: &KeyEvent, tx: &Tx) -> bool {
        let keys = self.keys[usize::from(tx.key_platform() != KeyPlatform::Mac)];
        Keybind::new(keys).matches_tx(event, tx)
    }
}

/// The arrows by themselves are the songs' too, wherever nothing else moves with them. The site has its own for them,
/// and a field whose caret is at its end lets one through.
fn skips(event: &KeyEvent, tx: &Tx) -> Option<Command> {
    if event.mods != Mods::NONE || tx.text_focused() || youtube::has_the_keyboard(tx) {
        return None;
    }
    match event.key {
        Key::Right => Some(Command::Next),
        Key::Left => Some(Command::Previous),
        _ => None,
    }
}

/// F by itself opens Search, as ⌘F does, wherever nobody types. It is the key that counts and not its letter, which is
/// an "а" on a Ukrainian keyboard. A dialog that has the keyboard keeps it (Settings has every key by then), the site
/// has an F of its own, and over Google's page it is somebody's address that begins with one.
fn finds(app: &Tint, event: &KeyEvent, tx: &Tx) -> bool {
    let theirs = tx.text_focused() || tx.focus_within("save-sheet") || youtube::has_the_keyboard(tx) || youtube::signing_in(app);
    !theirs && Keybind::new("f").matches_tx(event, tx)
}

/// Keys nothing with focus took: a text field keeps its own ⌘← and ⌘→.
pub(crate) fn on_key(app: &mut Tint, event: &KeyEvent, tx: &mut Tx) -> bool {
    let order = MENUS.iter().flat_map(|(_, groups)| groups.iter()).flat_map(|group| group.iter()).find(|order| order.is(event, tx));
    if let Some(order) = order {
        (order.act)(app, tx);
        return true;
    }
    if finds(app, event, tx) {
        if !tx.key_repeat() {
            search(app, tx);
            app.search.by_letter = true;
        }
        return true;
    }
    let skip = skips(event, tx);
    if let Some(command) = skip {
        transport(app, command, tx);
    }
    skip.is_some()
}

/// The menus, in the language the window speaks.
fn items() -> Vec<MenuItem<Tint>> {
    let mut items = Vec::new();
    if UPDATES_ON.load(Ordering::Relaxed) {
        items.push(MenuItem::new(words::t(UPDATES.title), UPDATES.act).id(UPDATES.title));
    }
    for (menu, groups) in MENUS {
        for (index, group) in groups.iter().enumerate() {
            if index > 0 {
                items.push(MenuItem::separator().menu(menu));
            }
            for order in group.iter() {
                let item = MenuItem::with_action(words::t(order.title), |app: &mut Tint, tx| {
                    // Over another page a song's menu has nothing left to stand by.
                    crate::library::song::dismiss(app);
                    (order.act)(app, tx);
                });
                let mut item = item.id(order.title);
                if !menu.is_empty() {
                    item = item.menu(menu);
                }
                // The window hears the keys first, and does what the menu would.
                if let Ok(keys) = order.keys[0].parse::<Shortcut>() {
                    item = item.key_equivalent(keys).keys_first();
                }
                items.push(item);
            }
        }
    }
    items
}

/// The one window's, for the menus to be made again when what they say changes.
static HANDLE: OnceLock<AppHandle<Tint>> = OnceLock::new();

/// Gives the window its menus, on a system that has a bar for them.
pub(crate) fn attach(app: App<Tint>) -> App<Tint> {
    if !cfg!(target_os = "macos") {
        return app;
    }
    let _ = HANDLE.set(app.handle());
    items().into_iter().fold(app, App::menu_item)
}

/// What Rune names by itself (a text field's Copy and Paste, the window's own
/// buttons, a menu's title), in Ukrainian.
fn label(label: Label<'_>) -> Option<String> {
    match label {
        Label::Menu(name) => words::in_ukrainian(&format!("{name} menu")),
        other => words::in_ukrainian(&rune::labels::english(other)),
    }
}

/// The window speaks another language now: so do its menus.
pub(crate) fn speak() {
    let ukrainian = words::ukrainian();
    rune::set_labels(move |name| if ukrainian { label(name) } else { None });
    renew();
}

/// This build can look for a newer Tint, and its menu has that from now on.
pub(crate) fn offer_updates() {
    if !UPDATES_ON.swap(true, Ordering::Relaxed) {
        renew();
    }
}

fn renew() {
    if let Some(handle) = HANDLE.get() {
        let _ = handle.set_menu(items());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn orders() -> impl Iterator<Item = &'static Order> {
        MENUS.iter().flat_map(|(_, groups)| groups.iter()).flat_map(|group| group.iter())
    }

    #[test]
    fn every_menu_is_named_in_ukrainian() {
        for order in orders().chain([&UPDATES]) {
            assert!(words::in_ukrainian(order.title).is_some(), "{}", order.title);
        }
        let ours = MENUS.iter().filter(|(menu, _)| !menu.is_empty()).map(|(menu, _)| Label::Menu(menu));
        let runes = [
            Label::Menu("Edit"),
            Label::Menu("Window"),
            Label::About("Tint"),
            Label::Services,
            Label::Hide("Tint"),
            Label::HideOthers,
            Label::ShowAll,
            Label::Quit("Tint"),
            Label::Undo,
            Label::Redo,
            Label::Cut,
            Label::Copy,
            Label::Paste,
            Label::SelectAll,
            Label::LearnSpelling,
            Label::NoGuesses,
            Label::StartDictation,
            Label::EmojiAndSymbols,
            Label::Minimize,
            Label::Maximize,
            Label::Restore,
            Label::Zoom,
            Label::Close,
            Label::BringAllToFront,
        ];
        for name in ours.chain(runes) {
            let english = rune::labels::english(name);
            assert!(label(name).is_some_and(|words| words != english), "{english}");
        }
    }

    /// Two orders with the same keys, or keys a menu can't show, are found here and not by a listener.
    #[test]
    fn no_two_orders_share_their_keys() {
        for (index, platform) in [KeyPlatform::Mac, KeyPlatform::Windows].into_iter().enumerate() {
            let chords: Vec<_> = orders().flat_map(|order| Keybind::new(order.keys[index]).chords_on(platform).to_vec()).collect();
            for (at, chord) in chords.iter().enumerate() {
                assert!(chords[at + 1..].iter().all(|other| !chord.same_keys(other, platform)), "{chord}");
            }
        }
        for order in orders().filter(|order| !order.keys[0].is_empty()) {
            assert!(order.keys[0].parse::<Shortcut>().is_ok(), "{}", order.keys[0]);
        }
    }
}
