---
title: Capturing a running command
description: How ghost-shot runs a command, what the command sees, how the image's size is found, when the screen is taken, and why a capture hangs or fails.
weight: 2
---

# Capturing a running command

`--execute`, or `-x`, runs a command in a terminal that Ghostty's terminal core emulates, and
captures what it draws. This page covers what the command sees, when the image is taken, and what
to change when a capture hangs or fails.

The README's [Run a command](https://github.com/romnn/ghost-shot#run-a-command) section shows the
short version.

## With or without --size

`--size` decides how the command is captured:

- **Without `--size`,** the command runs to its end, and everything it wrote is measured and drawn
  as a file's output is. This suits commands that print lines and exit, such as a report, a log or
  `--help`.
- **With `--size`,** the command runs in a terminal of that many columns and rows, and the image is
  the screen once it holds still. This suits programs that keep running or draw a full screen, such
  as a pager, a TUI or a progress display.

Run in a git repository with a `README.md`:

```bash
# A report that prints lines and ends
ghost-shot -x "git --no-pager log --oneline -5" -o log.png

# A program that keeps running, taken once its screen holds still
ghost-shot -x "less README.md" --size 100x30 -o less.png
```

A [scenario]({{< ref "scenarios.md" >}}) drives the program before the screen is taken, and needs
`--size` too.

## How the command is run

The command is split into words as a shell splits them, with quotes and backslashes, but it is run
without a shell. Pipes, redirects, variables and globs are passed to the program as plain text:

```bash
ghost-shot -x 'echo $HOME *.png' -o home.png
# The image shows: $HOME *.png
```

Shell syntax needs a shell of its own:

```bash
ghost-shot -x "sh -c 'ls --color=always | head -20'" -o ls.png
```

The command runs in the current directory, or in the one `--cwd` names. It inherits the
environment `ghost-shot` runs in, with two variables set:

- **`TERM`** is `xterm-256color`.
- **`COLORTERM`** is `truecolor`.

`--env NAME=VALUE` sets another variable or replaces one of these, and can be repeated.

The same `ghost-shot` binary, given the same output, options and files, writes the same bytes. The
command's own output is yours to pin: one that prints the time, random data or details of the
machine prints something else on the next run. Pin what it reads from the environment, such as the
time zone and the language, here for the times and month names `ls -l` prints:

```bash
ghost-shot -x "ls -l" --env TZ=UTC --env LC_ALL=C -o ls.png
```

## What the command sees

The command's output and input are a terminal, so it behaves as it does for you: most programs
color their output and draw their full interface without extra flags.

### The terminal's size

With `--size`, the terminal has that many columns and rows. Without it, the terminal is 1000
columns wide and 24 rows high, wide enough that no line wraps before it is measured.

A program that fills the terminal's width, such as one that right-aligns text, draws a rule or
draws a progress bar, therefore fills 1000 columns and gives an image about 17,000 pixels wide.
Give such a program `--size`.

### The size in pixels

The terminal also reports its size in pixels, which programs use to size images they show. A cell
is 17 by 34 pixels with the defaults: Geist Mono at 14 points, a line height of 1.2 and 2 pixels per
point. `--font`, `--font.size`, `--line-height` and `--scale` change it.

### Answers to its queries

Programs ask the terminal for the cursor's position, its size, its modes and its colors, and wait
for the answer. `ghost-shot` answers these as Ghostty does, including two answers of its own:

- **The color scheme** is dark or light by the first image's background, as Ghostty decides it.
  That is the background its options resolve to: its theme's, unless a config or `--background`
  sets one.
- **The terminal's name** is the value of `TERM`, so `--env TERM=xterm-ghostty` reports Ghostty's
  own name. The program then needs that name's terminfo entry installed.

### Several themes

Several themes, from repeated `--theme` options or a config's `theme` object, still run the command
once. It sees the first image's colors throughout, and answers the color queries above for that
image only. What the other images get depends on `--size`:

- **Without `--size`,** the command's output is replayed once per image, in a terminal of that
  image's colors and cell size. An image may therefore use another font, font size or line height.
