# Agent guidelines

Read [ARCHITECTURE.md](ARCHITECTURE.md) for how the pieces fit and the determinism rules, and the
decision records in [adr/](adr) before changing an area one governs.
A change that alters a recorded decision writes a new ADR that supersedes it.

`task docs` previews the documentation site in `docs/` (Hugo with the recto theme), and
`task docs:build` builds it as the pages workflow does.

Users meet ghost-shot through its command line, its config files, its scenario files and the images
it writes; the crate is an internal layer of the binary and promises nothing of its own.
A pull request that changes what users notice there adds a bullet under `## Unreleased` in
[CHANGELOG.md](CHANGELOG.md); CI, tooling, tests, refactors and dependency bumps get none.
