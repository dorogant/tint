#!/usr/bin/env bash
# Makes the release of Tint on Rune: what others download, and what the copies they have
# move to by themselves. In build/rune/release:
#   Tint.zip          the Mac's app (scripts/build-rune-app.sh --public), by the name the Swift app
#                     had: its copies take this one's place for an update, and it is what a Mac downloads
#   Tint-Rune.zip     the same by the name it had alone up to 0.5.5, whose copies take no other
#   Tint-Windows.zip  Tint.exe with its licences and a quick start, as GitHub built them from
#                     these files (.github/workflows/rune-windows.yml): no Mac can
#   *.zip.sig         the signature of each, made with the update key, which never leaves this Mac
#
# Usage: scripts/release-rune.sh [--publish --notes <file> [--windows <Tint.exe>]]
#   --publish  also put all of it on GitHub, as the pre-release v<rune/VERSION>, and write
#              rune/latest.json, which the copies in use read on the branch tint-rune: they offer
#              the new version once that file is pushed there, and the Swift app's once GitHub
#              calls it the latest release. At the end this says what to try before. Needs gh, nothing uncommitted, these very files pushed there, and a
#              version no release has. It waits for GitHub's Tint.exe, a quarter of an hour after
#              the push. Without --publish it makes the Mac's files alone
#   --notes    the release's text (Markdown), for its page
#   --windows  a Tint.exe built from these files on a PC, in GitHub's place: with the command and the
#              surroundings of the job "Tint.exe" in .github/workflows/rune-windows.yml. It is waited
#              for if it isn't there yet
#
# Both systems' files are named at once or not at all: a copy that finds a release without its
# own can only send the listener to the page.
#
# A pre-release until it has been tried, for GitHub never calls one of those the latest, which is
# what every copy of the Swift app installs. The copies of this app have a file of their own that
# says which is the newest, where Tint.zip means Tint-Rune.zip for as long as some are from
# before 0.5.6.
#
# The key is the file FLOE_UPDATE_KEY names, else ~/.config/tint/update-key: the Swift app's.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="$ROOT/build/rune/release"
KEY="${FLOE_UPDATE_KEY:-$HOME/.config/tint/update-key}"
BRANCH=tint-rune

PUBLISH=0
NOTES=""
FROM_PC=""
while [[ $# -gt 0 ]]; do
    case "$1" in
        --publish) PUBLISH=1 ;;
        --notes) NOTES="${2:-}"; shift ;;
        --windows) FROM_PC="${2:?--windows <Tint.exe>}"; shift ;;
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
BUILT_IN="$(sed -n 's/^pub const KEY: &str = "\(.*\)";$/\1/p' rune/host/src/updates.rs)"
[[ -n "$BUILT_IN" && "$(sign_tool public "$KEY")" == "$BUILT_IN" ]] \
    || fail "the key at $KEY isn't the one built into Tint (rune/host/src/updates.rs)."

VERSION="$(head -n 1 rune/VERSION)"
RELEASES_AT="$(sed -n 's/^RELEASES=//p' scripts/build-rune-app.sh)"
if [[ $PUBLISH == 1 ]]; then
    command -v gh >/dev/null || fail "gh not found (https://cli.github.com)."
    [[ -f "$NOTES" ]] || fail "no release notes at '$NOTES' (--notes <file>)."
    [[ -z "$(git status --porcelain)" ]] || fail "there are uncommitted changes; a release is built from a commit."
    git fetch --quiet origin "$BRANCH"
    # The branch there is squashed: another commit, with the same files in it.
    [[ "$(git rev-parse 'HEAD^{tree}')" == "$(git rev-parse 'FETCH_HEAD^{tree}')" ]] || fail "these files aren't what $BRANCH has on GitHub."
    COMMIT="$(git rev-parse FETCH_HEAD)"
    if gh release view "v$VERSION" >/dev/null 2>&1; then fail "release v$VERSION exists already. Raise rune/VERSION."; fi
    # The last build there. A push after it that changes nothing Tint.exe is made of starts none.
    read -r RUN BUILT <<< "$(gh run list --workflow rune-windows.yml --branch "$BRANCH" --limit 1 --json databaseId,headSha --jq '.[] | "\(.databaseId) \(.headSha)"')"
    MADE_OF=(rune ':!rune/latest.json' Support/Localizations core/rust-toolchain.toml LICENSE
        scripts/build-rune-app.sh scripts/third-party-licenses.sh .github/workflows/rune-windows.yml)
    [[ -n "$FROM_PC" ]] || { [[ -n "$RUN" ]] && git diff --quiet "$BUILT" "$COMMIT" -- "${MADE_OF[@]}"; } \
        || fail "GitHub hasn't built Tint.exe from these files (gh workflow run rune-windows.yml --ref $BRANCH)."
fi

scripts/build-rune-app.sh --public
APP="$ROOT/build/rune/Tint Rune.app"
[[ "$(plutil -extract CFBundleShortVersionString raw "$APP/Contents/Info.plist")" == "$VERSION" ]] || fail "TINT_VERSION made another version of it."

