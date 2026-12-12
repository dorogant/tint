#!/usr/bin/env python3
"""Tint's YouTube Music helper.

Tint starts this with the Python of its own environment
(~/Library/Application Support/Floe/YouTube/venv, which holds ytmusicapi and
yt-dlp) and talks to it in JSON lines: one request per line on stdin,

    {"seq": 7, "op": "search", "args": {"query": "…"}}

and one answer per line on stdout, in any order:

    {"seq": 7, "ok": true, "result": {…}}
    {"seq": 7, "ok": false, "kind": "auth", "error": "…"}

The answers are shaped like Spotify's Web API objects (snake_case, the fields
`Models.swift` reads), so Tint decodes both services with the same types. The
functions that do the shaping import nothing outside the standard library:
`scripts/test-youtube.sh` runs them on recorded answers with any Python 3.
"""

import contextlib
import copy
import json
import os
import re
import sys
import threading
import time
from concurrent.futures import ThreadPoolExecutor

VERSION = 1
PAGE = 100

# ---------------------------------------------------------------------------
# Shaping: ytmusicapi's dictionaries -> Web API objects
# ---------------------------------------------------------------------------

_SIZED = re.compile(r"=w(\d+)-h(\d+)(.*)$")


def images(thumbnails):
    """Covers, smallest first, with larger sizes added.

    YouTube lists a square cover up to 544 px and serves any size asked for in
    the address (`=w544-h544-…`), so Now Playing's 720 px cover gets its own.
    Video stills (i.ytimg.com) have no such suffix and are kept as they are.
    """
    out = []
    for thumb in thumbnails or []:
        url = thumb.get("url")
        if url:
            out.append({"url": url, "width": thumb.get("width"), "height": thumb.get("height")})
    out.sort(key=lambda image: image["width"] or 0)
    if out:
        largest = out[-1]
        match = _SIZED.search(largest["url"])
        width, height = largest["width"] or 0, largest["height"] or 0
        if match and width and width == height:
            for size in (544, 1200):
                if size > width:
                    url = _SIZED.sub("=w%d-h%d%s" % (size, size, match.group(3)), largest["url"])
                    out.append({"url": url, "width": size, "height": size})
    return out


def artist_refs(artists):
    out = []
    for artist in artists or []:
        if isinstance(artist, str):
            artist = {"name": artist}
        name = artist.get("name")
        if not name:
            continue
        ident = artist.get("id") or artist.get("browseId")
        out.append({"id": ident, "uri": "ytmusic:artist:%s" % ident if ident else None, "name": name})
    return out


def seconds(item):
    if isinstance(item.get("duration_seconds"), (int, float)):
        return int(item["duration_seconds"])
    text = item.get("duration") or item.get("length")
    if isinstance(text, str) and re.fullmatch(r"\d+(:\d{1,2}){1,2}", text):
        total = 0
        for part in text.split(":"):
            total = total * 60 + int(part)
        return total
    return 0


def album_ref(album, covers, artists=None, year=None, kind=None, total=None):
    """A track's album, which also carries its cover.

    Tint reads a song's cover from its album. A video or a single with no album
    still has a cover, so it gets an album with an empty id and name: nothing
    to open, but the picture shows.
    """
    if isinstance(album, str):
        album = {"name": album}
    album = album or {}
    ident = album.get("id") or album.get("browseId") or ""
    return {
        "id": ident,
        "uri": "ytmusic:album:%s" % ident if ident else "",
        "name": album.get("name") or album.get("title") or "",
        "images": covers,
        "artists": artist_refs(artists) if artists is not None else None,
        "release_date": str(year) if year else None,
        "total_tracks": total,
        "album_type": kind,
    }


def track(item, album=None, number=None):
    """A song or video. `album` is the page's album, for album tracks that name none."""
    ident = item.get("videoId")
    if not ident:
        return None
    covers = images(item.get("thumbnails"))
    if album is not None:
        ref = dict(album)
        if not covers:
            covers = ref.get("images") or []
        ref["images"] = covers
    else:
        ref = album_ref(item.get("album"), covers)
    return {
        "id": ident,
        "uri": "ytmusic:track:%s" % ident,
        "name": item.get("title") or "",
        "duration_ms": seconds(item) * 1000,
        "explicit": bool(item.get("isExplicit")),
        "artists": artist_refs(item.get("artists")),
        "album": ref,
        "track_number": item.get("trackNumber") or number,
        "disc_number": 1,
        "is_local": False,
        "is_playable": item.get("isAvailable", True) is not False,
    }


