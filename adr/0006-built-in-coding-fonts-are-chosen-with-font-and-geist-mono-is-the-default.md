# 6. Built-in coding fonts are chosen with `--font`, and Geist Mono is the default

**Status:** accepted · **Date:** 2026-11-30 · Supersedes
[ADR 4](0004-jetbrains-mono-nl-is-the-built-in-default-font.md)

## Context

ADR 4 built in one family, JetBrains Mono NL, and named it with freeze's `--font.family`, while
`--font.file` took pinned files.
Screenshots for different projects want different looks, and choosing another font meant finding,
pinning and passing four files.
Two flags for one choice, a built-in name or files, also leave open what passing both means.

## Decision

ghost-shot builds in four monospace coding families under the SIL Open Font License 1.1, each with
regular, bold, italic and bold-italic faces:

- Geist Mono (`geist-mono`), the default;
- JetBrains Mono NL (`jetbrains-mono`), the variant without ligatures;
- IBM Plex Mono (`ibm-plex-mono`);
- Source Code Pro (`source-code-pro`).

JetBrains Mono NL's regular face, then DejaVu Sans Mono, are the fallbacks for symbols a family
lacks, so terminal symbols such as powerline's branch draw in every family.
One flag, `--font`, takes either a built-in family's name or up to four font files told apart by
their own style; a file named like a family is passed as `./name`.
freeze's `--font.family` and `--font.file` keep their meanings and cannot be combined with
`--font`; as in freeze, a file wins over a family name.
A family's name may also be written as its display name, such as `"JetBrains Mono"`, ignoring case
and with spaces for dashes.

## Consequences

The default output changes from JetBrains Mono to Geist Mono.
The binary grows by about 2 MB of fonts, each carrying its OFL-1.1 license in
`crates/ghost-shot/fonts/`.
Adding a family is adding its four files, its license and one line to the table of families.
Ligatures stay unsupported: every cell is shaped on its own.

## References

- `crates/ghost-shot/fonts/`, `crates/ghost-shot/src/font.rs`
- [ADR 1](0001-ghost-shot-is-licensed-mit-or-apache-2-0.md)
- [The original design document](https://github.com/romnn/ghost-shot/blob/7502ac533a3665b3dd8e720fb2de61be58a9352e/DESIGN.md) §2 (R8) and §7
