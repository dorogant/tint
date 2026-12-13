#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TEMP="$(mktemp -d)"
trap 'rm -rf "$TEMP"' EXIT
mkdir -p "$TEMP/home"
swiftc -swift-version 6 -target arm64-apple-macos26.0 \
    "$ROOT/Sources/Floe/API/Models.swift" "$ROOT/Sources/Floe/Core/CoreEvent.swift" \
    "$ROOT/Sources/Floe/YouTube/YouTubePage.swift" "$ROOT/Sources/Floe/YouTube/YouTubeAudio.swift" \
    "$ROOT/Sources/Floe/YouTube/YouTubePlayback.swift" "$ROOT/Tests/YouTubeTests.swift" \
    -o "$TEMP/youtube-tests"
CFFIXED_USER_HOME="$TEMP/home" "$TEMP/youtube-tests"
