#!/usr/bin/env python3
"""Writes the Mix previews' data: the questionnaire, and a running mix of
invented songs as the app words them (app/src/app/mix.rs). Run it from this
folder after changing it:

    python3 mix-data.py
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


def row(title, by, length, state, liked=False):
    song = {"uri": "spotify:track:" + slug(title), "number": 0, "title": title, "explicit": False,
            "artists": [{"id": slug(name), "name": name} for name in by], "artist-line": ", ".join(by),
            "album": "", "album-id": "", "duration": length, "cover": picture(title), "has-cover": True,
            "liked": liked, "unplayable": False, "local": False}
    return {"song": song, "state": enum("MixRowState." + state)}


NEXT = [("Paper Moons", ["Nora Quill"], "3:12", "queued"), ("Cinder Road", ["Glass Orchard", "Mirelle"], "4:05", "queued"),
        ("Late Bloom", ["Ostrava Lights"], "3:48", "upcoming"), ("Harbor Lights", ["Koda & the Tide"], "2:57", "upcoming"),
        ("Quiet Engines", ["Lumen Fields"], "5:10", "upcoming"), ("Saltwater", ["Sable Coast"], "3:33", "upcoming"),
        ("Golden Hour", ["Juniper Static"], "4:21", "upcoming"), ("Wire & Wood", ["Ada Moreno"], "3:02", "upcoming"),
        ("Northern Glass", ["Mirelle"], "3:44", "upcoming"), ("Ember Song", ["Velvet Harbor"], "4:40", "upcoming")]

QUESTIONS = {"MixData.source": 0, "MixData.liked": 0, "MixData.heard": 0, "MixData.mood": 2, "MixData.energy": 1,
             "MixData.length": 1, "MixData.phase": enum("MixPhase.idle")}

RUNNING = {
    "MixData.phase": enum("MixPhase.running"),
    "MixData.live-mood": 1,
    "MixData.live-energy": 0,
    "MixData.live-liked": 0,
    "MixData.live-skip-heard": True,
    "MixData.progress": "11:40 / 1:00:00",
    "MixData.has-current": True,
    "MixData.current": row("Low Tide", ["Velvet Harbor"], "3:40", "playing", liked=True),
    "MixData.next": [row(*entry) for entry in NEXT],
    "Pages.playing-uri": "spotify:track:low-tide",
}

STATES = {
    "mix": QUESTIONS,
    "mix-ended": dict(QUESTIONS, **{"MixData.ending": "The last mix played to its end.", "MixData.mood": 0, "MixData.length": 3}),
    "mix-problem": dict(QUESTIONS, **{"MixData.problem": "Songs came back, but none fit these answers. Loosen the mood or allow more songs.", "MixData.mood": 4}),
    "mix-preparing": dict(QUESTIONS, **{"MixData.phase": enum("MixPhase.preparing")}),
    "mix-running": RUNNING,
    "mix-running-notes": dict(RUNNING, **{
        "MixData.origin": "Tint's own history is still thin, so this mix started from what Spotify says you played recently.",
        "MixData.problem": "ReccoBeats couldn't be reached. Check the connection and try again.",
        "MixData.choosing": True, "MixData.live-liked": 2, "MixData.live-mood": 4, "MixData.live-energy": 2,
        "MixData.progress": "Keeps going"}),
    "mix-starting": {"MixData.phase": enum("MixPhase.starting"), "MixData.progress": "0:00 / 30:00", "MixData.choosing": True,
                     "MixData.nothing-next": "Looking for songs that fit."},
}

for name, data in STATES.items():
    with open(os.path.join(HERE, name + ".json"), "w") as out:
        json.dump(data, out, indent=1, ensure_ascii=False)