def tracks(items, album=None):
    out = []
    for index, item in enumerate(items or []):
        shaped = track(item, album, index + 1 if album is not None else None)
        if shaped:
            out.append(shaped)
    return out


def paging(items, offset=0, limit=PAGE):
    page = items[offset:offset + limit]
    more = offset + limit < len(items)
    return {"items": page, "next": "more" if more else None, "total": len(items), "offset": offset}


def playlist_id(item):
    ident = item.get("playlistId") or item.get("id") or item.get("browseId") or ""
    return ident[2:] if ident.startswith("VL") else ident


def playlist_ref(item):
    ident = playlist_id(item)
    if not ident:
        return None
    author = item.get("author")
    if isinstance(author, list):
        author = author[0] if author else None
    if isinstance(author, str):
        author = {"name": author}
    count = item.get("trackCount", item.get("count", item.get("itemCount")))
    if isinstance(count, str):
        digits = re.sub(r"\D", "", count)
        count = int(digits) if digits else None
    owned = item.get("owned")
    return {
        "id": ident,
        "uri": "ytmusic:playlist:%s" % ident,
        "name": item.get("title") or "",
        "description": item.get("description"),
        "images": images(item.get("thumbnails")),
        "owner": {
            "id": "me" if owned else (author or {}).get("id") or "",
            "display_name": (author or {}).get("name"),
        },
        "collaborative": False,
        "items": {"total": count},
        "snapshot_id": None,
    }


def album_type(kind):
    kind = (kind or "album").lower()
    return kind if kind in ("album", "single", "ep") else "album"


def album_from_listing(item, artists=None):
    """An album as search, an artist's page or the library lists it."""
    ident = item.get("browseId")
    if not ident:
        return None
    return album_ref({"id": ident, "name": item.get("title")}, images(item.get("thumbnails")),
                     item.get("artists") or artists or [], item.get("year"),
                     album_type(item.get("type")), None)


def album(ident, page):
    covers = images(page.get("thumbnails"))
    ref = album_ref({"id": ident, "name": page.get("title")}, covers, page.get("artists"),
                    page.get("year"), album_type(page.get("type")), page.get("trackCount"))
    songs = tracks(page.get("tracks"), ref)
    out = dict(ref)
    out["tracks"] = paging(songs, 0, len(songs) or 1)
    return out


def artist(ident, page):
    return {
        "id": ident,
        "uri": "ytmusic:artist:%s" % ident,
        "name": page.get("name") or page.get("artist") or page.get("title") or "",
        "images": images(page.get("thumbnails")),
        "genres": [],
    }


def artist_from_listing(item):
    ident = item.get("browseId")
    if not ident:
        first = (item.get("artists") or [{}])[0]
        ident = first.get("id")
    if not ident:
        return None
    name = item.get("artist") or item.get("title")
    if not name:
        name = ((item.get("artists") or [{}])[0]).get("name")
    return artist(ident, {"name": name, "thumbnails": item.get("thumbnails")})


def search_results(results, songs=None):
    """One page of search, grouped as Spotify's is. `songs` replaces the songs found."""
    found = {"song": [], "artist": [], "album": [], "playlist": []}
    seen = set()
    for item in results or []:
        kind = item.get("resultType")
        if kind in ("song", "video"):
            shaped, kind = track(item), "song"
        elif kind == "artist":
            shaped = artist_from_listing(item)
        elif kind == "album":
            shaped = album_from_listing(item)
        elif kind in ("playlist", "community_playlist", "featured_playlist"):
            shaped, kind = playlist_ref(item), "playlist"
        else:
            continue
        if shaped and (kind, shaped["id"]) not in seen:
            seen.add((kind, shaped["id"]))
            found[kind].append(shaped)
    if songs is not None:
        found["song"] = songs
    return {
        "tracks": paging(found["song"], 0, len(found["song"]) or 1),
        "artists": paging(found["artist"], 0, len(found["artist"]) or 1),
        "albums": paging(found["album"], 0, len(found["album"]) or 1),
        "playlists": paging(found["playlist"], 0, len(found["playlist"]) or 1),
    }


def profile(info):
    photo = info.get("accountPhotoUrl")
    return {
        "id": "me",
        "display_name": info.get("accountName") or info.get("channelHandle"),
        "images": [{"url": photo, "width": None, "height": None}] if photo else [],
    }


