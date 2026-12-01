---
title: Getting started
description: Install ghost-shot, then render a file, a command's output and a full-screen program, in a dark and a light theme.
weight: 1
---

# Getting started

This guide goes from installing `ghost-shot` to the three kinds of images it makes: of a file of
recorded output, of a command's output, and of a full-screen program. It ends with a dark and a
light image for a README.

Each step takes a few seconds. Only a build from source takes longer, a few minutes.

## 1. Install ghost-shot

{{< tabs group="install" >}}
{{< tab name="brew" label="Homebrew" >}}
```bash
brew install --cask romnn/tap/ghost-shot
```
{{< /tab >}}
{{< tab name="mise" label="mise" >}}
```bash
mise use -g github:romnn/ghost-shot
```
{{< /tab >}}
{{< tab name="source" label="From source" >}}
```bash
git clone https://github.com/romnn/ghost-shot && cd ghost-shot
mise exec zig -- cargo install --locked --path crates/ghost-shot
```

The build clones Ghostty and compiles it with Zig 0.17, which takes a few minutes. It needs a
recent stable Rust, [mise](https://mise.jdx.dev) or Zig 0.17 on `PATH`, git, network access and
about 0.7 GB of disk space under `target/`.
{{< /tab >}}
{{< /tabs >}}

The prebuilt binaries run on Linux, macOS 13 or later and Windows. They need no fonts or libraries
installed, since the fonts they draw with are built in.

Check that it runs:

{{< command "ghost-shot --version" >}}

## 2. Render a file of terminal output

Write some styled output to a file. The escape sequences turn on bold, dim, italic, inverse and red:

```bash
printf '\e[1mbold\e[0m \e[2mdim\e[0m \e[3mitalic\e[0m ' > styles.ansi
printf '\e[7minverse\e[0m \e[31mred\e[39m default\n' >> styles.ansi
```

Render it:

{{< command "ghost-shot styles.ansi -o styles.png" >}}

![bold, dim, italic, inverse, red and default text on a dark background](/screenshots/styles-ghost-shot.png)

Without `--size`, the screen is as wide as the widest line and has a row per line. That works for
output that only writes lines of text. Output that moves the cursor, such as a recorded full
screen, needs the size it was recorded at:

{{< command "ghost-shot screen.ansi --size 120x40 -o screen.png" >}}

[How the size is found]({{< ref "running-commands.md#how-the-size-is-found" >}}) lists what counts
as lines of text. A file of `-` reads standard input.

## 3. Capture a command's output

`--execute`, or `-x`, runs a command in a terminal and captures what it writes:

{{< command `ghost-shot -x "git --no-pager log --oneline -5" -o log.png` >}}

The command sees a real terminal, so it colors its output as it would for you. It must end within
30 seconds, and its output is then measured as a file's is.

`--no-pager` keeps git from starting a pager, which waits for a key or draws more than lines of
text.
[Capturing a running command]({{< ref "running-commands.md" >}}) covers what else the command
sees.

## 4. Capture a full-screen program

A program that keeps running, such as a pager or a TUI, needs `--size`. `ghost-shot` then takes the
screen once it has held still for half a second, and stops the program:

{{< command `ghost-shot -x "less README.md" --size 100x30 -o less.png` >}}

To press keys before the screen is taken, or to take several images in one run, write a
[scenario]({{< ref "scenarios.md" >}}).

## 5. Make a dark and a light image

Repeat `--theme` with a variant name before each theme. The first theme goes to `-o`, every other
to the same name with its variant added:

```bash
ghost-shot styles.ansi -o styles.png \
    --theme dark="GitHub Dark High Contrast" --theme light="Catppuccin Latte"
# Writes styles.png and styles-light.png
```

A `<picture>` in a README shows the light image to readers with a light color scheme, and the first
image to everyone else:

```html {title="README.md"}
<picture>
    <source media="(prefers-color-scheme: light)" srcset="styles-light.png" />
    <img alt="bold, dim, italic, inverse, red and default text" src="styles.png" />
</picture>
```

[Themes]({{< ref "themes.md" >}}) covers the theme names, how files are
named, and writing a theme of your own.

## 6. Put it in a window

freeze's window flags draw a window around the screen. A shadow is drawn inside the image, so it
needs a margin to show:

```bash
ghost-shot styles.ansi -o styles.png --window --border.radius 8 \
    --margin 30 --shadow.blur 12 --shadow.y 6 --shadow.color '#00000066'
```

`-c full` gives freeze's full look in one flag. A [configuration file]({{< ref "configuration.md" >}})
keeps a look for every screenshot of a project.

## Next steps

- The README's [option list](https://github.com/romnn/ghost-shot#example) names every flag, and
  `ghost-shot --help` describes each.
- [Troubleshooting]({{< ref "troubleshooting.md" >}}) explains each error message and its fix.
