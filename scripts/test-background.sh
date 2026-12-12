#!/usr/bin/env bash
# Production Metal rendering with synthetic inputs, no Spotify login or network.
# Set FLOE_BACKGROUND_PREVIEWS=<dir> to also write the rendered frames as PNGs.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TEMP="$(mktemp -d)"
trap 'rm -rf "$TEMP"' EXIT
# Built for the system the app is built for (Package.swift), not this Mac's: with no
# options Metal compiles shader source in the language of the binary's target, and a
# newer one accepted a shader the app then refused, which took every live background down.
swiftc -swift-version 6 -O -target arm64-apple-macos26.0 \
    "$ROOT/Sources/Floe/Views/ReactiveBackground.swift" \
    "$ROOT/Sources/Floe/Visualization/ReactiveShader.swift" \
    "$ROOT/Sources/Floe/Visualization/BackgroundMotion.swift" \
    "$ROOT/Sources/Floe/Visualization/BeatDetector.swift" \
    "$ROOT/Sources/Floe/Visualization/BeamRig.swift" \
    "$ROOT/Sources/Floe/Visualization/ChladniPlate.swift" \
    "$ROOT/Sources/Floe/Visualization/PhysicalPlate.swift" \
    "$ROOT/Sources/Floe/Visualization/SpectrumAnalyzer.swift" \
    "$ROOT/Sources/Floe/Visualization/SongMemory.swift" \
    "$ROOT/Sources/Floe/Visualization/VisualSettings.swift" \
    "$ROOT/Sources/Floe/Images/CoverPalette.swift" \
    "$ROOT/Tests/BackgroundTestSupport.swift" "$ROOT/Tests/BackgroundTests.swift" \
    "$ROOT/Tests/AllocationCounter.swift" "$ROOT/Tests/TestDefaults.swift" \
    -o "$TEMP/background-tests"
"$TEMP/background-tests"
