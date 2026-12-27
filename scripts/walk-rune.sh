#!/usr/bin/env bash
# Walks through Tint on Rune in a real window with e2e (https://e2e.com): presses what a listener would press and looks
# where it leads. It is the study's made-up session, so nothing signs in, sounds or goes over the network, and the window
# stays out of sight and leaves the focus alone. Only on a Mac: e2e reads desktop apps nowhere else yet.
#
# Usage: scripts/walk-rune.sh [what "e2e run" takes: a file, --grep "words", --repeat-each 5]
#        scripts/walk-rune.sh --explore [goals] [-- what "e2e explore" takes: --max-steps 4]
#
# --explore has Claude look for faults by itself, with the Claude Code of whoever starts it and on their plan. Each goal
# is the name of one in prototypes/rune/walks/goals.txt or one of your own in words; without any it is all of that file.
# They run four at a time, for up to ten minutes each. What it reports is a claim: look it up in the source and have a
# test fail over it before it counts.
#
# Whatever starts it needs Accessibility and Screen Recording in System Settings > Privacy & Security.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
WALKS="$ROOT/prototypes/rune/walks"
APP="$ROOT/build/walks/Tint Walks.app"
export PATH="$HOME/.cargo/bin:$PATH"
# e2e counts how it is used unless it is told not to.
export E2E_TELEMETRY_DISABLED=1

EXPLORE=
case "${1:-}" in
    -h|--help) sed -n '2,/^[^#]/s/^# \{0,1\}//p' "$0"; exit 0 ;;
    --explore) EXPLORE=1; shift ;;
esac
if [[ -n $EXPLORE ]] && ! CLAUDE_CODE_EXECUTABLE="${CLAUDE_CODE_EXECUTABLE:-$(command -v claude)}"; then
    echo "Exploring takes Claude Code, signed in: https://claude.com/claude-code" >&2
    exit 2
fi
export CLAUDE_CODE_EXECUTABLE

cargo build --quiet --locked --manifest-path "$ROOT/rune/Cargo.toml" -p tint-rune-study

# Made beside the last one and put in its place whole: explorers may still be at work in that.
NEW="$ROOT/build/walks/new/${APP##*/}"
rm -rf "$NEW"
mkdir -p "$NEW/Contents/MacOS"
cp -c "$ROOT/rune/target/debug/tint-rune-study" "$NEW/Contents/MacOS/"
cat > "$NEW/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleIdentifier</key><string>com.antonchurchyn.floe.rune.walks</string>
    <key>CFBundleName</key><string>Tint Walks</string>
    <key>CFBundleExecutable</key><string>tint-rune-study</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleVersion</key><string>1</string>
    <key>LSMinimumSystemVersion</key><string>26.0</string>
    <key>NSHighResolutionCapable</key><true/>
    <!-- Neither in the Dock nor among the apps one switches to. -->
    <key>LSUIElement</key><true/>
</dict>
</plist>
PLIST
codesign --force --sign - "$NEW" 2>/dev/null
rm -rf "$APP"
mv "$NEW" "$APP"

cd "$WALKS"
fresh=
[[ node_modules/.package-lock.json -nt package-lock.json ]] && fresh=1
# What exploring needs besides is left out of plain walks, and `npm ci` takes away what it leaves out.
if [[ -n $EXPLORE ]]; then
    [[ -n $fresh && -d node_modules/@e2e-dev/acp ]] || npm ci --ignore-scripts --no-audit --no-fund --loglevel=error
elif [[ -z $fresh ]]; then
    npm ci --omit=dev --ignore-scripts --no-audit --no-fund --loglevel=error
fi
[[ -n $EXPLORE ]] || exec node_modules/.bin/e2e run "$@"

# Each goal as "name: goal", with a folder of its own to report to.
OUT=.e2e/explore
mkdir -p "$OUT"
standing=()
while IFS= read -r goal; do [[ $goal == \#* ]] || standing+=("$goal"); done < goals.txt
goals=()
while [[ $# -gt 0 && $1 != -- ]]; do
    asked="goal-$((${#goals[@]} + 1)): $1"
    for goal in "${standing[@]}"; do [[ $goal == "$1: "* ]] && asked="$goal"; done
    goals+=("$asked")
    shift
done
[[ "${1:-}" == -- ]] && shift
[[ ${#goals[@]} -gt 0 ]] || goals=("${standing[@]}")

explore() {
    local name="${1%%: *}" goal="${1#*: }"
    shift
    rm -rf "${OUT:?}/$name"
    node_modules/.bin/e2e explore "$goal" --config explore.config.ts --output "$OUT/$name" --reporter list,markdown "$@" \
        < /dev/null > "$OUT/$name.log" 2>&1 || true
    echo "$name: done"
}
for goal in "${goals[@]}"; do
    while [[ $(jobs -pr | wc -l) -ge 4 ]]; do sleep 1; done
    explore "$goal" "$@" &
done
wait
for goal in "${goals[@]}"; do cat "$OUT/${goal%%: *}/summary.md" || tail -n 20 "$OUT/${goal%%: *}.log"; done
