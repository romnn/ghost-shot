---
title: Getting started
description: Install ghost-shot, then render lines of text, a recorded full screen, a command's output and a full-screen program, in a dark and a light theme.
weight: 1
---

# Getting started

This guide goes from installing `ghost-shot` to the kinds of images it makes: of recorded output,
of a command's output, and of a full-screen program. Every step creates the files it uses, so it
works in an empty directory.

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

# With mise, which brings Zig 0.17
mise exec zig -- cargo install --locked --path crates/ghost-shot

# Or with Zig 0.17 on PATH
cargo install --locked --path crates/ghost-shot
```

The build clones Ghostty and compiles it with Zig 0.17, which takes a few minutes. It needs a
recent stable Rust, git, network access and about 0.7 GB of disk space under `target/`.
{{< /tab >}}
{{< /tabs >}}

The README's [Install](https://github.com/romnn/ghost-shot#install) section lists the platforms the
prebuilt binaries run on. They need no fonts or libraries installed.

Check that it runs, then make an empty directory for the next steps:

```bash
ghost-shot --version
mkdir shots && cd shots
```

## 2. Render lines of text

Write a short build report with colors, styles and two symbols:

```bash
printf '\e[32m✔\e[0m build  \e[2m12.4s\e[0m\n' > status.ansi
printf '\e[32m✔\e[0m test   \e[2m48 passed\e[0m\n' >> status.ansi
printf '\e[31m✘\e[0m lint   \e[1;33m2 warnings\e[0m\n' >> status.ansi
```

Render it:

{{< command "ghost-shot status.ansi -o status.png" >}}

Output that only writes lines of text needs no size. The screen is as wide as the widest line, here
19 columns, and has a row per line, here 3. [How the size is
found]({{< ref "running-commands.md#how-the-size-is-found" >}}) lists what counts as lines of text.

## 3. Render a recorded full screen

A full-screen program moves the cursor, and its output only looks right at the size it was
recorded at. Write a small screen that places its text by position:

```bash
printf '\e[2J\e[1;1H\e[7m Files \e[0m\e[1;30H\e[1mpreview\e[0m' > screen.ansi
printf '\e[3;3Ha.txt\e[4;3Hb.txt\e[3;30Hhello' >> screen.ansi
printf '\e[10;1H\e[2m q quit\e[0m' >> screen.ansi
```

Without `--size`, `ghost-shot` refuses it instead of guessing:

```bash
ghost-shot screen.ansi -o screen.png
# ghost-shot: the output does more than write lines of text, such as moving the cursor or showing
# images, so it only looks right at the size it was recorded at; give that size with --size
```

Give it the size it was made for:

{{< command "ghost-shot screen.ansi --size 60x10 -o screen.png" >}}

## 4. Capture a command's output

`--execute`, or `-x`, runs a command in a terminal and captures what it writes, here the listing of
the files made so far:

{{< command `ghost-shot -x "ls -l" -o ls.png` >}}

The command must end within 30 seconds, and its output is then measured as a file's is.
[Capturing a running command]({{< ref "running-commands.md" >}}) covers what the command sees,
and what to change for one that opens a pager or never ends.

## 5. Capture a full-screen program

A program that keeps running, such as a pager or a TUI, needs `--size`. `ghost-shot` then takes the
screen once it has held still for half a second, and stops the program. Here `less` shows the
report from step 2 with its colors:

{{< command `ghost-shot -x "less -R status.ansi" --size 40x6 -o less.png` >}}

To press keys before the screen is taken, or to take several images in one run, write a
[scenario]({{< ref "scenarios.md" >}}).

## 6. Make a dark and a light image

Repeat `--theme` with a variant name before each theme. The first theme goes to `-o`, every other
to the same name with its variant added. ghost-shot's own theme, `default`, which the images so far
were drawn in, has a dark and a light variant, picked by that name:

```bash
ghost-shot status.ansi -o status.png --theme dark=default --theme light=default
# Writes status.png and status-light.png
```

Any theme from Ghostty's collection or a theme file of your own works the same way, such as
`--theme dark=Nord --theme light="Catppuccin Latte"`.

A `<picture>` in a README shows the light image to readers with a light color scheme, and the first
image to everyone else:

```html {title="README.md"}
<picture>
    <source media="(prefers-color-scheme: light)" srcset="status-light.png" />
    <img alt="a build report: build and test passed, lint has two warnings" src="status.png" />
</picture>
```

[Themes]({{< ref "themes.md" >}}) covers the theme names, how files are named, and writing a theme
of your own.

## 7. Put it in a window

freeze's window flags draw a window around the screen. Ghost Shot adds a transparent margin
around the window so the shadow can fade out.

```bash
ghost-shot status.ansi -o status-window.png --window --border.radius 8 \
    --shadow.blur 12 --shadow.y 6 --shadow.color '#00000066'
```

`-c full` gives freeze's full look in one flag. A [configuration file]({{< ref "configuration.md" >}})
keeps a look for every screenshot of a project.

## Next steps

- The README's [option list](https://github.com/romnn/ghost-shot#example) names every flag, and
  `ghost-shot --help` describes each.
- [Troubleshooting]({{< ref "troubleshooting.md" >}}) explains each error message and its fix.
