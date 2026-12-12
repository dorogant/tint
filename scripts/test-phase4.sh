#!/usr/bin/env bash
# Real PCM tap tests in Rust, deterministic frequency-response tests in Swift/vDSP.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
export PATH="$HOME/.cargo/bin:$PATH"
# From core/, so rustup uses the Rust release pinned in core/rust-toolchain.toml.
(cd "$ROOT/core" && cargo test --release analysis::tests)
TEMP="$(mktemp -d)"
trap 'rm -rf "$TEMP"' EXIT
# Built for the system the app is built for (Package.swift), not this Mac's: with no
# options Metal compiles shader source in the language of the binary's target, and a
# newer one accepted a shader the app then refused, which took every live background down.
swiftc -swift-version 6 -O -target arm64-apple-macos26.0 "$ROOT/Sources/Floe/Visualization/SpectrumAnalyzer.swift" \
    "$ROOT/Sources/Floe/Visualization/SongMemory.swift" \
    "$ROOT/Sources/Floe/Visualization/ReactiveShader.swift" "$ROOT/Tests/Phase4Tests.swift" -o "$TEMP/phase4-tests"
"$TEMP/phase4-tests"
