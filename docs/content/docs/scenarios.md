---
title: Writing scenarios
description: The scenario file format, what each step does, when the screen counts as settled, where shots are written, and a worked example that drives less.
weight: 3
---

# Writing scenarios

A scenario drives a program that `ghost-shot` runs: it waits for text, presses keys and takes shots,
one image each. This page describes each step exactly, then walks through an example.

A scenario needs both `--execute` and `--size`:

{{< command `ghost-shot -x "less ARCHITECTURE.md" --size 100x24 --scenario less.scenario -o docs/less.png` >}}

## The file format

A scenario is a text file with one step per line:

```bash {title="less.scenario"}
# Wait until less shows the file.
wait "# Architecture"
type "/## Determinism"
key enter
shot search
```

- **Steps** start with their name, followed by their arguments, separated by spaces.
- **Comments** start with `#` outside a string and run to the end of the line. Blank lines are
  skipped.
- **Strings** are in double quotes and take the escapes `\e` (escape), `\r`, `\n`, `\t`, `\\`,
  `\"` and `\xNN` for any byte in hexadecimal.

A line that does not parse stops the run before the program starts. The error names the file and
the line, here one with `key "q"` on line 3:

```text
ghost-shot: scenario less.scenario: line 3: key takes key names, not strings
```

## The steps

### wait "TEXT"

Waits until one row of the screen contains the text.

- The text must be on a single row. Text that wraps onto the next row never matches.
- Empty cells count as spaces, and a wide character counts once, so the text matches as the screen
  shows it.
- The screen is the one a viewer sees: while the program holds a synchronized update open, `wait`
  looks at the screen from before it.
- `wait` returns as soon as the text shows, while the rest of the screen may still be drawing. A
  `shot` after it settles first, so this only matters for the next key.

It fails when the command ends before the text shows, or when the timeout passes.

### type "TEXT"

Sends the text as if it were typed, without waiting for the program to read it. The text must be
UTF-8; use `send` for other bytes.

```bash
type "/error"
```

### key NAME...

Presses one or more keys, one after the other:

```bash
key down down enter
key ctrl+c
```

Each key is encoded for the keyboard mode the program has turned on at that moment, such as
application cursor keys or the kitty keyboard protocol. After each key, `ghost-shot` reads what the
program has already written in answer, so a key that changes the mode is honored by the next one.

A key is one of these names:

- **A letter or digit,** such as `q`, `G` or `5`. An upper-case letter is pressed with Shift.
- **Any other single printable character,** such as `/` or `?`, typed as that character. `#` and
  `"` start a comment and a string, so type them with `type`.
- **`up`, `down`, `left`, `right`, `home`, `end`, `pageup`, `pagedown`, `insert`, `delete`.**
- **`enter`** (or `return`), **`tab`**, **`esc`** (or `escape`), **`backspace`**, **`space`**.
- **`f1` to `f12`.**

`ctrl+`, `alt+` and `shift+` before a name hold that modifier, and combine, as in `ctrl+alt+x` or
`shift+tab`.

### settle

Waits until the screen settles:

- the screen shows something, such as text, a colored cell or an image;
- it has not changed for 500 ms, counted from the start of the step at the earliest;
- no synchronized update is open.

The screen also counts as settled once the command has ended and exited successfully. Counting from
the start of the step gives a key sent just before it time to show.

Use `settle` between keys when the next key needs the screen the previous one leads to, and no text
marks that screen for a `wait`.

### send "BYTES"

Sends bytes as they are, without encoding them for the keyboard mode. It sends what no key name
covers, such as a mouse click in the SGR mouse encoding, here at column 32 and row 12:

```bash
send "\e[<0;32;12M\e[<0;32;12m"
```

The program only reads mouse reports once it has turned mouse reporting on.

### sleep DURATION

Waits for a time, such as `200ms`, `2s` or `1m30s`, while the program keeps running and its queries
keep being answered. A sleep that would pass the timeout fails at once.

Prefer `wait` and `settle`, which finish as soon as the screen is ready. `sleep` suits an animation
of a known length.

### shot NAME

Settles, as `settle` does, then takes the screen as the image `NAME`.

- **Where it goes:** next to `-o`, with its extension. With `-o docs/less.png`, `shot search`
  writes `docs/search.png`; with `-o docs/less.svg`, it writes `docs/search.svg`.
- **Several themes:** every theme after the first adds its variant to the name, so
  `--theme dark=… --theme light=…` writes `docs/search.png` and `docs/search-light.png`.
- **Names** are letters, digits, `-` and `_`, and two shots cannot share a name in any case.

With a scenario, only the shots are written, and `-o` itself is not. The images are drawn once the
program is done, and written only when all of them have been drawn, so a run that fails writes no
image.

## Without a scenario

`--size` without a scenario takes one image: the screen once it settles, written to `-o`.

## After the last step

What happens to the program at the end depends on the last step:

- **A shot:** the program is stopped right away.
- **Any other step,** such as `key q` after the last shot: the program gets up to one second to act
  on it and exit, and is stopped after that. If it exits with an error in that second, the run
  fails.

## A worked example: searching in less

This scenario opens `ARCHITECTURE.md` from a checkout of `ghost-shot` in `less`, searches for a
heading and takes it, then jumps to the end and takes that:

```bash {title="less.scenario"}
# Wait until less shows the file.
wait "# Architecture"

# Search for a heading, which less then shows on the first line.
type "/## Determinism"
key enter
shot search

# Jump to the end of the file.
key G
shot end

# Quit, so less exits on its own.
key q
```

Run it at 100 columns and 24 rows, in a dark and a light theme:

```bash
ghost-shot -x "less ARCHITECTURE.md" --size 100x24 --scenario less.scenario \
    -o docs/less.png --theme dark="GitHub Dark" --theme light="GitHub Light Default"
```

It writes four images in a few seconds:

- **`docs/search.png` and `docs/search-light.png`:** the "Determinism" heading on the first row,
  with the match highlighted.
- **`docs/end.png` and `docs/end-light.png`:** the end of the file, with `(END)` on the last row.

## Writing your own

Build a scenario up one step at a time:

1. **Start with a wait** for text that shows the program is ready, such as a title or a column
   header. A key sent earlier is encoded before the program has turned on its keyboard mode.
2. **Add a shot** right after it, and run the scenario. The image shows what the program drew at
   that point.
3. **Add the keys** that lead to the next screen, then a `wait` for text on that screen, then the
   next shot.
4. **End with the key that quits,** when the program has one, so it exits on its own.

When a step fails, a lower `--timeout`, such as `--timeout 5s`, makes it fail sooner while you
work on it. A `wait` that never matches usually looks for text that wraps or is spaced differently
on screen; a shot taken just before it shows the screen it waited on.
