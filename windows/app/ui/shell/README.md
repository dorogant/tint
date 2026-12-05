# shell/

The window around the pages: toolbar, sidebar, content panel, bottom bar, status
banner, every panel and menu the chrome opens, Settings, and the first-run setup.
Laid out as the Mac's `RootView.swift`; measurements are Mac Compact points.

## Using it

```slint
import { Frame, LibraryArea, LyricsArea, NowPlayingArea } from "shell/frame.slint";

Frame {
    LibraryArea { /* the page for Window.surface == library */ }
    LyricsArea { /* Lyrics */ }
    NowPlayingArea { /* Now Playing; put it last, it rises over the others */ }
}
```

The pages go in as children (`@children`), one per area. Each area places, clips
and fades itself by `Window.surface`, and its child fills it. The Frame takes the
whole window: preferred 1220x800, minimum 940x600 (`ShellTokens.default-*`,
`minimum-*`). While `Setup.stage != ready` it shows the setup card in place of
everything else. `frame.focus-search()` puts the caret in the toolbar's search.

Escape closes the open panel. With no panel open and the controls put away, it
brings them back, as Down does and as a move of the pointer into the window's
bottom quarter does (`Shell.pointer-stirred` gives the height; the app decides).
A click outside a panel closes it. Space, Down and Escape are taken by the app
before Slint sees them unless a text field has the caret (`app/src/app/keys.rs`);
the frame's own Escape scope is what still answers from inside a panel's field.

## Exported components

| file | component | reads |
|---|---|---|
| frame.slint | `Frame`, `LibraryArea`, `LyricsArea`, `NowPlayingArea`, `GlassPanel` | Shell, Setup, Window, Playing, Theme, ShellTokens (plus everything below, through its parts) |
| toolbar.slint | `Toolbar` | Shell, Window, Pages |
| sidebar.slint | `SidebarView` | Sidebar, Account, Shell |
| bar.slint | `BottomBar` | Playback, Playing, Window, Shell (and the playing folder's `Transport`, `ProgressTrack`, `VolumeSlider`) |
| banner.slint | `StatusBanner` | Shell |
| visual-panels.slint | `BackgroundPanel`, `CoverPanel`, `KindTiles`, `PresetButton`, `Tuning` | Visuals, Playing |
| connect-panels.slint | `QueuePanel`, `DevicesPanel` | Connect |
| menus.slint | `AppearanceMenu`, `AccountMenu`, `TrackMenu`, `PlaylistMenu` | Shell, Account, Sidebar, Playback, Window |
| settings.slint | `SettingsSheet` | Preferences, Shell, Visuals, Playing, Setup, Account |
| setup.slint | `SetupView`, `SetupCard` | Setup |
| popover.slint | `Popover`, `MenuPanel`, `PanelTitle`, `ArrowEdge` | ShellTokens |
| controls.slint | `IconButton`, `TextButton`, `LinkButton`, `Switch`, `Checkbox`, `SliderRow`, `Segmented`, `StepperRow`, `Field`, `Spinner`, `ScrollThumb`, `MenuRow`, `MenuDivider`, `MenuHeading`, `Tip`, `HoverTip` | ShellTokens |

model.slint holds the globals: `Shell`, `Sidebar`, `Account`, `Connect`,
`Visuals`, `Setup` and `Preferences`, with their structs and enums. Every
property and callback is commented there. The local tokens are in tokens.slint
(`ShellTokens`) and the icons in icons.slint (`ShellIcons`).

## Previews

Run these from `windows/` after `cargo build -p tint-preview`. Write the PNGs
outside the repository.

```sh
python3 app/ui/shell/previews/make-data.py      # rewrites every previews/*.json

# the frame: library, now-playing, lyrics, hidden, hidden-awake, nothing-playing,
# banner-{lost,pairing,failed,error}, update, panel-*, settings-*
target/debug/tint-preview app/ui/shell/previews/frame.slint OUT.png \
    --size 1710x1000 --data app/ui/shell/previews/frame-library.json --time 1000
#   also at --size 1220x800 and --size 940x600

# first run: setup-{first-run,found,failed,expired,connecting,resuming,pairing,
# library,library-typed,library-busy,library-failed}
target/debug/tint-preview app/ui/shell/previews/frame.slint OUT.png \
    --size 1220x800 --data app/ui/shell/previews/setup-first-run.json --time 1000

# the two visual panels alone, at the Mac pictures' 2x
target/debug/tint-preview app/ui/shell/previews/visual-panels.slint OUT.png \
    --component BackgroundPanelPreview --scale 2 --data app/ui/shell/previews/background-tuned.json
target/debug/tint-preview app/ui/shell/previews/visual-panels.slint OUT.png \
    --component CoverPanelPreview --scale 2 --data app/ui/shell/previews/cover-panel.json

# parts sheet, sidebar, icons
target/debug/tint-preview app/ui/shell/previews/parts.slint OUT.png --data app/ui/shell/previews/parts.json
target/debug/tint-preview app/ui/shell/previews/sidebar.slint OUT.png --data app/ui/shell/previews/sidebar.json
target/debug/tint-preview app/ui/shell/previews/icons-sheet.slint OUT.png
```

`--time 1000` lets the entrance fades finish. `--click X,Y` (repeatable) presses
at a point, for example to open a toolbar panel and close it again. Panel anchors
in the JSON are where the real buttons sit at 1710x1000.

The software renderer draws no shadows and no blur, so the popovers' one
shadow each and the glass panels' sheen read flatter than they will on a PC.

Every name, account and Client ID in the preview data is made up.
