#!/usr/bin/env python3
"""Writes the previews' data: the made-up library the Mac's own layout test
draws (Tests/LayoutRenderSupport.swift), so a preview can be laid beside the
Mac's picture of the same page. Run it from this folder after changing it:

    python3 make-data.py

Covers are the artwork crate's test pictures, one per album by name.
"""
import json
import os
import zlib

HERE = os.path.dirname(os.path.abspath(__file__))
COVERS = "../../../../crates/artwork/tests/fixtures/synthetic/"
PICTURES = ["vivid", "violet-haze", "pastel", "navy-bands", "dark-forest", "sepia", "dark-navy",
            "black-deep-red-detail", "grey-photo-cool", "b-w-photo-warm", "black-neon-green-mark", "faint-sepia"]


def picture(name):
    return {"@image": COVERS + PICTURES[zlib.crc32(name.encode()) % len(PICTURES)] + ".png"}


def enum(value):
    return {"@enum": value}


def color(value):
    return {"@color": value}


def slug(text):
    return "".join(c.lower() if c.isalnum() else "-" for c in text).strip("-")


def artists(names):
    return [{"id": slug(name), "name": name} for name in names]


class Album:
    def __init__(self, name, by, year, kind="album"):
        self.name, self.by, self.year, self.kind = name, by, year, kind
        self.id = slug(name)

    def card(self, subtitle=None):
        return {"id": self.id, "uri": "spotify:album:" + self.id, "kind": enum("CardKind.album"), "title": self.name,
                "subtitle": ", ".join(self.by) if subtitle is None else subtitle,
                "cover": picture(self.name), "has-cover": True}


cyberpunk = Album("Cyberpunk 2077: Radio, Vol. 2 (Original Soundtrack)", ["Połoz", "Tinnitus"], "2020")
limitless = Album("Limitless (Original Motion Picture Soundtrack)", ["Paul Leonard-Morgan"], "2011")
social = Album("The Social Network (Soundtrack from the Motion Picture)", ["Trent Reznor and Atticus Ross"], "2010")
panchiko = Album("D>E>A>T>H>M>E>T>A>L", ["Panchiko"], "2016", "single")
somebody = Album("som1callsomebody", ["saraunh0ly"], "2023", "single")
currents = Album("Currents", ["Tame Impala"], "2015")
slow_rush = Album("The Slow Rush", ["Tame Impala"], "2020")
deadbeat = Album("Deadbeat", ["Tame Impala"], "2025")
lonerism = Album("Lonerism", ["Tame Impala"], "2012")
innerspeaker = Album("Innerspeaker", ["Tame Impala"], "2010")
kunteynir = Album("Основа", ["Kunteynir"], "2019")
brothers = Album("Glory to the Heroes", ["Brothers Ivan"], "2022")
fortuna = Album("Морфін", ["FORTUNA 812"], "2021", "single")
kizaru = Album("Born to Trap", ["kizaru"], "2018")
thug = Album("Ice Cold Hits Vol. 1", ["FRIENDLY THUG 52 NGG"], "2023")


