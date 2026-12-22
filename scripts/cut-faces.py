#!/usr/bin/env python3
"""Cuts the faces Tint on Rune brings with it (rune/assets/*.ttf) from the open fonts they are made of.

Rune has Inter in three weights drawn for small text and nothing heavier than SemiBold, which looks
loose and thin at the size of a title or of a sung line. These are drawn for that size: one weight of
each, with the letters of the languages that are written in Latin and Cyrillic, 60 to 170 KB a face.
Any other script comes from the system's own fonts, as everywhere.

What makes them interchangeable is settled here, not in the app: each is scaled until its letters look
as large as the others', set as tight as suits it (a word space gets less of that, or words would run
together), and stands in its line so that capitals have as much room above as below. A line of lyrics
keeps its height and its place whatever it is set in.

Needs `pip install fonttools`. The sources are fetched into the folder given and checked.

Usage: scripts/cut-faces.py FOLDER
"""
import hashlib
import os
import sys
import urllib.request

from fontTools import subset
from fontTools.ttLib import TTFont
from fontTools.varLib import instancer

COMMIT = "ba5b6e57f9ba58c967fbe54dafb5eaa12fcc77c9"
SOURCE = f"https://raw.githubusercontent.com/google/fonts/{COMMIT}/ofl/"

# The file, the family the app asks for, the source and its SHA-256, the cut, how much larger than
# drawn, how much closer the letters stand (thousandths of the type size), and how wide a word space is.
FACES = [
    ("modern", "Tint Modern", "manrope/Manrope%5Bwght%5D.ttf",
     "3ae11c49db0455a3cc33e37d380f20fdb8c7f8b41dc07625c177e3d87a9d6ae6", {"wght": 800}, 1.0, 26, 228),
    ("display", "Tint Display", "inter/Inter%5Bopsz,wght%5D.ttf",
     "29160a80ff49ddcab2c97711247e08b1fab27a484a329ce8b813d820dc559031", {"opsz": 32, "wght": 700}, 1.0, 17, 236),
    ("rounded", "Tint Rounded", "nunito/Nunito%5Bwght%5D.ttf",
     "bb55a5ca5c2042335b3991af27c4d0705d0ef41cac6164ac737fd8f2a1e85207", {"wght": 800}, 1.04, 14, 236),
    ("serif", "Tint Serif", "playfairdisplay/PlayfairDisplay%5Bwght%5D.ttf",
     "c40f2293766a503bc70cce9e512ef844a4ccb7cbcde792fe2ea31d191917d8d6", {"wght": 700}, 1.03, 8, 232),
    ("wide", "Tint Wide", "unbounded/Unbounded%5Bwght%5D.ttf",
     "323b511be380c8d474ef030686b71aedde501f8d9cd46da558b7c40454372c3f", {"wght": 600}, 0.83, 22, 232),
]

LETTERS = [
    (0x20, 0x7E), (0xA0, 0x17F), (0x18F, 0x192), (0x1A0, 0x1B0), (0x1C4, 0x1CC), (0x1E6, 0x1F5), (0x1FA, 0x21B),
    (0x237, 0x237), (0x259, 0x259), (0x2BB, 0x2BC), (0x2C6, 0x2DD), (0x300, 0x30C), (0x323, 0x328),
    (0x400, 0x45F), (0x462, 0x463), (0x46A, 0x46B), (0x472, 0x475), (0x490, 0x4F9), (0x1E00, 0x1EFF),
    (0x2010, 0x2026), (0x2030, 0x203A), (0x20A0, 0x20BF), (0x2116, 0x2122), (0x2212, 0x2212),
]

# What each must have, whatever its makers left out: a letter that is missing would be drawn from
# another font in the middle of a word.
NEEDED = (
    "АаБбВвГгҐґДдЕеЄєЖжЗзИиІіЇїЙйКкЛлМмНнОоПпРрСсТтУуФфХхЦцЧчШшЩщЬьЮюЯяЫыЭэЪъЁёЎўЈјЉљЊњЋћЂђЏџ"
    "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789"
    "ÄäÖöÜüßÅåÆæØøÉéÈèÊêËëÀàÂâÎîÏïÔôÛûÙùÇçÑñÁáÍíÓóÚúŁłĄąĆćĘęŃńŚśŹźŻżČčŠšŽžŘřĚěŮůŐőŰűĞğİıŞş"
    "’‘“”„«»—–…!?¿¡&()*.,:;'\"-/"
)

