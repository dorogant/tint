#!/usr/bin/env python3
"""Writes the JSON for every frame, panel and setup preview in this folder.

Made-up names only. Run it from here after changing what the previews show:

    python3 make-data.py
"""
import copy
import json

FIX = "../../../../crates/artwork/tests/fixtures/synthetic/"
BACK = "../../../../crates/backdrop/tests/reference/"


def image(name):
    return {"@image": FIX + name + ".png"}


def enum(value):
    return {"@enum": value}


COVERS = ["vivid", "pastel", "sepia", "navy-bands", "violet-haze", "dark-forest", "grey-photo-cool",
          "b-w-photo-warm", "faint-sepia", "dark-navy", "black-brown", "white-black-type"]
NAMES = ["{#}", "House", "Ambient", "Brazil", "Late Night Drives Through Arizona", "Lo-fi Focus", "Gym",
         "Deep Work", "Sunday Kitchen", "Road Trip 2024", "Piano Only", "Ninety-Six"]


def playlist(i, **extra):
    row = {"id": f"p{i}", "name": NAMES[i], "cover": image(COVERS[i]), "has-cover": i != 3,
           "playing": i == 1, "pinned": i in (2, 5)}
    row.update(extra)
    return row


BASE = {
    "Shell.backdrop": {"@image": BACK + "state-4-winddown-navy.png"},
    "Account.name": "Mira Okafor",
    "Account.connected": True,
    "Account.library-connected": True,
    "Sidebar.section": enum("SidebarSection.home"),
    "Sidebar.playlists": [playlist(i) for i in range(len(NAMES))],
    "Playback.has-track": True,
    "Playback.title": "Paper Lanterns",
    "Playback.artists": "Mira Solen, The Low Tides",
    "Playback.album": "Harbour Lights",
    "Playback.cover": image("vivid"),
    "Playback.has-cover": True,
    "Playback.playing": False,
    "Playback.progress": 0.18,
    "Playback.elapsed": "1:04",
    "Playback.remaining": "-4:59",
    "Playback.volume": 0.7,
    "Window.can-go-back": True,
    "Shell.song-artists": ["Mira Solen", "The Low Tides"],
}

CONNECT = {
    "Connect.has-current": True,
    "Connect.current": {"id": "t0", "title": "Paper Lanterns", "artists": "Mira Solen, The Low Tides",
                        "length": "6:03", "cover": image("vivid"), "has-cover": True},
    "Connect.queue": [
        {"id": f"t{i}", "title": t, "artists": a, "length": l, "cover": image(c), "has-cover": True}
        for i, (t, a, l, c) in enumerate([
            ("Glass Harbour", "Mira Solen", "3:41", "pastel"),
            ("Low Tide Lullaby", "The Low Tides", "4:12", "navy-bands"),
            ("Signal Fires", "Orrin Vale", "2:58", "sepia"),
            ("Northbound", "Kesh & the Field", "5:20", "dark-forest"),
            ("Copper Sky", "Mira Solen", "3:05", "violet-haze"),
        ], start=1)],
    "Connect.devices": [
        {"id": "d0", "name": "Tint", "kind": enum("DeviceKind.computer"), "active": True, "restricted": False, "pending": False},
        {"id": "d1", "name": "Living Room Speaker", "kind": enum("DeviceKind.speaker"), "active": False, "restricted": False, "pending": False},
        {"id": "d2", "name": "Mira's Phone", "kind": enum("DeviceKind.phone"), "active": False, "restricted": False, "pending": False},
        {"id": "d3", "name": "Bedroom TV", "kind": enum("DeviceKind.tv"), "active": False, "restricted": True, "pending": False},
    ],
}

VISUALS = {
    "Visuals.live": True,
    "Visuals.kind": enum("BackgroundKind.beams"),
    "Visuals.preset": enum("BackgroundPreset.club"),
    "Visuals.auto-preset": True,
    "Visuals.auto-status": "Club · from genre: ukrainian electronic",
    "Visuals.sensitivity": 1.2,
    "Visuals.cover-motion": True,
}


def frame(name, extra=None):
    data = copy.deepcopy(BASE)
    data.update(copy.deepcopy(CONNECT))
    data.update(VISUALS)
    data.update(extra or {})
    with open(f"frame-{name}.json", "w") as out:
        json.dump(data, out, indent=1, ensure_ascii=False)
        out.write("\n")


frame("library")
frame("now-playing", {"Window.surface": enum("Surface.now-playing")})
frame("lyrics", {"Window.surface": enum("Surface.lyrics")})
frame("hidden", {"Window.surface": enum("Surface.now-playing"), "Playing.controls-hidden": True})
frame("hidden-awake", {"Window.surface": enum("Surface.now-playing"), "Playing.controls-hidden": True,
                       "Shell.controls-awake": True})
frame("nothing-playing", {"Playback.has-track": False})
frame("banner-lost", {"Shell.banner": enum("Banner.lost")})
frame("banner-pairing", {"Shell.banner": enum("Banner.pairing"), "Shell.banner-text": "Tint"})
frame("banner-failed", {"Shell.banner": enum("Banner.failed")})
frame("banner-error", {"Shell.banner": enum("Banner.error"),
                       "Shell.banner-text": "\u201cGlass Harbour\u201d can't be played in your country."})
