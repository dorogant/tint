#!/usr/bin/env bash
# Has the last public copy of the Swift app take a release's place for an update, with that app's
# own updater, in a throwaway folder. Nothing that is installed is touched, and nothing is opened.
#
# Usage: scripts/try-swift-update.sh <tag> [<folder>]
#   <tag>     the release to move to, such as v0.5.6: a pre-release too, which no copy is offered
#   <folder>  where to leave the app it became (default: nowhere)
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TAG="${1:?which release? (see the top of this script)}"
REPO=https://github.com/dorogant/tint
TEMP="$(mktemp -d)"
trap 'rm -rf "$TEMP"' EXIT

mkdir "$TEMP/Applications"
curl -fsSL "$REPO/releases/download/v0.4.13/Tint.zip" -o "$TEMP/old.zip"
ditto -x -k "$TEMP/old.zip" "$TEMP/Applications"
APP="$TEMP/Applications/Tint.app"
swiftc -swift-version 6 -parse-as-library \
    "$ROOT/Sources/Floe/Updates/UpdateFeed.swift" "$ROOT/Sources/Floe/Updates/UpdateInstaller.swift" \
    "$ROOT/Tests/UpdateTrial.swift" -o "$TEMP/trial"
"$TEMP/trial" "$APP" "https://api.github.com/repos/${REPO#https://github.com/}/releases/tags/$TAG"

codesign --verify --strict "$APP"
[[ "v$(plutil -extract CFBundleShortVersionString raw "$APP/Contents/Info.plist")" == "$TAG" ]]
# This app, and not another Swift one.
grep -qa "tint-rune/rune/latest.json" "$APP/Contents/MacOS/Tint"
echo "PASS: Tint 0.4.13 takes $TAG, and what stands there then is Tint on Rune, whole"
if [[ -n "${2:-}" ]]; then ditto "$APP" "$2/Tint.app"; fi
