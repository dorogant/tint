#!/usr/bin/env bash
# TV mode's rules without a window: Down on Now Playing, the pointer at the
# bottom bringing the controls back, and whose full screen it is.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TEMP="$(mktemp -d)"
trap 'rm -rf "$TEMP"' EXIT
swiftc -swift-version 6 -O \
    "$ROOT/Sources/Floe/Views/TVMode.swift" "$ROOT/Tests/TVModeTests.swift" \
    -o "$TEMP/tvmode-tests"
"$TEMP/tvmode-tests"
