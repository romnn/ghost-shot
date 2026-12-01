---
title: Themes
description: Picking one of Ghostty's themes, writing a dark and a light image in one run, how the images are named, and writing a theme file of your own.
weight: 5
---

# Themes

A theme sets the terminal's colors: the default foreground and background, and the palette that
colored output picks from. This page covers picking a theme, writing several images from one run,
and writing a theme of your own.

The README's [Themes](https://github.com/romnn/ghost-shot#themes) section shows the short version.

## Picking a theme

`--theme` takes a theme from Ghostty's collection by its exact name, upper and lower case included:

{{< command `ghost-shot styles.ansi --theme "Catppuccin Latte" -o styles.png` >}}

The collection has 914 themes, from
[iTerm2-Color-Schemes](https://iterm2colorschemes.com), at the release Ghostty pins. Their names are
the lines starting with `# theme:` in
[`ghostty-themes.txt`](https://github.com/romnn/ghost-shot/blob/main/crates/ghost-shot/themes/ghostty-themes.txt).

A name that is not a built-in theme is read as a theme file's path. A file that shares a built-in
theme's name is given as `./name`. A misspelled name therefore reports a missing file:

```text
ghost-shot: catppuccin latte is neither a built-in theme nor a theme file that can be read: No such file or directory (os error 2)
```

Without `--theme`, the image has Ghostty's default colors: white text on `#282c34`, and Ghostty's
palette. `--background` replaces any theme's background, which is also the window's color.

## A dark and a light image from one run

Repeat `--theme`, with a variant name and `=` before each theme. Each theme writes one image from
the same input:

```bash
ghost-shot styles.ansi -o styles.png \
    --theme dark="GitHub Dark High Contrast" --theme light="Catppuccin Latte"
# Writes styles.png and styles-light.png
```

![bold, dim, italic, inverse, red and default text in GitHub Dark High Contrast](/screenshots/themes.png)

![the same text in Catppuccin Latte](/screenshots/themes-light.png)

### How the images are named

- **The first theme** is written to `-o` itself. Its variant name is optional.
- **Every other theme** needs a variant name, and is written to `-o`'s name with `-<variant>` before
  the extension, such as `styles-light.png`.
- **Variant names** are letters, digits, `-` and `_`, so they fit in a file name, and no two may be
  the same in any case.

The order is yours. Put first the image that viewers without a color scheme preference should see,
since a `<picture>` falls back to its plain `src`. With `--theme light=… --theme dark=…`, the light
image takes `-o` and the dark one gets `-dark`.

All images are drawn before any is written, so a theme that fails writes no image at all.

### Variants in a config

A config sets the same themes with an object, and can give each variant options of its own, such as
a lighter shadow for the light image:

```json {title="docs.json"}
{
    "theme": { "dark": "GitHub Dark High Contrast", "light": "Catppuccin Latte" },
    "variants": { "light": { "shadow": { "color": "#0000001f" } } }
}
```

[Configuration files]({{< ref "configuration.md#which-value-wins" >}}) shows how those options layer
with flags.

### Variants of a running command

A command run with `--execute` runs once, whatever the number of themes. It sees the first theme's
colors, and every other image recolors the same screen:

- A program that chooses colors by the terminal's background draws for the first theme in every
  image.
- Truecolor output, which names its colors directly, stays the same in every image.

When the light image needs the program's own light colors, run `ghost-shot` once per theme. Each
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

{{< command `ghost-shot screen.ansi --theme dark="Catppuccin Mocha" --theme light=latte-gray.theme -o screen.png` >}}

A line the file cannot use fails the run, and the error names the line:

```text
ghost-shot: theme file latte-gray.theme: line 2: bold-color is not a theme color ghost-shot knows
```
