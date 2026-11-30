<h1 align="center">ghostshot</h1>

<p align="center">Terminal screenshots drawn by Ghostty's terminal core.</p>

<p align="center">
    <a href="#status">Status</a> · <a href="#install">Install</a> ·
    <a href="#example">Example</a> · <a href="#compared-to-freeze">Compared to freeze</a>
</p>

<p align="center">
    <a href="https://github.com/romnn/ghostshot/actions/workflows/test.yaml"
        ><img
            alt="test status"
            src="https://img.shields.io/github/actions/workflow/status/romnn/ghostshot/test.yaml?branch=main&label=test"
    /></a>
    <a href="https://deps.rs/repo/github/romnn/ghostshot"
        ><img alt="dependency status" src="https://deps.rs/repo/github/romnn/ghostshot/status.svg"
    /></a>
</p>

<p align="center">
    <br />
    <img
        width="90%"
        alt="A code review in a terminal app: a file tree on the left, a colored diff with a note on the right, inside a window with macOS controls"
        src="https://raw.githubusercontent.com/romnn/ghostshot/main/docs/screenshots/hero.png"
    />
    <br />
    A recorded screen of code-review's terminal app, rendered by today's spike.
    <br />
    <sub>Known gaps: the frame is black instead of the theme's background, and the tree's
    <code>◐</code> is missing until fallback fonts land.</sub>
    <br /><br />
</p>