def netscape_cookies(cookies):
    """The cookie file yt-dlp reads, from the cookies Tint keeps."""
    lines = ["# Netscape HTTP Cookie File"]
    for cookie in cookies:
        domain = cookie.get("domain") or ""
        lines.append("\t".join([
            domain,
            "TRUE" if domain.startswith(".") else "FALSE",
            cookie.get("path") or "/",
            "TRUE" if cookie.get("secure") else "FALSE",
            str(int(cookie.get("expires") or 0)),
            cookie.get("name") or "",
            cookie.get("value") or "",
        ]))
    return "\n".join(lines) + "\n"


def cookie_header(cookies):
    """What a browser would send to music.youtube.com."""
    pairs = []
    for cookie in cookies:
        domain = (cookie.get("domain") or "").lstrip(".")
        if domain and ("music.youtube.com" == domain or "music.youtube.com".endswith("." + domain)):
            pairs.append("%s=%s" % (cookie.get("name"), cookie.get("value")))
    return "; ".join(pairs)


# ---------------------------------------------------------------------------
# Songs' addresses
# ---------------------------------------------------------------------------

_EXPIRES = re.compile(r"[?&/]expire[=/](\d+)")


def expiry(url, now):
    """Until when a song's address may be kept.

    YouTube writes the moment an address stops working into the address itself
    (six hours ahead on the songs tried). Ten minutes are left for the download,
    and no address is kept over four hours or, unmarked, over one.
    """
    found = _EXPIRES.search(url or "")
    until = int(found.group(1)) - 600 if found else now + 3600
    return min(until, now + 4 * 3600)


# What yt-dlp reports about a video that the download never reads. Captions and
# stills alone were most of the 300 KB a song's report took in memory.
_UNREAD = ("automatic_captions", "subtitles", "thumbnails", "heatmap", "chapters", "description",
           "tags", "categories", "requested_formats", "requested_downloads", "requested_subtitles")


def slim(info):
    """A song's report with only the format that was chosen."""
    kept = {key: value for key, value in info.items() if key not in _UNREAD}
    chosen = [entry for entry in info.get("formats") or [] if entry.get("format_id") == info.get("format_id")]
    if chosen:
        kept["formats"] = chosen
    return kept


class Addresses:
    """Songs' addresses, looked up when asked or ahead of it.

    Finding where YouTube serves a song from is what a click waits for: 1.8 to
    2.2 s of the 2.7 s before a song starts (the rest is the download). So Tint
    names the songs likely to be clicked (`ahead`) and their addresses are
    looked up before the click, two at a time, the latest named first. `get`
    never waits behind those: it joins a lookup of its song that is running,
    or looks up itself.
    """

    # Songs waiting to be looked up ahead. Older ones are dropped: the pointer has moved on.
    WAITING = 6
    # About 10 KB each once slimmed.
    KEPT = 80

    def __init__(self, look_up, workers=2, clock=time.time):
        self.look_up = look_up
        self.workers = workers
        self.clock = clock
        self.lock = threading.Lock()
        self.known = {}
        self.looking = {}
        self.session = 0
        self.changed = threading.Condition()
        self.waiting = []
        self.threads = 0

    def fresh(self, ident):
        entry = self.known.get(ident)
        return entry if entry and entry["until"] > self.clock() else None

    def get(self, ident, directory):
        """The song's address: `{"info", "trimmed", "until", "at"}`."""
        with self.lock:
            entry = self.fresh(ident)
            if entry:
                return entry
            gate = self.looking.setdefault(ident, threading.Lock())
        with gate:
            with self.lock:
                entry = self.fresh(ident)
                if entry:
                    return entry
                session = self.session
            try:
                info, trimmed = self.look_up(ident, directory)
            finally:
                with self.lock:
                    if self.looking.get(ident) is gate:
                        del self.looking[ident]
            now = self.clock()
            entry = {"info": info, "trimmed": trimmed, "at": now,
                     "until": expiry(next((f.get("url") for f in info.get("formats") or []), None), now)}
            with self.lock:
                # Looked up for the account that has since signed out: good for this caller only.
                if session == self.session:
                    self.known.pop(ident, None)
                    self.known[ident] = entry
                    while len(self.known) > self.KEPT:
                        del self.known[next(iter(self.known))]
            return entry

    def forget(self, ident=None):
        """Drops one address, or all of them and the songs waiting (the account changed)."""
        with self.lock:
            if ident is not None:
                self.known.pop(ident, None)
                return
            self.known.clear()
            self.session += 1
        with self.changed:
            del self.waiting[:]

    def ahead(self, idents, directory):
        """Looks these up in the background, the first named first."""
        with self.changed:
            for ident in reversed(idents):
                self.waiting = [entry for entry in self.waiting if entry[0] != ident]
                self.waiting.append((ident, directory))
            del self.waiting[:-self.WAITING]
            while self.threads < self.workers:
                self.threads += 1
                threading.Thread(target=self.work, daemon=True).start()
            self.changed.notify_all()

    def work(self):
        while True:
            with self.changed:
                while not self.waiting:
                    self.changed.wait()
                ident, directory = self.waiting.pop()
            try:
                self.get(ident, directory)
            except Exception:  # noqa: BLE001 - a guess that fails costs nothing; the click will say why
                pass


