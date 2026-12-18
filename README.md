<h1 align="center">ghost-shot</h1>

<p align="center">Terminal screenshots drawn by Ghostty's terminal core.</p>

<p align="center">
    <a href="#install">Install</a> · <a href="#example">Example</a> ·
    <a href="#run-a-command">Run a command</a> · <a href="#themes">Themes</a> ·
    <a href="#config">Config</a> · <a href="#fonts">Fonts</a> · <a href="#svg">SVG</a> ·
    <a href="#compared-to-freeze">Compared to freeze</a>
</p>

<p align="center">
    <a href="https://github.com/romnn/ghost-shot/actions/workflows/build.yaml"
        ><img
            alt="build status"
            src="https://img.shields.io/github/actions/workflow/status/romnn/ghost-shot/build.yaml?branch=main&label=build"
    /></a>
    <a href="https://github.com/romnn/ghost-shot/actions/workflows/test.yaml"
        ><img
            alt="test status"
            src="https://img.shields.io/github/actions/workflow/status/romnn/ghost-shot/test.yaml?branch=main&label=test"
    /></a>
    <a href="https://deps.rs/repo/github/romnn/ghost-shot"
        ><img alt="dependency status" src="https://deps.rs/repo/github/romnn/ghost-shot/status.svg"
    /></a>
</p>

<p align="center">
    <br />
    <picture>
        <source
            media="(prefers-color-scheme: light)"
            srcset="https://raw.githubusercontent.com/romnn/ghost-shot/main/docs/screenshots/hero-light.png"
        />
        <img
            width="90%"
            alt="A code review in a terminal app: a file tree on the left, a colored diff with a note on the right, inside a window with macOS controls"
            src="https://raw.githubusercontent.com/romnn/ghost-shot/main/docs/screenshots/hero.png"
        />
    </picture>
    <br />
    A recorded screen of code-review's terminal app, rendered by ghost-shot.
    <br /><br />
</p>

