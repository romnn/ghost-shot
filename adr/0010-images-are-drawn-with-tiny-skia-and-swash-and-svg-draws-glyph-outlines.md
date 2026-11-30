# 10. Images are drawn with tiny-skia and swash, and SVG draws glyph outlines

**Status:** accepted · **Date:** 2026-11-30

## Context

A screenshot must be the same bytes on every run and machine of a target, with no system fonts or
libraries involved.
Drawing a terminal needs anti-aliased paths for the window, image compositing with scaling and a
clip, PNG encoding, and glyphs: shaped grapheme clusters, color emoji, and outlines for SVG.
freeze drew through resvg, with fonts resolved inside the SVG renderer, which is how it ended up
drawing italic in the regular face.

## Decision

tiny-skia draws the image: pure Rust, the rasterizer resvg uses, and no system libraries.
swash reads only the font files ghostshot passes it, shapes clusters, rasterizes outlines without
hinting, renders COLR and bitmap color glyphs, and gives outlines for SVG.
Glyph coverage is blended in 8-bit premultiplied integer arithmetic, not floats.

SVG draws the same layout: rects for backgrounds, each glyph once as a path in `<defs>`, line art
and kitty images defined once, glyphs that come from a font's bitmaps embedded as PNG, and the
shadow as `feGaussianBlur`.
One walk over the grid gives both formats the same shapes in the same order.

Rejected: cosmic-text (a layout engine with system font discovery through fontdb, the wrong default
for determinism, and a terminal grid needs no layout), ab_glyph and fontdue (no color glyphs, no
shaping), resvg via SVG (fonts resolved in the middle, as in freeze), and skia-safe (a C++ build).

## Consequences

Output depends only on the grid, the options and the pinned fonts.
tiny-skia's float paths (path anti-aliasing, image scaling) may differ by a level between
architectures, so byte-identical output is promised per target.
SVG text is outlines, so it looks the same in every viewer without fonts but cannot be selected,
and it carries the outlines of the glyphs it shows, which the built-in fonts' licenses allow.
A viewer resamples a scaled kitty image with its own filter, so its edges can differ slightly from
the PNG's.

## References

- `crates/ghostshot/src/render/`, `crates/ghostshot/src/font.rs`
- [ARCHITECTURE.md](../ARCHITECTURE.md), "Determinism"
- [ADR 6](0006-built-in-coding-fonts-are-chosen-with-font-and-geist-mono-is-the-default.md)
