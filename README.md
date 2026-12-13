# Tint

A native Spotify client for macOS. It covers everyday listening (your library, search,
playback, lyrics, Spotify Connect) without the embedded browser the official app is
built on, and uses about a sixth of its memory. YouTube Music is there too, as its own
website in a tab of Tint.

![Tint playing a song: the visualizer around the cover, synced lyrics beside it](docs/screenshots/now-playing.jpg)

https://github.com/user-attachments/assets/d1be912e-72f9-47e6-bd91-8671f65c4938

https://github.com/user-attachments/assets/71409bcd-6803-4178-b1d2-96befeec9820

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

## What's new in 0.4.10

- **One click plays a song.** Click the artwork, title, duration or empty space in a row. Click the current song's row to pause or resume. Artist and album names still open their pages.
- **Edit playlists in Tint.** Save a song to several playlists at once, drag it onto a playlist in the sidebar, or reorder and remove songs in playlists you can edit.
- **Returning melodies can bring back a visual motif.** The live backgrounds follow pitch and rhythm more closely. Chladni now offers a choice between Musical mode and a simulated aluminum plate in Physical mode.
- **Leave Now Playing with the Down key.** In TV mode, move the pointer near the bottom of the window to bring the controls back.

## What's new in 0.4.9

- **The visuals hear the right notes.** On most Macs the sound reaches Tint's analysis at 48 kHz, and Tint read it as 44.1 kHz, so every pitch came out 8% low (an A at 440 Hz as 404 Hz). Chladni now draws the figure of the note that is playing, and the visualizer's bands sit where they should.

## What's new in 0.4.8

- **The live background no longer stays frozen** after Tint has been in the background for a while. In 0.4.7 it could stand still through every pause and play until Tint was restarted; now it starts again by itself within a couple of seconds.

## What's new in 0.4.7

- **A paused live background comes to rest** instead of freezing mid-movement. It keeps its light and loses its pace over a second or so: the ink, the rain and the traffic glide to a stop, the sand hops less and less and lies where it is, the beams swing in, and a flash fades out. Pressing play picks it up again at once.
- **Less memory after switching kinds**: a live background gives back what it held when you choose another, 10 MB after Highway and 11 MB after Chladni in a large window.

## What's new in 0.4.6

- **Chladni**: a live background of sand on a metal plate that the song shakes. The plate rings as a real one does, so a held note draws its figure in the sand, a sliding note bends the lines, and noise only makes the sand shiver. Kicks make it hop, a drop throws it off its lines, and louder music moves it faster. **Figure size** sets how large the figures are.
- **The live background has the toolbar's panel to itself**: its switch, the five kinds as tiles, the preset and Auto preset, with the sliders under **Fine-tune**.
- **The cover and the visualizer are set from the cover**: click it on Now Playing.
- **A way back from Now Playing**: the chevron at its top left, or Escape.

## What's new in 0.4.5

- **Rain**: a live background of a wet window at night. It rains harder and the drops run faster as the song gets louder, each kick lands a few heavy drops, and the lights beyond the glass take the cover's colours. The **Rainy** preset uses it, and Auto preset picks it for sad genres.
- **Highway**: the same wet window with a road beyond it. Traffic thickens and speeds up with the song, tail lamps flare on the kick, and a roadside hoarding carries the cover's colours.
- **Lightning** for both, under the checkbox that is the strobe for Beams: a far-off strike every ten seconds or so, on a hit in the music when there is one.
- **Blur**: a slider for how soft the live background's light is, on every kind.
- **The card** in Now Playing catches a soft wash of light as it turns.

## What's new in 0.4.4

- **Albums**: a page in the sidebar with every album you've saved. Home's strip only ever showed the few that fit; it now has a **Show all** link.

## What's new in 0.4.3

- **Mix**: a mix made to order. Say what it should start from (today, this week or your liked songs), its mood, energy and length, and whether to leave out liked or already-heard songs; then steer it while it plays. Suggestions come from [ReccoBeats](https://reccobeats.com), which is sent Spotify track IDs and nothing else.
- **Stats**: your listening in numbers, from a history Tint now keeps on your Mac, beside Spotify's own top artists and songs.
- **Now Playing**: a button that puts the controls away, a like star beside the song's name, and the cover as a plain disc or a swaying card. Rays is the default visualizer.
- **Artist pages** show the artist's popular songs above the discography.
- **Full screen**: the toolbar strip hides with the controls.

## What's new in 0.4.2

- **The visualizer and live background no longer freeze** after switching between apps a few times quickly. Tint could come back believing it wasn't in front, and kept them paused until it was restarted.

## What's new in 0.4.1

- **Tint updates itself**: a newer version is offered in the sidebar and under **Settings → About**, and installed with one click. Only builds carrying Tint's own signature are accepted.
- **A ten-band equalizer** with presets, under **Settings → Playback** (Spotify Soloist).
- **Beams reworked**: patterns mirror about the centre, six beams rise from the floor, and the strobe keeps to the beat.
- **Live backgrounds hear more**: the haze follows the song's lead voice or instrument, and snares and hi-hats are found in dense mixes.

## What's new in 0.4.0

- **Spotify Soloist as the default playback engine**: replaces `librespot` as the default so Tint works on **every** Spotify Premium account (including newer accounts where Spotify blocks `librespot` audio keys with `error audio key 0 1`), with one-click Homebrew install in onboarding, local WebSocket control, and a Core Audio Process Tap (`CATapDescription`) so the visualizer and live background stay audio-reactive.
- **Optional `librespot` fallback**: still available in Onboarding and **Settings → Playback** for older accounts.
- **0.3.0 performance & polish included**: 13–25% faster Metal live backgrounds, ~41% faster synced lyrics layouts with hover dwell, ~3.5× faster `Now Playing → Library` transitions, full idle gating when hidden/minimized, and refreshed sound-disc icon.

<p>
  <img src="docs/screenshots/live-background.jpg" width="49%" alt="The live background, lit in the colours of the cover">
  <img src="docs/screenshots/visual-options.jpg" width="49%" alt="The options for the visualizer and the live background">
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
