#!/usr/bin/env bash
# Makes the release of Tint on Rune for the Mac: what others download, and what the copies
# they have installed move to.
#   build/rune/release/Tint.zip      the app (scripts/build-rune-app.sh --public)
#   build/rune/release/Tint.zip.sig  the zip's signature, made with the update key
#
# Usage: scripts/release-rune.sh [--publish --notes <file>]
#   --publish  also put both on GitHub, as the pre-release v<rune/VERSION>, and write
#              rune/latest.json, which installed copies read: commit and push that file to the
#              branch tint-rune afterwards, and they offer the new version. Needs gh, nothing
#              uncommitted, these very files pushed there, and a version no release has
#   --notes    the release's text (Markdown), for its page
#
# A pre-release, and a file of its own that says which is the newest, for one reason: every
# copy of the Swift app installs whatever GitHub calls the latest release, and this app isn't
# the same to it (it has a bundle ID of its own), so it would refuse it as damaged. GitHub
# never calls a pre-release the latest.
#
# The key is the file FLOE_UPDATE_KEY names, else ~/.config/tint/update-key: the Swift app's.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="$ROOT/build/rune/release"
KEY="${FLOE_UPDATE_KEY:-$HOME/.config/tint/update-key}"
BRANCH=tint-rune

PUBLISH=0
NOTES=""
while [[ $# -gt 0 ]]; do
    case "$1" in
        --publish) PUBLISH=1 ;;
        --notes) NOTES="${2:-}"; shift ;;
        -h|--help) sed -n '2,/^[^#]/s/^# \{0,1\}//p' "$0"; exit 0 ;;
        *) echo "unknown option: $1 (see --help)" >&2; exit 2 ;;
    esac
    shift
done
fail() { printf 'error: %s\n' "$*" >&2; exit 1; }
sign_tool() { swift "$ROOT/scripts/update-signature.swift" "$@"; }
cd "$ROOT"

[[ -f "$KEY" ]] || fail "no update key at $KEY (FLOE_UPDATE_KEY)."
# A zip signed with another key would be refused by every installed copy.
BUILT_IN="$(sed -n 's/^pub const KEY: &str = "\(.*\)";$/\1/p' rune/host/src/updates/bundle.rs)"
[[ -n "$BUILT_IN" && "$(sign_tool public "$KEY")" == "$BUILT_IN" ]] \
    || fail "the key at $KEY isn't the one built into Tint (rune/host/src/updates/bundle.rs)."

VERSION="$(head -n 1 rune/VERSION)"
if [[ $PUBLISH == 1 ]]; then
    command -v gh >/dev/null || fail "gh not found (https://cli.github.com)."
    [[ -f "$NOTES" ]] || fail "no release notes at '$NOTES' (--notes <file>)."
    [[ -z "$(git status --porcelain)" ]] || fail "there are uncommitted changes; a release is built from a commit."
    git fetch --quiet origin "$BRANCH"
    # The branch there is squashed: another commit, with the same files in it.
    [[ "$(git rev-parse 'HEAD^{tree}')" == "$(git rev-parse 'FETCH_HEAD^{tree}')" ]] || fail "these files aren't what $BRANCH has on GitHub."
    COMMIT="$(git rev-parse FETCH_HEAD)"
    if gh release view "v$VERSION" >/dev/null 2>&1; then fail "release v$VERSION exists already. Raise rune/VERSION."; fi
fi

scripts/build-rune-app.sh --public
APP="$ROOT/build/rune/Tint Rune.app"
[[ "$(plutil -extract CFBundleShortVersionString raw "$APP/Contents/Info.plist")" == "$VERSION" ]] || fail "TINT_VERSION made another version of it."

rm -rf "$OUT" && mkdir -p "$OUT"
ditto -c -k --keepParent "$APP" "$OUT/Tint.zip"
sign_tool sign "$KEY" "$OUT/Tint.zip" > "$OUT/Tint.zip.sig"
sign_tool verify "$BUILT_IN" "$OUT/Tint.zip" "$(cat "$OUT/Tint.zip.sig")"
printf '\nRelease %s: %s (%s) and its signature\n' "$VERSION" "$OUT/Tint.zip" "$(du -h "$OUT/Tint.zip" | cut -f1)"
if [[ $PUBLISH == 0 ]]; then
    echo "Not published. scripts/release-rune.sh --publish --notes <file> puts it on GitHub."
    exit 0
fi

# With files named, gh publishes a release only once they are uploaded.
gh release create "v$VERSION" "$OUT/Tint.zip" "$OUT/Tint.zip.sig" \
    --prerelease --target "$COMMIT" --title "Tint $VERSION" --notes-file "$NOTES"
gh release view "v$VERSION" --json tagName,url,assets \
    --jq '{tag_name: .tagName, html_url: .url, assets: [.assets[] | {name, browser_download_url: .url}]}' \
    | python3 -m json.tool --indent 2 > rune/latest.json
echo "Commit and push rune/latest.json to $BRANCH: installed copies offer $VERSION from then on."
