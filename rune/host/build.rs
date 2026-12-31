//! Puts into Tint.exe what Windows asks a program for: its icon, its name and version, and a
//! manifest. On a Mac all of that is in the bundle, which scripts/build-rune-app.sh makes.

use rune_update::win_install::resources::{Resources, embed};
use std::path::Path;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=TINT_VERSION");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    // The one `rune/host/src/account.rs` shows in Settings.
    let version = std::env::var("TINT_VERSION").unwrap_or_else(|_| env!("CARGO_PKG_VERSION").into());
    // The icon is scripts/make-icon.swift's drawing (--ico makes the file). Up to 128 pixels its
    // images are bitmaps: what Windows shows for a window it then loads without starting its
    // picture decoder.
    let resources = Resources::new(Path::new("assets/tint.ico"), Path::new("assets/tint.manifest"), "Tint.exe", &version)
        .names("Tint", "Tint", "");
    embed(&resources).expect("Tint.exe has its icon, name and version");
}
