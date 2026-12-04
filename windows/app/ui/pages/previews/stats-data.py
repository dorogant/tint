#!/usr/bin/env python3
"""Writes the Stats previews' data: an invented listening history's numbers,
as the app words them (crates/history works them out in the app). Run it from
this folder after changing it:

    python3 stats-data.py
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


def slug(text):
    return "".join(c.lower() if c.isalnum() else "-" for c in text).strip("-")


def row(number, title, by, liked=False):
    return {"uri": "spotify:track:" + slug(title), "number": number, "title": title, "explicit": False,
            "artists": [{"id": slug(name), "name": name} for name in by], "artist-line": ", ".join(by),
            "album": "", "album-id": "", "duration": "3:40", "cover": picture(title), "has-cover": True,
            "liked": liked, "unplayable": False, "local": False}


ARTISTS = [("Velvet Harbor", 15060), ("Nora Quill", 9420), ("Glass Orchard", 7310), ("Ostrava Lights", 5880),
           ("Mirelle", 4100), ("Koda & the Tide", 3320), ("Lumen Fields", 2700), ("Sable Coast", 1930),
           ("Juniper Static", 1220), ("Ada Moreno", 640)]
SONGS = [("Low Tide", ["Velvet Harbor"], 14, True), ("Paper Moons", ["Nora Quill"], 11, False),
         ("Cinder Road", ["Glass Orchard", "Mirelle"], 9, True), ("Late Bloom", ["Ostrava Lights"], 8, False),
         ("Static Hearts", ["Velvet Harbor"], 7, False), ("Harbor Lights", ["Koda & the Tide"], 6, False),
         ("Quiet Engines", ["Lumen Fields"], 5, True), ("Saltwater", ["Sable Coast"], 4, False),
         ("Golden Hour", ["Juniper Static"], 3, False), ("Wire & Wood", ["Ada Moreno"], 2, False)]


def duration(seconds):
    if seconds >= 3600:
        return f"{seconds // 3600} hr {seconds % 3600 // 60} min"
    return f"{seconds // 60} min" if seconds >= 60 or seconds == 0 else f"{seconds} s"


def week_bars():
    days = [("Sat", "Sat, 28 Nov"), ("Sun", "Sun, 29 Nov"), ("Mon", "Mon, 30 Nov"), ("Tue", "Tue, 1 Dec"),
            ("Wed", "Wed, 2 Dec"), ("Thu", "Thu, 3 Dec"), ("Fri", "Fri, 4 Dec")]
    seconds = [4200, 0, 7900, 3100, 10400, 6200, 2600]
    most = max(seconds)
    return [{"share": s / most, "label": short, "tip": f"{full}: {duration(s)}"} for (short, full), s in zip(days, seconds)], \
        f"Most: Wed, 2 Dec, {duration(most)}"


def month_bars():
    seconds = [(i * 7919) % 9000 if i % 5 else 0 for i in range(30)]
    most = max(seconds)
    bars = []
    for i, s in enumerate(seconds):
        day = (i + 5) % 30 + 1
        bars.append({"share": s / most, "label": str(day) if (29 - i) % 4 == 0 else "", "tip": f"{day} Nov: {duration(s)}"})
    return bars


def base():
    bars, most = week_bars()
    return {
        "StatsData.ready": True,
        "StatsData.counted": True,
        "StatsData.note": "What you listened to in Tint on this PC, for 30 seconds or more. Counting since 3 November 2026.",
        "StatsData.period": 1,
        "StatsData.tiles": ["15 hr 23 min", "312", "148", "61"],
        "StatsData.chart-title": "Listening by the day",
        "StatsData.chart-most": most,
        "StatsData.bars": bars,
        "StatsData.nothing": "",
        "StatsData.top-artists": [{"name": name, "time": duration(s), "share": s / ARTISTS[0][1]} for name, s in ARTISTS],
        "StatsData.top-songs": [{"song": row(i + 1, title, by, liked), "plays": f"{plays}×"} for i, (title, by, plays, liked) in enumerate(SONGS)],
        "StatsData.range": 0,
        "StatsData.connected": True,
        "StatsData.ranking-state": enum("LoadState.ready"),
        "StatsData.ranked-artists": [{"id": slug(name), "uri": "spotify:artist:" + slug(name), "kind": enum("CardKind.artist"),
                                      "title": name, "subtitle": "", "cover": picture(name), "has-cover": True} for name, _ in ARTISTS[:8]],
        "StatsData.ranked-songs": [row(0, title, by, liked) for title, by, _, liked in SONGS],
        "StatsData.can-show-more": True,
        "Pages.playing-uri": "spotify:track:paper-moons",
    }


def write(name, data):
    with open(os.path.join(HERE, name + ".json"), "w") as out:
        json.dump(data, out, ensure_ascii=False, indent=1)
        out.write("\n")


write("stats", base())
month = base()
month.update({"StatsData.period": 2, "StatsData.bars": month_bars(), "StatsData.chart-most": "Most: Sat, 21 Nov, 2 hr 29 min",
              "StatsData.tiles": ["52 hr 8 min", "1,046", "402", "129"]})
write("stats-month", month)
today = base()
today.update({"StatsData.period": 0, "StatsData.chart-title": "Listening by the hour", "StatsData.chart-most": "",
              "StatsData.bars": [{"share": 0, "label": ["12 AM", "6 AM", "12 PM", "6 PM"][h // 6] if h % 6 == 0 else "", "tip": ""} for h in range(24)],
              "StatsData.tiles": ["0 min", "0", "0", "0"], "StatsData.nothing": "Nothing played in Tint today yet.",
              "StatsData.connected": False})
write("stats-today", today)
empty = base()
empty.update({"StatsData.counted": False, "StatsData.note": "What you listened to in Tint on this PC, for 30 seconds or more.",
              "StatsData.ranking-state": enum("LoadState.loading")})
write("stats-empty", empty)
failed = base()
failed.update({"StatsData.ranking-state": enum("LoadState.failed"), "StatsData.ranking-error": "Spotify didn't answer. Check the connection and try again."})
write("stats-failed", failed)
