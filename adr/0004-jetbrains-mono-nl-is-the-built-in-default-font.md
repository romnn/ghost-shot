# 4. JetBrains Mono NL is the built-in default font

**Status:** superseded by
[ADR 6](0006-built-in-coding-fonts-are-chosen-with-font-and-geist-mono-is-the-default.md) ·
**Date:** 2026-11-30

## Context

The same input must give the same image on every machine, so ghost-shot never discovers system
fonts.
It still needs a font that works without any setup, with regular, bold, italic and bold-italic
faces, since freeze's single embedded font file loses bold and italic.
freeze embeds JetBrains Mono, so its users already know its look.

## Decision

ghost-shot embeds the four faces of JetBrains Mono NL, the variant without ligatures, and a
symbols fallback for glyphs the family lacks.
They are the default; `--font.file` replaces them with pinned files the caller passes.
`--font.family` names a built-in family only.

## Consequences

The default output needs no installed font, and no machine's fonts change it.
The binary grows by the four faces and the fallback, and carries their OFL-1.1 license.
Ligatures are not supported.

## References

- [The original design document](https://github.com/romnn/ghost-shot/blob/7502ac533a3665b3dd8e720fb2de61be58a9352e/DESIGN.md) §2 (R8) and §8
- [ADR 1](0001-ghost-shot-is-licensed-mit-or-apache-2-0.md)
