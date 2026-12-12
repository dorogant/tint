#!/usr/bin/env bash
# Offscreen pixel checks for the Core Animation views (cover, visualizer, progress track).
# FLOE_LAYER_PREVIEWS=<dir> also writes the rays and the card as PNGs; the card's
# five turns show the picture FLOE_LAYER_COVER names.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TEMP="$(mktemp -d)"
trap 'rm -rf "$TEMP"' EXIT
swiftc -swift-version 6 -O \
    "$ROOT/Sources/Floe/Views/DiscCover.swift" \
    "$ROOT/Sources/Floe/Views/LayerClock.swift" "$ROOT/Sources/Floe/Views/FloatingCover.swift" \
    "$ROOT/Sources/Floe/Views/VisualizerView.swift" "$ROOT/Sources/Floe/Views/ProgressTrack.swift" \
    "$ROOT/Sources/Floe/Visualization/SpectrumAnalyzer.swift" \
    "$ROOT/Sources/Floe/Visualization/SongMemory.swift" \
    "$ROOT/Tests/LayerTestSupport.swift" "$ROOT/Tests/LayerTests.swift" "$ROOT/Tests/AllocationCounter.swift" \
    -o "$TEMP/layer-tests"
"$TEMP/layer-tests"
