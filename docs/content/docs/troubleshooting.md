---
title: Troubleshooting
description: The error messages ghost-shot prints, grouped by what you were doing, what each means and how to fix it, and what to check when an image looks wrong.
weight: 8
---

# Troubleshooting

When `ghost-shot` fails, it prints an error starting with `ghost-shot:`, sometimes over several
lines, and exits with status 1. A mistake on the command line itself, such as a missing value,
starts with `error:` instead and exits with status 2.

A failure while reading the input, running the command or drawing writes no image. The images are
written one after another once all of them are drawn, so only a failed write, such as to a name that
is a directory, can leave the images before it written.

Search this page for the start of the message. The sections follow what you were doing.

## A capture runs out of time

`--timeout`, 30 seconds by default, bounds a whole `--execute` run. Each message names what the
command had not done when the time ran out.

### The command did not end

```text
ghost-shot: give --size to capture a program that keeps running: the command did not end within the 30s timeout
```

Without `--size`, `ghost-shot` waits for the command to end. It is still running, for one of these
reasons:

- **It keeps running,** as a server, a pager or a TUI does. Give `--size`, so the screen is taken
  once it holds still.
- **It opened a pager.** Turn the pager off, such as with `git --no-pager` or `--env PAGER=cat`.
- **It waits for input.** Give `--size` and a [scenario]({{< ref "scenarios.md" >}}) that types the
  answer.
- **A process it started in the background** still holds the terminal open. End it in the command,
  or give `--size`.
- **It needs more time.** Raise the timeout, such as `--timeout 2m`.

### The command did not settle

```text
ghost-shot: the command did not settle within the 30s timeout
```

With `--size`, a shot waits for the screen to show something and then hold still for 500 ms. Two
kinds of screen never do:

- **A screen that changes more often than every 500 ms,** such as a spinner or a progress bar. A
  clock that redraws once a second still settles between its updates. Wait in a scenario until the
  animation is over, such as with `wait` for the text that follows it.
- **A blank screen while the command keeps running.** A command that exits successfully is taken
  even when its screen is blank, but one that stays blank and keeps running never settles. Check
  that the command draws anything at this `--size` and with its environment.

### The command did not show a text

```text
ghost-shot: the command did not show "Services" within the 30s timeout; its screen showed:
Starting up
Service  Ready
```

A scenario's `wait` never found the text on one row of the screen, whose text at the timeout follows
the message, without its blank rows. The text may be spelled or spaced differently on screen, wrap
across two rows, or be cut off by a narrower `--size`.

### Sleeping would pass the timeout

```text
ghost-shot: sleeping 5s would pass the 3s timeout
```

A scenario's `sleep` is longer than the time left. Shorten it, or raise `--timeout`.

## A command fails or ends early

### The command failed

```text
ghost-shot: the command failed, Exited with code 2; its screen showed:
ls: cannot access '/no-such-directory': No such file or directory
```

The command exited with an error, and the text on its screen follows the message. `ghost-shot` takes
no image of a failed command, even one that printed what you wanted first.

Some commands report a finding with a status of their own. `diff` exits with 1 when the files
differ and with 2 when it fails, such as on a missing file. Accept only the status you expect in a
shell, so a real failure still fails the capture:

```bash
printf 'red\ngreen\nblue\n' > old.txt
printf 'red\nyellow\nblue\n' > new.txt
ghost-shot -x "sh -c 'diff --color=always -u old.txt new.txt; [ \$? -le 1 ]'" -o diff.png
```

### The command ended before the screen showed a text

```text
ghost-shot: the command ended before the screen showed "Services"
```

The command exited successfully while a `wait` still looked for its text. The text its screen showed
at the end follows the message. Check that the command runs as you expect, with its directory and
environment.

### The command ended within a synchronized update

```text
ghost-shot: the command ended within a synchronized update it never drew
```

The program began a synchronized update, in which a terminal shows nothing until it ends, and
exited before ending it, even if it exited successfully. A terminal would never have shown that
last frame. This points to a program that crashed or was interrupted while drawing.

### The command could not be started

```text
ghost-shot: failed to run nosuchprog: Unable to spawn nosuchprog because:
No viable candidates found in PATH "..."
```

The program is not on `PATH`. Give its full path, or a path relative to the directory the command
runs in, such as `./report.sh`.

```text
ghost-shot: --execute "echo 'unterminated" does not split into words: missing closing quote
ghost-shot: --cwd build is not a directory
```

The command line given to `-x` has an unclosed quote, or `--cwd` names no directory.

### The command changed the terminal's size

```text
ghost-shot: the command changed the terminal's size, which a screenshot cannot follow
```

The program switched the terminal to another size, such as 132 columns. Run it at the size it
switches to.

### The command wrote too much

```text
ghost-shot: the command wrote more than 16777216 bytes
```

Without `--size`, `ghost-shot` keeps at most 16 MiB of output. Limit the output in the command, or
give `--size` to take only the screen.

```text
ghost-shot: the command stopped reading its input
```

