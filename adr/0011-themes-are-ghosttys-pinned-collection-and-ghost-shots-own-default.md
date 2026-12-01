# 11. Themes are Ghostty's pinned collection and ghost-shot's own `default`

**Status:** accepted · **Date:** 2026-12-01 · Supersedes
[ADR 7](0007-themes-are-ghosttys-pinned-collection-and-the-first-variant-keeps-the-output-name.md)

## Context

Screenshots for READMEs and docs come in pairs: a dark image and a light one, shown through
`<picture>`, whose plain `src` is the image for viewers that ignore the color scheme.
Ghostty ships a collection of terminal themes (iTerm2-Color-Schemes, MIT), pinned by release in its
`build.zig.zon`, and reads theme files of `key = value` lines.
Three of its theme names contain `:`, which some file systems refuse in a file name.

Under ADR 7, an image without a theme had Ghostty's default colors, white on `#282c34`, which have
no light counterpart.
illumine highlights the code blocks of the same READMEs and docs, and the hugo-recto docs theme
frames them, so a screenshot next to them should have their colors in both color schemes.
No theme in the collection is that pair: Ayu Light's red and yellow are too pale on its light
background.

## Decision

The collection Ghostty pins is built in, bundled as one text file with a `# theme: <name>` line
before each theme, written by `task themes` from the pinned archive after checking its SHA-256.
`--theme` takes a theme's exact name, or else a theme file's path; a file named like a built-in
theme is given as `./name`.
A theme sets the default colors and any of the 256 palette entries; its cursor and selection keys
are accepted and have no effect, and any other key is an error.

ghost-shot adds one theme of its own, `default`, which illumine has under the same name and whose
colors hugo-recto uses.
It has a dark and a light variant:

- `dark` is the collection's GitHub Dark High Contrast;
- `light` is the collection's Ayu Light with red and bright red `#d12f1b`, yellow `#cb9000` and
  bright yellow `#e99816`.

The image's variant name picks one, ignoring case, and an image without a variant name is dark.
Any other variant name is an error.
An image that names no theme, on the command line or in a config, is drawn in `default`, so a run
without a theme writes one image in its dark variant.
`default` is built from the two bundled themes and the four colors, so the collection stays the
only copy of their other colors.
No theme in the collection is named `default` in any case, which a test keeps true when the pin
moves.

`--theme` repeats as `<variant>=<theme>`, one image per theme, rendered from one read of the input.
The first image is written to `--output`, each other to the same name with `-<variant>` before the
extension, such as `shot.png` and `shot-light.png`.
Which image comes first is the user's choice, by order, and nothing depends on the system's color
scheme, so the output stays deterministic.
Variant names are letters, digits, `-` and `_`, and differ ignoring case.

Rejected: a flag or config key that picks `default`'s variant (a second way to say what the variant
name says), and `default`'s colors as a theme file of their own (a copy of two bundled themes that
could drift from the collection).

## Consequences

The default output changes from Ghostty's default colors to GitHub Dark High Contrast.
A dark and a light image in `default`'s colors take `--theme dark=default --theme light=default`,
or a config's `"theme": { "dark": "default", "light": "default" }`; no new option was needed.
A theme file still goes over Ghostty's default colors, not over `default`'s.
The binary grows by about 450 KB of themes, updated by moving the release and checksum in
`taskfile.yaml` when the Ghostty pin moves.
Ghostty's themes, and so `default`, set only the sixteen base colors, so a capture that needs
others, such as a lighter gray 240 for a light image, uses a theme file.
A run renders all its images before writing any, so a theme or input that fails writes nothing.

## References

- `crates/ghost-shot/themes/`, `crates/ghost-shot/src/theme.rs`
- [ADR 7](0007-themes-are-ghosttys-pinned-collection-and-the-first-variant-keeps-the-output-name.md)
- [The original design document](https://github.com/romnn/ghost-shot/blob/7502ac533a3665b3dd8e720fb2de61be58a9352e/DESIGN.md) §2 (R6, R7) and §7
