#!/usr/bin/env python3
"""Writes the invented data for editing-sheet.slint and editing-drag.slint.
Every name here is made up."""
import json, os

here = os.path.dirname(os.path.abspath(__file__))
art = "../../../../crates/artwork/tests/fixtures/synthetic/"
covers = ["vivid", "pastel", "sepia", "navy-bands", "violet-haze", "dark-forest", "grey-photo-cool", "black-brown"]

def image(name):
    return {"@image": art + name + ".png"}

def save_row(id, name, detail, cover, ticked=False, loading=False):
    return {"id": id, "name": name, "detail": detail, "cover": image(cover) if cover else {"@image": art + "vivid.png"},
            "has-cover": cover is not None, "ticked": ticked, "loading": loading}

sheet = {
    "SaveSheet.saved-in": [
        save_row("", "Liked Songs", "1,284 songs", None, ticked=True),
        save_row("p1", "Night Bus Home", "42 songs", "navy-bands", ticked=True),
    ],
    "SaveSheet.others": [
        save_row("p2", "Kitchen Radio", "118 songs", "pastel", ticked=True),
        save_row("p3", "Slow Mornings", "21 songs", "sepia"),
        save_row("p4", "Run Club Tempo", "", "vivid", loading=True),
        save_row("p5", "Untitled Drafts", "3 songs", None),
    ],
    "SaveSheet.changed": True,
}

songs = [
    ("Paper Lanterns", "Ola Brenner", "Harbour Lights", "3:41"),
    ("Glass Orchard", "The Quiet Engines", "Orchard", "4:02"),
    ("Lowtide", "Mira Vey", "Salt & Static", "2:58"),
    ("Corduroy Sun", "Felix Arden, Nadi", "Corduroy Sun", "3:17"),
    ("Tin Roof Rain", "Ola Brenner", "Harbour Lights", "3:55"),
    ("Second Platform", "Kestrel Lane", "Commuter", "4:26"),
    ("Mosaic", "June Okoro", "Tiles", "3:03"),
    ("Small Hours", "The Quiet Engines", "Orchard", "5:12"),
    ("Neon Fern", "Mira Vey", "Salt & Static", "3:33"),
    ("Long Way Round", "Kestrel Lane", "Commuter", "4:48"),
]

def track(i, s):
    title, artists, album, length = s
    names = [a.strip() for a in artists.split(",")]
    return {"uri": "spotify:track:invented%d" % i, "number": 0, "title": title, "explicit": i == 3,
            "artists": [{"id": n.lower().replace(" ", "-"), "name": n} for n in names],
            "artist-line": artists, "album": album, "album-id": album.lower().replace(" ", "-"),
            "duration": length, "cover": image(covers[i % len(covers)]), "has-cover": True,
            "liked": i in (0, 4), "saved": i in (0, 2, 4, 7), "unplayable": False, "local": False}

def playlist(id, name, cover, editable=True, playing=False, pinned=False):
    return {"id": id, "name": name, "cover": image(cover), "has-cover": True, "playing": playing,
            "pinned": pinned, "editable": editable}

base = {
    "Account.name": "Sam Rivera",
    "Account.connected": True,
    "Account.has-avatar": False,
    "Sidebar.section": {"@enum": "SidebarSection.playlist"},
    "Sidebar.selected-playlist": "p1",
    "Sidebar.playlists": [
        playlist("p1", "Night Bus Home", "navy-bands", playing=True),
        playlist("p2", "Kitchen Radio", "pastel"),
        playlist("p3", "Slow Mornings", "sepia"),
        playlist("p6", "Made For You: Weekly", "violet-haze", editable=False),
        playlist("p4", "Run Club Tempo", "vivid"),
        playlist("p5", "Untitled Drafts", "dark-forest"),
    ],
    "PlaylistData.state": {"@enum": "LoadState.ready"},
    "PlaylistData.head": {"title": "Night Bus Home", "subtitle": "For the last ride back.",
                          "detail": "Sam Rivera · 10 songs · 39 min", "cover": image("navy-bands"),
                          "has-cover": True, "glow": {"@color": "#4e6ab9"}},
    "PlaylistData.rows": [track(i, s) for i, s in enumerate(songs)],
    "PlaylistData.has-songs": True,
    "PlaylistData.editable": True,
    "Drag.active": True,
    "Drag.uri": "spotify:track:invented1",
    "Drag.title": "Glass Orchard",
}

def write(name, data):
    with open(os.path.join(here, name), "w") as f:
        json.dump(data, f, indent=1, ensure_ascii=False)
        f.write("\n")

write("editing-sheet.json", sheet)
# Within the playlist (drawn at 1220x800): row 1 dragged down to the gap before row 4.
write("editing-drag-move.json", dict(base, **{"Drag.from-row": 1, "Drag.x": 700, "Drag.y": 600}))
# Onto "Kitchen Radio" in the sidebar, with the label from an earlier drop. The
# sidebar names its row in `Drag.target-*` as the pointer crosses into it; a
# still picture has no crossing, so they are given here.
write("editing-drag-sidebar.json", dict(base, **{"Drag.from-row": 1, "Drag.x": 120, "Drag.y": 283,
       "Drag.target-id": "p2", "Drag.target-name": "Kitchen Radio",
       "Drag.toast": "Added to Slow Mornings", "Drag.toast-shown": True}))
