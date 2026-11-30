# 9. A running command is captured from the live terminal

**Status:** accepted · **Date:** 2026-11-30

## Context

A command in a terminal is a conversation: it sees the terminal's size in cells and pixels, asks
for attributes, colors and modes, and draws in answer to what it hears.
Replaying its output into another terminal later, at other cell sizes or colors, can draw a frame
the command never drew.
A command that only prints, such as a report, wants no particular width, while a full-screen
program draws for the size it is given.

## Decision

With `--size`, ghost-shot runs the command in a pseudo-terminal of that size and captures the live
terminal at each shot: once the screen has shown something, has held still for 500 ms and no
synchronized update is open, or once the output has ended.
Each theme variant is captured by setting its colors on the live terminal for the snapshot, so
every variant of a running command draws cells of the first's size.
Without `--size`, the command runs in a terminal as wide as any guess, must end within the timeout,
and its output is measured and replayed as a file's is, so only lines of text qualify.
libghostty-vt answers queries; ghost-shot supplies only the size, the color scheme of the first
theme and the terminfo name of `TERM`.
The command is split into words and run without a shell.

## Consequences

A scenario needs `--size`, and so does a full-screen program.
Variants of a running command cannot change the font, its size or the line height.
A command whose output keeps changing never settles and fails at the timeout.
On Windows, the pseudo-console adds sequences of its own, so a command without `--size` there
fails unless its output still reads as lines.

## References

- `crates/ghost-shot/src/session.rs`, `crates/ghost-shot/src/pty.rs`,
  `crates/ghost-shot/src/scenario.rs`
- [The original design document](https://github.com/romnn/ghost-shot/blob/7502ac533a3665b3dd8e720fb2de61be58a9352e/DESIGN.md) §7 and §8
