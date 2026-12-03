---
title: Configuration files
description: Where ghost-shot reads a config from, every key it takes, options for one theme variant, and which value wins when a preset, a file, a variant and flags all set one.
weight: 4
---

# Configuration files

A config keeps the look of a project's screenshots in one file: the themes, the window, the
shadow and the font. `ghost-shot` reads freeze's JSON format, so a freeze config carries over.

The README's [Config](https://github.com/romnn/ghost-shot#config) section shows a short example.

## Where a config comes from

`ghost-shot` reads a config only when `-c` names one. Without `-c`, no file is read, not even your
own config, so a command line alone always says how an image is drawn.

`-c` takes one of these:

- **`base`,** a preset that draws with JetBrains Mono, and `ghost-shot`'s defaults otherwise.
- **`full`,** a preset with window controls, corners rounded by 8 points, a 1-point border, a
  shadow blurred by 24 points and moved 12 points down, and JetBrains Mono. The margin fits the
  shadow automatically.
- **`user`,** your own config at `$XDG_CONFIG_HOME/ghost-shot/user.json`, or at
  `~/.config/ghost-shot/user.json` when `XDG_CONFIG_HOME` is unset or not an absolute path.
- **A path to a file.** A file named `base`, `full` or `user` is given as `./base`.

`-c` can be given once. To start from a preset and change it, copy its values into a file of your
own.

## The keys

Every key matches a flag, and takes the same values:

| Key             | Value                                                           | Flag              |
| --------------- | --------------------------------------------------------------- | ----------------- |
| `theme`         | A theme's name or file, or an object of variants and themes     | `--theme`         |
| `variants`      | An object of variant names and options for that variant         | none              |
| `window`        | `true` or `false`                                               | `--window`        |
| `padding`       | Points: `20`, `[20, 30]`, `[10, 20, 30, 40]` or `"20,30"`       | `--padding`       |
| `margin`        | Points, given like `padding`. Defaults to fitting the shadow.   | `--margin`        |
| `background`    | A color as `"#rrggbb"`                                          | `--background`    |
| `width`         | The image's width in points, margin included; `0` is automatic  | `--width`         |
| `height`        | The image's height in points, margin included; `0` is automatic | `--height`        |
| `border.radius` | Points                                                          | `--border.radius` |
| `border.width`  | Points                                                          | `--border.width`  |
| `border.color`  | `"#rrggbb"`                                                     | `--border.color`  |
| `shadow.blur`   | Points, from 0 to 50                                            | `--shadow.blur`   |
| `shadow.x`      | Points, negative to the left                                    | `--shadow.x`      |
| `shadow.y`      | Points, negative upward                                         | `--shadow.y`      |
| `shadow.color`  | `"#rrggbb"` or `"#rrggbbaa"`                                    | `--shadow.color`  |
| `font.family`   | A built-in family, such as `"ibm-plex-mono"`                    | `--font.family`   |
| `font.file`     | A font file, or a list of up to four                            | `--font.file`     |
| `font.size`     | Points                                                          | `--font.size`     |
| `line_height`   | The cell height relative to the font size                       | `--line-height`   |

Two lengths are vertical and horizontal, four go clockwise from the top. Paths in `theme` and
`font.file` are relative to the directory `ghost-shot` runs in, not to the config file.

Some options exist only as flags, because they belong to a run rather than a look: `--size`,
`--scale`, `--font.fallback`, `--allow-missing-glyphs`, `-o` and the flags of `--execute`.

A key `ghost-shot` does not know fails the run, so a misspelled key never draws a plausible but
wrong image. Nested keys are written as nested objects, `"border": { "radius": 8 }`, so a flat
`"border_radius"` is unknown too. The error lists the top-level keys:

```text
ghost-shot: config docs.json is not ghost-shot's or freeze's JSON: unknown field `border_radius`, expected one of `theme`, `variants`, `window`, `padding`, `margin`, `background`, `width`, `height`, `border`, `shadow`, `font`, `line_height`, `language`, `wrap`, `show_line_numbers`, `output`, `config`, `version`, `Input`, `Interactive` at line 1 column 16
```

## Which value wins

Each image starts from `ghost-shot`'s defaults, then takes the config's options, then the options of
its variant in the config, then the flags. Each one overrides the one before, one option at a
time, so a flag changes only what it names.

