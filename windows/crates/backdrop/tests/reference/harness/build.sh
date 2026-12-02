#!/usr/bin/env bash
# Builds the harness that wrote the fixtures in the folder above, from the Mac
# app's own sources: the list scripts/test-background.sh compiles, with
# Harness.swift in place of Tests/BackgroundTests.swift. Needs a Mac.
#
#   build.sh <the repository's root> <a scratch folder>
#   <the scratch folder>/harness <where to write the fixtures>
#
# It opens no window and plays nothing; it draws offscreen with Metal.
set -euo pipefail
ROOT="$(cd "$1" && pwd)"
OUT="$2"
HERE="$(cd "$(dirname "$0")" && pwd)"
mkdir -p "$OUT"
swiftc -swift-version 6 -O -target arm64-apple-macos26.0 \
    "$ROOT/Sources/Floe/Views/ReactiveBackground.swift" \
    "$ROOT/Sources/Floe/Visualization/ReactiveShader.swift" \
    "$ROOT/Sources/Floe/Visualization/BackgroundMotion.swift" \
    "$ROOT/Sources/Floe/Visualization/BeatDetector.swift" \
    "$ROOT/Sources/Floe/Visualization/BeamRig.swift" \
    "$ROOT/Sources/Floe/Visualization/ChladniPlate.swift" \
    "$ROOT/Sources/Floe/Visualization/SpectrumAnalyzer.swift" \
    "$ROOT/Sources/Floe/Visualization/VisualSettings.swift" \
    "$ROOT/Sources/Floe/Images/CoverPalette.swift" \
    "$ROOT/Tests/BackgroundTestSupport.swift" "$HERE/Harness.swift" \
    "$ROOT/Tests/AllocationCounter.swift" "$ROOT/Tests/TestDefaults.swift" \
    -o "$OUT/harness"
