# Tint for Windows

Tint on Windows, built to look and behave like the Mac app: the same window (toolbar,
sidebar, pages, bottom bar), Now Playing with its cover, visualizer and lyrics
beside it, the Lyrics surface, and the five live backgrounds (Fluid, Beams, Rain,
Highway, Chladni) with the Mac's presets. Install Spotify Soloist separately, enter
your own Soloist API key in Tint, then select **Tint** from Spotify's device picker.

The library is the setup's second step, and Windows can go without it ("Not now";
the account menu offers it later). Register `http://127.0.0.1:8898/callback` in
your Spotify developer app, paste its **Client ID** (not a client secret or Soloist
key) and authorize in your browser. The refresh token is sealed with Windows DPAPI
in its own file. Home, Liked Songs, Albums, playlists, albums, artists and Search
are the Mac's pages; long lists build only the rows in view and load covers for
those alone. Queue and Devices need a second consent that covers playback.

Lyrics come from LRCLIB: the song's title, first artist, album and length are
sent when lyrics are shown. Tint doesn't send your Spotify credentials or keep
lyrics on disk.

As on the Mac, the live background, the visualizer and the listening behind them
run only while a song plays, the window is in front and can be seen, Tint's Reduce
motion is off and Windows' "Animation effects" is on. The progress bar moves four
times a second while a song plays in sight; nothing else keeps a clock.

Not there yet: the Auto preset (its switch stays off), media keys, other languages
than English, and installing an update (the update banner links to the releases
page).

- `crates/`: everything that doesn't draw the interface, in Rust. Each crate builds
  and is tested on a Mac as well as on Windows.
- `app/`: the window, also in Rust. The interface is written in Slint (`app/ui`), a
  native toolkit: no browser engine and no .NET, because the point of Tint on Windows
  is to be light beside a running game. The live background is drawn with wgpu into
  a texture on the same device the interface uses (`app/src/backdrop.rs`).
- `tools/preview`: draws one `.slint` component to a PNG without a window or a GPU
  (`cargo run -p tint-preview -- FILE.slint OUT.png [--size WxH] [--scale S] [--data JSON]`).
  Each folder of `app/ui` keeps its previews and a script that draws them all, for
  laying over the Mac's pictures. It draws no shadows; the real look is the Windows
  screenshot.
- `scripts/photograph.ps1`: starts the app and saves a picture of the screen.
- `QUICKSTART.txt`: setup, where things are, and what to do on a laptop with two
  graphics chips; in the zip with `Tint.exe`. Keep it in step with the interface.

Nobody working on this has a Windows PC. `.github/workflows/windows.yml` builds it on
GitHub's Windows machine on every push to the `windows` branch, runs the tests, starts
the app and uploads screen pictures, the app's log and `Tint-windows.zip`.