ghostshot turns terminal output into PNG images for READMEs and docs. It feeds the bytes to
[libghostty-vt](https://github.com/ghostty-org/ghostty), so every escape sequence means what it
means in a real terminal, kitty graphics images included, and draws them in freeze's window.

- **Good for:** screenshots of CLIs and TUIs, including ones that show images through the kitty
  graphics protocol, regenerated from a script.
- **Not for:** code snippets with syntax highlighting, which
  [freeze](https://github.com/charmbracelet/freeze) does, or recordings of a session, which
  [VHS](https://github.com/charmbracelet/vhs) does.

## Status

> [!WARNING]
> ghostshot is a spike, with no release and no stable command line yet. It proves that
> libghostty-vt builds from Rust and reads back screens and images; the tool described below is
> planned.

Works today:

- Render a recorded ANSI screen of a given size to PNG, in a window with rounded corners and macOS
  controls.
- Bold, dim, italic, inverse, underline and strikethrough, drawn with four font faces from a
  directory you pass.
- kitty graphics images, both placed and virtual with Unicode placeholders, as review-tui and
  ratatui-image send them.
- The same input gives a byte-identical PNG on every run.

Planned, in order:

1. [ANSI file to PNG with freeze's look](https://github.com/romnn/ghostshot/issues/1): freeze's
   flags, built-in JetBrains Mono NL with fallback fonts, line art, shadow, golden tests.
2. [Terminal themes](https://github.com/romnn/ghostshot/issues/2): Ghostty theme files, a built-in
   collection, light and dark images in one run.
3. [Run a command in a PTY](https://github.com/romnn/ghostshot/issues/3), driven by a scenario of
   waits, keys and shots.
4. [SVG output](https://github.com/romnn/ghostshot/issues/4).
5. [Prebuilt binaries and a Homebrew formula](https://github.com/romnn/ghostshot/issues/5).

[DESIGN.md](DESIGN.md) has the requirements, the command line and the decisions behind them.

## Install

There is no release yet, so build it from source:

```bash
git clone https://github.com/romnn/ghostshot
cd ghostshot

# Zig 0.17.1, which builds libghostty-vt
mise install zig

cargo build --release
```

It needs a recent stable Rust, [mise](https://mise.jdx.dev) (or Zig 0.17 on `PATH`), git and
network. The first build clones Ghostty and compiles it with Zig, which takes a minute or two and
about 0.7 GB under `target/`. The binary, `target/release/ghostshot`, needs no shared libraries
beyond the C runtime.

## Example

1. Download JetBrains Mono and keep its four NL faces, the version without ligatures:

    ```bash
    release=https://github.com/JetBrains/JetBrainsMono/releases/download/v2.304
    curl -Lo jetbrains-mono.zip "$release/JetBrainsMono-2.304.zip"
    unzip -j jetbrains-mono.zip 'fonts/ttf/JetBrainsMonoNL-*.ttf' -d fonts
    ```

2. Write a screen and render it at its size in columns and rows:

    ```bash
    printf '\e[1mbold\e[0m \e[2mdim\e[0m \e[3mitalic\e[0m ' > styles.ansi
    printf '\e[7minverse\e[0m \e[31mred\e[39m default\n' >> styles.ansi
    target/release/ghostshot screen styles.ansi 35x1 --fonts fonts --png styles.png
    ```

    ```text
    cell: 17x37 px
    cells: 4 bold, 6 italic, 0 underlined, 0 wide, 4 distinct colors
    wrote styles.png
    ```

    <img width="50%" alt="bold, dim, italic, inverse, red and default text in a black window" src="https://raw.githubusercontent.com/romnn/ghostshot/main/docs/screenshots/styles-ghostshot.png" />

3. Render the built-in kitty graphics demo, one placed image and one drawn through placeholder
   cells:

    ```bash
    target/release/ghostshot images --fonts fonts --png images.png
    ```

    It prints the screen's text and each image rectangle libghostty-vt placed, then writes `images.png`:

    <img width="50%" alt="two gradient images in a black window, one below a heading and one smaller below a line of text" src="https://raw.githubusercontent.com/romnn/ghostshot/main/docs/screenshots/kitty-images.png" />

    The line of text shows two more gaps: no CJK glyphs without a fallback font, and the accent of
    `é` lands beside its letter until grapheme shaping.

## Compared to freeze

<p align="center">
    <img width="45%" alt="freeze's rendering: all words in plain gray except red and default, both red" src="https://raw.githubusercontent.com/romnn/ghostshot/main/docs/screenshots/styles-freeze.png" />
    &nbsp;
    <img width="45%" alt="ghostshot's rendering: bold, dim, italic, inverse and red each styled, default in white" src="https://raw.githubusercontent.com/romnn/ghostshot/main/docs/screenshots/styles-ghostshot.png" />
    <br />
    The screen from the example, rendered by freeze 0.2.2 (left) and the ghostshot spike (right).
</p>

ghostshot keeps freeze's look and its flag names for it, so switching a terminal screenshot is
replacing the program name:

- the window: macOS controls, rounded corners, padding, margin, border and drop shadow;
- `--font.family`, `--font.file`, `--font.size` and `--line-height`;
- `--execute` to run a command;
- PNG and SVG output.

Today the spike draws the controls and rounded corners at fixed sizes; the flags come with
[#1](https://github.com/romnn/ghostshot/issues/1), `--execute` with
[#3](https://github.com/romnn/ghostshot/issues/3) and SVG with
[#4](https://github.com/romnn/ghostshot/issues/4).

It fixes what freeze 0.2.2 gets wrong:

- **Bold, dim and inverse.** freeze drops all three. ghostshot draws them today.
- **`\e[39m`, the default foreground.** freeze ignores it, so a color runs on, as `default` stays
  red above. libghostty-vt honors it.
- **One font file.** freeze embeds a single `--font.file`, so its PNG draws italic in the regular
  face. ghostshot takes regular, bold, italic and bold italic faces.
- **No images.** freeze has no kitty graphics. ghostshot draws placed and placeholder images.
- **A shadow halo.** freeze's black shadow leaves semi-transparent pixels around the rounded
  corners, a gray halo on a light page. ghostshot will have no shadow by default, and a shadow
  color with alpha for each image ([#1](https://github.com/romnn/ghostshot/issues/1)).
- **A fixed palette.** freeze's 256-color palette washes out on a light background. ghostshot
  will resolve indexed colors through a Ghostty theme, light and dark in one run
  ([#2](https://github.com/romnn/ghostshot/issues/2)).

It leaves out what is not a terminal screenshot:

- code files and syntax highlighting (`--language`, and `--theme`, which in ghostshot names a
  terminal theme);
- the interactive TUI (`--interactive`);
- line numbers, line ranges and wrapping (`--show-line-numbers`, `--lines`, `--wrap`);
- WebP output.

## License

MIT OR Apache-2.0
