# Tint

A native Spotify client for macOS. It covers everyday listening (your library, search,
playback, lyrics, Spotify Connect) without the embedded browser the official app is
built on, and uses about a sixth of its memory. YouTube Music is there too, as its own
website in a tab of Tint.

![Tint playing a song: the visualizer around the cover, synced lyrics beside it](docs/screenshots/now-playing.jpg)

https://github.com/user-attachments/assets/c8be48e4-fb05-46c6-9cb3-f02fec637562

https://github.com/user-attachments/assets/a8ea6fbd-80d0-4d4a-918d-4289c1b24b92

<img width="1822" height="1185" alt="Screenshot 2026-11-26 at 01 32 02" src="https://github.com/user-attachments/assets/899e817f-eac3-4e84-bca1-471cc386c390" />


Built with SwiftUI, Core Animation and Metal on top of
[Spotify Soloist](https://developer.spotify.com/documentation/soloist) (with optional
[librespot](https://github.com/librespot-org/librespot) fallback). Needs Spotify Premium.

## Features

- Home, playlists, albums, artists, Liked Songs and search
- **YouTube Music**: its own site inside Tint, with Tint's lyrics, live visuals and equalizer
- Official **Spotify Soloist** playback engine by default (works on all Spotify Premium accounts, lossless audio, crossfade & local cache), with optional `librespot` fallback
- A Spotify Connect device: control it from your phone, see the queue, move playback
  between devices
- Synced lyrics that follow the song; click a line to jump to it
- Visualizers and live backgrounds (Fluid, Beams, Rain, Highway and Chladni) that take their colours from the album cover and react to audio via macOS Core Audio Process Tap. Chladni's sand can follow the melody and beat (**Musical**) or settle along the quiet lines of a simulated aluminum plate (**Physical**).
- A ten-band equalizer with presets
- Mixes made to order (mood, energy, no liked or already-heard songs) that you steer while they play
- Your own listening stats
- Media keys and the Control Center player
- English and Ukrainian

## What's new in 0.4.13

- **Hiding the controls keeps the window as it is.** Since 0.4.10 it took the window to full screen. Now a window stays a window and full screen stays full screen; the green button or ⌃⌘F still fills the screen when you want that.

## What's new in 0.4.12

- **YouTube Music plays through its own site.** ⌘2 opens music.youtube.com inside Tint, ⌘1 returns to Spotify. Sign in on Google's page; the site does the browsing, the queue and the streaming, and Tint adds lyrics, live visuals and the equalizer. Python and Node.js are no longer needed, and songs are no longer downloaded.
- **Sign in again after updating.** The earlier sign-in doesn't carry over; Tint deletes its copy and the songs it had saved.

## What's new in 0.4.11

- **YouTube Music.** Sign in on the welcome screen or with ⌘2, and switch accounts in the sidebar (⌘1 and ⌘2). Tint plays the songs itself, gapless, at 256 kbps with Premium. Needs Python 3.10 or newer and Node.js; the sign-in card checks for both and walks you through the rest.
- **Songs start sooner.** Tint finds out where a song is served from before you click: for the row under the pointer, the top of a page and what comes next in the queue.

<p>
  <img width="1822" height="1185" alt="Screenshot 2026-11-26 at 01 32 02" src="https://github.com/user-attachments/assets/1af8bb1a-1732-4fcf-a51a-8a4854948e68" />
<img width="1822" height="1185" alt="Screenshot 2026-12-18 at 16 07 34" src="https://github.com/user-attachments/assets/5bf75528-1456-48c6-8dd5-a42d4fdb027e" />
<img width="1822" height="1185" alt="Screenshot 2026-12-18 at 16 03 15" src="https://github.com/user-attachments/assets/9f67b648-39cd-4a46-b2cd-dbf5827e4fd3" />
<img width="1822" height="1185" alt="Screenshot 2026-12-18 at 16 08 48" src="https://github.com/user-attachments/assets/14cf8cb8-a385-4179-963b-df45e2a7dbf9" />

</p>

## Compared with the official app

The same song playing in both apps, with lyrics on screen:

| | Tint 0.2.0 | Spotify 1.3.10 |
|---|---|---|
| Memory | **190 MB** | 1,135 MB |
| CPU, share of one core | **5.4%** | 12.3% |
| Memory, paused | **188 MB** | 877 MB |
| CPU, paused | **0.0%** | 0.5% |
| Processes | 1 | 7 |

Measured on a MacBook Air (M3, 16 GB) with [`scripts/measure-app.sh`](scripts/measure-app.sh),
which adds up every process of an app over a minute. Tint's visualizer and live
background were off. It is one run per app, so expect your own numbers to differ.
Themes such as Spicetify run inside the official app and start from its numbers.

## Install

You need a Mac with Apple Silicon, macOS 26 or later, and Spotify Premium or a
YouTube Music account (choose **YouTube Music** on the welcome screen and skip steps 3 and 4).

1. [Download Tint](https://github.com/dorogant/tint/releases/latest/download/Tint.zip),
   unzip it and move Tint to Applications.
2. Open Tint. macOS stops it the first time, because the build isn't notarized: choose
   **Done**, then open **System Settings → Privacy & Security** and click **Open Anyway**
   (or run `xattr -dr com.apple.quarantine /Applications/Tint.app` in Terminal).
3. Set up **Spotify Soloist** (Step 1 in Tint): install `soloist` (`brew install --cask spotify-soloist` or via the button in Tint), paste your free **Spotify Soloist API Key** from [developer.spotify.com/dashboard](https://developer.spotify.com/dashboard), press **Connect**, and select **Tint** once in Spotify's Devices menu.
4. Connect your **Library** (Step 2 in Tint) with the Client ID of a free Spotify developer app, which the setup screen walks you through creating.

From then on Tint updates itself: it offers a newer version in the sidebar and under
**Settings → About**, and installs it when you ask.

To build it yourself instead, with the Xcode Command Line Tools and
[Rust](https://rustup.rs) installed:

```sh
git clone https://github.com/dorogant/tint.git
cd tint
scripts/build-app.sh --install --open
```

## Good to know

Tint is unofficial. It is not affiliated with, endorsed by or connected to Spotify;
"Spotify" is a trademark of Spotify AB. By default Tint controls [Spotify Soloist](https://developer.spotify.com/documentation/soloist),
Spotify's official headless Connect client (which users install directly from Spotify or Homebrew;
builds expire every 90 days and can be updated via `brew upgrade --cask spotify-soloist`).
An optional legacy `librespot` engine is also available in Settings for older accounts, though
Spotify no longer issues `librespot` audio keys to newer accounts.

Tint only streams: no downloads and no offline playback. Lyrics come from
[LRCLIB](https://lrclib.net) and belong to their rights holders.

YouTube Music runs as its own website inside Tint: the site does the library, the queue, the
streaming and, without Premium, the advertisements. Tint doesn't copy your browser's cookies or
download songs. Visuals and the equalizer listen to that player's sound, which needs macOS's
System Audio Recording permission. Tint is not affiliated with Google or YouTube, and a change
to the site can break Tint's controls for it.

## More

[docs/REFERENCE.md](docs/REFERENCE.md) has everything else: how Tint works, signing and
build settings, the measurements behind its design, and the tests.

MIT licensed; see [LICENSE](LICENSE). The libraries Tint builds on keep their own
licences, listed in [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md).
