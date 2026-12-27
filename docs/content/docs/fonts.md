---
title: Fonts and missing characters
description: The built-in font families, the order in which ghost-shot looks for a character's glyph, adding fonts for CJK or emoji, missing glyphs, and drawing with your own family.
weight: 6
---

# Fonts and missing characters

`ghost-shot` draws text only with the fonts built into it and the font files you give it, never
with the fonts installed on the machine. The same binary, given the same input, options and font
files, therefore draws the same image on every machine. A character none of those fonts has stops
the run instead of drawing something else.

The README's [Fonts](https://github.com/romnn/ghost-shot#fonts) section lists the four built-in
families and how to pick one with `--font`. This page covers what happens to each character, and
what to do when a font lacks one.

## Where a character's glyph comes from

For each character, `ghost-shot` takes the first font in this order that has a glyph for it:

1. the family's face for the text's style: regular, bold, italic or bold italic;
2. the family's regular face;
3. each `--font.fallback` file, in the order given;
4. JetBrains Mono NL's regular face, which has powerline and other terminal symbols;
5. DejaVu Sans Mono.

An emoji takes the first of them that draws it in color, and any other character the first that
draws it in the text's color. So `✔` stays a check mark in the color the program gave it when a color
emoji font is among the fallbacks, and `✅`, or `❤️` with the selector that asks for the emoji, comes from
that font. Where no font draws a character that way, it takes the first that has it.

A character with combining marks, such as an accented letter written as two code points, is drawn
from one font that has all of its parts, and so is an emoji made of several, such as a flag, a family
or a skin tone. As in Ghostty, such an emoji takes two cells.

A glyph narrower or wider than its cells, such as one from a fallback font, is centered in them. A
wide character, such as a CJK one, takes two cells.

### Line art draws without a font

Box drawing (`U+2500` to `U+257F`), blocks (`U+2580` to `U+259F`), braille (`U+2800` to `U+28FF`) and
the powerline separators (`U+E0B0` to `U+E0BF`) are drawn by `ghost-shot` to fill their cells, as
Ghostty draws them. Lines therefore join across cells at any line height, in every family.

## When a character has no glyph

A character that no font in the list has fails the run, and the error lists every such character:

```text
ghost-shot: no font has a glyph for ["こ", "ち", "に", "は", "ん"]; add a font that has with --font.fallback, or draw blanks with --allow-missing-glyphs
```

The built-in fonts cover Latin, Greek and Cyrillic text and the usual terminal symbols. They lack
CJK scripts and most emoji, though a few symbol emoji, such as `☺`, have a plain glyph in them.
There are two fixes.

### Add a font that has the characters

`--font.fallback` adds a font file, and can be repeated. Fonts for CJK and color emoji are the usual
ones:

```bash
printf 'こんにちは 😀\n' > hello.ansi
ghost-shot hello.ansi -o hello.png \
    --font.fallback /usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc \
    --font.fallback /usr/share/fonts/truetype/noto/NotoColorEmoji.ttf
```

The paths above are where Debian and Ubuntu install the Noto fonts. A font collection, such as a
`.ttc` file, is read for its first font.

A fallback is a file on the command line only, not a config key. For a screenshot that must look the
same on every machine, keep the font file in the repository and pass its relative path.

### Draw missing characters as blanks

`--allow-missing-glyphs` leaves out the glyph of each missing character and finishes the run. Its
cells keep their background color and any underline, strikethrough or overline. Use it when the
characters do not matter to the screenshot.

## Using your own family

`--font` also takes font files, up to four faces of one family:

```bash
ghost-shot status.ansi --font Iosevka-Regular.ttf --font Iosevka-Bold.ttf \
    --font Iosevka-Italic.ttf --font Iosevka-BoldItalic.ttf -o status.png
```

`status.ansi` is the report [Getting started]({{< ref "getting-started.md#2-render-lines-of-text" >}})
writes.

Each file goes to the face its own weight and style say it is, in any order. A weight of 600 or more
is bold, and any style other than upright is italic.

A face you leave out is drawn with the nearest one given:

- **bold italic** with italic, then bold, then regular;
- **bold** or **italic** with regular;
- **regular** with the first file given, when no file is regular.

### How --font tells a family from a file

A single `--font` value that names a built-in family picks that family. Case does not matter and a
space stands for a dash, so `--font "JetBrains Mono"` works. Any other value is read as a file:

```bash
ghost-shot status.ansi --font nosuch
# ghost-shot: failed to read nosuch: No such file or directory (os error 2)
```

A file named like a built-in family is given as `./geist-mono`. freeze's `--font.family` takes only
family names, and lists them when it does not know one. freeze's `--font.file` takes files, and
wins over `--font.family`; `--font` cannot be combined with either.

Every cell is drawn on its own, so no font draws ligatures.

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
