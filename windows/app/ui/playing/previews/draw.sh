#!/bin/sh
# Draws every preview of the playing surfaces to PNGs at twice their size.
#   app/ui/playing/previews/draw.sh OUT_DIR [NAME_FILTER]
# Run from anywhere; it builds and runs tools/preview (tint-preview).
set -e
out=${1:?usage: draw.sh OUT_DIR [NAME_FILTER]}
filter=${2:-}
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../../.." && pwd)
mkdir -p "$out"
cd "$root"

draw() { # name file size data [extra...]
    name=$1; file=$2; size=$3; data=$4; shift 4
    case "$name" in *"$filter"*) ;; *) return ;; esac
    cargo run -q -p tint-preview -- "$here/$file" "$out/$name.png" --size "$size" --scale 2 \
        ${data:+--data "$here/data/$data.json"} "$@" 2>&1 | grep -v "No edition" || true
}

# long: a title too long for two lines; card-long: the card paused, with one;
# card-sway: the card swaying (draw with --time; the previews' renderer shows
# its light crossing but not its narrowing, which only the GPU renderer draws).
for state in default lyrics alone hidden hidden-awake card loud nothing long card-long; do
    draw "now-playing-$state" now-playing.slint 1710x1000 "now-playing-$state"
done
for size in 1220x800 940x600; do
    for state in default lyrics alone hidden card long; do
        draw "now-playing-$state-$size" now-playing.slint "$size" "now-playing-$state"
    done
done
for state in idle synced synced-gap synced-start plain missing instrumental failed loading hidden; do
    draw "lyrics-$state" lyrics.slint 1710x1000 "lyrics-$state"
done
draw lyrics-synced-940x600 lyrics.slint 940x600 lyrics-synced
# A line under the pointer: hovered at the top of the window, one more step in.
draw lyrics-click lyrics.slint 1710x1000 lyrics-synced --click 700,620
for time in 0 2850 5700; do
    draw "now-playing-card-sway-$time" now-playing.slint 1220x800 now-playing-card-sway --time "$time"
done
draw transport transport.slint 600x200 playing
draw transport-on transport.slint 600x200 transport-on
draw progress progress.slint 600x260 playing
draw icons icons.slint 800x340 ""
for kind in rays-ring bars-ring wave-ring rays-strip bars-strip wave-strip; do
    for level in rest loud; do
        draw "visualizer-$kind-$level" visualizer.slint 560x520 "visualizer-$kind-$level"
    done
done
