#!/bin/bash
# Draws every page in every state to PNGs, at twice the size so each can be laid
# over the Mac's picture of the same state:
#
#     previews/render.sh OUT_DIR [NAME...]
#
# With names (home, home-1220x800, albums-many, …) only those are drawn. Set
# TINT_PREVIEW to a built tint-preview to skip cargo.
set -e
here=$(cd "$(dirname "$0")" && pwd)
out=${1:?"OUT_DIR"}; shift
mkdir -p "$out"
preview() {
    if [ -n "$TINT_PREVIEW" ]; then "$TINT_PREVIEW" "$@"
    else (cd "$here/../../../.." && cargo run -q -p tint-preview -- "$@"); fi
}
# name  wrapper  data  size
states="
playlist playlist playlist 1710x1000
playlist-long playlist playlist-long 1710x1000
playlist-loading playlist playlist-loading 1710x1000
playlist-empty playlist playlist-empty 1710x1000
playlist-locked playlist playlist-locked 1710x1000
playlist-hidden playlist playlist-hidden 1710x1000
playlist-failed playlist playlist-failed 1710x1000
playlist-mosaic playlist playlist-mosaic 1710x1000
album album album 1710x1000
album-loading album album-loading 1710x1000
album-failed album album-failed 1710x1000
songs songs songs 1710x1000
songs-loading songs songs-loading 1710x1000
songs-failed songs songs-failed 1710x1000
home home home 1710x1000
home-1220x800 home home 1220x800
home-940x600 home home 940x600
home-empty home home-empty 1710x1000
home-playlists home home-playlists 1710x1000
albums albums albums 1710x1000
albums-many albums albums-many 1710x1000
albums-loading albums albums-loading 1710x1000
albums-empty albums albums-empty 1710x1000
albums-failed albums albums-failed 1710x1000
artist artist artist 1710x1000
artist-loading artist artist-loading 1710x1000
artist-failed artist artist-failed 1710x1000
search search search 1710x1000
search-idle search search-idle 1710x1000
search-searching search search-searching 1710x1000
search-none search search-none 1710x1000
search-failed search search-failed 1710x1000
stats stats stats 1710x1000
stats-1220x800 stats stats-month 1220x800
stats-940x600 stats stats 940x600
stats-today stats stats-today 1710x1000
stats-empty stats stats-empty 1710x1000
stats-failed stats stats-failed 1710x1000
mix mix mix 1710x1000
mix-940x600 mix mix 940x600
mix-ended mix mix-ended 1710x1000
mix-problem mix mix-problem 1710x1000
mix-preparing mix mix-preparing 1710x1000
mix-running mix mix-running 1710x1000
mix-running-940x600 mix mix-running 940x600
mix-running-notes mix mix-running-notes 1710x1000
mix-starting mix mix-starting 1710x1000
"
echo "$states" | while read -r name wrapper data size; do
    [ -z "$name" ] && continue
    if [ $# -gt 0 ] && [[ " $* " != *" $name "* ]]; then continue; fi
    # The spinner and the messages fade in; let them.
    preview "$here/$wrapper.slint" "$out/$name.png" --size "$size" --scale 2 --data "$here/$data.json" --time 600 2>&1 \
        | grep -v "No edition\|binding can be removed\|^$" || true
done
