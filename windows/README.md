# Tint for Windows

A separate early build beside the Mac app. Install Spotify Soloist separately,
enter your own Soloist API key in Tint, then select **Tint** from Spotify's device
picker. Now Playing includes cover art, synced lyrics, transport, volume, and five
live backgrounds: Fluid, Beams, Rain, Highway, and Chladni. Choose one from
**Background**; Tint remembers it and uses the current cover's colors. Beams, Rain,
and Highway are single-pass Windows interpretations, not pixel-identical Metal ports.

**Library** is optional: Soloist playback does not need a Spotify Web API login.
To browse, register `http://127.0.0.1:8898/callback` in your Spotify developer
app, paste its **Client ID** (not a client secret or Soloist key), then authorize
in your browser. The refresh token is stored separately using Windows DPAPI.
**Disconnect library** removes that login without ending playback.

Browse Liked Songs, playlists, saved albums, recent plays, or top artists. Search
for tracks, albums, artists, or playlists; open a result to explore it or play
it on Tint. Pin albums, artists, and playlists on this PC; disconnecting the
library also clears its pins. Track rows can be saved to or removed from Liked Songs. **Next page**
and **Back** browse without loading the entire library. **Now Playing** returns
to the player. Spotify Development Mode can restrict playlist contents to owned
or collaborative playlists; a denied request is shown as an error, not an empty list.

Open **Lyrics** from Now Playing to follow the current line as the song plays or
seeks. **Read all** opens the full text; tracks without timestamps show plain
lyrics when available. Opening the pane sends the track title, first artist,
album, and duration to LRCLIB when those details are available. Tint doesn't
send your Spotify credentials or save lyrics to disk.

Chladni uses the measured pitches in the audio to excite modes of a virtual
center-driven square plate. GPU grains collect where the combined vibration is
low; drums scatter them rather than picking a new figure. This is the Mac's
approximate resonance model with a lighter Windows renderer, not a simulation
of a particular physical plate. The Windows effect caps the grain count at
28,000, uses one light texture, and draws at up to 30 FPS. Background motion and
audio analysis stop when Tint is covered, the Library occupies the window, or
Windows animation effects are off.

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
