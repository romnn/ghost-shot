# 3. ghost-shot renders terminals only: no code files, syntax highlighting or interactive TUI

**Status:** accepted · **Date:** 2026-11-30

## Context

ghost-shot replaces [freeze](https://github.com/charmbracelet/freeze) for screenshots of terminal
output, where freeze drops styles, ignores escape sequences and cannot show images.
freeze also renders source files with syntax highlighting and has an interactive TUI for its
options.
Doing those too would mean a highlighter, its themes and a second input path next to the terminal
emulator, for a use freeze already serves.

## Decision

ghost-shot renders what a terminal shows: an ANSI file, standard input, or a command run in a PTY,
emulated by libghostty-vt and drawn in freeze's window as PNG or SVG.
It keeps freeze's flags for the window, fonts and input under their names and meanings.
It has no code-file input, no syntax highlighting (`--language`), no interactive TUI, no line
numbers, line ranges or wrapping, and no WebP output.

## Consequences

Switching a terminal screenshot from freeze is replacing the program name; switching a code
screenshot is not possible, and freeze stays the tool for that.
`--theme` names a terminal theme, not a highlighting theme as in freeze.

## References

- [The original design document](https://github.com/romnn/ghost-shot/blob/7502ac533a3665b3dd8e720fb2de61be58a9352e/DESIGN.md) §7 and §12
