# Tint for Windows

A separate app beside the Mac one, started in December 2026. It is early: this folder
does not yet hold a player.

- `crates/`: everything that doesn't draw the interface, in Rust. Each crate builds
  and is tested on a Mac as well as on Windows.
- `app/`: the window. A Tauri shell: the interface is a web page (`app/ui`), and the
  live background is drawn natively with wgpu on the window underneath it
  (`app/src-tauri/src/backdrop.rs`).
- `scripts/photograph.ps1`: starts the app and saves a picture of the screen.

Nobody working on this has a Windows PC. `.github/workflows/windows.yml` builds it on
GitHub's Windows machine on every push to the `windows` branch, runs the tests, starts
the app and uploads screen pictures, the app's log and `Tint-windows.zip`.
