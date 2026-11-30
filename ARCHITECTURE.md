# Architecture

How ghostshot turns terminal output into an image, and the rules that keep that image the same on
every run. The decisions behind it are recorded in [adr/](adr).

## The pipeline

```text
input ─┬─ ANSI file / stdin ───────────┐
       └─ command in a PTY ─ scenario ─┤ bytes
                 ▲ replies, keys       ▼
        libghostty-vt terminal (cols × rows, cell pixels, theme colors)
                                       │ render state: cells, styles, resolved colors,
                                       │ image placements and kitty image pixels
                                       ▼
                                     Grid  (plain data, one per theme variant)
                                       ▼
                               render ─┬─ PNG (tiny-skia, swash)
                                       └─ SVG (the same shapes as vectors)
```

`Grid` is the seam: everything before it is terminal emulation, everything after it is drawing,
and the renderer is tested with grids alone. A grid is read once per theme variant: libghostty-vt
resolves indexed colors when it is read, so ghostshot sets each variant's palette on the terminal
and reads again. A running command runs once and sees the first variant's colors.

## Modules

All in the `ghostshot` crate:

- `cli`: the command line, with freeze's flag names.
- `config`: freeze's JSON configs, the `base` and `full` presets, and per-variant options.
- `options`: an image's options, resolved from the defaults, the config, its variant and the flags,
  each overriding the one before ([ADR 8](adr/0008-a-config-is-read-only-when-asked-for-and-flags-override-it-option-by-option.md)).
- `theme`: Ghostty theme files and the built-in collection
  ([ADR 7](adr/0007-themes-are-ghosttys-pinned-collection-and-the-first-variant-keeps-the-output-name.md)).
- `terminal`: the only module that touches libghostty-vt. It creates the terminal, answers its
  queries, encodes keys and reads it into a `Grid`.
- `size`: guesses the size line-oriented output needs when `--size` is not given.
- `pty`, `session` and `scenario`: run a command in a pseudo-terminal and drive it through a
  scenario's steps to the screens it captures
  ([ADR 9](adr/0009-a-running-command-is-captured-from-the-live-terminal.md)).
- `grid`: the plain-data screen.
- `font`: the built-in and given font files, cell metrics, shaping and glyph rasterization.
- `sprite`: box drawing, blocks, braille and powerline separators drawn to fill their cells.
- `render`: lays out freeze's window and draws the screen, its images, the window and its shadow.
  One walk over the grid draws both formats through a `Surface`: tiny-skia's pixels for PNG, and
  `svg` for SVG.

## Determinism

The same input, options and ghostshot version give the same bytes:

- **No system fonts.** Text is drawn only with the built-in fonts or files given on the command
  line. A character no font has fails the run unless `--allow-missing-glyphs` draws it blank.
- **Rasterization is a pure function of the grid and the options.** Glyphs are rasterized without
  hinting, coverage is blended in 8-bit integers, images are drawn in a fixed order (layer, z, then
  image), the glyph cache never changes output, and the shadow is a box-blur approximation of the
  Gaussian in integers, cut off so pixels beyond its reach are exactly transparent.
- **Encoding has no varying parts.** PNG is written with fixed settings and no time chunk; SVG
  numbers its definitions in the order they are first used.
- **Per target.** Byte-identical output is promised per target and version. The golden tests run on
  x86_64 Linux; tiny-skia's float paths (path anti-aliasing, image scaling) may differ by a level on
  another architecture.
- **A running command.** ghostshot fixes what it controls: the size in cells and pixels, `TERM`
  (`xterm-256color` unless `--env` sets it), `COLORTERM=truecolor`, the answers to the program's
  queries, and settling on what the screen shows rather than on time alone. The program's own clock,
  time zone and data are the caller's to pin.

## Out of scope

Besides code files, syntax highlighting and freeze's interactive TUI
([ADR 3](adr/0003-ghostshot-renders-terminals-only.md)) and a library API
([ADR 2](adr/0002-libghostty-vt-comes-from-a-pinned-git-revision-and-ghostshot-ships-only-as-a-cli.md)):
ligatures, system font discovery, WebP, animated output such as a GIF of a session, and a GPU
renderer.
