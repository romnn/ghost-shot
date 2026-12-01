---
title: Fonts and missing characters
description: The built-in font families, the order in which ghost-shot looks for a character's glyph, adding fonts for CJK or emoji, missing glyphs, and drawing with your own family.
weight: 6
---

# Fonts and missing characters

`ghost-shot` draws text only with the fonts built into it and the font files you give it, never
with the fonts installed on the machine. The same command therefore draws the same image
everywhere, and a character none of those fonts has stops the run instead of drawing something
else.

The README's [Fonts](https://github.com/romnn/ghost-shot#fonts) section lists the four built-in
families.

## Picking a built-in family

`--font` takes a family's name:

{{< command `ghost-shot styles.ansi --font ibm-plex-mono -o styles.png` >}}

The names are `geist-mono`, the default, `jetbrains-mono`, `ibm-plex-mono` and `source-code-pro`.
Case does not matter and a space stands for a dash, so `--font "JetBrains Mono"` works too, as does
freeze's `--font.family`.

Each family has a regular, bold, italic and bold italic face, so bold and italic text is drawn in
its own face. JetBrains Mono is the variant without ligatures: `ghost-shot` draws every cell on its
own, so no font draws ligatures.

## Where a character's glyph comes from

For each character, `ghost-shot` takes the first font in this order that has a glyph for it:

1. the family's face for the text's style: regular, bold, italic or bold italic;
2. the family's regular face;
3. each `--font.fallback` file, in the order given;
4. JetBrains Mono NL's regular face, which has powerline and other terminal symbols;
5. DejaVu Sans Mono.

A character with combining marks, such as an accented letter written as two code points, is drawn
from one font that has all of its parts.

A glyph narrower or wider than its cells, such as one from a fallback font, is centered in them. A
wide character, such as a CJK one, takes two cells.

### Line art draws without a font

Box drawing (`U+2500` to `U+257F`), blocks (`U+2580` to `U+259F`), braille (`U+2800` to `U+28FF`) and
the powerline triangles (`U+E0B0` to `U+E0B3`) are drawn by `ghost-shot` to fill their cells, as
Ghostty draws them. Lines therefore join across cells at any line height, in every family.

## When a character has no glyph

A character that no font in the list has fails the run, and the error lists every such character:

```text
ghost-shot: no font has a glyph for ["こ", "ち", "に", "は", "ん"]; add a font that has with --font.fallback, or draw blanks with --allow-missing-glyphs
```

The built-in fonts cover Latin, Greek and Cyrillic text and the usual terminal symbols, but not
CJK scripts or emoji. There are two fixes.

### Add a font that has the characters

`--font.fallback` adds a font file, and can be repeated. Fonts for CJK and color emoji are the usual
ones:

```bash
ghost-shot screen.ansi -o screen.png \
    --font.fallback /usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc \
    --font.fallback /usr/share/fonts/truetype/noto/NotoColorEmoji.ttf
```

The paths above are where Debian and Ubuntu install the Noto fonts. A font collection, such as a
`.ttc` file, is read for its first font.

A fallback is a file on the command line only, not a config key. For a screenshot that must look the
same on every machine, keep the font file in the repository and pass its relative path.

### Draw missing characters as blanks

`--allow-missing-glyphs` draws each missing character as empty cells and finishes the run. Use it
when the characters do not matter to the screenshot.

## Using your own family

`--font` also takes font files, up to four faces of one family:

```bash
ghost-shot styles.ansi --font Iosevka-Regular.ttf --font Iosevka-Bold.ttf \
    --font Iosevka-Italic.ttf --font Iosevka-BoldItalic.ttf -o styles.png
```

Each file goes to the face its own weight and style say it is, in any order. A weight of 600 or more
is bold, and any style other than upright is italic.

A face you leave out is drawn with the nearest one given:

- **bold italic** with italic, then bold, then regular;
- **bold** or **italic** with regular;
- **regular** with the first file given, when no file is regular.

A file named like a built-in family is given as `./geist-mono`. freeze's `--font.file` takes files
too, and wins over `--font.family`; `--font` cannot be combined with either.

### The cell size

The family's regular face sets the cell size:

- **Width:** the advance of its `M`, or of its space when it has no `M`.
- **Height:** the font size times the line height, 14 points times 1.2 by default.

`--font.size` and `--line-height` change them, and the `font.size` and `line_height` config keys do
the same. A taller line height adds space between rows while line art still joins.

## Font licenses

The built-in fonts are under the SIL Open Font License 1.1, and DejaVu under its own free license.
The license files are in
[`crates/ghost-shot/fonts/`](https://github.com/romnn/ghost-shot/tree/main/crates/ghost-shot/fonts).

A PNG holds only pixels. An [SVG]({{< ref "svg.md#font-licenses" >}}) holds the outlines of the
glyphs it shows, which a font's license must allow.
