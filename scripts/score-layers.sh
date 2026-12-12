#!/usr/bin/env bash
# Scores the analyzer's layers against real instruments: families of GarageBand's
# Apple Loops mixed with their parts known (Tests/StemScore.swift). A measurement,
# not a pass/fail suite: run it before and after a change to the analysis.
# FLOE_STEMS_ONLY=<name> scores one family. FLOE_STEMS_NATIVE=1 keeps each
# lead's stereo effects. FLOE_STEMS_DETAILS=1 also tests a 26 dB attenuation
# and five individual recordings from outside the arranged families.
# FLOE_STEMS_SAVE_REFERENCE=<new.json> saves isolated drum times. Then set
# FLOE_STEMS_REFERENCE=<same.json> to compare another analyzer on that set.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TEMP="$(mktemp -d)"
trap 'rm -rf "$TEMP"' EXIT
swiftc -swift-version 6 -O ${FLOE_STEMS_FLAGS:--D LEAD_LAYER} \
    "$ROOT/Sources/Floe/Visualization/SpectrumAnalyzer.swift" \
    "$ROOT/Sources/Floe/Visualization/SongMemory.swift" \
    "$ROOT/Tests/StemScore.swift" \
    -o "$TEMP/stem-score"
"$TEMP/stem-score"
