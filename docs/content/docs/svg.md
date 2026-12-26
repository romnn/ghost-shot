---
title: SVG output
description: How an SVG from ghost-shot differs from the PNG, how browsers and other viewers show it, its size, and what the fonts' licenses allow.
weight: 7
---

# SVG output

An output whose name ends in `.svg` writes the image as SVG instead of PNG. It holds the same
layout, at the same size, mostly as vector shapes:

```bash
ghost-shot status.ansi -o status.svg
```

`status.ansi` is the report [Getting started]({{< ref "getting-started.md#2-render-lines-of-text" >}})
writes.

The extension decides the format in any case, so `.SVG` works too. Everything else, from themes to
scenario shots, works as it does for PNG: `shot overview` with `-o docs/out.svg` writes
`docs/overview.svg`.

The README's [SVG](https://github.com/romnn/ghost-shot#svg) section shows the short version.

## How it differs from the PNG

- **Size:** the SVG's `width` and `height` are the PNG's size in pixels, so it shows at the same
  size. `--scale`, 2 by default, sets both.
  These parts are vectors, and stay sharp at any zoom:

- **Text** from an outline font: each character is drawn as its glyph's outline, defined once and
  reused wherever the character appears. The SVG needs no fonts installed to look right, but its
  text cannot be selected, copied or searched.
- **Line art:** box drawing, blocks, braille and powerline separators are shapes, which join across
  cells at any size.
- **The window:** its background, border, corners, controls and cell backgrounds.
- **The shadow:** an SVG blur filter, which the viewer draws.

These parts stay pixels, embedded as PNG inside the SVG, and blur when zoomed past their size:

- **kitty graphics images**, at the size the program sent them;
- **color emoji**, drawn as the PNG draws them;
- **glyphs a font has only as bitmaps.**

## How viewers show it

An SVG is drawn by its viewer, a browser for a web page or a README, so the pixels on screen are the
viewer's own:

- **Edges** of glyphs and lines are anti-aliased by the viewer and can differ slightly from the
  PNG's and between browsers. Cell backgrounds and blocks are not, so that no seam shows between them;
  the thinnest blocks, such as `▏`, can vanish below half size.
- **The shadow's blur** is the viewer's, so its softness can differ slightly from the PNG's.
- **Scaled images** are resampled with the viewer's filter, so the edges of a kitty image drawn
  larger or smaller than its pixels can differ from the PNG's.

The screen's shapes are the same in every viewer. When an image must be the same pixels everywhere,
use PNG.

An SVG shown through `<img>`, as on GitHub, draws the same as one opened directly: it uses no
fonts, scripts or external files.

## File size

Text-heavy screens are usually smaller as SVG, since each glyph is stored once. The report above is 14 KB
as SVG and 24 KB as PNG. A screen full of images or emoji is larger, since those are
embedded as PNG data.

## Font licenses

An SVG carries the outlines of the glyphs it shows, so it contains part of each font it draws with.
Whether that is allowed depends on the font's license:

- **The built-in fonts,** under the SIL Open Font License 1.1 and DejaVu's license, allow it.
- **A font of your own,** given with `--font` or `--font.fallback`, must allow embedding its
  outlines in a document. Check its license before you publish an SVG drawn with it.

A PNG holds only pixels, so this question does not arise for it.
