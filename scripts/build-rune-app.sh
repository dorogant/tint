#!/usr/bin/env bash
# Builds "build/rune/Tint Rune.app": Tint on Rune (rune/), for Apple Silicon.
#
# On screen it is called Tint, as the Swift app is. Its file name, bundle ID and saved
# data are its own, so the two can stand side by side. Needs only rustup and the Command
# Line Tools. Nothing it builds is installed, opened or published.
#
# Usage: scripts/build-rune-app.sh [--debug] [--public] [--sign]
#   --debug  a debug build: quicker to make, slower to run
#   --public the copy handed to others (scripts/release-rune.sh): no Spotify client ID built
#            in, whatever is set below, and no names of functions, which are kept for crash
#            reports in build/rune/symbols
#   --sign   seal it with this Mac's certificate. The seal is ad-hoc otherwise: it is
#            another one after every build, and macOS asks again for what it had allowed
#
# Settings, all optional. The first two are an environment variable or a git-ignored
# one-line file at the repo root, as for scripts/build-app.sh:
#   FLOE_SPOTIFY_CLIENT_ID   .spotify-client-id   Web API client ID built into the app;
#                                                 without one, Tint asks on first launch
#   FLOE_SIGN_IDENTITY       .signing-identity    certificate for --sign (name or SHA-1)
#   TINT_VERSION             -                    its version (default: rune/VERSION)
#   TINT_UPDATE_FEED         -                    where it finds its newer versions: an https
#                                                 address that answers as GitHub's
#                                                 repos/OWNER/NAME/releases/latest does, or
#                                                 "none" (default: Tint's own releases)
#
# A release there is installed from inside the app when it has the zipped app as Tint.zip
# and its signature as Tint.zip.sig. That is the public copy, whoever built the one it takes the
# place of: it has no client ID in it and takes over the one of the sign-in that is kept here.
# With "none", and in a debug build, the app looks for nothing and says nothing of updates.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="$ROOT/build/rune"
APP="$OUT/Tint Rune.app"
export PATH="$HOME/.cargo/bin:$PATH"

# What copies made for others ask (scripts/release-rune.sh says why it isn't GitHub's
# "latest release"). It is built into every one of them, so the file has to stay there.
RELEASES=https://raw.githubusercontent.com/dorogant/tint/tint-rune/rune/latest.json

CONFIG=release
PUBLIC=0
SIGN=0
for arg in "$@"; do
    case "$arg" in
        --debug) CONFIG=debug ;;
        --public) PUBLIC=1 ;;
        --sign) SIGN=1 ;;
        -h|--help) sed -n '2,/^[^#]/s/^# \{0,1\}//p' "$0"; exit 0 ;;
        *) echo "unknown option: $arg (see --help)" >&2; exit 2 ;;
    esac
done

step() { printf '\n==> %s\n' "$*"; }
fail() { printf 'error: %s\n' "$*" >&2; exit 1; }
# Reads a setting from the environment, else the first line of a repo-root file.
setting() {
    local value="${!1:-}"
    if [[ -z "$value" && -f "$ROOT/$2" ]]; then value="$(head -n 1 "$ROOT/$2")"; fi
    sed 's/^[[:space:]]*//; s/[[:space:]]*$//' <<< "$value"
}
info() { plutil -extract "$1" raw "$ROOT/Support/Info.plist"; }

# Everything that can be wrong is found before anything is built.
[[ "$(uname -sm)" == "Darwin arm64" ]] || fail "this app is built on a Mac with Apple Silicon."
xcode-select -p >/dev/null 2>&1 \
    || fail "the Command Line Tools are missing. Install them with: xcode-select --install"
command -v cargo >/dev/null \
    || fail "cargo not found. Install Rust with rustup (https://rustup.rs), then open a new terminal."

