#!/usr/bin/env bash
# YouTube Music offline: the helper's own Python shapes recorded answers
# (Tests/Fixtures/YouTube, public and signed out) and Tint decodes them; then
# the catalog's sign-in handling over a scripted helper, the play queue, and
# the player's ring, decoder and audio graph rendered from tone files.
# No YouTube, sign-in, network, audio device or installed helper environment:
# the shaping needs only Python's standard library.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TEMP="$(mktemp -d)"
trap 'rm -rf "$TEMP"' EXIT
mkdir -p "$TEMP/shaped" "$TEMP/home"

python3 - "$ROOT" "$TEMP/shaped" <<'PY'
import importlib.util, json, os, sys
root, out = sys.argv[1], sys.argv[2]
spec = importlib.util.spec_from_file_location("tint_youtube", os.path.join(root, "Support/YouTube/tint_youtube.py"))
helper = importlib.util.module_from_spec(spec)
spec.loader.exec_module(helper)

def fixture(name):
    with open(os.path.join(root, "Tests/Fixtures/YouTube", name + ".json")) as handle:
        return json.load(handle)

def save(name, value):
    with open(os.path.join(out, name + ".json"), "w") as handle:
        json.dump(value, handle)

def expect(condition, message):
    if not condition:
        print("FAIL: " + message)
        sys.exit(1)

save("search", helper.search_results(fixture("search"), helper.tracks(fixture("songs"))))
save("album", helper.album("MPREb_K8qWMWVqXGi", fixture("album")))

artist = fixture("artist")
save("artist", helper.artist(artist["channelId"], artist))
save("artist_songs", helper.tracks(artist["songs"]["results"]))
own, albums = [{"name": artist["name"], "id": artist["channelId"]}], []
for key in ("albums", "singles"):
    for item in artist[key]["results"]:
        if key == "singles":
            item = dict(item, type=item.get("type") or "Single")
        albums.append(helper.album_from_listing(item, own))
save("artist_albums", albums)

playlist = fixture("playlist")
save("playlist", helper.playlist_ref(playlist))
songs = helper.tracks(playlist["tracks"])
for name, offset in (("playlist_items", 0), ("playlist_items_rest", 3)):
    page = helper.paging(songs, offset, 3)
    page["items"] = [{"added_at": None, "track": song} for song in page["items"]]
    save(name, page)

save("profile", helper.profile({"accountName": "Test Listener", "accountPhotoUrl": "https://example.invalid/photo.jpg"}))

# What the sign-in turns into: the header ytmusicapi sends and the file yt-dlp reads.
cookies = [
    {"name": "__Secure-3PAPISID", "value": "abc", "domain": ".youtube.com", "path": "/", "expires": 2000000000.7, "secure": True},
    {"name": "LOGIN_INFO", "value": "def", "domain": "music.youtube.com", "path": "/", "expires": 0, "secure": True},
    {"name": "NID", "value": "ghi", "domain": ".google.com", "path": "/", "expires": 0, "secure": False},
]
expect(helper.cookie_header(cookies) == "__Secure-3PAPISID=abc; LOGIN_INFO=def",
       "only YouTube's cookies go to YouTube (%s)" % helper.cookie_header(cookies))
lines = helper.netscape_cookies(cookies).splitlines()
expect(lines[0] == "# Netscape HTTP Cookie File" and len(lines) == 4, "the cookie file must list every cookie")
expect(lines[1] == ".youtube.com\tTRUE\t/\tTRUE\t2000000000\t__Secure-3PAPISID\tabc", "a domain cookie's line (%r)" % lines[1])
expect(lines[2].startswith("music.youtube.com\tFALSE\t/\tTRUE\t0\t"), "a host cookie's line (%r)" % lines[2])

# Covers: YouTube's sizes, then the larger ones Tint asks for; video stills stay as they are.
square = helper.images([{"url": "https://lh3.googleusercontent.com/x=w120-h120-l90-rj", "width": 120, "height": 120},
                        {"url": "https://lh3.googleusercontent.com/x=w60-h60-l90-rj", "width": 60, "height": 60}])
expect([image["width"] for image in square] == [60, 120, 544, 1200], "covers must be listed smallest first with larger ones added")
expect(square[-1]["url"].endswith("=w1200-h1200-l90-rj"), "a larger cover keeps the address's other options (%s)" % square[-1]["url"])
still = helper.images([{"url": "https://i.ytimg.com/vi/x/hq720.jpg", "width": 1280, "height": 720}])
expect(len(still) == 1, "a video still has no other sizes")
expect(helper.seconds({"duration": "1:02:03"}) == 3723 and helper.seconds({"duration": "4:05"}) == 245
       and helper.seconds({"duration_seconds": 7}) == 7 and helper.seconds({"duration": "live"}) == 0, "lengths must be read from text")
expect(helper.playlist_id({"browseId": "VLPL123"}) == "PL123" and helper.playlist_id({"playlistId": "LM"}) == "LM", "playlist ids lose the browse prefix")

# Songs' addresses: how long one is kept, what is kept of yt-dlp's report, and
# the order they are looked up in.
expect(helper.expiry("https://x.invalid/videoplayback?expire=30000&id=1", 1000) == 1000 + 4 * 3600, "no address is kept over four hours")
expect(helper.expiry("https://x.invalid/videoplayback?id=1&expire=5000", 1000) == 4400, "an address is dropped ten minutes before it stops working")
expect(helper.expiry("https://x.invalid/videoplayback/expire/5000/id/1", 1000) == 4400, "the moment is read from a path as well")
expect(helper.expiry("https://x.invalid/song", 1000) == 4600 and helper.expiry(None, 1000) == 4600, "an unmarked address is kept an hour")
report = {"id": "a", "format_id": "141", "duration": 200, "automatic_captions": {"en": []}, "thumbnails": [1, 2],
          "formats": [{"format_id": "140", "url": "u140"}, {"format_id": "141", "url": "u141"}]}