A scenario sent more keys and text than the program read. Wait for the program between keys, such
as with `wait` or `settle`.

## Output without a size

These come from a file, or a command without `--size`, whose size `ghost-shot` measures.

### The output does more than write lines of text

```text
ghost-shot: the output does more than write lines of text, such as moving the cursor or showing images, so it only looks right at the size it was recorded at; give that size with --size
```

The output contains something other than text, colors, styles, links and erasing to the end of the
line, such as a cursor movement, a screen clear or an image. Give the size the output was recorded
at with `--size`.

When a command prints this, it often opened a pager or a full-screen view. Turn the pager off, or
capture the program [with `--size`]({{< ref "running-commands.md#with-or-without-size" >}}).

### The output is not UTF-8

```text
ghost-shot: the output is not UTF-8, so its size cannot be guessed; give it with --size
```

Give the size with `--size`, or convert the file to UTF-8, such as with `iconv`.

### The output is too long or too wide

```text
ghost-shot: the output is more than 1000 columns or lines; give its size with --size
```

A size guess is at most 1000 columns and 1000 lines. Cut the output down, such as with `head`, or
give `--size` to draw the screen as it ends.

### The input is empty

```text
ghost-shot: the input is empty; give a screen size with --size to render a blank one
```

The file, or the command's output, has nothing in it. Check the file or the command, or give
`--size` to draw a blank screen.

```text
ghost-shot: the input is longer than 16777216 bytes
```

A file or standard input is limited to 16 MiB.

## Images that are too large

`ghost-shot` draws at most 33,554,432 pixels, about 5800 by 5800, at each of these points.

```text
ghost-shot: a screen of 900x900 cells is more pixels than ghost-shot draws
```

A file, or a command run without `--size`, is laid out on a screen of its size in cells times the
cell size in pixels, 17 by 34 with the defaults. That screen is checked before `--width` and
`--height` crop it, so cropping does not help. Use a smaller `--size`, `--font.size` or `--scale`.

```text
ghost-shot: the image would be 15380 by 30680 pixels, more than ghost-shot draws
```

The finished image, with its padding, margin and window, is too large. A command run with `--size`
skips the check a replayed screen gets before cropping, so `--width` and `--height` can crop a large
screen until the image fits. Its terminal still has limits of its own: the terminal's size in
pixels, cells times cell size, must fit what a terminal reports (65,535 pixels across and down).

```text
ghost-shot: the kitty images are more pixels than ghost-shot draws
```

The kitty graphics images on one screen are counted together, each distinct image once, at the
size the program sent it in. `--scale` and `--size` do not shrink them. Have the program send
smaller images.

```text
ghost-shot: the shots are more than ghost-shot keeps until it draws them; take fewer
```

A scenario's shots are kept until the program is done: their distinct kitty images share the same
budget, and their cells, counted for every shot and theme, may number at most 2,000,000. Split a
scenario with many large shots into several runs.

```text
ghost-shot: a terminal of 1000x1000 cells of 134x269 pixels is more pixels than a terminal reports
```

A terminal reports its size in pixels as at most 65,535 in each direction. Lower `--scale` or the
font size for a terminal this large.

## Fonts

### No font has a glyph

```text
ghost-shot: no font has a glyph for ["中", "文"]; add a font that has with --font.fallback, or draw blanks with --allow-missing-glyphs
```

The built-in fonts lack these characters. Add a font that has them with `--font.fallback`, or draw
them as blanks with `--allow-missing-glyphs`.
[Fonts and missing characters]({{< ref "fonts.md#when-a-character-has-no-glyph" >}}) shows both.

### A font cannot be used

```text
ghost-shot: failed to read nosuch: No such file or directory (os error 2)
ghost-shot: there is no built-in font family nosuch; they are geist-mono, jetbrains-mono, ibm-plex-mono, source-code-pro
ghost-shot: status.ansi is not a font file
ghost-shot: DejaVuSansMono.ttf is a second regular face
ghost-shot: --font takes at most four font files: regular, bold, italic and bold italic
```

- **Failed to read:** `--font` reads a value that is not a built-in family's name as a file, so a
  misspelled family name is a missing file. Check the spelling, or give the file's path.
- **No family:** `--font.family`, or a config's `font.family`, names no built-in family.
- **Not a font file:** the file is not a TrueType or OpenType font.
- **A second face:** two files have the same weight and style. Give one file per face: regular,
  bold, italic and bold italic.

```text
ghost-shot: the font has neither an `M` nor a space to measure its cells by
ghost-shot: the font size and line height give cells smaller than a pixel
```

The first font is not a text font, or `--font.size` and `--line-height` are too small.

## Themes

### A theme cannot be found

```text
ghost-shot: catppuccin latte is neither a built-in theme nor a theme file that can be read: No such file or directory (os error 2)
```

Theme names are exact, upper and lower case included: `"Catppuccin Latte"`.
[Themes]({{< ref "themes.md#finding-a-themes-name" >}}) says where to find the
names.

### A theme file has a wrong line

