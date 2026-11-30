# 2. libghostty-vt comes from a pinned git revision, and ghost-shot ships only as a CLI

**Status:** accepted · **Date:** 2026-11-30

## Context

ghost-shot needs libghostty-vt 1.0's render-state image list to draw kitty graphics images,
virtual placements with Unicode placeholders included.
The libghostty-rs bindings support it on `main`, but their latest crates.io release, 0.2.2, pins a
Ghostty commit from before it.
crates.io refuses a crate with git dependencies.

The alternatives were:

- **Wait for a release of the bindings.** It blocks every milestone on another project's schedule.
- **A ghost-shot-specific `-sys` crate.** It duplicates the bindings' 400-line build script and
  generated bindings while upstream already does the work.

## Decision

ghost-shot depends on `libghostty-vt` from <https://github.com/uzaaft/libghostty-rs> by `rev`, a
pinned commit that builds a tagged Ghostty release (`vt-1.0.2` today).
ghost-shot ships only as a command-line program, through prebuilt binaries and Homebrew; it is not
published to crates.io (`publish = false`) and offers no library API.

## Consequences

Moving to a newer Ghostty is a change of `rev`, together with the Zig pin it needs
([ADR 5](0005-zig-is-a-build-requirement-and-libghostty-vt-links-statically.md)).
Programs that use ghost-shot call the CLI, so they never build libghostty-vt or need Zig.
Revisit once a crates.io release of the bindings carries libghostty-vt 1.0, or fork the `-sys`
crate into this repository if the bindings stall.

## References

- `Cargo.toml` (`[workspace.dependencies] libghostty-vt`)
- [The original design document](https://github.com/romnn/ghost-shot/blob/7502ac533a3665b3dd8e720fb2de61be58a9352e/DESIGN.md) §4 and §5
