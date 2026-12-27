"""Makes emoji.ttf, a font of red squares that stand for color emoji in the tests.

    uv run --no-project --with fonttools python crates/ghost-shot/tests/fonts/emoji.py
"""

from pathlib import Path

from fontTools.colorLib.builder import buildCOLR, buildCPAL
from fontTools.feaLib.builder import addOpenTypeFeaturesFromString
from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen

# The check marks, a heart and the parts of a keycap, a flag and a family.
CHARACTERS = {
    0x31: "one",
    0x2705: "check",
    0x2714: "tick",
    0x2764: "heart",
    0x20E3: "keycap",
    0x1F1E9: "d",
    0x1F1EA: "e",
    0x200D: "joiner",
    0x1F468: "man",
    0x1F467: "girl",
}
GLYPHS = [".notdef", *CHARACTERS.values(), "sequence", "layer"]


def square():
    pen = TTGlyphPen(None)
    pen.moveTo((100, 0))
    pen.lineTo((100, 800))
    pen.lineTo((900, 800))
    pen.lineTo((900, 0))
    pen.closePath()
    return pen.glyph()


font = FontBuilder(1000, isTTF=True)
font.setupGlyphOrder(GLYPHS)
font.setupCharacterMap(CHARACTERS)
font.setupGlyf({name: square() for name in GLYPHS})
font.setupHorizontalMetrics({name: (1000, 100) for name in GLYPHS})
font.setupHorizontalHeader(ascent=800, descent=-200)
font.setupNameTable({"familyName": "Test Emoji", "styleName": "Regular"})
font.setupOS2(sTypoAscender=800, usWinAscent=800, usWinDescent=200)
font.setupPost()
font.font["COLR"] = buildCOLR(
    {name: [("layer", 0)] for name in GLYPHS if name not in (".notdef", "layer")}, version=0
)
font.font["CPAL"] = buildCPAL([[(1.0, 0.0, 0.0, 1.0)]])
addOpenTypeFeaturesFromString(
    font.font,
    """
    feature ccmp {
        sub one keycap by sequence;
        sub d e by sequence;
        sub man joiner girl by sequence;
    } ccmp;
    """,
)
font.save(Path(__file__).with_suffix(".ttf"))
