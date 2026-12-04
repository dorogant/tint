# The playing surfaces

Now Playing, the Lyrics surface, and the transport, progress and volume the
bottom bar borrows. Ported from the Mac's `NowPlayingView`, `LyricsView`,
`TransportControls`, `ProgressTrack`, `FloatingCover`/`DiscCover` and
`VisualizerView`.

## Exported components

| Component | File | What it is | Reads |
|---|---|---|---|
| `NowPlaying { still }` | now-playing.slint | The whole surface in its panel: cover with ring, title, star, artists, album, progress, transport, volume, lyrics column, the corner buttons, the controls put away, the strip visualizer | `Playback`, `Playing`, `PlayingTheme`, `Theme`, `Window` (go-back) |
| `LyricsSurface { still }` | lyrics.slint | The Lyrics surface: the lyrics, at most 780 wide, in a panel, with the controls button | `Playing`, `PlayingTheme`, `Theme` |
| `LyricsView { still }` | lyrics.slint | The lyrics alone (Now Playing's column uses it) | `Playing` |
| `Transport { compact }` | transport.slint | Shuffle, previous, play, next, repeat; `compact` for the bottom bar | `Playback`, `PlayingTheme` |
| `ProgressTrack { compact }` | progress.slint | The seekable track with times and the hover readout | `Playback`, `PlayingTheme` |
| `VolumeSlider` | progress.slint | Speaker (mutes) and slider | `Playback`, `PlayingTheme` |
| `CoverStage { size, ring, still }` | cover.slint | Disc or card cover that lifts under the pointer; the card sways while `Playing.in-motion`; children go round it | `Playback`, `Playing`, `Visuals`, `Window` |
| `Visualizer { circular }` | visualizer.slint | One `Path` fed by `Playing.visualizer` ([VISUALIZER.md](VISUALIZER.md)) | `Playing`, `PlayingTheme` |
| `TintButton`, `LikeStar`, `Spinner`, `Message`, `Panel`, `ShowControls`, `Pulse` | chrome.slint | Shared pieces | `Playing` (ShowControls) |

`still` is the app's or the system's Reduce Motion: layout changes and lyric
glides happen at once.

Globals: `Playing` (model.slint, this folder's data contract),
`PlayingTheme` and `Curve` (tokens.slint, values to fold into theme.slint),
`PlayingIcons` (icons.slint, written by `previews/draw-icons.py`).

## How lyrics follow

The app sets `Playing.lyrics-lines` once per song and `Playing.current-line`
when the line changes (0.15 s before its time, as the Mac). The list follows
the current line until the listener scrolls; then "Follow lyrics" brings it
back, as does a new `Playing.song`. A click on a line calls
`Playing.seek-to-line(index)` and doesn't resume following. Each change of
line is one 350 ms ease-in-out of the scroll, the plate and the rows' dimming;
neighbours (up to 8 lines apart) glide, longer jumps and the first line land at once.

The synced list creates a row per line (a song has 40–120). The rows have to be
laid out to know where the current one is, which a virtual list only estimates;
the Mac makes the same choice up to 300 lines. Plain lyrics use a `ListView`.

## Previews

```sh
app/ui/playing/previews/draw.sh OUT_DIR [NAME_FILTER]
```

draws every state at 2x: `now-playing-*` (default, lyrics, alone, hidden,
hidden-awake, card, loud, nothing, long, card-long; and at 1220x800 and
940x600; card-sway at three moments), `lyrics-*`
(idle, synced, synced-gap, synced-start, plain, missing, instrumental, failed,
loading, hidden, click), `transport`, `progress`, `icons`, `visualizer-*`.
One by hand:

```sh
cargo run -q -p tint-preview -- app/ui/playing/previews/now-playing.slint out.png \
    --size 1710x1000 --scale 2 --data app/ui/playing/previews/data/now-playing-lyrics.json
```

`python3 previews/visualizer.py` rewrites the visualizer data;
`python3 previews/reflection.py` rewrites the card's reflection for the previews;
`python3 previews/draw-icons.py` rewrites icons.slint.