rm -rf "$OUT" && mkdir -p "$OUT"
# Signs one zip, and has that proved with the key the copies in use have.
sign() {
    sign_tool sign "$KEY" "$OUT/$1" > "$OUT/$1.sig"
    sign_tool verify "$BUILT_IN" "$OUT/$1" "$(cat "$OUT/$1.sig")"
    printf 'Release %s: %s (%s) and its signature\n' "$VERSION" "$OUT/$1" "$(du -h "$OUT/$1" | cut -f1)"
}
ditto -c -k --keepParent "$APP" "$OUT/Tint-Rune.zip"
sign Tint-Rune.zip
# The same program, by the Swift app's name, which that says itself.
SWIFT="$OUT/Mac/Tint.app"
mkdir "$OUT/Mac"
ditto "$APP" "$SWIFT"
plutil -replace CFBundleIdentifier -string "$(plutil -extract CFBundleIdentifier raw Support/Info.plist)" "$SWIFT/Contents/Info.plist"
codesign --force --sign - --timestamp=none "$SWIFT"
codesign --verify --strict "$SWIFT"
ditto -c -k --keepParent "$SWIFT" "$OUT/Tint.zip"
sign Tint.zip
if [[ $PUBLISH == 0 ]]; then
    echo "Not published. scripts/release-rune.sh --publish --notes <file> puts it on GitHub, with Windows' own."
    exit 0
fi

WINDOWS="$OUT/Windows"
if [[ -n "$FROM_PC" ]]; then
    echo "Waiting for $FROM_PC"
    for (( asked = 1; ; asked++ )); do
        [[ -f "$FROM_PC" ]] && break
        (( asked < 720 )) || fail "$FROM_PC isn't there after an hour."
        sleep 5
    done
    mkdir "$WINDOWS"
    cp "$FROM_PC" "$WINDOWS/Tint.exe"
    cp LICENSE "$WINDOWS/"
    cp rune/host/assets/quickstart-windows.txt "$WINDOWS/QUICKSTART.txt"
    scripts/third-party-licenses.sh --rune "$WINDOWS/THIRD_PARTY_LICENSES.md" x86_64-pc-windows-msvc
else
# Only that one job of the run: the tests beside it take hours.
echo "Waiting for GitHub's Tint.exe (run $RUN)"
for (( asked = 1; ; asked++ )); do
    case "$(gh run view "$RUN" --json jobs --jq '.jobs[] | select(.name == "Tint.exe") | .status + " " + .conclusion' || true)" in
        "completed success") break ;;
        completed*) fail "GitHub couldn't build Tint.exe: gh run view $RUN" ;;
    esac
    (( asked < 120 )) || fail "GitHub's Tint.exe isn't there after an hour: gh run view $RUN"
    sleep 30
done
gh run download "$RUN" --name Tint-Rune-Windows-x64 --dir "$WINDOWS"
fi
# What the copies in use would refuse is found out here, and so is one that would never look for
# the version after it: its number, where Windows keeps it, and the address of the releases.
python3 -I - "$WINDOWS/Tint.exe" "$VERSION" "$RELEASES_AT" <<'EOF' || fail "This Tint.exe can't be released."
import struct, sys
program = open(sys.argv[1], "rb").read()
# Among its resources: the updater in it has the mark before these numbers in its own code, too.
length, start = struct.unpack_from("<2I", program, program.index(b".rsrc\0\0\0") + 16)
resources = program[start:start + length]
minor, major, _, patch = struct.unpack_from("<4H", resources, resources.index(bytes.fromhex("bd04effe00000100")) + 8)
if f"{major}.{minor}.{patch}" != sys.argv[2]: sys.exit(f"it is {major}.{minor}.{patch}")
if not sys.argv[3] or sys.argv[3].encode() not in program: sys.exit("it doesn't know where its releases are")
EOF
(cd "$WINDOWS" && zip -q -X -9 "$OUT/Tint-Windows.zip" Tint.exe QUICKSTART.txt LICENSE THIRD_PARTY_LICENSES.md)
sign Tint-Windows.zip

# With files named, gh publishes a release only once they are uploaded.
gh release create "v$VERSION" "$OUT/Tint.zip" "$OUT/Tint.zip.sig" "$OUT/Tint-Rune.zip" "$OUT/Tint-Rune.zip.sig" "$OUT/Tint-Windows.zip" "$OUT/Tint-Windows.zip.sig" \
    --prerelease --target "$COMMIT" --title "Tint $VERSION" --notes-file "$NOTES"
gh release view "v$VERSION" --json tagName,url,assets \
    --jq '{tag_name: .tagName, html_url: .url, assets: [.assets[] | {name, browser_download_url: .url}]}' \
    | python3 -I -c '
import json, sys
release = json.load(sys.stdin)
theirs = {"Tint-Rune.zip": "Tint.zip", "Tint-Rune.zip.sig": "Tint.zip.sig"}
release["assets"] = [{**asset, "name": theirs.get(asset["name"], asset["name"])} for asset in release["assets"] if asset["name"] not in theirs.values()]
print(json.dumps(release, indent=2, sort_keys=True))' > rune/latest.json
cat <<EOF
Nobody is offered it yet. Commit rune/latest.json, and push that commit to the branch rune-next: on machines
of GitHub's an older Tint.exe and a Swift Tint have to become it (.github/workflows/rune-update.yml). Then
have older copies take it from there on this Mac:
  scripts/try-swift-update.sh v$VERSION
  TINT_TEST_FEED=${RELEASES_AT/$BRANCH/rune-next} \\
    cargo test --locked --manifest-path rune/Cargo.toml -p tint-rune the_release_that_is_out -- --ignored
Once all have, push the same commit to $BRANCH and delete rune-next: the copies in use offer $VERSION from
then on. The Swift app's do once it is the latest release:
  gh release edit v$VERSION --prerelease=false --latest
EOF