ghost-shot turns terminal output into PNG or SVG images for READMEs and docs. It feeds the bytes to
[libghostty-vt](https://github.com/ghostty-org/ghostty), so every escape sequence means what it
means in a real terminal, kitty graphics images included, and draws them in freeze's window. The
same input always gives the same bytes.

- **Good for:** screenshots of CLIs and TUIs, including ones that show images through the kitty
  graphics protocol, regenerated from a script.
- **Not for:** code snippets with syntax highlighting, which
  [freeze](https://github.com/charmbracelet/freeze) does, or recordings of a session, which
  [VHS](https://github.com/charmbracelet/vhs) does.

[ARCHITECTURE.md](ARCHITECTURE.md) explains how it works, and [adr/](adr) records the decisions
behind it.

## Install

Pick one:

```bash
# With Homebrew, on macOS or Linux
brew install --cask romnn/tap/ghost-shot

# With mise, from the GitHub release
mise use -g github:romnn/ghost-shot

# From source, which clones Ghostty and compiles it with Zig 0.17, and takes a few minutes
git clone https://github.com/romnn/ghost-shot && cd ghost-shot
mise exec zig -- cargo install --locked --path crates/ghost-shot
```

Prebuilt binaries for Linux, macOS 13 or later and Windows are on the
[releases page](https://github.com/romnn/ghost-shot/releases). They need nothing installed besides
the operating system, and no fonts: the [built-in fonts](#fonts) cover the default output. A source
build needs a recent stable Rust, [mise](https://mise.jdx.dev) (or Zig 0.17 on `PATH`), git,
network and about 0.7 GB under `target/`.

## Example

1. Write some styled output to a file:

    ```bash
    printf '\e[1mbold\e[0m \e[2mdim\e[0m \e[3mitalic\e[0m ' > styles.ansi
    printf '\e[7minverse\e[0m \e[31mred\e[39m default\n' >> styles.ansi
    ```

2. Render it. Without `--size`, the screen is as wide as the widest line and has a row per line:

    ```bash
    ghost-shot styles.ansi -o styles.png
    ```

    <img width="50%" alt="bold, dim, italic, inverse, red and default text on a dark background" src="https://raw.githubusercontent.com/romnn/ghost-shot/main/docs/screenshots/styles-ghost-shot.png" />

3. A recorded full screen, such as a TUI's, needs its size, and freeze's window flags style it:

    ```bash
    ghost-shot screen.ansi --size 150x44 --window --border.radius 8 \
        --background '#0c0c0c' -o screen.png
    ```

    Output that moves the cursor or shows images only looks right at the size it was recorded at,
    so without `--size` ghost-shot refuses it instead of guessing.

kitty graphics images render where the program placed them, both placed directly and drawn through
Unicode placeholder cells, as review-tui and ratatui-image send them
([the input](crates/ghost-shot/tests/golden/kitty.ansi)):

<img width="50%" alt="gradient images placed over text, below text, below a cell background and through placeholder cells" src="https://raw.githubusercontent.com/romnn/ghost-shot/main/crates/ghost-shot/tests/golden/kitty.png" />

<details>
<summary>All options</summary>

```text
Usage: ghost-shot [OPTIONS] <INPUT|--execute <COMMAND>>

Arguments:
  <INPUT>  The ANSI file to render, or `-` to read standard input

Options:
  -o, --output <OUTPUT>                 Where to write the PNG, or SVG for a name ending in `.svg` [default: ghost-shot.png]
  -x, --execute <COMMAND>               A command to run in a terminal and capture
      --scenario <FILE>                 Waits, keys and shots that drive `--execute`
      --env <NAME=VALUE>                An environment variable for `--execute`
      --cwd <DIR>                       The directory `--execute` runs in
      --timeout <DURATION>              How long `--execute` may take [default: 30s]
  -c, --config <CONFIG>                 A config: the preset `base` or `full`, `user`, or a file
      --size <COLSxROWS>                The terminal's size in cells, such as `80x24`
      --theme <[VARIANT=]THEME>         `default`, a theme from Ghostty's collection, or a theme file
  -b, --background <BACKGROUND>         The terminal's background and the window's color
  -m, --margin <MARGIN>                 Transparent space around the window in points [default: fit shadow]
  -p, --padding <PADDING>               Space between the window's edge and the text [default: 20]
      --window[=<BOOL>]                 Draws macOS-style window controls
  -W, --width <WIDTH>                   The image's width in points, margin included
  -H, --height <HEIGHT>                 The image's height in points, margin included
  -r, --border.radius <BORDER_RADIUS>   The window's corner radius in points [default: 0]
      --border.width <BORDER_WIDTH>     The window border's width in points [default: 0]
      --border.color <BORDER_COLOR>     The window border's color [default: #515151]
      --shadow.blur <SHADOW_BLUR>       The shadow's blur in points [default: 0]
      --shadow.x <SHADOW_X>             The shadow's horizontal offset in points [default: 0]
      --shadow.y <SHADOW_Y>             The shadow's vertical offset in points [default: 0]
      --shadow.color <SHADOW_COLOR>     The shadow's color, `#rrggbb` or `#rrggbbaa`
      --font <FAMILY|FILE>              The font to draw text with: a built-in family, geist-mono
                                        (the default), jetbrains-mono, ibm-plex-mono or
                                        source-code-pro; or up to four font files
      --font.family <FAMILY>            freeze's name for a built-in family
      --font.file <FILE>                freeze's name for a font file
      --font.fallback <FONT_FALLBACKS>  A font file for characters the family lacks
      --font.size <FONT_SIZE>           The font size in points [default: 14]
      --line-height <LINE_HEIGHT>       The cell height relative to the font size [default: 1.2]
      --scale <SCALE>                   The pixels per point [default: 2]
      --allow-missing-glyphs            Draws characters no font has a glyph for as blanks
```

`ghost-shot --help` gives the full descriptions.

</details>

## Run a command

`--execute` runs a command in a terminal and captures it, answering its queries as Ghostty does.
Without `--size`, the command must end and write lines of text, which are measured as a file's are:

```bash
ghost-shot -x "cooldown check --color always" -o outdated.png
```

With `--size`, ghost-shot captures the screen once it holds still for 500 ms. A `--scenario` drives
the program first, and each `shot` writes an image next to `-o`, here `overview.png` and
`healthcheck.png`:

```text
wait "Services"     # until the screen shows the text
type "-----"        # text, as typed
shot overview
key down down H     # named keys, encoded for the program's keyboard mode
shot healthcheck
```

```bash
ghost-shot -x "micromux --config demo.yaml" --size 146x22 --scenario docs.scenario -o docs/out.png
```

The other steps are `settle`, which waits until the screen holds still, `send "\e[<0;32;12M"` for
raw bytes such as a mouse report, and `sleep 200ms`. One step goes on each line, `#` starts a
comment, and strings take the escapes `\e`, `\r`, `\n`, `\t`, `\\`, `\"` and `\xNN`.

`TERM` is `xterm-256color` and `COLORTERM` `truecolor`; `--env` sets more. The command is split into
words as a shell does but run without one, so shell syntax needs `sh -c "…"`.

[Capturing a running command](https://romnn.github.io/ghost-shot/docs/running-commands/) explains why a capture hangs or fails, and
[Writing scenarios](https://romnn.github.io/ghost-shot/docs/scenarios/) what each step does exactly.

## Themes

ghost-shot's own theme, `default`, colors every image that names no theme. Its dark variant is
GitHub Dark High Contrast, and its light variant Ayu Light with a deeper red and yellow. Anyone who
prefers other colors picks any theme from
[Ghostty's collection](crates/ghost-shot/themes/ghostty-themes.txt) by its exact name, or a
[Ghostty theme file](https://ghostty.org/docs/features/theme), per variant with `--theme` or a
config's `theme`.

Repeat `--theme` as `<variant>=<theme>` to write a dark and a light image in one run. `default`
takes the variant its name says, and is dark without one:

```bash
ghost-shot styles.ansi -o styles.png --theme dark=default --theme light=default
```

The first theme is written to `-o`, here `styles.png`, and every other to the same name with its
variant added, `styles-light.png`, ready for a `<picture>` with the first as its fallback:

<p align="center">
    <img width="45%" alt="bold, dim, italic, inverse, red and default text in default's dark variant" src="https://raw.githubusercontent.com/romnn/ghost-shot/main/docs/screenshots/themes.png" />
    &nbsp;
    <img width="45%" alt="the same text in default's light variant" src="https://raw.githubusercontent.com/romnn/ghost-shot/main/docs/screenshots/themes-light.png" />
</p>

Ghostty's themes set the 16 base colors. A theme file can set any of the 256, such as
`palette = 240=#d0d7de` for a lighter gray in a light image. Truecolor stays as recorded.
[Themes](https://romnn.github.io/ghost-shot/docs/themes/) shows how to write one.

## Config

`-c` reads freeze's JSON, from a file or one of the presets `base` and `full`, or `user` for
`$XDG_CONFIG_HOME/ghost-shot/user.json` (`~/.config` by default). Flags win over it, one option at
a time. A `variants` object sets options for one theme variant's image:

```json
{
    "theme": { "dark": "GitHub Dark High Contrast", "light": "Catppuccin Latte" },
    "window": true,
    "border": { "radius": 8 },
    "shadow": { "blur": 20, "color": "#00000066" },
    "variants": { "light": { "shadow": { "color": "#0000001f" } } }
}
```

```bash
# Writes screen.png and screen-light.png
ghost-shot screen.ansi -c docs.json -o screen.png
```

freeze's configs load with their keys for code, such as `language`, ignored. Their `theme` names a
syntax theme: freeze's default `charm` is ignored too, and any other one needs replacing with a
terminal theme. Without `-c`, no config is read.
[Configuration files](https://romnn.github.io/ghost-shot/docs/configuration/) shows how presets,
files, variants and flags layer.

## Fonts

Four coding families are built in, under the SIL Open Font License 1.1. Pick one with `--font`:

<div align="center">

| `--font`                 | Family                                                           |
| ------------------------ | ---------------------------------------------------------------- |
| `geist-mono` (default)   | [Geist Mono](https://github.com/vercel/geist-font) 1.9.2          |
| `jetbrains-mono`         | [JetBrains Mono NL](https://github.com/JetBrains/JetBrainsMono) 2.304 |
| `ibm-plex-mono`          | [IBM Plex Mono](https://github.com/IBM/plex) 2.5.0                |
| `source-code-pro`        | [Source Code Pro](https://github.com/adobe-fonts/source-code-pro) 2.042 |

</div>

```bash
ghost-shot styles.ansi --font ibm-plex-mono -o styles.png

# Your own font: up to four files of one family, told apart by their own style
ghost-shot styles.ansi --font Iosevka-Regular.ttf --font Iosevka-Bold.ttf -o styles.png
```

JetBrains Mono and [DejaVu Sans Mono](https://dejavu-fonts.github.io) are the fallbacks for
symbols a family lacks, and `--font.fallback` adds more, such as a CJK or color emoji font. A
character no font has fails the run unless `--allow-missing-glyphs` draws it blank. The fonts' licenses are in
[`crates/ghost-shot/fonts/`](crates/ghost-shot/fonts).
[Fonts and missing characters](https://romnn.github.io/ghost-shot/docs/fonts/) covers the fallback order and fonts for CJK and emoji.

## SVG

An output ending in `.svg` writes the same image as SVG, at the PNG's size in pixels:

```bash
ghost-shot styles.ansi -o styles.svg
```

Text is drawn as glyph outlines, each defined once, so the SVG needs no installed fonts, but its
text cannot be selected. Kitty images and color emoji are embedded as PNG.
An SVG carries the outlines of the glyphs it shows: the built-in fonts' licenses allow that, and a
font of your own must too.
[SVG output](https://romnn.github.io/ghost-shot/docs/svg/) covers how viewers draw it and its file
size.

## Compared to freeze

<p align="center">
    <img width="45%" alt="freeze's rendering: all words in plain gray except red and default, both red" src="https://raw.githubusercontent.com/romnn/ghost-shot/main/docs/screenshots/styles-freeze.png" />
    &nbsp;
    <img width="45%" alt="ghost-shot's rendering: bold, dim, italic, inverse and red each styled, default in white" src="https://raw.githubusercontent.com/romnn/ghost-shot/main/docs/screenshots/styles-ghost-shot.png" />
    <br />
    The screen from the example, rendered by freeze 0.2.2 (left) and ghost-shot (right).
</p>

ghost-shot keeps freeze's flags for the window and fonts, so switching a terminal screenshot is
mostly replacing the program name. The defaults differ in two places: the padding is 20 points on
every side instead of 20, 40, 20 and 20, and every length is in points, drawn at two pixels per
point (`--scale`), `--width` and `--height` included.

It fixes what freeze 0.2.2 gets wrong:

- **Bold, dim and inverse.** freeze drops all three.
- **`\e[39m`, the default foreground.** freeze ignores it, so a color runs on, as `default` stays
  red above. libghostty-vt honors it.
- **One font file.** freeze embeds a single `--font.file`, so its PNG draws italic in the regular
  face. ghost-shot takes regular, bold, italic and bold italic faces, and fallback fonts;
  freeze's `--font.family` and `--font.file` still work.
- **Line art.** Box drawing, blocks, braille and powerline separators are drawn to fill their cells,
  so lines join at any line height; only the diagonals `╱╲╳` narrow where they cross a cell corner.
- **No images.** freeze has no kitty graphics.
- **A shadow halo.** freeze's black shadow leaves semi-transparent pixels around the rounded
  corners, a gray halo on a light page. ghost-shot draws no shadow by default, takes a shadow color
  with alpha, and leaves every pixel outside the window and its shadow fully transparent.
- **Standard input.** freeze reads it whenever it is not a terminal, so scripts pass `</dev/null`.
  ghost-shot reads it only for `-`.

It leaves out what is not a terminal screenshot:

- code files and syntax highlighting (`--language`, and `--theme`, which in ghost-shot will name a
  terminal theme);
- the interactive TUI (`--interactive`);
- line numbers, line ranges and wrapping (`--show-line-numbers`, `--lines`, `--wrap`);
- ligatures (`--font.ligatures`) and WebP output.

## License

MIT OR Apache-2.0