# ---------------------------------------------------------------------------
# The service
# ---------------------------------------------------------------------------


class Failure(Exception):
    def __init__(self, kind, message):
        super().__init__(message)
        self.kind = kind


class Service:
    """One signed-in (or anonymous) YouTube Music session and its short-lived lists."""

    # A playlist is fetched whole and then paged from memory; this long later it is asked for again.
    FRESH = 300

    def __init__(self, state, js_runtimes):
        self.state = state
        self.js_runtimes = js_runtimes
        self.lock = threading.Lock()
        self.lists = {}
        self.fetching = {}
        self.signed_in = False
        self.cookie_file = None
        self.client = self.make_client(None)
        self.addresses = Addresses(self.look_up)
        self.idle = {}
        self.short_misses = self.GIVE_UP

    def make_client(self, cookies):
        from ytmusicapi import YTMusic
        if not cookies:
            return YTMusic()
        header = cookie_header(cookies)
        if "__Secure-3PAPISID=" not in header:
            raise Failure("auth", "These cookies hold no YouTube sign-in.")
        from ytmusicapi.helpers import initialize_headers
        headers = dict(initialize_headers())
        headers.update({
            "cookie": header,
            "x-goog-authuser": "0",
            "authorization": "SAPISIDHASH 0_0",
            "origin": "https://music.youtube.com",
            "x-origin": "https://music.youtube.com",
        })
        return YTMusic(auth=headers)

    # -- lists kept for a few minutes ------------------------------------

    def cached(self, key, make):
        """`make()`'s answer, shared by callers that ask while it is being made."""
        with self.lock:
            entry = self.lists.get(key)
            if entry and time.time() - entry[0] < self.FRESH:
                return entry[1]
            gate = self.fetching.setdefault(key, threading.Lock())
        with gate:
            with self.lock:
                entry = self.lists.get(key)
                if entry and time.time() - entry[0] < self.FRESH:
                    return entry[1]
            value = make()
            with self.lock:
                self.lists[key] = (time.time(), value)
                self.fetching.pop(key, None)
            return value

    def forget(self, *keys):
        with self.lock:
            for key in keys or list(self.lists):
                self.lists.pop(key, None)

    def need_sign_in(self):
        if not self.signed_in:
            raise Failure("auth", "Sign in to YouTube Music first.")

    def whole_playlist(self, ident):
        def make():
            if ident == "LM":
                self.need_sign_in()
                page = self.client.get_liked_songs(limit=None)
            else:
                page = self.client.get_playlist(ident, limit=None)
            page["id"] = ident
            return {"ref": playlist_ref(page), "tracks": tracks(page.get("tracks"))}
        return self.cached(("playlist", ident), make)

    # -- operations -------------------------------------------------------

    def op_hello(self, _):
        import ytmusicapi
        import yt_dlp.version
        return {"version": VERSION, "ytmusicapi": ytmusicapi.__version__,
                "yt_dlp": yt_dlp.version.__version__, "signed_in": self.signed_in}

    def op_sign_in(self, request):
        cookies = request.get("cookies") or []
        client = self.make_client(cookies)
        try:
            info = client.get_account_info()
        except Exception as error:  # noqa: BLE001 - whatever went wrong, the sign-in didn't take
            raise Failure("auth", "YouTube Music didn't accept the sign-in: %s" % error)
        os.makedirs(self.state, mode=0o700, exist_ok=True)
        path = os.path.join(self.state, "cookies.txt")
        descriptor = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
        with os.fdopen(descriptor, "w") as handle:
            handle.write(netscape_cookies(cookies))
        with self.lock:
            self.client, self.cookie_file, self.signed_in = client, path, True
            self.lists.clear()
            self.idle = {}
            self.short_misses = 0
        self.addresses.forget()
        return profile(info)

    def op_sign_out(self, _):
        with self.lock:
            self.client, self.signed_in, path = self.make_client(None), False, self.cookie_file
            self.cookie_file = None
            self.lists.clear()
            self.idle = {}
            self.short_misses = self.GIVE_UP
        self.addresses.forget()
        if path and os.path.exists(path):
            os.remove(path)
        return {}

    def op_import_cookies(self, request):
        """The YouTube cookies of a browser the user is signed in with."""
        from yt_dlp.cookies import extract_cookies_from_browser
        try:
            jar = extract_cookies_from_browser(request.get("browser") or "chrome")
        except Exception as error:  # noqa: BLE001
            raise Failure("other", str(error))
        out = []
        for cookie in jar:
            domain = cookie.domain or ""
            if domain.lstrip(".").endswith("youtube.com"):
                out.append({"name": cookie.name, "value": cookie.value, "domain": domain,
                            "path": cookie.path or "/", "expires": cookie.expires or 0,
                            "secure": bool(cookie.secure)})
        return {"cookies": out}

    def op_profile(self, _):
        self.need_sign_in()
        return profile(self.client.get_account_info())

    def op_playlists(self, _):
        self.need_sign_in()
        listed = self.cached(("library", "playlists"), lambda: self.client.get_library_playlists(limit=None))
        out = []
        for item in listed:
            # Liked Music has its own page; episodes aren't music.
            if item.get("playlistId") in ("LM", "SE"):
                continue
            shaped = playlist_ref(item)
            if shaped:
                out.append(shaped)
        return out

    def op_playlist(self, request):
        return self.whole_playlist(request["id"])["ref"]

    def op_playlist_items(self, request):
        songs = self.whole_playlist(request["id"])["tracks"]
        page = paging(songs, int(request.get("offset") or 0), int(request.get("limit") or PAGE))
        page["items"] = [{"added_at": None, "track": song} for song in page["items"]]
        return page

    def op_playlist_tracks(self, request):
        """Every song of a playlist at once, for the play queue."""
        return self.whole_playlist(request["id"])["tracks"]

    def op_liked(self, request):
        songs = self.whole_playlist("LM")["tracks"]
        page = paging(songs, int(request.get("offset") or 0), int(request.get("limit") or 50))
        page["items"] = [{"added_at": None, "track": song} for song in page["items"]]
        return page

    def op_liked_state(self, request):
        liked = {song["id"] for song in self.whole_playlist("LM")["tracks"]}
        return {ident: ident in liked for ident in request.get("ids") or []}

    def op_rate(self, request):
        self.need_sign_in()
        rating = "LIKE" if request.get("like") else "INDIFFERENT"
        for ident in request.get("ids") or []:
            self.client.rate_song(ident, rating)
        self.forget(("playlist", "LM"))
        return {}

    def op_saved_albums(self, _):
        self.need_sign_in()
        listed = self.cached(("library", "albums"), lambda: self.client.get_library_albums(limit=None))
        return [shaped for shaped in (album_from_listing(item) for item in listed) if shaped]

    def op_library_artists(self, _):
        self.need_sign_in()
        listed = self.cached(("library", "artists"), lambda: self.client.get_library_subscriptions(limit=50))
        return [shaped for shaped in (artist_from_listing(item) for item in listed) if shaped]

    def op_history(self, _):
        self.need_sign_in()
        return [{"track": song, "context": None, "played_at": None}
                for song in tracks(self.client.get_history())[:50]]

    def op_search(self, request):
        query = request.get("query") or ""
        offset = int(request.get("offset") or 0)
        if offset:
            # Only songs page on; the cached list grows as far as is asked.
            limit = offset + 20
            more = self.cached(("songs", query, limit), lambda: self.client.search(query, filter="songs", limit=limit))
            page = tracks(more)[offset:offset + 20]
            out = search_results([], page)
            out["tracks"]["offset"] = offset
            out["tracks"]["next"] = "more" if len(page) == 20 else None
            return out
        songs = tracks(self.client.search(query, filter="songs", limit=20))
        out = search_results(self.client.search(query), songs)
        out["tracks"]["next"] = "more" if len(songs) >= 20 else None
        return out

    def op_album(self, request):
        ident = request["id"]
        return self.cached(("album", ident), lambda: album(ident, self.client.get_album(ident)))

    def op_track(self, request):
        ident = request["id"]
        watch = self.client.get_watch_playlist(videoId=ident, limit=1)
        for item in watch.get("tracks") or []:
            if item.get("videoId") == ident:
                item.setdefault("thumbnails", item.get("thumbnail"))
                return track(item)
        raise Failure("missing", "YouTube Music has no such song.")

    def artist_page(self, ident):
        return self.cached(("artist", ident), lambda: self.client.get_artist(ident))

    def op_artist(self, request):
        return artist(request["id"], self.artist_page(request["id"]))

    def op_artist_songs(self, request):
        section = self.artist_page(request["id"]).get("songs") or {}
        browse = section.get("browseId")
        if browse:
            try:
                return self.whole_playlist(playlist_id({"browseId": browse}))["tracks"][:50]
            except Exception:  # noqa: BLE001 - the short list on the page will do
                pass
        return tracks(section.get("results"))

    def op_artist_albums(self, request):
        page = self.artist_page(request["id"])
        own = [{"name": page.get("name"), "id": request["id"]}]
        out, seen = [], set()
        for key in ("albums", "singles"):
            section = page.get(key) or {}
            listed = section.get("results") or []
            if section.get("params") and section.get("browseId"):
                try:
                    listed = self.client.get_artist_albums(section["browseId"], section["params"], limit=None)
                except Exception:  # noqa: BLE001
                    pass
            for item in listed:
                if key == "singles":
                    item = dict(item, type=item.get("type") or "Single")
                shaped = album_from_listing(item, own)
                if shaped and shaped["id"] not in seen:
                    seen.add(shaped["id"])
                    out.append(shaped)
        return out

    # -- songs to play ----------------------------------------------------

    # One player interface and no web page. Timed with a Premium sign-in, three
    # songs each: 1.8-2.2 s against 2.8-3.6 s for yt-dlp's own choice (the page,
    # then two interfaces), with the same 256 kbps stream offered. Leaving out
    # the interface's settings as well fails inside yt-dlp, and the TV interface
    # alone took 2.5-2.7 s.
    TRIMMED = {"youtube": {"player_client": ["web_music"], "player_skip": ["webpage"]}}
    # Signed out, that interface offers no sound Tint can play, and trying it
    # first added a second to every song. So the short way isn't tried signed
    # out, nor after it has missed this many songs running that the long way found.
    GIVE_UP = 2

    @contextlib.contextmanager
    def downloader(self, directory, trimmed):
        """A yt-dlp of this sign-in, to oneself for as long as it's held.

        They are kept between songs (yt-dlp isn't made for two threads at once,
        so each caller takes its own): a kept one has YouTube's player script
        read already.
        """
        import yt_dlp
        with self.lock:
            idle, cookies = self.idle, self.cookie_file
            spare = idle.get((directory, trimmed))
            instance = spare.pop() if spare else None
        if instance is None:
            options = {
                "quiet": True, "no_warnings": True, "noprogress": True, "noplaylist": True,
                "format": "141/140/bestaudio[ext=m4a]",
                "outtmpl": os.path.join(directory, "%(id)s.%(ext)s"),
                "retries": 3, "logger": QuietLogger(),
            }
            if cookies:
                options["cookiefile"] = cookies
            if self.js_runtimes:
                options["js_runtimes"] = self.js_runtimes
            if trimmed:
                options["extractor_args"] = self.TRIMMED
            instance = yt_dlp.YoutubeDL(options)
        try:
            yield instance
        finally:
            with self.lock:
                # After a sign-in or sign-out `self.idle` is another dictionary, and this one is let go.
                if idle is self.idle:
                    idle.setdefault((directory, trimmed), []).append(instance)

    @staticmethod
    def failure(error):
        text = str(error)
        missing = any(word in text for word in ("unavailable", "Private video", "not available"))
        return Failure("missing" if missing else "other", text)

    def look_up(self, ident, directory):
        """Asks YouTube where the song's sound is: yt-dlp's report, and whether the short way found it."""
        import yt_dlp
        url = "https://music.youtube.com/watch?v=%s" % ident
        short = self.short_misses < self.GIVE_UP
        if short:
            try:
                with self.downloader(directory, True) as downloader:
                    info = slim(downloader.sanitize_info(downloader.extract_info(url, download=False)))
                self.short_misses = 0
                return info, True
            except Exception:  # noqa: BLE001 - whatever the short way tripped on, the long way gets its turn
                pass
        try:
            with self.downloader(directory, False) as downloader:
                info = slim(downloader.sanitize_info(downloader.extract_info(url, download=False)))
        except yt_dlp.utils.DownloadError as error:
            raise self.failure(error)
        if short:
            self.short_misses += 1
        return info, False

    def op_resolve(self, request):
        """Songs likely to be played soon: their addresses are looked up while this answers."""
        self.addresses.ahead([str(ident) for ident in request.get("ids") or []], request["dir"])
        return {}

    def op_fetch(self, request):
        """Downloads a song's sound into `dir` and says where it is.

        AAC in an .m4a, which Core Audio decodes: 256 kbps (format 141) with a
        Premium sign-in, else 128 kbps (140). Without Premium, yt-dlp waits out
        the advert YouTube would have shown first (6 s on the songs tried),
        because the address isn't served before then.
        """
        import yt_dlp
        ident, directory = request["id"], request["dir"]
        os.makedirs(directory, exist_ok=True)
        while True:
            asked = time.time()
            entry = self.addresses.get(ident, directory)
            try:
                with self.downloader(directory, entry["trimmed"]) as downloader:
                    info = downloader.process_ie_result(copy.deepcopy(entry["info"]), download=True)
                    path = downloader.prepare_filename(info)
                break
            except yt_dlp.utils.DownloadError as error:
                self.addresses.forget(ident)
                # An address looked up a while ago may have stopped working: once more with a new one.
                if entry["at"] >= asked:
                    raise self.failure(error)
        return {"path": path, "duration_ms": int((info.get("duration") or 0) * 1000),
                "format": info.get("format_id"), "kbps": info.get("abr"),
                "bytes": os.path.getsize(path) if os.path.exists(path) else 0}


