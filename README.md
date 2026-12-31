# Tint

A native Spotify player for Mac and Windows, written in Rust: live backgrounds in the cover's
colours, synced lyrics on glass, and no embedded browser for Spotify.

![Now Playing: the cover as a disc over the Mercury background, with synced lyrics beside it](docs/screenshots/now-playing.jpg)

![A playlist, with the song's bar under it](docs/screenshots/playlist.jpg)

## Features

- Home, playlists, albums, artists, Liked Songs and search
- Synced lyrics; click a line to jump to it
- Eight backgrounds, seven of which move with the music, and a visualizer
- An equalizer with presets and effects
- Spotify Connect: see the queue, choose the device that plays
- YouTube Music, as its own website inside Tint
- Your own listening stats
- Media keys, TV mode, English and Ukrainian

## Install

You need a Mac with Apple Silicon and macOS 26, or a PC with Windows 10 or 11 (64-bit), and Premium if your music is on Spotify.

1. Download Tint for [Mac](https://github.com/dorogant/tint/releases/latest/download/Tint.zip) or
   [Windows](https://github.com/dorogant/tint/releases/latest/download/Tint-Windows.zip) and unzip it.
2. **Mac:** move **Tint** to Applications and open it. The build isn't notarized, so macOS stops it once:
   choose **Done**, then **System Settings → Privacy & Security → Open Anyway**.
   **Windows:** open `Tint.exe` from a folder where it can stay. If Windows warns you, choose **More info → Run anyway**.
3. Tint asks where your music is, and then for one thing at a time.
   **YouTube Music:** sign in on Google's own page, and say whether Tint shall redraw the site.
   **Spotify:** make a free Client ID on Spotify's site and sign in. To play on this computer as well, press **Set up**
   on Home and bring a key from there. Tint downloads Spotify's own player,
   [Soloist](https://developer.spotify.com/documentation/soloist), and keeps it up to date.

After that Tint tells you about new versions and installs them from **Settings → About**. So does the first
Tint (0.4), which becomes this one: your listening history and your Client ID come along, and you sign in once.

## Build it yourself

With the Xcode Command Line Tools and [Rust](https://rustup.rs) on a Mac:

```sh
git clone https://github.com/dorogant/tint.git
cd tint
scripts/build-rune-app.sh   # makes build/rune/Tint Rune.app
```

The app is in [`rune/`](rune), and [plans/rune-migration.md](plans/rune-migration.md) says how it is built.

**The first Tint**, in SwiftUI and for the Mac alone, ended with
[0.4.13](https://github.com/dorogant/tint/releases/tag/v0.4.13). Its source is [under that tag](https://github.com/dorogant/tint/tree/v0.4.13). The few of its files
that are still in `Sources/` are what the Rust port is tested against.

## Good to know

Tint is unofficial: it is not affiliated with or endorsed by Spotify, Google or YouTube. It streams only: songs
can't be downloaded. Lyrics come from [LRCLIB](https://lrclib.net) and belong to their rights holders. Similar artists
come from [ListenBrainz](https://listenbrainz.org), [MusicBrainz](https://musicbrainz.org) and
[Wikidata](https://www.wikidata.org). The equalizer comes from
[Rustify](https://github.com/Davidonchik/rustify).

MIT licensed, see [LICENSE](LICENSE). The libraries Tint builds on keep their own licences, which come with each
download in `THIRD_PARTY_LICENSES.md`.
