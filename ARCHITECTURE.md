# Architecture

How ghost-shot turns terminal output into an image, and the rules that keep that image the same on
every run. The decisions behind it are recorded in [adr/](adr).

## The pipeline

There are three ways in, and all of them end in a `Grid` per theme variant:

```text
ANSI file / stdin ───────────────────────────────┐
command without --size ─ runs to its end ─ output ┴─ replayed in a fresh terminal per variant ─┐
command with --size ─ scenario steps ─ live terminal ─ read at each shot, once per variant ────┤
                                                                                               ▼
                                                    Grid (plain data: cells, colors, images)
                                                                                               ▼
                                                    render ─┬─ PNG (tiny-skia, swash)
                                                            └─ SVG
```

- **Recorded output** is written into a libghostty-vt terminal in one call, at `--size` or at the
  size `size` guesses for lines of text, and read once. Each theme variant replays it in a terminal
  of its own colors.
- **A command without `--size`** runs to its end in a terminal wide enough for any guess; its
  output is then replayed as a file's is.
- **A command with `--size`** runs once in a live terminal that answers its queries. At each shot,
  the screen is read once per variant with that variant's palette set on the terminal, and the
  first variant's colors are restored, so the program sees the first variant's colors throughout.

`Grid` is the renderer's input: everything before it is terminal emulation, everything after it is
drawing, and it holds no libghostty-vt types.

## Modules

`main.rs` only calls `run` in `lib.rs`, the crate root, which resolves each image's options and
fonts, chooses one of the three ways in, and writes the images. The library is not published: the
command line is the only interface
([ADR 2](adr/0002-libghostty-vt-comes-from-a-pinned-git-revision-and-ghost-shot-ships-only-as-a-cli.md)).
Its modules:

- `cli`: the command line, with freeze's flag names.
- `config`: freeze's JSON configs, the `base` and `full` presets, and per-variant options.
- `options`: an image's options, resolved from the defaults, the config, its variant and the flags,
  each overriding the one before
  ([ADR 8](adr/0008-a-config-is-read-only-when-asked-for-and-flags-override-it-option-by-option.md)).
- `theme`: Ghostty theme files, the built-in collection, and ghost-shot's own `default`
  ([ADR 11](adr/0011-themes-are-ghosttys-pinned-collection-and-ghost-shots-own-default.md)).
- `terminal`: the only module that touches libghostty-vt. It creates terminals, answers queries,
  encodes keys and reads a terminal into a `Grid`.
- `size`: guesses the size line-oriented output needs when `--size` is not given.
- `pty`, `session` and `scenario`: run a command in a pseudo-terminal and drive it through a
  scenario's steps to the screens it captures
  ([ADR 9](adr/0009-a-running-command-is-captured-from-the-live-terminal.md)).
- `grid`: the plain-data screen.
- `font`: the built-in and given font files, cell metrics, shaping and glyph rasterization.
- `sprite`: box drawing, blocks, braille and powerline separators drawn to fill their cells.
- `render`: lays out freeze's window once for both formats. The PNG and the SVG draw the window,
  shadow and background each on their own, and the screen through one shared walk over the grid
  ([ADR 10](adr/0010-images-are-drawn-with-tiny-skia-and-swash-and-svg-draws-glyph-outlines.md)).
- `fuzz`: entry points for the fuzz targets in `fuzz/`, compiled only for fuzzing and tests.

Releases are cross-built from Linux by goreleaser with cargo-zigbuild (`.goreleaser.yaml`,
`task release`): static musl binaries for Linux, and binaries for macOS and Windows, each archive
carrying the licenses of everything linked into it, and a Homebrew cask.

## Determinism

The same ghost-shot binary, given the same input, options, and font, theme and config files, writes
the same image bytes:

- **No system fonts.** Text is drawn only with the built-in fonts or files given on the command
  line. A character no font has fails the run unless `--allow-missing-glyphs` draws it blank.
- **Drawing is a pure function of the grid and the options.** Glyphs are rasterized without
  hinting, coverage is blended in 8-bit integers, images are drawn in a fixed order (layer, z, then
  image), the glyph cache never changes output, and the shadow is a box-blur approximation of the
  Gaussian in integers, cut off so pixels beyond its reach are exactly transparent.
- **Encoding has no varying parts.** PNG is written with fixed settings and no time chunk; SVG
  numbers its definitions in the order they are first used.
- **Per target.** The golden tests compare bytes on x86_64 Linux; on the other platforms the tests
  check that repeated runs write the same bytes. tiny-skia's float paths (path anti-aliasing,
  image scaling) may differ by a level between architectures.
- **An SVG is drawn by its viewer.** It needs no installed fonts, but each viewer rasterizes its
  paths, images and blur in its own way.
- **A running command** sees a fixed size in cells and pixels, `TERM=xterm-256color` and
  `COLORTERM=truecolor` unless `--env` sets them, and ghost-shot's answers to its queries. It
  inherits the rest of ghost-shot's environment, and its own clock, time zone and data are the
  caller's to pin. A shot waits, outside a synchronized update, until the screen shows something
  and has held still for 500 ms, or until the command has ended and exited successfully; a command
  that ends inside a synchronized update fails
  ([ADR 9](adr/0009-a-running-command-is-captured-from-the-live-terminal.md)); an update the program
  makes after that comes after the shot.

## Out of scope

Besides what ADR 3 and ADR 2 rule out (code files, syntax highlighting, freeze's interactive TUI,
WebP, and a library API): animated output, such as a GIF of a session, and a GPU renderer.