frame("update", {"Shell.update-version": "0.5.0"})

for panel in ["background", "queue", "devices", "account", "settings"]:
    frame(f"panel-{panel}", {"Shell.panel": enum(f"Panel.{panel}")})
frame("panel-appearance", {"Shell.panel": enum("Panel.appearance"), "Shell.accent-from-cover": True})
frame("panel-background-tuned", {"Shell.panel": enum("Panel.background"), "Visuals.fine-tune": True,
                                 "Visuals.auto-preset": False, "Visuals.preset": enum("BackgroundPreset.custom"),
                                 "Visuals.reactivity": 1.4, "Visuals.speed": 1.3, "Visuals.glow": 1.86,
                                 "Visuals.vividness": 1.25, "Visuals.punch": 1.8, "Visuals.beam-count": 8})
frame("panel-queue-permission", {"Shell.panel": enum("Panel.queue"), "Connect.needs-permission": True})
frame("panel-devices-error", {"Shell.panel": enum("Panel.devices"),
                              "Connect.error": "Spotify didn't answer. Check your connection and try again."})
# Anchors are where the real buttons sit at 1710x1000 (checked with --click).
frame("panel-cover", {"Shell.panel": enum("Panel.cover"), "Window.surface": enum("Surface.now-playing"),
                      "Shell.cover-anchor-x": 672, "Shell.cover-anchor-y": 395})
frame("panel-track-menu", {"Shell.panel": enum("Panel.track-menu"), "Shell.menu-x": 900, "Shell.menu-y": 950})
frame("panel-track-more", {"Shell.panel": enum("Panel.track-menu"), "Shell.menu-short": True,
                           "Shell.menu-x": 1094, "Shell.menu-y": 935})
frame("panel-playlist-menu", {"Shell.panel": enum("Panel.playlist-menu"), "Shell.menu-x": 120, "Shell.menu-y": 400,
                              "Shell.menu-id": "p2", "Shell.menu-pinned": True})
frame("panel-account", {"Shell.panel": enum("Panel.account"), "Shell.menu-x": 212, "Shell.menu-y": 866})

SETTINGS = {"Shell.panel": enum("Panel.settings"), "Preferences.version": "0.4.9",
            "Preferences.client-id": "0123456789abcdef0123456789abcdef",
            "Setup.soloist-found": True, "Setup.soloist-path": "C:\\Tools\\Soloist\\soloist.exe"}
for section in ["visualizer", "background", "playback", "downloads", "appearance", "account", "about"]:
    extra = dict(SETTINGS, **{"Preferences.section": enum(f"SettingsSection.{section}")})
    if section == "about":
        extra["Shell.update-version"] = "0.5.0"
    frame(f"settings-{section}", extra)

SETUP = {"Shell.backdrop": {"@image": BACK + "state-4-winddown-navy.png"}, "Setup.device-name": "Tint"}


def setup(name, extra):
    data = dict(SETUP)
    data.update(extra)
    with open(f"setup-{name}.json", "w") as out:
        json.dump(data, out, indent=1, ensure_ascii=False)
        out.write("\n")


setup("first-run", {"Setup.stage": enum("SetupStage.setup")})
setup("found", {"Setup.stage": enum("SetupStage.setup"), "Setup.soloist-found": True,
                "Setup.soloist-path": "C:\\Tools\\Soloist\\soloist.exe"})
setup("failed", {"Setup.stage": enum("SetupStage.setup"), "Setup.soloist-found": True,
                 "Setup.soloist-path": "C:\\Tools\\Soloist\\soloist.exe", "Setup.can-retry": True,
                 "Setup.notice": "Spotify didn't accept this key. Check it on the developer dashboard and try again."})
setup("expired", {"Setup.stage": enum("SetupStage.setup"), "Setup.soloist-found": True, "Setup.soloist-expired": True,
                  "Setup.soloist-path": "C:\\Tools\\Soloist\\soloist.exe"})
setup("connecting", {"Setup.stage": enum("SetupStage.connecting"), "Setup.soloist-found": True,
                     "Setup.soloist-path": "C:\\Tools\\Soloist\\soloist.exe"})
setup("resuming", {"Setup.stage": enum("SetupStage.connecting"), "Setup.resuming": True})
setup("pairing", {"Setup.stage": enum("SetupStage.pairing"), "Setup.soloist-found": True})
setup("library", {"Setup.stage": enum("SetupStage.library"), "Setup.library-connected": False})
setup("library-typed", {"Setup.stage": enum("SetupStage.library"), "Setup.library-connected": False,
                        "Setup.client-id": "0123456789abcdef", "Setup.copied": True})
setup("library-busy", {"Setup.stage": enum("SetupStage.library"), "Setup.library-connected": False,
                       "Setup.client-id": "0123456789abcdef0123456789abcdef", "Setup.library-busy": True})
setup("library-failed", {"Setup.stage": enum("SetupStage.library"), "Setup.library-connected": False,
                         "Setup.client-id": "0123456789abcdef0123456789abcdef",
                         "Setup.library-notice": "Spotify rejected this login. Verify the Client ID and registered redirect URI, then connect again."})