# A line as tall as Inter's, in thousandths of the type size.
LINE = 1210


def source(folder, path, digest):
    name = os.path.join(folder, path.split("/")[0] + ".ttf")
    if not os.path.exists(name):
        urllib.request.urlretrieve(SOURCE + path, name)
    with open(name, "rb") as file:
        found = hashlib.sha256(file.read()).hexdigest()
    if found != digest:
        sys.exit(f"{name} is not the file this was made for ({found})")
    return name


def tighten(font, by, space):
    """Takes `by` font units from the room of each letter, half from either side, and sets the word space."""
    marks = set()
    if "GDEF" in font and font["GDEF"].table.GlyphClassDef:
        marks = {name for name, kind in font["GDEF"].table.GlyphClassDef.classDefs.items() if kind == 3}
    widths, outlines = font["hmtx"].metrics, font["glyf"]
    for name, (width, side) in list(widths.items()):
        if width == 0 or name in marks:
            continue
        # A whole number of units to the left, so that the letter moves by exactly as much as its side.
        left = by // 2
        outlines[name].expand(outlines)
        shifted = outlines[name]
        if shifted.isComposite():
            # Its parts are moved with it: each stands where it did in the letter it came from.
            for part in shifted.components:
                if hasattr(part, "x"):
                    base = part.glyphName
                    moved = 0 if base in marks or widths[base][0] == 0 else left
                    part.x += moved - left
        elif shifted.numberOfContours > 0:
            shifted.coordinates.translate((-left, 0))
        widths[name] = (width - by, side - left)
    for name in outlines.keys():
        if hasattr(outlines[name], "recalcBounds"):
            outlines[name].recalcBounds(outlines)
    for code in (0x20, 0xA0):
        name = font.getBestCmap().get(code)
        if name:
            widths[name] = (space, 0)


def cut(path, family, axes, scale, track, space, out):
    font = TTFont(path)
    lacking = "".join(letter for letter in NEEDED if ord(letter) not in font.getBestCmap())
    if lacking:
        sys.exit(f"{family} would have no {lacking}")
    place = {axis.axisTag: axes.get(axis.axisTag, axis.defaultValue) for axis in font["fvar"].axes}
    font = instancer.instantiateVariableFont(font, place)

    options = subset.Options()
    options.layout_features = ["kern", "mark", "mkmk", "ccmp", "locl", "liga", "calt"]
    options.hinting = False
    options.notdef_outline = True
    options.name_IDs = [0, 13, 14]
    options.drop_tables += ["DSIG", "STAT", "MVAR", "HVAR", "avar", "gasp", "meta"]
    cutter = subset.Subsetter(options)
    cutter.populate(unicodes=[code for first, last in LETTERS for code in range(first, last + 1)])
    cutter.subset(font)

    # Scaled by what an em is taken to be: no outline is touched.
    em = round(font["head"].unitsPerEm / scale)
    font["head"].unitsPerEm = em
    units = lambda thousandths: round(thousandths * em / 1000)
    tighten(font, units(track), units(space))

    capitals = font["OS/2"].sCapHeight
    above = round((units(LINE) + capitals) / 2)
    below = units(LINE) - above
    lines, os2 = font["hhea"], font["OS/2"]
    lines.ascent, lines.descent, lines.lineGap = above, -below, 0
    os2.sTypoAscender, os2.sTypoDescender, os2.sTypoLineGap = above, -below, 0
    os2.usWinAscent, os2.usWinDescent = above, below

    # Under a name of its own: some of these fonts keep theirs for the original.
    post = family.replace(" ", "")
    for number, words in ((1, family), (2, "Bold"), (3, post), (4, family), (6, post)):
        font["name"].setName(words, number, 3, 1, 0x409)
    os2.usWeightClass = 700
    os2.fsSelection = os2.fsSelection & ~0x41 | 0x20
    font["head"].macStyle = 1
    font.save(out)
    print(f"{family:13} {os.path.getsize(out) // 1024:4} KB, {font['maxp'].numGlyphs} glyphs, capitals {capitals / em:.3f}, line {above / em:.3f} + {below / em:.3f}")


def main():
    folder = sys.argv[1]
    os.makedirs(folder, exist_ok=True)
    assets = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "rune", "assets")
    for file, family, path, digest, axes, scale, track, space in FACES:
        cut(source(folder, path, digest), family, axes, scale, track, space, os.path.join(assets, f"{file}.ttf"))


if __name__ == "__main__":
    main()