This config draws a dark and a light image, both in a window with a shadow, and a lighter shadow
for the light one. Its `theme` object selects the two themes, so no `--theme` flag is needed. The
examples render `status.ansi`, the report
[Getting started]({{< ref "getting-started.md#2-render-lines-of-text" >}}) writes:

```json {title="docs.json"}
{
    "theme": { "dark": "GitHub Dark High Contrast", "light": "Catppuccin Latte" },
    "window": true,
    "border": { "radius": 8 },
    "shadow": { "blur": 12, "y": 6, "color": "#00000066" },
    "variants": { "light": { "shadow": { "color": "#0000001f" } } }
}
```

Ghost Shot sizes the transparent margin to fit the shadow when no `margin` is set.
An explicit margin, including zero, is used as given.
If the margin can clip the shadow, the CLI warns on stderr with safe values for `--margin`.

### A config and its variants

```bash
ghost-shot status.ansi -c docs.json -o status.png
# Writes status.png and status-light.png
```

- **`status.png`** is drawn in GitHub Dark High Contrast, with the shadow color `#00000066`.
- **`status-light.png`** is drawn in Catppuccin Latte, and its variant's `#0000001f` replaces the
  shadow color. Every other option comes from the top of the config.

Variant names match in any case, so `"Light"` in `variants` applies to the theme variant `light`.

### A flag over a config

```bash
ghost-shot status.ansi -c docs.json --border.radius 0 -o status.png
```

Both images get square corners. A flag wins over the variant too, so `--shadow.color '#000000aa'`
would give both images that shadow, the light one included.

`--window=false` turns off a window the config turns on. Width and height go back to automatic with
`--width 0` and `--height 0`.

### Themes on the command line

Themes given with `--theme` replace the config's themes as a whole:

```bash
ghost-shot status.ansi -c docs.json --theme Nord -o status.png
# Writes only status.png, in Nord
```

The config's `light` variant then has no image to apply to, and goes unused. Name the variants on
the command line to keep them:

```bash
ghost-shot status.ansi -c docs.json -o status.png \
    --theme dark=Nord --theme light="GitHub Light Default"
# status-light.png still gets the lighter shadow
```

A variant in `variants` that neither the config's themes nor the command line's name is a
misspelling, and fails the run:

```text
ghost-shot: the config's variants.lihgt is not the name of a theme variant
```

### The font is one option

A font is either a built-in family or files, never a mix. Whatever sets a font later replaces the
whole choice before it: a config with `font.file` and the flag `--font jetbrains-mono` draws with
JetBrains Mono alone. As in freeze, `font.file` wins over `font.family` when one config sets both.

A variant may change the font for a file, or for a command run without `--size`, whose output is
replayed for each image. With `--size`, every variant shares one live terminal, so a font, font size
or line height in a variant must keep the cells the same size in pixels.
[Several themes]({{< ref "running-commands.md#several-themes" >}}) explains why.

## Using a freeze config

freeze's configs load as they are:

- **Its keys for code,** such as `language`, `wrap`, `show_line_numbers` and `font.ligatures`, are
  accepted and ignored, as are `output`, `config`, `version`, `Input` and `Interactive`.
- **Empty strings,** which freeze saves for an unset color or font, set nothing.
- **Its `theme`** names a syntax theme for code. freeze's default, `charm`, is ignored. Any other
  syntax theme fails as a theme `ghost-shot` cannot find, so replace it with a
  [terminal theme]({{< ref "themes.md" >}}).

Two defaults differ from freeze's. The padding is 20 points on every side, where freeze's is 20, 40,
20 and 20. Every length is in points, drawn at two pixels per point by default (`--scale`), widths
and heights included.

## When a config fails

A config that cannot be used stops the run before anything is drawn, and the error names the
config and the key:

```text
ghost-shot: config docs.json: shadow.blur: expected a number from 0 to 50, not 99
ghost-shot: config docs.json: margin: expected 1, 2 or 4 lengths, not 3
ghost-shot: config docs.json: variants.light sets a theme or variants, which only the top level sets
```

[Troubleshooting]({{< ref "troubleshooting.md#configs-and-options" >}}) lists the others.
