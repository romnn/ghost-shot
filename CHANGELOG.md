# Changelog

## Unreleased

- PNG images are compressed better, with the same pixels: the golden screenshots in the tests
  are two to five times smaller.

## v0.1.2

- The default margin fits the window's drop shadow. An explicit margin keeps its size and
  warns when it can clip the shadow.

## v0.1.1

- A built-in theme of ghost-shot's own, `default`, with a dark variant, GitHub Dark High Contrast,
  and a light one, Ayu Light with a deeper red and yellow, picked as `--theme dark=default --theme
  light=default`. It is the new default, so an image without a theme changes from Ghostty's
  default colors, white on `#282c34`, to GitHub Dark High Contrast. A theme file named `default`
  is now given as `./default`.

## v0.1.0

- Prebuilt binaries for Linux, macOS and Windows on each release, and a Homebrew cask.
- SVG output for an `-o` ending in `.svg`: the PNG's image as vectors, with each glyph's outline
  defined once, kitty images and color glyphs embedded as PNG, and the shadow as an SVG blur.
- Run a command in a terminal with `-x`/`--execute` and capture it, answering its queries as
  Ghostty does, optionally driven by a `--scenario` of waits, typed text, keys and shots, with
  `--env`, `--cwd` and `--timeout`.
- Config files in freeze's JSON with `-c`, the presets `base` and `full`, `user` for
  `~/.config/ghost-shot/user.json`, and `variants` that override options per theme variant.
  `--window=false` turns off a config's window.
- Terminal themes with `--theme`: Ghostty's collection, built in under its names, or a Ghostty
  theme file; repeated as `dark=… --theme light=…`, one run writes `shot.png` and `shot-light.png`.
- Build in Geist Mono, the new default, JetBrains Mono NL, IBM Plex Mono and Source Code Pro, chosen
  with `--font`, which also takes font files; freeze's `--font.family` and `--font.file` still work.
  JetBrains Mono is a fallback for terminal symbols, such as powerline's, that a family lacks.
- Render an ANSI file or standard input to PNG with freeze's window flags: padding, margin, window
  controls, border, corner radius, a shadow with color and alpha, and fixed width and height.
- DejaVu Sans Mono as a built-in fallback and `--font.fallback` fonts, with combining marks shaped
  onto their base.
- Box drawing, blocks, braille and powerline separators drawn to fill their cells.
- Faint, invisible, every underline style and color, overline, and kitty images in all three layers.
