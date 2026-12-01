---
title: Troubleshooting
description: The error messages ghost-shot prints, grouped by what you were doing, what each means and how to fix it, and what to check when an image looks wrong.
weight: 8
---

# Troubleshooting

When `ghost-shot` cannot make every image, it prints one line starting with `ghost-shot:`, exits
with status 1 and writes no image at all. A mistake on the command line itself, such as a missing
value, starts with `error:` instead and exits with status 2.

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

With `--size`, a shot waits for the screen to show something and then hold still for 500 ms. The
screen either kept changing, such as with a spinner, a clock or a progress bar, or stayed blank.

Wait in a scenario until the animation is over, such as with `wait` for the text that follows it.
A program that redraws a clock every second cannot be taken while it runs. Turn the clock off in the
program, if it has an option for that.

### The command did not show a text

```text
ghost-shot: the command did not show "Services" within the 30s timeout
```

A scenario's `wait` never found the text on one row of the screen. The text may be spelled or spaced
differently on screen, wrap across two rows, or be cut off by a narrower `--size`. A `shot` just
before the `wait` shows the screen it looked at.

### Sleeping would pass the timeout

```text
ghost-shot: sleeping 5s would pass the 3s timeout
```

A scenario's `sleep` is longer than the time left. Shorten it, or raise `--timeout`.

## A command fails or ends early

### The command failed

```text
ghost-shot: the command failed, Exited with code 1
```

The command exited with an error. `ghost-shot` takes no image of a failed command, even one that
printed what you wanted first.

If the command fails on purpose, as `diff` does when the files differ, ignore its exit code in a
shell: `-x "sh -c 'diff --color=always -u old new; true'"`.

### The command ended before the screen showed a text

```text
ghost-shot: the command ended before the screen showed "Services"
```

The command exited successfully while a `wait` still looked for its text. Check that the command
runs as you expect, with its directory and environment, by running it with a shot instead of the
`wait`.

### The command ended within a synchronized update

```text
ghost-shot: the command ended within a synchronized update it never drew
```

The program began a synchronized update, in which a terminal shows nothing until it ends, and
exited before ending it. A terminal would never have shown that last frame. This points to a
program that crashed or was interrupted while drawing.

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

An image, a screen or a kitty graphics image may have at most 33,554,432 pixels, about 5800 by
5800:

```text
ghost-shot: a screen of 900x900 cells is more pixels than ghost-shot draws
ghost-shot: the image would be 17080 by 20480 pixels, more than ghost-shot draws
ghost-shot: the kitty images are more pixels than ghost-shot draws
```

Make the screen smaller with `--size`, or the cells with `--font.size` or `--scale`. With the
defaults, a cell is 17 by 34 pixels.

```text
ghost-shot: the shots are more than ghost-shot keeps until it draws them; take fewer
```

A scenario's shots are kept until the program is done. Split a scenario with many large shots into
several runs.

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
ghost-shot: there is no built-in font family nosuch; they are geist-mono, jetbrains-mono, ibm-plex-mono, source-code-pro
ghost-shot: styles.ansi is not a font file
ghost-shot: DejaVuSansMono.ttf is a second regular face
ghost-shot: --font takes at most four font files: regular, bold, italic and bold italic
```

- **No family:** `--font` took the value as a family name, since it is a single value without a
  font file of that name. Check the spelling, or give the file's path.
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
[Themes]({{< ref "themes.md#picking-a-theme" >}}) says where to find the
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

The directory of `-o` does not exist. `ghost-shot` creates no directories, so create it first.

## The image looks wrong

These come without an error:

- **Lines break in odd places.** The output was recorded at another width than `--size` gives. Use
  the size it was recorded at.
- **The image is thousands of pixels wide.** A command without `--size` filled its 1000-column
  terminal. Give `--size`.
- **The shadow does not show.** The shadow is drawn inside the image. Give a margin, such as
  `--margin 30`.
- **Gray text is hard to read in a light image.** The output uses palette colors that Ghostty's
  themes leave at dark defaults. Set them in a
  [theme file]({{< ref "themes.md#changing-a-built-in-theme" >}}).
- **A light image shows a program's dark colors.** A running command sees the first theme only. Run
  `ghost-shot` once per theme.
- **Text looks different from your terminal.** `ghost-shot` draws with its own fonts, Geist Mono by
  default. Pick another with `--font`.
- **The image is too large or too small.** `--scale` sets the pixels per point, 2 by default, and
  `--font.size` the text's size, 14 points by default.