- **With `--size`,** each image recolors the one live screen. Every image must have cells of the
  same size in pixels, so a variant can change the font only to one with the same cell size, such
  as `jetbrains-mono` in place of the default `geist-mono`.

A program that picks its colors from the terminal's background, such as one that switches to a
light palette on a light background, draws for the first image in every image. Capture it once per
theme instead, with one run each.

## How the size is found

A file, and a command without `--size`, are drawn at the size their output needs:

- **Columns:** as far as the cursor reaches on any line. Ghostty measures it, so a wide character,
  such as a CJK one, counts as two columns.
- **Rows:** one per line. A line feed at the very end adds no row.

Only output that writes lines of text gets a size this way. It may contain:

- printable characters, tabs, carriage returns, backspaces and bells;
- colors and styles, such as `\e[1;31m`;
- links, written as `\e]8;;https://example.com\e\\`;
- erasing to the end of the line, `\e[K`, while no background color is set;
- questions to the terminal, such as for its background color or the cursor's position;
- selecting the ASCII characters, `\e(B`, which `tput sgr0` does before it resets the style.

Anything else only looks right at the size it was recorded at, and `ghost-shot` refuses it without
`--size`. That covers moving the cursor, clearing the screen, the alternate screen, keypad and
mouse modes, images, and erasing in a background color.

The output must also be UTF-8, and at most 1000 columns wide and 1000 lines long. An empty output
has no size: `--size` draws it as a blank screen.

## When the image is taken

Without `--size`, the image is taken once the output has ended: when the command and every process
that shares its terminal have exited. A background process that keeps the terminal open keeps the
capture going until the timeout.

With `--size`, the screen is taken once it settles. It settles at whichever comes first:

- the screen shows something, such as text, a colored cell or an image, and has not changed for
  500 ms, with no synchronized update open;
- the command has ended and exited successfully, even with a blank screen.

The command is then stopped. Some screens never settle, and the capture fails at the timeout:

- **A screen that changes more often than every 500 ms,** such as a spinner. A clock that redraws
  once a second settles between its updates.
- **A blank screen while the command keeps running.**

A command that ends inside a synchronized update it never finished fails at once, even when it
exits successfully, since a terminal would never have shown that frame.

In both cases the command must exit successfully if it exits. A command that exits with an error
fails the capture, even after it drew what you wanted.

## Timeouts

`--timeout` bounds the whole capture: starting the command, its output, every scenario step and the
settling before each image. It is 30 seconds by default, and takes durations such as `500ms`,
`45s`, `2m` or `1m30s`:

```bash
ghost-shot -x "./slow-report.sh" --timeout 5m -o report.png
```

Each way of running out of time names what the command did not do, such as end, settle or show a
text. [Troubleshooting]({{< ref "troubleshooting.md#a-capture-runs-out-of-time" >}}) lists them.

## Why a capture hangs or fails

These are the usual causes, and what to change:

- **A pager opens.** git, man and other tools page long output, and the pager waits for a key.
  Turn it off with the tool's own flag, such as `git --no-pager`, or with `--env PAGER=cat`.
  Without `--size`, the pager's setup sequences also make the output more than lines of text.
- **The program waits for input.** Nothing is typed unless a scenario types it. Give `--size` and
  a [scenario]({{< ref "scenarios.md" >}}) that answers the prompt.
- **The program keeps running,** such as a server or a watch mode. Give `--size`, so the screen is
  taken once it holds still.
- **The program fills the width.** Without `--size`, it draws 1000 columns. Give `--size`.
- **The command exits with an error on purpose,** as `diff` does with status 1 when the files
  differ. Accept that status in a shell, and keep failing on any other, such as 2 for a missing
  file. [Troubleshooting]({{< ref "troubleshooting.md#the-command-failed" >}}) shows it.
- **The command writes nothing.** Without `--size`, there is nothing to measure. Give `--size` to
  take the blank screen, or check why the command is silent.
- **The program resizes the terminal,** such as by switching to 132 columns. A screenshot has one
  size, so this fails; run the program at the size it switches to.

On Windows, the pseudo-console adds escape sequences of its own, so a command without `--size`
fails there unless its output still reads as lines of text.
