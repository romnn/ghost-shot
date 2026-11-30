# ghostshot design

ghostshot turns terminal output into deterministic images: a better
[freeze](https://github.com/charmbracelet/freeze), built on libghostty-vt, Ghostty's terminal
core. It keeps every freeze feature and flag where that makes sense, and adds what freeze lacks:
real terminal emulation, bold, dim and inverse, a pinned four-face font set, kitty graphics
images, terminal themes with light and dark variants in one run, a PTY runner with small
scenarios, clean transparency, and byte-identical output.

## 1. The problem

Three of the owner's repositories work around freeze (v0.2.2) today.

| Repository                                               | What it does                                                                                                                                                                                                       | What goes wrong                                                                                                                                                                                                                                                                                                                                                                                                                           |
| -------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| code-review, `scripts/screenshots/run.sh` (`render_tui`) | review-tui's QA mode writes each screen as `.ansi`; freeze lays it out as SVG; resvg renders it with fonts downloaded at pinned versions and merged with DejaVu glyphs by `fonts.py`                               | The black drop shadow leaves semi-transparent pixels (alpha ~70) around the rounded corners, a gray halo on light pages, blotchy after pngquant ([#94](https://github.com/romnn/code-review/issues/94)). kitty graphics placements render as `▚` placeholders, so the image and PDF views cannot be shown ([#93](https://github.com/romnn/code-review/issues/93), blocked on this tool). The window color is grepped from the first cell. |
| cooldown, `scripts/screenshots.sh`                       | pipes `cooldown --color always` into a file, renders it twice                                                                                                                                                      | freeze ignores `\e[39m`, so colors bleed (rewritten to `\e[0m` with perl). Its fixed 256-color palette washes out on white (perl rewrites each index into a darker truecolor for the light shot). `--execute` runs in an 80-column PTY and wraps the tables, so output is captured first.                                                                                                                                                 |
| micromux, `crates/screenshot` (1,060 lines)              | runs micromux in a PTY (portable-pty), emulates it with `vt100`, re-serializes every cell as ANSI with its own palette (`theme.rs`: Ghostty's GitHub Dark High Contrast and Catppuccin Latte), renders with freeze | freeze cannot take an emulated screen, only ANSI, and collapses `vt100`'s cursor-forward runs, ignores `\e[39m`/`\e[49m`, and has no palette, hence the re-serializer. The harness answers the device attributes query by hand and settles by polling formatted screens.                                                                                                                                                                  |

Tested with the installed freeze: it keeps italic, underline and strikethrough, but drops bold
entirely (`\e[1;3m` comes out italic only, `\e[1;31m` only red), drops dim (`\e[2m`) and drops
inverse (`\e[7m`). It embeds a single `--font.file`, so it cannot carry bold or italic faces.
It reads standard input whenever that is not a terminal, so every caller passes `</dev/null`.

The common shape: each repo owns a terminal emulator, a palette, a font pipeline or an ANSI
rewriter that belongs in the screenshot tool.

## 2. Requirements

Inputs:

- R1. An ANSI file or standard input (only when the input is `-`), a command run in a PTY at a
  fixed size (`--execute`), or a command driven by a scenario.

Terminal semantics, all from libghostty-vt:

- R3. Every escape sequence a real terminal honors, `\e[39m`/`\e[49m` included; truecolor, 256 and
  16 colors; bold, italic, underline styles, strikethrough, dim, inverse, invisible; wide
  characters and grapheme clusters at Ghostty's widths.
- R4. kitty graphics images, both placed (`a=T`/`a=p`) and virtual with Unicode placeholders
  (`U=1`, which review-tui and ratatui-image use), composited at their cells in their layer and
  z order, RGB, RGBA, gray and PNG payloads, compressed or not.
- R5. Terminal queries answered as Ghostty answers them (device attributes, cursor position,
  kitty keyboard and graphics queries, colors), so apps that ask do not stall.

Themes:

- R6. Indexed colors (0–255), the default foreground and background, and the cursor resolve
  through a theme: a built-in name or a Ghostty theme file (`palette = N=#rrggbb`, `background`,
  `foreground`, `cursor-color`, `cursor-text`, `selection-*`). Truecolor cells pass through
  unchanged. Ghostty's theme collection is built in under Ghostty's names.
- R7. Several variants in one run, such as `--theme dark=<x> --theme light=<y>`: the first writes
  `name.png`, every other `name-<variant>.png`. A variant in the config may override any option
  the config sets (a lighter shadow for the light image, say).

Rendering:

- R8. Pinned font files only, never system fonts: regular, bold, italic and bold-italic faces, and
  fallback files for glyphs the family lacks. Four coding families (Geist Mono by default,
  JetBrains Mono NL, IBM Plex Mono, Source Code Pro) and a symbols fallback are built in, so the
  default output needs no installed font.
- R9. Box drawing, block elements and other line-art code points drawn procedurally, as Ghostty
  does, so lines join across cells at any line height.
- R10. freeze's window: background, padding, margin, macOS-style controls, border width, color and
  radius, drop shadow (blur, offset, color with alpha), width and height, line height.
- R11. Transparency done right: everything outside the window and its shadow is exactly
  `(0,0,0,0)`, compositing is premultiplied with correct rounding, and the shadow's color and
  alpha are options a variant can set, so a light image has no gray halo. The default has no
  shadow.
- R12. PNG and SVG output.

Running programs:

- R13. A PTY of the requested size in cells and pixels (so `TIOCGWINSZ` reports the cell size
  that review-tui sizes images by), a fixed environment (`TERM`, `COLORTERM`, extra `--env`), and
  a scenario of waits, keys and shots. Keys are encoded by libghostty-vt's key encoder for the
  modes the app enabled (cursor keys, kitty keyboard protocol).

Determinism:

- R14. The same input, options and ghostshot binary give byte-identical files. Section 8 says
  how.

## 3. Architecture

One binary crate, `ghostshot`, with modules, plus the existing Rust bindings as dependencies.
There is no library API in v1: the consumers call the CLI, which keeps the Zig toolchain out of
their builds (section 5).

```text
input ─┬─ file / stdin ────────────┐
       ├─ code file ─ highlight ───┤ bytes
       └─ PTY ─ scenario ──────────┤
                 ▲  replies, keys  ▼
            libghostty-vt Terminal (cols × rows, cell px, theme palette)
                                   │ RenderState snapshot: rows, cells, styles,
                                   │ resolved colors, image placements; kitty storage: pixels
                                   ▼
                                 Grid  (plain data, one per theme variant)
                                   ▼
                           render ─┬─ PNG / WebP (tiny-skia + swash)
                                   └─ SVG (rects, glyph outlines as paths, images)
```

Modules:

- `cli`: flags (freeze-compatible names) and JSON config files merged into one `Options`.
- `input`: reads ANSI files and standard input.
- `pty`: spawns the command with portable-pty at the size in cells and pixels, pumps output into
  the terminal and the terminal's replies back to the program.
- `scenario`: parses and runs scenario files (section 7).
- `terminal`: the libghostty-vt wrapper: creates the terminal, installs the PNG decoder and the
  reply callback, applies a theme, and reads a snapshot into a `Grid`. This is the only module
  that touches libghostty-vt.
- `theme`: parses Ghostty theme files and holds the built-in collection.
- `font`: loads font files, picks a face and fallback per character, computes cell metrics,
  rasterizes and caches glyphs (swash).
- `sprite`: procedural box drawing, blocks, braille and powerline glyphs.
- `render`: lays out the window and draws the grid, images, chrome, shadow; `svg` writes the same
  layout as SVG.

`Grid` is the seam: everything before it is terminal emulation, everything after is pixels, and
the renderer is testable with hand-built grids. A grid is read once per theme variant: libghostty
resolves indexed colors at snapshot time, so ghostshot sets the variant's palette and default
colors on the terminal and takes another snapshot. The program runs once; one that asks the
terminal for its colors (OSC 10/11) sees the first variant's.

## 4. libghostty-vt: go

Recommendation: **go**. libghostty-vt has every piece ghostshot needs, behind a C API with a 1.0
release and ABI checks, and maintained Rust bindings already build and link it.

Evidence, from the Ghostty repository at `1d15433` (2026-11-29) and the bindings at `4466c0f`
(2026-11-24):

- **Releases.** Ghostty tags libghostty-vt separately: `vt-1.0.0` (2026-11-06), `vt-1.0.1`,
  `vt-1.0.2` (2026-11-24). `version.h` exposes `GHOSTTY_VT_VERSION_AT_LEAST`, and the build has
  `test-lib-vt-abi` and `update-lib-vt-abi` steps that check the ABI. The tags have no GitHub
  release or prebuilt artifacts; it is built from source.
- **API.** A C API in `include/ghostty/vt/*.h` (14,000 lines across 30 headers): terminal,
  `vt_write`, resize with cell pixel size, the render state (rows, cells, graphemes, styles,
  colors resolved through the palette, cursor), key and mouse encoding, modes, a write-pty
  callback for replies, synchronized-output hold, palette and default colors as options.
- **kitty graphics.** `kitty_graphics.h` exposes the image storage (ID, size, format, decoded and
  inflated pixels, generation) and its placements. Since vt-1.0, the render state's image list
  (`ghostty_render_state_image_iterator_*`) gives every image on screen with its layer, z, viewport
  cell, pixel offset, destination size and source rectangle, **virtual placements with Unicode
  placeholders included**, one entry per row. PNG payloads go to a decoder the host installs;
  the bindings ship one on the `png` crate. File, temp-file and shared-memory media are off by
  default, which suits a sandboxed screenshot tool.
- **Rust bindings.** [libghostty-rs](https://github.com/uzaaft/libghostty-rs) publishes
  `libghostty-vt` (safe) and `libghostty-vt-sys` (raw, `links = "ghostty-vt"`), MIT OR
  Apache-2.0, releases in March, June, July and September 2026, about 100,000 and 220,000
  downloads. The safe crate covers the render state, `ImageIterator`, kitty storage and
  `RustPngDecoder`. The latest release, 0.2.2, pins a Ghostty commit from July without the image
  list; `main` is at `vt-1.0.2` with it but unreleased.
- **Licensing.** Ghostty is MIT; its theme collection (iterm2-color-schemes, fetched by its build)
  is MIT.
- **Spike.** Section 13: built and linked from Rust, all 30 code-review screens read back
  exactly, both kitty placement kinds came back with correct geometry.

Pure-Rust alternatives, on what decides it (kitty graphics):

| Crate                      | kitty graphics                                                                                                          | Otherwise                                  |
| -------------------------- | ----------------------------------------------------------------------------------------------------------------------- | ------------------------------------------ |
| `vt100`                    | none; APC ignored                                                                                                       | what micromux uses today; no query replies |
| `alacritty_terminal`       | none (Alacritty shows no images)                                                                                        | good emulation, no image API               |
| `wezterm-term` / `termwiz` | kitty, iTerm2 and sixel images, but no Unicode placeholders (review-tui's own comment: WezTerm "draws no placeholders") | wezterm-term is not published on crates.io |
| libghostty-vt              | full, placeholders included, with a renderer-ready placement list                                                       | needs Zig to build                         |

Risks and how to contain them:

- **Unreleased bindings.** ghostshot depends on libghostty-rs by git rev until a release carries
  vt-1.0, which blocks `cargo publish` (crates.io refuses git dependencies) but nothing else. If
  the bindings stall, fork the `-sys` crate into this repository as `ghostshot-vt-sys`: its build
  script is 400 lines and the raw bindings are generated.
- **API churn.** libghostty-vt is new; pin the Ghostty tag through the bindings' pin, and keep all
  calls in `terminal`.
- **Zig toolchain.** Section 5.
- **Not thread-safe.** Its types are `!Send`; ghostshot uses one terminal on one thread, with the
  PTY reader thread sending bytes over a channel, as micromux does today.

## 5. Building and linking libghostty-vt

ghostshot depends on `libghostty-vt` with the `png` feature, which depends on
`libghostty-vt-sys`. There is no ghostshot-specific `-sys` crate. The `-sys` build script:

- clones Ghostty at its pinned commit into `OUT_DIR` (or uses `GHOSTTY_SOURCE_DIR`), and runs
  `zig build -Demit-lib-vt=true -Doptimize=ReleaseFast -Dcpu=baseline` (Debug for the dev
  profile); Zig fetches Ghostty's own packages (uucode, simdutf and others) into its global cache,
  or resolves them from `GHOSTTY_ZIG_SYSTEM_DIR` for offline builds;
- links `libghostty-vt.a` **statically** by default. The archive bundles compiler-rt and needs no
  libc++, so the binary depends only on libc (spike: `ldd` lists libc, libm, libgcc_s only).
  `link-dynamic` and `pkg-config` features exist for distribution packagers; ghostshot does not
  use them.

Consequences:

- **Zig is a build requirement.** Zig 0.17.x (Ghostty's `minimum_zig_version` is 0.17.0), pinned
  in `mise.toml` as `zig = "0.17.1"`, so `mise install` sets up a checkout and CI. The owner's
  release builds already need Zig for cargo-zigbuild. The pin moves with the bindings' Ghostty pin.
- **First build needs network** for the Ghostty clone and Zig packages, like code-review's
  grammar fetch. A clean release build took 81 s on this machine (Ghostty clone, Zig
  build, Rust), a no-op rebuild 0.1 s; the clone and Zig cache take about 0.6 GB of
  `target/<profile>/build/` per profile.
- **`cargo install ghostshot`** works where Zig 0.17, git and network are present, and fails with
  the build script's message otherwise. The supported way to install is a prebuilt binary:
  goreleaser with cargo-zigbuild for Linux (gnu and musl) and a macOS runner for Darwin, consumed
  through mise (`"github:romnn/ghostshot" = "<version>"`) in the three repos. They never build
  ghostshot, so they never need Zig.
- **CI** installs tools with mise, caches `~/.cache/zig` and `target/`, and runs the golden tests.

## 6. Rendering stack: tiny-skia + swash

- **tiny-skia** draws the window: anti-aliased paths (rounded window and border), rects, image
  compositing with bilinear scaling and a clip mask, and PNG encoding. It is pure Rust, the
  rasterizer resvg uses (so the current images' look carries over), and takes no system
  libraries.
- **swash** reads font files the caller passes (`FontRef` over bytes, no font discovery),
  rasterizes outlines without hinting, renders COLR and bitmap color glyphs for emoji, shapes
  grapheme clusters, and gives glyph outlines for SVG.
- Rejected: cosmic-text (a layout engine with system font discovery through fontdb, which is the
  wrong default for determinism; a terminal grid needs no layout), ab_glyph or fontdue (no color
  glyphs, no shaping), resvg via SVG (today's indirection, with font resolution in the middle),
  skia-safe (a C++ build).
- Glyph coverage is blended in 8-bit premultiplied integer arithmetic, not floats.
- **SVG** draws the same layout: rects for backgrounds, each glyph once as a `<path>` in `<defs>`
  referenced per cell, images and color glyphs as embedded PNG data URIs, the shadow as
  `feGaussianBlur`. One walk over the grid gives both formats the same shapes in the same order.
  A viewer resamples a scaled image with its own filter, so a scaled kitty image's edges can differ
  slightly from the PNG's. Outlines
  instead of `<text>` keep it self-contained and the same in every viewer, at the cost of
  selectable text.
- **WebP** with `image-webp`'s lossless encoder.

## 7. CLI, config and scenarios

ghostshot renders terminals only: no code files, no syntax highlighting, no interactive TUI. The
freeze flags it does keep, for the window, fonts and input, keep their names and meanings, so
switching a terminal screenshot is replacing the program name:

| freeze                                                                                    | ghostshot                                                                                                                                                                     |
| ----------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[file]`, stdin                                                                           | same, but stdin only for `-` (never block on a pipe)                                                                                                                          |
| `-o --output .svg/.png`                                                                   | same                                                                                                                                                                          |
| `-x --execute "cmd"`                                                                      | same, in a PTY of `--size`; without it, a PTY as wide as any guess for a command that ends and writes lines; split into words, without a shell                               |
| `-c --config base\|full\|user\|<file>`                                                    | same JSON keys and presets; `user` is `~/.config/ghostshot/user.json`, read only when asked for; flags win over the config, one option at a time                                |
| `-b --background`, `-m --margin`, `-p --padding`, `--window`, `-W --width`, `-H --height` | same, in points; background defaults to the theme's, padding to 20 on every side                                                                                              |
| `-r --border.radius`, `--border.width`, `--border.color`                                  | same                                                                                                                                                                          |
| `--shadow.blur`, `--shadow.x`, `--shadow.y`                                               | same, plus `--shadow.color #rrggbbaa`                                                                                                                                         |
| `--font.family`, `--font.file`, `--font.size`, `--line-height`                            | `--font` takes a built-in family's name or up to four font files (bold and italic told apart by the font's own style bits); freeze's two flags keep their meanings; `--font.fallback` adds fonts |

New flags: `--size <cols>x<rows>` (default for files: the widest line and the line count, for
lines of text with colors, styles and links; output that moves the cursor or shows images needs
`--size`),
`--theme [<variant>=]<name\|file>` (repeatable), `--scale` (pixels per point, default 2),
`--scenario <file>`, `--env K=V`, `--cwd`, `--timeout`.

A variant overrides options in the config file:

```json
{
    "theme": { "dark": "GitHub Dark High Contrast", "light": "Catppuccin Latte" },
    "window": true,
    "border": { "radius": 8 },
    "shadow": { "blur": 20, "color": "#00000066" },
    "variants": { "light": { "shadow": { "color": "#0000001f" } } }
}
```

A scenario is a line-based file, one command per line, `#` comments, strings in double quotes
with `\e`, `\r`, `\n`, `\xNN` escapes:

```text
# micromux's healthcheck screenshot
wait "Services"          # until the screen shows the text (default timeout 30 s)
type "-----"             # bytes as typed
key down down down       # named keys, encoded for the app's keyboard mode
key H
settle                   # until the screen holds still 500 ms and no synchronized update is open
send "\e[<0;32;12M"      # raw bytes, for mouse reports
sleep 200ms
shot healthcheck         # writes healthcheck.png next to -o, and its variants
```

Every `shot` settles first. The command, size and environment come from the CLI, so one scenario
file serves one run, and `--execute` with `--size` alone is a scenario of `settle` and `shot`. A
shot captures the live terminal, once per theme variant, so every variant of a running command
draws cells of one size.

## 8. Determinism

- No system fonts; built-in or given files only. Missing glyphs fail the run unless
  `--allow-missing-glyphs`, as code-review's script fails on a fallback today.
- Rasterization is a pure function of the grid and options: swash without hinting, integer
  coverage blending, a fixed-order placement sort (layer, z, then position), a glyph cache that
  never affects output, a box-blur approximation of the Gaussian in integers with a kernel cut off
  so pixels beyond it are exactly zero.
- PNG encoding with fixed settings and no `tIME` or other varying chunks.
- Byte-identical is promised per target and ghostshot version; golden-file tests run on
  x86_64 Linux. Float paths in tiny-skia (path anti-aliasing, image scaling) may differ by a level
  on another architecture.
- In PTY mode ghostshot fixes what it controls: size in cells and pixels, `TERM`
  (`xterm-256color`, or `--env TERM=xterm-ghostty` for apps that need to see Ghostty),
  `COLORTERM=truecolor`, query replies, and settling by screen state rather than time alone. The
  program's own clock, time zone and data stay the caller's to pin (`TZ`, `--now` in cooldown).

## 9. How each repository switches

All three install ghostshot through mise and drop freeze (and resvg, the fonts download and
`fonts.py` in code-review).

- **code-review.** `render_tui` becomes one call:
  `ghostshot "$ansi" --size 150x44 --window --border.radius 8 --padding 20 -o "$png"`, with the
  background taken from the theme or `--background`. review-tui's QA `.ansi` keeps the kitty
  placeholder cells and the transmit escape that ratatui-image puts in the first cell's symbol
  instead of replacing them with `▚` (the `.txt` keeps `▚`), and QA's `CELL` matches ghostshot's
  cell size; then image and PDF scenes render with their images, which unblocks #93. No shadow by
  default closes #94. The merged symbols font goes away with R8 and R9.
- **cooldown.** `cooldown ... --color always > x.ansi`, then
  `ghostshot x.ansi --theme dark=<x> --theme light=<y> -o docs/static/images/outdated.png`.
  The perl rewrites of `\e[39m` and of the 256-color codes go away: libghostty honors `\e[39m`,
  and the light theme's palette darkens the indices (cooldown uses 2, 8–11, 13, 14 and the
  basic green and cyan, all theme colors, plus the gray 240).
- **micromux.** `crates/screenshot` keeps its staging (scratch home, demo proxy, neighbor
  session) and replaces `capture.rs`, `ansi.rs`, `freeze.rs` and `theme.rs` with one
  `ghostshot --execute micromux --size 146x22 --scenario <scenario> --theme dark="GitHub Dark High Contrast" --theme light="Catppuccin Latte"`
  per scenario, its key lists becoming scenario files. The hand-written device attributes reply
  goes away; `vt100` and `portable-pty` leave its dependencies.

## 10. Milestones

1. **Spike** (done): libghostty-vt built and linked, screens and image placements read back, a
   first PNG.
2. **ANSI file to PNG, freeze's look.** Grid, themes resolved by libghostty, four faces plus
   fallback and built-in JetBrains Mono NL, sprites for line art, grapheme shaping, window,
   controls, padding, margin, border, background, transparency, shadow with color,
   kitty images, golden tests. code-review switches; #93 and #94 close.
3. **Themes and variants.** Ghostty theme parser, the built-in collection, variants with
   overrides, JSON config and presets. cooldown switches.
4. **PTY and scenarios.** `--execute`, scenarios, query replies, key encoding, settling.
   micromux switches.
5. **SVG output.** The same layout as SVG (rects, glyph outlines as paths, images).
6. **Release.** goreleaser binaries and a Homebrew formula, installed through mise or Homebrew in
   the three repos. Not on crates.io.

## 11. Decisions

The settled decisions are recorded in [adr/](adr):

- [ADR 1](adr/0001-ghostshot-is-licensed-mit-or-apache-2-0.md): MIT OR Apache-2.0.
- [ADR 2](adr/0002-libghostty-vt-comes-from-a-pinned-git-revision-and-ghostshot-ships-only-as-a-cli.md):
  libghostty-rs at a pinned git revision; a CLI only, not on crates.io.
- [ADR 3](adr/0003-ghostshot-renders-terminals-only.md): terminals only, without code files,
  syntax highlighting or an interactive TUI.
- [ADR 4](adr/0004-jetbrains-mono-nl-is-the-built-in-default-font.md): JetBrains Mono NL
  embedded as the default font; superseded by ADR 6.
- [ADR 5](adr/0005-zig-is-a-build-requirement-and-libghostty-vt-links-statically.md): Zig is a
  build requirement; libghostty-vt links statically.
- [ADR 6](adr/0006-built-in-coding-fonts-are-chosen-with-font-and-geist-mono-is-the-default.md):
  four built-in coding families chosen with `--font`, Geist Mono by default.
- [ADR 7](adr/0007-themes-are-ghosttys-pinned-collection-and-the-first-variant-keeps-the-output-name.md):
  Ghostty's pinned theme collection built in; the first variant keeps the output name.
- [ADR 8](adr/0008-a-config-is-read-only-when-asked-for-and-flags-override-it-option-by-option.md):
  a config is read only with `-c`; defaults, config, variant and flags apply in that order.
- [ADR 9](adr/0009-a-running-command-is-captured-from-the-live-terminal.md): a running command is
  captured from the live terminal; without `--size`, only lines of text from a command that ends.

## 12. Not planned

Code files and syntax highlighting (freeze's `--language`), freeze's interactive TUI, line numbers,
line ranges and wrapping, WebP output, ligatures, a library API for other crates (it would pull
Zig into their builds), system font discovery, animated output (GIF of a session), and a GPU
renderer.

## 13. Spike results

The spike in `crates/ghostshot/src/` (about 800 lines) was milestone 1, with `<fonts>` a directory
holding JetBrains Mono NL's four `.ttf` faces.

`ghostshot screen <file.ansi> 150x44 --fonts <fonts>` rendered a recorded screen and
`ghostshot images --fonts <fonts>` a built-in kitty graphics demo; milestone 2 replaced both with the
command line of section 7.

- **Build.** `libghostty-vt` from libghostty-rs `4466c0f` (Ghostty `vt-1.0.2`) built with Zig
  0.17.1 on the first try, statically linked, with no changes. The release
  binary is 5.5 MB and links only libc, libm and libgcc_s; `libghostty-vt.a` is 22 MB.
- **Cells.** All 30 screens under `code-review/target/screenshots/tui-{carbonfox,github-light}/`
  (150 by 44, truecolor, bold, italic, box drawing) read back from the render state equal to
  review-tui's own `.txt` row for row.
- **Images.** `images` sends a 16 by 8 RGBA image placed over 10 by 4 cells and a 12 by 6 image
  in a virtual placement of 6 by 3 placeholder cells, the way ratatui-image sends review-tui's
  images. The render state returned the placed image above text at its cell with its full size,
  and the virtual one as three per-row entries below text, aspect-fit and centered in its cells,
  each with its source rows.
- **PNG.** Window with rounded corners and controls, cell backgrounds, four faces, underline,
  images; repeated runs, and debug against release builds, give byte-identical files. A
  150 by 44 screen renders in 0.02 s.
- **Found along the way.** A screen dump must not end in a line feed (it scrolls the first row
  away); file input feeds `\n` as `\r\n`. Combining marks need shaping (an overlaid `́` lands left
  of its base), CJK needs a fallback face, and the window must default to the theme's background:
  all in milestone 2.