class QuietLogger:
    """yt-dlp's chatter goes to stderr; stdout carries only answers."""

    def debug(self, message):
        pass

    def info(self, message):
        pass

    def warning(self, message):
        pass

    def error(self, message):
        print(message, file=sys.stderr)


def classify(error):
    if isinstance(error, Failure):
        return error.kind
    name = type(error).__name__
    text = str(error)
    if name in ("ConnectionError", "Timeout", "ReadTimeout", "ConnectTimeout") or "Max retries" in text:
        return "network"
    if "401" in text or "403" in text or "Sign in" in text:
        return "auth"
    return "other"


def serve(state, js_runtimes):
    # Anything a library prints must not land among the answers.
    answers = os.fdopen(os.dup(sys.stdout.fileno()), "w", buffering=1)
    sys.stdout = sys.stderr
    writing = threading.Lock()
    service = Service(state, js_runtimes)

    def answer(payload):
        line = json.dumps(payload, separators=(",", ":"))
        with writing:
            answers.write(line + "\n")
            answers.flush()

    def handle(request):
        number = request.get("seq")
        try:
            operation = getattr(service, "op_" + str(request.get("op")), None)
            if operation is None:
                raise Failure("other", "Unknown operation %r" % request.get("op"))
            answer({"seq": number, "ok": True, "result": operation(request.get("args") or {})})
        except Exception as error:  # noqa: BLE001 - every failure becomes an answer
            answer({"seq": number, "ok": False, "kind": classify(error), "error": str(error)[:500]})

    with ThreadPoolExecutor(max_workers=6) as pool:
        for line in sys.stdin:
            line = line.strip()
            if not line:
                continue
            try:
                request = json.loads(line)
            except ValueError:
                continue
            pool.submit(handle, request)


def main(arguments):
    state = os.path.expanduser("~/Library/Application Support/Floe/YouTube")
    js_runtimes = {}
    index = 0
    while index < len(arguments):
        if arguments[index] == "--state":
            state = arguments[index + 1]
            index += 1
        elif arguments[index] == "--js":
            # name=path, e.g. node=/opt/homebrew/bin/node
            name, _, path = arguments[index + 1].partition("=")
            js_runtimes[name] = {"path": path} if path else {}
            index += 1
        index += 1
    serve(state, js_runtimes)


if __name__ == "__main__":
    main(sys.argv[1:])
