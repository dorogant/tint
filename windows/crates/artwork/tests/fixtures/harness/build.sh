#!/usr/bin/env bash
# Compiles the harness with the Mac app's cover-colour source, the one
# scripts/test-palette.sh compiles: build.sh <repository root> <output folder>
set -euo pipefail
ROOT="$1"
OUT="$2"
HERE="$(cd "$(dirname "$0")" && pwd)"
mkdir -p "$OUT"
# Harness.swift has top-level code, so it has to be the file called main.swift.
cp "$HERE/Harness.swift" "$OUT/main.swift"
swiftc -swift-version 6 -O \
    "$ROOT/Sources/Floe/Images/CoverPalette.swift" \
    "$OUT/main.swift" -o "$OUT/harness"
