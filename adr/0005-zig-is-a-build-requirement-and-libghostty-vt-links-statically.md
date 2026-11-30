# 5. Zig is a build requirement, and libghostty-vt links statically

**Status:** accepted · **Date:** 2026-11-30

## Context

libghostty-vt is a Zig project with no prebuilt artifacts.
The `libghostty-vt-sys` build script clones Ghostty at its pinned commit and runs `zig build`, which
needs Zig 0.17 and network on the first build.
It links the library statically by default; `link-dynamic` and `pkg-config` features exist for
distribution packagers.

## Decision

Building ghost-shot requires Zig, pinned in `mise.toml` (`zig = "0.17.1"`), so `mise install` sets up
a checkout and every CI job that compiles installs it.
The pin moves with the Ghostty commit the bindings pin
([ADR 2](0002-libghostty-vt-comes-from-a-pinned-git-revision-and-ghost-shot-ships-only-as-a-cli.md)).
ghost-shot links `libghostty-vt.a` statically and enables neither `link-dynamic` nor `pkg-config`.

## Consequences

The binary depends only on the C runtime (libc, libm and libgcc_s on Linux), so a release is one
file.
A first build needs Zig, git and network, takes a minute or two and fills about 0.7 GB of
`target/` per profile with Ghostty's clone and Zig's caches.
`cargo install` works only where Zig 0.17 is present, which is why releases are prebuilt binaries.
cargo-fc's cross-target lint builds Ghostty with Zig for each target, too.

## References

- `mise.toml`, `.github/workflows/test.yaml`, `.github/workflows/lint.yaml`
- [The original design document](https://github.com/romnn/ghost-shot/blob/7502ac533a3665b3dd8e720fb2de61be58a9352e/DESIGN.md) §5
