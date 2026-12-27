//! Tint on Rune: the window, over the listener's own Spotify account.

// A release build on Windows is a window and nothing else; a console would open beside it.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod account;
mod alike;
mod artwork;
mod catalog;
mod computer;
mod connect;
#[cfg(windows)]
mod curtain;
#[cfg(windows)]
mod display;
mod engine;
mod front;
#[cfg(target_os = "macos")]
mod heap;
mod history;
mod lamps;
mod looks;
mod lyrics;
mod media;
mod place;
mod relief;
mod remote;
mod search;
mod session;
#[cfg(any(windows, test))]
mod shaders;
mod shelf;
mod sound;
mod updates;
mod vault;
mod youtube;
#[cfg(test)]
mod tests;

use computer::{Bare, This};
use std::sync::Arc;
use vault::Vault;

#[cfg(target_os = "macos")]
#[global_allocator]
static HEAP: heap::Heap = heap::Heap;

/// The name one running copy is known by. Not the Mac app's: both may run.
const ID: &str = "com.antonchurchyn.floe.rune";

/// A window opened by Rune's own switches (`--snap`, `--script`) is there to be
/// photographed: it reads and keeps nothing of the listener's, and starts nothing.
fn photographed() -> bool {
    std::env::args_os().skip(1).any(|argument| argument.to_string_lossy().starts_with("--"))
}

fn vault() -> Vault {
    if photographed() { Vault::default() } else { Vault::open() }
}

fn window() -> tint_ui::app::Tint {
    let app = account::window(vault(), if photographed() { Arc::new(Bare) } else { Arc::new(This) });
    #[cfg(windows)]
    {
        app.watch_display(display::refresh);
        app.cover_full_screen(curtain::draw);
    }
    app
}

fn main() {
    // Two copies would each rewrite the settings and the sign-in the other holds.
    if !photographed() && !rune::single_instance(ID) {
        return;
    }
    // Rune leaves that to the system for an app on a Mac, which sees to each copy by itself: one
    // in Downloads and one in Applications would both run. Quitting takes four seconds at most.
    #[cfg(target_os = "macos")]
    let _ours = match vault().claim(std::time::Duration::from_secs(5)) {
        Ok(ours) => ours,
        Err(other) => return computer::show(other),
    };
    // The one Explorer shows for Tint.exe (build.rs), for the taskbar and Alt+Tab too.
    #[cfg(windows)]
    rune::set_app_icon_resource(1);
    #[cfg(windows)]
    if !photographed() {
        shaders::keep();
    }
    let app = tint_ui::app::window("Tint", window, &[])
        .on_window(|window| {
            media::window(window);
            place::opened(window);
        })
        .on_placement(|app, now, tx| {
            let elsewhere = place::moved(&now);
            if let Some(size) = place::misfit(&now) {
                tx.resize_window(size);
                tx.center_window();
            }
            account::placed(app, now, tx) | elsewhere
        });
    match (account::place(&vault()).inspect(place::returns), place::first()) {
        (Some(last), _) => app.window_placement(last.into()),
        // The usual size isn't right for this screen.
        (None, Some(size)) => app.window_options(rune::WindowOptions::default().physical_size(size)).centered(),
        (None, None) => app.centered(),
    }
    .run();
}