# The program goes by this name too: macOS and it must mean the same app.
BUNDLE_ID="$(sed -n 's/^const ID: &str = "\(.*\)";$/\1/p' "$ROOT/rune/host/src/main.rs")"
[[ -n "$BUNDLE_ID" ]] || fail "rune/host/src/main.rs no longer names the app in a line that starts with: const ID"
VERSION="${TINT_VERSION:-$(head -n 1 "$ROOT/rune/VERSION")}"
[[ "$VERSION" =~ ^[0-9]{1,6}(\.[0-9]{1,6}){0,3}$ ]] || fail "the version (rune/VERSION or TINT_VERSION) is one to four numbers with dots between them."
FEED="${TINT_UPDATE_FEED:-}"
if [[ -z "$FEED" && $CONFIG == release ]]; then FEED="$RELEASES"; fi
if [[ "$FEED" == none ]]; then FEED=""; fi
[[ -z "$FEED" || "$FEED" =~ ^https://[^[:space:]]+$ ]] || fail "TINT_UPDATE_FEED isn't an https address."
BUILD_NUMBER="$(git -C "$ROOT" rev-list --count HEAD 2>/dev/null || echo 0)"

# It is public, but it is somebody's: it is checked and handed on, and never printed.
CLIENT_ID=""
if [[ $PUBLIC == 0 ]]; then CLIENT_ID="$(setting FLOE_SPOTIFY_CLIENT_ID .spotify-client-id)"; fi
[[ -z "$CLIENT_ID" || "$CLIENT_ID" =~ ^[0-9a-f]{32}$ ]] \
    || fail "the Spotify client ID isn't 32 lowercase hex characters (FLOE_SPOTIFY_CLIENT_ID or .spotify-client-id)."

IDENTITY=-
if [[ $SIGN == 1 ]]; then
    IDENTITY="$(setting FLOE_SIGN_IDENTITY .signing-identity)"
    [[ -n "$IDENTITY" ]] || fail "--sign needs a certificate's name or SHA-1 (FLOE_SIGN_IDENTITY or .signing-identity)."
    # Self-signed certificates count too, though macOS calls them untrusted (no -v).
    security find-identity -p codesigning 2>/dev/null | grep -qF -e "\"$IDENTITY\"" -e " $IDENTITY " \
        || fail "the certificate for --sign isn't in the keychain (FLOE_SIGN_IDENTITY or .signing-identity)."
fi

step "Program (cargo, $CONFIG)"
FLAGS=(--locked --manifest-path "$ROOT/rune/Cargo.toml" --target-dir "$ROOT/rune/target" -p tint-rune --bin tint-rune)
if [[ $CONFIG == release ]]; then
    FLAGS+=(--release)
    # Only here: a debug build shares its folder with the tests, and all that touches the
    # system would be built again for the one and then for the other.
    MACOSX_DEPLOYMENT_TARGET="$(info LSMinimumSystemVersion)"
    export MACOSX_DEPLOYMENT_TARGET
fi
export TINT_VERSION="$VERSION"
if [[ -n "$CLIENT_ID" ]]; then export FLOE_SPOTIFY_CLIENT_ID="$CLIENT_ID"; else unset FLOE_SPOTIFY_CLIENT_ID; fi
if [[ -n "$FEED" ]]; then export TINT_UPDATE_FEED="$FEED"; else unset TINT_UPDATE_FEED; fi
# The Rust release and the git all of Tint is built with (core/rust-toolchain.toml,
# core/.cargo/config.toml). A cargo that isn't rustup's passes over the first.
RUSTUP_TOOLCHAIN="$(sed -n 's/^channel = "\(.*\)"$/\1/p' "$ROOT/core/rust-toolchain.toml")"
export RUSTUP_TOOLCHAIN CARGO_NET_GIT_FETCH_WITH_CLI=true
if [[ $PUBLIC == 1 ]]; then
    # rustc writes where each source file lies into the program, for what a panic says: this Mac's
    # home folder, some 2,400 times over. Others get a ~ in its place.
    export RUSTFLAGS="${RUSTFLAGS:+$RUSTFLAGS }--remap-path-prefix=$HOME=~"
fi
cargo build "${FLAGS[@]}"
BIN="$ROOT/rune/target/$CONFIG/tint-rune"
# A library of Homebrew's would be on this Mac and not on the next.
FOREIGN="$(otool -L "$BIN" | tail -n +2 | grep -v -e '^[[:space:]]*/usr/lib/' -e '^[[:space:]]*/System/Library/' || true)"
[[ -z "$FOREIGN" ]] || fail "the program needs what macOS doesn't come with:"$'\n'"$FOREIGN"
# Counted, not shown: C code and build scripts can bring in paths that rustc doesn't write.
if [[ $PUBLIC == 1 ]]; then
    WORDS="$(strings -a "$BIN")" || fail "the program couldn't be searched for this Mac's paths."
    LEFT="$(grep -cF "$HOME/" <<< "$WORDS" || true)"
    [[ "$LEFT" == 0 ]] || fail "the public program names this Mac's home folder in $LEFT places."
fi

mkdir -p "$OUT"
# Put together beside the last one, which stays until this one is whole.
STAGE="$(mktemp -d "$OUT/.bundle.XXXXXX")"
trap 'rm -rf "$STAGE"' EXIT

step "Icon"
ICON="$OUT/AppIcon.icns"
if [[ ! -f "$ICON" || "$ROOT/scripts/make-icon.swift" -nt "$ICON" ]]; then
    ICONSET="$STAGE/AppIcon.iconset"
    mkdir "$ICONSET"
    swift "$ROOT/scripts/make-icon.swift" "$STAGE/icon.png"
    for px in 16 32 128 256 512; do
        sips -z $px $px "$STAGE/icon.png" --out "$ICONSET/icon_${px}x${px}.png" >/dev/null
        sips -z $((px * 2)) $((px * 2)) "$STAGE/icon.png" --out "$ICONSET/icon_${px}x${px}@2x.png" >/dev/null
    done
    iconutil -c icns "$ICONSET" -o "$ICON"
fi

step "Bundle"
CONTENTS="$STAGE/Tint Rune.app/Contents"
UKRAINIAN="$CONTENTS/Resources/uk.lproj"
mkdir -p "$CONTENTS/MacOS" "$CONTENTS/Resources/en.lproj" "$UKRAINIAN"
cp "$BIN" "$CONTENTS/MacOS/Tint"
if [[ $PUBLIC == 1 && $CONFIG == release ]]; then
    # A fifth of the program is the names of its functions, which only a reader of crash reports
    # needs. The copy others download goes without them, and they stay here, in a list by the
    # program's UUID, which stripping leaves alone and every report names. Only the copy is
    # stripped: cargo would go on taking $BIN for what it built. Other builds keep their names.
    #
    # To read a report, take a frame's imageOffset in the image Tint, look in the list with that
    # UUID (the report's slice_uuid), and the function is the last one at or before the address:
    #   at=$(printf '%016x' $((0x100000000 + imageOffset)))
    #   gzip -dc <list> | awk -v at="$at" '$1 "" <= at { found = $0 } END { print found }'
    UUID="$(dwarfdump --uuid "$BIN" | sed -n 's/^UUID: \([0-9A-F-]*\) (arm64) .*/\1/p')"
    [[ "$UUID" =~ ^[0-9A-F]{8}(-[0-9A-F]{4}){3}-[0-9A-F]{12}$ ]] || fail "the program has no UUID to find its functions by."
    nm -n "$BIN" | grep -E ' [tT] ' | gzip -9 > "$STAGE/symbols.txt.gz" \
        || fail "the program's functions couldn't be listed."
    SYMBOLS="$OUT/symbols/$VERSION-$UUID.txt.gz"
    mkdir -p "$OUT/symbols"
    mv "$STAGE/symbols.txt.gz" "$SYMBOLS"
    # Before the seal at the end, which would no longer fit.
    /usr/bin/strip "$CONTENTS/MacOS/Tint"
    echo "Function names: taken out, and kept in $SYMBOLS"
fi
cp "$ICON" "$CONTENTS/Resources/AppIcon.icns"
cp "$ROOT/LICENSE" "$CONTENTS/Resources/"
"$ROOT/scripts/third-party-licenses.sh" --rune "$CONTENTS/Resources/THIRD_PARTY_LICENSES.md"

# The Swift app's own list, so that what both say (the minimum system, the languages) is said
# once. The program has its words inside it. The folders for the languages are for the system,
# which asks its questions in the listener's.
PLIST="$CONTENTS/Info.plist"
cp "$ROOT/Support/Info.plist" "$PLIST"
plutil -replace CFBundleIdentifier -string "$BUNDLE_ID" "$PLIST"
plutil -replace CFBundleShortVersionString -string "$VERSION" "$PLIST"
plutil -replace CFBundleVersion -string "$BUILD_NUMBER" "$PLIST"
# The Swift app's playhead isn't drawn from the sound, so its list doesn't name it.
plutil -replace NSAudioCaptureUsageDescription -string \
    "Tint listens to its Spotify Soloist or YouTube Music player for live backgrounds, the visualizer, the equalizer and the outline of each song on the progress bar. The audio stays on your Mac." "$PLIST"
# Soloist waits to be picked in Spotify's Devices menu, and macOS asks in the name of the app
# that started it. Nothing else here needs leave: a web page's own traffic is let through,
# and with no word about the microphone in this list WebKit refuses it to YouTube's page.
plutil -insert NSLocalNetworkUsageDescription -string \
    "Spotify on your phone or computer finds Tint's player, Spotify Soloist, on your network when you pair them." "$PLIST"
plutil -insert NSBonjourServices -json '["_spotify-connect._tcp"]' "$PLIST"
plutil -create xml1 "$UKRAINIAN/InfoPlist.strings"
plutil -insert NSAudioCaptureUsageDescription -string \
    "Tint слухає свій програвач, Spotify Soloist або YouTube Music, для живого фону, візуалізатора, еквалайзера й обрису пісні на смузі відтворення. Звук не залишає вашого Mac." \
    "$UKRAINIAN/InfoPlist.strings"
plutil -insert NSLocalNetworkUsageDescription -string \
    "Spotify на телефоні чи комп'ютері знаходить програвач Tint, Spotify Soloist, у вашій мережі, коли ви їх з'єднуєте." \
    "$UKRAINIAN/InfoPlist.strings"
plutil -lint -s "$PLIST" "$UKRAINIAN/InfoPlist.strings"
if [[ -n "$CLIENT_ID" ]]; then
    echo "Spotify client ID: built in"
else
    echo "Spotify client ID: none built in; Tint asks for one on first launch"
fi
echo "Updates: ${FEED:-no address built in; Tint looks for none}"

if [[ $SIGN == 1 ]]; then step "Seal (this Mac's certificate)"; else step "Seal (ad-hoc)"; fi
codesign --force --sign "$IDENTITY" --timestamp=none "$STAGE/Tint Rune.app"
codesign --verify --strict "$STAGE/Tint Rune.app"
rm -rf "$APP"
mv "$STAGE/Tint Rune.app" "$APP"

printf '\nBuilt %s (%s, %s build %s, %s)\n' "$APP" "$CONFIG" "$VERSION" "$BUILD_NUMBER" "$(du -sh "$APP" | cut -f1)"
