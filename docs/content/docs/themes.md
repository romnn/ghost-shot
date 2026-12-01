---
title: Themes
description: The default theme and its variants, finding a theme's exact name, how the images of several themes are named, themes from a config, themes for a running command, and writing a theme file of your own.
weight: 5
---

# Themes

A theme sets the terminal's colors: the default foreground and background, and the palette that
colored output picks from. The README's [Themes](https://github.com/romnn/ghost-shot#themes)
section shows how to pick one and how to write a dark and a light image in one run. This page
covers the details around that: the default theme, names, file naming, configs, running commands
and theme files of your own.

The examples render `status.ansi`, the report
[Getting started]({{< ref "getting-started.md#2-render-lines-of-text" >}}) writes.

## The default theme

`default` is ghost-shot's own theme, and every image that names no theme is drawn in it. It has two
variants, and the image's variant name picks one, in any case:

- **`dark`:** GitHub Dark High Contrast from Ghostty's collection, unchanged. An image without a
  variant name, such as the one image of a run without `--theme`, is dark too.
- **`light`:** Ayu Light from Ghostty's collection with a deeper red and yellow, which stand out
  more on its light background: `#d12f1b` for colors 1 and 9, `#cb9000` for color 3 and `#e99816`
  for color 11.

```bash
ghost-shot status.ansi -o status.png
# Writes status.png in default's dark variant
ghost-shot status.ansi --theme dark=default --theme light=default -o status.png
# Writes status.png and status-light.png
```

Any other variant name fails, since `default` has no colors for it. The name is ghost-shot's own:
no theme in Ghostty's collection is called `default`, in any case. To use other colors, give any
theme from the collection or a theme file per variant instead, as the next sections show.

## Finding a theme's name

`--theme` takes a theme from Ghostty's collection by its exact name, upper and lower case included.
The collection has 914 themes, from [iTerm2-Color-Schemes](https://iterm2colorschemes.com), at the
release Ghostty pins. Their names are the lines starting with `# theme:` in
[`ghostty-themes.txt`](https://github.com/romnn/ghost-shot/blob/main/crates/ghost-shot/themes/ghostty-themes.txt).

A name that is not a built-in theme is read as a theme file's path. A file that shares a built-in
theme's name is given as `./name`. A misspelled name therefore reports a missing file:

```text
ghost-shot: catppuccin latte is neither a built-in theme nor a theme file that can be read: No such file or directory (os error 2)
```

`--background` replaces any theme's background, which is also the window's color.

## How the images are named

With several themes, each writes one image of the same input:

- **The first theme** is written to `-o` itself. Its variant name is optional.
- **Every other theme** needs a variant name, and is written to `-o`'s name with `-<variant>` before
  the extension: `--theme dark=Nord --theme light="Catppuccin Latte" -o status.png` writes
  `status.png` and `status-light.png`.
- **Variant names** are letters, digits, `-` and `_`, so they fit in a file name, and no two may be
  the same in any case.

The order is yours. Put first the image that viewers without a color scheme preference should see,
since a `<picture>` falls back to its plain `src`. With `--theme light=… --theme dark=…`, the light
image takes `-o` and the dark one gets `-dark`.

A theme that cannot be loaded stops the run before anything is drawn. The images are written one
after another once all of them are drawn, so a write that fails, such as to a name that is a
directory, can leave the images before it written.

## Themes from a config

A config's `theme` object selects the themes without any `--theme` flag, and can give each variant
options of its own, such as a lighter shadow for the light image:

```json {title="docs.json"}
{
    "theme": { "dark": "Nord", "light": "Catppuccin Latte" },
    "margin": 30,
    "shadow": { "blur": 12, "y": 6, "color": "#00000066" },
    "variants": { "light": { "shadow": { "color": "#0000001f" } } }
}
```

```bash
ghost-shot status.ansi -c docs.json -o status.png
# Writes status.png and status-light.png
```

`--theme` on the command line replaces the config's themes as a whole.
[Configuration files]({{< ref "configuration.md#which-value-wins" >}}) shows how the options
layer.

## Themes for a running command

A command run with `--execute` runs once, whatever the number of themes, and sees the first image's
colors. A program that chooses its colors by the terminal's background therefore draws for the
first image in every image, and truecolor output, which names its colors directly, stays the same
in every image. When the light image needs the program's own light colors, run `ghost-shot` once
per theme.

How the other images are made depends on `--size`:

- **Without `--size`,** the command's output is replayed for each image, which may then use its own
  font and cell size.
- **With `--size`,** each image recolors the one live screen, so all must have cells of the same
  size in pixels.

[Several themes]({{< ref "running-commands.md#several-themes" >}}) has the details, and each
[scenario]({{< ref "scenarios.md#shot-name" >}}) shot is written once per theme, with the same
naming.

## Writing your own theme

A theme file uses Ghostty's format: `key = value` lines, and `#` comments. It takes these keys:

- **`background` and `foreground`:** the default colors.
- **`palette = N=COLOR`:** one of the 256 palette entries, `N` from 0 to 255.
- **`cursor-color`, `cursor-text`, `selection-background` and `selection-foreground`:** accepted,
  so Ghostty's theme files load, but without effect, since a screenshot shows no cursor or
  selection.

Colors are written as `#rrggbb`, or in any other form Ghostty takes, such as `white`. A key a theme
file leaves out keeps Ghostty's default.

### Changing a built-in theme

Ghostty's themes set the 16 base colors. Output that uses the other 240 palette colors gets
Ghostty's defaults for them, which suit a dark background: color 240, a common gray for faint text,
is `#585858`, too dark for some light images.

Copy the built-in theme from
[`ghostty-themes.txt`](https://github.com/romnn/ghost-shot/blob/main/crates/ghost-shot/themes/ghostty-themes.txt)
and add the entries you need:

```ini {title="latte-gray.theme"}
# Catppuccin Latte, with a lighter gray for color 240.
background = #eff1f5
foreground = #4c4f69
palette = 0=#bcc0cc
palette = 1=#d20f39
palette = 2=#40a02b
palette = 3=#df8e1d
palette = 4=#1e66f5
palette = 5=#ea76cb
palette = 6=#179299
palette = 7=#5c5f77
palette = 8=#acb0be
palette = 9=#e7103f
palette = 10=#46b02f
palette = 11=#e49931
palette = 12=#3878f6
palette = 13=#ef95d7
palette = 14=#19a1a8
palette = 15=#6c6f85
palette = 240=#d0d7de
```

Use it like a built-in theme, here as the light variant:

{{< command `ghost-shot status.ansi --theme dark="Catppuccin Mocha" --theme light=latte-gray.theme -o status.png` >}}

A line the file cannot use fails the run, and the error names the line:

```text
ghost-shot: theme file latte-gray.theme: line 2: bold-color is not a theme color ghost-shot knows
```