kept = helper.slim(report)
expect(kept == {"id": "a", "format_id": "141", "duration": 200, "formats": [{"format_id": "141", "url": "u141"}]},
       "only the chosen format and what the download reads are kept (%r)" % kept)
expect(len(helper.slim(dict(report, format_id="x"))["formats"]) == 2, "with no chosen format every format stays")

import threading, time
now, looked = [1000.0], []
slow = threading.Event()
def look_up(ident, directory):
    looked.append(ident)
    if ident == "slow":
        slow.wait(5)
    if ident == "gone":
        raise helper.Failure("missing", "gone")
    return {"id": ident, "format_id": "141", "formats": [{"format_id": "141", "url": "https://x.invalid/v?expire=%d" % (now[0] + 6 * 3600)}]}, True

# No threads: the order is read off the list.
store = helper.Addresses(look_up, workers=0, clock=lambda: now[0])
store.ahead(["a", "b"], "dir")
store.ahead(["c"], "dir")
expect([store.waiting.pop()[0] for _ in range(3)] == ["c", "a", "b"], "the latest named is looked up first, a page's songs in their order")
store.ahead(["a", "b", "c", "d", "e", "f", "g", "h"], "dir")
store.ahead(["g"], "dir")
expect([entry[0] for entry in reversed(store.waiting)] == ["g", "a", "b", "c", "d", "e"], "six songs wait at most, each once (%r)" % store.waiting)
entry = store.get("a", "dir")
expect(entry["trimmed"] and entry["until"] == now[0] + 4 * 3600 and looked == ["a"], "a song is looked up when asked for")
expect(store.get("a", "dir") is entry and looked == ["a"], "an address is kept")
now[0] += 4 * 3600 + 1
expect(store.get("a", "dir") is not entry and looked == ["a", "a"], "an address past its time is looked up again")
store.forget("a")
expect(store.get("a", "dir") and looked == ["a", "a", "a"], "a forgotten address is looked up again")
store.forget()
expect(not store.known and not store.waiting, "a change of account drops every address and the songs waiting")
try:
    store.get("gone", "dir")
    expect(False, "a failed lookup must raise")
except helper.Failure as failure:
    expect(failure.kind == "missing" and "gone" not in store.known and "gone" not in store.looking, "a failed lookup leaves nothing behind")
for number in range(helper.Addresses.KEPT + 5):
    store.get("n%d" % number, "dir")
expect(len(store.known) == helper.Addresses.KEPT and "n0" not in store.known and "n5" in store.known, "the oldest addresses make room")

# One thread looking ahead, held on a slow song.
store, looked[:] = helper.Addresses(look_up, workers=1, clock=lambda: now[0]), []
store.ahead(["slow", "later"], "dir")
deadline = time.time() + 5
while "slow" not in looked and time.time() < deadline:
    time.sleep(0.005)
began = time.time()
expect(store.get("click", "dir") and time.time() - began < 1 and looked == ["slow", "click"], "a click doesn't wait behind songs looked up ahead (%r)" % looked)
joined = []
clicker = threading.Thread(target=lambda: joined.append(store.get("slow", "dir")))
clicker.start()
time.sleep(0.05)
expect(not joined, "a click on a song being looked up waits for that lookup")
slow.set()
clicker.join(5)
expect(len(joined) == 1 and looked.count("slow") == 1, "and shares its answer (%r)" % looked)
deadline = time.time() + 5
while "later" not in store.known and time.time() < deadline:
    time.sleep(0.005)
expect("later" in store.known, "the songs behind it are looked up in turn")
print("PASS: the helper shapes YouTube Music's answers and keeps songs' addresses (cookies, covers, lengths, ids, look-ahead order)")
PY

# Match the app: the throwing AVAudioEngine connection API needs macOS 27.
swiftc -swift-version 6 -O -target arm64-apple-macos26.0 \
    "$ROOT/Sources/Floe/API/Models.swift" "$ROOT/Sources/Floe/API/MusicCatalog.swift" "$ROOT/Sources/Floe/API/MusicService.swift" \
    "$ROOT/Sources/Floe/Library/PlaylistEditing.swift" \
    "$ROOT/Sources/Floe/Core/CoreEvent.swift" \
    "$ROOT/Sources/Floe/Auth/CredentialStore.swift" \
    "$ROOT/Sources/Floe/Support/Localization.swift" \
    "$ROOT/Sources/Floe/Playback/Equalizer.swift" "$ROOT/Sources/Floe/Playback/EqualizerOutput.swift" \
    "$ROOT/Sources/Floe/YouTube/YouTubeHelper.swift" "$ROOT/Sources/Floe/YouTube/YouTubeCatalog.swift" \
    "$ROOT/Sources/Floe/YouTube/PlayQueue.swift" "$ROOT/Sources/Floe/YouTube/SongDecoder.swift" \
    "$ROOT/Tests/TestDefaults.swift" "$ROOT/Tests/YouTubeTests.swift" \
    -o "$TEMP/youtube-tests"
CFFIXED_USER_HOME="$TEMP/home" "$TEMP/youtube-tests" "$TEMP/shaped"
