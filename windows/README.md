# Tint for Windows

A separate early build beside the Mac app. Install Spotify Soloist separately,
enter your own Soloist API key in Tint, then select **Tint** from Spotify's device
picker. The build has Now Playing, cover art, transport, volume and the Fluid
background. It does not yet have the Mac app's library or other backgrounds.

- `crates/`: everything that doesn't draw the interface, in Rust. Each crate builds
  and is tested on a Mac as well as on Windows.
- `app/`: the window, also in Rust. The interface is written in Slint (`app/ui`), a
  native toolkit: no browser engine and no .NET, because the point of Tint on Windows
  is to be light beside a running game. The live background is drawn with wgpu into
  a texture on the same device the interface uses (`app/src/backdrop.rs`).
- `tools/snapshot`: draws every state of the interface to PNGs without a window or a
  GPU (`cargo run -p tint-snapshot -- OUT_DIR [BACKDROP.png] [SCALE]`), for checking
  layout on any machine. It draws no shadows; the real look is the Windows screenshot.
- `scripts/photograph.ps1`: starts the app and saves a picture of the screen.
- `QUICKSTART.txt`: setup and what to try, included in the test zip with `Tint.exe`.

Nobody working on this has a Windows PC. `.github/workflows/windows.yml` builds it on
GitHub's Windows machine on every push to the `windows` branch, runs the tests, starts
the app and uploads screen pictures, the app's log and `Tint-windows.zip`.
