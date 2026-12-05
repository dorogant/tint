#!/usr/bin/env bash
# Offline checks of playlist editing: the recency order and its file, the
# Add-to-playlist sheet's staged changes, the reorder index math, the
# snapshot-keyed contents cache and the edit endpoints' request bodies.
# Every playlist, song and token is synthetic; no login, network or window.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TEMP="$(mktemp -d)"
trap 'rm -rf "$TEMP"' EXIT
swiftc -swift-version 6 -O \
    "$ROOT/Sources/Floe/Library/PlaylistEditing.swift" "$ROOT/Sources/Floe/API/Models.swift" "$ROOT/Sources/Floe/API/WebAPI.swift" \
    "$ROOT/Sources/Floe/Auth/TokenProviders.swift" "$ROOT/Sources/Floe/Auth/SpotifyOAuth.swift" "$ROOT/Sources/Floe/Auth/SpotifyClientID.swift" \
    "$ROOT/Sources/Floe/Auth/CredentialStore.swift" "$ROOT/Sources/Floe/Auth/LoopbackRedirectServer.swift" \
    "$ROOT/Sources/Floe/Support/Localization.swift" \
    "$ROOT/Tests/LibraryEditTests.swift" -o "$TEMP/library-tests"
"$TEMP/library-tests"