def duration(ms):
    seconds = ms // 1000
    return "%d:%02d" % (seconds // 60, seconds % 60)


def track(name, album, ms=214_000, explicit=False, liked=False, number=0, cover=True, **more):
    row = {"uri": "spotify:track:" + slug(album.id + "-" + name), "number": number, "title": name,
           "explicit": explicit, "artists": artists(album.by), "artist-line": ", ".join(album.by),
           "album": album.name, "album-id": album.id, "duration": duration(ms), "liked": liked,
           "has-cover": cover}
    if cover:
        row["cover"] = picture(album.name)
    row.update(more)
    return row


def playlist_card(name, owner="тохідзе"):
    return {"id": slug(name), "uri": "spotify:playlist:" + slug(name), "kind": enum("CardKind.playlist"),
            "title": name, "subtitle": owner, "cover": picture(name), "has-cover": True}


def artist_card(name):
    return {"id": slug(name), "uri": "spotify:artist:" + slug(name), "kind": enum("CardKind.artist"),
            "title": name, "subtitle": "", "cover": picture(name), "has-cover": True}


def playlist_tracks(count=28, liked=False):
    names = ["On My Way to Hell", "Limitless", "Сік", "Морфін", "Narcotic", "Rari",
             "Glory to the Heroes (Слава героям) — Extended Folk Version", "In Motion", "Let It Happen",
             "Laputa", "Borderline", "Intriguing Possibilities", "Night City Blues", "Eventually"]
    sources = [cyberpunk, limitless, kunteynir, fortuna, kizaru, thug, brothers, social, currents,
               panchiko, slow_rush, social, cyberpunk, currents]
    return [track(names[i % len(names)], sources[i % len(sources)], ms=150_000 + i * 7_919 % 180_000,
                  explicit=i % 5 == 1, liked=liked) for i in range(count)]


# The states whose Mac pictures were drawn with a scroll bar taking room, which
# a preview narrows its page for (panel.slint, `as-mac-picture`). Albums and the
# search hint don't overflow the window, so their pictures have no scroll bar.
PICTURED = {"playlist", "album", "songs", "artist", "search", "home"}


def write(name, data):
    if name in PICTURED:
        data = dict(data, **{"as-mac-picture": True})
    with open(os.path.join(HERE, name + ".json"), "w") as file:
        json.dump(data, file, ensure_ascii=False, indent=1)
        file.write("\n")


PLAYLIST_HEAD = {
    "title": "Френдлі Технік Хайпо-Мадафака Бітз",
    "subtitle": "Все, що грає на кухні після другої ночі. Без пропусків.",
    "detail": "тохідзе · 211 songs · 1 hr 44 min",
    "cover": picture("Френдлі"), "has-cover": True, "glow": color("#b9624e"),
}

# A playlist: as the Mac's picture, with one row playing lower down.
write("playlist", {
    "PlaylistData.state": enum("LoadState.ready"),
    "PlaylistData.head": PLAYLIST_HEAD,
    "PlaylistData.rows": playlist_tracks(),
    "PlaylistData.has-songs": True,
})
# The same playlist grown to 2,000 songs and scrolled far down: only the rows in view are built.
long = playlist_tracks(2000)
write("playlist-long", {
    "scroll": 56_000,
    "PlaylistData.state": enum("LoadState.ready"),
    "PlaylistData.head": PLAYLIST_HEAD,
    "PlaylistData.rows": long,
    "PlaylistData.has-songs": True,
    "PlaylistData.has-more": True,
    "PlaylistData.loading-more": True,
    "Pages.playing-uri": long[1003]["uri"],
    "Playback.playing": True,
})
write("playlist-loading", {"PlaylistData.state": enum("LoadState.loading")})
write("playlist-empty", {
    "PlaylistData.state": enum("LoadState.ready"),
    "PlaylistData.head": dict(PLAYLIST_HEAD, title="таг", subtitle="", detail="тохідзе · 0 songs", pinned=True),
})
# Someone else's playlist: Development Mode won't list its songs.
write("playlist-locked", {
    "PlaylistData.state": enum("LoadState.ready"),
    "PlaylistData.head": dict(PLAYLIST_HEAD, title="Lo-fi Focus", subtitle="", detail="Marta K. · 140 songs"),
    "PlaylistData.can-list": False,
})
# One of Spotify's own playlists: hidden from developer apps, but it plays.
write("playlist-hidden", {
    "PlaylistData.state": enum("LoadState.failed"),
    "PlaylistData.error": "Spotify doesn't share this playlist with developer apps, but you can play it.",
    "PlaylistData.retryable": False,
})
write("playlist-failed", {
    "PlaylistData.state": enum("LoadState.failed"),
    "PlaylistData.error": "The Internet connection appears to be offline.",
})
# A playlist without a picture of its own shows four of its albums.
write("playlist-mosaic", {
    "PlaylistData.state": enum("LoadState.ready"),
    "PlaylistData.head": {"title": "House", "detail": "тохідзе · 64 songs",
                          "mosaic": [picture(a.name) for a in (cyberpunk, limitless, kunteynir, fortuna)]},
    "PlaylistData.rows": playlist_tracks(12),
    "PlaylistData.has-songs": True,
    "PlaylistData.sort": enum("TrackSort.added"),
    "PlaylistData.filter": "glory",
})

ALBUM_SONGS = ["Let It Happen", "Nangs", "The Moment", "Yes I'm Changing", "Eventually", "Gossip",
               "The Less I Know the Better", "Past Life", "Disciples", "'Cause I'm a Man",
               "Reality in Motion", "Love/Paranoia", "New Person, Same Old Mistakes"]
album_rows = [track(name, currents, ms=180_000 + i * 13_000, number=i + 1, cover=False)
              for i, name in enumerate(ALBUM_SONGS)]
write("album", {
    "AlbumData.state": enum("LoadState.ready"),
    "AlbumData.head": {"title": "Currents", "detail": "2015 · 13 songs · 55 min", "byline": artists(["Tame Impala"]),
                       "cover": picture("Currents"), "has-cover": True, "glow": color("#a04a9a")},
    "AlbumData.rows": album_rows,
    "Pages.playing-uri": album_rows[12]["uri"],
})
write("album-loading", {"AlbumData.state": enum("LoadState.loading")})
write("album-failed", {"AlbumData.state": enum("LoadState.failed"),
                       "AlbumData.error": "The Internet connection appears to be offline."})

write("songs", {
    "SongsData.detail": "1,204 songs",
    "SongsData.rows": playlist_tracks(28, liked=True),
    "SongsData.has-songs": True,
    "SongsData.has-more": True,
})
write("songs-loading", {"SongsData.loading-more": True})
write("songs-failed", {"SongsData.error": "The Internet connection appears to be offline."})

search_songs = [track("Let It Happen", currents, 467_000), track("Loser", deadbeat, 223_000, True),
                track("New Person, Same Old Mistakes", currents, 363_000), track("Borderline", slow_rush, 237_000),
                track("Loser", deadbeat, 223_000, True), track("One More Hour", slow_rush, 432_000),
                track("Eventually", currents, 318_000), track("My Old Ways", deadbeat, 298_000, True),
                track("Dracula", deadbeat, 205_000, True), track("The Less I Know the Better", currents, 216_000)]

discography = [deadbeat, slow_rush, currents, lonerism, innerspeaker,
               Album("Live Versions", ["Tame Impala"], "2014"),
               Album("Lost in Yesterday", ["Tame Impala"], "2020", "single")]
ARTIST = {
    "ArtistData.state": enum("LoadState.ready"),
    "ArtistData.head": {"title": "Tame Impala", "detail": "Psychedelic Rock · Neo-Psychedelia",
                        "cover": picture("Tame Impala"), "has-cover": True, "glow": color("#6a45b0")},
    "ArtistData.popular": [search_songs[i] for i in (0, 1, 2, 3, 5)],
    "ArtistData.can-show-more": True,
    "ArtistData.albums": [a.card(a.year + " · " + a.kind.capitalize()) for a in discography],
}
write("artist", ARTIST)
write("artist-loading", {"ArtistData.state": enum("LoadState.loading")})
write("artist-failed", {"ArtistData.state": enum("LoadState.failed"),
                        "ArtistData.error": "The Internet connection appears to be offline."})

saved = [currents, limitless, social, lonerism, slow_rush, brothers, kizaru, innerspeaker]
write("albums", {"AlbumsData.state": enum("LoadState.ready"), "AlbumsData.count": "8 albums",
                 "AlbumsData.albums": [a.card() for a in saved]})
# Three hundred saved albums, scrolled: only the rows of cards in view are built.
many = [Album("Album %d" % (i + 1), ["Artist %d" % (i % 37 + 1)], "2020") for i in range(300)]
write("albums-many", {"scroll": 4000, "AlbumsData.state": enum("LoadState.ready"), "AlbumsData.count": "300 albums",
                      "AlbumsData.albums": [a.card() for a in many]})
write("albums-loading", {"AlbumsData.state": enum("LoadState.loading")})
write("albums-empty", {"AlbumsData.state": enum("LoadState.ready")})
write("albums-failed", {"AlbumsData.state": enum("LoadState.failed")})

SEARCH_ARTISTS = ["Tame Impala", "Gorillaz", "The Neighbourhood", "sombr", "Tamed Impala", "Taco Hemingway",
                  "Kevin Parker / Tame Impala Tribute Band", "sanah"]
write("search", {
    "SearchData.state": enum("SearchState.results"),
    "SearchData.songs": search_songs,
    "SearchData.can-show-more": True,
    "SearchData.artists": [artist_card(name) for name in SEARCH_ARTISTS],
    "SearchData.albums": [a.card() for a in (currents, slow_rush, deadbeat, lonerism, innerspeaker)],
    "SearchData.playlists": [playlist_card("This Is Tame Impala", "Spotify"), playlist_card("Tame Impala Radio", "Spotify"),
                             playlist_card("psych rock but make it 2026", "Олександра Шевченко-Ковальчук")],
})
write("search-idle", {"SearchData.state": enum("SearchState.idle")})
write("search-searching", {"SearchData.state": enum("SearchState.searching")})
write("search-none", {"SearchData.state": enum("SearchState.results")})
write("search-failed", {"SearchData.state": enum("SearchState.idle"),
                        "SearchData.error": "The Internet connection appears to be offline."})

TOP = ["Paul Leonard-Morgan", "PureSnow", "FRIENDLY THUG 52 NGG", "Kunteynir", "FORTUNA 812", "VILLIAN",
       "Brothers Ivan", "kizaru", "Tame Impala", "Trent Reznor and Atticus Ross", "Panchiko", "Френдлі Технік Хайпо"]
shortcuts = [cyberpunk.card(), somebody.card(), panchiko.card(), playlist_card("Френдлі Технік Хайпо-Мадафака Бітз"),
             limitless.card(), playlist_card("Ambient"), social.card(), currents.card()]
recent = [track("Сік", kunteynir), track("Морфін", fortuna), track("Glory to the Heroes", brothers),
          track("Narcotic", kizaru), track("Rari", thug), track("Borderline", slow_rush),
          track("Слава героям", lonerism), track("Нічне місто", thug), track("Blue Light", kunteynir),
          track("Late Bloomer", brothers), track("Parade", slow_rush), track("Zhovtyi", fortuna)]
HOME = {
    "HomeData.greeting": "Good evening, тохідзе",
    "HomeData.shortcuts": shortcuts,
    "HomeData.recent": recent,
    "HomeData.top-artists": [artist_card(name) for name in TOP],
    "HomeData.saved-albums": [a.card() for a in saved],
    "Pages.playing-context": shortcuts[3]["uri"],
    "Playback.playing": True,
}
write("home", HOME)
# A new account: a greeting and nothing else yet.
write("home-empty", {"HomeData.greeting": "Good evening"})
# No saved albums: the playlists take the last shelf. And the library failed to refresh.
write("home-playlists", dict(HOME, **{
    "HomeData.saved-albums": [],
    "HomeData.playlists": [playlist_card(name) for name in ("{#}", "House", "Ambient", "Brazil", "таг", "андер ґопаца",
                                                             "Late Night Drives Through An Empty City", "Gym")],
    "HomeData.error": "The Internet connection appears to be offline.",
}))
