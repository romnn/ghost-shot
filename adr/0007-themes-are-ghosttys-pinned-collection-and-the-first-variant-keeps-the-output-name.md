# 7. Themes are Ghostty's pinned collection, and the first variant keeps the output name

**Status:** superseded by
[ADR 11](0011-themes-are-ghosttys-pinned-collection-and-ghost-shots-own-default.md) ·
**Date:** 2026-11-30

## Context

Screenshots for READMEs and docs come in pairs: a dark image and a light one, shown through
`<picture>`, whose plain `src` is the image for viewers that ignore the color scheme.
Ghostty ships a collection of terminal themes (iTerm2-Color-Schemes, MIT), pinned by release in its
`build.zig.zon`, and reads theme files of `key = value` lines.
Three of its theme names contain `:`, which some file systems refuse in a file name.

## Decision

The collection Ghostty pins is built in, bundled as one text file with a `# theme: <name>` line
before each theme, written by `task themes` from the pinned archive after checking its SHA-256.
`--theme` takes a theme's exact name, or else a theme file's path; a file named like a built-in
theme is given as `./name`.
A theme sets the default colors and any of the 256 palette entries; its cursor and selection keys
are accepted and have no effect, and any other key is an error.

`--theme` repeats as `<variant>=<theme>`, one image per theme, rendered from one read of the input.
The first image is written to `--output`, each other to the same name with `-<variant>` before the
extension, such as `shot.png` and `shot-light.png`.
Which image comes first is the user's choice, by order, and nothing depends on the system's color
scheme, so the output stays deterministic.
Variant names are letters, digits, `-` and `_`, and differ ignoring case.

## Consequences

The binary grows by about 450 KB of themes, updated by moving the release and checksum in
`taskfile.yaml` when the Ghostty pin moves.
Ghostty's themes set only the sixteen base colors, so a capture that needs others, such as a lighter
gray 240 for a light image, uses a theme file.
A run renders all its images before writing any, so a theme or input that fails writes nothing.

## References

- `crates/ghost-shot/themes/`, `crates/ghost-shot/src/theme.rs`
- [The original design document](https://github.com/romnn/ghost-shot/blob/7502ac533a3665b3dd8e720fb2de61be58a9352e/DESIGN.md) §2 (R6, R7) and §7
