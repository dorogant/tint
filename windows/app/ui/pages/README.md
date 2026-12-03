# The library's pages

The Mac's library pages in Slint: Home, Liked Songs, Albums, a playlist, an album,
an artist and Search. Each page is a component that fills whatever it is placed in
(the content panel), scrolls itself, and reads only its own global from
`model.slint` plus `Pages` (and `Playback` from `../state.slint` for what is playing).

| Component | File | Reads | Mac source |
|---|---|---|---|
| `HomePage` | `discover.slint` | `HomeData`, `Pages` | `Views/DiscoverPages.swift` (`HomeView`) |
| `ArtistPage` | `discover.slint` | `ArtistData`, `Pages` | `Views/DiscoverPages.swift` (`ArtistView`) |
| `AlbumsPage` | `albums.slint` | `AlbumsData`, `Pages` | `Views/AlbumsView.swift` |
| `SearchPage` | `search.slint` | `SearchData`, `Pages` | `Views/SearchView.swift` |
| `PlaylistPage` | `collection.slint` | `PlaylistData`, `Pages` | `Views/CollectionPages.swift` |
| `AlbumPage` | `collection.slint` | `AlbumData`, `Pages` | `Views/CollectionPages.swift` |
| `SongsPage` | `collection.slint` | `SongsData`, `Pages` | `Views/CollectionPages.swift` |

Every page has `in-out property <length> content-y`, its scroll offset (0 or less).

The pieces they are made of:

- `cards.slint`: `CardView`, `ShortcutTile`, `SongTile`, `HoverPlayButton`, `Shelf`
- `albums.slint`: `CardGrid`, a grid of cards that builds only the rows in view
- `track-list.slint`: `TrackList`, `TrackRows` (only the rows in view), `TrackRowView`, `TrackHeader`, `TrackMenu`
- `page-header.slint`: `PageHeader`, `PagePlaceholder`, `LikedCover`
- `list-tools.slint`: `ListTools`, `FindField`, `SortMenu`
- `parts.slint`: `Tap`, `Badge`, `PlayPill`, `RoundButton`, `Capsule`, `SectionHeader`,
  `ShowMoreHeader`, `PageTitle`, `Spinner`, `Loading`, `Message`, `LinkText`, `Scroller`
- `tokens.slint` (`PageTheme`) and `icons.slint` (`PageIcons`): to be folded into `theme.slint` and `kit/icons.slint`

## Long lists

Only what is in view is built: `TrackRows` keeps as many row elements as fit the
visible height plus one, and `CardGrid` as many rows of cards. Both tell the app
which rows they have built, through `rows-in-view(first, last)` on `PlaylistData`,
`SongsData`, `SearchData` and `AlbumsData`, so it loads covers for those only.
Home's tiles (at most 8) and recent songs (at most 12) are bounded and all built;
a shelf builds the cards that fit its width plus one.

## Previews

`previews/` holds a wrapper per page (`home.slint`, `artist.slint`, `albums.slint`,
`search.slint`, `playlist.slint`, `album.slint`, `songs.slint`) that sets the page in
a stand-in for the window's panel (`panel.slint`), and a JSON file per state, written
by `previews/make-data.py` (run it after changing it). To draw them all, or some:

```sh
previews/render.sh OUT_DIR                     # every page in every state
previews/render.sh OUT_DIR home home-940x600   # just those
```

Each is drawn at 2x so it can be laid over the Mac's picture of the same state
(`scripts/test-layout.sh` with `FLOE_LAYOUT_SIZE=compact`). One by hand:

```sh
cd windows   # the Cargo workspace
cargo run -q -p tint-preview -- app/ui/pages/previews/home.slint out.png \
    --size 1220x800 --scale 2 --data app/ui/pages/previews/home.json
```

The renderer prints every `rows-in-view` the lists send, and `--click X,Y` prints
the callbacks a click fires.
