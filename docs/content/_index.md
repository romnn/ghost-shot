---
title: ghost-shot
description: Terminal screenshots drawn by Ghostty's terminal core, as PNG or SVG, from ANSI files or running programs.
intro:
    lead: "**Terminal screenshots** drawn by Ghostty's terminal core."
    detail: PNG or SVG for READMEs and docs, from a recorded file or a running program. The same binary, input, options and files give the same bytes.
    install:
        - via: Homebrew
          command: brew install --cask romnn/tap/ghost-shot
        - via: mise
          command: mise use -g github:romnn/ghost-shot
    source: Prebuilt for Linux, macOS and Windows, fonts included.
    screenshot:
        light: screenshots/hero-light.png
        dark: screenshots/hero.png
        alt: A code review in a terminal app, a file tree on the left and a colored diff with a note on the right, inside a window with macOS controls.
        caption: A recorded screen of a code-review terminal app, rendered by `ghost-shot`.
---

## How it works

1. **Reads** terminal output from a file, or runs a command in a terminal of its own.
2. **Emulates** the terminal with `libghostty-vt`, Ghostty's core, which turns the bytes into the
   screen they leave: text, colors, styles and kitty images, without the cursor.
3. **Draws** the screen with built-in fonts in a window, once per theme.

## Get started

Render a file of recorded output in a window, in a dark and a light theme from one run, here the
`styles.ansi` that the README's [example](https://github.com/romnn/ghost-shot#example) writes:

```bash
ghost-shot styles.ansi -o styles.png \
    --window --border.radius 8 \
    --theme dark=Nord \
    --theme light="Catppuccin Latte"
```

![styles.png: bold, dim, italic, inverse, red and default text in Nord, in a window](/screenshots/styles-window.png)
![styles-light.png: the same text in Catppuccin Latte, in a window](/screenshots/styles-window-light.png)
{.shots}

`styles.png` in Nord and `styles-light.png` in Catppuccin Latte.
{.shots-caption}

**Next:** [Getting started]({{< ref "/docs/getting-started.md" >}}) covers files, running programs
with `-x`, and full-screen programs.
