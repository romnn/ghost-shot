# Changelog

## Unreleased

- An error from a running command ends with the text on its screen, so the message of a command
  that failed, or the screen a `wait` looked at, is there to read.
- `gh`, `bat` and scripts that use `tput sgr0` are captured without `--size`: questions to the
  terminal and selecting the ASCII characters no longer count as more than lines of text.
- A program that draws the same frame again in synchronized updates settles, where the capture
  could run into the timeout.
- `key ctrl+C`, `key ctrl+[` and other keys with Ctrl reach the program, and `key alt+H` arrives with
  its Shift. On macOS, `alt+` keys are sent as Alt.
- An SVG shown at another size, such as half of its own on a page, has no dark lines between cells:
  backgrounds, blocks, and boxes and underlines of one color join as in the PNG.
- Accents, underlines and italic letters on the first and last row and in the last column reach into the
  padding instead of being cut off.
- Text that `--width` or `--height` crops away needs no font any more and is not in the SVG.
- The rounded and slanted powerline separators, U+E0B4 to U+E0BF, are drawn to fill their cells without
  a font.
- An emoji made of several characters, such as a flag, a family, a skin tone or `❤️`, is one emoji of
  two cells, as in Ghostty. A program that asks hears that grapheme clustering, mode 2027, is on.
- A color emoji font given with `--font.fallback` no longer draws text symbols such as `✔` and `⚠`, and
  draws `▶️` and others with the emoji selector although the text font has them.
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