```text
ghost-shot: theme file my.theme: line 2: bold-color is not a theme color ghost-shot knows
ghost-shot: theme file my.theme: line 1: invalid value
```

A theme file takes `background`, `foreground` and `palette = N=COLOR` with `N` from 0 to 255. An
invalid value is a color Ghostty cannot read or a palette index out of range.

### Theme variants

```text
ghost-shot: theme Catppuccin Latte needs a variant name, as in `light=Catppuccin Latte`, since only the first theme is written to --output
ghost-shot: two theme variants are named Dark
ghost-shot: two shots or variants would write a.png
```

Every theme after the first needs its own variant name, and the files they write must differ in
more than case.

```text
ghost-shot: theme variants of a running command must draw cells of one size, so they cannot change the font, its size or the line height
```

The variants of a command run with `--execute` share one terminal. Move font options out of
`variants` in the config, or run once per theme.

```text
ghost-shot: the theme `default` has a dark and a light variant, so it needs the variant name dark or light, not day
```

`default` takes the variant its name says, so name its variants `dark` and `light`, such as
`--theme dark=default --theme light=default`.

## Configs and options

```text
ghost-shot: config docs.json is not ghost-shot's or freeze's JSON: unknown field `border_radius`, ...
ghost-shot: config docs.json: shadow.blur: expected a number from 0 to 50, not 99
ghost-shot: config docs.json: variants.light sets a theme or variants, which only the top level sets
ghost-shot: config docs.json: variants.A is given twice
ghost-shot: the config's variants.lihgt is not the name of a theme variant
```

The config has an unknown key, a value out of range, or a variant that is set twice, sets a theme,
or matches no theme variant. The message names the key.
[Configuration files]({{< ref "configuration.md" >}}) lists the keys and their values.

```text
ghost-shot: failed to read /home/me/.config/ghost-shot/user.json: No such file or directory (os error 2)
```

`-c user` reads your own config, which does not exist yet. Create it, or give another config.

### Mistakes on the command line

```text
error: invalid value '2000x10' for '--size <COLSxROWS>': expected COLSxROWS, each from 1 to 1000, such as 80x24, not 2000x10
error: the following required arguments were not provided:
  --size <COLSxROWS>
```

A flag's value is out of range, or a flag needs another one, as `--scenario` needs `--execute` and
`--size`. `ghost-shot --help` describes each flag.

## Scenarios

A scenario that does not parse stops before the program starts, and the message names the line:

```text
ghost-shot: scenario docs.scenario: line 4: press is not a scenario command, or takes no arguments
```

What to change for each message after the line number:

- **`X is not a scenario command, or takes no arguments`:** use `wait`, `type`, `key`, `settle`,
  `send`, `sleep` or `shot`, and give `settle` no arguments.
- **`a line starts with a command, not a string`:** put the step's name before the string.
- **`wait takes one string in double quotes`:** quote the text, as in `wait "Services"`.
- **`key takes key names, not strings`:** name keys without quotes, or use `type "…"` for text.
- **`X is not a key ghost-shot knows`:** use a [key name]({{< ref "scenarios.md#key-name" >}}).
- **`shot "X" is not letters, digits, ...`:** name shots with letters, digits, `-` and `_` only.
- **`a string has no closing quote`:** close the string with `"`.
- **`\q is not an escape`:** use `\e`, `\r`, `\n`, `\t`, `\\`, `\"` or `\xNN`.
- **`type takes text; send takes bytes`:** send bytes that are not UTF-8 with `send`.
- **`expected a duration such as 200ms or 2s, not X`:** write the duration with its unit.

## Writing the image

```text
ghost-shot: failed to write docs/shots/less.png: No such file or directory (os error 2)
```

The directory of `-o` does not exist, or the name is taken by a directory. `ghost-shot` creates no
directories, so create a missing one first; when a directory already has the image's name, choose
another `-o`.

Images are written one after another, so the images before the one that failed are already
written, such as `status.png` when `status-light.png` is a directory:

```text
ghost-shot: failed to write status-light.png: Is a directory (os error 21)
```

## The image looks wrong

These come without an error:

- **Lines break in odd places.** The output was recorded at another width than `--size` gives. Use
  the size it was recorded at.
- **The image is thousands of pixels wide.** A command without `--size` filled its 1000-column
  terminal. Give `--size`.
- **The shadow is cut off.** Remove `--margin` or the config's `margin` to fit the shadow
  automatically. The CLI warns when an explicit margin is too small.
- **Gray text is hard to read in a light image.** The output uses palette colors that Ghostty's
  themes leave at dark defaults. Set them in a
  [theme file]({{< ref "themes.md#changing-a-built-in-theme" >}}).
- **A light image shows a program's dark colors.** A running command sees the first theme only. Run
  `ghost-shot` once per theme.
- **Text looks different from your terminal.** `ghost-shot` draws with its own fonts, Geist Mono by
  default. Pick another with `--font`.
- **The image is too large or too small.** `--scale` sets the pixels per point, 2 by default, and
  `--font.size` the text's size, 14 points by default.
