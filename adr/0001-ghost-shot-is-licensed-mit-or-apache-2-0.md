# 1. ghost-shot is licensed MIT OR Apache-2.0

**Status:** accepted · **Date:** 2026-11-30

## Context

ghost-shot links libghostty-vt into one binary, embeds a font, and will build in Ghostty's theme
collection.
Its license must allow all of them in the released binary.
The dependencies are licensed:

- libghostty-vt (Ghostty): MIT;
- the libghostty-rs bindings: MIT OR Apache-2.0;
- tiny-skia: BSD-3-Clause;
- swash: MIT OR Apache-2.0;
- Ghostty's themes (iterm2-color-schemes): MIT;
- JetBrains Mono, once embedded: OFL-1.1.

## Decision

Every crate in the workspace is MIT OR Apache-2.0, set once in `[workspace.package]` and inherited
by each member.
A new dependency must be compatible with both licenses.

## Consequences

The permissive license fits every dependency above and the Rust ecosystem's default.
The embedded font keeps its own OFL-1.1, which allows bundling it with software.
A dependency under a copyleft license cannot be added without changing this decision.

## References

- `Cargo.toml` (`[workspace.package] license`)
- `LICENSE-MIT`, `LICENSE-APACHE`
